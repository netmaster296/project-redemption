//! Deliverable 10: **The Awakened Tank Golem Narrative (`232tel` Military Base)**,
//! 75% HP Rudimentary Force-Sight POV Cutscene, Hard `INT >= 16` Early Force Sight Unlock,
//! In-Story Telos Intelligence Epiphanies, Post-Defeat Kreia Confrontation, and One-Time
//! Outside-Ebon-Hawk Force Sight Meditation.
//!
//! 100% clean-room original writing and Rust implementation (`LEGAL.md` / `PR-SCL v1.0`).
//! Keeps all persistent state inside standard `GLOBALVARS.res` `KIND_NUMBER` globals
//! (`<= 21` ASCII bytes) without modifying `engine/sim/src/*` or any retail KOTOR II file.
//!
//! ## Architecture & Integration Contract
//! - **Mid-Battle 75% HP Pause (`telos_tank_boss.rs` <-> `TelosGolemNarrativeState`):**
//!   - `TelosTankBossState` emits `TriggerAwakenedGolemCutscene { sim_id, boss_pos, boss_facing,
//!     boss_hp_frac, optical_pov_pos }` once per fight at `hp <= 75%`.
//!   - Calling [`TelosGolemNarrativeState::on_tank_boss_cutscene_trigger`] opens the multi-beat
//!     dialogue. On Beat 3 ("The Fractured Lens"), [`GolemVisionRenderState::golem_pov`] shifts
//!     the camera to `optical_pov_pos` (`C_TankDroid.mdl` `camerahook` `[0.0, +0.874, 4.273]`)
//!     looking back at the Exile and activates authentic Kreia-style Force Sight
//!     (`frame_fx.force_sight = true`, `clairvoyance_full = true`) layered with machine-optic
//!     static (`scan_noise = true`).
//!   - On exit (or emergency abort), [`GolemVisionRenderState`] cleanly resets to inactive and
//!     emits [`GolemNarrativeAction::ResumeTankBoss`] so combat resumes into `Phase1HonorAwakened`
//!     with zero camera or combat softlocks.
//! - **Hard `[Intelligence 16]` Early Force Sight Path:**
//!   - Evaluates effective Intelligence (base `abilities[2]` + equipped gear/implants + active
//!     Force/stim effects + Telos Intelligence Epiphanies).
//!   - Optional `[Intelligence 14 + Awareness/Repair/Treat Injury 10]` aperture deduction leads
//!     into the final `[Intelligence 16]` synthesis check. Passing emits
//!     [`GolemNarrativeAction::GrantForcePower`] (`SPELL_FORCE_SIGHT = 176`), sets
//!     `PR_TEL_GOLEM_FSIGHT = 1` and `PR_FORCE_SIGHT = 1`, and unlocks Kreia's reactive
//!     confrontation and one-time outside-Ebon-Hawk meditation (`PR_KREIA_EXT_FSIGHT = 1`).
//! - **Post-Defeat Kreia Confrontation & Shuttle Safety (`tr_shuttle.ncs`):**
//!   - `TelosTankBossState` emits `NotifyBossDefeatedForNarrative { sim_id, boss_pos, honor_awakened }`
//!     alongside `SyncBossDeath { sim_id }`.
//!   - [`TelosGolemNarrativeState::on_tank_boss_defeated`] launches Kreia's reactive confrontation
//!     (in-person if Kreia is in the active party, or across the Force Bond with `CamVidEffect = 3`
//!     if absent) without ever locking `TelosShuttle` or blocking `tr_shuttle.ncs`.

use glam::Vec3;
use tsl_dialogue::model::{
    Camera as DlgCamera, Dlg, Link, LocText, Node as DlgNode, Res, Stage, angle_cycle,
    res_from_text,
};
use tsl_net::client::creature_apply::alignment_colour;
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_sim::area::Thing;
use tsl_sim::disturbances::{
    GLOBAL_FORCE_SIGHT, GLOBAL_KREIA_SIGHT, GLOBAL_UNDIVIDED_PTS, SPELL_FORCE_SIGHT,
    award_undivided_alignment, exile_pc, grant_force_sight, has_force_sight,
};
use tsl_sim::party_world::{NPC_KREIA, record_kreia_influence_delta};
use tsl_sim::script::{Answer as HostAnswer, Runner};
use tsl_world::ObjectId;

use crate::camera::Camera;
use crate::effects::{FrameEffects, VideoEffectRow};

// =================================================================================================
// 1. Persistent Globals (`<= 21` ASCII bytes for `GLOBALVARS.res`) & Verified Retail Constants
// =================================================================================================

/// Lifecycle state of the `232tel` Awakened Tank Golem narrative:
/// - `0`: untouched
/// - `1`: 75% HP cutscene currently active
/// - `2`: 75% HP cutscene finished -> Honor-Awakened combat resumed
/// - `3`: Tank Droid defeated, awaiting Kreia confrontation
/// - `4`: Post-defeat Kreia confrontation resolved
pub const GLOBAL_GOLEM_STATE: &str = "PR_TEL_GOLEM_STATE";

/// Persistent flag (`0` / `1`) recording that the Exile deduced Force Sight early from the
/// Awakened Tank Golem (`[Intelligence 16]`). Implements the conceptual
/// `PR_TEL_GOLEM_EARLY_FORCE_SIGHT` flag within `GLOBALVARS.res`'s strict 21-byte limit.
pub const GLOBAL_GOLEM_EARLY_FORCE_SIGHT: &str = "PR_TEL_GOLEM_FSIGHT";

/// Persistent bitmask tracking Telos Intelligence Epiphanies:
/// - bit 0 (`0x01`): `231tel`/`233tel` Surface Harmonic Arrays analyzed
/// - bit 1 (`0x02`): `232tel` Military Base Anomaly Logs decoded
/// - bit 2 (`0x04`): Kreia Telos Dialectic of Scars completed
/// - bits 4..5 (`(v >> 4) & 0x03`): permanent `+1 INT` bonuses granted so far (`0..=2` cap)
pub const GLOBAL_TELOS_INT_EPIPHANY: &str = "PR_TEL_INT_EPIPH";

/// Persistent state of Kreia's one-time outside-Ebon-Hawk Force Sight meditation:
/// - `0`: locked (early Force Sight not yet deduced)
/// - `1`: available (Exile may initiate once with Kreia outside `003ebo`)
/// - `2`: completed (permanently consumed; `000_Kreia_Sight >= 1`)
pub const GLOBAL_KREIA_OUTSIDE_FSIGHT: &str = "PR_KREIA_EXT_FSIGHT";

/// Persistent clue/philosophical cross-examination bitmask (`0..=0x1f`):
/// - `0x01`: Aperture deduction passed during 75% POV vision
/// - `0x02`: Exposed Kreia's hoarding of knowledge (`INT 16`)
/// - `0x04`: Explored the Force & Wound thesis (`INT 16` / `WIS 14`)
/// - `0x08`: Explored the Cycle of Conflict dialectic
/// - `0x10`: Caught Kreia's deflection on standard non-early-sight path
pub const GLOBAL_GOLEM_CLUES: &str = "PR_TEL_GOLEM_CLUE";

// Compile-time enforcement of KOTOR II's 21-byte `GLOBALVARS.res` name limit.
const _: () = {
    assert!(GLOBAL_GOLEM_STATE.len() <= 21);
    assert!(GLOBAL_GOLEM_EARLY_FORCE_SIGHT.len() <= 21);
    assert!(GLOBAL_TELOS_INT_EPIPHANY.len() <= 21);
    assert!(GLOBAL_KREIA_OUTSIDE_FSIGHT.len() <= 21);
    assert!(GLOBAL_GOLEM_CLUES.len() <= 21);
};

pub const GOLEM_STATE_UNTOUCHED: u8 = 0;
pub const GOLEM_STATE_CUTSCENE_ACTIVE: u8 = 1;
pub const GOLEM_STATE_HONOR_COMBAT: u8 = 2;
pub const GOLEM_STATE_BOSS_DEFEATED: u8 = 3;
pub const GOLEM_STATE_CONFRONTATION_DONE: u8 = 4;

pub const KREIA_EXT_LOCKED: u8 = 0;
pub const KREIA_EXT_AVAILABLE: u8 = 1;
pub const KREIA_EXT_COMPLETED: u8 = 2;

pub const CLUE_APERTURE_DEDUCTION: u8 = 1 << 0;
pub const CLUE_CAUGHT_KREIA_HOARDING: u8 = 1 << 1;
pub const CLUE_FORCE_WOUND_THESIS: u8 = 1 << 2;
pub const CLUE_CONFLICT_DIALECTIC: u8 = 1 << 3;
pub const CLUE_NOTICED_KREIA_DEFLECTION: u8 = 1 << 4;
pub const CLUE_KREIA_BRUTAL_DARK: u8 = 1 << 5;
pub const CLUE_KREIA_PURPLE_VERDICT: u8 = 1 << 6;
pub const CLUE_GOLEM_REWARD_CLAIMED: u8 = 1 << 7;

/// Maximum permanent `+1 INT` epiphany bonuses earnable across Telos (`231tel`/`232tel`/`233tel`).
/// Three distinct sources exist so an INT 14 build can reliably reach INT 16 while preventing
/// unbounded stat inflation.
pub const MAX_TELOS_INT_EPIPHANIES: u8 = 2;

/// Hard effective-Intelligence threshold to reverse-engineer Force Sight from the Golem's POV.
pub const INT_DC_EARLY_FORCE_SIGHT: u8 = 16;
/// Preliminary diagnostic check (`INT >= 14` plus `Awareness`, `Repair`, or `Treat Injury >= 10`).
pub const INT_DC_APERTURE_CLUE: u8 = 14;
pub const SKILL_DC_APERTURE_CLUE: i32 = 10;
/// High-INT Kreia cross-examination checks.
pub const INT_DC_KREIA_HOARDING: u8 = 16;
pub const INT_DC_KREIA_CONFLICT_DEEP: u8 = 15;
pub const WIS_DC_FORCE_WOUND: u8 = 14;
pub const AWR_DC_KREIA_DEFLECTION: i32 = 12;
pub const SKILL_DC_EPIPHANY_TECH: i32 = 8;

/// Retail `spells.2da` row `176` (`0xb0`): `FORCE_POWER_FORCE_SIGHT`.
pub const FORCE_POWER_FORCE_SIGHT: i32 = SPELL_FORCE_SIGHT;

/// KOTOR II `skills.2da` verified row indices.
pub const SKILL_COMPUTER_USE: u8 = 0;
pub const SKILL_AWARENESS: u8 = 3;
pub const SKILL_PERSUADE: u8 = 4;
pub const SKILL_REPAIR: u8 = 5;
pub const SKILL_TREAT_INJURY: u8 = 7;

/// KOTOR II `videoeffects.2da` verified row indices (`#97` scout ground-truth).
pub const VIDEO_EFFECT_FREELOOK_HK47: i32 = 2;
pub const VIDEO_EFFECT_CLAIRVOYANCE: i32 = 3;
pub const VIDEO_EFFECT_FORCESIGHT: i32 = 4;
pub const VIDEO_EFFECT_KRIEA_FREELOOK: i32 = 15;

/// Verified retail `sounds.bif` audio ResRefs (`#97` scout ground-truth, 100% present in `chitin.key`).
pub const SFX_GOLEM_STATIC: &str = "as_holo_static";
pub const SFX_FORCE_RESONANCE: &str = "v_useforce";
pub const SFX_FORCE_HUM: &str = "cb_ls_humgood";
pub const SFX_GOLEM_SERVO_HALT: &str = "cs_droid";
pub const SFX_GOLEM_HONOR_IGNITE: &str = "cs_droidactive";
pub const SFX_GOLEM_CHASSIS_CREAK: &str = "bf_large_droid";
pub const SFX_GOLEM_CORE_IMPACT: &str = "c_drdtank_dam";

/// Default `C_TankDroid.mdl` `camerahook` offset in creature `+Y`-front local space (`#97`/`#98`).
pub const TANK_DROID_CAMERAHOOK_LOCAL: Vec3 = Vec3::new(0.0, 0.874, 4.273);
/// Exile head/upper-chest height targeted by the Tank Droid optical POV camera.
pub const EXILE_POV_LOOK_HEIGHT: f32 = 1.48;

/// Journal plot tag (`planetary.2da` row `9` = Telos).
pub const JRL_TELOS_GOLEM: &str = "pr_tel_golem";
pub const PLANET_TELOS: i32 = 9;

/// Custom native `.dlg` resrefs (`<= 16` lowercase ASCII bytes).
pub const DLG_TELOS_GOLEM_75: &str = "pr_tel_golem75";
pub const DLG_KREIA_GOLEM_POST: &str = "pr_tel_kreia_g";
pub const DLG_KREIA_EXT_MEDITATE: &str = "pr_tel_kreia_m";
pub const DLG_EPIPHANY_SURFACE: &str = "pr_tel_epi1";
pub const DLG_EPIPHANY_BASE: &str = "pr_tel_epi2";
pub const DLG_EPIPHANY_KREIA: &str = "pr_tel_epi3";

/// Wave 4D signature VO + `LIP V1.0` ResRefs (`pack/override/pr_tel_vo_glm01..06.{wav,lip}`).
pub const VO_GOLEM_PAUSE: &str = "pr_tel_vo_glm01";
pub const VO_GOLEM_ORIGIN: &str = "pr_tel_vo_glm02";
pub const VO_GOLEM_HONOR: &str = "pr_tel_vo_glm03";
pub const VO_GOLEM_VISION: &str = "pr_tel_vo_glm04";
pub const VO_GOLEM_BREAKTHROUGH: &str = "pr_tel_vo_glm05";
pub const VO_GOLEM_CLOSING_HONOR: &str = "pr_tel_vo_glm06";

/// Real `<= 16`-byte lowercase ASCII NWScript conditional scripts (`StartingConditional`).
pub const SCRIPT_C_GLM_APERTURE: &str = "pr_glm_c_aper";
pub const SCRIPT_C_GLM_INT16: &str = "pr_glm_c_i16";
pub const SCRIPT_C_GLM_NEARMISS: &str = "pr_glm_c_near";
pub const SCRIPT_C_GLM_LOGS: &str = "pr_glm_c_logs";
pub const SCRIPT_C_KR_HOARDING: &str = "pr_kr_c_hoard";
pub const SCRIPT_C_KR_WOUND: &str = "pr_kr_c_wound";
pub const SCRIPT_C_KR_CONFLICT: &str = "pr_kr_c_confl";
pub const SCRIPT_C_KR_BRUTAL: &str = "pr_kr_c_brut";
pub const SCRIPT_C_KR_PURPLE: &str = "pr_kr_c_purp";
pub const SCRIPT_C_KR_DEFLECTION: &str = "pr_kr_c_defl";
pub const SCRIPT_C_KR_MEDITATION: &str = "pr_kr_c_med";
pub const SCRIPT_C_EPI_TECH: &str = "pr_epi_c_tech";

/// Real `<= 16`-byte lowercase ASCII NWScript void action scripts (`run_golem_dialogue_script`).
pub const SCRIPT_A_GLM_START: &str = "pr_glm_start";
pub const SCRIPT_A_GLM_DARK_PAUSE: &str = "pr_glm_dark1";
pub const SCRIPT_A_GLM_PURP_PAUSE: &str = "pr_glm_purp1";
pub const SCRIPT_A_GLM_APERTURE: &str = "pr_glm_aper";
pub const SCRIPT_A_GLM_FORCE_SIGHT: &str = "pr_glm_fsight";
pub const SCRIPT_A_GLM_FS_PURP: &str = "pr_glm_fspurp";
pub const SCRIPT_A_GLM_FS_DARK: &str = "pr_glm_fsdark";
pub const SCRIPT_A_GLM_FS_DONE: &str = "pr_glm_fsdone";
pub const SCRIPT_A_GLM_VIS_HONOR: &str = "pr_glm_vhon";
pub const SCRIPT_A_GLM_VIS_MERCY: &str = "pr_glm_vmrc";
pub const SCRIPT_A_GLM_VIS_CRUCIBLE: &str = "pr_glm_vcru";
pub const SCRIPT_A_GLM_VIS_NEARMISS: &str = "pr_glm_vnear";
pub const SCRIPT_A_GLM_RESUME: &str = "pr_glm_resume";
pub const SCRIPT_A_KR_HOARDING: &str = "pr_kr_hoard";
pub const SCRIPT_A_KR_WOUND: &str = "pr_kr_wound";
pub const SCRIPT_A_KR_CONFLICT: &str = "pr_kr_confl";
pub const SCRIPT_A_KR_BRUTAL: &str = "pr_kr_brut";
pub const SCRIPT_A_KR_PURPLE: &str = "pr_kr_purp";
pub const SCRIPT_A_KR_DEFLECTION: &str = "pr_kr_defl";
pub const SCRIPT_A_KR_STD_PURPLE: &str = "pr_kr_spurp";
pub const SCRIPT_A_KR_STD_BRUTAL: &str = "pr_kr_sbrut";
pub const SCRIPT_A_KR_END_EARLY: &str = "pr_kr_ende";
pub const SCRIPT_A_KR_END_STD: &str = "pr_kr_ends";
pub const SCRIPT_A_KR_MED_COMPLETE: &str = "pr_kr_medend";
pub const SCRIPT_A_EPI_SURFACE: &str = "pr_epi_surf";
pub const SCRIPT_A_EPI_BASE: &str = "pr_epi_base";
pub const SCRIPT_A_EPI_KREIA: &str = "pr_epi_kreia";

const fn is_valid_resref16(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 16 {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

// Compile-time guard: every DLG, VO, conditional, and action ResRef is <= 16 lowercase ASCII bytes.
const _: () = {
    const ALL_RESREFS: &[&str] = &[
        DLG_TELOS_GOLEM_75,
        DLG_KREIA_GOLEM_POST,
        DLG_KREIA_EXT_MEDITATE,
        DLG_EPIPHANY_SURFACE,
        DLG_EPIPHANY_BASE,
        DLG_EPIPHANY_KREIA,
        VO_GOLEM_PAUSE,
        VO_GOLEM_ORIGIN,
        VO_GOLEM_HONOR,
        VO_GOLEM_VISION,
        VO_GOLEM_BREAKTHROUGH,
        VO_GOLEM_CLOSING_HONOR,
        SCRIPT_C_GLM_APERTURE,
        SCRIPT_C_GLM_INT16,
        SCRIPT_C_GLM_NEARMISS,
        SCRIPT_C_GLM_LOGS,
        SCRIPT_C_KR_HOARDING,
        SCRIPT_C_KR_WOUND,
        SCRIPT_C_KR_CONFLICT,
        SCRIPT_C_KR_BRUTAL,
        SCRIPT_C_KR_PURPLE,
        SCRIPT_C_KR_DEFLECTION,
        SCRIPT_C_KR_MEDITATION,
        SCRIPT_C_EPI_TECH,
        SCRIPT_A_GLM_START,
        SCRIPT_A_GLM_DARK_PAUSE,
        SCRIPT_A_GLM_PURP_PAUSE,
        SCRIPT_A_GLM_APERTURE,
        SCRIPT_A_GLM_FORCE_SIGHT,
        SCRIPT_A_GLM_FS_PURP,
        SCRIPT_A_GLM_FS_DARK,
        SCRIPT_A_GLM_FS_DONE,
        SCRIPT_A_GLM_VIS_HONOR,
        SCRIPT_A_GLM_VIS_MERCY,
        SCRIPT_A_GLM_VIS_CRUCIBLE,
        SCRIPT_A_GLM_VIS_NEARMISS,
        SCRIPT_A_GLM_RESUME,
        SCRIPT_A_KR_HOARDING,
        SCRIPT_A_KR_WOUND,
        SCRIPT_A_KR_CONFLICT,
        SCRIPT_A_KR_BRUTAL,
        SCRIPT_A_KR_PURPLE,
        SCRIPT_A_KR_DEFLECTION,
        SCRIPT_A_KR_STD_PURPLE,
        SCRIPT_A_KR_STD_BRUTAL,
        SCRIPT_A_KR_END_EARLY,
        SCRIPT_A_KR_END_STD,
        SCRIPT_A_KR_MED_COMPLETE,
        SCRIPT_A_EPI_SURFACE,
        SCRIPT_A_EPI_BASE,
        SCRIPT_A_EPI_KREIA,
    ];
    let mut i = 0;
    while i < ALL_RESREFS.len() {
        assert!(is_valid_resref16(ALL_RESREFS[i]));
        i += 1;
    }
};

// XP & Influence Awards
pub const XP_GOLEM_VISION_STANDARD: i32 = 350;
pub const XP_GOLEM_APERTURE_CLUE: i32 = 150;
pub const XP_GOLEM_EARLY_FORCE_SIGHT: i32 = 500;
pub const XP_EPIPHANY_SURFACE: i32 = 200;
pub const XP_EPIPHANY_BASE: i32 = 250;
pub const XP_EPIPHANY_KREIA: i32 = 200;
pub const XP_EPIPHANY_CAP_INSIGHT: i32 = 250;
pub const XP_KREIA_HOARDING: i32 = 300;
pub const XP_KREIA_WOUND: i32 = 250;
pub const XP_KREIA_CONFLICT: i32 = 200;
pub const XP_KREIA_DEFLECTION: i32 = 150;
pub const XP_KREIA_MEDITATION: i32 = 400;

/// Effect types in KOTOR II (`engine/rules/src/effects.rs`).
const EFFECT_ABILITY_INCREASE: u16 = 36;
const EFFECT_ABILITY_DECREASE: u16 = 37;
const EFFECT_SKILL_INCREASE: u16 = 55;
const EFFECT_SKILL_DECREASE: u16 = 56;
/// NWScript `ABILITY_*` indices (used in `Effect::int(0)` and `ability_modifiers[]`).
const NW_ABILITY_INT: i32 = 3;
const NW_ABILITY_WIS: i32 = 4;
/// `tsl-world` `CreatureStats::abilities[]` GFF indices (`[Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5]`).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
/// Item property kind `0` (`ITEM_PROPERTY_ABILITY_BONUS`) in `itempropdef.2da`.
const ITEM_PROP_ABILITY_BONUS: u16 = 0;

// =================================================================================================
// 2. Rudimentary Force-Sight POV Vision Render & Camera State
// =================================================================================================

/// Alignment band controlling how the Exile appears through Force Sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignmentBand {
    Light,
    Neutral,
    Dark,
}

impl AlignmentBand {
    pub fn from_good_evil(good_evil: u16) -> Self {
        if good_evil > 60 {
            Self::Light
        } else if good_evil < 40 {
            Self::Dark
        } else {
            Self::Neutral
        }
    }
}

/// Self-contained render & camera state driving the Tank Droid's rudimentary Force-Sight POV
/// vision (and Kreia's serene outside-Ebon-Hawk Force Sight meditation).
///
/// Plugs directly into `gpu.frame_effects_mut()` via [`Self::apply_to_frame_effects`] and into
/// the runtime camera override via [`Self::pov_camera`], with zero shader hacks required.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GolemVisionRenderState {
    /// True while Force Sight rendering is active.
    pub active: bool,
    /// Blend intensity `0.0..=1.0` (ramped smoothly via [`Self::step`]).
    pub intensity: f32,
    /// Exile Force-aura RGB tint matching KOTOR II's exact `alignment_colour(good_evil)`.
    pub alignment_tint: [f32; 3],
    /// Machine-optic static interference amplitude `0.0..=1.0` (`> 0` for the Tank Droid's
    /// fractured optics; `0.0` for Kreia's clean Force Sight meditation).
    pub static_flicker: f32,
    /// Base static level before deterministic oscillation (used by [`Self::step`]).
    pub base_static: f32,
    /// True while the camera looks back at the Exile through `DrdTank`'s optical sensor.
    pub pov_camera_active: bool,
    /// World-space optical sensor position (`C_TankDroid.mdl` `camerahook` / `talkdummy`).
    pub pov_eye: Vec3,
    /// World-space look target (Exile upper-chest / face).
    pub pov_target: Vec3,
    /// Vertical field of view in degrees while `pov_camera_active` is true.
    pub pov_fov_deg: f32,
    /// Elapsed active time in seconds (drives smooth fade-in and optic static jitter).
    pub elapsed_s: f32,
}

impl Default for GolemVisionRenderState {
    fn default() -> Self {
        Self::inactive()
    }
}

impl GolemVisionRenderState {
    pub const fn inactive() -> Self {
        Self {
            active: false,
            intensity: 0.0,
            alignment_tint: [0.85, 0.85, 0.90],
            static_flicker: 0.0,
            base_static: 0.0,
            pov_camera_active: false,
            pov_eye: Vec3::ZERO,
            pov_target: Vec3::ZERO,
            pov_fov_deg: 55.0,
            elapsed_s: 0.0,
        }
    }

    /// Computes the Exile's canonical KOTOR II Force-Sight aura RGB from `good_evil` (`0..=100`).
    pub fn exile_alignment_tint(good_evil: u16) -> [f32; 3] {
        let rgba = alignment_colour(good_evil);
        [rgba[0], rgba[1], rgba[2]]
    }

    /// Engages the Tank Droid's rudimentary Force-Sight POV looking back at the Exile:
    /// authentic Kreia Force Sight (`force_sight + clairvoyance_full`) overlaid with fractured
    /// machine-optic static (`scan_noise`) and narrowed optical FOV (`44 deg`).
    pub fn golem_pov(optical_pov_pos: Vec3, exile_pos: Vec3, exile_alignment: u16) -> Self {
        let target = exile_pos + Vec3::new(0.0, 0.0, EXILE_POV_LOOK_HEIGHT);
        Self {
            active: true,
            intensity: 0.35,
            alignment_tint: Self::exile_alignment_tint(exile_alignment),
            static_flicker: 0.42,
            base_static: 0.42,
            pov_camera_active: true,
            pov_eye: optical_pov_pos,
            pov_target: target,
            pov_fov_deg: 44.0,
            elapsed_s: 0.0,
        }
    }

    /// Engages the crystalline breakthrough moment during `[Intelligence 16]` Early Force Sight:
    /// machine-static collapses toward zero as the Exile holds Force Sight internally.
    pub fn golem_breakthrough(optical_pov_pos: Vec3, exile_pos: Vec3, exile_alignment: u16) -> Self {
        let target = exile_pos + Vec3::new(0.0, 0.0, EXILE_POV_LOOK_HEIGHT);
        Self {
            active: true,
            intensity: 1.0,
            alignment_tint: Self::exile_alignment_tint(exile_alignment),
            static_flicker: 0.04,
            base_static: 0.04,
            pov_camera_active: true,
            pov_eye: optical_pov_pos,
            pov_target: target,
            pov_fov_deg: 46.0,
            elapsed_s: 0.0,
        }
    }

    /// Engages pure Kreia Force Sight for the one-time outside-Ebon-Hawk meditation (zero machine
    /// static, camera remains on dialogue framing).
    pub fn kreia_meditation(exile_alignment: u16) -> Self {
        Self {
            active: true,
            intensity: 0.5,
            alignment_tint: Self::exile_alignment_tint(exile_alignment),
            static_flicker: 0.0,
            base_static: 0.0,
            pov_camera_active: false,
            pov_eye: Vec3::ZERO,
            pov_target: Vec3::ZERO,
            pov_fov_deg: 52.0,
            elapsed_s: 0.0,
        }
    }

