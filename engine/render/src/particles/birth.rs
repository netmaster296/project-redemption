// The transcriptions keep the game's compare order (it decides what a NaN gives).
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use glam::Vec3;

use super::x87::{dot, from_quat, ftol, magnitude, normalize, quaternion, scale, sub, to_quat, turn_by, w, ydir, zdir};
use super::{Emitter, Particle, flag, key};
use crate::grass::MsvcRand;

/// The f32 0.01 the draws' hundredths are scaled by (0x987... widened: 0.009999999776482582).
const HUNDREDTH: f64 = 0.01f32 as f64;
/// The dead-space loop's quarter turns: the double 1.57079632 and
/// f32(π/2) widened.
pub const QUARTER_D: f64 = f64::from_bits(0x3ff9_21fb_5271_3c02);
const QUARTER_F: f64 = std::f32::consts::FRAC_PI_2 as f64;
/// The dead-space turn gives up after this many tries (the engine would loop for ever: its
/// target can be out of reach, and the game would hang there).
const DEAD_SPACE_TRIES: usize = 10_000;

impl Emitter {
    pub fn initialize(&self, p: &mut Particle, dt: f32, scale_by: f32, rand: &mut MsvcRand) -> bool {
        p.stuck = false;
        p.rot = 0.0;
        p.frame_clock = 0.0;
        p.age = 0.0;
        p.frame_mark = 0.0;
        p.q = self.quat;
        p.inherit_speed = 0.0;
        p.inherit_dir = Vec3::ZERO;
        p.frame = ftol(w(self.v(key::FRAME_START)));
        // randvel: up to randvel × 100 hundredths, an odd second draw negating.
        let randvel = self.v(key::RANDVEL);
        let mut extra = 0i32;
        if w(randvel) > 0.01 {
            let r = rand.rand();
            let range = ftol(w(randvel) * 100.0);
            // A range of 0 (a randvel just over 0.01 can't give one) would divide by zero.
            extra = if range != 0 { r % range } else { 0 };
            if rand.rand() & 1 > 0 {
                extra = -extra;
            }
        }
        let xs = ftol((w(self.v(key::XSIZE)) * 100.0) * w(scale_by));
        let ys = ftol((w(self.v(key::YSIZE)) * 100.0) * w(scale_by));
        p.pos = if xs == 0 && ys == 0 { self.pos } else { self.random_position(xs, ys, rand) };
        p.prev = p.pos;
        if self.def.has(flag::INHERIT_VEL) {
            self.inherit_velocity(p, dt);
        }
        let gave_up = self.v(key::SPREAD) != 0.0 && self.spread(p, rand);
        p.dir = Vec3::from(zdir(from_quat(p.q)));
        let speed = ((extra as f64) * HUNDREDTH + w(self.v(key::VELOCITY))) as f32;
        p.vel = Vec3::from(scale(speed, p.dir.to_array()));
        gave_up
    }

    /// The dispatch table's initialize of a new or reused particle: a chunk
    /// emitter's ChunkyParticle runs, Particle::initialize with a scale of 1 (its Gob
    /// is then added to the scene, scaled by `scale` and plays "impact": the scene's part); a
    /// plain particle initializes with `scale`.
    pub fn initialize_virtual(&self, p: &mut Particle, dt: f32, scale_by: f32, rand: &mut MsvcRand) {
        let s = if self.def.chunk.is_some() { 1.0 } else { scale_by };
        self.initialize(p, dt, s, rand);
    }
}

/// A chunk particle's Gob.
pub trait ChunkGob {
    fn add_to_scene(&mut self);
    /// dispatch table (the Gob's scale) with the scale and 1.
    fn set_scale(&mut self, scale: f32, flag: u32);
    /// dispatch table (Gob::PlayAnimation).
    fn play_animation(&mut self, name: &str, speed: f32, flags: u32, start: f32);
}

pub fn chunk_gob_start(gob: Option<&mut dyn ChunkGob>, scale: f32) {
    if let Some(g) = gob {
        g.add_to_scene();
        g.set_scale(scale, 1);
        g.play_animation("impact", 1.0, 1, 0.0);
    }
}

