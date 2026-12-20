// The transcriptions keep the game's `* -1.0`, its compare order and its separate clamps (they
// decide what a NaN or a signed zero gives).
#![allow(clippy::neg_multiply, clippy::neg_cmp_op_on_partial_ord, clippy::manual_clamp)]

use glam::{Quat, Vec3};

use super::x87::{Q4, V3, add, dot, from_quat, normalize, rotate_unless_identity, scale, sub, to_quat, turn_since, w};
use super::{Emitter, Placement, flag, key};
use crate::grass::MsvcRand;

const SHORTCUT: bool = true;
const GRAVITY: f64 = -9.810_000_419_616_7;
const LIFT: f32 = 0.02;
const P2P_PUSH: f32 = 0.005;

/// What the moves ask of the scene beyond the emitter.
pub trait MoveScene {
    /// Scene virtual method: the wind at
    /// `at` scaled by `dt`.
    fn wind(&self, at: V3, dt: f32) -> V3;
    /// Scene virtual method with the emitter's CHitInfo (
    /// cleared first): the segment `from`–`to`; on a hit, the point it writes over the
    /// particle's position and the hit's normal. `chunk` is the particle (by
    /// index) whose chunk Gob the hit info ignores, for a chunk emitter.
    fn trace(&self, from: V3, to: V3, chunk: Option<usize>) -> Option<(V3, V3)>;
    fn camera(&self) -> V3;
}

/// The scene's WindManager alone: its wind, no hits, the camera at the origin.
impl MoveScene for crate::wind::Wind {
    fn wind(&self, at: V3, dt: f32) -> V3 {
        self.at_point(at, dt)
    }

    fn trace(&self, _from: V3, _to: V3, _chunk: Option<usize>) -> Option<(V3, V3)> {
        None
    }

    fn camera(&self) -> V3 {
        [0.0; 3]
    }
}

/// redemption scene for the moves: its WindManager, the rooms' walkmesh triangles for the
/// bounce's segment test (the rooms' walkmeshes are what Scene::virtual method tests first; the
/// emitter's CHitInfo(1, 0xbfffffff, 0) and the Gobs it may also test are
/// ren-hit-camera-behaviors' to check) and the camera.
pub struct Surroundings<'a> {
    pub wind: &'a crate::wind::Wind,
    pub rooms: &'a [crate::flares::Occluder],
    pub camera: V3,
}

impl MoveScene for Surroundings<'_> {
    fn wind(&self, at: V3, dt: f32) -> V3 {
        self.wind.at_point(at, dt)
    }

    /// The nearest crossing, from its front, of a room walkmesh triangle (gobhits.rs's
    /// on each), and that triangle's normal.
    fn trace(&self, from: V3, to: V3, _chunk: Option<usize>) -> Option<(V3, V3)> {
        let (a, b) = (Vec3::from(from), Vec3::from(to));
        let (lo, hi) = (a.min(b), a.max(b));
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        for room in self.rooms.iter().filter(|o| !(o.max.cmplt(lo).any() || o.min.cmpgt(hi).any())) {
            for t in &room.triangles {
                let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                if normal == Vec3::ZERO {
                    continue;
                }
                if let Some(p) = crate::gobhits::cross_face(*t, normal, -normal.dot(t[0]), a, b) {
                    let d = p.distance_squared(a);
                    if best.is_none_or(|(bd, _, _)| d < bd) {
                        best = Some((d, p, normal));
                    }
                }
            }
        }
        best.map(|(_, p, n)| (p.to_array(), n.to_array()))
    }

    fn camera(&self) -> V3 {
        self.camera
    }
}

/// The emitter's transforms for a move, as the engine holds them (w, x, y, z quaternions).
struct Frame {
    pos: V3,
    quat: Q4,
    prev_pos: V3,
    prev_quat: Q4,
    last_pos: V3,
    last_quat: Q4,
    z_axis: V3,
}

fn v3(v: Vec3) -> V3 {
    v.to_array()
}

