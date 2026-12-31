//! 5-layer skeleton [`PoseGraph`] with true dual-clip rest-pose crossfades, per-layer
//! [`BoneMask`] isolation, additive flinch/recoil blending, and procedural head-turn/viseme
//! overlays.
//!
//! Fixes three structural limitations of vanilla `Scene::update`:
//! 1. **Rest-pose initialization (fixes B11)**: every clip evaluates cleanly on top of `rest`
//!    and crossfades via dual-clip evaluation (`outgoing -> incoming`), so unkeyed bones never
//!    freeze permanently in an earlier clip's pose.
//! 2. **5 explicit layers (fixes B10)**:
//!    - `0` [`LayerSlot::BaseLocomotion`]: idle, form stances (`g2r2..g2r7`), walk/run/strafe
//!    - `1` [`LayerSlot::FullAction`]: combo swings, dodges, flips, knockdowns, counters
//!    - `2` [`LayerSlot::UpperBody`]: moving guard, Force cast, quick-draw (`torso_g` mask)
//!    - `3` [`LayerSlot::AdditiveReact`]: non-interrupting flinch / blade recoil (additive delta)
//!    - `4` [`LayerSlot::Procedural`]: `hturn_g` look-at + `"talk"` lip-sync viseme + overrides
//! 3. **Compiled [`ClipBinding`] cache (fixes B12 & B13)**: bone indices and cumulative
//!    supermodel `animation_scale` are compiled once per clip instead of scanning node names
//!    linearly every frame.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{Quat, Vec3};
use tsl_formats::mdl::{Animation, Model};

use crate::manifest::plain_chain_animation_scales;
use crate::mask::{BoneMask, MaskPreset};
use crate::pose::{AnimPose, ClipBinding};

/// The 5 ordered evaluation layers of [`PoseGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum LayerSlot {
    /// Base locomotion / idle / lightsaber form stance.
    BaseLocomotion = 0,
    /// Full-body combat action (combo attacks, evades, knockdowns, paired counters).
    FullAction = 1,
    /// Upper-body masked overlay (moving guard, Force cast, weapon draw on `torso_g`).
    UpperBody = 2,
    /// Additive hit flinch / blade recoil / guard impact (`sample(t) - sample(0)`).
    AdditiveReact = 3,
    /// Procedural post-pass (`hturn_g` head-turn, lip-sync `"talk"` viseme, direct overrides).
    Procedural = 4,
}

/// How a clip layer combines with the accumulated pose below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// Lerp positions/scales and slerp rotations toward the layer's pose.
    Override,
    /// Apply `(sample(t) - sample(0.0))` additively onto the pose below.
    Additive,
}

/// Maximum clamped per-bone angular velocity (rad/s) accepted by quintic inertialization.
/// Prevents teleport/wrap spikes from exploding rotation offsets.
pub const MAX_INERTIAL_ANGULAR_VEL_RAD_S: f32 = 22.0;

/// Maximum clamped per-bone local linear velocity (m/s) accepted by quintic inertialization.
pub const MAX_INERTIAL_LINEAR_VEL_M_S: f32 = 12.0;

/// Minimum frame delta (s) used for finite-difference velocity capture.
const MIN_VEL_DT_S: f32 = 1.0 / 240.0;

/// Maximum frame delta (s) before outgoing velocity is considered stale and zeroed.
const MAX_VEL_DT_S: f32 = 0.10;

/// Maximum non-root translation offset (m) allowed into inertialization (guards teleports).
const MAX_POS_OFFSET_M: f32 = 0.45;

/// Maximum vertical `rootdummy` Z offset (m) allowed into inertialization (guards floor resets).
const MAX_ROOT_Z_OFFSET_M: f32 = 0.35;

/// Returns true for robe/sleeve/cloth bones simulated directly by [`RobeClothSim`](crate::RobeClothSim)
/// so inertialization never double-lags or pops simulated cloth chains.
#[inline]
pub fn is_cloth_bone_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("frobe")
        || lower.starts_with("lrobe")
        || lower.starts_with("rrobe")
        || lower.starts_with("mrobe")
        || lower.starts_with("lsleeve")
        || lower.starts_with("rsleeve")
        || lower.starts_with("cape")
        || lower.starts_with("cloak")
        || lower.starts_with("lekkul")
        || lower.starts_with("lekkur")
        || lower.starts_with("tentacle")
}

/// Converts a unit quaternion (shortest-arc hemisphere checked) to its SO(3) rotation vector `axis * angle`.
#[inline]
fn quat_to_rotvec(mut q: Quat) -> Vec3 {
    let len_sq = q.length_squared();
    if !len_sq.is_finite() || len_sq <= 1e-12 {
        return Vec3::ZERO;
    }
    q = q.normalize();
    if q.w < 0.0 {
        q = -q;
    }
    let v = Vec3::new(q.x, q.y, q.z);
    let sin_half = v.length();
    if sin_half < 1e-6 {
        // Small-angle exact limit: 2 * xyz / w.
        return v * (2.0 / q.w.max(1e-6));
    }
    let angle = 2.0 * sin_half.atan2(q.w);
    v * (angle / sin_half)
}

/// Converts an SO(3) rotation vector `axis * angle` back into a unit quaternion.
#[inline]
fn rotvec_to_quat(r: Vec3) -> Quat {
    if !r.is_finite() {
        return Quat::IDENTITY;
    }
    let theta_sq = r.length_squared();
    if theta_sq < 1e-10 {
        let h = r * 0.5;
        let q = Quat::from_xyzw(h.x, h.y, h.z, 1.0);
        return q.normalize();
    }
    let theta = theta_sq.sqrt();
    let half = 0.5 * theta;
    let s = half.sin() / theta;
    Quat::from_xyzw(r.x * s, r.y * s, r.z * s, half.cos()).normalize()
}

/// Singularity-free inverse left Jacobian `J_l^{-1}(r) * omega` on SO(3).
///
/// Maps spatial angular velocity `omega` of `dq(t) = exp(omega * t) * exp(r0)` exactly into
/// the tangent-space derivative `dr/dt` of `exp(r(t))` even at large rotation offsets up to `pi`.
#[inline]
fn left_jacobian_inv(r: Vec3, omega: Vec3) -> Vec3 {
    let theta_sq = r.length_squared();
    let rxw = r.cross(omega);
    let rxrxw = r.cross(rxw);
    if theta_sq < 1e-6 {
        return omega - 0.5 * rxw + (1.0 / 12.0) * rxrxw;
    }
    let theta = theta_sq.sqrt();
    let half = 0.5 * theta;
    let sin_h = half.sin();
    let cos_h = half.cos();
    let c = if sin_h.abs() < 1e-6 {
        1.0 / 12.0
    } else {
        1.0 / theta_sq - cos_h / (2.0 * theta * sin_h)
    };
    omega - 0.5 * rxw + c * rxrxw
}

/// Normalized-time C² Quintic Inertialization coefficients (Bolsover / Gears 5 / UE5).
///
/// Evaluates `s * (A*u^5 + B*u^4 + C*u^3 + (a0/2)*u^2 + v0*u + x0)` where `u = t / t1 in [0, 1]`,
/// guaranteeing:
/// - `x(0) = x0`, `x'(0) = v0` (exact C¹ velocity preservation!)
/// - `x(t1) = 0`, `x'(t1) = 0`, `x''(t1) = 0` (exact C² smooth arrival!)
/// - Zero overshoot past `0.0` via Bolsover's `t1 = min(duration, -5*x0/v0)` and acceleration clamp
/// - Exact reduction to Perlin's C² smootherstep `(1 - smootherstep(u)) * x0` when `v0 == 0`!
const RUN_TO_STANCE_MIN_BRAKE_S: f32 = 0.28;
const BRAKE_MAX_ROT_OVERSHOOT_RAD: f32 = 0.14;
const BRAKE_MAX_POS_OVERSHOOT_M: f32 = 0.025;

#[inline]
fn is_run_locomotion_clip(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.contains("run") && !low.contains("stance") && !low.contains("guard") && !low.contains("shoot")
}

/// Matches KOTOR II ready/form stances (`g1r1`, `g2r1..g2r7`, `g3r1`, `g4r1`, `g8r1`, `g10r1`,
/// `b5r1..b7r1`) in addition to authored `*stance*`, `pause*`, `cpause*`, `ready*`, and stealth
/// crouch idles (`cwalk`, `stealth`).
#[inline]
fn is_kotor_ready_stance_code(low: &str) -> bool {
    let bytes = low.as_bytes();
    if bytes.len() < 4 || (bytes[0] != b'g' && bytes[0] != b'b') {
        return false;
    }
    let Some(r_pos) = bytes[1..].iter().position(|&b| b == b'r').map(|i| i + 1) else {
        return false;
    };
    if r_pos <= 1 || r_pos + 1 >= bytes.len() {
        return false;
    }
    bytes[1..r_pos].iter().all(|b| b.is_ascii_digit())
        && bytes[r_pos + 1..].iter().all(|b| b.is_ascii_digit())
}

#[inline]
fn is_stance_or_idle_clip(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.contains("stance")
        || low.starts_with("pause")
        || low.starts_with("cpause")
        || low.starts_with("ready")
        || low == "cwalk"
        || low == "stealth"
        || is_kotor_ready_stance_code(&low)
}

#[derive(Clone, Copy, Debug, Default)]
struct QuinticChannel {
    t1: f32,
    sign: f32,
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
    clamp_zero: bool,
}

impl QuinticChannel {
    const ZERO: Self = Self {
        t1: 0.0,
        sign: 1.0,
        a: 0.0,
        b: 0.0,
        c: 0.0,
        d: 0.0,
        e: 0.0,
        f: 0.0,
        clamp_zero: true,
    };

    #[inline]
    fn from_initial(x0: f32, v0: f32, duration: f32) -> Self {
        Self::from_initial_inner(x0, v0, duration, None)
    }

    #[inline]
    fn from_initial_weighted_brake(x0: f32, v0: f32, duration: f32, max_overshoot: f32) -> Self {
        Self::from_initial_inner(x0, v0, duration, Some(max_overshoot))
    }

