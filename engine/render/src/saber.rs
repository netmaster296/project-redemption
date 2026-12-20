//! Lightsaber blades as the engine draws them: PartLightsaber (the MDL's lightsaber mesh, node flag
//! 0x821), its Animate, which keeps a ring of the blade's world transforms, and its
//! Draw, which draws the blade from that ring: at rest the MDL's two quad strips, in
//! motion a ribbon swept through the last 12 ms behind the blade and a leading edge extrapolated
//! ahead of it.
//!
//! The mesh's vertices: 0..3 run along the blade's
//! centre line from the hilt out, 4..7 the same line offset to one edge; 8..87 are 20 rows of 4
//! the engine never reads; 88..91 the centre line again and 92..95 the other edge. At rest the
//! blade is the two strips (0..3 | 4..7) and (92..95 | 88..91). The blade's colour is its
//! texture (w_lsabreblue01...): the item's model variation picks the model, so the client has
//! no colour of its own.

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply)]

use crate::follow::vector_magnitude;
use crate::head_turn::{fixed_order_mul, rotation_arc};
use glam::Vec3;

/// The ring's length; the part's arrays hold 25 (the constructor clears 25).
pub const RING: usize = 20;
const SLOTS: usize = 25;
/// The step of the swept ribbon, seconds.
pub const STEP: f32 = 0.001;
/// How far back the ribbon reaches, seconds; also Animate's age limit.
pub const REACH: f32 = 0.012;
/// Animate's smallest frame time.
pub const MIN_DT: f32 = 0.01;
/// The first vertex of the second centre line.
pub const SECOND: usize = 88;
/// The vertices a lightsaber mesh needs.
pub const VERTICES: usize = 96;

/// A world transform as Part::GetWorld gives it: the position and the orientation
/// (w, x, y, z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct World {
    pub position: [f32; 3],
    pub orientation: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trail {
    pub ages: [f32; SLOTS],
    pub positions: [[f32; 3]; SLOTS],
    pub orientations: [[f32; 4]; SLOTS],
    pub next: i16,
    pub oldest: i16,
    pub count: i16,
    pub last: [f32; 3],
}

impl Default for Trail {
    /// PartLightsaber::PartLightsaber: positions 0, orientations the identity, the
    /// indices and the last position 0. The ages are left as the allocation had them; zero here.
    fn default() -> Trail {
        Trail {
            ages: [0.0; SLOTS],
            positions: [[0.0; 3]; SLOTS],
            orientations: [[1.0, 0.0, 0.0, 0.0]; SLOTS],
            next: 0,
            oldest: 0,
            count: 0,
            last: [0.0; 3],
        }
    }
}

fn f(x: f32) -> f64 {
    f64::from(x)
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f(a[0]) + f(b[0])) as f32, (f(a[1]) + f(b[1])) as f32, (f(a[2]) + f(b[2])) as f32]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f(a[0]) - f(b[0])) as f32, (f(a[1]) - f(b[1])) as f32, (f(a[2]) - f(b[2])) as f32]
}

/// vectorComponentMult: each component times the scale, stored.
fn scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [(f(s) * f(v[0])) as f32, (f(s) * f(v[1])) as f32, (f(s) * f(v[2])) as f32]
}

/// The rotation Draw writes out inline (also Part::GetWorld's): the nine products of the
/// quaternion's (w, x, y, z) stored as floats, each component summed x-term, y-term, z-term on
/// the stack and stored.
fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [w, x, y, z] = q;
    let p = |a: f32, b: f32| f((f(a) * f(b)) as f32);
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw) = (p(x, y), p(x, z), p(x, w));
    let (yz, yw, zw) = (p(y, z), p(y, w), p(z, w));
    let [vx, vy, vz] = v.map(f);
    [
        ((vx * (1.0 - (zz + yy) * 2.0) + vy * ((xy - zw) * 2.0)) + vz * ((yw + xz) * 2.0)) as f32,
        ((vx * ((zw + xy) * 2.0) + vy * (1.0 - (zz + xx) * 2.0)) + vz * ((yz - xw) * 2.0)) as f32,
        ((vx * ((xz - yw) * 2.0) + vy * ((xw + yz) * 2.0)) + vz * (1.0 - (yy + xx) * 2.0)) as f32,
    ]
}

