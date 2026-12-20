//! LightningEmitter as the client runs it
//! store for store and draw for draw with the engine.
//!
//! A lightning emitter is a p2p ribbon of `ftol(birthrate)` particles from the emitter to its
//! target: sets
//! birthrate to `distance × lightningSubDiv + 2` and lays control points along a Bézier on
//! first placement; each frame LightningEmitter::Update
//! - grows or shrinks the ribbon to `ftol(birthrate)` particles (a new one runs
//! Particle::initialize in its constructor, one taken back from the free list keeps
//! whatever it held; chkRandom either way)
//! - every `controlptdelay` re-draws the control points (UpdateControlPoints : the old
//! ones kept for the blend, the interior ones jittered within `controlptradius` along the
//! bolt's side vector turned about X, the tangents turned by up to `tangentspread` degrees)
//! and lays the particles on the old ones; with control point smoothing it blends old to new
//! over the delay
//! - every `lightningDelay` it rebuilds the ends (a random point of xsize × ysize at the
//! emitter, the target jittered within targetsize) and draws the zigzag offsets (where
//! branches attach); between, the bolt turns and moves with the emitter and its target
//! - with branch_count it re-draws its branches: up to that many
//! smaller lightning emitters from points of the bolt, updated after it and drawn before it
//!
//! The draw is the Linked ribbon with the colour, alpha and size by particle index.

// The transcriptions keep the game's compare order (it decides what a NaN gives).
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use glam::{Quat, Vec3};

use super::x87::{V3, add, from_quat, ftol, magnitude, normalize, quaternion, rotate_unless_identity, scale, sub, w, zdir};
use super::{Emitter, Particle, Render, key};
use crate::grass::MsvcRand;
use crate::head_turn::{rotation_arc, yaw_pitch_roll};

/// : 1 in the game, so a turn whose w is exactly ±1 leaves the vector alone.
const SHORTCUT: bool = true;
/// The f32 0.01 widened: the hundredths most draws are scaled by, and the 0.01 the
/// branch step and the zig timer add.
const HUNDREDTH_F: f64 = 0.01f32 as f64;
/// The double 0.01 of the second zigzag path.
const HUNDREDTH_D: f64 = 0.01;
/// The f32 0.1 widened UpdateBranches adds to its fraction.
const TENTH_F: f64 = 0.1f32 as f64;
/// The double the zigzag turns degrees to radians by.
const DEGREES: f64 = 0.017_453_292_384_743_69;

fn turn(q: [f32; 4], v: V3) -> V3 {
    rotate_unless_identity(SHORTCUT, q, v)
}

fn v3(v: Vec3) -> V3 {
    v.to_array()
}

/// The cubic weights at u as the engine computes them (each a double chain, stored): `(1 − u)³`
/// `3u(1 − u)²`, `3u²(1 − u)`, `u³`, with `1 − u` stored first.
fn weights(u: f32) -> [f32; 4] {
    let v = (1.0 - w(u)) as f32;
    let (u, v) = (w(u), w(v));
    [((v * v) * v) as f32, (((u * 3.0) * v) * v) as f32, (((u * 3.0) * u) * v) as f32, ((u * u) * u) as f32]
}

/// Their derivatives (UpdateControlPoints' tangents): `(1 − u) × −3 × (1 − u)`,
/// `(1 − u) × 3 × (1 − 3u)`, `3u × (2 − 3u)`, `3u × u`.
fn slopes(u: f32) -> [f32; 4] {
    let v = (1.0 - w(u)) as f32;
    let (u, v) = (w(u), w(v));
    [((v * -3.0) * v) as f32, ((v * 3.0) * (1.0 - u * 3.0)) as f32, ((u * 3.0) * (2.0 - u * 3.0)) as f32, ((u * 3.0) * u) as f32]
}

/// The Bézier sum the engine writes out: `d·P1 + (c·Q1 + (b·Q0 + a·P0))`, every product and sum
/// stored.
fn bezier(k: [f32; 4], p0: V3, q0: V3, q1: V3, p1: V3) -> V3 {
    let inner = add(scale(k[0], p0), scale(k[1], q0));
    add(scale(k[3], p1), add(scale(k[2], q1), inner))
}

/// The segment parameter: `((t − start) / (end − start))` on the stack, stored, held to 1
/// (`jne` keeps a NaN).
fn segment_u(t: f32, start: f32, end: f32) -> f32 {
    let u = ((w(t) - w(start)) / (w(end) - w(start))) as f32;
    if u > 1.0 { 1.0 } else { u }
}

/// `i / (n − 1)` (fild, fidiv), stored.
fn fraction(i: i32, n: i32) -> f32 {
    (i as f64 / n as f64) as f32
}

/// `1 / (m − 1)` (fild, fld1, fdivrp), kept on the stack.
fn step_of(m: usize) -> f64 {
    1.0 / (m as i32 - 1) as f64
}

#[derive(Clone, Debug, Default)]
pub struct Lightning {
    /// : a branch (created by Initialize, moved by its emitter).
    pub branch: bool,
    pub last_dir: V3,
    pub last_pos: V3,
    pub a: Vec<V3>,
    pub b: Vec<V3>,
    pub c: Vec<V3>,
    pub d: Vec<V3>,
    pub e: Vec<V3>,
    pub f: Vec<V3>,
    pub branches: Vec<Emitter>,
    pub active: usize,
    pub starts: Vec<i32>,
    /// : the zigzag offset of each particle (where a branch attaches).
    pub offsets: Vec<V3>,
    /// : the bolt's side vector (−y, z, −x of its direction, as the engine has it).
    pub side: V3,
    pub zig_timer: f32,
    pub ctl_timer: f32,
    pub target: Option<(Vec3, Quat)>,
    /// The part's local orientation.
    pub local: Quat,
    /// The part's scale: the zigzag's amplitude scales by it.
    pub part_scale: f32,
    /// The particles given back: one taken back is
    /// not initialized again, so it keeps every field it had.
    pub free: Vec<Particle>,
    /// : the second zigzag path ( split offsets and the particles
    /// pushed along the bolt). Nothing in the engine sets it.
    pub second_path: bool,
}

