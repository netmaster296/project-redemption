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
//! `(child_local_pos).normalize`, automatically handling inverted bone axes such as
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
    #[inline]
    fn panel_half_width(self) -> f32 {
        match self {
            Self::FrontApron => 0.068,
            Self::BackCenter => 0.080,
            Self::LeftSkirt | Self::RightSkirt => 0.072,
            Self::Cape => 0.080,
            _ => 0.0,
        }
    }

    /// Leaf-segment length multiplier relative to the previous bone-to-bone segment length,
    /// tuned against `PMBIM` skinned hem extents so the virtual leaf particle sits on the real hem.
    #[inline]
    fn leaf_length_ratio(self) -> f32 {
        match self {
            Self::FrontApron => 1.25,
            Self::BackCenter | Self::LeftSkirt | Self::RightSkirt | Self::Cape => 1.05,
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
    /// Current solved world-space particle positions (`len == links.len + 1`).
    pos: Vec<Vec3>,
    /// Current world-space particle velocities (`len == links.len + 1`).
    vel: Vec<Vec3>,
    /// Pre-substep positions used for PBD velocity derivation (`len == links.len + 1`).
    prev_pos: Vec<Vec3>,
    /// Per-frame target rest positions in world space (`len == links.len + 1`).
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
        self.impulses.clear();
        self.actor_horiz_vel = Vec2::ZERO;
        self.smoothed_omega_z = 0.0;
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
    /// re-applying the frozen bone orientations cleanly onto `pose`.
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
        let actor_fwd = (actor_rot * Vec3::Y).normalize_or_zero();
        let actor_right = (actor_rot * Vec3::X).normalize_or_zero();

        // Update live rest targets for every chain in the current parent frame.
        self.update_rest_targets(local);

        // Build live world-space thigh, shin, and pelvis/torso collision capsules once for this frame.
        self.build_capsules(torso_up);

        // 2. Handle initial frame or teleport snap-to-rest (> 2.5 m jump).
        let teleported = self.initialized && world_pos.distance(self.last_actor_pos) > TELEPORT_SNAP_DIST_M;
        if !self.initialized || teleported {
            self.snap_particles_to_rest(ground_z, actor_rot, actor_fwd, actor_right);
            self.initialized = true;
            self.last_actor_pos = world_pos;
            self.last_torso_yaw = torso_yaw;
            self.actor_horiz_vel = Vec2::ZERO;
            self.smoothed_omega_z = 0.0;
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
        let inst_omega = (d_yaw / clamped_dt).clamp(-14.0, 14.0);
        let omega_alpha = 1.0 - (-16.0 * clamped_dt).exp();
        self.smoothed_omega_z += (inst_omega - self.smoothed_omega_z) * omega_alpha;

        self.last_actor_pos = world_pos;
        self.last_torso_yaw = torso_yaw;

        // Modulate rest-pose spring strength when inverted (e.g. mid-Force-Jump Vault somersault)
        // so gravity & airstream sweep the cloak realistically without umbrella-flipping on landing!
        let upright_factor = ((torso_up.z + 0.25) / 1.25).clamp(0.28, 1.0);
        let horiz_speed = self.actor_horiz_vel.length();

        // 4. Fixed-budget PBD substeps for rock-solid stability and silky 60+ fps response.
        let substeps = ((clamped_dt / MAX_SUBSTEP_DT).ceil() as usize).clamp(1, MAX_SUBSTEPS);
        let sub_dt = clamped_dt / (substeps as f32);

        for _ in 0..substeps {
            self.wind_clock_s += sub_dt;
            let (imp_world, imp_radial, imp_up) = self.sample_and_decay_impulses(sub_dt);
            let has_force_impulse = imp_radial.abs() > 1.0 || imp_world.length_squared() > 4.0;

            // Step A: Predict particle positions under gravity, aerodynamic drag, ambient breeze,
            // centrifugal spin flare, wake billow lift, rest spring, and active Force/Evade impulses.
            self.predict_particles(
                sub_dt,
                actor_rot,
                torso_center,
                upright_factor,
                horiz_speed,
                imp_world,
                imp_radial,
                imp_up,
            );

            // Step B: PBD constraint relaxation (segment lengths, skirt cohesion, live leg/torso
            // capsule collisions, per-segment cone limits, anti-inversion clamp, and floor clamp).
            for iter in 0..PBD_ITERATIONS {
                let top_down_exact = iter + 1 == PBD_ITERATIONS;
                self.solve_segment_lengths(top_down_exact, Some(ground_z), actor_rot);
                self.solve_panel_cohesion();
                self.solve_capsule_collisions(actor_rot, actor_fwd, actor_right);
                self.solve_cone_limits(upright_factor, top_down_exact);
                self.solve_anti_inversion(torso_up, upright_factor, has_force_impulse, actor_rot);
                self.solve_floor_clamp(ground_z);
            }

            // Final exact top-down bone-length, panel-width, anti-inversion & leg-capsule polish:
            // Run cohesion FIRST, then 3x capsule+anti-inversion+floor passes ending with exact bone lengths!
            self.solve_panel_cohesion();
            for _ in 0..3 {
                self.solve_capsule_collisions(actor_rot, actor_fwd, actor_right);
                self.solve_anti_inversion(torso_up, upright_factor, has_force_impulse, actor_rot);
                self.solve_floor_clamp(ground_z);
                self.solve_segment_lengths(true, Some(ground_z), actor_rot);
            }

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

    fn update_rest_targets(&mut self, local: &[(Vec3, Quat)]) {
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
            for (i, link) in chain.links.iter().enumerate() {
                cur_rot = (cur_rot * link.rest_local_rot).normalize();
                cur_pos += cur_rot * (link.rest_dir_local * (link.seg_len * parent_scale));
                chain.rest_world[i + 1] = cur_pos;
            }
        }
    }

    fn build_capsules(&mut self, torso_up: Vec3) {
        self.scratch_capsules.clear();

        // Detect high kicks / raised knees per leg so ONLY an actively kicking leg gets extra
        // skirt-parting clearance (zero effect on idle standing robes or Visas's slim gown!).
        let l_kick = match (self.colliders.lthigh, self.colliders.lshin) {
            (Some(a), Some(b)) => {
                let d = self.scratch_pos[b] - self.scratch_pos[a];
                let horiz = d.truncate().length();
                (((horiz - 0.16) / 0.18).clamp(0.0, 1.0))
                    .max(((d.z + 0.28) / 0.22).clamp(0.0, 1.0))
            }
            _ => 0.0,
        };
        let r_kick = match (self.colliders.rthigh, self.colliders.rshin) {
            (Some(a), Some(b)) => {
                let d = self.scratch_pos[b] - self.scratch_pos[a];
                let horiz = d.truncate().length();
                (((horiz - 0.16) / 0.18).clamp(0.0, 1.0))
                    .max(((d.z + 0.28) / 0.22).clamp(0.0, 1.0))
            }
            _ => 0.0,
        };

        if let (Some(a), Some(b)) = (self.colliders.lthigh, self.colliders.lshin) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.122 + 0.042 * l_kick,
                collides_sleeves: true,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.rthigh, self.colliders.rshin) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.122 + 0.042 * r_kick,
                collides_sleeves: true,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.lshin, self.colliders.lfoot) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.112 + 0.040 * l_kick,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.rshin, self.colliders.rfoot) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.112 + 0.040 * r_kick,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.lfoot, self.colliders.lfoot_t) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.092 + 0.024 * l_kick,
                collides_sleeves: false,
                is_leg: true,
            });
        }
        if let (Some(a), Some(b)) = (self.colliders.rfoot, self.colliders.rfoot_t) {
            self.scratch_capsules.push(WorldCapsule {
                a: self.scratch_pos[a],
                b: self.scratch_pos[b],
                radius: 0.092 + 0.024 * r_kick,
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
                a: p_pelvis - torso_up * 0.06,
                b: p_top,
                radius: 0.132,
                collides_sleeves: true,
                is_leg: false,
            });
        }
    }

    fn snap_particles_to_rest(&mut self, ground_z: f32, actor_rot: Quat, actor_fwd: Vec3, actor_right: Vec3) {
        for chain in &mut self.chains {
            for k in 0..chain.pos.len() {
                chain.pos[k] = chain.rest_world[k];
                chain.prev_pos[k] = chain.rest_world[k];
                chain.vel[k] = Vec3::ZERO;
            }
        }
        // Run two clean projection passes on startup so even Frame 0 respects floor, leg capsules & gravity drape.
        for _ in 0..2 {
            self.solve_capsule_collisions(actor_rot, actor_fwd, actor_right);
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
        upright_factor: f32,
        horiz_speed: f32,
        imp_world: Vec3,
        imp_radial: f32,
        imp_up: f32,
    ) {
        let omega = self.smoothed_omega_z;
        let omega_sq = omega * omega;
        let t = self.wind_clock_s;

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

                // 1. Gravity (-9.81 m/s^2 along -Z).
                let mut acc = GRAVITY;

                // 2. Living ambient breeze with traveling per-link phase wave.
                let wave_phase = phase0 + (k as f32) * 0.72;
                let gust = 0.95
                    + 0.35 * (1.35 * t + wave_phase).sin()
                    + 0.20 * (2.65 * t + wave_phase * 1.4).cos();
                let flutter = 0.32 * (3.10 * t + wave_phase * 1.9).sin();
                let wind_scale = if chain.kind.is_head_appendage() { 0.35 } else { 1.0 };
                let v_ambient = Vec3::new(
                    base_wind_dir.x * gust + base_wind_perp.x * flutter,
                    base_wind_dir.y * gust + base_wind_perp.y * flutter,
                    0.18 * (2.15 * t + wave_phase).sin(),
                ) * ((0.55 + 0.55 * depth) * wind_scale);

                // 3. World-space aerodynamic drag (relative to ambient air velocity).
                let v_rel = v - v_ambient;
                let rel_spd = v_rel.length();
                acc -= v_rel * (link.drag_lin * link.sail_factor);
                acc -= v_rel * (rel_spd * link.drag_quad * link.sail_factor);

                // 4. Aerodynamic wake lift when sprinting/dashing horizontally (weighty C-curve Jedi wool trail!).
                if chain.kind.is_cape() && horiz_speed > 0.75 {
                    let lift = (horiz_speed.min(7.5)).powi(2) * 0.038 * depth;
                    acc.z += lift;
                } else if chain.kind.is_rear_skirt_panel() && horiz_speed > 0.75 {
                    let lift = (horiz_speed.min(7.5)).powi(2) * 0.026 * depth;
                    acc.z += lift;
                } else if chain.kind == ClothChainKind::FrontApron && horiz_speed > 0.75 {
                    // Front tabard trails gently under gravity during sprints (never lifts horizontally!).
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
                    let radial_mag = (omega_sq * 0.22 * depth).min(8.5);
                    acc.x += radial_dir.x * radial_mag;
                    acc.y += radial_dir.y * radial_mag;
                    acc.z += (omega.abs() * 0.22 * depth).min(2.2);
                }

                // 6. Active Force Wave / Force Storm / Evade / Force-Jump Vault impulses.
                let imp_scale = (0.60 + 0.55 * depth) * if chain.kind.is_head_appendage() { 0.45 } else { 1.0 };
                acc += imp_world * imp_scale;
                if imp_radial.abs() > 1e-4 || imp_up.abs() > 1e-4 {
                    acc.x += radial_dir.x * (imp_radial * imp_scale);
                    acc.y += radial_dir.y * (imp_radial * imp_scale);
                    acc.z += imp_up * imp_scale;
                }

                // 7. Tuned graded rest-pose elastic spring (modulates down when inverted during Vaults
                // and lighter on wide sleeves so gravity drapes hanging sleeves naturally!).
                let spring_mod = if chain.kind.is_sleeve() || chain.kind.is_head_appendage() {
                    1.0
                } else {
                    upright_factor
                };
                acc += (chain.rest_world[k] - p) * (link.spring_k * spring_mod);

                // Semi-implicit Euler + exponential damping (heavy Jedi wool settle, 100% framerate & bullet-time invariant).
                let mut next_v = v + acc * sub_dt;
                let base_damp = if chain.kind.is_head_appendage() {
                    3.40 - 0.50 * depth
                } else if chain.kind.is_sleeve() {
                    2.8
                } else {
                    2.65 - 0.40 * depth
                };
                next_v *= (-base_damp * sub_dt).exp();

                // Heavy wool velocity clamp prevents flip-launch / landing deceleration from flinging
                // the skirt upward into bat-wing paddles, while keeping full Force Wave radial flares!
                let has_force_impulse = imp_radial.abs() > 1.0 || imp_world.length_squared() > 4.0;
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
                // Upright radial-excursion tether: keeps heavy wool flare grounded (~0.48 m from hip anchor)
                // and prevents post-backflip inertia from ballooning skirt hems outward!
                if !has_force_impulse && upright_factor > 0.55 && chain.kind.is_skirt() {
                    let anchor = chain.pos[0];
                    let off_xy = (next_p - anchor).truncate();
                    let max_r = 0.22 + 0.28 * depth;
                    let r_len = off_xy.length();
                    if r_len > max_r {
                        let clamped_xy = anchor.truncate() + off_xy * (max_r / r_len);
                        next_p.x = next_p.x + (clamped_xy.x - next_p.x) * 0.55;
                        next_p.y = next_p.y + (clamped_xy.y - next_p.y) * 0.55;
                        next_v.x *= 0.65;
                        next_v.y *= 0.65;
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

    fn solve_capsule_collisions(&mut self, actor_rot: Quat, actor_fwd: Vec3, actor_right: Vec3) {
        if self.scratch_capsules.is_empty() {
            return;
        }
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

            // Active high-kick parting: when the ipsilateral thigh raises high/horizontally on a
            // roundhouse or side kick, gently sweep the open-front side robe panel BACKWARD behind
            // the kicking hip/glute so the leg emerges cleanly through the front split (ZERO clipping!).
            let side_kick_sweep = match chain.kind {
                ClothChainKind::RightSkirt => match (self.colliders.rthigh, self.colliders.rshin) {
                    (Some(a), Some(b)) => {
                        let d = self.scratch_pos[b] - self.scratch_pos[a];
                        (((d.truncate().length() - 0.18) / 0.16).clamp(0.0, 1.0))
                            .max(((d.z + 0.24) / 0.20).clamp(0.0, 1.0))
                    }
                    _ => 0.0,
                },
                ClothChainKind::LeftSkirt => match (self.colliders.lthigh, self.colliders.lshin) {
                    (Some(a), Some(b)) => {
                        let d = self.scratch_pos[b] - self.scratch_pos[a];
                        (((d.truncate().length() - 0.18) / 0.16).clamp(0.0, 1.0))
                            .max(((d.z + 0.24) / 0.20).clamp(0.0, 1.0))
                    }
                    _ => 0.0,
                },
                _ => 0.0,
            };
            if side_kick_sweep > 0.05 {
                let sweep_back = (-actor_fwd * 0.85 + fallback_out * 0.45).normalize_or_zero();
                let n = chain.pos.len().saturating_sub(1).max(1) as f32;
                for k in 1..chain.pos.len() {
                    let depth = (k as f32) / n;
                    let anchor_xy = chain.pos[0];
                    let rel = chain.pos[k] - anchor_xy;
                    let desired_back = (0.16 + 0.20 * depth) * side_kick_sweep;
                    let cur_back = rel.dot(-actor_fwd);
                    if cur_back < desired_back {
                        chain.pos[k] += sweep_back * ((desired_back - cur_back) * 0.72);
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
                    // 1. Test segment midpoints (`t = 0.45, 0.72`) along `pa -> pb` taking ONLY the single
                    // deepest probe hit (NEVER summing 3 overlapping probes or dividing by 0.35 on k==1!).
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
                            }
                            if best_push.length_squared() > 1e-8 {
                                let mut push = bias_panel_push(chain.kind, best_push, actor_fwd, actor_right);
                                if is_skirt_or_cape {
                                    push.z = push.z.min(0.015);
                                }
                                if k >= 2 {
                                    pa += push * (1.0 - t);
                                    pb += push * t;
                                } else {
                                    // Gentle hip-link deflection (NEVER amplify by 1/t or invert waist!).
                                    pb += push * 0.55;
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
                    }
                    if best_end.length_squared() > 1e-8 {
                        let mut push = bias_panel_push(chain.kind, best_end, actor_fwd, actor_right);
                        if is_skirt_or_cape {
                            push.z = push.z.min(0.015);
                        }
                        pb += push;
                    }
                }

                if k >= 2 {
                    chain.pos[k - 1] = pa;
                }
                chain.pos[k] = pb;
            }
        }
    }

    fn solve_cone_limits(&mut self, upright_factor: f32, hard_pass: bool) {
        // When the character flips upside-down mid-Vault (`upright_factor` drops toward 0.28),
        // gently relax skirt cone limits (+16 deg max) so gravity sweeps the cloak naturally
        // without ever folding it backward into upside-down bat-wing paddles on landing!
        let extra_cone_rad = (1.0 - upright_factor).clamp(0.0, 1.0) * 16.0_f32.to_radians();
        let compliance = if hard_pass { 1.0 } else { 0.72 };

        for chain in &mut self.chains {
            let mut parent_world_rot = chain.parent_node.map_or(Quat::IDENTITY, |p| self.scratch_rot[p]);
            let parent_scale = chain.parent_node.map_or(1.0, |p| self.scratch_scale[p]);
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
                let ref_dir = (parent_world_rot * link.rest_dir_in_parent).normalize_or_zero();
                if ref_dir.length_squared() < 1e-6 {
                    parent_world_rot = (parent_world_rot * link.rest_local_rot).normalize();
                    continue;
                }

                let (cos_limit, sin_limit) = if is_skirt && extra_cone_rad > 1e-4 {
                    let base_rad = link.cos_max_cone.clamp(-1.0, 1.0).acos();
                    let eff_rad = (base_rad + extra_cone_rad).min(84.0_f32.to_radians());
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

                let swing = safe_rotation_arc(ref_dir, final_dir);
                parent_world_rot = (swing * parent_world_rot * link.rest_local_rot).normalize();
            }
        }
    }

    /// Hard per-link anti-inversion constraint: prevents post-somersault & backflip-landing
    /// inertia (including forward-crouched landings!) from ever flipping heavy wool skirt links
    /// upward above their parent link into vertical bat-wing paddles!
    fn solve_anti_inversion(&mut self, torso_up: Vec3, upright_factor: f32, has_force_impulse: bool, actor_rot: Quat) {
        if has_force_impulse {
            return;
        }
        let upright_blend = ((torso_up.z + 0.15) / 0.85).clamp(0.0, 1.0);
        for chain in &mut self.chains {
            if !chain.kind.is_skirt() {
                continue;
            }
            let out_xy = (actor_rot * chain.kind.model_outward_dir()).truncate().normalize_or_zero();
            if torso_up.z > -0.15 {
                // Per-link monotonic non-inversion: every distal skirt link stays strictly at or below
                // its parent link (allows dramatic ~80 deg horizontal athletic flare, ZERO vertical bat-wings!).
                let min_drop = 0.035 * upright_blend + 0.012 * (1.0 - upright_blend);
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
            } else {
                // Inverted mid-flip (`torso_up.z <= -0.15`): let gravity sweep cloak downward below inverted
                // torso while still preventing upward +Z overshoot above the hip anchor!
                let anchor_z = chain.pos[0].z;
                for k in 1..chain.pos.len() {
                    let max_z = anchor_z + 0.06 * (1.0 - upright_factor);
                    if chain.pos[k].z > max_z {
                        chain.pos[k].z = max_z;
                        if chain.vel[k].z > 0.0 {
                            chain.vel[k].z = 0.0;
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
                (56.0 * cone_scale, 10.5, 2.0, 0.32, 0.72)
            } else if is_hem {
                (65.0 * cone_scale, 2.0, 1.35, 0.42, 1.25)
            } else {
                // Smoothly interpolates intermediate Tier-3 links (e.g. links 1..3 of 4-5 link robes),
                // matching exact calibrated mid-link tuning at t == 0.5 on 3-link stock robes!
                let cone = (60.0 + 6.0 * t) * cone_scale;
                let spring = 7.0 - 5.0 * t;
                let drag_l = 1.90 - 0.50 * t;
                let drag_q = 0.35 + 0.06 * t;
                let sail = 0.80 + 0.40 * t;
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

    #[test]
    fn real_pmbim_mdl_discovers_all_15_bones_and_runs_cleanly_if_present() {
        let Some(ref_dir) = std::env::var_os("REDEMPTION_REF_MODELS").map(std::path::PathBuf::from) else {
            return;
        };
        let mdl_path = ref_dir.join("pmbim.mdl");
        let mdx_path = ref_dir.join("pmbim.mdx");
        let (Ok(mdl_bytes), Ok(mdx_bytes)) = (std::fs::read(mdl_path), std::fs::read(mdx_path)) else {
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
        let pfbim_mdl = ref_dir.join("pfbim.mdl");
        let pfbim_mdx = ref_dir.join("pfbim.mdx");
        if let (Ok(m_bytes), Ok(x_bytes)) = (std::fs::read(pfbim_mdl), std::fs::read(pfbim_mdx)) {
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
        let rest_mrobe_y = sim.chain_particles(ClothChainKind::BackCenter).unwrap()[4].y;
        let rest_lekku_y = sim.chain_particles(ClothChainKind::LeftLekku).unwrap()[4].y;

        let mut pos = Vec3::ZERO;
        for _ in 0..36 {
            pos.y += 6.5 * dt;
            pose.reset_to(&rest);
            sim.step(&model, &mut pose, pos, 0.0, 0.0, dt, false);
        }

        let m_pts = sim.chain_particles(ClothChainKind::BackCenter).unwrap();
        let l_pts = sim.chain_particles(ClothChainKind::LeftLekku).unwrap();
        assert!(
            (m_pts[4].y - m_pts[0].y) < (rest_mrobe_y - 0.25),
            "4-link mRobe must trail cleanly behind sprint"
        );
        assert!(
            (l_pts[4].y - l_pts[0].y) < (rest_lekku_y - 0.04),
            "4-link Twi'lek lekku must sway smoothly behind sprint"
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
}
