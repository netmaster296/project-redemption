//! Phase 3 — Variable-Duration Combo / Cancel / Evade State Machine (`CombatComboState`).
//!
//! Brings Jade Empire's split active/recovery (`*` + `*tran`) 40 ms buffered crossfade flow,
//! `animpriority.2da` preemption rules, input buffering (~150 ms), and i-frame evade cancels
//! to Redeemed KOTOR while keeping `CombatAnimMode::Vanilla` 100% untouched.
//!
//! Key guarantees:
//! - **Variable-duration playback**: clips run at their authored `length_s / tempo` — NEVER
//!   clamped or time-stretched to vanilla's hardcoded `1.5 s` round timer in `Redeemed` mode.
//! - **40 ms buffered crossfade**: chaining inside `cc:combo` (or at split-clip active handoff)
//!   skips recovery and crossfades in [`DEFAULT_BUFFER_CROSSFADE_S`] (`0.040 s`).
//! - **Evade cancel & i-frames**: `EvadeLeft` (`rk_evade_l`) and `EvadeRight` (`rk_evade_r`)
//!   cancel immediately out of `Windup` (early cancel window), `cc:dodge`, `Recovery`, or
//!   `Stance`, and drive `is_invulnerable()` directly from `AnimEventToken::EvadeOn` /
//!   `AnimEventToken::EvadeOff` via [`HitCursor`].
//! - **Default 20-clip chains**:
//!   - Unarmed: `rk_jab` -> `rk_cross` -> `rk_elbow` -> `rk_knee` (+ `rk_roundhouse` / `rk_low_sweep`)
//!   - Soresu (`g2r3`): `rk_sor_l1` -> `rk_sor_l2` -> `rk_sor_hvy`
//!   - Juyo (`g2r7`): `rk_juyo_l1` -> `rk_juyo_hvy` -> `rk_juyo_spin`
//!   - Form stances `g2r2`..`g2r7` resolved cleanly via [`crate::stance`].

use crate::CombatAnimMode;
use crate::catalog::{AnimPriority, ClipMeta, ClipMetadataCatalog, ClipTransition, RootMotionSpec};
use crate::event::{CancelKind, DEFAULT_BUFFER_CROSSFADE_S, DEFAULT_RECOVERY_CROSSFADE_S};
use crate::hit_window::{FiredAnimEvent, HitCursor};
use crate::stance::{LightsaberForm, WeaponWield, form_stance_clip_for_mode};

/// Default input buffer window (seconds): inputs pressed within the last 320 ms before a
/// cancel window opens are remembered and fire cleanly so 5-step combos like `X-Y-X-X-Y` flow effortlessly.
pub const DEFAULT_INPUT_BUFFER_S: f32 = 0.320;

/// Smooth C² smootherstep combo-chain crossfade duration (seconds) between non-split Redeemed
/// strike clips — tuned close to Jade Empire's crisp 40 ms split chaining with quintic inertialization.
pub const REDEEMED_COMBO_CROSSFADE_S: f32 = 0.055;

/// Default neutral-to-attack blend-in duration (seconds) for responsive combat openers.
pub const DEFAULT_ATTACK_ENTER_CROSSFADE_S: f32 = 0.095;

/// Cooldown (seconds) enforced after a successful form/style switch to prevent rapid
/// style-switch recovery-cancel exploits.
pub const STYLE_SWITCH_COOLDOWN_S: f32 = 0.55;

/// Armed melee / dual-wield discipline selector (`NonJediDiscipline` mapping) so Critical Strike,
/// Flurry, and Power Attack each showcase distinct authored swordplay choreography.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MeleeDiscipline {
    /// Default Jar'Kai / Saberstaff / Lightsaber Form balance.
    #[default]
    Balanced,
    /// Vanguard Power Attack: heavy sweeping X-sunders & crushing guard-breakers.
    Power,
    /// Skirmisher Flurry: high-tempo continuous Jar'Kai weave & whirlwind finishers.
    Flurry,
    /// Dirty Duelist / Critical Strike: predatory low-stance feints, surgical throat/rib cleaves,
    /// twin-twirl flourishes & Master Critical Strike corkscrew executions (`rk_dw_crit_*`).
    CriticalStrike,
}

/// Weapon-class choreography specialization orthogonal to [`WeaponWield`] so distinct physical
/// weapon geometries (single-ended Force Pike / Wookiee Warblade, compact 1H Stun Baton / Short
/// Blade, heavy 1H Gamorrean Battleaxe) receive purpose-built combat moves without breaking
/// backwards compatibility for existing [`WeaponWield`] callers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MeleeWeaponArchetype {
    /// Default lightsabers, standard 1H swords, dual weapons, and symmetric double-ended weapons
    /// (`Quarter_Staff`, `Double_Bladed_Sword`, `Vibro_Double_Blade`, `Double_Bladed_Lightsaber`).
    #[default]
    Standard,
    /// Asymmetric single-ended polearms (`Force_Pike`, `Wookie_Warblade`) — forward thrusts &
    /// sweeping glaive/halberd cleaves (`rk_pole_*`) instead of symmetric double-ended pinwheels.
    SingleEndedPolearm,
    /// Compact one-handed batons & short blades (`Stun_Baton`, `Short_Sword`, `Vibro_Blade`) —
    /// crisp one-handed strikes (`rk_baton_*`) with zero two-hand pommel IK welding.
    BatonShortBlade,
    /// Heavy top-weighted one-handed axes (`Gammorean_Battleaxe`) — wide hacking cuts & heavy
    /// overhead executioner cleaves (`rk_axe_*`).
    HeavyAxe,
    /// Dual-wield non-lightsaber melee weapons (twin vibroswords, dual vibroblades, dual short
    /// swords, dual stun batons) — bespoke grounded weighted steel choreography (`rk_dwm_*`)
    /// distinct from both vanilla `g4r1`/`g4a*` and Jedi Jar'Kai plasma `rk_dw_*`.
    DualVibroblade,
}

/// Four distinct unarmed martial-arts disciplines mapping all 14 authored unarmed combat clips
/// (`rk_jab`, `rk_cross`, `rk_elbow`, `rk_backfist`, `rk_low_sweep`, `rk_roundhouse`, `rk_knee`,
/// `rk_spin_heel`, `rk_ua_palm`, `rk_ua_teep`, `rk_ua_upper`, `rk_ua_hook`, `rk_ua_sidekick`,
/// `rk_ua_low_punish`) into stylistically distinct move trees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UnarmedStyle {
    /// Crisp Echani boxing combinations (`jab -> cross -> hook -> upper`) with roundhouse/heel finishers.
    #[default]
    EchaniBoxing,
    /// Tight rapid Wing Chun centerline trapping (`palm -> jab -> elbow -> backfist`, stop-kick teeps).
    WingChunCenterline,
    /// Acrobatic sweeping kicks & trips (`low_sweep -> sidekick -> roundhouse -> spin_heel`).
    TempestCapoeira,
    /// Brutal Muay Thai / Teräs Käsi eight-limbs elbows, knees & crushing punishes.
    TerasKasiEightLimbs,
}

impl UnarmedStyle {
    /// All four unarmed martial disciplines in cycling order.
    pub const ALL: [Self; 4] = [
        Self::EchaniBoxing,
        Self::WingChunCenterline,
        Self::TempestCapoeira,
        Self::TerasKasiEightLimbs,
    ];

    /// Human-readable HUD name for this martial discipline.
    #[inline]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::EchaniBoxing => "Echani Boxing",
            Self::WingChunCenterline => "Wing Chun Centerline",
            Self::TempestCapoeira => "Tempest Capoeira",
            Self::TerasKasiEightLimbs => "Teras Kasi Eight Limbs",
        }
    }

    /// Cycles forward to the next unarmed martial discipline.
    #[inline]
    pub fn next(self) -> Self {
        match self {
            Self::EchaniBoxing => Self::WingChunCenterline,
            Self::WingChunCenterline => Self::TempestCapoeira,
            Self::TempestCapoeira => Self::TerasKasiEightLimbs,
            Self::TerasKasiEightLimbs => Self::EchaniBoxing,
        }
    }

    /// Cycles backward to the previous unarmed martial discipline.
    #[inline]
    pub fn prev(self) -> Self {
        match self {
            Self::EchaniBoxing => Self::TerasKasiEightLimbs,
            Self::WingChunCenterline => Self::EchaniBoxing,
            Self::TempestCapoeira => Self::WingChunCenterline,
            Self::TerasKasiEightLimbs => Self::TempestCapoeira,
        }
    }
}

/// Per-form baseline combat tempo multiplier applied cleanly on top of `attack_rate_scale`.
///
/// V4 deliberate weighty cadence (~18–20% calmer than V3 so every form's silhouette and
/// 5-step combos like Makashi `X-Y-X-X-Y` HEART PIERCER read cleanly and land in real duels!):
/// - Shii-Cho (`0.86`): balanced deliberate baseline
/// - Makashi (`0.90`): crisp fencing flicks & lunges
/// - Soresu (`0.82`): measured, tight defensive blade-orbits
/// - Ataru (`0.94`): brisk acrobatic velocity
/// - Shien / Djem So (`0.74`): weighty, earth-shaking, guard-crushing hews
/// - Niman (`0.86`): harmonious moderate cadence
/// - Juyo / Vaapad (`0.98`): ferocious relentless barrage
#[inline]
pub fn form_base_tempo(form: LightsaberForm) -> f32 {
    match form {
        LightsaberForm::ShiiCho => 0.86,
        LightsaberForm::Makashi => 0.90,
        LightsaberForm::Soresu => 0.82,
        LightsaberForm::Ataru => 0.94,
        LightsaberForm::Shien => 0.74,
        LightsaberForm::Niman => 0.86,
        LightsaberForm::Juyo => 0.98,
    }
}

/// Default evade & V4 special punish clip names from the Redeemed combat pack.
pub const EVADE_LEFT_CLIP: &str = "rk_evade_l";
pub const EVADE_RIGHT_CLIP: &str = "rk_evade_r";
pub const EVADE_BACK_CLIP: &str = "rk_evade_b";
pub const EVADE_FWD_CLIP: &str = "rk_evade_fwd";
pub const EVADE_VAULT_CLIP: &str = "rk_evade_vault";
pub const UNARMED_LOW_PUNISH_CLIP: &str = "rk_ua_low_punish";
/// Custom Echo Stagger clip name (`<= 16` lowercase ASCII bytes) shared by Echo Duelist
/// crit stagger and heavy combat/grenade/swoop staggers.
pub const ECHO_STAGGER_CLIP: &str = "rk_echo_stagger";

/// Attack button kind inside a branching fighting-game combo path (`X` = Light, `Y` = Heavy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrikeKind {
    Light,
    Heavy,
}

impl StrikeKind {
    #[inline]
    pub fn token(self) -> &'static str {
        match self {
            Self::Light => "X",
            Self::Heavy => "Y",
        }
    }
}

/// Resolved branching combo move: clip name + human-readable move name for HUD/telemetry.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ResolvedStrike {
    clip: String,
    display_name: &'static str,
}

/// Unarmed light chain from the Redeemed 20-clip combat pack.
pub const DEFAULT_UNARMED_LIGHT_CHAIN: &[&str] = &["rk_jab", "rk_cross", "rk_elbow", "rk_knee"];
/// Unarmed heavy / finisher / sweep options from the Redeemed 20-clip combat pack.
pub const DEFAULT_UNARMED_HEAVY_CHAIN: &[&str] = &["rk_roundhouse", "rk_low_sweep"];
/// Soresu (`g2r3`) lightsaber chain from the Redeemed 20-clip combat pack.
pub const DEFAULT_SORESU_CHAIN: &[&str] = &["rk_sor_l1", "rk_sor_l2", "rk_sor_hvy"];
/// Juyo (`g2r7`) lightsaber chain from the Redeemed 20-clip combat pack.
pub const DEFAULT_JUYO_CHAIN: &[&str] = &["rk_juyo_l1", "rk_juyo_hvy", "rk_juyo_spin"];
/// Jar'Kai dual-wielding light combo chain (`rk_dw_l1..l4`).
pub const DEFAULT_DUAL_WIELD_LIGHT_CHAIN: &[&str] = &["rk_dw_l1", "rk_dw_l2", "rk_dw_l3", "rk_dw_l4"];
/// Jar'Kai dual-wielding heavy & spin finisher chain (`rk_dw_hvy`, `rk_dw_spin`).
pub const DEFAULT_DUAL_WIELD_HEAVY_CHAIN: &[&str] = &["rk_dw_hvy", "rk_dw_spin"];
/// Double-bladed saberstaff / two-handed polearm light combo chain (`rk_st_l1..l4`).
pub const DEFAULT_SABERSTAFF_LIGHT_CHAIN: &[&str] = &["rk_st_l1", "rk_st_l2", "rk_st_l3", "rk_st_l4"];
/// Double-bladed saberstaff / two-handed polearm heavy & spin finisher chain (`rk_st_hvy`, `rk_st_spin`).
pub const DEFAULT_SABERSTAFF_HEAVY_CHAIN: &[&str] = &["rk_st_hvy", "rk_st_spin"];

/// Prioritized guard clip candidates for a given [`WeaponWield`] (with graceful fallback to
/// single-blade / vanilla guard poses when a clip is absent from the loaded pack).
#[inline]
pub fn guard_clip_candidates(wield: WeaponWield) -> &'static [&'static str] {
    match wield {
        WeaponWield::DualWield => &["rk_dw_guard", "rk_ls_guard", "g4r1"],
        WeaponWield::TwoHand => &["rk_st_guard", "rk_ls_guard", "g3r1"],
        WeaponWield::Unarmed | WeaponWield::UnarmedStyle => &["rk_ua_guard", "rk_stance_unarmed", "g8r1"],
        WeaponWield::OneHand => &["rk_ls_guard", "g2r3", "g2r1"],
    }
}

/// Prioritized combat-run locomotion clip candidates for a given [`WeaponWield`].
#[inline]
pub fn run_clip_candidates(wield: WeaponWield) -> &'static [&'static str] {
    match wield {
        WeaponWield::DualWield => &["rk_dw_run", "rk_run_saber", "runds", "run", "crun"],
        WeaponWield::TwoHand => &["rk_st_run", "rk_run_saber", "runst", "run", "crun"],
        WeaponWield::Unarmed | WeaponWield::UnarmedStyle => &["rk_run_unarmed", "run", "crun"],
        WeaponWield::OneHand => &["rk_run_saber", "runss", "run", "crun"],
    }
}

/// Prioritized crowd-clearing spin / whirlwind finisher clip candidates for a given [`WeaponWield`].
#[inline]
pub fn spin_finisher_candidates(wield: WeaponWield) -> &'static [&'static str] {
    match wield {
        WeaponWield::DualWield => &["rk_dw_spin", "rk_ls_hvy_spin", "rk_juyo_spin", "rk_dw_hvy"],
        WeaponWield::TwoHand => &["rk_st_spin", "rk_ls_hvy_spin", "rk_juyo_spin", "rk_st_hvy"],
        WeaponWield::Unarmed | WeaponWield::UnarmedStyle => &["rk_spin_heel", "rk_low_sweep", "rk_roundhouse"],
        WeaponWield::OneHand => &["rk_ls_hvy_spin", "rk_juyo_spin", "rk_ls_hvy_cleave"],
    }
}

/// Prioritized Echo Stagger clip candidates for a given [`WeaponWield`], with graceful fallback
/// to vanilla KOTOR II humanoid damage-reaction clips (`g2d1`/`g3d1`/`g4d1`/`g8d1`/`cdamages`).
#[inline]
pub fn echo_stagger_clip_candidates(wield: WeaponWield) -> &'static [&'static str] {
    match wield {
        WeaponWield::OneHand => &[ECHO_STAGGER_CLIP, "g2d1", "g1d1", "cdamages"],
        WeaponWield::TwoHand => &[ECHO_STAGGER_CLIP, "g3d1", "g2d1", "cdamages"],
        WeaponWield::DualWield => &[ECHO_STAGGER_CLIP, "g4d1", "g2d1", "cdamages"],
        WeaponWield::Unarmed | WeaponWield::UnarmedStyle => &[ECHO_STAGGER_CLIP, "g8d1", "cdamages", "g1d1"],
    }
}

/// Resolves the active stagger reaction clip for `(mode, wield)` against `catalog`.
///
/// - In [`CombatAnimMode::Redeemed`]: prefers [`ECHO_STAGGER_CLIP`] (`rk_echo_stagger`) when
///   present in `catalog`, otherwise falls back cleanly to the wield-appropriate vanilla damage react.
/// - In [`CombatAnimMode::Vanilla`]: skips custom `rk_echo_stagger` and returns the vanilla
///   damage-reaction clip for 1:1 vanilla parity.
pub fn resolve_echo_stagger_clip(
    mode: CombatAnimMode,
    wield: WeaponWield,
    catalog: &ClipMetadataCatalog,
) -> &'static str {
    let candidates = echo_stagger_clip_candidates(wield);
    let slice = if mode.is_redeemed() { candidates } else { &candidates[1..] };
    for &clip in slice {
        if catalog.get(clip).is_some() {
            return clip;
        }
    }
    candidates[1]
}

/// Movement stick deadzone for recovery-cancel and locomotion state detection.
const MOVE_DEADZONE_SQ: f32 = 0.04; // magnitude >= 0.20

/// Player or AI combat command fed into [`CombatComboState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CombatInput {
    LightAttack,
    HeavyAttack,
    EvadeLeft,
    EvadeRight,
    EvadeBack,
    EvadeForward,
    EvadeVault,
    FormSwitch(LightsaberForm),
    Movement(f32, f32),
}

/// Logical timing phase of the currently executing combat move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MovePhase {
    /// Anticipation before active frames (early evade-cancel window is open).
    Windup,
    /// Committed strike / i-frame core (`hit_on..hit_off` or `evade_on..evade_off`).
    Active,
    /// Post-impact momentum before recovery/combo cancel opens.
    FollowThrough,
    /// Recovery tail (`*tran` or post-cancel portion of a clip; cancelable into combo/evade/form/move).
    Recovery,
    /// Neutral combat stance or locomotion loop (`g2r2`..`g2r7` / vanilla `g*r1`).
    Stance,
}

/// State-machine transition emitted when [`CombatComboState`] changes clip or form.
#[derive(Clone, Debug, PartialEq)]
pub enum ComboTransition {
    /// No transition occurred.
    None,
    /// Started an opener or heavy strike from neutral stance.
    StartAttack {
        clip: String,
        combo_step: usize,
        is_heavy: bool,
        crossfade_s: f32,
        playback_rate: f32,
        strip_root_xy: bool,
    },
    /// Chained smoothly into the next combo strike using the 40 ms buffered crossfade
    /// (skipping `*tran` recovery or the unplayed recovery tail).
    BufferedChain {
        from_clip: String,
        to_clip: String,
        combo_step: usize,
        is_heavy: bool,
        crossfade_s: f32,
        playback_rate: f32,
        strip_root_xy: bool,
    },
    /// Unbuffered end of a split active clip `*`: hands off to its `*tran` recovery tail.
    EnterRecovery {
        from_clip: String,
        recovery_clip: String,
        crossfade_s: f32,
    },
    /// Started `rk_evade_l` or `rk_evade_r`, optionally cancelling out of `Windup` or `Recovery`.
    StartEvade {
        clip: String,
        cancelled_phase: MovePhase,
        crossfade_s: f32,
        strip_root_xy: bool,
    },
    /// Switched active lightsaber form and crossfaded to its resolved stance clip (`g2r2`..`g2r7`).
    FormSwitched {
        form: LightsaberForm,
        stance_clip: String,
        crossfade_s: f32,
    },
    /// Finished an attack, recovery tail, or evade (or movement-cancelled recovery) back to stance.
    ReturnToStance {
        stance_clip: String,
        crossfade_s: f32,
    },
}

impl ComboTransition {
    #[inline]
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Clip name entered by this transition, if any.
    pub fn clip_name(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::StartAttack { clip, .. } => Some(clip.as_str()),
            Self::BufferedChain { to_clip, .. } => Some(to_clip.as_str()),
            Self::EnterRecovery { recovery_clip, .. } => Some(recovery_clip.as_str()),
            Self::StartEvade { clip, .. } => Some(clip.as_str()),
            Self::FormSwitched { stance_clip, .. } => Some(stance_clip.as_str()),
            Self::ReturnToStance { stance_clip, .. } => Some(stance_clip.as_str()),
        }
    }

    /// Crossfade duration (seconds) requested by this transition.
    pub fn crossfade_s(&self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::StartAttack { crossfade_s, .. }
            | Self::BufferedChain { crossfade_s, .. }
            | Self::EnterRecovery { crossfade_s, .. }
            | Self::StartEvade { crossfade_s, .. }
            | Self::FormSwitched { crossfade_s, .. }
            | Self::ReturnToStance { crossfade_s, .. } => *crossfade_s,
        }
    }

    /// Whether planar `rootdummy` XY translation should be stripped from the visual pose for this clip.
    pub fn strip_root_xy(&self) -> bool {
        match self {
            Self::StartAttack { strip_root_xy, .. }
            | Self::BufferedChain { strip_root_xy, .. }
            | Self::StartEvade { strip_root_xy, .. } => *strip_root_xy,
            _ => false,
        }
    }
}

/// Per-tick result returned by [`CombatComboState::step`].
#[derive(Clone, Debug, PartialEq)]
pub struct ComboStepOutput {
    pub transitions: Vec<ComboTransition>,
    pub events: Vec<FiredAnimEvent>,
    pub phase: MovePhase,
    pub active_clip: String,
    pub clip_time_s: f32,
    /// Full authored duration of the active clip (variable — never clamped to 1.5 s).
    pub clip_duration_s: f32,
    pub is_invulnerable: bool,
}

    /// Active clip category inside [`CombatComboState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveKind {
    Stance,
    Attack { step_index: usize, is_heavy: bool },
    RecoveryTail,
    Evade,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BufferedInput {
    input: CombatInput,
    remaining_s: f32,
}

    /// Derived timing boundaries of an attack or evade clip (in clip-local seconds).
#[derive(Clone, Copy, Debug)]
struct PhaseTiming {
    active_start: f32,
    active_end: f32,
    recovery_start: f32,
    implicit_cancel_start: f32,
    implicit_cancel_end: f32,
}

/// Variable-duration combat combo, cancel, evade, and form-stance state machine.
#[derive(Clone, Debug)]
pub struct CombatComboState {
    mode: CombatAnimMode,
    active_form: LightsaberForm,
    wield: WeaponWield,
    active_kind: ActiveKind,
    phase: MovePhase,
    priority: AnimPriority,
    cursor: HitCursor,
    playback_rate: f32,
    /// Dynamic attack playback multiplier (e.g. `1.30` under Master Force Speed).
    attack_rate_scale: f32,
    /// Active branching button history (`X` / `Y`) for the current combo string.
    combo_path: Vec<StrikeKind>,
    /// True when the current attack was launched as an `Evade -> X/Y` dodge counter.
    dodge_counter: bool,
    /// True when the currently executing evade is moving forward toward the opponent
    /// (`CombatInput::EvadeForward` or 360-deg forward-aimed dodge).
    active_evade_is_forward: bool,
    /// True when the active opener attack was launched directly from a forward dodge (`Forward Evade -> X/Y`).
    forward_dodge_attack: bool,
    /// True when `EvadeBack` fell back to `rk_evade_l` because `rk_evade_b` is absent.
    evade_back_fallback: bool,
    /// True when the active evade is a Force-Jump Aerial Enemy-Vault (`CombatInput::EvadeVault`).
    is_vault_evade: bool,
    /// True when the caller reports the locked/nearest target is currently kneeling (Guard-Broken),
    /// routing Unarmed Heavy (`Y`) to `rk_ua_low_punish` (fallback `rk_low_sweep`).
    target_kneeling: bool,
    /// Human-readable display name of the currently executing move (or stance).
    current_move_name: &'static str,
    /// Cached `(next_light_move, next_heavy_move)` branch hints for the live HUD.
    next_hints: (Option<&'static str>, Option<&'static str>),
    /// Single-slot input buffer (last ~150 ms before cancel window opens).
    buffered: Option<BufferedInput>,
    input_buffer_s: f32,
    /// Current movement stick vector `(x, y)`.
    movement: (f32, f32),
    /// Whether the active clip was split (`*` -> `*tran`) so active end can hand off to recovery.
    has_split_recovery: bool,
    /// Selected unarmed martial-arts discipline (`Default = UnarmedStyle::EchaniBoxing`).
    unarmed_style: UnarmedStyle,
    /// True once [`Self::set_unarmed_style`] explicitly selects one of the 4 martial disciplines
    /// (preserves full backwards compatibility with legacy form-coupled unarmed tests when false).
    unarmed_style_override: bool,
    /// Selected armed melee discipline (`Balanced`, `Power`, `Flurry`, or `CriticalStrike`)
    /// routing Dual-Wield Critical Strike mode onto the dedicated `rk_dw_crit_*` moveset and
    /// differentiating Non-Jedi 1H / 2H Power, Flurry, and Critical Strike combos.
    melee_discipline: MeleeDiscipline,
    /// Weapon-class archetype specialization (`Standard`, `SingleEndedPolearm`, `BatonShortBlade`,
    /// `HeavyAxe`) orthogonal to [`WeaponWield`].
    melee_archetype: MeleeWeaponArchetype,
    /// When `true` (all non-lightsaber melee weapons: vibroblades, vibrocutters, swords, batons,
    /// staffs, double-blades, polearms, battleaxes, dual melee), routes armed stances and combos
    /// onto action-timed vanilla KOTOR II studio mocap clips (`g1*`, `g2*`, `g3*`, `g4*`, `f*a*`,
    /// `c*a5`), while keeping Lightsabers (`false`) on Star Wars Form movesets and Unarmed on
    /// martial-arts combos.
    use_vanilla_melee_mocap: bool,
    /// Remaining cooldown (seconds) before another guarded form/style switch is allowed
    /// (`0.55 s` after a successful switch; decremented in [`Self::step`]).
    style_switch_cooldown_s: f32,
}

impl CombatComboState {
    /// Creates a new combo state machine in `mode` (defaulting to neutral stance).
    ///
    /// In [`CombatAnimMode::Vanilla`], the state machine acts as a zero-interference passthrough
    /// and never selects custom Redeemed clips or overrides vanilla 1.5 s round timing.
    pub fn new(
        mode: CombatAnimMode,
        form: LightsaberForm,
        wield: WeaponWield,
        catalog: &ClipMetadataCatalog,
    ) -> Self {
        let stance = resolve_stance_clip(mode, form, wield, catalog);
        let len = catalog.get(&stance).map_or(1.3333, |m| m.length_s);
        let mut this = Self {
            mode,
            active_form: form,
            wield,
            active_kind: ActiveKind::Stance,
            phase: MovePhase::Stance,
            priority: AnimPriority::COMBAT_PAUSE,
            cursor: HitCursor::new(stance, len, true),
            playback_rate: 1.0,
            attack_rate_scale: 1.0,
            combo_path: Vec::with_capacity(6),
            dodge_counter: false,
            active_evade_is_forward: false,
            forward_dodge_attack: false,
            evade_back_fallback: false,
            is_vault_evade: false,
            target_kneeling: false,
            current_move_name: "Ready Stance",
            next_hints: (None, None),
            buffered: None,
            input_buffer_s: DEFAULT_INPUT_BUFFER_S,
            movement: (0.0, 0.0),
            has_split_recovery: false,
            unarmed_style: UnarmedStyle::default(),
            unarmed_style_override: false,
            melee_discipline: MeleeDiscipline::default(),
            melee_archetype: MeleeWeaponArchetype::default(),
            use_vanilla_melee_mocap: false,
            style_switch_cooldown_s: 0.0,
        };
        this.refresh_branch_hints(catalog);
        this
    }