/// Draw's inline rotation with the game's shortcut: set, a
/// quaternion whose w is exactly 1 or -1 leaves the vertex as it is. The comparison is the
/// stored float's, so a NaN w still rotates.
fn rotate_guard(q: [f32; 4], v: [f32; 3], fast: bool) -> [f32; 3] {
    if fast && (q[0] == 1.0 || q[0] == -1.0) {
        v
    } else {
        rotate(q, v)
    }
}

/// A mesh vertex at a past transform, brought into the blade's current frame: rotated and
/// placed, less the current position
/// turned back by the current orientation with its w negated (`w * -1.0`). Every
/// one of Draw's twelve ghost sites guards both of its rotations (the inverse one tests the
/// negated w, which is 1 or -1 exactly when the stored w is).
fn ghost_guard(v: [f32; 3], q: [f32; 4], p: [f32; 3], now: &World, fast: bool) -> [f32; 3] {
    let placed = sub(add(rotate_guard(q, v, fast), p), now.position);
    let [w, x, y, z] = now.orientation;
    rotate_guard([(f(w) * -1.0) as f32, x, y, z], placed, fast)
}

pub fn slerp(q0: [f32; 4], q1: [f32; 4], t: f32) -> [f32; 4] {
    let dot = ((((f(q1[0]) * f(q0[0])) + f(q1[1]) * f(q0[1])) + f(q1[2]) * f(q0[2])) + f(q1[3]) * f(q0[3])) as f32;
    let mut a = q0;
    if dot < 0.0 {
        a = a.map(|c| -c);
    }
    let cos = if dot < 0.0 { -dot } else { dot };
    // `compare cos ? 1.0; test 1; jne`: below 1 (or unordered) takes the arc.
    if !(cos < 1.0 || cos.is_nan()) {
        return a;
    }
    let theta = f(cos).acos() as f32;
    if theta == 0.0 {
        return a;
    }
    let sin_theta = f(theta).sin() as f32;
    let theta_t = (f(theta) * f(t)) as f32;
    let s1 = (f((f(theta_t).sin()) as f32) / f(sin_theta)) as f32;
    let b = q1.map(|c| (f(s1) * f(c)) as f32);
    let rest = (f(theta) - f(theta) * f(t)) as f32;
    let s0 = (f((f(rest).sin()) as f32) / f(sin_theta)) as f32;
    let c = a.map(|c| (f(s0) * f(c)) as f32);
    [0, 1, 2, 3].map(|i| (f(b[i]) + f(c[i])) as f32)
}

impl Trail {
    pub fn animate(&mut self, dt: f32, scene_runs: bool, world: &World) {
        let dt = if dt <= MIN_DT { MIN_DT } else { dt };
        let mut slot = self.oldest;
        let mut dropped: i16 = 0;
        if scene_runs {
            let mut i: i16 = 0;
            while i < self.count {
                let s = slot as usize % SLOTS;
                self.ages[s] = (f(self.ages[s]) + f(dt)) as f32;
                if REACH < self.ages[s] && i32::from(self.count) - i32::from(dropped) > 1 {
                    dropped = dropped.wrapping_add(1);
                    self.oldest = self.oldest.wrapping_add(1);
                    if self.oldest == RING as i16 {
                        self.oldest = 0;
                    }
                }
                slot = slot.wrapping_add(1);
                if slot == RING as i16 {
                    slot = 0;
                }
                i += 1;
            }
            self.count = self.count.wrapping_sub(dropped);
        }
        let position = world.position;
        let moved = position != self.last;
        let stale = !moved && f(self.ages[self.oldest as usize % SLOTS]) > 60.0;
        if moved || stale {
            let jump = vector_magnitude(Vec3::from(sub(position, self.last)));
            if f(jump) > 1.0 {
                self.next = 0;
                self.oldest = 0;
                self.count = 0;
            }
            self.last = position;
            let n = self.next as usize % SLOTS;
            self.ages[n] = 0.0;
            self.positions[n] = position;
            self.orientations[n] = world.orientation;
            if self.count != RING as i16 {
                self.next = self.next.wrapping_add(1);
                self.count = self.count.wrapping_add(1);
                if self.next >= RING as i16 {
                    self.next = 0;
                }
            }
        }
    }
}

