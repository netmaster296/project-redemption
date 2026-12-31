//! Runtime Bone-Control & Extended Tier-3 Rig Solvers (`tsl-anim::ik`).
//!
//! Strictly opt-in under `--redeemed-pack`; zero cost and zero behavioral effect on vanilla mode
//! or stock 2004 models lacking Tier-3 helper bones:
//! - [`ExtendedRigSolver`]: auto-discovers optional Tier-3 bones on any [`Model`] (including
//!   `.glb` character skeletons):
//!   - **Forearm Twist Sharing** (`Rforearm_g -> RforearmL_g`, `Lforearm_g -> LforearmL_g`):
//!     decomposes axial forearm pronation/supination relative to rest and splits it `50/50`
//!     smoothly across upper forearm and lower radius/ulna twist bone — eliminating sleeve/wrist
//!     candy-wrapping while preserving exact wrist position (`< 0.1 mm` drift).
//!   - **Mid-Spine Split** (`torso_g -> torsoMid_g -> torsoUpr_g`): distributes upper-torso bend
//!     and yaw `45%` onto `torsoMid_g` and `55%` onto `torsoUpr_g` while preserving the exact
//!     combined upper-spine orientation authored on `s_female02`.
//! - [`TwoHandHiltLockIK`]: post-`PoseGraph` analytical 2-bone left-arm IK solver
//!   (`lbicep_g -> [lbicepl_g] -> lforearm_g -> [lforearml_g] -> lhand_g`) that locks the left
//!   palm onto the live lightsaber hilt (`rhand_pos - blade_axis * 0.115`) during two-handed forms,
//!   heavy cleaves, guards, and parries — cleanly weighted (`0.0..=1.0`) so 1-handed Makashi,
//!   Soresu, Unarmed, Dual-Wield, and Force casts remain 100% untouched.

use glam::{Mat3, Quat, Vec3};
use tsl_formats::mdl::Model;

use crate::combo::MeleeWeaponArchetype;
use crate::pose::AnimPose;
use crate::stance::{LightsaberForm, WeaponWield};

/// Default distance along `-blade_axis` from `rhand` grip center to the left-hand pommel grip (meters)
/// for single-bladed / short lightsabers (`w_lghtsbr`: metal hilt `[-0.204, +0.132]`, blade `[+0.070, +1.102]`).
pub const DEFAULT_HILT_OFFSET_M: f32 = 0.115;
/// Safe two-handed staff / double-bladed lightsaber grip separation along `+blade_axis` (meters).
/// Retail KOTOR II `w_dblsbr_001..010` metal hilts span `Z = [-0.119, +0.475]` with lower blade
/// `[-1.031, -0.007]` (emitter `-0.050`) and upper blade `[+0.362, +1.387]` (emitter `+0.406`).
/// Placing the left hand at `+0.245 m` along `+blade_axis` seats palm AND fingers squarely on the
/// metal shaft (`11.7 cm` below upper glow, `16.1 cm` below upper emitter, `25.2 cm` above lower glow) — ZERO blade touching!
pub const STAFF_HILT_OFFSET_M: f32 = 0.245;
/// Hard anti-stretch cap for 2-bone arm IK (matches V3 Anti-Stretch Arm Rig `0.945`).
pub const MAX_ARM_STRETCH: f32 = 0.945;
/// Hard anatomical wrist distal bend ceiling (degrees; spec `<= 34°`).
pub const MAX_WRIST_BEND_DEG: f32 = 33.0;
/// Hard anatomical wrist swing ceiling relative to rest (degrees).
const MAX_WRIST_SWING_REST_DEG: f32 = 32.0;

/// Canonical KOTOR II `pmbim`/`s_female02` left weapon-mount neutral grip quaternion `(w, x, y, z)`.
const Q_LHAND_GRIP_WXYZ: [f32; 4] = [0.7375, -0.6750, -0.0163, -0.0153];

/// Forearm twist-sharing bone pair (`*forearm_g -> *forearmL_g`, with optional `*hand_g`).
#[derive(Clone, Copy, Debug)]
struct ForearmTwistPair {
    upper_idx: usize,
    lower_idx: usize,
    /// Optional wrist bone (`Rhand_g` / `Lhand_g`) for sibling-helper topology compensation.
    hand_idx: Option<usize>,
    /// `true` when `hand_idx` is a child of `lower_idx` (`forearm_g -> forearmL_g -> hand_g`);
    /// `false` when `lower_idx` is a sibling helper under `upper_idx`.
    inline_chain: bool,
    rest_upper_rot: Quat,
    rest_lower_rot: Quat,
    /// Unit axial twist axis in `upper_idx` local space (`rest_pos[lower].normalize()`).
    twist_axis_local: Vec3,
}

/// Optional mid-spine split triplet (`torso_g -> torsoMid_g -> torsoUpr_g`).
#[derive(Clone, Copy, Debug)]
struct MidSpineSplit {
    mid_idx: usize,
    upr_idx: usize,
    rest_mid_rot: Quat,
    rest_upr_rot: Quat,
}

/// Runtime bone-control solver for optional Tier-3 extended skeleton bones.
///
/// Auto-discovers `RforearmL_g`, `LforearmL_g`, and `torsoMid_g` case-insensitively on any
/// [`Model`]. On stock 2004 KOTOR II models lacking these bones, [`Self::is_empty`] is `true`
/// and [`Self::solve`] / [`Self::solve_local`] execute as an immediate zero-cost no-op.
#[derive(Clone, Debug, Default)]
pub struct ExtendedRigSolver {
    left_forearm: Option<ForearmTwistPair>,
    right_forearm: Option<ForearmTwistPair>,
    mid_spine: Option<MidSpineSplit>,
}

impl ExtendedRigSolver {
    /// Creates an empty no-op solver.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Auto-discovers optional Tier-3 forearm twist bones and mid-spine bone on `model`.
    pub fn from_model(model: &Model) -> Self {
        let rest = AnimPose::rest(model);
        let right_forearm = discover_forearm_twist(model, &rest, "Rforearm_g", "RforearmL_g", "Rhand_g");
        let left_forearm = discover_forearm_twist(model, &rest, "Lforearm_g", "LforearmL_g", "Lhand_g");
        let mid_spine = discover_mid_spine(model, &rest);
        Self { left_forearm, right_forearm, mid_spine }
    }

    /// Returns `true` when no optional Tier-3 bones exist on the model (zero-cost no-op).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.left_forearm.is_none() && self.right_forearm.is_none() && self.mid_spine.is_none()
    }

    #[inline]
    pub fn has_left_forearm_twist(&self) -> bool {
        self.left_forearm.is_some()
    }

    #[inline]
    pub fn has_right_forearm_twist(&self) -> bool {
        self.right_forearm.is_some()
    }

    #[inline]
    pub fn has_mid_spine(&self) -> bool {
        self.mid_spine.is_some()
    }

    /// Applies `MidSpineSplit` and `ForearmTwist` in-place on `pose`.
    pub fn solve(&self, pose: &mut AnimPose) {
        self.solve_local(&mut pose.local);
    }

    /// Zero-copy slice variant of [`Self::solve`] operating directly on `(pos, rot)` local transforms.
    pub fn solve_local(&self, local: &mut [(Vec3, Quat)]) {
        if self.is_empty() {
            return;
        }
        if let Some(spine) = self.mid_spine {
            apply_mid_spine_split(spine, local);
        }
        if let Some(pair) = self.right_forearm {
            apply_forearm_twist(pair, local);
        }
        if let Some(pair) = self.left_forearm {
            apply_forearm_twist(pair, local);
        }
    }
}

fn discover_forearm_twist(
    model: &Model,
    rest: &AnimPose,
    upper_name: &str,
    lower_name: &str,
    hand_name: &str,
) -> Option<ForearmTwistPair> {
    let upper_idx = model.find(upper_name)?;
    let lower_idx = model.find(lower_name)?;
    if model.nodes[lower_idx].parent != Some(upper_idx) {
        return None;
    }
    let hand_idx = model.find(hand_name);
    let inline_chain = hand_idx.is_some_and(|h| model.nodes[h].parent == Some(lower_idx));

    // Axial twist axis in upper_idx local frame: exact offset toward lower_idx (or hand_idx fallback)
    // so splitting twist around this axis preserves lower_idx & hand_idx world position to < 0.001 mm!
    let lower_offset = rest.local[lower_idx].0;
    let axis_vec = if lower_offset.length_squared() > 1e-8 {
        lower_offset
    } else if let Some(h) = hand_idx {
        if inline_chain {
            rest.local[lower_idx].1 * rest.local[h].0
        } else {
            rest.local[h].0
        }
    } else {
        Vec3::NEG_Z
    };
    let twist_axis_local = axis_vec.normalize_or_zero();
    if twist_axis_local.length_squared() < 1e-6 {
        return None;
    }

    Some(ForearmTwistPair {
        upper_idx,
        lower_idx,
        hand_idx,
        inline_chain,
        rest_upper_rot: rest.local[upper_idx].1.normalize(),
        rest_lower_rot: rest.local[lower_idx].1.normalize(),
        twist_axis_local,
    })
}

fn discover_mid_spine(model: &Model, rest: &AnimPose) -> Option<MidSpineSplit> {
    let torso_idx = model.find("torso_g")?;
    let mid_idx = model.find("torsoMid_g")?;
    let upr_idx = model.find("torsoUpr_g")?;
    if model.nodes[mid_idx].parent != Some(torso_idx) || model.nodes[upr_idx].parent != Some(mid_idx) {
        return None;
    }
    Some(MidSpineSplit {
        mid_idx,
        upr_idx,
        rest_mid_rot: rest.local[mid_idx].1.normalize(),
        rest_upr_rot: rest.local[upr_idx].1.normalize(),
    })
}

/// Idempotent 45%/55% mid-spine bend & yaw split preserving exact combined orientation
/// `q_mid_new * q_upr_new == q_mid_orig * q_upr_orig`.
fn apply_mid_spine_split(spine: MidSpineSplit, local: &mut [(Vec3, Quat)]) {
    if spine.mid_idx >= local.len() || spine.upr_idx >= local.len() {
        return;
    }
    let q_mid = ensure_unit(local[spine.mid_idx].1);
    let q_upr = ensure_unit(local[spine.upr_idx].1);
    let q_total = ensure_unit(q_mid * q_upr);
    let q_rest_total = ensure_unit(spine.rest_mid_rot * spine.rest_upr_rot);

    let q_delta = canonical_quat(q_total * q_rest_total.conjugate());
    if q_delta.w >= 0.999_999_5 {
        local[spine.mid_idx].1 = spine.rest_mid_rot;
        local[spine.upr_idx].1 = spine.rest_upr_rot;
        return;
    }

    // 45% of combined bend/yaw/roll on torsoMid_g, exact remaining 55% on torsoUpr_g.
    let q_delta_mid = Quat::IDENTITY.slerp(q_delta, 0.45).normalize();
    let q_mid_new = ensure_unit(q_delta_mid * spine.rest_mid_rot);
    let q_upr_new = ensure_unit(q_mid_new.conjugate() * q_total);

    local[spine.mid_idx].1 = q_mid_new;
    local[spine.upr_idx].1 = q_upr_new;
}

