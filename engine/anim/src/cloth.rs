//! Real-time world-space Position-Based Verlet cloth physics solver for KOTOR II
//! Jedi/Sith robes and wide sleeves (`RobeClothSim`).
//!
//! Automatically discovers up to 6 native character cloth bone chains on any [`Model`]
//! (case-insensitively, so it works uniformly on `PMBIM`, `PFBIM`, `PMBIN`, Visas, Kreia,
//! Sith robes, and safely degrades to a zero-cost no-op on unrobed armor/droids):
//! 1. `fRobe1_g -> fRobe2_g` (`pelvis_g` child) — front apron tabard
//! 2. `mRobe1_g -> mRobe2_g -> mRobe3_g` (`torso_g` child) — center-back cloak tail
//! 3. `lRobe1_g -> lRobe2_g -> lRobe3_g` (`torso_g` child) — left skirt panel
//! 4. `rRobe1_g -> rRobe2_g -> rRobe3_g` (`torso_g` child) — right skirt panel
//! 5. `lSleeve1_g -> lSleeve2_g` (`Lforearm_g` child) — wide left Jedi sleeve (`-Y` axis)
//! 6. `rSleeve1_g -> rSleeve2_g` (`Rforearm_g` child) — wide right Jedi sleeve (`+Y` axis)
//!
//! Each bone's distal rest direction is derived directly from its child's rest offset
//! `(child_local_pos).normalize()`, automatically handling inverted bone axes such as
//! `rSleeve2_g` (`+Y`) with zero hard-coded axis assumptions.
//!
//! Strictly opt-in (used only under `--redeemed-pack`); zero effect on vanilla playback.

use glam::{Quat, Vec2, Vec3};
use tsl_formats::mdl::Model;

use crate::pose::AnimPose;

/// Heavy wool cloak gravity acceleration in KOTOR II world space (`+Z` is up).
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -11.4);
/// Maximum frame delta accepted by [`RobeClothSim::step_local`] (seconds).
const MAX_FRAME_DT: f32 = 0.05;
/// Maximum substep duration (seconds) — guarantees 2–3 substeps at 60 Hz and unconditional stability.
const MAX_SUBSTEP_DT: f32 = 1.0 / 120.0;
/// Maximum substeps per frame.
const MAX_SUBSTEPS: usize = 6;
/// PBD constraint relaxation passes per substep.
const PBD_ITERATIONS: usize = 5;
/// Actor displacement threshold (meters) triggering an immediate teleport snap-to-rest.
const TELEPORT_SNAP_DIST_M: f32 = 2.5;
/// Hard safety cap on particle velocity (m/s) preventing numerical blow-up under extreme snaps.
const MAX_PARTICLE_SPEED: f32 = 16.0;
/// Minimum world-Z clearance above `ground_z` for skirt hem particles so skinned hems never touch floor.
const SKIRT_FLOOR_CLEARANCE_M: f32 = 0.055;
/// Minimum world-Z clearance above `ground_z` for sleeve particles during deep crouches.
const SLEEVE_FLOOR_CLEARANCE_M: f32 = 0.05;

/// Semantic role of each auto-discovered robe, sleeve, cape, lekku, or tendril bone chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClothChainKind {
    FrontApron,
    BackCenter,
    LeftSkirt,
    RightSkirt,
    LeftSleeve,
    RightSleeve,
    /// Shoulder cape / cloak (`cape1..5_g` or `cloak1..5_g` on `torsoUpr_g` / `torso_g`).
    Cape,
    /// Left Twi'lek head-tail (`lekkuL1..4_g` on `head_g` / `necklwr_g`).
    LeftLekku,
    /// Right Twi'lek head-tail (`lekkuR1..4_g` on `head_g` / `necklwr_g`).
    RightLekku,
    /// Quarren facial tendril (`tentacle1..4_g` on `head_g`).
    Tendril,
}

impl ClothChainKind {
    #[inline]
    pub fn is_skirt(self) -> bool {
        matches!(self, Self::FrontApron | Self::BackCenter | Self::LeftSkirt | Self::RightSkirt)
    }

    #[inline]
    pub fn is_rear_skirt_panel(self) -> bool {
        matches!(self, Self::BackCenter | Self::LeftSkirt | Self::RightSkirt)
    }

    #[inline]
    pub fn is_sleeve(self) -> bool {
        matches!(self, Self::LeftSleeve | Self::RightSleeve)
    }

    #[inline]
    pub fn is_cape(self) -> bool {
        matches!(self, Self::Cape)
    }

    #[inline]
    pub fn is_head_appendage(self) -> bool {
        matches!(self, Self::LeftLekku | Self::RightLekku | Self::Tendril)
    }

    /// Outward fallback normal in model space (`+Y` forward, `+X` right) for resolving deep capsule hits.
    #[inline]
    fn model_outward_dir(self) -> Vec3 {
        match self {
            Self::FrontApron | Self::Tendril => Vec3::Y,
            Self::BackCenter | Self::Cape => -Vec3::Y,
            Self::LeftSkirt | Self::LeftSleeve => -Vec3::X,
            Self::RightSkirt | Self::RightSleeve => Vec3::X,
            Self::LeftLekku => Vec3::new(-0.45, -0.89, 0.0),
            Self::RightLekku => Vec3::new(0.45, -0.89, 0.0),
        }
    }

    /// Panel half-width (meters) for 3-probe leg capsule collision on wide frontal/side/rear cloth panels.
    /// Kept slim enough that standing rest panels hang plumb between the thighs instead of flaring
    /// outward into a protruding front/back hip shelf ("BBL"), while still parting cleanly during kicks.
    #[inline]
    fn panel_half_width(self) -> f32 {
        match self {
            Self::FrontApron => 0.028,
            Self::BackCenter => 0.034,
            Self::LeftSkirt | Self::RightSkirt => 0.032,
            Self::Cape => 0.044,
            _ => 0.0,
        }
    }

    /// Leaf-segment length multiplier relative to the previous bone-to-bone segment length,
    /// tuned against `PMBIM` skinned hem extents so the virtual leaf particle sits on the real hem.
    #[inline]
    fn leaf_length_ratio(self) -> f32 {
        match self {
            Self::FrontApron => 1.25,
            // Vanilla 3-link `pmbim.mdl` `mRobe3_g` sits at Z=+0.470m with lowest mesh hem at Z=+0.115m;
            // 0.86x (~0.312m) keeps resting p[3] cleanly above `SKIRT_FLOOR_CLEARANCE_M` even during
            // crouched combat stances instead of pooling and kicking the lower back hem outward.
            Self::BackCenter | Self::LeftSkirt | Self::RightSkirt => 0.86,
            Self::Cape => 1.00,
            Self::LeftSleeve | Self::RightSleeve => 0.85,
            Self::LeftLekku | Self::RightLekku => 0.75,
            Self::Tendril => 0.70,
        }
    }

    /// Distinct ambient-breeze phase offset (radians) so panels ripple organically out of phase.
    #[inline]
    fn wind_phase(self) -> f32 {
        match self {
            Self::FrontApron => 0.35,
            Self::BackCenter => 1.70,
            Self::LeftSkirt => 3.05,
            Self::RightSkirt => 4.50,
            Self::LeftSleeve => 2.25,
            Self::RightSleeve => 5.35,
            Self::Cape => 0.95,
            Self::LeftLekku => 3.70,
            Self::RightLekku => 5.90,
            Self::Tendril => 1.20,
        }
    }
}

/// Active decaying wind or radial-blast impulse affecting the cloth chains.
#[derive(Clone, Copy, Debug)]
struct WindImpulse {
    /// Directional world-space acceleration (m/s^2).
    world_accel: Vec3,
    /// Radial outward acceleration away from actor torso centerline in XY (m/s^2).
    radial_accel: f32,
    /// Upward blast acceleration along +Z (m/s^2).
    upward_accel: f32,
    /// Remaining duration (seconds).
    remaining_s: f32,
    /// Initial duration (seconds) for smooth quadratic falloff.
    total_s: f32,
}

/// One bone link along a cloth chain (maps to particle segment `p[i] -> p[i + 1]`).
#[derive(Clone, Debug)]
struct ClothLink {
    node_idx: usize,
    rest_local_pos: Vec3,
    rest_local_rot: Quat,
    /// Distal direction of this bone in its own local space (derived from child `rest_local_pos`).
    rest_dir_local: Vec3,
    /// Distal direction of this bone expressed in its parent's local frame (`rest_local_rot * rest_dir_local`).
    rest_dir_in_parent: Vec3,
    /// Exact rest segment length in meters.
    seg_len: f32,
    /// Cosine of maximum allowed swing cone angle away from rest direction.
    cos_max_cone: f32,
    /// Sine of maximum allowed swing cone angle.
    sin_max_cone: f32,
    /// Graded rest-pose elastic spring stiffness (s^-2).
    spring_k: f32,
    /// Linear air drag coefficient (s^-1).
    drag_lin: f32,
    /// Quadratic aerodynamic drag coefficient (m^-1).
    drag_quad: f32,
    /// Relative aerodynamic sail factor (higher toward the lower hem for C-curve billowing).
    sail_factor: f32,
}

/// One simulated cloth chain of `N` bones and `N + 1` world-space particles (`0` pinned, `1..=N` free).
#[derive(Clone, Debug)]
struct ClothChain {
    kind: ClothChainKind,
    /// Parent skeleton node of `links[0]` (e.g. `torso_g`, `pelvis_g`, `Lforearm_g`, `Rforearm_g`).
    parent_node: Option<usize>,
    links: Vec<ClothLink>,
    /// Current solved world-space particle positions (`len == links.len() + 1`).
    pos: Vec<Vec3>,
    /// Current world-space particle velocities (`len == links.len() + 1`).
    vel: Vec<Vec3>,
    /// Pre-substep positions used for PBD velocity derivation (`len == links.len() + 1`).
    prev_pos: Vec<Vec3>,
    /// Per-frame target rest positions in world space (`len == links.len() + 1`).
    rest_world: Vec<Vec3>,
}

/// Cross-panel cohesion constraint keeping adjacent skirt panels (`lRobe <-> mRobe <-> rRobe`)
/// flowing together as one continuous cloak without ripping wide mesh gaps or crossing over.
#[derive(Clone, Copy, Debug)]
struct PanelCohesionLink {
    chain_a: usize,
    chain_b: usize,
    particle_idx: usize,
    min_dist: f32,
    max_dist: f32,
}

/// Auto-discovered collision skeleton node indices for live thigh/shin/boot/torso capsules.
#[derive(Clone, Copy, Debug, Default)]
struct ColliderNodes {
    pelvis: Option<usize>,
    torso: Option<usize>,
    torso_upr: Option<usize>,
    lthigh: Option<usize>,
    lshin: Option<usize>,
    lfoot: Option<usize>,
    lfoot_t: Option<usize>,
    rthigh: Option<usize>,
    rshin: Option<usize>,
    rfoot: Option<usize>,
    rfoot_t: Option<usize>,
}

/// Live world-space capsule primitive `[a, b]` with radius `r`.
#[derive(Clone, Copy, Debug)]
struct WorldCapsule {
    a: Vec3,
    b: Vec3,
    radius: f32,
    /// Whether this capsule collides with wide sleeves as well as skirts.
    collides_sleeves: bool,
    /// Whether this capsule is a leg capsule (enables 3-probe panel-width protection for `fRobe`/`mRobe`).
    is_leg: bool,
}

/// Real-time 60 fps world-space Position-Based Verlet cloth physics simulator for KOTOR II
/// Jedi/Sith robes and wide sleeves.
#[derive(Clone, Debug)]
pub struct RobeClothSim {
    chains: Vec<ClothChain>,
    cohesion: Vec<PanelCohesionLink>,
    colliders: ColliderNodes,
    walk_order: Vec<usize>,
    /// Preallocated scratch FK buffers (zero heap allocations per frame).
    scratch_pos: Vec<Vec3>,
    scratch_rot: Vec<Quat>,
    scratch_scale: Vec<f32>,
    /// Preallocated live capsule buffer (zero heap allocations per frame).
    scratch_capsules: Vec<WorldCapsule>,
    /// Active transient wind & Force-blast impulses.
    impulses: Vec<WindImpulse>,
    /// Whether particles have been snapped to their initial world-space rest state.
    initialized: bool,
    /// Ambient breeze clock (seconds; pauses cleanly during hitstop freeze).
    wind_clock_s: f32,
    /// Previous frame actor world position (velocity + teleport detection).
    last_actor_pos: Vec3,
    /// Smoothed horizontal actor velocity (m/s) for aerodynamic wake lift.
    actor_horiz_vel: Vec2,
    /// Previous frame world-space torso yaw (radians; captures BOTH turning and animated 360° spins!).
    last_torso_yaw: f32,
    /// Smoothed torso angular velocity about +Z (rad/s) for centrifugal skirt flare.
    smoothed_omega_z: f32,
    /// Previous frame world-space torso up axis (tracks pitch/roll angular speed during aerial flips!).
    last_torso_up: Vec3,
    /// Smoothed pitch/roll flip angular speed (rad/s): engages centrifugal wrap along tucked legs
    /// during active 360° backflips & somersaults (zero when static/upright!).
    smoothed_flip_omega: f32,
}

impl Default for RobeClothSim {
    fn default() -> Self {
        Self::empty()
    }
}

impl RobeClothSim {
    /// Creates an empty no-op simulator (used when no character model is loaded).
    pub fn empty() -> Self {
        Self {
            chains: Vec::new(),
            cohesion: Vec::new(),
            colliders: ColliderNodes::default(),
            walk_order: Vec::new(),
            scratch_pos: Vec::new(),
            scratch_rot: Vec::new(),
            scratch_scale: Vec::new(),
            scratch_capsules: Vec::new(),
            impulses: Vec::new(),
            initialized: false,
            wind_clock_s: 0.0,
            last_actor_pos: Vec3::ZERO,
            actor_horiz_vel: Vec2::ZERO,
            last_torso_yaw: 0.0,
            smoothed_omega_z: 0.0,
            last_torso_up: Vec3::Z,
            smoothed_flip_omega: 0.0,
        }
    }

    /// Auto-discovers whichever robe, sleeve, cape, lekku, or tendril cloth chains exist on `model`.
    ///
    /// Dynamically discovers up to 5 links on robes/capes (`fRobe1..5_g`, `mRobe1..5_g`,
    /// `lRobe1..5_g`, `rRobe1..5_g`, `cape1..5_g` / `cloak1..5_g`), up to 3 links on sleeves
    /// (`lSleeve1..3_g`, `rSleeve1..3_g`), and up to 4 links on Star Wars alien appendages
    /// (`lekkuL1..4_g`, `lekkuR1..4_g`, `tentacle1..4_g`).
    ///
    /// Returns a simulator with [`Self::is_empty`] == `true` (zero-cost no-op) on unrobed armor,
    /// droids, creatures, or props without supported cloth/appendage chains.
    pub fn from_model(model: &Model) -> Self {
        let rest = AnimPose::rest(model);
        let rest_world = rest.world(model);

        const CHAIN_SPECS: &[(ClothChainKind, &[&str])] = &[
            (ClothChainKind::FrontApron, &["fRobe1_g", "fRobe2_g", "fRobe3_g", "fRobe4_g", "fRobe5_g"]),
            (ClothChainKind::BackCenter, &["mRobe1_g", "mRobe2_g", "mRobe3_g", "mRobe4_g", "mRobe5_g"]),
            (ClothChainKind::LeftSkirt, &["lRobe1_g", "lRobe2_g", "lRobe3_g", "lRobe4_g", "lRobe5_g"]),
            (ClothChainKind::RightSkirt, &["rRobe1_g", "rRobe2_g", "rRobe3_g", "rRobe4_g", "rRobe5_g"]),
            (ClothChainKind::LeftSleeve, &["lSleeve1_g", "lSleeve2_g", "lSleeve3_g"]),
            (ClothChainKind::RightSleeve, &["rSleeve1_g", "rSleeve2_g", "rSleeve3_g"]),
            (ClothChainKind::Cape, &["cape1_g", "cape2_g", "cape3_g", "cape4_g", "cape5_g"]),
            (ClothChainKind::Cape, &["cloak1_g", "cloak2_g", "cloak3_g", "cloak4_g", "cloak5_g"]),
            (ClothChainKind::LeftLekku, &["lekkuL1_g", "lekkuL2_g", "lekkuL3_g", "lekkuL4_g"]),
            (ClothChainKind::RightLekku, &["lekkuR1_g", "lekkuR2_g", "lekkuR3_g", "lekkuR4_g"]),
            (ClothChainKind::Tendril, &["tentacle1_g", "tentacle2_g", "tentacle3_g", "tentacle4_g"]),
        ];

        let mut chains = Vec::new();
        for &(kind, names) in CHAIN_SPECS {
            if chains.iter().any(|c: &ClothChain| c.kind == kind) {
                continue;
            }
            if let Some(chain) = discover_chain(model, &rest, kind, names) {
                chains.push(chain);
            }
        }

        if chains.is_empty() {
            return Self::empty();
        }

        // Build cross-panel cohesion links between (lRobe <-> mRobe), (mRobe <-> rRobe), and
        // outer width strut (lRobe <-> rRobe) using exact rest-pose distances so the 3 skirt panels
        // billow as one wide, continuous cloak hem (never pinching into a narrow beaver-tail spike
        // or sickle ribbon during sharp sprint turns while still flaring richly on Force Wave!).
        let mut cohesion = Vec::new();
        let idx_l = chains.iter().position(|c| c.kind == ClothChainKind::LeftSkirt);
        let idx_m = chains.iter().position(|c| c.kind == ClothChainKind::BackCenter);
        let idx_r = chains.iter().position(|c| c.kind == ClothChainKind::RightSkirt);

        let pairs = [
            // Adjacent rear-cloak links: strict anti-pinch floor (0.88x) + full Force Wave umbrella flare (up to 3.25x at hem)
            (idx_l, idx_m, 0.88f32, 1.65f32, 1.60f32),
            (idx_m, idx_r, 0.88f32, 1.65f32, 1.60f32),
            // Left-to-right outer width strut: prevents beaver-tail / sickle collapse (<0.85x) while never limiting Force Wave flare!
            (idx_l, idx_r, 0.85f32, 2.20f32, 2.00f32),
        ];
        for (opt_a, opt_b, min_mult, max_base, max_slope) in pairs {
            if let (Some(ia), Some(ib)) = (opt_a, opt_b) {
                let n = chains[ia].links.len().min(chains[ib].links.len());
                for p_idx in 1..=n {
                    let pa = rest_particle_pos(&chains[ia], p_idx, &rest_world);
                    let pb = rest_particle_pos(&chains[ib], p_idx, &rest_world);
                    let rest_dist = pa.distance(pb).max(0.08);
                    let depth = (p_idx as f32) / (n.max(1) as f32);
                    let max_mult = max_base + max_slope * depth;
                    cohesion.push(PanelCohesionLink {
                        chain_a: ia,
                        chain_b: ib,
                        particle_idx: p_idx,
                        min_dist: rest_dist * min_mult,
                        max_dist: rest_dist * max_mult,
                    });
                }
            }
        }

        let colliders = ColliderNodes {
            pelvis: model.find("pelvis_g"),
            torso: model.find("torso_g"),
            torso_upr: model.find("torsoUpr_g"),
            lthigh: model.find("lthigh_g"),
            lshin: model.find("lshin_g"),
            lfoot: model.find("lfoot_g"),
            lfoot_t: model.find("lfootT_g"),
            rthigh: model.find("rthigh_g"),
            rshin: model.find("rshin_g"),
            rfoot: model.find("rfoot_g"),
            rfoot_t: model.find("rfootT_g"),
        };

        let walk_order = crate::pose::topological_node_order(model);
        let node_count = model.nodes.len();

        Self {
            chains,
            cohesion,
            colliders,
            walk_order,
            scratch_pos: vec![Vec3::ZERO; node_count],
            scratch_rot: vec![Quat::IDENTITY; node_count],
            scratch_scale: vec![1.0; node_count],
            scratch_capsules: Vec::with_capacity(6),
            impulses: Vec::with_capacity(8),
            initialized: false,
            wind_clock_s: 0.0,
            last_actor_pos: Vec3::ZERO,
            actor_horiz_vel: Vec2::ZERO,
            last_torso_yaw: 0.0,
            smoothed_omega_z: 0.0,
            last_torso_up: Vec3::Z,
            smoothed_flip_omega: 0.0,
        }
    }