impl Emitter {
    fn frame(&self) -> Frame {
        Frame {
            pos: v3(self.pos),
            quat: from_quat(self.quat),
            prev_pos: v3(self.prev_pos),
            prev_quat: from_quat(self.prev_quat),
            last_pos: v3(self.last_pos),
            last_quat: from_quat(self.last_quat),
            z_axis: v3(self.axes[2]),
        }
    }

    fn set_last(&mut self, pos: V3, quat: Q4) {
        self.last_pos = Vec3::from(pos);
        self.last_quat = to_quat(quat);
    }

    pub fn move_func(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand) {
        if !self.def.has(flag::P2P) {
            self.move_free(at, dt);
        } else if let Some(target) = at.target {
            if self.def.has(flag::P2P_SEL) {
                self.move_bezier(at, target, dt, rand);
            } else {
                self.move_p2p(at, target, dt, rand);
            }
        }
    }

    /// The "inherit" carry both p2p and free moves start with: the particle's offset from the
    /// emitter's old position and its velocity turned by the emitter's turn since last frame
    /// (`turn_since`, built twice from the same fields), the offset added to the new position.
    fn inherit_carry(f: &Frame, pos: V3, vel: &mut V3) -> V3 {
        let r = turn_since(f.prev_quat, f.quat);
        let rel = rotate_unless_identity(SHORTCUT, r, sub(pos, f.prev_pos));
        *vel = rotate_unless_identity(SHORTCUT, r, *vel);
        [rel[0] + f.pos[0], rel[1] + f.pos[1], rel[2] + f.pos[2]]
    }

    /// The step every move ends with: the inherited speed along its direction by dt is added
    /// (`(speed × dir) × dt + p`), the z speed falls by mass × -9.81 × dt, and the inherited
    /// speed decays by (1 − dt) (made positive again).
    fn settle(&mut self, i: usize, free: V3, dt: f32) {
        let mass = self.v(key::MASS);
        let p = &mut self.particles[i];
        let carried = scale(dt, scale(p.inherit_speed, v3(p.inherit_dir)));
        p.pos = Vec3::from(add(free, carried));
        p.vel.z = (((w(mass) * GRAVITY) * w(dt)) + w(p.vel.z)) as f32;
        p.inherit_speed = ((1.0 - w(dt)) * w(p.inherit_speed)) as f32;
        if p.inherit_speed < 0.0 {
            p.inherit_speed = (w(p.inherit_speed) * -1.0) as f32;
        }
    }

    /// The trace's chunk to ignore.
    fn chunk_of(&self, i: usize) -> Option<usize> {
        self.def.chunk.as_ref().map(|_| i)
    }

    /// : the move of an emitter without p2p.
    pub fn move_free(&mut self, at: &Placement<'_>, dt: f32) {
        let f = self.frame();
        let inherit = self.def.has(flag::INHERIT);
        let inherit_local = self.def.has(flag::INHERIT_LOCAL);
        let inherit_part = self.def.has(flag::INHERIT_PART);
        let wind = self.def.has(flag::AFFECTED_BY_WIND);
        let bounce = self.def.has(flag::BOUNCE);
        let count = self.particles.len();
        let gob = at.gob.map(|(p, q)| (v3(p), from_quat(q)));
        let mut blown = [0.0f32; 3];
        for i in 0..count {
            if self.particles[i].stuck {
                continue;
            }
            let p = &mut self.particles[i];
            let old = v3(p.pos);
            let mut vel = v3(p.vel);
            let mut base = if inherit { Self::inherit_carry(&f, old, &mut vel) } else { old };
            p.vel = Vec3::from(vel);
            if inherit_local
                && !inherit
                && let Some((gob_pos, _)) = gob
            {
                let m = sub(gob_pos, f.last_pos);
                base = [base[0] + m[0], base[1] + m[1], base[2] + m[2]];
                p.prev = Vec3::new(p.prev.x + m[0], p.prev.y + m[1], p.prev.z + m[2]);
            }
            if inherit_part {
                let m = sub(f.pos, f.last_pos);
                base = [base[0] + m[0], base[1] + m[1], base[2] + m[2]];
                p.prev = Vec3::new(p.prev.x + m[0], p.prev.y + m[1], p.prev.z + m[2]);
            }
            let moved = add(base, scale(dt, v3(p.vel)));
            self.settle_free(i, moved, dt);
            let p = &mut self.particles[i];
            if wind {
                // Every particle under 50, every sixth above; the rest take the last answer.
                if count < 50 || i % 6 == 0 {
                    blown = at.wind.map_or([0.0; 3], |s| s.wind(base, dt));
                }
                p.pos = Vec3::new(p.pos.x + blown[0], p.pos.y + blown[1], p.pos.z + blown[2]);
            }
            self.fall(i, dt);
            if bounce {
                self.bounce_free(i, old, at, dt);
            }
            if let Some(camera) = self.wrap {
                let p = &mut self.particles[i];
                p.pos = crate::weather::wrap(p.pos, camera);
            }
        }
        if let Some((gob_pos, gob_quat)) = gob.filter(|_| inherit_local) {
            self.set_last(gob_pos, gob_quat);
        } else if inherit_part {
            self.set_last(f.pos, f.quat);
        }
    }