    #[inline]
    fn from_initial_inner(x0: f32, v0: f32, duration: f32, max_overshoot: Option<f32>) -> Self {
        if !x0.is_finite() || !v0.is_finite() || !duration.is_finite() || duration <= 1e-5 {
            return Self::ZERO;
        }
        if x0.abs() < 1e-6 && v0.abs() < 1e-4 {
            return Self::ZERO;
        }
        let sign = if x0 != 0.0 { x0.signum() } else { v0.signum() };
        let x = (x0 * sign).max(0.0);
        let mut v = v0 * sign;
        let mut clamp_zero = true;

        let (t1, a_norm) = if x > 0.0 && v < 0.0 {
            let t1_bolsover = -5.0 * x / v;
            if let Some(cap) = max_overshoot
                && cap.is_finite()
                && cap > 0.0
                && t1_bolsover < duration * 0.55
            {
                // Weighted momentum-carry braking (C2 quintic with f''(0) = 0 over full duration):
                // eliminates Bolsover's sub-frame brick-wall deceleration spike when a sprinting
                // limb crosses near stance while bounding peak overshoot strictly <= `cap`
                // (exact closed-form max at u = 1/3 is (16/81) * |v| * duration).
                let v_cap = (cap * (81.0 / 16.0)) / duration;
                v = v.max(-v_cap);
                clamp_zero = false;
                (duration, 0.0)
            } else {
                // Exact Bolsover zero-overshoot clamp when outgoing velocity moves toward zero.
                let t1_eff = duration.min(t1_bolsover);
                if t1_eff <= 1e-5 {
                    return Self::ZERO;
                }
                let v_norm = v * t1_eff;
                let a_n = (-8.0 * v_norm - 20.0 * x).max(0.0);
                (t1_eff, a_n)
            }
        } else {
            if let Some(cap) = max_overshoot
                && cap.is_finite()
                && cap > 0.0
                && v > 0.0
            {
                // Cap outward velocity excursion on weighted braking so a sprinting limb moving
                // away from stance at stop time never flings more than `cap` past its start pose.
                let v_cap = (cap * (81.0 / 16.0)) / duration;
                v = v.min(v_cap);
            }
            (duration, 0.0)
        };

        let v_norm = v * t1;
        Self {
            t1,
            sign,
            a: -(a_norm + 6.0 * v_norm + 12.0 * x) * 0.5,
            b: (3.0 * a_norm + 16.0 * v_norm + 30.0 * x) * 0.5,
            c: -(3.0 * a_norm + 12.0 * v_norm + 20.0 * x) * 0.5,
            d: 0.5 * a_norm,
            e: v_norm,
            f: x,
            clamp_zero,
        }
    }

    #[inline]
    fn is_active(&self, elapsed: f32) -> bool {
        self.t1 > 0.0 && elapsed < self.t1
    }