    /// Returns `true` when the model has no robe or sleeve cloth chains (zero-cost no-op).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }

    /// Number of discovered cloth chains (0..=6).
    #[inline]
    pub fn chain_count(&self) -> usize {
        self.chains.len()
    }

    /// Total number of simulated cloth bones across all discovered chains (e.g. `15` on `PMBIM`).
    pub fn bone_count(&self) -> usize {
        self.chains.iter().map(|c| c.links.len()).sum()
    }

    /// Returns `true` if a chain of `kind` was discovered on the model.
    pub fn has_chain(&self, kind: ClothChainKind) -> bool {
        self.chains.iter().any(|c| c.kind == kind)
    }

    /// Returns the number of discovered bone links on chain `kind` (`0` if absent).
    pub fn chain_link_count(&self, kind: ClothChainKind) -> usize {
        self.chains.iter().find(|c| c.kind == kind).map_or(0, |c| c.links.len())
    }

    /// Returns the derived local distal axis of link `link_idx` on chain `kind` (for diagnostics/tests).
    pub fn chain_link_rest_dir_local(&self, kind: ClothChainKind, link_idx: usize) -> Option<Vec3> {
        self.chains
            .iter()
            .find(|c| c.kind == kind)
            .and_then(|c| c.links.get(link_idx))
            .map(|l| l.rest_dir_local)
    }

    /// Returns the current solved world-space particle positions for chain `kind` (for diagnostics/tests).
    pub fn chain_particles(&self, kind: ClothChainKind) -> Option<&[Vec3]> {
        self.chains.iter().find(|c| c.kind == kind).map(|c| c.pos.as_slice())
    }

    /// Resets simulation state so the next [`Self::step`] / [`Self::step_local`] snaps cleanly to rest.
    pub fn reset(&mut self) {
        self.initialized = false;
        self.wind_clock_s = 0.0;
        self.impulses.clear();
        self.actor_horiz_vel = Vec2::ZERO;
        self.smoothed_omega_z = 0.0;
        self.last_torso_up = Vec3::Z;
        self.smoothed_flip_omega = 0.0;
    }

    /// Queues a directional world-space wind impulse (e.g., 360° Evade slipstream, Force Push, Vault takeoff).
    pub fn add_impulse(&mut self, world_accel: Vec3, duration_s: f32) {
        if self.is_empty() || !duration_s.is_finite() || duration_s <= 1e-4 {
            return;
        }
        if !world_accel.is_finite() || world_accel.length_squared() < 1e-6 {
            return;
        }
        if self.impulses.len() >= 12 {
            self.impulses.remove(0);
        }
        self.impulses.push(WindImpulse {
            world_accel,
            radial_accel: 0.0,
            upward_accel: 0.0,
            remaining_s: duration_s,
            total_s: duration_s,
        });
    }

    /// Queues a 360° radial outward + upward blast impulse centered on the character's torso
    /// (e.g., Force Wave 360, Force Storm 360, Force-Jump Vault landing shockwave).
    pub fn add_radial_blast(&mut self, outward_accel: f32, upward_accel: f32, duration_s: f32) {
        if self.is_empty() || !duration_s.is_finite() || duration_s <= 1e-4 {
            return;
        }
        if !outward_accel.is_finite() || !upward_accel.is_finite() {
            return;
        }
        if self.impulses.len() >= 12 {
            self.impulses.remove(0);
        }
        self.impulses.push(WindImpulse {
            world_accel: Vec3::ZERO,
            radial_accel: outward_accel,
            upward_accel,
            remaining_s: duration_s,
            total_s: duration_s,
        });
    }