/// One OpenGL call Draw makes: the vertex stream plus the
/// state calls around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gl {
    /// glBegin(mode): Draw only ever begins GL_QUAD_STRIP (8).
    Begin(u32),
    End,
    TexCoord([f32; 2]),
    Normal([f32; 3]),
    /// glVertex4f(x, y, z, 1).
    Vertex([f32; 4]),
    /// glTexCoord3f: the emitter's kind 1; Draw itself never emits one.
    TexCoord3([f32; 3]),
    /// glVertex2f: the emitter's kind 0; Draw itself never emits one.
    Vertex2([f32; 2]),
    /// glColor4f(r, g, b, a): the prologue colours the whole blade white.
    Color4([f32; 4]),
    /// glEnable(cap).
    Enable(u32),
    /// glDisable(cap).
    Disable(u32),
    /// glPolygonMode(face, mode).
    PolygonMode(u32, u32),
    /// glBlendFunc(sfactor, dfactor).
    BlendFunc(u32, u32),
    /// glDepthMask(flag).
    DepthMask(u32),
    /// glStencilMask(mask).
    StencilMask(u32),
}

pub const GL_CULL_FACE: u32 = 2884; // 0x0b44
pub const GL_LIGHTING: u32 = 2896; // 0x0b50
pub const GL_FRONT_AND_BACK: u32 = 1032; // 0x0408
pub const GL_LINE: u32 = 6913; // 0x1b01
pub const GL_FILL: u32 = 6914; // 0x1b02
pub const GL_ONE: u32 = 1;
pub const GL_SRC_ALPHA: u32 = 770; // 0x0302
pub const GL_ONE_MINUS_SRC_ALPHA: u32 = 771; // 0x0303
pub const GL_QUAD_STRIP: u32 = 8;

/// The renderer globals Draw reads (tools/peek.py: the values the game starts with; the four
/// 0xa737xx words are.bss and start 0, and nothing but Draw itself writes ).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blade {
    /// (1): Draw draws at all. With 0 it returns having touched nothing.
    pub draw: bool,
    /// (1): the trails flag. With 0 Draw sweeps the ribbon even on an empty ring.
    pub trails: bool,
    /// (1): section B, the sweep ahead of the blade and its leading edge.
    pub forward: bool,
    /// (0): Draw draws with glBlendFunc(GL_ONE, GL_ONE) and depth and stencil
    /// writes off, restoring the state afterwards.
    pub additive: bool,
    /// (0): the blade is drawn in GL_LINE instead of GL_FILL.
    pub wireframe: bool,
    /// (0): leave GL_LIGHTING on (Draw normally turns it off).
    pub lighting: bool,
    /// (0): the renderer's shortcut for its inline rotations: with it set, a
    /// rotation by a quaternion whose w is exactly 1 or -1 is skipped, the vertex as it is.
    pub fast_rot: bool,
}

impl Default for Blade {
    fn default() -> Blade {
        Blade { draw: true, trails: true, forward: true, additive: false, wireframe: false, lighting: false, fast_rot: false }
    }
}

/// (72 bytes, the small emitter the at-rest strips use): kind 1 is glTexCoord2f
/// and kind 0 glVertex2f; any other kind emits nothing.
pub fn saber_blade_step_a(out: &mut Vec<Gl>, kind: i32, a: f32, b: f32) {
    match kind {
        0 => out.push(Gl::Vertex2([a, b])),
        1 => out.push(Gl::TexCoord([a, b])),
        _ => {}
    }
}

