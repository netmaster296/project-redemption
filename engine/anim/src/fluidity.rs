//! Secondary Procedural Human Momentum & Living Stance Layer (`HumanFluidityLayer`).
//!
//! Layers subtle, biomechanically grounded secondary motion on top of an evaluated
//! [`PoseGraph`](crate::PoseGraph) skeleton pose **before** `TwoHandHiltLockIK` and
//! [`RobeClothSim`](crate::RobeClothSim):
//! 1. **Locomotion Banking & Acceleration Lean**: analytical second-order damped spring
//!    (`zeta = 0.88`, `omega = 9.0 rad/s`) turning yaw rate into subtle inward lateral bank roll
//!    (`±6.5°`, distributed `35% pelvis_g / 40% torso_g / 25% torsoUpr_g`) and forward/braking
//!    acceleration into drive pitch (`-5.5°` forward / `+4.5°` back). Automatically attenuates to
//!    EXACT `0.0` during active strikes/evades/flips so weapon hitboxes stay 100% deterministic.
//! 2. **Living Combat Breathing & Subtle Weight Shift**: multi-harmonic organic chest breathing
//!    (`~0.28 Hz` + `0.56 Hz` asymmetric exhale) with subtle symmetrical shoulder settle and a tiny
//!    lateral pelvic weight sway (`0.19 Hz`, `±1.2°`), smoothly attenuated to EXACT `0.0` during
//!    active strikes/evades/flips.
//! 3. **Subtle Head Target Tracking (Look-At Stabilization)**: spring-smoothed neck/head bias
//!    clamped strictly to `±28°` yaw and `±15°` pitch toward a locked target during stances,
//!    strafing, and recovery; automatically yields (`weight -> 0.0`) during full-body spin/flip
//!    clips where head spotting is already authored.
//! 4. **Impact Kinetic Recoil Impulse**: snappy damped upper-torso/shoulder micro-torque recoil
//!    triggered on landed heavy hits, guard breaks, parries, and deflections.
//!
//! Strictly opt-in (zero side effects in vanilla mode), basis-invariant in KOTOR II model space
//! (`+Y` forward, `+X` right, `+Z` up), and zero heap allocations per frame.

use std::f32::consts::TAU;

use glam::{Quat, Vec2, Vec3};
use tsl_formats::mdl::Model;

use crate::pose::{AnimPose, topological_node_order};

/// Default damping ratio for locomotion banking & acceleration lean springs.
pub const BANK_SPRING_ZETA: f32 = 0.88;
/// Default natural angular frequency (rad/s) for locomotion banking & acceleration lean springs.
pub const BANK_SPRING_OMEGA: f32 = 9.0;
/// Maximum lateral bank roll magnitude (radians, `6.5°`).
pub const MAX_BANK_ROLL_RAD: f32 = 6.5_f32 * std::f32::consts::PI / 180.0;
/// Maximum forward sprint drive lean (radians, `-5.5°` around model `+X`).
pub const MAX_ACCEL_FORWARD_PITCH_RAD: f32 = -5.5_f32 * std::f32::consts::PI / 180.0;
/// Maximum braking lean-back (radians, `+4.5°` around model `+X`).
pub const MAX_BRAKE_BACK_PITCH_RAD: f32 = 4.5_f32 * std::f32::consts::PI / 180.0;
/// Maximum lateral pelvic weight sway magnitude during living idle/stance (radians, `1.2°`).
pub const MAX_PELVIC_SWAY_RAD: f32 = 1.2_f32 * std::f32::consts::PI / 180.0;
/// Maximum head look-at yaw magnitude (radians, `±28°`).
pub const MAX_HEAD_YAW_RAD: f32 = 28.0_f32 * std::f32::consts::PI / 180.0;
/// Maximum head look-at pitch magnitude (radians, `±15°`).
pub const MAX_HEAD_PITCH_RAD: f32 = 15.0_f32 * std::f32::consts::PI / 180.0;

/// Pelvis / lower-torso / upper-torso distribution weights for banking & acceleration lean.
const LEAN_PELVIS_WEIGHT: f32 = 0.35;
const LEAN_TORSO_WEIGHT: f32 = 0.40;
const LEAN_TORSO_UPR_WEIGHT: f32 = 0.25;

/// Head tracking springs.
const HEAD_SPRING_ZETA: f32 = 0.90;
const HEAD_SPRING_OMEGA: f32 = 10.5;