/// The event hook LightningEmitter::Initialize adds to the emitter's Gob (Gob::virtual method, dispatch table
/// :, this name, the emitter, this range, 0): it finds the target Gob of the
/// child reference node; the handle goes to.
pub const TARGET_HOOK: (&str, f32) = ("_EmitterTarget", 9999.0);
pub const BRANCH_DISPATCH: [f32; 3] = [-1.0, 0.0, 1.0];
/// The MdlNode InitializeBranch makes each branch's target Gob with (Gob::Gob).
pub const BRANCH_GOB_NODE: u32 = 0x0099_187c;

impl Lightning {
    pub fn new(e: &Emitter) -> Lightning {
        let mut l = Lightning {
            ctl_timer: 10000.0,
            zig_timer: 10000.0,
            local: Quat::IDENTITY,
            part_scale: 1.0,
            starts: vec![0; e.def.branch_count as usize],
            ..Default::default()
        };
        for _ in 0..e.def.branch_count {
            let mut values = e.base.clone();
            for k in [key::XSIZE, key::YSIZE, key::TARGETSIZE] {
                values.set(k, &[0.0]);
            }
            let mut def = e.def.clone();
            def.branch_count = 0;
            let mut b = Emitter::new_plain(def, values);
            let delay = b.v(key::LIGHTNING_DELAY);
            let ctl = b.v(key::CONTROLPT_DELAY);
            b.lightning = Some(Box::new(Lightning {
                branch: true,
                a: vec![[0.0; 3]; 2],
                b: vec![[0.0; 3]; 2],
                c: vec![[0.0; 3]; 2],
                d: vec![[0.0; 3]; 2],
                e: vec![[0.0; 3]; 2],
                f: vec![[0.0; 3]; 2],
                zig_timer: delay,
                ctl_timer: ctl,
                target: Some((Vec3::ZERO, Quat::IDENTITY)),
                local: Quat::IDENTITY,
                part_scale: 1.0,
                ..Default::default()
            }));
            l.branches.push(b);
        }
        l
    }

    /// The point at u of segment j (control point j − 1 to j) with the points and tangents
    /// blended from the old (B, E) to the new (C, F) by s: Update's smoothing arithmetic,
    /// `P = s·C + (1 − s)·B`, `T = s·F + (1 − s)·E`, the handles `s·F[j−1] + ((1 − s)·E[j−1]
    /// + P[j−1])` and `P[j] − T[j]`.
    fn blended(&self, j: usize, s: f32, u: f32) -> V3 {
        let r = (1.0 - w(s)) as f32;
        let mix = |new: V3, old: V3| add(scale(s, new), scale(r, old));
        let p1 = mix(self.c[j], self.b[j]);
        let t1 = mix(self.f[j], self.e[j]);
        let q1 = sub(p1, t1);
        let p0 = mix(self.c[j - 1], self.b[j - 1]);
        let q0 = add(scale(s, self.f[j - 1]), add(scale(r, self.e[j - 1]), p0));
        bezier(weights(u), p0, q0, q1, p1)
    }
}

impl Emitter {
    /// - birthrate `distance × lightningSubDiv + 2.0`
    /// - the six point and tangent lists allocated to m + 2 entries, m =
    /// ftol(distance × numcontrolpts + 0.5) (CExoArrayList<Vector>::allocate:
    /// zero-fills the new block and copies the old entries in, Initialize's two zeros, so B and
    /// E, which nothing here writes, are zeros; an m under 0 makes the engine copy those two entries
    /// into a smaller block, past its end, and under -1 write through a null list: here -1 keeps
    /// one entry a list and lower is taken as -1)
    /// - A and C: the position first and the target's position last; D and F: the part's own z
    /// axis times tangentLength first, `normalize(target − position)`
    /// times it last
    /// - for k = 1..m, at `u = k / (m + 1)` (fild, fidiv, held to 1): A and C the Bézier sum
    /// `((P0 b0 + Q0 b1) + Q1 b2) + P1 b3` with Q0 = P0 + the start tangent and Q1 = P1 + the
    /// target's z axis times tangentLength, D and F
    /// the same sum with the slopes, normalized (Vector::Normalize) and times tangentLength
    /// - the side vector (−d.y, d.z, −d.x) of d = (target − position) × (1 /
    /// distance), the bolt itself when the distance is exactly 0 (test ah, 0x44; jnp)
    pub fn place_at_target(&mut self, target: Option<(Vec3, Quat)>) {
        let Some((tpos, tquat)) = target else { return };
        let (pos, tpos) = (v3(self.pos), v3(tpos));
        let dist = magnitude(sub(tpos, pos));
        self.radius = dist;
        let Some(mut l) = self.lightning.take() else { return };
        // Cap effective bolt distance, control points, and particle count so long-range or
        // stale cross-module beams cannot explode per-frame allocations and cause frame drops.
        let eff_dist = dist.min(40.0);
        let rate = ((w(eff_dist) * w(self.v(key::LIGHTNING_SUBDIV)) + 2.0) as f32).clamp(0.0, 128.0);
        self.base.set(key::BIRTHRATE, &[rate]);
        self.values.set(key::BIRTHRATE, &[rate]);
        let tl = self.v(key::TANGENT_LENGTH);
        let start_dir = zdir(from_quat(l.local));
        let m = ftol(w(eff_dist) * w(self.v(key::NUM_CONTROL_PTS)) + 0.5).clamp(-1, 24);
        let last = (m + 1) as usize;
        for v in [&mut l.a, &mut l.b, &mut l.c, &mut l.d, &mut l.e, &mut l.f] {
            v.clear();
            v.resize(last + 1, [0.0; 3]);
        }
        l.c[0] = pos;
        l.a[0] = pos;
        l.c[last] = tpos;
        l.a[last] = tpos;
        l.f[0] = scale(tl, start_dir);
        l.d[0] = l.f[0];
        l.f[last] = scale(tl, normalize(sub(tpos, pos)));
        l.d[last] = l.f[last];
        let (te, tt) = (scale(tl, start_dir), scale(tl, zdir(from_quat(tquat))));
        let (q0, q1) = (add(pos, te), add(tpos, tt));
        for k in 1..=m.max(0) {
            let u = fraction(k, m + 1);
            let u = if u > 1.0 { 1.0 } else { u };
            let p = bezier(weights(u), pos, q0, q1, tpos);
            let k = k as usize;
            l.c[k] = p;
            l.a[k] = p;
            let s = scale(tl, normalize(bezier(slopes(u), pos, q0, q1, tpos)));
            l.f[k] = s;
            l.d[k] = s;
        }
        let bolt = sub(tpos, pos);
        // `fcomp 0.0; test ah, 0x44; jnp`: only an exact 0 keeps the bolt (a NaN divides).
        let d = if dist == 0.0 { bolt } else { scale((1.0 / w(dist)) as f32, bolt) };
        l.side = [-d[1], d[2], -d[0]];
        l.last_dir = bolt;
        l.last_pos = pos;
        self.lightning = Some(l);
    }