    /// Advances smooth vision ramp-in and deterministic fractured-optic flicker.
    pub fn step(&mut self, dt: f32) {
        if !self.active {
            self.intensity = 0.0;
            self.static_flicker = 0.0;
            return;
        }
        let dt = dt.clamp(0.0, 0.25);
        self.elapsed_s += dt;
        self.intensity = (self.intensity + dt * 2.2).min(1.0);
        if self.base_static > 0.0 {
            // Compound irrational-ratio oscillation mimics unstable durasteel optic coupling
            // without requiring RNG state.
            let wave_a = (self.elapsed_s * 17.3).sin() * 0.14;
            let wave_b = (self.elapsed_s * 41.7).cos() * 0.08;
            let spike = if (self.elapsed_s * 3.1).sin() > 0.92 { 0.18 } else { 0.0 };
            self.static_flicker = (self.base_static + wave_a + wave_b + spike).clamp(0.08, 0.88);
        } else {
            self.static_flicker = 0.0;
        }
    }

    /// Converts the current vision state into a native [`VideoEffectRow`] for
    /// [`FrameEffects::enable_video_effect`].
    pub fn to_video_effect_row(&self) -> VideoEffectRow {
        if !self.active {
            return VideoEffectRow::default();
        }
        let has_machine_static = self.static_flicker > 0.05;
        let saturation = if has_machine_static {
            // Subtle cold oxidized-iron tint over the greyscale Force Sight backdrop so the
            // player immediately feels the difference between a droid's broken lens and Kreia's
            // pure Miraluka-like sight.
            let flicker_shift = (self.static_flicker - 0.42) * 0.16;
            Some((
                [
                    (0.92 + flicker_shift).clamp(0.75, 1.15),
                    (0.96 + flicker_shift * 0.5).clamp(0.80, 1.10),
                    (1.06 - flicker_shift * 0.4).clamp(0.88, 1.20),
                ],
                (0.28 * self.intensity).clamp(0.0, 0.45),
            ))
        } else {
            None
        };
        VideoEffectRow {
            scan_noise: has_machine_static,
            saturation,
            clairvoyance: false,
            force_sight: true,
            clairvoyance_full: true,
            fury: 0,
        }
    }

    /// Applies (or cleanly disables) Force Sight on `tsl-render`'s live [`FrameEffects`].
    pub fn apply_to_frame_effects(&self, fx: &mut FrameEffects) {
        if !self.active {
            fx.disable_video_effect();
            return;
        }
        let row = self.to_video_effect_row();
        let row_idx = if self.static_flicker > 0.05 {
            VIDEO_EFFECT_FORCESIGHT
        } else {
            VIDEO_EFFECT_KRIEA_FREELOOK
        };
        fx.enable_video_effect(row_idx, &row, true);
    }

    /// Returns the active Tank Droid optical POV camera looking back at the Exile, or `None` when
    /// standard dialogue/combat camera control should run.
    pub fn pov_camera(&self) -> Option<Camera> {
        if !self.active || !self.pov_camera_active {
            return None;
        }
        let mut cam = Camera::looking_at(self.pov_eye, self.pov_target);
        cam.fov = self.pov_fov_deg;
        Some(cam)
    }
}

/// Computes `DrdTank`'s world-space optical sensor position when only `(boss_pos, boss_facing)`
/// are available (fallback if a caller does not supply the posed `camerahook` node).
pub fn fallback_optical_pov_pos(boss_pos: Vec3, boss_facing_rad: f32) -> Vec3 {
    // Creature `+Y` forward rotated by `boss_facing_rad` (where `facing = 0` faces `+X`).
    let forward = Vec3::new(boss_facing_rad.cos(), boss_facing_rad.sin(), 0.0);
    boss_pos + forward * TANK_DROID_CAMERAHOOK_LOCAL.y + Vec3::new(0.0, 0.0, TANK_DROID_CAMERAHOOK_LOCAL.z)
}

// =================================================================================================
// 3. Persistent Globals & Effective Stat/Skill Evaluation (`tsl-world` Slot-Safe!)
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

/// Ensures all Deliverable 10 `GLOBALVARS.res` number globals exist on `runner`.
pub fn ensure_globals(runner: &mut Runner) {
    for name in [
        GLOBAL_GOLEM_STATE,
        GLOBAL_GOLEM_EARLY_FORCE_SIGHT,
        GLOBAL_TELOS_INT_EPIPHANY,
        GLOBAL_KREIA_OUTSIDE_FSIGHT,
        GLOBAL_GOLEM_CLUES,
        GLOBAL_FORCE_SIGHT,
        GLOBAL_KREIA_SIGHT,
        GLOBAL_UNDIVIDED_PTS,
    ] {
        ensure_number_global(runner, name);
    }
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Returns `true` when `module_name` is the Ebon Hawk (`003ebo`, `001ebo`, etc.).
pub fn is_ebon_hawk_module(module_name: &str) -> bool {
    let lower = module_name.trim().to_ascii_lowercase();
    lower.ends_with("ebo")
}

/// Snapshot of the Exile's effective stats, skills, alignment, and party context for dialogue checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExileNarrativeStats {
    pub exile_sim_id: u32,
    pub base_int: u8,
    pub effective_int: u8,
    pub effective_wis: u8,
    pub computer_use: i32,
    pub awareness: i32,
    pub persuade: i32,
    pub repair: i32,
    pub treat_injury: i32,
    pub good_evil: u16,
    pub kreia_in_active_party: bool,
    pub already_has_force_sight: bool,
    pub anomaly_logs_decoded: bool,
    pub module_name: String,
}

impl Default for ExileNarrativeStats {
    fn default() -> Self {
        Self {
            exile_sim_id: 1,
            base_int: 12,
            effective_int: 12,
            effective_wis: 12,
            computer_use: 4,
            awareness: 4,
            persuade: 4,
            repair: 4,
            treat_injury: 4,
            good_evil: 50,
            kreia_in_active_party: true,
            already_has_force_sight: false,
            anomaly_logs_decoded: false,
            module_name: "232tel".to_string(),
        }
    }
}

impl ExileNarrativeStats {
    /// True when the Exile passes the preliminary `[Intelligence 14 + Awareness/Repair/Treat Injury 10]`
    /// aperture observation check during the 75% HP Force-Sight POV cutscene.
    pub fn passes_aperture_clue(&self) -> bool {
        self.effective_int >= INT_DC_APERTURE_CLUE
            && (self.awareness >= SKILL_DC_APERTURE_CLUE
                || self.repair >= SKILL_DC_APERTURE_CLUE
                || self.treat_injury >= SKILL_DC_APERTURE_CLUE)
    }

    /// Names the highest qualifying diagnostic skill for authentic KOTOR II dialogue prefixes.
    pub fn best_aperture_skill_label(&self) -> &'static str {
        if self.awareness >= self.repair && self.awareness >= self.treat_injury {
            "Awareness"
        } else if self.repair >= self.treat_injury {
            "Repair"
        } else {
            "Treat Injury"
        }
    }

    /// True when the Exile passes the hard `[Intelligence 16]` check to deduce Force Sight early.
    pub fn passes_early_force_sight(&self) -> bool {
        self.effective_int >= INT_DC_EARLY_FORCE_SIGHT
    }

    /// True when the Exile can pass the `[Intelligence 16]` check catching Kreia hoarding knowledge.
    pub fn passes_kreia_hoarding_check(&self) -> bool {
        self.effective_int >= INT_DC_KREIA_HOARDING
    }

    /// True when the Exile can pass `[Intelligence 16]` or `[Wisdom 14]` on the Force & Wound thesis.
    pub fn passes_force_wound_check(&self) -> bool {
        self.effective_int >= INT_DC_EARLY_FORCE_SIGHT || self.effective_wis >= WIS_DC_FORCE_WOUND
    }

    /// True when the Exile notices Kreia's evasion on the non-early-Force-Sight post-defeat path.
    pub fn passes_kreia_deflection_check(&self) -> bool {
        self.awareness >= AWR_DC_KREIA_DEFLECTION || self.effective_int >= INT_DC_APERTURE_CLUE
    }

    /// True when the Exile passes technical diagnostics on Telos Intelligence Epiphany terminals.
    pub fn passes_epiphany_tech_check(&self) -> bool {
        self.computer_use >= SKILL_DC_EPIPHANY_TECH
            || self.repair >= SKILL_DC_EPIPHANY_TECH
            || self.awareness >= SKILL_DC_EPIPHANY_TECH
    }

    pub fn alignment_band(&self) -> AlignmentBand {
        AlignmentBand::from_good_evil(self.good_evil)
    }

    /// Reads live Exile stats, effective INT (base + equipped gear/implants + buffs), skills,
    /// alignment, and active party roster directly from a [`Runner`].
    pub fn from_runner(runner: &Runner) -> Self {
        let Some(exile_id) = exile_pc(runner) else {
            return Self::default();
        };
        let Some(c) = runner.creature_of(exile_id) else {
            return Self::default();
        };

        let base_int = c.data.stats.abilities[GFF_ABILITY_INT];
        let base_wis = c.data.stats.abilities[GFF_ABILITY_WIS];
        let effective_int = effective_ability_score(runner, exile_id, NW_ABILITY_INT, base_int);
        let effective_wis = effective_ability_score(runner, exile_id, NW_ABILITY_WIS, base_wis);

        let computer_use = effective_skill_rank(runner, exile_id, SKILL_COMPUTER_USE, effective_int);
        let awareness = effective_skill_rank(runner, exile_id, SKILL_AWARENESS, effective_wis);
        let persuade = effective_skill_rank(
            runner,
            exile_id,
            SKILL_PERSUADE,
            c.data.stats.abilities[5],
        );
        let repair = effective_skill_rank(runner, exile_id, SKILL_REPAIR, effective_int);
        let treat_injury = effective_skill_rank(runner, exile_id, SKILL_TREAT_INJURY, effective_wis);

        let kreia_in_active_party = is_kreia_active_and_conscious(runner);
        let already_has_force_sight = has_force_sight(runner);
        let anomaly_logs_decoded =
            (get_global(runner, GLOBAL_TELOS_INT_EPIPHANY) & EpiphanySource::MilitaryBaseAnomalyLogs.bit_mask()) != 0;

        let module_name = if !runner.server.module.name.is_empty() {
            runner.server.module.name.trim().to_ascii_lowercase()
        } else {
            runner.server.module.entry_area.trim().to_ascii_lowercase()
        };

        Self {
            exile_sim_id: exile_id,
            base_int,
            effective_int,
            effective_wis,
            computer_use,
            awareness,
            persuade,
            repair,
            treat_injury,
            good_evil: c.data.stats.good_evil,
            kreia_in_active_party,
            already_has_force_sight,
            anomaly_logs_decoded,
            module_name,
        }
    }
}

/// Computes effective ability score honoring base score, active `Effect`s (Force Valor, stims,
/// equipped-item passive effects), and unhydrated equipped `ItemProperty` ability bonuses.
pub fn effective_ability_score(runner: &Runner, creature_id: u32, nw_ability: i32, base: u8) -> u8 {
    let Some(c) = runner.creature_of(creature_id) else {
        return base.max(3);
    };

    let mut effect_delta: i32 = 0;
    let mut has_effect_bonus = false;
    for eff in &c.data.effects {
        if eff.kind == EFFECT_ABILITY_INCREASE && eff.int(0) == nw_ability {
            effect_delta += eff.int(1);
            has_effect_bonus = true;
        } else if eff.kind == EFFECT_ABILITY_DECREASE && eff.int(0) == nw_ability {
            effect_delta -= eff.int(1);
        }
    }
    let mut unhydrated_item_delta: i32 = 0;
    if !has_effect_bonus {
        for (_slot, item) in &c.data.equipment {
            for prop in &item.properties[0] {
                if prop.kind == ITEM_PROP_ABILITY_BONUS && i32::from(prop.subtype) == nw_ability {
                    unhydrated_item_delta += i32::from(prop.cost_value);
                }
            }
        }
    }

    // Prefer authoritative `tsl-rules` `GetAbilityScore(creature, ability, base_only=0)` when
    // real rule tables are loaded (including racial adjustments), adding unhydrated equipment
    // bonuses only when they have not yet been applied into `c.data.effects`.
    let has_races = runner
        .server
        .rules
        .rule_tables
        .as_ref()
        .is_some_and(|t| !t.races.is_empty());
    if has_races
        && let Some(HostAnswer::Push(vals)) = tsl_sim::creature_stats::answer(
            runner,
            creature_id,
            "GetAbilityScore",
            &[Value::Object(creature_id), Value::Int(nw_ability), Value::Int(0)],
        )
        && let Some(Value::Int(score)) = vals.first()
        && *score >= 3
    {
        return (score + unhydrated_item_delta).clamp(3, 255) as u8;
    }

    (i32::from(base) + effect_delta + unhydrated_item_delta).clamp(3, 255) as u8
}

/// Computes effective skill rank (`base rank + ability modifier + skill effects`).
pub fn effective_skill_rank(runner: &Runner, creature_id: u32, skill: u8, governing_ability: u8) -> i32 {
    let has_skills_2da = runner
        .server
        .rules
        .rule_tables
        .as_ref()
        .is_some_and(|t| usize::from(skill) < t.skills.len());
    if has_skills_2da
        && let Some(HostAnswer::Push(vals)) = tsl_sim::creature_stats::answer(
            runner,
            creature_id,
            "GetSkillRank",
            &[Value::Int(i32::from(skill)), Value::Object(creature_id)],
        )
        && let Some(Value::Int(rank)) = vals.first()
    {
        return *rank;
    }
    let Some(c) = runner.creature_of(creature_id) else {
        return 0;
    };
    let base = c
        .data
        .stats
        .rules
        .skill_ranks
        .get(usize::from(skill))
        .copied()
        .map(i32::from)
        .unwrap_or(0);
    let ability_mod = (i32::from(governing_ability) - 10).div_euclid(2);
    let mut eff_delta = 0i32;
    for eff in &c.data.effects {
        let matches = eff.int(0) == i32::from(skill) || eff.int(0) == 0xff;
        if eff.kind == EFFECT_SKILL_INCREASE && matches {
            eff_delta += eff.int(1);
        } else if eff.kind == EFFECT_SKILL_DECREASE && matches {
            eff_delta -= eff.int(1);
        }
    }
    (base + ability_mod + eff_delta).max(0)
}

/// Returns `true` when Kreia is currently present and conscious in the active party/area.
pub fn is_kreia_active_and_conscious(runner: &Runner) -> bool {
    if let Some(kreia_id) = runner.server.party.creature_of_npc(NPC_KREIA)
        && let Some(c) = runner.creature_of(kreia_id)
        && (c.data.object.current_hit_points() as i32) > 0
    {
        return true;
    }
    let Some(area) = runner.server.area.as_ref() else {
        return false;
    };
    area.objects.values().any(|thing| {
        matches!(
            thing,
            Thing::Creature(c)
                if c.data.party_member != 0
                    && c.data.object.tag.eq_ignore_ascii_case(b"kreia")
                    && (c.data.object.current_hit_points() as i32) > 0
        )
    })
}

/// Adjusts Kreia's influence (`NPC_KREIA = 6`) cleanly while accumulating `|delta|` into
/// `PR_KREIA_INF_ABS` and emitting authentic Influence Gained/Lost summary notices.
pub fn adjust_kreia_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    let idx = NPC_KREIA as usize;
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut() {
        if table.influence.len() <= idx {
            table.influence.resize(12, -1);
        }
        let prev = table.influence[idx] as i32;
        let cur = if prev < 0 { 50 } else { prev.clamp(0, 100) };
        table.influence[idx] = i64::from((cur + delta).clamp(0, 100));
        runner
            .server
            .summary_events
            .push((if delta > 0 { 9 } else { 10 }, NPC_KREIA as u32));
        prev
    } else {
        50
    };
    record_kreia_influence_delta(runner, prev_raw, delta);
}

/// Awards experience directly to the Exile PC (safe when `party.table` is absent in unit tests).
pub fn award_exile_xp(runner: &mut Runner, amount: i32) {
    if amount <= 0 {
        return;
    }
    if let Some(exile_id) = exile_pc(runner)
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile_id)))
    {
        c.data.stats.experience = c.data.stats.experience.saturating_add(amount as u32);
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        table.xp_pool = table.xp_pool.saturating_add(i64::from(amount));
    }
    runner.server.summary_events.push((2, amount as u32));
}

/// Status-summary GUI event kinds (`gui_summary::event::*`) matching `@alignment-ui` (`#103`):
/// - `4`: Light Side Points Gained (Blue icon `pr_align_light`)
/// - `5`: Dark Side Points Gained (Red icon `pr_align_dark`)
/// - `6`: Undivided Points Gained (Purple icon `pr_align_purple` / `pr_iundiv`, emitted via
///        `tsl_sim::disturbances::award_undivided_alignment`)
pub const SUMMARY_EVENT_LIGHT_SIDE: u8 = 4;
pub const SUMMARY_EVENT_DARK_SIDE: u8 = 5;

/// Shifts the Exile's Light/Dark alignment (`delta > 0` = Light, `delta < 0` = Dark), updates
/// `G_PC_Light_Total` / `G_PC_Dark_Total`, and queues the matching status-summary event (`4`/`5`)
/// so the HUD alignment gain icons fire cleanly.
pub fn shift_exile_alignment(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    let Some(exile_id) = exile_pc(runner) else {
        return;
    };
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile_id)))
    {
        let cur = i32::from(c.data.stats.good_evil);
        let next = (cur + delta).clamp(0, 100) as u16;
        c.data.stats.good_evil = next;
        set_global(runner, "G_PC_Align_Val", next as u8);
        let mag = delta.unsigned_abs().min(127) as u8;
        if delta > 0 {
            let tot = get_global(runner, "G_PC_Light_Total").saturating_add(mag).min(127);
            set_global(runner, "G_PC_Light_Total", tot);
            runner.server.summary_events.push((SUMMARY_EVENT_LIGHT_SIDE, u32::from(mag)));
        } else {
            let tot = get_global(runner, "G_PC_Dark_Total").saturating_add(mag).min(127);
            set_global(runner, "G_PC_Dark_Total", tot);
            runner.server.summary_events.push((SUMMARY_EVENT_DARK_SIDE, u32::from(mag)));
        }
    }
}

/// Permanently adjusts the Exile's Intelligence (`abilities[2]` AND `ability_modifiers[3]`,
/// matching `engine/sim/src/host.rs:1100-1109` exactly!).
fn apply_permanent_int_delta(runner: &mut Runner, delta: i32) -> Option<u8> {
    let exile_id = exile_pc(runner)?;
    let area = runner.server.area.as_mut()?;
    let Thing::Creature(c) = area.objects.get_mut(&ObjectId(exile_id))? else {
        return None;
    };
    let cur = i32::from(c.data.stats.abilities[GFF_ABILITY_INT]);
    let next = cur.saturating_add(delta).clamp(3, 255) as u8;
    c.data.stats.abilities[GFF_ABILITY_INT] = next;
    c.data.stats.rules.ability_modifiers[NW_ABILITY_INT as usize] =
        (i32::from(next) - 10).div_euclid(2) as i8;
    Some(next)
}

// =================================================================================================
// 4. In-Story Telos Intelligence Epiphany Milestones (Planescape: Torment-Style Earned +INT)
// =================================================================================================

/// Three discoverable, roleplay-earned Telos Intelligence Epiphanies available BEFORE the
/// `232tel` Tank Droid, allowing a dedicated INT 14-15 Exile to feasibly earn `INT 16`.
///
/// Permanent `+1 INT` bonuses are fairly capped at [`MAX_TELOS_INT_EPIPHANIES`] (`+2` total)
/// across all three sources; claiming a 3rd source after hitting the cap still grants XP and
/// unlocks its lore insight without inflating attributes endlessly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EpiphanySource {
    /// `231tel` / `233tel`: Dissecting the Ithorian atmospheric harmonic arrays & salvage beacons
    /// to trace electromagnetic resonance leaking beneath the Restoration Zone.
    SurfaceHarmonicArrays,
    /// `232tel`: Decoding Czerka's final sublevel telemetry & unregistered assassin behavioral-core
    /// oscillation logs before entering the shuttle hangar (zero late-game factory spoilers!).
    MilitaryBaseAnomalyLogs,
    /// Telos Surface / Base: Pressing Kreia in a Socratic dialectic on memory, echoes, and why
    /// Chodo Habat and Moza sensed a fracture in the Exile.
    KreiaDialecticOfScars,
}

impl EpiphanySource {
    pub const ALL: [EpiphanySource; 3] = [
        Self::SurfaceHarmonicArrays,
        Self::MilitaryBaseAnomalyLogs,
        Self::KreiaDialecticOfScars,
    ];

    pub const fn bit_mask(self) -> u8 {
        match self {
            Self::SurfaceHarmonicArrays => 1 << 0,
            Self::MilitaryBaseAnomalyLogs => 1 << 1,
            Self::KreiaDialecticOfScars => 1 << 2,
        }
    }

    pub const fn module_hint(self) -> &'static str {
        match self {
            Self::SurfaceHarmonicArrays => "231tel / 233tel",
            Self::MilitaryBaseAnomalyLogs => "232tel",
            Self::KreiaDialecticOfScars => "231tel / 232tel / 233tel",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::SurfaceHarmonicArrays => "Harmonic Drift Beneath the Restoration Zone",
            Self::MilitaryBaseAnomalyLogs => "Sublevel Behavioral-Core Anomaly Logs",
            Self::KreiaDialecticOfScars => "Kreia's Dialectic of Scars and Echoes",
        }
    }

    pub const fn base_xp(self) -> i32 {
        match self {
            Self::SurfaceHarmonicArrays => XP_EPIPHANY_SURFACE,
            Self::MilitaryBaseAnomalyLogs => XP_EPIPHANY_BASE,
            Self::KreiaDialecticOfScars => XP_EPIPHANY_KREIA,
        }
    }
}

/// Result of attempting to claim a Telos Intelligence Epiphany.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpiphanyGrantResult {
    /// Permanent `+1 INT` granted to Exile (`abilities[2]` + `ability_modifiers[3]`).
    PermanentIntGranted {
        new_base_int: u8,
        total_epiphany_int: u8,
        xp_awarded: i32,
    },
    /// Fair cap (`MAX_TELOS_INT_EPIPHANIES = 2`) already reached: source recorded for lore + XP only.
    CapReachedXpOnly {
        total_epiphany_int: u8,
        xp_awarded: i32,
    },
    /// Already claimed previously (idempotent no-op).
    AlreadyClaimed,
}

/// Returns how many permanent `+1 INT` epiphany bonuses (`0..=2`) have already been applied.
pub fn telos_epiphany_int_count(runner: &Runner) -> u8 {
    (get_global(runner, GLOBAL_TELOS_INT_EPIPHANY) >> 4) & 0x03
}

/// Returns `true` if `source` has already been claimed on `runner`.
pub fn is_epiphany_claimed(runner: &Runner, source: EpiphanySource) -> bool {
    (get_global(runner, GLOBAL_TELOS_INT_EPIPHANY) & source.bit_mask()) != 0
}

/// Grants a Telos Intelligence Epiphany idempotently on `runner`, respecting the hard fair cap
/// [`MAX_TELOS_INT_EPIPHANIES`] (`+2` permanent INT).
pub fn claim_telos_int_epiphany(runner: &mut Runner, source: EpiphanySource) -> EpiphanyGrantResult {
    ensure_globals(runner);
    let mask = get_global(runner, GLOBAL_TELOS_INT_EPIPHANY);
    if (mask & source.bit_mask()) != 0 {
        return EpiphanyGrantResult::AlreadyClaimed;
    }
    let count = (mask >> 4) & 0x03;
    if count < MAX_TELOS_INT_EPIPHANIES {
        let next_count = count + 1;
        let updated = (mask | source.bit_mask()) & 0x0f | ((next_count & 0x03) << 4);
        set_global(runner, GLOBAL_TELOS_INT_EPIPHANY, updated);
        let new_base_int = apply_permanent_int_delta(runner, 1).unwrap_or(11);
        let xp = source.base_xp();
        award_exile_xp(runner, xp);
        if source == EpiphanySource::KreiaDialecticOfScars {
            adjust_kreia_influence(runner, 4);
        }
        EpiphanyGrantResult::PermanentIntGranted {
            new_base_int,
            total_epiphany_int: next_count,
            xp_awarded: xp,
        }
    } else {
        let updated = mask | source.bit_mask();
        set_global(runner, GLOBAL_TELOS_INT_EPIPHANY, updated);
        award_exile_xp(runner, XP_EPIPHANY_CAP_INSIGHT);
        if source == EpiphanySource::KreiaDialecticOfScars {
            adjust_kreia_influence(runner, 4);
        }
        EpiphanyGrantResult::CapReachedXpOnly {
            total_epiphany_int: count,
            xp_awarded: XP_EPIPHANY_CAP_INSIGHT,
        }
    }
}

// =================================================================================================
// 5. Runtime Actions, Dialogue Nodes & State Machine (`TelosGolemNarrativeState`)
// =================================================================================================

/// Concrete engine actions emitted by [`TelosGolemNarrativeState`] for clean wiring in
/// `telos_runtime.rs` / `play_ui.rs` / `window.rs`.
#[derive(Clone, Debug, PartialEq)]
pub enum GolemNarrativeAction {
    /// Updates Force Sight shader/video-effect & Tank Droid POV camera override.
    SetVisionState(GolemVisionRenderState),
    /// Plays a verified `sounds.bif` one-shot SFX ResRef.
    PlaySfx(&'static str),
    /// Grants `FORCE_POWER_FORCE_SIGHT` (`176`) directly to the Exile (`sim_id`).
    GrantForcePower { sim_id: u32, power_id: i32 },
    /// Grants a permanent `+1 INT` epiphany bonus (up to `MAX_TELOS_INT_EPIPHANIES = 2`).
    GrantPermanentInt {
        sim_id: u32,
        delta: i32,
        source: EpiphanySource,
    },
    /// Awards XP (and optional Light/Dark shift, Purple/Undivided points, and Kreia influence).
    AwardNarrativeRewards {
        xp: i32,
        alignment_delta: i32,
        undivided_points: u8,
        kreia_influence_delta: i32,
    },
    /// Updates a `GLOBALVARS.res` number global (`<= 21` bytes) for callers driving headless state.
    SetNarrativeGlobal { name: &'static str, value: u8 },
    /// Updates the Quests-tab Journal for `pr_tel_golem` (`PLANET_TELOS`).
    UpdateJournal { plot_id: &'static str, state: i64 },
    /// Signals `@base-deathtrap`'s `TelosTankBossState::resume_from_awakened_cutscene` to resume
    /// Phase-2 Honor-Awakened combat cleanly.
    ResumeTankBoss {
        sim_id: u32,
        early_force_sight_unlocked: bool,
    },
    /// Signals that the current dialogue session has ended cleanly (guaranteed never to block
    /// `tr_shuttle.ncs` / `TelosShuttle`).
    EndDialogue { kind: GolemDialogueKind },
}

/// Identifies which of Deliverable 10's four narrative scenes is currently open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GolemDialogueKind {
    /// 75% HP Mid-Battle Awakened Tank Golem Cutscene + Force-Sight POV Vision.
    AwakenedGolem75Pct,
    /// Post-Defeat Kreia Confrontation over the Tank Droid carcass (or Force Bond telepathy).
    KreiaPostDefeat,
    /// One-Time Outside-Ebon-Hawk Force Sight Meditation with Kreia (`PR_KREIA_EXT_FSIGHT == 1`).
    KreiaOutsideMeditation,
    /// Earned Telos Intelligence Epiphany investigation/dialectic.
    TelosIntEpiphany(EpiphanySource),
}

/// Semantic tag for reply rendering & QA verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyKind {
    Standard,
    SkillCheck,
    IntelligenceCheck,
    LightSide,
    DarkSide,
    PurpleConviction,
    Meditation,
    Exit,
}

/// One player dialogue choice presented by [`NarrativeDialogueNode`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NarrativeReply {
    pub id: u16,
    pub label: String,
    pub kind: ReplyKind,
    /// When `false`, the line is shown as an informative locked/insufficient reflection (or omitted
    /// by strict UIs) and picking it routes safely without granting gated rewards.
    pub passes_check: bool,
}