    #[inline]
    fn eval(&self, elapsed: f32) -> f32 {
        if self.t1 <= 0.0 || elapsed >= self.t1 {
            return 0.0;
        }
        let u = (elapsed / self.t1).clamp(0.0, 1.0);
        let raw = ((((self.a * u + self.b) * u + self.c) * u + self.d) * u + self.e) * u + self.f;
        let val = if self.clamp_zero { raw.max(0.0) } else { raw };
        self.sign * val
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BoneInertialOffset {
    pos: [QuinticChannel; 3],
    rot: [QuinticChannel; 3],
    scale: QuinticChannel,
    active: bool,
}

impl BoneInertialOffset {
    const ZERO: Self = Self {
        pos: [QuinticChannel::ZERO; 3],
        rot: [QuinticChannel::ZERO; 3],
        scale: QuinticChannel::ZERO,
        active: false,
    };

    #[inline]
    fn is_active(&self, elapsed: f32) -> bool {
        self.active
            && (self.pos[0].is_active(elapsed)
                || self.pos[1].is_active(elapsed)
                || self.pos[2].is_active(elapsed)
                || self.rot[0].is_active(elapsed)
                || self.rot[1].is_active(elapsed)
                || self.rot[2].is_active(elapsed)
                || self.scale.is_active(elapsed))
    }
}

#[derive(Clone, Copy, Debug)]
struct PendingInertial {
    duration: f32,
    elapsed: f32,
    weighted_brake: bool,
}

#[derive(Clone, Debug, Default)]
struct InertialState {
    offsets: Vec<BoneInertialOffset>,
    elapsed: f32,
    max_duration: f32,
    active: bool,
    active_bone_count: usize,
}

impl InertialState {
    fn resize(&mut self, node_count: usize) {
        self.offsets.clear();
        self.offsets.resize(node_count, BoneInertialOffset::ZERO);
        self.clear();
    }

    fn clear(&mut self) {
        self.elapsed = 0.0;
        self.max_duration = 0.0;
        self.active = false;
        self.active_bone_count = 0;
    }

    fn step(&mut self, dt: f32) {
        if !self.active || dt <= 0.0 {
            return;
        }
        self.elapsed += dt;
        if self.elapsed >= self.max_duration {
            self.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger(
        &mut self,
        out_pose: &AnimPose,
        out_pos_vel: &[Vec3],
        out_ang_vel: &[Vec3],
        in_pose_0: &AnimPose,
        in_pos_vel: &[Vec3],
        in_ang_vel: &[Vec3],
        duration: f32,
        initial_elapsed: f32,
        weighted_brake: bool,
        cloth_flags: &[bool],
        rootdummy_node: Option<usize>,
    ) {
        let n = out_pose.local.len().min(in_pose_0.local.len());
        if self.offsets.len() != n {
            self.offsets.resize(n, BoneInertialOffset::ZERO);
        }
        if !duration.is_finite() || duration <= 1e-5 || initial_elapsed >= duration {
            self.clear();
            return;
        }
        self.elapsed = initial_elapsed.max(0.0);
        self.max_duration = duration;
        let mut active_bones = 0usize;

        for i in 0..n {
            if cloth_flags.get(i).copied().unwrap_or(false) {
                self.offsets[i] = BoneInertialOffset::ZERO;
                continue;
            }
            let is_root = rootdummy_node == Some(i);

            // Translation offset & relative velocity (skip rootdummy XY and guard teleports).
            let mut dx0 = out_pose.local[i].0 - in_pose_0.local[i].0;
            let mut dv0 = out_pos_vel.get(i).copied().unwrap_or(Vec3::ZERO)
                - in_pos_vel.get(i).copied().unwrap_or(Vec3::ZERO);
            if !dx0.is_finite() || !dv0.is_finite() {
                dx0 = Vec3::ZERO;
                dv0 = Vec3::ZERO;
            }
            if is_root {
                dx0.x = 0.0;
                dx0.y = 0.0;
                dv0.x = 0.0;
                dv0.y = 0.0;
                if dx0.z.abs() > MAX_ROOT_Z_OFFSET_M {
                    dx0.z = 0.0;
                    dv0.z = 0.0;
                }
            } else if dx0.length() > MAX_POS_OFFSET_M {
                dx0 = Vec3::ZERO;
                dv0 = Vec3::ZERO;
            }
            dv0 = dv0.clamp_length_max(MAX_INERTIAL_LINEAR_VEL_M_S * 2.0);

            let pos = if weighted_brake {
                [
                    QuinticChannel::from_initial_weighted_brake(dx0.x, dv0.x, duration, BRAKE_MAX_POS_OVERSHOOT_M),
                    QuinticChannel::from_initial_weighted_brake(dx0.y, dv0.y, duration, BRAKE_MAX_POS_OVERSHOOT_M),
                    QuinticChannel::from_initial_weighted_brake(dx0.z, dv0.z, duration, BRAKE_MAX_POS_OVERSHOOT_M),
                ]
            } else {
                [
                    QuinticChannel::from_initial(dx0.x, dv0.x, duration),
                    QuinticChannel::from_initial(dx0.y, dv0.y, duration),
                    QuinticChannel::from_initial(dx0.z, dv0.z, duration),
                ]
            };

            // Orientation offset (shortest-arc hemisphere checked) & exact SO(3) tangent velocity.
            let q_out = if out_pose.local[i].1.length_squared() > 1e-12 {
                out_pose.local[i].1.normalize()
            } else {
                Quat::IDENTITY
            };
            let mut q_in = if in_pose_0.local[i].1.length_squared() > 1e-12 {
                in_pose_0.local[i].1.normalize()
            } else {
                Quat::IDENTITY
            };
            if q_out.dot(q_in) < 0.0 {
                q_in = -q_in;
            }
            let mut dq0 = q_out * q_in.conjugate();
            if dq0.w < 0.0 {
                dq0 = -dq0;
            }
            let r0 = quat_to_rotvec(dq0);
            let w_out = out_ang_vel.get(i).copied().unwrap_or(Vec3::ZERO);
            let w_in = in_ang_vel.get(i).copied().unwrap_or(Vec3::ZERO);
            let mut dw_spatial = w_out - dq0 * w_in;
            // When chaining into a high-speed 360° root spin (|w_in| > 8 rad/s), damp rootdummy's
            // velocity-mismatch impulse so quintic inertialization blends the entry angle smoothly
            // without braking or reversing the first 2-3 frames of the spin.
            if is_root && w_in.length() > 8.0 {
                dw_spatial *= 0.25;
            }
            let mut dr0 = left_jacobian_inv(r0, dw_spatial);
            if !dr0.is_finite() {
                dr0 = Vec3::ZERO;
            }
            dr0 = dr0.clamp_length_max(MAX_INERTIAL_ANGULAR_VEL_RAD_S * 2.0);

            let rot = if weighted_brake {
                [
                    QuinticChannel::from_initial_weighted_brake(r0.x, dr0.x, duration, BRAKE_MAX_ROT_OVERSHOOT_RAD),
                    QuinticChannel::from_initial_weighted_brake(r0.y, dr0.y, duration, BRAKE_MAX_ROT_OVERSHOOT_RAD),
                    QuinticChannel::from_initial_weighted_brake(r0.z, dr0.z, duration, BRAKE_MAX_ROT_OVERSHOOT_RAD),
                ]
            } else {
                [
                    QuinticChannel::from_initial(r0.x, dr0.x, duration),
                    QuinticChannel::from_initial(r0.y, dr0.y, duration),
                    QuinticChannel::from_initial(r0.z, dr0.z, duration),
                ]
            };

            let ds0 = out_pose.scale.get(i).copied().unwrap_or(1.0)
                - in_pose_0.scale.get(i).copied().unwrap_or(1.0);
            let scale = if ds0.is_finite() && ds0.abs() > 1e-5 {
                QuinticChannel::from_initial(ds0, 0.0, duration)
            } else {
                QuinticChannel::ZERO
            };

            let mut off = BoneInertialOffset { pos, rot, scale, active: true };
            if off.is_active(self.elapsed) {
                active_bones += 1;
            } else {
                off.active = false;
            }
            self.offsets[i] = off;
        }

        self.active_bone_count = active_bones;
        self.active = active_bones > 0;
    }

    fn apply_into(&mut self, pose: &mut AnimPose) {
        if !self.active {
            return;
        }
        let t = self.elapsed;
        if t >= self.max_duration {
            self.clear();
            return;
        }
        let n = pose.local.len().min(self.offsets.len());
        let mut remaining = 0usize;
        for i in 0..n {
            let off = &mut self.offsets[i];
            if !off.active {
                continue;
            }
            if !off.is_active(t) {
                off.active = false;
                continue;
            }
            remaining += 1;
            let dx = Vec3::new(off.pos[0].eval(t), off.pos[1].eval(t), off.pos[2].eval(t));
            if dx.length_squared() > 0.0 {
                pose.local[i].0 += dx;
            }
            let r = Vec3::new(off.rot[0].eval(t), off.rot[1].eval(t), off.rot[2].eval(t));
            if r.length_squared() > 1e-12 {
                let dq = rotvec_to_quat(r);
                let q = dq * pose.local[i].1;
                if q.is_finite() && q.length_squared() > 1e-12 {
                    pose.local[i].1 = q.normalize();
                }
            }
            let ds = off.scale.eval(t);
            if ds.abs() > 1e-6
                && let Some(s) = pose.scale.get_mut(i)
            {
                *s = (*s + ds).max(1e-4);
            }
        }
        self.active_bone_count = remaining;
        if remaining == 0 {
            self.clear();
        }
    }
}

/// Active playback cursor for one clip inside a layer.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPlayback {
    pub clip_name: String,
    pub time: f32,
    pub rate: f32,
    pub looping: bool,
    /// When true, planar XY translation on `rootdummy` is stripped (keeping Z hop/bob).
    pub strip_root_xy: bool,
}

impl ClipPlayback {
    pub fn new(clip_name: impl Into<String>, looping: bool) -> Self {
        Self {
            clip_name: clip_name.into().to_ascii_lowercase(),
            time: 0.0,
            rate: 1.0,
            looping,
            strip_root_xy: false,
        }
    }

    pub fn with_rate(mut self, rate: f32) -> Self {
        self.rate = rate;
        self
    }

    pub fn with_strip_root_xy(mut self, strip: bool) -> Self {
        self.strip_root_xy = strip;
        self
    }

    fn sample_time_offset(&self, clip_length: f32, time_offset_s: f32) -> f32 {
        if clip_length <= 0.0 {
            return 0.0;
        }
        let t = self.time + time_offset_s * self.rate;
        if self.looping {
            t.rem_euclid(clip_length)
        } else {
            t.clamp(0.0, clip_length)
        }
    }
}

/// Smooth cubic Hermite interpolation (`3u^2 - 2u^3`) clamped to `0.0..=1.0`.
///
/// Guarantees zero velocity derivative at both endpoints (`u = 0` and `u = 1`).
#[inline]
pub fn smoothstep(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Ken Perlin's C² quintic smootherstep (`6t^5 - 15t^4 + 10t^3`) clamped to `0.0..=1.0`.
///
/// Guarantees BOTH zero velocity derivative AND zero acceleration derivative at both endpoints
/// (`u = 0` and `u = 1`) so clip crossfades and layer weight fades have silky ease-in/out with
/// zero abrupt velocity snaps.
#[inline]
pub fn smootherstep(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Runtime state of one clip-driven layer (slots 0..=3).
#[derive(Clone, Debug)]
pub struct LayerState {
    pub incoming: Option<ClipPlayback>,
    pub outgoing: Option<ClipPlayback>,
    pub crossfade_elapsed: f32,
    pub crossfade_duration: f32,
    pub weight: f32,
    pub target_weight: f32,
    pub weight_fade_rate: f32,
    pub blend_mode: BlendMode,
    pub mask: BoneMask,
}

impl LayerState {
    fn new(mask: BoneMask, blend_mode: BlendMode, initial_weight: f32) -> Self {
        Self {
            incoming: None,
            outgoing: None,
            crossfade_elapsed: 0.0,
            crossfade_duration: 0.0,
            weight: initial_weight,
            target_weight: initial_weight,
            weight_fade_rate: 0.0,
            blend_mode,
            mask,
        }
    }

    /// Starts playing `playback`, smoothly crossfading from the previously active clip over
    /// `transition_s` seconds (e.g. `0.040` for buffered combo chains, `0.250` for form stances).
    pub fn play(&mut self, playback: ClipPlayback, transition_s: f32) {
        let transition_s = transition_s.max(0.0);
        if transition_s > 0.0 && self.incoming.is_some() {
            self.outgoing = self.incoming.take();
            self.crossfade_elapsed = 0.0;
            self.crossfade_duration = transition_s;
        } else {
            self.outgoing = None;
            self.crossfade_elapsed = 0.0;
            self.crossfade_duration = 0.0;
        }
        self.incoming = Some(playback);
        if self.weight < 1.0 {
            self.target_weight = 1.0;
            if transition_s > 0.0 {
                self.weight_fade_rate = 1.0 / transition_s;
            } else {
                self.weight = 1.0;
                self.weight_fade_rate = 0.0;
            }
        } else {
            self.target_weight = 1.0;
            self.weight_fade_rate = 0.0;
        }
    }

    /// Fades this layer out to weight `0.0` over `fade_out_s` seconds, clearing its clips on completion.
    pub fn stop(&mut self, fade_out_s: f32) {
        self.target_weight = 0.0;
        if fade_out_s <= 0.0 {
            self.weight = 0.0;
            self.weight_fade_rate = 0.0;
            self.incoming = None;
            self.outgoing = None;
        } else {
            self.weight_fade_rate = 1.0 / fade_out_s;
        }
    }

    /// Advances playback clocks, crossfade alpha, and layer fade-in/out by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        if let Some(inc) = &mut self.incoming {
            inc.time += dt * inc.rate;
        }
        if let Some(out) = &mut self.outgoing {
            out.time += dt * out.rate;
            self.crossfade_elapsed += dt;
            if self.crossfade_duration <= 0.0 || self.crossfade_elapsed >= self.crossfade_duration {
                self.outgoing = None;
                self.crossfade_elapsed = 0.0;
                self.crossfade_duration = 0.0;
            }
        }
        if self.weight_fade_rate > 0.0 {
            let delta = dt * self.weight_fade_rate;
            if self.weight < self.target_weight {
                self.weight = (self.weight + delta).min(self.target_weight);
            } else if self.weight > self.target_weight {
                self.weight = (self.weight - delta).max(self.target_weight);
            }
            if (self.weight - self.target_weight).abs() <= 1e-6 {
                self.weight = self.target_weight;
                self.weight_fade_rate = 0.0;
                if self.weight <= 0.0 {
                    self.incoming = None;
                    self.outgoing = None;
                }
            }
        }
    }

    /// Current C² smootherstep crossfade progress `0.0..=1.0` from `outgoing` to `incoming`.
    pub fn crossfade_alpha(&self) -> f32 {
        if self.outgoing.is_none() || self.crossfade_duration <= 0.0 {
            1.0
        } else {
            smootherstep(self.crossfade_elapsed / self.crossfade_duration)
        }
    }

    /// Current C² smootherstep layer blend weight `0.0..=1.0` (eliminates velocity/accel pops on fade-in/out).
    pub fn effective_weight(&self) -> f32 {
        if self.weight <= 0.0 {
            0.0
        } else if self.weight >= 1.0 {
            1.0
        } else {
            smootherstep(self.weight)
        }
    }
}

/// Slot 4 procedural overrides (head-turn look-at, lip-sync viseme, and direct bone tweaks).
#[derive(Clone, Debug, Default)]
pub struct ProceduralOverlay {
    /// Local rotation override applied to `hturn_g` (look-at).
    pub head_turn: Option<Quat>,
    /// Lip-sync viseme clip name (typically `"talk"`) and normalized fraction `0.0..=1.0`.
    pub viseme: Option<(String, f32)>,
    /// Optional direct per-bone local overrides `(skel_node, pos_override, ori_override)`.
    pub bone_overrides: Vec<(usize, Option<Vec3>, Option<Quat>)>,
}

/// 5-layer skeleton pose evaluator with cached [`ClipBinding`]s, velocity-preserving
/// C² Quintic Inertialization, and scratch pose buffers.
#[derive(Clone, Debug)]
pub struct PoseGraph {
    skeleton_name: String,
    rest: AnimPose,
    layers: [LayerState; 4],
    pub procedural: ProceduralOverlay,
    bindings: HashMap<String, ClipBinding>,
    hturn_node: Option<usize>,
    rootdummy_node: Option<usize>,
    cloth_bone_flags: Vec<bool>,
    inertialization_enabled: bool,
    inertial_handles_layer: [bool; 4],
    pending_inertial: Option<PendingInertial>,
    inertial: InertialState,
    prev_pose_valid: bool,
    prev_pose: AnimPose,
    prev_pos_vel: Vec<Vec3>,
    prev_ang_vel: Vec<Vec3>,
    dt_since_eval: f32,
    scratch_a: AnimPose,
    scratch_b: AnimPose,
    scratch_ref: AnimPose,
    scratch_in_pos_vel: Vec<Vec3>,
    scratch_in_ang_vel: Vec<Vec3>,
}

impl PoseGraph {
    /// Builds a [`PoseGraph`] initialized for `skeleton` with default KOTOR II humanoid masks:
    /// - Slot 0 (`BaseLocomotion`): `FullBody`, `Override`, weight `1.0`
    /// - Slot 1 (`FullAction`): `FullBody`, `Override`, weight `0.0` (fades in on `play`)
    /// - Slot 2 (`UpperBody`): `UpperBody` (`torso_g` subtree), `Override`, weight `0.0`
    /// - Slot 3 (`AdditiveReact`): `UpperBody`, `Additive`, weight `0.0`
    pub fn new(skeleton: &Model) -> Self {
        let rest = AnimPose::rest(skeleton);
        let n = rest.local.len();
        let full = BoneMask::from_preset(skeleton, MaskPreset::FullBody);
        let upper = BoneMask::from_preset(skeleton, MaskPreset::UpperBody);
        let hturn_node = skeleton.find("hturn_g");
        let rootdummy_node = skeleton.find("rootdummy");
        let cloth_bone_flags = skeleton.nodes.iter().map(|nd| is_cloth_bone_name(&nd.name)).collect();
        let scratch_a = rest.clone();
        let scratch_b = rest.clone();
        let scratch_ref = rest.clone();
        let prev_pose = rest.clone();
        let mut inertial = InertialState::default();
        inertial.resize(n);
        Self {
            skeleton_name: skeleton.name.clone(),
            rest,
            layers: [
                LayerState::new(full.clone(), BlendMode::Override, 1.0),
                LayerState::new(full, BlendMode::Override, 0.0),
                LayerState::new(upper.clone(), BlendMode::Override, 0.0),
                LayerState::new(upper, BlendMode::Additive, 0.0),
            ],
            procedural: ProceduralOverlay::default(),
            bindings: HashMap::new(),
            hturn_node,
            rootdummy_node,
            cloth_bone_flags,
            inertialization_enabled: true,
            inertial_handles_layer: [false; 4],
            pending_inertial: None,
            inertial,
            prev_pose_valid: false,
            prev_pose,
            prev_pos_vel: vec![Vec3::ZERO; n],
            prev_ang_vel: vec![Vec3::ZERO; n],
            dt_since_eval: 0.0,
            scratch_a,
            scratch_b,
            scratch_ref,
            scratch_in_pos_vel: vec![Vec3::ZERO; n],
            scratch_in_ang_vel: vec![Vec3::ZERO; n],
        }
    }

    /// Rebinds this [`PoseGraph`] to a new `skeleton` (e.g. after equipping armor/robes in the
    /// vanilla Equip screen or switching party leader to Atton/Handmaiden), preserving active
    /// layer playbacks and blend weights while rebuilding rest pose, bone masks, and binding cache.
    pub fn rebind_skeleton(&mut self, skeleton: &Model) {
        let rest = AnimPose::rest(skeleton);
        let n = rest.local.len();
        let full = BoneMask::from_preset(skeleton, MaskPreset::FullBody);
        let upper = BoneMask::from_preset(skeleton, MaskPreset::UpperBody);
        self.skeleton_name = skeleton.name.clone();
        self.scratch_a = rest.clone();
        self.scratch_b = rest.clone();
        self.scratch_ref = rest.clone();
        self.prev_pose = rest.clone();
        self.prev_pos_vel.clear();
        self.prev_pos_vel.resize(n, Vec3::ZERO);
        self.prev_ang_vel.clear();
        self.prev_ang_vel.resize(n, Vec3::ZERO);
        self.scratch_in_pos_vel.clear();
        self.scratch_in_pos_vel.resize(n, Vec3::ZERO);
        self.scratch_in_ang_vel.clear();
        self.scratch_in_ang_vel.resize(n, Vec3::ZERO);
        self.rest = rest;
        self.hturn_node = skeleton.find("hturn_g");
        self.rootdummy_node = skeleton.find("rootdummy");
        self.cloth_bone_flags = skeleton.nodes.iter().map(|nd| is_cloth_bone_name(&nd.name)).collect();
        self.bindings.clear();
        self.inertial_handles_layer = [false; 4];
        self.pending_inertial = None;
        self.inertial.resize(n);
        self.prev_pose_valid = false;
        self.dt_since_eval = 0.0;
        self.layers[0].mask = full.clone();
        self.layers[1].mask = full;
        self.layers[2].mask = upper.clone();
        self.layers[3].mask = upper;
    }

    /// Enables or disables velocity-preserving C² Quintic Inertialization on clip transitions.
    pub fn set_inertialization_enabled(&mut self, enabled: bool) {
        self.inertialization_enabled = enabled;
        if !enabled {
            self.reset_inertialization();
        }
    }

    /// True when C² Quintic Inertialization is enabled (default `true`).
    pub fn inertialization_enabled(&self) -> bool {
        self.inertialization_enabled
    }

    /// True while an inertialization offset is actively decaying toward zero.
    pub fn is_inertializing(&self) -> bool {
        self.inertial.active || self.pending_inertial.is_some()
    }

    /// Number of bones currently carrying an active inertialization offset.
    pub fn inertial_active_bone_count(&self) -> usize {
        self.inertial.active_bone_count
    }

    /// Clears any active or pending inertialization offsets and cached pose velocity.
    pub fn reset_inertialization(&mut self) {
        self.inertial_handles_layer = [false; 4];
        self.pending_inertial = None;
        self.inertial.clear();
        self.prev_pose_valid = false;
        self.dt_since_eval = 0.0;
        self.prev_pos_vel.fill(Vec3::ZERO);
        self.prev_ang_vel.fill(Vec3::ZERO);
    }

    pub fn rest_pose(&self) -> &AnimPose {
        &self.rest
    }

    /// Number of compiled [`ClipBinding`] entries currently cached (avoids string scans).
    pub fn cached_binding_count(&self) -> usize {
        self.bindings.len()
    }

    /// Clears cached bindings (call if the underlying supermodel chain is hot-reloaded).
    pub fn invalidate_bindings(&mut self) {
        self.bindings.clear();
    }

    /// Mutable access to one of the four clip layers (`BaseLocomotion`..`AdditiveReact`).
    pub fn layer(&self, slot: LayerSlot) -> Option<&LayerState> {
        self.layers.get(slot as usize)
    }

    /// Mutable access to one of the four clip layers (`BaseLocomotion`..`AdditiveReact`).
    pub fn layer_mut(&mut self, slot: LayerSlot) -> Option<&mut LayerState> {
        self.layers.get_mut(slot as usize)
    }

    /// Plays `clip_name` on `slot`, crossfading / inertializing over `transition_s` seconds.
    pub fn play(&mut self, slot: LayerSlot, clip_name: impl Into<String>, transition_s: f32, looping: bool) {
        self.play_internal(slot, ClipPlayback::new(clip_name, looping), transition_s, None, None);
    }

    /// Plays a fully configured [`ClipPlayback`] on `slot` with optional mask / blend mode update.
    pub fn play_with_options(
        &mut self,
        slot: LayerSlot,
        playback: ClipPlayback,
        transition_s: f32,
        mask: Option<BoneMask>,
        blend_mode: Option<BlendMode>,
    ) {
        self.play_internal(slot, playback, transition_s, mask, blend_mode);
    }

    fn play_internal(
        &mut self,
        slot: LayerSlot,
        playback: ClipPlayback,
        transition_s: f32,
        mask: Option<BoneMask>,
        blend_mode: Option<BlendMode>,
    ) {
        let slot_idx = slot as usize;
        let full_action_active = self
            .layers
            .get(LayerSlot::FullAction as usize)
            .is_some_and(|fa| fa.weight > 0.0 || fa.target_weight > 0.0);
        let Some(layer) = self.layers.get_mut(slot_idx) else {
            return;
        };
        if let Some(m) = mask {
            layer.mask = m;
        }
        if let Some(mode) = blend_mode {
            layer.blend_mode = mode;
        }
        let was_active = layer.weight > 0.0 && layer.incoming.is_some();
        let weighted_brake = slot == LayerSlot::BaseLocomotion
            && !full_action_active
            && transition_s > 0.0
            && layer
                .incoming
                .as_ref()
                .is_some_and(|prev| is_run_locomotion_clip(&prev.clip_name))
            && is_stance_or_idle_clip(&playback.clip_name);
        let trans = if weighted_brake {
            transition_s.max(RUN_TO_STANCE_MIN_BRAKE_S)
        } else {
            transition_s.max(0.0)
        };
        layer.play(playback, trans);

        if trans <= 0.0 {
            // Explicit hard cut clears cached pose velocity so subsequent blends never smear across a cut.
            self.inertial_handles_layer[slot_idx] = false;
            self.pending_inertial = None;
            self.inertial.clear();
            self.prev_pose_valid = false;
            self.dt_since_eval = 0.0;
            self.prev_pos_vel.fill(Vec3::ZERO);
            self.prev_ang_vel.fill(Vec3::ZERO);
        } else if was_active && self.inertialization_enabled && self.prev_pose_valid {
            self.inertial_handles_layer[slot_idx] = true;
            self.pending_inertial = Some(match self.pending_inertial {
                Some(prev) => PendingInertial {
                    duration: prev.duration.min(trans),
                    elapsed: prev.elapsed,
                    // Never contaminate a strict zero-overshoot FullAction attack/dodge inertialization
                    // with BaseLocomotion weighted braking when both transition in the same frame!
                    weighted_brake: prev.weighted_brake && weighted_brake,
                },
                None => PendingInertial {
                    duration: trans,
                    elapsed: 0.0,
                    weighted_brake,
                },
            });
        } else {
            self.inertial_handles_layer[slot_idx] = false;
        }
    }

    /// Stops `slot`, fading its weight smoothly to `0.0` over `fade_out_s`.
    pub fn stop(&mut self, slot: LayerSlot, fade_out_s: f32) {
        let slot_idx = slot as usize;
        if let Some(layer) = self.layers.get_mut(slot_idx) {
            layer.stop(fade_out_s);
            if fade_out_s <= 0.0 {
                self.inertial_handles_layer[slot_idx] = false;
            }
        }
    }

    pub fn set_layer_mask(&mut self, slot: LayerSlot, mask: BoneMask) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.mask = mask;
        }
    }

    pub fn set_layer_weight(&mut self, slot: LayerSlot, weight: f32) {
        if let Some(layer) = self.layer_mut(slot) {
            let w = weight.clamp(0.0, 1.0);
            layer.weight = w;
            layer.target_weight = w;
            layer.weight_fade_rate = 0.0;
        }
    }

    pub fn set_head_turn(&mut self, q: Option<Quat>) {
        self.procedural.head_turn = q;
    }

    pub fn set_viseme(&mut self, viseme: Option<(String, f32)>) {
        self.procedural.viseme = viseme;
    }

    /// Advances all 4 clip layers and any active/pending inertialization clock by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        for (idx, layer) in self.layers.iter_mut().enumerate() {
            layer.step(dt);
            if layer.outgoing.is_none() {
                self.inertial_handles_layer[idx] = false;
            }
        }
        self.dt_since_eval += dt;
        if let Some(p) = &mut self.pending_inertial {
            p.elapsed += dt;
        }
        if self.inertial.active {
            self.inertial.step(dt);
        }
    }

    /// Evaluates all 5 layers against `skeleton` and `chain` (`&[&Model]`, nearest-first),
    /// using cumulative `animation_scale` computed along `chain`.
    pub fn evaluate(&mut self, skeleton: &Model, chain: &[&Model]) -> AnimPose {
        let scales = plain_chain_animation_scales(chain);
        self.evaluate_with_scales(skeleton, chain, &scales)
    }

    /// Convenience wrapper for `Rc<Model>` supermodel chains (as returned by `Resources::model_chain`).
    pub fn evaluate_rc(&mut self, skeleton: &Model, chain: &[Rc<Model>], chain_scales: Option<&[f32]>) -> AnimPose {
        let refs: Vec<&Model> = chain.iter().map(Rc::as_ref).collect();
        match chain_scales {
            Some(scales) => self.evaluate_with_scales(skeleton, &refs, scales),
            None => self.evaluate(skeleton, &refs),
        }
    }

    /// Evaluates all 5 layers with explicit per-chain-slot `animation_scale` multipliers.
    pub fn evaluate_with_scales(&mut self, skeleton: &Model, chain: &[&Model], scales: &[f32]) -> AnimPose {
        if skeleton.nodes.len() != self.rest.local.len() || !skeleton.name.eq_ignore_ascii_case(&self.skeleton_name) {
            self.rebind_skeleton(skeleton);
        }
        let mut final_pose = self.evaluate_raw_layers(skeleton, chain, scales, 0.0);

        // Trigger pending C² Quintic Inertialization using exact outgoing & incoming velocities.
        if let Some(pending) = self.pending_inertial.take()
            && self.prev_pose_valid
            && self.inertialization_enabled
        {
            let eps = if pending.elapsed > 0.0 {
                pending.elapsed.min(1.0 / 60.0).max(MIN_VEL_DT_S)
            } else {
                1.0 / 120.0
            };
            let (in_pose_0, in_pose_1) = if pending.elapsed > 0.0 {
                let p0 = self.evaluate_raw_layers(skeleton, chain, scales, -pending.elapsed);
                let p1 = if (pending.elapsed - eps).abs() <= 1e-5 {
                    final_pose.clone()
                } else {
                    self.evaluate_raw_layers(skeleton, chain, scales, -pending.elapsed + eps)
                };
                (p0, p1)
            } else {
                let p1 = self.evaluate_raw_layers(skeleton, chain, scales, eps);
                (final_pose.clone(), p1)
            };

            let n = in_pose_0.local.len().min(in_pose_1.local.len());
            if self.scratch_in_pos_vel.len() != n {
                self.scratch_in_pos_vel.resize(n, Vec3::ZERO);
                self.scratch_in_ang_vel.resize(n, Vec3::ZERO);
            }
            let inv_dt = 1.0 / eps;
            for i in 0..n {
                let pv = (in_pose_1.local[i].0 - in_pose_0.local[i].0) * inv_dt;
                self.scratch_in_pos_vel[i] = if pv.is_finite() {
                    pv.clamp_length_max(MAX_INERTIAL_LINEAR_VEL_M_S)
                } else {
                    Vec3::ZERO
                };
                let q0 = in_pose_0.local[i].1;
                let q1 = in_pose_1.local[i].1;
                let av = if q0.length_squared() > 1e-12 && q1.length_squared() > 1e-12 {
                    let dq = q1.normalize() * q0.normalize().conjugate();
                    (quat_to_rotvec(dq) * inv_dt).clamp_length_max(MAX_INERTIAL_ANGULAR_VEL_RAD_S)
                } else {
                    Vec3::ZERO
                };
                self.scratch_in_ang_vel[i] = if av.is_finite() { av } else { Vec3::ZERO };
            }

            self.inertial.trigger(
                &self.prev_pose,
                &self.prev_pos_vel,
                &self.prev_ang_vel,
                &in_pose_0,
                &self.scratch_in_pos_vel,
                &self.scratch_in_ang_vel,
                pending.duration,
                pending.elapsed,
                pending.weighted_brake,
                &self.cloth_bone_flags,
                self.rootdummy_node,
            );
        }

        // Apply active C² Quintic Inertialization offset BEFORE Layer 4 procedural overrides.
        if self.inertial.active {
            self.inertial.apply_into(&mut final_pose);
        }

        // Update cached outgoing pose & finite-difference velocity for future transitions.
        let n = final_pose.local.len();
        if !self.prev_pose_valid || self.prev_pose.local.len() != n {
            self.prev_pose.reset_to(&final_pose);
            self.prev_pos_vel.clear();
            self.prev_pos_vel.resize(n, Vec3::ZERO);
            self.prev_ang_vel.clear();
            self.prev_ang_vel.resize(n, Vec3::ZERO);
            self.prev_pose_valid = true;
            self.dt_since_eval = 0.0;
        } else if self.dt_since_eval >= MIN_VEL_DT_S {
            if self.dt_since_eval > MAX_VEL_DT_S {
                self.prev_pos_vel.fill(Vec3::ZERO);
                self.prev_ang_vel.fill(Vec3::ZERO);
            } else {
                let inv_dt = 1.0 / self.dt_since_eval;
                for i in 0..n {
                    let pv = (final_pose.local[i].0 - self.prev_pose.local[i].0) * inv_dt;
                    self.prev_pos_vel[i] = if pv.is_finite() {
                        pv.clamp_length_max(MAX_INERTIAL_LINEAR_VEL_M_S)
                    } else {
                        Vec3::ZERO
                    };
                    let q0 = self.prev_pose.local[i].1;
                    let q1 = final_pose.local[i].1;
                    let av = if q0.length_squared() > 1e-12 && q1.length_squared() > 1e-12 {
                        let dq = q1.normalize() * q0.normalize().conjugate();
                        (quat_to_rotvec(dq) * inv_dt).clamp_length_max(MAX_INERTIAL_ANGULAR_VEL_RAD_S)
                    } else {
                        Vec3::ZERO
                    };
                    self.prev_ang_vel[i] = if av.is_finite() { av } else { Vec3::ZERO };
                }
            }
            self.prev_pose.reset_to(&final_pose);
            self.dt_since_eval = 0.0;
        } else if self.dt_since_eval == 0.0 {
            self.prev_pose.reset_to(&final_pose);
        }

        // Layer 4: Procedural post-pass (head-turn look-at, viseme clip, direct bone overrides).
        if let (Some(hturn), Some(q)) = (self.hturn_node, self.procedural.head_turn)
            && hturn < final_pose.local.len()
        {
            final_pose.local[hturn].1 = q.normalize();
        }
        if let Some((clip_name, frac)) = self.procedural.viseme.clone()
            && let Some((anim, scale)) = find_clip_with_scale(chain, scales, &clip_name)
            && anim.length > 0.0
        {
            let binding = self.binding_for(skeleton, anim, scale).clone();
            let t = (frac * anim.length).clamp(0.0, anim.length);
            binding.apply_into(&self.rest, anim, t, false, &mut final_pose);
        }
        for &(node_idx, pos, ori) in &self.procedural.bone_overrides {
            if node_idx < final_pose.local.len() {
                if let Some(p) = pos {
                    final_pose.local[node_idx].0 = p;
                }
                if let Some(q) = ori {
                    final_pose.local[node_idx].1 = q.normalize();
                }
            }
        }

        final_pose
    }

    fn evaluate_raw_layers(
        &mut self,
        skeleton: &Model,
        chain: &[&Model],
        scales: &[f32],
        time_offset_s: f32,
    ) -> AnimPose {
        let mut final_pose = self.rest.clone();

        for slot_idx in 0..self.layers.len() {
            let weight = self.layers[slot_idx].effective_weight();
            if weight <= 0.0 {
                continue;
            }
            let Some(incoming) = self.layers[slot_idx].incoming.clone() else {
                continue;
            };
            let use_inertial = self.inertial_handles_layer[slot_idx] && self.inertialization_enabled;
            let outgoing = if use_inertial {
                None
            } else {
                self.layers[slot_idx].outgoing.clone()
            };
            let alpha = self.layers[slot_idx].crossfade_alpha();
            let blend_mode = self.layers[slot_idx].blend_mode;
            let mask = self.layers[slot_idx].mask.clone();

            match blend_mode {
                BlendMode::Override => {
                    let has_inc = self.sample_playback_into(
                        skeleton,
                        chain,
                        scales,
                        &incoming,
                        time_offset_s,
                        SampleTarget::A,
                    );
                    if !has_inc {
                        continue;
                    }
                    if let Some(out_pb) = &outgoing
                        && alpha < 1.0
                        && self.sample_playback_into(
                            skeleton,
                            chain,
                            scales,
                            out_pb,
                            time_offset_s,
                            SampleTarget::B,
                        )
                    {
                        // Dual-clip smootherstep fallback (used when no prior frame pose exists yet).
                        self.scratch_b.blend_to(&self.scratch_a, alpha);
                        if slot_idx == 0 && weight >= 1.0 {
                            final_pose.reset_to(&self.scratch_b);
                        } else {
                            final_pose.blend_masked(&self.scratch_b, &mask, weight);
                        }
                    } else if slot_idx == 0 && weight >= 1.0 {
                        final_pose.reset_to(&self.scratch_a);
                    } else {
                        final_pose.blend_masked(&self.scratch_a, &mask, weight);
                    }
                }
                BlendMode::Additive => {
                    let Some((anim, scale)) = find_clip_with_scale(chain, scales, &incoming.clip_name) else {
                        continue;
                    };
                    let binding = self.binding_for(skeleton, anim, scale).clone();
                    let t = incoming.sample_time_offset(anim.length, time_offset_s);
                    binding.evaluate_from_rest(&self.rest, anim, t, incoming.strip_root_xy, &mut self.scratch_a);
                    binding.evaluate_from_rest(&self.rest, anim, 0.0, incoming.strip_root_xy, &mut self.scratch_ref);
                    final_pose.apply_additive_masked(&self.scratch_a, &self.scratch_ref, &mask, weight);
                }
            }
        }

        final_pose
    }

    fn sample_playback_into(
        &mut self,
        skeleton: &Model,
        chain: &[&Model],
        scales: &[f32],
        pb: &ClipPlayback,
        time_offset_s: f32,
        target: SampleTarget,
    ) -> bool {
        let Some((anim, scale)) = find_clip_with_scale(chain, scales, &pb.clip_name) else {
            return false;
        };
        let binding = self.binding_for(skeleton, anim, scale).clone();
        let t = pb.sample_time_offset(anim.length, time_offset_s);
        let out = match target {
            SampleTarget::A => &mut self.scratch_a,
            SampleTarget::B => &mut self.scratch_b,
        };
        binding.evaluate_from_rest(&self.rest, anim, t, pb.strip_root_xy, out);
        true
    }

    fn binding_for(&mut self, skeleton: &Model, anim: &Animation, scale: f32) -> &ClipBinding {
        let key = anim.name.to_ascii_lowercase();
        let entry = self.bindings.entry(key).or_insert_with(|| ClipBinding::compile(skeleton, anim, scale));
        if (entry.animation_scale - scale).abs() > 1e-6 {
            entry.animation_scale = if scale > 0.0 { scale } else { 1.0 };
        }
        entry
    }
}