    pub fn lightning_update(&mut self, dt: f32, gob_scale: f32, rand: &mut MsvcRand) {
        let Some(mut l) = self.lightning.take() else { return };
        self.lightning_update_with(&mut l, dt, gob_scale, rand);
        self.lightning = Some(l);
    }

    fn lightning_update_with(&mut self, l: &mut Lightning, dt: f32, gob_scale: f32, rand: &mut MsvcRand) {
        let wanted = ftol(w(self.v(key::BIRTHRATE))).clamp(0, 128);
        l.zig_timer = (w(l.zig_timer) + w(dt)) as f32;
        let target = match l.target {
            Some(t) if wanted > 0 => t,
            _ => {
                // Every particle back to the free list, the last first; nothing else runs.
                while let Some(p) = self.particles.pop() {
                    l.free.push(p);
                }
                self.pool = l.free.len();
                return;
            }
        };
        let target_pos = v3(target.0);
        while (self.particles.len() as i32) < wanted {
            let p = match l.free.pop() {
                Some(p) => p,
                None => {
                    // Particle::Particle(emitter, dt): the constructor's zeros, then initialize(dt, 1).
                    let mut p = Particle { q: Quat::IDENTITY, ..Default::default() };
                    self.initialize(&mut p, dt, 1.0, rand);
                    p
                }
            };
            self.particles.push(p);
            self.check_random(rand);
        }
        while self.particles.len() as i32 > wanted {
            let p = self.particles.pop().expect("a particle");
            l.free.push(p);
        }
        self.pool = l.free.len();
        let n = self.particles.len();
        if l.offsets.len() < n {
            l.offsets.resize(n, [0.0; 3]);
        }
        let blur = self.v(key::BLURLENGTH);
        let motion_blur = self.def.render == Render::MotionBlur;
        for p in &mut self.particles {
            if p.frame_clock == p.age {
                p.age = 0.0;
                p.frame_clock = 0.0;
                p.frame_mark = 0.0;
            }
            p.age = (w(p.age) + w(dt)) as f32;
            if motion_blur {
                let f = if !(dt < blur) { blur } else { dt };
                let f = (w(f) / w(blur)) as f32;
                let r = (1.0 - w(f)) as f32;
                p.prev = Vec3::from(add(scale(r, v3(p.prev)), scale(f, v3(p.pos))));
            }
        }

        let delay = self.v(key::CONTROLPT_DELAY);
        let lightning_delay = self.v(key::LIGHTNING_DELAY);
        let mut regenerated = false;
        l.ctl_timer = (w(l.ctl_timer) + w(dt)) as f32;
        if !(delay < l.ctl_timer) {
            if self.def.smoothing && !l.branch {
                self.blend_interior(l);
            }
        } else {
            l.ctl_timer = 0.0;
            if let Some(a) = l.a.first_mut() {
                *a = v3(self.pos);
            }
            if let Some(a) = l.a.last_mut() {
                *a = target_pos;
            }
            self.update_control_points(l, rand);
            if self.def.branch_count > 0 && !l.branch {
                self.update_branches(l, rand);
                regenerated = true;
                for b in l.branches.iter_mut().take(l.active) {
                    if let Some(bl) = b.lightning.as_mut() {
                        bl.ctl_timer = delay;
                    }
                }
            }
            l.zig_timer = (w(lightning_delay) + HUNDREDTH_F) as f32;
        }

        if !(lightning_delay < l.zig_timer) {
            self.follow(l, target_pos);
        } else {
            self.rebuild(l, target_pos, gob_scale, rand);
        }

        if self.def.branch_count > 0 && !l.branch {
            let step = if regenerated { (w(lightning_delay) + HUNDREDTH_F) as f32 } else { dt };
            for b in l.branches.iter_mut().take(l.active) {
                // is one global for every emitter.
                if let Some(bl) = b.lightning.as_mut() {
                    bl.second_path = l.second_path;
                }
                // A branch's part has no Gob: its scale is 1.
                b.lightning_update(step, 1.0, rand);
            }
        }
    }

    /// The smoothing blend: the interior particles on the control points blended from the old
    /// to the new by the control point timer over the delay.
    fn blend_interior(&mut self, l: &Lightning) {
        let m = l.c.len();
        if m < 2 || self.particles.len() < 3 {
            return;
        }
        let delay = self.v(key::CONTROLPT_DELAY);
        let s = if delay == 0.0 { 0.0 } else { (w(l.ctl_timer) / w(delay)) as f32 };
        let n = self.particles.len() as i32;
        let step = step_of(m);
        let (mut j, mut start, mut end) = (1usize, 0.0f32, step as f32);
        for i in 1..n - 1 {
            let t = fraction(i, n - 1);
            while end < t && j < m {
                start = end;
                end = (step + w(end)) as f32;
                j += 1;
            }
            if j >= m {
                // the engine reads past the lists here (never with the game's emitters).
                break;
            }
            let u = segment_u(t, start, end);
            self.particles[i as usize].pos = Vec3::from(l.blended(j, s, u));
        }
    }

    /// Between zigzags the bolt turns and moves with the emitter and its target: RotationArc
    /// from last frame's bolt to this one's, about the emitter's new position.
    fn follow(&mut self, l: &mut Lightning, target_pos: V3) {
        let pos = v3(self.pos);
        let bolt = sub(target_pos, pos);
        let q = rotation_arc(l.last_dir, bolt);
        for p in &mut self.particles {
            p.pos = Vec3::from(add(pos, turn(q, sub(v3(p.pos), l.last_pos))));
        }
        for k in 0..l.a.len() {
            l.a[k] = add(pos, turn(q, sub(l.a[k], l.last_pos)));
            if let Some(d) = l.d.get_mut(k) {
                *d = turn(q, *d);
            }
        }
        if self.def.branch_count > 0 && !l.branches.is_empty() {
            for i in 0..l.active.min(l.branches.len()) {
                let Some(start) = self.branch_start(l, i) else { continue };
                let last_pos = l.last_pos;
                let b = &mut l.branches[i];
                b.pos = Vec3::from(start);
                if let Some(bl) = b.lightning.as_mut() {
                    bl.c[0] = start;
                    bl.b[0] = start;
                    if let Some(t) = bl.target.as_mut() {
                        t.0 = Vec3::from(add(pos, turn(q, sub(v3(t.0), last_pos))));
                    }
                }
            }
        }
        l.last_dir = bolt;
        l.last_pos = pos;
    }

