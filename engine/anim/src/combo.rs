//! Phase 3 — Variable-Duration Combo / Cancel / Evade State Machine (`CombatComboState`).
//!
//! Brings Jade Empire's split active/recovery (`*` + `*tran`) 40 ms buffered crossfade flow,
//! `animpriority.2da` preemption rules, input buffering (~150 ms), and i-frame evade cancels
//! to Redeemed KOTOR while keeping `CombatAnimMode::Vanilla` 100% untouched.
//!
//! Key guarantees:
//! - **Variable-duration playback**: clips run at their authored `length_s / tempo` — NEVER
//! clamped or time-stretched to vanilla's hardcoded `1.5 s` round timer in `Redeemed` mode.
//! - **40 ms buffered crossfade**: chaining inside `cc:combo` (or at split-clip active handoff)
//! skips recovery and crossfades in [`DEFAULT_BUFFER_CROSSFADE_S`] (`0.040 s`).
//! - **Evade cancel & i-frames**: `EvadeLeft` (`rk_evade_l`) and `EvadeRight` (`rk_evade_r`)
//! cancel immediately out of `Windup` (early cancel window), `cc:dodge`, `Recovery`, or
//! `Stance`, and drive `is_invulnerable` directly from `AnimEventToken::EvadeOn` /
//! `AnimEventToken::EvadeOff` via [`HitCursor`].
//! - **Default 20-clip chains**:
//! - Unarmed: `rk_jab` -> `rk_cross` -> `rk_elbow` -> `rk_knee` (+ `rk_roundhouse` / `rk_low_sweep`)
//! - Soresu (`g2r3`): `rk_sor_l1` -> `rk_sor_l2` -> `rk_sor_hvy`
//! - Juyo (`g2r7`): `rk_juyo_l1` -> `rk_juyo_hvy` -> `rk_juyo_spin`
//! - Form stances `g2r2`..`g2r7` resolved cleanly via [`crate::stance`].

use crate::CombatAnimMode;
use crate::catalog::{AnimPriority, ClipMeta, ClipMetadataCatalog, ClipTransition, RootMotionSpec};
use crate::event::{CancelKind, DEFAULT_BUFFER_CROSSFADE_S, DEFAULT_RECOVERY_CROSSFADE_S};
use crate::hit_window::{FiredAnimEvent, HitCursor};
use crate::stance::{LightsaberForm, WeaponWield, form_stance_clip_for_mode};

/// Default input buffer window (seconds): inputs pressed within the last 320 ms before a
/// cancel window opens are remembered and fire cleanly so 5-step combos like `X-Y-X-X-Y` flow effortlessly.
pub const DEFAULT_INPUT_BUFFER_S: f32 = 0.320;

/// Smooth C² smootherstep combo-chain crossfade duration (seconds) between non-split Redeemed
/// strike clips, giving every form's arcs deliberate weight with zero abrupt pose snaps.
pub const REDEEMED_COMBO_CROSSFADE_S: f32 = 0.135;