/// Impact kinetic recoil springs (snappy ~0.18 s settle).
const RECOIL_SPRING_ZETA: f32 = 0.72;
const RECOIL_SPRING_OMEGA: f32 = 19.0;
const MAX_RECOIL_PITCH_RAD: f32 = 5.5_f32 * std::f32::consts::PI / 180.0;
const MAX_RECOIL_ROLL_RAD: f32 = 4.5_f32 * std::f32::consts::PI / 180.0;
const MAX_RECOIL_YAW_RAD: f32 = 4.0_f32 * std::f32::consts::PI / 180.0;

/// Smooth weight ramp rates (1/s) guaranteeing clean fade-to-exact-zero before active hit frames.
const ACTION_ATTEN_DOWN_RATE: f32 = 1.0 / 0.06; // 60 ms -> exact 0.0 before active strike window
const ACTION_ATTEN_UP_RATE: f32 = 1.0 / 0.18;
const BANK_UP_RATE: f32 = 1.0 / 0.12;
const LOOK_DOWN_RATE: f32 = 1.0 / 0.08;
const LOOK_UP_RATE: f32 = 1.0 / 0.18;

/// Analytical second-order damped harmonic oscillator (unconditionally stable for any `dt >= 0`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring1D {
    pub value: f32,
    pub velocity: f32,
}

impl Spring1D {
    /// Resets value and velocity to `0.0`.
    #[inline]
    pub fn reset(&mut self) {
        self.value = 0.0;
        self.velocity = 0.0;
    }

    /// Adds an instantaneous velocity impulse (e.g. recoil torque on hit or parry).
    #[inline]
    pub fn add_velocity(&mut self, dv: f32) {
        if dv.is_finite() {
            self.velocity += dv;
        }
    }

    /// Advances the spring toward `target` over `dt` seconds with natural frequency `omega`
    /// (rad/s) and damping ratio `zeta` (`< 1.0` underdamped, `>= 1.0` critically damped).
    pub fn step(&mut self, target: f32, dt: f32, omega: f32, zeta: f32) {
        if !dt.is_finite() || dt <= 0.0 || !target.is_finite() || omega <= 0.0 {
            return;
        }
        let dt = dt.min(0.1);
        let x0 = self.value - target;
        let v0 = self.velocity;
        if zeta < 1.0 - 1e-4 {
            let wd = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega * dt).exp();
            let cos = (wd * dt).cos();
            let sin = (wd * dt).sin();
            let coeff = (v0 + zeta * omega * x0) / wd;
            self.value = target + decay * (x0 * cos + coeff * sin);
            self.velocity = decay
                * ((coeff * wd - zeta * omega * x0) * cos - (x0 * wd + zeta * omega * coeff) * sin);
        } else {
            let decay = (-omega * dt).exp();
            let c2 = v0 + omega * x0;
            self.value = target + decay * (x0 + c2 * dt);
            self.velocity = decay * (c2 - omega * (x0 + c2 * dt));
        }
        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.reset();
        }
    }
}

/// Per-frame kinematic & combat state fed into [`HumanFluidityLayer::apply_local`].
#[derive(Clone, Copy, Debug, Default)]
pub struct FluidityInput {
    /// Elapsed frame delta time (seconds).
    pub dt: f32,
    /// Signed character yaw angular rate (rad/s; `+` = turning left / CCW from above).
    pub yaw_rate_rad_s: f32,
    /// Forward horizontal acceleration in character-local space (m/s^2; `+` = speeding up, `-` = braking).
    pub accel_fwd_m_s2: f32,
    /// Forward horizontal speed magnitude (m/s).
    pub speed_m_s: f32,
    /// True during any active attack, strike, evade, flip, or special clip. Attenuates banking,
    /// breathing, and pelvic weight sway to exact `0.0` so hitboxes remain 100% deterministic.
    pub in_active_combat_action: bool,
    /// True during full-body spins, somersaults, backflips, or vaults. Yields head tracking to `0.0`.
    pub in_spin_or_flip: bool,
    /// True when dead or in cutscene dialogue (attenuates all procedural layers cleanly to `0.0`).
    pub suppressed: bool,
    /// Desired head look-at `(yaw_rad, pitch_rad)` in model space (`+Y` forward, `+yaw` left, `+pitch` up).
    /// Automatically clamped strictly to `±28°` yaw and `±15°` pitch.
    pub look_at_yaw_pitch: Option<(f32, f32)>,
    /// True when the character is currently locomoting (walk/run/strafe).
    pub moving: bool,
}

/// Cached skeleton node indices and preallocated scratch buffers for [`HumanFluidityLayer`].
#[derive(Clone, Debug)]
pub struct HumanFluidityLayer {
    skeleton_name: String,
    node_count: usize,
    parents: Vec<Option<usize>>,
    topo_order: Vec<usize>,
    pelvis: Option<usize>,
    torso: Option<usize>,
    torso_upr: Option<usize>,
    lcollar: Option<usize>,
    rcollar: Option<usize>,
    neck: Option<usize>,
    head: Option<usize>,
    headhook: Option<usize>,
    has_head_bone: bool,
    world_rot_scratch: Vec<Quat>,