impl Emitter {
    /// Particle::randomPosition: a point of the xsize by ysize rectangle (in
    /// centimetres) about the emitter, in its x and y axes: (rand × rand) % ftol(size ×
    /// 0.5) per axis (0 for a size of 0 or less), then an odd draw negates each.
    pub fn random_position(&self, xs: i32, ys: i32, rand: &mut MsvcRand) -> Vec3 {
        let mut pick = |size: i32| -> i32 {
            if size <= 0 {
                return 0;
            }
            let a = rand.rand();
            let b = rand.rand();
            let half = ftol(size as f64 * 0.5);
            // A half of 0 (a size of 1) divides by zero in the engine.
            if half == 0 { 0 } else { a.wrapping_mul(b) % half }
        };
        let mut a = pick(xs);
        let mut b = pick(ys);
        if rand.rand() & 1 > 0 {
            a = -a;
        }
        if rand.rand() & 1 > 0 {
            b = -b;
        }
        let k = 0.0001f32 as f64;
        let fb = (b as f64 * k) as f32;
        let fa = (a as f64 * k) as f32;
        let along_y = scale(fb, self.axes[1].to_array());
        let along_x = scale(fa, self.axes[0].to_array());
        let at = super::x87::add(self.pos.to_array(), along_x);
        Vec3::from(super::x87::add(at, along_y))
    }

    pub fn inherit_velocity(&self, p: &mut Particle, dt: f32) {
        let turned = sub(self.axes[2].to_array(), zdir(from_quat(self.prev_quat)));
        let reach = sub(self.pos.to_array(), p.pos.to_array());
        let inv = if dt > 0.0 { (1.0 / w(dt)) as f32 } else { 0.01f32 };
        let length = magnitude(reach);
        let swing = scale(inv, scale(length, turned));
        let moved = scale(inv, sub(self.pos.to_array(), self.prev_pos.to_array()));
        let dir = super::x87::add(moved, swing);
        let speed = magnitude(dir);
        p.inherit_speed = speed;
        p.inherit_dir = if speed != 0.0 {
            let k = (1.0 / w(speed)) as f32;
            Vec3::new(k * dir[0], k * dir[1], k * dir[2])
        } else {
            Vec3::ZERO
        };
    }

    /// the spread (its live part: the rest of the function sits behind a local
    /// set to 1 just before it is tested): a tilt of `rand % (ftol(spread / 2 × 100) + 1)`
    /// hundredths of a radian about the emitter's x axis, then `rand % 628` hundredths about
    /// its z axis, each as `q = R · q`; then, with dead_space set, the orientation is turned
    /// about `v × y` (v the camera's line to the particle, y the orientation's y axis) until
    /// `|v · y| ≥ cos(1.57079632 − dead_space)`, each try turning the original by
    /// `(d − π/2) + dead_space` (`(dead_space + π/2) − d` for the first, negative d). True when
    /// the turn gave up after DEAD_SPACE_TRIES.
    pub fn spread(&self, p: &mut Particle, rand: &mut MsvcRand) -> bool {
        let half = (w(self.v(key::SPREAD)) * 0.5) as f32;
        let to_particle = normalize(sub(p.pos.to_array(), self.camera.to_array()));
        let r = rand.rand();
        // A divisor of 0 (a spread of -0.03 or less) divides by zero in the engine (#DE).
        let n = ftol(w(half) * 100.0).wrapping_add(1);
        let tilt = if n == 0 { 0 } else { r % n };
        let angle = (w(tilt as f32) * HUNDREDTH) as f32;
        let q = turn_by(quaternion(self.axes[0].to_array(), angle), from_quat(p.q));
        let spin = rand.rand() % 628;
        let angle = (w(spin as f32) * HUNDREDTH) as f32;
        let mut q = turn_by(quaternion(self.axes[2].to_array(), angle), q);
        let dead_space = self.values.1.dead_space;
        let mut gave_up = false;
        if dead_space != 0.0 {
            let mut d = dot(to_particle, ydir(q));
            let original = q;
            let y = ydir(original);
            let axis = [
                ((w(y[2]) * w(to_particle[1])) - (w(y[1]) * w(to_particle[2]))) as f32,
                ((w(y[0]) * w(to_particle[2])) - (w(y[2]) * w(to_particle[0]))) as f32,
                ((w(y[1]) * w(to_particle[0])) - (w(y[0]) * w(to_particle[1]))) as f32,
            ];
            let mut candidate = original;
            gave_up = true;
            for _ in 0..DEAD_SPACE_TRIES {
                let m = if d < 0.0 { -d } else { d };
                let reach = (QUARTER_D - w(dead_space)).cos();
                // Out once the cosine is no longer above |d| (or a NaN).
                if !(reach > w(m)) {
                    gave_up = false;
                    break;
                }
                let angle = if !(d < 0.0) { ((w(d) - QUARTER_F) + w(dead_space)) as f32 } else { ((w(dead_space) + QUARTER_F) - w(d)) as f32 };
                candidate = turn_by(quaternion(axis, angle), original);
                let e = dot(to_particle, ydir(candidate));
                d = if e < 0.0 { -e } else { e };
            }
            q = candidate;
        }
        p.q = to_quat(q);
        gave_up
    }
}