    /// Branch i's start: its particle's position plus that particle's zigzag offset.
    fn branch_start(&self, l: &Lightning, i: usize) -> Option<V3> {
        let idx = usize::try_from(*l.starts.get(i)?).ok()?;
        let (off, p) = (l.offsets.get(idx)?, self.particles.get(idx)?);
        Some(add(*off, v3(p.pos)))
    }

    /// Each lightningDelay: the ends again (a random point of xsize × ysize, the target
    /// jittered within targetsize), the end segments laid again when an end moved, then the
    /// zigzag offsets and the branches' starts.
    fn rebuild(&mut self, l: &mut Lightning, target_pos: V3, gob_scale: f32, rand: &mut MsvcRand) {
        let n = self.particles.len();
        let (xs, ys) = (self.v(key::XSIZE), self.v(key::YSIZE));
        let mut moved_first = false;
        if xs == 0.0 && ys == 0.0 {
            self.particles[0].pos = self.pos;
        } else {
            let ys = ftol((w(ys) * 100.0) * w(gob_scale));
            let xs = ftol((w(xs) * 100.0) * w(gob_scale));
            self.particles[0].pos = self.random_position(xs, ys, rand);
            moved_first = true;
        }
        self.particles[n - 1].pos = Vec3::from(target_pos);
        let mut moved_last = false;
        let ts = self.v(key::TARGETSIZE);
        if ts != 0.0 {
            let mut jitter = [0.0f32; 3];
            for j in &mut jitter {
                let r = rand.rand();
                let range = ftol(w(ts) * 50.0);
                // A range of 0 divides by zero in the engine.
                let k = if range != 0 { r % range } else { 0 };
                let k = if r & 1 != 0 { k } else { -k };
                *j = (k as f64 / 100.0) as f32;
            }
            let p = v3(self.particles[n - 1].pos);
            self.particles[n - 1].pos = Vec3::from([p[0] + jitter[0], p[1] + jitter[1], p[2] + jitter[2]]);
            moved_last = true;
        }
        if (!moved_first && !moved_last) || l.a.len() != 2 {
            if moved_first {
                self.lay_first_segment(l);
            } else if moved_last {
                self.lay_last_segment(l);
            }
        } else {
            if moved_first {
                l.a[0] = v3(self.particles[0].pos);
            } else {
                let last = l.a.len() - 1;
                l.a[last] = v3(self.particles[n - 1].pos);
            }
            self.update_control_points(l, rand);
        }

        let bolt = sub(v3(self.particles[0].pos), v3(self.particles[n - 1].pos));
        if bolt == [0.0; 3] {
            return;
        }
        l.zig_timer = 0.0;
        if l.second_path {
            // That path jumps past the branches' starts.
            self.second_zigzag(l, bolt, gob_scale, rand);
            return;
        }
        self.zigzag(l, bolt, target_pos, rand);
        if self.def.branch_count > 0 && !l.branches.is_empty() {
            for i in 0..l.active.min(l.branches.len()) {
                let Some(start) = self.branch_start(l, i) else { continue };
                let b = &mut l.branches[i];
                b.pos = Vec3::from(start);
                if let Some(bl) = b.lightning.as_mut() {
                    bl.c[0] = start;
                    bl.b[0] = start;
                    let t = bl.target.map_or([0.0; 3], |t| v3(t.0));
                    bl.last_dir = sub(t, start);
                    bl.last_pos = start;
                }
            }
        }
    }

    /// The first particle moved: C[0] and A[0] on it, then the particles of the first segment
    /// (and the one past it the search steps into) laid again on the blended points.
    fn lay_first_segment(&mut self, l: &mut Lightning) {
        if self.particles.is_empty() || l.a.len() < 2 || l.c.len() < 2 {
            return;
        }
        let first = v3(self.particles[0].pos);
        l.c[0] = first;
        l.a[0] = first;
        let delay = self.v(key::CONTROLPT_DELAY);
        let s = if delay == 0.0 { 0.0 } else { (w(l.ctl_timer) / w(delay)) as f32 };
        let m = l.c.len();
        let step = step_of(m);
        let (mut j, mut start, mut end) = (1usize, 0.0f32, step as f32);
        let n = self.particles.len() as i32;
        let mut i = 1;
        while i < n - 1 && j <= 1 {
            let t = fraction(i, n - 1);
            while end < t && j < m {
                start = end;
                end = (step + w(end)) as f32;
                j += 1;
            }
            if j >= m {
                break;
            }
            let u = segment_u(t, start, end);
            self.particles[i as usize].pos = Vec3::from(l.blended(j, s, u));
            i += 1;
        }
    }

    /// The last particle moved: C and A's last point on it, then the particles from
    /// `ftol(n × (m − 2) / (m − 1)) + 1` on laid again on the last segment.
    fn lay_last_segment(&mut self, l: &mut Lightning) {
        if self.particles.is_empty() || l.a.len() < 2 || l.c.len() < 2 {
            return;
        }
        let n = self.particles.len() as i32;
        let last = v3(self.particles[n as usize - 1].pos);
        let k = l.a.len() - 1;
        l.c[k] = last;
        l.a[k] = l.c[k];
        let m = l.c.len() as i32;
        let j = (m - 1) as usize;
        let delay = self.v(key::CONTROLPT_DELAY);
        let s = if delay == 0.0 { 0.0 } else { (w(l.ctl_timer) / w(delay)) as f32 };
        let from = ((m - 2) as f64 / (m - 1) as f64) as f32;
        let mut i = ftol(n as f64 * w(from)) + 1;
        while i < n - 1 {
            let t = fraction(i, n - 1);
            let u = segment_u(t, from, 1.0);
            self.particles[i as usize].pos = Vec3::from(l.blended(j, s, u));
            i += 1;
        }
    }