    /// position step: `moved + (speed × dir) × dt`, before the wind.
    fn settle_free(&mut self, i: usize, moved: V3, dt: f32) {
        let p = &mut self.particles[i];
        let carried = scale(dt, scale(p.inherit_speed, v3(p.inherit_dir)));
        p.pos = Vec3::from(add(moved, carried));
    }

    /// The gravity and the inherited speed's decay.
    fn fall(&mut self, i: usize, dt: f32) {
        let mass = self.v(key::MASS);
        let p = &mut self.particles[i];
        p.vel.z = (((w(mass) * GRAVITY) * w(dt)) + w(p.vel.z)) as f32;
        p.inherit_speed = ((1.0 - w(dt)) * w(p.inherit_speed)) as f32;
        if p.inherit_speed < 0.0 {
            p.inherit_speed = (w(p.inherit_speed) * -1.0) as f32;
        }
    }

    /// bounce (bounce mode 1): the segment from where the particle was to where
    /// it is now; on a hit the point becomes its position, the velocity reflects off the normal
    /// at 0.75 (`0.75 (v + d (-2 n))`, d = n · v) and its z part is scaled by bounce_co and by
    /// `0.033 / dt` held within 0.5.. 1 (a bounce_co of 0 stops it). Under a squared speed of
    /// 0.5 it sticks, turned to the surface (RotationArc from +Z to n) and standalone 0.02 off it
    /// (a chunk also by sizeStart).
    fn bounce_free(&mut self, i: usize, old: V3, at: &Placement<'_>, dt: f32) {
        let chunk = self.chunk_of(i);
        let bounce_co = self.v(key::BOUNCE_CO);
        let size_start = self.v(key::SIZE_START);
        let to = v3(self.particles[i].pos);
        let Some((point, n)) = at.wind.and_then(|s| s.trace(old, to, chunk)) else { return };
        let p = &mut self.particles[i];
        p.pos = Vec3::from(point);
        let speed2 = if bounce_co == 0.0 {
            p.vel = Vec3::ZERO;
            0.0f32
        } else {
            let mut k = (0.032_999_999_821_186_066 / w(dt)) as f32;
            if k > 1.0 {
                k = 1.0;
            }
            if k < 0.5 {
                k = 0.5;
            }
            let d = dot(n, v3(p.vel));
            let reflected = scale(0.75, add(v3(p.vel), scale(d, scale(-2.0, n))));
            p.vel = Vec3::from(reflected);
            p.vel.z = ((w(p.vel.z) * w(bounce_co)) * w(k)) as f32;
            let [x, y, z] = v3(p.vel).map(w);
            ((x * x + y * y) + z * z) as f32
        };
        if speed2 < 0.5 {
            self.stick(i, n);
            if self.def.chunk.is_some() {
                let p = &mut self.particles[i];
                let lift = scale(size_start, n);
                p.pos = Vec3::new(p.pos.x + lift[0], p.pos.y + lift[1], p.pos.z + lift[2]);
            }
        }
    }