    /// Steps the world-space cloth solver and writes solved twist-free cloth bone orientations into `pose`.
    ///
    /// - `world_pos`: actor world position (matching `Scene::set_transform`).
    /// - `model_yaw_rad`: actor model Z-rotation (`facing - FRAC_PI_2`, matching `Scene::set_transform`).
    /// - `ground_z`: walkmesh floor Z beneath the actor.
    /// - `dt`: frame delta in seconds (already bullet-time scaled when slow-mo is active).
    /// - `freeze`: when `true` (e.g. hitstop `out.freeze_dangly`), freezes particles in place while
    ///   re-applying the frozen bone orientations cleanly onto `pose`.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        model: &Model,
        pose: &mut AnimPose,
        world_pos: Vec3,
        model_yaw_rad: f32,
        ground_z: f32,
        dt: f32,
        freeze: bool,
    ) {
        self.step_local(model, &mut pose.local, &pose.scale, world_pos, model_yaw_rad, ground_z, dt, freeze);
    }

    /// Zero-copy slice variant of [`Self::step`] operating directly on `(local, scale)` slices
    /// (works cleanly with both `tsl_anim::AnimPose` and `tsl_render::anim::Pose`).
    #[allow(clippy::too_many_arguments)]
    pub fn step_local(
        &mut self,
        model: &Model,
        local: &mut [(Vec3, Quat)],
        scale: &[f32],
        world_pos: Vec3,
        model_yaw_rad: f32,
        ground_z: f32,
        dt: f32,
        freeze: bool,
    ) {
        if self.chains.is_empty() || local.len() < model.nodes.len() {
            return;
        }
        if self.scratch_pos.len() != model.nodes.len() {
            // Skeleton mismatch guard (e.g. caller passed a different model).
            return;
        }

        // 1. Evaluate current live skeleton FK in world space (zero heap allocations).
        let actor_rot = Quat::from_rotation_z(model_yaw_rad);
        self.eval_world_fk(model, local, scale, world_pos, actor_rot);

        // Compute live torso center, torso world-up vector (detects upside-down flips during Vault!),
        // and torso world yaw (detects BOTH analog-stick turns AND animated 360° sword spins!).
        let (torso_center, torso_up, torso_yaw) = self.measure_torso_frame(world_pos, actor_rot);
        let upright_factor = ((torso_up.z + 0.25) / 1.25).clamp(0.28, 1.0);
        // Align skirt panel probes & push biases with live torso yaw when upright (handles twisted
        // Makashi/Soresu stances and 360° spins cleanly), falling back to actor yaw when inverted.
        let panel_rot = if torso_up.z > 0.55 {
            Quat::from_rotation_z(torso_yaw - std::f32::consts::FRAC_PI_2)
        } else {
            actor_rot
        };
        let panel_fwd = (panel_rot * Vec3::Y).normalize_or_zero();
        let panel_right = (panel_rot * Vec3::X).normalize_or_zero();

        // Update live rest targets for every chain, gravity-aligning upright skirts so forward
        // combat torso lean never lifts the back robe rigid off the body/legs.
        self.update_rest_targets(local, torso_up);

        // Build live world-space thigh, shin, and pelvis/torso collision capsules once for this frame.
        self.build_capsules(torso_up, panel_fwd, ground_z, upright_factor);

        // 2. Handle initial frame or teleport snap-to-rest (> 2.5 m jump).
        let teleported = self.initialized && world_pos.distance(self.last_actor_pos) > TELEPORT_SNAP_DIST_M;
        if !self.initialized || teleported {
            self.snap_particles_to_rest(ground_z, panel_rot, panel_fwd, panel_right, upright_factor);
            self.initialized = true;
            self.last_actor_pos = world_pos;
            self.last_torso_yaw = torso_yaw;
            self.actor_horiz_vel = Vec2::ZERO;
            self.smoothed_omega_z = 0.0;
            self.last_torso_up = torso_up;
            self.smoothed_flip_omega = 0.0;
            self.impulses.clear();
            self.write_pose_rotations(local);
            return;
        }

        // 3. Hitstop freeze or zero-dt frame: do NOT advance particles, just re-apply frozen angles.
        if freeze || !dt.is_finite() || dt <= 1e-6 {
            self.write_pose_rotations(local);
            return;
        }

        let clamped_dt = dt.min(MAX_FRAME_DT);

        // Track smoothed horizontal velocity and combined torso/actor angular velocity.
        let inst_horiz_vel = (world_pos - self.last_actor_pos).truncate() / clamped_dt;
        let vel_alpha = 1.0 - (-18.0 * clamped_dt).exp();
        self.actor_horiz_vel = self.actor_horiz_vel.lerp(inst_horiz_vel.clamp_length_max(14.0), vel_alpha);

        let d_yaw = wrap_angle_pi(torso_yaw - self.last_torso_yaw);
        // Guard discontinuous single-frame yaw snaps (> ~34 deg in one frame, e.g. target-lock
        // re-align or abrupt stance turn): smoothly co-rotate half of the skirt offset around
        // the torso and zero the instantaneous angular spike so sharp 90–180° turns drape into
        // soft flowing wool folds instead of whipping sideways like a rigid board! Continuous
        // 360° spins (<= 0.60 rad/frame, e.g. 8–12 rad/s) retain full centrifugal flare.
        let inst_omega = if d_yaw.abs() > 0.60 {
            let co_rot = Quat::from_rotation_z(d_yaw * 0.55);
            for chain in &mut self.chains {
                if chain.kind.is_skirt() || chain.kind.is_cape() {
                    for k in 1..chain.pos.len() {
                        let rel = chain.pos[k] - torso_center;
                        chain.pos[k] = torso_center + co_rot * rel;
                        chain.prev_pos[k] = chain.pos[k];
                        chain.vel[k] *= 0.45;
                    }
                }
            }
            0.0
        } else {
            (d_yaw / clamped_dt).clamp(-10.5, 10.5)
        };
        let omega_alpha = if inst_omega.abs() > self.smoothed_omega_z.abs() {
            1.0 - (-11.0 * clamped_dt).exp()
        } else {
            1.0 - (-14.0 * clamped_dt).exp()
        };
        self.smoothed_omega_z += (inst_omega - self.smoothed_omega_z) * omega_alpha;

        // Track continuous pitch/roll flip angular speed (`rad/s`): fast attack during continuous
        // 360° flips (`~10–14 rad/s`, `d_tilt ≈ 0.17..0.24 rad` per 60 Hz frame), ignoring instant
        // discontinuous teleport flips (`d_tilt > 1.25 rad` in one frame) and decaying cleanly to `0`
        // once rotation stops!
        let d_tilt = torso_up.dot(self.last_torso_up).clamp(-1.0, 1.0).acos();
        let inst_flip = if d_tilt > 1.25 {
            0.0
        } else {
            (d_tilt / clamped_dt).min(18.0)
        };
        let flip_alpha = if inst_flip > self.smoothed_flip_omega {
            1.0 - (-24.0 * clamped_dt).exp()
        } else {
            1.0 - (-12.0 * clamped_dt).exp()
        };
        self.smoothed_flip_omega += (inst_flip - self.smoothed_flip_omega) * flip_alpha;

        self.last_actor_pos = world_pos;
        self.last_torso_yaw = torso_yaw;
        self.last_torso_up = torso_up;

        let horiz_speed = self.actor_horiz_vel.length();

        // 4. Fixed-budget PBD substeps for rock-solid stability and silky 60+ fps response.
        let substeps = ((clamped_dt / MAX_SUBSTEP_DT).ceil() as usize).clamp(1, MAX_SUBSTEPS);
        let sub_dt = clamped_dt / (substeps as f32);

        for _ in 0..substeps {
            self.wind_clock_s += sub_dt;
            let (imp_world, imp_radial, imp_up) = self.sample_and_decay_impulses(sub_dt);
            // Only true Force Wave / Force Storm / violent Evade shockwaves bypass normal hip tethering
            // and anti-inversion; gentle self-buff rustles (Speed/Valor/Heal) obey full heavy-wool drape!
            let has_force_impulse = imp_radial.abs() > 14.0 || imp_world.length_squared() > 120.0;

            // Step A: Predict particle positions under gravity, aerodynamic drag, ambient breeze,
            // centrifugal spin flare, wake billow lift, rest spring, and active Force/Evade impulses.
            self.predict_particles(
                sub_dt,
                panel_rot,
                torso_center,
                torso_up,
                upright_factor,
                horiz_speed,
                imp_world,
                imp_radial,
                imp_up,
            );

            // Step B: PBD constraint relaxation (segment lengths, skirt cohesion, live leg/torso
            // capsule collisions, per-segment cone limits, anti-inversion clamp, and floor clamp).
            let back_speed_cone = (-self.actor_horiz_vel.dot(panel_fwd.truncate().normalize_or_zero())).max(0.0);
            for iter in 0..PBD_ITERATIONS {
                let top_down_exact = iter + 1 == PBD_ITERATIONS;
                self.solve_segment_lengths(top_down_exact, Some(ground_z), panel_rot);
                self.solve_panel_cohesion();
                self.solve_capsule_collisions(panel_rot, panel_fwd, panel_right, ground_z, upright_factor);
                self.solve_cone_limits(upright_factor, back_speed_cone, top_down_exact);
                self.solve_anti_inversion(torso_up, upright_factor, has_force_impulse, panel_rot);
                self.solve_floor_clamp(ground_z);
            }

            // Final exact top-down bone-length, panel-width, anti-inversion & leg-capsule polish:
            // Run cohesion FIRST, then 3x capsule+anti-inversion+floor passes, ending with a final
            // capsule safety nudge + length preserve so deep-crouch sweeps (`rk_low_sweep`, `rk_ls_l4`)
            // never get pulled back inside thigh/shin capsules!
            self.solve_panel_cohesion();
            for _ in 0..3 {
                self.solve_capsule_collisions(panel_rot, panel_fwd, panel_right, ground_z, upright_factor);
                self.solve_anti_inversion(torso_up, upright_factor, has_force_impulse, panel_rot);
                self.solve_floor_clamp(ground_z);
                self.solve_segment_lengths(true, Some(ground_z), panel_rot);
            }
            self.solve_capsule_collisions(panel_rot, panel_fwd, panel_right, ground_z, upright_factor);
            self.solve_floor_clamp(ground_z);
            self.solve_segment_lengths(true, Some(ground_z), panel_rot);

            // Step C: Derive post-constraint velocities (PBD velocity update, bullet-time safe).
            let inv_dt = 1.0 / sub_dt;
            for chain in &mut self.chains {
                chain.vel[0] = Vec3::ZERO;
                for k in 1..chain.pos.len() {
                    let mut v = (chain.pos[k] - chain.prev_pos[k]) * inv_dt;
                    let spd_sq = v.length_squared();
                    if spd_sq > MAX_PARTICLE_SPEED * MAX_PARTICLE_SPEED {
                        v *= MAX_PARTICLE_SPEED / spd_sq.sqrt();
                    }
                    chain.vel[k] = v;
                }
            }
        }

        // 5. Reconstruct twist-free local bone orientations and write directly into pose.
        self.write_pose_rotations(local);
    }

    fn eval_world_fk(
        &mut self,
        model: &Model,
        local: &[(Vec3, Quat)],
        scale: &[f32],
        world_pos: Vec3,
        actor_rot: Quat,
    ) {
        for &idx in &self.walk_order {
            let (lp, lq) = local[idx];
            let ls = scale.get(idx).copied().unwrap_or(1.0);
            if let Some(parent) = model.nodes[idx].parent {
                let pp = self.scratch_pos[parent];
                let pq = self.scratch_rot[parent];
                let ps = self.scratch_scale[parent];
                self.scratch_pos[idx] = pp + pq * (lp * ps);
                self.scratch_rot[idx] = (pq * lq).normalize();
                self.scratch_scale[idx] = ps * ls;
            } else {
                self.scratch_pos[idx] = world_pos + actor_rot * lp;
                self.scratch_rot[idx] = (actor_rot * lq).normalize();
                self.scratch_scale[idx] = ls;
            }
        }
    }

    fn measure_torso_frame(&self, world_pos: Vec3, actor_rot: Quat) -> (Vec3, Vec3, f32) {
        let center_node = self.colliders.torso.or(self.colliders.pelvis);
        let center = center_node
            .map(|i| self.scratch_pos[i])
            .unwrap_or(world_pos + Vec3::new(0.0, 0.0, 1.12));

        let torso_rot = self
            .colliders
            .torso
            .or(self.colliders.pelvis)
            .map(|i| self.scratch_rot[i])
            .unwrap_or(actor_rot);

        // On KOTOR II rigs, `torso_g`'s local +Z is upright in world space; verify via Pelvis->TorsoUpr when available.
        let torso_up = match (self.colliders.pelvis, self.colliders.torso_upr) {
            (Some(p), Some(u)) => (self.scratch_pos[u] - self.scratch_pos[p]).normalize_or_zero(),
            _ => (torso_rot * Vec3::Z).normalize_or_zero(),
        };
        let torso_up = if torso_up.length_squared() > 1e-4 { torso_up } else { Vec3::Z };

        // Forward vector in world XY: use `torso_g` +Y projected onto XY, falling back to `actor_rot * +Y`.
        let fwd_xy = (torso_rot * Vec3::Y).truncate();
        let yaw = if fwd_xy.length_squared() > 1e-4 {
            fwd_xy.y.atan2(fwd_xy.x)
        } else {
            let af = (actor_rot * Vec3::Y).truncate();
            af.y.atan2(af.x)
        };
        (center, torso_up, yaw)
    }

    fn update_rest_targets(&mut self, local: &[(Vec3, Quat)], torso_up: Vec3) {
        let grav_w = ((torso_up.z - 0.45) / 0.45).clamp(0.0, 1.0);
        for chain in &mut self.chains {
            let root_link = &chain.links[0];
            let (parent_pos, parent_rot, parent_scale) = match chain.parent_node {
                Some(p) => (self.scratch_pos[p], self.scratch_rot[p], self.scratch_scale[p]),
                None => (Vec3::ZERO, Quat::IDENTITY, 1.0),
            };
            // Pin root particle strictly to live attachment bone position on pelvis/torso/forearm.
            let root_lpos = local[root_link.node_idx].0;
            let p0 = parent_pos + parent_rot * (root_lpos * parent_scale);
            chain.rest_world[0] = p0;

            let mut cur_pos = p0;
            let mut cur_rot = parent_rot;
            let is_rear_or_side = chain.kind.is_rear_skirt_panel();
            let is_front = chain.kind == ClothChainKind::FrontApron;
            for (i, link) in chain.links.iter().enumerate() {
                cur_rot = (cur_rot * link.rest_local_rot).normalize();
                let mut dir = (cur_rot * link.rest_dir_local).normalize_or_zero();
                // Blend upright skirt rest targets smoothly toward world gravity `-Z` so forward
                // torso combat pitch (`-8°..-18°`) + vanilla `mRobe1_g` bind pitch (`11.6°`) never
                // lift the back robe off the body/calves like a rigid angled board.
                if grav_w > 1e-4 && (is_rear_or_side || is_front) {
                    let down_blend = if is_rear_or_side {
                        match i {
                            0 => 0.65 * grav_w,
                            1 => 0.80 * grav_w,
                            _ => 0.90 * grav_w,
                        }
                    } else {
                        match i {
                            0 => 0.40 * grav_w,
                            _ => 0.65 * grav_w,
                        }
                    };
                    let blended = dir.lerp(-Vec3::Z, down_blend).normalize_or_zero();
                    if blended.length_squared() > 1e-4 {
                        dir = blended;
                    }
                }
                cur_pos += dir * (link.seg_len * parent_scale);
                chain.rest_world[i + 1] = cur_pos;
            }
        }
    }

    /// Detects genuine airborne leg lifts / kicks for dynamic leg-capsule expansion.
    /// Requires BOTH an elevated foot above ground AND forward/lateral/elevated thigh geometry,
    /// ruling out ALL grounded bent-knee combat stances (`g2r1..g2r7`), low running knee-drives,
    /// and rear-tucked running heel-lifts (`rk_run_saber`).
    #[inline]
    fn leg_capsule_kick_factor(
        &self,
        thigh: Option<usize>,
        shin: Option<usize>,
        foot: Option<usize>,
        panel_fwd: Vec3,
        ground_z: f32,
        upright_factor: f32,
    ) -> f32 {
        if upright_factor < 0.45 {
            return 0.0;
        }
        let (Some(a), Some(b)) = (thigh, shin) else {
            return 0.0;
        };
        let foot_h = match foot {
            Some(f) if ground_z.is_finite() => Some(self.scratch_pos[f].z - ground_z),
            _ => None,
        };
        let foot_air = match foot_h {
            Some(h) => ((h - 0.395) / 0.05).clamp(0.0, 1.0),
            None => 1.0,
        };
        if foot_air <= 1e-4 {
            return 0.0;
        }
        let d = self.scratch_pos[b] - self.scratch_pos[a];
        let d_xy = d.truncate();
        let fwd_xy = panel_fwd.truncate().normalize_or_zero();
        // Rule out sprinter rear heel-recovery strides (foot tucked behind the hip with flexed knee)
        // from triggering false kick-capsule expansion during flight-phase running (`rk_run_saber`),
        // while preserving full expansion on genuine front/side/spin kicks and aerial flips!
        let not_rear_tuck = match foot {
            Some(f) if fwd_xy.length_squared() > 1e-4 => {
                let f_xy = (self.scratch_pos[f] - self.scratch_pos[a]).truncate();
                let f_fwd = f_xy.dot(fwd_xy);
                let f_lat = (f_xy - fwd_xy * f_fwd).length();
                if f_fwd > -0.04 || f_lat > 0.16 { 1.0 } else { 0.0 }
            }
            _ => 1.0,
        };
        // Decompose horizontal thigh excursion into forward + lateral components only when the
        // foot is below waist height (`<= 0.54 m`), ruling out athletic full-stride running knee-drives
        // (`rk_run_saber` / `rk_run_unarmed`) while preserving full protection on high kicks and aerial flips!
        let high_air_foot = foot_h.map_or(0.0, |h| ((h - 0.54) / 0.10).clamp(0.0, 1.0)) * not_rear_tuck;
        let kick_horiz = if fwd_xy.length_squared() > 1e-4 && high_air_foot < 0.999 {
            let d_fwd = d_xy.dot(fwd_xy);
            let d_lat = (d_xy - fwd_xy * d_fwd).length();
            let fwd_pos = d_fwd.max(0.0);
            let fwd_lat = (fwd_pos * fwd_pos + d_lat * d_lat).sqrt();
            fwd_lat.max(d_xy.length() * high_air_foot)
        } else {
            d_xy.length()
        };
        let foot_extended = match foot {
            Some(f) if fwd_xy.length_squared() > 1e-4 => {
                let f_xy = (self.scratch_pos[f] - self.scratch_pos[a]).truncate();
                let f_fwd = f_xy.dot(fwd_xy);
                let f_lat = (f_xy - fwd_xy * f_fwd).length();
                let f_ext = (f_fwd.max(0.0).powi(2) + f_lat * f_lat).sqrt();
                let shin_dir = (self.scratch_pos[f] - self.scratch_pos[b]).normalize_or_zero();
                let thigh_dir = d.normalize_or_zero();
                // Real front/side kicks extend the shin past the knee (`dot > 0.91`, knee bend < 24 deg),
                // whereas an athletic sprint stride keeps the knee flexed underneath (`dot <= 0.91`) below waist height.
                let straightness = ((thigh_dir.dot(shin_dir) - 0.91) / 0.08).clamp(0.0, 1.0);
                ((((f_ext - 0.40) / 0.18).clamp(0.0, 1.0)) * straightness).max(high_air_foot)
            }
            _ => 1.0,
        };
        let fwd_or_side_kick = ((kick_horiz - 0.20) / 0.15).clamp(0.0, 1.0) * foot_extended;
        // High raised-thigh kicks & clinch knees (thigh genuinely near/above hip horizontal AND
        // foot not tucked behind the pelvis in a sprinter's rear heel-recovery stride!).
        let high_knee_foot = foot_h.map_or(1.0, |h| ((h - 0.48) / 0.10).clamp(0.0, 1.0));
        let high_thigh = ((d.z + 0.02) / 0.16).clamp(0.0, 1.0) * high_knee_foot * not_rear_tuck;
        let thigh_lift = fwd_or_side_kick.max(high_thigh);
        foot_air * thigh_lift
    }

    /// Strictly detects waist-high / head-high kicks (roundhouse, sidekick, spin heel, high knee)
    /// for parting open-front side robe panels behind the kicking hip.
    /// Guaranteed `0.0` in all grounded stances (`g2r1..g2r7`), sword swings, and running strides.
    #[inline]
    fn leg_high_kick_sweep(
        &self,
        thigh: Option<usize>,
        shin: Option<usize>,
        foot: Option<usize>,
        ground_z: f32,
        upright_factor: f32,
    ) -> f32 {
        if upright_factor < 0.55 {
            return 0.0;
        }
        let (Some(a), Some(b), Some(f)) = (thigh, shin, foot) else {
            return 0.0;
        };
        if !ground_z.is_finite() {
            return 0.0;
        }
        let foot_z = self.scratch_pos[f].z - ground_z;
        let foot_high = ((foot_z - 0.52) / 0.20).clamp(0.0, 1.0);
        if foot_high <= 1e-4 {
            return 0.0;
        }
        let d = self.scratch_pos[b] - self.scratch_pos[a];
        let thigh_dir = d.normalize_or_zero();
        let shin_dir = (self.scratch_pos[f] - self.scratch_pos[b]).normalize_or_zero();
        // Rule out flexed rear sprint heel kicks (knee bent sharply < 0.55 while foot below waist).
        let shin_extended = ((thigh_dir.dot(shin_dir) - 0.55) / 0.25).clamp(0.0, 1.0);
        let very_high_foot = ((foot_z - 0.64) / 0.14).clamp(0.0, 1.0);
        let thigh_high = ((d.z + 0.12) / 0.20).clamp(0.0, 1.0);
        foot_high * thigh_high * shin_extended.max(very_high_foot)
    }

    fn build_capsules(&mut self, torso_up: Vec3, panel_fwd: Vec3, ground_z: f32, upright_factor: f32) {
        self.scratch_capsules.clear();

        // Detect high kicks / raised knees per leg so ONLY an actively kicking airborne leg gets
        // extra skirt-parting clearance (zero effect on grounded stances, running, or standing robes!).
        let l_kick = self.leg_capsule_kick_factor(
            self.colliders.lthigh,
            self.colliders.lshin,
            self.colliders.lfoot,
            panel_fwd,
            ground_z,
            upright_factor,
        );
        let r_kick = self.leg_capsule_kick_factor(
            self.colliders.rthigh,
            self.colliders.rshin,
            self.colliders.rfoot,
            panel_fwd,
            ground_z,
            upright_factor,
        );

        // Rear-trailing stride clearance for lower shin & boot ONLY (never thigh/hip!) so a back-swinging
        // runner's calf/boot cuff never pokes a dark corner through the lower back robe hem (`mRobe`),
        // while staying `0.0` in standing stances and preserving the hip's concave C-curve drape.
        let rear_stride_factor = |thigh: Option<usize>, shin: Option<usize>, foot: Option<usize>| -> f32 {
            let (Some(a), Some(f)) = (thigh, foot) else {
                return 0.0;
            };
            if upright_factor < 0.55 {
                return 0.0;
            }
            let fwd_xy = panel_fwd.truncate().normalize_or_zero();
            if fwd_xy.length_squared() < 1e-4 {
                return 0.0;
            }
            let foot_back = -(self.scratch_pos[f] - self.scratch_pos[a]).truncate().dot(fwd_xy);
            let shin_back = shin
                .map(|s| -(self.scratch_pos[s] - self.scratch_pos[a]).truncate().dot(fwd_xy))
                .unwrap_or(0.0);
            let back_dist = foot_back.max(shin_back);
            ((back_dist - 0.08) / 0.16).clamp(0.0, 1.0)
        };
        let l_rear = rear_stride_factor(self.colliders.lthigh, self.colliders.lshin, self.colliders.lfoot);
        let r_rear = rear_stride_factor(self.colliders.rthigh, self.colliders.rshin, self.colliders.rfoot);

        let deep_crouch = self
            .colliders
            .pelvis
            .is_some_and(|p| ground_z.is_finite() && (self.scratch_pos[p].z - ground_z) < 0.78);
        let crouch_boost = if deep_crouch { 0.034 } else { 0.0 };

        if let (Some(a), Some(b)) = (self.colliders.lthigh, self.colliders.lshin) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.076 + 0.072 * l_kick + crouch_boost * l_rear,
                collides_sleeves: true,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.rthigh, self.colliders.rshin) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.076 + 0.072 * r_kick + crouch_boost * r_rear,
                collides_sleeves: true,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.lshin, self.colliders.lfoot) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.078 + 0.078 * l_kick + (0.040 + crouch_boost) * l_rear,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.rshin, self.colliders.rfoot) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.078 + 0.078 * r_kick + (0.040 + crouch_boost) * r_rear,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.lfoot, self.colliders.lfoot_t) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.072 + 0.030 * l_kick + 0.032 * l_rear,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.rfoot, self.colliders.rfoot_t) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.072 + 0.030 * r_kick + 0.032 * r_rear,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let Some(pelvis) = self.colliders.pelvis {
            let p_pelvis = self.scratch_pos[pelvis];
            let p_top = self
                .colliders
                .torso_upr
                .or(self.colliders.torso)
                .map(|t| self.scratch_pos[t])
                .unwrap_or(p_pelvis + torso_up * 0.22);
            self.scratch_capsules.push(WorldCapsule {
                a: p_pelvis - torso_up * 0.12,
                b: p_top,
                radius: 0.118,
                collides_sleeves: true,
                is_leg: false,
            });
        }
    }

    fn snap_particles_to_rest(
        &mut self,
        ground_z: f32,
        actor_rot: Quat,
        actor_fwd: Vec3,
        actor_right: Vec3,
        upright_factor: f32,
    ) {
        for chain in &mut self.chains {
            for k in 0..chain.pos.len() {
                chain.pos[k] = chain.rest_world[k];
                chain.prev_pos[k] = chain.rest_world[k];
                chain.vel[k] = Vec3::ZERO;
            }
        }
        // Run six clean projection passes on startup so even Frame 0 crouched poses (`rk_evade_*`)
        // settle cleanly outside leg capsules and floor clearance without a Frame-0 snap clip.
        for _ in 0..6 {
            self.solve_capsule_collisions(actor_rot, actor_fwd, actor_right, ground_z, upright_factor);
            self.solve_anti_inversion(Vec3::Z, 1.0, false, actor_rot);
            self.solve_floor_clamp(ground_z);
            self.solve_segment_lengths(true, Some(ground_z), actor_rot);
        }
        for chain in &mut self.chains {
            chain.prev_pos.copy_from_slice(&chain.pos);
        }
    }

    fn sample_and_decay_impulses(&mut self, sub_dt: f32) -> (Vec3, f32, f32) {
        let mut world_acc = Vec3::ZERO;
        let mut radial_acc = 0.0f32;
        let mut upward_acc = 0.0f32;
        let mut i = 0;
        while i < self.impulses.len() {
            let imp = &mut self.impulses[i];
            let frac = (imp.remaining_s / imp.total_s.max(1e-4)).clamp(0.0, 1.0);
            let weight = frac * frac;
            world_acc += imp.world_accel * weight;
            radial_acc += imp.radial_accel * weight;
            upward_acc += imp.upward_accel * weight;
            imp.remaining_s -= sub_dt;
            if imp.remaining_s <= 0.0 {
                self.impulses.swap_remove(i);
            } else {
                i += 1;
            }
        }
        (world_acc, radial_acc, upward_acc)
    }

    #[allow(clippy::too_many_arguments)]
    fn predict_particles(
        &mut self,
        sub_dt: f32,
        actor_rot: Quat,
        torso_center: Vec3,
        torso_up: Vec3,
        upright_factor: f32,
        horiz_speed: f32,
        imp_world: Vec3,
        imp_radial: f32,
        imp_up: f32,
    ) {
        let omega = self.smoothed_omega_z;
        let omega_sq = omega * omega;
        let t = self.wind_clock_s;
        // Inversion weight (`0.0` upright, ramping smoothly to `1.0` during upside-down aerial flips).
        let invert_w = ((0.35 - torso_up.z) / 0.85).clamp(0.0, 1.0);
        // Active fast-flip centrifugal weight (`0.0` when upright or statically floating; ramps to `1.0`
        // during 600–800°/s Ataru backflips & somersaults where `ω²r ≈ 55–80 m/s²` overwhelms gravity!).
        let spin_flip_w = if torso_up.z < 0.72 {
            ((self.smoothed_flip_omega - 1.8) / 3.4).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Slowly rotating multi-harmonic ambient air velocity (~0.85..1.45 m/s) so standing
        // Jedi robes & wide sleeves breathe organically instead of freezing like plastic.
        let base_wind_angle = 0.42 * t + 0.55 * (0.27 * t).sin();
        let base_wind_dir = Vec2::new(base_wind_angle.cos(), base_wind_angle.sin());
        let base_wind_perp = Vec2::new(-base_wind_dir.y, base_wind_dir.x);

        for chain in &mut self.chains {
            let n = chain.links.len();
            let phase0 = chain.kind.wind_phase();
            let fallback_radial = (actor_rot * chain.kind.model_outward_dir()).truncate().normalize_or_zero();

            // Pin particle 0 to live attachment joint.
            chain.prev_pos[0] = chain.pos[0];
            chain.pos[0] = chain.rest_world[0];
            chain.vel[0] = Vec3::ZERO;

            for k in 1..=n {
                let link = &chain.links[k - 1];
                let depth = (k as f32) / (n as f32);
                let p = chain.pos[k];
                let v = chain.vel[k];
                chain.prev_pos[k] = p;

                // 1. Gravity (-11.4 m/s^2 along -Z): during active high-speed aerial flips (`spin_flip_w`),
                //    pitch/roll centrifugal acceleration (`ω²r >> g`) overwhelms downward gravity so the
                //    heavy wool robe wraps sleekly along the spinning legs instead of dropping straight
                //    down into a hanging shower curtain (`backflip f51`)! When statically inverted
                //    (`spin_flip_w == 0`), gravity still sweeps the cloak downward naturally.
                let grav_scale = if chain.kind.is_skirt() && (invert_w > 1e-3 || spin_flip_w > 1e-3) {
                    (1.0 - 0.35 * invert_w) * (1.0 - 0.90 * spin_flip_w)
                } else {
                    1.0
                };
                let mut acc = GRAVITY * grav_scale;

                // 2. Living ambient breeze with traveling per-link phase wave (calm at rest so heavy
                //    wool drapes close to the body/calves instead of floating outward indoors, scaling
                //    up organically during sprints and combat movement).
                let wave_phase = phase0 + (k as f32) * 0.72;
                let motion_breeze = (horiz_speed / 2.5).clamp(0.0, 1.0);
                let breeze_amp = 0.30 + 0.65 * motion_breeze;
                let gust = breeze_amp
                    * (1.0
                        + 0.35 * (1.35 * t + wave_phase).sin()
                        + 0.20 * (2.65 * t + wave_phase * 1.4).cos());
                let flutter = breeze_amp * 0.32 * (3.10 * t + wave_phase * 1.9).sin();
                let wind_scale = if chain.kind.is_head_appendage() { 0.35 } else { 1.0 };
                let v_ambient = Vec3::new(
                    base_wind_dir.x * gust + base_wind_perp.x * flutter,
                    base_wind_dir.y * gust + base_wind_perp.y * flutter,
                    breeze_amp * 0.14 * (2.15 * t + wave_phase).sin(),
                ) * ((0.55 + 0.55 * depth) * wind_scale);

                // 3. World-space aerodynamic drag (relative to ambient air velocity).
                let v_rel = v - v_ambient;
                let rel_spd = v_rel.length();
                acc -= v_rel * (link.drag_lin * link.sail_factor);
                acc -= v_rel * (rel_spd * link.drag_quad * link.sail_factor);

                // 4. Aerodynamic wake lift & directional slipstream when sprinting or evading!
                //    Scaled by `depth^2` so the upper hip link (`k == 1`) stays tailored to the waist
                //    while mid & lower hem links billow smoothly opposite the actor's true world velocity!
                let depth_sq = depth * depth;
                let fwd_xy = (actor_rot * Vec3::Y).truncate().normalize_or_zero();
                let fwd_speed = self.actor_horiz_vel.dot(fwd_xy);
                let back_speed = (-fwd_speed).max(0.0);
                if chain.kind.is_cape() && horiz_speed > 1.20 {
                    let lift = (horiz_speed.min(7.5)).powi(2) * 0.036 * depth_sq;
                    acc.z += lift;
                } else if chain.kind.is_rear_skirt_panel() && horiz_speed > 1.45 {
                    let lift = (horiz_speed.min(7.5)).powi(2) * 0.022 * depth_sq;
                    acc.z += lift;
                    // Backward dashes (`rk_evade_b`) stream side skirt panels cleanly forward around the thighs!
                    if back_speed > 0.75
                        && matches!(chain.kind, ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt)
                    {
                        let fwd_billow = back_speed.min(10.0) * 1.55 * depth_sq;
                        acc.x += fwd_xy.x * fwd_billow;
                        acc.y += fwd_xy.y * fwd_billow;
                    }
                } else if chain.kind == ClothChainKind::FrontApron && back_speed > 0.75 {
                    // Moving backward (`rk_evade_b`): front tabard is now the trailing edge — billow
                    // crisply forward (+fwd) ahead of the shins with gentle aerodynamic lift!
                    let fwd_billow = back_speed.min(10.0) * 2.15 * depth;
                    acc.x += fwd_xy.x * fwd_billow;
                    acc.y += fwd_xy.y * fwd_billow;
                    acc.z += (back_speed.min(8.0)).powi(2) * 0.042 * depth_sq;
                } else if chain.kind == ClothChainKind::FrontApron && horiz_speed > 0.75 {
                    // Forward sprint: front tabard trails gently under gravity (never lifts horizontally!).
                    acc.z -= (horiz_speed.min(8.0)) * 0.14 * depth;
                }

                // 5. Centrifugal spin flare from actor turning & animated 360° lightsaber spins!
                let radial_xy = (p - torso_center).truncate();
                let radial_dir = if radial_xy.length_squared() > 1e-4 {
                    radial_xy.normalize()
                } else {
                    fallback_radial
                };
                if (chain.kind.is_skirt() || chain.kind.is_cape()) && omega_sq > 0.15 {
                    let spin_depth = if chain.kind.is_skirt() { depth_sq } else { depth };
                    let radial_mag = (omega_sq * 0.26 * spin_depth).min(8.5);
                    acc.x += radial_dir.x * radial_mag;
                    acc.y += radial_dir.y * radial_mag;
                    acc.z += (omega.abs() * 0.22 * spin_depth).min(2.2);
                }

                // 6. Active Force Wave / Force Storm / Evade / Force-Jump Vault impulses.
                let imp_scale = (0.60 + 0.55 * depth) * if chain.kind.is_head_appendage() { 0.45 } else { 1.0 };
                acc += imp_world * imp_scale;
                if imp_radial.abs() > 1e-4 || imp_up.abs() > 1e-4 {
                    acc.x += radial_dir.x * (imp_radial * imp_scale);
                    acc.y += radial_dir.y * (imp_radial * imp_scale);
                    acc.z += imp_up * imp_scale;
                }

                // 7. Tuned graded rest-pose elastic spring: upright uses `upright_factor`; active rapid
                //    360° flips (`spin_flip_w > 0`) engage strong centrifugal leg-alignment (`2.6x`) so the
                //    skirt whips cleanly around the spinning Jedi instead of sagging straight down!
                let spring_mod = if chain.kind.is_sleeve() || chain.kind.is_head_appendage() {
                    1.0
                } else if spin_flip_w > 1e-3 || invert_w > 1e-3 {
                    upright_factor.max(0.22 * invert_w).max(2.60 * spin_flip_w)
                } else {
                    upright_factor
                };
                let back_spring_relax = if chain.kind == ClothChainKind::FrontApron && back_speed > 1.2 {
                    1.0 - 0.50 * ((back_speed - 1.2) / 4.0).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                acc += (chain.rest_world[k] - p) * (link.spring_k * spring_mod * back_spring_relax);

                // Semi-implicit Euler + exponential damping (heavy Jedi wool settle, 100% framerate & bullet-time invariant).
                let mut next_v = v + acc * sub_dt;
                let motion_t = (horiz_speed / 2.6).max(omega.abs() / 3.8).clamp(0.0, 1.0);
                let base_damp = if chain.kind.is_head_appendage() {
                    3.40 - 0.50 * depth
                } else if chain.kind.is_sleeve() {
                    2.8
                } else {
                    (2.65 - 0.40 * depth) + 0.85 * (1.0 - motion_t) + 1.15 * invert_w + 3.2 * spin_flip_w
                };
                next_v *= (-base_damp * sub_dt).exp();

                // Heavy wool relative-velocity clamp prevents flip-launch / landing deceleration from
                // flinging the skirt upward into bat-wing paddles or stripping sprint bulk velocity!
                let has_force_impulse = imp_radial.abs() > 14.0 || imp_world.length_squared() > 120.0;
                if !has_force_impulse && (chain.kind.is_skirt() || chain.kind.is_cape()) {
                    next_v.z = next_v.z.clamp(-3.8, 1.6);
                }
                let max_spd = if has_force_impulse {
                    MAX_PARTICLE_SPEED
                } else if chain.kind.is_skirt() || chain.kind.is_cape() {
                    4.2
                } else {
                    8.0
                };
                let spd_sq = next_v.length_squared();
                if spd_sq > max_spd * max_spd {
                    next_v *= max_spd / spd_sq.sqrt();
                }

                let mut next_p = p + next_v * sub_dt;
                // Concave quadratic upright radial-excursion tether: keeps waist/hip link `k == 1`
                // strictly tailored (~0.09 m / ~15 deg, mathematically eliminating any horizontal back
                // shelf during 5-8 m/s sprints and flat post-flip surfboard flare!), keeps standing/boxing
                // lower hems naturally grounded close to the heels (`<= 0.43 m`), while letting full sprints
                // and dramatic spins sweep outward in a natural Star Wars C-curve (`<= 0.67 m`)!
                if !has_force_impulse && upright_factor > 0.42 && chain.kind.is_skirt() {
                    let anchor = chain.pos[0];
                    let off_xy = (next_p - anchor).truncate();
                    let crouch_rear_reach = if chain.kind.is_rear_skirt_panel() && anchor.z - self.last_actor_pos.z < 0.74 {
                        0.12
                    } else {
                        0.0
                    };
                    let hem_reach = 0.28 + 0.22 * motion_t + crouch_rear_reach;
                    let front_back_extra_r = if chain.kind == ClothChainKind::FrontApron && back_speed > 1.2 {
                        0.042 * ((back_speed - 1.2) / 4.0).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let max_r = if k == 1 {
                        0.092 + front_back_extra_r
                    } else {
                        0.09 * depth + hem_reach * depth * depth
                    };
                    let r_len = off_xy.length();
                    if r_len > max_r {
                        let clamped_xy = anchor.truncate() + off_xy * (max_r / r_len);
                        let pull = if k == 1 { 0.85 } else { 0.66 };
                        next_p.x = next_p.x + (clamped_xy.x - next_p.x) * pull;
                        next_p.y = next_p.y + (clamped_xy.y - next_p.y) * pull;
                        next_v.x *= 0.60;
                        next_v.y *= 0.60;
                    }
                }

                chain.vel[k] = next_v;
                chain.pos[k] = next_p;
            }
        }
    }

    fn solve_segment_lengths(&mut self, top_down_exact: bool, floor_z: Option<f32>, actor_rot: Quat) {
        for chain in &mut self.chains {
            let parent_scale = chain.parent_node.map_or(1.0, |p| self.scratch_scale[p]);
            let clearance = if chain.kind.is_sleeve() {
                SLEEVE_FLOOR_CLEARANCE_M
            } else {
                SKIRT_FLOOR_CLEARANCE_M
            };
            let min_z = floor_z.filter(|z| z.is_finite()).map(|z| z + clearance);
            let fallback_out_xy = (actor_rot * chain.kind.model_outward_dir()).truncate().normalize_or_zero();
            chain.pos[0] = chain.rest_world[0];

            for i in 0..chain.links.len() {
                let target_len = chain.links[i].seg_len * parent_scale;
                let pa = chain.pos[i];
                let pb = chain.pos[i + 1];
                let diff = pb - pa;
                let dist = diff.length();
                if dist < 1e-6 {
                    let fallback = (chain.rest_world[i + 1] - chain.rest_world[i]).normalize_or_zero();
                    let dir = if fallback.length_squared() > 1e-4 { fallback } else { -Vec3::Z };
                    chain.pos[i + 1] = pa + dir * target_len;
                } else if top_down_exact || i == 0 {
                    let mut next_b = pa + diff * (target_len / dist);
                    // Exact sphere-plane intersection: if extending to exact bone length dips below
                    // floor clearance, pool the hem outward horizontally at exact distance `target_len`!
                    if let Some(mz) = min_z
                        && next_b.z < mz
                    {
                        let dz = mz - pa.z;
                        if dz.abs() < target_len {
                            let horiz_r = (target_len * target_len - dz * dz).max(0.0).sqrt();
                            let h = diff.truncate();
                            let h_dir = if h.length_squared() > 1e-6 {
                                h.normalize()
                            } else if fallback_out_xy.length_squared() > 1e-4 {
                                fallback_out_xy
                            } else {
                                Vec2::NEG_Y
                            };
                            next_b = Vec3::new(pa.x + h_dir.x * horiz_r, pa.y + h_dir.y * horiz_r, mz);
                        } else {
                            next_b = Vec3::new(pa.x, pa.y, pa.z + target_len.copysign(dz));
                        }
                    }
                    chain.pos[i + 1] = next_b;
                } else {
                    // Weighted stretch correction lets floor/knee collisions at the lower hem
                    // propagate smoothly upward to mid-links without kinking!
                    let err = dist - target_len;
                    let corr = diff * (err / dist);
                    chain.pos[i] = pa + corr * 0.25;
                    chain.pos[i + 1] = pb - corr * 0.75;
                }
            }
        }
    }

    fn solve_panel_cohesion(&mut self) {
        // Strong anti-pinch stiffness prevents beaver-tail / sickle collapsing while soft outer
        // stretch stiffness keeps Force Wave umbrella flares organic and smooth.
        const ANTI_PINCH_STIFFNESS: f32 = 0.65;
        const STRETCH_STIFFNESS: f32 = 0.18;
        for link in &self.cohesion {
            let pa = self.chains[link.chain_a].pos[link.particle_idx];
            let pb = self.chains[link.chain_b].pos[link.particle_idx];
            let diff = pb - pa;
            let dist = diff.length();
            if dist < 1e-5 {
                continue;
            }
            let (target, stiffness) = if dist > link.max_dist {
                (link.max_dist, STRETCH_STIFFNESS)
            } else if dist < link.min_dist {
                (link.min_dist, ANTI_PINCH_STIFFNESS)
            } else {
                continue;
            };
            let corr = diff * (((dist - target) / dist) * 0.5 * stiffness);
            self.chains[link.chain_a].pos[link.particle_idx] = pa + corr;
            self.chains[link.chain_b].pos[link.particle_idx] = pb - corr;
        }
    }

    fn solve_capsule_collisions(
        &mut self,
        actor_rot: Quat,
        actor_fwd: Vec3,
        actor_right: Vec3,
        ground_z: f32,
        upright_factor: f32,
    ) {
        if self.scratch_capsules.is_empty() {
            return;
        }
        let r_high_kick = self.leg_high_kick_sweep(
            self.colliders.rthigh,
            self.colliders.rshin,
            self.colliders.rfoot,
            ground_z,
            upright_factor,
        );
        let l_high_kick = self.leg_high_kick_sweep(
            self.colliders.lthigh,
            self.colliders.lshin,
            self.colliders.lfoot,
            ground_z,
            upright_factor,
        );
        for chain in &mut self.chains {
            let is_sleeve = chain.kind.is_sleeve();
            let is_head_app = chain.kind.is_head_appendage();
            let half_w = chain.kind.panel_half_width();
            let fallback_out = (actor_rot * chain.kind.model_outward_dir()).normalize_or_zero();
            // Side panels (`lRobe`, `rRobe`) span front-to-back along `actor_fwd`, while front/rear
            // panels (`fRobe`, `mRobe`, `cape`) span left-to-right along `actor_right`.
            let width_axis = match chain.kind {
                ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt => actor_fwd,
                _ => actor_right,
            };

            // Active high-kick parting: when a leg performs an airborne waist/head-high kick
            // (`rk_roundhouse`, `rk_spin_heel`, `rk_ua_sidekick`), NEVER sweep side panels OR front apron
            // horizontally OUT along the kicking leg! Instead part them cleanly DOWNWARD & AWAY from
            // the kicking leg's XY axis so the coat/tabard drapes behind the support leg while exposing
            // the kicking leg & boot cleanly!
            let (side_kick_sweep, kick_leg_xy) = match chain.kind {
                ClothChainKind::RightSkirt => {
                    let dir = match (self.colliders.rthigh, self.colliders.rfoot.or(self.colliders.rshin)) {
                        (Some(a), Some(b)) => (self.scratch_pos[b] - self.scratch_pos[a]).truncate().normalize_or_zero(),
                        _ => Vec2::ZERO,
                    };
                    (r_high_kick, dir)
                }
                ClothChainKind::LeftSkirt => {
                    let dir = match (self.colliders.lthigh, self.colliders.lfoot.or(self.colliders.lshin)) {
                        (Some(a), Some(b)) => (self.scratch_pos[b] - self.scratch_pos[a]).truncate().normalize_or_zero(),
                        _ => Vec2::ZERO,
                    };
                    (l_high_kick, dir)
                }
                ClothChainKind::FrontApron => {
                    if r_high_kick >= l_high_kick && r_high_kick > 0.05 {
                        let dir = match (self.colliders.rthigh, self.colliders.rfoot.or(self.colliders.rshin)) {
                            (Some(a), Some(b)) => (self.scratch_pos[b] - self.scratch_pos[a]).truncate().normalize_or_zero(),
                            _ => Vec2::ZERO,
                        };
                        (r_high_kick * 0.85, dir)
                    } else if l_high_kick > 0.05 {
                        let dir = match (self.colliders.lthigh, self.colliders.lfoot.or(self.colliders.lshin)) {
                            (Some(a), Some(b)) => (self.scratch_pos[b] - self.scratch_pos[a]).truncate().normalize_or_zero(),
                            _ => Vec2::ZERO,
                        };
                        (l_high_kick * 0.85, dir)
                    } else {
                        (0.0, Vec2::ZERO)
                    }
                }
                _ => (0.0, Vec2::ZERO),
            };
            if side_kick_sweep > 0.05 {
                let away_kick = if kick_leg_xy.length_squared() > 1e-4 {
                    Vec3::new(-kick_leg_xy.x, -kick_leg_xy.y, 0.0)
                } else {
                    -actor_fwd
                };
                // Pull panel clearly UNDERNEATH & BEHIND the raised kicking leg (gravity-dominant!).
                let drape_under = (away_kick * 0.42 - Vec3::Z * 0.90).normalize_or_zero();
                let n = chain.pos.len().saturating_sub(1).max(1) as f32;
                for k in 1..chain.pos.len() {
                    let depth = (k as f32) / n;
                    let anchor = chain.pos[0];
                    let rel = chain.pos[k] - anchor;
                    // Strip any horizontal excursion riding OUT along the kicking leg!
                    if kick_leg_xy.length_squared() > 1e-4 {
                        let along_kick = rel.truncate().dot(kick_leg_xy);
                        if along_kick > 0.03 {
                            let strip = (along_kick - 0.03) * (0.78 * side_kick_sweep);
                            chain.pos[k].x -= kick_leg_xy.x * strip;
                            chain.pos[k].y -= kick_leg_xy.y * strip;
                            chain.pos[k].z -= strip * 0.65;
                        }
                    }
                    let target_drop = anchor.z - (0.26 + 0.62 * depth);
                    let dz = chain.pos[k].z - target_drop;
                    if dz > 0.0 {
                        chain.pos[k] += drape_under * (dz * 0.48 * side_kick_sweep);
                    }
                }
            }

            for k in 1..chain.pos.len() {
                let mut pa = chain.pos[k - 1];
                let mut pb = chain.pos[k];

                let is_skirt_or_cape = chain.kind.is_skirt() || chain.kind.is_cape();
                for cap in &self.scratch_capsules {
                    if is_sleeve && !cap.collides_sleeves {
                        continue;
                    }
                    if is_head_app && cap.is_leg {
                        continue;
                    }
                    // The top waist link (`k == 1`) of a robe skirt is pinned right at the hip/belt edge;
                    // colliding it against the pelvis capsule shoves the hip ring outward into a rigid
                    // front/back shelf ("BBL") even at rest. Lower links (`k >= 2`) still collide normally.
                    if k == 1 && chain.kind.is_skirt() && !cap.is_leg {
                        continue;
                    }
                    // 1. Test segment midpoints (`t = 0.45, 0.72`) along `pa -> pb` taking ONLY the single
                    //    deepest probe hit (NEVER summing 3 overlapping probes or dividing by 0.35 on k==1!).
                    if cap.is_leg {
                        for t in [0.45f32, 0.72f32] {
                            let mid = pa.lerp(pb, t);
                            let mut best_push = capsule_penetration_push(mid, cap.a, cap.b, cap.radius, fallback_out)
                                .unwrap_or(Vec3::ZERO);
                            if half_w > 0.0 {
                                let edge_r = (cap.radius - 0.008).max(0.05);
                                for side in [-1.0f32, 1.0f32] {
                                    let probe = mid + width_axis * (side * half_w);
                                    if let Some(p_side) = capsule_penetration_push(probe, cap.a, cap.b, edge_r, fallback_out)
                                        && p_side.length_squared() > best_push.length_squared()
                                    {
                                        best_push = p_side;
                                    }
                                }
                                // Lower rear-skirt span (`k >= 2`, knee/calf/boot height — NEVER hip `k == 1`!):
                                // `PMBIM` skin bridges between `mRobe` (`x=0`) and `l/rRobe` (`x=+-0.18`) directly
                                // behind both thighs/knees (`x=+-0.11`). Sample across that span so a back-swinging
                                // runner's knee/calf pushes the lower hem smoothly backward with zero poke-through!
                                if k >= 2 && chain.kind == ClothChainKind::BackCenter {
                                    let span_r = cap.radius + 0.018;
                                    for off in [-0.120f32, -0.065, 0.065, 0.120] {
                                        let probe = mid + width_axis * off;
                                        if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd)
                                            && p_back.length_squared() > best_push.length_squared()
                                        {
                                            best_push = p_back;
                                        }
                                    }
                                } else if k >= 2
                                    && matches!(chain.kind, ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt)
                                {
                                    let inward = if chain.kind == ClothChainKind::RightSkirt {
                                        -actor_right
                                    } else {
                                        actor_right
                                    };
                                    let span_r = cap.radius + 0.014;
                                    for off_in in [0.055f32, 0.095] {
                                        let probe = mid + inward * off_in - actor_fwd * 0.030;
                                        if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd)
                                            && p_back.length_squared() > best_push.length_squared()
                                        {
                                            best_push = p_back;
                                        }
                                    }
                                } else if k == 1 && chain.kind == ClothChainKind::BackCenter {
                                    // `pmbim` `mRobe2_g` spans `W_X=[-0.174,+0.176]` across BOTH upper thighs
                                    // (`rthigh_g` p95_r=0.121m, max_r=0.148m). Guard its rear-thigh span purely
                                    // backward, strictly capped to `<= 0.089 m` behind `mRobe1_g` (`<= 14.9 deg`, ZERO hip shelf!).
                                    let back_h = Vec3::new(-actor_fwd.x, -actor_fwd.y, 0.0).normalize_or_zero();
                                    let cur_back = (pb - chain.pos[0]).dot(back_h);
                                    let headroom = (0.089 - cur_back).max(0.0);
                                    if headroom > 1e-4 {
                                        let span_r = cap.radius.max(0.128);
                                        for off in [-0.105f32, 0.105] {
                                            let probe = mid + width_axis * off;
                                            if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd) {
                                                let capped = p_back.clamp_length_max(headroom);
                                                if capped.length_squared() > best_push.length_squared() {
                                                    best_push = capped;
                                                }
                                            }
                                        }
                                    }
                                } else if k == 1
                                    && matches!(chain.kind, ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt)
                                {
                                    // Gentle upper-thigh rear-seam clearance for the 50/50 skin blend between
                                    // `mRobe2` and `l/rRobe2`, strictly capped to <= 0.054 m behind hip anchor (`<= 15.5 deg`, ZERO shelf!).
                                    let inward = if chain.kind == ClothChainKind::RightSkirt {
                                        -actor_right
                                    } else {
                                        actor_right
                                    };
                                    let back_h = Vec3::new(-actor_fwd.x, -actor_fwd.y, 0.0).normalize_or_zero();
                                    let cur_back = (pb - chain.pos[0]).dot(back_h);
                                    let headroom = (0.054 - cur_back).max(0.0);
                                    if headroom > 1e-4 {
                                        let span_r = cap.radius.max(0.128);
                                        let probe = mid + inward * 0.075 - actor_fwd * 0.050;
                                        if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd) {
                                            let capped = p_back.clamp_length_max(headroom);
                                            if capped.length_squared() > best_push.length_squared() {
                                                best_push = capped;
                                            }
                                        }
                                    }
                                }
                            }
                            if best_push.length_squared() > 1e-8 {
                                let mut push = bias_panel_push(chain.kind, best_push, actor_fwd, actor_right);
                                let is_high_kick_cap = side_kick_sweep > 0.05
                                    && ground_z.is_finite()
                                    && cap.a.z.max(cap.b.z) - ground_z > 0.56;
                                let horiz_sweep_leg = !is_high_kick_cap
                                    && (cap.a.z - cap.b.z).abs() < 0.22
                                    && ground_z.is_finite()
                                    && cap.a.z.max(cap.b.z) - ground_z < 0.68;
                                if is_skirt_or_cape {
                                    if is_high_kick_cap {
                                        // Slide robe DOWN beneath a waist/head-high kicking leg while preserving
                                        // 100% of penetration clearance magnitude so `fRobe2`/`rRobe2` NEVER stay clipped!
                                        let mag = push.length();
                                        if kick_leg_xy.length_squared() > 1e-4 {
                                            let along = push.truncate().dot(kick_leg_xy);
                                            if along > 0.0 {
                                                push.x -= kick_leg_xy.x * along * 1.15;
                                                push.y -= kick_leg_xy.y * along * 1.15;
                                            }
                                        }
                                        if push.z > -0.015 {
                                            push.z = -mag.max(0.015);
                                        }
                                        let cur_len = push.length();
                                        if cur_len < mag && cur_len > 1e-5 {
                                            push *= mag / cur_len;
                                        } else if cur_len <= 1e-5 {
                                            let away = if kick_leg_xy.length_squared() > 1e-4 {
                                                Vec3::new(-kick_leg_xy.x, -kick_leg_xy.y, -1.2).normalize()
                                            } else {
                                                -Vec3::Z
                                            };
                                            push = away * mag;
                                        }
                                    } else {
                                        let max_push_z = if horiz_sweep_leg { 0.075 } else { 0.015 };
                                        push.z = push.z.min(max_push_z);
                                    }
                                }
                                if k >= 3 {
                                    pa += push * (1.0 - t);
                                    pb += push * t;
                                } else if k == 2 {
                                    // Keep `pos[1]` (hip link) tailored to the waist with zero back shelf
                                    // while letting `pos[2]` (knee link) clear the back-swinging leg cleanly!
                                    pa += push * ((1.0 - t) * 0.22);
                                    pb += push * (t + (1.0 - t) * 0.78);
                                } else {
                                    // Keep rest stances gentle (`0.55`), but resolve deep twist/crouch/sidekick
                                    // thigh penetrations (`> 6 mm`) completely (`1.0`) so `rk_ua_sidekick`,
                                    // `rk_ls_l4`, and `rk_evade_*` keep zero thigh clip!
                                    let hip_gain = if best_push.length_squared() > 0.006 * 0.006 { 1.0 } else { 0.55 };
                                    pb += push * hip_gain;
                                }
                            }
                        }
                    }

                    // 2. Endpoint single-deepest push across centerline + panel-edge probes (NEVER stacks 3x!).
                    let mut best_end = capsule_penetration_push(pb, cap.a, cap.b, cap.radius, fallback_out)
                        .unwrap_or(Vec3::ZERO);
                    if half_w > 0.0 && cap.is_leg {
                        let edge_r = (cap.radius - 0.008).max(0.05);
                        for side in [-1.0f32, 1.0f32] {
                            let probe = pb + width_axis * (side * half_w);
                            if let Some(p_side) = capsule_penetration_push(probe, cap.a, cap.b, edge_r, fallback_out)
                                && p_side.length_squared() > best_end.length_squared()
                            {
                                best_end = p_side;
                            }
                        }
                        if k >= 2 && chain.kind == ClothChainKind::BackCenter {
                            let span_r = cap.radius + 0.018;
                            for off in [-0.120f32, -0.065, 0.065, 0.120] {
                                let probe = pb + width_axis * off;
                                if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd)
                                    && p_back.length_squared() > best_end.length_squared()
                                {
                                    best_end = p_back;
                                }
                            }
                        } else if k >= 2
                            && matches!(chain.kind, ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt)
                        {
                            let inward = if chain.kind == ClothChainKind::RightSkirt {
                                -actor_right
                            } else {
                                actor_right
                            };
                            let span_r = cap.radius + 0.014;
                            for off_in in [0.055f32, 0.095] {
                                let probe = pb + inward * off_in - actor_fwd * 0.030;
                                if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd)
                                    && p_back.length_squared() > best_end.length_squared()
                                {
                                    best_end = p_back;
                                }
                            }
                        } else if k == 1 && chain.kind == ClothChainKind::BackCenter {
                            let back_h = Vec3::new(-actor_fwd.x, -actor_fwd.y, 0.0).normalize_or_zero();
                            let cur_back = (pb - chain.pos[0]).dot(back_h);
                            let headroom = (0.089 - cur_back).max(0.0);
                            if headroom > 1e-4 {
                                let span_r = cap.radius.max(0.128);
                                for off in [-0.105f32, 0.105] {
                                    let probe = pb + width_axis * off;
                                    if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd) {
                                        let capped = p_back.clamp_length_max(headroom);
                                        if capped.length_squared() > best_end.length_squared() {
                                            best_end = capped;
                                        }
                                    }
                                }
                            }
                        } else if k == 1
                            && matches!(chain.kind, ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt)
                        {
                            let inward = if chain.kind == ClothChainKind::RightSkirt {
                                -actor_right
                            } else {
                                actor_right
                            };
                            let back_h = Vec3::new(-actor_fwd.x, -actor_fwd.y, 0.0).normalize_or_zero();
                            let cur_back = (pb - chain.pos[0]).dot(back_h);
                            let headroom = (0.054 - cur_back).max(0.0);
                            if headroom > 1e-4 {
                                let span_r = cap.radius.max(0.128);
                                let probe = pb + inward * 0.075 - actor_fwd * 0.050;
                                if let Some(p_back) = rear_span_clearance_push(probe, cap.a, cap.b, span_r, actor_fwd) {
                                    let capped = p_back.clamp_length_max(headroom);
                                    if capped.length_squared() > best_end.length_squared() {
                                        best_end = capped;
                                    }
                                }
                            }
                        }
                    }
                    if best_end.length_squared() > 1e-8 {
                        let mut push = bias_panel_push(chain.kind, best_end, actor_fwd, actor_right);
                        let is_high_kick_cap = cap.is_leg
                            && side_kick_sweep > 0.05
                            && ground_z.is_finite()
                            && cap.a.z.max(cap.b.z) - ground_z > 0.56;
                        let horiz_sweep_leg = cap.is_leg
                            && !is_high_kick_cap
                            && (cap.a.z - cap.b.z).abs() < 0.22
                            && ground_z.is_finite()
                            && cap.a.z.max(cap.b.z) - ground_z < 0.68;
                        if is_skirt_or_cape {
                            if is_high_kick_cap {
                                let mag = push.length();
                                if kick_leg_xy.length_squared() > 1e-4 {
                                    let along = push.truncate().dot(kick_leg_xy);
                                    if along > 0.0 {
                                        push.x -= kick_leg_xy.x * along * 1.15;
                                        push.y -= kick_leg_xy.y * along * 1.15;
                                    }
                                }
                                if push.z > -0.015 {
                                    push.z = -mag.max(0.015);
                                }
                                let cur_len = push.length();
                                if cur_len < mag && cur_len > 1e-5 {
                                    push *= mag / cur_len;
                                } else if cur_len <= 1e-5 {
                                    let away = if kick_leg_xy.length_squared() > 1e-4 {
                                        Vec3::new(-kick_leg_xy.x, -kick_leg_xy.y, -1.2).normalize()
                                    } else {
                                        -Vec3::Z
                                    };
                                    push = away * mag;
                                }
                            } else {
                                let max_push_z = if horiz_sweep_leg { 0.075 } else { 0.015 };
                                push.z = push.z.min(max_push_z);
                            }
                        }
                        pb += push;
                    }
                }

                if k >= 2 {
                    chain.pos[k - 1] = pa;
                }
                // Guard `BackCenter` upper-hip link (`k == 1`) strictly against penetrating FORWARD
                // into the buttocks/pelvis mesh when the spine arches backward (e.g. Force Buff/spins),
                // clamped strictly to its own rest buttocks plane (0.000 m outward flare at rest!).
                if k == 1
                    && chain.kind == ClothChainKind::BackCenter
                    && upright_factor > 0.50
                    && let Some(pelvis) = self.colliders.pelvis
                {
                    let back_dir = -actor_fwd;
                    let pelvis_p = self.scratch_pos[pelvis];
                    let rest_rear = (chain.rest_world[1] - pelvis_p).dot(back_dir);
                    let anchor_rear = (chain.pos[0] - pelvis_p).dot(back_dir);
                    let min_rear = rest_rear.max(anchor_rear + 0.012);
                    let rear_dist = (pb - pelvis_p).dot(back_dir);
                    if rear_dist < min_rear {
                        pb += back_dir * (min_rear - rear_dist);
                    }
                }
                chain.pos[k] = pb;
            }
        }
    }

    fn solve_cone_limits(&mut self, upright_factor: f32, back_speed: f32, hard_pass: bool) {
        // When the character flips upside-down (`upright_factor` drops), keep skirt cone limits
        // tight (ZERO +16° outward umbrella relaxation!) so the cloak stays sleekly tucked along
        // the somersaulting/backflipping legs instead of ballooning into an inverted mushroom cap!
        let front_back_cone_rad = if back_speed > 1.2 && upright_factor > 0.55 {
            ((back_speed - 1.2) / 4.0).clamp(0.0, 1.0) * 14.0_f32.to_radians()
        } else {
            0.0_f32
        };
        let compliance = if hard_pass { 1.0 } else { 0.72 };

        for chain in &mut self.chains {
            let mut parent_world_rot = chain.parent_node.map_or(Quat::IDENTITY, |p| self.scratch_rot[p]);
            let parent_scale = chain.parent_node.map_or(1.0, |p| self.scratch_scale[p]);
            let extra_cone_rad = if chain.kind == ClothChainKind::FrontApron {
                front_back_cone_rad
            } else {
                0.0_f32
            };
            let is_skirt = chain.kind.is_skirt() || chain.kind.is_cape();

            for i in 0..chain.links.len() {
                let link = &chain.links[i];
                let pa = chain.pos[i];
                let pb = chain.pos[i + 1];
                let seg = pb - pa;
                let seg_len = seg.length();
                if seg_len < 1e-6 {
                    parent_world_rot = (parent_world_rot * link.rest_local_rot).normalize();
                    continue;
                }
                let cur_dir = seg / seg_len;
                let raw_ref_dir = (parent_world_rot * link.rest_dir_in_parent).normalize_or_zero();
                // For the top waist/hip link (`i == 0`) of an upright skirt, measure its cone limit
                // against the gravity-blended `rest_world` segment direction instead of raw pelvis-pitched
                // `rest_dir_in_parent` (which tilts +28 deg backward during forward-leaning sprints!).
                let ref_dir = if i == 0 && chain.kind.is_skirt() && upright_factor > 0.55 {
                    let rest_seg = (chain.rest_world[1] - chain.rest_world[0]).normalize_or_zero();
                    if rest_seg.length_squared() > 1e-6 {
                        rest_seg
                    } else {
                        raw_ref_dir
                    }
                } else {
                    raw_ref_dir
                };
                if ref_dir.length_squared() < 1e-6 {
                    parent_world_rot = (parent_world_rot * link.rest_local_rot).normalize();
                    continue;
                }

                let (cos_limit, sin_limit) = if is_skirt && extra_cone_rad > 1e-4 {
                    let base_rad = link.cos_max_cone.clamp(-1.0, 1.0).acos();
                    let eff_rad = (base_rad + extra_cone_rad).min(64.0_f32.to_radians());
                    (eff_rad.cos(), eff_rad.sin())
                } else {
                    (link.cos_max_cone, link.sin_max_cone)
                };

                let cos_ang = cur_dir.dot(ref_dir).clamp(-1.0, 1.0);
                let final_dir = if cos_ang < cos_limit {
                    let perp = cur_dir - ref_dir * cos_ang;
                    let tangent = if perp.length_squared() > 1e-8 {
                        perp.normalize()
                    } else {
                        any_orthogonal(ref_dir)
                    };
                    let target_dir = (ref_dir * cos_limit + tangent * sin_limit).normalize();
                    let blended = cur_dir.lerp(target_dir, compliance).normalize_or_zero();
                    let clamped = if blended.length_squared() > 1e-4 { blended } else { target_dir };
                    chain.pos[i + 1] = pa + clamped * (link.seg_len * parent_scale);
                    clamped
                } else {
                    cur_dir
                };

                let swing_from = if raw_ref_dir.length_squared() > 1e-6 { raw_ref_dir } else { ref_dir };
                let swing = safe_rotation_arc(swing_from, final_dir);
                parent_world_rot = (swing * parent_world_rot * link.rest_local_rot).normalize();
            }
        }
    }

    /// Hard per-link anti-inversion constraint when UPRIGHT (`torso_up.z > 0.55`): prevents landing
    /// inertia from flipping heavy wool skirt links upward into bat-wing paddles.
    /// During tilted/inverted aerial flips (`torso_up.z <= 0.55`), NEVER shove skirt links downward
    /// (which creates a dead hanging curtain on `backflip f51` or crushes upside-down cloth outward
    /// into a bat-wing mushroom on `somersault f15`!) — instead smoothly tuck skirt particles along
    /// the live leg-aligned `rest_world` vector so the robe hugs the tucked flip cleanly!
    fn solve_anti_inversion(&mut self, torso_up: Vec3, _upright_factor: f32, has_force_impulse: bool, actor_rot: Quat) {
        if has_force_impulse {
            return;
        }
        if torso_up.z > 0.55 {
            let upright_blend = ((torso_up.z - 0.55) / 0.45).clamp(0.0, 1.0);
            for chain in &mut self.chains {
                if !chain.kind.is_skirt() {
                    continue;
                }
                let out_xy = (actor_rot * chain.kind.model_outward_dir()).truncate().normalize_or_zero();
                // Per-link monotonic non-inversion: every distal skirt link stays strictly at or below
                // its parent link (allows dramatic athletic flare, ZERO vertical bat-wings!).
                let min_drop = 0.035 * upright_blend + 0.014 * (1.0 - upright_blend);
                for k in 1..chain.pos.len() {
                    let parent_z = chain.pos[k - 1].z;
                    let max_z = parent_z - min_drop;
                    if chain.pos[k].z > max_z {
                        let excess = chain.pos[k].z - max_z;
                        chain.pos[k].z = max_z;
                        if out_xy.length_squared() > 1e-4 {
                            chain.pos[k].x += out_xy.x * (excess * 0.30).min(0.07);
                            chain.pos[k].y += out_xy.y * (excess * 0.30).min(0.07);
                        }
                        if chain.vel[k].z > 0.0 {
                            chain.vel[k].z = 0.0;
                        }
                    }
                }
            }
        } else {
            // Tilted / horizontal / upside-down aerial flip (`torso_up.z <= 0.55`):
            // NEVER shove links straight down (which causes a vertical shower curtain on `backflip f51`)
            // and NEVER pancake-clamp Z to `anchor.z + 0.17` (which explodes all 4 panels outward into an
            // inverted mushroom saucer on `somersault f15`!).
            // During active rapid flips (`spin_flip_w > 0`), real centrifugal rotational acceleration
            // smoothly tucks skirt particles along `rest_world[k]` (eliminating ANY vertical curtain
            // droop on `backflip f51` while preserving sleek rotational trail!). During static inverted
            // floats (`spin_flip_w == 0`), gravity sweeps the hem freely while curbing lateral bat-wings.
            let flip_t = ((0.55 - torso_up.z) / 0.85).clamp(0.0, 1.0);
            let spin_flip_w = ((self.smoothed_flip_omega - 1.8) / 3.4).clamp(0.0, 1.0);
            let actor_right = (actor_rot * Vec3::X).normalize_or_zero();
            for chain in &mut self.chains {
                if !chain.kind.is_skirt() {
                    continue;
                }
                let n = chain.pos.len().saturating_sub(1).max(1) as f32;
                let anchor = chain.pos[0];
                if spin_flip_w > 0.05 {
                    let spin_tuck = (0.095 * spin_flip_w).clamp(0.0, 0.12);
                    for k in 1..chain.pos.len() {
                        chain.pos[k] = chain.pos[k].lerp(chain.rest_world[k], spin_tuck);
                    }
                }
                // Keep side panels (`LeftSkirt`, `RightSkirt`) sleek along the thighs instead of
                // flaring sideways like bat-wings, while leaving `BackCenter` free to stream under gravity.
                if matches!(chain.kind, ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt | ClothChainKind::FrontApron) {
                    let sign = match chain.kind {
                        ClothChainKind::LeftSkirt => -1.0_f32,
                        ClothChainKind::RightSkirt => 1.0_f32,
                        _ => 0.0_f32,
                    };
                    for k in 1..chain.pos.len() {
                        let depth = (k as f32) / n;
                        let rel = chain.pos[k] - anchor;
                        if sign.abs() > 0.5 {
                            let lateral = rel.dot(actor_right) * sign;
                            let max_lat = 0.10 + 0.12 * depth;
                            if lateral > max_lat {
                                chain.pos[k] -= actor_right * (sign * (lateral - max_lat) * (0.28 * flip_t));
                            }
                        } else {
                            // FrontApron: softly damp excessive outward bloom without locking Z.
                            let rest_rel = chain.rest_world[k] - anchor;
                            let excess = rel - rest_rel;
                            let excess_len = excess.length();
                            let max_ex = 0.20 + 0.22 * depth;
                            if excess_len > max_ex {
                                chain.pos[k] -= excess * (((excess_len - max_ex) / excess_len) * (0.22 * flip_t));
                            }
                        }
                    }
                }
            }
        }
    }

    fn solve_floor_clamp(&mut self, ground_z: f32) {
        if !ground_z.is_finite() {
            return;
        }
        for chain in &mut self.chains {
            let clearance = if chain.kind.is_sleeve() {
                SLEEVE_FLOOR_CLEARANCE_M
            } else {
                SKIRT_FLOOR_CLEARANCE_M
            };
            let min_z = ground_z + clearance;
            for k in 1..chain.pos.len() {
                if chain.pos[k].z < min_z {
                    chain.pos[k].z = min_z;
                }
            }
        }
    }

    fn write_pose_rotations(&self, local: &mut [(Vec3, Quat)]) {
        for chain in &self.chains {
            let mut parent_world_rot = chain.parent_node.map_or(Quat::IDENTITY, |p| self.scratch_rot[p]);

            for (i, link) in chain.links.iter().enumerate() {
                let seg = chain.pos[i + 1] - chain.pos[i];
                let new_local_rot = if seg.length_squared() > 1e-8 {
                    let world_dir = seg.normalize();
                    let target_in_parent = (parent_world_rot.conjugate() * world_dir).normalize_or_zero();
                    let swing = safe_rotation_arc(link.rest_dir_in_parent, target_in_parent);
                    (swing * link.rest_local_rot).normalize()
                } else {
                    link.rest_local_rot
                };

                local[link.node_idx].1 = new_local_rot;
                // Keep child link local positions strictly at rest offsets so cloth never stretches.
                if i >= 1 {
                    local[link.node_idx].0 = link.rest_local_pos;
                }
                parent_world_rot = (parent_world_rot * new_local_rot).normalize();
            }
        }
    }
}