/// (164 bytes, the emitter the at-rest strips use): kind 0 is glVertex4f, 1
/// glTexCoord3f, 2 glColor4f and 3 glNormal3f; the w it is handed (0x3f800000) is only a
/// vertex's; any other kind emits nothing.
pub fn saber_blade_step_b(out: &mut Vec<Gl>, kind: i32, a: f32, b: f32, c: f32, d: f32) {
    match kind {
        0 => out.push(Gl::Vertex([a, b, c, d])),
        1 => out.push(Gl::TexCoord3([a, b, c])),
        2 => out.push(Gl::Color4([a, b, c, d])),
        3 => out.push(Gl::Normal([a, b, c])),
        _ => {}
    }
}

/// The lightsaber node's arrays (MdlNodeLightsaber positions, uvs
/// normals), at least `VERTICES` long.
pub struct Mesh<'a> {
    pub positions: &'a [[f32; 3]],
    pub uvs: &'a [[f32; 2]],
    pub normals: &'a [[f32; 3]],
}

fn ring_back(i: i16, by: i16) -> i16 {
    let v = i.wrapping_sub(by);
    if v < 0 { v.wrapping_add(RING as i16) } else { v }
}

pub fn draw_full(trail: &Trail, mesh: &Mesh, now: &World, blade: &Blade) -> (Vec<Gl>, Option<i32>) {
    let mut out = Vec::new();
    if mesh.positions.len() < VERTICES || mesh.uvs.len() < VERTICES || mesh.normals.len() < VERTICES {
        return (out, None);
    }
    if !blade.draw {
        return (out, None); // == 0: the gate at the entry
    }
    out.push(Gl::Disable(GL_CULL_FACE));
    if blade.additive {
        out.push(Gl::BlendFunc(GL_ONE, GL_ONE));
        out.push(Gl::DepthMask(0));
        out.push(Gl::StencilMask(0));
    }
    if !blade.lighting {
        out.push(Gl::Disable(GL_LIGHTING));
    }
    out.push(Gl::Color4([1.0, 1.0, 1.0, 1.0])); // : glColor4f(1, 1, 1, 1)
    out.push(Gl::PolygonMode(GL_FRONT_AND_BACK, if blade.wireframe { GL_LINE } else { GL_FILL }));
    let mut strips: i32 = 0;
    let v = |i: usize| mesh.positions[i];
    let uv = |i: usize| mesh.uvs[i];
    if blade.trails && trail.count <= 1 {
        let put = |out: &mut Vec<Gl>, i: usize| {
            let [u, t] = uv(i);
            saber_blade_step_a(out, 1, u, t);
            let [nx, ny, nz] = mesh.normals[i];
            saber_blade_step_b(out, 3, nx, ny, nz, 1.0);
            let p = v(i);
            saber_blade_step_b(out, 0, p[0], p[1], p[2], 1.0);
        };
        out.push(Gl::Begin(GL_QUAD_STRIP));
        for k in 0..4 {
            put(&mut out, k);
            put(&mut out, k + 4);
        }
        out.push(Gl::End);
        out.push(Gl::Begin(GL_QUAD_STRIP));
        for k in SECOND..SECOND + 4 {
            put(&mut out, k + 4);
            put(&mut out, k);
        }
        out.push(Gl::End);
        // The at-rest epilogue: the culling comes back before the blend.
        out.push(Gl::PolygonMode(GL_FRONT_AND_BACK, GL_FILL));
        out.push(Gl::Enable(GL_CULL_FACE));
        out.push(Gl::BlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA));
        out.push(Gl::Enable(GL_LIGHTING));
        out.push(Gl::DepthMask(1));
        out.push(Gl::StencilMask(0xff));
        return (out, None); // the branch never touches
    }
    let vertex = |out: &mut Vec<Gl>, p: [f32; 3]| out.push(Gl::Vertex([p[0], p[1], p[2], 1.0]));
    let ages = &trail.ages;
    let age = |i: i16| f(ages[i as usize % SLOTS]);
    let step_of = |older: i16, newer: i16| (f(STEP) / (age(older) - age(newer))) as f32;

    // The blade's width vector (vertex 4 - vertex 0), kept for both edges.
    let width = sub(v(4), v(0));
    let width_length = vector_magnitude(Vec3::from(width));
    let mut edge = [width; 4];

    // Section A: the ribbon of the second centre line (88..91) swept back through the ring.
    let mut swept: f32 = 0.0;
    let mut newer = ring_back(trail.next, 1);
    let mut older = ring_back(trail.next, 2);
    let mut position = trail.positions[newer as usize % SLOTS];
    let mut orientation = trail.orientations[newer as usize % SLOTS];
    let mut j: i32 = 1;
    while j < i32::from(trail.count) {
        let mut t = step_of(older, newer);
        while t < 1.0 {
            swept = (f(swept) + f(STEP)) as f32;
            if swept <= REACH {
                let (before_p, before_q) = (position, orientation);
                let a = scale(trail.positions[older as usize % SLOTS], t);
                let b = scale(trail.positions[newer as usize % SLOTS], (1.0 - f(t)) as f32);
                position = add(b, a);
                orientation = slerp(trail.orientations[newer as usize % SLOTS], trail.orientations[older as usize % SLOTS], t);
                strips = strips.wrapping_add(1);
                out.push(Gl::Begin(GL_QUAD_STRIP));
                for k in 0..4 {
                    let i = SECOND + k;
                    out.push(Gl::TexCoord(uv(i)));
                    let first = ghost_guard(v(i), orientation, position, now, blade.fast_rot);
                    vertex(&mut out, first);
                    out.push(Gl::TexCoord(uv(i)));
                    let second = ghost_guard(v(i), before_q, before_p, now, blade.fast_rot);
                    vertex(&mut out, second);
                    edge[k] = sub(first, second);
                }
                out.push(Gl::End);
            }
            t = ((f(STEP) / (age(older) - age(newer))) + f(t)) as f32;
        }
        newer = older;
        older = ring_back(older, 1);
        j += 1;
    }
    // The trailing edge: the line at the last sweep, and that line moved back along the
    // sweep by the blade's width (or by the width vector itself for a short sweep).
    for e in &mut edge {
        let length = vector_magnitude(Vec3::from(*e));
        if length != 0.0 {
            if f(length) >= f(width_length) * 0.5 {
                let unit = scale(*e, (1.0 / f(length)) as f32);
                *e = scale(unit, width_length);
            } else {
                *e = width;
            }
        }
    }
    out.push(Gl::Begin(GL_QUAD_STRIP));
    for (k, e) in edge.iter().enumerate() {
        let i = SECOND + k;
        out.push(Gl::TexCoord(uv(i + 4)));
        let line = ghost_guard(v(i), orientation, position, now, blade.fast_rot);
        vertex(&mut out, add(*e, line));
        out.push(Gl::TexCoord(uv(i)));
        vertex(&mut out, ghost_guard(v(i), orientation, position, now, blade.fast_rot));
    }
    out.push(Gl::End);

    // Section B: the first centre line (0..3) swept forward, each step's
    // transform extrapolated from the two newest samples: the position 2·new − old, the
    // orientation turned on by the arc between the blade's directions (vertex 3 − vertex 0)
    // at the old and the new sample.
    if blade.forward {
        swept = 0.0;
        newer = ring_back(trail.next, 1);
        older = ring_back(trail.next, 2);
        let mut new_p = trail.positions[newer as usize % SLOTS];
        let mut new_q = trail.orientations[newer as usize % SLOTS];
        let mut old_p = trail.positions[older as usize % SLOTS];
        let mut old_q = trail.orientations[older as usize % SLOTS];
        position = new_p;
        orientation = new_q;
        let mut j: i32 = 1;
        while j < i32::from(trail.count) {
            let ahead_p = add(scale(old_p, (1.0 - 2.0f64) as f32), scale(new_p, 2.0));
            let old_dir = sub(ghost_guard(v(3), old_q, old_p, now, blade.fast_rot), ghost_guard(v(0), old_q, old_p, now, blade.fast_rot));
            let new_dir = sub(ghost_guard(v(3), new_q, new_p, now, blade.fast_rot), ghost_guard(v(0), new_q, new_p, now, blade.fast_rot));
            let arc = rotation_arc(old_dir, new_dir);
            let ahead_q = fixed_order_mul(arc, new_q);
            let mut t = step_of(older, newer);
            loop {
                if !(t < 1.0) {
                    break;
                }
                swept = (f(swept) + f(STEP)) as f32;
                if !(swept <= REACH) {
                    break;
                }
                let (before_p, before_q) = (position, orientation);
                let a = scale(ahead_p, t);
                let b = scale(new_p, (1.0 - f(t)) as f32);
                position = add(b, a);
                orientation = slerp(new_q, ahead_q, t);
                strips = strips.wrapping_add(1);
                out.push(Gl::Begin(GL_QUAD_STRIP));
                for k in 0..4 {
                    out.push(Gl::TexCoord(uv(k)));
                    let first = ghost_guard(v(k), before_q, before_p, now, blade.fast_rot);
                    vertex(&mut out, first);
                    out.push(Gl::TexCoord(uv(k)));
                    let second = ghost_guard(v(k), orientation, position, now, blade.fast_rot);
                    vertex(&mut out, second);
                    edge[k] = sub(first, second);
                }
                out.push(Gl::End);
                t = ((f(STEP) / (age(older) - age(newer))) + f(t)) as f32;
            }
            old_p = new_p;
            old_q = new_q;
            new_p = ahead_p;
            new_q = ahead_q;
            newer = older;
            older = ring_back(older, 1);
            j += 1;
        }
        // The leading edge: the line at the last step and that line pushed on ahead by the width.
        out.push(Gl::Begin(GL_QUAD_STRIP));
        for (k, e) in edge.iter_mut().enumerate() {
            let length = vector_magnitude(Vec3::from(*e));
            if length != 0.0 {
                if f(length) >= f(width_length) * 0.5 {
                    let unit = scale(*e, (1.0 / f(length)) as f32);
                    *e = scale(unit, (-f(width_length)) as f32);
                } else {
                    *e = width.map(|c| (-f(c)) as f32);
                }
            }
            out.push(Gl::TexCoord(uv(k)));
            let line = ghost_guard(v(k), orientation, position, now, blade.fast_rot);
            vertex(&mut out, line);
            out.push(Gl::TexCoord(uv(k + 4)));
            vertex(&mut out, add(line, *e));
        }
        out.push(Gl::End);
    }
    // The swept epilogue: filled polygons back, the blend, lighting and culling
    // on, the masks writable. The at-rest epilogue puts culling before the blend; here it is
    // lighting first, and it takes the counters back to their defaults whatever the prologue did.
    out.push(Gl::PolygonMode(GL_FRONT_AND_BACK, GL_FILL));
    out.push(Gl::BlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA));
    out.push(Gl::Enable(GL_LIGHTING));
    out.push(Gl::Enable(GL_CULL_FACE));
    out.push(Gl::DepthMask(1));
    out.push(Gl::StencilMask(0xff));
    (out, Some(strips))
}