    // Continuous oscillator clock.
    time_s: f32,

    // Smoothed blend gates (`0.0..=1.0`).
    bank_weight: f32,
    living_weight: f32,
    look_at_weight: f32,

    // Second-order springs.
    bank_spring: Spring1D,
    pitch_spring: Spring1D,
    head_yaw_spring: Spring1D,
    head_pitch_spring: Spring1D,
    recoil_pitch_spring: Spring1D,
    recoil_roll_spring: Spring1D,
    recoil_yaw_spring: Spring1D,
}

impl HumanFluidityLayer {
    /// Builds a [`HumanFluidityLayer`] bound to `skeleton` (zero-cost no-op on non-humanoid rigs).
    pub fn from_model(skeleton: &Model) -> Self {
        let node_count = skeleton.nodes.len();
        let parents = skeleton.nodes.iter().map(|n| n.parent).collect();
        let topo_order = topological_node_order(skeleton);
        let find = |names: &[&str]| names.iter().find_map(|n| skeleton.find(n));

        let pelvis = find(&["pelvis_g", "pelvis"]);
        let torso = find(&["torso_g", "torso"]);
        let torso_upr = find(&["torsoupr_g", "torsoupr", "torsomid_g"]);
        let lcollar = find(&["lcollar_dum", "lcollar_g", "lcollar"]);
        let rcollar = find(&["rcollar_dum", "rcollar_g", "rcollar"]);
        let neck = find(&["necklwr_g", "neck_g", "neck"]);
        let head = find(&["hturn_g", "head_g", "head"]);
        let headhook = find(&["headhook"]);
        let has_head_bone = head.is_some();

        Self {
            skeleton_name: skeleton.name.clone(),
            node_count,
            parents,
            topo_order,
            pelvis,
            torso,
            torso_upr,
            lcollar,
            rcollar,
            neck,
            head,
            headhook,
            has_head_bone,
            world_rot_scratch: vec![Quat::IDENTITY; node_count],
            time_s: 0.0,
            bank_weight: 0.0,
            living_weight: 0.0,
            look_at_weight: 0.0,
            bank_spring: Spring1D::default(),
            pitch_spring: Spring1D::default(),
            head_yaw_spring: Spring1D::default(),
            head_pitch_spring: Spring1D::default(),
            recoil_pitch_spring: Spring1D::default(),
            recoil_roll_spring: Spring1D::default(),
            recoil_yaw_spring: Spring1D::default(),
        }
    }

    /// Rebinds node indices to a new skeleton (e.g. armor equip or party-leader switch).
    pub fn rebind(&mut self, skeleton: &Model) {
        *self = Self::from_model(skeleton);
    }

    /// Resets all spring velocities, blend gates, and recoil impulses back to neutral rest.
    pub fn reset(&mut self) {
        self.bank_weight = 0.0;
        self.living_weight = 0.0;
        self.look_at_weight = 0.0;
        self.bank_spring.reset();
        self.pitch_spring.reset();
        self.head_yaw_spring.reset();
        self.head_pitch_spring.reset();
        self.recoil_pitch_spring.reset();
        self.recoil_roll_spring.reset();
        self.recoil_yaw_spring.reset();
    }

    /// Current locomotion banking & acceleration lean blend weight (`0.0..=1.0`).
    #[inline]
    pub fn bank_weight(&self) -> f32 {
        self.bank_weight
    }

    /// Current living breathing & pelvic weight sway blend weight (`0.0..=1.0`).
    #[inline]
    pub fn living_weight(&self) -> f32 {
        self.living_weight
    }

    /// Current head look-at tracking blend weight (`0.0..=1.0`).
    #[inline]
    pub fn look_at_weight(&self) -> f32 {
        self.look_at_weight
    }

    /// Current banking roll angle (radians, after weight attenuation).
    #[inline]
    pub fn current_bank_roll_rad(&self) -> f32 {
        (self.bank_spring.value * self.bank_weight).clamp(-MAX_BANK_ROLL_RAD, MAX_BANK_ROLL_RAD)
    }

    /// Current acceleration/braking pitch lean (radians, after weight attenuation).
    #[inline]
    pub fn current_accel_pitch_rad(&self) -> f32 {
        (self.pitch_spring.value * self.bank_weight)
            .clamp(MAX_ACCEL_FORWARD_PITCH_RAD, MAX_BRAKE_BACK_PITCH_RAD)
    }