/// Idempotent 50/50 forearm pronation/supination twist split preserving exact wrist position
/// (`< 0.001 mm` drift) and exact wrist world orientation.
fn apply_forearm_twist(pair: ForearmTwistPair, local: &mut [(Vec3, Quat)]) {
    if pair.upper_idx >= local.len() || pair.lower_idx >= local.len() {
        return;
    }
    let u = pair.twist_axis_local;
    let q_upper = ensure_unit(local[pair.upper_idx].1);
    let q_lower = ensure_unit(local[pair.lower_idx].1);

    // 1. Decompose upper forearm delta relative to rest: q_delta_u = q_swing * q_tw_upper (twist about u).
    let q_delta_u = canonical_quat(pair.rest_upper_rot.conjugate() * q_upper);
    let (q_swing, q_tw_upper) = decompose_swing_twist_right(q_delta_u, u);

    if pair.inline_chain {
        // 2. Also fold any existing twist already stored on lower_idx so repeated passes are 100% idempotent.
        let q_delta_l = canonical_quat(q_lower * pair.rest_lower_rot.conjugate());
        let (q_tw_lower, _q_sw_l) = decompose_twist_swing_left(q_delta_l, u);
        let q_lower_base = ensure_unit(q_tw_lower.conjugate() * q_lower);

        let q_tw_total = canonical_quat(q_tw_upper * q_tw_lower);
        let q_t1 = Quat::IDENTITY.slerp(q_tw_total, 0.5).normalize();
        let q_t2 = ensure_unit(q_t1.conjugate() * q_tw_total);

        let q_upper_new = ensure_unit(pair.rest_upper_rot * q_swing * q_t1);
        let q_lower_new = ensure_unit(q_t2 * q_lower_base);

        local[pair.upper_idx].1 = q_upper_new;
        local[pair.lower_idx].1 = q_lower_new;
    } else {
        // Sibling-helper topology (`forearm_g -> forearmL_g` & `forearm_g -> hand_g`):
        // Transfer 50% of upper twist onto `forearmL_g` and compensate direct-child `hand_g` if present.
        let q_tw_total = canonical_quat(q_tw_upper);
        let q_t1 = Quat::IDENTITY.slerp(q_tw_total, 0.5).normalize();
        let q_t2 = ensure_unit(q_t1.conjugate() * q_tw_total);

        local[pair.upper_idx].1 = ensure_unit(pair.rest_upper_rot * q_swing * q_t1);
        local[pair.lower_idx].1 = ensure_unit(q_t2 * pair.rest_lower_rot);
        if let Some(h) = pair.hand_idx
            && h < local.len()
        {
            local[h].1 = ensure_unit(q_t2 * ensure_unit(local[h].1));
        }
    }
}

/// Analytical 2-bone left-arm IK solver locking the left palm onto the lightsaber hilt
/// (`rhand_pos - blade_axis * 0.115`) during two-handed combat animations and crossfades.
///
/// Respects `LbicepL_g` upper-arm twist sharing (`45/55%`), optional Tier-3 `LforearmL_g`
/// forearm twist sharing (`50/50%`), anti-stretch arm cap (`<= 0.945`), physiological elbow pole,
/// and strict anatomical wrist constraints (`<= 34°` bend, `0°` wrist twist).
#[derive(Clone, Debug)]
pub struct TwoHandHiltLockIK {
    /// Right-hand weapon mount (`rhand`, or `rhand_g` fallback).
    rhand_idx: usize,
    /// Optional torso/chest node for stable anatomical elbow-pole reference.
    chest_idx: Option<usize>,
    /// Parent of `lbicep_g` (typically `lcollar_g`).
    lcollar_idx: Option<usize>,
    lbicep_idx: usize,
    lbicepl_idx: Option<usize>,
    lforearm_idx: usize,
    lforearml_idx: Option<usize>,
    lhandg_idx: usize,
    lhand_idx: Option<usize>,
    /// Rest local rotations for twist-sharing & wrist swing limits.
    rest_lbicep_rot: Quat,
    rest_lbicepl_rot: Quat,
    rest_lforearml_rot: Quat,
    rest_lhandg_in_fore: Quat,
    /// Upper-arm vector in `lbicep_g` local space (`lbicep_g -> lforearm_g`).
    l_upper_vec: Vec3,
    l_upper_len: f32,
    /// Unit bicep twist axis (`rest_pos[lbicepl_g].normalize()`).
    l_u_bicep: Vec3,
    /// Lower-arm vector in `lforearm_g` local space (`lforearm_g -> lhand_g`).
    l_lower_vec: Vec3,
    l_lower_len: f32,
    /// Unit forearm axis (`l_lower_vec.normalize()`).
    l_u_fore: Vec3,
    /// Rest radial (thumb) direction in `lforearm_g` local space.
    l_rest_radial: Vec3,
    /// Distal hand axis in `lhand_g` local space (aligned with `l_u_fore` at rest; `-Z` on `pmbim`).
    l_hand_distal_local: Vec3,
    /// Offset of `lhand` weapon grip center inside `lhand_g` local space.
    t_lhand: Vec3,
    /// Neutral local grip orientation for `lhand`.
    q_lhand_neutral: Quat,
    /// Optional Tier-3 `Lforearm_g -> LforearmL_g` pair for immediate 50/50 forearm twist splitting.
    left_forearm_twist: Option<ForearmTwistPair>,
    /// Topological walk order & preallocated scratch FK buffers (zero allocations per frame).
    walk_order: Vec<usize>,
    scratch_pos: Vec<Vec3>,
    scratch_rot: Vec<Quat>,
    scratch_scale: Vec<f32>,
}

impl TwoHandHiltLockIK {
    /// Auto-discovers the left arm & right weapon-mount chain on `model`.
    ///
    /// Returns `None` on non-humanoid/droid/prop skeletons missing `lbicep_g`, `lforearm_g`,
    /// `lhand_g`, or `rhand`/`rhand_g`.
    pub fn from_model(model: &Model) -> Option<Self> {
        let rhand_idx = model.find("rhand").or_else(|| model.find("rhand_g"))?;
        let lbicep_idx = model.find("lbicep_g")?;
        let lforearm_idx = model.find("lforearm_g")?;
        let lhandg_idx = model.find("lhand_g")?;

        let lbicepl_idx = model
            .find("lbicepl_g")
            .filter(|&bl| model.nodes[bl].parent == Some(lbicep_idx) && model.nodes[lforearm_idx].parent == Some(bl));
        if lbicepl_idx.is_none() && model.nodes[lforearm_idx].parent != Some(lbicep_idx) {
            return None;
        }

        let lforearml_idx = model
            .find("lforearml_g")
            .filter(|&fl| model.nodes[fl].parent == Some(lforearm_idx) && model.nodes[lhandg_idx].parent == Some(fl));
        if lforearml_idx.is_none() && model.nodes[lhandg_idx].parent != Some(lforearm_idx) {
            return None;
        }

        let rest = AnimPose::rest(model);
        let lcollar_idx = model.nodes[lbicep_idx].parent;
        let chest_idx = model.find("torsoUpr_g").or_else(|| model.find("torso_g"));
        let lhand_idx = model.find("lhand").filter(|&lh| model.nodes[lh].parent == Some(lhandg_idx));

        let rest_lbicep_rot = ensure_unit(rest.local[lbicep_idx].1);
        let rest_lbicepl_rot = lbicepl_idx.map_or(Quat::IDENTITY, |i| ensure_unit(rest.local[i].1));
        let rest_lforearml_rot = lforearml_idx.map_or(Quat::IDENTITY, |i| ensure_unit(rest.local[i].1));
        let rest_lhandg_rot = ensure_unit(rest.local[lhandg_idx].1);

        let l_upper_vec = match lbicepl_idx {
            Some(bl) => rest.local[bl].0 + rest_lbicepl_rot * rest.local[lforearm_idx].0,
            None => rest.local[lforearm_idx].0,
        };
        let l_upper_len = l_upper_vec.length();
        if l_upper_len < 1e-3 {
            return None;
        }
        let l_u_bicep = lbicepl_idx
            .and_then(|bl| {
                let v = rest.local[bl].0;
                (v.length_squared() > 1e-8).then(|| v.normalize())
            })
            .unwrap_or_else(|| l_upper_vec / l_upper_len);

        let l_lower_vec = match lforearml_idx {
            Some(fl) => rest.local[fl].0 + rest_lforearml_rot * rest.local[lhandg_idx].0,
            None => rest.local[lhandg_idx].0,
        };
        let l_lower_len = l_lower_vec.length();
        if l_lower_len < 1e-3 {
            return None;
        }
        let l_u_fore = l_lower_vec / l_lower_len;
        let rest_lhandg_in_fore = ensure_unit(rest_lforearml_rot * rest_lhandg_rot);
        let l_rest_radial = (rest_lhandg_in_fore * Vec3::Y).normalize_or_zero();
        let l_rest_radial = if l_rest_radial.length_squared() > 1e-4 { l_rest_radial } else { Vec3::Y };
        let l_hand_distal_local = {
            let d = (rest_lhandg_in_fore.conjugate() * l_u_fore).normalize_or_zero();
            if d.length_squared() > 1e-4 { d } else { Vec3::NEG_Z }
        };

        let t_lhand = lhand_idx.map_or(Vec3::ZERO, |lh| rest.local[lh].0);
        let q_lhand_grip = Quat::from_xyzw(
            Q_LHAND_GRIP_WXYZ[1],
            Q_LHAND_GRIP_WXYZ[2],
            Q_LHAND_GRIP_WXYZ[3],
            Q_LHAND_GRIP_WXYZ[0],
        )
        .normalize();
        let q_lhand_neutral =
            (Quat::from_rotation_x((-10.06_f32).to_radians()) * q_lhand_grip).normalize();

        let left_forearm_twist = discover_forearm_twist(model, &rest, "Lforearm_g", "LforearmL_g", "Lhand_g");
        let walk_order: Vec<usize> = model.walk().into_iter().map(|(i, _)| i).collect();
        let node_count = model.nodes.len();

        Some(Self {
            rhand_idx,
            chest_idx,
            lcollar_idx,
            lbicep_idx,
            lbicepl_idx,
            lforearm_idx,
            lforearml_idx,
            lhandg_idx,
            lhand_idx,
            rest_lbicep_rot,
            rest_lbicepl_rot,
            rest_lforearml_rot,
            rest_lhandg_in_fore,
            l_upper_vec,
            l_upper_len,
            l_u_bicep,
            l_lower_vec,
            l_lower_len,
            l_u_fore,
            l_rest_radial,
            l_hand_distal_local,
            t_lhand,
            q_lhand_neutral,
            left_forearm_twist,
            walk_order,
            scratch_pos: vec![Vec3::ZERO; node_count],
            scratch_rot: vec![Quat::IDENTITY; node_count],
            scratch_scale: vec![1.0; node_count],
        })
    }

    /// Solves analytical 2-bone left-arm hilt-lock IK directly on `pose`, blended smoothly by
    /// `weight` (`0.0` = 100% untouched original pose, `1.0` = full hilt pommel lock).
    pub fn solve_left_hand(&mut self, model: &Model, pose: &mut AnimPose, weight: f32) {
        self.solve_left_hand_local_with_offset(
            model,
            &mut pose.local,
            &pose.scale,
            weight,
            DEFAULT_HILT_OFFSET_M,
        );
    }

    /// Zero-copy slice variant of [`Self::solve_left_hand`] operating directly on `(local, scale)`.
    pub fn solve_left_hand_local(
        &mut self,
        model: &Model,
        local: &mut [(Vec3, Quat)],
        scale: &[f32],
        weight: f32,
    ) {
        self.solve_left_hand_local_with_offset(model, local, scale, weight, DEFAULT_HILT_OFFSET_M);
    }

    /// Safe staff / double-bladed lightsaber hilt grip separation along `+blade_axis` (meters).
    pub const STAFF_HILT_OFFSET_M: f32 = STAFF_HILT_OFFSET_M;

    /// Returns the grip separation magnitude (meters) between `rhand` and `lhand` for `wield`:
    /// [`STAFF_HILT_OFFSET_M`] (`0.265 m`) for double-bladed / two-hand polearms, and
    /// [`DEFAULT_HILT_OFFSET_M`] (`0.115 m`) for 1H lightsaber pommels.
    #[inline]
    pub fn hilt_offset_for_wield(wield: WeaponWield) -> f32 {
        match wield {
            WeaponWield::TwoHand => STAFF_HILT_OFFSET_M,
            _ => DEFAULT_HILT_OFFSET_M,
        }
    }

    /// Returns the **signed** left-hand grip offset along `rhand`'s `+Z` (`+blade_axis`):
    /// - `WeaponWield::TwoHand` -> **`+STAFF_HILT_OFFSET_M` (`+0.265 m`)** on the upper metal hilt of
    ///   `w_dblsbr` (`[-0.119, +0.475]`) and 2H staves/double-blades (strictly clear of BOTH blades!).
    /// - `WeaponWield::OneHand` -> **`-DEFAULT_HILT_OFFSET_M` (`-0.115 m`)** on the lower metal pommel
    ///   of `w_lghtsbr` (`[-0.204, +0.132]`) and `w_shortsbr` (`[-0.156, +0.176]`).
    #[inline]
    pub fn signed_hilt_offset_for_wield(wield: WeaponWield) -> f32 {
        match wield {
            WeaponWield::TwoHand => STAFF_HILT_OFFSET_M,
            _ => -DEFAULT_HILT_OFFSET_M,
        }
    }