/// The vertex stream of PartLightsaber::Draw: `draw_full` with the default globals, its state
/// calls filtered out (the scene sets its own around the blade).
pub fn draw(trail: &Trail, mesh: &Mesh, now: &World) -> Vec<Gl> {
    let (gl, _) = draw_full(trail, mesh, now, &Blade::default());
    gl.into_iter()
        .filter(|g| matches!(g, Gl::Begin(_) | Gl::End | Gl::TexCoord(_) | Gl::Normal(_) | Gl::Vertex(_)))
        .collect()
}

/// The stream's quad strips as triangles (GL_QUAD_STRIP: quad k is vertices 2k, 2k+1, 2k+3,
/// 2k+2), with each vertex's texture coordinate.
pub fn triangles(stream: &[Gl]) -> Vec<([f32; 3], [f32; 2])> {
    let mut tris = Vec::new();
    let mut strip: Vec<([f32; 3], [f32; 2])> = Vec::new();
    let mut uv = [0.0; 2];
    for call in stream {
        match *call {
            Gl::Begin(_) => strip.clear(),
            Gl::TexCoord(t) => uv = t,
            Gl::Normal(_) => {}
            Gl::Vertex(p) => strip.push(([p[0], p[1], p[2]], uv)),
            Gl::End => {
                for k in 0..strip.len().saturating_sub(2) / 2 {
                    let (a, b, c, d) = (strip[2 * k], strip[2 * k + 1], strip[2 * k + 3], strip[2 * k + 2]);
                    tris.extend([a, b, c, a, c, d]);
                }
                strip.clear();
            }
            // Draw's state calls (and the emitter kinds the blade never uses) carry no vertices.
            _ => {}
        }
    }
    tris
}