    /// A particle stopped on a surface: stuck, turned from +Z to the normal, standalone 0.02 off
    /// it, facing along it.
    fn stick(&mut self, i: usize, n: V3) {
        let p = &mut self.particles[i];
        p.stuck = true;
        p.q = to_quat(crate::head_turn::rotation_arc([0.0, 0.0, 1.0], n));
        let lift = scale(LIFT, n);
        p.pos = Vec3::new(p.pos.x + lift[0], p.pos.y + lift[1], p.pos.z + lift[2]);
        p.dir = Vec3::from(n);
    }

    /// The p2p moves' bounce: a chunk's segment runs
    /// on by sizeStart times the step; on a hit the velocity reflects off the normal times
    /// bounce_co and the particle is pushed 0.005 off; under a squared speed of 0.5 it sticks
    /// a chunk is standalone by sizeStart whether it sticks or not.
    fn bounce_p2p(&mut self, i: usize, old: V3, at: &Placement<'_>) {
        let chunk = self.chunk_of(i);
        let bounce_co = self.v(key::BOUNCE_CO);
        let size_start = self.v(key::SIZE_START);
        let pos = v3(self.particles[i].pos);
        let to = if chunk.is_some() { add(pos, scale(size_start, sub(pos, old))) } else { pos };
        let Some((point, n)) = at.wind.and_then(|s| s.trace(old, to, chunk)) else { return };
        let p = &mut self.particles[i];
        p.pos = Vec3::from(point);
        let d = dot(n, v3(p.vel));
        p.vel = Vec3::from(scale(bounce_co, add(v3(p.vel), scale(d, scale(-2.0, n)))));
        let push = scale(P2P_PUSH, n);
        p.pos = Vec3::new(p.pos.x + push[0], p.pos.y + push[1], p.pos.z + push[2]);
        let [x, y, z] = v3(p.vel).map(w);
        let speed2 = ((x * x + y * y) + z * z) as f32;
        if speed2 < 0.5 {
            self.stick(i, n);
        }
        if chunk.is_some() {
            let p = &mut self.particles[i];
            let lift = scale(size_start, n);
            p.pos = Vec3::new(p.pos.x + lift[0], p.pos.y + lift[1], p.pos.z + lift[2]);
        }
    }

    /// The p2p moves' target: the target Gob's world position, jittered once
    /// a frame by targetsize: per axis `rand`, then `± (r % ftol(targetsize × 50)) / 100` (an
    /// odd draw adds), each stored as a float.
    fn target_point(&self, target: (Vec3, Quat), rand: &mut MsvcRand) -> V3 {
        let mut t = v3(target.0);
        let size = self.v(key::TARGETSIZE);
        if size != 0.0 {
            let mut jitter = [0.0f32; 3];
            for j in &mut jitter {
                let r = rand.rand();
                let n = super::x87::ftol(w(size) * 50.0);
                // A range of 0 divides by zero in the engine (#DE): no jitter here.
                let m = if n == 0 { 0 } else { r % n };
                let v = if r & 1 != 0 { m } else { -m };
                *j = (v as f64 / 100.0) as f32;
            }
            t = [t[0] + jitter[0], t[1] + jitter[1], t[2] + jitter[2]];
        }
        t
    }