    /// Current smoothed head tracking `(yaw_rad, pitch_rad)` (after weight attenuation).
    #[inline]
    pub fn current_head_look_at_rad(&self) -> (f32, f32) {
        (
            (self.head_yaw_spring.value * self.look_at_weight)
                .clamp(-MAX_HEAD_YAW_RAD, MAX_HEAD_YAW_RAD),
            (self.head_pitch_spring.value * self.look_at_weight)
                .clamp(-MAX_HEAD_PITCH_RAD, MAX_HEAD_PITCH_RAD),
        )
    }

    /// True if a `head_g` or `hturn_g` node exists (vs. headless KOTOR II bodies using `headhook`).
    #[inline]
    pub fn has_head_bone(&self) -> bool {
        self.has_head_bone
    }

    /// Injects a snappy, damped micro-torque recoil impulse onto the upper torso & shoulders
    /// when landing a heavy strike, guard-breaking, parrying, or deflecting a blaster/saber.
    ///
    /// - `intensity`: normalized impulse strength (`0.0..=1.5`, e.g. `0.3` light, `0.65` heavy,
    ///   `0.95` finisher/guard-break, `0.85` parry).
    /// - `dir`: impulse direction in character **model space** (`+Y` forward, `+X` right, `+Z` up).
    ///   Zero-length or non-finite directions default cleanly to backward recoil `(0, -1, 0)`.
    pub fn trigger_impact_impulse(&mut self, intensity: f32, dir: Vec3) {
        if !intensity.is_finite() || intensity <= 0.0 {
            return;
        }
        let mag = intensity.clamp(0.0, 1.5);
        let dxy = if dir.is_finite() {
            let h = Vec2::new(dir.x, dir.y);
            if h.length_squared() > 1e-6 { h.normalize() } else { Vec2::new(0.0, -1.0) }
        } else {
            Vec2::new(0.0, -1.0)
        };
        // Forward dir (+Y) kicks pitch forward (-X); backward dir (-Y) snaps torso back (+X).
        self.recoil_pitch_spring.add_velocity(-dxy.y * mag * 1.45);
        // Rightward dir (+X) rolls torso right (+Y) and adds subtle counter-twist yaw.
        self.recoil_roll_spring.add_velocity(dxy.x * mag * 1.15);
        self.recoil_yaw_spring.add_velocity(-dxy.x * mag * 0.90);
    }

    /// Advances all secondary procedural springs and applies the resulting local bone rotation
    /// deltas directly into `pose` (convenience wrapper around [`Self::apply_local`]).
    pub fn apply_pose(&mut self, skeleton: &Model, pose: &mut AnimPose, input: FluidityInput) {
        if skeleton.nodes.len() != self.node_count || !skeleton.name.eq_ignore_ascii_case(&self.skeleton_name) {
            self.rebind(skeleton);
        }
        self.apply_local(&mut pose.local, input);
    }