    /// Zero-copy slice variant that automatically selects the signed safe metal-hilt grip offset
    /// for `wield` (`+STAFF_HILT_OFFSET_M` for `TwoHand`, `-DEFAULT_HILT_OFFSET_M` for `OneHand`)
    /// and guarantees zero-effect early-out for `DualWield` / `Unarmed`.
    pub fn solve_left_hand_local_for_wield(
        &mut self,
        model: &Model,
        local: &mut [(Vec3, Quat)],
        scale: &[f32],
        weight: f32,
        wield: WeaponWield,
    ) {
        if matches!(wield, WeaponWield::DualWield | WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
            return;
        }
        self.solve_left_hand_local_with_signed_offset(
            model,
            local,
            scale,
            weight,
            Self::signed_hilt_offset_for_wield(wield),
        );
    }

    /// Variant accepting an unsigned pommel offset along `-blade_axis` (`hilt_offset_m`, default `0.115 m`).
    pub fn solve_left_hand_local_with_offset(
        &mut self,
        model: &Model,
        local: &mut [(Vec3, Quat)],
        scale: &[f32],
        weight: f32,
        hilt_offset_m: f32,
    ) {
        self.solve_left_hand_local_with_signed_offset(model, local, scale, weight, -hilt_offset_m);
    }

    /// Variant accepting a **signed** grip offset along `rhand`'s `+Z` (`+blade_axis`):
    /// negative (`-0.115 m`) grips a single-blade pommel below `rhand`; positive (`+0.265 m`) grips
    /// the upper metal shaft of a double-bladed lightsaber / 2H staff above `rhand`.
    pub fn solve_left_hand_local_with_signed_offset(
        &mut self,
        model: &Model,
        local: &mut [(Vec3, Quat)],
        scale: &[f32],
        weight: f32,
        signed_hilt_offset_m: f32,
    ) {
        let w = weight.clamp(0.0, 1.0);
        if w <= 1e-4 || local.len() < model.nodes.len() || self.scratch_pos.len() != model.nodes.len() {
            return;
        }

        // 1. Evaluate current model-space FK (zero heap allocations).
        self.eval_model_fk(model, local, scale);

        // 2. Read live right-hand hilt grip position & saber blade axis (+Z local on `rhand`).
        let rhand_pos = self.scratch_pos[self.rhand_idx];
        let rhand_rot = self.scratch_rot[self.rhand_idx];
        let blade_axis = (rhand_rot * Vec3::Z).normalize_or_zero();
        if blade_axis.length_squared() < 1e-6 {
            return;
        }

        let arm_scale = self.scratch_scale[self.lbicep_idx].max(1e-3);
        let l_grip_target = rhand_pos + blade_axis * (signed_hilt_offset_m * arm_scale);
        // For positive staff offsets (`rhand +Z` points from right hand toward left hand),
        // align left radial/thumb vector toward `-blade_axis` (inward toward `rhand`) for a calm,
        // twist-free natural two-handed staff grip matching `ik_solver_v2.py`!
        let left_thumb_axis = if signed_hilt_offset_m > 0.0 {
            -blade_axis
        } else {
            blade_axis
        };

        let l_sh_pos = self.scratch_pos[self.lbicep_idx];
        let lcol_rot = self.lcollar_idx.map_or(Quat::IDENTITY, |c| self.scratch_rot[c]);
        let len1 = self.l_upper_len * arm_scale;
        let len2 = self.l_lower_len * arm_scale;

        // 3. Build a natural, flip-free elbow pole blending chest anatomical hint with current elbow bend.
        let chest_rot = self.chest_idx.map_or(Quat::IDENTITY, |c| self.scratch_rot[c]);
        let anat_pole = (chest_rot * Vec3::new(-0.62, -0.60, -0.50)).normalize_or_zero();
        let cur_elb = self.scratch_pos[self.lforearm_idx];
        let cur_wri = self.scratch_pos[self.lhandg_idx];
        let cur_span = cur_wri - l_sh_pos;
        let cur_pole = if cur_span.length_squared() > 1e-6 {
            let s_dir = cur_span.normalize();
            let v = cur_elb - l_sh_pos;
            (v - s_dir * v.dot(s_dir)).normalize_or_zero()
        } else {
            Vec3::ZERO
        };
        let pole_blend = if cur_pole.length_squared() > 0.25 && cur_pole.dot(anat_pole) > -0.25 {
            (anat_pole * 0.65 + cur_pole * 0.35).normalize_or_zero()
        } else {
            anat_pole
        };
        let l_pole = if pole_blend.length_squared() > 1e-4 {
            pole_blend
        } else {
            Vec3::new(-0.6, -0.6, -0.5).normalize()
        };

        // 4. Solve exact wrist-to-grip offset with damped fixed-point iteration (8 damped iters +
        //    1 final solve, matching `author_v2.py` so clamped wrists converge smoothly to < 0.2 mm
        //    without limit-cycle oscillation!).
        let t_lhand_scaled = self.t_lhand * arm_scale;
        let mut lw_est = l_grip_target - self.scratch_rot[self.lhandg_idx] * t_lhand_scaled;
        let mut l_elb = cur_elb;
        let mut l_wri = cur_wri;
        let mut q_lbicep_w = self.scratch_rot[self.lbicep_idx];
        let mut q_lfore_w = self.scratch_rot[self.lforearm_idx];
        let mut q_lhandg_loc = self.rest_lhandg_in_fore;
        let mut q_lhand_loc = self.q_lhand_neutral;

        let eff_max_stretch = if signed_hilt_offset_m > 0.0 {
            0.985
        } else {
            MAX_ARM_STRETCH
        };
        for iter in 0..9 {
            let (elb, wri) = solve_2bone_ik(l_sh_pos, lw_est, len1, len2, l_pole, eff_max_stretch);
            let ld1 = (elb - l_sh_pos).normalize_or_zero();
            let ld2 = (wri - elb).normalize_or_zero();
            if ld1.length_squared() < 1e-6 || ld2.length_squared() < 1e-6 {
                return;
            }
            let l_arm_x = compute_arm_hinge_x(ld1, ld2, l_pole);
            let qb_w = align_bone_world(self.l_upper_vec, Vec3::X, ld1, l_arm_x);
            let qf_w0 = align_bone_world(self.l_lower_vec, Vec3::X, ld2, l_arm_x);

            let y_lfore0 = (qf_w0 * self.l_rest_radial).normalize_or_zero();
            let (q_hg_w0, q_hl_loc) = solve_forearm_first_left_hilt_hand(
                ld2,
                left_thumb_axis,
                y_lfore0,
                self.q_lhand_neutral,
            );
            let (qf_w, q_hg_w, q_hg_loc) = transfer_wrist_twist_and_clamp(
                self.l_u_fore,
                self.rest_lhandg_in_fore,
                self.l_hand_distal_local,
                qf_w0,
                q_hg_w0,
                MAX_WRIST_BEND_DEG,
                MAX_WRIST_SWING_REST_DEG,
            );

            l_elb = elb;
            l_wri = wri;
            q_lbicep_w = qb_w;
            q_lfore_w = qf_w;
            q_lhandg_loc = q_hg_loc;
            q_lhand_loc = q_hl_loc;

            if iter < 8 {
                // Damped update prevents wrist-clamp limit-cycle oscillation and converges to < 0.2 mm!
                let lw_next = l_grip_target - q_hg_w * t_lhand_scaled;
                if lw_next.distance_squared(lw_est) < 1e-8 {
                    break;
                }
                lw_est = lw_est.lerp(lw_next, 0.55);
            }
        }
        let _ = (l_elb, l_wri);

        // 5. Compute solved local rotations with 45/55% LbicepL_g upper-arm twist sharing
        //    and optional Tier-3 50/50% LforearmL_g forearm twist sharing.
        let (q_bicep_sol, q_bicepl_sol, q_fore_sol) = self.split_bicep_twist(lcol_rot, q_lbicep_w, q_lfore_w);

        let (q_fore_final, q_forel_final, q_handg_final) = if let Some(fl) = self.lforearml_idx {
            let mut q_fore_tmp = q_fore_sol;
            let mut q_forel_tmp = self.rest_lforearml_rot;
            let q_handg_tmp = ensure_unit(self.rest_lforearml_rot.conjugate() * q_lhandg_loc);
            if let Some(pair) = self.left_forearm_twist {
                // Split axial forearm twist 50/50 onto (Lforearm_g, LforearmL_g) identically to ExtendedRigSolver!
                let u = pair.twist_axis_local;
                let q_delta_u = canonical_quat(pair.rest_upper_rot.conjugate() * q_fore_tmp);
                let (q_sw, q_tw) = decompose_swing_twist_right(q_delta_u, u);
                let q_t1 = Quat::IDENTITY.slerp(q_tw, 0.5).normalize();
                let q_t2 = ensure_unit(q_t1.conjugate() * q_tw);
                q_fore_tmp = ensure_unit(pair.rest_upper_rot * q_sw * q_t1);
                q_forel_tmp = ensure_unit(q_t2 * self.rest_lforearml_rot);
            }
            let _ = fl;
            (q_fore_tmp, Some(q_forel_tmp), q_handg_tmp)
        } else {
            (q_fore_sol, None, q_lhandg_loc)
        };

        // 6. Smoothly blend solved left-arm rotations into `local` by `w` (`0..=1`).
        blend_bone_rot(&mut local[self.lbicep_idx].1, q_bicep_sol, w);
        if let (Some(bl), Some(q_bl)) = (self.lbicepl_idx, q_bicepl_sol) {
            blend_bone_rot(&mut local[bl].1, q_bl, w);
        }
        blend_bone_rot(&mut local[self.lforearm_idx].1, q_fore_final, w);
        if let (Some(fl), Some(q_fl)) = (self.lforearml_idx, q_forel_final) {
            blend_bone_rot(&mut local[fl].1, q_fl, w);
        }
        blend_bone_rot(&mut local[self.lhandg_idx].1, q_handg_final, w);
        if let Some(lh) = self.lhand_idx {
            blend_bone_rot(&mut local[lh].1, q_lhand_loc, w);
        }
    }

    fn eval_model_fk(&mut self, model: &Model, local: &[(Vec3, Quat)], scale: &[f32]) {
        for &idx in &self.walk_order {
            let (lp, lq) = local[idx];
            let ls = scale.get(idx).copied().unwrap_or(1.0);
            if let Some(parent) = model.nodes[idx].parent {
                let pp = self.scratch_pos[parent];
                let pq = self.scratch_rot[parent];
                let ps = self.scratch_scale[parent];
                self.scratch_pos[idx] = pp + pq * (lp * ps);
                self.scratch_rot[idx] = ensure_unit(pq * lq);
                self.scratch_scale[idx] = ps * ls;
            } else {
                self.scratch_pos[idx] = lp;
                self.scratch_rot[idx] = ensure_unit(lq);
                self.scratch_scale[idx] = ls;
            }
        }
    }

    /// Exact 45%/55% upper-arm axial twist split across `(lbicep_g, lbicepl_g)` preserving
    /// elbow & wrist world position to `< 0.001 mm`.
    fn split_bicep_twist(
        &self,
        lcol_rot: Quat,
        q_bicep_w: Quat,
        q_fore_w: Quat,
    ) -> (Quat, Option<Quat>, Quat) {
        let q_bicep_local = ensure_unit(lcol_rot.conjugate() * q_bicep_w);
        if self.lbicepl_idx.is_none() {
            let q_fore_local = ensure_unit(q_bicep_w.conjugate() * q_fore_w);
            return (q_bicep_local, None, q_fore_local);
        }

        let q_delta = canonical_quat(self.rest_lbicep_rot.conjugate() * q_bicep_local);
        let (q_swing, q_twist) = decompose_swing_twist_right(q_delta, self.l_u_bicep);
        let q_t1 = Quat::IDENTITY.slerp(q_twist, 0.45).normalize();
        let q_t2 = ensure_unit(q_t1.conjugate() * q_twist);

        let q_bicep_new = ensure_unit(self.rest_lbicep_rot * q_swing * q_t1);
        let q_bicepl_new = ensure_unit(q_t2 * self.rest_lbicepl_rot);
        let q_bicepl_w = ensure_unit(lcol_rot * q_bicep_new * q_bicepl_new);
        let q_fore_local = ensure_unit(q_bicepl_w.conjugate() * q_fore_w);
        (q_bicep_new, Some(q_bicepl_new), q_fore_local)
    }
}