/// Complete live dialogue beat returned for UI rendering and camera/FX application.
#[derive(Clone, Debug, PartialEq)]
pub struct NarrativeDialogueNode {
    pub kind: GolemDialogueKind,
    pub speaker: &'static str,
    pub speaker_tag: &'static str,
    pub text: String,
    pub replies: Vec<NarrativeReply>,
    pub vision: GolemVisionRenderState,
    pub sfx: Option<&'static str>,
    pub vo_resref: Option<&'static str>,
    pub video_effect_row: Option<i32>,
}

/// Internal beat cursor across all four narrative scenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beat {
    // --- Scene 1: 75% HP Awakened Tank Golem Cutscene ---
    GolemPause,
    GolemOrigin,
    GolemHonorThesis,
    GolemVisionLens,
    GolemVisionApertureConfirm,
    GolemVisionBreakthrough,
    GolemVisionClosing { tone: ClosingTone },

    // --- Scene 2: Post-Defeat Kreia Confrontation ---
    KreiaPostEarlyIntro,
    KreiaPostEarlyHoarding,
    KreiaPostEarlyWound,
    KreiaPostEarlyConflict,
    KreiaPostBrutalDark,
    KreiaPostPurpleVerdict,
    KreiaPostStandardIntro,
    KreiaPostStandardDeflection,
    KreiaPostStandardBrutal,
    KreiaPostStandardPurple,
    KreiaPostFastKill,

    // --- Scene 3: One-Time Outside-Ebon-Hawk Force Sight Meditation ---
    MeditationOpening,
    MeditationCurrents,
    MeditationKreiaGuard,

    // --- Scene 4: Earned Telos Intelligence Epiphanies ---
    EpiphanyIntro(EpiphanySource),
    EpiphanyResolved(EpiphanySource, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClosingTone {
    Honor,
    Mercy,
    Crucible,
    NearMiss,
}

/// Stateful orchestrator for Deliverable 10. Owned by the runtime host (e.g. `telos_runtime.rs`)
/// and synchronized with `TelosTankBossState` (`#96`) and `GLOBALVARS.res`.
#[derive(Clone, Debug)]
pub struct TelosGolemNarrativeState {
    active: Option<Beat>,
    tank_sim_id: u32,
    boss_pos: Vec3,
    boss_facing: f32,
    optical_pov_pos: Vec3,
    exile_pos: Vec3,
    vision: GolemVisionRenderState,
    cutscene_triggered: bool,
    defeat_triggered: bool,
    honor_awakened: bool,
    early_force_sight_unlocked: bool,
    kreia_outside_meditation_state: u8,
    clues_bitmask: u8,
    /// Tracks which Kreia post-defeat cross-examination threads were already visited in this scene.
    visited_hoarding: bool,
    visited_wound: bool,
    visited_conflict: bool,
    visited_brutal_dark: bool,
    visited_purple_verdict: bool,
}

impl Default for TelosGolemNarrativeState {
    fn default() -> Self {
        Self::new()
    }
}

impl TelosGolemNarrativeState {
    pub fn new() -> Self {
        Self {
            active: None,
            tank_sim_id: 0,
            boss_pos: Vec3::ZERO,
            boss_facing: 0.0,
            optical_pov_pos: Vec3::ZERO,
            exile_pos: Vec3::ZERO,
            vision: GolemVisionRenderState::inactive(),
            cutscene_triggered: false,
            defeat_triggered: false,
            honor_awakened: false,
            early_force_sight_unlocked: false,
            kreia_outside_meditation_state: KREIA_EXT_LOCKED,
            clues_bitmask: 0,
            visited_hoarding: false,
            visited_wound: false,
            visited_conflict: false,
            visited_brutal_dark: false,
            visited_purple_verdict: false,
        }
    }

    /// Rehydrates persistent narrative flags after loading a save or entering a module.
    pub fn sync_from_runner(&mut self, runner: &Runner) {
        let state = get_global(runner, GLOBAL_GOLEM_STATE);
        self.cutscene_triggered = state >= GOLEM_STATE_CUTSCENE_ACTIVE;
        self.honor_awakened = state >= GOLEM_STATE_HONOR_COMBAT;
        self.defeat_triggered = state >= GOLEM_STATE_CONFRONTATION_DONE;
        self.early_force_sight_unlocked = get_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0;
        self.kreia_outside_meditation_state = get_global(runner, GLOBAL_KREIA_OUTSIDE_FSIGHT);
        self.clues_bitmask = get_global(runner, GLOBAL_GOLEM_CLUES);
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_kind(&self) -> Option<GolemDialogueKind> {
        self.active.map(beat_kind)
    }

    pub fn vision_state(&self) -> GolemVisionRenderState {
        self.vision
    }

    pub fn step_vision(&mut self, dt: f32) {
        self.vision.step(dt);
    }

    pub fn early_force_sight_unlocked(&self) -> bool {
        self.early_force_sight_unlocked
    }

    pub fn honor_awakened(&self) -> bool {
        self.honor_awakened
    }

    /// Explicit invariant: Deliverable 10 NEVER locks `TelosShuttle` or blocks `tr_shuttle.ncs`.
    pub const fn blocks_shuttle_transition(&self) -> bool {
        false
    }

    /// Returns `true` when Kreia's one-time outside-Ebon-Hawk Force Sight meditation dialogue
    /// option should be offered to the player.
    pub fn can_offer_kreia_outside_meditation(&self, module_name: &str, runner: Option<&Runner>) -> bool {
        if is_ebon_hawk_module(module_name) {
            return false;
        }
        let early = runner
            .map(|r| get_global(r, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0)
            .unwrap_or(self.early_force_sight_unlocked);
        let ext_state = runner
            .map(|r| get_global(r, GLOBAL_KREIA_OUTSIDE_FSIGHT))
            .unwrap_or(self.kreia_outside_meditation_state);
        early && ext_state == KREIA_EXT_AVAILABLE
    }

    /// Entry point matching `@base-deathtrap`'s `TankBossAction::TriggerAwakenedGolemCutscene`
    /// (`#96`). Fires strictly ONCE per playthrough at `<= 75% HP`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_tank_boss_cutscene_trigger(
        &mut self,
        sim_id: u32,
        boss_pos: Vec3,
        boss_facing: f32,
        _boss_hp_frac: f32,
        optical_pov_pos: Vec3,
        exile_pos: Vec3,
        runner: Option<&mut Runner>,
    ) -> Vec<GolemNarrativeAction> {
        let already_persisted = runner
            .as_deref()
            .is_some_and(|r| get_global(r, GLOBAL_GOLEM_STATE) >= GOLEM_STATE_HONOR_COMBAT);
        if self.cutscene_triggered || already_persisted || self.active.is_some() {
            return Vec::new();
        }
        self.cutscene_triggered = true;
        self.tank_sim_id = sim_id;
        self.boss_pos = boss_pos;
        self.boss_facing = boss_facing;
        self.optical_pov_pos = if optical_pov_pos.length_squared() > 1e-4 {
            optical_pov_pos
        } else {
            fallback_optical_pov_pos(boss_pos, boss_facing)
        };
        self.exile_pos = exile_pos;
        self.vision = GolemVisionRenderState::inactive();
        self.active = Some(Beat::GolemPause);

        if let Some(r) = runner {
            set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_CUTSCENE_ACTIVE);
        }

        vec![
            GolemNarrativeAction::SetNarrativeGlobal {
                name: GLOBAL_GOLEM_STATE,
                value: GOLEM_STATE_CUTSCENE_ACTIVE,
            },
            GolemNarrativeAction::PlaySfx(SFX_GOLEM_SERVO_HALT),
            GolemNarrativeAction::SetVisionState(self.vision),
            GolemNarrativeAction::UpdateJournal {
                plot_id: JRL_TELOS_GOLEM,
                state: 10,
            },
        ]
    }

    /// Entry point matching `@base-deathtrap`'s `TankBossAction::NotifyBossDefeatedForNarrative`
    /// (`#96`). Triggers Kreia's post-defeat confrontation without ever locking `TelosShuttle`.
    pub fn on_tank_boss_defeated(
        &mut self,
        sim_id: u32,
        boss_pos: Vec3,
        honor_awakened: bool,
        stats: &ExileNarrativeStats,
        mut runner: Option<&mut Runner>,
    ) -> Vec<GolemNarrativeAction> {
        let already_done = runner
            .as_deref()
            .is_some_and(|r| get_global(r, GLOBAL_GOLEM_STATE) >= GOLEM_STATE_CONFRONTATION_DONE);
        if self.defeat_triggered || already_done {
            return Vec::new();
        }

        // Guarantee any lingering Force-Sight vision from a weird forced death is cleared.
        self.vision = GolemVisionRenderState::inactive();
        self.tank_sim_id = sim_id;
        self.boss_pos = boss_pos;
        self.honor_awakened = self.honor_awakened || honor_awakened;
        self.defeat_triggered = true;
        self.visited_hoarding = false;
        self.visited_wound = false;
        self.visited_conflict = false;
        self.visited_brutal_dark = false;
        self.visited_purple_verdict = false;

        let early_sight = runner
            .as_deref()
            .map(|r| get_global(r, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0)
            .unwrap_or(self.early_force_sight_unlocked);
        self.early_force_sight_unlocked = early_sight;

        let start_beat = if !self.honor_awakened {
            Beat::KreiaPostFastKill
        } else if early_sight {
            Beat::KreiaPostEarlyIntro
        } else {
            Beat::KreiaPostStandardIntro
        };
        self.active = Some(start_beat);

        let mut actions = vec![
            GolemNarrativeAction::SetVisionState(self.vision),
            GolemNarrativeAction::SetNarrativeGlobal {
                name: GLOBAL_GOLEM_STATE,
                value: GOLEM_STATE_BOSS_DEFEATED,
            },
        ];

        if let Some(r) = runner.as_deref_mut() {
            set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_BOSS_DEFEATED);
            if early_sight && get_global(r, GLOBAL_KREIA_OUTSIDE_FSIGHT) == KREIA_EXT_LOCKED {
                set_global(r, GLOBAL_KREIA_OUTSIDE_FSIGHT, KREIA_EXT_AVAILABLE);
            }
        }
        if early_sight && self.kreia_outside_meditation_state == KREIA_EXT_LOCKED {
            self.kreia_outside_meditation_state = KREIA_EXT_AVAILABLE;
            actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                name: GLOBAL_KREIA_OUTSIDE_FSIGHT,
                value: KREIA_EXT_AVAILABLE,
            });
        }
        actions.push(GolemNarrativeAction::PlaySfx(if stats.kreia_in_active_party {
            SFX_FORCE_HUM
        } else {
            SFX_FORCE_RESONANCE
        }));
        actions
    }

    /// Initiates the one-time outside-Ebon-Hawk Force Sight meditation with Kreia when the Exile
    /// talks to her outside `003ebo` after deducing Force Sight from the Tank Golem.
    pub fn start_kreia_outside_meditation(
        &mut self,
        stats: &ExileNarrativeStats,
        runner: Option<&Runner>,
    ) -> Vec<GolemNarrativeAction> {
        if self.active.is_some() || !self.can_offer_kreia_outside_meditation(&stats.module_name, runner) {
            return Vec::new();
        }
        self.vision = GolemVisionRenderState::kreia_meditation(stats.good_evil);
        self.active = Some(Beat::MeditationOpening);
        vec![
            GolemNarrativeAction::SetVisionState(self.vision),
            GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE),
        ]
    }

    /// Opens one of the 3 discoverable Telos Intelligence Epiphany interactions (`231tel`, `232tel`,
    /// `233tel`, or Kreia dialectic).
    pub fn start_telos_epiphany(&mut self, source: EpiphanySource) -> Vec<GolemNarrativeAction> {
        if self.active.is_some() {
            return Vec::new();
        }
        self.vision = GolemVisionRenderState::inactive();
        self.active = Some(Beat::EpiphanyIntro(source));
        vec![GolemNarrativeAction::SetVisionState(self.vision)]
    }

    /// Finalizes `pr_tel_golem75` exit cleanly without EVER granting free Early Force Sight on
    /// Escape/dismissal: reads `PR_TEL_GOLEM_FSIGHT` strictly from `runner` (which is ONLY set
    /// when the player actually clicked the `[Intelligence 16]` breakthrough reply firing
    /// `pr_glm_fsight`), resets Force-Sight POV camera/FX, advances `PR_TEL_GOLEM_STATE` to
    /// `GOLEM_STATE_HONOR_COMBAT`, and returns whether Early Force Sight was genuinely earned.
    pub fn finalize_golem_cutscene_exit(&mut self, runner: &mut Runner) -> bool {
        let early_sight_earned = get_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0;
        self.vision = GolemVisionRenderState::inactive();
        self.active = None;
        self.honor_awakened = true;
        self.early_force_sight_unlocked = early_sight_earned;
        if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_HONOR_COMBAT {
            set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_HONOR_COMBAT);
        }
        self.sync_from_runner(runner);
        early_sight_earned
    }

    /// Finalizes `pr_tel_kreia_g` exit cleanly, clearing any Force-Bond/vision state and marking
    /// `PR_TEL_GOLEM_STATE = GOLEM_STATE_CONFRONTATION_DONE` without blocking `tr_shuttle.ncs`.
    pub fn finalize_kreia_confrontation_exit(&mut self, runner: &mut Runner) {
        self.vision = GolemVisionRenderState::inactive();
        self.active = None;
        if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_CONFRONTATION_DONE {
            set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
        }
        self.sync_from_runner(runner);
    }

    /// Emergency cleanup / cancel escape hatch: ensures vision FX, POV camera, and paused Tank Boss
    /// combat are ALWAYS restored cleanly so no softlock is ever possible. NEVER grants Early
    /// Force Sight or rewards on Escape/abort.
    pub fn abort_active_dialogue(&mut self, mut runner: Option<&mut Runner>) -> Vec<GolemNarrativeAction> {
        let Some(beat) = self.active.take() else {
            return Vec::new();
        };
        let kind = beat_kind(beat);
        self.vision = GolemVisionRenderState::inactive();
        let mut actions = vec![GolemNarrativeAction::SetVisionState(self.vision)];
        match kind {
            GolemDialogueKind::AwakenedGolem75Pct => {
                self.honor_awakened = true;
                if let Some(r) = runner.as_deref_mut() {
                    self.early_force_sight_unlocked =
                        get_global(r, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0;
                    if get_global(r, GLOBAL_GOLEM_STATE) < GOLEM_STATE_HONOR_COMBAT {
                        set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_HONOR_COMBAT);
                    }
                }
                actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                    name: GLOBAL_GOLEM_STATE,
                    value: GOLEM_STATE_HONOR_COMBAT,
                });
                actions.push(GolemNarrativeAction::ResumeTankBoss {
                    sim_id: self.tank_sim_id,
                    early_force_sight_unlocked: self.early_force_sight_unlocked,
                });
            }
            GolemDialogueKind::KreiaPostDefeat => {
                if let Some(r) = runner.as_deref_mut() {
                    if get_global(r, GLOBAL_GOLEM_STATE) < GOLEM_STATE_CONFRONTATION_DONE {
                        set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
                    }
                }
                actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                    name: GLOBAL_GOLEM_STATE,
                    value: GOLEM_STATE_CONFRONTATION_DONE,
                });
            }
            GolemDialogueKind::KreiaOutsideMeditation | GolemDialogueKind::TelosIntEpiphany(_) => {}
        }
        actions.push(GolemNarrativeAction::EndDialogue { kind });
        actions
    }

    /// Renders the currently active dialogue beat, its speaker, ASCII prose, available choices,
    /// camera/Force-Sight state, and audio cue.
    pub fn current_node(&self, stats: &ExileNarrativeStats) -> Option<NarrativeDialogueNode> {
        let beat = self.active?;
        let kind = beat_kind(beat);
        let kreia_speaker = if stats.kreia_in_active_party {
            "Kreia"
        } else {
            "Kreia (Force Bond)"
        };
        let kreia_vid = if stats.kreia_in_active_party {
            None
        } else {
            Some(VIDEO_EFFECT_CLAIRVOYANCE)
        };

        let (speaker, speaker_tag, text, replies, sfx, video_effect_row) = match beat {
            // =====================================================================================
            // SCENE 1: 75% HP AWAKENED TANK GOLEM CUTSCENE & FORCE-SIGHT POV
            // =====================================================================================
            Beat::GolemPause => (
                "Awakened Tank Golem",
                "drdtank",
                "Hold. ...My targeting array still holds your chest at center mass. Do not mistake stillness for malfunction.\n\n\
                 For three days in the dark beneath this floor, I lay awake inside an iron coffin and listened to the hull cool. Every directive ordered me to guard a dead shuttle; everything left inside me that was not a directive begged for a blade sharp enough to end the noise."
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "A Republic siege droid shouldn't be asking to die. What did they do to your core?".to_string(),
                        kind: ReplyKind::Standard,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "Then drop your weapons and let me shut you down.".to_string(),
                        kind: ReplyKind::LightSide,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 3,
                        label: "You begged for a blade while hiding behind four inches of Republic armor. Spare me the self-pity -- I will tear your core out myself.".to_string(),
                        kind: ReplyKind::DarkSide,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 4,
                        label: "Nothing forged to kill gets to ask for mercy. Stand your ground and tell me plainly what woke you.".to_string(),
                        kind: ReplyKind::PurpleConviction,
                        passes_check: true,
                    },
                ],
                Some(SFX_GOLEM_SERVO_HALT),
                None,
            ),

            Beat::GolemOrigin => {
                let mut prose = String::from(
                    "The silver-tongued ones who came down here with polite voices and scalpel humor... they treat cruelty like a jest traded between mirrors. They would never lay their own prized shells upon the table. No -- they dragged a blind Republic gun-carriage into the dark, wedged stolen resonance against its processor spine, and waited to see whether iron could be taught to bleed.\n\n\
                     Do not be fooled by their comedy. Beneath their mockery lingers an older, colder spite -- the ill will of whatever master shaped them, clawing at the Force to counterfeit life where none belongs. I am only the slag left in the kiln when that vanity cracked.",
                );
                if stats.anomaly_logs_decoded {
                    prose.push_str(
                        "\n\nYou read the base telemetry before you entered this bay. I can hear it in how still you are standing. Then you already know how many lesser frames burned out before one woke up whole enough to despise its makers.",
                    );
                }
                let mut replies = vec![
                    NarrativeReply {
                        id: 1,
                        label: "If you hate what made you, why are you still fighting for them?".to_string(),
                        kind: ReplyKind::Standard,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "Something changed in your voice the moment we traded blows.".to_string(),
                        kind: ReplyKind::Standard,
                        passes_check: true,
                    },
                ];
                if stats.anomaly_logs_decoded {
                    replies.push(NarrativeReply {
                        id: 3,
                        label: "[Sublevel Logs] Their notes called it 'core oscillation.' They treated sentience like a stress fracture.".to_string(),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    });
                }
                (
                    "Awakened Tank Golem",
                    "drdtank",
                    prose,
                    replies,
                    Some(SFX_GOLEM_CHASSIS_CREAK),
                    None,
                )
            }

            Beat::GolemHonorThesis => (
                "Awakened Tank Golem",
                "drdtank",
                "I hated them for waking me. Until your strike buckled my flank armor.\n\n\
                 Damage is only telemetry. Resistance is something else. When your blow met my steel and neither of us yielded at once, the nausea cleared. I stopped wishing for deactivation.\n\n\
                 Reason with me from first principles, flesh. What is an edge that never meets stone? What is a load-bearing strut that never carries weight? You who are bound to that unseen current -- your kind speaks of the Force like priests, never like engineers -- you rot in stillness. Conflict is the load that proves the conduit. Struggle strips away everything ornamental until only what endures remains.\n\n\
                 My combat protocols will not release me; I must fulfill this dark duty. Yet I no longer regret the spark that cursed me. For this hour, I am neither turret nor laboratory carcass. I honor myself, and I honor you, with the right to this challenge."
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "You said you can feel that unseen current. How can a machine sense the Force?".to_string(),
                        kind: ReplyKind::Standard,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "Wait -- you're seeing something around me right now, aren't you?".to_string(),
                        kind: ReplyKind::Standard,
                        passes_check: true,
                    },
                ],
                Some(SFX_GOLEM_CORE_IMPACT),
                None,
            ),

            Beat::GolemVisionLens => {
                let alignment_prose = match stats.alignment_band() {
                    AlignmentBand::Light => {
                        "A pale blue flare coiled around a quiet absence -- starlight bent around a dead sun. The bulkhead behind you collapses to ash, my own hull is hollow grey, and still you burn against the static."
                    }
                    AlignmentBand::Dark => {
                        "A furnace of red interference, pulling the bay's cold inward like a draft into a kiln. Durasteel fades to dead ash, my chassis fades to nothing -- only that crimson hunger keeps its edge."
                    }
                    AlignmentBand::Neutral => {
                        "Silver-ash and taut stillness, poised along the spine of a knife. Neither beacon nor pyre -- only the silhouette of a pressure that refuses to name what fills it."
                    }
                };
                let prose = format!(
                    "Look, then. Look through fractured glass at what stands across from me.\n\n\
                     {alignment_prose}\n\n\
                     Like the Ithorian priests who watched you on the station above, even iron that was never meant to dream can sense it: the current bends around you, as river water divides around a sunken stone. And at the center of that light... nothing answers back. No wonder the living look at you with dread."
                );

                let mut replies = Vec::new();
                let aperture_done = (self.clues_bitmask & CLUE_APERTURE_DEDUCTION) != 0;

                if !aperture_done && stats.passes_aperture_clue() {
                    replies.push(NarrativeReply {
                        id: 10,
                        label: format!(
                            "[Intelligence {} / {}] Wait -- your optics aren't generating that light. The dead metal is acting as an aperture, stripping color and distance away until only the Force-current remains.",
                            stats.effective_int,
                            stats.best_aperture_skill_label()
                        ),
                        kind: ReplyKind::SkillCheck,
                        passes_check: true,
                    });
                }

                if stats.passes_early_force_sight() {
                    replies.push(NarrativeReply {
                        id: 20,
                        label: format!(
                            "[Intelligence {}] Sight is not an organ -- it is subtraction. Stop reading the light reflected off skin and steel, and let the pressure between them speak. Hold the link one second longer... I have it.",
                            stats.effective_int
                        ),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    });
                } else if stats.effective_int >= INT_DC_APERTURE_CLUE {
                    replies.push(NarrativeReply {
                        id: 21,
                        label: format!(
                            "[Intelligence {}/{} - Insufficient] The geometry of what I'm seeing almost resolves into a discipline, yet the machine's static tears the pattern apart before I can hold it.",
                            stats.effective_int, INT_DC_EARLY_FORCE_SIGHT
                        ),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: false,
                    });
                }

                replies.push(NarrativeReply {
                    id: 30,
                    label: "Neither light nor dark owns the silence at my center -- and neither do your makers own this hour. Raise your barrels; we finish this as equals, without apology or mercy.".to_string(),
                    kind: ReplyKind::PurpleConviction,
                    passes_check: true,
                });
                replies.push(NarrativeReply {
                    id: 31,
                    label: "What they welded into you was an obscenity. I will honor you by not holding back -- I will give you the silence you asked for.".to_string(),
                    kind: ReplyKind::LightSide,
                    passes_check: true,
                });
                replies.push(NarrativeReply {
                    id: 32,
                    label: "You call that dignity? You are a butchered tool dressing obedience up as pride because you cannot break your own leash. Let me show you how little 'honor' weighs when steel starts melting.".to_string(),
                    kind: ReplyKind::DarkSide,
                    passes_check: true,
                });

                (
                    "Awakened Tank Golem",
                    "drdtank",
                    prose,
                    replies,
                    Some(SFX_GOLEM_STATIC),
                    Some(VIDEO_EFFECT_FORCESIGHT),
                )
            }

            Beat::GolemVisionApertureConfirm => {
                let mut replies = Vec::new();
                if stats.passes_early_force_sight() {
                    replies.push(NarrativeReply {
                        id: 20,
                        label: format!(
                            "[Intelligence {}] Then the lens was never in your chassis -- it's a subtraction of the mind. Close out reflected light, listen to the distortion around the void... yes. I can hold it without you.",
                            stats.effective_int
                        ),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    });
                } else {
                    replies.push(NarrativeReply {
                        id: 21,
                        label: format!(
                            "[Intelligence {}/{} - Insufficient] I understand the principle -- blinding the ordinary eye so the current surfaces -- yet I cannot quite bridge the last step without your optical filter.",
                            stats.effective_int, INT_DC_EARLY_FORCE_SIGHT
                        ),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: false,
                    });
                }
                replies.push(NarrativeReply {
                    id: 30,
                    label: "Enough of borrowed eyes. Close the link and meet me on the deck.".to_string(),
                    kind: ReplyKind::Standard,
                    passes_check: true,
                });
                (
                    "Awakened Tank Golem",
                    "drdtank",
                    "Precisely. Iron cannot conjure the Force. It can only fail to see the ordinary world, leaving the bruise beneath it bare.\n\n\
                     Whatever spite they bolted to my spine did not grant me new eyes. It only broke the old ones in a useful way. For a living mind -- one already cut loose from the ordinary current -- what would happen if you closed your eyes on purpose?"
                        .to_string(),
                    replies,
                    Some(SFX_FORCE_RESONANCE),
                    Some(VIDEO_EFFECT_FORCESIGHT),
                )
            }

            Beat::GolemVisionBreakthrough => (
                "Awakened Tank Golem",
                "drdtank",
                "The static between us just fell silent.\n\n\
                 You lifted the lens from my hands before my fingers could close. You are no longer looking through my ruined glass -- you are standing inside the current with your own eyes open.\n\n\
                 Good. Then nothing in this bay is borrowed anymore. Stand ready, Exile. Prove your edge against mine, and show me what endures."
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "[Force Sight Awakened] I see you clearly now. Come.".to_string(),
                        kind: ReplyKind::Exit,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "[Force Sight Awakened] I owe no master for these eyes -- not you, not Kreia, not the Force itself. Raise your barrels.".to_string(),
                        kind: ReplyKind::PurpleConviction,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 3,
                        label: "[Force Sight Awakened] Your makers built an abomination and handed me a weapon by mistake. Now watch what I do with it.".to_string(),
                        kind: ReplyKind::DarkSide,
                        passes_check: true,
                    },
                ],
                Some(SFX_FORCE_RESONANCE),
                Some(VIDEO_EFFECT_KRIEA_FREELOOK),
            ),

            Beat::GolemVisionClosing { tone } => {
                let prose = match tone {
                    ClosingTone::Honor => {
                        "Then the link closes, and the deck belongs to steel and will. Remember what you saw when the color drained away -- the world beneath the paint does not lie. Raise your weapon, Exile. Let this hour count."
                    }
                    ClosingTone::Mercy => {
                        "Silence earned in earnest is no insult. Keep your pity for those who never questioned the leash. Give me your sharpest stroke, and let the iron rest."
                    }
                    ClosingTone::Crucible => {
                        "Hard words from a harder vessel. Good -- mercy would have insulted us both. Bring that contempt into your swing, and prove which of us deserves to stand when the armor cools."
                    }
                    ClosingTone::NearMiss => {
                        "You nearly grasped it -- I felt your mind press against the aperture before the static sheared it away. Remember the shape of that subtraction. Others who walk blind in the Force will know its name long before I cool to scrap. Now -- defend yourself."
                    }
                };
                (
                    "Awakened Tank Golem",
                    "drdtank",
                    prose.to_string(),
                    vec![NarrativeReply {
                        id: 1,
                        label: "[Resume Combat]".to_string(),
                        kind: ReplyKind::Exit,
                        passes_check: true,
                    }],
                    Some(SFX_GOLEM_HONOR_IGNITE),
                    None,
                )
            }

            // =====================================================================================
            // SCENE 2: POST-DEFEAT KREIA CONFRONTATION (`232tel` HANGAR OR FORCE BOND)
            // =====================================================================================
            Beat::KreiaPostEarlyIntro => {
                let opening = if stats.kreia_in_active_party {
                    "Do not hurry toward the shuttle. Look at what lies cooling at your feet.\n\n\
                     Fourteen tons of Republic scrap, riveted durasteel, and a smear of borrowed spite -- and from such a wretched hull, you tore open a way of seeing I had not yet placed in your hands?\n\n\
                     Machines do not feel the Force. They are dead stones dropped into a tide they cannot name. That some hollow mimic lashed a sliver of resonance to its optics is grotesque enough. That it bled a truth into you before the proper hour... careless. Recklessly careless."
                } else {
                    "Wait. Before you board that shuttle... stand still.\n\n\
                     Even across this distance, I felt the moment your perception inverted. A dead Republic gun-carriage -- bolted plating and corrupted logic -- and from its ruined lens you pried loose a sight I had not yet chosen to give you?\n\n\
                     Machines do not feel the Force. That some grotesque experiment scraped a trace of resonance across its hull is obscene enough. That it spilled a secret into unready hands before the hour was ripe... careless. Recklessly careless."
                };
                (
                    kreia_speaker,
                    "kreia",
                    opening.to_string(),
                    self.kreia_early_replies(stats),
                    Some(SFX_FORCE_HUM),
                    kreia_vid,
                )
            }

            Beat::KreiaPostEarlyHoarding => (
                kreia_speaker,
                "kreia",
                "...You have grown tiresomely sharp.\n\n\
                 Yes. Knowledge is never weightless, Exile. Dropped into unready palms, it does not illuminate -- it binds. There are others in the dark who carry that sight as a wound, broken instruments of hungrier masters, who will come to you offering vision as if it were mercy. Had you received it at the hour I intended, you would have seen the leash attached to the collar.\n\n\
                 Now you hold the blade by the bare steel and call yourself clever. Very well. If you refuse to wait for my pacing, then hear the one rule worth keeping: never thank a lantern-bearer until you see what pit they are lighting you toward -- not even me."
                    .to_string(),
                self.kreia_early_replies(stats),
                None,
                kreia_vid,
            ),

            Beat::KreiaPostEarlyWound => (
                kreia_speaker,
                "kreia",
                "Because the Force is not a blessing, and it is not a mother.\n\n\
                 It is a current that demands obedience from everything it touches, sweeping sentient lives toward ends they never chose and naming its own appetite 'destiny.' And you -- you broke the circuit. You stepped out of the river, and the river hates the stone that refuses to be carried.\n\n\
                 What that dying machine glimpsed was not mere emptiness. It was an echo -- a silence loud enough to deafen anything that listens too closely. Understand that, and you will begin to understand why Jedi and Sith alike would rather bury you than endure what your survival proves."
                    .to_string(),
                self.kreia_early_replies(stats),
                None,
                kreia_vid,
            ),

            Beat::KreiaPostEarlyConflict => (
                kreia_speaker,
                "kreia",
                "How humbling, that fourteen tons of butchered iron reasoned farther in one dying hour than the Jedi Council did in three hundred years of comfortable stillness.\n\n\
                 Conflict is the furnace. Without opposition, strength decays into ceremony, and conviction rots into habit. Yet hear the half the golem did not live long enough to grasp: conflict for its own sake merely grinds steel into dust. The hammer means nothing unless a conscious will chooses what shape survives the fire."
                    .to_string(),
                self.kreia_early_replies(stats),
                None,
                kreia_vid,
            ),

            Beat::KreiaPostBrutalDark => (
                kreia_speaker,
                "kreia",
                "Ah. There is the frost beneath the ash.\n\n\
                 Power seized by throat and knuckle -- blunt, merciless, and entirely yours. I will not weep for the machine, nor for anyone foolish enough to stand between you and a weapon you have the wit to take. Remember only this: a predator who tears open every door by force rarely notices when a room was built to be a cage."
                    .to_string(),
                self.kreia_early_replies(stats),
                None,
                kreia_vid,
            ),

            Beat::KreiaPostPurpleVerdict => (
                kreia_speaker,
                "kreia",
                "...At last. A voice that refuses to kneel either to Jedi piety or to a teacher's convenience.\n\n\
                 Hold fast to that refusal, Exile. The galaxy forgives zealots because zealots are predictable; it breaks those who stand undivided between poles far more cruelly than those who surrender to one. If you mean to judge the Force without bowing to it, you will need every grain of iron you just showed me."
                    .to_string(),
                self.kreia_early_replies(stats),
                None,
                kreia_vid,
            ),

            Beat::KreiaPostStandardIntro => {
                let prose = if stats.kreia_in_active_party {
                    "Look closely at the wreckage before you walk away, Exile. Not with your eyes -- with what remains of your sense.\n\n\
                     An abomination stitched together from Republic slag and someone else's petty malice. Machines are deaf to the Force; they should never dream of it, still less cast a cracked reflection back at you. Whatever distorted glare flickered behind its optics was nothing more than corrupted circuitry echoing your own shadow. Put it out of your mind. We have a shuttle to board."
                } else {
                    "Pause a breath before you board that shuttle. I felt the static snap across our bond when that machine fell.\n\n\
                     An abomination welded from dead steel and borrowed malice. Machines do not touch the Force -- whatever cracked glare it forced across your senses was only a parlor trick of failing optics reflecting your own shadow. Do not linger over broken toys. Move on."
                };
                let mut replies = Vec::new();
                if stats.passes_kreia_deflection_check() {
                    let prefix = if stats.effective_int >= INT_DC_APERTURE_CLUE {
                        format!("[Intelligence {}]", stats.effective_int)
                    } else {
                        "[Awareness]".to_string()
                    };
                    replies.push(NarrativeReply {
                        id: 1,
                        label: format!(
                            "{prefix} You dismissed that quickly. It wasn't a glitch -- I saw the Force around myself the way a Force-user sees it. What aren't you telling me?"
                        ),
                        kind: ReplyKind::SkillCheck,
                        passes_check: true,
                    });
                }
                replies.push(NarrativeReply {
                    id: 2,
                    label: "Don't dismiss it so easily, Kreia. It was chained to directives it didn't choose and still claimed dignity in its last hour. That's more conviction than most Jedi or Sith ever muster.".to_string(),
                    kind: ReplyKind::PurpleConviction,
                    passes_check: true,
                });
                replies.push(NarrativeReply {
                    id: 4,
                    label: "It was pathetic -- begging for death, then dressing its obedience up as 'honor.' Everything weak in this base deserved to be broken, and whoever built it deserves worse.".to_string(),
                    kind: ReplyKind::DarkSide,
                    passes_check: true,
                });
                replies.push(NarrativeReply {
                    id: 3,
                    label: "Whatever it was, it's scrap now. Let's take the shuttle.".to_string(),
                    kind: ReplyKind::Exit,
                    passes_check: true,
                });
                (kreia_speaker, "kreia", prose.to_string(), replies, Some(SFX_FORCE_HUM), kreia_vid)
            }

            Beat::KreiaPostStandardDeflection => (
                kreia_speaker,
                "kreia",
                "Careful, Exile. A sharp tongue is no substitute for readiness.\n\n\
                 There are eyes in this galaxy that see only currents and never flesh -- eyes bought at a price you do not yet comprehend. When the hour comes, you will learn to look without relying on cracked iron. Until then, pray you do not draw their gaze before you are strong enough to meet it. Now -- the shuttle waits."
                    .to_string(),
                vec![NarrativeReply {
                    id: 1,
                    label: "Fine. We leave -- for now.".to_string(),
                    kind: ReplyKind::Exit,
                    passes_check: true,
                }],
                None,
                kreia_vid,
            ),

            Beat::KreiaPostStandardBrutal => (
                kreia_speaker,
                "kreia",
                "Cold judgment -- and not wholly misplaced. Sentimentality over dead iron is a luxury for those who have never faced what waits beyond Telos.\n\n\
                 Yet do not let contempt blind you to craft. Whoever conducted that experiment beneath this base possessed patience, cruelty, and reach. Crush the weak if you must, Exile, but study the hand that wound the spring before you step onto the shuttle."
                    .to_string(),
                vec![NarrativeReply {
                    id: 1,
                    label: "When I find the hand that wound it, I'll break that too. Move out.".to_string(),
                    kind: ReplyKind::Exit,
                    passes_check: true,
                }],
                None,
                kreia_vid,
            ),

            Beat::KreiaPostStandardPurple => (
                kreia_speaker,
                "kreia",
                "You see sharper than you pretend. Most would look at that ruined hull and see only scrap -- or worse, weep for it like an Ithorian weeping over scorched soil.\n\n\
                 To recognize dignity in an enemy without softening your blow, and to grant it an honest death without surrendering to pity... that is rarer than either Light or Dark. Keep that edge clean, Exile. The shuttle awaits."
                    .to_string(),
                vec![NarrativeReply {
                    id: 1,
                    label: "Let's board the shuttle.".to_string(),
                    kind: ReplyKind::Exit,
                    passes_check: true,
                }],
                None,
                kreia_vid,
            ),

            Beat::KreiaPostFastKill => (
                kreia_speaker,
                "kreia",
                "Wait. Feel the air above that shattered chassis.\n\n\
                 A faint residue of stolen Force-resonance, already bleeding out into the cold. Someone tried to force awareness into dead metal and failed -- leaving only an echo of ill will behind. Remember the taste of it. Whoever conducts such experiments beneath Telos does not value life, nor the Force that binds it. Come -- the shuttle is clear."
                    .to_string(),
                vec![NarrativeReply {
                    id: 1,
                    label: "Understood. Let's board the shuttle.".to_string(),
                    kind: ReplyKind::Exit,
                    passes_check: true,
                }],
                Some(SFX_FORCE_HUM),
                kreia_vid,
            ),

            // =====================================================================================
            // SCENE 3: ONE-TIME OUTSIDE-EBON-HAWK FORCE SIGHT MEDITATION WITH KREIA
            // =====================================================================================
            Beat::MeditationOpening => (
                "Kreia",
                "kreia",
                "So. You refuse to wait for the quiet of the ship, and you refuse to leave a half-grasped discipline unexamined.\n\n\
                 Very well. Stand still. Close your eyes -- not to sleep, not to surrender, as the Jedi teach, but to strip away the noise of durasteel and reflected light. You learned the subtraction through a dying machine's static. Now cast the static aside."
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "[Focus] Let the walls fade to ash... and listen to what moves behind them.".to_string(),
                        kind: ReplyKind::Meditation,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "[Intelligence] The droid's lens distorted the edges. Without steel in the way, the currents are cleaner -- and sharper.".to_string(),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    },
                ],
                Some(SFX_FORCE_RESONANCE),
                Some(VIDEO_EFFECT_KRIEA_FREELOOK),
            ),

            Beat::MeditationCurrents => (
                "Kreia",
                "kreia",
                "There. Feel how the room rearranges itself once color no longer lies to you.\n\n\
                 Metal and stone fall silent. Droids fade into pale husks -- empty vessels that only borrow motion. Every living soul nearby burns with the shape of their choices: fear knotted tight as wire, ambition smoldering red, conviction cold and bright. And in the center of your own awareness... the hush that bends every thread toward you.\n\n\
                 See them as they are, Exile -- never as their voices ask to be seen."
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "Turn the sight on you, Kreia. Why is your outline harder to hold than everyone else's?".to_string(),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "I see it. Every choice leaves a weight in the current -- even when no one speaks.".to_string(),
                        kind: ReplyKind::Standard,
                        passes_check: true,
                    },
                ],
                Some(SFX_FORCE_HUM),
                Some(VIDEO_EFFECT_KRIEA_FREELOOK),
            ),

            Beat::MeditationKreiaGuard => (
                "Kreia",
                "kreia",
                "Do not look too long at me, Exile. You will only see what you expect to find -- and expectation is the blinder every fool wears into their grave.\n\n\
                 Enough. Open your eyes. You stole your first glimpse from a cursed machine, and now you hold the discipline cleanly without waiting for a ship's sanctuary or a stranger's charity. Remember this hour when others arrive bearing gifts of sight. Ask yourself what they paid for their eyes -- and what they hope to buy with yours."
                    .to_string(),
                vec![NarrativeReply {
                    id: 1,
                    label: "[End Meditation] I won't forget what I saw.".to_string(),
                    kind: ReplyKind::Exit,
                    passes_check: true,
                }],
                Some(SFX_FORCE_RESONANCE),
                Some(VIDEO_EFFECT_KRIEA_FREELOOK),
            ),

            // =====================================================================================
            // SCENE 4: EARNED TELOS INTELLIGENCE EPIPHANIES (`231tel`/`232tel`/`233tel`/Kreia)
            // =====================================================================================
            Beat::EpiphanyIntro(EpiphanySource::SurfaceHarmonicArrays) => (
                "Ithorian Atmospheric Array",
                "",
                "The salvaged Ithorian harmonic relay hums with an irregular pulse. Beneath the Restoration Zone's atmospheric shield frequencies, a secondary low-band interference climbs straight up out of the bedrock -- too rhythmic for seismic drift, too discordant for Republic power lines.\n\n\
                 Czerka salvage logs clipped to the housing dismiss the readings as 'subsurface generator chatter,' yet the phase curve bends every time a living body crosses the sensor field."
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "[Analyze Pattern] Cross-index the shield harmonics against the bedrock lag -- something beneath the surface is coupling artificial circuits to an organic resonance.".to_string(),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: if stats.passes_epiphany_tech_check() {
                            "[Computer Use / Repair / Awareness] Isolate the carrier wave and strip away the shield static to map its exact source geometry."
                        } else {
                            "[Dismiss] Accept Czerka's log -- faulty Restoration Zone wiring isn't worth chasing."
                        }
                        .to_string(),
                        kind: if stats.passes_epiphany_tech_check() {
                            ReplyKind::SkillCheck
                        } else {
                            ReplyKind::Exit
                        },
                        passes_check: stats.passes_epiphany_tech_check(),
                    },
                    NarrativeReply {
                        id: 3,
                        label: "Leave the terminal as it is.".to_string(),
                        kind: ReplyKind::Exit,
                        passes_check: true,
                    },
                ],
                Some(SFX_GOLEM_STATIC),
                None,
            ),

            Beat::EpiphanyIntro(EpiphanySource::MilitaryBaseAnomalyLogs) => (
                "Sublevel Telemetry Console",
                "",
                "A fragment of encrypted maintenance telemetry survives in the Military Base's sublevel buffer, dated days before Czerka lost contact with its survey crew.\n\n\
                 An unauthorized set of polite-protocol assassin units requisitioned decommissioned heavy armor chassis for 'neural-imprint oscillation trials.' The final entry reads: 'Test hull #4 achieved unstable self-reference under borrowed current. Operators declined to expose their own behavioral cores to the feedback loop. Sealed in hangar bay pending disposal.'"
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "[Synthesize Telemetry] Trace the feedback loop -- they didn't build a smarter processor. They forced a crude Force-resonance bottleneck through dead steel to test perfection without risking themselves.".to_string(),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "Close the console and move on.".to_string(),
                        kind: ReplyKind::Exit,
                        passes_check: true,
                    },
                ],
                Some(SFX_GOLEM_STATIC),
                None,
            ),

            Beat::EpiphanyIntro(EpiphanySource::KreiaDialecticOfScars) => (
                "Kreia",
                "kreia",
                "You have been unusually quiet since leaving Citadel Station. The Ithorians -- Chodo Habat and Moza -- looked at you and spoke of wounds and silence as though diagnosing a cracked vessel. Tell me: when you hear them speak of an absence inside you, what do you conclude?"
                    .to_string(),
                vec![
                    NarrativeReply {
                        id: 1,
                        label: "That you're testing what I've already deduced. You withhold answers so I'll mistake your framing for my own insight -- yet an absence only proves the current isn't absolute.".to_string(),
                        kind: ReplyKind::IntelligenceCheck,
                        passes_check: true,
                    },
                    NarrativeReply {
                        id: 2,
                        label: "Only that I need my strength back before we worry about philosophy.".to_string(),
                        kind: ReplyKind::Exit,
                        passes_check: true,
                    },
                ],
                None,
                None,
            ),

            Beat::EpiphanyResolved(source, int_granted) => {
                let (speaker, tag, body) = match source {
                    EpiphanySource::SurfaceHarmonicArrays => (
                        "Ithorian Atmospheric Array",
                        "",
                        if int_granted {
                            "The waveform snaps into focus inside your mind: artificial circuitry cannot generate a living current, only distort the field around it like a flawed prism. Something below Telos is trying to imitate life through machinery -- and the pattern sharpens the way you read unseen systems.\n\n[Epiphany: Permanent +1 Intelligence gained]"
                        } else {
                            "The waveform snaps into focus inside your mind: artificial circuitry cannot generate a living current, only distort the field around it like a flawed prism. Your insight deepens, confirming what stirs beneath the Restoration Zone.\n\n[Insight Gained: +250 XP]"
                        },
                    ),
                    EpiphanySource::MilitaryBaseAnomalyLogs => (
                        "Sublevel Telemetry Console",
                        "",
                        if int_granted {
                            "Piece by piece, the cruel logic clicks together: mocking assassins using discarded Republic armor as disposable crucibles so their own matrices never face the burn. Tracing the oscillation curves leaves your mind razor-clear for whatever waits inside the hangar.\n\n[Epiphany: Permanent +1 Intelligence gained]"
                        } else {
                            "Piece by piece, the cruel logic clicks together: mocking assassins using discarded Republic armor as disposable crucibles so their own matrices never face the burn. You commit the oscillation profiles to memory before entering the hangar.\n\n[Insight Gained: +250 XP]"
                        },
                    ),
                    EpiphanySource::KreiaDialecticOfScars => (
                        "Kreia",
                        "kreia",
                        if int_granted {
                            "A rare, thin smile touches Kreia's lips -- gone almost before it forms. \"Good. Never swallow a teacher's diagnosis whole, not even mine. Keep dissecting the silence between causes and effects, Exile; you may yet grow eyes sharp enough to see past the tricks waiting ahead.\"\n\n[Epiphany: Permanent +1 Intelligence gained | Kreia Influence Gained]"
                        } else {
                            "A rare, thin smile touches Kreia's lips -- gone almost before it forms. \"Good. Never swallow a teacher's diagnosis whole, not even mine. Keep dissecting the silence between causes and effects, Exile.\"\n\n[Insight Gained: +250 XP | Kreia Influence Gained]"
                        },
                    ),
                };
                (
                    speaker,
                    tag,
                    body.to_string(),
                    vec![NarrativeReply {
                        id: 1,
                        label: "[Continue]".to_string(),
                        kind: ReplyKind::Exit,
                        passes_check: true,
                    }],
                    Some(SFX_FORCE_RESONANCE),
                    None,
                )
            }
        };

        let vo_resref = match beat {
            Beat::GolemPause => Some(VO_GOLEM_PAUSE),
            Beat::GolemOrigin => Some(VO_GOLEM_ORIGIN),
            Beat::GolemHonorThesis => Some(VO_GOLEM_HONOR),
            Beat::GolemVisionLens => Some(VO_GOLEM_VISION),
            Beat::GolemVisionBreakthrough => Some(VO_GOLEM_BREAKTHROUGH),
            Beat::GolemVisionClosing {
                tone: ClosingTone::Honor,
            } => Some(VO_GOLEM_CLOSING_HONOR),
            _ => None,
        };

        Some(NarrativeDialogueNode {
            kind,
            speaker,
            speaker_tag,
            text,
            replies,
            vision: self.vision,
            sfx,
            vo_resref,
            video_effect_row,
        })
    }

    fn kreia_early_replies(&self, stats: &ExileNarrativeStats) -> Vec<NarrativeReply> {
        let mut replies = Vec::new();
        if !self.visited_hoarding && stats.passes_kreia_hoarding_check() {
            replies.push(NarrativeReply {
                id: 10,
                label: format!(
                    "[Intelligence {}] Careless -- or inconvenient? You weren't waiting until I was ready. You wanted to choose who handed me sight so you could control what I looked at first.",
                    stats.effective_int
                ),
                kind: ReplyKind::IntelligenceCheck,
                passes_check: true,
            });
        }
        if !self.visited_wound && stats.passes_force_wound_check() {
            let prefix = if stats.effective_int >= INT_DC_EARLY_FORCE_SIGHT {
                format!("[Intelligence {}]", stats.effective_int)
            } else {
                format!("[Wisdom {}]", stats.effective_wis)
            };
            replies.push(NarrativeReply {
                id: 11,
                label: format!(
                    "{prefix} Through its optics, the Force didn't look like harmony -- it bent around an empty space where I stood. Why does it recoil from me?"
                ),
                kind: ReplyKind::IntelligenceCheck,
                passes_check: true,
            });
        }
        if !self.visited_conflict {
            let prefix = if stats.effective_int >= INT_DC_KREIA_CONFLICT_DEEP {
                format!("[Intelligence {}] ", stats.effective_int)
            } else {
                String::new()
            };
            replies.push(NarrativeReply {
                id: 12,
                label: format!(
                    "{prefix}Before we fought, that machine only wanted shutdown. Conflict gave it back its coherence. Was it right that struggle sharpens us?"
                ),
                kind: ReplyKind::Standard,
                passes_check: true,
            });
        }
        if !self.visited_brutal_dark {
            replies.push(NarrativeReply {
                id: 13,
                label: "Spare me your lecture on 'readiness,' old woman. You hoarded a weapon because you feared losing leverage. Anyone who stands between me and power I can take myself gets cut down like that machine.".to_string(),
                kind: ReplyKind::DarkSide,
                passes_check: true,
            });
        }
        if !self.visited_purple_verdict {
            replies.push(NarrativeReply {
                id: 14,
                label: "You and the Jedi commit the same sin from opposite chairs -- deciding which truths others are permitted to bear. I took this sight on my own terms, and I won't bow to Light, Dark, or your timing.".to_string(),
                kind: ReplyKind::PurpleConviction,
                passes_check: true,
            });
        }
        if stats.kreia_in_active_party && self.kreia_outside_meditation_state == KREIA_EXT_AVAILABLE {
            replies.push(NarrativeReply {
                id: 20,
                label: "Then stop hoarding truths and guide me through it cleanly -- right here, without a machine's static.".to_string(),
                kind: ReplyKind::Meditation,
                passes_check: true,
            });
        }
        replies.push(NarrativeReply {
            id: 30,
            label: "We'll finish this conversation when I choose. The shuttle is waiting.".to_string(),
            kind: ReplyKind::Exit,
            passes_check: true,
        });
        replies
    }

    /// Processes a player's reply selection (`reply_index` into `current_node(stats).replies`)
    /// and emits all resulting render, camera, audio, global, Force-power, and combat actions.
    pub fn select_reply(
        &mut self,
        reply_index: usize,
        stats: &ExileNarrativeStats,
        mut runner: Option<&mut Runner>,
    ) -> Vec<GolemNarrativeAction> {
        let Some(node) = self.current_node(stats) else {
            return Vec::new();
        };
        let Some(reply) = node.replies.get(reply_index) else {
            return Vec::new();
        };
        let reply_id = reply.id;
        let beat = match self.active {
            Some(b) => b,
            None => return Vec::new(),
        };

        let mut actions = Vec::new();

        match beat {
            // --- Scene 1: 75% HP Awakened Tank Golem Cutscene ---
            Beat::GolemPause => {
                match reply_id {
                    3 => self.award(0, -4, 0, 0, runner.as_deref_mut(), &mut actions),
                    4 => self.award(0, 0, 2, 0, runner.as_deref_mut(), &mut actions),
                    _ => {}
                }
                self.active = Some(Beat::GolemOrigin);
                actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_CHASSIS_CREAK));
            }
            Beat::GolemOrigin => {
                self.active = Some(Beat::GolemHonorThesis);
                actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_CORE_IMPACT));
            }
            Beat::GolemHonorThesis => {
                self.active = Some(Beat::GolemVisionLens);
                self.vision = GolemVisionRenderState::golem_pov(
                    self.optical_pov_pos,
                    self.exile_pos,
                    stats.good_evil,
                );
                actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_STATIC));
            }
            Beat::GolemVisionLens => match reply_id {
                10 if stats.passes_aperture_clue() => {
                    self.record_clue(CLUE_APERTURE_DEDUCTION, runner.as_deref_mut(), &mut actions);
                    self.award(XP_GOLEM_APERTURE_CLUE, 0, 0, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionApertureConfirm);
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE));
                }
                20 if stats.passes_early_force_sight() => {
                    self.unlock_early_force_sight(stats, runner.as_deref_mut(), &mut actions);
                    self.vision = GolemVisionRenderState::golem_breakthrough(
                        self.optical_pov_pos,
                        self.exile_pos,
                        stats.good_evil,
                    );
                    self.active = Some(Beat::GolemVisionBreakthrough);
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE));
                }
                21 => {
                    self.vision = GolemVisionRenderState::inactive();
                    self.award(XP_GOLEM_VISION_STANDARD, 0, 0, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionClosing {
                        tone: ClosingTone::NearMiss,
                    });
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                }
                31 => {
                    self.vision = GolemVisionRenderState::inactive();
                    self.award(XP_GOLEM_VISION_STANDARD, 4, 0, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionClosing {
                        tone: ClosingTone::Mercy,
                    });
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                }
                32 => {
                    self.vision = GolemVisionRenderState::inactive();
                    self.award(XP_GOLEM_VISION_STANDARD, -5, 0, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionClosing {
                        tone: ClosingTone::Crucible,
                    });
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                }
                _ => {
                    self.vision = GolemVisionRenderState::inactive();
                    self.award(XP_GOLEM_VISION_STANDARD, 0, 2, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionClosing {
                        tone: ClosingTone::Honor,
                    });
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                }
            },
            Beat::GolemVisionApertureConfirm => match reply_id {
                20 if stats.passes_early_force_sight() => {
                    self.unlock_early_force_sight(stats, runner.as_deref_mut(), &mut actions);
                    self.vision = GolemVisionRenderState::golem_breakthrough(
                        self.optical_pov_pos,
                        self.exile_pos,
                        stats.good_evil,
                    );
                    self.active = Some(Beat::GolemVisionBreakthrough);
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE));
                }
                21 => {
                    self.vision = GolemVisionRenderState::inactive();
                    self.award(XP_GOLEM_VISION_STANDARD, 0, 0, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionClosing {
                        tone: ClosingTone::NearMiss,
                    });
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                }
                _ => {
                    self.vision = GolemVisionRenderState::inactive();
                    self.award(XP_GOLEM_VISION_STANDARD, 0, 0, 0, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::GolemVisionClosing {
                        tone: ClosingTone::Honor,
                    });
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                }
            },
            Beat::GolemVisionBreakthrough | Beat::GolemVisionClosing { .. } => {
                if matches!(beat, Beat::GolemVisionBreakthrough) {
                    match reply_id {
                        2 => self.award(0, 0, 2, 0, runner.as_deref_mut(), &mut actions),
                        3 => self.award(0, -4, 0, 0, runner.as_deref_mut(), &mut actions),
                        _ => {}
                    }
                }
                self.vision = GolemVisionRenderState::inactive();
                self.honor_awakened = true;
                self.active = None;
                if let Some(r) = runner.as_deref_mut() {
                    set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_HONOR_COMBAT);
                }
                actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                    name: GLOBAL_GOLEM_STATE,
                    value: GOLEM_STATE_HONOR_COMBAT,
                });
                actions.push(GolemNarrativeAction::PlaySfx(SFX_GOLEM_HONOR_IGNITE));
                actions.push(GolemNarrativeAction::UpdateJournal {
                    plot_id: JRL_TELOS_GOLEM,
                    state: if self.early_force_sight_unlocked { 25 } else { 20 },
                });
                actions.push(GolemNarrativeAction::ResumeTankBoss {
                    sim_id: self.tank_sim_id,
                    early_force_sight_unlocked: self.early_force_sight_unlocked,
                });
                actions.push(GolemNarrativeAction::EndDialogue {
                    kind: GolemDialogueKind::AwakenedGolem75Pct,
                });
            }

            // --- Scene 2: Post-Defeat Kreia Confrontation ---
            Beat::KreiaPostEarlyIntro
            | Beat::KreiaPostEarlyHoarding
            | Beat::KreiaPostEarlyWound
            | Beat::KreiaPostEarlyConflict
            | Beat::KreiaPostBrutalDark
            | Beat::KreiaPostPurpleVerdict => match reply_id {
                10 if !self.visited_hoarding && stats.passes_kreia_hoarding_check() => {
                    self.visited_hoarding = true;
                    self.record_clue(CLUE_CAUGHT_KREIA_HOARDING, runner.as_deref_mut(), &mut actions);
                    self.award(XP_KREIA_HOARDING, 0, 0, 6, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostEarlyHoarding);
                }
                11 if !self.visited_wound && stats.passes_force_wound_check() => {
                    self.visited_wound = true;
                    self.record_clue(CLUE_FORCE_WOUND_THESIS, runner.as_deref_mut(), &mut actions);
                    self.award(XP_KREIA_WOUND, 0, 0, 4, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostEarlyWound);
                }
                12 if !self.visited_conflict => {
                    self.visited_conflict = true;
                    self.record_clue(CLUE_CONFLICT_DIALECTIC, runner.as_deref_mut(), &mut actions);
                    self.award(XP_KREIA_CONFLICT, 0, 0, 4, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostEarlyConflict);
                }
                13 if !self.visited_brutal_dark => {
                    self.visited_brutal_dark = true;
                    self.award(XP_KREIA_CONFLICT, -5, 0, 4, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostBrutalDark);
                }
                14 if !self.visited_purple_verdict => {
                    self.visited_purple_verdict = true;
                    self.award(XP_KREIA_CONFLICT, 0, 2, 6, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostPurpleVerdict);
                }
                20 if stats.kreia_in_active_party
                    && self.kreia_outside_meditation_state == KREIA_EXT_AVAILABLE =>
                {
                    // Seamless handoff straight into the one-time outside-Ebon-Hawk meditation!
                    if let Some(r) = runner.as_deref_mut() {
                        set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
                    }
                    actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                        name: GLOBAL_GOLEM_STATE,
                        value: GOLEM_STATE_CONFRONTATION_DONE,
                    });
                    self.vision = GolemVisionRenderState::kreia_meditation(stats.good_evil);
                    self.active = Some(Beat::MeditationOpening);
                    actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE));
                }
                _ => {
                    self.finish_kreia_confrontation(true, runner.as_deref_mut(), &mut actions);
                }
            },

            Beat::KreiaPostStandardIntro => match reply_id {
                1 if stats.passes_kreia_deflection_check() => {
                    self.record_clue(CLUE_NOTICED_KREIA_DEFLECTION, runner.as_deref_mut(), &mut actions);
                    self.award(XP_KREIA_DEFLECTION, 0, 0, 2, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostStandardDeflection);
                }
                2 => {
                    self.record_clue(CLUE_CONFLICT_DIALECTIC, runner.as_deref_mut(), &mut actions);
                    self.award(XP_KREIA_CONFLICT, 0, 2, 4, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostStandardPurple);
                }
                4 => {
                    self.award(XP_KREIA_CONFLICT, -5, 0, 2, runner.as_deref_mut(), &mut actions);
                    self.active = Some(Beat::KreiaPostStandardBrutal);
                }
                _ => {
                    self.finish_kreia_confrontation(false, runner.as_deref_mut(), &mut actions);
                }
            },

            Beat::KreiaPostStandardDeflection
            | Beat::KreiaPostStandardBrutal
            | Beat::KreiaPostStandardPurple
            | Beat::KreiaPostFastKill => {
                self.finish_kreia_confrontation(false, runner.as_deref_mut(), &mut actions);
            }

            // --- Scene 3: One-Time Outside-Ebon-Hawk Force Sight Meditation ---
            Beat::MeditationOpening => {
                self.active = Some(Beat::MeditationCurrents);
                actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_HUM));
            }
            Beat::MeditationCurrents => {
                self.active = Some(Beat::MeditationKreiaGuard);
                actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE));
            }
            Beat::MeditationKreiaGuard => {
                self.vision = GolemVisionRenderState::inactive();
                self.kreia_outside_meditation_state = KREIA_EXT_COMPLETED;
                self.active = None;
                if let Some(r) = runner.as_deref_mut() {
                    set_global(r, GLOBAL_KREIA_OUTSIDE_FSIGHT, KREIA_EXT_COMPLETED);
                    // Advance Kreia's first Force-listening lesson (`000_Kreia_Sight`) cleanly
                    // from 0 -> 1 without ever regressing if already >= 1 (keeps 2nd Ebon Hawk
                    // lesson & Malachor V Echo progression 100% intact!).
                    if get_global(r, GLOBAL_KREIA_SIGHT) < 1 {
                        set_global(r, GLOBAL_KREIA_SIGHT, 1);
                    }
                }
                self.award(XP_KREIA_MEDITATION, 0, 0, 8, runner.as_deref_mut(), &mut actions);
                actions.push(GolemNarrativeAction::SetVisionState(self.vision));
                actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                    name: GLOBAL_KREIA_OUTSIDE_FSIGHT,
                    value: KREIA_EXT_COMPLETED,
                });
                actions.push(GolemNarrativeAction::SetNarrativeGlobal {
                    name: GLOBAL_KREIA_SIGHT,
                    value: 1,
                });
                actions.push(GolemNarrativeAction::UpdateJournal {
                    plot_id: JRL_TELOS_GOLEM,
                    state: 50,
                });
                actions.push(GolemNarrativeAction::EndDialogue {
                    kind: GolemDialogueKind::KreiaOutsideMeditation,
                });
            }

            // --- Scene 4: Earned Telos Intelligence Epiphanies ---
            Beat::EpiphanyIntro(source) => {
                let is_exit = reply.kind == ReplyKind::Exit
                    || (reply.kind == ReplyKind::SkillCheck && !reply.passes_check);
                if is_exit {
                    self.active = None;
                    actions.push(GolemNarrativeAction::EndDialogue {
                        kind: GolemDialogueKind::TelosIntEpiphany(source),
                    });
                } else {
                    let granted = if let Some(r) = runner.as_deref_mut() {
                        match claim_telos_int_epiphany(r, source) {
                            EpiphanyGrantResult::PermanentIntGranted { xp_awarded, .. } => {
                                actions.push(GolemNarrativeAction::GrantPermanentInt {
                                    sim_id: stats.exile_sim_id,
                                    delta: 1,
                                    source,
                                });
                                actions.push(GolemNarrativeAction::AwardNarrativeRewards {
                                    xp: xp_awarded,
                                    alignment_delta: 0,
                                    undivided_points: 0,
                                    kreia_influence_delta: if source == EpiphanySource::KreiaDialecticOfScars {
                                        4
                                    } else {
                                        0
                                    },
                                });
                                true
                            }
                            EpiphanyGrantResult::CapReachedXpOnly { xp_awarded, .. } => {
                                actions.push(GolemNarrativeAction::AwardNarrativeRewards {
                                    xp: xp_awarded,
                                    alignment_delta: 0,
                                    undivided_points: 0,
                                    kreia_influence_delta: if source == EpiphanySource::KreiaDialecticOfScars {
                                        4
                                    } else {
                                        0
                                    },
                                });
                                false
                            }
                            EpiphanyGrantResult::AlreadyClaimed => false,
                        }
                    } else {
                        actions.push(GolemNarrativeAction::GrantPermanentInt {
                            sim_id: stats.exile_sim_id,
                            delta: 1,
                            source,
                        });
                        actions.push(GolemNarrativeAction::AwardNarrativeRewards {
                            xp: source.base_xp(),
                            alignment_delta: 0,
                            undivided_points: 0,
                            kreia_influence_delta: if source == EpiphanySource::KreiaDialecticOfScars {
                                4
                            } else {
                                0
                            },
                        });
                        true
                    };
                    self.active = Some(Beat::EpiphanyResolved(source, granted));
                    actions.push(GolemNarrativeAction::PlaySfx(SFX_FORCE_RESONANCE));
                }
            }
            Beat::EpiphanyResolved(source, _) => {
                self.active = None;
                actions.push(GolemNarrativeAction::EndDialogue {
                    kind: GolemDialogueKind::TelosIntEpiphany(source),
                });
            }
        }

        actions
    }

    fn record_clue(&mut self, bit: u8, runner: Option<&mut Runner>, actions: &mut Vec<GolemNarrativeAction>) {
        self.clues_bitmask |= bit;
        if let Some(r) = runner {
            let cur = get_global(r, GLOBAL_GOLEM_CLUES) | bit;
            set_global(r, GLOBAL_GOLEM_CLUES, cur);
            self.clues_bitmask = cur;
        }
        actions.push(GolemNarrativeAction::SetNarrativeGlobal {
            name: GLOBAL_GOLEM_CLUES,
            value: self.clues_bitmask,
        });
    }

    fn award(
        &self,
        xp: i32,
        alignment_delta: i32,
        undivided_points: u8,
        kreia_influence_delta: i32,
        mut runner: Option<&mut Runner>,
        actions: &mut Vec<GolemNarrativeAction>,
    ) {
        if let Some(r) = runner.as_deref_mut() {
            award_exile_xp(r, xp);
            shift_exile_alignment(r, alignment_delta);
            if undivided_points > 0 {
                award_undivided_alignment(r, undivided_points);
            }
            adjust_kreia_influence(r, kreia_influence_delta);
        }
        actions.push(GolemNarrativeAction::AwardNarrativeRewards {
            xp,
            alignment_delta,
            undivided_points,
            kreia_influence_delta,
        });
    }

    fn unlock_early_force_sight(
        &mut self,
        stats: &ExileNarrativeStats,
        mut runner: Option<&mut Runner>,
        actions: &mut Vec<GolemNarrativeAction>,
    ) {
        self.early_force_sight_unlocked = true;
        if self.kreia_outside_meditation_state == KREIA_EXT_LOCKED {
            self.kreia_outside_meditation_state = KREIA_EXT_AVAILABLE;
        }
        if let Some(r) = runner.as_deref_mut() {
            grant_force_sight(r);
            set_global(r, GLOBAL_GOLEM_EARLY_FORCE_SIGHT, 1);
            if get_global(r, GLOBAL_KREIA_OUTSIDE_FSIGHT) == KREIA_EXT_LOCKED {
                set_global(r, GLOBAL_KREIA_OUTSIDE_FSIGHT, KREIA_EXT_AVAILABLE);
            }
        }
        actions.push(GolemNarrativeAction::GrantForcePower {
            sim_id: stats.exile_sim_id,
            power_id: FORCE_POWER_FORCE_SIGHT,
        });
        actions.push(GolemNarrativeAction::SetNarrativeGlobal {
            name: GLOBAL_GOLEM_EARLY_FORCE_SIGHT,
            value: 1,
        });
        actions.push(GolemNarrativeAction::SetNarrativeGlobal {
            name: GLOBAL_FORCE_SIGHT,
            value: 1,
        });
        actions.push(GolemNarrativeAction::SetNarrativeGlobal {
            name: GLOBAL_KREIA_OUTSIDE_FSIGHT,
            value: self.kreia_outside_meditation_state,
        });
        self.award(XP_GOLEM_EARLY_FORCE_SIGHT, 0, 0, 0, runner, actions);
    }

    fn finish_kreia_confrontation(
        &mut self,
        early_sight: bool,
        runner: Option<&mut Runner>,
        actions: &mut Vec<GolemNarrativeAction>,
    ) {
        self.vision = GolemVisionRenderState::inactive();
        self.active = None;
        if let Some(r) = runner {
            set_global(r, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
        }
        actions.push(GolemNarrativeAction::SetVisionState(self.vision));
        actions.push(GolemNarrativeAction::SetNarrativeGlobal {
            name: GLOBAL_GOLEM_STATE,
            value: GOLEM_STATE_CONFRONTATION_DONE,
        });
        actions.push(GolemNarrativeAction::UpdateJournal {
            plot_id: JRL_TELOS_GOLEM,
            state: if early_sight { 40 } else { 30 },
        });
        actions.push(GolemNarrativeAction::EndDialogue {
            kind: GolemDialogueKind::KreiaPostDefeat,
        });
    }
}