    /// Advances all secondary procedural springs and applies the resulting model-space rotation
    /// deltas directly into `pose_local` with **zero heap allocations**.
    ///
    /// Call **before** `TwoHandHiltLockIK` and `RobeClothSim::step_local` so weapon grips stay
    /// locked to the hilt and cloth physics react organically to leaning, breathing, and recoil.
    pub fn apply_local(&mut self, pose_local: &mut [(Vec3, Quat)], input: FluidityInput) {
        if self.node_count == 0 || pose_local.len() < self.node_count {
            return;
        }
        let dt = if input.dt.is_finite() && input.dt > 0.0 { input.dt.min(0.1) } else { 0.0 };
        if dt > 0.0 {
            self.time_s += dt;
            if self.time_s > 10_000.0 {
                // Keep harmonic sine arguments accurate across multi-hour sessions.
                self.time_s %= 1000.0;
            }
        }

        // 1. Update smooth blend gates.
        let allow_motion = !input.suppressed && !input.in_active_combat_action && !input.in_spin_or_flip;
        let allow_look = !input.suppressed && !input.in_spin_or_flip && input.look_at_yaw_pitch.is_some();

        if dt > 0.0 {
            self.bank_weight = ramp_toward(
                self.bank_weight,
                if allow_motion { 1.0 } else { 0.0 },
                dt,
                if allow_motion { BANK_UP_RATE } else { ACTION_ATTEN_DOWN_RATE },
            );
            self.living_weight = ramp_toward(
                self.living_weight,
                if allow_motion { 1.0 } else { 0.0 },
                dt,
                if allow_motion { ACTION_ATTEN_UP_RATE } else { ACTION_ATTEN_DOWN_RATE },
            );
            self.look_at_weight = ramp_toward(
                self.look_at_weight,
                if allow_look { 1.0 } else { 0.0 },
                dt,
                if allow_look { LOOK_UP_RATE } else { LOOK_DOWN_RATE },
            );
        }

        if input.suppressed {
            self.recoil_pitch_spring.reset();
            self.recoil_roll_spring.reset();
            self.recoil_yaw_spring.reset();
        }

        // 2. Step springs.
        let (target_bank, target_pitch) = if allow_motion {
            let yaw_rate = if input.yaw_rate_rad_s.is_finite() { input.yaw_rate_rad_s } else { 0.0 };
            let accel = if input.accel_fwd_m_s2.is_finite() { input.accel_fwd_m_s2 } else { 0.0 };
            let speed = if input.speed_m_s.is_finite() { input.speed_m_s.max(0.0) } else { 0.0 };
            // Turning left (yaw_rate > 0) banks left (-angle around +Y).
            let bank = (-yaw_rate * 0.045).clamp(-MAX_BANK_ROLL_RAD, MAX_BANK_ROLL_RAD);
            // Forward accel (+accel) leans forward (-angle around +X); braking leans back (+angle).
            let sprint_bias = if input.moving {
                let s = ((speed - 2.5) / 2.5).clamp(0.0, 1.0);
                -2.2_f32.to_radians() * s
            } else {
                0.0
            };
            let pitch = (-accel * 0.011 + sprint_bias)
                .clamp(MAX_ACCEL_FORWARD_PITCH_RAD, MAX_BRAKE_BACK_PITCH_RAD);
            (bank, pitch)
        } else {
            (0.0, 0.0)
        };

        let (target_head_yaw, target_head_pitch) = if allow_look {
            let (y, p) = input.look_at_yaw_pitch.unwrap_or((0.0, 0.0));
            (
                if y.is_finite() { y.clamp(-MAX_HEAD_YAW_RAD, MAX_HEAD_YAW_RAD) } else { 0.0 },
                if p.is_finite() { p.clamp(-MAX_HEAD_PITCH_RAD, MAX_HEAD_PITCH_RAD) } else { 0.0 },
            )
        } else {
            (0.0, 0.0)
        };

        if dt > 0.0 {
            self.bank_spring.step(target_bank, dt, BANK_SPRING_OMEGA, BANK_SPRING_ZETA);
            self.pitch_spring.step(target_pitch, dt, BANK_SPRING_OMEGA, BANK_SPRING_ZETA);
            self.head_yaw_spring.step(target_head_yaw, dt, HEAD_SPRING_OMEGA, HEAD_SPRING_ZETA);
            self.head_pitch_spring.step(target_head_pitch, dt, HEAD_SPRING_OMEGA, HEAD_SPRING_ZETA);
            self.recoil_pitch_spring.step(0.0, dt, RECOIL_SPRING_OMEGA, RECOIL_SPRING_ZETA);
            self.recoil_roll_spring.step(0.0, dt, RECOIL_SPRING_OMEGA, RECOIL_SPRING_ZETA);
            self.recoil_yaw_spring.step(0.0, dt, RECOIL_SPRING_OMEGA, RECOIL_SPRING_ZETA);
        }

        // Clamp recoil excursions softly so even stacked impacts stay grounded & athletic.
        self.recoil_pitch_spring.value = self
            .recoil_pitch_spring
            .value
            .clamp(-MAX_RECOIL_PITCH_RAD, MAX_RECOIL_PITCH_RAD);
        self.recoil_roll_spring.value = self
            .recoil_roll_spring
            .value
            .clamp(-MAX_RECOIL_ROLL_RAD, MAX_RECOIL_ROLL_RAD);
        self.recoil_yaw_spring.value = self
            .recoil_yaw_spring
            .value
            .clamp(-MAX_RECOIL_YAW_RAD, MAX_RECOIL_YAW_RAD);

        // 3. Compute exact per-layer angles (exact 0.0 when attenuated!).
        let bank_angle = self.current_bank_roll_rad();
        let pitch_angle = self.current_accel_pitch_rad();

        // Multi-harmonic living breathing (~0.28 Hz asymmetric inhale/exhale) & pelvic sway (0.19 Hz).
        let (breath_pitch, shoulder_settle, pelvic_sway) = if self.living_weight > 0.0 {
            let t = self.time_s;
            let breath = (TAU * 0.28 * t).sin() + 0.22 * (TAU * 0.56 * t - 0.6).sin();
            let sway = (TAU * 0.19 * t + 0.8).sin() * 0.85 + (TAU * 0.38 * t).sin() * 0.15;
            let w = self.living_weight;
            // Subtle chest lift (+X = back slightly on inhale) & shoulder settle.
            let bp = breath * 1.15_f32.to_radians() * w;
            let ss = breath * 0.75_f32.to_radians() * w;
            let ps = (sway * MAX_PELVIC_SWAY_RAD * w).clamp(-MAX_PELVIC_SWAY_RAD, MAX_PELVIC_SWAY_RAD);
            (bp, ss, ps)
        } else {
            (0.0, 0.0, 0.0)
        };

        let (head_yaw, head_pitch) = self.current_head_look_at_rad();
        let recoil_pitch = self.recoil_pitch_spring.value;
        let recoil_roll = self.recoil_roll_spring.value;
        let recoil_yaw = self.recoil_yaw_spring.value;

        let any_lean = bank_angle.abs() > 1e-6 || pitch_angle.abs() > 1e-6;
        let any_living = breath_pitch.abs() > 1e-6 || shoulder_settle.abs() > 1e-6 || pelvic_sway.abs() > 1e-6;
        let any_recoil = recoil_pitch.abs() > 1e-6 || recoil_roll.abs() > 1e-6 || recoil_yaw.abs() > 1e-6;
        let any_look = head_yaw.abs() > 1e-6 || head_pitch.abs() > 1e-6;

        // Fast exact no-op when all secondary layers are zero (e.g. active strike frames).
        if !any_lean && !any_living && !any_recoil && !any_look {
            return;
        }

        // 4. Compute model-space rotations top-down (zero allocations).
        self.recompute_world_rots(pose_local);

        // Apply pelvis deltas (35% lean + full lateral pelvic sway).
        if let Some(pelvis) = self.pelvis {
            let p_pitch = pitch_angle * LEAN_PELVIS_WEIGHT;
            let p_roll = bank_angle * LEAN_PELVIS_WEIGHT + pelvic_sway;
            if p_pitch.abs() > 1e-6 || p_roll.abs() > 1e-6 {
                let d = Quat::from_rotation_x(p_pitch) * Quat::from_rotation_y(p_roll);
                self.apply_model_delta(pose_local, pelvis, d);
            }
        }

        // Apply lower-torso deltas (40% lean + gentle 0.45x sway counter-balance + 35% recoil).
        if let Some(torso) = self.torso {
            let t_pitch = pitch_angle * LEAN_TORSO_WEIGHT + recoil_pitch * 0.35;
            let t_roll = bank_angle * LEAN_TORSO_WEIGHT - pelvic_sway * 0.45 + recoil_roll * 0.35;
            let t_yaw = recoil_yaw * 0.35;
            if t_pitch.abs() > 1e-6 || t_roll.abs() > 1e-6 || t_yaw.abs() > 1e-6 {
                let d = Quat::from_rotation_z(t_yaw)
                    * Quat::from_rotation_x(t_pitch)
                    * Quat::from_rotation_y(t_roll);
                self.apply_model_delta(pose_local, torso, d);
            }
        }

        // Refresh world rotations before upper-torso/collar/head so parent deltas propagate cleanly.
        self.recompute_world_rots(pose_local);

        // Apply upper-torso deltas (25% lean + full chest breathing + 65% recoil).
        if let Some(tu) = self.torso_upr {
            let u_pitch = pitch_angle * LEAN_TORSO_UPR_WEIGHT + breath_pitch + recoil_pitch * 0.65;
            let u_roll = bank_angle * LEAN_TORSO_UPR_WEIGHT + recoil_roll * 0.65;
            let u_yaw = recoil_yaw * 0.65;
            if u_pitch.abs() > 1e-6 || u_roll.abs() > 1e-6 || u_yaw.abs() > 1e-6 {
                let d = Quat::from_rotation_z(u_yaw)
                    * Quat::from_rotation_x(u_pitch)
                    * Quat::from_rotation_y(u_roll);
                self.apply_model_delta(pose_local, tu, d);
            }
        } else if breath_pitch.abs() > 1e-6
            && let Some(torso) = self.torso
        {
            self.apply_model_delta(pose_local, torso, Quat::from_rotation_x(breath_pitch));
        }

        self.recompute_world_rots(pose_local);

        // Subtle symmetrical shoulder settle from breathing + tiny impact lag.
        if shoulder_settle.abs() > 1e-6 || recoil_pitch.abs() > 1e-6 {
            if let Some(lc) = self.lcollar {
                // Lifting left shoulder (-X) toward +Z is +rotation around +Y.
                let d = Quat::from_rotation_y(shoulder_settle)
                    * Quat::from_rotation_x(recoil_pitch * 0.18);
                self.apply_model_delta(pose_local, lc, d);
            }
            if let Some(rc) = self.rcollar {
                // Lifting right shoulder (+X) toward +Z is -rotation around +Y.
                let d = Quat::from_rotation_y(-shoulder_settle)
                    * Quat::from_rotation_x(recoil_pitch * 0.18);
                self.apply_model_delta(pose_local, rc, d);
            }
        }

        // Apply spring-smoothed head look-at (only for rigs with neck/head bones; headless
        // `headhook` rigs read `current_head_look_at_rad()` alongside their stance counter-rotation
        // so the two never fight or double-rotate!).
        if any_look && self.has_head_bone {
            self.recompute_world_rots(pose_local);
            if let Some(neck) = self.neck {
                let dn = Quat::from_rotation_z(head_yaw * 0.35)
                    * Quat::from_rotation_x(head_pitch * 0.35);
                self.apply_model_delta(pose_local, neck, dn);
                self.recompute_world_rots(pose_local);
            }
            if let Some(head) = self.head {
                let frac = if self.neck.is_some() { 0.65 } else { 1.0 };
                let dh = Quat::from_rotation_z(head_yaw * frac)
                    * Quat::from_rotation_x(head_pitch * frac);
                self.apply_model_delta(pose_local, head, dh);
            }
        }
        let _ = self.headhook; // reserved for inspection / headless rigs via `current_head_look_at_rad()`
    }