/// Discovers one cloth bone chain on `model` and builds its rest-axis & tuning parameters.
fn discover_chain(
    model: &Model,
    rest: &AnimPose,
    kind: ClothChainKind,
    names: &[&str],
) -> Option<ClothChain> {
    let mut node_indices = Vec::with_capacity(names.len());
    for (idx, &name) in names.iter().enumerate() {
        let Some(node_idx) = model.find(name) else {
            break;
        };
        if idx > 0 {
            let expected_parent = node_indices[idx - 1];
            if model.nodes[node_idx].parent != Some(expected_parent) {
                break;
            }
        }
        node_indices.push(node_idx);
    }

    // Need at least 2 linked bones to infer the exact distal axis directly from child rest offset.
    if node_indices.len() < 2 {
        return None;
    }

    let parent_node = model.nodes[node_indices[0]].parent;
    let n = node_indices.len();
    let mut links = Vec::with_capacity(n);

    for i in 0..n {
        let node_idx = node_indices[i];
        let (rest_local_pos, rest_local_rot) = rest.local[node_idx];

        let (rest_dir_local, seg_len) = if i + 1 < n {
            let child_lpos = rest.local[node_indices[i + 1]].0;
            let len = child_lpos.length();
            if len < 1e-4 {
                return None;
            }
            (child_lpos / len, len)
        } else {
            // Leaf bone: continue smoothly along the previous bone's distal direction transformed
            // into this leaf bone's local frame (handles both -Y and inverted +Y rSleeve automatically!).
            let prev_link: &ClothLink = &links[i - 1];
            let leaf_dir = (rest_local_rot.conjugate() * prev_link.rest_dir_local).normalize_or_zero();
            let dir = if leaf_dir.length_squared() > 1e-4 { leaf_dir } else { prev_link.rest_dir_local };
            // On 4+ link Tier-3 robes (`mRobe4_g` already sits at ankle height Z~0.133m!), use a compact
            // 0.052m hem leaf so resting p[4] sits cleanly above `SKIRT_FLOOR_CLEARANCE_M` (0.055m) and
            // NEVER prematurely floor-pools sideways into a curled sickle tip during flat running!
            let (ratio, min_leaf) = if kind.is_rear_skirt_panel() && n >= 4 {
                (0.22, 0.052)
            } else if kind == ClothChainKind::FrontApron && n >= 4 {
                (0.45, 0.055)
            } else {
                (kind.leaf_length_ratio(), 0.08)
            };
            let leaf_len = (prev_link.seg_len * ratio).max(min_leaf);
            (dir, leaf_len)
        };

        let rest_dir_in_parent = (rest_local_rot * rest_dir_local).normalize_or_zero();
        let (cone_deg, spring_k, drag_lin, drag_quad, sail_factor) = link_tuning(kind, i, n);
        let cone_rad = cone_deg.to_radians();

        links.push(ClothLink {
            node_idx,
            rest_local_pos,
            rest_local_rot,
            rest_dir_local,
            rest_dir_in_parent,
            seg_len,
            cos_max_cone: cone_rad.cos(),
            sin_max_cone: cone_rad.sin(),
            spring_k,
            drag_lin,
            drag_quad,
            sail_factor,
        });
    }

    let p_count = n + 1;
    Some(ClothChain {
        kind,
        parent_node,
        links,
        pos: vec![Vec3::ZERO; p_count],
        vel: vec![Vec3::ZERO; p_count],
        prev_pos: vec![Vec3::ZERO; p_count],
        rest_world: vec![Vec3::ZERO; p_count],
    })
}