    /// (p2p with p2p_sel): each particle's free step blended into the cubic Bézier
    /// from the emitter (handle: its z axis × p2p_bezier2) to the target (handle: the target's z
    /// axis × p2p_bezier3) at `t = age / lifeExp` (at most 1), by `pow(t³, combinetime)`. The
    /// wind is asked for every particle; no stuck test, no inherit_local or inherit_part.
    pub fn move_bezier(&mut self, at: &Placement<'_>, target: (Vec3, Quat), dt: f32, rand: &mut MsvcRand) {
        let f = self.frame();
        let inherit = self.def.has(flag::INHERIT);
        let t_point = self.target_point(target, rand);
        let target_z = super::x87::zdir(from_quat(target.1));
        let bounce = self.def.has(flag::BOUNCE);
        let wind = self.def.has(flag::AFFECTED_BY_WIND);
        let (life, b2, b3, combine) = (self.v(key::LIFE_EXP), self.v(key::P2P_BEZIER2), self.v(key::P2P_BEZIER3), self.v(key::COMBINE_TIME));
        for i in 0..self.particles.len() {
            let p = &mut self.particles[i];
            let old = v3(p.pos);
            let mut vel = v3(p.vel);
            let base = if inherit { Self::inherit_carry(&f, old, &mut vel) } else { old };
            p.vel = Vec3::from(vel);
            let mut free = add(base, scale(dt, v3(p.vel)));
            if wind {
                let blown = at.wind.map_or([0.0; 3], |s| s.wind(base, dt));
                free = [free[0] + blown[0], free[1] + blown[1], free[2] + blown[2]];
            }
            let mut t = (w(p.age) / w(life)) as f32;
            if t > 1.0 {
                t = 1.0;
            }
            let s = 1.0 - w(t);
            let w0 = ((s * s) * s) as f32;
            let w1 = (((w(t) * 3.0) * s) * s) as f32;
            let w2 = (((w(t) * 3.0) * w(t)) * s) as f32;
            let w3 = ((w(t) * w(t)) * w(t)) as f32;
            let end = scale(w3, t_point);
            let near_target = scale(w2, add(t_point, scale(b3, target_z)));
            let near_emitter = scale(w1, add(f.pos, scale(b2, f.z_axis)));
            let start = scale(w0, f.pos);
            let curve = add(add(add(start, near_emitter), near_target), end);
            let pa = w(w3).powf(w(combine)) as f32;
            let pb = w(w3).powf(w(combine)) as f32;
            let blended = add(scale((1.0 - w(pa)) as f32, free), scale(pb, curve));
            self.settle(i, blended, dt);
            if bounce {
                self.bounce_p2p(i, old, at);
            }
        }
    }

    /// The inherit_local and inherit_part carries of : `v` turned out of the
    /// object's old orientation and into its new one.
    fn regob(last_quat: Q4, gob_quat: Q4, v: V3) -> V3 {
        let qi = [(w(last_quat[0]) * -1.0) as f32, last_quat[1], last_quat[2], last_quat[3]];
        rotate_unless_identity(SHORTCUT, gob_quat, rotate_unless_identity(SHORTCUT, qi, v))
    }