/// Determines whether the current combat form, weapon wield, clip, and guard state should
/// engage [`TwoHandHiltLockIK`] (`1.0`) or stay 100% untouched (`0.0`).
///
/// - **Active (`1.0`)**: Two-handed lightsaber forms (`Shii-Cho`, `Djem So / Shien`),
///   `WeaponWield::TwoHand` (double-bladed saber/staff AND non-lightsaber 2H melee such as
///   Quarterstaff / Double-Bladed Vibroblade / Force Pike when `weapon_active == true`), heavy
///   two-handed cleaves (`rk_juyo_hvy`, `rk_ls_hvy_cleave`, `rk_ls_hvy_up`, `rk_ls_hvy_spin`,
///   `rk_djm_*`), and two-handed guards & parries (`rk_ls_guard`, `rk_ls_parry`, held guard).
/// - **Inactive (`0.0`)**: 1-handed `Makashi` & `Soresu` stances/attacks, `Unarmed` /
///   `UnarmedStyle`, `DualWield`, Blasters (`rk_blaster_*`, `rk_gf_*`, `rk_gunkata_*`), Force casts
///   (`rk_force_*`, `castout*`), evades (`rk_evade*`), relaxed idles/deaths (`pause1`, `dead`),
///   and athletic locomotion (`run`, `walk`, `rk_run_saber`, `runss`, `walkss`).
pub fn two_hand_hilt_lock_target_weight(
    form: LightsaberForm,
    wield: WeaponWield,
    active_clip: &str,
    guard_active: bool,
    weapon_active: bool,
) -> f32 {
    if !weapon_active {
        return 0.0;
    }
    if matches!(wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle | WeaponWield::DualWield) {
        return 0.0;
    }

    let c = active_clip.to_ascii_lowercase();

    // Never lock hands onto real vanilla KOTOR II studio mocap clips (`g1*`, `g2a*`, `g3a*`,
    // `g4a*`, `f2a*..f4a*`, `c2a*..c4a*`, `g3r1`, `g4r1`, vanilla hit-reactions `g*d*` / `cdamages`,
    // parries/dodges/draws/runs) — runtime 2H IK must NEVER fight studio motion capture!
    if is_vanilla_mocap_clip(&c) {
        return 0.0;
    }

    // Never lock hands to hilt during Force casts, evades, blasters, heavy repeaters, player
    // throw/wrist abilities, 1H batons/short-blades, unarmed/dual-wield clips, relaxed idles/deaths,
    // or running/walking!
    if c.starts_with("rk_force_")
        || c.starts_with("castout")
        || c.starts_with("rk_evade")
        || c.starts_with("rk_ua_")
        || c.starts_with("rk_dw_")
        || c.starts_with("rk_dwm_")
        || c.starts_with("rk_blaster_")
        || c.starts_with("rk_gf_")
        || c.starts_with("rk_gunkata_")
        || c.starts_with("rk_hvy_rep_")
        || c.starts_with("rk_baton_")
        || c.starts_with("g8")
        || c.starts_with("g10")
        || matches!(
            c.as_str(),
            "run"
                | "walk"
                | "crun"
                | "cwalk"
                | "runss"
                | "walkss"
                | "runds"
                | "walkds"
                | "runst"
                | "walkst"
                | "runrf"
                | "walkrf"
                | "pause1"
                | "cpause1"
                | "dead"
                | "dead1"
                | "cdead"
                | "g2dead"
                | "g3dead"
                | "g8dead"
                | "rk_run_saber"
                | "rk_run_unarmed"
                | "rk_dw_run"
                | "rk_dwm_run"
                | "rk_st_run"
                | "rk_stance_unarmed"
                | "rk_stance_unarmed_style"
                | "rk_throw_grenade"
                | "rk_ls_throw"
                | "rk_wrist_rocket"
                | "rk_axe_l1"
                | "rk_nim_hvy"
                | "throwgren"
                | "throwgren1"
                | "throwsab"
                | "throwsablp"
                | "rk_jab"
                | "rk_cross"
                | "rk_elbow"
                | "rk_backfist"
                | "rk_low_sweep"
                | "rk_roundhouse"
                | "rk_knee"
                | "rk_spin_heel"
        )
    {
        return 0.0;
    }

    // Double-bladed saberstaff (`rk_st_*`) and single-ended polearm (`rk_pole_*`) clips always
    // engage wide two-handed shaft lock (+0.245 m along `+blade_axis`).
    if c.starts_with("rk_st_") || c.starts_with("rk_pole_") {
        return 1.0;
    }

    // Explicit 1-handed clips and single-blade flourish/spin/acrobatic clips stay strictly 1-handed
    // (or follow their authored 1H/2H keyframe transitions without runtime IK welding the left hand
    // onto the saber pommel mid-twirl!).
    if c.starts_with("rk_mak_")
        || c.starts_with("rk_sor_")
        || matches!(
            c.as_str(),
            "g2r2"
                | "g2r3"
                | "rk_ls_hvy_thrust"
                | "rk_ls_l3"
                | "rk_ls_l4"
                | "rk_ls_hvy_spin"
                | "rk_juyo_spin"
                | "rk_ls_dodge_atk"
                | "rk_ata_spin"
                | "rk_ata_leap"
                | "rk_ata_butterfly"
                | "rk_ata_somersault"
                | "rk_ata_backflip"
        )
    {
        if matches!(wield, WeaponWield::TwoHand) {
            return 1.0;
        }
        return if guard_active || c == "rk_ls_guard" || c == "rk_ls_parry" { 1.0 } else { 0.0 };
    }

    // Explicit two-handed guard, parry, heavy cleaves, Djem So, Juyo heavy/flurry, and 2H wield!
    if guard_active
        || matches!(wield, WeaponWield::TwoHand)
        || c.starts_with("rk_djm_")
        || c.starts_with("rk_stance_shiicho")
        || c.starts_with("rk_stance_shien")
        || matches!(
            c.as_str(),
            "rk_ls_guard"
                | "rk_ls_parry"
                | "rk_ls_hvy_cleave"
                | "rk_ls_hvy_up"
                | "rk_axe_hvy"
                | "rk_juyo_hvy"
                | "rk_juyo_flurry"
                | "g2r1"
                | "g2r5"
        )
    {
        return 1.0;
    }

    // Form-level two-handed combat stance/combo lock (`Shii-Cho` and `Djem So / Shien`).
    if matches!(form, LightsaberForm::ShiiCho | LightsaberForm::Shien) {
        return 1.0;
    }

    0.0
}

/// Returns `true` for stock KOTOR II studio mocap clips whose arms are already authored by
/// optical motion capture and must NOT be overridden by runtime [`TwoHandHiltLockIK`].
///
/// Explicitly excludes the 7 Redeemed Lightsaber Form guards (`g2r1`..`g2r7`) which are overridden
/// in `s_redeemed_combat.mdl` and governed by the form/wield rules below.
#[inline]
fn is_vanilla_mocap_clip(c: &str) -> bool {
    c.starts_with("g1")
        || c.starts_with("g2a")
        || c.starts_with("g3a")
        || c.starts_with("g4a")
        || c.starts_with("f2a")
        || c.starts_with("f3a")
        || c.starts_with("f4a")
        || c.starts_with("f10")
        || c.starts_with("c2a")
        || c.starts_with("c3a")
        || c.starts_with("c4a")
        || c.starts_with("c10")
        || c.starts_with("m2")
        || c.starts_with("m3")
        || c.starts_with("m4")
        || c.starts_with("m10")
        || c.starts_with("b5")
        || c.starts_with("b6")
        || c.starts_with("b7")
        || c.starts_with("b9")
        || c.starts_with("b11")
        || c.starts_with("g2d")
        || c.starts_with("g3d")
        || c.starts_with("g4d")
        || c.starts_with("g5")
        || c.starts_with("g6")
        || c.starts_with("g7")
        || c.starts_with("g9")
        || c.starts_with("g2g")
        || c.starts_with("g3g")
        || c.starts_with("g4g")
        || c.starts_with("g2w")
        || c.starts_with("g3w")
        || c.starts_with("g4w")
        || c.starts_with("g2f")
        || c.starts_with("g3f")
        || c.starts_with("g4f")
        || c.starts_with("c2p")
        || c.starts_with("c3p")
        || c.starts_with("c4p")
        || c.starts_with("c2d")
        || c.starts_with("c3d")
        || c.starts_with("c4d")
        || c.starts_with("f2p")
        || c.starts_with("f3p")
        || c.starts_with("f4p")
        || c.starts_with("f2d")
        || c.starts_with("f3d")
        || c.starts_with("f4d")
        || matches!(c, "g3r1" | "g4r1" | "cdamages" | "fblock" | "deflect")
}

/// Archetype-aware variant of [`two_hand_hilt_lock_target_weight`]: guarantees 1H Stun Batons &
/// Short Blades (`MeleeWeaponArchetype::BatonShortBlade`) NEVER weld the left hand onto the short
/// grip (even when standing in Shii-Cho/Djem So ready stances), while keeping Polearms, Battleaxe
/// heavies, and two-handed Lightsabers properly locked.
pub fn two_hand_hilt_lock_target_weight_for_archetype(
    form: LightsaberForm,
    wield: WeaponWield,
    archetype: MeleeWeaponArchetype,
    active_clip: &str,
    guard_active: bool,
    weapon_active: bool,
) -> f32 {
    if archetype == MeleeWeaponArchetype::BatonShortBlade {
        return 0.0;
    }
    two_hand_hilt_lock_target_weight(form, wield, active_clip, guard_active, weapon_active)
}

// ============================================================================
// Pure Analytical Math Helpers (matching `ik_solver_v2.py` conventions 1:1)
// ============================================================================