/// Default neutral-to-attack blend-in duration (seconds), matching Jade Empire (`0.150 s`).
pub const DEFAULT_ATTACK_ENTER_CROSSFADE_S: f32 = 0.150;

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
            evade_back_fallback: false,
            is_vault_evade: false,
            target_kneeling: false,
            current_move_name: "Ready Stance",
            next_hints: (None, None),
            buffered: None,
            input_buffer_s: DEFAULT_INPUT_BUFFER_S,
            movement: (0.0, 0.0),
            has_split_recovery: false,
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
    /// `DIE` (`priority = 0, blocked_by = 0`) still preempts unconditionally.
    /// - Throughout an active evade (`VICTORY_AND_EVADE`), `KNOCKBACK` is structurally blocked
    /// by `AnimPriority::KNOCKBACK.blocked_by` (`TYPE_DIE | TYPE_VICTORY_AND_EVADE`).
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
                DEFAULT_UNARMED_LIGHT_CHAIN.iter().map(|&s| s.to_string()).collect()
            }
            WeaponWield::OneHand | WeaponWield::TwoHand | WeaponWield::DualWield => {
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
                DEFAULT_UNARMED_HEAVY_CHAIN.iter().map(|&s| s.to_string()).collect()
            }
            WeaponWield::OneHand | WeaponWield::TwoHand | WeaponWield::DualWield => {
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

    /// Returns the resolved stance clip name for the current form & wield.
    pub fn current_stance_clip(&self, catalog: &ClipMetadataCatalog) -> String {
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
        self.evade_back_fallback = false;
        self.is_vault_evade = false;
        self.current_move_name = "Ready Stance";
        self.buffered = None;
        self.has_split_recovery = false;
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
            CombatInput::EvadeLeft => self.try_evade(EVADE_LEFT_CLIP, false, false, "Left Dash Evade", catalog),
            CombatInput::EvadeRight => self.try_evade(EVADE_RIGHT_CLIP, false, false, "Right Dash Evade", catalog),
            CombatInput::EvadeBack => {
                if catalog.get(EVADE_BACK_CLIP).is_some() {
                    self.try_evade(EVADE_BACK_CLIP, false, false, "Backstep Evade", catalog)
                } else {
                    self.try_evade(EVADE_LEFT_CLIP, true, false, "Backstep Evade", catalog)
                }
            }
            CombatInput::EvadeForward => {
                let clip = if catalog.get(EVADE_FWD_CLIP).is_some() {
                    EVADE_FWD_CLIP
                } else {
                    EVADE_RIGHT_CLIP
                };
                self.try_evade(clip, false, false, "Forward Slip Evade", catalog)
            }
            CombatInput::EvadeVault => {
                let clip = if catalog.get(EVADE_VAULT_CLIP).is_some() {
                    EVADE_VAULT_CLIP
                } else if catalog.get("rk_ata_leap").is_some() {
                    "rk_ata_leap"
                } else {
                    EVADE_RIGHT_CLIP
                };
                self.try_evade(clip, false, true, "Force Jump Vault!", catalog)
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
                    [L] => pick(&["rk_cross", "rk_jab"], Some("rk_cross".into()), "Dodge Counter Cross"),
                    [H] => {
                        if self.target_kneeling {
                            pick(&[UNARMED_LOW_PUNISH_CLIP, "rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Kneeling Low Punish")
                        } else {
                            pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Dodge Sweep Counter")
                        }
                    }
                    _ => None,
                };
            }
            // V4 Unarmed Kneeling Punish: when striking a GUARD BROKEN kneeling enemy with Heavy (`Y`),
            // route directly into `rk_ua_low_punish` (fallback `rk_low_sweep`) so the strike slams cleanly
            // into the kneeling opponent instead of kicking high over their head!
            if self.target_kneeling && path.last() == Some(&H) && !path.is_empty() && path.len() <= 5 {
                let valid_heavy_slot = matches!(
                    path,
                    [H] | [H, H] | [L, H] | [L, L, H] | [L, L, L, H] | [L, H, L, L, H]
                );
                if valid_heavy_slot && (catalog.get(UNARMED_LOW_PUNISH_CLIP).is_some() || catalog.get("rk_low_sweep").is_some()) {
                    return pick(
                        &[UNARMED_LOW_PUNISH_CLIP, "rk_low_sweep"],
                        Some("rk_low_sweep".into()),
                        "Kneeling Low Punish",
                    );
                }
            }
            let has_v2_or_v3_unarmed = catalog.get("rk_backfist").is_some()
                || catalog.get("rk_spin_heel").is_some()
                || catalog.get("rk_ua_teep").is_some()
                || catalog.get("rk_ua_palm").is_some()
                || catalog.get("rk_ua_hook").is_some();
            if !has_v2_or_v3_unarmed {
                // Preserves legacy 20-clip 4-hit unarmed chain: jab -> cross -> elbow -> knee -> roundhouse -> sweep!
                return match path {
                    [L] => pick(&["rk_jab"], Some("rk_jab".into()), "Snap Jab"),
                    [L, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Muay Thai Elbow"),
                    [L, L, L, L] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [L, L, L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [L, L, L, L, H, H] => pick(&["rk_low_sweep"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [H, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    _ => None,
                };
            }
            // V3 Per-Form Unarmed Martial Arts Movesets (7 distinct disciplines with clean V2 fallbacks!).
            return match self.active_form {
                // Form I Shii-Cho: Boxing / Karate Basics
                ShiiCho => match path {
                    [L] => pick(&["rk_jab"], Some("rk_jab".into()), "Snap Jab"),
                    [L, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, L, L] => pick(&["rk_ua_teep", "rk_elbow"], Some("rk_elbow".into()), "Front Push Kick"),
                    [L, L, L, L] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Rising Uppercut"),
                    [H] => pick(&["rk_ua_hook", "rk_knee"], Some("rk_knee".into()), "Heavy Hook"),
                    [L, H] => pick(&["rk_low_sweep", "rk_backfist"], Some("rk_low_sweep".into()), "Low Leg Sweep"),
                    [L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "High Roundhouse"),
                    [L, L, L, H] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
                    [H, H] => pick(&["rk_ua_upper", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
                    [L, H, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, H, L, L] => pick(&["rk_ua_teep", "rk_elbow"], Some("rk_elbow".into()), "Front Push Kick"),
                    [L, H, L, L, H] => pick(&["rk_ua_upper", "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Haymaker Uppercut"),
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
                    [L, L, H] => pick(&["rk_ua_sidekick", "rk_roundhouse"], Some("rk_roundhouse".into()), "Piercing Side Kick"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Head-Snap Kick"),
                    [H, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Head-Snap Kick"),
                    [L, H, L] => pick(&["rk_ua_palm", "rk_cross"], Some("rk_cross".into()), "Rib Spear Palm"),
                    [L, H, L, L] => pick(&["rk_jab", "rk_elbow"], Some("rk_elbow".into()), "Vertical Chain Punch"),
                    [L, H, L, L, H] => pick(&["rk_ua_sidekick", "rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Piercing Side Kick"),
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
                    [L, L, H] => pick(&["rk_knee", "rk_low_sweep"], Some("rk_knee".into()), "Switch-Knee"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "Punish Roundhouse"),
                    [H, H] => pick(&["rk_knee", "rk_roundhouse"], Some("rk_knee".into()), "Switch-Knee"),
                    [L, H, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Power Cross"),
                    [L, H, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Guard-Tight Elbow"),
                    [L, H, L, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Punish Roundhouse"),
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
                    [L, L, H] => pick(&["rk_ua_sidekick", "rk_roundhouse"], Some("rk_roundhouse".into()), "Aerial Side-Thrust"),
                    [L, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
                    [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
                    [L, H, L] => pick(&["rk_backfist", "rk_cross"], Some("rk_backfist".into()), "Spinning Backfist"),
                    [L, H, L, L] => pick(&["rk_knee", "rk_elbow"], Some("rk_knee".into()), "Flying Switch-Knee"),
                    [L, H, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Tornado Heel Finisher"),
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
                    [L, L, H] => pick(&["rk_roundhouse", "rk_low_sweep"], Some("rk_roundhouse".into()), "Heavy Roundhouse"),
                    [L, L, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
                    [H, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
                    [L, H, L] => pick(&["rk_cross"], Some("rk_cross".into()), "Body-Torque Cross"),
                    [L, H, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Crushing Elbow"),
                    [L, H, L, L, H] => pick(&["rk_roundhouse", "rk_spin_heel"], Some("rk_roundhouse".into()), "Execution Roundhouse"),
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
                    [L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
                    [L, L, L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Low Dragon Sweep"),
                    [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
                    [L, H, L] => pick(&["rk_low_sweep", "rk_cross"], Some("rk_low_sweep".into()), "Silat Dragon Sweep"),
                    [L, H, L, L] => pick(&["rk_backfist", "rk_elbow"], Some("rk_backfist".into()), "Spinning Backfist"),
                    [L, H, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Dragon Tail Kick"),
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
                    [L, L, H] => pick(&["rk_low_sweep", "rk_roundhouse"], Some("rk_low_sweep".into()), "Vicious Sweep"),
                    [L, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    [H, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    [L, H, L] => pick(&["rk_ua_hook", "rk_cross"], Some("rk_cross".into()), "Savage Hook"),
                    [L, H, L, L] => pick(&["rk_elbow"], Some("rk_elbow".into()), "Slashing Elbow"),
                    [L, H, L, L, H] => pick(&["rk_spin_heel", "rk_roundhouse"], Some("rk_roundhouse".into()), "Vaapad Heel Finisher"),
                    _ => None,
                },
            };
        }

        // Lightsaber branching combo tree (V3 Per-Form Armed Movesets with seamless V2 & 20-clip fallback!).
        let has_v2_saber = catalog.get("rk_ls_l1").is_some();
        let light = self.light_chain(catalog);
        let heavy = self.heavy_chain(catalog);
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
        let legacy_l = |idx: usize| light.get(idx).cloned();
        let legacy_h = |idx: usize| heavy.get(idx).or_else(|| heavy.first()).cloned();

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
                [L, L, L, L] => pick(&["rk_ls_l4", "rk_juyo_spin", "rk_sor_hvy"], None, "Rising Flourish"),
                [L, H] => pick(&["rk_ls_hvy_up", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(0), "Ataru Uppercut"),
                [L, L, H] => pick(&["rk_ls_hvy_spin", "rk_juyo_spin", "rk_sor_hvy"], legacy_h(0), "Maul Whirlwind"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(0), "Djem So Cleave"),
                [H] => {
                    let name = match self.active_form {
                        Makashi => "Makashi Needle Lunge",
                        Juyo | Ataru => "Maul Whirlwind",
                        _ => "Djem So Cleave",
                    };
                    legacy_h(0).map(|clip| ResolvedStrike { clip, display_name: name })
                }
                [H, H] => pick(&["rk_ls_hvy_up", "rk_juyo_spin", "rk_juyo_hvy", "rk_sor_hvy"], legacy_h(1), "Ataru Uppercut"),
                _ => None,
            };
        }

        // V3 Per-Form Lightsaber Movesets (all 7 forms have distinct clip sequences & move identities!).
        match self.active_form {
            // Form I Shii-Cho (tempo 1.00)
            ShiiCho => match path {
                [L] => pick(&["rk_ls_l1"], legacy_l(0), "Diagonal Cut"),
                [L, L] => pick(&["rk_ls_l2"], legacy_l(1), "Reverse Sweep"),
                [L, L, L] => pick(&["rk_ls_l3"], legacy_l(2), "Wide Sweep"),
                [L, L, L, L] => pick(&["rk_ls_l4"], None, "Rising Flourish"),
                [H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Shii-Cho Heavy Arc"),
                [L, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(0), "Rising Breaker"),
                [L, L, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Sarlacc Crowd Sweep"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Disarming Cleave"),
                [H, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(1), "Rising Breaker"),
                [L, H, L] => pick(&["rk_ls_l2"], legacy_l(1), "Reverse Sweep"),
                [L, H, L, L] => pick(&["rk_ls_l3"], legacy_l(2), "Wide Sweep"),
                [L, H, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Disarming Cleave"),
                _ => None,
            },
            // Form II Makashi (V4 tempo 0.90 — precision fencing & X-Y-X-X-Y HEART PIERCER!)
            Makashi => match path {
                [L] => pick(&["rk_mak_l1", "rk_ls_l1"], legacy_l(0), "Makashi Flick-Cut"),
                [L, L] => pick(&["rk_mak_l2", "rk_ls_l2"], legacy_l(1), "Duelist Riposte"),
                [L, L, L] => pick(&["rk_ls_l3"], legacy_l(2), "Precision Flourish"),
                [L, L, L, L] => pick(&["rk_ls_hvy_thrust", "rk_ls_l4"], None, "Needle Salvo"),
                [H] => pick(&["rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "Needle Lunge"),
                [L, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_thrust"], legacy_h(0), "Feint Lift"),
                [L, L, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_thrust"], legacy_h(0), "Disarming Lift"),
                [L, L, L, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "HEART PIERCER"),
                [H, H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_thrust"], legacy_h(1), "Disarming Lift"),
                [L, H, L] => pick(&["rk_mak_l1", "rk_ls_l1"], legacy_l(0), "En-Garde Press"),
                [L, H, L, L] => pick(&["rk_mak_l2", "rk_ls_l2"], legacy_l(1), "Riposte Bind"),
                [L, H, L, L, H] => pick(&["rk_mak_heartpiercer", "rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "HEART PIERCER"),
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
                [L, L, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Defensive Clear"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Soresu Punisher"),
                [H, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_spin"], legacy_h(1), "Soresu Punisher"),
                [L, H, L] => pick(&["rk_ls_l2"], legacy_l(1), "Compact Counter"),
                [L, H, L, L] => pick(&["rk_sor_orbit", "rk_ls_l4", "rk_ls_l3"], legacy_l(2), "Orbit Reset"),
                [L, H, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Soresu Bastion"),
                _ => None,
            },
            // Form IV Ataru (V5 — full aerial athletics: 360° somersault overhead slam, butterfly corkscrew, backflip slash!)
            Ataru => match path {
                [L] => pick(&["rk_ls_l2", "rk_ls_l1"], legacy_l(0), "Swift Rising Cut"),
                [L, L] => pick(&["rk_ata_spin", "rk_ls_l3", "rk_ls_l2"], legacy_l(1), "Ataru Cyclone Cut"),
                [L, L, L] => pick(&["rk_ata_butterfly", "rk_ata_leap", "rk_ls_l4"], legacy_l(2), "Butterfly Twist Slash"),
                [L, L, L, L] => pick(&["rk_ata_somersault", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ls_l4"], None, "Ataru Somersault Slam"),
                [H] => pick(&["rk_ata_somersault", "rk_ata_leap", "rk_ls_hvy_up"], legacy_h(0), "Ataru Somersault Slam"),
                [L, H] => pick(&["rk_ata_butterfly", "rk_ata_spin", "rk_ls_hvy_up", "rk_ata_leap"], legacy_h(0), "Butterfly Corkscrew"),
                [L, L, H] => pick(&["rk_ata_backflip", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ls_hvy_up"], legacy_h(0), "Backflip Evasive Slash"),
                [L, L, L, H] => pick(&["rk_ata_somersault", "rk_ata_leap", "rk_ls_hvy_cleave"], legacy_h(0), "Falling Hawk-Bat Flip"),
                [H, H] => pick(&["rk_ata_backflip", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(1), "Hawk-Bat Backflip"),
                [L, H, L] => pick(&["rk_ls_l3", "rk_ls_l2"], legacy_l(1), "Whirling Slash"),
                [L, H, L, L] => pick(&["rk_ata_butterfly", "rk_ata_leap", "rk_ls_l4"], legacy_l(2), "Butterfly Twist Slash"),
                [L, H, L, L, H] => pick(&["rk_ata_somersault", "rk_ata_spin", "rk_ls_hvy_spin", "rk_ata_leap"], legacy_h(0), "HAWK-BAT SOMERSAULT"),
                _ => None,
            },
            // Form V Shien / Djem So (V4 tempo 0.74 — weighty, deliberate, earth-shaking hews!)
            Shien => match path {
                [L] => pick(&["rk_djm_l1", "rk_ls_l1"], legacy_l(0), "Djem So Shoulder Hew"),
                [L, L] => pick(&["rk_ls_l2"], legacy_l(1), "Heavy Backhand"),
                [L, L, L] => pick(&["rk_djm_l1", "rk_ls_l3"], legacy_l(2), "Crushing Chop"),
                [L, L, L, L] => pick(&["rk_ls_hvy_cleave", "rk_ls_l4"], None, "Power Follow-Through"),
                [H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Falling Avalanche"),
                [L, H] => pick(&["rk_ls_hvy_cleave", "rk_djm_hvy"], legacy_h(0), "Fluid Riposte Cleave"),
                [L, L, H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Guard-Breaker Slam"),
                [L, L, L, H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "FALLING AVALANCHE"),
                [H, H] => pick(&["rk_ls_hvy_cleave", "rk_djm_hvy"], legacy_h(1), "Crushing Avalanche"),
                [L, H, L] => pick(&["rk_ls_l2"], legacy_l(1), "Heavy Backhand"),
                [L, H, L, L] => pick(&["rk_djm_l1", "rk_ls_l3"], legacy_l(2), "Crushing Chop"),
                [L, H, L, L, H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "FALLING AVALANCHE"),
                _ => None,
            },
            // Form VI Niman (V4 tempo 0.86)
            Niman => match path {
                [L] => pick(&["rk_nim_l1", "rk_ls_l1"], legacy_l(0), "Niman Weave Cut"),
                [L, L] => pick(&["rk_ls_l2"], legacy_l(1), "Balanced Sweep"),
                [L, L, L] => pick(&["rk_ls_l4", "rk_ls_l3"], legacy_l(2), "Twin-Arc Flourish"),
                [L, L, L, L] => pick(&["rk_nim_l1", "rk_ls_l1"], None, "Force-Step Slash"),
                [H] => pick(&["rk_ls_hvy_up", "rk_ls_hvy_cleave"], legacy_h(0), "Draw-Closer Lift"),
                [L, H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_up"], legacy_h(0), "Harmony Spin"),
                [L, L, H] => pick(&["rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "Centerline Thrust"),
                [L, L, L, H] => pick(&["rk_ls_hvy_cleave", "rk_ls_hvy_up"], legacy_h(0), "Moderation Finisher"),
                [H, H] => pick(&["rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(1), "Centerline Thrust"),
                [L, H, L] => pick(&["rk_ls_l2"], legacy_l(1), "Balanced Sweep"),
                [L, H, L, L] => pick(&["rk_ls_l4", "rk_ls_l3"], legacy_l(2), "Twin-Arc Flourish"),
                [L, H, L, L, H] => pick(&["rk_ls_hvy_thrust", "rk_ls_hvy_cleave"], legacy_h(0), "HARMONY PIERCE"),
                _ => None,
            },
            // Form VII Juyo / Vaapad (V4 tempo 0.98 — ferocious double-rend & smooth Vaapad Vortex!)
            Juyo => match path {
                [L] => pick(&["rk_ls_l1"], legacy_l(0), "Savage Cut"),
                [L, L] => pick(&["rk_juyo_flurry", "rk_ls_l3", "rk_ls_l2"], legacy_l(1), "Juyo Double-Rend"),
                [L, L, L] => pick(&["rk_ls_l2", "rk_ls_l3"], legacy_l(2), "Rending Rip"),
                [L, L, L, L] => pick(&["rk_juyo_flurry", "rk_ls_hvy_spin", "rk_ls_l4"], None, "Vaapad Flurry"),
                [H] => pick(&["rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Vaapad Vortex"),
                [L, H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "Brutal Overhead"),
                [L, L, H] => pick(&["rk_juyo_flurry", "rk_ls_hvy_spin", "rk_ls_hvy_cleave"], legacy_h(0), "Twin-Rend Frenzy"),
                [L, L, L, H] => pick(&["rk_ls_hvy_spin", "rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(0), "VAAPAD VORTEX"),
                [H, H] => pick(&["rk_djm_hvy", "rk_ls_hvy_cleave"], legacy_h(1), "Vornskr Ferocity"),
                [L, H, L] => pick(&["rk_juyo_flurry", "rk_ls_l3", "rk_ls_l2"], legacy_l(1), "Juyo Double-Rend"),
                [L, H, L, L] => pick(&["rk_ls_l2", "rk_ls_l3"], legacy_l(2), "Rending Rip"),
                [L, H, L, L, H] => pick(&["rk_ls_hvy_spin", "rk_juyo_flurry", "rk_ls_hvy_cleave"], legacy_h(0), "VAAPAD VORTEX"),
                _ => None,
            },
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
        let form_tempo = form_base_tempo(self.active_form);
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

    fn try_form_switch(&mut self, form: LightsaberForm, catalog: &ClipMetadataCatalog) -> ComboTransition {
        let can_switch = match self.active_kind {
            ActiveKind::Stance | ActiveKind::RecoveryTail => true,
            ActiveKind::Attack { .. } | ActiveKind::Evade => {
                self.phase == MovePhase::Recovery || self.can_cancel_kind(&CancelKind::Style, catalog)
            }
        };
        if !can_switch {
            return ComboTransition::None;
        }

        self.active_form = form;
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
    form_stance_clip_for_mode(mode, form as u16, wield, |name| catalog.get(name).is_some())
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
        assert_eq!(ls.next_branch_hints(), (Some("Duelist Riposte"), Some("Feint Lift")));

        ls.step(&cat, 0.50);
        assert_eq!(ls.handle_input(CombatInput::HeavyAttack, &cat).clip_name(), Some("rk_ls_hvy_up"));
        assert_eq!(ls.combo_path_tokens(), "X - Y");
        assert_eq!(ls.current_move_display_name(), "Feint Lift");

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
            (LightsaberForm::Makashi, ["rk_mak_l1", "rk_mak_l2", "rk_ls_l3", "rk_ls_hvy_thrust"], "rk_ls_hvy_thrust", "rk_ls_hvy_up", "rk_ls_hvy_up", "rk_ls_hvy_thrust"),
            (LightsaberForm::Soresu, ["rk_ls_l1", "rk_ls_l2", "rk_ls_l3", "rk_ls_l4"], "rk_ls_hvy_up", "rk_ls_l3", "rk_ls_hvy_spin", "rk_ls_hvy_cleave"),
            (LightsaberForm::Ataru, ["rk_ls_l2", "rk_ls_l3", "rk_ata_leap", "rk_ls_hvy_spin"], "rk_ata_leap", "rk_ls_hvy_up", "rk_ls_hvy_spin", "rk_ata_leap"),
            (LightsaberForm::Shien, ["rk_djm_l1", "rk_ls_l2", "rk_djm_l1", "rk_ls_hvy_cleave"], "rk_djm_hvy", "rk_ls_hvy_cleave", "rk_djm_hvy", "rk_djm_hvy"),
            (LightsaberForm::Niman, ["rk_nim_l1", "rk_ls_l2", "rk_ls_l4", "rk_nim_l1"], "rk_ls_hvy_up", "rk_ls_hvy_spin", "rk_ls_hvy_thrust", "rk_ls_hvy_cleave"),
            (LightsaberForm::Juyo, ["rk_ls_l1", "rk_ls_l3", "rk_ls_l2", "rk_ls_hvy_spin"], "rk_ls_hvy_spin", "rk_djm_hvy", "rk_ls_hvy_spin", "rk_ls_hvy_spin"),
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
        assert_eq!(mak.handle_input(CombatInput::HeavyAttack, &v4).clip_name(), Some("rk_ls_hvy_up"));
        assert_eq!(mak.current_move_display_name(), "Feint Lift");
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
}