    pub fn mode(&self) -> CombatAnimMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: CombatAnimMode, catalog: &ClipMetadataCatalog) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.reset_to_stance(catalog);
    }

    pub fn active_form(&self) -> LightsaberForm {
        self.active_form
    }

    /// Active unarmed martial-arts discipline (`Default = UnarmedStyle::EchaniBoxing`).
    #[inline]
    pub fn unarmed_style(&self) -> UnarmedStyle {
        self.unarmed_style
    }

    /// Selects one of the 4 distinct unarmed martial-arts disciplines (`EchaniBoxing`,
    /// `WingChunCenterline`, `TempestCapoeira`, `TerasKasiEightLimbs`) for unarmed combo resolution.
    pub fn set_unarmed_style(&mut self, style: UnarmedStyle) {
        self.unarmed_style = style;
        self.unarmed_style_override = true;
    }

    /// Selects an unarmed martial-arts discipline and immediately refreshes live HUD branch hints.
    pub fn set_unarmed_style_with_catalog(&mut self, style: UnarmedStyle, catalog: &ClipMetadataCatalog) {
        self.set_unarmed_style(style);
        self.refresh_branch_hints(catalog);
    }

    /// True if [`Self::set_unarmed_style`] has explicitly activated one of the 4 unarmed disciplines.
    #[inline]
    pub fn has_explicit_unarmed_style(&self) -> bool {
        self.unarmed_style_override
    }

    /// Clears the explicit unarmed discipline override, returning to legacy form-coupled unarmed routing.
    pub fn clear_unarmed_style_override(&mut self) {
        self.unarmed_style_override = false;
    }

    /// Active melee discipline (`Balanced`, `Power`, `Flurry`, or `CriticalStrike`).
    #[inline]
    pub fn melee_discipline(&self) -> MeleeDiscipline {
        self.melee_discipline
    }

    /// Sets the active armed melee discipline (routing Dual-Wield Critical Strike mode to `rk_dw_crit_*`).
    pub fn set_melee_discipline(&mut self, discipline: MeleeDiscipline) {
        self.melee_discipline = discipline;
    }

    /// Sets the active armed melee discipline and immediately refreshes live HUD branch hints
    /// (and switches idle ready stance to `rk_dw_crit_stance` when Dual-Wield Critical Strike is active).
    pub fn set_melee_discipline_with_catalog(&mut self, discipline: MeleeDiscipline, catalog: &ClipMetadataCatalog) {
        self.melee_discipline = discipline;
        if self.active_kind == ActiveKind::Stance {
            self.reset_to_stance(catalog);
        } else {
            self.refresh_branch_hints(catalog);
        }
    }

    /// Active melee weapon archetype (`Standard`, `SingleEndedPolearm`, `BatonShortBlade`, `HeavyAxe`).
    #[inline]
    pub fn melee_weapon_archetype(&self) -> MeleeWeaponArchetype {
        self.melee_archetype
    }

    /// Sets the active melee weapon archetype and immediately refreshes ready stance (e.g.
    /// `rk_pole_stance` for `SingleEndedPolearm`) and live HUD combo branch hints.
    pub fn set_melee_weapon_archetype(
        &mut self,
        archetype: MeleeWeaponArchetype,
        catalog: &ClipMetadataCatalog,
    ) {
        if self.melee_archetype == archetype {
            return;
        }
        self.melee_archetype = archetype;
        if self.active_kind == ActiveKind::Stance {
            self.reset_to_stance(catalog);
        } else {
            self.refresh_branch_hints(catalog);
        }
    }

    /// Whether armed melee stances and combos route onto action-timed vanilla KOTOR II studio
    /// mocap clips (non-lightsaber melee weapons) instead of custom Star Wars Lightsaber Form
    /// animations (`false` = Lightsabers / legacy default).
    #[inline]
    pub fn use_vanilla_melee_mocap(&self) -> bool {
        self.use_vanilla_melee_mocap
    }

    /// Enables or disables action-timed vanilla KOTOR II studio mocap routing for non-lightsaber
    /// melee weapons (`true` = vibroblades, vibrocutters, swords, batons, staffs, double-blades,
    /// polearms, battleaxes, dual melee; `false` = lightsabers).
    pub fn set_use_vanilla_melee_mocap(&mut self, enabled: bool) {
        self.use_vanilla_melee_mocap = enabled;
    }

    /// Enables or disables vanilla melee mocap routing and immediately refreshes idle ready stance
    /// (`g1r1` / `g2r1` / `g3r1` / `g4r1`) and live HUD combo branch hints.
    pub fn set_use_vanilla_melee_mocap_with_catalog(
        &mut self,
        enabled: bool,
        catalog: &ClipMetadataCatalog,
    ) {
        if self.use_vanilla_melee_mocap == enabled {
            return;
        }
        self.use_vanilla_melee_mocap = enabled;
        if self.active_kind == ActiveKind::Stance {
            self.reset_to_stance(catalog);
        } else {
            self.refresh_branch_hints(catalog);
        }
    }

    /// Remaining cooldown (seconds) before another guarded form/style switch can execute (`0.0` = ready).
    #[inline]
    pub fn style_switch_cooldown_s(&self) -> f32 {
        self.style_switch_cooldown_s
    }

    /// Attempts a guarded form switch enforcing BOTH the legal cancel window
    /// (`Stance | Recovery | cc:style | cc:combo`) AND [`STYLE_SWITCH_COOLDOWN_S`] (`0.55 s`),
    /// preventing rapid form-switch recovery-cancel exploits.
    pub fn try_switch_form_guarded(
        &mut self,
        form: LightsaberForm,
        catalog: &ClipMetadataCatalog,
    ) -> ComboTransition {
        if self.mode.is_vanilla() {
            self.active_form = form;
            return ComboTransition::None;
        }
        let tr = self.try_form_switch(form, catalog);
        if !tr.is_none() {
            self.buffered = None;
        }
        tr
    }

    /// Attempts a guarded unarmed martial-discipline switch enforcing the same legal cancel window
    /// (`Stance | Recovery | cc:style | cc:combo`) and `0.55 s` cooldown as lightsaber form switches.
    pub fn try_switch_unarmed_style_guarded(
        &mut self,
        style: UnarmedStyle,
        catalog: &ClipMetadataCatalog,
    ) -> bool {
        if self.mode.is_vanilla() {
            self.set_unarmed_style(style);
            return true;
        }
        if !self.can_style_switch(catalog) {
            return false;
        }
        self.unarmed_style = style;
        self.unarmed_style_override = true;
        self.style_switch_cooldown_s = STYLE_SWITCH_COOLDOWN_S;
        self.refresh_branch_hints(catalog);
        true
    }

    pub fn wield(&self) -> WeaponWield {
        self.wield
    }

    pub fn set_wield(&mut self, wield: WeaponWield, catalog: &ClipMetadataCatalog) {
        self.wield = wield;
        if self.active_kind == ActiveKind::Stance {
            self.reset_to_stance(catalog);
        } else {
            self.refresh_branch_hints(catalog);
        }
    }

    pub fn attack_rate_scale(&self) -> f32 {
        self.attack_rate_scale
    }

    /// Sets the dynamic attack speed multiplier (e.g. `1.30` for Master Force Speed; `1.0` default).
    pub fn set_attack_rate_scale(&mut self, scale: f32) {
        let clamped = if scale.is_finite() && scale > 0.0 { scale.clamp(0.25, 3.0) } else { 1.0 };
        if matches!(self.active_kind, ActiveKind::Attack { .. }) && self.attack_rate_scale > 0.0 {
            self.playback_rate = (self.playback_rate / self.attack_rate_scale) * clamped;
        }
        self.attack_rate_scale = clamped;
    }

    /// Current active branching button sequence (`&[StrikeKind]`; empty in stance/evade).
    pub fn combo_path(&self) -> &[StrikeKind] {
        &self.combo_path
    }

    /// Whether the active clip is an evade (`rk_evade_l`, `rk_evade_r`, or `rk_evade_b`).
    pub fn is_evading(&self) -> bool {
        self.active_kind == ActiveKind::Evade
    }

    /// True when `CombatInput::EvadeBack` fell back to `rk_evade_l` because `rk_evade_b` is absent.
    pub fn is_evade_back_fallback(&self) -> bool {
        self.active_kind == ActiveKind::Evade && self.evade_back_fallback
    }

    /// True while executing a Force-Jump Aerial Enemy-Vault (`CombatInput::EvadeVault`).
    pub fn is_vault_evading(&self) -> bool {
        self.active_kind == ActiveKind::Evade && self.is_vault_evade
    }

    /// Hints whether the current melee target is kneeling (Guard-Broken) so Unarmed Heavy (`Y`)
    /// routes cleanly into `rk_ua_low_punish` (fallback `rk_low_sweep`) instead of kicking over them!
    pub fn set_target_kneeling(&mut self, kneeling: bool) {
        self.target_kneeling = kneeling;
    }

    /// Current 1-based combo depth (`1..=5` while attacking; `0` in stance/evade/recovery).
    #[inline]
    pub fn combo_depth(&self) -> usize {
        if matches!(self.active_kind, ActiveKind::Attack { .. }) {
            self.combo_path.len()
        } else {
            0
        }
    }

    /// True when executing a Step 5 ultimate deep-combo finisher (e.g. Makashi `X-Y-X-X-Y` HEART PIERCER!).
    #[inline]
    pub fn is_deep_finisher(&self) -> bool {
        matches!(self.active_kind, ActiveKind::Attack { .. }) && self.combo_path.len() >= 5
    }

    /// True when executing a neutral Heavy (`Y`) opener (Step 1 Heavy Guard-Breaker).
    #[inline]
    pub fn is_neutral_heavy(&self) -> bool {
        matches!(self.active_kind, ActiveKind::Attack { step_index: 0, is_heavy: true })
    }

    /// True when the active strike was triggered as an `Evade -> X/Y` dodge counter.
    pub fn is_dodge_counter(&self) -> bool {
        self.dodge_counter && matches!(self.active_kind, ActiveKind::Attack { .. })
    }

    /// True while the active evade is a forward dodge (`EvadeForward` or 360-deg forward-aimed evade).
    #[inline]
    pub fn is_forward_evading(&self) -> bool {
        self.active_kind == ActiveKind::Evade && self.active_evade_is_forward
    }

    /// Marks whether the currently active evade is traveling forward (used by 360-deg aimed evades).
    #[inline]
    pub fn mark_active_evade_forward(&mut self, is_forward: bool) {
        if self.active_kind == ActiveKind::Evade {
            self.active_evade_is_forward = is_forward;
        }
    }

    /// True when the active attack was launched directly out of a forward dodge (`Forward Dodge -> X/Y`).
    #[inline]
    pub fn is_forward_dodge_attack(&self) -> bool {
        self.forward_dodge_attack && matches!(self.active_kind, ActiveKind::Attack { .. })
    }

    /// True when the active attack is a Forward Dodge + Light (`X`) gap-closing lunging attack.
    #[inline]
    pub fn is_forward_dodge_light_lunge(&self) -> bool {
        self.forward_dodge_attack && matches!(self.active_kind, ActiveKind::Attack { is_heavy: false, .. })
    }

    /// True when the active attack is a Forward Dodge + Heavy (`Y`) wide AoE sweep attack.
    #[inline]
    pub fn is_forward_dodge_heavy_aoe(&self) -> bool {
        self.forward_dodge_attack && matches!(self.active_kind, ActiveKind::Attack { is_heavy: true, .. })
    }

    /// Formats the active combo path for the live HUD (e.g. `"X - X - Y"` or `"EVADE -> X"`).
    pub fn combo_path_tokens(&self) -> String {
        if self.combo_path.is_empty() {
            return String::new();
        }
        let tokens: Vec<&'static str> = self.combo_path.iter().map(|k| k.token()).collect();
        if self.dodge_counter {
            format!("EVADE -> {}", tokens.join(" - "))
        } else {
            tokens.join(" - ")
        }
    }

    /// Display name of the currently executing move (e.g. `"Maul Whirlwind"`, `"Obi-Ani Twirl"`).
    pub fn current_move_display_name(&self) -> &'static str {
        self.current_move_name
    }

    /// Next reachable `[X]` (Light) and `[Y]` (Heavy) branch move names from the current state.
    pub fn next_branch_hints(&self) -> (Option<&'static str>, Option<&'static str>) {
        self.next_hints
    }

    /// Immediately updates the active lightsaber form regardless of movement/recovery state
    /// (fixing form-switch responsiveness when standing, moving, or recovering).
    pub fn force_form_switch(
        &mut self,
        form: LightsaberForm,
        catalog: &ClipMetadataCatalog,
    ) -> ComboTransition {
        self.active_form = form;
        if self.mode.is_vanilla() {
            return ComboTransition::None;
        }
        let stance = self.current_stance_clip(catalog);
        let len = catalog.get(&stance).map_or(1.3333, |m| m.length_s);
        self.active_kind = ActiveKind::Stance;
        self.phase = MovePhase::Stance;
        self.priority = if move_mag_sq(self.movement) >= MOVE_DEADZONE_SQ {
            AnimPriority::COMBAT_MOVE
        } else {
            AnimPriority::COMBAT_PAUSE
        };
        self.playback_rate = 1.0;
        self.has_split_recovery = false;
        self.combo_path.clear();
        self.dodge_counter = false;
        self.active_evade_is_forward = false;
        self.forward_dodge_attack = false;
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.buffered = None;
        self.current_move_name = "Ready Stance";
        self.cursor.reset(&stance, len, true);
        self.refresh_branch_hints(catalog);
        ComboTransition::FormSwitched {
            form,
            stance_clip: stance,
            crossfade_s: DEFAULT_RECOVERY_CROSSFADE_S,
        }
    }

    pub fn phase(&self) -> MovePhase {
        self.phase
    }

    pub fn active_clip(&self) -> &str {
        self.cursor.clip_name()
    }

    pub fn clip_time_s(&self) -> f32 {
        self.cursor.clip_time_s()
    }

    pub fn clip_duration_s(&self) -> f32 {
        self.cursor.clip_length_s()
    }

    pub fn playback_rate(&self) -> f32 {
        self.playback_rate
    }

    pub fn active_priority(&self) -> AnimPriority {
        self.priority
    }

    pub fn movement(&self) -> (f32, f32) {
        self.movement
    }

    pub fn input_buffer_s(&self) -> f32 {
        self.input_buffer_s
    }

    pub fn set_input_buffer_s(&mut self, seconds: f32) {
        self.input_buffer_s = seconds.max(0.0);
    }

    /// Current buffered combat input waiting for the next cancel window, if any.
    pub fn buffered_input(&self) -> Option<CombatInput> {
        self.buffered.map(|b| b.input)
    }

    /// Current 0-based combo step index when executing an attack (`None` in stance/evade/recovery).
    pub fn combo_step(&self) -> Option<usize> {
        match self.active_kind {
            ActiveKind::Attack { step_index, .. } => Some(step_index),
            _ => None,
        }
    }

    /// True when the active strike was triggered via Heavy Attack (`Y`).
    pub fn is_current_strike_heavy(&self) -> bool {
        matches!(self.active_kind, ActiveKind::Attack { is_heavy: true, .. })
    }

    /// Currently active `hit_on[:n]..hit_off[:n]` sweep window IDs from the live clip cursor.
    pub fn active_hit_windows(&self) -> &[u16] {
        self.cursor.active_hit_windows()
    }

    /// True whenever at least one `hit_on..hit_off` active hitbox window is currently open.
    pub fn is_hit_window_active(&self) -> bool {
        self.cursor.is_hitbox_active()
    }

    /// Access to the monotonic [`HitCursor`] driving events for the active clip.
    pub fn hit_cursor(&self) -> &HitCursor {
        &self.cursor
    }

    /// Whether an `evade_on` .. `evade_off` i-frame window is currently active.
    ///
    /// Driven directly by [`crate::AnimEventToken::EvadeOn`] and
    /// [`crate::AnimEventToken::EvadeOff`] emitted through [`HitCursor`], with a clean
    /// airborne fallback window (`10%..78%`) for `EvadeVault` when falling back to `rk_ata_leap`.
    #[inline]
    pub fn is_invulnerable(&self) -> bool {
        if !self.mode.is_redeemed() || self.active_kind != ActiveKind::Evade {
            return false;
        }
        if self.cursor.is_invulnerable() {
            return true;
        }
        if self.is_vault_evade {
            let frac = self.cursor.clip_time_s() / self.cursor.clip_length_s().max(1e-3);
            return (0.10..=0.78).contains(&frac);
        }
        false
    }

    /// Evaluates Jade Empire's `animpriority.2da` preemption rules combined with evade i-frames.
    ///
    /// - During `evade_on..evade_off` i-frames, `DAMAGE` and `KNOCKBACK` cannot preempt;
    ///   `DIE` (`priority = 0, blocked_by = 0`) still preempts unconditionally.
    /// - Throughout an active evade (`VICTORY_AND_EVADE`), `KNOCKBACK` is structurally blocked
    ///   by `AnimPriority::KNOCKBACK.blocked_by` (`TYPE_DIE | TYPE_VICTORY_AND_EVADE`).
    pub fn can_preempt(&self, incoming: AnimPriority) -> bool {
        if self.is_invulnerable() && incoming.type_id != AnimPriority::TYPE_DIE {
            return false;
        }
        incoming.can_preempt(&self.priority, self.priority.type_id)
    }

    /// Resolves the light combo chain for `(self.active_form, self.wield)` using sidecar
    /// `FormMoveset` overrides when present, falling back to the Redeemed 20-clip default chains.
    pub fn light_chain(&self, catalog: &ClipMetadataCatalog) -> Vec<String> {
        match self.wield {
            WeaponWield::Unarmed | WeaponWield::UnarmedStyle => {
                if self.unarmed_style_override {
                    match self.unarmed_style {
                        UnarmedStyle::EchaniBoxing => {
                            vec!["rk_jab".into(), "rk_cross".into(), "rk_ua_hook".into(), "rk_ua_upper".into()]
                        }
                        UnarmedStyle::WingChunCenterline => {
                            vec!["rk_ua_palm".into(), "rk_jab".into(), "rk_elbow".into(), "rk_backfist".into()]
                        }
                        UnarmedStyle::TempestCapoeira => {
                            vec!["rk_low_sweep".into(), "rk_ua_sidekick".into(), "rk_roundhouse".into(), "rk_spin_heel".into()]
                        }
                        UnarmedStyle::TerasKasiEightLimbs => {
                            if catalog.get("rk_tk_shinkick").is_some() {
                                vec![
                                    "rk_tk_shinkick".into(),
                                    "rk_tk_lowknee".into(),
                                    "rk_tk_legkick".into(),
                                    "rk_tk_highknee".into(),
                                ]
                            } else {
                                vec!["rk_elbow".into(), "rk_knee".into(), "rk_ua_upper".into(), "rk_knee".into()]
                            }
                        }
                    }
                } else {
                    DEFAULT_UNARMED_LIGHT_CHAIN.iter().map(|&s| s.to_string()).collect()
                }
            }
            WeaponWield::DualWield => {
                if catalog.get("rk_dw_l1").is_some() {
                    return DEFAULT_DUAL_WIELD_LIGHT_CHAIN.iter().map(|&s| s.to_string()).collect();
                }
                if let Some(ms) = catalog.form_moveset(self.active_form as u16)
                    && !ms.combo_light.is_empty()
                {
                    return ms.combo_light.clone();
                }
                match self.active_form {
                    LightsaberForm::Juyo | LightsaberForm::Ataru | LightsaberForm::Shien => {
                        DEFAULT_JUYO_CHAIN.iter().map(|&s| s.to_string()).collect()
                    }
                    LightsaberForm::Soresu
                    | LightsaberForm::Makashi
                    | LightsaberForm::ShiiCho
                    | LightsaberForm::Niman => DEFAULT_SORESU_CHAIN.iter().map(|&s| s.to_string()).collect(),
                }
            }
            WeaponWield::TwoHand => {
                if catalog.get("rk_st_l1").is_some() {
                    return DEFAULT_SABERSTAFF_LIGHT_CHAIN.iter().map(|&s| s.to_string()).collect();
                }
                if let Some(ms) = catalog.form_moveset(self.active_form as u16)
                    && !ms.combo_light.is_empty()
                {
                    return ms.combo_light.clone();
                }
                match self.active_form {
                    LightsaberForm::Juyo | LightsaberForm::Ataru | LightsaberForm::Shien => {
                        DEFAULT_JUYO_CHAIN.iter().map(|&s| s.to_string()).collect()
                    }
                    LightsaberForm::Soresu
                    | LightsaberForm::Makashi
                    | LightsaberForm::ShiiCho
                    | LightsaberForm::Niman => DEFAULT_SORESU_CHAIN.iter().map(|&s| s.to_string()).collect(),
                }
            }
            WeaponWield::OneHand => {
                if let Some(ms) = catalog.form_moveset(self.active_form as u16)
                    && !ms.combo_light.is_empty()
                {
                    return ms.combo_light.clone();
                }
                match self.active_form {
                    LightsaberForm::Juyo | LightsaberForm::Ataru | LightsaberForm::Shien => {
                        DEFAULT_JUYO_CHAIN.iter().map(|&s| s.to_string()).collect()
                    }
                    LightsaberForm::Soresu
                    | LightsaberForm::Makashi
                    | LightsaberForm::ShiiCho
                    | LightsaberForm::Niman => DEFAULT_SORESU_CHAIN.iter().map(|&s| s.to_string()).collect(),
                }
            }
        }
    }

    /// Resolves the heavy / finisher / sweep chain for `(self.active_form, self.wield)`.
    pub fn heavy_chain(&self, catalog: &ClipMetadataCatalog) -> Vec<String> {
        match self.wield {
            WeaponWield::Unarmed | WeaponWield::UnarmedStyle => {
                if self.unarmed_style_override {
                    match self.unarmed_style {
                        UnarmedStyle::EchaniBoxing => vec!["rk_roundhouse".into(), "rk_spin_heel".into()],
                        UnarmedStyle::WingChunCenterline => vec!["rk_ua_teep".into(), "rk_backfist".into()],
                        UnarmedStyle::TempestCapoeira => vec!["rk_spin_heel".into(), "rk_ua_low_punish".into()],
                        UnarmedStyle::TerasKasiEightLimbs => {
                            if catalog.get("rk_tk_highkick").is_some() {
                                vec!["rk_tk_highkick".into(), "rk_tk_superman".into()]
                            } else {
                                vec!["rk_ua_low_punish".into(), "rk_spin_heel".into()]
                            }
                        }
                    }
                } else {
                    DEFAULT_UNARMED_HEAVY_CHAIN.iter().map(|&s| s.to_string()).collect()
                }
            }
            WeaponWield::DualWield => {
                if catalog.get("rk_dw_hvy").is_some() || catalog.get("rk_dw_spin").is_some() {
                    return DEFAULT_DUAL_WIELD_HEAVY_CHAIN.iter().map(|&s| s.to_string()).collect();
                }
                if let Some(ms) = catalog.form_moveset(self.active_form as u16)
                    && !ms.combo_heavy.is_empty()
                {
                    return ms.combo_heavy.clone();
                }
                match self.active_form {
                    LightsaberForm::Juyo | LightsaberForm::Ataru | LightsaberForm::Shien => {
                        vec!["rk_juyo_hvy".into(), "rk_juyo_spin".into()]
                    }
                    LightsaberForm::Soresu
                    | LightsaberForm::Makashi
                    | LightsaberForm::ShiiCho
                    | LightsaberForm::Niman => vec!["rk_sor_hvy".into()],
                }
            }
            WeaponWield::TwoHand => {
                if catalog.get("rk_st_hvy").is_some() || catalog.get("rk_st_spin").is_some() {
                    return DEFAULT_SABERSTAFF_HEAVY_CHAIN.iter().map(|&s| s.to_string()).collect();
                }
                if let Some(ms) = catalog.form_moveset(self.active_form as u16)
                    && !ms.combo_heavy.is_empty()
                {
                    return ms.combo_heavy.clone();
                }
                match self.active_form {
                    LightsaberForm::Juyo | LightsaberForm::Ataru | LightsaberForm::Shien => {
                        vec!["rk_juyo_hvy".into(), "rk_juyo_spin".into()]
                    }
                    LightsaberForm::Soresu
                    | LightsaberForm::Makashi
                    | LightsaberForm::ShiiCho
                    | LightsaberForm::Niman => vec!["rk_sor_hvy".into()],
                }
            }
            WeaponWield::OneHand => {
                if let Some(ms) = catalog.form_moveset(self.active_form as u16)
                    && !ms.combo_heavy.is_empty()
                {
                    return ms.combo_heavy.clone();
                }
                match self.active_form {
                    LightsaberForm::Juyo | LightsaberForm::Ataru | LightsaberForm::Shien => {
                        vec!["rk_juyo_hvy".into(), "rk_juyo_spin".into()]
                    }
                    LightsaberForm::Soresu
                    | LightsaberForm::Makashi
                    | LightsaberForm::ShiiCho
                    | LightsaberForm::Niman => vec!["rk_sor_hvy".into()],
                }
            }
        }
    }

    /// Resolves the best available guard clip for the current wield (Dual-Melee `rk_dwm_guard`,
    /// Jar'Kai `rk_dw_guard`, Saberstaff `rk_st_guard`, single-blade `rk_ls_guard`, or unarmed `rk_ua_guard`).
    pub fn resolve_guard_clip(&self, catalog: &ClipMetadataCatalog) -> String {
        if self.wield == WeaponWield::DualWield
            && self.melee_archetype == MeleeWeaponArchetype::DualVibroblade
            && catalog.get("rk_dwm_guard").is_some()
        {
            return "rk_dwm_guard".to_string();
        }
        for &cand in guard_clip_candidates(self.wield) {
            if catalog.get(cand).is_some() {
                return cand.to_string();
            }
        }
        guard_clip_candidates(self.wield).last().copied().unwrap_or("g2r1").to_string()
    }

    /// Resolves the best available combat run clip for the current wield (`rk_dwm_run` / `rk_dw_run` / `rk_st_run`
    /// with seamless fallback to vanilla `runds` / `runst` / `runss` / `run`).
    pub fn resolve_run_clip(&self, catalog: &ClipMetadataCatalog) -> String {
        if self.wield == WeaponWield::DualWield
            && self.melee_archetype == MeleeWeaponArchetype::DualVibroblade
            && catalog.get("rk_dwm_run").is_some()
        {
            return "rk_dwm_run".to_string();
        }
        for &cand in run_clip_candidates(self.wield) {
            if catalog.get(cand).is_some() {
                return cand.to_string();
            }
        }
        run_clip_candidates(self.wield).last().copied().unwrap_or("run").to_string()
    }

    /// Resolves the best available crowd-clearing spin finisher for the current wield
    /// (`rk_dwm_spin` / `rk_dw_crit_spin` / `rk_dw_spin` / `rk_st_spin` / `rk_ls_hvy_spin` / `rk_spin_heel`, or
    /// verified vanilla mocap flurry/power finishers when [`Self::use_vanilla_melee_mocap`] is true).
    pub fn resolve_spin_finisher_clip(&self, catalog: &ClipMetadataCatalog) -> String {
        if self.mode.is_redeemed()
            && self.use_vanilla_melee_mocap
            && !matches!(self.wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
        {
            let cands: &[&str] = match self.wield {
                WeaponWield::DualWield => &["f4a2a", "f4a4", "f4a3a"],
                WeaponWield::TwoHand => &["f3a2a", "f3a4", "f3a3b"],
                _ => &["f2a2a", "f2a4", "f2a3a"],
            };
            for &cand in cands {
                if has_loaded_clip(catalog, cand) {
                    return cand.to_string();
                }
            }
        }
        if self.wield == WeaponWield::DualWield
            && self.melee_archetype == MeleeWeaponArchetype::DualVibroblade
            && catalog.get("rk_dwm_spin").is_some()
        {
            return "rk_dwm_spin".to_string();
        }
        if self.wield == WeaponWield::DualWield
            && self.melee_discipline == MeleeDiscipline::CriticalStrike
            && catalog.get("rk_dw_crit_spin").is_some()
        {
            return "rk_dw_crit_spin".to_string();
        }
        for &cand in spin_finisher_candidates(self.wield) {
            if catalog.get(cand).is_some() {
                return cand.to_string();
            }
        }
        spin_finisher_candidates(self.wield).last().copied().unwrap_or("rk_ls_hvy_spin").to_string()
    }

    /// Returns the resolved stance clip name for the current form, wield, archetype, and armed discipline.
    pub fn current_stance_clip(&self, catalog: &ClipMetadataCatalog) -> String {
        if self.mode.is_redeemed() {
            if self.use_vanilla_melee_mocap
                && !matches!(self.wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
            {
                let cands: &[&str] = match self.wield {
                    WeaponWield::DualWield => &["g4r1", "g2r1"],
                    WeaponWield::TwoHand => &["g3r1", "g2r1"],
                    WeaponWield::OneHand if self.melee_archetype == MeleeWeaponArchetype::BatonShortBlade => {
                        &["g1r1", "g2r1"]
                    }
                    _ => &["g2r1", "g1r1"],
                };
                for &cand in cands {
                    if has_loaded_clip(catalog, cand) {
                        return cand.to_string();
                    }
                }
            }
            if self.wield == WeaponWield::DualWield
                && self.melee_archetype == MeleeWeaponArchetype::DualVibroblade
                && catalog.get("rk_dwm_stance").is_some()
            {
                return "rk_dwm_stance".to_string();
            }
            if self.wield == WeaponWield::DualWield
                && self.melee_discipline == MeleeDiscipline::CriticalStrike
                && catalog.get("rk_dw_crit_stance").is_some()
            {
                return "rk_dw_crit_stance".to_string();
            }
            if self.wield == WeaponWield::TwoHand
                && self.melee_archetype == MeleeWeaponArchetype::SingleEndedPolearm
                && catalog.get("rk_pole_stance").is_some()
            {
                return "rk_pole_stance".to_string();
            }
        }
        resolve_stance_clip(self.mode, self.active_form, self.wield, catalog)
    }

    /// Resets immediately to the resolved stance clip (clears buffer & i-frames).
    pub fn reset_to_stance(&mut self, catalog: &ClipMetadataCatalog) {
        let stance = self.current_stance_clip(catalog);
        let len = catalog.get(&stance).map_or(1.3333, |m| m.length_s);
        self.active_kind = ActiveKind::Stance;
        self.phase = MovePhase::Stance;
        self.priority = if move_mag_sq(self.movement) >= MOVE_DEADZONE_SQ {
            AnimPriority::COMBAT_MOVE
        } else {
            AnimPriority::COMBAT_PAUSE
        };
        self.cursor.reset(stance, len, true);
        self.playback_rate = 1.0;
        self.combo_path.clear();
        self.dodge_counter = false;
        self.active_evade_is_forward = false;
        self.forward_dodge_attack = false;
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.current_move_name = "Ready Stance";
        self.buffered = None;
        self.has_split_recovery = false;
        self.style_switch_cooldown_s = 0.0;
        self.refresh_branch_hints(catalog);
    }

    /// Processes a combat input immediately if allowed by the current phase / cancel window /
    /// priority rules, or stores it in the ~150 ms input buffer for the upcoming cancel window.
    pub fn handle_input(&mut self, input: CombatInput, catalog: &ClipMetadataCatalog) -> ComboTransition {
        if self.mode.is_vanilla() {
            match input {
                CombatInput::Movement(x, y) => self.movement = (x, y),
                CombatInput::FormSwitch(form) => self.active_form = form,
                _ => {}
            }
            return ComboTransition::None;
        }

        if let CombatInput::Movement(x, y) = input {
            self.movement = (x, y);
            if self.active_kind == ActiveKind::Stance {
                self.priority = if move_mag_sq(self.movement) >= MOVE_DEADZONE_SQ {
                    AnimPriority::COMBAT_MOVE
                } else {
                    AnimPriority::COMBAT_PAUSE
                };
                return ComboTransition::None;
            }
            if move_mag_sq(self.movement) >= MOVE_DEADZONE_SQ && self.can_cancel_move(catalog) {
                return self.enter_stance(catalog, DEFAULT_RECOVERY_CROSSFADE_S);
            }
            return ComboTransition::None;
        }

        // Try immediate execution; if currently locked (e.g. Active frames), buffer for ~150 ms.
        let transition = self.try_execute_input(input, catalog);
        if !transition.is_none() {
            self.buffered = None;
            return transition;
        }

        if self.input_buffer_s > 0.0 {
            self.buffered = Some(BufferedInput { input, remaining_s: self.input_buffer_s });
        }
        ComboTransition::None
    }

    /// Advances the active clip clock by `dt` seconds (caller applies hitstop scaling first!),
    /// emits all crossed animation events monotonically via [`HitCursor`], evaluates cancel
    /// windows & buffered inputs, and handles split `*` -> `*tran` / stance handoffs.
    ///
    /// Never clamps clip durations to vanilla's `1.5 s` round timer.
    pub fn step(&mut self, catalog: &ClipMetadataCatalog, dt: f32) -> ComboStepOutput {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if self.mode.is_vanilla() {
            return ComboStepOutput {
                transitions: Vec::new(),
                events: Vec::new(),
                phase: MovePhase::Stance,
                active_clip: self.cursor.clip_name().to_string(),
                clip_time_s: 0.0,
                clip_duration_s: self.cursor.clip_length_s(),
                is_invulnerable: false,
            };
        }

        let mut transitions = Vec::new();
        let mut events = Vec::new();

        // Age style/form-switch anti-exploit cooldown before evaluating buffered switches.
        if self.style_switch_cooldown_s > 0.0 {
            self.style_switch_cooldown_s = (self.style_switch_cooldown_s - dt).max(0.0);
        }

        // Advance active clip clock and fire monotonic events (zero drops, zero double-fires).
        let clip_dt = dt * self.playback_rate;
        let active_name = self.cursor.clip_name().to_string();
        if let Some(meta) = catalog.get(&active_name) {
            events.extend(self.cursor.advance_clip(meta, clip_dt));
        } else {
            events.extend(self.cursor.advance(&[], clip_dt));
        }

        // Update current MovePhase from clip clock and meta windows.
        self.refresh_phase(catalog);

        // Age input buffer; keep it valid through the current step so a buffer reaching expiry on
        // the exact frame a cancel window opens still consumes cleanly.
        let expired_after_step = if let Some(buf) = &mut self.buffered {
            buf.remaining_s -= dt;
            buf.remaining_s < -1e-6
        } else {
            false
        };
        if expired_after_step {
            self.buffered = None;
        }

        // Try consuming a buffered input now that phase / cancel windows may have opened.
        if let Some(buf) = self.buffered {
            let tr = self.try_execute_input(buf.input, catalog);
            if !tr.is_none() {
                self.buffered = None;
                transitions.push(tr);
                // Flush frame-0 events of the newly entered clip immediately if any exist.
                let new_name = self.cursor.clip_name().to_string();
                if let Some(meta) = catalog.get(&new_name) {
                    events.extend(self.cursor.advance_clip(meta, 0.0));
                }
                self.refresh_phase(catalog);
                return self.build_output(transitions, events);
            }
        }

        // Check movement cancel during Recovery.
        if self.active_kind != ActiveKind::Stance
            && move_mag_sq(self.movement) >= MOVE_DEADZONE_SQ
            && self.can_cancel_move(catalog)
            && self.active_kind == ActiveKind::RecoveryTail
        {
            transitions.push(self.enter_stance(catalog, DEFAULT_RECOVERY_CROSSFADE_S));
            return self.build_output(transitions, events);
        }

        // Check non-looping clip completion (authored variable duration — never clamped to 1.5s!).
        if self.active_kind != ActiveKind::Stance && self.cursor.is_finished() {
            match self.active_kind {
                ActiveKind::Attack { .. } => {
                    let from_clip = self.cursor.clip_name().to_string();
                    let next_buffered = self
                        .buffered
                        .filter(|b| matches!(b.input, CombatInput::LightAttack | CombatInput::HeavyAttack));
                    if let Some(buf) = next_buffered {
                        // Force-chain at split-clip active handoff (skips `*tran` with 40 ms crossfade!).
                        let is_heavy = matches!(buf.input, CombatInput::HeavyAttack);
                        if let Some(tr) = self.execute_combo_chain(is_heavy, catalog) {
                            self.buffered = None;
                            transitions.push(tr);
                            let new_name = self.cursor.clip_name().to_string();
                            if let Some(meta) = catalog.get(&new_name) {
                                events.extend(self.cursor.advance_clip(meta, 0.0));
                            }
                            self.refresh_phase(catalog);
                            return self.build_output(transitions, events);
                        }
                    }

                    // Otherwise consult SplitClipChain for `*tran` recovery vs return to stance.
                    let split = catalog.get(&from_clip).map(|m| m.split_chain.clone()).unwrap_or_default();
                    match split.resolve_next(None) {
                        ClipTransition::PlayRecovery { recovery_clip, crossfade_s } => {
                            let rec_len = catalog.get(&recovery_clip).map_or(0.50, |m| m.length_s);
                            self.active_kind = ActiveKind::RecoveryTail;
                            self.phase = MovePhase::Recovery;
                            self.priority = AnimPriority::COMBAT_ACTION;
                            self.playback_rate = 1.0;
                            self.has_split_recovery = false;
                            self.cursor.reset(&recovery_clip, rec_len, false);
                            transitions.push(ComboTransition::EnterRecovery {
                                from_clip,
                                recovery_clip,
                                crossfade_s,
                            });
                        }
                        ClipTransition::ReturnToStance { crossfade_s }
                        | ClipTransition::BufferedCombo { crossfade_s, .. } => {
                            transitions.push(self.enter_stance(catalog, crossfade_s));
                        }
                    }
                }
                ActiveKind::RecoveryTail | ActiveKind::Evade => {
                    let xfade = catalog
                        .get(self.cursor.clip_name())
                        .map_or(DEFAULT_RECOVERY_CROSSFADE_S, |m| m.split_chain.recovery_crossfade_s);
                    transitions.push(self.enter_stance(catalog, xfade));
                }
                ActiveKind::Stance => {}
            }
        }

        self.build_output(transitions, events)
    }

    fn build_output(
        &self,
        transitions: Vec<ComboTransition>,
        events: Vec<FiredAnimEvent>,
    ) -> ComboStepOutput {
        ComboStepOutput {
            transitions,
            events,
            phase: self.phase,
            active_clip: self.cursor.clip_name().to_string(),
            clip_time_s: self.cursor.clip_time_s(),
            clip_duration_s: self.cursor.clip_length_s(),
            is_invulnerable: self.is_invulnerable(),
        }
    }

    fn try_execute_input(&mut self, input: CombatInput, catalog: &ClipMetadataCatalog) -> ComboTransition {
        match input {
            CombatInput::LightAttack => self.try_attack(false, catalog),
            CombatInput::HeavyAttack => self.try_attack(true, catalog),
            CombatInput::EvadeLeft => self.try_evade(EVADE_LEFT_CLIP, false, false, false, "Left Dash Evade", catalog),
            CombatInput::EvadeRight => self.try_evade(EVADE_RIGHT_CLIP, false, false, false, "Right Dash Evade", catalog),
            CombatInput::EvadeBack => {
                if catalog.get(EVADE_BACK_CLIP).is_some() {
                    self.try_evade(EVADE_BACK_CLIP, false, false, false, "Backstep Evade", catalog)
                } else {
                    self.try_evade(EVADE_LEFT_CLIP, true, false, false, "Backstep Evade", catalog)
                }
            }
            CombatInput::EvadeForward => {
                let clip = if catalog.get(EVADE_FWD_CLIP).is_some() {
                    EVADE_FWD_CLIP
                } else {
                    EVADE_RIGHT_CLIP
                };
                self.try_evade(clip, false, false, true, "Forward Slip Evade", catalog)
            }
            CombatInput::EvadeVault => {
                let clip = if catalog.get(EVADE_VAULT_CLIP).is_some() {
                    EVADE_VAULT_CLIP
                } else if catalog.get("rk_ata_leap").is_some() {
                    "rk_ata_leap"
                } else {
                    EVADE_RIGHT_CLIP
                };
                self.try_evade(clip, false, true, false, "Force Jump Vault!", catalog)
            }
            CombatInput::FormSwitch(form) => self.try_form_switch(form, catalog),
            CombatInput::Movement(_, _) => ComboTransition::None,
        }
    }

    fn try_attack(&mut self, is_heavy: bool, catalog: &ClipMetadataCatalog) -> ComboTransition {
        match self.active_kind {
            ActiveKind::Stance | ActiveKind::RecoveryTail => self.start_opener_attack(is_heavy, false, catalog),
            ActiveKind::Evade => {
                if self.can_cancel_combo(catalog) || self.phase == MovePhase::Recovery {
                    self.start_opener_attack(is_heavy, true, catalog)
                } else {
                    ComboTransition::None
                }
            }
            ActiveKind::Attack { .. } => {
                if self.can_cancel_combo(catalog) {
                    self.execute_combo_chain(is_heavy, catalog).unwrap_or(ComboTransition::None)
                } else {
                    ComboTransition::None
                }
            }
        }
    }

    fn start_opener_attack(
        &mut self,
        is_heavy: bool,
        from_evade: bool,
        catalog: &ClipMetadataCatalog,
    ) -> ComboTransition {
        let strike = if is_heavy { StrikeKind::Heavy } else { StrikeKind::Light };
        let candidate = [strike];
        let Some(resolved) = self.resolve_branch_move(&candidate, from_evade, catalog) else {
            return ComboTransition::None;
        };
        let from_recovery_or_evade = self.active_kind != ActiveKind::Stance;
        let xfade = if from_recovery_or_evade {
            REDEEMED_COMBO_CROSSFADE_S
        } else {
            catalog.get(&resolved.clip).map_or(DEFAULT_ATTACK_ENTER_CROSSFADE_S, |m| {
                if m.transition_s > 0.0 { m.transition_s } else { DEFAULT_ATTACK_ENTER_CROSSFADE_S }
            })
        };
        self.combo_path.clear();
        self.combo_path.push(strike);
        self.dodge_counter = from_evade;
        self.forward_dodge_attack = from_evade && self.active_evade_is_forward;
        self.active_evade_is_forward = false;
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.current_move_name = resolved.display_name;
        let (rate, strip_xy) = self.enter_attack_clip(&resolved.clip, 0, is_heavy, catalog);
        self.refresh_branch_hints(catalog);
        ComboTransition::StartAttack {
            clip: resolved.clip,
            combo_step: 0,
            is_heavy,
            crossfade_s: xfade,
            playback_rate: rate,
            strip_root_xy: strip_xy,
        }
    }

    fn execute_combo_chain(&mut self, is_heavy: bool, catalog: &ClipMetadataCatalog) -> Option<ComboTransition> {
        let from_clip = self.cursor.clip_name().to_string();
        if !matches!(self.active_kind, ActiveKind::Attack { .. }) {
            return None;
        }
        let strike = if is_heavy { StrikeKind::Heavy } else { StrikeKind::Light };
        let mut next_path = self.combo_path.clone();
        next_path.push(strike);

        let resolved = self.resolve_branch_move(&next_path, false, catalog)?;
        let next_step = next_path.len() - 1;
        let xfade = catalog.get(&from_clip).map_or(REDEEMED_COMBO_CROSSFADE_S, |m| {
            if m.split_chain.recovery_clip.is_some() {
                m.split_chain.buffer_crossfade_s
            } else {
                m.split_chain.buffer_crossfade_s.max(REDEEMED_COMBO_CROSSFADE_S)
            }
        });

        self.combo_path = next_path;
        self.dodge_counter = false;
        self.active_evade_is_forward = false;
        self.forward_dodge_attack = false;
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.current_move_name = resolved.display_name;
        let (rate, strip_xy) = self.enter_attack_clip(&resolved.clip, next_step, is_heavy, catalog);
        self.refresh_branch_hints(catalog);
        Some(ComboTransition::BufferedChain {
            from_clip,
            to_clip: resolved.clip,
            combo_step: next_step,
            is_heavy,
            crossfade_s: xfade,
            playback_rate: rate,
            strip_root_xy: strip_xy,
        })
    }

    fn resolve_branch_move(
        &self,
        path: &[StrikeKind],
        from_evade: bool,
        catalog: &ClipMetadataCatalog,
    ) -> Option<ResolvedStrike> {
        use LightsaberForm::{Ataru, Juyo, Makashi, Niman, Shien, ShiiCho, Soresu};
        use StrikeKind::{Heavy as H, Light as L};

        let pick = |candidates: &[&str], fallback: Option<String>, name: &'static str| -> Option<ResolvedStrike> {
            for &cand in candidates {
                if catalog.get(cand).is_some() {
                    return Some(ResolvedStrike { clip: cand.to_string(), display_name: name });
                }
            }
            fallback.map(|clip| ResolvedStrike { clip, display_name: name })
        };

        if matches!(self.wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
            if from_evade {
                return match path {
                    [L] => match (self.unarmed_style_override, self.unarmed_style) {
                        (true, UnarmedStyle::WingChunCenterline) => {
                            pick(&["rk_ua_palm", "rk_jab"], Some("rk_jab".into()), "Dodge Centerline Palm")
                        }
                        (true, UnarmedStyle::TempestCapoeira) => {
                            pick(&["rk_low_sweep", "rk_ua_sidekick"], Some("rk_low_sweep".into()), "Dodge Rasteira Sweep")
                        }
                        (true, UnarmedStyle::TerasKasiEightLimbs) => {
                            pick(&["rk_tk_shinkick", "rk_elbow", "rk_knee"], Some("rk_elbow".into()), "Dodge Shin Check")
                        }
                        _ => pick(&["rk_cross", "rk_jab"], Some("rk_cross".into()), "Dodge Counter Cross"),
                    },
                    [H] => {
                        if self.target_kneeling {
                            pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Kneeling Low Punish")
                        } else {
                            match (self.unarmed_style_override, self.unarmed_style) {
                                (true, UnarmedStyle::EchaniBoxing) => {
                                    pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dodge Counter Uppercut")
                                }
                                (true, UnarmedStyle::WingChunCenterline) => {
                                    pick(&["rk_ua_teep", "rk_backfist"], Some("rk_backfist".into()), "Dodge Stop-Kick")
                                }
                                (true, UnarmedStyle::TempestCapoeira) => {
                                    pick(&["rk_spin_heel", "rk_low_sweep"], Some("rk_low_sweep".into()), "Dodge Spinning Heel")
                                }
                                (true, UnarmedStyle::TerasKasiEightLimbs) => {
                                    pick(&["rk_tk_jumpknee", "rk_knee", "rk_ua_low_punish"], Some("rk_knee".into()), "Dodge Flying Knee")
                                }
                                _ => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Dodge Sweep Counter"),
                            }
                        }
                    }
                    _ => None,
                };
            }
            // V4 Unarmed Kneeling Punish: when striking a GUARD BROKEN kneeling enemy with Heavy (`Y`),
            // route directly into `rk_ua_low_punish` (fallback `rk_low_sweep`) so the strike slams cleanly
            // into the kneeling opponent instead of kicking high over their head!
            if self.target_kneeling && path.last() == Some(&H) && !path.is_empty() && path.len() <= 5 {
                let valid_heavy_slot =
                    path.len() <= 4 || matches!(path, [L, H, L, L, H] | [L, L, H, L, H]);
                if valid_heavy_slot && (catalog.get(UNARMED_LOW_PUNISH_CLIP).is_some() || catalog.get("rk_low_sweep").is_some()) {
                    return pick(
                        &[UNARMED_LOW_PUNISH_CLIP, "rk_low_sweep"],
                        Some("rk_low_sweep".into()),
                        "Kneeling Low Punish",
                    );
                }
            }
            if self.unarmed_style_override {
                return self.resolve_unarmed_style_move(path, catalog);
            }
            let has_v2_or_v3_unarmed = catalog.get("rk_backfist").is_some()
                || catalog.get("rk_spin_heel").is_some()
                || catalog.get("rk_ua_teep").is_some()
                || catalog.get("rk_ua_palm").is_some()
                || catalog.get("rk_ua_hook").is_some();
            if !has_v2_or_v3_unarmed {
                // Preserves legacy 20-clip 4-hit unarmed chain: jab -> cross -> elbow -> knee -> roundhouse -> sweep,
                // while eliminating dead branches for mixed L/H weaves!
                return match path {
                    [L] => pick(&["rk_jab"], Some("rk_jab".into()), "Snap Jab"),
                    [L, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Muay Thai Elbow"),
                    [L, L, L, L] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [H, L] => pick(&["rk_jab", "rk_cross"], Some("rk_jab".into()), "Quick Counter Jab"),
                    [L, L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, H, L] => pick(&["rk_cross", "rk_jab"], Some("rk_cross".into()), "Flowing Cross"),
                    [L, H, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "Guard-Shatter Roundhouse"),
                    [H, H, L] => pick(&["rk_jab", "rk_cross"], Some("rk_jab".into()), "Recovery Snap Jab"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [L, L, H, L] => pick(&["rk_cross", "rk_elbow"], Some("rk_cross".into()), "Spinning Combo Reset"),
                    [L, L, L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [L, L, L, L, H, H] => pick(&["rk_low_sweep"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [H, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [_, _, L] => pick(&["rk_cross", "rk_elbow"], Some("rk_cross".into()), "Weave Cross"),
                    [_, _, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Weave Sweep"),
                    [_, _, _, L] => pick(&["rk_elbow", "rk_jab"], Some("rk_elbow".into()), "Weave Elbow"),
                    [_, _, _, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "Weave Roundhouse"),
                    [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse")
                    }
                    _ => None,
                };
            }
            // V3 Per-Form Unarmed Martial Arts Movesets (7 distinct disciplines with clean V2 fallbacks
            // and zero dead combo branches across all L/H weaves!).
            return match self.active_form {
                // Form I Shii-Cho: Boxing / Karate Basics
                ShiiCho => match path {
                    [L] => pick(&["rk_jab"], Some("rk_jab".into()), "Snap Jab"),
                    [L, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, L, L] => pick(&["rk_ua_teep", "rk_elbow"], Some("rk_elbow".into()), "Front Push Kick"),
                    [L, L, L, L] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Rising Uppercut"),
                    [H] => pick(&["rk_ua_hook", "rk_knee"], Some("rk_knee".into()), "Heavy Hook"),
                    [L, H] => pick(&["rk_low_sweep", "rk_backfist"], Some("rk_low_sweep".into()), "Low Leg Sweep"),
                    [H, L] => pick(&["rk_jab", "rk_cross"], Some("rk_jab".into()), "Feint Snap Jab"),
                    [L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [L, L, L, H] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
                    [H, H] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
                    [L, H, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], Some("rk_roundhouse".into()), "Guard-Shatter Heel"),
                    [H, H, L] => pick(&["rk_jab", "rk_cross"], Some("rk_jab".into()), "Recovery Snap Jab"),
                    [L, H, L, L] => pick(&["rk_ua_teep", "rk_elbow"], Some("rk_elbow".into()), "Front Push Kick"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_cross"], Some("rk_backfist".into()), "Spinning Backfist Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_ua_upper", "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
                    [_, _, L] => pick(&["rk_cross", "rk_jab"], Some("rk_cross".into()), "Counter Cross"),
                    [_, _, H] => pick(&["rk_roundhouse", "rk_ua_hook"], Some("rk_roundhouse".into()), "Heavy Roundhouse"),
                    [_, _, _, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Flow Backfist"),
                    [_, _, _, H] => pick(&["rk_ua_upper", "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
                    _ => None,
                },
                // Form II Makashi: Echani / Wing Chun Precision
                Makashi => match path {
                    [L] => pick(&["rk_ua_palm", "rk_jab"], Some("rk_jab".into()), "Echani Palm Thrust"),
                    [L, L] => pick(&["rk_jab", "rk_cross"], Some("rk_jab".into()), "Vertical Chain Punch"),
                    [L, L, L] => pick(&["rk_ua_palm", "rk_elbow"], Some("rk_elbow".into()), "Rib Spear Palm"),
                    [L, L, L, L] => pick(&["rk_ua_sidekick", "rk_roundhouse"], Some("rk_roundhouse".into()), "Echani Side Kick"),
                    [H] => pick(&["rk_ua_sidekick", "rk_knee"], Some("rk_knee".into()), "Needle Side-Thrust"),
                    [L, H] => pick(&["rk_backfist", "rk_low_sweep"], Some("rk_backfist".into()), "Precision Backfist"),
                    [H, L] => pick(&["rk_ua_palm", "rk_jab"], Some("rk_jab".into()), "Feint Palm Thrust"),
                    [L, L, H] => pick(&["rk_ua_sidekick", "rk_roundhouse"], Some("rk_roundhouse".into()), "Piercing Side Kick"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Head-Snap Kick"),
                    [H, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Head-Snap Kick"),
                    [L, H, L] => pick(&["rk_ua_palm", "rk_cross"], Some("rk_cross".into()), "Rib Spear Palm"),
                    [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], Some("rk_roundhouse".into()), "Echani Guard-Shatter"),
                    [H, H, L] => pick(&["rk_ua_palm", "rk_jab"], Some("rk_jab".into()), "Recovery Palm"),
                    [L, H, L, L] => pick(&["rk_jab", "rk_elbow"], Some("rk_elbow".into()), "Vertical Chain Punch"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_ua_palm"], Some("rk_backfist".into()), "Backfist Combo Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_ua_sidekick", "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Piercing Side Kick"),
                    [_, _, L] => pick(&["rk_jab", "rk_ua_palm"], Some("rk_jab".into()), "Chain Punch"),
                    [_, _, H] => pick(&["rk_ua_sidekick", "rk_roundhouse"], Some("rk_roundhouse".into()), "Piercing Side Kick"),
                    [_, _, _, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Precision Backfist"),
                    [_, _, _, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Head-Snap Kick"),
                    _ => None,
                },
                // Form III Soresu: Defensive Muay Thai / Counter
                Soresu => match path {
                    [L] => pick(&["rk_jab"], Some("rk_jab".into()), "Check Jab"),
                    [L, L] => pick(&["rk_elbow", "rk_cross"], Some("rk_elbow".into()), "Guard-Tight Elbow"),
                    [L, L, L] => pick(&["rk_ua_teep", "rk_cross"], Some("rk_cross".into()), "Defensive Teep"),
                    [L, L, L, L] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Counter Clinch Knee"),
                    [H] => pick(&["rk_ua_teep", "rk_knee"], Some("rk_knee".into()), "Space-Maker Teep"),
                    [L, H] => pick(&["rk_elbow", "rk_backfist"], Some("rk_elbow".into()), "Counter Sok Ti"),
                    [H, L] => pick(&["rk_jab", "rk_elbow"], Some("rk_jab".into()), "Check Recovery Jab"),
                    [L, L, H] => pick(&["rk_knee", "rk_low_sweep"], Some("rk_knee".into()), "Switch-Knee"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "Punish Roundhouse"),
                    [H, H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [L, H, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, H, H] => pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Counter Guard-Shatter"),
                    [H, H, L] => pick(&["rk_elbow", "rk_jab"], Some("rk_elbow".into()), "Guard-Tight Recovery"),
                    [L, H, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Guard-Tight Elbow"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Spinning Counter Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Punish Roundhouse"),
                    [_, _, L] => pick(&["rk_elbow", "rk_cross"], Some("rk_elbow".into()), "Counter Elbow"),
                    [_, _, H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [_, _, _, L] => pick(&["rk_backfist", "rk_jab"], Some("rk_backfist".into()), "Check Backfist"),
                    [_, _, _, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Punish Roundhouse"),
                    _ => None,
                },
                // Form IV Ataru: Taekwondo / Capoeira Acrobatics
                Ataru => match path {
                    [L] => pick(&["rk_ua_teep", "rk_jab"], Some("rk_jab".into()), "Snap Kick"),
                    [L, L] => pick(&["rk_backfist", "rk_cross"], Some("rk_backfist".into()), "Spinning Backfist"),
                    [L, L, L] => pick(&["rk_knee", "rk_elbow"], Some("rk_knee".into()), "Flying Switch-Knee"),
                    [L, L, L, L] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "360 Spinning Heel"),
                    [H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Leaping Knee"),
                    [L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Spinning Heel Whip"),
                    [H, L] => pick(&["rk_backfist", "rk_jab"], Some("rk_backfist".into()), "Spring-Off Backfist"),
                    [L, L, H] => pick(&["rk_ua_sidekick", "rk_roundhouse"], Some("rk_roundhouse".into()), "Aerial Side-Thrust"),
                    [L, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
                    [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
                    [L, H, L] => pick(&["rk_backfist", "rk_cross"], Some("rk_backfist".into()), "Spinning Backfist"),
                    [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Guard-Shatter"),
                    [H, H, L] => pick(&["rk_ua_teep", "rk_jab"], Some("rk_jab".into()), "Landing Snap Kick"),
                    [L, H, L, L] => pick(&["rk_knee", "rk_elbow"], Some("rk_knee".into()), "Flying Switch-Knee"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_low_sweep"], Some("rk_backfist".into()), "Acrobatic Backfist Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
                    [_, _, L] => pick(&["rk_backfist", "rk_ua_teep"], Some("rk_backfist".into()), "Whirling Backfist"),
                    [_, _, H] => pick(&["rk_ua_sidekick", "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Aerial Side-Thrust"),
                    [_, _, _, L] => pick(&["rk_knee", "rk_backfist"], Some("rk_knee".into()), "Flying Switch-Knee"),
                    [_, _, _, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
                    _ => None,
                },
                // Form V Shien / Djem So: Heavy Muay Thai / Kyokushin Power
                Shien => match path {
                    [L] => pick(&["rk_ua_hook", "rk_cross", "rk_jab"], Some("rk_cross".into()), "Heavy Power Hook"),
                    [L, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Body-Torque Cross"),
                    [L, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Crushing Elbow"),
                    [L, L, L, L] => pick(&["rk_roundhouse"], Some("rk_roundhouse".into()), "Bone-Breaker Roundhouse"),
                    [H] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Earthshaker Uppercut"),
                    [L, H] => pick(&["rk_knee", "rk_backfist"], Some("rk_knee".into()), "Clinch Power Knee"),
                    [H, L] => pick(&["rk_ua_hook", "rk_jab"], Some("rk_jab".into()), "Heavy Follow-Up Hook"),
                    [L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "Heavy Roundhouse"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
                    [H, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
                    [L, H, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Body-Torque Cross"),
                    [L, H, H] => pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Kyokushin Guard-Shatter"),
                    [H, H, L] => pick(&["rk_elbow", "rk_cross"], Some("rk_elbow".into()), "Recovery Crushing Elbow"),
                    [L, H, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Crushing Elbow"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Heavy Backfist Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
                    [_, _, L] => pick(&["rk_cross", "rk_elbow"], Some("rk_cross".into()), "Body-Torque Cross"),
                    [_, _, H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Clinch Power Knee"),
                    [_, _, _, L] => pick(&["rk_elbow", "rk_backfist"], Some("rk_elbow".into()), "Crushing Elbow"),
                    [_, _, _, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
                    _ => None,
                },
                // Form VI Niman: Silat / Wushu Flowing Art
                Niman => match path {
                    [L] => pick(&["rk_ua_palm", "rk_jab"], Some("rk_jab".into()), "Open-Palm Whip"),
                    [L, L] => pick(&["rk_low_sweep", "rk_cross"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, L, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Spinning Backfist"),
                    [L, L, L, L] => pick(&["rk_ua_palm", "rk_roundhouse"], Some("rk_roundhouse".into()), "Force-Palm Thrust"),
                    [H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, H] => pick(&["rk_ua_palm", "rk_backfist"], Some("rk_backfist".into()), "Flowing Palm Breaker"),
                    [H, L] => pick(&["rk_ua_palm", "rk_jab"], Some("rk_jab".into()), "Flowing Feint Palm"),
                    [L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
                    [L, L, L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Low Dragon Sweep"),
                    [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
                    [L, H, L] => pick(&["rk_low_sweep", "rk_cross"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], Some("rk_roundhouse".into()), "Silat Guard-Shatter"),
                    [H, H, L] => pick(&["rk_ua_palm", "rk_backfist"], Some("rk_backfist".into()), "Harmony Recovery Palm"),
                    [L, H, L, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Spinning Backfist"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_ua_palm"], Some("rk_backfist".into()), "Wushu Backfist Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
                    [_, _, L] => pick(&["rk_backfist", "rk_ua_palm"], Some("rk_backfist".into()), "Flowing Backfist"),
                    [_, _, H] => pick(&["rk_low_sweep", "rk_spin_heel"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [_, _, _, L] => pick(&["rk_ua_palm", "rk_backfist"], Some("rk_backfist".into()), "Force-Palm Reset"),
                    [_, _, _, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
                    _ => None,
                },
                // Form VII Juyo / Vaapad: Teras Kasi / Savage MMA Blitz
                Juyo => match path {
                    [L] => pick(&["rk_jab"], Some("rk_jab".into()), "Blitz Jab"),
                    [L, L] => pick(&["rk_ua_hook", "rk_cross"], Some("rk_cross".into()), "Savage Hook"),
                    [L, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Slashing Elbow"),
                    [L, L, L, L] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "360 Heel Finisher"),
                    [H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Ferocious Flying Knee"),
                    [L, H] => pick(&["rk_backfist", "rk_low_sweep"], Some("rk_backfist".into()), "Whirlwind Backfist"),
                    [H, L] => pick(&["rk_jab", "rk_ua_hook"], Some("rk_jab".into()), "Blitz Feint Jab"),
                    [L, L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Vicious Sweep"),
                    [L, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    [L, H, L] => pick(&["rk_ua_hook", "rk_cross"], Some("rk_cross".into()), "Savage Hook"),
                    [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Guard-Shatter"),
                    [H, H, L] => pick(&["rk_elbow", "rk_jab"], Some("rk_elbow".into()), "Relentless Recovery Elbow"),
                    [L, H, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Slashing Elbow"),
                    [L, L, H, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Frenzy Backfist Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    [_, _, L] => pick(&["rk_elbow", "rk_cross"], Some("rk_elbow".into()), "Slashing Elbow"),
                    [_, _, H] => pick(&["rk_knee", "rk_low_sweep"], Some("rk_knee".into()), "Ferocious Knee"),
                    [_, _, _, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Whirlwind Backfist"),
                    [_, _, _, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    _ => None,
                },
            };
        }

        // Action-timed vanilla KOTOR II studio mocap routing for all non-lightsaber melee weapons
        // (vibroblades, vibrocutters, swords, batons, staffs, double-blades, polearms, battleaxes,
        // dual melee). Falls back gracefully to custom clips if vanilla supermodels aren't loaded.
        if self.use_vanilla_melee_mocap
            && let Some(resolved) = self.resolve_vanilla_melee_mocap_move(path, from_evade, catalog)
        {
            return Some(resolved);
        }

        // Lightsaber / Melee branching combo tree:
        // 1) Dedicated Jar'Kai dual-wield (`rk_dw_*`) and Saberstaff / Double-Bladed (`rk_st_*`)
        //    trees take priority whenever those authored clips are present in the loaded pack,
        //    falling back gracefully to `rk_ls_*` if any clip is absent!
        let light = self.light_chain(catalog);
        let heavy = self.heavy_chain(catalog);
        let legacy_l = |idx: usize| light.get(idx).cloned();
        let legacy_h = |idx: usize| heavy.get(idx).or_else(|| heavy.first()).cloned();

        // 0) Dedicated Dual-Wield Melee / Twin Vibroblade (`rk_dwm_*`) choreography: grounded,
        //    weighted Echani-Mandalorian steel swordplay completely distinct from both vanilla
        //    `g4r1`/`g4a*` AND weightless Jedi Jar'Kai lightsabers (`rk_dw_*`).
        if self.wield == WeaponWield::DualWield
            && self.melee_archetype == MeleeWeaponArchetype::DualVibroblade
            && (catalog.get("rk_dwm_l1").is_some()
                || catalog.get("rk_dwm_l2").is_some()
                || catalog.get("rk_dwm_hvy").is_some()
                || catalog.get("rk_dwm_spin").is_some())
        {
            if from_evade {
                return match path {
                    [L] => pick(&["rk_dwm_l2", "rk_dwm_l1", "rk_dw_l1"], legacy_l(0), "Twin-Steel Counter-Rip"),
                    [H] => match self.melee_discipline {
                        MeleeDiscipline::Power => {
                            pick(&["rk_dwm_hvy", "rk_dwm_spin"], legacy_h(0), "Executioner Counter-Slam")
                        }
                        MeleeDiscipline::CriticalStrike => {
                            pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "Viper Steel Cyclone")
                        }
                        _ => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "Mandalorian Cyclone Counter"),
                    },
                    _ => None,
                };
            }
            return match self.melee_discipline {
                MeleeDiscipline::Power => match path {
                    [L] => pick(&["rk_dwm_l1", "rk_dwm_l3"], legacy_l(0), "Vanguard Twin-Edge Cleave"),
                    [L, L] => pick(&["rk_dwm_l2", "rk_dwm_l3"], legacy_l(1), "Heavy Off-Hand Ripper"),
                    [L, L, L] => pick(&["rk_dwm_l3", "rk_dwm_l4"], legacy_l(2), "Crushing Scissor Rend"),
                    [L, L, L, L] => pick(&["rk_dwm_hvy", "rk_dwm_l4"], legacy_l(3), "TWIN-STEEL EXECUTIONER"),
                    [H] => pick(&["rk_dwm_hvy", "rk_dwm_l3"], legacy_h(0), "Twin-Steel Executioner"),
                    [L, H] => pick(&["rk_dwm_hvy", "rk_dwm_l3"], legacy_h(0), "Crushing X-Sunder"),
                    [H, L] => pick(&["rk_dwm_l2", "rk_dwm_l1"], legacy_l(1), "Heavy Off-Hand Ripper"),
                    [L, L, H] => pick(&["rk_dwm_hvy", "rk_dwm_spin"], legacy_h(0), "Twin Guard-Shatter"),
                    [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "MANDALORIAN CYCLONE")
                    }
                    [L, H, L] | [H, H, L] => pick(&["rk_dwm_l1", "rk_dwm_l2"], legacy_l(0), "Counter Steel Hack"),
                    [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                        pick(&["rk_dwm_l4", "rk_dwm_l3"], legacy_l(2), "Mercenary Follow-Up")
                    }
                    [_, _, H] | [_, _, _, H] => pick(&["rk_dwm_hvy", "rk_dwm_spin"], legacy_h(0), "Twin-Steel Executioner"),
                    _ => None,
                },
                MeleeDiscipline::Flurry => match path {
                    [L] => pick(&["rk_dwm_l1", "rk_dwm_l2"], legacy_l(0), "Skirmisher Twin-Edge"),
                    [L, L] => pick(&["rk_dwm_l2", "rk_dwm_l3"], legacy_l(1), "Off-Hand Steel Ripper"),
                    [L, L, L] => pick(&["rk_dwm_l3", "rk_dwm_l4"], legacy_l(2), "Scissor Cross-Rend"),
                    [L, L, L, L] => pick(&["rk_dwm_spin", "rk_dwm_l4"], legacy_l(3), "MANDALORIAN CYCLONE"),
                    [H] => pick(&["rk_dwm_l3", "rk_dwm_hvy"], legacy_h(0), "Flurry Scissor Shear"),
                    [L, H] => pick(&["rk_dwm_spin", "rk_dwm_l4"], legacy_h(0), "Whirling Steel Barrage"),
                    [H, L] => pick(&["rk_dwm_l2", "rk_dwm_l1"], legacy_l(1), "Rapid Off-Hand Rip"),
                    [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "MANDALORIAN CYCLONE")
                    }
                    [L, H, L] | [H, H, L] => pick(&["rk_dwm_l2", "rk_dwm_l3"], legacy_l(1), "Steel Weave Riposte"),
                    [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                        pick(&["rk_dwm_l4", "rk_dwm_l3"], legacy_l(2), "Mercenary Guillotine")
                    }
                    [_, _, H] | [_, _, _, H] => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "Cyclone Finisher"),
                    _ => None,
                },
                MeleeDiscipline::CriticalStrike => match path {
                    [L] => pick(&["rk_dwm_l1", "rk_dwm_l2"], legacy_l(0), "Viper Steel Cleave"),
                    [L, L] => pick(&["rk_dwm_l2", "rk_dwm_l3"], legacy_l(1), "Surgical Off-Hand Rip"),
                    [L, L, L] => pick(&["rk_dwm_l3", "rk_dwm_l4"], legacy_l(2), "Scissor Artery Shear"),
                    [L, L, L, L] => pick(&["rk_dwm_l4", "rk_dwm_spin"], legacy_l(3), "MERCENARY GUILLOTINE"),
                    [H] => pick(&["rk_dwm_hvy", "rk_dwm_spin"], legacy_h(0), "Twin-Steel Executioner"),
                    [L, H] => pick(&["rk_dwm_hvy", "rk_dwm_l4"], legacy_h(0), "Twin-Steel Executioner"),
                    [H, L] => pick(&["rk_dwm_l2", "rk_dwm_l1"], legacy_l(1), "Backhand Steel Rip"),
                    [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "MANDALORIAN CYCLONE")
                    }
                    [L, H, L] | [H, H, L] => pick(&["rk_dwm_l1", "rk_dwm_l2"], legacy_l(0), "Predator Riposte"),
                    [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                        pick(&["rk_dwm_l3", "rk_dwm_l4"], legacy_l(2), "Twin-Steel Weave")
                    }
                    [_, _, H] | [_, _, _, H] => pick(&["rk_dwm_hvy", "rk_dwm_spin"], legacy_h(0), "Executioner Finish"),
                    _ => None,
                },
                MeleeDiscipline::Balanced => match path {
                    [L] => pick(&["rk_dwm_l1", "rk_dw_l1"], legacy_l(0), "Twin-Edge Cleave"),
                    [L, L] => pick(&["rk_dwm_l2", "rk_dw_l2"], legacy_l(1), "Off-Hand Ripper"),
                    [L, L, L] => pick(&["rk_dwm_l3", "rk_dw_l3"], legacy_l(2), "Scissor Cross-Rend"),
                    [L, L, L, L] => pick(&["rk_dwm_l4", "rk_dw_l4"], legacy_l(3), "Mercenary Guillotine"),
                    [H] => pick(&["rk_dwm_hvy", "rk_dw_hvy"], legacy_h(0), "Twin-Steel Executioner"),
                    [L, H] => pick(&["rk_dwm_hvy", "rk_dwm_l3"], legacy_h(0), "Twin Guard-Breaker"),
                    [H, L] => pick(&["rk_dwm_l2", "rk_dwm_l1"], legacy_l(1), "Off-Hand Counter-Rip"),
                    [L, L, H] => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "Mandalorian Cyclone"),
                    [L, L, L, H] => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "MANDALORIAN CYCLONE"),
                    [H, H] => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(1), "Twin-Steel Tempest"),
                    [L, H, L] => pick(&["rk_dwm_l2", "rk_dwm_l3"], legacy_l(1), "Alternating Steel Riposte"),
                    [L, H, H] => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "Twin Steel Guard-Shatter"),
                    [H, H, L] => pick(&["rk_dwm_l1", "rk_dwm_l2"], legacy_l(0), "Recovery Steel Cut"),
                    [L, H, L, L] => pick(&["rk_dwm_l3", "rk_dwm_l4"], legacy_l(2), "Scissor Blade Flurry"),
                    [L, L, H, L] => pick(&["rk_dwm_l4", "rk_dwm_l2"], legacy_l(2), "Cyclone Flow Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "MANDALORIAN CYCLONE")
                    }
                    [_, _, L] => pick(&["rk_dwm_l3", "rk_dwm_l2"], legacy_l(1), "Twin Steel Weave"),
                    [_, _, H] => pick(&["rk_dwm_hvy", "rk_dwm_spin"], legacy_h(0), "Twin-Steel Executioner"),
                    [_, _, _, L] => pick(&["rk_dwm_l4", "rk_dwm_l3"], legacy_l(2), "Mercenary Flow Reset"),
                    [_, _, _, H] => pick(&["rk_dwm_spin", "rk_dwm_hvy"], legacy_h(0), "MANDALORIAN CYCLONE"),
                    _ => None,
                },
            };
        }

        if self.wield == WeaponWield::DualWield
            && (catalog.get("rk_dw_l1").is_some()
                || catalog.get("rk_dw_l2").is_some()
                || catalog.get("rk_dw_hvy").is_some()
                || catalog.get("rk_dw_spin").is_some()
                || catalog.get("rk_dw_crit_l1").is_some())
        {
            let use_crit_dw = self.melee_discipline == MeleeDiscipline::CriticalStrike
                && (catalog.get("rk_dw_crit_l1").is_some()
                    || catalog.get("rk_dw_crit_hvy").is_some()
                    || catalog.get("rk_dw_crit_spin").is_some());
            if use_crit_dw {
                if from_evade {
                    return match path {
                        [L] => pick(&["rk_dw_crit_l1", "rk_dw_l1", "rk_ls_dodge_atk"], legacy_l(0), "Viper Counter-Slash"),
                        [H] => pick(&["rk_dw_crit_spin", "rk_dw_crit_hvy", "rk_dw_spin"], legacy_h(0), "Critical Cyclone Counter"),
                        _ => None,
                    };
                }
                return match path {
                    [L] => pick(&["rk_dw_crit_l1", "rk_dw_l1"], legacy_l(0), "Viper Throat Slash"),
                    [L, L] => pick(&["rk_dw_crit_l2", "rk_dw_l2"], legacy_l(1), "Surgical Rib-Rip"),
                    [L, L, L] => pick(&["rk_dw_crit_l3", "rk_dw_l3"], legacy_l(2), "Assassin Reverse Cyclone"),
                    [L, L, L, L] => pick(&["rk_dw_crit_spin", "rk_dw_l4"], legacy_l(3), "MASTER CRITICAL STRIKE"),
                    [H] => pick(&["rk_dw_crit_hvy", "rk_dw_hvy"], legacy_h(0), "Predator X-Execution"),
                    [L, H] => pick(&["rk_dw_crit_hvy", "rk_dw_hvy"], legacy_h(0), "Critical Scissor Break"),
                    [H, L] => pick(&["rk_dw_crit_l2", "rk_dw_crit_l1", "rk_dw_l2"], legacy_l(1), "Feint Backhand Rip"),
                    [L, L, H] => pick(&["rk_dw_crit_spin", "rk_dw_spin", "rk_dw_crit_hvy"], legacy_h(0), "Corkscrew Assassination"),
                    [L, L, L, H] => pick(&["rk_dw_crit_spin", "rk_dw_spin"], legacy_h(0), "MASTER CRITICAL STRIKE"),
                    [H, H] => pick(&["rk_dw_crit_spin", "rk_dw_spin", "rk_dw_crit_hvy"], legacy_h(1), "Twin X-Guillotine"),
                    [L, H, L] => pick(&["rk_dw_crit_l2", "rk_dw_crit_l3", "rk_dw_l3"], legacy_l(1), "Viper Riposte"),
                    [L, H, H] => pick(&["rk_dw_crit_spin", "rk_dw_crit_hvy"], legacy_h(0), "Critical Guard-Shatter"),
                    [H, H, L] => pick(&["rk_dw_crit_l1", "rk_dw_l1"], legacy_l(0), "Recovery Throat Cut"),
                    [L, H, L, L] => pick(&["rk_dw_crit_l3", "rk_dw_l3", "rk_dw_l4"], legacy_l(2), "Twin-Blade Weave"),
                    [L, L, H, L] => pick(&["rk_dw_crit_l3", "rk_dw_crit_l2"], legacy_l(2), "Cyclone Flow Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_dw_crit_spin", "rk_dw_spin"], legacy_h(0), "MASTER CRITICAL STRIKE")
                    }
                    [_, _, L] => pick(&["rk_dw_crit_l3", "rk_dw_crit_l2"], legacy_l(1), "Assassin X-Shear"),
                    [_, _, H] => pick(&["rk_dw_crit_hvy", "rk_dw_crit_spin"], legacy_h(0), "Predator X-Execution"),
                    [_, _, _, L] => pick(&["rk_dw_crit_spin", "rk_dw_crit_l3"], legacy_l(2), "Critical Flow Reset"),
                    [_, _, _, H] => pick(&["rk_dw_crit_spin", "rk_dw_spin"], legacy_h(0), "MASTER CRITICAL STRIKE"),
                    _ => None,
                };
            }
            if from_evade {
                return match path {
                    [L] => pick(&["rk_dw_l1", "rk_ls_dodge_atk", "rk_ls_l1"], legacy_l(0), "Jar'Kai Dash-Slash"),
                    [H] => pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_spin"], legacy_h(0), "Twin Cyclone Counter"),
                    _ => None,
                };
            }
            return match path {
                [L] => pick(&["rk_dw_l1", "rk_ls_l1"], legacy_l(0), "Jar'Kai Twin Slash"),
                [L, L] => pick(&["rk_dw_l2", "rk_ls_l2"], legacy_l(1), "Cross-Scissor Rend"),
                [L, L, L] => pick(&["rk_dw_l3", "rk_ls_l3"], legacy_l(2), "Twin-Arc Flurry"),
                [L, L, L, L] => pick(&["rk_dw_l4", "rk_ls_l4"], legacy_l(3), "Jar'Kai Rising Cross"),
                [H] => pick(&["rk_dw_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Twin X-Cleave"),
                [L, H] => pick(&["rk_dw_hvy", "rk_ls_hvy_up"], legacy_h(0), "Scissor Guard-Breaker"),
                [H, L] => pick(&["rk_dw_l2", "rk_dw_l1", "rk_ls_l2"], legacy_l(1), "Off-Hand Feint Cut"),
                [L, L, H] => pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_spin"], legacy_h(0), "Jar'Kai Twin Cyclone"),
                [L, L, L, H] => pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_spin"], legacy_h(0), "JAR'KAI VORTEX"),
                [H, H] => pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_spin"], legacy_h(1), "Twin-Blade Tempest"),
                [L, H, L] => pick(&["rk_dw_l2", "rk_dw_l3", "rk_ls_l2"], legacy_l(1), "Alternating Riposte"),
                [L, H, H] => pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Twin Guard-Shatter"),
                [H, H, L] => pick(&["rk_dw_l1", "rk_dw_l2", "rk_ls_l1"], legacy_l(0), "Recovery Twin Cut"),
                [L, H, L, L] => pick(&["rk_dw_l3", "rk_dw_l4", "rk_ls_l3"], legacy_l(2), "Cross-Blade Flurry"),
                [L, L, H, L] => pick(&["rk_dw_l3", "rk_dw_l2", "rk_ls_l3"], legacy_l(2), "Cyclone Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => {
                    pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_spin"], legacy_h(0), "JAR'KAI TEMPEST")
                }
                [_, _, L] => pick(&["rk_dw_l3", "rk_dw_l2", "rk_ls_l2"], legacy_l(1), "Twin Weave Slash"),
                [_, _, H] => pick(&["rk_dw_hvy", "rk_dw_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Scissor Cleave"),
                [_, _, _, L] => pick(&["rk_dw_l4", "rk_dw_l3", "rk_ls_l3"], legacy_l(2), "Jar'Kai Flow Reset"),
                [_, _, _, H] => pick(&["rk_dw_spin", "rk_dw_hvy", "rk_ls_hvy_spin"], legacy_h(0), "JAR'KAI VORTEX"),
                _ => None,
            };
        }

        if self.wield == WeaponWield::TwoHand
            && self.melee_archetype == MeleeWeaponArchetype::SingleEndedPolearm
            && (catalog.get("rk_pole_l1").is_some()
                || catalog.get("rk_pole_l2").is_some()
                || catalog.get("rk_pole_l3").is_some()
                || catalog.get("rk_pole_hvy").is_some())
        {
            if from_evade {
                return match path {
                    [L] => pick(&["rk_pole_l1", "rk_st_l1", "rk_ls_dodge_atk"], legacy_l(0), "Pike Counter-Thrust"),
                    [H] => pick(&["rk_pole_hvy", "rk_pole_l2", "rk_st_hvy"], legacy_h(0), "Halberd Sweep Counter"),
                    _ => None,
                };
            }
            return match self.melee_discipline {
                MeleeDiscipline::Power => match path {
                    [L] => pick(&["rk_pole_l2", "rk_pole_l1", "rk_st_l1"], legacy_l(0), "Vanguard Glaive Sweep"),
                    [L, L] => pick(&["rk_pole_hvy", "rk_pole_l3", "rk_st_hvy"], legacy_l(1), "Crushing Polearm Hew"),
                    [L, L, L] => pick(&["rk_pole_l1", "rk_pole_l2", "rk_st_l3"], legacy_l(2), "Driving Pike Thrust"),
                    [L, L, L, L] => pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_l(3), "HALBERD EXECUTION"),
                    [H] => pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "Sundering Pike Slam"),
                    [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                    | [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "HALBERD GUARD-CRUSH")
                    }
                    [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_pole_l1", "rk_pole_l2"], legacy_l(0), "Counter Pike Lunge"),
                    [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                        pick(&["rk_pole_l3", "rk_pole_l2"], legacy_l(2), "Rising Glaive Hook")
                    }
                    _ => None,
                },
                MeleeDiscipline::CriticalStrike => match path {
                    [L] => pick(&["rk_pole_l1", "rk_st_l1"], legacy_l(0), "Precision Pike Thrust"),
                    [L, L] => pick(&["rk_pole_l3", "rk_pole_l2", "rk_st_l2"], legacy_l(1), "Vital Hook-Slash"),
                    [L, L, L] => pick(&["rk_pole_l1", "rk_pole_l2", "rk_st_l3"], legacy_l(2), "Piercing Lunge"),
                    [L, L, L, L] => pick(&["rk_pole_hvy", "rk_pole_l3", "rk_st_hvy"], legacy_l(3), "HEART-SEEKER IMPALE"),
                    [H] | [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                    | [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "IMPALING SPEAR THRUST")
                    }
                    [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_pole_l3", "rk_pole_l1"], legacy_l(1), "Feint Shaft Hook"),
                    [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                        pick(&["rk_pole_l2", "rk_pole_l1"], legacy_l(2), "Sweeping Riposte")
                    }
                    _ => None,
                },
                MeleeDiscipline::Balanced | MeleeDiscipline::Flurry => match path {
                    [L] => pick(&["rk_pole_l1", "rk_st_l1"], legacy_l(0), "Pike Thrust"),
                    [L, L] => pick(&["rk_pole_l2", "rk_st_l2"], legacy_l(1), "Glaive Sweep"),
                    [L, L, L] => pick(&["rk_pole_l3", "rk_st_l3"], legacy_l(2), "Rising Pike Hook"),
                    [L, L, L, L] => pick(&["rk_pole_hvy", "rk_pole_l1", "rk_st_l4"], legacy_l(3), "Impaling Spear Finisher"),
                    [H] => pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "Halberd Overhead Cleave"),
                    [L, H] => pick(&["rk_pole_hvy", "rk_pole_l2", "rk_st_hvy"], legacy_h(0), "Pike Guard-Breaker"),
                    [H, L] => pick(&["rk_pole_l2", "rk_pole_l1", "rk_st_l2"], legacy_l(1), "Sweeping Counter"),
                    [L, L, H] => pick(&["rk_pole_hvy", "rk_pole_l3", "rk_st_hvy"], legacy_h(0), "Driving Spear Lunge"),
                    [L, L, L, H] => pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "FORCE PIKE EXECUTION"),
                    [H, H] => pick(&["rk_pole_hvy", "rk_pole_l2", "rk_st_hvy"], legacy_h(1), "Double Halberd Rend"),
                    [L, H, L] => pick(&["rk_pole_l1", "rk_pole_l3"], legacy_l(1), "Quick Shaft Thrust"),
                    [L, H, H] => pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "Polearm Guard-Shatter"),
                    [H, H, L] => pick(&["rk_pole_l1", "rk_pole_l2"], legacy_l(0), "Recovery Thrust"),
                    [L, H, L, L] => pick(&["rk_pole_l3", "rk_pole_l2"], legacy_l(2), "Rising Glaive Hook"),
                    [L, L, H, L] => pick(&["rk_pole_l2", "rk_pole_l3"], legacy_l(2), "Sweeping Flow Reset"),
                    [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "FORCE PIKE EXECUTION")
                    }
                    [_, _, L] => pick(&["rk_pole_l2", "rk_pole_l3"], legacy_l(1), "Glaive Weave"),
                    [_, _, H] => pick(&["rk_pole_hvy", "rk_pole_l2"], legacy_h(0), "Halberd Cleave"),
                    [_, _, _, L] => pick(&["rk_pole_l3", "rk_pole_l1"], legacy_l(2), "Pike Flow Reset"),
                    [_, _, _, H] => pick(&["rk_pole_hvy", "rk_st_hvy"], legacy_h(0), "FORCE PIKE EXECUTION"),
                    _ => None,
                },
            };
        }

        if self.wield == WeaponWield::TwoHand
            && (catalog.get("rk_st_l1").is_some()
                || catalog.get("rk_st_l2").is_some()
                || catalog.get("rk_st_hvy").is_some()
                || catalog.get("rk_st_spin").is_some())
        {
            if from_evade {
                return match path {
                    [L] => pick(&["rk_st_l1", "rk_ls_dodge_atk", "rk_ls_l1"], legacy_l(0), "Saberstaff Snap-Sweep"),
                    [H] => pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_spin"], legacy_h(0), "Saberstaff Pinwheel Counter"),
                    _ => None,
                };
            }
            match self.melee_discipline {
                MeleeDiscipline::Power => {
                    return match path {
                        [L] => pick(&["rk_st_l2", "rk_st_l1"], legacy_l(0), "Vanguard Heavy Sweep"),
                        [L, L] => pick(&["rk_st_hvy", "rk_st_l3"], legacy_l(1), "Crushing Staff Overhead"),
                        [L, L, L] => pick(&["rk_st_l4", "rk_st_l2"], legacy_l(2), "Double-End Sundering Cut"),
                        [L, L, L, L] => pick(&["rk_st_hvy", "rk_st_spin"], legacy_l(3), "VANGUARD STAFF SLAM"),
                        [H] => pick(&["rk_st_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Crushing Overhead Slam"),
                        [L, H] | [L, L, H] | [H, H] | [L, H, H] | [_, _, H] => {
                            pick(&["rk_st_hvy", "rk_st_spin"], legacy_h(0), "Staff Guard-Crush")
                        }
                        [L, L, L, H] | [_, _, _, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_st_spin", "rk_st_hvy"], legacy_h(0), "POWER CYCLONE FINISHER")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_st_l1", "rk_st_l2"], legacy_l(0), "Heavy Counter Sweep"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_st_l3", "rk_st_l4"], legacy_l(2), "Power Pole Flow")
                        }
                        _ => None,
                    };
                }
                MeleeDiscipline::Flurry => {
                    return match path {
                        [L] => pick(&["rk_st_l1", "rk_ls_l1"], legacy_l(0), "Flurry Staff Whip"),
                        [L, L] => pick(&["rk_st_l3", "rk_st_l2"], legacy_l(1), "Whirling Double-Arc"),
                        [L, L, L] => pick(&["rk_st_l2", "rk_st_l4"], legacy_l(2), "Rapid Reverse Slash"),
                        [L, L, L, L] => pick(&["rk_st_spin", "rk_st_l4"], legacy_l(3), "SKIRMISHER PINWHEEL"),
                        [H] => pick(&["rk_st_spin", "rk_st_hvy"], legacy_h(0), "Whirlwind Opener"),
                        [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_st_spin", "rk_st_hvy"], legacy_h(0), "FLURRY VORTEX")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_st_l3", "rk_st_l1"], legacy_l(1), "Spinning Feint"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_st_l4", "rk_st_l2"], legacy_l(2), "Continuous Figure-8")
                        }
                        _ => None,
                    };
                }
                MeleeDiscipline::CriticalStrike => {
                    return match path {
                        [L] => pick(&["rk_st_l3", "rk_st_l1"], legacy_l(0), "Feint Twin-Flourish"),
                        [L, L] => pick(&["rk_st_l4", "rk_st_l2"], legacy_l(1), "Surgical Pole Rip"),
                        [L, L, L] => pick(&["rk_st_l2", "rk_st_l3"], legacy_l(2), "Reverse Blindside Cut"),
                        [L, L, L, L] => pick(&["rk_st_hvy", "rk_st_spin"], legacy_l(3), "CRITICAL STAFF EXECUTION"),
                        [H] => pick(&["rk_st_hvy", "rk_st_spin"], legacy_h(0), "Vital Sundering Drop"),
                        [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_st_spin", "rk_st_hvy"], legacy_h(0), "DIRTY DUELIST CYCLONE")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_st_l4", "rk_st_l1"], legacy_l(1), "Counter Pole-Rip"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_st_l3", "rk_st_l2"], legacy_l(2), "Predatory Staff Feint")
                        }
                        _ => None,
                    };
                }
                MeleeDiscipline::Balanced => {}
            }
            return match path {
                [L] => pick(&["rk_st_l1", "rk_ls_l1"], legacy_l(0), "Saberstaff Sweep"),
                [L, L] => pick(&["rk_st_l2", "rk_ls_l2"], legacy_l(1), "Reverse Pole Slash"),
                [L, L, L] => pick(&["rk_st_l3", "rk_ls_l3"], legacy_l(2), "Twin-Emitter Flourish"),
                [L, L, L, L] => pick(&["rk_st_l4", "rk_ls_l4"], legacy_l(3), "Figure-8 Pole Rip"),
                [H] => pick(&["rk_st_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Double-Edge Overhead"),
                [L, H] => pick(&["rk_st_hvy", "rk_ls_hvy_up"], legacy_h(0), "Staff Guard-Crush"),
                [H, L] => pick(&["rk_st_l2", "rk_st_l1", "rk_ls_l2"], legacy_l(1), "Lower-Blade Feint"),
                [L, L, H] => pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_spin"], legacy_h(0), "Maul Pinwheel"),
                [L, L, L, H] => pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_spin"], legacy_h(0), "SABERSTAFF CYCLONE"),
                [H, H] => pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_spin"], legacy_h(1), "Twin-Blade Pinwheel"),
                [L, H, L] => pick(&["rk_st_l2", "rk_st_l3", "rk_ls_l2"], legacy_l(1), "Flowing Reverse Sweep"),
                [L, H, H] => pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Polearm Guard-Shatter"),
                [H, H, L] => pick(&["rk_st_l1", "rk_st_l2", "rk_ls_l1"], legacy_l(0), "Recovery Staff Cut"),
                [L, H, L, L] => pick(&["rk_st_l3", "rk_st_l4", "rk_ls_l3"], legacy_l(2), "Twin-Emitter Flourish"),
                [L, L, H, L] => pick(&["rk_st_l3", "rk_st_l2", "rk_ls_l3"], legacy_l(2), "Pinwheel Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => {
                    pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_spin"], legacy_h(0), "MAUL CYCLONE FINISHER")
                }
                [_, _, L] => pick(&["rk_st_l3", "rk_st_l2", "rk_ls_l2"], legacy_l(1), "Polearm Weave"),
                [_, _, H] => pick(&["rk_st_hvy", "rk_st_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Double-Edge Cleave"),
                [_, _, _, L] => pick(&["rk_st_l4", "rk_st_l3", "rk_ls_l3"], legacy_l(2), "Saberstaff Reset"),
                [_, _, _, H] => pick(&["rk_st_spin", "rk_st_hvy", "rk_ls_hvy_spin"], legacy_h(0), "SABERSTAFF CYCLONE"),
                _ => None,
            };
        }

        // Dedicated 1H weapon-archetype choreography (Stun Baton / Short Blade & Heavy Battleaxe)
        // plus Non-Jedi 1H MeleeDiscipline differentiation (`Power` / `Flurry` / `CriticalStrike`).
        if self.wield == WeaponWield::OneHand {
            if self.melee_archetype == MeleeWeaponArchetype::BatonShortBlade
                && (catalog.get("rk_baton_l1").is_some()
                    || catalog.get("rk_baton_l2").is_some()
                    || catalog.get("rk_baton_hvy").is_some())
            {
                if from_evade {
                    return match path {
                        [L] => pick(&["rk_baton_l1", "rk_mak_l1", "rk_ls_dodge_atk"], legacy_l(0), "Snap Baton Counter"),
                        [H] => pick(&["rk_baton_hvy", "rk_baton_l2", "rk_mak_heartpiercer"], legacy_h(0), "Shock-Slam Counter"),
                        _ => None,
                    };
                }
                return match self.melee_discipline {
                    MeleeDiscipline::Power => match path {
                        [L] => pick(&["rk_baton_l1", "rk_mak_l1"], legacy_l(0), "Heavy Baton Crack"),
                        [L, L] => pick(&["rk_baton_hvy", "rk_baton_l2"], legacy_l(1), "Crushing Baton Slam"),
                        [L, L, L] => pick(&["rk_baton_l2", "rk_baton_l1"], legacy_l(2), "Backhand Jaw-Break"),
                        [L, L, L, L] => pick(&["rk_baton_hvy", "rk_baton_l2"], legacy_l(3), "OVERHEAD SHOCK-SLAM"),
                        [H] | [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_baton_hvy", "rk_ls_hvy_up"], legacy_h(0), "SHOCK-BATON SLAM")
                        }
                        [H, L] | [L, H, L] | [H, H, L] | [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_baton_l2", "rk_baton_l1"], legacy_l(1), "Reverse Baton Whip")
                        }
                        _ => None,
                    },
                    MeleeDiscipline::CriticalStrike => match path {
                        [L] => pick(&["rk_baton_l2", "rk_mak_l1"], legacy_l(0), "Feint Knife-Whip"),
                        [L, L] => pick(&["rk_baton_l1", "rk_mak_l2"], legacy_l(1), "Quick Rib-Slash"),
                        [L, L, L] => pick(&["rk_mak_heartpiercer", "rk_baton_hvy"], legacy_l(2), "Precision Vital Lunge"),
                        [L, L, L, L] => pick(&["rk_baton_hvy", "rk_mak_heartpiercer"], legacy_l(3), "SURGICAL EXECUTION"),
                        [H] | [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_baton_hvy", "rk_mak_heartpiercer"], legacy_h(0), "CRITICAL LUNGE SLAM")
                        }
                        [H, L] | [L, H, L] | [H, H, L] | [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_baton_l1", "rk_baton_l2"], legacy_l(0), "Quick Snap Slash")
                        }
                        _ => None,
                    },
                    MeleeDiscipline::Balanced | MeleeDiscipline::Flurry => match path {
                        [L] => pick(&["rk_baton_l1", "rk_mak_l1"], legacy_l(0), "Quick Baton Crack"),
                        [L, L] => pick(&["rk_baton_l2", "rk_mak_l2"], legacy_l(1), "Reverse Whip Slash"),
                        [L, L, L] => pick(&["rk_baton_l1", "rk_mak_l1"], legacy_l(2), "Snap Forehand"),
                        [L, L, L, L] => pick(&["rk_baton_hvy", "rk_baton_l2"], legacy_l(3), "Driving Shock Finisher"),
                        [H] | [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_baton_hvy", "rk_mak_heartpiercer", "rk_ls_hvy_up"], legacy_h(0), "Overhead Shock-Slam")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_baton_l1", "rk_baton_l2"], legacy_l(0), "Quick Counter Crack"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_baton_l2", "rk_baton_l1"], legacy_l(1), "Backhand Whip Reset")
                        }
                        _ => None,
                    },
                };
            }

            if self.melee_archetype == MeleeWeaponArchetype::HeavyAxe
                && (catalog.get("rk_axe_l1").is_some() || catalog.get("rk_axe_hvy").is_some())
            {
                if from_evade {
                    return match path {
                        [L] => pick(&["rk_axe_l1", "rk_djm_l1", "rk_ls_dodge_atk"], legacy_l(0), "Counter Battleaxe Hack"),
                        [H] => pick(&["rk_axe_hvy", "rk_djm_avalanche", "rk_djm_hvy"], legacy_h(0), "Executioner Counter Cleave"),
                        _ => None,
                    };
                }
                return match path {
                    [L] => pick(&["rk_axe_l1", "rk_djm_l1"], legacy_l(0), "Battleaxe Diagonal Hack"),
                    [L, L] => pick(&["rk_djm_counter", "rk_ls_l2", "rk_axe_l1"], legacy_l(1), "Heavy Reverse Hew"),
                    [L, L, L] => pick(&["rk_axe_l1", "rk_djm_l1"], legacy_l(2), "Brutal Chop"),
                    [L, L, L, L] => pick(&["rk_axe_hvy", "rk_djm_avalanche", "rk_ls_hvy_cleave"], legacy_l(3), "EXECUTIONER CLEAVE"),
                    [H] => pick(&["rk_axe_hvy", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Overhead Axe Cleave"),
                    [L, H] | [L, L, H] | [H, H] | [L, H, H] | [_, _, H] => {
                        pick(&["rk_axe_hvy", "rk_djm_avalanche", "rk_ls_hvy_cleave"], legacy_h(0), "Guard-Shatter Axe Slam")
                    }
                    [L, L, L, H] | [_, _, _, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                        pick(&["rk_axe_hvy", "rk_djm_avalanche", "rk_djm_hvy"], legacy_h(0), "WARLORD EXECUTION")
                    }
                    [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_axe_l1", "rk_djm_l1"], legacy_l(0), "Counter Hack"),
                    [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                        pick(&["rk_djm_counter", "rk_axe_l1", "rk_ls_l2"], legacy_l(1), "Sweeping Axe Reset")
                    }
                    _ => None,
                };
            }

            // Non-Jedi 1H Standard Sword / Vibrosword discipline routing (`Power` / `Flurry` / `CriticalStrike`)
            // so changing Vanguard Power / Skirmisher Flurry / Dirty Duelist Crit visibly changes 1H swordplay!
            if self.melee_discipline != MeleeDiscipline::Balanced && catalog.get("rk_ls_l1").is_some() {
                if from_evade {
                    return match self.melee_discipline {
                        MeleeDiscipline::Power => match path {
                            [L] => pick(&["rk_djm_l1", "rk_ls_dodge_atk"], legacy_l(0), "Vanguard Counter Hew"),
                            [H] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Vanguard Sundering Counter"),
                            _ => None,
                        },
                        MeleeDiscipline::Flurry => match path {
                            [L] => pick(&["rk_ls_dodge_atk", "rk_ls_l1"], legacy_l(0), "Skirmisher Dash-Cut"),
                            [H] => pick(&["rk_juyo_spin", "rk_ls_hvy_spin"], legacy_h(0), "Skirmisher Cyclone Counter"),
                            _ => None,
                        },
                        MeleeDiscipline::CriticalStrike => match path {
                            [L] => pick(&["rk_mak_l1", "rk_ls_dodge_atk"], legacy_l(0), "Duelist Counter Flick"),
                            [H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "Vital Riposte Lunge"),
                            _ => None,
                        },
                        MeleeDiscipline::Balanced => None,
                    };
                }
                return match self.melee_discipline {
                    MeleeDiscipline::Power => match path {
                        [L] => pick(&["rk_djm_l1", "rk_axe_l1", "rk_ls_l1"], legacy_l(0), "Vanguard Power Hew"),
                        [L, L] => pick(&["rk_djm_counter", "rk_ls_l2"], legacy_l(1), "Heavy Cross-Cleave"),
                        [L, L, L] => pick(&["rk_axe_l1", "rk_djm_l1", "rk_ls_l3"], legacy_l(2), "Crushing Shoulder Cut"),
                        [L, L, L, L] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_l(3), "VANGUARD SUNDER"),
                        [H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Vanguard Overhead Slam"),
                        [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "POWER GUARD-CRUSH")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_djm_counter", "rk_djm_l1"], legacy_l(1), "Heavy Counter Hew"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_djm_l1", "rk_ls_l2"], legacy_l(1), "Vanguard Flow Chop")
                        }
                        _ => None,
                    },
                    MeleeDiscipline::Flurry => match path {
                        [L] => pick(&["rk_ls_l1"], legacy_l(0), "Skirmisher Slash"),
                        [L, L] => pick(&["rk_juyo_flurry", "rk_ls_l2"], legacy_l(1), "Rapid Double-Cut"),
                        [L, L, L] => pick(&["rk_ls_l3", "rk_ls_l2"], legacy_l(2), "Whirling Flurry"),
                        [L, L, L, L] => pick(&["rk_juyo_spin", "rk_ls_l4"], legacy_l(3), "SKIRMISHER CYCLONE"),
                        [H] => pick(&["rk_ls_hvy_spin", "rk_juyo_spin"], legacy_h(0), "Whirlwind Sweep"),
                        [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_juyo_spin", "rk_ls_hvy_spin"], legacy_h(0), "SKIRMISHER TEMPEST")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_juyo_flurry", "rk_ls_l2"], legacy_l(1), "Quick Riposte Cut"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_ls_l3", "rk_ls_l4"], legacy_l(2), "Flurry Flow Reset")
                        }
                        _ => None,
                    },
                    MeleeDiscipline::CriticalStrike => match path {
                        [L] => pick(&["rk_mak_l1", "rk_ls_l1"], legacy_l(0), "Duelist Feint Cut"),
                        [L, L] => pick(&["rk_mak_l2", "rk_ls_l2"], legacy_l(1), "Dirty Riposte Slash"),
                        [L, L, L] => pick(&["rk_ls_dodge_atk", "rk_mak_l1"], legacy_l(2), "Blindside Lunging Cut"),
                        [L, L, L, L] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_l(3), "CRITICAL HEART-PIERCE"),
                        [H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "Vital Lunge Thrust"),
                        [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                        | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "DIRTY DUELIST PIERCE")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["rk_mak_l2", "rk_mak_l1"], legacy_l(1), "Feint Follow-Up"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["rk_mak_l1", "rk_ls_dodge_atk"], legacy_l(0), "Surgical Reset")
                        }
                        _ => None,
                    },
                    MeleeDiscipline::Balanced => unreachable!(),
                };
            }
        }

        // Lightsaber branching combo tree (V3 Per-Form Armed Movesets with seamless V2 & 20-clip fallback!).
        let has_v2_saber = catalog.get("rk_ls_l1").is_some();
        if from_evade {
            return match path {
                [L] | [H] => pick(
                    &["rk_ls_dodge_atk", "rk_juyo_l1", "rk_sor_l1"],
                    light.first().cloned(),
                    "Dash-Slash Counter",
                ),
                _ => None,
            };
        }

        let is_juyo_like = matches!(self.active_form, Juyo | Ataru | Shien);

        if !has_v2_saber {
            return match path {
                [L] => legacy_l(0).map(|clip| ResolvedStrike { clip, display_name: "Diagonal Cut" }),
                [L, L] => legacy_l(1).map(|clip| ResolvedStrike { clip, display_name: "Reverse Sweep" }),
                [L, L, L] => {
                    if let Some(clip) = legacy_l(2) {
                        Some(ResolvedStrike { clip, display_name: "Obi-Ani Twirl" })
                    } else if catalog.get("rk_juyo_l1").is_some() && !is_juyo_like {
                        Some(ResolvedStrike { clip: "rk_juyo_l1".into(), display_name: "Obi-Ani Twirl" })
                    } else if catalog.get("rk_juyo_spin").is_some() {
                        Some(ResolvedStrike { clip: "rk_juyo_spin".into(), display_name: "Obi-Ani Twirl" })
                    } else {
                        None
                    }
                }
                [L, L, L, L] => pick(&["rk_ls_l4", "rk_juyo_spin", "rk_sor_hvy"], legacy_l(0), "Rising Flourish"),
                [L, H] => pick(&["rk_ls_hvy_up", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(0), "Ataru Uppercut"),
                [H, L] => pick(&["rk_juyo_l1", "rk_sor_l1"], legacy_l(0), "Pommel Feint Cut"),
                [L, L, H] => pick(&["rk_ls_hvy_spin", "rk_juyo_spin", "rk_sor_hvy"], legacy_h(0), "Maul Whirlwind"),
                [L, H, L] => pick(&["rk_sor_l2", "rk_juyo_l1"], legacy_l(1).or_else(|| legacy_l(0)), "Flow Counter Cut"),
                [L, H, H] => pick(&["rk_juyo_spin", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(0), "Guard-Shatter Cleave"),
                [H, H, L] => pick(&["rk_sor_l1", "rk_juyo_l1"], legacy_l(0), "Heavy Recovery Cut"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(0), "Djem So Cleave"),
                [L, L, H, L] => pick(&["rk_sor_l2", "rk_juyo_l1"], legacy_l(1).or_else(|| legacy_l(0)), "Spinning Flow Reset"),
                [H] => {
                    let name = match self.active_form {
                        Makashi => "Makashi Needle Lunge",
                        Juyo | Ataru => "Maul Whirlwind",
                        _ => "Djem So Cleave",
                    };
                    legacy_h(0).map(|clip| ResolvedStrike { clip, display_name: name })
                }
                [H, H] => pick(&["rk_ls_hvy_up", "rk_juyo_spin", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(1), "Ataru Uppercut"),
                [_, _, L] | [_, _, _, L] => pick(&["rk_sor_l2", "rk_juyo_l1"], legacy_l(0), "Flowing Cut"),
                [_, _, H] | [_, _, _, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                    pick(&["rk_juyo_spin", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(0), "Guard-Shatter Cleave")
                }
                _ => None,
            };
        }

        // V3 Per-Form Lightsaber Movesets (all 7 forms have distinct clip sequences, move identities,
        // and ZERO dead branches across all L/H weaves!).
        match self.active_form {
            // Form I Shii-Cho (tempo 0.86)
            ShiiCho => match path {
                [L] => pick(&["rk_ls_l1"], legacy_l(0), "Diagonal Cut"),
                [L, L] => pick(&["rk_ls_l2"], legacy_l(1), "Reverse Sweep"),
                [L, L, L] => pick(&["rk_ls_l3"], legacy_l(2), "Wide Sweep"),
                [L, L, L, L] => pick(&["rk_ls_l4"], None, "Rising Flourish"),
                [H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Shii-Cho Heavy Arc"),
                [L, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(0), "Rising Breaker"),
                [H, L] => pick(&["rk_ls_l2", "rk_ls_l1"], legacy_l(1), "Pommel Feint Cut"),
                [L, L, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Sarlacc Crowd Sweep"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Disarming Cleave"),
                [H, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(1), "Rising Breaker"),
                [L, H, L] => pick(&["rk_ls_l2"], legacy_l(1), "Reverse Sweep"),
                [L, H, H] => pick(&["rk_ls_hvy_cleave", "rk_djm_hvy", "rk_ls_hvy_spin"], legacy_h(0), "Guard-Shatter Cleave"),
                [H, H, L] => pick(&["rk_ls_l1", "rk_ls_l2"], legacy_l(0), "Recovery Cut"),
                [L, H, L, L] => pick(&["rk_ls_l3"], legacy_l(2), "Wide Sweep"),
                [L, L, H, L] => pick(&["rk_ls_l3", "rk_ls_l2"], legacy_l(2), "Spinning Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Disarming Cleave"),
                [_, _, L] => pick(&["rk_ls_l2", "rk_ls_l3"], legacy_l(1), "Balanced Sweep"),
                [_, _, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Sarlacc Crowd Sweep"),
                [_, _, _, L] => pick(&["rk_ls_l3", "rk_ls_l4"], legacy_l(2), "Wide Flow Cut"),
                [_, _, _, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Disarming Cleave"),
                _ => None,
            },
            // Form II Makashi (V4 tempo 0.90 — strictly ONE-HANDED precision fencing & HEART PIERCER!)
            Makashi => match path {
                [L] => pick(&["rk_mak_l1", "rk_ls_l1"], legacy_l(0), "Makashi Flick-Cut"),
                [L, L] => pick(&["rk_mak_l2", "rk_ls_l2"], legacy_l(1), "Duelist Riposte"),
                [L, L, L] => pick(&["rk_mak_l1", "rk_ls_l3"], legacy_l(2), "Precision Flourish"),
                [L, L, L, L] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], None, "Needle Salvo"),
                [H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "Needle Lunge"),
                [L, H] => pick(&["rk_mak_heartpiercer", "rk_mak_l2", "rk_ls_hvy_thrust"], legacy_h(0), "Heart Piercer"),
                [H, L] => pick(&["rk_mak_l1", "rk_ls_l1"], legacy_l(0), "Pommel Feint Flick"),
                [L, L, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "HEART PIERCER"),
                [L, L, L, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "HEART PIERCER"),
                [H, H] => pick(&["rk_mak_heartpiercer", "rk_mak_l2"], legacy_h(1), "Duelist Piercer"),
                [L, H, L] => pick(&["rk_mak_l1", "rk_ls_l1"], legacy_l(0), "En-Garde Press"),
                [L, H, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "Guard-Shatter Lunge"),
                [H, H, L] => pick(&["rk_mak_l2", "rk_ls_l2"], legacy_l(1), "En-Garde Recovery Cut"),
                [L, H, L, L] => pick(&["rk_mak_l2", "rk_ls_l2"], legacy_l(1), "Riposte Bind"),
                [L, L, H, L] => pick(&["rk_mak_l1", "rk_mak_l2"], legacy_l(2), "Duelist Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "HEART PIERCER"),
                [_, _, L] => pick(&["rk_mak_l2", "rk_mak_l1"], legacy_l(1), "Riposte Feint"),
                [_, _, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "Needle Lunge"),
                [_, _, _, L] => pick(&["rk_mak_l1", "rk_mak_l2"], legacy_l(2), "Precision Reset"),
                [_, _, _, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust"], legacy_h(0), "HEART PIERCER"),
                _ => None,
            },
            // Form III Soresu (V4 tempo 0.82 — tight defensive blade-orbits with rk_sor_orbit!)
            Soresu => match path {
                [L] => pick(&["rk_ls_l1"], legacy_l(0), "Tight Deflect-Cut"),
                [L, L] => pick(&["rk_sor_orbit", "rk_ls_l2"], legacy_l(1), "Soresu Blade-Orbit"),
                [L, L, L] => pick(&["rk_ls_l3"], legacy_l(2), "Obi-Ani Twirl"),
                [L, L, L, L] => pick(&["rk_ls_l4"], None, "Soresu Reset"),
                [H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(0), "Counter-Lift"),
                [L, H] => pick(&["rk_sor_orbit", "rk_ls_l3", "rk_ls_hvy_up"], legacy_h(0), "Blade-Orbit Counter"),
                [H, L] => pick(&["rk_sor_orbit", "rk_ls_l2"], legacy_l(1), "Pommel Orbit Cut"),
                [L, L, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Defensive Clear"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Soresu Punisher"),
                [H, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_spin"], legacy_h(1), "Soresu Punisher"),
                [L, H, L] => pick(&["rk_ls_l2"], legacy_l(1), "Compact Counter"),
                [L, H, H] => pick(&["rk_ls_hvy_cleave", "rk_djm_hvy", "rk_ls_hvy_spin"], legacy_h(0), "Bastion Guard-Shatter"),
                [H, H, L] => pick(&["rk_sor_orbit", "rk_ls_l1"], legacy_l(0), "Bastion Recovery Cut"),
                [L, H, L, L] => pick(&["rk_sor_orbit", "rk_ls_l4", "rk_ls_l3"], legacy_l(2), "Orbit Reset"),
                [L, L, H, L] => pick(&["rk_sor_orbit", "rk_ls_l3"], legacy_l(2), "Orbit Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Soresu Bastion"),
                [_, _, L] => pick(&["rk_ls_l2", "rk_sor_orbit"], legacy_l(1), "Compact Deflect"),
                [_, _, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Defensive Clear"),
                [_, _, _, L] => pick(&["rk_sor_orbit", "rk_ls_l3"], legacy_l(2), "Orbit Reset"),
                [_, _, _, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Soresu Punisher"),
                _ => None,
            },
            // Form IV Ataru (Acrobatic Way of the Hawk-Bat — diversified parabolic leaps, cyclone spins,
            // evasive backflip slash, and somersault finishers!)
            Ataru => match path {
                [L] => pick(&["rk_ls_l2", "rk_ls_l1"], legacy_l(0), "Swift Rising Cut"),
                [L, L] => pick(&["rk_ata_spin", "rk_ls_l3", "rk_ls_l2"], legacy_l(1), "Ataru Cyclone Cut"),
                [L, L, L] => pick(&["rk_ata_butterfly", "rk_ata_leap", "rk_ls_l4"], legacy_l(2), "Hawk-Bat Leaping Slash"),
                [L, L, L, L] => pick(&["rk_ata_somersault", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ls_l4"], None, "Ataru Somersault Slam"),
                [H] => pick(&["rk_ata_leap", "rk_ata_somersault", "rk_ls_hvy_up"], legacy_h(0), "Hawk-Bat Pounce"),
                [L, H] => pick(&["rk_ata_butterfly", "rk_ata_spin", "rk_ls_hvy_up", "rk_ata_leap"], legacy_h(0), "Hawk-Bat Aerial Slash"),
                [H, L] => pick(&["rk_ata_spin", "rk_ls_l2", "rk_ls_l1"], legacy_l(0), "Spring-Off Cyclone"),
                [L, L, H] => pick(&["rk_ata_backflip", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ls_hvy_up"], legacy_h(0), "Backflip Evasive Slash"),
                [L, L, L, H] => pick(&["rk_ata_somersault", "rk_ata_leap", "rk_ls_hvy_cleave"], legacy_h(0), "Falling Hawk-Bat Flip"),
                [H, H] => pick(&["rk_ata_backflip", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(1), "Hawk-Bat Backflip"),
                [L, H, L] => pick(&["rk_ls_l3", "rk_ls_l2"], legacy_l(1), "Whirling Obi-Ani"),
                [L, H, H] => pick(&["rk_ata_somersault", "rk_ata_leap", "rk_ls_hvy_cleave"], legacy_h(0), "Somersault Guard-Shatter"),
                [H, H, L] => pick(&["rk_ls_l2", "rk_ls_l3"], legacy_l(1), "Vault Recovery Cut"),
                [L, H, L, L] => pick(&["rk_ata_leap", "rk_ata_butterfly", "rk_ls_l4"], legacy_l(2), "Ataru Vault Cut"),
                [L, L, H, L] => pick(&["rk_ata_butterfly", "rk_ata_spin", "rk_ls_l3"], legacy_l(2), "Hawk-Bat Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_ata_somersault", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ata_leap"], legacy_h(0), "HAWK-BAT SOMERSAULT"),
                [_, _, L] => pick(&["rk_ata_spin", "rk_ls_l3"], legacy_l(1), "Cyclone Weave"),
                [_, _, H] => pick(&["rk_ata_backflip", "rk_ls_hvy_spin", "rk_ata_leap"], legacy_h(0), "Hawk-Bat Backflip"),
                [_, _, _, L] => pick(&["rk_ata_leap", "rk_ata_butterfly", "rk_ls_l3"], legacy_l(2), "Hawk-Bat Flow"),
                [_, _, _, H] => pick(&["rk_ata_somersault", "rk_ata_leap", "rk_ls_hvy_cleave"], legacy_h(0), "Falling Hawk-Bat Flip"),
                _ => None,
            },
            // Form V Shien / Djem So (Way of the Krayt Dragon — crushing two-handed power cleaves,
            // Fluid Riposte & towering Falling Avalanche!)
            Shien => match path {
                [L] => pick(&["rk_djm_l1", "rk_ls_l1"], legacy_l(0), "Djem So Shoulder Hew"),
                [L, L] => pick(&["rk_djm_counter", "rk_ls_l2"], legacy_l(1), "Fluid Riposte"),
                [L, L, L] => pick(&["rk_djm_l1", "rk_ls_l3"], legacy_l(2), "Krayt Dragon Chop"),
                [L, L, L, L] => pick(&["rk_djm_avalanche", "rk_ls_hvy_cleave", "rk_ls_l4"], None, "Falling Avalanche"),
                [H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Djem So Sundering Slam"),
                [L, H] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Falling Avalanche"),
                [H, L] => pick(&["rk_djm_counter", "rk_djm_l1", "rk_ls_l2"], legacy_l(1), "Shien Riposte Hew"),
                [L, L, H] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Guard-Breaker Avalanche"),
                [L, L, L, H] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "FALLING AVALANCHE"),
                [H, H] => pick(&["rk_djm_avalanche", "rk_ls_hvy_cleave", "rk_djm_hvy"], legacy_h(1), "Crushing Avalanche"),
                [L, H, L] => pick(&["rk_djm_counter", "rk_ls_l2"], legacy_l(1), "Heavy Backhand Riposte"),
                [L, H, H] => pick(&["rk_djm_hvy", "rk_djm_avalanche", "rk_ls_hvy_cleave"], legacy_h(0), "Djem So Guard-Shatter"),
                [H, H, L] => pick(&["rk_djm_l1", "rk_ls_l1"], legacy_l(0), "Counter-Swing Recovery"),
                [L, H, L, L] => pick(&["rk_djm_l1", "rk_ls_l3"], legacy_l(2), "Crushing Chop"),
                [L, L, H, L] => pick(&["rk_djm_counter", "rk_ls_l3", "rk_djm_l1"], legacy_l(2), "Sweeping Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "FALLING AVALANCHE"),
                [_, _, L] => pick(&["rk_djm_counter", "rk_ls_l2", "rk_djm_l1"], legacy_l(1), "Heavy Riposte"),
                [_, _, H] => pick(&["rk_djm_avalanche", "rk_ls_hvy_cleave", "rk_djm_hvy"], legacy_h(0), "Guard-Breaker Slam"),
                [_, _, _, L] => pick(&["rk_ls_l3", "rk_djm_l1"], legacy_l(2), "Crushing Flow"),
                [_, _, _, H] => pick(&["rk_djm_avalanche", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "FALLING AVALANCHE"),
                _ => None,
            },
            // Form VI Niman (Way of the Rancor — balanced synthesis weaving saber arcs with
            // Pushing Slash & Draw Closer Force-integrated strikes!)
            Niman => match path {
                [L] => pick(&["rk_nim_l1", "rk_ls_l1"], legacy_l(0), "Niman Weave Cut"),
                [L, L] => pick(&["rk_nim_l2", "rk_ls_l2"], legacy_l(1), "Pushing Slash"),
                [L, L, L] => pick(&["rk_ls_l4", "rk_ls_l3"], legacy_l(2), "Twin-Arc Flourish"),
                [L, L, L, L] => pick(&["rk_nim_hvy", "rk_nim_l1", "rk_ls_l1"], None, "Draw Closer Cleave"),
                [H] => pick(&["rk_nim_hvy", "rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(0), "Draw Closer"),
                [L, H] => pick(&["rk_nim_hvy", "rk_ls_hvy_spin", "rk_ls_hvy_up"], legacy_h(0), "Force-Weave Rend"),
                [H, L] => pick(&["rk_nim_l2", "rk_nim_l1", "rk_ls_l2"], legacy_l(1), "Balanced Feint Cut"),
                [L, L, H] => pick(&["rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "Centerline Thrust"),
                [L, L, L, H] => pick(&["rk_nim_hvy", "rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "DRAW CLOSER EXECUTION"),
                [H, H] => pick(&["rk_ls_hvy_thrust", "rk_nim_hvy", "rk_ls_hvy_cleave"], legacy_h(1), "Centerline Thrust"),
                [L, H, L] => pick(&["rk_nim_l2", "rk_ls_l2"], legacy_l(1), "Pushing Slash"),
                [L, H, H] => pick(&["rk_nim_hvy", "rk_ls_hvy_cleave", "rk_djm_hvy"], legacy_h(0), "Harmony Guard-Shatter"),
                [H, H, L] => pick(&["rk_nim_l1", "rk_ls_l1"], legacy_l(0), "Flow Recovery Cut"),
                [L, H, L, L] => pick(&["rk_ls_l4", "rk_ls_l3"], legacy_l(2), "Twin-Arc Flourish"),
                [L, L, H, L] => pick(&["rk_nim_l2", "rk_ls_l3", "rk_nim_l1"], legacy_l(2), "Harmony Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_nim_hvy", "rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "HARMONY PIERCE"),
                [_, _, L] => pick(&["rk_nim_l2", "rk_ls_l2", "rk_nim_l1"], legacy_l(1), "Balanced Sweep"),
                [_, _, H] => pick(&["rk_nim_hvy", "rk_ls_hvy_spin", "rk_ls_hvy_thrust"], legacy_h(0), "Harmony Spin"),
                [_, _, _, L] => pick(&["rk_ls_l3", "rk_ls_l4"], legacy_l(2), "Twin-Arc Reset"),
                [_, _, _, H] => pick(&["rk_nim_hvy", "rk_ls_hvy_cleave", "rk_ls_hvy_thrust"], legacy_h(0), "Moderation Finisher"),
                _ => None,
            },
            // Form VII Juyo / Vaapad (V4 tempo 0.98 — ferocious figure-8 wide assault & tall Vaapad Vortex!)
            Juyo => match path {
                [L] => pick(&["rk_juyo_l1", "rk_ls_l1"], legacy_l(0), "Savage Wide Slash"),
                [L, L] => pick(&["rk_juyo_flurry", "rk_ls_l2"], legacy_l(1), "Juyo Double-Rend"),
                [L, L, L] => pick(&["rk_juyo_hvy", "rk_ls_l3"], legacy_l(2), "Ferocious High-Cross"),
                [L, L, L, L] => pick(&["rk_juyo_spin", "rk_juyo_flurry", "rk_ls_l4"], None, "Vaapad Flurry"),
                [H] => pick(&["rk_juyo_spin", "rk_ls_hvy_spin"], legacy_h(0), "Vaapad Vortex"),
                [L, H] => pick(&["rk_juyo_hvy", "rk_djm_hvy"], legacy_h(0), "Brutal Overhead"),
                [H, L] => pick(&["rk_juyo_flurry", "rk_juyo_l1"], legacy_l(1), "Frenzy Pommel Slash"),
                [L, L, H] => pick(&["rk_juyo_spin", "rk_ls_hvy_spin", "rk_juyo_hvy"], legacy_h(0), "VAAPAD VORTEX"),
                [L, L, L, H] => pick(&["rk_juyo_spin", "rk_ls_hvy_spin", "rk_juyo_hvy"], legacy_h(0), "VAAPAD VORTEX"),
                [H, H] => pick(&["rk_juyo_hvy", "rk_juyo_spin"], legacy_h(1), "Vornskr Ferocity"),
                [L, H, L] => pick(&["rk_juyo_flurry", "rk_ls_l2"], legacy_l(1), "Juyo Double-Rend"),
                [L, H, H] => pick(&["rk_juyo_spin", "rk_juyo_hvy"], legacy_h(0), "Vaapad Guard-Shatter"),
                [H, H, L] => pick(&["rk_juyo_l1", "rk_ls_l2"], legacy_l(0), "Relentless Recovery Cut"),
                [L, H, L, L] => pick(&["rk_juyo_l1", "rk_ls_l2"], legacy_l(2), "Rending Rip"),
                [L, L, H, L] => pick(&["rk_juyo_l1", "rk_juyo_flurry"], legacy_l(2), "Cyclone Flow Reset"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_juyo_spin", "rk_juyo_hvy"], legacy_h(0), "VAAPAD VORTEX"),
                [_, _, L] => pick(&["rk_juyo_l1", "rk_juyo_flurry"], legacy_l(1), "Rending Rip"),
                [_, _, H] => pick(&["rk_juyo_spin", "rk_juyo_hvy"], legacy_h(0), "Vornskr Ferocity"),
                [_, _, _, L] => pick(&["rk_juyo_flurry", "rk_juyo_l1"], legacy_l(2), "Vaapad Flow Reset"),
                [_, _, _, H] => pick(&["rk_juyo_spin", "rk_juyo_hvy"], legacy_h(0), "VAAPAD VORTEX"),
                _ => None,
            },
        }
    }

    /// Resolves unarmed combo paths across the 4 explicit [`UnarmedStyle`] martial-arts disciplines
    /// (`EchaniBoxing`, `WingChunCenterline`, `TempestCapoeira`, `TerasKasiEightLimbs`) with zero
    /// dead branches across all length 1..=4 L/H weaves and step-5 finishers.
    fn resolve_unarmed_style_move(
        &self,
        path: &[StrikeKind],
        catalog: &ClipMetadataCatalog,
    ) -> Option<ResolvedStrike> {
        use StrikeKind::{Heavy as H, Light as L};

        let pick = |candidates: &[&str], fallback: &'static str, name: &'static str| -> Option<ResolvedStrike> {
            for &cand in candidates {
                if catalog.get(cand).is_some() {
                    return Some(ResolvedStrike { clip: cand.to_string(), display_name: name });
                }
            }
            Some(ResolvedStrike { clip: fallback.to_string(), display_name: name })
        };

        match self.unarmed_style {
            // 1. Echani Boxing: L: jab -> cross -> hook -> upper | H: roundhouse -> spin_heel | L-H: upper
            UnarmedStyle::EchaniBoxing => match path {
                [L] => pick(&["rk_jab"], "rk_jab", "Echani Snap Jab"),
                [L, L] => pick(&["rk_cross"], "rk_cross", "Straight Power Cross"),
                [L, L, L] => pick(&["rk_ua_hook", "rk_cross"], "rk_cross", "Echani Lead Hook"),
                [L, L, L, L] => pick(&["rk_ua_upper", "rk_roundhouse"], "rk_roundhouse", "Rising Uppercut"),
                [H] => pick(&["rk_roundhouse", "rk_knee"], "rk_roundhouse", "Echani Roundhouse"),
                [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Spinning Heel Breaker"),
                [L, H] => pick(&["rk_ua_upper", "rk_roundhouse"], "rk_roundhouse", "Slip Uppercut"),
                [H, L] => pick(&["rk_jab", "rk_cross"], "rk_jab", "Check-Step Jab"),
                [L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], "rk_roundhouse", "Switch Roundhouse"),
                [L, H, L] => pick(&["rk_cross", "rk_jab"], "rk_cross", "Counter Cross"),
                [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], "rk_roundhouse", "Echani Guard-Shatter"),
                [H, H, L] => pick(&["rk_jab", "rk_cross"], "rk_jab", "Recovery Snap Jab"),
                [L, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Knockout Heel Whip"),
                [L, L, H, L] => pick(&["rk_backfist", "rk_cross"], "rk_backfist", "Spinning Backfist Reset"),
                [L, H, L, L] => pick(&["rk_ua_hook", "rk_elbow"], "rk_elbow", "Check Hook"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_spin_heel", "rk_ua_upper", "rk_roundhouse"], "rk_roundhouse", "ECHANI KNOCKOUT"),
                [_, _, L] => pick(&["rk_cross", "rk_jab"], "rk_cross", "Follow-Up Cross"),
                [_, _, H] => pick(&["rk_ua_hook", "rk_roundhouse"], "rk_roundhouse", "Liver-Shot Hook"),
                [_, _, _, L] => pick(&["rk_backfist", "rk_ua_hook", "rk_cross"], "rk_cross", "Pivot Backfist"),
                [_, _, _, H] => pick(&["rk_ua_upper", "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Haymaker Uppercut"),
                _ => None,
            },
            // 2. Wing Chun Centerline: L: palm -> jab -> elbow -> backfist | H: teep -> backfist | L-H: elbow
            UnarmedStyle::WingChunCenterline => match path {
                [L] => pick(&["rk_ua_palm", "rk_jab"], "rk_jab", "Centerline Palm"),
                [L, L] => pick(&["rk_ua_chain", "rk_jab", "rk_cross"], "rk_jab", "Chain Vertical Punches"),
                [L, L, L] => pick(&["rk_elbow", "rk_cross"], "rk_elbow", "Trapping Elbow"),
                [L, L, L, L] => pick(&["rk_backfist", "rk_elbow"], "rk_elbow", "Whip Backfist"),
                [H] => pick(&["rk_ua_teep", "rk_knee"], "rk_knee", "Centerline Stop-Kick"),
                [H, H] => pick(&["rk_backfist", "rk_roundhouse"], "rk_roundhouse", "Snap-Back Trap"),
                [L, H] => pick(&["rk_elbow", "rk_backfist"], "rk_elbow", "Centerline Elbow Trap"),
                [H, L] => pick(&["rk_ua_palm", "rk_jab"], "rk_jab", "Closing Palm"),
                [L, L, H] => pick(&["rk_ua_teep", "rk_knee"], "rk_knee", "Push-Off Teep"),
                [L, H, L] => pick(&["rk_ua_palm", "rk_jab"], "rk_jab", "Pak-Sao Palm"),
                [L, H, H] => pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_low_sweep"], "rk_low_sweep", "Centerline Collapse"),
                [H, H, L] => pick(&["rk_ua_palm", "rk_jab"], "rk_jab", "Centerline Re-Trap"),
                [L, L, L, H] => pick(&["rk_ua_teep", "rk_roundhouse"], "rk_roundhouse", "Iron-Gate Teep"),
                [L, L, H, L] => pick(&["rk_backfist", "rk_jab"], "rk_jab", "Spinning Trap Backfist"),
                [L, H, L, L] => pick(&["rk_elbow", "rk_cross"], "rk_elbow", "Double-Bridge Elbow"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_ua_teep", "rk_spin_heel"], "rk_roundhouse", "ONE-INCH COLLAPSE"),
                [_, _, L] => pick(&["rk_jab", "rk_ua_palm"], "rk_jab", "Chain Follow-Up"),
                [_, _, H] => pick(&["rk_elbow", "rk_ua_teep"], "rk_elbow", "Short-Bridge Elbow"),
                [_, _, _, L] => pick(&["rk_backfist", "rk_ua_palm", "rk_jab"], "rk_jab", "Centerline Reset"),
                [_, _, _, H] => pick(&["rk_backfist", "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Backfist Shatter"),
                _ => None,
            },
            // 3. Tempest Capoeira: L: low_sweep -> sidekick -> roundhouse -> spin_heel | H: spin_heel -> low_punish | L-H: sidekick
            UnarmedStyle::TempestCapoeira => match path {
                [L] => pick(&["rk_low_sweep", "rk_jab"], "rk_low_sweep", "Rasteira Sweep"),
                [L, L] => pick(&["rk_ua_sidekick", "rk_roundhouse"], "rk_roundhouse", "Chapa Side Kick"),
                [L, L, L] => pick(&["rk_roundhouse", "rk_low_sweep"], "rk_roundhouse", "Martelo Roundhouse"),
                [L, L, L, L] => pick(&["rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Meia Lua Spinning Heel"),
                [H] => pick(&["rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Tempest Heel Whip"),
                [H, H] => pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_low_sweep", "rk_roundhouse"], "rk_low_sweep", "Ginga Ground Slam"),
                [L, H] => pick(&["rk_ua_sidekick", "rk_roundhouse"], "rk_roundhouse", "Acrobatic Side-Thrust"),
                [H, L] => pick(&["rk_low_sweep", "rk_jab"], "rk_low_sweep", "Recovery Low Sweep"),
                [L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Cyclone Heel"),
                [L, H, L] => pick(&["rk_backfist", "rk_cross"], "rk_cross", "Ginga Spinning Backfist"),
                [L, H, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], "rk_roundhouse", "Tempest Guard-Shatter"),
                [H, H, L] => pick(&["rk_backfist", "rk_low_sweep"], "rk_low_sweep", "Spin-Out Backfist"),
                [L, L, L, H] => pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Axle Drop Punish"),
                [L, L, H, L] => pick(&["rk_backfist", "rk_low_sweep"], "rk_low_sweep", "Flowing Backfist Reset"),
                [L, H, L, L] => pick(&["rk_roundhouse", "rk_low_sweep"], "rk_roundhouse", "Acrobatic Roundhouse"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], "rk_roundhouse", "TEMPEST MEIA LUA"),
                [_, _, L] => pick(&["rk_ua_sidekick", "rk_low_sweep"], "rk_low_sweep", "Ginga Trip"),
                [_, _, H] => pick(&["rk_roundhouse", "rk_spin_heel"], "rk_roundhouse", "Whip Roundhouse"),
                [_, _, _, L] => pick(&["rk_backfist", "rk_low_sweep"], "rk_low_sweep", "Ginga Flow Reset"),
                [_, _, _, H] => pick(&["rk_spin_heel", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse"], "rk_roundhouse", "Tempest Crescent"),
                _ => None,
            },
            // 4. Teras Kasi Eight Limbs: prefers the 7 bespoke Teras Kasi strikes (`rk_tk_*`) when loaded,
            //    with seamless fallback to V4 (`elbow -> knee -> upper -> knee | H: low_punish -> spin_heel`).
            UnarmedStyle::TerasKasiEightLimbs => match path {
                [L] => pick(&["rk_tk_shinkick", "rk_elbow", "rk_jab"], "rk_elbow", "Teras Kasi Shin Strike"),
                [L, L] => pick(&["rk_tk_lowknee", "rk_knee", "rk_cross"], "rk_knee", "Clinch Low Knee"),
                [L, L, L] => pick(&["rk_tk_legkick", "rk_ua_upper", "rk_elbow"], "rk_elbow", "Thai Leg Kick"),
                [L, L, L, L] => pick(&["rk_tk_highknee", "rk_knee", "rk_roundhouse"], "rk_knee", "Rising High Knee"),
                [H] => pick(&["rk_tk_highkick", UNARMED_LOW_PUNISH_CLIP, "rk_knee", "rk_low_sweep"], "rk_knee", "Teras Kasi High Kick"),
                [H, H] => pick(&["rk_tk_superman", "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Jumping Superman Punch"),
                [L, H] => pick(&["rk_tk_jumpknee", "rk_knee", "rk_roundhouse"], "rk_knee", "Flying Jumping Knee"),
                [H, L] => pick(&["rk_tk_shinkick", "rk_elbow", "rk_jab"], "rk_elbow", "Counter Shin Strike"),
                [L, L, H] => pick(&["rk_tk_highkick", UNARMED_LOW_PUNISH_CLIP, "rk_roundhouse", "rk_low_sweep"], "rk_roundhouse", "Head-Snap High Kick"),
                [L, H, L] => pick(&["rk_tk_legkick", "rk_elbow", "rk_cross"], "rk_elbow", "Low Leg Chop"),
                [L, H, H] => pick(&["rk_tk_superman", UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Superman Guard-Shatter"),
                [H, H, L] => pick(&["rk_tk_lowknee", "rk_elbow", "rk_jab"], "rk_elbow", "Recovery Clinch Knee"),
                [L, L, L, H] => pick(&["rk_tk_superman", "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Teras Kasi Superman Finisher"),
                [L, L, H, L] => pick(&["rk_tk_shinkick", "rk_backfist", "rk_elbow"], "rk_elbow", "Shin-Snap Combo Reset"),
                [L, H, L, L] => pick(&["rk_tk_highknee", "rk_ua_upper", "rk_elbow"], "rk_elbow", "Rising Solar-Plexus Knee"),
                [L, H, L, L, H] | [L, L, H, L, H] => pick(&["rk_tk_superman", UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "STEEL-HAND SUPERMAN"),
                [_, _, L] => pick(&["rk_tk_lowknee", "rk_knee", "rk_elbow"], "rk_knee", "Driving Low Knee"),
                [_, _, H] => pick(&["rk_tk_jumpknee", "rk_ua_upper", "rk_knee"], "rk_knee", "Flying Knee Smash"),
                [_, _, _, L] => pick(&["rk_tk_legkick", "rk_backfist", "rk_elbow"], "rk_elbow", "Whip Leg Kick"),
                [_, _, _, H] => pick(&["rk_tk_superman", UNARMED_LOW_PUNISH_CLIP, "rk_spin_heel", "rk_roundhouse"], "rk_roundhouse", "Superman Execution"),
                _ => None,
            },
        }
    }

    /// Routes non-lightsaber melee attacks onto verified retail KOTOR II studio mocap clips
    /// (`S_Male02` / `S_Female02` / `S_Female01`) with full `WeaponWield`, `MeleeDiscipline`, and
    /// `MeleeWeaponArchetype` differentiation and zero dead combo branches.
    ///
    /// Verified retail KOTOR II `animations.2da` mapping:
    /// - `g1a1..2` = Stun Baton / Short 1H attacks
    /// - `g2a1..5` / `g3a1..5` / `g4a1..5` = 1H / 2H / Dual-Wield Light melee attacks
    /// - `f{2,3,4}a1{a,b,c}` (+ `c{2,3,4}a5`) = Critical Strike studio mocap
    /// - `f{2,3,4}a2{a,b,c}` = Multi-hit Flurry studio mocap (`f3a2b` omitted: lacks `Hit` event)
    /// - `f{2,3,4}a3{a,b,c}` + `f{2,3,4}a4` = Power Attack heavy studio mocap
    fn resolve_vanilla_melee_mocap_move(
        &self,
        path: &[StrikeKind],
        from_evade: bool,
        catalog: &ClipMetadataCatalog,
    ) -> Option<ResolvedStrike> {
        use MeleeDiscipline::{Balanced, CriticalStrike, Flurry, Power};
        use StrikeKind::{Heavy as H, Light as L};

        let pick = |candidates: &[&str], name: &'static str| -> Option<ResolvedStrike> {
            for &cand in candidates {
                if has_loaded_clip(catalog, cand) {
                    return Some(ResolvedStrike { clip: cand.to_string(), display_name: name });
                }
            }
            None
        };

        match self.wield {
            WeaponWield::DualWield => {
                if from_evade {
                    return match path {
                        [L] => pick(&["g4a1", "g4a2"], "Dual Counter-Slash"),
                        [H] => match self.melee_discipline {
                            CriticalStrike => pick(&["f4a1a", "f4a1b", "f4a3a"], "Critical Twin Riposte"),
                            Flurry => pick(&["f4a2a", "f4a2c", "f4a2b"], "Flurry Counter-Barrage"),
                            Power => pick(&["f4a3a", "f4a4", "f4a3b"], "Power Twin Counter"),
                            Balanced => pick(&["f4a3a", "f4a1a", "f4a4"], "Dual Heavy Counter"),
                        },
                        _ => None,
                    };
                }
                match self.melee_discipline {
                    Power => match path {
                        [L] => pick(&["g4a2", "g4a1"], "Vanguard Twin Slash"),
                        [L, L] => pick(&["g4a5", "g4a3"], "Heavy Cross-Rend"),
                        [L, L, L] => pick(&["f4a3b", "g4a4"], "Sundering Twin Hew"),
                        [L, L, L, L] => pick(&["f4a4", "f4a3a"], "DUAL POWER EXECUTION"),
                        [H] => pick(&["f4a3a", "f4a4"], "Power Twin Cleave"),
                        [L, H] => pick(&["f4a3b", "f4a3a"], "Crushing X-Break"),
                        [L, L, H] => pick(&["f4a3c", "f4a4"], "Twin Guard-Shatter"),
                        [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f4a4", "f4a3c", "f4a3a"], "MASTER DUAL POWER")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g4a1", "g4a2"], "Counter Twin Cut"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g4a4", "g4a5", "g4a3"], "Power Twin Follow-Up")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f4a3c", "f4a4", "f4a3a"], "Sundering Twin Slam"),
                        _ => None,
                    },
                    Flurry => match path {
                        [L] => pick(&["g4a1", "g4a2"], "Skirmisher Twin Cut"),
                        [L, L] => pick(&["f4a2a", "g4a3"], "Triple-Hit Flurry"),
                        [L, L, L] => pick(&["f4a2b", "g4a4"], "Whirling Twin Barrage"),
                        [L, L, L, L] => pick(&["f4a2c", "f4a2a"], "MASTER DUAL FLURRY"),
                        [H] => pick(&["f4a2a", "f4a2c"], "Twin Flurry Opener"),
                        [L, H] => pick(&["f4a2c", "f4a2b"], "Triple-Arc Blitz"),
                        [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f4a2c", "f4a2a", "f4a2b"], "MASTER DUAL FLURRY")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g4a3", "g4a1"], "Rapid Off-Hand Cut"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g4a4", "g4a5", "f4a2b"], "Flurry Weave")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f4a2a", "f4a2c"], "Twin Flurry Finisher"),
                        _ => None,
                    },
                    CriticalStrike => match path {
                        [L] => pick(&["g4a3", "g4a1"], "Viper Twin Feint"),
                        [L, L] => pick(&["g4a4", "g4a2"], "Surgical Cross-Cut"),
                        [L, L, L] => pick(&["f4a1c", "g4a5"], "Vital Twin Riposte"),
                        [L, L, L, L] => pick(&["f4a1b", "f4a1a"], "MASTER CRITICAL STRIKE"),
                        [H] => pick(&["f4a1a", "f4a1b"], "Critical X-Strike"),
                        [L, H] => pick(&["f4a1c", "f4a1a"], "Vital Blindside Cut"),
                        [L, L, H] => pick(&["f4a1b", "c4a5", "f4a1a"], "Precision Guillotine"),
                        [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f4a1b", "c4a5", "f4a1a"], "MASTER CRITICAL STRIKE")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g4a4", "g4a1"], "Feint Riposte"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g4a5", "g4a3"], "Predator Follow-Up")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f4a1c", "f4a1a"], "Critical Finisher"),
                        _ => None,
                    },
                    Balanced => match path {
                        [L] => pick(&["g4a1", "g4a2"], "Twin-Blade Slash"),
                        [L, L] => pick(&["g4a2", "g4a3"], "Cross-Scissor Cut"),
                        [L, L, L] => pick(&["g4a3", "g4a4"], "Twin-Arc Sweep"),
                        [L, L, L, L] => pick(&["g4a4", "g4a5"], "Whirling Twin Finisher"),
                        [H] => pick(&["f4a3a", "f4a4"], "Heavy X-Cleave"),
                        [L, H] => pick(&["f4a1a", "f4a3b"], "Twin Guard-Breaker"),
                        [H, L] => pick(&["g4a2", "g4a1"], "Off-Hand Counter"),
                        [L, L, H] => pick(&["f4a3b", "f4a2a"], "Sundering Twin Arc"),
                        [L, L, L, H] => pick(&["f4a4", "f4a2c", "f4a3a"], "TWIN-BLADE EXECUTION"),
                        [H, H] => pick(&["f4a3c", "f4a4"], "Double Power Rend"),
                        [L, H, L] => pick(&["g4a5", "g4a3"], "Alternating Riposte"),
                        [L, H, H] => pick(&["f4a4", "f4a3b"], "Twin Guard-Shatter"),
                        [H, H, L] => pick(&["g4a1", "g4a2"], "Recovery Twin Cut"),
                        [L, H, L, L] | [L, L, H, L] => pick(&["g4a4", "g4a5"], "Twin Flow Reset"),
                        [L, H, L, L, H] | [L, L, H, L, H] => pick(&["f4a4", "f4a2a"], "TWIN-BLADE EXECUTION"),
                        [_, _, L] => pick(&["g4a3", "g4a5"], "Twin Weave"),
                        [_, _, H] => pick(&["f4a3b", "f4a1a"], "Heavy Twin Cut"),
                        [_, _, _, L] => pick(&["g4a5", "g4a4"], "Twin Reset"),
                        [_, _, _, H] => pick(&["f4a4", "f4a3c"], "TWIN-BLADE EXECUTION"),
                        _ => None,
                    },
                }
            }
            WeaponWield::TwoHand => {
                if from_evade {
                    return match path {
                        [L] => pick(&["g3a1", "g3a2"], "Staff Counter-Sweep"),
                        [H] => match self.melee_discipline {
                            CriticalStrike => pick(&["f3a1a", "f3a1b", "f3a3a"], "Critical Staff Riposte"),
                            Flurry => pick(&["f3a2a", "f3a2c", "f3a4"], "Flurry Staff Barrage"),
                            Power => pick(&["f3a3a", "f3a3b", "f3a4"], "Power Staff Counter"),
                            Balanced => pick(&["f3a3a", "f3a1a", "f3a4"], "Heavy Staff Counter"),
                        },
                        _ => None,
                    };
                }
                match self.melee_discipline {
                    Power => match path {
                        [L] => pick(&["g3a2", "g3a1"], "Vanguard Staff Sweep"),
                        [L, L] => pick(&["g3a5", "g3a3"], "Heavy Polearm Drive"),
                        [L, L, L] => pick(&["f3a3b", "g3a4"], "Crushing Staff Hew"),
                        [L, L, L, L] => pick(&["f3a4", "f3a3a"], "VANGUARD STAFF SLAM"),
                        [H] => pick(&["f3a3a", "f3a3b", "f3a4"], "Power Overhead Slam"),
                        [L, H] => pick(&["f3a3b", "f3a3c"], "Staff Guard-Crush"),
                        [L, L, H] => pick(&["f3a3c", "f3a4"], "Sundering Polearm Cleave"),
                        [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f3a4", "f3a3c", "f3a3b"], "MASTER STAFF POWER")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g3a1", "g3a2"], "Counter Staff Sweep"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g3a4", "g3a5", "g3a3"], "Power Staff Flow")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f3a3b", "f3a4"], "Crushing Staff Slam"),
                        _ => None,
                    },
                    Flurry => match path {
                        [L] => pick(&["g3a1", "g3a2"], "Skirmisher Staff Whip"),
                        [L, L] => pick(&["f3a2a", "g3a3"], "Triple-Hit Staff Flurry"),
                        [L, L, L] => pick(&["g3a4", "g3a5"], "Whirling Double-Arc"),
                        [L, L, L, L] => pick(&["f3a2c", "f3a2a"], "MASTER STAFF FLURRY"),
                        [H] => pick(&["f3a2a", "f3a2c"], "Staff Flurry Opener"),
                        [L, H] => pick(&["f3a2c", "f3a2a"], "Triple-Arc Pinwheel"),
                        [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f3a2c", "f3a2a", "f3a4"], "MASTER STAFF FLURRY")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g3a3", "g3a1"], "Spinning Feint"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g3a4", "g3a5"], "Continuous Staff Flow")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f3a2a", "f3a2c"], "Staff Flurry Finisher"),
                        _ => None,
                    },
                    CriticalStrike => match path {
                        [L] => pick(&["g3a3", "g3a1"], "Feint Staff Flourish"),
                        [L, L] => pick(&["g3a4", "g3a2"], "Surgical Pole Cut"),
                        [L, L, L] => pick(&["f3a1c", "g3a5"], "Vital Blindside Sweep"),
                        [L, L, L, L] => pick(&["f3a1b", "f3a1a"], "MASTER CRITICAL STRIKE"),
                        [H] => pick(&["f3a1a", "f3a1b"], "Vital Sundering Strike"),
                        [L, H] => pick(&["f3a1c", "f3a1a"], "Precision Staff Break"),
                        [L, L, H] => pick(&["f3a1b", "c3a5", "f3a1a"], "Critical Polearm Drop"),
                        [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f3a1b", "c3a5", "f3a1a"], "MASTER CRITICAL STRIKE")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g3a4", "g3a1"], "Counter Pole Rip"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g3a5", "g3a3"], "Predator Staff Feint")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f3a1c", "f3a1a"], "Critical Staff Finisher"),
                        _ => None,
                    },
                    Balanced => match path {
                        [L] => pick(&["g3a1", "g3a2"], "Staff Sweep"),
                        [L, L] => pick(&["g3a2", "g3a3"], "Reverse Pole Slash"),
                        [L, L, L] => pick(&["g3a3", "g3a4"], "Twirling Staff Arc"),
                        [L, L, L, L] => pick(&["g3a4", "g3a5"], "Figure-8 Staff Finisher"),
                        [H] => pick(&["f3a3a", "f3a3b", "f3a4"], "Heavy Staff Overhead"),
                        [L, H] => pick(&["f3a1a", "f3a3b"], "Staff Guard-Crush"),
                        [H, L] => pick(&["g3a2", "g3a1"], "Lower-End Feint"),
                        [L, L, H] => pick(&["f3a3b", "f3a2a"], "Sundering Staff Cut"),
                        [L, L, L, H] => pick(&["f3a4", "f3a2c", "f3a3b"], "STAFF EXECUTION"),
                        [H, H] => pick(&["f3a3c", "f3a4"], "Double-Edge Rend"),
                        [L, H, L] => pick(&["g3a5", "g3a3"], "Flowing Reverse Sweep"),
                        [L, H, H] => pick(&["f3a4", "f3a3b"], "Polearm Guard-Shatter"),
                        [H, H, L] => pick(&["g3a1", "g3a2"], "Recovery Staff Cut"),
                        [L, H, L, L] | [L, L, H, L] => pick(&["g3a4", "g3a5"], "Staff Flow Reset"),
                        [L, H, L, L, H] | [L, L, H, L, H] => pick(&["f3a4", "f3a2a"], "STAFF EXECUTION"),
                        [_, _, L] => pick(&["g3a3", "g3a5"], "Polearm Weave"),
                        [_, _, H] => pick(&["f3a3b", "f3a1a"], "Heavy Staff Cleave"),
                        [_, _, _, L] => pick(&["g3a5", "g3a4"], "Staff Reset"),
                        [_, _, _, H] => pick(&["f3a4", "f3a3c"], "STAFF EXECUTION"),
                        _ => None,
                    },
                }
            }
            WeaponWield::OneHand => {
                if self.melee_archetype == MeleeWeaponArchetype::BatonShortBlade {
                    if from_evade {
                        return match path {
                            [L] => pick(&["g1a1", "g1a2", "g2a1"], "Snap Baton Counter"),
                            [H] => match self.melee_discipline {
                                CriticalStrike => pick(&["f2a1a", "f2a1b", "g1a2"], "Critical Baton Counter"),
                                Flurry => pick(&["f2a2a", "g1a2", "g1a1"], "Flurry Baton Counter"),
                                Power | Balanced => pick(&["f2a3a", "f2a4", "g1a2"], "Shock-Slam Counter"),
                            },
                            _ => None,
                        };
                    }
                    return match self.melee_discipline {
                        Power => match path {
                            [L] => pick(&["g1a1", "g2a3"], "Heavy Baton Crack"),
                            [L, L] => pick(&["g1a2", "g2a2"], "Crushing Backhand"),
                            [L, L, L] => pick(&["f2a3b", "g1a1"], "Vanguard Baton Hew"),
                            [L, L, L, L] => pick(&["f2a4", "f2a3a"], "OVERHEAD SHOCK-SLAM"),
                            [H] => pick(&["f2a3a", "f2a4", "g1a2"], "Power Baton Slam"),
                            [L, H] | [L, L, H] => pick(&["f2a3b", "f2a3c", "f2a4"], "Guard-Crush Baton"),
                            [L, L, L, H] | [H, H] | [L, H, H] | [_, _, _, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                                pick(&["f2a4", "f2a3c", "f2a3a"], "OVERHEAD SHOCK-SLAM")
                            }
                            [_, _, H] => pick(&["f2a3b", "f2a3c", "f2a4"], "Guard-Crush Baton"),
                            [H, L] | [L, H, L] | [H, H, L] | [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                                pick(&["g1a2", "g1a1"], "Reverse Baton Whip")
                            }
                            _ => None,
                        },
                        Flurry => match path {
                            [L] => pick(&["g1a1", "g2a1"], "Quick Baton Crack"),
                            [L, L] => pick(&["g1a2", "f2a2a"], "Snap Reverse Whip"),
                            [L, L, L] => pick(&["f2a2a", "g2a4"], "Triple Baton Flurry"),
                            [L, L, L, L] => pick(&["f2a2c", "f2a2b", "g1a2"], "RAPID BATON BARRAGE"),
                            [H] | [L, H] | [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [_, _, H] | [_, _, _, H]
                            | [L, H, L, L, H] | [L, L, H, L, H] => {
                                pick(&["f2a2a", "f2a2c", "f2a2b"], "BATON FLURRY FINISHER")
                            }
                            [H, L] | [L, H, L] | [H, H, L] | [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                                pick(&["g1a1", "g1a2", "g2a5"], "Quick Counter Whip")
                            }
                            _ => None,
                        },
                        CriticalStrike => match path {
                            [L] => pick(&["g1a2", "g1a1"], "Feint Baton Flick"),
                            [L, L] => pick(&["g1a1", "g2a4"], "Quick Rib-Crack"),
                            [L, L, L] => pick(&["f2a1c", "g2a5"], "Precision Vital Cut"),
                            [L, L, L, L] => pick(&["f2a1b", "f2a1a"], "CRITICAL BATON STRIKE"),
                            [H] => pick(&["f2a1a", "f2a1c"], "Critical Vital Strike"),
                            [L, H] | [L, L, H] => pick(&["f2a1c", "c2a5", "f2a1a"], "Surgical Baton Break"),
                            [L, L, L, H] | [H, H] | [L, H, H] | [_, _, _, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                                pick(&["f2a1b", "c2a5", "f2a1a"], "CRITICAL BATON EXECUTION")
                            }
                            [_, _, H] => pick(&["f2a1c", "c2a5", "f2a1a"], "Surgical Baton Break"),
                            [H, L] | [L, H, L] | [H, H, L] | [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                                pick(&["g1a1", "g1a2"], "Snap Feint Slash")
                            }
                            _ => None,
                        },
                        Balanced => match path {
                            [L] => pick(&["g1a1", "g2a1"], "Quick Baton Strike"),
                            [L, L] => pick(&["g1a2", "g2a2"], "Reverse Baton Slash"),
                            [L, L, L] => pick(&["g2a4", "g1a1"], "Spinning Baton Whip"),
                            [L, L, L, L] => pick(&["f2a2a", "g2a5", "g1a2"], "Rapid Baton Flurry"),
                            [H] => pick(&["f2a3a", "f2a4", "g1a2"], "Overhead Baton Slam"),
                            [L, H] => pick(&["f2a1a", "f2a3b"], "Staggering Cross-Strike"),
                            [H, L] => pick(&["g1a2", "g1a1"], "Quick Counter Whip"),
                            [L, L, H] => pick(&["f2a4", "f2a3c"], "Heavy Guard-Break"),
                            [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                                pick(&["f2a1b", "f2a3b", "f2a4"], "BATON EXECUTION")
                            }
                            [L, H, L] | [H, H, L] | [_, _, L] => pick(&["g1a1", "g1a2"], "Snap Baton Reset"),
                            [L, H, L, L] | [L, L, H, L] | [_, _, _, L] => pick(&["g2a5", "g1a2"], "Baton Twirl Reset"),
                            [_, _, H] | [_, _, _, H] => pick(&["f2a3c", "f2a4"], "Overhead Baton Slam"),
                            _ => None,
                        },
                    };
                }

                // 1H Standard Vibroblade / Sword & Heavy Battleaxe: full studio `g2a*` / `f2a*` mocap!
                let is_axe = self.melee_archetype == MeleeWeaponArchetype::HeavyAxe;
                if from_evade {
                    return match path {
                        [L] => pick(
                            if is_axe { &["g2a3", "g2a1"] } else { &["g2a1", "g2a4"] },
                            if is_axe { "Counter Battleaxe Hack" } else { "Counter Blade Slash" },
                        ),
                        [H] => match self.melee_discipline {
                            CriticalStrike => pick(&["f2a1a", "f2a1b", "f2a3a"], "Critical Counter-Riposte"),
                            Flurry => pick(&["f2a2a", "f2a2c", "f2a2b"], "Flurry Counter-Barrage"),
                            Power | Balanced => pick(&["f2a3a", "f2a4", "f2a3b"], "Power Counter-Cleave"),
                        },
                        _ => None,
                    };
                }
                match self.melee_discipline {
                    Power => match path {
                        [L] => pick(&["g2a3", "g2a1"], if is_axe { "Battleaxe Power Hack" } else { "Vanguard Power Hew" }),
                        [L, L] => pick(&["g2a2", "g2a5"], "Heavy Cross-Cleave"),
                        [L, L, L] => pick(&["f2a3b", "g2a4"], "Crushing Shoulder Cut"),
                        [L, L, L, L] => pick(&["f2a4", "f2a3a"], if is_axe { "WARLORD EXECUTION" } else { "VANGUARD SUNDER" }),
                        [H] => pick(&["f2a3a", "f2a4"], "Vanguard Overhead Slam"),
                        [L, H] => pick(&["f2a3c", "f2a3b"], "Power Guard-Crush"),
                        [L, L, H] => pick(&["f2a4", "f2a3a"], "Sundering Heavy Cleave"),
                        [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f2a4", "f2a3b", "f2a3a"], "MASTER POWER ATTACK")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g2a2", "g2a3"], "Heavy Counter Hew"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g2a5", "g2a3", "g2a1"], "Vanguard Flow Chop")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f2a3c", "f2a4"], "Power Overhead Cleave"),
                        _ => None,
                    },
                    Flurry => match path {
                        [L] => pick(&["g2a1", "g2a4"], "Skirmisher Slash"),
                        [L, L] => pick(&["f2a2a", "g2a2"], "Triple-Hit Flurry"),
                        [L, L, L] => pick(&["f2a2c", "g2a5"], "Whirling Rapid Cut"),
                        [L, L, L, L] => pick(&["f2a2b", "f2a2a"], "MASTER FLURRY"),
                        [H] => pick(&["f2a2a", "f2a2c"], "Flurry Opener"),
                        [L, H] => pick(&["f2a2b", "f2a2a"], "Spinning Flurry Sweep"),
                        [L, L, H] | [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f2a2a", "f2a2b", "f2a2c"], "MASTER FLURRY")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g2a4", "g2a1"], "Quick Riposte Cut"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g2a5", "f2a2c", "g2a2"], "Flurry Flow Reset")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f2a2b", "f2a2a"], "Flurry Finisher"),
                        _ => None,
                    },
                    CriticalStrike => match path {
                        [L] => pick(&["g2a4", "g2a1"], "Duelist Feint Cut"),
                        [L, L] => pick(&["g2a5", "g2a2"], "Dirty Riposte Slash"),
                        [L, L, L] => pick(&["f2a1c", "g2a3"], "Blindside Vital Cut"),
                        [L, L, L, L] => pick(&["f2a1b", "f2a1a"], "MASTER CRITICAL STRIKE"),
                        [H] => pick(&["f2a1a", "f2a1c"], "Critical Vital Strike"),
                        [L, H] => pick(&["f2a1c", "f2a1a"], "Precision Guard-Break"),
                        [L, L, H] => pick(&["f2a1b", "c2a5", "f2a1a"], "Surgical Flourish Cut"),
                        [L, L, L, H] | [H, H] | [L, H, H] | [L, H, L, L, H] | [L, L, H, L, H] => {
                            pick(&["f2a1b", "c2a5", "f2a1a"], "MASTER CRITICAL STRIKE")
                        }
                        [H, L] | [L, H, L] | [H, H, L] => pick(&["g2a5", "g2a4"], "Feint Follow-Up"),
                        [L, H, L, L] | [L, L, H, L] | [_, _, L] | [_, _, _, L] => {
                            pick(&["g2a4", "g2a1"], "Surgical Reset")
                        }
                        [_, _, H] | [_, _, _, H] => pick(&["f2a1c", "f2a1a"], "Critical Finisher"),
                        _ => None,
                    },
                    Balanced => match path {
                        [L] => pick(
                            if is_axe { &["g2a3", "g2a1"] } else { &["g2a1", "g2a2"] },
                            if is_axe { "Battleaxe Diagonal Hack" } else { "Quick Blade Slash" },
                        ),
                        [L, L] => pick(&["g2a2", "g2a4"], "Reverse Cross-Slash"),
                        [L, L, L] => pick(&["g2a4", "g2a3"], "Spinning Arc Cut"),
                        [L, L, L, L] => pick(
                            if is_axe { &["f2a3a", "f2a4"] } else { &["g2a5", "f2a2a"] },
                            if is_axe { "EXECUTIONER CLEAVE" } else { "Flourish Finisher" },
                        ),
                        [H] => pick(&["f2a3a", "f2a4"], if is_axe { "Overhead Axe Cleave" } else { "Heavy Overhead Cleave" }),
                        [L, H] => pick(&["f2a1a", "f2a3b"], "Staggering Cross-Break"),
                        [H, L] => pick(&["g2a2", "g2a1"], "Quick Counter Slash"),
                        [L, L, H] => pick(&["f2a3b", "f2a4"], "Sundering Power Cut"),
                        [L, L, L, H] => pick(&["f2a4", "f2a3c", "f2a1b"], if is_axe { "WARLORD EXECUTION" } else { "HEAVY BLADE EXECUTION" }),
                        [H, H] => pick(&["f2a3c", "f2a4"], "Double Heavy Cleave"),
                        [L, H, L] => pick(&["g2a4", "g2a3"], "Flowing Riposte"),
                        [L, H, H] => pick(&["f2a4", "f2a3b"], "Guard-Shatter Slam"),
                        [H, H, L] => pick(&["g2a1", "g2a2"], "Recovery Slash"),
                        [L, H, L, L] | [L, L, H, L] => pick(&["g2a5", "g2a4"], "Blade Twirl Reset"),
                        [L, H, L, L, H] | [L, L, H, L, H] => pick(&["f2a4", "f2a1b"], "HEAVY BLADE EXECUTION"),
                        [_, _, L] => pick(&["g2a3", "g2a4"], "Weave Slash"),
                        [_, _, H] => pick(&["f2a3b", "f2a1a"], "Heavy Cleave"),
                        [_, _, _, L] => pick(&["g2a5", "g2a2"], "Blade Reset"),
                        [_, _, _, H] => pick(&["f2a4", "f2a3c"], "HEAVY BLADE EXECUTION"),
                        _ => None,
                    },
                }
            }
            WeaponWield::Unarmed | WeaponWield::UnarmedStyle => None,
        }
    }

    fn refresh_branch_hints(&mut self, catalog: &ClipMetadataCatalog) {
        if self.mode.is_vanilla() {
            self.next_hints = (None, None);
            return;
        }
        let (from_evade, base_path): (bool, &[StrikeKind]) = match self.active_kind {
            ActiveKind::Evade => (true, &[]),
            ActiveKind::Attack { .. } => (false, &self.combo_path),
            ActiveKind::Stance | ActiveKind::RecoveryTail => (false, &[]),
        };
        let mut p_light = base_path.to_vec();
        p_light.push(StrikeKind::Light);
        let mut p_heavy = base_path.to_vec();
        p_heavy.push(StrikeKind::Heavy);
        let next_x = self.resolve_branch_move(&p_light, from_evade, catalog).map(|r| r.display_name);
        let next_y = self.resolve_branch_move(&p_heavy, from_evade, catalog).map(|r| r.display_name);
        self.next_hints = (next_x, next_y);
    }

    fn enter_attack_clip(
        &mut self,
        clip: &str,
        step_index: usize,
        is_heavy: bool,
        catalog: &ClipMetadataCatalog,
    ) -> (f32, bool) {
        let meta = catalog.get(clip);
        let len = meta.map_or(0.80, |m| m.length_s);
        let form_tempo = if self.use_vanilla_melee_mocap {
            1.0
        } else {
            form_base_tempo(self.active_form)
        };
        let clip_tempo = meta.map_or(1.0, |m| m.tempo);
        let rate = (clip_tempo * form_tempo * self.attack_rate_scale).max(1e-3);
        let strip_xy = meta.is_some_and(|m| !matches!(m.root_motion, RootMotionSpec::None));
        self.active_kind = ActiveKind::Attack { step_index, is_heavy };
        self.phase = MovePhase::Windup;
        self.priority = meta.map_or(AnimPriority::COMBAT_ACTION, |m| m.priority);
        self.playback_rate = rate;
        self.has_split_recovery = meta.is_some_and(|m| m.split_chain.recovery_clip.is_some());
        self.cursor.reset(clip, len, false);
        (rate, strip_xy)
    }

    fn try_evade(
        &mut self,
        evade_clip: &str,
        back_fallback: bool,
        is_vault: bool,
        is_forward: bool,
        display_name: &'static str,
        catalog: &ClipMetadataCatalog,
    ) -> ComboTransition {
        let can_cancel = match self.active_kind {
            ActiveKind::Stance | ActiveKind::RecoveryTail => true,
            ActiveKind::Attack { .. } => {
                // Priority check: VICTORY_AND_EVADE (prio 30, overridden_by 30) preempts COMBAT_ACTION (prio 30).
                let prio_ok = AnimPriority::VICTORY_AND_EVADE.can_preempt(&self.priority, self.priority.type_id);
                prio_ok
                    && (self.phase == MovePhase::Windup
                        || self.phase == MovePhase::Recovery
                        || self.can_cancel_dodge(catalog))
            }
            ActiveKind::Evade => {
                // During active evade i-frames, VICTORY_AND_EVADE is blocked by TYPE_VICTORY_AND_EVADE.
                // Only allow chaining a fresh evade once cc:dodge or Recovery opens!
                !self.is_invulnerable() && (self.phase == MovePhase::Recovery || self.can_cancel_dodge(catalog))
            }
        };

        if !can_cancel {
            return ComboTransition::None;
        }

        let cancelled_phase = self.phase;
        let meta = catalog.get(evade_clip);
        let len = meta.map_or(0.60, |m| m.length_s);
        let strip_xy = meta.is_none_or(|m| !matches!(m.root_motion, RootMotionSpec::None));
        let xfade = if cancelled_phase == MovePhase::Stance {
            meta.map_or(0.10, |m| if m.transition_s > 0.0 { m.transition_s } else { 0.10 })
        } else {
            DEFAULT_BUFFER_CROSSFADE_S
        };

        self.active_kind = ActiveKind::Evade;
        self.phase = MovePhase::Windup;
        self.priority = AnimPriority::VICTORY_AND_EVADE;
        self.playback_rate = 1.0;
        self.has_split_recovery = false;
        self.combo_path.clear();
        self.dodge_counter = false;
        self.active_evade_is_forward = is_forward;
        self.forward_dodge_attack = false;
        self.evade_back_fallback = back_fallback;
        self.is_vault_evade = is_vault;
        self.current_move_name = display_name;
        self.cursor.reset(evade_clip, len, false);
        self.refresh_branch_hints(catalog);

        ComboTransition::StartEvade {
            clip: evade_clip.to_string(),
            cancelled_phase,
            crossfade_s: xfade,
            strip_root_xy: strip_xy,
        }
    }

    fn can_style_switch(&self, catalog: &ClipMetadataCatalog) -> bool {
        if self.style_switch_cooldown_s > 0.0 {
            return false;
        }
        match self.active_kind {
            ActiveKind::Stance | ActiveKind::RecoveryTail => true,
            ActiveKind::Attack { .. } | ActiveKind::Evade => {
                self.phase == MovePhase::Recovery
                    || self.can_cancel_kind(&CancelKind::Style, catalog)
                    || self.can_cancel_combo(catalog)
            }
        }
    }

    fn try_form_switch(&mut self, form: LightsaberForm, catalog: &ClipMetadataCatalog) -> ComboTransition {
        if !self.can_style_switch(catalog) {
            return ComboTransition::None;
        }

        self.active_form = form;
        self.style_switch_cooldown_s = STYLE_SWITCH_COOLDOWN_S;
        let stance = self.current_stance_clip(catalog);
        let len = catalog.get(&stance).map_or(1.3333, |m| m.length_s);
        self.active_kind = ActiveKind::Stance;
        self.phase = MovePhase::Stance;
        self.priority = AnimPriority::COMBAT_PAUSE;
        self.playback_rate = 1.0;
        self.has_split_recovery = false;
        self.combo_path.clear();
        self.dodge_counter = false;
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.current_move_name = "Ready Stance";
        self.cursor.reset(&stance, len, true);
        self.refresh_branch_hints(catalog);

        ComboTransition::FormSwitched {
            form,
            stance_clip: stance,
            crossfade_s: DEFAULT_RECOVERY_CROSSFADE_S,
        }
    }

    fn enter_stance(&mut self, catalog: &ClipMetadataCatalog, crossfade_s: f32) -> ComboTransition {
        let stance = self.current_stance_clip(catalog);
        let len = catalog.get(&stance).map_or(1.3333, |m| m.length_s);
        self.active_kind = ActiveKind::Stance;
        self.phase = MovePhase::Stance;
        self.priority = if move_mag_sq(self.movement) >= MOVE_DEADZONE_SQ {
            AnimPriority::COMBAT_MOVE
        } else {
            AnimPriority::COMBAT_PAUSE
        };
        self.playback_rate = 1.0;
        self.has_split_recovery = false;
        self.combo_path.clear();
        self.dodge_counter = false;
        self.active_evade_is_forward = false;
        self.forward_dodge_attack = false;
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.current_move_name = "Ready Stance";
        self.cursor.reset(&stance, len, true);
        self.refresh_branch_hints(catalog);

        ComboTransition::ReturnToStance { stance_clip: stance, crossfade_s }
    }

    fn can_cancel_combo(&self, catalog: &ClipMetadataCatalog) -> bool {
        let t = self.cursor.clip_time_s();
        if let Some(meta) = catalog.get(self.cursor.clip_name()) {
            if meta.can_cancel(&CancelKind::Combo, t) {
                return true;
            }
            // If explicit cc:combo exists on this clip, respect its exact authored window!
            if meta.cancel_windows.iter().any(|w| w.kind == CancelKind::Combo) {
                return false;
            }
            // If split clip (* + *tran), combo chains at end of `*` (or within time_buffer_s near end).
            if meta.split_chain.recovery_clip.is_some() {
                return t >= (meta.length_s - 1e-4).max(0.0);
            }
            let timing = derive_attack_timing(meta);
            t >= timing.implicit_cancel_start && t <= timing.implicit_cancel_end
        } else {
            self.phase == MovePhase::Recovery
        }
    }

    fn can_cancel_dodge(&self, catalog: &ClipMetadataCatalog) -> bool {
        let t = self.cursor.clip_time_s();
        if let Some(meta) = catalog.get(self.cursor.clip_name()) {
            if meta.can_cancel(&CancelKind::Dodge, t) {
                return true;
            }
            if meta.cancel_windows.iter().any(|w| w.kind == CancelKind::Dodge) {
                return false;
            }
            if self.active_kind == ActiveKind::Evade {
                return self.phase == MovePhase::Recovery;
            }
            let timing = derive_attack_timing(meta);
            t >= timing.implicit_cancel_start
        } else {
            self.phase == MovePhase::Recovery
        }
    }

    fn can_cancel_move(&self, catalog: &ClipMetadataCatalog) -> bool {
        let t = self.cursor.clip_time_s();
        if self.active_kind == ActiveKind::RecoveryTail {
            return true;
        }
        if let Some(meta) = catalog.get(self.cursor.clip_name())
            && meta.can_cancel(&CancelKind::Move, t)
        {
            return true;
        }
        self.phase == MovePhase::Recovery
    }

    fn can_cancel_kind(&self, kind: &CancelKind, catalog: &ClipMetadataCatalog) -> bool {
        let t = self.cursor.clip_time_s();
        catalog.get(self.cursor.clip_name()).is_some_and(|m| m.can_cancel(kind, t))
    }

    fn refresh_phase(&mut self, catalog: &ClipMetadataCatalog) {
        let t = self.cursor.clip_time_s();
        self.phase = match self.active_kind {
            ActiveKind::Stance => MovePhase::Stance,
            ActiveKind::RecoveryTail => MovePhase::Recovery,
            ActiveKind::Evade => {
                if self.cursor.is_invulnerable() {
                    MovePhase::Active
                } else if let Some(meta) = catalog.get(self.cursor.clip_name()) {
                    let evade_on = meta
                        .events
                        .iter()
                        .find(|e| matches!(e.token, crate::AnimEventToken::EvadeOn))
                        .map(|e| e.time);
                    let cancel_start = meta
                        .cancel_windows
                        .iter()
                        .map(|w| w.start_s)
                        .min_by(f32::total_cmp)
                        .unwrap_or(meta.length_s * 0.75);
                    if evade_on.is_some_and(|on| t < on) {
                        MovePhase::Windup
                    } else if t >= cancel_start {
                        MovePhase::Recovery
                    } else {
                        MovePhase::FollowThrough
                    }
                } else if t >= self.cursor.clip_length_s() * 0.75 {
                    MovePhase::Recovery
                } else {
                    MovePhase::Windup
                }
            }
            ActiveKind::Attack { .. } => {
                if let Some(meta) = catalog.get(self.cursor.clip_name()) {
                    let timing = derive_attack_timing(meta);
                    if t < timing.active_start {
                        MovePhase::Windup
                    } else if t <= timing.active_end {
                        MovePhase::Active
                    } else if !self.has_split_recovery && t >= timing.recovery_start {
                        MovePhase::Recovery
                    } else {
                        MovePhase::FollowThrough
                    }
                } else {
                    let len = self.cursor.clip_length_s().max(1e-3);
                    if t < len * 0.30 {
                        MovePhase::Windup
                    } else if t <= len * 0.55 {
                        MovePhase::Active
                    } else if t < len * 0.70 {
                        MovePhase::FollowThrough
                    } else {
                        MovePhase::Recovery
                    }
                }
            }
        };
    }
}

fn derive_attack_timing(meta: &ClipMeta) -> PhaseTiming {
    let len = meta.length_s.max(1e-3);
    let (active_start, active_end) = if !meta.hit_windows.is_empty() {
        let start = meta.hit_windows.iter().map(|w| w.start_s).fold(f32::INFINITY, f32::min);
        let end = meta.hit_windows.iter().map(|w| w.end_s).fold(0.0f32, f32::max);
        (start.clamp(0.0, len), end.clamp(start, len))
    } else if !meta.hit_times_s.is_empty() {
        let first = meta.hit_times_s[0];
        let last = *meta.hit_times_s.last().unwrap_or(&first);
        ((first - 0.040).max(0.0), (last + 0.060).min(len))
    } else {
        (len * 0.30, len * 0.55)
    };

    let cc_combo = meta
        .cancel_windows
        .iter()
        .find(|w| w.kind == CancelKind::Combo)
        .map(|w| w.start_s);
    let cc_dodge = meta
        .cancel_windows
        .iter()
        .find(|w| w.kind == CancelKind::Dodge)
        .map(|w| w.start_s);

    // Generous implicit combo cancel window: open from active_end through 88% of clip duration!
    let implicit_cancel_start = active_end.min(len);
    let implicit_cancel_end = (len * 0.88).max(implicit_cancel_start).min(len);
    let recovery_start = cc_combo
        .or(cc_dodge)
        .map(|c| c.max(active_end))
        .unwrap_or(implicit_cancel_start);

    PhaseTiming { active_start, active_end, recovery_start, implicit_cancel_start, implicit_cancel_end }
}

fn resolve_stance_clip(
    mode: CombatAnimMode,
    form: LightsaberForm,
    wield: WeaponWield,
    catalog: &ClipMetadataCatalog,
) -> String {
    if mode.is_redeemed() {
        match wield {
            WeaponWield::DualWield if catalog.get("rk_dw_stance").is_some() => {
                return "rk_dw_stance".to_string();
            }
            WeaponWield::TwoHand if catalog.get("rk_st_stance").is_some() => {
                return "rk_st_stance".to_string();
            }
            _ => {}
        }
    }
    form_stance_clip_for_mode(mode, form as u16, wield, |name| catalog.get(name).is_some())
}

#[inline]
fn has_loaded_clip(catalog: &ClipMetadataCatalog, name: &str) -> bool {
    catalog.get(name).is_some_and(|m| m.length_s > 0.0)
}

#[inline]
fn move_mag_sq(m: (f32, f32)) -> f32 {
    m.0 * m.0 + m.1 * m.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Animation, Controller, Event, Game, NODE_HEADER, Node, Part};

    fn make_clip(name: &str, length: f32, transition: f32, events: &[(&str, f32)], root_dx_dy: Option<(f32, f32)>) -> Animation {
        let mut nodes = Vec::new();
        if let Some((dx, dy)) = root_dx_dy {
            nodes.push(Node {
                flags: NODE_HEADER,
                supernode: 2,
                name_index: 2,
                name: "rootdummy".into(),
                parent: Some(1),
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: vec![Controller {
                    kind: Controller::POSITION,
                    target: 0x10,
                    columns: 3,
                    times: vec![0.0, length],
                    values: vec![0.0, 0.0, 0.0, dx, dy, 0.0],
                    packed_words: Vec::new(),
                }],
                part: Part::None,
            });
        }
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length,
            transition,
            root: "s_redeemed_combat".into(),
            node_count: 1,
            events: events.iter().map(|&(n, t)| Event { time: t, name: n.into() }).collect(),
            nodes,
        }
    }

    fn build_20_clip_catalog() -> ClipMetadataCatalog {
        let model = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_combat".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_combat".into()],
            nodes: Vec::new(),
            animations: vec![
                // Stances g2r2..g2r7
                make_clip("g2r2", 1.3333, 0.25, &[], None),
                make_clip("g2r3", 1.3333, 0.25, &[], None),
                make_clip("g2r4", 1.3333, 0.25, &[], None),
                make_clip("g2r5", 1.3333, 0.25, &[], None),
                make_clip("g2r6", 1.3333, 0.25, &[], None),
                make_clip("g2r7", 1.3333, 0.25, &[], None),
                // Unarmed chain + heavies
                make_clip("rk_jab", 0.800, 0.15, &[("snd_footstep", 0.1667), ("hit", 0.2667)], Some((0.0, 0.22))),
                make_clip(
                    "rk_cross",
                    0.8667,
                    0.15,
                    &[
                        ("snd_footstep", 0.1667),
                        ("hit_on", 0.300),
                        ("hit", 0.3333),
                        ("hit_off", 0.400),
                        ("cc:dodge", 0.4333),
                        ("cc:combo", 0.4667),
                    ],
                    Some((0.0, 0.24)),
                ),
                make_clip("rk_elbow", 1.000, 0.20, &[("snd_footstep", 0.2333), ("hit", 0.400), ("snd_footstep", 0.8333)], Some((0.0, 0.25))),
                make_clip(
                    "rk_knee",
                    1.000,
                    0.18,
                    &[
                        ("snd_footstep", 0.200),
                        ("hit_on", 0.400),
                        ("hit", 0.4333),
                        ("hit_off", 0.500),
                        ("cc:dodge", 0.5667),
                        ("cc:combo", 0.600),
                    ],
                    Some((0.0, 0.31)),
                ),
                make_clip(
                    "rk_roundhouse",
                    1.1333,
                    0.20,
                    &[
                        ("hit_on", 0.4667),
                        ("hit", 0.500),
                        ("hit_off", 0.5667),
                        ("cc:dodge", 0.6667),
                        ("cc:combo", 0.7333),
                    ],
                    Some((0.0, 0.26)),
                ),
                make_clip(
                    "rk_low_sweep",
                    1.0667,
                    0.20,
                    &[
                        ("hit_on", 0.4333),
                        ("hit", 0.4667),
                        ("hit_off", 0.5667),
                        ("cc:dodge", 0.600),
                        ("cc:combo", 0.6333),
                    ],
                    Some((0.0, 0.25)),
                ),
                // Soresu chain
                make_clip(
                    "rk_sor_l1",
                    0.800,
                    0.15,
                    &[
                        ("swingshort", 0.1333),
                        ("hit_on", 0.3333),
                        ("hit", 0.3667),
                        ("cc:dodge", 0.4333),
                        ("hit_off", 0.4333),
                        ("cc:combo", 0.4667),
                    ],
                    Some((0.0, 0.17)),
                ),
                make_clip(
                    "rk_sor_l2",
                    0.8333,
                    0.15,
                    &[
                        ("hit_on", 0.3333),
                        ("hit", 0.3667),
                        ("cc:dodge", 0.4333),
                        ("hit_off", 0.4333),
                        ("cc:combo", 0.4667),
                    ],
                    Some((0.0, 0.28)),
                ),
                make_clip("rk_sor_hvy", 1.400, 0.25, &[("swinglong", 0.500), ("hit", 0.600)], Some((0.0, 0.27))),
                // Juyo chain
                make_clip(
                    "rk_juyo_l1",
                    0.900,
                    0.16,
                    &[
                        ("swinglong", 0.2667),
                        ("hit_on", 0.3667),
                        ("hit", 0.400),
                        ("cc:dodge", 0.500),
                        ("hit_off", 0.500),
                        ("cc:combo", 0.5333),
                    ],
                    Some((0.0, 0.434)),
                ),
                make_clip(
                    "rk_juyo_hvy",
                    1.3333,
                    0.22,
                    &[
                        ("hit_on", 0.600),
                        ("hit", 0.6333),
                        ("hs:150", 0.6333),
                        ("hit_off", 0.7333),
                        ("cc:dodge", 0.900),
                    ],
                    Some((0.0, 0.528)),
                ),
                make_clip(
                    "rk_juyo_spin",
                    1.4667,
                    0.25,
                    &[("swinglong", 0.2667), ("hit:1", 0.600), ("swingtwirl", 0.700), ("hit:2", 0.950)],
                    Some((0.0, 0.19)),
                ),
                // Evades
                make_clip(
                    "rk_evade_l",
                    0.600,
                    0.10,
                    &[
                        ("evade_on", 0.100),
                        ("snd_footstep", 0.100),
                        ("evade", 0.2667),
                        ("evade_off", 0.4333),
                        ("cc:combo", 0.4667),
                        ("cc:dodge", 0.4667),
                    ],
                    Some((-1.2264, 0.0)),
                ),
                make_clip(
                    "rk_evade_r",
                    0.600,
                    0.10,
                    &[
                        ("evade_on", 0.100),
                        ("evade", 0.2667),
                        ("evade_off", 0.4333),
                        ("cc:combo", 0.4667),
                        ("cc:dodge", 0.4667),
                    ],
                    Some((1.2264, 0.0)),
                ),
            ],
        };
        ClipMetadataCatalog::from_model(&model)
    }

    #[test]
    fn unarmed_4_hit_light_chain_and_heavy_sweep_roundhouse_with_40ms_crossfade() {
        let cat = build_20_clip_catalog();
        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::Unarmed,
            &cat,
        );
        assert_eq!(fsm.phase(), MovePhase::Stance);

        // Step 0: rk_jab (0.800s at ShiiCho 0.86x tempo)
        let t0 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert!(matches!(t0, ComboTransition::StartAttack { ref clip, combo_step: 0, .. } if clip == "rk_jab"));
        assert_eq!(fsm.phase(), MovePhase::Windup);

        // Advance into Active (hit@0.2667 -> 0.310s real at 0.86x, active_end@0.3267 -> 0.380s real) -> buffer LightAttack!
        let s1 = fsm.step(&cat, 0.33);
        assert!(s1.events.iter().any(|e| e.is_hit()));
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat), ComboTransition::None);
        assert_eq!(fsm.buffered_input(), Some(CombatInput::LightAttack));

        // Step past active_end (0.3267 clip time) -> buffered rk_cross chains with silky 135 ms V4 crossfade!
        let s2 = fsm.step(&cat, 0.10);
        assert_eq!(s2.transitions.len(), 1);
        assert!(matches!(
            &s2.transitions[0],
            ComboTransition::BufferedChain { from_clip, to_clip, combo_step: 1, crossfade_s, .. }
                if from_clip == "rk_jab" && to_clip == "rk_cross" && (*crossfade_s - REDEEMED_COMBO_CROSSFADE_S).abs() < 1e-6
        ));

        // Chain rk_cross -> rk_elbow -> rk_knee -> rk_roundhouse!
        fsm.step(&cat, 0.56); // past cc:combo@0.4667 on rk_cross (0.56 * 0.86 = 0.4816)
        let t2 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert!(matches!(t2, ComboTransition::BufferedChain { ref to_clip, combo_step: 2, crossfade_s, .. }
            if to_clip == "rk_elbow" && (crossfade_s - REDEEMED_COMBO_CROSSFADE_S).abs() < 1e-6));

        fsm.step(&cat, 0.76);
        let t3 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert!(matches!(t3, ComboTransition::BufferedChain { ref to_clip, combo_step: 3, .. } if to_clip == "rk_knee"));

        // Heavy finisher after rk_knee -> rk_roundhouse -> rk_low_sweep!
        fsm.step(&cat, 0.74);
        let t4 = fsm.handle_input(CombatInput::HeavyAttack, &cat);
        assert!(matches!(t4, ComboTransition::BufferedChain { ref to_clip, is_heavy: true, .. } if to_clip == "rk_roundhouse"));

        fsm.step(&cat, 0.88);
        let t5 = fsm.handle_input(CombatInput::HeavyAttack, &cat);
        assert!(matches!(t5, ComboTransition::BufferedChain { ref to_clip, is_heavy: true, .. } if to_clip == "rk_low_sweep"));
    }

    #[test]
    fn soresu_and_juyo_chains_and_form_switches_map_cleanly() {
        let cat = build_20_clip_catalog();
        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::Soresu,
            WeaponWield::OneHand,
            &cat,
        );
        assert_eq!(fsm.active_clip(), "g2r3");

        // Soresu chain: rk_sor_l1 -> rk_sor_l2 -> rk_sor_hvy (Soresu tempo = 0.82 -> 0.60s real = 0.492s clip!)
        let t0 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(t0.clip_name(), Some("rk_sor_l1"));
        fsm.step(&cat, 0.60);
        let t1 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(t1.clip_name(), Some("rk_sor_l2"));
        fsm.step(&cat, 0.60);
        let t2 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(t2.clip_name(), Some("rk_sor_hvy"));

        // Let rk_sor_hvy (1.400s / 0.82 = 1.707s) finish naturally back to g2r3.
        let end = fsm.step(&cat, 1.78);
        assert!(matches!(end.transitions.last(), Some(ComboTransition::ReturnToStance { stance_clip, .. }) if stance_clip == "g2r3"));

        // Switch form to Juyo -> g2r7 stance and Juyo chain rk_juyo_l1 -> rk_juyo_hvy -> rk_juyo_spin!
        let sw = fsm.handle_input(CombatInput::FormSwitch(LightsaberForm::Juyo), &cat);
        assert!(matches!(sw, ComboTransition::FormSwitched { form: LightsaberForm::Juyo, ref stance_clip, .. } if stance_clip == "g2r7"));
        assert_eq!(fsm.active_clip(), "g2r7");

        let j0 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(j0.clip_name(), Some("rk_juyo_l1"));
        fsm.step(&cat, 0.58);
        let j1 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(j1.clip_name(), Some("rk_juyo_hvy"));
        // Step through rk_juyo_hvy to cc:dodge / recovery and chain to rk_juyo_spin (2-hit!).
        fsm.step(&cat, 1.05);
        let j2 = fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(j2.clip_name(), Some("rk_juyo_spin"));
        let spin_out = fsm.step(&cat, 1.15);
        let spin_hits = spin_out.events.iter().filter(|e| e.is_hit()).count();
        assert_eq!(spin_hits, 2, "rk_juyo_spin must fire both hit:1 and hit:2");
    }

    #[test]
    fn evade_cancels_windup_and_recovery_and_drives_iframes_from_events() {
        let cat = build_20_clip_catalog();
        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::Juyo,
            WeaponWield::OneHand,
            &cat,
        );

        // Start rk_juyo_hvy (hit_on@0.600 -> Windup is [0.0, 0.600)).
        fsm.handle_input(CombatInput::HeavyAttack, &cat);
        fsm.step(&cat, 0.15);
        assert_eq!(fsm.phase(), MovePhase::Windup);

        // Early windup evade cancel executes immediately with 40 ms crossfade!
        let ev = fsm.handle_input(CombatInput::EvadeLeft, &cat);
        assert!(matches!(
            ev,
            ComboTransition::StartEvade { ref clip, cancelled_phase: MovePhase::Windup, crossfade_s, .. }
                if clip == "rk_evade_l" && (crossfade_s - 0.040).abs() < 1e-6
        ));
        assert!(!fsm.is_invulnerable());

        // Step to 0.05s (still before evade_on@0.100) -> vulnerable.
        fsm.step(&cat, 0.05);
        assert!(!fsm.is_invulnerable());
        assert_eq!(fsm.phase(), MovePhase::Windup);

        // Step past evade_on@0.100 -> invulnerable! KNOCKBACK and DAMAGE blocked by i-frames + priority!
        let s_on = fsm.step(&cat, 0.06);
        assert!(s_on.is_invulnerable);
        assert!(fsm.is_invulnerable());
        assert!(!fsm.can_preempt(AnimPriority::KNOCKBACK));
        assert!(!fsm.can_preempt(AnimPriority::DAMAGE));
        assert!(fsm.can_preempt(AnimPriority::DIE));

        // Pressing EvadeRight during active evade i-frames does NOT immediately interrupt (buffers instead!).
        assert_eq!(fsm.handle_input(CombatInput::EvadeRight, &cat), ComboTransition::None);
        assert!(fsm.is_invulnerable());

        // Step past evade_off@0.4333 (to 0.44s) -> i-frames close cleanly!
        let s_off = fsm.step(&cat, 0.33);
        assert!(!s_off.is_invulnerable);
        assert!(!fsm.is_invulnerable());

        // Step past cc:dodge@0.4667 -> Recovery opens, immediate EvadeRight cancel works!
        let _ = fsm.step(&cat, 0.04);
        let ev_r = fsm.handle_input(CombatInput::EvadeRight, &cat);
        assert!(matches!(ev_r, ComboTransition::StartEvade { ref clip, .. } if clip == "rk_evade_r"));
    }

    #[test]
    fn input_buffer_expires_after_320ms_preventing_early_mashing() {
        assert!((DEFAULT_INPUT_BUFFER_S - 0.320).abs() < 1e-6);
        let cat = build_20_clip_catalog();
        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::Soresu,
            WeaponWield::OneHand,
            &cat,
        );
        fsm.handle_input(CombatInput::LightAttack, &cat); // rk_sor_l1, cc:combo@0.4667 (~0.569s real at 0.82x)

        // Mash LightAttack way too early (at t=0.05s, >500ms before cc:combo opens).
        fsm.step(&cat, 0.05);
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat), ComboTransition::None);
        assert_eq!(fsm.buffered_input(), Some(CombatInput::LightAttack));

        // Still alive at +0.28s (within 320 ms generous V4 buffer!)
        fsm.step(&cat, 0.28);
        assert_eq!(fsm.buffered_input(), Some(CombatInput::LightAttack));

        // After another 0.08s (total 0.36s > 320 ms), buffer expires cleanly!
        fsm.step(&cat, 0.08);
        assert_eq!(fsm.buffered_input(), None);

        // Advancing past cc:combo@0.4667 does NOT chain because the early mash expired.
        let s = fsm.step(&cat, 0.22);
        assert!(s.transitions.is_empty());
        assert_eq!(fsm.active_clip(), "rk_sor_l1");

        // Fresh input buffered 270 ms before cc:combo opens DOES chain cleanly!
        fsm.reset_to_stance(&cat);
        fsm.handle_input(CombatInput::LightAttack, &cat);
        fsm.step(&cat, 0.30); // ~0.269s before cc:combo@0.569s real -> inside 320 ms window!
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat), ComboTransition::None);
        let chained = fsm.step(&cat, 0.28);
        assert!(matches!(chained.transitions.as_slice(), [ComboTransition::BufferedChain { to_clip, .. }] if to_clip == "rk_sor_l2"));
    }

    #[test]
    fn split_clip_star_and_tran_skips_recovery_when_buffered_or_plays_tran_when_unbuffered() {
        let model = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_split".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_split".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("g2r3", 1.0, 0.25, &[], None),
                make_clip("rk_sor_l1", 0.35, 0.15, &[("hit_on", 0.15), ("hit", 0.20), ("hit_off", 0.30)], None),
                make_clip("rk_sor_l1tran", 0.50, 0.04, &[], None),
                make_clip("rk_sor_l2", 0.40, 0.04, &[("hit", 0.20)], None),
            ],
        };
        let cat = ClipMetadataCatalog::from_model(&model);
        assert_eq!(cat.get("rk_sor_l1").unwrap().split_chain.recovery_clip.as_deref(), Some("rk_sor_l1tran"));

        // Case 1: unbuffered -> plays rk_sor_l1tran recovery tail, then returns to g2r3.
        let mut fsm = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Soresu, WeaponWield::OneHand, &cat);
        fsm.handle_input(CombatInput::LightAttack, &cat);
        let out = fsm.step(&cat, 0.45); // 0.35 / 0.82 = 0.427s real!
        assert!(matches!(
            out.transitions.as_slice(),
            [ComboTransition::EnterRecovery { recovery_clip, crossfade_s, .. }]
                if recovery_clip == "rk_sor_l1tran" && (*crossfade_s - 0.040).abs() < 1e-6
        ));
        assert_eq!(fsm.phase(), MovePhase::Recovery);
        let done = fsm.step(&cat, 0.55);
        assert!(matches!(done.transitions.as_slice(), [ComboTransition::ReturnToStance { stance_clip, .. }] if stance_clip == "g2r3"));

        // Case 2: buffered inside buffer window -> skips rk_sor_l1tran and chains straight to rk_sor_l2 in 40 ms!
        fsm.handle_input(CombatInput::LightAttack, &cat);
        fsm.step(&cat, 0.25);
        fsm.handle_input(CombatInput::LightAttack, &cat);
        let chained = fsm.step(&cat, 0.20);
        assert!(matches!(
            chained.transitions.as_slice(),
            [ComboTransition::BufferedChain { to_clip, crossfade_s, .. }]
                if to_clip == "rk_sor_l2" && (*crossfade_s - 0.040).abs() < 1e-6
        ));
    }

    #[test]
    fn variable_duration_clips_are_never_clamped_to_1_5s_and_vanilla_mode_is_inert() {
        let model = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_var".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_var".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("g2r3", 1.3333, 0.25, &[], None),
                // Long 2.40s heavy clip with a late hit at 1.95s (must NOT be clamped to 1.5s!).
                make_clip("rk_sor_hvy", 2.40, 0.20, &[("hit:1", 0.60), ("hit:2", 1.95)], None),
            ],
        };
        let cat = ClipMetadataCatalog::from_model(&model);

        let mut redeemed = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Soresu, WeaponWield::OneHand, &cat);
        redeemed.handle_input(CombatInput::HeavyAttack, &cat);
        let mid = redeemed.step(&cat, 1.60);
        assert_eq!(redeemed.active_clip(), "rk_sor_hvy", "2.40s clip must still be playing past 1.5s!");
        assert!((mid.clip_duration_s - 2.40).abs() < 1e-5);
        assert_eq!(mid.events.iter().filter(|e| e.is_hit()).count(), 1);

        let late = redeemed.step(&cat, 0.85); // (1.60 + 0.85) * 0.82 = 2.009s -> crosses hit:2@1.95s!
        assert_eq!(late.events.iter().filter(|e| e.is_hit()).count(), 1);
        assert_eq!(late.events.iter().find(|e| e.is_hit()).unwrap().hit_ordinal, Some(2));

        // Vanilla mode must remain 100% inert and resolve vanilla g2r1!
        let mut vanilla = CombatComboState::new(CombatAnimMode::Vanilla, LightsaberForm::Soresu, WeaponWield::OneHand, &cat);
        assert_eq!(vanilla.active_clip(), "g2r1");
        assert_eq!(vanilla.handle_input(CombatInput::HeavyAttack, &cat), ComboTransition::None);
        assert_eq!(vanilla.handle_input(CombatInput::EvadeLeft, &cat), ComboTransition::None);
        let v_out = vanilla.step(&cat, 0.5);
        assert!(v_out.transitions.is_empty());
        assert!(v_out.events.is_empty());
        assert!(!v_out.is_invulnerable);
        assert_eq!(vanilla.active_clip(), "g2r1");
    }

    fn build_v2_branching_catalog() -> ClipMetadataCatalog {
        let std_ev: &[(&str, f32)] = &[
            ("hit_on", 0.25),
            ("hit", 0.30),
            ("hit_off", 0.38),
            ("cc:dodge", 0.40),
            ("cc:combo", 0.42),
        ];
        let model = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_v2".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_v2".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("g2r2", 1.33, 0.25, &[], None),
                make_clip("g2r3", 1.33, 0.25, &[], None),
                make_clip("g2r4", 1.33, 0.25, &[], None),
                make_clip("g2r5", 1.33, 0.25, &[], None),
                make_clip("g2r6", 1.33, 0.25, &[], None),
                make_clip("g2r7", 1.33, 0.25, &[], None),
                // V2 Lightsaber clips
                make_clip("rk_ls_l1", 0.80, 0.14, std_ev, Some((0.0, 0.25))),
                make_clip("rk_ls_l2", 0.80, 0.14, std_ev, Some((0.0, 0.28))),
                make_clip("rk_ls_l3", 0.90, 0.14, std_ev, Some((0.0, 0.32))),
                make_clip("rk_ls_l4", 0.95, 0.15, std_ev, Some((0.0, 0.30))),
                make_clip("rk_ls_hvy_up", 1.00, 0.16, std_ev, Some((0.0, 0.35))),
                make_clip("rk_ls_hvy_spin", 1.20, 0.18, std_ev, Some((0.0, 0.30))),
                make_clip("rk_ls_hvy_cleave", 1.15, 0.18, std_ev, Some((0.0, 0.45))),
                make_clip("rk_ls_hvy_thrust", 1.05, 0.16, std_ev, Some((0.0, 0.60))),
                make_clip("rk_ls_dodge_atk", 0.85, 0.10, std_ev, Some((0.0, 0.50))),
                // V2 Unarmed clips
                make_clip("rk_jab", 0.75, 0.12, std_ev, Some((0.0, 0.20))),
                make_clip("rk_cross", 0.80, 0.12, std_ev, Some((0.0, 0.24))),
                make_clip("rk_elbow", 0.85, 0.14, std_ev, Some((0.0, 0.25))),
                make_clip("rk_knee", 0.90, 0.14, std_ev, Some((0.0, 0.30))),
                make_clip("rk_roundhouse", 1.00, 0.16, std_ev, Some((0.0, 0.28))),
                make_clip("rk_low_sweep", 0.95, 0.16, std_ev, Some((0.0, 0.25))),
                make_clip("rk_backfist", 0.85, 0.14, std_ev, Some((0.0, 0.26))),
                make_clip("rk_spin_heel", 1.10, 0.18, std_ev, Some((0.0, 0.32))),
                // Evades including rk_evade_b
                make_clip("rk_evade_l", 0.60, 0.10, &[("evade_on", 0.10), ("evade_off", 0.42), ("cc:combo", 0.44), ("cc:dodge", 0.44)], Some((-1.25, 0.0))),
                make_clip("rk_evade_r", 0.60, 0.10, &[("evade_on", 0.10), ("evade_off", 0.42), ("cc:combo", 0.44), ("cc:dodge", 0.44)], Some((1.25, 0.0))),
                make_clip("rk_evade_b", 0.60, 0.10, &[("evade_on", 0.10), ("evade_off", 0.42), ("cc:combo", 0.44), ("cc:dodge", 0.44)], Some((0.0, -1.25))),
            ],
        };
        ClipMetadataCatalog::from_model(&model)
    }

    #[test]
    fn v2_branching_lightsaber_and_unarmed_trees_and_dodge_counters() {
        let cat = build_v2_branching_catalog();

        // Lightsaber Makashi X-Y-X-X-Y mixed branch on V2 catalog (falls back cleanly from rk_mak_* -> rk_ls_*)!
        let mut ls = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Makashi, WeaponWield::OneHand, &cat);
        assert_eq!(ls.next_branch_hints(), (Some("Makashi Flick-Cut"), Some("Needle Lunge")));
        assert_eq!(ls.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_ls_l1"));
        assert_eq!(ls.combo_path_tokens(), "X");
        assert_eq!(ls.current_move_display_name(), "Makashi Flick-Cut");
        assert_eq!(ls.next_branch_hints(), (Some("Duelist Riposte"), Some("Heart Piercer")));

        ls.step(&cat, 0.50);
        assert_eq!(ls.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_ls_hvy_thrust"));
        assert_eq!(ls.combo_path_tokens(), "X - Y");
        assert_eq!(ls.current_move_display_name(), "Heart Piercer");

        ls.step(&cat, 0.50);
        assert_eq!(ls.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_ls_l1"));
        assert_eq!(ls.combo_path_tokens(), "X - Y - X");
        assert_eq!(ls.current_move_display_name(), "En-Garde Press");

        ls.step(&cat, 0.50);
        assert_eq!(ls.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_ls_l2"));
        assert_eq!(ls.combo_path_tokens(), "X - Y - X - X");
        assert_eq!(ls.current_move_display_name(), "Riposte Bind");

        ls.step(&cat, 0.50);
        assert_eq!(ls.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_ls_hvy_thrust"));
        assert_eq!(ls.combo_path_tokens(), "X - Y - X - X - Y");
        assert_eq!(ls.current_move_display_name(), "HEART PIERCER");
        assert_eq!(ls.combo_depth(), 5);
        assert!(ls.is_deep_finisher());

        // EvadeBack -> X dodge counter!
        ls.reset_to_stance(&cat);
        let ev = ls.handle_input(CombatInput::EvadeBack, &cat);
        assert_eq!(ev.clip_name(), Some("rk_evade_b"));
        assert!(!ls.is_evade_back_fallback());
        ls.step(&cat, 0.46);
        let counter = ls.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(counter.clip_name(), Some("rk_ls_dodge_atk"));
        assert!(ls.is_dodge_counter());
        assert_eq!(ls.combo_path_tokens(), "EVADE -> X");

        // Unarmed V2 Form VII Juyo X-Y-X-X-Y -> rk_spin_heel & Form Speed * Form Tempo scaling!
        let mut ua = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Juyo, WeaponWield::UnarmedStyle, &cat);
        ua.set_attack_rate_scale(1.30);
        let t0 = ua.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(t0.clip_name(), Some("rk_jab"));
        assert!(
            (ua.playback_rate() - 1.30 * form_base_tempo(LightsaberForm::Juyo)).abs() < 1e-4,
            "Force Speed * Form Tempo must scale attack rate"
        );
        ua.step(&cat, 0.40);
        assert_eq!(ua.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_backfist"));
        ua.step(&cat, 0.40);
        assert_eq!(ua.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_cross"));
        ua.step(&cat, 0.40);
        assert_eq!(ua.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_elbow"));
        ua.step(&cat, 0.40);
        assert_eq!(ua.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_spin_heel"));

        // EvadeBack fallback on legacy 20-clip catalog (without rk_evade_b) falls back to rk_evade_l!
        let legacy = build_20_clip_catalog();
        let mut leg = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Soresu, WeaponWield::OneHand, &legacy);
        let ev_fb = leg.handle_input(CombatInput::EvadeBack, &legacy);
        assert_eq!(ev_fb.clip_name(), Some("rk_evade_l"));
        assert!(leg.is_evade_back_fallback());
    }

    fn build_v3_full_54_clip_catalog() -> ClipMetadataCatalog {
        let std_ev: &[(&str, f32)] = &[
            ("hit_on", 0.25),
            ("hit", 0.30),
            ("hit_off", 0.38),
            ("cc:dodge", 0.40),
            ("cc:combo", 0.42),
        ];
        let mut cat = build_v2_branching_catalog();
        let extra = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_v3".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_v3".into()],
            nodes: Vec::new(),
            animations: vec![
                // V3 Form-specific armed clips
                make_clip("rk_mak_l1", 0.78, 0.14, std_ev, Some((0.0, 0.26))),
                make_clip("rk_mak_l2", 0.80, 0.14, std_ev, Some((0.0, 0.28))),
                make_clip("rk_ata_leap", 1.05, 0.16, std_ev, Some((0.0, 0.55))),
                make_clip("rk_djm_l1", 0.92, 0.15, std_ev, Some((0.0, 0.30))),
                make_clip("rk_djm_hvy", 1.24, 0.18, std_ev, Some((0.0, 0.48))),
                make_clip("rk_nim_l1", 0.84, 0.14, std_ev, Some((0.0, 0.26))),
                // V3 Form-specific unarmed clips
                make_clip("rk_ua_teep", 0.82, 0.14, std_ev, Some((0.0, 0.24))),
                make_clip("rk_ua_upper", 0.92, 0.14, std_ev, Some((0.0, 0.26))),
                make_clip("rk_ua_hook", 0.85, 0.14, std_ev, Some((0.0, 0.24))),
                make_clip("rk_ua_palm", 0.78, 0.12, std_ev, Some((0.0, 0.25))),
                make_clip("rk_ua_sidekick", 0.96, 0.16, std_ev, Some((0.0, 0.34))),
                // V3 Guard / Parry / Force Storm / Force Wave
                make_clip("rk_ls_guard", 1.20, 0.12, &[], None),
                make_clip("rk_ua_guard", 1.20, 0.12, &[], None),
                make_clip("rk_ls_parry", 0.55, 0.08, std_ev, None),
                make_clip("rk_force_wave", 0.95, 0.12, &[], None),
                make_clip("rk_force_storm", 1.13, 0.12, &[], None),
            ],
        };
        cat.ingest_model(&extra);
        cat
    }

    #[test]
    fn v3_all_7_armed_and_unarmed_forms_have_distinct_trees_and_tempos() {
        let cat = build_v3_full_54_clip_catalog();

        // Expected deliberate V4 tempos for all 7 KOTOR II forms!
        let expected_tempos = [
            (LightsaberForm::ShiiCho, 0.86f32),
            (LightsaberForm::Makashi, 0.90),
            (LightsaberForm::Soresu, 0.82),
            (LightsaberForm::Ataru, 0.94),
            (LightsaberForm::Shien, 0.74),
            (LightsaberForm::Niman, 0.86),
            (LightsaberForm::Juyo, 0.98),
        ];
        for (form, tempo) in expected_tempos {
            assert!((form_base_tempo(form) - tempo).abs() < 1e-6, "tempo mismatch for {form:?}");
        }

        // Verify ALL 7 Armed movesets on 54-clip V3 fallback catalog (X, X-X, X-X-X, X-X-X-X, Y, X-Y, X-X-Y, X-X-X-Y)!
        let armed_expected: &[(LightsaberForm, [&str; 4], &str, &str, &str, &str)] = &[
            (LightsaberForm::ShiiCho, ["rk_ls_l1", "rk_ls_l2", "rk_ls_l3", "rk_ls_l4"], "rk_ls_hvy_cleave", "rk_ls_hvy_up", "rk_ls_hvy_spin", "rk_ls_hvy_cleave"),
            (LightsaberForm::Makashi, ["rk_mak_l1", "rk_mak_l2", "rk_mak_l1", "rk_ls_hvy_thrust"], "rk_ls_hvy_thrust", "rk_mak_l2", "rk_ls_hvy_thrust", "rk_ls_hvy_thrust"),
            (LightsaberForm::Soresu, ["rk_ls_l1", "rk_ls_l2", "rk_ls_l3", "rk_ls_l4"], "rk_ls_hvy_up", "rk_ls_l3", "rk_ls_hvy_spin", "rk_ls_hvy_cleave"),
            (LightsaberForm::Ataru, ["rk_ls_l2", "rk_ls_l3", "rk_ata_leap", "rk_ls_hvy_spin"], "rk_ata_leap", "rk_ls_hvy_up", "rk_ls_hvy_spin", "rk_ata_leap"),
            (LightsaberForm::Shien, ["rk_djm_l1", "rk_ls_l2", "rk_djm_l1", "rk_ls_hvy_cleave"], "rk_djm_hvy", "rk_djm_hvy", "rk_djm_hvy", "rk_djm_hvy"),
            (LightsaberForm::Niman, ["rk_nim_l1", "rk_ls_l2", "rk_ls_l4", "rk_nim_l1"], "rk_ls_hvy_up", "rk_ls_hvy_spin", "rk_ls_hvy_thrust", "rk_ls_hvy_cleave"),
            (LightsaberForm::Juyo, ["rk_ls_l1", "rk_ls_l2", "rk_ls_l3", "rk_ls_l4"], "rk_ls_hvy_spin", "rk_djm_hvy", "rk_ls_hvy_spin", "rk_ls_hvy_spin"),
        ];

        for &(form, lights, y, xy, xxy, xxxy) in armed_expected {
            let mut fsm = CombatComboState::new(CombatAnimMode::Redeemed, form, WeaponWield::OneHand, &cat);
            let step_dt = 0.62; // safely past cc:combo@0.42 even at Shien 0.74x tempo (0.62*0.74=0.4588)!
            for (i, &want) in lights.iter().enumerate() {
                let tr = fsm.handle_input(CombatInput::LightAttack, &cat);
                assert_eq!(tr.clip_name(), Some(want), "armed {form:?} light step {}", i + 1);
                assert!((fsm.playback_rate() - form_base_tempo(form)).abs() < 1e-4);
                assert!(!fsm.is_current_strike_heavy());
                fsm.step(&cat, step_dt);
            }
            // Neutral Y
            fsm.reset_to_stance(&cat);
            let ty = fsm.handle_input(CombatInput::HeavyAttack, &cat);
            assert_eq!(ty.clip_name(), Some(y), "armed {form:?} neutral Y");
            assert!(fsm.is_current_strike_heavy());
            // X-Y
            fsm.reset_to_stance(&cat);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(xy), "armed {form:?} X-Y");
            // X-X-Y
            fsm.reset_to_stance(&cat);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(xxy), "armed {form:?} X-X-Y");
            // X-X-X-Y
            fsm.reset_to_stance(&cat);
            for _ in 0..3 {
                fsm.handle_input(CombatInput::LightAttack, &cat);
                fsm.step(&cat, step_dt);
            }
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(xxxy), "armed {form:?} X-X-X-Y");
        }

        // Verify ALL 7 Unarmed martial arts movesets!
        let unarmed_expected: &[(LightsaberForm, [&str; 4], &str, &str, &str, &str)] = &[
            (LightsaberForm::ShiiCho, ["rk_jab", "rk_cross", "rk_ua_teep", "rk_ua_upper"], "rk_ua_hook", "rk_low_sweep", "rk_roundhouse", "rk_ua_upper"),
            (LightsaberForm::Makashi, ["rk_ua_palm", "rk_jab", "rk_ua_palm", "rk_ua_sidekick"], "rk_ua_sidekick", "rk_backfist", "rk_ua_sidekick", "rk_roundhouse"),
            (LightsaberForm::Soresu, ["rk_jab", "rk_elbow", "rk_ua_teep", "rk_knee"], "rk_ua_teep", "rk_elbow", "rk_knee", "rk_roundhouse"),
            (LightsaberForm::Ataru, ["rk_ua_teep", "rk_backfist", "rk_knee", "rk_spin_heel"], "rk_knee", "rk_spin_heel", "rk_ua_sidekick", "rk_spin_heel"),
            (LightsaberForm::Shien, ["rk_ua_hook", "rk_cross", "rk_elbow", "rk_roundhouse"], "rk_ua_upper", "rk_knee", "rk_roundhouse", "rk_roundhouse"),
            (LightsaberForm::Niman, ["rk_ua_palm", "rk_low_sweep", "rk_backfist", "rk_ua_palm"], "rk_low_sweep", "rk_ua_palm", "rk_spin_heel", "rk_low_sweep"),
            (LightsaberForm::Juyo, ["rk_jab", "rk_ua_hook", "rk_elbow", "rk_spin_heel"], "rk_knee", "rk_backfist", "rk_low_sweep", "rk_spin_heel"),
        ];

        for &(form, lights, y, xy, xxy, xxxy) in unarmed_expected {
            let mut fsm = CombatComboState::new(CombatAnimMode::Redeemed, form, WeaponWield::UnarmedStyle, &cat);
            let step_dt = 0.62;
            for (i, &want) in lights.iter().enumerate() {
                let tr = fsm.handle_input(CombatInput::LightAttack, &cat);
                assert_eq!(tr.clip_name(), Some(want), "unarmed {form:?} light step {}", i + 1);
                fsm.step(&cat, step_dt);
            }
            fsm.reset_to_stance(&cat);
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(y), "unarmed {form:?} Y");
            fsm.reset_to_stance(&cat);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(xy), "unarmed {form:?} X-Y");
            fsm.reset_to_stance(&cat);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(xxy), "unarmed {form:?} X-X-Y");
            fsm.reset_to_stance(&cat);
            for _ in 0..3 {
                fsm.handle_input(CombatInput::LightAttack, &cat);
                fsm.step(&cat, step_dt);
            }
            assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some(xxxy), "unarmed {form:?} X-X-X-Y");
        }
    }

    fn build_v4_full_61_clip_catalog() -> ClipMetadataCatalog {
        let std_ev: &[(&str, f32)] = &[
            ("hit_on", 0.25),
            ("hit", 0.30),
            ("hit_off", 0.38),
            ("cc:dodge", 0.40),
            ("cc:combo", 0.42),
        ];
        let evade_ev: &[(&str, f32)] = &[
            ("evade_on", 0.08),
            ("evade_off", 0.46),
            ("cc:combo", 0.48),
            ("cc:dodge", 0.48),
        ];
        let mut cat = build_v3_full_54_clip_catalog();
        let extra = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_v4".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_v4".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("rk_mak_heartpiercer", 1.15, 0.14, std_ev, Some((0.0, 0.85))),
                make_clip("rk_evade_fwd", 0.58, 0.10, evade_ev, Some((0.0, 1.35))),
                make_clip("rk_evade_vault", 0.72, 0.10, evade_ev, Some((0.0, 4.40))),
                make_clip("rk_sor_orbit", 0.88, 0.14, std_ev, Some((0.0, 0.24))),
                make_clip("rk_ata_spin", 0.96, 0.14, std_ev, Some((0.0, 0.42))),
                make_clip("rk_juyo_flurry", 0.94, 0.14, std_ev, Some((0.0, 0.38))),
                make_clip("rk_ua_low_punish", 0.92, 0.14, std_ev, Some((0.0, 0.28))),
            ],
        };
        cat.ingest_model(&extra);
        cat
    }

    #[test]
    fn v4_61_clip_makashi_heart_piercer_forms_evades_and_kneeling_punish() {
        let v4 = build_v4_full_61_clip_catalog();
        let v3 = build_v3_full_54_clip_catalog();

        // 1. Form II Makashi X-Y-X-X-Y -> rk_mak_heartpiercer ("HEART PIERCER") with combo_depth == 5!
        let mut mak = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Makashi, WeaponWield::OneHand, &v4);
        assert_eq!(mak.handle_input(CombatInput::LightAttack, &v4).clip_name(), Some("rk_mak_l1"));
        assert_eq!(mak.combo_depth(), 1);
        assert!(!mak.is_deep_finisher());
        mak.step(&v4, 0.52);
        assert_eq!(mak.handle_input(CombatInput::HeavyAttack, &v4).clip_name(), Some("rk_mak_heartpiercer"));
        assert_eq!(mak.current_move_display_name(), "Heart Piercer");
        assert_eq!(mak.combo_depth(), 2);
        mak.step(&v4, 0.52);
        assert_eq!(mak.handle_input(CombatInput::LightAttack, &v4).clip_name(), Some("rk_mak_l1"));
        assert_eq!(mak.current_move_display_name(), "En-Garde Press");
        assert_eq!(mak.combo_depth(), 3);
        mak.step(&v4, 0.52);
        assert_eq!(mak.handle_input(CombatInput::LightAttack, &v4).clip_name(), Some("rk_mak_l2"));
        assert_eq!(mak.current_move_display_name(), "Riposte Bind");
        assert_eq!(mak.combo_depth(), 4);
        assert_eq!(mak.next_branch_hints().1, Some("HEART PIERCER"));
        mak.step(&v4, 0.52);
        let fin = mak.handle_input(CombatInput::HeavyAttack, &v4);
        assert_eq!(fin.clip_name(), Some("rk_mak_heartpiercer"));
        assert_eq!(mak.current_move_display_name(), "HEART PIERCER");
        assert_eq!(mak.combo_depth(), 5);
        assert!(mak.is_deep_finisher());
        assert!(mak.is_current_strike_heavy());

        // 2. Form III Soresu uses rk_sor_orbit in X-X & X-Y; Form IV Ataru uses rk_ata_spin; Form VII Juyo uses rk_juyo_flurry!
        let mut sor = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Soresu, WeaponWield::OneHand, &v4);
        sor.handle_input(CombatInput::LightAttack, &v4);
        sor.step(&v4, 0.56);
        assert_eq!(sor.handle_input(CombatInput::LightAttack, &v4).clip_name(), Some("rk_sor_orbit"));
        sor.reset_to_stance(&v4);
        sor.handle_input(CombatInput::LightAttack, &v4);
        sor.step(&v4, 0.56);
        assert_eq!(sor.handle_input(CombatInput::HeavyAttack, &v4).clip_name(), Some("rk_sor_orbit"));

        let mut ata = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Ataru, WeaponWield::OneHand, &v4);
        ata.handle_input(CombatInput::LightAttack, &v4);
        ata.step(&v4, 0.50);
        assert_eq!(ata.handle_input(CombatInput::LightAttack, &v4).clip_name(), Some("rk_ata_spin"));

        let mut juyo = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Juyo, WeaponWield::OneHand, &v4);
        juyo.handle_input(CombatInput::LightAttack, &v4);
        juyo.step(&v4, 0.48);
        assert_eq!(juyo.handle_input(CombatInput::LightAttack, &v4).clip_name(), Some("rk_juyo_flurry"));

        // 3. EvadeForward & EvadeVault select V4 clips on 61-clip pack and fall back cleanly on 54-clip pack!
        assert_eq!(mak.handle_input(CombatInput::EvadeForward, &v4).clip_name(), Some("rk_evade_fwd"));
        mak.reset_to_stance(&v4);
        assert_eq!(mak.handle_input(CombatInput::EvadeVault, &v4).clip_name(), Some("rk_evade_vault"));
        assert!(mak.is_vault_evading());

        let mut mak_v3 = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::Makashi, WeaponWield::OneHand, &v3);
        assert_eq!(mak_v3.handle_input(CombatInput::EvadeForward, &v3).clip_name(), Some("rk_evade_r"));
        mak_v3.reset_to_stance(&v3);
        assert_eq!(mak_v3.handle_input(CombatInput::EvadeVault, &v3).clip_name(), Some("rk_ata_leap"));
        assert!(mak_v3.is_vault_evading());
        mak_v3.step(&v3, 0.25);
        assert!(mak_v3.is_invulnerable(), "EvadeVault fallback rk_ata_leap must still grant airborne i-frames");

        // 4. Unarmed kneeling Guard-Broken punish routes rk_ua_low_punish (V4) / rk_low_sweep (V3 fallback)!
        let mut ua = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::ShiiCho, WeaponWield::UnarmedStyle, &v4);
        ua.set_target_kneeling(true);
        assert_eq!(ua.handle_input(CombatInput::HeavyAttack, &v4).clip_name(), Some("rk_ua_low_punish"));
        assert_eq!(ua.current_move_display_name(), "Kneeling Low Punish");

        let mut ua_v3 = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::ShiiCho, WeaponWield::UnarmedStyle, &v3);
        ua_v3.set_target_kneeling(true);
        assert_eq!(ua_v3.handle_input(CombatInput::HeavyAttack, &v3).clip_name(), Some("rk_low_sweep"));
    }

    #[test]
    fn zero_dead_combo_branches_across_hl_lhh_llhl_hhl_and_all_weaves() {
        let mut cat = build_v4_full_61_clip_catalog();
        // Add V5 Ataru aerial clips & Juyo spin to verify form-specific guard-shatter & flow resets!
        let std_ev: &[(&str, f32)] = &[
            ("hit_on", 0.25),
            ("hit", 0.30),
            ("hit_off", 0.38),
            ("cc:dodge", 0.40),
            ("cc:combo", 0.42),
        ];
        let v5_extra = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_v5_extra".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_v5_extra".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("rk_ata_somersault", 1.15, 0.14, std_ev, Some((0.0, 0.55))),
                make_clip("rk_ata_butterfly", 1.00, 0.14, std_ev, Some((0.0, 0.45))),
                make_clip("rk_ata_backflip", 0.95, 0.14, std_ev, Some((0.0, -0.45))),
                make_clip("rk_juyo_spin", 1.20, 0.16, std_ev, Some((0.0, 0.35))),
            ],
        };
        cat.ingest_model(&v5_extra);

        let all_forms = [
            LightsaberForm::ShiiCho,
            LightsaberForm::Makashi,
            LightsaberForm::Soresu,
            LightsaberForm::Ataru,
            LightsaberForm::Shien,
            LightsaberForm::Niman,
            LightsaberForm::Juyo,
        ];

        // 1. Exhaustively test ALL 30 L/H paths of length 1..=4 across all 7 Lightsaber forms!
        let step_dt = 0.62; // reliably enters cc:combo even at Shien 0.74x tempo
        for form in all_forms {
            for len in 1..=4usize {
                for mask in 0..(1usize << len) {
                    let mut fsm = CombatComboState::new(CombatAnimMode::Redeemed, form, WeaponWield::OneHand, &cat);
                    for bit in 0..len {
                        let input = if (mask >> bit) & 1 == 1 {
                            CombatInput::HeavyAttack
                        } else {
                            CombatInput::LightAttack
                        };
                        let tr = fsm.handle_input(input, &cat);
                        assert!(
                            tr.clip_name().is_some(),
                            "dead lightsaber branch for {form:?} len={len} mask={mask:#b} at step {}",
                            bit + 1
                        );
                        fsm.step(&cat, step_dt);
                    }
                }
            }
        }

        // 2. Spot-check signature newly wired branches: [H, L], [L, H, H], [L, L, H, L], [H, H, L]!
        // Shien [L, H, H] -> rk_djm_hvy; Ataru [L, H, H] -> rk_ata_somersault; Ataru [L, L, H, L] -> rk_ata_butterfly;
        // Soresu [L, L, H, L] -> rk_sor_orbit; Juyo [L, H, H] -> rk_juyo_spin!
        let check_seq = |form: LightsaberForm, seq: &[CombatInput]| -> Option<String> {
            let mut fsm = CombatComboState::new(CombatAnimMode::Redeemed, form, WeaponWield::OneHand, &cat);
            let mut last = None;
            for &inp in seq {
                let tr = fsm.handle_input(inp, &cat);
                last = tr.clip_name().map(str::to_string);
                fsm.step(&cat, step_dt);
            }
            last
        };
        use CombatInput::{HeavyAttack as H, LightAttack as L};
        assert_eq!(check_seq(LightsaberForm::ShiiCho, &[H, L]).as_deref(), Some("rk_ls_l2"));
        assert_eq!(check_seq(LightsaberForm::Shien, &[L, H, H]).as_deref(), Some("rk_djm_hvy"));
        assert_eq!(check_seq(LightsaberForm::Ataru, &[L, H, H]).as_deref(), Some("rk_ata_somersault"));
        assert_eq!(check_seq(LightsaberForm::Juyo, &[L, H, H]).as_deref(), Some("rk_juyo_spin"));
        assert_eq!(check_seq(LightsaberForm::ShiiCho, &[L, L, H, L]).as_deref(), Some("rk_ls_l3"));
        assert_eq!(check_seq(LightsaberForm::Ataru, &[L, L, H, L]).as_deref(), Some("rk_ata_butterfly"));
        assert_eq!(check_seq(LightsaberForm::Soresu, &[L, L, H, L]).as_deref(), Some("rk_sor_orbit"));
        assert_eq!(check_seq(LightsaberForm::ShiiCho, &[H, H, L]).as_deref(), Some("rk_ls_l1"));
    }

    #[test]
    fn four_unarmed_martial_disciplines_have_distinct_trees_and_zero_dead_branches() {
        let cat = build_v4_full_61_clip_catalog();
        assert_eq!(UnarmedStyle::default(), UnarmedStyle::EchaniBoxing);

        let expected: &[(UnarmedStyle, [&str; 4], [&str; 2], &str)] = &[
            (
                UnarmedStyle::EchaniBoxing,
                ["rk_jab", "rk_cross", "rk_ua_hook", "rk_ua_upper"],
                ["rk_roundhouse", "rk_spin_heel"],
                "rk_ua_upper",
            ),
            (
                UnarmedStyle::WingChunCenterline,
                ["rk_ua_palm", "rk_jab", "rk_elbow", "rk_backfist"],
                ["rk_ua_teep", "rk_backfist"],
                "rk_elbow",
            ),
            (
                UnarmedStyle::TempestCapoeira,
                ["rk_low_sweep", "rk_ua_sidekick", "rk_roundhouse", "rk_spin_heel"],
                ["rk_spin_heel", "rk_ua_low_punish"],
                "rk_ua_sidekick",
            ),
            (
                UnarmedStyle::TerasKasiEightLimbs,
                ["rk_elbow", "rk_knee", "rk_ua_upper", "rk_knee"],
                ["rk_ua_low_punish", "rk_spin_heel"],
                "rk_knee",
            ),
        ];

        let step_dt = 0.62;
        for &(style, light_seq, heavy_seq, lh_clip) in expected {
            let mut fsm = CombatComboState::new(
                CombatAnimMode::Redeemed,
                LightsaberForm::ShiiCho,
                WeaponWield::UnarmedStyle,
                &cat,
            );
            assert_eq!(fsm.unarmed_style(), UnarmedStyle::EchaniBoxing);
            fsm.set_unarmed_style(style);
            assert_eq!(fsm.unarmed_style(), style);

            // Light 4-hit chain
            for (idx, &want) in light_seq.iter().enumerate() {
                let tr = fsm.handle_input(CombatInput::LightAttack, &cat);
                assert_eq!(tr.clip_name(), Some(want), "{style:?} L step {}", idx + 1);
                fsm.step(&cat, step_dt);
            }

            // Heavy 2-hit chain
            fsm.reset_to_stance(&cat);
            for (idx, &want) in heavy_seq.iter().enumerate() {
                let tr = fsm.handle_input(CombatInput::HeavyAttack, &cat);
                assert_eq!(tr.clip_name(), Some(want), "{style:?} H step {}", idx + 1);
                fsm.step(&cat, step_dt);
            }

            // L-H signature branch
            fsm.reset_to_stance(&cat);
            fsm.handle_input(CombatInput::LightAttack, &cat);
            fsm.step(&cat, step_dt);
            assert_eq!(
                fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(),
                Some(lh_clip),
                "{style:?} L-H"
            );

            // Exhaustive zero-dead-branch check across ALL 30 L/H paths of length 1..=4!
            for len in 1..=4usize {
                for mask in 0..(1usize << len) {
                    fsm.reset_to_stance(&cat);
                    for bit in 0..len {
                        let inp = if (mask >> bit) & 1 == 1 {
                            CombatInput::HeavyAttack
                        } else {
                            CombatInput::LightAttack
                        };
                        let tr = fsm.handle_input(inp, &cat);
                        assert!(
                            tr.clip_name().is_some(),
                            "dead unarmed branch for {style:?} len={len} mask={mask:#b} at step {}",
                            bit + 1
                        );
                        fsm.step(&cat, step_dt);
                    }
                }
            }
        }
    }

    #[test]
    fn guarded_form_switch_enforces_cancel_window_and_550ms_cooldown() {
        let cat = build_v4_full_61_clip_catalog();
        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );
        assert_eq!(fsm.style_switch_cooldown_s(), 0.0);

        // 1. In neutral Stance with cooldown 0.0: switch succeeds and arms 0.55 s cooldown!
        let sw1 = fsm.try_switch_form_guarded(LightsaberForm::Makashi, &cat);
        assert!(matches!(sw1, ComboTransition::FormSwitched { form: LightsaberForm::Makashi, .. }));
        assert!((fsm.style_switch_cooldown_s() - STYLE_SWITCH_COOLDOWN_S).abs() < 1e-6);

        // 2. Immediate spam-switch during 0.55 s cooldown is blocked (even in neutral Stance!).
        assert_eq!(fsm.try_switch_form_guarded(LightsaberForm::Juyo, &cat), ComboTransition::None);
        assert_eq!(fsm.active_form(), LightsaberForm::Makashi);

        // 3. Partial tick (0.40 s < 0.55 s): still blocked!
        fsm.step(&cat, 0.40);
        assert!(fsm.style_switch_cooldown_s() > 0.10);
        assert_eq!(fsm.try_switch_form_guarded(LightsaberForm::Juyo, &cat), ComboTransition::None);
        assert_eq!(fsm.active_form(), LightsaberForm::Makashi);

        // 4. Finish cooldown (+0.20 s -> total 0.60 s >= 0.55 s): start an attack and try to
        //    recovery-cancel-exploit during Windup & Active frames -> BLOCKED!
        fsm.step(&cat, 0.20);
        assert_eq!(fsm.style_switch_cooldown_s(), 0.0);
        fsm.handle_input(CombatInput::LightAttack, &cat);
        assert_eq!(fsm.phase(), MovePhase::Windup);
        assert_eq!(fsm.try_switch_form_guarded(LightsaberForm::Juyo, &cat), ComboTransition::None);

        fsm.step(&cat, 0.30); // 0.30 * 0.90 = 0.27s clip -> inside Active [0.25, 0.38]!
        assert_eq!(fsm.phase(), MovePhase::Active);
        assert_eq!(fsm.try_switch_form_guarded(LightsaberForm::Juyo, &cat), ComboTransition::None);

        // 5. Once cc:combo / Recovery opens (0.42s clip -> +0.20s -> 0.45s clip) and cooldown == 0.0:
        //    guarded switch succeeds and re-arms the 0.55 s cooldown!
        fsm.step(&cat, 0.20);
        let sw2 = fsm.try_switch_form_guarded(LightsaberForm::Juyo, &cat);
        assert!(matches!(sw2, ComboTransition::FormSwitched { form: LightsaberForm::Juyo, .. }));
        assert!((fsm.style_switch_cooldown_s() - STYLE_SWITCH_COOLDOWN_S).abs() < 1e-6);

        // 6. CombatInput::FormSwitch via handle_input also respects the 0.55 s cooldown!
        assert_eq!(fsm.handle_input(CombatInput::FormSwitch(LightsaberForm::Soresu), &cat), ComboTransition::None);
        assert_eq!(fsm.active_form(), LightsaberForm::Juyo);
        // Step past buffer (0.35 s) while still inside 0.55 s cooldown -> does not sneak through!
        let mid = fsm.step(&cat, 0.35);
        assert!(mid.transitions.is_empty());
        assert_eq!(fsm.active_form(), LightsaberForm::Juyo);
        // After cooldown finishes (+0.25 s), fresh FormSwitch succeeds cleanly!
        fsm.step(&cat, 0.25);
        let sw3 = fsm.handle_input(CombatInput::FormSwitch(LightsaberForm::Soresu), &cat);
        assert!(matches!(sw3, ComboTransition::FormSwitched { form: LightsaberForm::Soresu, .. }));
    }

    #[test]
    fn dual_wield_and_saberstaff_route_to_rk_dw_and_rk_st_with_graceful_fallback() {
        let std_ev: &[(&str, f32)] = &[
            ("hit_on", 0.25),
            ("hit", 0.32),
            ("hit_off", 0.42),
            ("cc:dodge", 0.45),
            ("cc:combo", 0.48),
        ];
        let mut cat = build_v4_full_61_clip_catalog();

        // 1. Before rk_dw_* / rk_st_* clips exist in the catalog, both wields fall back cleanly to
        //    existing rk_ls_* / vanilla clips without panics or dead branches!
        let mut dw_fb = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::DualWield,
            &cat,
        );
        assert_eq!(dw_fb.resolve_guard_clip(&cat), "rk_ls_guard");
        assert_eq!(dw_fb.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_ls_l1"));

        let mut st_fb = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::TwoHand,
            &cat,
        );
        assert_eq!(st_fb.resolve_guard_clip(&cat), "rk_ls_guard");
        assert_eq!(st_fb.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_ls_l1"));

        // 2. Ingest all 18 authored Jar'Kai (rk_dw_*) and Saberstaff (rk_st_*) clips.
        let dw_st_pack = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_dw_st".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_dw_st".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("rk_dw_stance", 1.33, 0.20, &[], None),
                make_clip("rk_dw_run", 0.80, 0.15, &[], None),
                make_clip("rk_dw_guard", 1.00, 0.15, &[], None),
                make_clip("rk_dw_l1", 0.78, 0.12, std_ev, Some((0.0, 0.30))),
                make_clip("rk_dw_l2", 0.80, 0.12, std_ev, Some((0.0, 0.32))),
                make_clip("rk_dw_l3", 0.86, 0.12, std_ev, Some((0.0, 0.35))),
                make_clip("rk_dw_l4", 0.92, 0.14, std_ev, Some((0.0, 0.38))),
                make_clip("rk_dw_hvy", 0.98, 0.14, std_ev, Some((0.0, 0.42))),
                make_clip("rk_dw_spin", 1.05, 0.14, std_ev, Some((0.0, 0.45))),
                make_clip("rk_dw_crit_stance", 1.33, 0.20, &[], None),
                make_clip("rk_dw_crit_l1", 0.67, 0.08, std_ev, Some((0.0, 0.42))),
                make_clip("rk_dw_crit_l2", 0.73, 0.08, std_ev, Some((0.0, 0.44))),
                make_clip("rk_dw_crit_l3", 0.87, 0.10, std_ev, Some((0.0, 0.50))),
                make_clip("rk_dw_crit_hvy", 0.93, 0.10, std_ev, Some((0.0, 0.62))),
                make_clip("rk_dw_crit_spin", 1.00, 0.10, std_ev, Some((0.0, 0.60))),
                make_clip("rk_st_stance", 1.33, 0.20, &[], None),
                make_clip("rk_st_run", 0.80, 0.15, &[], None),
                make_clip("rk_st_guard", 1.00, 0.15, &[], None),
                make_clip("rk_st_l1", 0.82, 0.12, std_ev, Some((0.0, 0.32))),
                make_clip("rk_st_l2", 0.84, 0.12, std_ev, Some((0.0, 0.34))),
                make_clip("rk_st_l3", 0.88, 0.12, std_ev, Some((0.0, 0.36))),
                make_clip("rk_st_l4", 0.94, 0.14, std_ev, Some((0.0, 0.38))),
                make_clip("rk_st_hvy", 1.02, 0.14, std_ev, Some((0.0, 0.44))),
                make_clip("rk_st_spin", 1.10, 0.14, std_ev, Some((0.0, 0.46))),
            ],
        };
        cat.ingest_model(&dw_st_pack);

        let step_dt = 0.62;
        for (wield, prefix) in [(WeaponWield::DualWield, "rk_dw"), (WeaponWield::TwoHand, "rk_st")] {
            let mut fsm = CombatComboState::new(CombatAnimMode::Redeemed, LightsaberForm::ShiiCho, wield, &cat);
            assert_eq!(fsm.current_stance_clip(&cat), format!("{prefix}_stance"));
            assert_eq!(fsm.resolve_run_clip(&cat), format!("{prefix}_run"));
            assert_eq!(fsm.resolve_guard_clip(&cat), format!("{prefix}_guard"));
            assert_eq!(fsm.resolve_spin_finisher_clip(&cat), format!("{prefix}_spin"));

            // Light L1 -> L2 -> L3 -> L4
            for (idx, suffix) in ["l1", "l2", "l3", "l4"].iter().enumerate() {
                let tr = fsm.handle_input(CombatInput::LightAttack, &cat);
                assert_eq!(tr.clip_name(), Some(format!("{prefix}_{suffix}").as_str()), "{wield:?} L{}", idx + 1);
                fsm.step(&cat, step_dt);
            }

            // Heavy H1 -> H2 (hvy -> spin)
            fsm.reset_to_stance(&cat);
            assert_eq!(
                fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(),
                Some(format!("{prefix}_hvy").as_str())
            );
            fsm.step(&cat, step_dt);
            assert_eq!(
                fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(),
                Some(format!("{prefix}_spin").as_str())
            );

            // Exhaustively verify all 30 L/H paths of length 1..=4 route strictly to prefix_* with zero dead branches!
            for len in 1..=4usize {
                for mask in 0..(1usize << len) {
                    fsm.reset_to_stance(&cat);
                    for bit in 0..len {
                        let inp = if (mask >> bit) & 1 == 1 {
                            CombatInput::HeavyAttack
                        } else {
                            CombatInput::LightAttack
                        };
                        let tr = fsm.handle_input(inp, &cat);
                        let clip = tr.clip_name().expect("no dead branch");
                        assert!(
                            clip.starts_with(prefix),
                            "expected {prefix}_* for {wield:?} len={len} mask={mask:#b}, got {clip}"
                        );
                        fsm.step(&cat, step_dt);
                    }
                }
            }
        }

        // 3. Critical Strike discipline on DualWield routes onto dedicated `rk_dw_crit_*` clips!
        let mut crit_fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::DualWield,
            &cat,
        );
        crit_fsm.set_melee_discipline_with_catalog(MeleeDiscipline::CriticalStrike, &cat);
        assert_eq!(crit_fsm.current_stance_clip(&cat), "rk_dw_crit_stance");
        assert_eq!(crit_fsm.resolve_spin_finisher_clip(&cat), "rk_dw_crit_spin");
        assert_eq!(crit_fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dw_crit_l1"));
        crit_fsm.step(&cat, step_dt);
        assert_eq!(crit_fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dw_crit_l2"));
        crit_fsm.step(&cat, step_dt);
        assert_eq!(crit_fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dw_crit_l3"));
        crit_fsm.step(&cat, step_dt);
        assert_eq!(crit_fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dw_crit_spin"));

        crit_fsm.reset_to_stance(&cat);
        assert_eq!(crit_fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_dw_crit_hvy"));
        crit_fsm.step(&cat, step_dt);
        assert_eq!(crit_fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_dw_crit_spin"));
    }

    #[test]
    fn melee_weapon_archetypes_disciplines_and_new_form_signatures_route_cleanly() {
        let std_ev: &[(&str, f32)] = &[
            ("hit_on", 0.25),
            ("hit", 0.32),
            ("hit_off", 0.42),
            ("cc:dodge", 0.45),
            ("cc:combo", 0.48),
        ];
        let mut cat = build_v4_full_61_clip_catalog();
        let pack = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_overhaul".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_overhaul".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("rk_st_stance", 1.00, 0.16, &[], None),
                make_clip("rk_st_l1", 0.72, 0.12, std_ev, Some((0.0, 0.30))),
                make_clip("rk_st_l2", 0.72, 0.12, std_ev, Some((0.0, 0.30))),
                make_clip("rk_st_l3", 0.80, 0.12, std_ev, Some((0.0, 0.32))),
                make_clip("rk_st_l4", 0.88, 0.12, std_ev, Some((0.0, 0.36))),
                make_clip("rk_st_hvy", 0.84, 0.12, std_ev, Some((0.0, 0.42))),
                make_clip("rk_st_spin", 0.90, 0.12, std_ev, Some((0.0, 0.44))),
                make_clip("rk_pole_stance", 1.20, 0.16, &[], None),
                make_clip("rk_pole_l1", 0.73, 0.12, std_ev, Some((0.0, 0.38))),
                make_clip("rk_pole_l2", 0.77, 0.12, std_ev, Some((0.0, 0.34))),
                make_clip("rk_pole_l3", 0.77, 0.12, std_ev, Some((0.0, 0.34))),
                make_clip("rk_pole_hvy", 0.90, 0.12, std_ev, Some((0.0, 0.48))),
                make_clip("rk_baton_l1", 0.60, 0.10, std_ev, Some((0.0, 0.24))),
                make_clip("rk_baton_l2", 0.60, 0.10, std_ev, Some((0.0, 0.24))),
                make_clip("rk_baton_hvy", 0.73, 0.12, std_ev, Some((0.0, 0.32))),
                make_clip("rk_axe_l1", 0.80, 0.12, std_ev, Some((0.0, 0.34))),
                make_clip("rk_axe_hvy", 0.93, 0.14, std_ev, Some((0.0, 0.44))),
                make_clip("rk_djm_avalanche", 0.90, 0.12, std_ev, Some((0.0, 0.46))),
                make_clip("rk_djm_counter", 0.73, 0.10, std_ev, Some((0.0, 0.32))),
                make_clip("rk_nim_l2", 0.73, 0.10, std_ev, Some((0.0, 0.28))),
                make_clip("rk_nim_hvy", 0.87, 0.12, std_ev, Some((0.0, 0.40))),
                make_clip("rk_juyo_spin", 0.90, 0.14, std_ev, Some((0.0, 0.36))),
            ],
        };
        cat.ingest_model(&pack);

        let step_dt = 0.68;

        // 1. Single-ended polearms route to rk_pole_stance and rk_pole_* clips with zero dead branches.
        let mut pole = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::TwoHand,
            &cat,
        );
        pole.set_melee_weapon_archetype(MeleeWeaponArchetype::SingleEndedPolearm, &cat);
        assert_eq!(pole.current_stance_clip(&cat), "rk_pole_stance");
        assert_eq!(pole.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_pole_l1"));
        pole.step(&cat, step_dt);
        assert_eq!(pole.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_pole_l2"));
        pole.step(&cat, step_dt);
        assert_eq!(pole.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_pole_l3"));
        pole.step(&cat, step_dt);
        assert_eq!(pole.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_pole_hvy"));

        // 2. Stun Baton / Short Blade routes strictly to snappy 1H rk_baton_* clips.
        let mut baton = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );
        baton.set_melee_weapon_archetype(MeleeWeaponArchetype::BatonShortBlade, &cat);
        assert_eq!(baton.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_baton_l1"));
        baton.step(&cat, step_dt);
        assert_eq!(baton.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_baton_l2"));
        baton.step(&cat, step_dt);
        assert_eq!(baton.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_baton_hvy"));

        // 3. Heavy Battleaxe routes to rk_axe_l1 / rk_axe_hvy.
        let mut axe = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );
        axe.set_melee_weapon_archetype(MeleeWeaponArchetype::HeavyAxe, &cat);
        assert_eq!(axe.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_axe_l1"));
        axe.step(&cat, step_dt);
        assert_eq!(axe.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_axe_hvy"));

        // 4. Non-Jedi 1H Standard disciplines produce distinct openers!
        let mut non_jedi = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );
        non_jedi.set_melee_discipline_with_catalog(MeleeDiscipline::Power, &cat);
        assert_eq!(non_jedi.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_djm_l1"));
        non_jedi.reset_to_stance(&cat);
        non_jedi.set_melee_discipline_with_catalog(MeleeDiscipline::CriticalStrike, &cat);
        assert_eq!(non_jedi.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_mak_l1"));
        non_jedi.reset_to_stance(&cat);
        non_jedi.set_melee_discipline_with_catalog(MeleeDiscipline::Flurry, &cat);
        assert_eq!(non_jedi.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_ls_l1"));
        non_jedi.step(&cat, step_dt);
        assert_eq!(non_jedi.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_juyo_flurry"));

        // 5. Djem So & Niman new signature clips trigger cleanly!
        let mut djm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::Shien,
            WeaponWield::OneHand,
            &cat,
        );
        assert_eq!(djm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_djm_l1"));
        djm.step(&cat, step_dt);
        assert_eq!(djm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_djm_counter"));
        djm.step(&cat, step_dt);
        assert_eq!(djm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_djm_avalanche"));

        let mut nim = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::Niman,
            WeaponWield::OneHand,
            &cat,
        );
        assert_eq!(nim.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_nim_l1"));
        nim.step(&cat, step_dt);
        assert_eq!(nim.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_nim_l2"));
        nim.reset_to_stance(&cat);
        assert_eq!(nim.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_nim_hvy"));
    }

    #[test]
    fn vanilla_melee_mocap_routes_all_wields_and_disciplines_while_preserving_lightsabers() {
        let mut cat = build_v4_full_61_clip_catalog();
        let hit_light: &[(&str, f32)] = &[("Hit", 0.50)];
        let hit_heavy: &[(&str, f32)] = &[("Hit", 0.87)];
        let hit_flurry: &[(&str, f32)] = &[("Hit", 0.20), ("Hit", 0.53), ("Hit", 0.80)];
        let vanilla_pack = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_female02".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_female02".into()],
            nodes: Vec::new(),
            animations: vec![
                make_clip("g1r1", 1.000, 0.25, &[], None),
                make_clip("g2r1", 1.467, 0.25, &[], None),
                make_clip("g3r1", 1.333, 0.25, &[], None),
                make_clip("g4r1", 1.333, 0.25, &[], None),
                make_clip("g1a1", 1.467, 0.25, &[("Hit", 0.53)], None),
                make_clip("g1a2", 1.467, 0.25, &[("Hit", 0.53)], None),
                make_clip("g2a1", 1.467, 0.25, hit_light, None),
                make_clip("g2a2", 1.467, 0.25, hit_light, None),
                make_clip("g2a3", 1.467, 0.25, &[("Hit", 0.67)], None),
                make_clip("g2a4", 1.467, 0.25, hit_light, None),
                make_clip("g2a5", 1.467, 0.25, hit_light, None),
                make_clip("f2a1a", 1.467, 0.25, &[("Hit", 0.90)], None),
                make_clip("f2a1b", 1.467, 0.25, &[("Hit", 0.93)], None),
                make_clip("f2a1c", 1.467, 0.25, hit_heavy, None),
                make_clip("f2a2a", 1.467, 0.25, hit_flurry, None),
                make_clip("f2a2b", 1.467, 0.25, &[("Hit", 0.97)], None),
                make_clip("f2a2c", 1.467, 0.25, &[("Hit", 0.63)], None),
                make_clip("f2a3a", 1.467, 0.25, hit_heavy, None),
                make_clip("f2a3b", 1.467, 0.25, hit_heavy, None),
                make_clip("f2a3c", 1.467, 0.25, hit_heavy, None),
                make_clip("f2a4", 1.500, 0.25, hit_heavy, None),
                make_clip("c2a5", 1.467, 0.25, &[("Hit", 0.80)], None),
                make_clip("g3a1", 1.500, 0.25, hit_light, None),
                make_clip("g3a2", 1.500, 0.25, hit_light, None),
                make_clip("g3a3", 1.467, 0.25, hit_light, None),
                make_clip("g3a4", 1.467, 0.25, hit_light, None),
                make_clip("g3a5", 1.467, 0.25, hit_light, None),
                make_clip("f3a1a", 1.467, 0.25, &[("Hit", 0.90)], None),
                make_clip("f3a1b", 1.467, 0.25, &[("Hit", 0.93)], None),
                make_clip("f3a1c", 1.467, 0.25, hit_heavy, None),
                make_clip("f3a2a", 1.467, 0.25, hit_flurry, None),
                make_clip("f3a2c", 1.467, 0.25, hit_flurry, None),
                make_clip("f3a3a", 1.467, 0.25, hit_heavy, None),
                make_clip("f3a3b", 1.467, 0.25, hit_heavy, None),
                make_clip("f3a3c", 1.467, 0.25, hit_heavy, None),
                make_clip("f3a4", 1.500, 0.25, hit_heavy, None),
                make_clip("c3a5", 1.467, 0.25, &[("Hit", 0.80)], None),
                make_clip("g4a1", 1.500, 0.25, &[("Hit", 0.53)], None),
                make_clip("g4a2", 1.500, 0.25, hit_light, None),
                make_clip("g4a3", 1.467, 0.25, hit_light, None),
                make_clip("g4a4", 1.467, 0.25, hit_light, None),
                make_clip("g4a5", 1.467, 0.25, hit_light, None),
                make_clip("f4a1a", 1.467, 0.25, &[("Hit", 0.90)], None),
                make_clip("f4a1b", 1.467, 0.25, hit_heavy, None),
                make_clip("f4a1c", 1.467, 0.25, hit_heavy, None),
                make_clip("f4a2a", 1.467, 0.25, hit_flurry, None),
                make_clip("f4a2b", 1.467, 0.25, &[("Hit", 0.17), ("Hit", 0.97)], None),
                make_clip("f4a2c", 1.467, 0.25, hit_flurry, None),
                make_clip("f4a3a", 1.467, 0.25, hit_heavy, None),
                make_clip("f4a3b", 1.467, 0.25, &[("Hit", 0.83)], None),
                make_clip("f4a3c", 1.467, 0.25, hit_heavy, None),
                make_clip("f4a4", 1.500, 0.25, hit_heavy, None),
                make_clip("c4a5", 1.467, 0.25, &[("Hit", 0.80)], None),
            ],
        };
        cat.ingest_model(&vanilla_pack);

        // Apply actual shipped moveset TOML so cancel windows & hit windows match runtime!
        let toml_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../pack/movesets/redeemed_combat.toml");
        if let Ok(toml_str) = std::fs::read_to_string(toml_path) {
            cat.apply_moveset_toml(&toml_str).unwrap();
        }

        // 1. Lightsabers (use_vanilla_melee_mocap == false) stay 100% on Star Wars Form movesets!
        let mut saber = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::Makashi,
            WeaponWield::OneHand,
            &cat,
        );
        assert!(!saber.use_vanilla_melee_mocap());
        assert_eq!(saber.current_stance_clip(&cat), "g2r2");
        assert_eq!(saber.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_mak_l1"));

        // 2. Unarmed stays on martial-arts even if use_vanilla_melee_mocap is true!
        let mut unarmed = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::Unarmed,
            &cat,
        );
        unarmed.set_use_vanilla_melee_mocap_with_catalog(true, &cat);
        assert_eq!(unarmed.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_jab"));

        // 3. Stun Baton / Vibrocutter (1H BatonShortBlade) routes to g1r1 + g1a1/g1a2 + f2a*!
        let mut baton = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );
        baton.set_melee_weapon_archetype(MeleeWeaponArchetype::BatonShortBlade, &cat);
        baton.set_use_vanilla_melee_mocap_with_catalog(true, &cat);
        assert_eq!(baton.current_stance_clip(&cat), "g1r1");
        assert_eq!(baton.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("g1a1"));
        baton.step(&cat, 0.70);
        assert_eq!(baton.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("g1a2"));
        baton.step(&cat, 0.70);
        assert_eq!(baton.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("f2a4"));

        // 4. 1H Vibroblade across Balanced / Power / Flurry / CriticalStrike!
        let mut blade = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );
        blade.set_use_vanilla_melee_mocap_with_catalog(true, &cat);
        assert_eq!(blade.current_stance_clip(&cat), "g2r1");
        assert_eq!(blade.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("g2a1"));
        blade.reset_to_stance(&cat);
        blade.set_melee_discipline_with_catalog(MeleeDiscipline::Power, &cat);
        assert_eq!(blade.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("f2a3a"));
        blade.reset_to_stance(&cat);
        blade.set_melee_discipline_with_catalog(MeleeDiscipline::Flurry, &cat);
        assert_eq!(blade.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("f2a2a"));
        blade.reset_to_stance(&cat);
        blade.set_melee_discipline_with_catalog(MeleeDiscipline::CriticalStrike, &cat);
        assert_eq!(blade.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("f2a1a"));

        // 5. 2H Staff / Double-Blade / Polearm -> g3r1 + g3a*/f3a* (never f3a2b!).
        let mut staff = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::TwoHand,
            &cat,
        );
        staff.set_melee_weapon_archetype(MeleeWeaponArchetype::SingleEndedPolearm, &cat);
        staff.set_use_vanilla_melee_mocap_with_catalog(true, &cat);
        assert_eq!(staff.current_stance_clip(&cat), "g3r1");
        assert_eq!(staff.resolve_spin_finisher_clip(&cat), "f3a2a");
        assert_eq!(staff.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("g3a1"));
        staff.step(&cat, 0.70);
        assert_eq!(staff.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("g3a2"));
        staff.step(&cat, 0.70);
        assert_eq!(staff.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("f3a3b"));

        // 6. Dual-Wield non-lightsaber melee -> g4r1 + g4a*/f4a* across all 4 disciplines!
        let mut dual = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::DualWield,
            &cat,
        );
        dual.set_use_vanilla_melee_mocap_with_catalog(true, &cat);
        assert_eq!(dual.current_stance_clip(&cat), "g4r1");
        assert_eq!(dual.resolve_spin_finisher_clip(&cat), "f4a2a");
        for disc in [
            MeleeDiscipline::Balanced,
            MeleeDiscipline::Power,
            MeleeDiscipline::Flurry,
            MeleeDiscipline::CriticalStrike,
        ] {
            dual.set_melee_discipline_with_catalog(disc, &cat);
            dual.reset_to_stance(&cat);
            let tr_l1 = dual.handle_input(CombatInput::LightAttack, &cat);
            let l1 = tr_l1.clip_name().expect("L1");
            assert!(l1.starts_with("g4a") || l1.starts_with("f4a"), "expected vanilla DW clip for {disc:?}, got {l1}");
            dual.reset_to_stance(&cat);
            let tr_h1 = dual.handle_input(CombatInput::HeavyAttack, &cat);
            let h1 = tr_h1.clip_name().expect("H1");
            assert!(h1.starts_with("f4a") || h1.starts_with("c4a"), "expected vanilla DW heavy for {disc:?}, got {h1}");
        }
    }

    #[test]
    fn dual_vibroblade_archetype_routes_unique_rk_dwm_moveset_distinct_from_jarkai_and_vanilla() {
        let mut cat = ClipMetadataCatalog::new();
        let std_ev: &[(&str, f32)] = &[("hit_on", 0.15), ("hit", 0.30), ("hit_off", 0.45), ("cc:combo", 0.50)];
        let pack = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_dwm_test".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_dwm_test".into()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: 1,
                supernode: 0,
                name_index: 0,
                name: "s_redeemed_dwm_test".into(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: vec![
                make_clip("rk_dwm_stance", 1.20, 0.15, &[], None),
                make_clip("rk_dwm_run", 0.733, 0.15, &[], None),
                make_clip("rk_dwm_guard", 1.20, 0.15, &[], None),
                make_clip("rk_dwm_l1", 0.733, 0.12, std_ev, Some((0.0, 0.32))),
                make_clip("rk_dwm_l2", 0.733, 0.12, std_ev, Some((0.0, 0.34))),
                make_clip("rk_dwm_l3", 0.800, 0.12, std_ev, Some((0.0, 0.36))),
                make_clip("rk_dwm_l4", 0.867, 0.12, std_ev, Some((0.0, 0.38))),
                make_clip("rk_dwm_hvy", 0.933, 0.12, std_ev, Some((0.0, 0.44))),
                make_clip("rk_dwm_spin", 1.000, 0.12, std_ev, Some((0.0, 0.46))),
                make_clip("rk_dw_stance", 1.33, 0.15, &[], None),
                make_clip("rk_dw_l1", 0.78, 0.12, std_ev, Some((0.0, 0.30))),
                make_clip("rk_dw_crit_stance", 1.33, 0.15, &[], None),
                make_clip("rk_dw_crit_spin", 1.00, 0.12, std_ev, Some((0.0, 0.46))),
            ],
        };
        cat.ingest_model(&pack);

        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::DualWield,
            &cat,
        );
        fsm.set_melee_weapon_archetype(MeleeWeaponArchetype::DualVibroblade, &cat);
        assert_eq!(fsm.current_stance_clip(&cat), "rk_dwm_stance");
        assert_eq!(fsm.resolve_run_clip(&cat), "rk_dwm_run");
        assert_eq!(fsm.resolve_guard_clip(&cat), "rk_dwm_guard");
        assert_eq!(fsm.resolve_spin_finisher_clip(&cat), "rk_dwm_spin");

        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dwm_l1"));
        fsm.step(&cat, 0.62);
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dwm_l2"));
        fsm.step(&cat, 0.62);
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dwm_l3"));
        fsm.step(&cat, 0.62);
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_dwm_l4"));

        fsm.reset_to_stance(&cat);
        assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_dwm_hvy"));
        fsm.step(&cat, 0.68);
        assert_eq!(fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_dwm_spin"));

        // Every non-Jedi melee discipline (including CriticalStrike / DirtyDuelistCrit) must stay
        // strictly on our grounded steel `rk_dwm_*` choreography rather than Jar'Kai `rk_dw_crit_*`.
        for disc in [
            MeleeDiscipline::Balanced,
            MeleeDiscipline::Power,
            MeleeDiscipline::Flurry,
            MeleeDiscipline::CriticalStrike,
        ] {
            fsm.set_melee_discipline_with_catalog(disc, &cat);
            fsm.reset_to_stance(&cat);
            assert_eq!(fsm.current_stance_clip(&cat), "rk_dwm_stance", "stance for {disc:?}");
            assert_eq!(fsm.resolve_run_clip(&cat), "rk_dwm_run", "run for {disc:?}");
            assert_eq!(fsm.resolve_guard_clip(&cat), "rk_dwm_guard", "guard for {disc:?}");
            assert_eq!(fsm.resolve_spin_finisher_clip(&cat), "rk_dwm_spin", "spin for {disc:?}");
            let l1 = fsm.handle_input(CombatInput::LightAttack, &cat).clip_name().unwrap().to_string();
            assert!(l1.starts_with("rk_dwm_"), "L1 for {disc:?} must be rk_dwm_*, got {l1}");
            fsm.step(&cat, 0.62);
            let l2 = fsm.handle_input(CombatInput::LightAttack, &cat).clip_name().unwrap().to_string();
            assert!(l2.starts_with("rk_dwm_"), "L2 for {disc:?} must be rk_dwm_*, got {l2}");
            fsm.reset_to_stance(&cat);
            let h1 = fsm.handle_input(CombatInput::HeavyAttack, &cat).clip_name().unwrap().to_string();
            assert!(h1.starts_with("rk_dwm_"), "H1 for {disc:?} must be rk_dwm_*, got {h1}");
        }

        // Jar'Kai dual lightsabers (`Standard` archetype) + `CriticalStrike` still keep `rk_dw_crit_*`.
        fsm.set_melee_weapon_archetype(MeleeWeaponArchetype::Standard, &cat);
        fsm.set_melee_discipline_with_catalog(MeleeDiscipline::CriticalStrike, &cat);
        assert_eq!(fsm.current_stance_clip(&cat), "rk_dw_crit_stance");
        assert_eq!(fsm.resolve_spin_finisher_clip(&cat), "rk_dw_crit_spin");
    }

    #[test]
    fn forward_dodge_tracks_light_lunge_and_heavy_aoe_distinct_from_other_evades() {
        let mut cat = ClipMetadataCatalog::new();
        let std_ev: &[(&str, f32)] = &[("hit_on", 0.14), ("hit_off", 0.34), ("cc:combo", 0.36)];
        let evade_ev: &[(&str, f32)] = &[("evade_on", 0.04), ("evade_off", 0.24)];
        let pack = tsl_formats::mdl::Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_fwd_dodge_test".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["rootdummy".into()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: 1,
                supernode: 0,
                name_index: 0,
                name: "rootdummy".into(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: vec![
                make_clip("rk_ls_stance", 1.20, 0.15, &[], None),
                make_clip("rk_evade_fwd", 0.48, 0.08, evade_ev, None),
                make_clip("rk_evade_l", 0.48, 0.08, evade_ev, None),
                make_clip("rk_evade_r", 0.48, 0.08, evade_ev, None),
                make_clip("rk_evade_b", 0.48, 0.08, evade_ev, None),
                make_clip("rk_ls_l1", 0.70, 0.10, std_ev, Some((0.0, 0.30))),
                make_clip("rk_ls_l2", 0.70, 0.10, std_ev, Some((0.0, 0.30))),
                make_clip("rk_ls_dodge_atk", 0.70, 0.10, std_ev, Some((0.0, 0.30))),
                make_clip("rk_ls_hvy_cleave", 0.85, 0.10, std_ev, Some((0.0, 0.36))),
            ],
        };
        cat.ingest_model(&pack);

        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &cat,
        );

        // 1. Forward Evade -> buffered LightAttack sets `is_forward_dodge_light_lunge()` once cancel opens.
        assert!(matches!(
            fsm.handle_input(CombatInput::EvadeForward, &cat),
            ComboTransition::StartEvade { .. }
        ));
        assert!(fsm.is_forward_evading());
        fsm.step(&cat, 0.16);
        assert!(matches!(fsm.handle_input(CombatInput::LightAttack, &cat), ComboTransition::None));
        let out = fsm.step(&cat, 0.20);
        assert!(
            out.transitions.iter().any(|t| matches!(t, ComboTransition::StartAttack { is_heavy: false, .. })),
            "Buffered LightAttack during EvadeForward must launch attack on recovery"
        );
        assert!(fsm.is_forward_dodge_attack());
        assert!(fsm.is_forward_dodge_light_lunge());
        assert!(!fsm.is_forward_dodge_heavy_aoe());

        // Chaining to step 2 clears the forward-dodge opener flag.
        fsm.step(&cat, 0.42);
        assert!(matches!(
            fsm.handle_input(CombatInput::LightAttack, &cat),
            ComboTransition::BufferedChain { .. }
        ));
        assert!(!fsm.is_forward_dodge_attack());

        // 2. Forward Evade -> HeavyAttack sets `is_forward_dodge_heavy_aoe()`.
        fsm.reset_to_stance(&cat);
        assert!(matches!(
            fsm.handle_input(CombatInput::EvadeForward, &cat),
            ComboTransition::StartEvade { .. }
        ));
        fsm.step(&cat, 0.38);
        assert!(matches!(
            fsm.handle_input(CombatInput::HeavyAttack, &cat),
            ComboTransition::StartAttack { is_heavy: true, .. }
        ));
        assert!(fsm.is_forward_dodge_attack());
        assert!(fsm.is_forward_dodge_heavy_aoe());
        assert!(!fsm.is_forward_dodge_light_lunge());

        // 3. Backstep / Side Evade -> LightAttack does NOT set forward-dodge flags unless marked forward.
        fsm.reset_to_stance(&cat);
        assert!(matches!(
            fsm.handle_input(CombatInput::EvadeBack, &cat),
            ComboTransition::StartEvade { .. }
        ));
        assert!(!fsm.is_forward_evading());
        fsm.step(&cat, 0.38);
        assert!(matches!(
            fsm.handle_input(CombatInput::LightAttack, &cat),
            ComboTransition::StartAttack { is_heavy: false, .. }
        ));
        assert!(!fsm.is_forward_dodge_attack());
        assert!(fsm.is_dodge_counter());

        // 4. 360-deg camera-relative forward evade via `mark_active_evade_forward(true)` sets the flag too.
        fsm.reset_to_stance(&cat);
        assert!(matches!(
            fsm.handle_input(CombatInput::EvadeLeft, &cat),
            ComboTransition::StartEvade { .. }
        ));
        fsm.mark_active_evade_forward(true);
        assert!(fsm.is_forward_evading());
        fsm.step(&cat, 0.38);
        assert!(matches!(
            fsm.handle_input(CombatInput::HeavyAttack, &cat),
            ComboTransition::StartAttack { is_heavy: true, .. }
        ));
        assert!(fsm.is_forward_dodge_heavy_aoe());
    }

    #[test]
    fn resolve_echo_stagger_prefers_custom_in_redeemed_and_falls_back_cleanly() {
        let mut cat_with = ClipMetadataCatalog::new();
        let pack_with = tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "s_redeemed_combat".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_combat".into()],
            nodes: vec![],
            animations: vec![
                make_clip("rk_echo_stagger", 0.767, 0.08, &[("hit_off", 0.0), ("echo_stagger_on", 0.0), ("cc:evade", 0.567)], None),
                make_clip("g2d1", 0.667, 0.10, &[], None),
                make_clip("g3d1", 0.667, 0.10, &[], None),
                make_clip("g4d1", 0.667, 0.10, &[], None),
                make_clip("g8d1", 0.667, 0.10, &[], None),
            ],
        };
        cat_with.ingest_model(&pack_with);

        for wield in [WeaponWield::OneHand, WeaponWield::TwoHand, WeaponWield::DualWield, WeaponWield::Unarmed] {
            assert_eq!(
                resolve_echo_stagger_clip(CombatAnimMode::Redeemed, wield, &cat_with),
                ECHO_STAGGER_CLIP
            );
        }
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Vanilla, WeaponWield::OneHand, &cat_with), "g2d1");
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Vanilla, WeaponWield::TwoHand, &cat_with), "g3d1");
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Vanilla, WeaponWield::DualWield, &cat_with), "g4d1");
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Vanilla, WeaponWield::Unarmed, &cat_with), "g8d1");

        // Missing rk_echo_stagger falls back cleanly to vanilla damage-react clip.
        let empty = ClipMetadataCatalog::new();
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Redeemed, WeaponWield::OneHand, &empty), "g2d1");
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Redeemed, WeaponWield::TwoHand, &empty), "g3d1");
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Redeemed, WeaponWield::DualWield, &empty), "g4d1");
        assert_eq!(resolve_echo_stagger_clip(CombatAnimMode::Redeemed, WeaponWield::Unarmed, &empty), "g8d1");
    }

    #[test]
    fn teras_kasi_seven_strike_expansion_routes_all_seven_clips_with_zero_dead_branches() {
        let mut cat = build_v4_full_61_clip_catalog();
        let tk_specs: &[(&str, f32, f32, f32, f32, f32)] = &[
            ("rk_tk_shinkick", 0.533, 0.133, 0.167, 0.233, 0.333),
            ("rk_tk_lowknee", 0.600, 0.167, 0.233, 0.300, 0.400),
            ("rk_tk_legkick", 0.667, 0.200, 0.267, 0.333, 0.467),
            ("rk_tk_highknee", 0.733, 0.233, 0.300, 0.367, 0.500),
            ("rk_tk_highkick", 0.800, 0.267, 0.333, 0.433, 0.567),
            ("rk_tk_jumpknee", 0.867, 0.300, 0.400, 0.500, 0.633),
            ("rk_tk_superman", 0.933, 0.367, 0.467, 0.567, 0.700),
        ];
        let mut anims = Vec::new();
        for &(name, len, on_s, hit_s, off_s, cc_s) in tk_specs {
            anims.push(make_clip(
                name,
                len,
                0.08,
                &[
                    ("hit_on", on_s),
                    ("hit", hit_s),
                    ("hit_off", off_s),
                    ("cc:dodge", cc_s),
                    ("cc:combo", cc_s),
                ],
                Some((0.0, 0.24)),
            ));
        }
        let tk_model = tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "s_redeemed_combat".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_combat".into()],
            nodes: vec![],
            animations: anims,
        };
        cat.ingest_model(&tk_model);

        let mut fsm = CombatComboState::new(
            CombatAnimMode::Redeemed,
            LightsaberForm::ShiiCho,
            WeaponWield::UnarmedStyle,
            &cat,
        );
        fsm.set_unarmed_style(UnarmedStyle::TerasKasiEightLimbs);

        let mut seen = std::collections::HashSet::new();
        // Verify light chain: shinkick -> lowknee -> legkick -> highknee
        let want_l = ["rk_tk_shinkick", "rk_tk_lowknee", "rk_tk_legkick", "rk_tk_highknee"];
        for (i, &want) in want_l.iter().enumerate() {
            let tr = fsm.handle_input(CombatInput::LightAttack, &cat);
            assert_eq!(tr.clip_name(), Some(want), "Teras Kasi L step {}", i + 1);
            seen.insert(want.to_string());
            fsm.step(&cat, 0.55);
        }
        // Verify heavy chain: highkick -> superman
        fsm.reset_to_stance(&cat);
        for &want in ["rk_tk_highkick", "rk_tk_superman"].iter() {
            let tr = fsm.handle_input(CombatInput::HeavyAttack, &cat);
            assert_eq!(tr.clip_name(), Some(want));
            seen.insert(want.to_string());
            fsm.step(&cat, 0.72);
        }
        // Verify L-H branch -> jumpknee
        fsm.reset_to_stance(&cat);
        assert_eq!(fsm.handle_input(CombatInput::LightAttack, &cat).clip_name(), Some("rk_tk_shinkick"));
        fsm.step(&cat, 0.40);
        let lh = fsm.handle_input(CombatInput::HeavyAttack, &cat);
        assert_eq!(lh.clip_name(), Some("rk_tk_jumpknee"));
        seen.insert("rk_tk_jumpknee".into());

        // All 7 Teras Kasi strikes must be reachable!
        for clip in crate::catalog::TERAS_KASI_CLIPS {
            assert!(seen.contains(clip), "Teras Kasi clip {clip} not reached in combo tree");
        }

        // Exhaustive zero-dead-branch check across all 30 L/H paths of length 1..=4
        for len in 1..=4usize {
            for mask in 0..(1usize << len) {
                fsm.reset_to_stance(&cat);
                for bit in 0..len {
                    let inp = if (mask >> bit) & 1 == 1 {
                        CombatInput::HeavyAttack
                    } else {
                        CombatInput::LightAttack
                    };
                    let tr = fsm.handle_input(inp, &cat);
                    let clip = tr
                        .clip_name()
                        .unwrap_or_else(|| panic!("dead Teras Kasi branch len={len} mask={mask:#b} bit={bit}"));
                    let cc_s = cat
                        .get(clip)
                        .and_then(|m| {
                            m.cancel_windows
                                .iter()
                                .find(|w| w.kind == crate::CancelKind::Combo)
                                .map(|w| w.start_s)
                        })
                        .unwrap_or(0.45);
                    let dt = (cc_s / fsm.playback_rate().max(0.5)) + 0.02;
                    fsm.step(&cat, dt);
                }
            }
        }
    }
}