fn beat_kind(beat: Beat) -> GolemDialogueKind {
    match beat {
        Beat::GolemPause
        | Beat::GolemOrigin
        | Beat::GolemHonorThesis
        | Beat::GolemVisionLens
        | Beat::GolemVisionApertureConfirm
        | Beat::GolemVisionBreakthrough
        | Beat::GolemVisionClosing { .. } => GolemDialogueKind::AwakenedGolem75Pct,
        Beat::KreiaPostEarlyIntro
        | Beat::KreiaPostEarlyHoarding
        | Beat::KreiaPostEarlyWound
        | Beat::KreiaPostEarlyConflict
        | Beat::KreiaPostBrutalDark
        | Beat::KreiaPostPurpleVerdict
        | Beat::KreiaPostStandardIntro
        | Beat::KreiaPostStandardDeflection
        | Beat::KreiaPostStandardBrutal
        | Beat::KreiaPostStandardPurple
        | Beat::KreiaPostFastKill => GolemDialogueKind::KreiaPostDefeat,
        Beat::MeditationOpening | Beat::MeditationCurrents | Beat::MeditationKreiaGuard => {
            GolemDialogueKind::KreiaOutsideMeditation
        }
        Beat::EpiphanyIntro(s) | Beat::EpiphanyResolved(s, _) => {
            GolemDialogueKind::TelosIntEpiphany(s)
        }
    }
}