/// Graded per-link cloth parameters: `(cone_deg, spring_k, drag_lin, drag_quad, sail_factor)`.
///
/// Upper hip links stay structured and poised while lower hem links billow generously in a
/// flowing Star Wars C-curve with liquid secondary follow-through.
fn link_tuning(kind: ClothChainKind, link_idx: usize, link_count: usize) -> (f32, f32, f32, f32, f32) {
    let is_top = link_idx == 0;
    let is_hem = link_idx + 1 >= link_count;
    let t = (link_idx as f32) / (link_count.saturating_sub(1).max(1) as f32);
    match kind {
        ClothChainKind::BackCenter | ClothChainKind::LeftSkirt | ClothChainKind::RightSkirt => {
            // Preserve the exact same cumulative Star Wars C-curve across 4-5 link Tier-3 robes
            // (prevents 4th hem bone from over-whipping on sharp sprint turns; 1.0x on 3-link stock).
            let cone_scale = if link_count >= 4 {
                (3.0 / (link_count as f32)).sqrt()
            } else {
                1.0
            };
            if is_top {
                // Keep hip/waist link tailored and structured so running never forms a horizontal
                // tabletop shelf off the lower back!
                (24.0, 13.0, 1.60, 0.20, 0.25)
            } else if is_hem {
                (66.0 * cone_scale, 2.3, 1.45, 0.48, 1.38)
            } else {
                // Smooth concave Star Wars C-curve grading across intermediate links.
                let cone = (48.0 + 13.0 * t) * cone_scale;
                let spring = 4.6 - 2.3 * t;
                let drag_l = 1.70 - 0.25 * t;
                let drag_q = 0.38 + 0.10 * t;
                let sail = 0.85 + 0.50 * t;
                (cone, spring, drag_l, drag_q, sail)
            }
        }
        ClothChainKind::FrontApron => {
            // Front tabard drapes gracefully over striding thighs without kicking horizontal at 90 deg.
            let cone_scale = if link_count >= 4 {
                (3.0 / (link_count as f32)).sqrt()
            } else {
                1.0
            };
            if is_top {
                (34.0 * cone_scale, 15.0, 2.2, 0.34, 0.68)
            } else if is_hem {
                (46.0 * cone_scale, 6.0, 1.65, 0.40, 1.00)
            } else {
                (
                    (38.0 + 6.0 * t) * cone_scale,
                    11.5 - 5.0 * t,
                    2.05 - 0.40 * t,
                    0.35 + 0.04 * t,
                    0.78 + 0.22 * t,
                )
            }
        }
        ClothChainKind::LeftSleeve | ClothChainKind::RightSleeve => {
            if is_top {
                (62.0, 5.5, 2.3, 0.45, 0.90)
            } else {
                (68.0, 2.2, 1.8, 0.50, 1.15)
            }
        }
        ClothChainKind::Cape => {
            if is_top {
                (54.0, 9.0, 2.0, 0.34, 0.80)
            } else if is_hem {
                (70.0, 1.8, 1.25, 0.45, 1.35)
            } else {
                (58.0 + 10.0 * t, 7.2 - 5.0 * t, 1.85 - 0.55 * t, 0.36 + 0.08 * t, 0.90 + 0.40 * t)
            }
        }
        ClothChainKind::LeftLekku | ClothChainKind::RightLekku => {
            if is_top {
                (32.0, 18.0, 3.2, 0.45, 0.55)
            } else if is_hem {
                (44.0, 8.0, 2.4, 0.50, 0.75)
            } else {
                (34.0 + 8.0 * t, 15.0 - 6.0 * t, 3.0 - 0.5 * t, 0.46 + 0.04 * t, 0.60 + 0.12 * t)
            }
        }
        ClothChainKind::Tendril => {
            if is_top {
                (40.0, 16.0, 3.0, 0.40, 0.60)
            } else {
                (50.0, 9.5, 2.5, 0.45, 0.75)
            }
        }
    }
}