#[derive(Clone, Copy)]
enum SampleTarget {
    A,
    B,
}

fn find_clip_with_scale<'a>(chain: &[&'a Model], scales: &[f32], name: &str) -> Option<(&'a Animation, f32)> {
    for (idx, model) in chain.iter().enumerate() {
        if let Some(anim) = model.animations.iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
            let scale = scales.get(idx).copied().unwrap_or(1.0);
            return Some((anim, scale));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::tests::test_humanoid_model;
    use tsl_formats::mdl::{Controller, Game, NODE_HEADER, Node, Part};

    fn rot_node(name: &str, q0: Quat, q1: Quat, len: f32) -> Node {
        Node {
            flags: NODE_HEADER,
            supernode: 0,
            name_index: 0,
            name: name.into(),
            parent: None,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: vec![Controller {
                kind: Controller::ORIENTATION,
                target: 0x1c,
                columns: 4,
                times: vec![0.0, len],
                values: vec![q0.x, q0.y, q0.z, q0.w, q1.x, q1.y, q1.z, q1.w],
                packed_words: Vec::new(),
            }],
            part: Part::None,
        }
    }

    fn clip(name: &str, len: f32, nodes: Vec<Node>) -> Animation {
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length: len,
            transition: 0.2,
            root: "s_female02".into(),
            node_count: nodes.len() as u32,
            events: Vec::new(),
            nodes,
        }
    }

    #[test]
    fn rest_pose_crossfade_fixes_unkeyed_bone_drift() {
        let mut model = test_humanoid_model();
        let q90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let q45 = Quat::from_rotation_x(std::f32::consts::FRAC_PI_4);
        // Clip A keys rhand (90 deg Z) and rthigh_g (identity).
        // Clip B keys ONLY rthigh_g (45 deg X) and does NOT key rhand!
        model.animations.push(clip("clip_a", 1.0, vec![rot_node("rhand", q90, q90, 1.0)]));
        model.animations.push(clip("clip_b", 1.0, vec![rot_node("rthigh_g", q45, q45, 1.0)]));

        let mut graph = PoseGraph::new(&model);
        let rhand = model.find("rhand").unwrap();
        let rthigh = model.find("rthigh_g").unwrap();

        graph.play(LayerSlot::BaseLocomotion, "clip_a", 0.0, true);
        let p0 = graph.evaluate(&model, &[&model]);
        assert!(p0.local[rhand].1.angle_between(q90) < 1e-4);

        // Crossfade to clip_b over 0.2s: halfway through, rhand is at 45 deg Z; at completion,
        // unkeyed rhand returns cleanly to rest (IDENTITY) instead of freezing at 90 deg!
        graph.play(LayerSlot::BaseLocomotion, "clip_b", 0.2, true);
        graph.step(0.1);
        let mid = graph.evaluate(&model, &[&model]);
        assert!((mid.local[rhand].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
        assert!((mid.local[rthigh].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_8).abs() < 1e-3);

        graph.step(0.15);
        let done = graph.evaluate(&model, &[&model]);
        assert!(done.local[rhand].1.angle_between(Quat::IDENTITY) < 1e-4, "unkeyed bone must return to rest");
        assert!(done.local[rthigh].1.angle_between(q45) < 1e-4);
        // Bindings were compiled and cached once per clip.
        assert_eq!(graph.cached_binding_count(), 2);
    }

    #[test]
    fn upper_body_layer_and_additive_flinch_and_head_turn_compose_cleanly() {
        let mut model = test_humanoid_model();
        let q_leg = Quat::from_rotation_x(0.5);
        let q_guard = Quat::from_rotation_y(0.6);
        let q_flinch = Quat::from_rotation_x(-0.4);
        let q_look = Quat::from_rotation_z(0.35);

        model.animations.push(clip(
            "run_cycle",
            1.0,
            vec![rot_node("rthigh_g", q_leg, q_leg, 1.0), rot_node("rhand", Quat::IDENTITY, Quat::IDENTITY, 1.0)],
        ));
        // Upper-body guard tries to zero legs too, but UpperBody mask must keep legs untouched!
        model.animations.push(clip(
            "guard_upper",
            1.0,
            vec![rot_node("rthigh_g", Quat::IDENTITY, Quat::IDENTITY, 1.0), rot_node("rhand", q_guard, q_guard, 1.0)],
        ));
        // Additive flinch ramps torso_g from identity at t=0 to q_flinch at t=0.5.
        model.animations.push(clip("flinch_add", 0.5, vec![rot_node("torso_g", Quat::IDENTITY, q_flinch, 0.5)]));

        let mut graph = PoseGraph::new(&model);
        graph.play(LayerSlot::BaseLocomotion, "run_cycle", 0.0, true);
        graph.play(LayerSlot::UpperBody, "guard_upper", 0.0, true);
        graph.play(LayerSlot::AdditiveReact, "flinch_add", 0.0, false);
        graph.set_head_turn(Some(q_look));
        graph.step(0.5);

        let pose = graph.evaluate(&model, &[&model]);
        let rthigh = model.find("rthigh_g").unwrap();
        let rhand = model.find("rhand").unwrap();
        let torso = model.find("torso_g").unwrap();
        let hturn = model.find("hturn_g").unwrap();

        // Lower body preserves run_cycle!
        assert!(pose.local[rthigh].1.angle_between(q_leg) < 1e-4);
        // Upper body plays guard_upper!
        assert!(pose.local[rhand].1.angle_between(q_guard) < 1e-4);
        // Additive flinch layered onto torso_g!
        assert!(pose.local[torso].1.angle_between(q_flinch) < 1e-4);
        // Procedural Layer 4 overrides hturn_g!
        assert!(pose.local[hturn].1.angle_between(q_look) < 1e-4);
    }

    #[test]
    fn smoothstep_crossfade_and_layer_weight_ease_without_linear_pops() {
        let mut model = test_humanoid_model();
        let q90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        model.animations.push(clip("stance", 1.0, vec![rot_node("rhand", Quat::IDENTITY, Quat::IDENTITY, 1.0)]));
        model.animations.push(clip("slash", 1.0, vec![rot_node("rhand", q90, q90, 1.0)]));

        let mut graph = PoseGraph::new(&model);
        let rhand = model.find("rhand").unwrap();

        // Crossfade on BaseLocomotion over 0.4s: at u = 0.25, C² smootherstep = 0.103515625 (silkier ease-in than cubic/linear!).
        let q1_expected = smootherstep(0.25);
        assert!((q1_expected - 0.103515625).abs() < 1e-6);
        graph.play(LayerSlot::BaseLocomotion, "stance", 0.0, true);
        graph.play(LayerSlot::BaseLocomotion, "slash", 0.4, true);
        graph.step(0.1);
        let alpha_q1 = graph.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_alpha();
        assert!((alpha_q1 - q1_expected).abs() < 1e-5, "u=0.25 smootherstep expected {q1_expected}, got {alpha_q1}");
        let p_q1 = graph.evaluate(&model, &[&model]);
        assert!(
            (p_q1.local[rhand].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_2 * q1_expected).abs() < 1e-3
        );

        // At u = 0.75, C² smootherstep = 0.896484375 (silky ease-out before completion!).
        let q3_expected = smootherstep(0.75);
        assert!((q3_expected - 0.896484375).abs() < 1e-6);
        graph.step(0.2);
        let alpha_q3 = graph.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_alpha();
        assert!((alpha_q3 - q3_expected).abs() < 1e-5, "u=0.75 smootherstep expected {q3_expected}, got {alpha_q3}");

        // Layer weight fade-in on FullAction over 0.4s also follows C² smootherstep S-curve!
        graph.play(LayerSlot::BaseLocomotion, "stance", 0.0, true);
        graph.play(LayerSlot::FullAction, "slash", 0.4, false);
        graph.step(0.1); // raw weight = 0.25 -> effective_weight = 0.103515625
        let eff_w = graph.layer(LayerSlot::FullAction).unwrap().effective_weight();
        assert!((eff_w - q1_expected).abs() < 1e-5, "layer fade-in expected {q1_expected}, got {eff_w}");
        let p_layer = graph.evaluate(&model, &[&model]);
        assert!(
            (p_layer.local[rhand].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_2 * q1_expected).abs() < 1e-3
        );
    }

    #[test]
    fn c2_smootherstep_curve_is_monotonic_with_zero_endpoint_slopes() {
        assert_eq!(smootherstep(-0.5), 0.0);
        assert_eq!(smootherstep(0.0), 0.0);
        assert!((smootherstep(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(smootherstep(1.0), 1.0);
        assert_eq!(smootherstep(1.5), 1.0);

        // Strictly monotonic across [0, 1] and symmetric: f(1 - u) = 1 - f(u).
        let mut prev = -1.0f32;
        for i in 0..=100 {
            let u = i as f32 / 100.0;
            let v = smootherstep(u);
            assert!(v >= prev, "smootherstep must be monotonic at u={u}: {v} < {prev}");
            assert!((v + smootherstep(1.0 - u) - 1.0).abs() < 1e-5, "symmetry broken at u={u}");
            prev = v;
        }

        // First derivative (velocity) approaches 0 at both endpoints (10*eps^2 = 1e-3 vs linear 1.0, cubic 0.03)!
        let eps = 1e-2f32;
        let slope_start = (smootherstep(eps) - smootherstep(0.0)) / eps;
        let slope_end = (smootherstep(1.0) - smootherstep(1.0 - eps)) / eps;
        assert!(slope_start.abs() < 2e-3, "endpoint slope at 0 must be ~0, got {slope_start}");
        assert!(slope_end.abs() < 2e-3, "endpoint slope at 1 must be ~0, got {slope_end}");
        // Verify C² curvature is dramatically flatter near endpoints than cubic smoothstep!
        assert!(smootherstep(0.05) < smoothstep(0.05) * 0.25);
        assert!((1.0 - smootherstep(0.95)) < (1.0 - smoothstep(0.95)) * 0.25);
    }

    fn pos_node(name: &str, p0: Vec3, p1: Vec3, len: f32) -> Node {
        Node {
            flags: NODE_HEADER,
            supernode: 0,
            name_index: 0,
            name: name.into(),
            parent: None,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: vec![Controller {
                kind: Controller::POSITION,
                target: 0x10,
                columns: 3,
                times: vec![0.0, len],
                values: vec![p0.x, p0.y, p0.z, p1.x, p1.y, p1.z],
                packed_words: Vec::new(),
            }],
            part: Part::None,
        }
    }

    fn sampled_rot_node(name: &str, samples: &[(f32, Quat)]) -> Node {
        let mut times = Vec::with_capacity(samples.len());
        let mut values = Vec::with_capacity(samples.len() * 4);
        for &(t, q) in samples {
            times.push(t);
            values.extend_from_slice(&[q.x, q.y, q.z, q.w]);
        }
        Node {
            flags: NODE_HEADER,
            supernode: 0,
            name_index: 0,
            name: name.into(),
            parent: None,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: vec![Controller {
                kind: Controller::ORIENTATION,
                target: 0x1c,
                columns: 4,
                times,
                values,
                packed_words: Vec::new(),
            }],
            part: Part::None,
        }
    }

    #[test]
    fn quintic_channel_reduces_to_smootherstep_and_prevents_overshoot() {
        // When v0 = 0, exact match to x0 * (1 - smootherstep(u)).
        let ch = QuinticChannel::from_initial(1.75, 0.0, 0.4);
        for i in 0..=20 {
            let u = i as f32 / 20.0;
            let got = ch.eval(u * 0.4);
            let expected = 1.75 * (1.0 - smootherstep(u));
            assert!((got - expected).abs() < 1e-5, "u={u}: got {got}, expected {expected}");
        }

        // Fast velocity pushing hard toward zero MUST never overshoot below zero!
        let fast = QuinticChannel::from_initial(1.0, -25.0, 0.3);
        assert!(fast.t1 <= 0.3);
        for i in 0..=100 {
            let t = fast.t1 * (i as f32 / 100.0);
            let v = fast.eval(t);
            assert!(v >= 0.0 && v.is_finite(), "overshoot at t={t}: v={v}");
        }
        assert_eq!(fast.eval(fast.t1), 0.0);

        // Velocity pushing away (same sign) smoothly coasts and arrives at exact 0.0 with no negative dip.
        let away = QuinticChannel::from_initial(0.5, 10.0, 0.2);
        for i in 0..=100 {
            let t = 0.2 * (i as f32 / 100.0);
            let v = away.eval(t);
            assert!(v >= 0.0 && v.is_finite(), "away overshoot at t={t}: v={v}");
        }
        assert_eq!(away.eval(0.2), 0.0);
    }

    #[test]
    fn inertialization_preserves_c1_velocity_and_converges_cleanly() {
        let mut model = test_humanoid_model();
        let dt = 1.0 / 60.0;
        let samples_a: Vec<(f32, Quat)> = (0..=60)
            .map(|i| {
                let t = i as f32 * dt;
                (t, Quat::from_rotation_z(6.0 * t))
            })
            .collect();
        let samples_b: Vec<(f32, Quat)> = (0..=60)
            .map(|i| {
                let t = i as f32 * dt;
                (t, Quat::from_rotation_z(1.0 - 4.0 * t))
            })
            .collect();
        model.animations.push(clip("spin_up", 1.0, vec![sampled_rot_node("rhand", &samples_a)]));
        model.animations.push(clip("spin_down", 1.0, vec![sampled_rot_node("rhand", &samples_b)]));

        let mut graph = PoseGraph::new(&model);
        let rhand = model.find("rhand").unwrap();
        graph.play(LayerSlot::BaseLocomotion, "spin_up", 0.0, false);

        // Warm up 5 frames so outgoing velocity (+6 rad/s around +Z) is captured accurately.
        let mut prev_q = graph.evaluate(&model, &[&model]).local[rhand].1;
        let mut prev_vel_z = 0.0f32;
        for _ in 0..5 {
            graph.step(dt);
            let q = graph.evaluate(&model, &[&model]).local[rhand].1;
            prev_vel_z = quat_to_rotvec(q * prev_q.conjugate()).z / dt;
            prev_q = q;
        }
        assert!((prev_vel_z - 6.0).abs() < 0.15, "expected outgoing vel ~6.0, got {prev_vel_z}");

        // Trigger transition onto clip moving at -4 rad/s from a 1.0 rad jump.
        let transition_s = 0.18;
        graph.play(LayerSlot::BaseLocomotion, "spin_down", transition_s, false);
        graph.step(dt);
        let q_after = graph.evaluate(&model, &[&model]).local[rhand].1;
        assert!(graph.is_inertializing());
        assert!(q_after.is_normalized());

        let seam_vel_z = quat_to_rotvec(q_after * prev_q.conjugate()).z / dt;
        assert!(
            (seam_vel_z - prev_vel_z).abs() < 1.25,
            "C1 velocity hitch across seam! before={prev_vel_z:.3}, after={seam_vel_z:.3}"
        );

        // Step through the remainder of the transition to confirm smooth convergence & unit quats.
        let mut elapsed = dt;
        while elapsed < transition_s + 0.05 {
            graph.step(dt);
            let pose = graph.evaluate(&model, &[&model]);
            assert!(pose.local.iter().all(|(p, q)| p.is_finite() && q.is_finite() && q.is_normalized()));
            elapsed += dt;
        }
        assert!(!graph.is_inertializing(), "inertialization must clear cleanly at completion");
        let final_q = graph.evaluate(&model, &[&model]).local[rhand].1;
        let target_t = graph.layer(LayerSlot::BaseLocomotion).unwrap().incoming.as_ref().unwrap().time;
        let expected_q = Quat::from_rotation_z(1.0 - 4.0 * target_t);
        assert!(final_q.angle_between(expected_q) < 1e-3, "expected exact convergence to incoming clip");
    }

    #[test]
    fn inertialization_takes_shortest_arc_across_180_deg_spin_transitions() {
        let mut model = test_humanoid_model();
        // +170 deg -> -170 deg (shortest arc is only 20 deg, NEVER 340 deg!).
        let q_pos_170 = Quat::from_rotation_z(170.0_f32.to_radians());
        let q_neg_170 = Quat::from_rotation_z((-170.0_f32).to_radians());
        model.animations.push(clip("spin_a", 1.0, vec![rot_node("rootdummy", q_pos_170, q_pos_170, 1.0)]));
        model.animations.push(clip("spin_b", 1.0, vec![rot_node("rootdummy", q_neg_170, q_neg_170, 1.0)]));

        let mut graph = PoseGraph::new(&model);
        let rd = model.find("rootdummy").unwrap();
        graph.play(LayerSlot::BaseLocomotion, "spin_a", 0.0, true);
        let _ = graph.evaluate(&model, &[&model]);

        graph.play(LayerSlot::BaseLocomotion, "spin_b", 0.2, true);
        for _ in 0..15 {
            graph.step(1.0 / 60.0);
            let q = graph.evaluate(&model, &[&model]).local[rd].1;
            assert!(q.is_finite() && q.is_normalized());
            let dist_to_a = q.angle_between(q_pos_170);
            assert!(
                dist_to_a <= 20.5_f32.to_radians(),
                "long-arc spin flip detected! angle from +170 deg was {} deg",
                dist_to_a.to_degrees()
            );
        }
    }

    #[test]
    fn inertialization_excludes_cloth_bones_and_rootdummy_xy() {
        let mut model = test_humanoid_model();
        let q90 = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        // rrobe1_g is a cloth bone; rootdummy XY jumps 5.0 m!
        model.animations.push(clip(
            "a",
            1.0,
            vec![
                rot_node("rrobe1_g", Quat::IDENTITY, Quat::IDENTITY, 1.0),
                pos_node("rootdummy", Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), 1.0),
                rot_node("rhand", Quat::IDENTITY, Quat::IDENTITY, 1.0),
            ],
        ));
        model.animations.push(clip(
            "b",
            1.0,
            vec![
                rot_node("rrobe1_g", q90, q90, 1.0),
                pos_node("rootdummy", Vec3::new(5.0, -3.0, 0.0), Vec3::new(5.0, -3.0, 0.0), 1.0),
                rot_node("rhand", q90, q90, 1.0),
            ],
        ));

        let mut graph = PoseGraph::new(&model);
        let rrobe = model.find("rrobe1_g").unwrap();
        let rd = model.find("rootdummy").unwrap();
        let rhand = model.find("rhand").unwrap();

        graph.play(LayerSlot::BaseLocomotion, "a", 0.0, true);
        let _ = graph.evaluate(&model, &[&model]);

        graph.play(LayerSlot::BaseLocomotion, "b", 0.2, true);
        graph.step(1.0 / 60.0);
        let mid = graph.evaluate(&model, &[&model]);

        // Cloth bone MUST snap immediately to target (zero double-lag on top of RobeClothSim).
        assert!(mid.local[rrobe].1.angle_between(q90) < 1e-4, "cloth bone must be excluded from inertial lag");
        // rootdummy XY MUST snap immediately (never detach visual mesh across walkmesh!).
        assert!((mid.local[rd].0.x - 5.0).abs() < 1e-4, "rootdummy X must not inertialize");
        assert!((mid.local[rd].0.y + 3.0).abs() < 1e-4, "rootdummy Y must not inertialize");
        // Non-cloth bone rhand MUST inertialize smoothly.
        assert!(mid.local[rhand].1.angle_between(Quat::IDENTITY) < 0.15, "rhand should smoothly lag near clip a");

        // Verify all 15 vanilla cloth bone prefixes match.
        for name in [
            "fRobe1_g", "fRobe2_g", "mRobe1_g", "mRobe2_g", "mRobe3_g",
            "lRobe1_g", "lRobe2_g", "lRobe3_g", "rRobe1_g", "rRobe2_g", "rRobe3_g",
            "lSleeve1_g", "lSleeve2_g", "rSleeve1_g", "rSleeve2_g",
        ] {
            assert!(is_cloth_bone_name(name), "expected cloth bone exclusion for {name}");
        }
        assert!(!is_cloth_bone_name("rhand"));
        assert!(!is_cloth_bone_name("torso_g"));
    }

    #[test]
    fn angular_velocity_clamps_safely_on_teleport_frames() {
        let mut model = test_humanoid_model();
        // Extreme jump from 0 -> 179 deg in one 1/60s frame (~187 rad/s raw!).
        let q0 = Quat::IDENTITY;
        let q1 = Quat::from_rotation_z(179.0_f32.to_radians());
        model.animations.push(clip("snap", 0.1, vec![sampled_rot_node("rhand", &[(0.0, q0), (1.0 / 60.0, q1), (0.1, q1)])]));
        model.animations.push(clip("idle", 1.0, vec![rot_node("rhand", q1, q1, 1.0)]));

        let mut graph = PoseGraph::new(&model);
        graph.play(LayerSlot::BaseLocomotion, "snap", 0.0, false);
        let _ = graph.evaluate(&model, &[&model]);
        graph.step(1.0 / 60.0);
        let _ = graph.evaluate(&model, &[&model]);

        let rhand = model.find("rhand").unwrap();
        assert!(
            graph.prev_ang_vel[rhand].length() <= MAX_INERTIAL_ANGULAR_VEL_RAD_S + 1e-3,
            "angular velocity must clamp to 22 rad/s, got {}",
            graph.prev_ang_vel[rhand].length()
        );
        graph.play(LayerSlot::BaseLocomotion, "idle", 0.15, true);
        for _ in 0..12 {
            graph.step(1.0 / 60.0);
            let p = graph.evaluate(&model, &[&model]);
            assert!(p.local[rhand].1.is_finite() && p.local[rhand].1.is_normalized());
        }
    }

    #[test]
    fn run_to_stance_weighted_brake_eliminates_subframe_snap_and_bounds_overshoot() {
        // Direct channel comparison: when a sprinting limb crosses within 0.02 rad of stance
        // at -8.0 rad/s, standard Bolsover collapses t1 to 0.0125 s (< 1 frame), whereas
        // weighted braking keeps the full 0.28 s C2 settle and bounds overshoot <= 0.14 rad.
        let strict = QuinticChannel::from_initial(0.02, -8.0, 0.28);
        assert!(strict.t1 < 0.02, "baseline Bolsover collapses t1 on small offset / high vel");

        let brake = QuinticChannel::from_initial_weighted_brake(
            0.02,
            -8.0,
            RUN_TO_STANCE_MIN_BRAKE_S,
            BRAKE_MAX_ROT_OVERSHOOT_RAD,
        );
        assert!((brake.t1 - RUN_TO_STANCE_MIN_BRAKE_S).abs() < 1e-6);
        let mut min_val = f32::INFINITY;
        for i in 0..=200 {
            let t = brake.t1 * (i as f32 / 200.0);
            let v = brake.eval(t);
            assert!(v.is_finite());
            min_val = min_val.min(v);
        }
        assert!(
            min_val < 0.0 && min_val >= -BRAKE_MAX_ROT_OVERSHOOT_RAD - 1e-4,
            "weighted brake must allow natural bounded follow-through overshoot in [-0.14, 0): got {min_val}"
        );
        assert_eq!(brake.eval(brake.t1), 0.0);

        // Outward-swinging sprinting limb (+15 rad/s away from stance) MUST also stay bounded
        // within x0 + BRAKE_MAX_ROT_OVERSHOOT_RAD (never flinging 40+ deg past sprint peak!).
        let outward = QuinticChannel::from_initial_weighted_brake(
            0.05,
            15.0,
            RUN_TO_STANCE_MIN_BRAKE_S,
            BRAKE_MAX_ROT_OVERSHOOT_RAD,
        );
        let mut max_out = 0.0f32;
        for i in 0..=200 {
            let t = outward.t1 * (i as f32 / 200.0);
            max_out = max_out.max(outward.eval(t));
        }
        assert!(
            max_out <= 0.05 + BRAKE_MAX_ROT_OVERSHOOT_RAD + 1e-3,
            "outward weighted brake excursion must stay bounded <= x0 + 0.14: got {max_out}"
        );
        assert_eq!(outward.eval(outward.t1), 0.0);

        // End-to-end PoseGraph run -> stance test on BaseLocomotion: upgrades 0.22 s -> 0.28 s
        // and delivers C2 smooth convergence with zero brick-wall stop across rk_dwm_run -> rk_dwm_stance.
        let mut model = test_humanoid_model();
        let dt = 1.0 / 60.0;
        let run_samples: Vec<(f32, Quat)> = (0..=30)
            .map(|i| {
                let t = i as f32 * dt;
                (t, Quat::from_rotation_x(0.45 - 8.0 * t))
            })
            .collect();
        model.animations.push(clip("rk_dwm_run", 0.5, vec![sampled_rot_node("rthigh_g", &run_samples)]));
        model.animations.push(clip(
            "rk_dwm_stance",
            1.0,
            vec![rot_node("rthigh_g", Quat::IDENTITY, Quat::IDENTITY, 1.0)],
        ));

        let mut graph = PoseGraph::new(&model);
        let rthigh = model.find("rthigh_g").unwrap();
        graph.play(LayerSlot::BaseLocomotion, "rk_dwm_run", 0.0, true);
        let _ = graph.evaluate(&model, &[&model]);
        // Step 3 frames (t = 0.05 s -> angle = 0.05 rad, vel = -8.0 rad/s heading straight into stance!).
        for _ in 0..3 {
            graph.step(dt);
            let _ = graph.evaluate(&model, &[&model]);
        }
        graph.play(LayerSlot::BaseLocomotion, "rk_dwm_stance", 0.22, true);
        assert!(
            graph.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_duration >= RUN_TO_STANCE_MIN_BRAKE_S - 1e-5,
            "run -> stance transition must enforce >= 0.28 s weighted braking duration"
        );
        graph.step(dt);
        let p1 = graph.evaluate(&model, &[&model]);
        assert!(graph.is_inertializing(), "weighted brake must stay active beyond 1 frame");
        assert!(p1.local[rthigh].1.is_normalized());
        // Still actively settling smoothly past frame 6 (0.10 s) instead of brick-wall snapping in 1 frame!
        for _ in 0..5 {
            graph.step(dt);
            let p = graph.evaluate(&model, &[&model]);
            assert!(p.local[rthigh].1.is_finite() && p.local[rthigh].1.is_normalized());
        }
        assert!(graph.is_inertializing(), "weighted brake must still smoothly settle at 0.10 s");
        for _ in 0..20 {
            graph.step(dt);
            let p = graph.evaluate(&model, &[&model]);
            assert!(p.local[rthigh].1.is_finite() && p.local[rthigh].1.is_normalized());
        }
        assert!(!graph.is_inertializing(), "weighted brake must converge cleanly to exact stance");
        let done = graph.evaluate(&model, &[&model]);
        assert!(done.local[rthigh].1.angle_between(Quat::IDENTITY) < 1e-4);
    }

    #[test]
    fn weighted_brake_covers_kotor_form_stances_stealth_and_never_contaminates_full_action() {
        // 1. All 7 single-lightsaber form stances, vanilla 1H/2H/DW/unarmed/blaster ready stances,
        //    and stealth crouch idles MUST trigger weighted braking; attacks/runs MUST NOT.
        for stance in [
            "g2r1", "g2r2", "g2r3", "g2r4", "g2r5", "g2r6", "g2r7",
            "g1r1", "g3r1", "g4r1", "g8r1", "g10r1",
            "b5r1", "b6r1", "b7r1",
            "cwalk", "stealth", "rk_dwm_stance", "pause1", "cpause1",
        ] {
            assert!(is_stance_or_idle_clip(stance), "expected stance/idle match for {stance}");
        }
        for non_stance in [
            "g2a1", "rk_dwm_l1", "rk_run_saber", "runss", "rk_evade_fwd", "rk_echo_stagger",
        ] {
            assert!(!is_stance_or_idle_clip(non_stance), "unexpected stance match for {non_stance}");
        }
        assert!(is_run_locomotion_clip("rk_run_saber"));
        assert!(is_run_locomotion_clip("runss"));
        assert!(is_run_locomotion_clip("crun"));
        assert!(!is_run_locomotion_clip("rk_gf_pistol_run_shoot"));

        // 2. End-to-end single-saber sprint -> Juyo form stance (`rk_run_saber -> g2r7`) and
        //    vanilla vibrosword sprint -> ready stance (`runss -> g2r1`) both trigger weighted brake.
        let mut model = test_humanoid_model();
        let dt = 1.0 / 60.0;
        let run_samples: Vec<(f32, Quat)> = (0..=30)
            .map(|i| (i as f32 * dt, Quat::from_rotation_x(0.45 - 8.0 * (i as f32 * dt))))
            .collect();
        model.animations.push(clip("rk_run_saber", 0.5, vec![sampled_rot_node("rthigh_g", &run_samples)]));
        model.animations.push(clip("runss", 0.5, vec![sampled_rot_node("rthigh_g", &run_samples)]));
        model.animations.push(clip("g2r7", 1.0, vec![rot_node("rthigh_g", Quat::IDENTITY, Quat::IDENTITY, 1.0)]));
        model.animations.push(clip("g2r1", 1.0, vec![rot_node("rthigh_g", Quat::IDENTITY, Quat::IDENTITY, 1.0)]));
        model.animations.push(clip("rk_dwm_l1", 0.6, vec![rot_node("rthigh_g", Quat::IDENTITY, Quat::IDENTITY, 0.6)]));

        for (run_clip, stance_clip) in [("rk_run_saber", "g2r7"), ("runss", "g2r1")] {
            let mut g = PoseGraph::new(&model);
            g.play(LayerSlot::BaseLocomotion, run_clip, 0.0, true);
            let _ = g.evaluate(&model, &[&model]);
            for _ in 0..3 {
                g.step(dt);
                let _ = g.evaluate(&model, &[&model]);
            }
            g.play(LayerSlot::BaseLocomotion, stance_clip, 0.14, true);
            assert!(
                g.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_duration >= RUN_TO_STANCE_MIN_BRAKE_S - 1e-5,
                "{run_clip} -> {stance_clip} must engage >= 0.28 s weighted braking"
            );
            assert!(g.pending_inertial.is_some_and(|p| p.weighted_brake));
        }

        // 3. Same-frame Run -> FullAction Attack + BaseLocomotion Stance MUST NOT contaminate the
        //    0.06 s FullAction attack transition with weighted braking or inflate BaseLocomotion!
        let mut g = PoseGraph::new(&model);
        g.play(LayerSlot::BaseLocomotion, "rk_run_saber", 0.0, true);
        let _ = g.evaluate(&model, &[&model]);
        for _ in 0..3 {
            g.step(dt);
            let _ = g.evaluate(&model, &[&model]);
        }
        // Frame of attack press (matches redeemed_playtest.rs:32879-32886):
        // FullAction plays tight 0.06 s attack, and same frame BaseLocomotion shifts run -> stance.
        g.play(LayerSlot::FullAction, "rk_dwm_l1", 0.06, false);
        g.play(LayerSlot::BaseLocomotion, "g2r7", 0.12, true);
        assert!(
            g.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_duration <= 0.13,
            "BaseLocomotion must NOT inflate to 0.28 s while FullAction is active"
        );
        assert!(
            g.pending_inertial.is_none_or(|p| !p.weighted_brake),
            "FullAction attack inertialization must remain strict zero-overshoot Bolsover"
        );
    }
}