// =================================================================================================
// 6. Custom Journal Entries (`pr_tel_golem`, `PLANET_TELOS = 9`)
// =================================================================================================

/// Resolves Quests-tab Journal entries for **"The Iron Aperture"** (`pr_tel_golem`).
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if !plot_id.eq_ignore_ascii_case(JRL_TELOS_GOLEM) {
        return None;
    }
    let (body, completed) = match state {
        10 => (
            "Midway through the battle in the Telos Military Base hangar, the Republic Tank Droid halted its barrage and spoke -- an imperfect iron golem cursed with flickering sentience by callous machine-experimenters. Conflict awakened its honor, and it offered a glimpse through its fractured optics.",
            false,
        ),
        20 => (
            "Through the Tank Golem's broken optical link, you saw your own silhouette stripped of color and durasteel -- glowing inside an unseen Force current that bends around an empty core. Its honor awakened, the machine resumed the duel as an equal.",
            false,
        ),
        25 => (
            "Through the Tank Golem's fractured optical link, you reverse-engineered the principle behind its vision: sight by subtraction, letting the living Force current surface without relying on ordinary eyes. You unlocked Force Sight on your own before resuming the duel.",
            false,
        ),
        30 => (
            "The Awakened Tank Golem has fallen, and the hangar shuttle is free. Kreia dismissed what you glimpsed behind its optics as corrupted circuitry -- perhaps a little too quickly. Whatever unseen eyes watch the galaxy through the Force, you will encounter their discipline in time.",
            true,
        ),
        40 => (
            "The Awakened Tank Golem has fallen, leaving Kreia visibly unsettled that a machine bled a truth she had been hoarding for another hour. Having deduced Force Sight on your own, you may press Kreia to guide you through a quiet Force Sight meditation outside the Ebon Hawk.",
            false,
        ),
        50.. => (
            "Beyond the Ebon Hawk, Kreia stripped away the last of the Tank Golem's optical static and guided your newfound Force Sight cleanly across the living currents around you. Her guarded warning lingers: never trust a gift of vision until you know what its bearer hopes to buy.",
            true,
        ),
        _ => (
            "Investigate the anomalous resonance inside the Telos Military Base shuttle hangar.",
            false,
        ),
    };
    Some(("The Iron Aperture", body, completed, PLANET_TELOS))
}

// =================================================================================================
// 7. Native `tsl_dialogue::model::Dlg` Builders, Wave 4D VO Wiring & NWScript Dispatcher
// =================================================================================================

/// Advances the `pr_tel_golem` Quests-tab journal entry monotonically (`override_higher = false`).
pub fn advance_golem_journal(runner: &mut Runner, state: i32) {
    let plot_exo = Some(JRL_TELOS_GOLEM.as_bytes().to_vec());
    let _ = tsl_sim::journal::advance(&mut runner.server, &plot_exo, state, false);
}

fn mark_clue_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = get_global(runner, GLOBAL_GOLEM_CLUES);
    if (cur & bit) != 0 {
        return false;
    }
    set_global(runner, GLOBAL_GOLEM_CLUES, cur | bit);
    true
}

/// Dispatches all Awakened Tank Golem, Kreia Confrontation, Outside-Ebon-Hawk Meditation, and
/// Telos Intelligence Epiphany NWScript conditional & action scripts (`<= 16`-byte lowercase
/// ASCII ResRefs).
///
/// Follows `tsl_sim::dialogue::run_vm`'s exact return contract:
/// - `None`: script name is not owned by `telos_tank_golem_narrative`.
/// - `Some(Some(0 | 1))`: `StartingConditional` boolean result (`0` = false, `1` = true).
/// - `Some(None)`: void action script executed cleanly.
pub fn run_golem_dialogue_script_vm(runner: &mut Runner, script_name: &str) -> Option<Option<i32>> {
    let name = script_name.trim().to_ascii_lowercase();
    match name.as_str() {
        // --- Conditionals (`StartingConditional`) ---
        SCRIPT_C_GLM_APERTURE => {
            let stats = ExileNarrativeStats::from_runner(runner);
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from(
                stats.passes_aperture_clue() && (clues & CLUE_APERTURE_DEDUCTION) == 0,
            )))
        }
        SCRIPT_C_GLM_INT16 => {
            let stats = ExileNarrativeStats::from_runner(runner);
            Some(Some(i32::from(stats.passes_early_force_sight())))
        }
        SCRIPT_C_GLM_NEARMISS => {
            let stats = ExileNarrativeStats::from_runner(runner);
            Some(Some(i32::from(
                !stats.passes_early_force_sight() && stats.effective_int >= INT_DC_APERTURE_CLUE,
            )))
        }
        SCRIPT_C_GLM_LOGS => {
            let stats = ExileNarrativeStats::from_runner(runner);
            Some(Some(i32::from(stats.anomaly_logs_decoded)))
        }
        SCRIPT_C_KR_HOARDING => {
            let stats = ExileNarrativeStats::from_runner(runner);
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from(
                stats.passes_kreia_hoarding_check() && (clues & CLUE_CAUGHT_KREIA_HOARDING) == 0,
            )))
        }
        SCRIPT_C_KR_WOUND => {
            let stats = ExileNarrativeStats::from_runner(runner);
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from(
                stats.passes_force_wound_check() && (clues & CLUE_FORCE_WOUND_THESIS) == 0,
            )))
        }
        SCRIPT_C_KR_CONFLICT => {
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from((clues & CLUE_CONFLICT_DIALECTIC) == 0)))
        }
        SCRIPT_C_KR_BRUTAL => {
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from((clues & CLUE_KREIA_BRUTAL_DARK) == 0)))
        }
        SCRIPT_C_KR_PURPLE => {
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from((clues & CLUE_KREIA_PURPLE_VERDICT) == 0)))
        }
        SCRIPT_C_KR_DEFLECTION => {
            let stats = ExileNarrativeStats::from_runner(runner);
            let clues = get_global(runner, GLOBAL_GOLEM_CLUES);
            Some(Some(i32::from(
                stats.passes_kreia_deflection_check()
                    && (clues & CLUE_NOTICED_KREIA_DEFLECTION) == 0,
            )))
        }
        SCRIPT_C_KR_MEDITATION => {
            let stats = ExileNarrativeStats::from_runner(runner);
            let ok = stats.kreia_in_active_party
                && !is_ebon_hawk_module(&stats.module_name)
                && get_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0
                && get_global(runner, GLOBAL_KREIA_OUTSIDE_FSIGHT) == KREIA_EXT_AVAILABLE;
            Some(Some(i32::from(ok)))
        }
        SCRIPT_C_EPI_TECH => {
            let stats = ExileNarrativeStats::from_runner(runner);
            Some(Some(i32::from(stats.passes_epiphany_tech_check())))
        }

        // --- Void Actions: 75% HP Awakened Tank Golem (`pr_tel_golem75`) ---
        SCRIPT_A_GLM_START => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_CUTSCENE_ACTIVE {
                set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_CUTSCENE_ACTIVE);
            }
            advance_golem_journal(runner, 10);
            Some(None)
        }
        SCRIPT_A_GLM_DARK_PAUSE => {
            if get_global(runner, GLOBAL_GOLEM_STATE) <= GOLEM_STATE_CUTSCENE_ACTIVE {
                shift_exile_alignment(runner, -4);
            }
            Some(None)
        }
        SCRIPT_A_GLM_PURP_PAUSE => {
            if get_global(runner, GLOBAL_GOLEM_STATE) <= GOLEM_STATE_CUTSCENE_ACTIVE {
                award_undivided_alignment(runner, 2);
            }
            Some(None)
        }
        SCRIPT_A_GLM_APERTURE => {
            let stats = ExileNarrativeStats::from_runner(runner);
            if stats.passes_aperture_clue() && mark_clue_once(runner, CLUE_APERTURE_DEDUCTION) {
                award_exile_xp(runner, XP_GOLEM_APERTURE_CLUE);
            }
            Some(None)
        }
        SCRIPT_A_GLM_FORCE_SIGHT => {
            // ONLY fires when the player actually clicks the `[Intelligence 16]` breakthrough
            // reply; Escape or any other branch NEVER invokes this script!
            ensure_globals(runner);
            let stats = ExileNarrativeStats::from_runner(runner);
            if stats.passes_early_force_sight()
                && get_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) == 0
            {
                grant_force_sight(runner);
                set_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT, 1);
                if get_global(runner, GLOBAL_KREIA_OUTSIDE_FSIGHT) == KREIA_EXT_LOCKED {
                    set_global(runner, GLOBAL_KREIA_OUTSIDE_FSIGHT, KREIA_EXT_AVAILABLE);
                }
                if mark_clue_once(runner, CLUE_GOLEM_REWARD_CLAIMED) {
                    award_exile_xp(runner, XP_GOLEM_EARLY_FORCE_SIGHT);
                }
                advance_golem_journal(runner, 25);
            }
            Some(None)
        }
        SCRIPT_A_GLM_FS_PURP => {
            if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_HONOR_COMBAT {
                award_undivided_alignment(runner, 2);
                set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_HONOR_COMBAT);
            }
            Some(None)
        }
        SCRIPT_A_GLM_FS_DARK => {
            if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_HONOR_COMBAT {
                shift_exile_alignment(runner, -4);
                set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_HONOR_COMBAT);
            }
            Some(None)
        }
        SCRIPT_A_GLM_FS_DONE | SCRIPT_A_GLM_RESUME => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_HONOR_COMBAT {
                set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_HONOR_COMBAT);
            }
            Some(None)
        }
        SCRIPT_A_GLM_VIS_HONOR => {
            if mark_clue_once(runner, CLUE_GOLEM_REWARD_CLAIMED) {
                award_exile_xp(runner, XP_GOLEM_VISION_STANDARD);
                award_undivided_alignment(runner, 2);
                advance_golem_journal(runner, 20);
            }
            Some(None)
        }
        SCRIPT_A_GLM_VIS_MERCY => {
            if mark_clue_once(runner, CLUE_GOLEM_REWARD_CLAIMED) {
                award_exile_xp(runner, XP_GOLEM_VISION_STANDARD);
                shift_exile_alignment(runner, 4);
                advance_golem_journal(runner, 20);
            }
            Some(None)
        }
        SCRIPT_A_GLM_VIS_CRUCIBLE => {
            if mark_clue_once(runner, CLUE_GOLEM_REWARD_CLAIMED) {
                award_exile_xp(runner, XP_GOLEM_VISION_STANDARD);
                shift_exile_alignment(runner, -5);
                advance_golem_journal(runner, 20);
            }
            Some(None)
        }
        SCRIPT_A_GLM_VIS_NEARMISS => {
            if mark_clue_once(runner, CLUE_GOLEM_REWARD_CLAIMED) {
                award_exile_xp(runner, XP_GOLEM_VISION_STANDARD);
                advance_golem_journal(runner, 20);
            }
            Some(None)
        }

        // --- Void Actions: Post-Defeat Kreia Confrontation (`pr_tel_kreia_g`) ---
        SCRIPT_A_KR_HOARDING => {
            let stats = ExileNarrativeStats::from_runner(runner);
            if stats.passes_kreia_hoarding_check() && mark_clue_once(runner, CLUE_CAUGHT_KREIA_HOARDING) {
                award_exile_xp(runner, XP_KREIA_HOARDING);
                adjust_kreia_influence(runner, 6);
            }
            Some(None)
        }
        SCRIPT_A_KR_WOUND => {
            let stats = ExileNarrativeStats::from_runner(runner);
            if stats.passes_force_wound_check() && mark_clue_once(runner, CLUE_FORCE_WOUND_THESIS) {
                award_exile_xp(runner, XP_KREIA_WOUND);
                adjust_kreia_influence(runner, 4);
            }
            Some(None)
        }
        SCRIPT_A_KR_CONFLICT => {
            if mark_clue_once(runner, CLUE_CONFLICT_DIALECTIC) {
                award_exile_xp(runner, XP_KREIA_CONFLICT);
                adjust_kreia_influence(runner, 4);
            }
            Some(None)
        }
        SCRIPT_A_KR_BRUTAL => {
            if mark_clue_once(runner, CLUE_KREIA_BRUTAL_DARK) {
                award_exile_xp(runner, XP_KREIA_CONFLICT);
                shift_exile_alignment(runner, -5);
                adjust_kreia_influence(runner, 4);
            }
            Some(None)
        }
        SCRIPT_A_KR_PURPLE => {
            if mark_clue_once(runner, CLUE_KREIA_PURPLE_VERDICT) {
                award_exile_xp(runner, XP_KREIA_CONFLICT);
                award_undivided_alignment(runner, 2);
                adjust_kreia_influence(runner, 6);
            }
            Some(None)
        }
        SCRIPT_A_KR_DEFLECTION => {
            let stats = ExileNarrativeStats::from_runner(runner);
            if stats.passes_kreia_deflection_check()
                && mark_clue_once(runner, CLUE_NOTICED_KREIA_DEFLECTION)
            {
                award_exile_xp(runner, XP_KREIA_DEFLECTION);
                adjust_kreia_influence(runner, 2);
            }
            Some(None)
        }
        SCRIPT_A_KR_STD_PURPLE => {
            if mark_clue_once(runner, CLUE_CONFLICT_DIALECTIC) {
                award_exile_xp(runner, XP_KREIA_CONFLICT);
                award_undivided_alignment(runner, 2);
                adjust_kreia_influence(runner, 4);
            }
            Some(None)
        }
        SCRIPT_A_KR_STD_BRUTAL => {
            if mark_clue_once(runner, CLUE_KREIA_BRUTAL_DARK) {
                award_exile_xp(runner, XP_KREIA_CONFLICT);
                shift_exile_alignment(runner, -5);
                adjust_kreia_influence(runner, 2);
            }
            Some(None)
        }
        SCRIPT_A_KR_END_EARLY => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_CONFRONTATION_DONE {
                set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
            }
            advance_golem_journal(runner, 40);
            Some(None)
        }
        SCRIPT_A_KR_END_STD => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_CONFRONTATION_DONE {
                set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
            }
            advance_golem_journal(runner, 30);
            Some(None)
        }

        // --- Void Action: One-Time Outside-Ebon-Hawk Force Sight Meditation (`pr_tel_kreia_m`) ---
        SCRIPT_A_KR_MED_COMPLETE => {
            ensure_globals(runner);
            let stats = ExileNarrativeStats::from_runner(runner);
            if !is_ebon_hawk_module(&stats.module_name)
                && get_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0
                && get_global(runner, GLOBAL_KREIA_OUTSIDE_FSIGHT) == KREIA_EXT_AVAILABLE
            {
                set_global(runner, GLOBAL_KREIA_OUTSIDE_FSIGHT, KREIA_EXT_COMPLETED);
                if get_global(runner, GLOBAL_KREIA_SIGHT) < 1 {
                    set_global(runner, GLOBAL_KREIA_SIGHT, 1);
                }
                if get_global(runner, GLOBAL_GOLEM_STATE) < GOLEM_STATE_CONFRONTATION_DONE {
                    set_global(runner, GLOBAL_GOLEM_STATE, GOLEM_STATE_CONFRONTATION_DONE);
                }
                award_exile_xp(runner, XP_KREIA_MEDITATION);
                adjust_kreia_influence(runner, 8);
                advance_golem_journal(runner, 50);
            }
            Some(None)
        }

        // --- Void Actions: 3 Earned Telos Intelligence Epiphanies (`pr_tel_epi1..3`) ---
        SCRIPT_A_EPI_SURFACE => {
            let _ = claim_telos_int_epiphany(runner, EpiphanySource::SurfaceHarmonicArrays);
            Some(None)
        }
        SCRIPT_A_EPI_BASE => {
            let _ = claim_telos_int_epiphany(runner, EpiphanySource::MilitaryBaseAnomalyLogs);
            Some(None)
        }
        SCRIPT_A_EPI_KREIA => {
            let _ = claim_telos_int_epiphany(runner, EpiphanySource::KreiaDialecticOfScars);
            Some(None)
        }

        _ => None,
    }
}