#[inline]
fn ensure_unit(q: Quat) -> Quat {
    if q.is_finite() && q.length_squared() > 1e-12 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

#[inline]
fn canonical_quat(q: Quat) -> Quat {
    let q = ensure_unit(q);
    if q.w < 0.0 { -q } else { q }
}

#[inline]
fn blend_bone_rot(dst: &mut Quat, target: Quat, w: f32) {
    if w >= 0.9999 {
        *dst = ensure_unit(target);
    } else if w > 1e-4 {
        *dst = ensure_unit(*dst).slerp(ensure_unit(target), w).normalize();
    }
}

/// Decomposes `q = q_swing * q_twist` where `q_twist` is a pure rotation about unit `axis`.
#[inline]
fn decompose_swing_twist_right(q: Quat, axis: Vec3) -> (Quat, Quat) {
    let q = canonical_quat(q);
    let u = axis.normalize_or_zero();
    if u.length_squared() < 1e-6 {
        return (q, Quat::IDENTITY);
    }
    let v = Vec3::new(q.x, q.y, q.z);
    let proj = u * v.dot(u);
    let raw_tw = Quat::from_xyzw(proj.x, proj.y, proj.z, q.w);
    let q_twist = if raw_tw.length_squared() > 1e-12 {
        canonical_quat(raw_tw)
    } else {
        Quat::IDENTITY
    };
    let q_swing = ensure_unit(q * q_twist.conjugate());
    (q_swing, q_twist)
}

/// Decomposes `q = q_twist * q_swing` where `q_twist` is a pure rotation about unit `axis`.
#[inline]
fn decompose_twist_swing_left(q: Quat, axis: Vec3) -> (Quat, Quat) {
    let q = canonical_quat(q);
    let u = axis.normalize_or_zero();
    if u.length_squared() < 1e-6 {
        return (Quat::IDENTITY, q);
    }
    let v = Vec3::new(q.x, q.y, q.z);
    let proj = u * v.dot(u);
    let raw_tw = Quat::from_xyzw(proj.x, proj.y, proj.z, q.w);
    let q_twist = if raw_tw.length_squared() > 1e-12 {
        canonical_quat(raw_tw)
    } else {
        Quat::IDENTITY
    };
    let q_swing = ensure_unit(q_twist.conjugate() * q);
    (q_twist, q_swing)
}

/// Analytical 2-bone IK returning `(elbow_pos, clamped_wrist_pos)`.
fn solve_2bone_ik(
    origin: Vec3,
    target: Vec3,
    len1: f32,
    len2: f32,
    pole_dir: Vec3,
    max_stretch: f32,
) -> (Vec3, Vec3) {
    let to_tgt = target - origin;
    let dist = to_tgt.length();
    let min_d = (len1 - len2).abs() + 0.02;
    let max_d = (len1 + len2) * max_stretch;
    let (dir_v, eff_dist) = if dist < 1e-6 {
        (Vec3::NEG_Z, min_d)
    } else {
        (to_tgt / dist, dist.clamp(min_d, max_d))
    };
    let end_pos = origin + dir_v * eff_dist;

    let cos_a = ((len1 * len1 + eff_dist * eff_dist - len2 * len2) / (2.0 * len1 * eff_dist)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

    let mut pole = pole_dir - dir_v * pole_dir.dot(dir_v);
    if pole.length_squared() < 1e-10 {
        let alt = if dir_v.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        pole = alt - dir_v * alt.dot(dir_v);
    }
    pole = pole.normalize();

    let mid_pos = origin + dir_v * (len1 * cos_a) + pole * (len1 * sin_a);
    (mid_pos, end_pos)
}

/// Smooth elbow-hinge axis perpendicular to the arm plane (zero 180° flip near extension).
fn compute_arm_hinge_x(d1: Vec3, d2: Vec3, pole_w: Vec3) -> Vec3 {
    let mut arm_x = d1.cross(-pole_w);
    let bend_n = d1.cross(d2);
    if arm_x.length() < 0.05 && bend_n.length() > 1e-4 {
        arm_x = bend_n;
    } else if arm_x.length() < 1e-4 {
        arm_x = Vec3::X;
    }
    arm_x = arm_x.normalize();
    if bend_n.length() > 0.18 && arm_x.dot(bend_n) < 0.0 {
        arm_x = -arm_x;
    }
    arm_x
}

/// Computes world rotation `q` such that `q * u_local_dir == target_dir` and `q * local_x_perp == world_x_perp`.
fn align_bone_world(u_local_dir: Vec3, local_x_hint: Vec3, target_dir: Vec3, world_x_hint: Vec3) -> Quat {
    let ul = u_local_dir.normalize();
    let td = target_dir.normalize();

    let lz = -ul;
    let mut lx = local_x_hint - lz * local_x_hint.dot(lz);
    if lx.length_squared() < 1e-10 {
        let fb = if lz.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
        lx = fb - lz * fb.dot(lz);
    }
    lx = lx.normalize();
    let ly = lz.cross(lx).normalize();

    let wz = -td;
    let mut wx = world_x_hint - wz * world_x_hint.dot(wz);
    if wx.length_squared() < 1e-10 {
        let fb = if wz.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
        wx = fb - wz * fb.dot(wz);
    }
    wx = wx.normalize();
    let wy = wz.cross(wx).normalize();

    let m_local = Mat3::from_cols(lx, ly, lz);
    let m_world = Mat3::from_cols(wx, wy, wz);
    Quat::from_mat3(&(m_world * m_local.transpose())).normalize()
}

fn smoothstep_range(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// C1 physiological forearm pronation/supination limiter mapping `[-180, +180] -> [-92, +92]` deg
/// (matches `ik_solver_v2.py` 1:1 with smooth `[76, 134]` saturation plateau so diagonal saberstaff
/// grips never oscillate or prematurely flip near 112°).
fn limit_forearm_pronation(alpha_deg: f32) -> f32 {
    let sgn = if alpha_deg >= 0.0 { 1.0 } else { -1.0 };
    let u = alpha_deg.abs();
    let val = if u <= 76.0 {
        u
    } else if u <= 104.0 {
        let t = (u - 76.0) / 28.0;
        76.0 + 16.0 * (t * std::f32::consts::FRAC_PI_2).sin()
    } else if u <= 134.0 {
        92.0
    } else {
        92.0 * (1.0 - smoothstep_range(134.0, 180.0, u))
    };
    sgn * val
}

/// Forearm-first left-hand lightsaber hilt alignment (`-Z` distal, `+Y` radial/blade, `+X` palm).
fn solve_forearm_first_left_hilt_hand(
    f_dir: Vec3,
    b_dir_w: Vec3,
    y_fore_0: Vec3,
    q_lhand_neutral: Quat,
) -> (Quat, Quat) {
    let f_dir = f_dir.normalize();
    let b_dir = b_dir_w.normalize();

    let mut y_ref = y_fore_0 - f_dir * y_fore_0.dot(f_dir);
    if y_ref.length_squared() < 1e-8 {
        let alt = if f_dir.z.abs() < 0.9 { Vec3::Z } else { Vec3::Y };
        y_ref = alt - f_dir * alt.dot(f_dir);
    }
    y_ref = y_ref.normalize();

    let b_perp = b_dir - f_dir * b_dir.dot(f_dir);
    let b_perp_len = b_perp.length();
    let alpha_raw_deg = if b_perp_len > 1e-4 {
        let b_unit = b_perp / b_perp_len;
        let sin_a = f_dir.dot(y_ref.cross(b_unit));
        let cos_a = y_ref.dot(b_unit).clamp(-1.0, 1.0);
        sin_a.atan2(cos_a).to_degrees()
    } else {
        0.0
    };

    let collin_w = smoothstep_range(0.12, 0.46, b_perp_len);
    let alpha_total = (limit_forearm_pronation(alpha_raw_deg) * collin_w).clamp(-92.0, 92.0);
    let y_hand_raw = (Quat::from_axis_angle(f_dir, alpha_total.to_radians()) * y_ref).normalize();

    let z_hand = -f_dir;
    let x_raw = f_dir.cross(y_hand_raw);
    let x_hand = if x_raw.length_squared() > 1e-10 { x_raw.normalize() } else { Vec3::X };
    let y_hand = z_hand.cross(x_hand).normalize();

    let q_handg_neutral = Quat::from_mat3(&Mat3::from_cols(x_hand, y_hand, z_hand)).normalize();

    // Measure in-plane blade angle (neutral 85 deg) and split cleanly across wrist ulnar/radial tilt + finger play.
    let b_f = b_dir.dot(f_dir);
    let b_y = b_dir.dot(y_hand).max(0.0);
    let theta_deg = b_y.atan2(b_f).to_degrees();
    let delta = theta_deg - 85.0;
    let (w_min, w_max) = (-26.0_f32, 22.0_f32);
    let (f_min, f_max) = (-27.0_f32, 16.0_f32);
    let (w_tilt, f_tilt) = if delta < 0.0 {
        let wt0 = (delta * 0.48).max(w_min);
        let ft = (delta - wt0).max(f_min);
        let wt = (delta - ft).max(w_min);
        (wt, ft)
    } else {
        let wt0 = (delta * 0.56).min(w_max);
        let ft = (delta - wt0).min(f_max);
        let wt = (delta - ft).min(w_max);
        (wt, ft)
    };

    let q_handg_w = (q_handg_neutral * Quat::from_rotation_x(w_tilt.to_radians())).normalize();
    let q_hand_local = (Quat::from_rotation_x(f_tilt.to_radians()) * q_lhand_neutral).normalize();
    (q_handg_w, q_hand_local)
}

/// Transfers 100% of wrist axial twist into the forearm around `u_fore` (`0.0°` wrist twist,
/// `0.000 mm` wrist drift) and enforces a hard anatomical wrist bend cone (`<= max_bend_u_deg`).
fn transfer_wrist_twist_and_clamp(
    u_fore: Vec3,
    q_rest_handg: Quat,
    hand_distal_local: Vec3,
    q_fore_w: Quat,
    q_handg_w: Quat,
    max_bend_u_deg: f32,
    max_swing_rest_deg: f32,
) -> (Quat, Quat, Quat) {
    let q_loc = ensure_unit(q_fore_w.conjugate() * q_handg_w);
    let q_delta_fore = canonical_quat(q_loc * q_rest_handg.conjugate());

    // Exact left-twist / right-swing decomposition: q_delta_fore = q_tw * q_sw around u_fore.
    let (q_tw, q_sw) = decompose_twist_swing_left(q_delta_fore, u_fore);

    // Transfer 100% of axial pronation/supination twist into forearm strictly about u_fore.
    let q_fore_w_new = ensure_unit(q_fore_w * q_tw);

    // Clamp swing angle strictly within anatomical cone while keeping 0.0 deg wrist axial twist!
    let (mut sw_axis, mut sw_ang) = canonical_quat(q_sw).to_axis_angle();
    if sw_ang > std::f32::consts::PI {
        sw_ang = std::f32::consts::TAU - sw_ang;
        sw_axis = -sw_axis;
    }
    sw_ang = sw_ang.min(max_swing_rest_deg.to_radians());

    let mut q_sw_c = if sw_ang > 1e-6 {
        Quat::from_axis_angle(sw_axis, sw_ang).normalize()
    } else {
        Quat::IDENTITY
    };
    let mut q_loc_c = ensure_unit(q_sw_c * q_rest_handg);
    let distal_c = (q_loc_c * hand_distal_local).normalize_or_zero();
    let bend_u = u_fore.dot(distal_c).clamp(-1.0, 1.0).acos();
    let max_bend_rad = max_bend_u_deg.to_radians();

    if bend_u > max_bend_rad && sw_ang > 1e-6 {
        let mut lo = 0.0_f32;
        let mut hi = sw_ang;
        for _ in 0..12 {
            let mid = 0.5 * (lo + hi);
            let q_try = ensure_unit(Quat::from_axis_angle(sw_axis, mid) * q_rest_handg);
            let d_try = (q_try * hand_distal_local).normalize_or_zero();
            if u_fore.dot(d_try).clamp(-1.0, 1.0).acos() <= max_bend_rad {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        q_sw_c = Quat::from_axis_angle(sw_axis, lo).normalize();
        q_loc_c = ensure_unit(q_sw_c * q_rest_handg);
    }

    let q_handg_w_new = ensure_unit(q_fore_w_new * q_loc_c);
    (q_fore_w_new, q_handg_w_new, q_loc_c)
}

/// Which hand (`Right` or `Left`) [`HandGripPoseSolver`] poses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandSide {
    Right,
    Left,
}

/// Expressive runtime hand pose preset driven onto all 20 KOTOR II finger bones
/// (`{r,l}{a,b,c,d}fngr{b,t}_g` + `{r,l}thumb{b,t}_g`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandGripMode {
    /// Tight cylindrical lightsaber/weapon hilt wrap (fingers + anatomically opposed thumb
    /// locked cleanly around the 0.016 m hilt with zero floating C-claw gap!).
    SaberGrip,
    /// Blaster pistol / rifle trigger grip (index finger curved along trigger, middle/ring/pinky
    /// wrapped firmly around pistol grip, thumb seated along frame).
    BlasterGrip,
    /// Tight clenched martial-arts fist (unarmed combat strikes & boxing guard).
    MartialFist,
    /// Splayed open palm for Force Push / Wave / Stasis / Healing casts.
    ForceOpen,
    /// Dramatic dark-side curved talon claw for Force Lightning / Storm / Kill / Drain.
    ForceClaw,
    /// Soft natural relaxed curl for idle / off-hand poise.
    Relaxed,
}

#[derive(Clone, Copy, Debug)]
struct FingerBoneSlot {
    idx: usize,
    rest_rot: Quat,
}

#[derive(Clone, Copy, Debug, Default)]
struct HandFingerChain {
    /// Index, middle, ring, pinky proximal (`fngrb_g`) and distal (`fngrt_g`) pairs.
    fingers: [(Option<FingerBoneSlot>, Option<FingerBoneSlot>); 4],
    thumb_base: Option<FingerBoneSlot>,
    thumb_tip: Option<FingerBoneSlot>,
}

impl HandFingerChain {
    fn is_empty(&self) -> bool {
        self.fingers.iter().all(|(b, t)| b.is_none() && t.is_none())
            && self.thumb_base.is_none()
            && self.thumb_tip.is_none()
    }
}

/// Zero-allocation runtime finger-wrapping solver for KOTOR II / Tier-3 `PR_Human_v1` hands.
///
/// Guarantees that lightsaber-wielding characters (both player Exile AND armed NPCs such as
/// Visas Marr, Sith Marauder, or Mandalore, even during stock KOTOR II clips that omit finger
/// tracks!) physically wrap all 4 fingers and the opposed thumb cleanly around the weapon hilt,
/// clench tight fists during unarmed strikes, and open/claw cleanly during Force casts.
#[derive(Clone, Debug, Default)]
pub struct HandGripPoseSolver {
    right: HandFingerChain,
    left: HandFingerChain,
}

impl HandGripPoseSolver {
    /// Auto-discovers all 20 KOTOR II finger bones and their rest rotations on `model`.
    pub fn from_model(model: &Model) -> Self {
        let rest = AnimPose::rest(model);
        let find_slot = |name: &str| -> Option<FingerBoneSlot> {
            let idx = model.find(name)?;
            Some(FingerBoneSlot { idx, rest_rot: ensure_unit(rest.local[idx].1) })
        };
        let build_side = |prefix: char| -> HandFingerChain {
            let mut chain = HandFingerChain::default();
            for (i, letter) in ['a', 'b', 'c', 'd'].iter().enumerate() {
                let bname = format!("{prefix}{letter}fngrb_g");
                let tname = format!("{prefix}{letter}fngrt_g");
                chain.fingers[i] = (find_slot(&bname), find_slot(&tname));
            }
            chain.thumb_base = find_slot(&format!("{prefix}thumbb_g"));
            chain.thumb_tip = find_slot(&format!("{prefix}thumbt_g"));
            chain
        };
        Self { right: build_side('r'), left: build_side('l') }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.right.is_empty() && self.left.is_empty()
    }

    /// Applies `mode` to `side` on `pose` with blend weight `weight` (`0.0..=1.0`, zero allocations).
    pub fn apply_hand(&self, side: HandSide, mode: HandGripMode, weight: f32, pose: &mut AnimPose) {
        self.apply_hand_local(side, mode, weight, &mut pose.local);
    }

    /// Applies `mode` directly to a local `(pos, rot)` pose slice (works for both `AnimPose` and `Instance`!).
    pub fn apply_hand_local(&self, side: HandSide, mode: HandGripMode, weight: f32, local: &mut [(Vec3, Quat)]) {
        let w = weight.clamp(0.0, 1.0);
        if w <= 1e-4 {
            return;
        }
        let chain = match side {
            HandSide::Right => &self.right,
            HandSide::Left => &self.left,
        };
        if chain.is_empty() {
            return;
        }

        // Exact mathematically verified curl angles (degrees around local +Y by -deg) for pmbin/p_visasbb!
        let (finger_curls, thumb_base_deg, thumb_tip_deg): ([(f32, f32); 4], (f32, f32, f32), (f32, f32, f32)) =
            match mode {
                HandGripMode::SaberGrip => (
                    match side {
                        HandSide::Right => [(88.0, 96.0), (90.0, 98.0), (92.0, 100.0), (94.0, 100.0)],
                        HandSide::Left => [(76.0, 88.0), (78.0, 90.0), (80.0, 92.0), (82.0, 92.0)],
                    },
                    match side {
                        HandSide::Right => (50.0, 26.0, -40.0),
                        HandSide::Left => (34.0, 14.0, -22.0),
                    },
                    match side {
                        HandSide::Right => (62.0, 38.0, 0.0),
                        HandSide::Left => (44.0, 28.0, 0.0),
                    },
                ),
                HandGripMode::BlasterGrip => (
                    match side {
                        HandSide::Right => [(24.0, 32.0), (84.0, 92.0), (88.0, 96.0), (92.0, 98.0)],
                        HandSide::Left => [(22.0, 30.0), (78.0, 88.0), (82.0, 90.0), (86.0, 92.0)],
                    },
                    match side {
                        HandSide::Right => (38.0, 20.0, -32.0),
                        HandSide::Left => (28.0, 14.0, -20.0),
                    },
                    match side {
                        HandSide::Right => (34.0, 22.0, 0.0),
                        HandSide::Left => (26.0, 18.0, 0.0),
                    },
                ),
                HandGripMode::MartialFist => (
                    [(88.0, 96.0), (90.0, 96.0), (92.0, 98.0), (94.0, 98.0)],
                    match side {
                        HandSide::Right => (18.0, 28.0, -36.0),
                        HandSide::Left => (26.0, 26.0, -44.0),
                    },
                    match side {
                        HandSide::Right => (68.0, 50.0, 0.0),
                        HandSide::Left => (58.0, 48.0, 0.0),
                    },
                ),
                HandGripMode::ForceOpen => (
                    [(-8.0, -4.0), (-10.0, -6.0), (-8.0, -4.0), (-4.0, -2.0)],
                    (match side { HandSide::Right => -6.0, HandSide::Left => 6.0 }, 0.0, 0.0),
                    (-6.0, 0.0, 0.0),
                ),
                HandGripMode::ForceClaw => (
                    [(30.0, 42.0), (36.0, 48.0), (44.0, 52.0), (50.0, 56.0)],
                    (match side { HandSide::Right => 10.0, HandSide::Left => 12.0 }, 8.0, -14.0),
                    (22.0, 12.0, 0.0),
                ),
                HandGripMode::Relaxed => (
                    [(10.0, 12.0), (13.0, 15.0), (16.0, 18.0), (19.0, 22.0)],
                    (match side { HandSide::Right => 4.0, HandSide::Left => 6.0 }, 6.0, -8.0),
                    (10.0, 8.0, 0.0),
                ),
            };

        let blend_slot = |slot: FingerBoneSlot, q_delta: Quat, local: &mut [(Vec3, Quat)]| {
            if slot.idx >= local.len() {
                return;
            }
            let target = ensure_unit(slot.rest_rot * q_delta);
            let cur = ensure_unit(local[slot.idx].1);
            let mut tgt = target;
            if cur.dot(tgt) < 0.0 {
                tgt = -tgt;
            }
            local[slot.idx].1 = if w >= 0.999 { tgt } else { cur.slerp(tgt, w).normalize() };
        };

        for (i, &(bc, tc)) in finger_curls.iter().enumerate() {
            if let Some(bs) = chain.fingers[i].0 {
                blend_slot(bs, Quat::from_rotation_y((-bc).to_radians()), local);
            }
            if let Some(ts) = chain.fingers[i].1 {
                blend_slot(ts, Quat::from_rotation_y((-tc).to_radians()), local);
            }
        }
        if let Some(tb) = chain.thumb_base {
            let qb = (Quat::from_rotation_x(thumb_base_deg.0.to_radians())
                * Quat::from_rotation_y(thumb_base_deg.1.to_radians())
                * Quat::from_rotation_z(thumb_base_deg.2.to_radians()))
            .normalize();
            blend_slot(tb, qb, local);
        }
        if let Some(tt) = chain.thumb_tip {
            let qt = (Quat::from_rotation_x(thumb_tip_deg.0.to_radians())
                * Quat::from_rotation_y(thumb_tip_deg.1.to_radians())
                * Quat::from_rotation_z(thumb_tip_deg.2.to_radians()))
            .normalize();
            blend_slot(tt, qt, local);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Game, NODE_HEADER, Node, Part};

    fn make_node(name: &str, parent: Option<usize>, pos: [f32; 3], orient_wxyz: [f32; 4]) -> Node {
        Node {
            flags: NODE_HEADER,
            supernode: 0,
            name_index: 0,
            name: name.to_string(),
            parent,
            children: Vec::new(),
            position: pos,
            orientation: orient_wxyz,
            controllers: Vec::new(),
            part: Part::None,
        }
    }

    fn quat_wxyz(q: Quat) -> [f32; 4] {
        [q.w, q.x, q.y, q.z]
    }

    fn build_rig(tier3: bool) -> Model {
        let mut nodes: Vec<Node> = Vec::new();
        let mut add = |name: &str, parent: Option<usize>, pos: [f32; 3], q: Quat| -> usize {
            let idx = nodes.len();
            nodes.push(make_node(name, parent, pos, quat_wxyz(q)));
            if let Some(p) = parent {
                nodes[p].children.push(idx);
            }
            idx
        };

        let root = add("rootdummy", None, [0.0, 0.0, 1.126], Quat::IDENTITY);
        let torso = add("torso_g", Some(root), [0.0, -0.039, 0.013], Quat::IDENTITY);
        let torso_upr = if tier3 {
            let mid = add("torsoMid_g", Some(torso), [0.0, -0.009, 0.052], Quat::IDENTITY);
            add("torsoUpr_g", Some(mid), [0.0, -0.010, 0.053], Quat::IDENTITY)
        } else {
            add("torsoUpr_g", Some(torso), [0.0, -0.019, 0.105], Quat::IDENTITY)
        };

        // Right arm (PMBIM-accurate dimensions)
        let rcollar = add("Rcollar_g", Some(torso_upr), [0.165, 0.0, 0.220], Quat::IDENTITY);
        let rbicep = add("Rbicep_g", Some(rcollar), [0.045, 0.0, 0.0], Quat::IDENTITY);
        let rbicepl = add("RbicepL_g", Some(rbicep), [0.0, 0.0, -0.145], Quat::IDENTITY);
        let rforearm = add("Rforearm_g", Some(rbicepl), [0.0, 0.0, -0.145], Quat::IDENTITY);
        let rhandg = if tier3 {
            let rforel = add("RforearmL_g", Some(rforearm), [0.0, 0.0, -0.130], Quat::IDENTITY);
            add("Rhand_g", Some(rforel), [0.0, 0.0, -0.130], Quat::IDENTITY)
        } else {
            add("Rhand_g", Some(rforearm), [0.0, 0.0, -0.260], Quat::IDENTITY)
        };
        let q_rhand_grip = Quat::from_xyzw(-0.6728, 0.0091, -0.0264, 0.7393).normalize();
        let _rhand = add("rhand", Some(rhandg), [0.0, 0.015, -0.075], q_rhand_grip);

        // Left arm (PMBIM-accurate dimensions)
        let lcollar = add("Lcollar_g", Some(torso_upr), [-0.165, 0.0, 0.220], Quat::IDENTITY);
        let lbicep = add("Lbicep_g", Some(lcollar), [-0.045, 0.0, 0.0], Quat::IDENTITY);
        let lbicepl = add("LbicepL_g", Some(lbicep), [0.0, 0.0, -0.145], Quat::IDENTITY);
        let lforearm = add("Lforearm_g", Some(lbicepl), [0.0, 0.0, -0.145], Quat::IDENTITY);
        let lhandg = if tier3 {
            let lforel = add("LforearmL_g", Some(lforearm), [0.0, 0.0, -0.130], Quat::IDENTITY);
            add("Lhand_g", Some(lforel), [0.0, 0.0, -0.130], Quat::IDENTITY)
        } else {
            add("Lhand_g", Some(lforearm), [0.0, 0.0, -0.260], Quat::IDENTITY)
        };
        let q_lhand_grip = Quat::from_xyzw(
            Q_LHAND_GRIP_WXYZ[1],
            Q_LHAND_GRIP_WXYZ[2],
            Q_LHAND_GRIP_WXYZ[3],
            Q_LHAND_GRIP_WXYZ[0],
        )
        .normalize();
        let _lhand = add("lhand", Some(lhandg), [0.0, 0.015, -0.075], q_lhand_grip);

        let names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
        Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: if tier3 { "pmbim_tier3" } else { "pmbim_2004" }.into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.06,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names,
            nodes,
            animations: Vec::new(),
        }
    }

    #[test]
    fn stock_2004_model_is_zero_cost_noop() {
        let model = build_rig(false);
        let solver = ExtendedRigSolver::from_model(&model);
        assert!(solver.is_empty());
        assert!(!solver.has_left_forearm_twist());
        assert!(!solver.has_right_forearm_twist());
        assert!(!solver.has_mid_spine());

        let mut pose = AnimPose::rest(&model);
        let rf = model.find("Rforearm_g").unwrap();
        let tu = model.find("torsoUpr_g").unwrap();
        pose.local[rf].1 = Quat::from_rotation_z(1.2);
        pose.local[tu].1 = Quat::from_rotation_x(0.4);
        let before = pose.clone();
        solver.solve(&mut pose);
        assert_eq!(pose, before, "stock 2004 model pose must stay bit-identical");
    }

    #[test]
    fn forearm_twist_splits_50_50_with_zero_wrist_drift() {
        let model = build_rig(true);
        let solver = ExtendedRigSolver::from_model(&model);
        assert!(solver.has_right_forearm_twist());
        assert!(solver.has_left_forearm_twist());

        let rf = model.find("Rforearm_g").unwrap();
        let rfl = model.find("RforearmL_g").unwrap();
        let rhg = model.find("Rhand_g").unwrap();
        let rh = model.find("rhand").unwrap();

        // Combine 40 deg elbow flexion swing (X) + 84 deg axial pronation twist (Z)!
        let mut pose = AnimPose::rest(&model);
        let swing = Quat::from_rotation_x(40.0_f32.to_radians());
        let twist = Quat::from_rotation_z(84.0_f32.to_radians());
        pose.local[rf].1 = (swing * twist).normalize();

        let world_before = pose.world(&model);
        let wrist_pos_before = world_before[rhg].w_axis.truncate();
        let rhand_pos_before = world_before[rh].w_axis.truncate();
        let wrist_rot_before = Quat::from_mat4(&world_before[rhg]).normalize();

        solver.solve(&mut pose);

        // Verify 50/50 axial twist split (42 deg on Rforearm_g, 42 deg on RforearmL_g)!
        let u = Vec3::NEG_Z;
        let (_, tw_u) = decompose_swing_twist_right(pose.local[rf].1, u);
        let (_, tw_l) = decompose_swing_twist_right(pose.local[rfl].1, u);
        let ang_u = tw_u.angle_between(Quat::IDENTITY).to_degrees();
        let ang_l = tw_l.angle_between(Quat::IDENTITY).to_degrees();
        assert!((ang_u - 42.0).abs() < 0.05, "upper forearm twist should be 42 deg, got {ang_u:.3}");
        assert!((ang_l - 42.0).abs() < 0.05, "lower forearmL twist should be 42 deg, got {ang_l:.3}");

        // Verify exact wrist & weapon-mount position preservation (< 0.1 mm drift)!
        let world_after = pose.world(&model);
        let wrist_drift_mm = world_after[rhg].w_axis.truncate().distance(wrist_pos_before) * 1000.0;
        let rhand_drift_mm = world_after[rh].w_axis.truncate().distance(rhand_pos_before) * 1000.0;
        let wrist_rot_err_deg = Quat::from_mat4(&world_after[rhg])
            .normalize()
            .angle_between(wrist_rot_before)
            .to_degrees();
        assert!(wrist_drift_mm < 0.1, "wrist drift {wrist_drift_mm:.5} mm >= 0.1 mm");
        assert!(rhand_drift_mm < 0.1, "rhand drift {rhand_drift_mm:.5} mm >= 0.1 mm");
        assert!(wrist_rot_err_deg < 0.01, "wrist orientation err {wrist_rot_err_deg:.5} deg");

        // Verify idempotency: running a second pass does not alter the split!
        let once = pose.clone();
        solver.solve(&mut pose);
        assert!(pose.local[rf].1.angle_between(once.local[rf].1) < 1e-5);
        assert!(pose.local[rfl].1.angle_between(once.local[rfl].1) < 1e-5);
    }

    #[test]
    fn mid_spine_split_preserves_exact_sum_45_55() {
        let model = build_rig(true);
        let solver = ExtendedRigSolver::from_model(&model);
        assert!(solver.has_mid_spine());

        let mid = model.find("torsoMid_g").unwrap();
        let upr = model.find("torsoUpr_g").unwrap();

        let mut pose = AnimPose::rest(&model);
        // Simulate an s_female02 animation rotating torsoUpr_g by combined yaw + forward bend (50 deg total).
        let q_anim = (Quat::from_rotation_z(34.0_f32.to_radians())
            * Quat::from_rotation_x(26.0_f32.to_radians()))
        .normalize();
        pose.local[upr].1 = q_anim;

        let total_ang_before = q_anim.angle_between(Quat::IDENTITY).to_degrees();
        solver.solve(&mut pose);

        let q_mid_after = pose.local[mid].1;
        let q_upr_after = pose.local[upr].1;
        let q_combined = (q_mid_after * q_upr_after).normalize();
        let sum_err_deg = q_combined.angle_between(q_anim).to_degrees();
        assert!(sum_err_deg < 0.01, "MidSpineSplit combined sum error {sum_err_deg:.5} deg");

        let mid_ang = q_mid_after.angle_between(Quat::IDENTITY).to_degrees();
        let upr_ang = q_upr_after.angle_between(Quat::IDENTITY).to_degrees();
        assert!(
            (mid_ang / total_ang_before - 0.45).abs() < 1e-3,
            "torsoMid_g should get 45% (got {:.3})",
            mid_ang / total_ang_before
        );
        assert!(
            (upr_ang / total_ang_before - 0.55).abs() < 1e-3,
            "torsoUpr_g should get 55% (got {:.3})",
            upr_ang / total_ang_before
        );

        // Idempotent on second call!
        let once = pose.clone();
        solver.solve(&mut pose);
        assert!(pose.local[mid].1.angle_between(once.local[mid].1) < 1e-5);
        assert!(pose.local[upr].1.angle_between(once.local[upr].1) < 1e-5);
    }

    #[test]
    fn two_hand_hilt_lock_ik_converges_sub_millimeter_and_blends_smoothly() {
        for tier3 in [false, true] {
            let model = build_rig(tier3);
            let mut ik = TwoHandHiltLockIK::from_model(&model).expect("discover left arm IK");
            let rest = AnimPose::rest(&model);

            // Pose right arm forward & inward across chest into a classic two-handed guard!
            // (`Ry(+34 deg)` brings `(0, 0, -1)` inward toward `-X`, within left arm's 0.945 reach.)
            let mut base_pose = rest.clone();
            let rb = model.find("Rbicep_g").unwrap();
            let rf = model.find("Rforearm_g").unwrap();
            base_pose.local[rb].1 = (Quat::from_rotation_x(54.0_f32.to_radians())
                * Quat::from_rotation_y(34.0_f32.to_radians()))
            .normalize();
            base_pose.local[rf].1 = Quat::from_rotation_x(42.0_f32.to_radians());

            // 1. weight == 0.0 -> 100% untouched!
            let mut p0 = base_pose.clone();
            ik.solve_left_hand(&model, &mut p0, 0.0);
            assert_eq!(p0, base_pose, "weight=0 must leave pose 100% untouched");

            // 2. weight == 1.0 -> left palm locks onto rhand_pos - blade_axis * 0.115 within < 1 mm!
            let mut p1 = base_pose.clone();
            ik.solve_left_hand(&model, &mut p1, 1.0);
            let w1 = p1.world(&model);
            let rhand = model.find("rhand").unwrap();
            let lhand = model.find("lhand").unwrap();
            let lhandg = model.find("Lhand_g").unwrap();
            let lfore = model.find("Lforearm_g").unwrap();
            let lforel = model.find("LforearmL_g");

            let rhand_pos = w1[rhand].w_axis.truncate();
            let blade_axis = (Quat::from_mat4(&w1[rhand]).normalize() * Vec3::Z).normalize();
            let target_pommel = rhand_pos - blade_axis * DEFAULT_HILT_OFFSET_M;
            let actual_lhand = w1[lhand].w_axis.truncate();
            let pommel_err_mm = actual_lhand.distance(target_pommel) * 1000.0;
            assert!(
                pommel_err_mm < 1.0,
                "tier3={tier3}: left hand pommel error {pommel_err_mm:.4} mm >= 1.0 mm"
            );

            // Verify wrist bend <= 34 deg and wrist twist == 0 deg at the wrist joint (`Lhand_g`)!
            let q_hg_at_wrist = p1.local[lhandg].1;
            let distal = (q_hg_at_wrist * Vec3::NEG_Z).normalize();
            let wrist_bend_deg = Vec3::NEG_Z.dot(distal).clamp(-1.0, 1.0).acos().to_degrees();
            assert!(
                wrist_bend_deg <= 34.0,
                "tier3={tier3}: wrist bend {wrist_bend_deg:.2} deg exceeded 34 deg"
            );
            let (tw_wrist, _) = decompose_twist_swing_left(
                canonical_quat(q_hg_at_wrist * rest.local[lhandg].1.conjugate()),
                Vec3::NEG_Z,
            );
            let wrist_twist_deg = tw_wrist.angle_between(Quat::IDENTITY).to_degrees();
            assert!(
                wrist_twist_deg < 0.5,
                "tier3={tier3}: wrist axial twist {wrist_twist_deg:.3} deg should be ~0 deg"
            );

            // Verify Tier-3 forearm twist split happened cleanly on Lforearm_g / LforearmL_g!
            if let Some(fl) = lforel {
                let (_, tw_u) = decompose_swing_twist_right(p1.local[lfore].1, Vec3::NEG_Z);
                let (_, tw_l) = decompose_swing_twist_right(p1.local[fl].1, Vec3::NEG_Z);
                let diff_deg = (tw_u.angle_between(Quat::IDENTITY) - tw_l.angle_between(Quat::IDENTITY))
                    .abs()
                    .to_degrees();
                assert!(diff_deg < 0.2, "Lforearm / LforearmL twist split mismatch: {diff_deg:.3} deg");
            }

            // 3. weight == 0.5 -> strictly between original and full-locked left hand position!
            let mut p_half = base_pose.clone();
            ik.solve_left_hand(&model, &mut p_half, 0.5);
            let w0 = base_pose.world(&model);
            let w_half = p_half.world(&model);
            let d0 = w0[lhand].w_axis.truncate().distance(target_pommel);
            let d_half = w_half[lhand].w_axis.truncate().distance(target_pommel);
            assert!(
                d_half < d0 && d_half > 0.005,
                "weight=0.5 should blend smoothly toward hilt (d0={d0:.3}, d_half={d_half:.3})"
            );
        }
    }

    #[test]
    fn two_hand_weight_gating_respects_forms_wields_and_clips() {
        // Two-handed forms & guards -> 1.0
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::OneHand, "g2r1", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "rk_djm_hvy", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Juyo, WeaponWield::OneHand, "rk_juyo_hvy", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Soresu, WeaponWield::OneHand, "rk_ls_guard", true, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Makashi, WeaponWield::TwoHand, "rk_st_stance", false, true), 1.0);
        // Vanilla studio mocap clips (`g3r1`, `g2a1`, `f3a3b`, etc.) stay at 0.0 so runtime IK never fights mocap!
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Makashi, WeaponWield::TwoHand, "g3r1", false, true), 0.0);

        // One-handed Makashi, Soresu, Unarmed, DualWield, Force casts, Evades, Running -> 0.0!
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Makashi, WeaponWield::OneHand, "g2r2", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Soresu, WeaponWield::OneHand, "g2r3", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::Unarmed, "rk_jab", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::DualWield, "g4r1", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "rk_force_push", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "rk_run_saber", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "g2r5", false, false), 0.0);
        // Single-blade flourish/spin/acrobatic clips release runtime 2H hilt-lock so saber twirls freely!
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::OneHand, "rk_ls_hvy_spin", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::OneHand, "rk_ls_l3", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Ataru, WeaponWield::OneHand, "rk_ata_spin", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::TwoHand, "rk_ls_hvy_spin", false, true), 1.0);
    }

    #[test]
    fn hand_grip_pose_solver_wraps_all_20_fingers_cleanly() {
        let mut model = build_rig(true);
        let rhandg = model.find("rhand_g").unwrap();
        let lhandg = model.find("lhand_g").unwrap();
        let mut add_finger = |parent: usize, name: &str, pos: [f32; 3], q: Quat| -> usize {
            let idx = model.nodes.len();
            model.nodes.push(make_node(name, Some(parent), pos, quat_wxyz(q)));
            model.nodes[parent].children.push(idx);
            idx
        };
        for (side, parent, z_sign) in [('r', rhandg, 1.0_f32), ('l', lhandg, -1.0_f32)] {
            for letter in ['a', 'b', 'c', 'd'] {
                let b = add_finger(parent, &format!("{side}{letter}fngrb_g"), [0.0, 0.02, -0.08], Quat::IDENTITY);
                let _t = add_finger(b, &format!("{side}{letter}fngrt_g"), [0.0, 0.0, 0.055 * z_sign], Quat::IDENTITY);
            }
            let tb = add_finger(parent, &format!("{side}thumbb_g"), [-0.01, 0.03, -0.03], Quat::IDENTITY);
            let _tt = add_finger(tb, &format!("{side}thumbt_g"), [0.0, 0.0, 0.05 * z_sign], Quat::IDENTITY);
        }
        model.node_count = model.nodes.len() as u32;

        let solver = HandGripPoseSolver::from_model(&model);
        assert!(!solver.is_empty());

        let mut pose = AnimPose::rest(&model);
        solver.apply_hand(HandSide::Right, HandGripMode::SaberGrip, 1.0, &mut pose);
        solver.apply_hand(HandSide::Left, HandGripMode::MartialFist, 1.0, &mut pose);

        let ra_b = model.find("rafngrb_g").unwrap();
        let ra_t = model.find("rafngrt_g").unwrap();
        let rth_b = model.find("rthumbb_g").unwrap();
        let la_b = model.find("lafngrb_g").unwrap();

        let ra_b_deg = pose.local[ra_b].1.angle_between(Quat::IDENTITY).to_degrees();
        let ra_t_deg = pose.local[ra_t].1.angle_between(Quat::IDENTITY).to_degrees();
        let la_b_deg = pose.local[la_b].1.angle_between(Quat::IDENTITY).to_degrees();
        assert!((ra_b_deg - 88.0).abs() < 0.2, "expected 88 deg saber wrap, got {ra_b_deg:.2}");
        assert!((ra_t_deg - 96.0).abs() < 0.2, "expected 96 deg distal wrap, got {ra_t_deg:.2}");
        assert!((la_b_deg - 88.0).abs() < 0.2, "expected 88 deg fist curl, got {la_b_deg:.2}");
        assert!(pose.local[rth_b].1.is_normalized() && pose.local[rth_b].1.angle_between(Quat::IDENTITY) > 0.3);

        // Slerp blend at 0.5 produces exact half-way curl with unit quaternion!
        let mut pose_half = AnimPose::rest(&model);
        solver.apply_hand(HandSide::Right, HandGripMode::SaberGrip, 0.5, &mut pose_half);
        let half_deg = pose_half.local[ra_b].1.angle_between(Quat::IDENTITY).to_degrees();
        assert!((half_deg - 44.0).abs() < 0.3, "expected ~44 deg at weight=0.5, got {half_deg:.2}");

        // BlasterGrip keeps index finger lightly curled on trigger while wrapping middle/ring/pinky tightly!
        let mut pose_blaster = AnimPose::rest(&model);
        solver.apply_hand(HandSide::Right, HandGripMode::BlasterGrip, 1.0, &mut pose_blaster);
        solver.apply_hand(HandSide::Left, HandGripMode::BlasterGrip, 1.0, &mut pose_blaster);
        let rb_b = model.find("rbfngrb_g").unwrap();
        let idx_deg = pose_blaster.local[ra_b].1.angle_between(Quat::IDENTITY).to_degrees();
        let mid_deg = pose_blaster.local[rb_b].1.angle_between(Quat::IDENTITY).to_degrees();
        assert!((idx_deg - 24.0).abs() < 0.3, "expected 24 deg trigger finger curl, got {idx_deg:.2}");
        assert!((mid_deg - 84.0).abs() < 0.3, "expected 84 deg grip curl on middle finger, got {mid_deg:.2}");
    }

    #[test]
    fn dual_wield_never_locks_hilt_and_staff_uses_wide_offset() {
        assert!((STAFF_HILT_OFFSET_M - 0.245).abs() < 1e-6);
        assert_eq!(TwoHandHiltLockIK::hilt_offset_for_wield(WeaponWield::TwoHand), STAFF_HILT_OFFSET_M);
        assert_eq!(TwoHandHiltLockIK::hilt_offset_for_wield(WeaponWield::OneHand), DEFAULT_HILT_OFFSET_M);
        assert_eq!(TwoHandHiltLockIK::signed_hilt_offset_for_wield(WeaponWield::TwoHand), STAFF_HILT_OFFSET_M);
        assert_eq!(TwoHandHiltLockIK::signed_hilt_offset_for_wield(WeaponWield::OneHand), -DEFAULT_HILT_OFFSET_M);

        // DualWield and rk_dw_* clips NEVER engage TwoHandHiltLockIK (even with guard active!).
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::DualWield, "rk_dw_stance", true, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::DualWield, "rk_dw_l1", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "rk_dw_hvy", true, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::TwoHand, "rk_st_run", false, true), 0.0);

        // Saberstaff rk_st_* stance/guard/attacks engage TwoHandHiltLockIK!
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Makashi, WeaponWield::TwoHand, "rk_st_stance", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Makashi, WeaponWield::TwoHand, "rk_st_l1", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Soresu, WeaponWield::TwoHand, "rk_st_guard", true, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Ataru, WeaponWield::TwoHand, "rk_st_spin", false, true), 1.0);
        // Vanilla studio mocap clips (g1*/g2a*/g3a*/g4a*/f2a*..f4a*/c2a*..c4a*/g3r1/g4r1/runss/runds/runst/hit flinches)
        // ALWAYS return 0.0 so runtime 2H hilt-lock IK never fights real optical mocap arms!
        for clip in [
            "g1r1", "g1a1", "g1a2", "g1d1", "g2a1", "g2a4", "g2d1", "g3r1", "g3a1", "g3a3", "g3d1",
            "g4r1", "g4a1", "g4d1", "f2a1a", "f2a2a", "f2a3a", "f2a4", "f3a1a", "f3a2a", "f3a3b",
            "f3a4", "f4a1a", "f4a2a", "f4a3a", "f4a4", "c2a5", "c3a5", "c4a5", "cdamages", "runss",
            "runds", "runst", "runrf", "pause1", "dead",
        ] {
            assert_eq!(
                two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::TwoHand, clip, false, true),
                0.0,
                "vanilla mocap clip {clip} must not engage TwoHandHiltLockIK"
            );
        }
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::OneHand, "rk_blaster_sniper", false, true), 0.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::ShiiCho, WeaponWield::TwoHand, "rk_gf_rifle_stance", false, true), 0.0);

        // Solving with WeaponWield::TwoHand places the left hand at +STAFF_HILT_OFFSET_M (+0.265 m)
        // along +blade_axis — strictly inside KOTOR II w_dblsbr's metal hilt [-0.119, +0.475] and
        // well clear of BOTH the lower blade [-1.031, -0.007] and upper blade [+0.362, +1.387]!
        let model = build_rig(true);
        let mut ik = TwoHandHiltLockIK::from_model(&model).expect("valid rig");
        let rest = AnimPose::rest(&model);
        let mut base = rest.clone();
        let rbicep = model.find("Rbicep_g").unwrap();
        let rfore = model.find("Rforearm_g").unwrap();
        let rhand = model.find("rhand").unwrap();
        let lhand = model.find("lhand").unwrap();
        base.local[rbicep].1 = (Quat::from_rotation_x(54.0_f32.to_radians())
            * Quat::from_rotation_y(34.0_f32.to_radians()))
        .normalize();
        base.local[rfore].1 = Quat::from_rotation_x(42.0_f32.to_radians());
        // Orient the double-bladed hilt so +Z extends across the torso toward the left shoulder
        // (matching vanilla g3r1 and fixed rk_st_* saberstaff clips).
        base.local[rhand].1 = (base.local[rhand].1
            * Quat::from_rotation_x(std::f32::consts::PI)
            * Quat::from_rotation_y(-34.0_f32.to_radians()))
        .normalize();

        let mut dual_pose = base.clone();
        ik.solve_left_hand_local_for_wield(&model, &mut dual_pose.local, &dual_pose.scale, 1.0, WeaponWield::DualWield);
        assert_eq!(dual_pose.local, base.local, "DualWield must leave left arm completely untouched");

        let mut staff_pose = base.clone();
        ik.solve_left_hand_local_for_wield(&model, &mut staff_pose.local, &staff_pose.scale, 1.0, WeaponWield::TwoHand);
        let ws = staff_pose.world(&model);
        let r_pos = ws[rhand].w_axis.truncate();
        let blade_axis = (Quat::from_mat4(&ws[rhand]).normalize() * Vec3::Z).normalize();
        let l_pos = ws[lhand].w_axis.truncate();
        let expected_staff_grip = r_pos + blade_axis * STAFF_HILT_OFFSET_M;
        let err_mm = l_pos.distance(expected_staff_grip) * 1000.0;
        assert!(err_mm < 1.5, "staff left hand offset error {err_mm:.3} mm >= 1.5 mm");

        // Verify signed rhand-local Z coordinate sits strictly inside safe metal hilt zone with
        // >= 9 cm clearance from BOTH upper (+0.362) and lower (-0.007) plasma blades!
        let z_along_hilt = (l_pos - r_pos).dot(blade_axis);
        assert!(
            z_along_hilt >= 0.18 && z_along_hilt <= 0.30,
            "double-bladed left hand Z={z_along_hilt:.3} m must sit safely on metal hilt [0.18..0.30]"
        );
        assert!(
            (0.362 - z_along_hilt) >= 0.09,
            "upper plasma blade clearance too small: {:.3} m",
            0.362 - z_along_hilt
        );
        assert!(
            (z_along_hilt - (-0.007)) >= 0.20,
            "lower plasma blade clearance too small: {:.3} m",
            z_along_hilt + 0.007
        );
    }

    #[test]
    fn archetype_and_v15_clips_gate_two_hand_hilt_lock_accurately() {
        use crate::MeleeWeaponArchetype;

        // Baton / Short Blade archetype ALWAYS stays 1H (0.0) even in 2H forms or guard!
        assert_eq!(
            two_hand_hilt_lock_target_weight_for_archetype(
                LightsaberForm::ShiiCho,
                WeaponWield::OneHand,
                MeleeWeaponArchetype::BatonShortBlade,
                "g2r1",
                true,
                true,
            ),
            0.0
        );
        assert_eq!(
            two_hand_hilt_lock_target_weight_for_archetype(
                LightsaberForm::Shien,
                WeaponWield::OneHand,
                MeleeWeaponArchetype::BatonShortBlade,
                "rk_baton_hvy",
                false,
                true,
            ),
            0.0
        );

        // Single-ended Polearms (`rk_pole_*`) engage 2H shaft lock!
        for clip in ["rk_pole_stance", "rk_pole_l1", "rk_pole_l2", "rk_pole_l3", "rk_pole_hvy"] {
            assert_eq!(
                two_hand_hilt_lock_target_weight_for_archetype(
                    LightsaberForm::ShiiCho,
                    WeaponWield::TwoHand,
                    MeleeWeaponArchetype::SingleEndedPolearm,
                    clip,
                    false,
                    true,
                ),
                1.0,
                "expected 2H shaft lock on {clip}"
            );
        }

        // Heavy Axe: 1H hack (`rk_axe_l1`) is 0.0, 2H braced execution cleave (`rk_axe_hvy`) is 1.0!
        assert_eq!(
            two_hand_hilt_lock_target_weight_for_archetype(
                LightsaberForm::ShiiCho,
                WeaponWield::OneHand,
                MeleeWeaponArchetype::HeavyAxe,
                "rk_axe_l1",
                false,
                true,
            ),
            0.0
        );
        assert_eq!(
            two_hand_hilt_lock_target_weight_for_archetype(
                LightsaberForm::ShiiCho,
                WeaponWield::OneHand,
                MeleeWeaponArchetype::HeavyAxe,
                "rk_axe_hvy",
                false,
                true,
            ),
            1.0
        );

        // New Form V Djem So signatures (`rk_djm_avalanche`, `rk_djm_counter`) lock 2H;
        // Niman Draw Closer (`rk_nim_hvy`) releases left hand for Force pull!
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "rk_djm_avalanche", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::OneHand, "rk_djm_counter", false, true), 1.0);
        assert_eq!(two_hand_hilt_lock_target_weight(LightsaberForm::Niman, WeaponWield::OneHand, "rk_nim_hvy", false, true), 0.0);

        // Heavy Repeater & player throw/wrist abilities NEVER lock 2H saber hilt!
        for clip in [
            "rk_hvy_rep_stance",
            "rk_hvy_rep_burst",
            "rk_hvy_rep_power",
            "rk_hvy_rep_run_shoot",
            "rk_throw_grenade",
            "rk_ls_throw",
            "rk_wrist_rocket",
            "rk_gf_dual_stance",
            "rk_gf_pistol_sniper_stance",
            "rk_blaster_pistol_sniper",
            "rk_blaster_pistol_power",
            "rk_gf_pistol_run_shoot",
            "rk_gf_dual_run_shoot",
            "rk_gf_rifle_run_shoot",
        ] {
            assert_eq!(
                two_hand_hilt_lock_target_weight(LightsaberForm::Shien, WeaponWield::TwoHand, clip, false, true),
                0.0,
                "expected 0.0 hilt lock on {clip}"
            );
        }
    }
}
