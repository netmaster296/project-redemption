//! Opt-in Project Redemption Animation Engine (`tsl-anim`).
//!
//! Renderer-agnostic crate shared by `tsl-cli`, `tsl-render`, and (in later phases) `tsl-sim`:
//! - [`PackManifest`] & [`ClipPackRegistry`]: additive supermodel clip-pack mounting
//! (`redeemed_anim.toml`) so original-authored MDLs splice ahead of `s_female02`/`s_male02`
//! without copying or modifying any copyrighted game assets.
//! - [`TwoDaPatch`]: declarative in-memory TOML delta patching for `TwoDA` and `C2da` bytes
//! with safe custom row ID enforcement (`1800..=9999`) and Obsidian's `g2r2..g2r7` fix.
//! - [`AnimEventToken`], [`ClipMeta`], [`ClipMetadataCatalog`]: compact `<= 31`-byte event
//! grammar supporting both KOTOR II (`hit`, `snd_*`, `swing*`, `detonate`, `blur_*`) and
//! Jade Empire (`hit_on`/`hit_off`, split `*`+`*tran` active-recovery chaining with 40 ms
//! buffered crossfades, `animpriority.2da` preemption bitmasks, and `rootdummy` lunges).
//! - [`BoneMask`], [`ClipBinding`], [`PoseGraph`]: 5-layer skeleton pose evaluator with native
//! `s_female02` `rootdummy -> (torso_g, pelvis_g)` upper/lower split, precompiled bone maps
//! and clean rest-pose dual-clip crossfading.
//! - [`LightsaberForm`], [`WeaponWield`], [`form_stance_clip`]: opt-in form stance selection
//! (`0x102..=0x108` -> `g2r2..g2r7` / `rk_stance_*`) with automatic fallback to vanilla `g*r1`.
//! - [`CombatComboState`], [`HitCursor`], [`RootMotionExtractor`], [`WalkmeshClamp`]
//! [`HitstopCoordinator`]: Phase 3–4 variable-duration combo/cancel/evade FSM, monotonic
//! multi-hit event cursor, walkmesh-clamped `rootdummy` root-motion extraction with visual XY
//! stripping, and coordinated attacker+defender hitstop.

pub mod catalog;
pub mod cloth;
pub mod combo;
pub mod event;
pub mod fluidity;
pub mod graph;
pub mod hit_window;
pub mod hitstop;
pub mod ik;
pub mod manifest;
pub mod mask;
pub mod pose;
pub mod root_motion;
pub mod stance;
pub mod twoda_patch;

use std::fmt;

