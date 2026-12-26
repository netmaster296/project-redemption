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

/// How far back the Redeemed curved lightsaber ribbon reaches (seconds): retains silky multi-frame
/// curved arcs (`210 ms` persistence so heavy overhead cleaves & landing slams keep vivid glowing
/// crescent trails into follow-through!) while `MAX_ARC_RAD` (~83°) caps fast 360° flips cleanly!
/// Extended Redeemed lightsaber trail reach (seconds): crisp 145 ms history ring (with 105 ms
/// active crescent window) so fast slashes paint sleek curved plasma crescents without lingering
/// multi-frame frozen wedges during pauses or recovery lifts.
pub const REDEEMED_REACH: f32 = 0.175;

impl Trail {
    pub fn animate(&mut self, dt: f32, scene_runs: bool, world: &World) {
        self.animate_with_reach(dt, scene_runs, world, REACH, 1.0);
    }

    /// Extended-history variant used by Redeemed combat trails so multi-frame curved arcs persist
    /// across `REDEEMED_REACH` (210 ms) instead of truncating every sample older than vanilla's 12 ms.
    pub fn animate_with_reach(&mut self, dt: f32, scene_runs: bool, world: &World, max_age: f32, max_jump: f32) {
        let dt = if dt <= MIN_DT { MIN_DT } else { dt };
        let mut slot = self.oldest;
        let mut dropped: i16 = 0;
        if scene_runs {
            let mut i: i16 = 0;
            while i < self.count {
                let s = slot as usize % SLOTS;
                self.ages[s] = (f(self.ages[s]) + f(dt)) as f32;
                if max_age < self.ages[s] && i32::from(self.count) - i32::from(dropped) > 1 {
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
            if f(jump) > f(max_jump) {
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

    /// Extended-history Redeemed variant:
    /// - Uses real frame `dt` (no `MIN_DT = 0.01` inflation at 100–240 Hz).
    /// - Records samples on BOTH translation AND pure-rotation swings (e.g. saberstaff twirls /
    ///   Jar'Kai wrist whips where hilt translation is near zero).
    /// - Cleanly evicts `oldest` whenever `count == RING` so high-FPS play never overwrites slot 0
    ///   while `oldest` still points at it.
    /// - Aligns each recorded quaternion to the previous sample's hemisphere (`dot >= 0`) so
    ///   180°-flipped lower saberstaff blades (`plane273`/`plane275`) interpolate smoothly without
    ///   sign-flip jitter.
    pub fn animate_redeemed(&mut self, dt: f32, scene_runs: bool, world: &World, max_age: f32, max_jump: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let step_dt = dt.clamp(1e-4, 0.1);
        if scene_runs && self.count > 0 {
            let mut slot = self.oldest;
            let mut dropped: i16 = 0;
            let mut i: i16 = 0;
            while i < self.count {
                let s = slot as usize % SLOTS;
                self.ages[s] = (f(self.ages[s]) + f(step_dt)) as f32;
                if max_age < self.ages[s] && i32::from(self.count) - i32::from(dropped) > 1 {
                    dropped = dropped.wrapping_add(1);
                    self.oldest = self.oldest.wrapping_add(1);
                    if self.oldest >= RING as i16 {
                        self.oldest = 0;
                    }
                }
                slot = slot.wrapping_add(1);
                if slot >= RING as i16 {
                    slot = 0;
                }
                i += 1;
            }
            self.count = self.count.wrapping_sub(dropped);
        }

        let position = world.position;
        let mut orientation = world.orientation;
        let mut rotated = false;
        if self.count > 0 {
            let prev_idx = ring_back(self.next, 1) as usize % SLOTS;
            let prev_q = self.orientations[prev_idx];
            let dot = prev_q[0] * orientation[0]
                + prev_q[1] * orientation[1]
                + prev_q[2] * orientation[2]
                + prev_q[3] * orientation[3];
            if dot < 0.0 {
                orientation = orientation.map(|c| -c);
            }
            rotated = dot.abs() < 0.999_995;
        }
        let moved = position != self.last;
        let stale = !moved && !rotated && self.count > 0 && f(self.ages[self.oldest as usize % SLOTS]) > 60.0;
        if self.count == 0 || moved || rotated || stale {
            if self.count > 0 {
                let jump = vector_magnitude(Vec3::from(sub(position, self.last)));
                if f(jump) > f(max_jump) {
                    self.next = 0;
                    self.oldest = 0;
                    self.count = 0;
                }
            }
            // If ring is full (e.g. 120–240 Hz within REDEEMED_REACH), evict oldest cleanly
            // instead of overwriting slot `next` while `oldest` still references it!
            if self.count >= RING as i16 {
                self.oldest = self.oldest.wrapping_add(1);
                if self.oldest >= RING as i16 {
                    self.oldest = 0;
                }
                self.count = self.count.saturating_sub(1);
            }
            self.last = position;
            let n = self.next as usize % SLOTS;
            self.ages[n] = 0.0;
            self.positions[n] = position;
            self.orientations[n] = orientation;
            self.next = self.next.wrapping_add(1);
            if self.next >= RING as i16 {
                self.next = 0;
            }
            self.count = self.count.wrapping_add(1);
        }
    }

    /// Ages existing Redeemed trail samples WITHOUT pushing new head samples so an active saber
    /// arc fades out smoothly over `~80 ms` after leaving a cut window instead of hard-wiping to 0
    /// vertices in 1 frame. Clears the ring once `count <= 1` or the newest sample reaches 80 ms.
    pub fn decay_redeemed(&mut self, dt: f32, max_age: f32) {
        if self.count == 0 || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        const DECAY_FADEOUT_S: f32 = 0.080;
        let step_dt = dt.clamp(1e-4, 0.1);
        let mut slot = self.oldest;
        let mut dropped: i16 = 0;
        let mut i: i16 = 0;
        while i < self.count {
            let s = slot as usize % SLOTS;
            self.ages[s] = (f(self.ages[s]) + f(step_dt)) as f32;
            if max_age < self.ages[s] {
                dropped = dropped.wrapping_add(1);
                self.oldest = self.oldest.wrapping_add(1);
                if self.oldest >= RING as i16 {
                    self.oldest = 0;
                }
            }
            slot = slot.wrapping_add(1);
            if slot >= RING as i16 {
                slot = 0;
            }
            i += 1;
        }
        self.count = self.count.saturating_sub(dropped);
        let newest_age = if self.count > 0 {
            let cur = ring_back(self.next, 1) as usize % SLOTS;
            self.ages[cur]
        } else {
            DECAY_FADEOUT_S
        };
        if self.count <= 1 || newest_age >= DECAY_FADEOUT_S {
            self.next = 0;
            self.oldest = 0;
            self.count = 0;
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

/// Catmull-Rom cubic interpolation between `p1` and `p2` using neighbors `p0`, `p3`.
#[inline]
fn catmull_rom_vec3(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// Sleek Redeemed lightsaber motion-trail vertex stream: renders the crisp live 2-strip ignited
/// plasma blade PLUS a Catmull-Rom spline-smoothed, angle-capped, backward-only gossamer crescent
/// ribbon whose UV tapers smoothly from the translucent colored plasma halo toward the pure
/// transparent texture edge (`uv(i+4)`), eliminating straight-edged wedges, stair-stepped shards,
/// and 360° flip bowtie explosions!
pub fn draw_redeemed(trail: &Trail, mesh: &Mesh, now: &World) -> Vec<Gl> {
    draw_redeemed_scaled(trail, mesh, now, 1.0)
}

/// Same as [`draw_redeemed`] while honoring a non-unit weapon `world_scale` (`appearance.2da`
/// `weaponscale`, e.g. `0.85` on female models) so trail vertices transformed by `inst.world[node]`
/// stay 100% flush with the hilt emitter and blade tip on every character scale.
pub fn draw_redeemed_scaled(trail: &Trail, mesh: &Mesh, now: &World, world_scale: f32) -> Vec<Gl> {
    if mesh.positions.len() < VERTICES || mesh.uvs.len() < VERTICES || mesh.normals.len() < VERTICES {
        return Vec::new();
    }
    let world_scale = if world_scale.is_finite() && world_scale > 1e-4 { world_scale } else { 1.0 };
    let inv_world_scale = 1.0 / world_scale;
    let mut out = Vec::new();
    let v = |i: usize| mesh.positions[i];
    let uv = |i: usize| mesh.uvs[i];
    let lerp_uv = |a: [f32; 2], b: [f32; 2], t: f32| -> [f32; 2] {
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };

    // 1. Always render the crisp, vivid live ignited blade (white-hot core + colored plasma halo!).
    let put_live = |out: &mut Vec<Gl>, i: usize| {
        out.push(Gl::TexCoord(uv(i)));
        let p = v(i);
        out.push(Gl::Vertex([p[0], p[1], p[2], 1.0]));
    };
    out.push(Gl::Begin(GL_QUAD_STRIP));
    for k in 0..4 {
        put_live(&mut out, k);
        put_live(&mut out, k + 4);
    }
    out.push(Gl::End);
    out.push(Gl::Begin(GL_QUAD_STRIP));
    for k in SECOND..SECOND + 4 {
        put_live(&mut out, k + 4);
        put_live(&mut out, k);
    }
    out.push(Gl::End);

    if trail.count <= 1 {
        return out;
    }

    // 2. Collect chronological world-space blade centerline samples (newest -> oldest) within
    //    `DRAW_REACH` (105 ms), capped by `MAX_ARC_RAD` (~80 deg) & `MAX_TIP_SPAN` (1.72 m) so
    //    fast slashes paint sleek curved scimitar plasma crescents without sharp polygonal wedges!
    const DRAW_REACH: f32 = 0.155;
    const MAX_ARC_RAD: f32 = 2.18; // ~125 deg curved cyclone halo span (blazing 360-deg spin vortex!)
    const MAX_TIP_SPAN: f32 = 2.85;
    const SUB_STRIPS: usize = 20;

    let v_root = Vec3::from(v(SECOND)) * world_scale;
    let v_tip = Vec3::from(v(SECOND + 3)) * world_scale;
    let blade_len = (v_tip - v_root).length().max(0.05);
    let mut frac_along = [0.0f32; 4];
    for k in 0..4 {
        frac_along[k] = ((Vec3::from(v(SECOND + k)) * world_scale - v_root).length() / blade_len).clamp(0.0, 1.0);
    }

    let sample_blade_world = |slot_idx: usize| -> (Vec3, Vec3, [f32; 3], [f32; 4]) {
        let p = trail.positions[slot_idx];
        let q = trail.orientations[slot_idx];
        let hilt = Vec3::from(add(rotate(q, scale(v(SECOND), world_scale)), p));
        let tip = Vec3::from(add(rotate(q, scale(v(SECOND + 3), world_scale)), p));
        (hilt, tip, p, q)
    };

    let mut hilts: Vec<Vec3> = Vec::with_capacity(8);
    let mut tips: Vec<Vec3> = Vec::with_capacity(8);
    let mut ages: Vec<f32> = Vec::with_capacity(8);
    let mut raw_pos: Vec<[f32; 3]> = Vec::with_capacity(8);
    let mut raw_ori: Vec<[f32; 4]> = Vec::with_capacity(8);

    let mut cur = ring_back(trail.next, 1);
    let base_age = trail.ages[cur as usize % SLOTS];
    const DECAY_FADEOUT_S: f32 = 0.080;
    let head_fade = (base_age / DECAY_FADEOUT_S).clamp(0.0, 1.0);
    if head_fade >= 0.995 {
        return out;
    }
    for j in 0..i32::from(trail.count) {
        let slot = cur as usize % SLOTS;
        let rel_age = (trail.ages[slot] - base_age).max(0.0);
        let (h, t, p, q) = sample_blade_world(slot);
        hilts.push(h);
        tips.push(t);
        ages.push(rel_age);
        raw_pos.push(p);
        raw_ori.push(q);
        if j >= 1 && rel_age >= DRAW_REACH {
            break;
        }
        cur = ring_back(cur, 1);
    }
    if hilts.len() < 2 {
        return out;
    }

    // Instantaneous blade-tip speed gate: suppress trails completely when the blade is stationary
    // or moving slowly (e.g. windup pauses, slow recovery lifts, or hitstop holds) so phantom
    // vertical ribbons and lingering triangular wedges NEVER hang in mid-air!
    let dt_recent = (ages[1] - ages[0]).max(0.004);
    let live_tip_speed_mps = (tips[0] - tips[1]).length() / dt_recent;
    if live_tip_speed_mps < 1.45 {
        return out;
    }

    // Build `SUB_STRIPS + 1` smooth curved blade slices `(hilt_local, tip_local)` in `now` frame,
    // advancing smoothly along the spline while honoring BOTH time reach AND angular/span caps!
    let world_to_local = |wp: Vec3| -> [f32; 3] {
        let rel = scale(sub(wp.to_array(), now.position), inv_world_scale);
        let [w, x, y, z] = now.orientation;
        rotate([(f(w) * -1.0) as f32, x, y, z], rel)
    };

    let total_age = ages.last().copied().unwrap_or(0.0).min(DRAW_REACH);
    if total_age <= 1e-5 {
        return out;
    }

    // Sample smooth Catmull-Rom curve (for >= 3 samples) or exact slerp arc (for 2 samples).
    let eval_curve = |target_age: f32| -> (Vec3, Vec3) {
        let n = ages.len();
        let mut seg = 0usize;
        while seg + 2 < n && ages[seg + 1] < target_age {
            seg += 1;
        }
        let a0 = ages[seg];
        let a1 = ages[seg + 1];
        let u = if (a1 - a0).abs() > 1e-6 {
            ((target_age - a0) / (a1 - a0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if n == 2 {
            // Exact circular quaternion slerp + linear hilt gives a true curved arc for 2 samples!
            let p_lerp = add(scale(raw_pos[0], 1.0 - u), scale(raw_pos[1], u));
            let q_slerp = slerp(raw_ori[0], raw_ori[1], u);
            let h = Vec3::from(add(rotate(q_slerp, scale(v(SECOND), world_scale)), p_lerp));
            let t = Vec3::from(add(rotate(q_slerp, scale(v(SECOND + 3), world_scale)), p_lerp));
            (h, t)
        } else {
            let i0 = seg.saturating_sub(1);
            let i1 = seg;
            let i2 = (seg + 1).min(n - 1);
            let i3 = (seg + 2).min(n - 1);
            let h = catmull_rom_vec3(hilts[i0], hilts[i1], hilts[i2], hilts[i3], u);
            let t_raw = catmull_rom_vec3(tips[i0], tips[i1], tips[i2], tips[i3], u);
            let dir = (t_raw - h).normalize_or_zero();
            let t = if dir.length_squared() > 1e-6 { h + dir * blade_len } else { t_raw };
            (h, t)
        }
    };

    let mut slices_h: Vec<[f32; 3]> = Vec::with_capacity(SUB_STRIPS + 1);
    let mut slices_t: Vec<[f32; 3]> = Vec::with_capacity(SUB_STRIPS + 1);
    let mut slices_fade: Vec<f32> = Vec::with_capacity(SUB_STRIPS + 1);

    let (h0, t0) = (hilts[0], tips[0]);
    let mut prev_dir = (t0 - h0).normalize_or_zero();
    let mut prev_tip = t0;
    let mut cum_rad = 0.0f32;
    let mut cum_span = 0.0f32;

    slices_h.push(world_to_local(h0));
    slices_t.push(world_to_local(t0));
    slices_fade.push(0.0);

    for step in 1..=SUB_STRIPS {
        let time_frac = (step as f32) / (SUB_STRIPS as f32);
        let sample_age = total_age * time_frac;
        let (h, t) = eval_curve(sample_age);
        let cur_dir = (t - h).normalize_or_zero();
        let d_rad = prev_dir.dot(cur_dir).clamp(-1.0, 1.0).acos();
        let d_span = (t - prev_tip).length();
        cum_rad += d_rad;
        cum_span += d_span;
        prev_dir = cur_dir;
        prev_tip = t;

        let arc_frac = (cum_rad / MAX_ARC_RAD).clamp(0.0, 1.0);
        let span_frac = (cum_span / MAX_TIP_SPAN).clamp(0.0, 1.0);
        let eff_frac = time_frac.max(arc_frac).max(span_frac);

        slices_h.push(world_to_local(h));
        slices_t.push(world_to_local(t));
        slices_fade.push(eff_frac);
        if eff_frac >= 0.999 {
            break;
        }
    }

    if slices_h.len() < 2 || cum_span < 0.055 {
        return out;
    }

    // Emit sleek, translucent curved scimitar plasma crescents readable at 10–15 m gameplay scale:
    // - Combined `cum_span` + instantaneous `live_tip_speed_mps` gate fades slow coils to gossamer
    //   transparency while fast slashes blaze cleanly behind the core and taper smoothly to 0 alpha
    //   (no sharp polygonal wedge corners on rapid pivots!).
    let span_t = ((cum_span - 0.035) / 0.125).clamp(0.0, 1.0);
    let vel_t = ((live_tip_speed_mps - 1.45) / 3.4).clamp(0.0, 1.0);
    let speed_t = (span_t * vel_t).clamp(0.0, 1.0);
    let base_t_start = 0.62 - 0.44 * speed_t;
    // Smoothly dissolve decaying follow-through ribbons (`base_age > 0`) into pure transparency.
    let t_start = base_t_start + (0.992 - base_t_start) * head_fade;
    let t_span = (0.992 - t_start).max(0.05);
    let uv_for = |tail_frac: f32, k: usize| -> f32 {
        let s_frac = frac_along[k];
        let hilt_soft = (1.0 - s_frac) * 0.14;
        // Smooth concave taper pulls the older trailing edge gently into pure transparency so
        // rapid reversals read as silky curved arcs rather than hard-cornered blue triangles.
        let shaped = tail_frac.powf(0.88);
        (t_start + t_span * shaped + hilt_soft * (0.28 + 0.72 * tail_frac)).clamp(t_start, 0.992)
    };
    let lerp3 = |a: [f32; 3], b: [f32; 3], s: f32| -> [f32; 3] {
        [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s]
    };

    for s in 0..(slices_h.len() - 1) {
        let f0 = slices_fade[s];
        let f1 = slices_fade[s + 1];
        out.push(Gl::Begin(GL_QUAD_STRIP));
        for k in 0..4 {
            let i = SECOND + k;
            let u_edge = uv(i + 4);
            let u_core = uv(i);
            let pt1 = lerp3(slices_h[s + 1], slices_t[s + 1], frac_along[k]);
            let pt0 = lerp3(slices_h[s], slices_t[s], frac_along[k]);
            out.push(Gl::TexCoord(lerp_uv(u_core, u_edge, uv_for(f1, k))));
            out.push(Gl::Vertex([pt1[0], pt1[1], pt1[2], 1.0]));
            out.push(Gl::TexCoord(lerp_uv(u_core, u_edge, uv_for(f0, k))));
            out.push(Gl::Vertex([pt0[0], pt0[1], pt0[2], 1.0]));
        }
        out.push(Gl::End);
    }
    out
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
    /// Optional lightsaber instances (`[main_hand, off_hand]`) whose motion trails are stepped
    /// manually AFTER a custom `PoseGraph` pose commit (`RedeemedPlaytest`) rather than inside
    /// `Scene::update`. Supports single, dual-wielded, and multi-blade double-bladed sabers.
    pub manual_saber_insts: [Option<usize>; 2],
    /// When `false` (default, 100% authentic Classic/Vanilla KOTOR II parity), `Scene::step_sabers`
    /// renders genuine 12 ms trails via [`SceneSaber::frame`]. When `true` (Redeemed Action combat),
    /// `Scene::step_sabers` renders extended curved crescents via [`SceneSaber::frame_redeemed`].
    pub redeemed_trails: bool,
}

impl Sabers {
    /// Registers the main-hand and optional off-hand lightsaber instances as manually stepped.
    #[inline]
    pub fn set_manual_sabers(&mut self, main: Option<usize>, off: Option<usize>) {
        self.manual_saber_insts = [main, off];
    }

    /// Clears all manually stepped lightsaber instances.
    #[inline]
    pub fn clear_manual_sabers(&mut self) {
        self.manual_saber_insts = [None, None];
    }

    /// Returns `true` if `inst` is managed manually (either main-hand or off-hand).
    #[inline]
    pub fn is_manual_saber(&self, inst: usize) -> bool {
        self.manual_saber_insts[0] == Some(inst) || self.manual_saber_insts[1] == Some(inst)
    }

    /// Enables or disables Redeemed curved saber trails for non-manual blades in `Scene::step_sabers`.
    #[inline]
    pub fn set_redeemed_trails(&mut self, enabled: bool) {
        self.redeemed_trails = enabled;
    }

    /// Whether `Scene::step_sabers` currently uses Redeemed curved saber trails.
    #[inline]
    pub fn redeemed_trails(&self) -> bool {
        self.redeemed_trails
    }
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

    pub fn frame_redeemed(&mut self, dt: f32, position: glam::Vec3, rotation: glam::Quat) {
        self.frame_redeemed_scaled(dt, position, rotation, 1.0);
    }

    pub fn frame_redeemed_scaled(&mut self, dt: f32, position: glam::Vec3, rotation: glam::Quat, world_scale: f32) {
        let now = World { position: position.to_array(), orientation: [rotation.w, rotation.x, rotation.y, rotation.z] };
        self.trail.animate_redeemed(dt, true, &now, REDEEMED_REACH, 2.5);
        let stream = draw_redeemed_scaled(&self.trail, &self.mesh(), &now, world_scale);
        let tris = padded(triangles(&stream));
        if tris != self.vertices {
            self.vertices = tris;
            self.version = self.version.wrapping_add(1);
        }
    }

    /// Smoothly decays an existing Redeemed saber trail without appending new head samples.
    pub fn decay_redeemed(&mut self, dt: f32, position: glam::Vec3, rotation: glam::Quat) {
        self.decay_redeemed_scaled(dt, position, rotation, 1.0);
    }

    pub fn decay_redeemed_scaled(&mut self, dt: f32, position: glam::Vec3, rotation: glam::Quat, world_scale: f32) {
        let now = World { position: position.to_array(), orientation: [rotation.w, rotation.x, rotation.y, rotation.z] };
        self.trail.decay_redeemed(dt, REDEEMED_REACH);
        let stream = if self.trail.count <= 1 {
            draw(&self.trail, &self.mesh(), &now)
        } else {
            draw_redeemed_scaled(&self.trail, &self.mesh(), &now, world_scale)
        };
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
        let use_redeemed = self.sabers.redeemed_trails;
        for i in 0..self.sabers.blades.len() {
            let item = self.sabers.blades[i].item;
            let Some(it) = self.items.get(item) else { continue };
            // Skip player saber(s) managed manually after `commit_player_pose_to_scene` so stale
            // rest-pose matrices in `Scene::update` never corrupt or erase active swing trails.
            if self.sabers.is_manual_saber(it.instance) {
                continue;
            }
            // Never accumulate stale trail samples on hidden/unrendered or orphaned sabers
            // (e.g. hidden arena stand-ins or retired `player_redraw` weapons).
            if self.instance_effectively_hidden(it.instance) {
                continue;
            }
            if trace() && last.is_none() {
                let model = self.instances.get(it.instance).map_or("", |inst| inst.placed.model.as_str());
                println!("saber: item {item} is {} of instance {} ({model})", it.name, it.instance);
            }
            let (position, rotation) = self.unscaled_world(it.instance, it.node);
            let item_scale = self.saber_item_scale(it.instance);
            if use_redeemed {
                self.sabers.blades[i].frame_redeemed_scaled(dt, position, rotation, item_scale);
            } else {
                self.sabers.blades[i].frame(dt, position, rotation);
            }
        }
    }

    /// Steps motion trails for every blade draw item belonging to `saber_inst` using its
    /// freshly committed live world transforms (called after `commit_player_pose_to_scene`).
    pub fn step_saber_instance(&mut self, saber_inst: usize, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let item_scale = self.saber_item_scale(saber_inst);
        for i in 0..self.sabers.blades.len() {
            let item = self.sabers.blades[i].item;
            let Some(it) = self.items.get(item) else { continue };
            if it.instance != saber_inst {
                continue;
            }
            let (position, rotation) = self.unscaled_world(it.instance, it.node);
            self.sabers.blades[i].frame_redeemed_scaled(dt, position, rotation, item_scale);
        }
    }

    /// Smoothly fades out active motion trails on `saber_inst` without pushing new head samples.
    pub fn decay_saber_instance(&mut self, saber_inst: usize, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let item_scale = self.saber_item_scale(saber_inst);
        for i in 0..self.sabers.blades.len() {
            let item = self.sabers.blades[i].item;
            let Some(it) = self.items.get(item) else { continue };
            if it.instance != saber_inst {
                continue;
            }
            let (position, rotation) = self.unscaled_world(it.instance, it.node);
            self.sabers.blades[i].decay_redeemed_scaled(dt, position, rotation, item_scale);
        }
    }

    #[inline]
    fn saber_item_scale(&self, instance: usize) -> f32 {
        self.instances
            .get(instance)
            .map_or(1.0, |i| if i.scale.is_finite() && i.scale > 1e-4 { i.scale } else { 1.0 })
    }

    /// Smoothly decays motion trails for both `[main_hand, off_hand]` lightsaber instances.
    pub fn decay_saber_instances(&mut self, insts: [Option<usize>; 2], dt: f32) {
        if let Some(main) = insts[0] {
            self.decay_saber_instance(main, dt);
        }
        if let Some(off) = insts[1]
            && Some(off) != insts[0]
        {
            self.decay_saber_instance(off, dt);
        }
    }

    /// Steps motion trails for both `[main_hand, off_hand]` lightsaber instances (deduplicating if
    /// identical). Every blade draw item on each instance — including both upper `+Z` and lower
    /// `-Z` blades on a double-bladed saberstaff — updates its curved trail independently.
    pub fn step_saber_instances(&mut self, insts: [Option<usize>; 2], dt: f32) {
        if let Some(main) = insts[0] {
            self.step_saber_instance(main, dt);
        }
        if let Some(off) = insts[1]
            && Some(off) != insts[0]
        {
            self.step_saber_instance(off, dt);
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

    /// Whether `instance` owns any lightsaber blade draw items (single, short, or double-bladed).
    /// Used by `gpu.rs` so companion static crossed blade planes (`plane240/241`, `plane245/246`,
    /// `plane270/272/274/276`) also render two-sided without backface thinning at oblique angles.
    pub fn is_saber_instance(&self, instance: usize) -> bool {
        self.sabers
            .blades
            .iter()
            .any(|b| self.items.get(b.item).is_some_and(|it| it.instance == instance))
    }

    /// The vertices (position, uv) of the blade item `index` in its node's space, and how many
    /// times they changed.
    pub fn saber_vertices(&self, index: usize) -> Option<(u32, &[([f32; 3], [f32; 2])])> {
        self.sabers.blades.iter().find(|b| b.item == index).map(|b| (b.version, b.vertices.as_slice()))
    }
}

#[cfg(test)]
mod redeemed_trail_tests {
    use super::*;

    #[test]
    fn redeemed_trail_retains_multi_frame_curved_history_at_30fps() {
        let mut positions = vec![[0.0f32; 3]; VERTICES];
        let mut uvs = vec![[0.0f32; 2]; VERTICES];
        let normals = vec![[0.0f32, 0.0, 1.0]; VERTICES];
        for k in 0..4 {
            let z = (k as f32) * 0.35;
            positions[k] = [0.0, 0.0, z];
            positions[k + 4] = [0.04, 0.0, z];
            uvs[k] = [0.5, k as f32 / 3.0];
            uvs[k + 4] = [1.0, k as f32 / 3.0];
            positions[SECOND + k] = [0.0, 0.0, z];
            positions[SECOND + k + 4] = [-0.04, 0.0, z];
            uvs[SECOND + k] = [0.5, k as f32 / 3.0];
            uvs[SECOND + k + 4] = [0.0, k as f32 / 3.0];
        }
        let mesh = Mesh { positions: &positions, uvs: &uvs, normals: &normals };
        let mut trail = Trail::default();
        let mut last_world = World { position: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] };
        // Simulate 4 frames of a curved 60 fps lightsaber slash (~66 ms < REDEEMED_REACH 210 ms).
        for step in 0..4 {
            let ang = (step as f32) * 0.24;
            let q = glam::Quat::from_rotation_x(ang);
            last_world = World {
                position: [0.10 * ang.sin(), 0.14 * ang, 1.1],
                orientation: [q.w, q.x, q.y, q.z],
            };
            trail.animate_with_reach(1.0 / 60.0, true, &last_world, REDEEMED_REACH, 2.5);
        }
        assert!(
            trail.count >= 4,
            "Redeemed trail must keep multi-frame history within REDEEMED_REACH (got count={})",
            trail.count
        );
        let stream = draw_redeemed(&trail, &mesh, &last_world);
        let strips = stream.iter().filter(|g| matches!(g, Gl::Begin(_))).count();
        assert!(strips >= 10, "expected sweeping multi-strip curved crescent, got {strips} strips");
        let tris = triangles(&stream);
        assert!(tris.len() <= CAPACITY, "ribbon vertices {} must fit inside CAPACITY {}", tris.len(), CAPACITY);

        // Verify fast 180-deg aerial flip is cleanly capped by MAX_ARC_RAD (no oversized bowtie explosion!).
        let mut fast_trail = Trail::default();
        let mut fw = last_world;
        for step in 0..4 {
            let ang = (step as f32) * 1.1; // 190 deg across 3 frames!
            let q = glam::Quat::from_rotation_x(ang);
            fw = World { position: [0.0, 0.25 * step as f32, 1.6], orientation: [q.w, q.x, q.y, q.z] };
            fast_trail.animate_with_reach(1.0 / 30.0, true, &fw, REDEEMED_REACH, 2.5);
        }
        let fast_stream = draw_redeemed(&fast_trail, &mesh, &fw);
        let fast_strips = fast_stream.iter().filter(|g| matches!(g, Gl::Begin(_))).count();
        assert!(fast_strips >= 4 && fast_strips <= 16, "capped fast-flip crescent must stay sleek (got {fast_strips})");
    }

    #[test]
    fn manual_saber_insts_tracks_dual_sabers_independently() {
        let mut sabers = Sabers::default();
        assert!(!sabers.is_manual_saber(4));
        assert!(!sabers.is_manual_saber(7));

        sabers.set_manual_sabers(Some(4), Some(7));
        assert!(sabers.is_manual_saber(4));
        assert!(sabers.is_manual_saber(7));
        assert!(!sabers.is_manual_saber(5));

        sabers.set_manual_sabers(Some(4), None);
        assert!(sabers.is_manual_saber(4));
        assert!(!sabers.is_manual_saber(7));

        sabers.clear_manual_sabers();
        assert!(!sabers.is_manual_saber(4));
        assert!(!sabers.is_manual_saber(7));
    }

    #[test]
    fn animate_redeemed_tracks_pure_rotations_high_fps_and_180deg_lower_staff_blade() {
        let mut positions = vec![[0.0f32; 3]; VERTICES];
        let mut uvs = vec![[0.0f32; 2]; VERTICES];
        let normals = vec![[0.0f32, 0.0, 1.0]; VERTICES];
        for k in 0..4 {
            let z = -0.043 + (k as f32) * 0.341;
            positions[k] = [0.0, 0.0, z];
            positions[k + 4] = [0.10, 0.0, z];
            uvs[k] = [0.5, k as f32 / 3.0];
            uvs[k + 4] = [1.0, k as f32 / 3.0];
            positions[SECOND + k] = [0.0, 0.0, z];
            positions[SECOND + k + 4] = [-0.10, 0.0, z];
            uvs[SECOND + k] = [0.5, k as f32 / 3.0];
            uvs[SECOND + k + 4] = [0.0, k as f32 / 3.0];
        }
        let mesh = Mesh { positions: &positions, uvs: &uvs, normals: &normals };

        // 1. Pure rotation around a stationary hilt (zero translation!) still records trail samples!
        let mut rot_trail = Trail::default();
        let lower_staff_base = glam::Quat::from_xyzw(-0.92387974, -0.38268292, 0.0, 1.2675908e-6).normalize();
        let mut last = World { position: [326.28, 200.39, 1.15], orientation: [1.0, 0.0, 0.0, 0.0] };
        for step in 0..6 {
            let q = glam::Quat::from_rotation_x(step as f32 * 0.22) * lower_staff_base;
            // Deliberately alternate quaternion sign to simulate Mat4 decomposition sign flips!
            let q = if step % 2 == 1 { -q } else { q };
            last = World { position: [326.28, 200.39, 1.15], orientation: [q.w, q.x, q.y, q.z] };
            rot_trail.animate_redeemed(1.0 / 30.0, true, &last, REDEEMED_REACH, 2.5);
        }
        assert!(rot_trail.count >= 5, "pure rotation must record samples, got count={}", rot_trail.count);
        let stream = draw_redeemed(&rot_trail, &mesh, &last);
        let tris = triangles(&stream);
        assert!(tris.len() > 36 && tris.len() <= CAPACITY, "180deg lower blade trail tris={}", tris.len());
        assert!(tris.iter().all(|(p, uv)| p.iter().all(|c| c.is_finite()) && uv.iter().all(|c| c.is_finite())));

        // 2. High-FPS (144 Hz -> >20 samples inside REDEEMED_REACH) cleanly evicts oldest without corruption!
        let mut hi_trail = Trail::default();
        let mut hi_last = None;
        for step in 0..32 {
            let ang = step as f32 * 0.05;
            let q = glam::Quat::from_rotation_y(ang);
            let w = World { position: [0.0, 0.02 * step as f32, 1.2], orientation: [q.w, q.x, q.y, q.z] };
            hi_trail.animate_redeemed(1.0 / 144.0, true, &w, REDEEMED_REACH, 2.5);
            hi_last = Some(w);
        }
        assert!(hi_trail.count as usize <= RING, "ring count {} must never exceed RING", hi_trail.count);
        assert!(hi_trail.count >= 15, "high-FPS ring should retain dense history, got {}", hi_trail.count);
        let newest_slot = ring_back(hi_trail.next, 1) as usize % SLOTS;
        assert_eq!(hi_trail.ages[newest_slot], 0.0, "newest slot must have age 0.0");
        assert!(hi_trail.ages[hi_trail.oldest as usize % SLOTS] > 0.05, "oldest slot must not be overwritten by newest");
        let hi_tris = triangles(&draw_redeemed(&hi_trail, &mesh, &hi_last.unwrap()));
        assert!(hi_tris.len() > 36 && hi_tris.len() <= CAPACITY);
    }

    #[test]
    fn classic_trails_default_off_zero_dt_noop_and_smooth_decay() {
        // 1. Default `Sabers` uses Classic 12 ms trails (`redeemed_trails == false`).
        let mut sabers = Sabers::default();
        assert!(!sabers.redeemed_trails());
        sabers.set_redeemed_trails(true);
        assert!(sabers.redeemed_trails());
        sabers.set_redeemed_trails(false);
        assert!(!sabers.redeemed_trails());

        // 2. `animate_redeemed` returns early on `dt <= 0.0` or non-finite `dt` without mutating the ring.
        let mut trail = Trail::default();
        let w0 = World { position: [0.0, 0.0, 1.0], orientation: [1.0, 0.0, 0.0, 0.0] };
        let w1 = World { position: [0.2, 0.0, 1.0], orientation: [1.0, 0.0, 0.0, 0.0] };
        trail.animate_redeemed(0.0, true, &w0, REDEEMED_REACH, 2.5);
        assert_eq!(trail.count, 0, "dt == 0.0 must be a complete no-op");
        trail.animate_redeemed(-0.016, true, &w0, REDEEMED_REACH, 2.5);
        assert_eq!(trail.count, 0, "negative dt must be a complete no-op");
        trail.animate_redeemed(f32::NAN, true, &w0, REDEEMED_REACH, 2.5);
        assert_eq!(trail.count, 0, "NaN dt must be a complete no-op");
        trail.animate_redeemed(1.0 / 60.0, true, &w0, REDEEMED_REACH, 2.5);
        assert_eq!(trail.count, 1);
        trail.animate_redeemed(0.0, true, &w1, REDEEMED_REACH, 2.5);
        assert_eq!(trail.count, 1, "dt == 0.0 after seeding must NOT push or age samples");

        // 3. Classic `SceneSaber::frame` vs Redeemed `SceneSaber::frame_redeemed` + `decay_redeemed`:
        let mut positions = vec![[0.0f32; 3]; VERTICES];
        let mut uvs = vec![[0.0f32; 2]; VERTICES];
        let normals = vec![[0.0f32, 0.0, 1.0]; VERTICES];
        for k in 0..4 {
            let z = (k as f32) * 0.35;
            positions[k] = [0.0, 0.0, z];
            positions[k + 4] = [0.04, 0.0, z];
            uvs[k] = [0.5, k as f32 / 3.0];
            uvs[k + 4] = [1.0, k as f32 / 3.0];
            positions[SECOND + k] = [0.0, 0.0, z];
            positions[SECOND + k + 4] = [-0.04, 0.0, z];
            uvs[SECOND + k] = [0.5, k as f32 / 3.0];
            uvs[SECOND + k + 4] = [0.0, k as f32 / 3.0];
        }
        let fake_mdl = tsl_formats::mdl::Lightsaber { positions, uvs, normals };
        let mut classic = SceneSaber::new(0, &fake_mdl).unwrap();
        let mut redeemed = SceneSaber::new(1, &fake_mdl).unwrap();

        // Slow 0.8 m/s linear sweep (below Redeemed's 1.45 m/s tip-speed gate, well within Classic's 12 ms trail):
        for step in 0..4 {
            let p = glam::Vec3::new(0.008 * step as f32, 0.0, 1.0);
            classic.frame(0.010, p, glam::Quat::IDENTITY);
            redeemed.frame_redeemed(0.010, p, glam::Quat::IDENTITY);
        }
        // Classic `frame` retains samples strictly inside 12 ms REACH (drops ages > 0.012s).
        assert!(classic.trail.count <= 2, "Classic 12ms trail should evict >12ms samples, got {}", classic.trail.count);
        // Redeemed `frame_redeemed` retains all 4 samples inside REDEEMED_REACH (175ms).
        assert_eq!(redeemed.trail.count, 4);

        // Fast slash followed by `decay_redeemed`: ribbon stays alive for first ~40 ms, then dissolves by ~90 ms!
        let mut fast = SceneSaber::new(2, &fake_mdl).unwrap();
        for step in 0..4 {
            let ang = step as f32 * 0.25;
            let q = glam::Quat::from_rotation_x(ang);
            fast.frame_redeemed(1.0 / 60.0, glam::Vec3::new(0.0, 0.12 * ang, 1.1), q);
        }
        assert!(fast.trail.count >= 4);
        fast.decay_redeemed(0.030, glam::Vec3::new(0.0, 0.10, 1.1), glam::Quat::from_rotation_x(0.75));
        assert!(fast.trail.count >= 2, "mid-decay (30 ms) ribbon should still fade out smoothly");
        fast.decay_redeemed(0.060, glam::Vec3::new(0.0, 0.10, 1.1), glam::Quat::from_rotation_x(0.75));
        assert_eq!(fast.trail.count, 0, "after 90 ms decay, trail ring must clear cleanly to 0");
    }

    #[test]
    fn draw_redeemed_scaled_keeps_trail_root_flush_with_hilt_for_non_unit_weaponscale() {
        let mut positions = vec![[0.0f32; 3]; VERTICES];
        let mut uvs = vec![[0.0f32; 2]; VERTICES];
        let normals = vec![[0.0f32, 0.0, 1.0]; VERTICES];
        for k in 0..4 {
            let z = 0.08 + (k as f32) * 0.34;
            positions[k] = [0.0, 0.0, z];
            positions[k + 4] = [0.04, 0.0, z];
            uvs[k] = [0.5, k as f32 / 3.0];
            uvs[k + 4] = [1.0, k as f32 / 3.0];
            positions[SECOND + k] = [0.0, 0.0, z];
            positions[SECOND + k + 4] = [-0.04, 0.0, z];
            uvs[SECOND + k] = [0.5, k as f32 / 3.0];
            uvs[SECOND + k + 4] = [0.0, k as f32 / 3.0];
        }
        let mesh = Mesh { positions: &positions, uvs: &uvs, normals: &normals };
        for weapon_scale in [0.85_f32, 1.25_f32] {
            let mut trail = Trail::default();
            let mut last_pos = glam::Vec3::ZERO;
            let mut last_rot = glam::Quat::IDENTITY;
            let mut last_world = World { position: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] };
            for step in 0..4 {
                let ang = (step as f32) * 0.25;
                last_rot = glam::Quat::from_rotation_x(ang);
                last_pos = glam::Vec3::new(0.12 * ang.sin(), 0.16 * ang, 1.15);
                last_world = World {
                    position: last_pos.to_array(),
                    orientation: [last_rot.w, last_rot.x, last_rot.y, last_rot.z],
                };
                trail.animate_redeemed(1.0 / 60.0, true, &last_world, REDEEMED_REACH, 2.5);
            }
            let stream = draw_redeemed_scaled(&trail, &mesh, &last_world, weapon_scale);
            let tris = triangles(&stream);
            assert!(tris.len() > 36, "expected live blade (36) + scaled trail ribbon");
            // First emitted trail quad's `pt0` (vertex index 37 in quad strip order: pt1, pt0, ...)
            // corresponds to slice 0 (`now`) at `k = 0` (the hilt emitter root).
            let trail_root_local = glam::Vec3::from(tris[37].0);
            let gpu_world = glam::Mat4::from_scale_rotation_translation(
                glam::Vec3::splat(weapon_scale),
                last_rot,
                last_pos,
            );
            let actual_world = gpu_world.transform_point3(trail_root_local);
            let expected_world = gpu_world.transform_point3(glam::Vec3::from(positions[SECOND]));
            assert!(
                actual_world.distance(expected_world) < 1e-4,
                "weaponscale={weapon_scale}: trail root {actual_world:?} drifted from hilt emitter {expected_world:?}"
            );
        }
    }
}