    /// (p2p without p2p_sel): the target pulls each particle by grav along the line
    /// to it (the velocity first damped by `pow(drag, dt)`); a particle whose path's start comes
    /// within threshold of the target ends the frame's move (its age set to lifeExp, the others
    /// left where they are), one whose step passes within it dies at the next life check.
    pub fn move_p2p(&mut self, at: &Placement<'_>, target: (Vec3, Quat), dt: f32, rand: &mut MsvcRand) {
        let f = self.frame();
        let inherit = self.def.has(flag::INHERIT);
        let inherit_local = self.def.has(flag::INHERIT_LOCAL);
        let inherit_part = self.def.has(flag::INHERIT_PART);
        let t_point = self.target_point(target, rand);
        let bounce = self.def.has(flag::BOUNCE);
        let wind = self.def.has(flag::AFFECTED_BY_WIND);
        let gob = at.gob.map(|(p, q)| (v3(p), from_quat(q)));
        let (life, threshold, drag, grav) = (self.v(key::LIFE_EXP), self.v(key::THRESHOLD), self.v(key::DRAG), self.v(key::GRAV));
        for i in 0..self.particles.len() {
            let p = &mut self.particles[i];
            let old = v3(p.pos);
            let mut vel = v3(p.vel);
            let mut base = if inherit { Self::inherit_carry(&f, old, &mut vel) } else { old };
            p.vel = Vec3::from(vel);
            if inherit_local
                && !inherit
                && let Some((gob_pos, gob_quat)) = gob
            {
                base = Self::regob(f.last_quat, gob_quat, sub(base, f.last_pos));
                let m = sub(gob_pos, f.last_pos);
                base = [base[0] + m[0], base[1] + m[1], base[2] + m[2]];
                p.prev = Vec3::new(p.prev.x + m[0], p.prev.y + m[1], p.prev.z + m[2]);
                base = [base[0] + f.last_pos[0], base[1] + f.last_pos[1], base[2] + f.last_pos[2]];
                p.vel = Vec3::from(Self::regob(f.last_quat, gob_quat, v3(p.vel)));
            }
            if inherit_part && let Some((gob_pos, gob_quat)) = gob {
                base = Self::regob(f.last_quat, gob_quat, sub(base, f.last_pos));
                let m = sub(f.pos, f.last_pos);
                base = [base[0] + m[0], base[1] + m[1], base[2] + m[2]];
                p.prev = Vec3::new(p.prev.x + m[0], p.prev.y + m[1], p.prev.z + m[2]);
                let prev = Self::regob(f.last_quat, gob_quat, sub(v3(p.prev), gob_pos));
                p.prev = Vec3::from(add(prev, gob_pos));
                base = [base[0] + f.last_pos[0], base[1] + f.last_pos[1], base[2] + f.last_pos[2]];
                p.vel = Vec3::from(Self::regob(f.last_quat, gob_quat, v3(p.vel)));
            }
            let mut free = add(base, scale(dt, v3(p.vel)));
            if wind {
                let blown = at.wind.map_or([0.0; 3], |s| s.wind(base, dt));
                free = [free[0] + blown[0], free[1] + blown[1], free[2] + blown[2]];
            }
            let to_target = sub(t_point, base);
            let near2 = (w(threshold) * w(threshold)) as f32;
            // `jne` on C0: a NaN distance goes on.
            if near2 >= squares(to_target) {
                p.age = life;
                return;
            }
            let damp = w(drag).powf(w(dt)) as f32;
            p.vel = Vec3::from(scale(damp, v3(p.vel)));
            let pull = scale(dt, scale(grav, normalize(to_target)));
            let step = scale(dt, pull);
            free = [free[0] + step[0], free[1] + step[1], free[2] + step[2]];
            p.vel = Vec3::new(p.vel.x + pull[0], p.vel.y + pull[1], p.vel.z + pull[2]);
            let along = sub(free, base);
            if along != [0.0; 3] {
                p.dir = Vec3::from(normalize(along));
            }
            let closest = segment_project(base, free, t_point);
            if near2 >= squares(sub(t_point, closest)) {
                p.age = life;
            }
            self.settle(i, free, dt);
            if bounce {
                self.bounce_p2p(i, old, at);
            }
        }
        if let Some((gob_pos, gob_quat)) = gob.filter(|_| inherit_local) {
            self.set_last(gob_pos, gob_quat);
        } else if inherit_part {
            // the engine reads the object's orientation here with or without an object (a null
            // one faults); without one the old orientation stays.
            let quat = gob.map_or(f.last_quat, |(_, q)| q);
            self.set_last(f.pos, quat);
        }
    }
}

/// `((x x + y y) + z z)` on the stack, stored: the p2p moves' squared lengths.
fn squares(v: V3) -> f32 {
    let [x, y, z] = v.map(w);
    ((x * x + y * y) + z * z) as f32
}

/// segmentproject: the point of the segment `a`–`b` nearest `p`: `a` when the ends
/// are equal; else `t = ((p − a) · d) / |d|²` (each square stored, the dot summed x, y, z) held
/// within 0.. 1, and `a + t d`.
pub fn segment_project(a: V3, b: V3, p: V3) -> V3 {
    if a == b {
        return a;
    }
    let d = sub(b, a);
    let sq = |c: f32| (w(c) * w(c)) as f32;
    let mut t = ((w(sq(d[0])) + w(sq(d[1]))) + w(sq(d[2]))) as f32;
    if t != 0.0 || t.is_nan() {
        let e = sub(p, a);
        let dot = (w(e[2]) * w(d[2]) + (w(e[1]) * w(d[1]) + w(e[0]) * w(d[0]))) as f32;
        t = (w(dot) / w(t)) as f32;
    }
    if t > 1.0 {
        t = 1.0;
    }
    if t < 0.0 {
        t = 0.0;
    }
    let s = scale(t, d);
    [s[0] + a[0], s[1] + a[1], s[2] + a[2]]
}