pub use catalog::{
    AnimPriority, ClipMeta, ClipMetadataCatalog, ClipTransition, FormMoveset, RootMotionCurve, RootMotionSpec,
    SplitClipChain, TERAS_KASI_CLIPS, TERAS_KASI_HIGH_KICK_CLIP, TERAS_KASI_HIGH_KNEE_CLIP, TERAS_KASI_JUMP_KNEE_CLIP,
    TERAS_KASI_LEG_KICK_CLIP, TERAS_KASI_LOW_KNEE_CLIP, TERAS_KASI_SHIN_STRIKE_CLIP, TERAS_KASI_SUPERMAN_CLIP,
    is_stagger_clip, is_teras_kasi_clip,
};
pub use cloth::{ClothChainKind, RobeClothSim};
pub use combo::{
    CombatComboState, CombatInput, ComboStepOutput, ComboTransition, DEFAULT_ATTACK_ENTER_CROSSFADE_S,
    DEFAULT_INPUT_BUFFER_S, DEFAULT_JUYO_CHAIN, DEFAULT_SORESU_CHAIN, DEFAULT_UNARMED_HEAVY_CHAIN,
    DEFAULT_UNARMED_LIGHT_CHAIN, ECHO_STAGGER_CLIP, EVADE_BACK_CLIP, EVADE_FWD_CLIP, EVADE_LEFT_CLIP,
    EVADE_RIGHT_CLIP, EVADE_VAULT_CLIP, MeleeDiscipline, MeleeWeaponArchetype, MovePhase, REDEEMED_COMBO_CROSSFADE_S,
    StrikeKind, UNARMED_LOW_PUNISH_CLIP, echo_stagger_clip_candidates, form_base_tempo, resolve_echo_stagger_clip,
};
pub use event::{
    AnimEventToken, CancelKind, CancelWindow, DEFAULT_BUFFER_CROSSFADE_S, DEFAULT_RECOVERY_CROSSFADE_S, HitWindow,
    MAX_MDL_NAME_BYTES, TimedEvent, is_stance_loop_clip, validate_mdl_ascii_31, validate_mdl_name,
};
pub use fluidity::{
    BANK_SPRING_OMEGA, BANK_SPRING_ZETA, FluidityInput, HumanFluidityLayer, MAX_ACCEL_FORWARD_PITCH_RAD,
    MAX_BANK_ROLL_RAD, MAX_BRAKE_BACK_PITCH_RAD, MAX_HEAD_PITCH_RAD, MAX_HEAD_YAW_RAD, MAX_PELVIC_SWAY_RAD,
    Spring1D,
};
pub use graph::{
    BlendMode, ClipPlayback, LayerSlot, LayerState, MAX_INERTIAL_ANGULAR_VEL_RAD_S, MAX_INERTIAL_LINEAR_VEL_M_S,
    PoseGraph, ProceduralOverlay, is_cloth_bone_name, smootherstep, smoothstep,
};
pub use hit_window::{FiredAnimEvent, HitCursor, sorted_timed_events};
pub use hitstop::{
    ActorHitstop, ActorId, HEAVY_HITSTOP_DEFAULT_MS, HEAVY_HITSTOP_MAX_MS, HEAVY_HITSTOP_MIN_MS, HitstopCoordinator,
    HitstopKind, LIGHT_HITSTOP_DEFAULT_MS, LIGHT_HITSTOP_MAX_MS, LIGHT_HITSTOP_MIN_MS, PARRY_HITSTOP_MS,
};
pub use ik::{
    DEFAULT_HILT_OFFSET_M, ExtendedRigSolver, HandGripMode, HandGripPoseSolver, HandSide, MAX_ARM_STRETCH,
    MAX_WRIST_BEND_DEG, TwoHandHiltLockIK, two_hand_hilt_lock_target_weight,
    two_hand_hilt_lock_target_weight_for_archetype,
};
pub use manifest::{
    AnimPackManifest, ClipPackEntry, ClipPackRegistry, MANIFEST_FILENAME, MovesetRef, PackManifest, TwoDaPatchRef,
    plain_chain_animation_scales,
};
pub use mask::{BoneMask, MaskPreset};
pub use pose::{AnimPose, BoundNode, ClipBinding, header_quat, is_node_animated};
pub use root_motion::{
    AabbWalkmeshClamp, RootMotionDelta, RootMotionExtractor, TriWalkmeshClamp, UnclampedWalkmesh, WalkmeshClamp,
    WalkmeshMoveResult, WeightedRootClip, local_delta_to_world, sample_curve_delta_3d, sample_spec_delta_3d,
    strip_root_xy_for_model, strip_root_xy_from_pose,
};
pub use stance::{
    LightsaberForm, WeaponWield, form_stance_candidates, form_stance_clip, form_stance_clip_for_mode,
    form_stance_clip_in_chain,
};
pub use twoda_patch::{
    CUSTOM_ROW_MAX, CUSTOM_ROW_MIN, PatchStats, SetRowOp, TwoDaPatch, UpsertRowOp, apply_patches_to_bytes,
    apply_patches_to_twoda,
};

/// Selects between 1:1 vanilla KOTOR II animation behavior (the default everywhere) and
/// the opt-in Project Redemption animation overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CombatAnimMode {
    /// Default 1:1 vanilla KOTOR II mode (zero behavioral changes, 100% vanilla-compatible).
    #[default]
    Vanilla,
    /// Opt-in Project Redemption mode (additive clip-packs, 2DA patches, PoseGraph, form stances).
    Redeemed,
}

impl CombatAnimMode {
    #[inline]
    pub fn is_vanilla(self) -> bool {
        matches!(self, Self::Vanilla)
    }

    #[inline]
    pub fn is_redeemed(self) -> bool {
        matches!(self, Self::Redeemed)
    }
}

/// Errors produced while parsing manifests, 2DA patches, movesets, or MDL assets.
#[derive(Debug)]
pub enum AnimError {
    Io(std::io::Error),
    Format(tsl_formats::Error),
    Toml(String),
    InvalidPatch(String),
    Validation(String),
}

impl fmt::Display for AnimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::Format(e) => write!(f, "format error: {e}"),
            Self::Toml(e) => write!(f, "TOML parse error: {e}"),
            Self::InvalidPatch(e) => write!(f, "invalid 2DA patch: {e}"),
            Self::Validation(e) => write!(f, "validation error: {e}"),
        }
    }
}

impl std::error::Error for AnimError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Format(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AnimError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<tsl_formats::Error> for AnimError {
    fn from(e: tsl_formats::Error) -> Self {
        Self::Format(e)
    }
}

pub type Result<T> = std::result::Result<T, AnimError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_combat_anim_mode_is_vanilla() {
        assert_eq!(CombatAnimMode::default(), CombatAnimMode::Vanilla);
        assert!(CombatAnimMode::default().is_vanilla());
        assert!(!CombatAnimMode::default().is_redeemed());
    }
}