/// `TSL_SABER_TRACE=1`: each blade's ring and strips every frame it trails.
fn trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_SABER_TRACE").is_some_and(|v| v != "0"))
}

/// The vertices a blade item holds in the scene: the most the trail can draw (13 strips of 3
/// quads a section, two sections) as triangles, the rest degenerate.
pub const CAPACITY: usize = 2 * 13 * 3 * 6;

/// A blade in the scene: its draw item, the mesh's arrays, its ring, and the triangles of the
/// last Draw with how many times they changed.
pub struct SceneSaber {
    pub item: usize,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub normals: Vec<[f32; 3]>,
    pub trail: Trail,
    pub vertices: Vec<([f32; 3], [f32; 2])>,
    pub version: u32,
}

/// The scene's blades (Scene::sabers) and when they last animated.
#[derive(Default)]
pub struct Sabers {
    pub blades: Vec<SceneSaber>,
    pub time: Option<f32>,
}

/// `tris` padded (or cut) to `CAPACITY` with copies of its first vertex.
fn padded(mut tris: Vec<([f32; 3], [f32; 2])>) -> Vec<([f32; 3], [f32; 2])> {
    let fill = tris.first().copied().unwrap_or(([0.0; 3], [0.0; 2]));
    tris.truncate(CAPACITY);
    tris.resize(CAPACITY, fill);
    tris
}