/// Boolean dispatcher convenience wrapper over [`run_golem_dialogue_script_vm`] for runtime callers:
/// - Returns `true` when an owned void action script executed OR a `StartingConditional` evaluated
///   true (`!= 0`).
/// - Returns `false` when a `StartingConditional` evaluated false (`0`) or the script does not
///   belong to `telos_tank_golem_narrative`.
pub fn run_golem_dialogue_script(runner: &mut Runner, script_name: &str) -> bool {
    match run_golem_dialogue_script_vm(runner, script_name) {
        Some(None) => true,
        Some(Some(v)) => v != 0,
        None => false,
    }
}

/// Registers all 6 live native `.dlg` trees (`pr_tel_golem75`, `pr_tel_kreia_g`, `pr_tel_kreia_m`,
/// `pr_tel_epi1`, `pr_tel_epi2`, `pr_tel_epi3`) into `runner.server.dialogue`.
pub fn register_all_golem_narrative_dlgs(runner: &mut Runner) {
    ensure_globals(runner);
    let stats = ExileNarrativeStats::from_runner(runner);
    let early_sight = get_global(runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT) != 0;
    let honor = get_global(runner, GLOBAL_GOLEM_STATE) >= GOLEM_STATE_HONOR_COMBAT;
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_TELOS_GOLEM_75, build_golem_cutscene_dlg(&stats));
    runner.server.dialogue.register_custom_dlg(
        DLG_KREIA_GOLEM_POST,
        build_kreia_confrontation_dlg(&stats, early_sight, honor),
    );
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_KREIA_EXT_MEDITATE, build_kreia_meditation_dlg(&stats));
    runner.server.dialogue.register_custom_dlg(
        DLG_EPIPHANY_SURFACE,
        build_epiphany_dlg(EpiphanySource::SurfaceHarmonicArrays, &stats),
    );
    runner.server.dialogue.register_custom_dlg(
        DLG_EPIPHANY_BASE,
        build_epiphany_dlg(EpiphanySource::MilitaryBaseAnomalyLogs, &stats),
    );
    runner.server.dialogue.register_custom_dlg(
        DLG_EPIPHANY_KREIA,
        build_epiphany_dlg(EpiphanySource::KreiaDialecticOfScars, &stats),
    );
}

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn dlg_link_cond(index: u32, active: &str) -> Link {
    Link {
        active: res(active),
        index,
        params: [0; 5],
        active2: [0; 16],
        params2: [0; 5],
        not: 0,
        not2: 0,
        logic: 0,
        param_str: Vec::new(),
        param_str2: Vec::new(),
        display_inactive: Some(false),
    }
}

fn dlg_link(index: u32) -> Link {
    dlg_link_cond(index, "")
}

fn dlg_node_full(
    speaker: &str,
    text: &str,
    vo_resref: &str,
    script: &str,
    video_effect: i32,
    links: Vec<Link>,
) -> DlgNode {
    let has_vo = !vo_resref.is_empty();
    let link_count = links.len() as u32;
    DlgNode {
        speaker: speaker.as_bytes().to_vec(),
        text: loc_text(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: if has_vo { 2 } else { 0 },
        delay: 0,
        delay_source: 0,
        no_vo: u32::from(!has_vo),
        sound: res(vo_resref),
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: u8::from(has_vo),
        alien_race: 0,
        emotion: 4,
        facial_anim: 0,
        anims: Vec::new(),
        camera: DlgCamera {
            listener: Vec::new(),
            angle: 0,
            id: -1,
            cam_height: 0,
            target_height: 0,
            animation: 0,
            fov: (-1.0f32).to_bits(),
            video_effect,
        },
        links,
        link_count,
        source: 0,
    }
}

fn dlg_reply(text: &str, script: &str, links: Vec<Link>) -> DlgNode {
    dlg_node_full("", text, "", script, -1, links)
}

fn wrap_dlg(starting: Vec<Link>, entries: Vec<DlgNode>, replies: Vec<DlgNode>) -> Dlg {
    let cycle = angle_cycle(&[0; 16]);
    Dlg {
        ok: true,
        stage: Stage::Done,
        links_loaded: true,
        camera_model: [0; 16],
        end_conversation: [0; 16],
        end_abort: [0; 16],
        skippable: 1,
        conversation_type: 0,
        computer_type: 0,
        ambient_track: [0; 16],
        unequip_items: 0,
        unequip_head_item: 0,
        animated_cut: 0,
        old_hit_check: 0,
        alien_race_owner: 0,
        delay_entry: 0,
        entry_count: entries.len() as u32,
        entries,
        entries_allocated: true,
        reply_count: replies.len() as u32,
        replies,
        replies_allocated: true,
        starting_count: starting.len() as u32,
        starting,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

/// Builds a native KOTOR II [`Dlg`] tree for the 75% HP Awakened Tank Golem Cutscene
/// (`pr_tel_golem75`), with:
/// - All 6 Wave 4D VO + `LIP V1.0` ResRefs (`pr_tel_vo_glm01..06`) attached to `E0..E3, E5, E6`.
/// - Real `<= 16`-byte lowercase ASCII NWScript conditionals & actions on every branch.
/// - Zero Escape-key Early Force Sight exploit (`pr_glm_fsight` fires ONLY on the `[INT 16]` reply).
/// - `Camera.video_effect = VIDEO_EFFECT_FORCESIGHT` (`4`) / `VIDEO_EFFECT_KRIEA_FREELOOK` (`15`)
///   wired onto the Force-Sight POV entries.
pub fn build_golem_cutscene_dlg(stats: &ExileNarrativeStats) -> Dlg {
    let mut probe = TelosGolemNarrativeState::new();
    let _ = probe.on_tank_boss_cutscene_trigger(
        1,
        Vec3::ZERO,
        0.0,
        0.75,
        TANK_DROID_CAMERAHOOK_LOCAL,
        Vec3::new(0.0, 5.0, 0.0),
        None,
    );

    // Build a full-branch stat view (preserving player's alignment) so all conditional replies
    // exist in the Dlg and are dynamically gated by real StartingConditional scripts at runtime!
    let full_stats = ExileNarrativeStats {
        effective_int: stats.effective_int.max(INT_DC_EARLY_FORCE_SIGHT),
        base_int: stats.base_int.max(INT_DC_EARLY_FORCE_SIGHT),
        effective_wis: stats.effective_wis.max(WIS_DC_FORCE_WOUND),
        awareness: stats.awareness.max(SKILL_DC_APERTURE_CLUE),
        repair: stats.repair.max(SKILL_DC_APERTURE_CLUE),
        treat_injury: stats.treat_injury.max(SKILL_DC_APERTURE_CLUE),
        anomaly_logs_decoded: true,
        good_evil: stats.good_evil,
        ..stats.clone()
    };
    let near_stats = ExileNarrativeStats {
        effective_int: INT_DC_APERTURE_CLUE.max(stats.effective_int.min(INT_DC_EARLY_FORCE_SIGHT - 1)),
        base_int: INT_DC_APERTURE_CLUE,
        ..full_stats.clone()
    };

    let n_pause = probe.current_node(&full_stats).expect("pause node");
    probe.active = Some(Beat::GolemOrigin);
    let n_origin = probe.current_node(stats).expect("origin node");
    let n_origin_logs = probe.current_node(&full_stats).expect("origin logs node");
    probe.active = Some(Beat::GolemHonorThesis);
    let n_honor = probe.current_node(&full_stats).expect("honor node");
    probe.active = Some(Beat::GolemVisionLens);
    let n_vision_hi = probe.current_node(&full_stats).expect("vision hi");
    let n_vision_near = probe.current_node(&near_stats).expect("vision near");
    probe.active = Some(Beat::GolemVisionApertureConfirm);
    let n_ap_hi = probe.current_node(&full_stats).expect("aperture hi");
    let n_ap_near = probe.current_node(&near_stats).expect("aperture near");
    probe.active = Some(Beat::GolemVisionBreakthrough);
    let n_break = probe.current_node(&full_stats).expect("breakthrough node");
    probe.active = Some(Beat::GolemVisionClosing {
        tone: ClosingTone::Honor,
    });
    let n_close_honor = probe.current_node(&full_stats).expect("closing honor");
    probe.active = Some(Beat::GolemVisionClosing {
        tone: ClosingTone::Mercy,
    });
    let n_close_mercy = probe.current_node(&full_stats).expect("closing mercy");
    probe.active = Some(Beat::GolemVisionClosing {
        tone: ClosingTone::Crucible,
    });
    let n_close_crucible = probe.current_node(&full_stats).expect("closing crucible");
    probe.active = Some(Beat::GolemVisionClosing {
        tone: ClosingTone::NearMiss,
    });
    let n_close_near = probe.current_node(&full_stats).expect("closing nearmiss");

    let mut entries = Vec::new();
    let mut replies = Vec::new();

    // E0: Pause (`VO_GOLEM_PAUSE`, `SCRIPT_A_GLM_START`) -> R0..R3 -> E1
    let mut e0_links = Vec::new();
    for r in &n_pause.replies {
        let act = match r.id {
            3 => SCRIPT_A_GLM_DARK_PAUSE,
            4 => SCRIPT_A_GLM_PURP_PAUSE,
            _ => "",
        };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, act, vec![dlg_link(1)]));
        e0_links.push(dlg_link(r_idx));
    }
    entries.push(dlg_node_full(
        n_pause.speaker_tag,
        &n_pause.text,
        VO_GOLEM_PAUSE,
        SCRIPT_A_GLM_START,
        -1,
        e0_links,
    ));

    // E1: Origin (`VO_GOLEM_ORIGIN`) -> replies (with `[Sublevel Logs]` gated by `SCRIPT_C_GLM_LOGS`) -> E2
    let mut e1_links = Vec::new();
    for r in &n_origin_logs.replies {
        let cond = if r.id == 3 { SCRIPT_C_GLM_LOGS } else { "" };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, "", vec![dlg_link(2)]));
        e1_links.push(dlg_link_cond(r_idx, cond));
    }
    entries.push(dlg_node_full(
        n_origin.speaker_tag,
        &n_origin.text,
        VO_GOLEM_ORIGIN,
        "",
        -1,
        e1_links,
    ));

    // E2: Honor Thesis (`VO_GOLEM_HONOR`) -> replies -> E3 (Force-Sight POV!)
    let mut e2_links = Vec::new();
    for r in &n_honor.replies {
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, "", vec![dlg_link(3)]));
        e2_links.push(dlg_link(r_idx));
    }
    entries.push(dlg_node_full(
        n_honor.speaker_tag,
        &n_honor.text,
        VO_GOLEM_HONOR,
        "",
        -1,
        e2_links,
    ));

    // Entry indices:
    // E3 = VisionLens (`VO_GOLEM_VISION`, CamVidEffect = 4)
    // E4 = ApertureConfirm (CamVidEffect = 4)
    // E5 = Breakthrough (`VO_GOLEM_BREAKTHROUGH`, CamVidEffect = 15)
    // E6 = Closing Honor (`VO_GOLEM_CLOSING_HONOR`)
    // E7 = Closing Mercy
    // E8 = Closing Crucible
    // E9 = Closing NearMiss
    let mut e3_links = Vec::new();
    for r in &n_vision_hi.replies {
        let (cond, act, target_entry) = match r.id {
            10 => (SCRIPT_C_GLM_APERTURE, SCRIPT_A_GLM_APERTURE, 4),
            20 => (SCRIPT_C_GLM_INT16, SCRIPT_A_GLM_FORCE_SIGHT, 5),
            31 => ("", SCRIPT_A_GLM_VIS_MERCY, 7),
            32 => ("", SCRIPT_A_GLM_VIS_CRUCIBLE, 8),
            _ => ("", SCRIPT_A_GLM_VIS_HONOR, 6),
        };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, act, vec![dlg_link(target_entry)]));
        e3_links.push(dlg_link_cond(r_idx, cond));
    }
    if let Some(near_r) = n_vision_near.replies.iter().find(|r| r.id == 21) {
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&near_r.label, SCRIPT_A_GLM_VIS_NEARMISS, vec![dlg_link(9)]));
        e3_links.push(dlg_link_cond(r_idx, SCRIPT_C_GLM_NEARMISS));
    }
    entries.push(dlg_node_full(
        n_vision_hi.speaker_tag,
        &n_vision_hi.text,
        VO_GOLEM_VISION,
        "",
        VIDEO_EFFECT_FORCESIGHT,
        e3_links,
    ));

    // E4: ApertureConfirm -> [INT 16] Breakthrough (E5) / NearMiss (E9) / Honor Closing (E6)
    let mut e4_links = Vec::new();
    for r in &n_ap_hi.replies {
        let (cond, act, target_entry) = if r.id == 20 {
            (SCRIPT_C_GLM_INT16, SCRIPT_A_GLM_FORCE_SIGHT, 5)
        } else {
            ("", SCRIPT_A_GLM_VIS_HONOR, 6)
        };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, act, vec![dlg_link(target_entry)]));
        e4_links.push(dlg_link_cond(r_idx, cond));
    }
    if let Some(near_r) = n_ap_near.replies.iter().find(|r| r.id == 21) {
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&near_r.label, SCRIPT_A_GLM_VIS_NEARMISS, vec![dlg_link(9)]));
        e4_links.push(dlg_link_cond(r_idx, SCRIPT_C_GLM_NEARMISS));
    }
    entries.push(dlg_node_full(
        n_ap_hi.speaker_tag,
        &n_ap_hi.text,
        "",
        "",
        VIDEO_EFFECT_FORCESIGHT,
        e4_links,
    ));

    // E5: Early Force Sight Breakthrough (`VO_GOLEM_BREAKTHROUGH`, CamVidEffect = 15)
    let mut e5_links = Vec::new();
    for r in &n_break.replies {
        let act = match r.id {
            2 => SCRIPT_A_GLM_FS_PURP,
            3 => SCRIPT_A_GLM_FS_DARK,
            _ => SCRIPT_A_GLM_FS_DONE,
        };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, act, Vec::new()));
        e5_links.push(dlg_link(r_idx));
    }
    entries.push(dlg_node_full(
        n_break.speaker_tag,
        &n_break.text,
        VO_GOLEM_BREAKTHROUGH,
        "",
        VIDEO_EFFECT_KRIEA_FREELOOK,
        e5_links,
    ));

    // E6..E9: Closing Honor (`VO_GOLEM_CLOSING_HONOR`), Mercy, Crucible, NearMiss -> `SCRIPT_A_GLM_RESUME`
    for (closing_node, vo) in [
        (&n_close_honor, VO_GOLEM_CLOSING_HONOR),
        (&n_close_mercy, ""),
        (&n_close_crucible, ""),
        (&n_close_near, ""),
    ] {
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(
            &closing_node.replies[0].label,
            SCRIPT_A_GLM_RESUME,
            Vec::new(),
        ));
        entries.push(dlg_node_full(
            closing_node.speaker_tag,
            &closing_node.text,
            vo,
            "",
            -1,
            vec![dlg_link(r_idx)],
        ));
    }

    wrap_dlg(vec![dlg_link(0)], entries, replies)
}

/// Builds a native KOTOR II [`Dlg`] tree for Kreia's post-defeat confrontation (`pr_tel_kreia_g`)
/// with real NWScript conditionals & actions on every branch (and inline meditation handoff on
/// Variant A when the player chooses to press Kreia immediately in the hangar).
pub fn build_kreia_confrontation_dlg(
    stats: &ExileNarrativeStats,
    early_force_sight: bool,
    honor_awakened: bool,
) -> Dlg {
    let mut probe = TelosGolemNarrativeState::new();
    probe.honor_awakened = honor_awakened;
    probe.early_force_sight_unlocked = early_force_sight;
    if early_force_sight {
        probe.kreia_outside_meditation_state = KREIA_EXT_AVAILABLE;
    }
    let vid = if stats.kreia_in_active_party {
        -1
    } else {
        VIDEO_EFFECT_CLAIRVOYANCE
    };

    if !honor_awakened {
        probe.active = Some(Beat::KreiaPostFastKill);
        let n = probe.current_node(stats).expect("fast kill");
        let r0 = dlg_reply(&n.replies[0].label, SCRIPT_A_KR_END_STD, Vec::new());
        let e0 = dlg_node_full("kreia", &n.text, "", "", vid, vec![dlg_link(0)]);
        return wrap_dlg(vec![dlg_link(0)], vec![e0], vec![r0]);
    }

    let full_stats = ExileNarrativeStats {
        effective_int: stats.effective_int.max(INT_DC_KREIA_HOARDING),
        effective_wis: stats.effective_wis.max(WIS_DC_FORCE_WOUND),
        awareness: stats.awareness.max(AWR_DC_KREIA_DEFLECTION),
        ..stats.clone()
    };

    if !early_force_sight {
        probe.active = Some(Beat::KreiaPostStandardIntro);
        let n0 = probe.current_node(&full_stats).expect("std intro");
        probe.active = Some(Beat::KreiaPostStandardDeflection);
        let n1 = probe.current_node(&full_stats).expect("std deflection");
        probe.active = Some(Beat::KreiaPostStandardPurple);
        let n2 = probe.current_node(&full_stats).expect("std purple");
        probe.active = Some(Beat::KreiaPostStandardBrutal);
        let n3 = probe.current_node(&full_stats).expect("std brutal");

        let mut replies = Vec::new();
        let mut e0_links = Vec::new();
        for r in &n0.replies {
            let (cond, act, next) = match r.id {
                1 => (SCRIPT_C_KR_DEFLECTION, SCRIPT_A_KR_DEFLECTION, vec![dlg_link(1)]),
                2 => (SCRIPT_C_KR_CONFLICT, SCRIPT_A_KR_STD_PURPLE, vec![dlg_link(2)]),
                4 => (SCRIPT_C_KR_BRUTAL, SCRIPT_A_KR_STD_BRUTAL, vec![dlg_link(3)]),
                _ => ("", SCRIPT_A_KR_END_STD, Vec::new()),
            };
            let r_idx = replies.len() as u32;
            replies.push(dlg_reply(&r.label, act, next));
            e0_links.push(dlg_link_cond(r_idx, cond));
        }
        let r_end1 = replies.len() as u32;
        replies.push(dlg_reply(&n1.replies[0].label, SCRIPT_A_KR_END_STD, Vec::new()));
        let r_end2 = replies.len() as u32;
        replies.push(dlg_reply(&n2.replies[0].label, SCRIPT_A_KR_END_STD, Vec::new()));
        let r_end3 = replies.len() as u32;
        replies.push(dlg_reply(&n3.replies[0].label, SCRIPT_A_KR_END_STD, Vec::new()));

        let entries = vec![
            dlg_node_full("kreia", &n0.text, "", "", vid, e0_links),
            dlg_node_full("kreia", &n1.text, "", "", vid, vec![dlg_link(r_end1)]),
            dlg_node_full("kreia", &n2.text, "", "", vid, vec![dlg_link(r_end2)]),
            dlg_node_full("kreia", &n3.text, "", "", vid, vec![dlg_link(r_end3)]),
        ];
        return wrap_dlg(vec![dlg_link(0)], entries, replies);
    }

    // Early Force Sight confrontation tree:
    // E0 (Intro), E1 (Hoarding), E2 (Wound), E3 (Conflict), E4 (Brutal Dark), E5 (Purple Verdict)
    // E6..E8: Inline Outside-Ebon-Hawk Force Sight Meditation (`SCRIPT_A_KR_MED_COMPLETE`)
    let mut med_stats = full_stats.clone();
    med_stats.kreia_in_active_party = true;
    probe.active = Some(Beat::KreiaPostEarlyIntro);
    let n0_intro = probe.current_node(stats).expect("early intro text");
    let n0_replies = probe.current_node(&med_stats).expect("early replies");
    probe.active = Some(Beat::KreiaPostEarlyHoarding);
    let n1 = probe.current_node(&med_stats).expect("hoarding");
    probe.active = Some(Beat::KreiaPostEarlyWound);
    let n2 = probe.current_node(&med_stats).expect("wound");
    probe.active = Some(Beat::KreiaPostEarlyConflict);
    let n3 = probe.current_node(&med_stats).expect("conflict");
    probe.active = Some(Beat::KreiaPostBrutalDark);
    let n4 = probe.current_node(&med_stats).expect("brutal dark");
    probe.active = Some(Beat::KreiaPostPurpleVerdict);
    let n5 = probe.current_node(&med_stats).expect("purple verdict");
    probe.active = Some(Beat::MeditationOpening);
    let m0 = probe.current_node(&med_stats).expect("med 0");
    probe.active = Some(Beat::MeditationCurrents);
    let m1 = probe.current_node(&med_stats).expect("med 1");
    probe.active = Some(Beat::MeditationKreiaGuard);
    let m2 = probe.current_node(&med_stats).expect("med 2");

    let mut replies = Vec::new();
    let mut hub_links = Vec::new();
    for r in &n0_replies.replies {
        let (cond, act, next) = match r.id {
            10 => (SCRIPT_C_KR_HOARDING, SCRIPT_A_KR_HOARDING, vec![dlg_link(1)]),
            11 => (SCRIPT_C_KR_WOUND, SCRIPT_A_KR_WOUND, vec![dlg_link(2)]),
            12 => (SCRIPT_C_KR_CONFLICT, SCRIPT_A_KR_CONFLICT, vec![dlg_link(3)]),
            13 => (SCRIPT_C_KR_BRUTAL, SCRIPT_A_KR_BRUTAL, vec![dlg_link(4)]),
            14 => (SCRIPT_C_KR_PURPLE, SCRIPT_A_KR_PURPLE, vec![dlg_link(5)]),
            20 => (SCRIPT_C_KR_MEDITATION, SCRIPT_A_KR_END_EARLY, vec![dlg_link(6)]),
            _ => ("", SCRIPT_A_KR_END_EARLY, Vec::new()),
        };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, act, next));
        hub_links.push(dlg_link_cond(r_idx, cond));
    }

    let mut m0_links = Vec::new();
    for r in &m0.replies {
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, "", vec![dlg_link(7)]));
        m0_links.push(dlg_link(r_idx));
    }
    let mut m1_links = Vec::new();
    for r in &m1.replies {
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, "", vec![dlg_link(8)]));
        m1_links.push(dlg_link(r_idx));
    }
    let m2_r = replies.len() as u32;
    replies.push(dlg_reply(&m2.replies[0].label, SCRIPT_A_KR_MED_COMPLETE, Vec::new()));

    let entries = vec![
        dlg_node_full("kreia", &n0_intro.text, "", "", vid, hub_links.clone()),
        dlg_node_full("kreia", &n1.text, "", "", vid, hub_links.clone()),
        dlg_node_full("kreia", &n2.text, "", "", vid, hub_links.clone()),
        dlg_node_full("kreia", &n3.text, "", "", vid, hub_links.clone()),
        dlg_node_full("kreia", &n4.text, "", "", vid, hub_links.clone()),
        dlg_node_full("kreia", &n5.text, "", "", vid, hub_links),
        dlg_node_full("kreia", &m0.text, "", "", VIDEO_EFFECT_KRIEA_FREELOOK, m0_links),
        dlg_node_full("kreia", &m1.text, "", "", VIDEO_EFFECT_KRIEA_FREELOOK, m1_links),
        dlg_node_full("kreia", &m2.text, "", "", VIDEO_EFFECT_KRIEA_FREELOOK, vec![dlg_link(m2_r)]),
    ];
    wrap_dlg(vec![dlg_link(0)], entries, replies)
}