    fn recompute_world_rots(&mut self, pose_local: &[(Vec3, Quat)]) {
        for &idx in &self.topo_order {
            let lq = pose_local[idx].1;
            let lq = if lq.length_squared() > 0.0 { lq.normalize() } else { Quat::IDENTITY };
            self.world_rot_scratch[idx] = match self.parents[idx] {
                Some(p) => (self.world_rot_scratch[p] * lq).normalize(),
                None => lq,
            };
        }
    }

    #[inline]
    fn apply_model_delta(&self, pose_local: &mut [(Vec3, Quat)], node_idx: usize, model_delta: Quat) {
        let q_m = self.world_rot_scratch[node_idx];
        let local_corr = q_m.inverse() * model_delta * q_m;
        let next = pose_local[node_idx].1 * local_corr;
        if next.is_finite() && next.length_squared() > 1e-12 {
            pose_local[node_idx].1 = next.normalize();
        }
    }
}

#[inline]
fn ramp_toward(cur: f32, target: f32, dt: f32, rate: f32) -> f32 {
    let step = (rate * dt).max(0.0);
    if cur < target {
        (cur + step).min(target)
    } else if cur > target {
        (cur - step).max(target)
    } else {
        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::tests::test_humanoid_model;

    #[test]
    fn banking_and_breathing_attenuate_to_exact_zero_during_active_strikes() {
        let model = test_humanoid_model();
        let rest = AnimPose::rest(&model);
        let mut layer = HumanFluidityLayer::from_model(&model);

        // Warm up during brisk turning run.
        let run_in = FluidityInput {
            dt: 1.0 / 60.0,
            yaw_rate_rad_s: 3.0,
            accel_fwd_m_s2: 4.0,
            speed_m_s: 4.5,
            in_active_combat_action: false,
            in_spin_or_flip: false,
            suppressed: false,
            look_at_yaw_pitch: Some((0.4, 0.1)),
            moving: true,
        };
        let mut pose = rest.clone();
        for _ in 0..30 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, run_in);
        }
        assert!(layer.bank_weight() > 0.99);
        assert!(layer.living_weight() > 0.99);
        assert!(layer.current_bank_roll_rad() < -0.04, "left turn must bank left (-Y)");
        assert!(layer.current_accel_pitch_rad() < -0.02, "forward accel must pitch forward (-X)");

        // Enter active combat strike: within ~0.10 s, banking & breathing MUST hit EXACT 0.0
        // and leave pelvis/torso/torsoUpr bit-identical to rest (zero hitbox drift!).
        let strike_in = FluidityInput {
            dt: 1.0 / 60.0,
            yaw_rate_rad_s: 3.0,
            accel_fwd_m_s2: 4.0,
            speed_m_s: 4.5,
            in_active_combat_action: true,
            in_spin_or_flip: false,
            suppressed: false,
            look_at_yaw_pitch: None,
            moving: false,
        };
        for _ in 0..10 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, strike_in);
        }
        assert_eq!(layer.bank_weight(), 0.0);
        assert_eq!(layer.living_weight(), 0.0);
        assert_eq!(layer.look_at_weight(), 0.0);
        pose.reset_to(&rest);
        layer.apply_pose(&model, &mut pose, strike_in);
        for name in ["pelvis_g", "torso_g", "torsoupr_g", "rhand", "rthigh_g", "hturn_g"] {
            let idx = model.find(name).unwrap();
            assert_eq!(pose.local[idx].1, rest.local[idx].1, "bone {name} must have zero drift during active strike");
        }
    }

    #[test]
    fn head_tracking_clamps_strictly_and_yields_on_spins() {
        let model = test_humanoid_model();
        let rest = AnimPose::rest(&model);
        let mut layer = HumanFluidityLayer::from_model(&model);
        let hturn = model.find("hturn_g").unwrap();

        // Request absurd yaw/pitch (+90° yaw, -60° pitch); must clamp strictly to ±28° / ±15°.
        let input = FluidityInput {
            dt: 1.0 / 60.0,
            look_at_yaw_pitch: Some((1.57, -1.05)),
            ..Default::default()
        };
        let mut pose = rest.clone();
        for _ in 0..90 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, input);
        }
        let (yaw, pitch) = layer.current_head_look_at_rad();
        assert!((yaw - MAX_HEAD_YAW_RAD).abs() < 1e-3, "yaw should clamp to +28 deg, got {yaw}");
        assert!((pitch + MAX_HEAD_PITCH_RAD).abs() < 1e-3, "pitch should clamp to -15 deg, got {pitch}");
        assert!(pose.local[hturn].1.is_normalized());

        // Full-body spin clip MUST yield look-at smoothly to exact 0.0.
        let spin_in = FluidityInput {
            dt: 1.0 / 60.0,
            in_spin_or_flip: true,
            look_at_yaw_pitch: Some((0.4, 0.2)),
            ..Default::default()
        };
        for _ in 0..10 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, spin_in);
        }
        assert_eq!(layer.look_at_weight(), 0.0);
        assert_eq!(layer.current_head_look_at_rad(), (0.0, 0.0));
    }

    #[test]
    fn living_breathing_and_pelvic_sway_stay_within_anatomical_bounds() {
        let model = test_humanoid_model();
        let rest = AnimPose::rest(&model);
        let pelvis = model.find("pelvis_g").unwrap();
        let torso_upr = model.find("torsoupr_g").unwrap();
        let mut layer = HumanFluidityLayer::from_model(&model);
        let mut max_pelvis_ang = 0.0f32;
        let mut max_chest_ang = 0.0f32;
        let mut pose = rest.clone();
        let input = FluidityInput { dt: 1.0 / 60.0, ..Default::default() };
        for _ in 0..480 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, input);
            max_pelvis_ang = max_pelvis_ang.max(pose.local[pelvis].1.angle_between(rest.local[pelvis].1));
            max_chest_ang = max_chest_ang.max(pose.local[torso_upr].1.angle_between(rest.local[torso_upr].1));
        }
        assert!(max_pelvis_ang > 0.005, "pelvic weight sway should be visibly alive");
        assert!(
            max_pelvis_ang <= MAX_PELVIC_SWAY_RAD + 1e-4,
            "pelvic sway exceeded ±1.2 deg: {max_pelvis_ang}"
        );
        assert!(max_chest_ang > 0.008, "breathing chest pitch should be visibly alive");
        assert!(max_chest_ang < 0.06, "breathing should stay subtle, got {max_chest_ang}");
    }

    #[test]
    fn impact_impulse_recoils_and_decays_cleanly_to_zero() {
        let model = test_humanoid_model();
        let rest = AnimPose::rest(&model);
        let torso_upr = model.find("torsoupr_g").unwrap();
        let mut layer = HumanFluidityLayer::from_model(&model);

        let strike_in = FluidityInput {
            dt: 1.0 / 60.0,
            in_active_combat_action: true,
            ..Default::default()
        };
        layer.trigger_impact_impulse(1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut pose = rest.clone();
        let mut peak_ang = 0.0f32;
        for _ in 0..6 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, strike_in);
            peak_ang = peak_ang.max(pose.local[torso_upr].1.angle_between(rest.local[torso_upr].1));
            assert!(pose.local[torso_upr].1.is_normalized());
        }
        assert!(peak_ang > 0.015, "impact recoil should visibly kick upper torso, peak={peak_ang}");

        // After ~0.8 s, damped recoil returns seamlessly to rest.
        for _ in 0..60 {
            pose.reset_to(&rest);
            layer.apply_pose(&model, &mut pose, strike_in);
        }
        let settled = pose.local[torso_upr].1.angle_between(rest.local[torso_upr].1);
        assert!(settled < 1e-3, "impact recoil should decay back to rest, got {settled}");
    }
}