impl SceneSaber {
    /// A blade at rest (an empty ring: Draw's two strips).
    pub fn new(item: usize, saber: &tsl_formats::mdl::Lightsaber) -> Option<SceneSaber> {
        if saber.positions.len() < VERTICES || saber.uvs.len() < VERTICES || saber.normals.len() < VERTICES {
            return None;
        }
        let mut s = SceneSaber {
            item,
            positions: saber.positions.clone(),
            uvs: saber.uvs.clone(),
            normals: saber.normals.clone(),
            trail: Trail::default(),
            vertices: Vec::new(),
            version: 0,
        };
        let now = World { position: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] };
        s.vertices = padded(triangles(&draw(&s.trail, &s.mesh(), &now)));
        Some(s)
    }

    pub fn mesh(&self) -> Mesh<'_> {
        Mesh { positions: &self.positions, uvs: &self.uvs, normals: &self.normals }
    }

    /// The geometry the scene's item starts with: `CAPACITY` unindexed vertices.
    pub fn geometry(&self) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let positions = self.vertices.iter().map(|v| v.0).collect();
        let uvs = self.vertices.iter().map(|v| v.1).collect();
        (positions, uvs, (0..CAPACITY as u32).collect())
    }

    /// One frame: the part's Animate with its world transform this frame (Part::GetWorld: the
    /// position and the orientation, no scale; the scene runs: redemption never pauses the Gob
    /// animation), then Draw's stream as triangles.
    pub fn frame(&mut self, dt: f32, position: glam::Vec3, rotation: glam::Quat) {
        let now = World { position: position.to_array(), orientation: [rotation.w, rotation.x, rotation.y, rotation.z] };
        self.trail.animate(dt, true, &now);
        let stream = draw(&self.trail, &self.mesh(), &now);
        if trace() && self.trail.count >= 2 {
            let strips = stream.iter().filter(|g| matches!(g, Gl::Begin(_))).count();
            println!("saber: item {} ring {} (oldest {}, next {}), {strips} strips drawn, at {:.3},{:.3},{:.3}", self.item, self.trail.count, self.trail.oldest, self.trail.next, now.position[0], now.position[1], now.position[2]);
        }
        let tris = padded(triangles(&stream));
        if tris != self.vertices {
            self.vertices = tris;
            self.version = self.version.wrapping_add(1);
        }
    }
}