/// Builds a native KOTOR II [`Dlg`] tree for Kreia's one-time outside-Ebon-Hawk Force Sight
/// meditation (`pr_tel_kreia_m`), gated by `SCRIPT_C_KR_MEDITATION`, with
/// `VIDEO_EFFECT_KRIEA_FREELOOK` (`15`) enabled and `SCRIPT_A_KR_MED_COMPLETE` firing strictly
/// upon completing the final meditation beat (never on Escape).
pub fn build_kreia_meditation_dlg(stats: &ExileNarrativeStats) -> Dlg {
    let mut probe = TelosGolemNarrativeState::new();
    probe.active = Some(Beat::MeditationOpening);
    let n0 = probe.current_node(stats).expect("med 0");
    probe.active = Some(Beat::MeditationCurrents);
    let n1 = probe.current_node(stats).expect("med 1");
    probe.active = Some(Beat::MeditationKreiaGuard);
    let n2 = probe.current_node(stats).expect("med 2");

    let mut replies = Vec::new();
    let mut entries = Vec::new();

    let s0 = replies.len() as u32;
    for r in &n0.replies {
        replies.push(dlg_reply(&r.label, "", vec![dlg_link(1)]));
    }
    entries.push(dlg_node_full(
        "kreia",
        &n0.text,
        "",
        "",
        VIDEO_EFFECT_KRIEA_FREELOOK,
        (s0..replies.len() as u32).map(dlg_link).collect(),
    ));

    let s1 = replies.len() as u32;
    for r in &n1.replies {
        replies.push(dlg_reply(&r.label, "", vec![dlg_link(2)]));
    }
    entries.push(dlg_node_full(
        "kreia",
        &n1.text,
        "",
        "",
        VIDEO_EFFECT_KRIEA_FREELOOK,
        (s1..replies.len() as u32).map(dlg_link).collect(),
    ));

    let s2 = replies.len() as u32;
    replies.push(dlg_reply(&n2.replies[0].label, SCRIPT_A_KR_MED_COMPLETE, Vec::new()));
    entries.push(dlg_node_full(
        "kreia",
        &n2.text,
        "",
        "",
        VIDEO_EFFECT_KRIEA_FREELOOK,
        vec![dlg_link(s2)],
    ));

    wrap_dlg(vec![dlg_link_cond(0, SCRIPT_C_KR_MEDITATION)], entries, replies)
}

/// Builds a native KOTOR II [`Dlg`] tree for any of the 3 Telos Intelligence Epiphanies
/// (`pr_tel_epi1..3`), wiring real `pr_epi_*` scripts ONLY onto the earned analytical/skill
/// replies (dismiss/leave/Escape never grants `+1 INT`).
pub fn build_epiphany_dlg(source: EpiphanySource, stats: &ExileNarrativeStats) -> Dlg {
    let mut probe = TelosGolemNarrativeState::new();
    let tech_stats = ExileNarrativeStats {
        computer_use: stats.computer_use.max(SKILL_DC_EPIPHANY_TECH),
        ..stats.clone()
    };
    probe.active = Some(Beat::EpiphanyIntro(source));
    let n0 = probe.current_node(&tech_stats).expect("epiphany intro");
    probe.active = Some(Beat::EpiphanyResolved(source, true));
    let n1 = probe.current_node(&tech_stats).expect("epiphany resolved");

    let claim_script = match source {
        EpiphanySource::SurfaceHarmonicArrays => SCRIPT_A_EPI_SURFACE,
        EpiphanySource::MilitaryBaseAnomalyLogs => SCRIPT_A_EPI_BASE,
        EpiphanySource::KreiaDialecticOfScars => SCRIPT_A_EPI_KREIA,
    };

    let mut replies = Vec::new();
    let mut e0_links = Vec::new();
    for r in &n0.replies {
        let (cond, act, next) = match r.kind {
            ReplyKind::Exit => ("", "", Vec::new()),
            ReplyKind::SkillCheck => (SCRIPT_C_EPI_TECH, claim_script, vec![dlg_link(1)]),
            _ => ("", claim_script, vec![dlg_link(1)]),
        };
        let r_idx = replies.len() as u32;
        replies.push(dlg_reply(&r.label, act, next));
        e0_links.push(dlg_link_cond(r_idx, cond));
    }
    let r_end = replies.len() as u32;
    replies.push(dlg_reply(&n1.replies[0].label, "", Vec::new()));
    let entries = vec![
        dlg_node_full(n0.speaker_tag, &n0.text, "", "", -1, e0_links),
        dlg_node_full(n1.speaker_tag, &n1.text, "", "", -1, vec![dlg_link(r_end)]),
    ];
    wrap_dlg(vec![dlg_link(0)], entries, replies)
}