    /// The zigzag offsets: along the bolt by up to
    /// `lightningScale × part scale × (|bolt| / n) / 2`, and along the side vector (turned about
    /// the bolt by a running sum of `rand % lightningZigzag` or 360 minus it degrees) by up
    /// to `lightningRadius × f` with f rising 0 → 1 → 0 along the bolt.
    fn zigzag(&mut self, l: &mut Lightning, bolt: V3, target_pos: V3, rand: &mut MsvcRand) {
        let n = self.particles.len() as i32;
        let length = magnitude(bolt);
        let amplitude = ((w(length) / n as f64) * 0.5) as f32;
        let amplitude = ((w(self.v(key::LIGHTNING_SCALE)) * w(l.part_scale)) * w(amplitude)) as f32;
        let along = scale(amplitude, normalize(bolt));
        let mut side = l.side;
        let zigzag = ftol(w(self.v(key::LIGHTNING_ZIGZAG)));
        let radius = self.v(key::LIGHTNING_RADIUS);
        let axis = sub(target_pos, v3(self.pos));
        let mut total = 0i32;
        for k in 1..n - 1 {
            if zigzag != 0 {
                let mut a = rand.rand() % zigzag;
                if rand.rand() & 1 != 0 {
                    a = 360 - a;
                }
                total = total.wrapping_add(a);
                let angle = (total as f64 * DEGREES) as f32;
                side = turn(quaternion(axis, angle), side);
            }
            let mut f = fraction(k, n);
            if f > 0.5 {
                f = (1.0 - w(f)) as f32;
            }
            let f = (w(f) + w(f)) as f32;
            let reach = w(radius) * w(f);
            let mag = (((rand.rand() % 100) as f64 * reach) * HUNDREDTH_F) as f32;
            let frac = ((rand.rand() % 100) as f64 * HUNDREDTH_F) as f32;
            let mut push = scale(frac, along);
            if rand.rand() & 1 != 0 {
                push = push.map(|c| -c);
            }
            if let Some(o) = l.offsets.get_mut(k as usize) {
                *o = add(push, scale(mag, side));
            }
        }
    }