/// Evaluates rest-pose model-space position of particle `p_idx` on `chain` for cohesion distances.
fn rest_particle_pos(chain: &ClothChain, p_idx: usize, rest_world: &[glam::Mat4]) -> Vec3 {
    if p_idx < chain.links.len() {
        let node_idx = chain.links[p_idx].node_idx;
        rest_world[node_idx].w_axis.truncate()
    } else {
        let last = chain.links.last().expect("cloth chain has >= 2 links");
        let m = rest_world[last.node_idx];
        m.transform_point3(last.rest_dir_local * last.seg_len)
    }
}

/// Computes the outward displacement pushing `p` outside capsule `[a, b]` of `radius`, or `None` if clear.
#[inline]
fn capsule_penetration_push(p: Vec3, a: Vec3, b: Vec3, radius: f32, fallback_out: Vec3) -> Option<Vec3> {
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    let t = if ab_len_sq > 1e-8 { ((p - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0) } else { 0.0 };
    let closest = a + ab * t;
    let delta = p - closest;
    let dist_sq = delta.length_squared();
    if dist_sq >= radius * radius {
        return None;
    }
    let dist = dist_sq.sqrt();
    let dir = if dist > 1e-5 {
        delta / dist
    } else if fallback_out.length_squared() > 1e-4 {
        fallback_out
    } else {
        Vec3::Y
    };
    Some(dir * (radius - dist))
}

/// Purely backward (`-actor_fwd`) penetration push for wide rear robe spans (`k >= 2`) so a
/// back-swinging runner's knee/calf/boot pushes the lower rear robe cleanly behind the leg without
/// ever deflecting `mRobe` sideways off the centerline.
#[inline]
fn rear_span_clearance_push(p: Vec3, a: Vec3, b: Vec3, radius: f32, actor_fwd: Vec3) -> Option<Vec3> {
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    let t = if ab_len_sq > 1e-8 {
        ((p - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let closest = a + ab * t;
    let delta = p - closest;
    if delta.length_squared() >= radius * radius {
        return None;
    }
    let fwd_h = Vec3::new(actor_fwd.x, actor_fwd.y, 0.0).normalize_or_zero();
    if fwd_h.length_squared() < 1e-4 {
        return None;
    }
    let back_dir = -fwd_h;
    let cur_back = delta.dot(back_dir);
    // Only push panels that are actually near/behind the leg, not far out in front.
    if cur_back < -radius * 0.70 {
        return None;
    }
    let perp = delta - back_dir * cur_back;
    let rem_sq = (radius * radius - perp.length_squared()).max(0.0);
    let need_back = rem_sq.sqrt();
    let push_mag = (need_back - cur_back).max(0.0);
    (push_mag > 1e-5).then_some(back_dir * push_mag)
}

/// Keeps frontal/rear cloth panels from slipping behind legs under extreme acrobatics.
#[inline]
fn bias_panel_push(kind: ClothChainKind, push: Vec3, actor_fwd: Vec3, actor_right: Vec3) -> Vec3 {
    let mag = push.length();
    if mag < 1e-6 {
        return push;
    }
    let n = push / mag;
    let biased = match kind {
        ClothChainKind::FrontApron if n.dot(actor_fwd) < -0.15 => (n + actor_fwd * 0.80).normalize_or_zero(),
        ClothChainKind::BackCenter | ClothChainKind::Cape if n.dot(actor_fwd) > 0.15 => {
            (n - actor_fwd * 0.80).normalize_or_zero()
        }
        ClothChainKind::LeftSkirt if n.dot(actor_right) > 0.20 => (n - actor_right * 0.78).normalize_or_zero(),
        ClothChainKind::RightSkirt if n.dot(actor_right) < -0.20 => (n + actor_right * 0.78).normalize_or_zero(),
        _ => n,
    };
    if biased.length_squared() > 1e-4 { biased * mag } else { push }
}

/// Shortest-arc quaternion rotating unit vector `from` onto unit vector `to`, safe for degenerate inputs.
#[inline]
fn safe_rotation_arc(from: Vec3, to: Vec3) -> Quat {
    let f = from.normalize_or_zero();
    let t = to.normalize_or_zero();
    if f.length_squared() < 1e-6 || t.length_squared() < 1e-6 {
        return Quat::IDENTITY;
    }
    let dot = f.dot(t).clamp(-1.0, 1.0);
    if dot > 0.999_999 {
        Quat::IDENTITY
    } else if dot < -0.999_999 {
        Quat::from_axis_angle(any_orthogonal(f), std::f32::consts::PI)
    } else {
        Quat::from_rotation_arc(f, t).normalize()
    }
}

/// Returns a deterministic unit vector orthogonal to unit vector `v`.
#[inline]
fn any_orthogonal(v: Vec3) -> Vec3 {
    let ref_axis = if v.x.abs() < 0.8 { Vec3::X } else { Vec3::Y };
    v.cross(ref_axis).normalize_or_zero()
}

/// Wraps angle `a` into `(-PI, PI]`.
#[inline]
fn wrap_angle_pi(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Game, Node};

    fn make_node(name: &str, parent: Option<usize>, pos: [f32; 3], orient_wxyz: [f32; 4]) -> Node {
        Node {
            flags: 1,
            supernode: 0,
            name_index: 0,
            name: name.to_string(),
            parent,
            children: Vec::new(),
            position: pos,
            orientation: orient_wxyz,
            controllers: Vec::new(),
            part: tsl_formats::mdl::Part::None,
        }
    }

    fn quat_to_wxyz(q: Quat) -> [f32; 4] {
        [q.w, q.x, q.y, q.z]
    }

    /// Builds a realistic synthetic `PMBIM`-accurate Jedi Robe model with all 15 cloth bones
    /// (including `rSleeve2_g`'s inverted `+Y` child offset!) and all leg/torso collider bones.
    fn build_pmbim_like_model() -> Model {
        let mut nodes: Vec<Node> = Vec::new();
        let mut add = |name: &str, parent: Option<usize>, pos: [f32; 3], q: [f32; 4]| -> usize {
            let idx = nodes.len();
            nodes.push(make_node(name, parent, pos, q));
            if let Some(p) = parent {
                nodes[p].children.push(idx);
            }
            idx
        };

        let root = add("rootdummy", None, [0.0, 0.0, 1.126], [1.0, 0.0, 0.0, 0.0]);
        let pelvis = add("pelvis_g", Some(root), [0.004, -0.047, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let torso = add("torso_g", Some(root), [0.0, -0.039, 0.013], [1.0, 0.0, 0.0, 0.0]);
        let torso_upr = add("torsoUpr_g", Some(torso), [0.0, -0.019, 0.105], [1.0, 0.0, 0.0, 0.0]);

        // Legs (exact PMBIM world coordinates)
        let lthigh = add("lthigh_g", Some(pelvis), [-0.108, 0.033, -0.144], [1.0, 0.0, 0.0, 0.0]);
        let lshin = add("lshin_g", Some(lthigh), [-0.068, -0.021, -0.447], [1.0, 0.0, 0.0, 0.0]);
        let _lfoot = add("lfoot_g", Some(lshin), [-0.028, -0.053, -0.392], [1.0, 0.0, 0.0, 0.0]);

        let rthigh = add("rthigh_g", Some(pelvis), [0.100, 0.033, -0.144], [1.0, 0.0, 0.0, 0.0]);
        let rshin = add("rshin_g", Some(rthigh), [0.073, -0.023, -0.447], [1.0, 0.0, 0.0, 0.0]);
        let _rfoot = add("rfoot_g", Some(rshin), [0.030, -0.053, -0.391], [1.0, 0.0, 0.0, 0.0]);

        // Forearms
        let lforearm = add("Lforearm_g", Some(torso_upr), [-0.347, 0.026, -0.017], [1.0, 0.0, 0.0, 0.0]);
        let rforearm = add("Rforearm_g", Some(torso_upr), [0.345, 0.025, -0.022], [1.0, 0.0, 0.0, 0.0]);

        // 1. Front apron: fRobe1_g -> fRobe2_g (child along -Y, local +Y maps to world +Z via +90 deg X)
        let q_down_neg_y = quat_to_wxyz(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        let frobe1 = add("fRobe1_g", Some(pelvis), [-0.004, 0.143, -0.086], q_down_neg_y);
        let _frobe2 = add("fRobe2_g", Some(frobe1), [0.0, -0.149, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 2. Center-back cloak tail: mRobe1_g -> mRobe2_g -> mRobe3_g (child along -Y)
        let mrobe1 = add("mRobe1_g", Some(torso), [0.0, -0.101, 0.031], q_down_neg_y);
        let mrobe2 = add("mRobe2_g", Some(mrobe1), [0.0, -0.347, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _mrobe3 = add("mRobe3_g", Some(mrobe2), [0.0, -0.363, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 3. Left skirt panel: lRobe1_g -> lRobe2_g -> lRobe3_g
        let lrobe1 = add("lRobe1_g", Some(torso), [-0.180, -0.021, 0.011], q_down_neg_y);
        let lrobe2 = add("lRobe2_g", Some(lrobe1), [0.0, -0.335, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _lrobe3 = add("lRobe3_g", Some(lrobe2), [0.0, -0.338, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 4. Right skirt panel: rRobe1_g -> rRobe2_g -> rRobe3_g
        let rrobe1 = add("rRobe1_g", Some(torso), [0.170, -0.031, 0.021], q_down_neg_y);
        let rrobe2 = add("rRobe2_g", Some(rrobe1), [0.0, -0.354, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _rrobe3 = add("rRobe3_g", Some(rrobe2), [0.0, -0.348, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 5. Left wide sleeve: lSleeve1_g -> lSleeve2_g (child along -Y)
        let lsleeve1 = add("lSleeve1_g", Some(lforearm), [-0.053, -0.008, -0.047], q_down_neg_y);
        let _lsleeve2 = add("lSleeve2_g", Some(lsleeve1), [-0.001, -0.195, -0.004], [1.0, 0.0, 0.0, 0.0]);

        // 6. Right wide sleeve: rSleeve1_g -> rSleeve2_g (INVERTED +Y local axis, just like real PMBIM!)
        let q_down_pos_y = quat_to_wxyz(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
        let rsleeve1 = add("rSleeve1_g", Some(rforearm), [0.065, -0.007, -0.042], q_down_pos_y);
        let _rsleeve2 = add("rSleeve2_g", Some(rsleeve1), [0.001, 0.195, 0.004], [1.0, 0.0, 0.0, 0.0]);

        let names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
        Model {
            game: Game::Kotor2,
            function_pointers: [0, 0],
            name: "pmbim_test".to_string(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            supermodel: Some("s_female02".to_string()),
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.06,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names,
            nodes,
            animations: Vec::new(),
        }
    }

    fn build_unrobed_model() -> Model {
        let mut nodes = Vec::new();
        nodes.push(make_node("rootdummy", None, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0]));
        nodes.push(make_node("torso_g", Some(0), [0.0, 0.0, 0.1], [1.0, 0.0, 0.0, 0.0]));
        nodes[0].children.push(1);
        let names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
        Model {
            game: Game::Kotor2,
            function_pointers: [0, 0],
            name: "c_droid_test".to_string(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            supermodel: None,
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.0,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names,
            nodes,
            animations: Vec::new(),
        }
    }

    #[test]
    fn auto_discovers_all_six_chains_15_bones_and_inverted_rsleeve_axis() {
        let model = build_pmbim_like_model();
        let sim = RobeClothSim::from_model(&model);
        assert!(!sim.is_empty());
        assert_eq!(sim.chain_count(), 6);
        assert_eq!(sim.bone_count(), 15);
        assert!(sim.has_chain(ClothChainKind::FrontApron));
        assert!(sim.has_chain(ClothChainKind::BackCenter));
        assert!(sim.has_chain(ClothChainKind::LeftSkirt));
        assert!(sim.has_chain(ClothChainKind::RightSkirt));
        assert!(sim.has_chain(ClothChainKind::LeftSleeve));
        assert!(sim.has_chain(ClothChainKind::RightSleeve));

        // lSleeve points along -Y, while rSleeve automatically detects +Y!
        let l_dir0 = sim.chain_link_rest_dir_local(ClothChainKind::LeftSleeve, 0).unwrap();
        let l_dir1 = sim.chain_link_rest_dir_local(ClothChainKind::LeftSleeve, 1).unwrap();
        let r_dir0 = sim.chain_link_rest_dir_local(ClothChainKind::RightSleeve, 0).unwrap();
        let r_dir1 = sim.chain_link_rest_dir_local(ClothChainKind::RightSleeve, 1).unwrap();
        assert!(l_dir0.y < -0.99, "lSleeve1_g must derive -Y axis, got {l_dir0:?}");
        assert!(l_dir1.y < -0.99, "lSleeve2_g leaf must derive -Y axis, got {l_dir1:?}");
        assert!(r_dir0.y > 0.99, "rSleeve1_g must derive inverted +Y axis, got {r_dir0:?}");
        assert!(r_dir1.y > 0.99, "rSleeve2_g leaf must derive inverted +Y axis, got {r_dir1:?}");
    }

    #[test]
    fn unrobed_model_is_zero_cost_noop() {
        let model = build_unrobed_model();
        let mut sim = RobeClothSim::from_model(&model);
        assert!(sim.is_empty());
        assert_eq!(sim.chain_count(), 0);
        assert_eq!(sim.bone_count(), 0);

        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        sim.add_impulse(Vec3::new(10.0, 0.0, 5.0), 0.3);
        sim.add_radial_blast(20.0, 10.0, 0.3);
        sim.step(&model, &mut pose, Vec3::new(3.0, 4.0, 0.0), 0.5, 0.0, 1.0 / 60.0, false);
        assert_eq!(pose, rest);
    }

    #[test]
    fn sprint_velocity_trails_cloak_backward_and_settles_at_rest() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();

        let dt = 1.0 / 60.0;
        // Initialize standing at origin facing +Y (model_yaw = 0).
        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        let rest_hem = sim.chain_particles(ClothChainKind::BackCenter).unwrap()[3];
        let rest_root = sim.chain_particles(ClothChainKind::BackCenter).unwrap()[0];
        let rest_rel_y = rest_hem.y - rest_root.y;

        // Sprint briskly along +Y at 7.0 m/s for 0.6 s.
        let mut pos = Vec3::ZERO;
        for _ in 0..36 {
            pos.y += 7.0 * dt;
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }
        let sprint_p = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        let sprint_rel_y = sprint_p[3].y - sprint_p[0].y;
        assert!(
            sprint_rel_y < rest_rel_y - 0.28,
            "sprinting +Y must visibly trail rear cloak hem along -Y (rest={rest_rel_y:.3}, sprint={sprint_rel_y:.3})"
        );
        // Verify zero bone stretching on all links!
        for i in 0..3 {
            let actual = sprint_p[i + 1].distance(sprint_p[i]);
            let expected = sim.chains.iter().find(|c| c.kind == ClothChainKind::BackCenter).unwrap().links[i].seg_len;
            assert!((actual - expected).abs() < 1e-3, "segment {i} stretched: {actual} vs {expected}");
        }

        // Stop sprinting and settle for 1.8 s -> hem returns smoothly near rest!
        for _ in 0..108 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }
        let settled_p = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        let settled_rel_y = settled_p[3].y - settled_p[0].y;
        assert!(
            (settled_rel_y - rest_rel_y).abs() < 0.16,
            "hem must settle smoothly near rest drape after stopping (rest={rest_rel_y:.3}, settled={settled_rel_y:.3})"
        );
    }

    #[test]
    fn upside_down_vault_rotation_sweeps_cloak_under_gravity() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let root_idx = model.find("rootdummy").unwrap();
        let dt = 1.0 / 60.0;

        // Initialize airborne at z = 2.5 m.
        let air_pos = Vec3::new(0.0, 0.0, 2.5);
        sim.step(&model, &mut pose, air_pos, 0.0, 0.0, dt, false);

        // Flip character upside down (180 deg pitch around X on rootdummy) mid-Force-Jump Vault!
        let mut z = 2.5;
        for _ in 0..24 {
            z += 1.8 * dt;
            pose.reset_to(&rest);
            pose.local[root_idx].1 = Quat::from_rotation_x(std::f32::consts::PI);
            sim.step(&model, &mut pose, Vec3::new(0.0, 0.0, z), 0.0, 0.0, dt, false);
        }
        let p = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        // Even while torso is upside-down, gravity + upward ascent must pull the cloak downward
        // (far below the inverted rigid rest pose, which points straight up +Z!).
        let rigid_inverted_hem_z = sim.chains.iter().find(|c| c.kind == ClothChainKind::BackCenter).unwrap().rest_world[3].z;
        assert!(
            p[3].z < rigid_inverted_hem_z - 0.35,
            "gravity during inverted vault must sweep cloak down below inverted rest pose (hem_z={:.3}, rigid_inv_z={:.3})",
            p[3].z,
            rigid_inverted_hem_z
        );
    }

    #[test]
    fn rapid_backflip_centrifugal_tuck_prevents_hanging_curtain() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let root_idx = model.find("rootdummy").unwrap();
        let dt = 1.0 / 60.0;

        // Prime upright on ground, then launch a rapid 360° Ataru backflip (~11 rad/s)!
        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        // Step to the horizontal mid-backflip apex (~105° backward pitch, airborne at z ≈ 1.4 m).
        for step_i in 1..=11 {
            let pitch = (step_i as f32) * (105.0_f32.to_radians() / 11.0);
            let pos = Vec3::new(0.0, -0.11 * (step_i as f32), 0.13 * (step_i as f32));
            pose.reset_to(&rest);
            pose.local[root_idx].1 = Quat::from_rotation_x(pitch);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }
        let p = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        // When torso is horizontal at 105° backflip apex, the skirt must NOT hang straight down
        // vertically like a shower curtain (`hem_z << anchor_z - 0.45`); centrifugal spin wraps it
        // cleanly along the tucked legs (`hem_z >= anchor_z - 0.25`)!
        let drop_below_anchor = p[0].z - p[3].z;
        assert!(
            drop_below_anchor < 0.25,
            "rapid 360° backflip must centrifugally wrap cloak along legs instead of hanging straight down like a curtain (drop={drop_below_anchor:.3}m)"
        );
    }

    #[test]
    fn leg_capsule_collision_pushes_front_apron_outside_kicking_thigh() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let lthigh_idx = model.find("lthigh_g").unwrap();
        let rthigh_idx = model.find("rthigh_g").unwrap();
        let dt = 1.0 / 60.0;

        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        let rest_apron_y = sim.chain_particles(ClothChainKind::FrontApron).unwrap()[2].y;

        // Swing both thighs strongly forward (+55 deg kick right through where front apron hangs!)
        let kick = Quat::from_rotation_x(55.0_f32.to_radians());
        for _ in 0..20 {
            pose.reset_to(&rest);
            pose.local[lthigh_idx].1 = kick;
            pose.local[rthigh_idx].1 = kick;
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        }

        let apron_p = sim.chain_particles(ClothChainKind::FrontApron).unwrap();
        assert!(
            apron_p[2].y > rest_apron_y + 0.08,
            "advancing thighs must push front apron hem forward (rest_y={rest_apron_y:.3}, pushed_y={:.3})",
            apron_p[2].y
        );

        // Verify every free apron particle is strictly outside both thigh capsules!
        let l_a = sim.scratch_pos[lthigh_idx];
        let l_b = sim.scratch_pos[model.find("lshin_g").unwrap()];
        let r_a = sim.scratch_pos[rthigh_idx];
        let r_b = sim.scratch_pos[model.find("rshin_g").unwrap()];
        for k in 1..apron_p.len() {
            assert!(
                capsule_penetration_push(apron_p[k], l_a, l_b, 0.123, Vec3::Y).is_none(),
                "front apron particle {k} penetrated left thigh capsule!"
            );
            assert!(
                capsule_penetration_push(apron_p[k], r_a, r_b, 0.123, Vec3::Y).is_none(),
                "front apron particle {k} penetrated right thigh capsule!"
            );
        }
    }

    #[test]
    fn ground_floor_clamp_keeps_all_hem_particles_strictly_above_ground_z() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let root_idx = model.find("rootdummy").unwrap();
        let ground_z = 1.25;
        let dt = 1.0 / 60.0;

        // Deep crouch lowering pelvis by 0.55 m so rigid rest cloak would sink -0.45 m underground!
        for _ in 0..30 {
            pose.reset_to(&rest);
            pose.local[root_idx].0.z -= 0.55;
            sim.step(&model, &mut pose, Vec3::new(0.0, 0.0, ground_z), 0.0, ground_z, dt, false);
        }

        for kind in [
            ClothChainKind::FrontApron,
            ClothChainKind::BackCenter,
            ClothChainKind::LeftSkirt,
            ClothChainKind::RightSkirt,
        ] {
            let ps = sim.chain_particles(kind).unwrap();
            for (k, p) in ps.iter().enumerate().skip(1) {
                assert!(
                    p.z >= ground_z + SKIRT_FLOOR_CLEARANCE_M - 1e-4,
                    "{kind:?} particle {k} dipped below floor clearance: z={:.4}, min={:.4}",
                    p.z,
                    ground_z + SKIRT_FLOOR_CLEARANCE_M
                );
            }
        }
    }

    #[test]
    fn hitstop_freeze_preserves_particles_and_orientations_identically() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        sim.add_radial_blast(32.0, 12.0, 0.35);
        for _ in 0..8 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        }

        let frozen_particles: Vec<Vec<Vec3>> = sim.chains.iter().map(|c| c.pos.clone()).collect();
        let frozen_pose = pose.clone();

        // Step 10 frames with `freeze = true` -> particles & written bone orientations stay bit-identical!
        for _ in 0..10 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, true);
        }

        let after_particles: Vec<Vec<Vec3>> = sim.chains.iter().map(|c| c.pos.clone()).collect();
        assert_eq!(frozen_particles, after_particles, "hitstop freeze must not advance Verlet particles");
        assert_eq!(frozen_pose.local, pose.local, "hitstop freeze must re-apply exact frozen cloth rotations");
    }

    #[test]
    fn force_wave_radial_blast_flares_all_skirt_panels_outward() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        let rest_radii: Vec<f32> = [
            ClothChainKind::FrontApron,
            ClothChainKind::BackCenter,
            ClothChainKind::LeftSkirt,
            ClothChainKind::RightSkirt,
        ]
        .iter()
        .map(|&k| {
            let ps = sim.chain_particles(k).unwrap();
            ps.last().unwrap().truncate().length()
        })
        .collect();

        sim.add_radial_blast(36.0, 14.0, 0.40);
        for _ in 0..14 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        }

        for (idx, &kind) in [
            ClothChainKind::FrontApron,
            ClothChainKind::BackCenter,
            ClothChainKind::LeftSkirt,
            ClothChainKind::RightSkirt,
        ]
        .iter()
        .enumerate()
        {
            let blasted_r = sim.chain_particles(kind).unwrap().last().unwrap().truncate().length();
            assert!(
                blasted_r > rest_radii[idx] + 0.09,
                "Force Wave radial blast must flare {kind:?} outward (rest_r={:.3}, blast_r={:.3})",
                rest_radii[idx],
                blasted_r
            );
        }
    }

    fn redeemed_pack_dir() -> Option<std::path::PathBuf> {
        let raw = std::env::var("REDEMPTION_REDEEMED_PACK").ok()?;
        if raw.is_empty() {
            return None;
        }
        let p = std::path::PathBuf::from(raw);
        Some(if p.is_file() { p.parent()?.to_path_buf() } else { p })
    }

    fn test_body_mdl_paths(stem: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        let dir = std::env::var("REDEMPTION_REF_MODELS")
            .ok()
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| redeemed_pack_dir().map(|d| d.join("ref_models")))?;
        Some((dir.join(format!("{stem}.mdl")), dir.join(format!("{stem}.mdx"))))
    }

    fn test_super_mdl_paths() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        let dir = redeemed_pack_dir()?;
        Some((dir.join("s_redeemed_combat.mdl"), dir.join("s_redeemed_combat.mdx")))
    }

    #[test]
    fn real_pmbim_mdl_discovers_all_15_bones_and_runs_cleanly_if_present() {
        let Some((mdl_path, mdx_path)) = test_body_mdl_paths("pmbim") else {
            return;
        };
        let (Ok(mdl_bytes), Ok(mdx_bytes)) = (std::fs::read(&mdl_path), std::fs::read(&mdx_path)) else {
            return;
        };
        let model = Model::parse(&mdl_bytes, &mdx_bytes).expect("parse pmbim.mdl");
        let mut sim = RobeClothSim::from_model(&model);
        assert_eq!(sim.chain_count(), 6);
        assert_eq!(sim.bone_count(), 15);
        assert!(sim.chain_link_rest_dir_local(ClothChainKind::LeftSleeve, 0).unwrap().y < -0.99);
        assert!(sim.chain_link_rest_dir_local(ClothChainKind::RightSleeve, 0).unwrap().y > 0.99);

        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;
        let mut pos = Vec3::ZERO;
        for _ in 0..45 {
            pos.y += 6.0 * dt;
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }
        // All written bone quaternions must be finite and unit-length.
        for (idx, &(_, q)) in pose.local.iter().enumerate() {
            assert!(q.is_finite() && (q.length() - 1.0).abs() < 1e-4, "node {idx} produced bad quat {q:?}");
        }
        // Verify bone segment lengths preserved to < 1 mm on real PMBIM.
        let p = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        let c = sim.chains.iter().find(|c| c.kind == ClothChainKind::BackCenter).unwrap();
        for i in 0..c.links.len() {
            let d = p[i + 1].distance(p[i]);
            assert!((d - c.links[i].seg_len).abs() < 1e-3, "PMBIM mRobe link {i} stretched: {d} vs {}", c.links[i].seg_len);
        }

        // Verify reconstructed FK bone world positions match solved Verlet particles to < 1 mm
        // across ALL 6 chains (including inverted +Y rSleeve2_g!) under non-zero world yaw!
        let yaw = 0.85f32;
        pose.reset_to(&rest);
        sim.add_radial_blast(28.0, 10.0, 0.30);
        for _ in 0..10 {
            pos += Vec3::new(3.5 * dt, 4.0 * dt, 0.0);
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, yaw, 0.0, dt, false);
        }
        let actor_mat = glam::Mat4::from_rotation_translation(Quat::from_rotation_z(yaw), pos);
        let fk_model = pose.world(&model);
        for chain in &sim.chains {
            for (i, link) in chain.links.iter().enumerate() {
                let fk_world = actor_mat.transform_point3(fk_model[link.node_idx].w_axis.truncate());
                let err = fk_world.distance(chain.pos[i]);
                assert!(
                    err < 1e-3,
                    "PMBIM {:?} link {i} FK world pos diverged from Verlet particle by {err:.5}m (fk={fk_world:?}, p={:?})",
                    chain.kind,
                    chain.pos[i]
                );
            }
        }

        // Also check real PFBIM (female Jedi robes with different rest angles!) if present.
        if let Some((pfbim_mdl, pfbim_mdx)) = test_body_mdl_paths("pfbim")
            && let (Ok(m_bytes), Ok(x_bytes)) = (std::fs::read(&pfbim_mdl), std::fs::read(&pfbim_mdx))
        {
            let f_model = Model::parse(&m_bytes, &x_bytes).expect("parse pfbim.mdl");
            let mut f_sim = RobeClothSim::from_model(&f_model);
            assert_eq!(f_sim.chain_count(), 6);
            assert_eq!(f_sim.bone_count(), 15);
            let f_rest = AnimPose::rest(&f_model);
            let mut f_pose = f_rest.clone();
            let mut f_pos = Vec3::ZERO;
            for _ in 0..20 {
                f_pos.x += 5.0 * dt;
                f_pose.reset_to(&f_rest);
                f_sim.step(&f_model, &mut f_pose, f_pos, -0.5, 0.0, dt, false);
            }
            let f_actor = glam::Mat4::from_rotation_translation(Quat::from_rotation_z(-0.5), f_pos);
            let f_fk = f_pose.world(&f_model);
            for chain in &f_sim.chains {
                for (i, link) in chain.links.iter().enumerate() {
                    let fk_world = f_actor.transform_point3(f_fk[link.node_idx].w_axis.truncate());
                    let err = fk_world.distance(chain.pos[i]);
                    assert!(err < 1e-3, "PFBIM {:?} link {i} FK mismatch: {err:.5}m", chain.kind);
                }
            }
        }
    }

    #[test]
    fn centrifugal_spin_whips_skirt_panels_radially_outward() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        let rest_r = sim.chain_particles(ClothChainKind::BackCenter).unwrap()[3].truncate().length();

        // Spin fast at 8.0 rad/s (like a Juyo/Ataru lightsaber spin!) for 0.45 s.
        let mut yaw = 0.0f32;
        for _ in 0..27 {
            yaw += 8.0 * dt;
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, Vec3::ZERO, yaw, 0.0, dt, false);
        }
        let spin_r = sim.chain_particles(ClothChainKind::BackCenter).unwrap()[3].truncate().length();
        assert!(
            spin_r > rest_r + 0.12,
            "rapid 360° spin must flare cloak hem radially outward (rest_r={rest_r:.3}, spin_r={spin_r:.3})"
        );
    }

    #[test]
    fn teleport_snap_prevents_cloth_stretching_on_large_position_jump() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        // Teleport 25 m away in one frame (respawn / area transition).
        let dest = Vec3::new(25.0, -12.0, 1.0);
        pose.reset_to(&rest);
        sim.step(&model, &mut pose, dest, 0.0, 1.0, dt, false);

        let p = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        assert!(
            p[3].distance(dest) < 2.0,
            "teleport > 2.5 m must snap cloth particles cleanly to new position (hem={:?}, dest={:?})",
            p[3],
            dest
        );
    }

    #[test]
    fn tier3_four_link_robes_cape_and_twilek_lekku_discover_and_simulate() {
        let mut nodes: Vec<Node> = Vec::new();
        let mut add = |name: &str, parent: Option<usize>, pos: [f32; 3], q: [f32; 4]| -> usize {
            let idx = nodes.len();
            nodes.push(make_node(name, parent, pos, q));
            if let Some(p) = parent {
                nodes[p].children.push(idx);
            }
            idx
        };

        let q_down_neg_y = quat_to_wxyz(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        let root = add("rootdummy", None, [0.0, 0.0, 1.126], [1.0, 0.0, 0.0, 0.0]);
        let pelvis = add("pelvis_g", Some(root), [0.0, -0.04, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let torso = add("torso_g", Some(root), [0.0, -0.04, 0.02], [1.0, 0.0, 0.0, 0.0]);
        let torso_upr = add("torsoUpr_g", Some(torso), [0.0, -0.02, 0.12], [1.0, 0.0, 0.0, 0.0]);
        let neck = add("necklwr_g", Some(torso_upr), [0.0, 0.0, 0.24], [1.0, 0.0, 0.0, 0.0]);
        let head = add("head_g", Some(neck), [0.0, 0.0, 0.09], [1.0, 0.0, 0.0, 0.0]);

        // 4-link Tier-3 robe chains (fRobe1..4_g, mRobe1..4_g)
        let f1 = add("fRobe1_g", Some(pelvis), [0.0, 0.14, -0.08], q_down_neg_y);
        let f2 = add("fRobe2_g", Some(f1), [0.0, -0.18, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let f3 = add("fRobe3_g", Some(f2), [0.0, -0.18, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _f4 = add("fRobe4_g", Some(f3), [0.0, -0.18, 0.0], [1.0, 0.0, 0.0, 0.0]);

        let m1 = add("mRobe1_g", Some(torso), [0.0, -0.11, 0.03], q_down_neg_y);
        let m2 = add("mRobe2_g", Some(m1), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let m3 = add("mRobe3_g", Some(m2), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _m4 = add("mRobe4_g", Some(m3), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 5-link Tier-3 shoulder cape (`cape1..5_g` on `torsoUpr_g`)
        let c1 = add("cape1_g", Some(torso_upr), [0.0, -0.12, 0.20], q_down_neg_y);
        let c2 = add("cape2_g", Some(c1), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let c3 = add("cape3_g", Some(c2), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let c4 = add("cape4_g", Some(c3), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _c5 = add("cape5_g", Some(c4), [0.0, -0.22, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 4-link Twi'lek head-tails (`lekkuL1..4_g`, `lekkuR1..4_g` on `head_g`)
        let ll1 = add("lekkuL1_g", Some(head), [-0.08, -0.09, 0.04], q_down_neg_y);
        let ll2 = add("lekkuL2_g", Some(ll1), [0.0, -0.14, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let ll3 = add("lekkuL3_g", Some(ll2), [0.0, -0.13, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _ll4 = add("lekkuL4_g", Some(ll3), [0.0, -0.12, 0.0], [1.0, 0.0, 0.0, 0.0]);

        let lr1 = add("lekkuR1_g", Some(head), [0.08, -0.09, 0.04], q_down_neg_y);
        let lr2 = add("lekkuR2_g", Some(lr1), [0.0, -0.14, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let lr3 = add("lekkuR3_g", Some(lr2), [0.0, -0.13, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _lr4 = add("lekkuR4_g", Some(lr3), [0.0, -0.12, 0.0], [1.0, 0.0, 0.0, 0.0]);

        // 3-link Quarren tendril (`tentacle1..3_g` on `head_g`)
        let t1 = add("tentacle1_g", Some(head), [0.0, 0.09, -0.03], q_down_neg_y);
        let t2 = add("tentacle2_g", Some(t1), [0.0, -0.07, 0.0], [1.0, 0.0, 0.0, 0.0]);
        let _t3 = add("tentacle3_g", Some(t2), [0.0, -0.06, 0.0], [1.0, 0.0, 0.0, 0.0]);

        let names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
        let model = Model {
            game: Game::Kotor2,
            function_pointers: [0, 0],
            name: "tier3_twilek_jedi".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            supermodel: Some("s_female02".into()),
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.0,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names,
            nodes,
            animations: Vec::new(),
        };

        let mut sim = RobeClothSim::from_model(&model);
        assert_eq!(sim.chain_count(), 6);
        assert_eq!(sim.chain_link_count(ClothChainKind::FrontApron), 4);
        assert_eq!(sim.chain_link_count(ClothChainKind::BackCenter), 4);
        assert_eq!(sim.chain_link_count(ClothChainKind::Cape), 5);
        assert_eq!(sim.chain_link_count(ClothChainKind::LeftLekku), 4);
        assert_eq!(sim.chain_link_count(ClothChainKind::RightLekku), 4);
        assert_eq!(sim.chain_link_count(ClothChainKind::Tendril), 3);
        assert_eq!(sim.bone_count(), 4 + 4 + 5 + 4 + 4 + 3);

        // Simulate a 0.6s sprint + turn and verify exact segment preservation & trailing motion!
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;
        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        let rest_m_pts = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        let rest_mrobe_rel_y = rest_m_pts[4].y - rest_m_pts[0].y;
        let rest_l_pts = sim.chain_particles(ClothChainKind::LeftLekku).unwrap();
        let rest_lekku_rel_y = rest_l_pts[4].y - rest_l_pts[0].y;

        let mut pos = Vec3::ZERO;
        for _ in 0..36 {
            pos.y += 6.5 * dt;
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }

        let m_pts = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        let l_pts = sim.chain_particles(ClothChainKind::LeftLekku).unwrap();
        assert!(
            (m_pts[4].y - m_pts[0].y) < (rest_mrobe_rel_y - 0.25),
            "4-link mRobe must trail cleanly behind sprint (rel_y={:.3}, rest_rel_y={:.3})",
            m_pts[4].y - m_pts[0].y,
            rest_mrobe_rel_y,
        );
        assert!(
            (l_pts[4].y - l_pts[0].y) < (rest_lekku_rel_y - 0.04),
            "4-link Twi'lek lekku must sway smoothly behind sprint (rel_y={:.3}, rest_rel_y={:.3})",
            l_pts[4].y - l_pts[0].y,
            rest_lekku_rel_y,
        );
        for chain in &sim.chains {
            for i in 0..chain.links.len() {
                let d = chain.pos[i + 1].distance(chain.pos[i]);
                assert!(
                    (d - chain.links[i].seg_len).abs() < 1e-3,
                    "{:?} link {i} stretched: {d:.4} vs {:.4}",
                    chain.kind,
                    chain.links[i].seg_len
                );
            }
        }
    }

    #[test]
    fn leg_capsule_segment_midpoints_and_side_panel_probes_prevent_lunge_clipping() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        // Warm up at rest.
        sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);

        // Swing left thigh/shin sharply forward and right leg backward into a deep lunge!
        let lthigh = model.find("lthigh_g").unwrap();
        let rthigh = model.find("rthigh_g").unwrap();
        for _ in 0..24 {
            pose.reset_to(&rest);
            pose.local[lthigh].1 = pose.local[lthigh].1 * Quat::from_rotation_x(58.0_f32.to_radians());
            pose.local[rthigh].1 = pose.local[rthigh].1 * Quat::from_rotation_x(-42.0_f32.to_radians());
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        }

        // Verify ALL skirt particles AND segment midpoints (`t = 0.5`) clear every leg capsule!
        for chain in &sim.chains {
            if !chain.kind.is_skirt() {
                continue;
            }
            for k in 1..chain.pos.len() {
                let pa = chain.pos[k - 1];
                let pb = chain.pos[k];
                for cap in &sim.scratch_capsules {
                    if !cap.is_leg {
                        continue;
                    }
                    for sample in [pb, pa.lerp(pb, 0.5)] {
                        let ab = cap.b - cap.a;
                        let t = ((sample - cap.a).dot(ab) / ab.length_squared().max(1e-8)).clamp(0.0, 1.0);
                        let dist = (sample - (cap.a + ab * t)).length();
                        assert!(
                            dist >= cap.radius - 0.025,
                            "{:?} link {k} clipped leg capsule (dist={dist:.4} < r={:.4})",
                            chain.kind,
                            cap.radius
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn standing_rest_robes_hang_plumb_without_front_or_back_bbl_shelf() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        for _ in 0..60 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        }

        for kind in [ClothChainKind::FrontApron, ClothChainKind::BackCenter] {
            let chain = sim.chains.iter().find(|c| c.kind == kind).expect("chain present");
            let rest_y1 = chain.rest_world[1].y;
            let live_y1 = chain.pos[1].y;
            let shelf_out = match kind {
                ClothChainKind::FrontApron => live_y1 - rest_y1,
                ClothChainKind::BackCenter => rest_y1 - live_y1,
                _ => 0.0,
            };
            assert!(
                shelf_out < 0.020,
                "{kind:?} link 1 flared outward into a hip shelf at rest: rest_y={rest_y1:.4}, live_y={live_y1:.4}, outward={shelf_out:.4} m"
            );
        }
    }

    #[test]
    fn standing_underneath_multi_level_bridge_keeps_robes_hanging_downward() {
        use crate::root_motion::{DEFAULT_MAX_STEP_UP_M, TriWalkmeshClamp};

        let wm = TriWalkmeshClamp::from_walkable_triangles(&[
            // Lower floor at z = 0.0
            [Vec3::new(-8.0, -8.0, 0.0), Vec3::new(8.0, -8.0, 0.0), Vec3::new(8.0, 8.0, 0.0)],
            [Vec3::new(-8.0, -8.0, 0.0), Vec3::new(8.0, 8.0, 0.0), Vec3::new(-8.0, 8.0, 0.0)],
            // Overhead bridge directly above at z = 4.0
            [Vec3::new(-2.0, -8.0, 4.0), Vec3::new(2.0, -8.0, 4.0), Vec3::new(2.0, 8.0, 4.0)],
            [Vec3::new(-2.0, -8.0, 4.0), Vec3::new(2.0, 8.0, 4.0), Vec3::new(-2.0, 8.0, 4.0)],
        ]);
        let player_pos = Vec3::new(0.0, 0.0, 0.0);
        let ground_z = wm
            .ground_height_near(player_pos.x, player_pos.y, player_pos.z, DEFAULT_MAX_STEP_UP_M)
            .unwrap_or(player_pos.z);
        assert!(ground_z.abs() < 1e-4, "must pick lower deck z=0.0, not overhead bridge z=4.0 (got {ground_z})");

        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;
        for _ in 0..30 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, player_pos, 0.0, ground_z, dt, false);
        }
        for kind in [
            ClothChainKind::FrontApron,
            ClothChainKind::BackCenter,
            ClothChainKind::LeftSkirt,
            ClothChainKind::RightSkirt,
        ] {
            let pts = sim.chain_particles(kind).expect("skirt chain");
            let anchor_z = pts[0].z;
            for (k, pt) in pts.iter().enumerate().skip(1) {
                assert!(
                    pt.z < anchor_z,
                    "{kind:?} link {k} inverted upward above waist under bridge (z={:.3} >= anchor_z={:.3})",
                    pt.z,
                    anchor_z
                );
            }
        }
    }

    #[test]
    fn real_pmbim_all_combat_stances_and_run_have_zero_back_shelf_and_clean_kicks() {
        let (Some((mdl_path, mdx_path)), Some((super_mdl, super_mdx))) =
            (test_body_mdl_paths("pmbim"), test_super_mdl_paths())
        else {
            return;
        };
        let (Ok(mb), Ok(xb), Ok(smb), Ok(sxb)) = (
            std::fs::read(&mdl_path),
            std::fs::read(&mdx_path),
            std::fs::read(&super_mdl),
            std::fs::read(&super_mdx),
        ) else {
            return;
        };

        let body = Model::parse(&mb, &xb).expect("parse pmbim.mdl");
        let super_m = Model::parse(&smb, &sxb).expect("parse s_redeemed_combat.mdl");
        let rest = AnimPose::rest(&body);
        let dt = 1.0 / 60.0;

        // 1. ALL 8 grounded combat stances (`g2r1..g2r7`, `rk_stance_unarmed`) MUST keep
        //    `side_kick_sweep == 0` and zero sharp triangular back-shelf on `lRobe1`/`rRobe1`/`mRobe1`!
        let stances = ["g2r1", "g2r2", "g2r3", "g2r4", "g2r5", "g2r6", "g2r7", "rk_stance_unarmed"];
        for clip_name in stances {
            let anim = super_m
                .animations
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(clip_name))
                .unwrap_or_else(|| panic!("missing stance clip {clip_name}"));
            let binding = crate::pose::ClipBinding::compile(&body, anim, body.animation_scale);
            let mut sim = RobeClothSim::from_model(&body);
            let mut pose = rest.clone();

            for frame in 0..45 {
                let t = (frame as f32 * dt) % anim.length.max(0.1);
                binding.evaluate_from_rest(&rest, anim, t, true, &mut pose);
                sim.step(&body, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
            }

            let l_sw = sim.leg_high_kick_sweep(
                sim.colliders.lthigh,
                sim.colliders.lshin,
                sim.colliders.lfoot,
                0.0,
                1.0,
            );
            let r_sw = sim.leg_high_kick_sweep(
                sim.colliders.rthigh,
                sim.colliders.rshin,
                sim.colliders.rfoot,
                0.0,
                1.0,
            );
            assert!(
                l_sw < 1e-4 && r_sw < 1e-4,
                "stance {clip_name} false-triggered side_kick_sweep (l={l_sw:.3}, r={r_sw:.3})"
            );

            // Check upper-hip skirt link-0 backward angle from vertical `-Z` in live torso frame:
            // previously `g2r5` spiked +36.2° and `g2r7` spiked +44.9° into a glaring back shelf!
            let (_, _, torso_yaw) = sim.measure_torso_frame(Vec3::ZERO, Quat::IDENTITY);
            let panel_rot = Quat::from_rotation_z(torso_yaw - std::f32::consts::FRAC_PI_2);
            let panel_back = -(panel_rot * Vec3::Y).normalize_or_zero();
            for kind in [ClothChainKind::LeftSkirt, ClothChainKind::RightSkirt, ClothChainKind::BackCenter] {
                let pts = sim.chain_particles(kind).expect("skirt chain");
                let seg = (pts[1] - pts[0]).normalize_or_zero();
                let back_deg = seg.dot(panel_back).atan2((-seg.z).max(1e-4)).to_degrees();
                assert!(
                    back_deg < 16.0,
                    "stance {clip_name} {kind:?} link-0 pitched {back_deg:.1}° backward into a back shelf!"
                );
            }
        }

        // 2. Running (`rk_run_saber`) MUST keep `side_kick_sweep == 0` across every frame
        //    and keep `mRobe` centered behind the hips (never swinging sideways off the legs!).
        let run_anim = super_m
            .animations
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("rk_run_saber"))
            .expect("rk_run_saber clip");
        let run_bind = crate::pose::ClipBinding::compile(&body, run_anim, body.animation_scale);
        let mut run_sim = RobeClothSim::from_model(&body);
        let mut run_pose = rest.clone();
        let mut run_pos = Vec3::ZERO;
        for frame in 0..60 {
            let t = (frame as f32 * dt) % run_anim.length.max(0.1);
            run_pos.y += 4.8 * dt;
            run_bind.evaluate_from_rest(&rest, run_anim, t, true, &mut run_pose);
            run_sim.step(&body, &mut run_pose, run_pos, 0.0, 0.0, dt, false);

            let l_sw = run_sim.leg_high_kick_sweep(
                run_sim.colliders.lthigh,
                run_sim.colliders.lshin,
                run_sim.colliders.lfoot,
                0.0,
                1.0,
            );
            let r_sw = run_sim.leg_high_kick_sweep(
                run_sim.colliders.rthigh,
                run_sim.colliders.rshin,
                run_sim.colliders.rfoot,
                0.0,
                1.0,
            );
            assert!(
                l_sw < 1e-4 && r_sw < 1e-4,
                "rk_run_saber frame {frame} false-triggered side_kick_sweep (l={l_sw:.3}, r={r_sw:.3})"
            );
            let m_pts = run_sim.chain_particles(ClothChainKind::BackCenter).unwrap();
            let lateral = (m_pts[3].x - m_pts[0].x).abs();
            assert!(
                lateral < 0.18,
                "rk_run_saber frame {frame} back robe swung sideways off body (|dx|={lateral:.3}m)"
            );
        }

        // 3. Genuine high kicks (`rk_roundhouse`) MUST still activate `leg_high_kick_sweep` cleanly!
        let kick_anim = super_m
            .animations
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("rk_roundhouse"))
            .expect("rk_roundhouse clip");
        let kick_bind = crate::pose::ClipBinding::compile(&body, kick_anim, body.animation_scale);
        let mut kick_sim = RobeClothSim::from_model(&body);
        let mut kick_pose = rest.clone();
        let mut max_sweep = 0.0_f32;
        for frame in 0..30 {
            let t = (frame as f32 / 30.0) * kick_anim.length;
            kick_bind.evaluate_from_rest(&rest, kick_anim, t, true, &mut kick_pose);
            kick_sim.step(&body, &mut kick_pose, Vec3::ZERO, 0.0, 0.0, 1.0 / 30.0, false);
            let l_sw = kick_sim.leg_high_kick_sweep(
                kick_sim.colliders.lthigh,
                kick_sim.colliders.lshin,
                kick_sim.colliders.lfoot,
                0.0,
                1.0,
            );
            let r_sw = kick_sim.leg_high_kick_sweep(
                kick_sim.colliders.rthigh,
                kick_sim.colliders.rshin,
                kick_sim.colliders.rfoot,
                0.0,
                1.0,
            );
            max_sweep = max_sweep.max(l_sw).max(r_sw);
        }
        assert!(
            max_sweep > 0.50,
            "genuine high kick rk_roundhouse must still trigger side_kick_sweep (max={max_sweep:.3})"
        );
    }

    #[test]
    fn rk_run_saber_zero_false_kick_and_no_back_shelf_across_wind_phases() {
        let (Some((mdl_path, mdx_path)), Some((super_mdl, super_mdx))) =
            (test_body_mdl_paths("pmbim"), test_super_mdl_paths())
        else {
            return;
        };
        let (Ok(mb), Ok(xb), Ok(smb), Ok(sxb)) = (
            std::fs::read(&mdl_path),
            std::fs::read(&mdx_path),
            std::fs::read(&super_mdl),
            std::fs::read(&super_mdx),
        ) else {
            return;
        };

        let body = Model::parse(&mb, &xb).expect("parse pmbim.mdl");
        let super_m = Model::parse(&smb, &sxb).expect("parse s_redeemed_combat.mdl");
        let run_anim = super_m
            .animations
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("rk_run_saber"))
            .expect("rk_run_saber clip");
        let run_bind = crate::pose::ClipBinding::compile(&body, run_anim, body.animation_scale);
        let rest = AnimPose::rest(&body);
        let torso_idx = body.find("torso_g").expect("torso_g");
        let dt = 1.0 / 60.0;

        // Sweep full 360° ambient breeze rotation so stationary zero-wind running never triggers
        // false thigh-capsule kick expansion or a >= 19° rear hip shelf on l/r/mRobe1.
        for phase_i in 0..8 {
            let mut sim = RobeClothSim::from_model(&body);
            sim.wind_clock_s = phase_i as f32 * 2.0;
            let mut pose = rest.clone();
            let mut max_shelf_deg = 0.0_f32;
            for step in 0..108 {
                let t = (step as f32 * dt) % run_anim.length.max(0.1);
                run_bind.evaluate_from_rest(&rest, run_anim, t, true, &mut pose);
                sim.step(&body, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);

                let (_, _, torso_yaw) = sim.measure_torso_frame(Vec3::ZERO, Quat::IDENTITY);
                let panel_fwd = (Quat::from_rotation_z(torso_yaw - std::f32::consts::FRAC_PI_2) * Vec3::Y)
                    .normalize_or_zero();
                let lk = sim.leg_capsule_kick_factor(
                    sim.colliders.lthigh,
                    sim.colliders.lshin,
                    sim.colliders.lfoot,
                    panel_fwd,
                    0.0,
                    1.0,
                );
                let rk = sim.leg_capsule_kick_factor(
                    sim.colliders.rthigh,
                    sim.colliders.rshin,
                    sim.colliders.rfoot,
                    panel_fwd,
                    0.0,
                    1.0,
                );
                assert!(
                    lk < 1e-3 && rk < 1e-3,
                    "rk_run_saber step {step} false-triggered leg_capsule_kick_factor (l={lk:.3}, r={rk:.3})"
                );

                if step < 60 {
                    continue;
                }
                let world = pose.world(&body);
                let x = world[torso_idx].x_axis.truncate().normalize_or_zero();
                let y = world[torso_idx].y_axis.truncate().normalize_or_zero();
                let z = world[torso_idx].z_axis.truncate().normalize_or_zero();
                let q_t = Quat::from_mat3(&glam::Mat3::from_cols(x, y, z)).normalize();
                let torso_fwd = (q_t * Vec3::Y).truncate().normalize_or_zero();
                for kind in [ClothChainKind::BackCenter, ClothChainKind::LeftSkirt, ClothChainKind::RightSkirt] {
                    let pts = sim.chain_particles(kind).expect("skirt chain");
                    let seg = (pts[1] - pts[0]).normalize_or_zero();
                    let back = seg.truncate().dot(-torso_fwd).max(0.0);
                    let shelf_deg = back.atan2((-seg.z).max(1e-4)).to_degrees();
                    max_shelf_deg = max_shelf_deg.max(shelf_deg);
                }
            }
            assert!(
                max_shelf_deg < 19.0,
                "rk_run_saber wind phase {:.1}s exceeded 19° cloth back-shelf cap: {:.1}°",
                phase_i as f32 * 2.0,
                max_shelf_deg
            );
        }
    }

    #[test]
    fn sprint_at_5_to_10_mps_forms_concave_c_curve_without_hip_shelf() {
        let (Some((mdl_path, mdx_path)), Some((super_mdl, super_mdx))) =
            (test_body_mdl_paths("pmbim"), test_super_mdl_paths())
        else {
            return;
        };
        let (Ok(mb), Ok(xb), Ok(smb), Ok(sxb)) = (
            std::fs::read(&mdl_path),
            std::fs::read(&mdx_path),
            std::fs::read(&super_mdl),
            std::fs::read(&super_mdx),
        ) else {
            return;
        };

        let body = Model::parse(&mb, &xb).expect("parse pmbim.mdl");
        let super_m = Model::parse(&smb, &sxb).expect("parse s_redeemed_combat.mdl");
        let run_anim = super_m
            .animations
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("rk_run_saber"))
            .expect("rk_run_saber clip");
        let run_bind = crate::pose::ClipBinding::compile(&body, run_anim, body.animation_scale);
        let rest = AnimPose::rest(&body);
        let dt = 1.0 / 60.0;

        for speed_mps in [5.4_f32, 10.8_f32] {
            let mut sim = RobeClothSim::from_model(&body);
            let mut pose = rest.clone();
            let mut actor_pos = Vec3::ZERO;
            let mut max_link0_deg = 0.0_f32;
            let mut sum_link0_deg = 0.0_f32;
            let mut sum_hem_deg = 0.0_f32;
            let mut samples = 0usize;

            // Model faces +Y at model_yaw = 0.0, so translate along +Y at real run / Master Speed!
            for step in 0..120 {
                let t = (step as f32 * dt) % run_anim.length.max(0.1);
                actor_pos.y += speed_mps * dt;
                run_bind.evaluate_from_rest(&rest, run_anim, t, true, &mut pose);
                sim.step(&body, &mut pose, actor_pos, 0.0, 0.0, dt, false);

                if step < 45 {
                    continue;
                }
                let pts = sim.chain_particles(ClothChainKind::BackCenter).expect("mRobe chain");
                let seg0 = (pts[1] - pts[0]).normalize_or_zero();
                let seg_hem = (pts[pts.len() - 1] - pts[pts.len() - 2]).normalize_or_zero();
                // Trailing backward along -Y:
                let deg0 = (-seg0.y).max(0.0).atan2((-seg0.z).max(1e-4)).to_degrees();
                let deg_hem = (-seg_hem.y).max(0.0).atan2((-seg_hem.z).max(1e-4)).to_degrees();
                max_link0_deg = max_link0_deg.max(deg0);
                sum_link0_deg += deg0;
                sum_hem_deg += deg_hem;
                samples += 1;
            }
            let avg_link0 = sum_link0_deg / samples as f32;
            let avg_hem = sum_hem_deg / samples as f32;
            assert!(
                max_link0_deg < 23.0,
                "speed {speed_mps:.1} m/s created hip shelf on mRobe1_g: max={max_link0_deg:.1}°, avg={avg_link0:.1}°, hem={avg_hem:.1}°"
            );
            assert!(
                avg_hem > avg_link0 + 8.0,
                "speed {speed_mps:.1} m/s must billow in a concave C-curve (link0={avg_link0:.1}°, hem={avg_hem:.1}°)"
            );
        }
    }

    #[test]
    fn backward_evade_billows_front_apron_forward_and_sharp_yaw_snap_avoids_board_whip() {
        let model = build_pmbim_like_model();
        let mut sim = RobeClothSim::from_model(&model);
        let rest = AnimPose::rest(&model);
        let mut pose = rest.clone();
        let dt = 1.0 / 60.0;

        // 1. Settle standing upright at origin facing +Y (`model_yaw = 0.0`).
        for _ in 0..10 {
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, Vec3::ZERO, 0.0, 0.0, dt, false);
        }
        let rest_front_y = sim.chain_particles(ClothChainKind::FrontApron).unwrap().last().unwrap().y;

        // 2. Rapid backward evade along -Y (`6.5 m/s` for `0.25 s`) -> FrontApron hem must billow
        //    clearly FORWARD (`+Y`) relative to the actor's moving waist!
        let mut pos = Vec3::ZERO;
        for _ in 0..15 {
            pos.y -= 6.5 * dt;
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }
        let front_pts = sim.chain_particles(ClothChainKind::FrontApron).unwrap();
        let fwd_offset_from_root = front_pts.last().unwrap().y - front_pts[0].y;
        assert!(
            fwd_offset_from_root > (rest_front_y - 0.0) + 0.08,
            "backward evade must billow FrontApron hem clearly forward (+Y), got offset={fwd_offset_from_root:.3}m (rest={rest_front_y:.3}m)"
        );

        // 3. Sharp single-frame 150° yaw snap must NOT explode `smoothed_omega_z` or whip the
        //    rear skirt sideways like a rigid board!
        let snap_yaw = 150.0_f32.to_radians();
        pose.reset_to(&rest);
        sim.step(&model, &mut pose, pos, snap_yaw, 0.0, dt, false);
        assert!(
            sim.smoothed_omega_z.abs() < 2.5,
            "single-frame 150° yaw snap must not inject board-whip angular spike: omega={:.2}",
            sim.smoothed_omega_z
        );
        let back_pts = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        assert!(back_pts.iter().all(|p| p.is_finite()), "all cloth particles must remain finite after yaw snap");
        let hem_r = (back_pts.last().unwrap().truncate() - back_pts[0].truncate()).length();
        assert!(
            hem_r < 0.55,
            "single-frame yaw snap must keep skirt within natural soft-fold reach (<0.55m), got {hem_r:.3}m"
        );
    }
}