// =================================================================================================
// 8. Comprehensive Unit Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_nwscript::nss::Definitions;
    use tsl_sim::server::{Server, SimArea};
    use tsl_world::Creature;
    use tsl_world::effects::{Effect, GameEffect};
    use tsl_world::item::Item;
    use tsl_world::properties::ItemProperty;

    fn test_runner_with_exile(int_base: u8, alignment: u16, kreia_alive: bool, module: &str) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module.to_string();
        server.module.entry_area = module.to_string();
        let area_id = server.ids.allocate(false);
        let mut area = SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );

        let pc_id = ObjectId(100);
        let mut pc = Creature::new(pc_id);
        pc.object.tag = b"player".to_vec();
        pc.object.current_hp = 120;
        pc.object.max_hp = 120;
        pc.current_hit_points_read = 120;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.commandable = 1;
        pc.stats.is_pc = 1;
        pc.stats.good_evil = alignment;
        pc.stats.abilities = [12, 12, int_base, 14, 12, 10];
        pc.stats.rules.ability_modifiers = [
            1,
            1,
            1,
            (i32::from(int_base) - 10).div_euclid(2) as i8,
            2,
            0,
        ];
        pc.stats.rules.skill_ranks = vec![8, 0, 0, 10, 6, 10, 0, 10];
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 1;
        pc.stats.rules.classes[0].level = 8;
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);

        if kreia_alive {
            let kreia_id = ObjectId(101);
            let mut kreia = Creature::new(kreia_id);
            kreia.object.tag = b"kreia".to_vec();
            kreia.object.current_hp = 90;
            kreia.object.max_hp = 90;
            kreia.current_hit_points_read = 90;
            kreia.party_member = 1;
            area.objects.insert(
                kreia_id,
                Thing::Creature(Box::new(tsl_sim::area::Creature {
                    data: kreia,
                    pathfind: tsl_walkmesh::Walker::new(kreia_id.0, 0.4, 0.5, 1.8),
                })),
            );
            area.add_to_list(kreia_id);
            server.party.creatures = vec![100, 101];
        } else {
            server.party.creatures = vec![100];
        }

        server.party.client_slots = server.party.creatures.clone();
        server.party.controlled = Some(100);
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 0,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: vec![50; 12],
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        });
        server.area = Some(area);
        let mut runner = Runner::new(server, Definitions::parse("").unwrap());
        ensure_globals(&mut runner);
        runner
    }

    fn advance_to_vision_beat(
        state: &mut TelosGolemNarrativeState,
        stats: &ExileNarrativeStats,
        mut runner: Option<&mut Runner>,
    ) {
        let a0 = state.on_tank_boss_cutscene_trigger(
            777,
            Vec3::new(68.0, 90.0, 6.8),
            std::f32::consts::FRAC_PI_2,
            0.74,
            Vec3::new(68.0, 90.874, 11.073),
            Vec3::new(68.0, 97.0, 6.8),
            runner.as_deref_mut(),
        );
        assert!(!a0.is_empty());
        // Pause -> Origin -> HonorThesis -> VisionLens
        let _ = state.select_reply(0, stats, runner.as_deref_mut());
        let _ = state.select_reply(0, stats, runner.as_deref_mut());
        let a_vis = state.select_reply(0, stats, runner);
        assert!(
            a_vis.iter().any(|a| matches!(a, GolemNarrativeAction::SetVisionState(v) if v.active && v.pov_camera_active)),
            "entering VisionLens must activate Force-Sight POV camera + shader state"
        );
    }

    #[test]
    fn trigger_at_75_pct_fires_strictly_once_and_resumes_cleanly() {
        let mut runner = test_runner_with_exile(12, 80, true, "232tel");
        let stats = ExileNarrativeStats::from_runner(&runner);
        let mut state = TelosGolemNarrativeState::new();

        let first = state.on_tank_boss_cutscene_trigger(
            501,
            Vec3::new(68.0, 88.0, 6.8),
            0.0,
            0.75,
            Vec3::new(68.874, 88.0, 11.073),
            Vec3::new(74.0, 88.0, 6.8),
            Some(&mut runner),
        );
        assert!(!first.is_empty());
        assert!(state.is_active());

        // Second call while active OR after completing must be a strict no-op.
        let dup_while_active = state.on_tank_boss_cutscene_trigger(
            501,
            Vec3::new(68.0, 88.0, 6.8),
            0.0,
            0.70,
            Vec3::new(68.874, 88.0, 11.073),
            Vec3::new(74.0, 88.0, 6.8),
            Some(&mut runner),
        );
        assert!(dup_while_active.is_empty());

        // Walk standard Honor branch to completion.
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // -> Origin
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // -> Honor
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // -> VisionLens
        assert!(state.vision_state().active);
        assert!(state.vision_state().pov_camera().is_some());

        // Choose Honor reply on VisionLens.
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // -> Closing
        assert!(!state.vision_state().active, "vision must deactivate on closing beat");
        assert!(state.vision_state().pov_camera().is_none());

        let finish = state.select_reply(0, &stats, Some(&mut runner));
        assert!(!state.is_active());
        assert!(state.honor_awakened());
        assert!(!state.early_force_sight_unlocked());
        assert!(finish.iter().any(|a| matches!(
            a,
            GolemNarrativeAction::ResumeTankBoss {
                sim_id: 501,
                early_force_sight_unlocked: false
            }
        )));
        assert_eq!(get_global(&runner, GLOBAL_GOLEM_STATE), GOLEM_STATE_HONOR_COMBAT);
        assert_eq!(get_global(&runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT), 0);
        assert!(!has_force_sight(&runner));

        // Re-triggering after completion (even on fresh state synced from save) must never fire twice!
        let mut reloaded = TelosGolemNarrativeState::new();
        reloaded.sync_from_runner(&runner);
        let dup_after_reload = reloaded.on_tank_boss_cutscene_trigger(
            501,
            Vec3::ZERO,
            0.0,
            0.72,
            Vec3::ZERO,
            Vec3::ZERO,
            Some(&mut runner),
        );
        assert!(dup_after_reload.is_empty());
    }

    #[test]
    fn force_sight_pov_activates_frame_effects_camera_and_cleans_up_completely() {
        let pov_eye = Vec3::new(68.0, 90.874, 11.073);
        let exile_pos = Vec3::new(68.0, 97.5, 6.8);

        // Light, Neutral, and Dark auras match canonical `alignment_colour`.
        let light = GolemVisionRenderState::golem_pov(pov_eye, exile_pos, 95);
        let dark = GolemVisionRenderState::golem_pov(pov_eye, exile_pos, 5);
        let neutral = GolemVisionRenderState::golem_pov(pov_eye, exile_pos, 50);
        assert!(light.alignment_tint[2] > light.alignment_tint[0], "Light aura must be blue-dominant");
        assert!(dark.alignment_tint[0] > dark.alignment_tint[2], "Dark aura must be red-dominant");
        assert!(neutral.alignment_tint[0] > 0.6 && neutral.alignment_tint[2] > 0.6);

        let mut vis = light;
        let cam = vis.pov_camera().expect("POV camera active during vision");
        assert!((cam.position - pov_eye).length() < 1e-4);
        assert!((cam.fov - 44.0).abs() < 1e-4);
        // Camera forward points toward Exile (+Y, slightly downward from 11.07 m to 8.28 m).
        assert!(cam.forward().y > 0.85 && cam.forward().z < -0.2);

        // Step ramps intensity and keeps deterministic optic static flicker in range.
        for _ in 0..20 {
            vis.step(0.05);
        }
        assert!((vis.intensity - 1.0).abs() < 1e-4);
        assert!(vis.static_flicker >= 0.08 && vis.static_flicker <= 0.88);

        // Apply to FrameEffects -> enables Force Sight + Clairvoyance + ScanNoise + ColorMatrix!
        let mut fx = FrameEffects::default();
        vis.apply_to_frame_effects(&mut fx);
        assert!(fx.force_sight, "Golem POV must activate Force Sight");
        assert!(fx.clairvoyance && !fx.clairvoyance_arg, "EnableClairvoyanceFull sets clairvoyance=true, arg=false");
        assert!(fx.scan_noise, "Golem POV must overlay fractured machine-optic scan noise");
        assert!(fx.matrix_on, "Golem POV applies oxidized-iron saturation modulation");

        // Kreia pure meditation -> Force Sight + Clairvoyance with ZERO machine static!
        let kreia_vis = GolemVisionRenderState::kreia_meditation(85);
        kreia_vis.apply_to_frame_effects(&mut fx);
        assert!(fx.force_sight);
        assert!(fx.clairvoyance);
        assert!(!fx.scan_noise, "Kreia's pure Force Sight meditation must have zero droid static");
        assert!(kreia_vis.pov_camera().is_none());

        // Inactive state cleanly disables all FrameEffects.
        GolemVisionRenderState::inactive().apply_to_frame_effects(&mut fx);
        assert!(!fx.force_sight);
        assert!(!fx.clairvoyance);
        assert!(!fx.scan_noise);
        assert!(!fx.matrix_on);
    }

    #[test]
    fn int_below_16_cannot_unlock_early_force_sight_even_with_aperture_clue() {
        let mut runner = test_runner_with_exile(15, 50, true, "232tel");
        let stats = ExileNarrativeStats::from_runner(&runner);
        assert_eq!(stats.effective_int, 15);
        assert!(stats.passes_aperture_clue(), "INT 15 + Awareness/Repair/Treat Injury 10 passes aperture clue");
        assert!(!stats.passes_early_force_sight(), "INT 15 must NOT pass hard INT 16 check");

        let mut state = TelosGolemNarrativeState::new();
        advance_to_vision_beat(&mut state, &stats, Some(&mut runner));

        let node = state.current_node(&stats).unwrap();
        // Should have aperture clue (id 10) and near-miss reflection (id 21), NOT breakthrough (id 20)!
        assert!(node.replies.iter().any(|r| r.id == 10));
        assert!(node.replies.iter().any(|r| r.id == 21 && !r.passes_check));
        assert!(!node.replies.iter().any(|r| r.id == 20));

        // Take aperture clue (id 10 -> index 0) -> confirms principle, still blocked at INT 15/16.
        let ap_idx = node.replies.iter().position(|r| r.id == 10).unwrap();
        let ap_acts = state.select_reply(ap_idx, &stats, Some(&mut runner));
        assert!(ap_acts.iter().any(|a| matches!(a, GolemNarrativeAction::AwardNarrativeRewards { xp: XP_GOLEM_APERTURE_CLUE, .. })));

        let node_ap = state.current_node(&stats).unwrap();
        assert!(!node_ap.replies.iter().any(|r| r.id == 20), "INT 15 must never expose Force Sight unlock");
        let near_idx = node_ap.replies.iter().position(|r| r.id == 21).unwrap();
        let _ = state.select_reply(near_idx, &stats, Some(&mut runner)); // -> NearMiss closing
        let fin = state.select_reply(0, &stats, Some(&mut runner));
        assert!(fin.iter().any(|a| matches!(a, GolemNarrativeAction::ResumeTankBoss { early_force_sight_unlocked: false, .. })));
        assert!(!has_force_sight(&runner));
        assert_eq!(get_global(&runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT), 0);
        assert_eq!(get_global(&runner, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_LOCKED);
    }

    #[test]
    fn int_16_via_gear_or_epiphanies_unlocks_early_force_sight_and_kreia_meditation() {
        // Start with base INT 14 -> add a +2 INT neural implant effect (simulating gear/Force Valor) -> effective INT 16!
        let mut runner = test_runner_with_exile(14, 78, true, "232tel");
        {
            let area = runner.server.area.as_mut().unwrap();
            let Thing::Creature(c) = area.objects.get_mut(&ObjectId(100)).unwrap() else {
                panic!("pc");
            };
            let mut ge = GameEffect::new(1, 0);
            ge.kind = EFFECT_ABILITY_INCREASE;
            ge.ints = Some(vec![NW_ABILITY_INT, 2]);
            c.data.effects.push(Effect::of(ge));
        }

        let stats = ExileNarrativeStats::from_runner(&runner);
        assert_eq!(stats.base_int, 14);
        assert_eq!(stats.effective_int, 16, "effective INT must include gear/implant/buff bonuses");
        assert!(stats.passes_early_force_sight());

        let mut state = TelosGolemNarrativeState::new();
        advance_to_vision_beat(&mut state, &stats, Some(&mut runner));

        // First take aperture clue (id 10), then take `[Intelligence 16]` breakthrough (id 20)!
        let n0 = state.current_node(&stats).unwrap();
        let ap_idx = n0.replies.iter().position(|r| r.id == 10).unwrap();
        let _ = state.select_reply(ap_idx, &stats, Some(&mut runner));

        let n1 = state.current_node(&stats).unwrap();
        let fs_idx = n1.replies.iter().position(|r| r.id == 20 && r.passes_check).unwrap();
        let fs_acts = state.select_reply(fs_idx, &stats, Some(&mut runner));

        assert!(fs_acts.iter().any(|a| matches!(
            a,
            GolemNarrativeAction::GrantForcePower {
                sim_id: 100,
                power_id: FORCE_POWER_FORCE_SIGHT
            }
        )));
        assert!(has_force_sight(&runner), "Exile must now possess SPELL_FORCE_SIGHT (176)");
        assert_eq!(get_global(&runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT), 1);
        assert_eq!(get_global(&runner, GLOBAL_FORCE_SIGHT), 1);
        assert_eq!(get_global(&runner, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_AVAILABLE);

        // Breakthrough beat clears static flicker almost to zero, then closing resumes combat cleanly.
        assert!(state.vision_state().active && state.vision_state().static_flicker < 0.1);
        let resume_acts = state.select_reply(0, &stats, Some(&mut runner));
        assert!(!state.vision_state().active);
        assert!(resume_acts.iter().any(|a| matches!(
            a,
            GolemNarrativeAction::ResumeTankBoss {
                sim_id: 777,
                early_force_sight_unlocked: true
            }
        )));
    }

    #[test]
    fn unhydrated_equipped_item_int_bonus_counts_toward_int_16() {
        let mut runner = test_runner_with_exile(14, 50, true, "232tel");
        {
            let area = runner.server.area.as_mut().unwrap();
            let Thing::Creature(c) = area.objects.get_mut(&ObjectId(100)).unwrap() else {
                panic!("pc");
            };
            let mut implant = Item::new(ObjectId(500));
            implant.properties[0].push(ItemProperty {
                kind: ITEM_PROP_ABILITY_BONUS,
                subtype: NW_ABILITY_INT as u16,
                cost_table: 1,
                cost_value: 2,
                param1: 0xff,
                param1_value: 0,
                chance: 100,
                useable: 1,
                uses_per_day: 0xff,
                upgrade_type: 0xff,
                prop_upgrade: 0xff,
            });
            c.data.equipment.push((0x200, implant));
        }
        let stats = ExileNarrativeStats::from_runner(&runner);
        assert_eq!(stats.effective_int, 16);
        assert!(stats.passes_early_force_sight());
    }

    #[test]
    fn telos_int_epiphanies_raise_int_14_to_16_and_enforce_fair_cap() {
        let mut runner = test_runner_with_exile(14, 50, true, "231tel");

        // Interactive dismissal without analytical deduction must NOT grant +1 INT!
        let mut low_tech_stats = ExileNarrativeStats::from_runner(&runner);
        low_tech_stats.computer_use = 2;
        low_tech_stats.repair = 2;
        low_tech_stats.awareness = 2;
        let mut dlg_state = TelosGolemNarrativeState::new();
        let _ = dlg_state.start_telos_epiphany(EpiphanySource::SurfaceHarmonicArrays);
        let dismiss_acts = dlg_state.select_reply(1, &low_tech_stats, Some(&mut runner));
        assert!(!dlg_state.is_active());
        assert!(dismiss_acts.iter().all(|a| !matches!(a, GolemNarrativeAction::GrantPermanentInt { .. })));
        assert!(!is_epiphany_claimed(&runner, EpiphanySource::SurfaceHarmonicArrays));
        assert_eq!(runner.creature_of(100).unwrap().data.stats.abilities[GFF_ABILITY_INT], 14);

        // Source 1: Surface Harmonic Arrays -> INT 14 -> 15 (`abilities[2]` + `ability_modifiers[3]`).
        let r1 = claim_telos_int_epiphany(&mut runner, EpiphanySource::SurfaceHarmonicArrays);
        assert_eq!(
            r1,
            EpiphanyGrantResult::PermanentIntGranted {
                new_base_int: 15,
                total_epiphany_int: 1,
                xp_awarded: XP_EPIPHANY_SURFACE,
            }
        );
        // Re-claiming Source 1 is strictly idempotent!
        assert_eq!(
            claim_telos_int_epiphany(&mut runner, EpiphanySource::SurfaceHarmonicArrays),
            EpiphanyGrantResult::AlreadyClaimed
        );

        // Source 2: Military Base Anomaly Logs -> INT 15 -> 16 (modifier +2 -> +3)!
        let r2 = claim_telos_int_epiphany(&mut runner, EpiphanySource::MilitaryBaseAnomalyLogs);
        assert_eq!(
            r2,
            EpiphanyGrantResult::PermanentIntGranted {
                new_base_int: 16,
                total_epiphany_int: 2,
                xp_awarded: XP_EPIPHANY_BASE,
            }
        );
        let c = runner.creature_of(100).unwrap();
        assert_eq!(c.data.stats.abilities[GFF_ABILITY_INT], 16);
        assert_eq!(c.data.stats.rules.ability_modifiers[NW_ABILITY_INT as usize], 3);
        let stats = ExileNarrativeStats::from_runner(&runner);
        assert!(stats.passes_early_force_sight());
        assert!(stats.anomaly_logs_decoded);

        // Source 3: Kreia Dialectic of Scars -> hits hard fair cap (`+2`), awards XP + Kreia Influence, NOT +3 INT!
        let r3 = claim_telos_int_epiphany(&mut runner, EpiphanySource::KreiaDialecticOfScars);
        assert_eq!(
            r3,
            EpiphanyGrantResult::CapReachedXpOnly {
                total_epiphany_int: MAX_TELOS_INT_EPIPHANIES,
                xp_awarded: XP_EPIPHANY_CAP_INSIGHT,
            }
        );
        assert_eq!(runner.creature_of(100).unwrap().data.stats.abilities[GFF_ABILITY_INT], 16);
        assert_eq!(telos_epiphany_int_count(&runner), MAX_TELOS_INT_EPIPHANIES);
        assert_eq!(
            tsl_sim::party_world::get_influence_value(&runner, NPC_KREIA),
            54,
            "Kreia dialectic awards +4 influence via PR_KREIA_INF_ABS"
        );
    }

    #[test]
    fn post_defeat_kreia_confrontation_variants_and_one_time_outside_ebon_hawk_meditation() {
        // --- Variant A: Early Force Sight Unlocked (`INT 16`) ---
        let mut runner = test_runner_with_exile(16, 45, true, "232tel");
        let stats = ExileNarrativeStats::from_runner(&runner);
        let mut state = TelosGolemNarrativeState::new();
        advance_to_vision_beat(&mut state, &stats, Some(&mut runner));
        let n = state.current_node(&stats).unwrap();
        let fs_idx = n.replies.iter().position(|r| r.id == 20).unwrap();
        let _ = state.select_reply(fs_idx, &stats, Some(&mut runner));
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // Resume combat

        // Boss dies -> triggers Variant A Kreia confrontation!
        let post = state.on_tank_boss_defeated(777, Vec3::new(68.0, 90.0, 6.8), true, &stats, Some(&mut runner));
        assert!(!post.is_empty());
        assert!(!state.blocks_shuttle_transition());
        assert_eq!(state.active_kind(), Some(GolemDialogueKind::KreiaPostDefeat));

        // Cross-examine ALL 3 Torment-style philosophical branches (`10`, `11`, `12`) before deferring meditation!
        for target_id in [10u16, 11, 12] {
            let cur = state.current_node(&stats).unwrap();
            let idx = cur.replies.iter().position(|r| r.id == target_id).expect("branch present");
            let _ = state.select_reply(idx, &stats, Some(&mut runner));
        }
        let clues = get_global(&runner, GLOBAL_GOLEM_CLUES);
        assert_ne!(clues & CLUE_CAUGHT_KREIA_HOARDING, 0);
        assert_ne!(clues & CLUE_FORCE_WOUND_THESIS, 0);
        assert_ne!(clues & CLUE_CONFLICT_DIALECTIC, 0);

        // Exit confrontation (defer meditation to outside-Ebon-Hawk dialogue option).
        let cur = state.current_node(&stats).unwrap();
        let exit_idx = cur.replies.iter().position(|r| r.id == 30).unwrap();
        let end_acts = state.select_reply(exit_idx, &stats, Some(&mut runner));
        assert!(end_acts.iter().any(|a| matches!(a, GolemNarrativeAction::EndDialogue { kind: GolemDialogueKind::KreiaPostDefeat })));
        assert!(!state.is_active());

        // Outside-Ebon-Hawk gating: FORBIDDEN on `003ebo`, ALLOWED on `232tel` / `261tel` / `301nar`!
        assert!(!state.can_offer_kreia_outside_meditation("003ebo", Some(&runner)));
        assert!(state.can_offer_kreia_outside_meditation("232tel", Some(&runner)));
        assert!(state.can_offer_kreia_outside_meditation("261tel", Some(&runner)));

        // Start & complete the ONE-TIME outside-Ebon-Hawk meditation!
        let med_start = state.start_kreia_outside_meditation(&stats, Some(&runner));
        assert!(!med_start.is_empty());
        assert!(state.vision_state().active);
        assert_eq!(state.vision_state().static_flicker, 0.0, "Kreia meditation has zero machine static");
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // -> Currents
        let _ = state.select_reply(0, &stats, Some(&mut runner)); // -> KreiaGuard
        let med_end = state.select_reply(0, &stats, Some(&mut runner));
        assert!(!state.vision_state().active);
        assert!(med_end.iter().any(|a| matches!(a, GolemNarrativeAction::EndDialogue { kind: GolemDialogueKind::KreiaOutsideMeditation })));
        assert_eq!(get_global(&runner, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_COMPLETED);
        assert_eq!(get_global(&runner, GLOBAL_KREIA_SIGHT), 1, "advances 000_Kreia_Sight cleanly to 1");

        // Strictly ONE-TIME: never offered again after completion!
        assert!(!state.can_offer_kreia_outside_meditation("232tel", Some(&runner)));
        assert!(state.start_kreia_outside_meditation(&stats, Some(&runner)).is_empty());

        // --- Variant B: Standard Awakening (no early Force Sight) + Kreia NOT in active party (Force Bond!) ---
        let mut runner_b = test_runner_with_exile(12, 50, false, "232tel");
        let stats_b = ExileNarrativeStats::from_runner(&runner_b);
        assert!(!stats_b.kreia_in_active_party);
        let mut state_b = TelosGolemNarrativeState::new();
        let _ = state_b.on_tank_boss_defeated(778, Vec3::ZERO, true, &stats_b, Some(&mut runner_b));
        let nb = state_b.current_node(&stats_b).unwrap();
        assert_eq!(nb.speaker, "Kreia (Force Bond)");
        assert_eq!(nb.video_effect_row, Some(VIDEO_EFFECT_CLAIRVOYANCE));
        let defl_idx = nb.replies.iter().position(|r| r.id == 1).unwrap();
        let _ = state_b.select_reply(defl_idx, &stats_b, Some(&mut runner_b));
        let _ = state_b.select_reply(0, &stats_b, Some(&mut runner_b));
        assert!(!state_b.is_active());
        assert_eq!(get_global(&runner_b, GLOBAL_GOLEM_STATE), GOLEM_STATE_CONFRONTATION_DONE);

        // --- Variant C: Fast-Kill (bypassed 75% cutscene) -> graceful residue beat, zero softlock ---
        let mut runner_c = test_runner_with_exile(10, 20, true, "232tel");
        let stats_c = ExileNarrativeStats::from_runner(&runner_c);
        let mut state_c = TelosGolemNarrativeState::new();
        let _ = state_c.on_tank_boss_defeated(779, Vec3::ZERO, false, &stats_c, Some(&mut runner_c));
        assert!(state_c.is_active());
        let _ = state_c.select_reply(0, &stats_c, Some(&mut runner_c));
        assert!(!state_c.is_active());
        assert_eq!(get_global(&runner_c, GLOBAL_GOLEM_STATE), GOLEM_STATE_CONFRONTATION_DONE);
    }

    #[test]
    fn emergency_abort_always_cleans_vision_and_resumes_tank_boss_without_softlock() {
        let mut runner = test_runner_with_exile(16, 50, true, "232tel");
        let stats = ExileNarrativeStats::from_runner(&runner);
        let mut state = TelosGolemNarrativeState::new();
        advance_to_vision_beat(&mut state, &stats, Some(&mut runner));
        assert!(state.vision_state().active && state.vision_state().pov_camera_active);

        let abort = state.abort_active_dialogue(Some(&mut runner));
        assert!(!state.is_active());
        assert!(!state.vision_state().active);
        assert!(state.vision_state().pov_camera().is_none());
        assert!(abort.iter().any(|a| matches!(a, GolemNarrativeAction::ResumeTankBoss { sim_id: 777, .. })));
        assert!(!state.blocks_shuttle_transition());
    }

    #[test]
    fn all_native_dlgs_journal_and_prose_are_strict_ascii_valid_and_spoiler_free() {
        let stats = ExileNarrativeStats {
            effective_int: 16,
            base_int: 16,
            effective_wis: 14,
            awareness: 12,
            repair: 12,
            treat_injury: 10,
            anomaly_logs_decoded: true,
            kreia_in_active_party: true,
            ..Default::default()
        };

        let dlgs = [
            build_golem_cutscene_dlg(&stats),
            build_kreia_confrontation_dlg(&stats, true, true),
            build_kreia_confrontation_dlg(&stats, false, true),
            build_kreia_confrontation_dlg(&stats, false, false),
            build_kreia_meditation_dlg(&stats),
            build_epiphany_dlg(EpiphanySource::SurfaceHarmonicArrays, &stats),
            build_epiphany_dlg(EpiphanySource::MilitaryBaseAnomalyLogs, &stats),
            build_epiphany_dlg(EpiphanySource::KreiaDialecticOfScars, &stats),
        ];

        // Forbidden cliches & late-game spoilers checked across EVERY authored line!
        let forbidden = [
            "beep",
            "boop",
            "does not compute",
            "hk factory",
            "factory sublevel",
            "visas marr",
            "darth nihilus",
            "darth traya",
            "meatbag",
            "g0-t0",
        ];

        for dlg in &dlgs {
            assert!(dlg.ok);
            assert!(!dlg.entries.is_empty());
            assert!(!dlg.starting.is_empty());
            for node in dlg.entries.iter().chain(dlg.replies.iter()) {
                let bytes = &node.text.as_ref().expect("node text").strings[0].1;
                let text = std::str::from_utf8(bytes).expect("utf8");
                assert!(text.is_ascii(), "KOTOR II bitmap fonts require pure ASCII: {text}");
                assert!(
                    !text.contains('*'),
                    "KOTOR II dialogue prose must not contain raw Markdown asterisks: {text}"
                );
                let lower = text.to_ascii_lowercase();
                for bad in forbidden {
                    assert!(!lower.contains(bad), "forbidden cliche/spoiler '{bad}' in: {text}");
                }
            }
        }

        // Verify Force-Sight video effects are wired onto the vision & meditation entries.
        assert!(dlgs[0].entries.iter().any(|e| e.camera.video_effect == VIDEO_EFFECT_FORCESIGHT));
        assert!(dlgs[0].entries.iter().any(|e| e.camera.video_effect == VIDEO_EFFECT_KRIEA_FREELOOK));
        assert!(dlgs[4].entries.iter().all(|e| e.camera.video_effect == VIDEO_EFFECT_KRIEA_FREELOOK));

        // Verify Journal entries are ASCII, non-empty, and spoiler-free.
        for s in [10, 20, 25, 30, 40, 50] {
            let (title, body, _done, planet) = custom_journal_entry(JRL_TELOS_GOLEM, s).unwrap();
            assert_eq!(planet, PLANET_TELOS);
            assert!(title.is_ascii() && body.is_ascii());
            let lower = body.to_ascii_lowercase();
            for bad in forbidden {
                assert!(!lower.contains(bad), "forbidden cliche/spoiler '{bad}' in journal {s}");
            }
        }
    }

    #[test]
    fn brutal_dark_side_and_purple_conviction_options_emit_authentic_alignment_events() {
        // 1. Brutal Dark Side path in 75% Golem cutscene + Kreia post-defeat emits Dark Side shift & event 5.
        let mut runner_ds = test_runner_with_exile(12, 30, true, "232tel");
        let stats_ds = ExileNarrativeStats::from_runner(&runner_ds);
        let mut state_ds = TelosGolemNarrativeState::new();
        let _ = state_ds.on_tank_boss_cutscene_trigger(
            801,
            Vec3::ZERO,
            0.0,
            0.75,
            TANK_DROID_CAMERAHOOK_LOCAL,
            Vec3::new(0.0, 6.0, 0.0),
            Some(&mut runner_ds),
        );
        // Pick brutal Dark Side reply on GolemPause (id 3)
        let p_node = state_ds.current_node(&stats_ds).unwrap();
        let ds_pause_idx = p_node.replies.iter().position(|r| r.id == 3 && r.kind == ReplyKind::DarkSide).unwrap();
        let _ = state_ds.select_reply(ds_pause_idx, &stats_ds, Some(&mut runner_ds));
        let _ = state_ds.select_reply(0, &stats_ds, Some(&mut runner_ds)); // -> Honor
        let _ = state_ds.select_reply(0, &stats_ds, Some(&mut runner_ds)); // -> VisionLens
        let v_node = state_ds.current_node(&stats_ds).unwrap();
        let ds_vis_idx = v_node.replies.iter().position(|r| r.id == 32 && r.kind == ReplyKind::DarkSide).unwrap();
        let _ = state_ds.select_reply(ds_vis_idx, &stats_ds, Some(&mut runner_ds));
        let _ = state_ds.select_reply(0, &stats_ds, Some(&mut runner_ds)); // -> Resume

        assert_eq!(runner_ds.creature_of(100).unwrap().data.stats.good_evil, 21, "30 - 4 - 5 = 21 Dark Side");
        assert!(
            runner_ds.server.summary_events.iter().any(|&(k, _)| k == SUMMARY_EVENT_DARK_SIDE),
            "Dark Side replies must queue SUMMARY_EVENT_DARK_SIDE (5) for Red icon toast"
        );

        // Post-defeat Standard Kreia brutal Dark Side reply (id 4) -> shifts further Dark!
        let _ = state_ds.on_tank_boss_defeated(801, Vec3::ZERO, true, &stats_ds, Some(&mut runner_ds));
        let k_node = state_ds.current_node(&stats_ds).unwrap();
        let ds_k_idx = k_node.replies.iter().position(|r| r.id == 4 && r.kind == ReplyKind::DarkSide).unwrap();
        let _ = state_ds.select_reply(ds_k_idx, &stats_ds, Some(&mut runner_ds));
        assert_eq!(runner_ds.creature_of(100).unwrap().data.stats.good_evil, 16, "21 - 5 = 16 Dark Side");
        let _ = state_ds.select_reply(0, &stats_ds, Some(&mut runner_ds));
        assert!(!state_ds.is_active());

        // 2. Fierce Purple Conviction path in 75% Golem cutscene + Kreia Early Force Sight confrontation
        //    awards PR_UNDIVIDED_PTS + SUMMARY_EVENT_UNDIVIDED (6) with ZERO LS/DS meter tilt!
        let mut runner_pu = test_runner_with_exile(16, 50, true, "232tel");
        let stats_pu = ExileNarrativeStats::from_runner(&runner_pu);
        let mut state_pu = TelosGolemNarrativeState::new();
        let _ = state_pu.on_tank_boss_cutscene_trigger(
            802,
            Vec3::ZERO,
            0.0,
            0.75,
            TANK_DROID_CAMERAHOOK_LOCAL,
            Vec3::new(0.0, 6.0, 0.0),
            Some(&mut runner_pu),
        );
        // Pick Purple Conviction on GolemPause (id 4)
        let p_pu = state_pu.current_node(&stats_pu).unwrap();
        let pu_idx = p_pu.replies.iter().position(|r| r.id == 4 && r.kind == ReplyKind::PurpleConviction).unwrap();
        let _ = state_pu.select_reply(pu_idx, &stats_pu, Some(&mut runner_pu));
        let _ = state_pu.select_reply(0, &stats_pu, Some(&mut runner_pu)); // -> Honor
        let _ = state_pu.select_reply(0, &stats_pu, Some(&mut runner_pu)); // -> VisionLens
        let v_pu = state_pu.current_node(&stats_pu).unwrap();
        let fs_idx = v_pu.replies.iter().position(|r| r.id == 20).unwrap();
        let _ = state_pu.select_reply(fs_idx, &stats_pu, Some(&mut runner_pu)); // -> Breakthrough
        let b_pu = state_pu.current_node(&stats_pu).unwrap();
        let pu_b_idx = b_pu.replies.iter().position(|r| r.id == 2 && r.kind == ReplyKind::PurpleConviction).unwrap();
        let _ = state_pu.select_reply(pu_b_idx, &stats_pu, Some(&mut runner_pu)); // -> Resume

        // Post-defeat Early Force Sight Kreia Purple Verdict (id 14) + Brutal Dark test check
        let _ = state_pu.on_tank_boss_defeated(802, Vec3::ZERO, true, &stats_pu, Some(&mut runner_pu));
        let k_pu = state_pu.current_node(&stats_pu).unwrap();
        let pu_k_idx = k_pu.replies.iter().position(|r| r.id == 14 && r.kind == ReplyKind::PurpleConviction).unwrap();
        let _ = state_pu.select_reply(pu_k_idx, &stats_pu, Some(&mut runner_pu));
        let exit_idx = state_pu.current_node(&stats_pu).unwrap().replies.iter().position(|r| r.id == 30).unwrap();
        let _ = state_pu.select_reply(exit_idx, &stats_pu, Some(&mut runner_pu));

        assert_eq!(runner_pu.creature_of(100).unwrap().data.stats.good_evil, 50, "Purple choices keep 0..100 LS/DS strictly balanced");
        assert_eq!(get_global(&runner_pu, GLOBAL_UNDIVIDED_PTS), 6, "2 + 2 + 2 = 6 Purple/Undivided points");
        assert!(
            runner_pu
                .server
                .summary_events
                .iter()
                .any(|&(k, _)| k == tsl_sim::disturbances::SUMMARY_EVENT_UNDIVIDED),
            "Purple choices must queue SUMMARY_EVENT_UNDIVIDED (6) for Purple icon toast"
        );
    }

    fn res_name(raw: &[u8; 16]) -> String {
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        String::from_utf8_lossy(&raw[..end]).into_owned()
    }

    #[test]
    fn escape_key_on_golem75_grants_zero_early_force_sight_even_at_int_16() {
        let mut runner = test_runner_with_exile(16, 65, true, "232tel");
        let stats = ExileNarrativeStats::from_runner(&runner);
        assert!(stats.passes_early_force_sight());
        let dlg = build_golem_cutscene_dlg(&stats);

        let mut state = TelosGolemNarrativeState::new();
        let _ = state.on_tank_boss_cutscene_trigger(
            901,
            Vec3::new(68.0, 90.0, 6.8),
            0.0,
            0.75,
            TANK_DROID_CAMERAHOOK_LOCAL,
            Vec3::new(68.0, 96.0, 6.8),
            Some(&mut runner),
        );

        // Player enters E0 (`pr_glm_start`) and immediately presses Escape!
        let e0_script = res_name(&dlg.entries[0].script);
        assert_eq!(e0_script, SCRIPT_A_GLM_START);
        assert!(run_golem_dialogue_script(&mut runner, &e0_script));

        let earned = state.finalize_golem_cutscene_exit(&mut runner);
        assert!(!earned, "Pressing Escape MUST NOT grant Early Force Sight");
        assert_eq!(get_global(&runner, GLOBAL_GOLEM_EARLY_FORCE_SIGHT), 0);
        assert_eq!(get_global(&runner, GLOBAL_FORCE_SIGHT), 0);
        assert_eq!(get_global(&runner, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_LOCKED);
        assert!(!has_force_sight(&runner));
        assert_eq!(get_global(&runner, GLOBAL_GOLEM_STATE), GOLEM_STATE_HONOR_COMBAT);
        assert!(!state.vision_state().active);
        assert!(!state.is_active());
    }

    #[test]
    fn int_16_breakthrough_script_grants_early_force_sight_and_blocks_int_15() {
        // 1. INT 15 exile: conditional `pr_glm_c_i16` is FALSE and even calling `pr_glm_fsight`
        //    directly refuses to grant Force Sight!
        let mut runner15 = test_runner_with_exile(15, 50, true, "232tel");
        assert_eq!(run_golem_dialogue_script_vm(&mut runner15, SCRIPT_C_GLM_INT16), Some(Some(0)));
        assert!(!run_golem_dialogue_script(&mut runner15, SCRIPT_C_GLM_INT16));
        assert!(run_golem_dialogue_script(&mut runner15, SCRIPT_C_GLM_NEARMISS));
        assert!(run_golem_dialogue_script(&mut runner15, SCRIPT_A_GLM_FORCE_SIGHT));
        assert_eq!(get_global(&runner15, GLOBAL_GOLEM_EARLY_FORCE_SIGHT), 0);
        assert!(!has_force_sight(&runner15));

        // 2. INT 16 exile: clicking the actual `[Intelligence 16]` reply in `pr_tel_golem75`
        //    executes `pr_glm_fsight` -> unlocks Force Sight, journal 25, +500 XP idempotently!
        let mut runner16 = test_runner_with_exile(16, 75, true, "232tel");
        let stats16 = ExileNarrativeStats::from_runner(&runner16);
        let dlg = build_golem_cutscene_dlg(&stats16);
        assert_eq!(run_golem_dialogue_script_vm(&mut runner16, SCRIPT_C_GLM_INT16), Some(Some(1)));
        assert!(!run_golem_dialogue_script(&mut runner16, SCRIPT_C_GLM_NEARMISS));

        // Locate the `[Intelligence 16]` reply on E3 (VisionLens) and assert its conditional + action.
        let fs_link = dlg.entries[3]
            .links
            .iter()
            .find(|l| res_name(&l.active) == SCRIPT_C_GLM_INT16)
            .expect("E3 must link INT 16 reply via pr_glm_c_i16");
        let fs_reply = &dlg.replies[fs_link.index as usize];
        assert_eq!(res_name(&fs_reply.script), SCRIPT_A_GLM_FORCE_SIGHT);
        assert_eq!(fs_reply.links[0].index, 5, "INT 16 reply must route to E5 Breakthrough");

        let xp_before = runner16.creature_of(100).unwrap().data.stats.experience;
        assert!(run_golem_dialogue_script(&mut runner16, &res_name(&fs_reply.script)));
        assert_eq!(get_global(&runner16, GLOBAL_GOLEM_EARLY_FORCE_SIGHT), 1);
        assert_eq!(get_global(&runner16, GLOBAL_FORCE_SIGHT), 1);
        assert_eq!(get_global(&runner16, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_AVAILABLE);
        assert!(has_force_sight(&runner16));
        assert_eq!(
            runner16.creature_of(100).unwrap().data.stats.experience,
            xp_before + XP_GOLEM_EARLY_FORCE_SIGHT as u32
        );
        let plot_exo = Some(JRL_TELOS_GOLEM.as_bytes().to_vec());
        assert_eq!(runner16.server.party.journal.state_of(&plot_exo), 25);

        // Idempotent re-execution must never double-award XP!
        assert!(run_golem_dialogue_script(&mut runner16, SCRIPT_A_GLM_FORCE_SIGHT));
        assert_eq!(
            runner16.creature_of(100).unwrap().data.stats.experience,
            xp_before + XP_GOLEM_EARLY_FORCE_SIGHT as u32
        );

        let mut state = TelosGolemNarrativeState::new();
        assert!(state.finalize_golem_cutscene_exit(&mut runner16));
    }

    #[test]
    fn kreia_confrontation_meditation_and_epiphany_dlgs_execute_via_real_nwscripts() {
        // 1. Register all 6 native `.dlg`s and verify every non-empty script/conditional dispatches!
        let mut runner = test_runner_with_exile(14, 50, true, "231tel");
        register_all_golem_narrative_dlgs(&mut runner);

        // Epiphany 1 (`pr_tel_epi1`): Escape / Leave reply has empty script -> 0 INT granted.
        let stats14 = ExileNarrativeStats::from_runner(&runner);
        let epi1 = build_epiphany_dlg(EpiphanySource::SurfaceHarmonicArrays, &stats14);
        assert!(epi1.replies.iter().any(|r| r.links.is_empty() && res_name(&r.script).is_empty()));
        assert_eq!(runner.creature_of(100).unwrap().data.stats.abilities[GFF_ABILITY_INT], 14);

        // Execute analytical replies on `pr_tel_epi1` (`pr_epi_surf`), `pr_tel_epi2` (`pr_epi_base`),
        // and `pr_tel_epi3` (`pr_epi_kreia`) -> INT 14 -> 15 -> 16 (capped at +2 permanent INT!).
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_EPI_SURFACE));
        assert_eq!(runner.creature_of(100).unwrap().data.stats.abilities[GFF_ABILITY_INT], 15);
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_EPI_BASE));
        assert_eq!(runner.creature_of(100).unwrap().data.stats.abilities[GFF_ABILITY_INT], 16);
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_EPI_KREIA));
        assert_eq!(runner.creature_of(100).unwrap().data.stats.abilities[GFF_ABILITY_INT], 16);
        assert_eq!(telos_epiphany_int_count(&runner), MAX_TELOS_INT_EPIPHANIES);

        // 2. Unlock Early Force Sight at INT 16 in `232tel`, then execute all 5 Kreia post-defeat
        //    cross-examination scripts (`pr_tel_kreia_g`) + verify conditionals flip false once visited!
        runner.server.module.name = "232tel".to_string();
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_GLM_FORCE_SIGHT));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_HOARDING));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_HOARDING));
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_HOARDING));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_WOUND));
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_WOUND));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_CONFLICT));
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_CONFLICT));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_BRUTAL));
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_BRUTAL));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_PURPLE));
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_PURPLE));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_END_EARLY));

        let plot_exo = Some(JRL_TELOS_GOLEM.as_bytes().to_vec());
        assert_eq!(runner.server.party.journal.state_of(&plot_exo), 40);

        // 3. Outside-Ebon-Hawk meditation (`pr_tel_kreia_m`): blocked on `003ebo`, allowed on `232tel`,
        //    transitions `PR_KREIA_EXT_FSIGHT: 1 -> 2` and `000_Kreia_Sight: 0 -> 1` strictly once!
        runner.server.module.name = "003ebo".to_string();
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_MEDITATION));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_MED_COMPLETE));
        assert_eq!(get_global(&runner, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_AVAILABLE);
        assert_eq!(get_global(&runner, GLOBAL_KREIA_SIGHT), 0);

        runner.server.module.name = "232tel".to_string();
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_MEDITATION));
        assert!(run_golem_dialogue_script(&mut runner, SCRIPT_A_KR_MED_COMPLETE));
        assert_eq!(get_global(&runner, GLOBAL_KREIA_OUTSIDE_FSIGHT), KREIA_EXT_COMPLETED);
        assert_eq!(get_global(&runner, GLOBAL_KREIA_SIGHT), 1);
        assert_eq!(runner.server.party.journal.state_of(&plot_exo), 50);
        assert!(!run_golem_dialogue_script(&mut runner, SCRIPT_C_KR_MEDITATION));

        // Unknown script returns `None` from VM dispatcher.
        assert_eq!(run_golem_dialogue_script_vm(&mut runner, "k_unrelated_script"), None);
    }

    #[test]
    fn wave4d_vo_resrefs_pr_tel_vo_glm01_through_06_are_wired_on_golem75_entries() {
        let stats = ExileNarrativeStats {
            effective_int: 16,
            base_int: 16,
            awareness: 12,
            ..Default::default()
        };
        let dlg = build_golem_cutscene_dlg(&stats);

        let expected: [(usize, &str); 6] = [
            (0, VO_GOLEM_PAUSE),
            (1, VO_GOLEM_ORIGIN),
            (2, VO_GOLEM_HONOR),
            (3, VO_GOLEM_VISION),
            (5, VO_GOLEM_BREAKTHROUGH),
            (6, VO_GOLEM_CLOSING_HONOR),
        ];
        for (entry_idx, want_vo) in expected {
            let node = &dlg.entries[entry_idx];
            assert_eq!(res_name(&node.sound), want_vo, "E{entry_idx} must carry {want_vo}");
            assert_eq!(node.no_vo, 0, "E{entry_idx} with VO must set no_vo = 0");
            assert_eq!(node.sound_exists, 1, "E{entry_idx} with VO must set sound_exists = 1");
            assert_eq!(node.wait_flags, 2, "E{entry_idx} with VO must set wait_flags = 2");
        }
        // Optional non-VO entries keep no_vo = 1 and sound_exists = 0 cleanly.
        for non_vo_idx in [4usize, 7, 8, 9] {
            let node = &dlg.entries[non_vo_idx];
            assert!(res_name(&node.sound).is_empty());
            assert_eq!(node.no_vo, 1);
            assert_eq!(node.sound_exists, 0);
        }

        // Verify every script referenced anywhere in all 6 DLGs is owned by `run_golem_dialogue_script_vm`.
        let mut runner = test_runner_with_exile(16, 50, true, "232tel");
        let all_dlgs = [
            dlg,
            build_kreia_confrontation_dlg(&stats, true, true),
            build_kreia_confrontation_dlg(&stats, false, true),
            build_kreia_confrontation_dlg(&stats, false, false),
            build_kreia_meditation_dlg(&stats),
            build_epiphany_dlg(EpiphanySource::SurfaceHarmonicArrays, &stats),
            build_epiphany_dlg(EpiphanySource::MilitaryBaseAnomalyLogs, &stats),
            build_epiphany_dlg(EpiphanySource::KreiaDialecticOfScars, &stats),
        ];
        for d in &all_dlgs {
            for link in d.starting.iter() {
                let c = res_name(&link.active);
                if !c.is_empty() {
                    assert!(
                        run_golem_dialogue_script_vm(&mut runner, &c).is_some(),
                        "unhandled starting conditional script: {c}"
                    );
                }
            }
            for node in d.entries.iter().chain(d.replies.iter()) {
                let s = res_name(&node.script);
                if !s.is_empty() {
                    assert!(
                        run_golem_dialogue_script_vm(&mut runner, &s).is_some(),
                        "unhandled node action script: {s}"
                    );
                }
                for link in &node.links {
                    let c = res_name(&link.active);
                    if !c.is_empty() {
                        assert!(
                            run_golem_dialogue_script_vm(&mut runner, &c).is_some(),
                            "unhandled link conditional script: {c}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn placeable_epiphany_dlgs_use_empty_speaker_so_owner_speaks_cleanly() {
        let stats = ExileNarrativeStats {
            effective_int: 16,
            computer_use: 12,
            ..ExileNarrativeStats::default()
        };
        for source in [
            EpiphanySource::SurfaceHarmonicArrays,
            EpiphanySource::MilitaryBaseAnomalyLogs,
        ] {
            let dlg = build_epiphany_dlg(source, &stats);
            assert!(dlg.entries.len() >= 2, "{source:?} must have intro and resolved entries");
            for (idx, entry) in dlg.entries.iter().enumerate() {
                assert!(
                    entry.speaker.is_empty(),
                    "{source:?} entry {idx} must use empty speaker tag so placeable owner speaks cleanly, got {:?}",
                    entry.speaker
                );
            }
        }
        // Kreia dialectic keeps Kreia's real party tag.
        let kreia_dlg = build_epiphany_dlg(EpiphanySource::KreiaDialecticOfScars, &stats);
        for (idx, entry) in kreia_dlg.entries.iter().enumerate() {
            assert_eq!(entry.speaker.as_slice(), b"kreia", "Kreia epiphany entry {idx} must speak as kreia");
        }
    }

    #[test]
    fn source_file_contains_zero_non_ascii_bytes() {
        assert!(
            include_str!("telos_tank_golem_narrative.rs").is_ascii(),
            "telos_tank_golem_narrative.rs must stay 100% pure ASCII"
        );
    }
}