    /// The second zigzag path:
    /// splits offsets along `(−y, z, −x)` of the bolt's direction from the middle out, then each
    /// interior particle is pushed along ± the direction by up to `(|bolt| / n) / 2`, times
    /// lightningScale and the part scale, while that reach is at least 0.01.
    fn second_zigzag(&mut self, l: &mut Lightning, bolt: V3, gob_scale: f32, rand: &mut MsvcRand) {
        let half = ftol((w(magnitude(bolt)) * w(self.v(key::LIGHTNING_SUBDIV))) * 0.5);
        let dir = normalize(bolt);
        let side = [-dir[1], dir[2], -dir[0]];
        let (sx, sy, sz) = (w(side[0]), w(side[1]), w(side[2]));
        let (dx, dy, dz) = (w(dir[0]), w(dir[1]), w(dir[2]));
        let cross = [(sz * dy - sy * dz) as f32, (sx * dz - sz * dx) as f32, (sy * dx - sx * dy) as f32];
        self.split_offsets(l, half, half, 1, side, cross, gob_scale, rand);
        let n = self.particles.len() as i32;
        let length = magnitude(bolt);
        let amplitude = ((w(length) / n as f64) * 0.5) as f32;
        let lscale = self.v(key::LIGHTNING_SCALE);
        for k in 1..n - 1 {
            if w(amplitude) < HUNDREDTH_D {
                break;
            }
            let v = if rand.rand() & 1 != 0 { dir } else { dir.map(|c| -c) };
            let range = ftol(w(amplitude) * 100.0);
            let r = rand.rand();
            let r = if range != 0 { r % range } else { 0 };
            let f = (r as f64 * HUNDREDTH_D) as f32;
            let push = scale(l.part_scale, scale(lscale, scale(f, v)));
            let p = &mut self.particles[k as usize];
            p.pos = Vec3::from(add(push, v3(p.pos)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn split_offsets(&mut self, l: &mut Lightning, index: i32, half: i32, _depth: i32, dir: V3, mut acc: V3, scale_by: f32, rand: &mut MsvcRand) {
        let range = ftol(w(scale_by) * 100.0);
        let r = rand.rand();
        // A range of 0 divides by zero in the engine.
        let r = if range != 0 { r % range } else { 0 };
        let f = (r as f64 * HUNDREDTH_F) as f32;
        acc[0] = (w(f) * w(self.v(key::LIGHTNING_RADIUS)) + w(acc[0])) as f32;
        if let Some(o) = usize::try_from(index).ok().and_then(|i| l.offsets.get_mut(i)) {
            *o = scale(acc[0], dir);
        }
        if half != 0 {
            let h = ftol(half as f64 * 0.5);
            let s = (w(scale_by) * 0.5) as f32;
            self.split_offsets(l, index - h, h, _depth, dir, acc, s, rand);
            self.split_offsets(l, index + h, h, _depth, dir, acc, s, rand);
        }
    }

    /// LightningEmitter::UpdateControlPoints.
    pub fn update_control_points(&mut self, l: &mut Lightning, rand: &mut MsvcRand) {
        let Some((tpos, tquat)) = l.target else { return };
        let (tpos, tquat) = (v3(tpos), from_quat(tquat));
        let radius = ftol(w(self.v(key::CONTROLPT_RADIUS)) * 100.0);
        let spread = ftol(w(self.v(key::TANGENT_SPREAD)) * 100.0);
        let tl = self.v(key::TANGENT_LENGTH);
        let pos = v3(self.pos);
        let dist = magnitude(sub(tpos, pos));
        let m = ftol(w(dist) * w(self.v(key::NUM_CONTROL_PTS)) + 0.5).wrapping_add(2);
        let old = l.a.len() as i32;
        if m != old && m >= 2 && old >= 1 {
            let m = m as usize;
            let old = old as usize;
            if m > old {
                let saved = l.a[old - 1];
                l.a.resize(m, [0.0; 3]);
                l.d.resize(m, [0.0; 3]);
                l.a[m - 1] = saved;
                for v in [&mut l.b, &mut l.c, &mut l.e, &mut l.f] {
                    v.resize(m, [0.0; 3]);
                }
            } else {
                l.a[m - 1] = l.a[old - 1];
                // deleteAt(count − 1) on each list, once per point too many.
                for v in [&mut l.a, &mut l.b, &mut l.c, &mut l.d, &mut l.e, &mut l.f] {
                    let keep = v.len().saturating_sub(old - m);
                    v.truncate(keep);
                }
            }
            let start_dir = zdir(from_quat(l.local));
            l.d[0] = scale(tl, start_dir);
            l.d[m - 1] = scale(tl, normalize(sub(tpos, pos)));
            let ma = l.a.len();
            for k in 1..ma - 1 {
                let u = fraction(k as i32, ma as i32 - 1);
                let u = if u > 1.0 { 1.0 } else { u };
                let (p0, p1) = (l.a[0], l.a[ma - 1]);
                let q1 = add(p1, scale(tl, zdir(tquat)));
                let q0 = add(p0, scale(tl, start_dir));
                l.a[k] = bezier(weights(u), p0, q0, q1, p1);
                let slope = bezier(slopes(u), p0, q0, q1, p1);
                l.d[k] = scale(tl, normalize(slope));
            }
        }
        let ma = l.a.len();
        for k in 0..ma {
            l.b[k] = l.c[k];
            l.e[k] = l.f[k];
            if k == 0 || k == ma - 1 {
                l.c[k] = l.a[k];
                l.f[k] = if k == 0 { scale(tl, zdir(from_quat(self.quat))) } else { scale(tl, normalize(sub(tpos, pos))) };
            } else {
                l.c[k] = if radius == 0 {
                    l.a[k]
                } else {
                    let mut r = ((rand.rand() % radius) as f64 * HUNDREDTH_F) as f32;
                    if rand.rand() & 1 != 0 {
                        r = -r;
                    }
                    let v = scale(r, l.side);
                    let q = yaw_pitch_roll(0.0, (rand.rand() % 360) as f32, 0.0);
                    add(turn(q, v), l.a[k])
                };
                l.f[k] = if spread == 0 {
                    l.d[k]
                } else {
                    let mut yaw = ((rand.rand() % spread) as f64 * HUNDREDTH_F) as f32;
                    if rand.rand() & 1 != 0 {
                        yaw = -yaw;
                    }
                    let mut pitch = ((rand.rand() % spread) as f64 * HUNDREDTH_F) as f32;
                    if rand.rand() & 1 != 0 {
                        pitch = -pitch;
                    }
                    turn(yaw_pitch_roll(yaw, pitch, 0.0), l.d[k])
                };
            }
            if l.branch {
                l.b[k] = l.c[k];
            }
        }
        // Every particle but the first on the old points (B, E), the segment found by stepping
        // 1 / (m − 1) and stepped back at the last one.
        let n = self.particles.len() as i32;
        let mb = l.b.len();
        let step = step_of(mb);
        let (mut j, mut start, mut end) = (1usize, 0.0f32, step as f32);
        for i in 1..n {
            let t = fraction(i, n - 1);
            while end < t {
                start = end;
                end = (step + w(end)) as f32;
                j += 1;
                if j >= mb {
                    start = (w(start) - step) as f32;
                    end = (w(end) - step) as f32;
                    j -= 1;
                    break;
                }
            }
            if j >= mb {
                break;
            }
            let u = segment_u(t, start, end);
            let (p0, p1) = (l.b[j - 1], l.b[j]);
            let q0 = add(l.e[j - 1], p0);
            let q1 = sub(p1, l.e[j]);
            self.particles[i as usize].pos = Vec3::from(bezier(weights(u), p0, q0, q1, p1));
        }
    }

    /// LightningEmitter::UpdateBranches.
    pub fn update_branches(&mut self, l: &mut Lightning, rand: &mut MsvcRand) {
        let count = self.def.branch_count as i32;
        if count == 0 {
            return;
        }
        let target_pos = l.target.map_or([0.0; 3], |t| v3(t.0));
        let n = self.particles.len();
        l.active = (rand.rand() % (count + 1)) as usize;
        if l.starts.len() < l.active {
            l.starts.resize(l.active, 0);
        }
        let tl = self.v(key::TANGENT_LENGTH);
        let subdiv = self.v(key::LIGHTNING_SUBDIV);
        let targetsize = self.v(key::TARGETSIZE);
        let last_tangent = l.d.last().copied().unwrap_or([0.0; 3]);
        let sizes = [key::SIZE_START, key::SIZE_MID, key::SIZE_END, key::SIZE_START_Y, key::SIZE_MID_Y, key::SIZE_END_Y];
        for i in 0..l.active.min(l.branches.len()) {
            let f = (((rand.rand() % 80) as f64) / 100.0 + TENTH_F) as f32;
            let values: Vec<(u32, f32)> = sizes.iter().map(|&k| (k, (w(self.v(k)) * w(f)) as f32)).collect();
            let idx = ftol(n as f64 * w(f));
            l.starts[i] = idx;
            let start = self.particles.get(idx.max(0) as usize).map_or([0.0; 3], |p| v3(p.pos));
            let bolt = sub(v3(self.particles[n - 1].pos), v3(self.particles[0].pos));
            let side = l.side;
            let b = &mut l.branches[i];
            for (k, v) in values {
                b.base.set(k, &[v]);
                b.values.set(k, &[v]);
            }
            let Some(bl) = b.lightning.as_mut() else { continue };
            bl.a[0] = start;
            b.pos = Vec3::from(start);
            let sv = scale(tl, side);
            let roll = (rand.rand() % 360) as f32;
            let yaw = (-(rand.rand() % 45)) as f32;
            bl.d[0] = turn(yaw_pitch_roll(yaw, 0.0, roll), sv);
            let rate;
            if f > 0.5 {
                bl.target = Some((Vec3::from(target_pos), bl.target.map_or(Quat::IDENTITY, |t| t.1)));
                bl.a[1] = target_pos;
                b.base.set(key::TARGETSIZE, &[targetsize]);
                b.values.set(key::TARGETSIZE, &[targetsize]);
                rate = (w(magnitude(sub(target_pos, start))) * w(subdiv) + 2.0) as f32;
                bl.d[1] = last_tangent;
            } else {
                let half = (w(magnitude(bolt)) / 2.0) as f32;
                let reach = (((rand.rand() % 75) as f64 / 100.0 + 0.25) * w(half)) as f32;
                if reach == 0.0 {
                    rate = 0.0;
                    bl.target = Some((Vec3::from(start), bl.target.map_or(Quat::IDENTITY, |t| t.1)));
                } else {
                    let v = scale(reach, side);
                    let q = yaw_pitch_roll(0.0, (rand.rand() % 360) as f32, 0.0);
                    let wv = turn(q, v);
                    let k = ((rand.rand() % 25) as f64 / 100.0 + 0.25) as f32;
                    let t = add(add(bl.a[0], scale(k, bolt)), wv);
                    bl.target = Some((Vec3::from(t), bl.target.map_or(Quat::IDENTITY, |t| t.1)));
                    rate = (w(magnitude(sub(t, start))) * w(subdiv) + 2.0) as f32;
                    bl.d[1] = bl.d[0];
                }
                b.base.set(key::TARGETSIZE, &[0.0]);
                b.values.set(key::TARGETSIZE, &[0.0]);
                bl.a[1] = bl.target.map_or(start, |t| v3(t.0));
                // the engine normalizes A[1] − A[1] (both operands the same point): (1, 0, 0).
                let d = normalize(sub(bl.a[1], bl.a[1]));
                bl.side = [-d[1], d[2], -d[0]];
            }
            b.base.set(key::BIRTHRATE, &[rate]);
            b.values.set(key::BIRTHRATE, &[rate]);
            let t = bl.target.map_or(start, |t| v3(t.0));
            bl.last_dir = sub(t, v3(b.pos));
            bl.last_pos = v3(b.pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particles::{EmitterDef, ParticleBlend, Placement, Update, Values};

    fn bolt(branches: u32) -> Emitter {
        let def = EmitterDef {
            update: Update::Lightning,
            render: Render::Linked,
            blend: ParticleBlend::Lighten,
            spawn_type: 0,
            flags: 0x102,
            grid: (1, 1),
            texture: "fx_lightning".into(),
            chunk: None,
            two_sided: false,
            looping: false,
            render_order: 0,
            branch_count: branches,
            smoothing: false,
            frame_blending: false,
        };
        let mut v = Values::default();
        for (k, x) in [
            (key::LIGHTNING_DELAY, 0.05),
            (key::LIGHTNING_RADIUS, 0.2),
            (key::LIGHTNING_SCALE, 0.4),
            (key::LIGHTNING_SUBDIV, 3.0),
            (key::LIGHTNING_ZIGZAG, 15.0),
            (key::NUM_CONTROL_PTS, 0.4),
            (key::CONTROLPT_RADIUS, 0.7),
            (key::CONTROLPT_DELAY, 0.1),
            (key::TANGENT_SPREAD, 20.0),
            (key::TANGENT_LENGTH, 0.3),
            (key::SIZE_START, 0.1),
            (key::LIFE_EXP, 1.0),
        ] {
            v.set(k, &[x]);
        }
        Emitter::new(def, v)
    }

    fn at(target: Vec3) -> Placement<'static> {
        Placement { world: glam::Mat4::IDENTITY, gob: None, scale: 1.0, target: Some((target, Quat::IDENTITY)), local: Quat::IDENTITY, wind: None, fade: None }
    }

    #[test]
    fn a_bolt_spans_emitter_to_target() {
        let mut e = bolt(0);
        let mut rand = MsvcRand::seed(1);
        let target = Vec3::new(0.0, 4.0, 0.0);
        for _ in 0..30 {
            e.step(&at(target), 1.0 / 30.0, &mut rand);
        }
        // distance 4 × subdiv 3 + 2 particles, first at the emitter, last at the target.
        assert_eq!(e.particles.len(), 14);
        assert_eq!(e.particles[0].pos, Vec3::ZERO);
        assert_eq!(e.particles[13].pos, target);
        // Every point stays near the line (control points within 0.7, tangents 0.3).
        for p in &e.particles {
            assert!(p.pos.x.abs() < 2.0 && p.pos.z.abs() < 2.0 && p.pos.y > -1.0 && p.pos.y < 5.0, "{:?}", p.pos);
        }
        let l = e.lightning.as_ref().unwrap();
        // ftol(4 × 0.4 + 0.5) + 2 control points.
        assert_eq!(l.c.len(), 4);
    }

    #[test]
    fn a_target_at_the_emitter_keeps_the_zero_bolt() {
        let mut e = bolt(0);
        e.lightning.as_mut().unwrap().local = Quat::IDENTITY;
        e.place_at_target(Some((Vec3::ZERO, Quat::IDENTITY)));
        assert_eq!(e.radius, 0.0);
        let l = e.lightning.as_ref().unwrap();
        assert_eq!(l.side.map(f32::to_bits), [(-0.0f32).to_bits(), 0, (-0.0f32).to_bits()]);
        assert_eq!(l.a, [[0.0; 3]; 2]);
        // The far tangent: normalize's (1, 0, 0) under 1e-9, times tangentLength.
        let tl = e.v(key::TANGENT_LENGTH);
        assert_eq!(l.f[1], [tl, 0.0, 0.0]);
        // A target 4 away: the distance, and the side from the bolt times 1 / distance.
        let mut far = bolt(0);
        far.place_at_target(Some((Vec3::new(0.0, 4.0, 0.0), Quat::IDENTITY)));
        assert_eq!(far.radius, 4.0);
        assert_eq!(far.lightning.as_ref().unwrap().side, [-1.0, 0.0, -0.0]);
    }

    #[test]
    fn branches_start_on_the_bolt() {
        let mut e = bolt(3);
        let mut rand = MsvcRand::seed(7);
        let target = Vec3::new(5.0, 0.0, 0.0);
        let mut seen = 0;
        for _ in 0..60 {
            e.step(&at(target), 1.0 / 30.0, &mut rand);
            let l = e.lightning.as_ref().unwrap();
            for (i, b) in l.branches.iter().take(l.active).enumerate() {
                if b.particles.is_empty() {
                    continue;
                }
                seen += 1;
                let idx = l.starts[i] as usize;
                let start = Vec3::from(add(l.offsets[idx], v3(e.particles[idx].pos)));
                assert!((b.particles[0].pos - start).length() < 1e-4, "{:?} {:?}", b.particles[0].pos, start);
                assert!(b.v(key::SIZE_START) < 0.1);
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn the_weights_are_expected_double_chains() {
        // : v = 1 − u stored, then (v·v)·v, ((u·3)·v)·v, ((u·3)·u)·v, (u·u)·u
        // on the stack, stored once each.
        let u = 0.3f32;
        let v = (1.0 - u as f64) as f32;
        let (ud, vd) = (u as f64, v as f64);
        assert_eq!(weights(u), [(vd * vd * vd) as f32, (ud * 3.0 * vd * vd) as f32, (ud * 3.0 * ud * vd) as f32, (ud * ud * ud) as f32]);
        assert_eq!(slopes(u), [(vd * -3.0 * vd) as f32, ((vd * 3.0) * (1.0 - ud * 3.0)) as f32, ((ud * 3.0) * (2.0 - ud * 3.0)) as f32, (ud * 3.0 * ud) as f32]);
        // The weights sum to 1 and the end points come out whole.
        assert_eq!(weights(0.0), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(weights(1.0), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_short_branch_side_is_expected_zero_normalized() {
        // UpdateBranches : both operands of the difference are the branch's A[1], so
        // normalize gives (1, 0, 0) and the side vector (−0, 0, −1).
        let d = normalize(sub([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]));
        assert_eq!(d, [1.0, 0.0, 0.0]);
        let side = [-d[1], d[2], -d[0]];
        assert_eq!(side.map(f32::to_bits), [(-0.0f32).to_bits(), 0, (-1.0f32).to_bits()]);
    }

    #[test]
    fn a_particle_taken_back_keeps_its_fields() {
        // Update : a particle from the free list is not initialized again.
        let mut e = bolt(0);
        let mut rand = MsvcRand::seed(3);
        let target = Vec3::new(0.0, 2.0, 0.0);
        e.step(&at(target), 0.05, &mut rand);
        let n = e.particles.len();
        e.values.set(key::BIRTHRATE, &[2.0]);
        e.lightning_update(0.05, 1.0, &mut rand);
        assert_eq!(e.particles.len(), 2);
        let freed = e.lightning.as_ref().unwrap().free.clone();
        assert_eq!(freed.len(), n - 2);
        assert_eq!(e.pool, n - 2);
        e.values.set(key::BIRTHRATE, &[3.0]);
        let l = e.lightning.take().unwrap();
        let back = l.free.last().unwrap().clone();
        e.lightning = Some(l);
        e.lightning_update(0.0, 1.0, &mut rand);
        assert_eq!(e.particles.len(), 3);
        // Its age moved on by dt (0) and its frame fields are its own.
        assert_eq!(e.particles[2].frame, back.frame);
        assert_eq!(e.particles[2].dir, back.dir);
    }

    #[test]
    fn a_new_bolt_is_as_initialize_leaves_it() {
        let mut e = bolt(3);
        e.base.set(key::XSIZE, &[5.0]);
        let l = Lightning::new(&e);
        assert_eq!((l.zig_timer, l.ctl_timer, l.branch, l.part_scale), (10000.0, 10000.0, false, 1.0));
        assert_eq!(l.branches.len(), 3);
        for b in &l.branches {
            let bl = b.lightning.as_ref().unwrap();
            assert!(bl.branch && bl.branches.is_empty() && bl.free.is_empty());
            for list in [&bl.a, &bl.b, &bl.c, &bl.d, &bl.e, &bl.f] {
                assert_eq!(list, &vec![[0.0f32; 3]; 2]);
            }
            assert_eq!((b.v(key::XSIZE), b.v(key::YSIZE), b.v(key::TARGETSIZE)), (0.0, 0.0, 0.0));
            assert_eq!((bl.zig_timer, bl.ctl_timer), (0.05, 0.1));
            assert_eq!(bl.target, Some((Vec3::ZERO, Quat::IDENTITY)));
            assert_eq!(b.def.branch_count, 0);
        }
    }

    #[test]
    fn the_helpers_match_the_engine() {
        // YawPitchRoll(0, 90, 0) turns Y onto Z (pitch about X).
        let q = yaw_pitch_roll(0.0, 90.0, 0.0);
        let r = turn(q, [0.0, 1.0, 0.0]);
        assert!((r[0]).abs() < 1e-5 && (r[1]).abs() < 1e-5 && (r[2] - 1.0).abs() < 1e-5);
        // The identity shortcut leaves a vector bit for bit.
        assert_eq!(turn([1.0, 0.0, 0.0, 0.0], [0.1, 0.2, 0.3]), [0.1, 0.2, 0.3]);
        assert_eq!(zdir([1.0, 0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
        // The segment parameter is held to 1.
        assert_eq!(segment_u(1.0, 0.0, 0.5), 1.0);
    }

    #[test]
    fn empty_or_late_target_lightning_never_panics_or_loops() {
        let mut e = bolt(0);
        let mut rand = MsvcRand::seed(7);
        // Simulate Force Shock ticking once before target resolves (`target = None` -> control points empty).
        e.lightning = Some(Box::new(Lightning::new(&e)));
        e.lightning_update(0.033, 1.0, &mut rand);
        assert!(e.particles.is_empty());
        // Direct safety checks on interior/first/last segment builders when lists have < 2 entries.
        let mut empty_l = Lightning::new(&e);
        empty_l.a.clear();
        empty_l.c.clear();
        empty_l.d.clear();
        empty_l.f.clear();
        e.blend_interior(&mut empty_l);
        e.lay_first_segment(&mut empty_l);
        e.lay_last_segment(&mut empty_l);
        // Now target arrives on a later frame: place_at_target + lightning_update succeed cleanly.
        e.lightning.as_mut().unwrap().target = Some((Vec3::new(0.0, 5.0, 1.0), Quat::IDENTITY));
        e.place_at_target(Some((Vec3::new(0.0, 5.0, 1.0), Quat::IDENTITY)));
        e.lightning_update(0.033, 1.0, &mut rand);
        assert!(!e.particles.is_empty());
    }

    #[test]
    fn extreme_distance_lightning_caps_control_points_and_particles() {
        let mut e = bolt(2);
        let mut rand = MsvcRand::seed(7);
        e.values.set(key::LIGHTNING_SUBDIV, &[10.0]);
        e.values.set(key::NUM_CONTROL_PTS, &[4.0]);
        let far = Vec3::new(0.0, 500.0, 0.0);
        e.lightning.as_mut().unwrap().target = Some((far, Quat::IDENTITY));
        e.place_at_target(Some((far, Quat::IDENTITY)));
        assert!(e.lightning.as_ref().unwrap().a.len() <= 26, "control points must stay capped");
        e.lightning_update(0.033, 1.0, &mut rand);
        assert!(e.particles.len() <= 128, "particle count must stay capped (got {})", e.particles.len());
    }
}