impl crate::scene::Scene {
    /// The blades, one Animate and Draw each by the time since the last (Gob::Animate runs
    /// the parts' Animate every frame; the trail's ages count seconds).
    pub(crate) fn step_sabers(&mut self, time: f32) {
        let last = self.sabers.time.replace(time);
        let dt = last.map_or(0.0, |t| time - t);
        if dt < 0.0 {
            return;
        }
        for i in 0..self.sabers.blades.len() {
            let item = self.sabers.blades[i].item;
            let Some(it) = self.items.get(item) else { continue };
            if trace() && last.is_none() {
                let model = self.instances.get(it.instance).map_or("", |inst| inst.placed.model.as_str());
                println!("saber: item {item} is {} of instance {} ({model})", it.name, it.instance);
            }
            let (position, rotation) = self.unscaled_world(it.instance, it.node);
            self.sabers.blades[i].frame(dt, position, rotation);
        }
    }

    /// A node's world position and orientation without its scale (Part::GetWorld): the blade's
    /// own scale (controller 36: 0 while the saber is off, growing through "powerup") leaves
    /// its world matrix without a rotation, so the orientation is the nearest ancestor's whose
    /// matrix has one, turned by the pose's local orientations down to the node.
    fn unscaled_world(&self, instance: usize, node: usize) -> (glam::Vec3, glam::Quat) {
        let Some(inst) = self.instances.get(instance) else { return (glam::Vec3::ZERO, glam::Quat::IDENTITY) };
        let Some(world) = inst.world.get(node) else { return (glam::Vec3::ZERO, glam::Quat::IDENTITY) };
        let position = world.w_axis.truncate();
        let mut below = Vec::new();
        let mut n = Some(node);
        let mut base = glam::Quat::IDENTITY;
        while let Some(k) = n {
            let m = inst.world.get(k).copied().unwrap_or(glam::Mat4::IDENTITY);
            let (_, r, _) = m.to_scale_rotation_translation();
            if m.determinant().abs() > 1e-12 && r.is_finite() {
                base = r.normalize();
                break;
            }
            below.push(k);
            n = inst.model.nodes.get(k).and_then(|x| x.parent);
        }
        let mut rotation = base;
        if let Some(pose) = inst.pose.as_ref() {
            for &k in below.iter().rev() {
                if let Some(&(_, q)) = pose.local.get(k) {
                    rotation *= q;
                }
            }
        }
        (position, rotation.normalize())
    }

    /// Whether the draw item `index` is a lightsaber blade (its vertices change every frame).
    pub fn is_saber(&self, index: usize) -> bool {
        self.sabers.blades.iter().any(|b| b.item == index)
    }

    /// The vertices (position, uv) of the blade item `index` in its node's space, and how many
    /// times they changed.
    pub fn saber_vertices(&self, index: usize) -> Option<(u32, &[([f32; 3], [f32; 2])])> {
        self.sabers.blades.iter().find(|b| b.item == index).map(|b| (b.version, b.vertices.as_slice()))
    }
}
