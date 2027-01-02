//! Blasters-Only Gun-Fu, Non-Jedi Tech Gadgets, and Party Companion (Atton & Handmaiden) Combat Assist.
//!
//! Self-contained combat subsystem using only `glam::Vec3` and `std` so it compiles with zero
//! cross-module coupling and wires cleanly into `redeemed_playtest.rs`.
//!
//! Coordinates follow Odyssey / KOTOR II conventions: XY horizontal ground plane, +Z up,
//! facing yaw in radians via `dir.y.atan2(dir.x)`.

#![allow(dead_code)]

use std::collections::VecDeque;

use glam::Vec3;

// ============================================================================
// Tuning Constants
// ============================================================================

/// Distance threshold (meters) under which heavy blaster input executes Close Combat Gun-Kata
/// and unmitigated ranged shots incur KOTOR II's `-4` Close-Range penalty without `Close Combat`.
pub const CLOSE_COMBAT_RANGE_M: f32 = 2.5;
/// Base interval (seconds) between consecutive bolts inside a single-barrel `RapidShotBurst`.
pub const RAPID_BURST_INTERVAL_S: f32 = 0.095;
/// Snappier alternating-hand interval (seconds) between consecutive bolts inside a `DualPistols` burst.
pub const DUAL_BURST_INTERVAL_S: f32 = 0.065;
/// Staggered twin-shot interval (seconds) between right & left bolts on a `DualPistols` `SniperShot`.
pub const DUAL_SNIPER_STAGGER_S: f32 = 0.095;
/// Hold duration (seconds) on Heavy (`Y`) required to lock a charged `SniperShot`.
pub const SNIPER_CHARGE_THRESHOLD_S: f32 = 0.35;
/// Duration (seconds) of the post-roll `Quick-Draw` buff (`+12%` crit + `0.80x` next cd).
pub const QUICK_DRAW_DURATION_S: f32 = 1.5;
/// Quick-Draw flat critical chance bonus (`+12%`, balanced against infinite roll-spam).
pub const QUICK_DRAW_CRIT_BONUS: f32 = 0.12;
/// Quick-Draw next-shot cooldown multiplier (`0.80x`).
pub const QUICK_DRAW_CD_SCALE: f32 = 0.80;
/// Internal cooldown (seconds) between Quick-Draw roll activations (`2.5 s`).
pub const QUICK_DRAW_INTERNAL_CD_S: f32 = 2.5;
/// Heat chunk cooled when executing a tactical Gunslinger evade roll (`-0.38`).
pub const ROLL_HEAT_COOL_CHUNK: f32 = 0.38;
/// Normalized heat threshold (`0.70`) above which blaster thermal bloom & barrel shimmer kick in.
pub const BLASTER_HEAT_WARN_THRESHOLD: f32 = 0.70;
/// Active Cooling Vent lockout duration (seconds) when blaster heat reaches `100%`.
pub const BLASTER_OVERHEAT_VENT_S: f32 = 1.15;
/// Thermal heat multiplier for high-crit `MarksmanSniper` setups (`+45%` faster heat buildup).
pub const MARKSMAN_CRIT_HEAT_MULT: f32 = 1.45;
/// Maximum thermal heat multiplier for stacked high-crit / high-accuracy blaster builds.
pub const CRIT_BUILD_MAX_HEAT_MULT: f32 = 1.85;
/// Extra thermal heat multiplier applied to sustained `Y` Rapid Shot special volleys.
pub const Y_RAPID_SPECIAL_HEAT_MULT: f32 = 1.35;
/// Smooth movement speed scale while scoped on `Y` (never `0.0` -- scoping NEVER locks movement!).
pub const SCOPED_MOVE_SPEED_SCALE: f32 = 0.78;
/// Scope zoom-in ramp duration (seconds) when holding `Y`.
pub const SCOPED_ZOOM_IN_S: f32 = 0.22;
/// Scope zoom-out ease duration (seconds) after releasing `Y`.
pub const SCOPED_ZOOM_OUT_S: f32 = 0.18;
/// Cooldown (seconds) on `CloseCombatGunKata` vault-back displacement (`3.0 s`).
pub const GUN_KATA_VAULT_CD_S: f32 = 3.0;
/// Sniper Shot Headshot flat critical chance bonus (`+20%`).
pub const SNIPER_HEADSHOT_CRIT_BONUS: f32 = 0.20;
/// Sniper Shot piercing bolt velocity (m/s).
pub const SNIPER_BOLT_SPEED_MPS: f32 = 48.0;
/// Close Combat Gun-Kata vault-back distance (meters) to smoothly reopen firing range.
pub const GUN_KATA_VAULT_BACK_M: f32 = 1.6;
/// Close Combat Gun-Kata stagger duration (seconds).
pub const GUN_KATA_STAGGER_S: f32 = 1.1;
/// Close Combat Gun-Kata poise/guard damage multiplier.
pub const GUN_KATA_POISE_MULT: f32 = 1.35;
/// Power Blast guard/poise shatter multiplier.
pub const POWER_BLAST_POISE_MULT: f32 = 1.65;
/// Grazed deflection damage multiplier (`25%` damage slips through on grazed lightsaber deflect).
pub const GRAZED_DEFLECT_DMG_MULT: f32 = 0.25;
/// Combo inactivity reset window (seconds) for the Gun-Fu 3-step chain.
pub const GUNFU_COMBO_RESET_S: f32 = 1.45;

/// Atton's preferred minimum flanking lane distance (meters).
pub const ATTON_LANE_MIN_M: f32 = 5.5;
/// Atton's preferred maximum flanking lane distance (meters).
pub const ATTON_LANE_MAX_M: f32 = 9.0;
/// Atton's ideal lane midpoint distance (meters).
pub const ATTON_LANE_IDEAL_M: f32 = 7.2;
/// Rush threshold (meters) under which Atton steps laterally / evades to reopen space.
pub const ATTON_RUSH_EVADE_M: f32 = 3.8;
/// Handmaiden's target opposite-flank melee spacing (meters).
pub const HANDMAIDEN_MELEE_DIST_M: f32 = 1.35;
/// Handmaiden's effective melee strike reach (meters).
pub const HANDMAIDEN_STRIKE_REACH_M: f32 = 1.68;

/// Authentic Echani unarmed combat clip rotation for Handmaiden.
pub const ECHANI_COMBO_CLIPS: [&str; 4] = [
    "rk_jab",
    "rk_cross",
    "rk_roundhouse",
    "rk_knee",
];

/// Generic Jedi companion lightsaber clip rotation (authored in `pack/s_redeemed_combat.mdl`).
pub const JEDI_COMPANION_CLIPS: [&str; 3] = [
    "rk_ls_l1",
    "rk_ls_l2",
    "rk_ls_hvy_cleave",
];

// ============================================================================
// 1. Blasters-Only Gun-Fu State Machine
// ============================================================================

/// Muzzle / weapon hand side for single or dual-wielding gunslingers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandSide {
    Right,
    Left,
}

impl HandSide {
    /// Alternates `Right <-> Left`.
    #[inline]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
        }
    }

    /// Lateral sign in character-local space (`+1.0` for Right, `-1.0` for Left).
    #[inline]
    pub const fn lateral_sign(self) -> f32 {
        match self {
            Self::Right => 1.0,
            Self::Left => -1.0,
        }
    }
}

/// Active blaster weapon configuration driving fire cadence, hand alternation, and clip cues.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum BlasterMode {
    #[default]
    SinglePistol,
    DualPistols,
    BlasterRifle,
    HeavyRepeater,
}

impl BlasterMode {
    /// Human-readable HUD label.
    pub const fn name(self) -> &'static str {
        match self {
            Self::SinglePistol => "SINGLE BLASTER PISTOL",
            Self::DualPistols => "DUAL BLASTER PISTOLS",
            Self::BlasterRifle => "BLASTER RIFLE",
            Self::HeavyRepeater => "HEAVY REPEATER",
        }
    }

    /// Base light-trigger cooldown (seconds) before Force Speed / Quick-Draw / Discipline modifiers.
    ///
    /// Dual Pistols fire at `~1.85–2.0x` the cadence of a Single Pistol (`0.26 s` vs `0.48 s`) with
    /// alternating right/left hand shots (balanced by authentic KOTOR II Two-Weapon Fighting
    /// accuracy, ballistic spread & weapon heat!); Blaster Rifles are deliberate, longer-range,
    /// and accurate; Heavy Repeaters sustain rapid bursts!
    #[inline]
    pub const fn base_light_cooldown_s(self) -> f32 {
        match self {
            Self::SinglePistol => 0.48,
            Self::DualPistols => 0.24,
            Self::BlasterRifle => 0.60,
            Self::HeavyRepeater => 0.36,
        }
    }

    /// Effective targeting range (meters) reflecting authentic KOTOR II pistol vs rifle reach.
    #[inline]
    pub const fn effective_range_m(self) -> f32 {
        match self {
            Self::SinglePistol => 18.0,
            Self::DualPistols => 18.0,
            Self::HeavyRepeater => 24.0,
            Self::BlasterRifle => 26.0,
        }
    }

    /// Per-bolt thermal heat buildup (`0.0..=1.0` scale): every blaster `Y` special
    /// (`PowerBlast`, `SniperShot`, `RapidShotBurst`) builds substantial barrel heat that
    /// outpaces passive cooling and triggers overheat risk when pushed or spammed.
    #[inline]
    pub const fn bolt_heat_gain(self, kind: BlasterShotKind) -> f32 {
        match (self, kind) {
            (_, BlasterShotKind::CloseCombatGunKata) => 0.0,
            (Self::SinglePistol, BlasterShotKind::SnapShot) => 0.145,
            (Self::SinglePistol, BlasterShotKind::RapidShotBurst) => 0.135,
            (Self::SinglePistol, BlasterShotKind::PowerBlast) => 0.42,
            (Self::SinglePistol, BlasterShotKind::SniperShot) => 0.44,
            (Self::DualPistols, BlasterShotKind::SnapShot) => 0.092,
            (Self::DualPistols, BlasterShotKind::RapidShotBurst) => 0.095,
            (Self::DualPistols, BlasterShotKind::PowerBlast) => 0.48,
            (Self::DualPistols, BlasterShotKind::SniperShot) => 0.24,
            (Self::BlasterRifle, BlasterShotKind::SnapShot) => 0.115,
            (Self::BlasterRifle, BlasterShotKind::RapidShotBurst) => 0.125,
            (Self::BlasterRifle, BlasterShotKind::PowerBlast) => 0.44,
            (Self::BlasterRifle, BlasterShotKind::SniperShot) => 0.46,
            (Self::HeavyRepeater, BlasterShotKind::SnapShot) => 0.080,
            (Self::HeavyRepeater, BlasterShotKind::RapidShotBurst) => 0.115,
            (Self::HeavyRepeater, BlasterShotKind::PowerBlast) => 0.42,
            (Self::HeavyRepeater, BlasterShotKind::SniperShot) => 0.44,
        }
    }

    /// Passive thermal dissipation per second while not overheated.
    #[inline]
    pub const fn passive_cool_rate_per_s(self) -> f32 {
        match self {
            Self::SinglePistol => 0.34,
            Self::DualPistols => 0.42,
            Self::BlasterRifle => 0.40,
            Self::HeavyRepeater => 0.38,
        }
    }

    /// Inherent ranged accuracy bonus (`BlasterRifle` is steadier & more accurate than hip pistols).
    #[inline]
    pub const fn accuracy_bonus(self) -> i32 {
        match self {
            Self::BlasterRifle => 3,
            Self::SinglePistol => 1,
            Self::DualPistols | Self::HeavyRepeater => 0,
        }
    }

    /// Base bolt flight speed (m/s) for standard snap/rapid shots.
    #[inline]
    pub const fn base_bolt_speed_mps(self) -> f32 {
        match self {
            Self::SinglePistol => 38.0,
            Self::DualPistols => 38.0,
            Self::BlasterRifle => 46.0,
            Self::HeavyRepeater => 41.0,
        }
    }

    /// Extra suppressive burst bolt granted by `HeavyRepeater`.
    #[inline]
    pub const fn mode_burst_bonus(self) -> u8 {
        match self {
            Self::HeavyRepeater => 1,
            Self::SinglePistol | Self::DualPistols | Self::BlasterRifle => 0,
        }
    }

    /// True if the mode fires alternating left/right pistol muzzles.
    #[inline]
    pub const fn is_dual(self) -> bool {
        matches!(self, Self::DualPistols)
    }

    /// True for two-handed longarms (`BlasterRifle` / `HeavyRepeater`).
    #[inline]
    pub const fn is_two_handed(self) -> bool {
        matches!(self, Self::BlasterRifle | Self::HeavyRepeater)
    }
}

/// Distinct Gun-Fu shot / strike archetype emitted by [`BlasterCombatState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlasterShotKind {
    /// Fast, crisp standard blaster shot (`X` without Rapid Shot).
    SnapShot,
    /// Multi-bolt `Rapid Shot I–III` burst cadence building Suppressive Pin.
    RapidShotBurst,
    /// Overcharged crimson/amber heavy blast (`tap Y` at mid/long range): guard/poise shatter + knockback.
    PowerBlast,
    /// Laser-locked precision headshot (`hold Y >= 0.35 s` or Step-3 combo): `48 m/s`, `×2/×3/×4` threat, `+20%` crit.
    SniperShot,
    /// Close-range (`< 2.2 m`) pistol-whip / rifle-butt shock + `+1.6 m` vault-back to reopen firing lane.
    CloseCombatGunKata,
}

impl BlasterShotKind {
    /// HUD callout label for this shot kind.
    pub const fn label(self) -> &'static str {
        match self {
            Self::SnapShot => "SNAP SHOT",
            Self::RapidShotBurst => "RAPID SHOT",
            Self::PowerBlast => "POWER BLAST",
            Self::SniperShot => "SNIPER SHOT",
            Self::CloseCombatGunKata => "GUN-KATA VAULT",
        }
    }

    /// Anti-deflection pierce penalty subtracted from an enemy lightsaber user's deflect score.
    #[inline]
    pub const fn deflect_pierce_bonus(self) -> i32 {
        match self {
            Self::PowerBlast => 3,
            Self::SniperShot => 5,
            Self::SnapShot | Self::RapidShotBurst | Self::CloseCombatGunKata => 0,
        }
    }

    /// True if this request is a close-quarters melee shock rather than a projectile bolt.
    #[inline]
    pub const fn is_melee_kata(self) -> bool {
        matches!(self, Self::CloseCombatGunKata)
    }
}

/// Fully resolved shot/strike request emitted by [`BlasterCombatState`] for projectile spawning,
/// animation playback, audio/VFX cues, damage/crit math, and shooter vault-back displacement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlasterShotRequest {
    pub kind: BlasterShotKind,
    pub mode: BlasterMode,
    /// Active muzzle hand (`Right` or `Left`; alternates on `DualPistols`).
    pub muzzle_hand: HandSide,
    /// Damage multiplier on base weapon roll (`0.68..=0.80` on Rapid Shot, `1.0` Snap Shot, etc.).
    pub dmg_mult: f32,
    /// Flat bonus damage (`+3/+7/+12` for Power Blast I–III, etc.).
    pub flat_dmg_bonus: i32,
    /// Poise / guard damage multiplier (`1.35` Gun-Kata, `1.65` PowerBlast, `1.25` SniperShot, `1.0` default).
    pub poise_dmg_mult: f32,
    /// Additive critical chance bonus (`+0.20` Quick-Draw, `+0.20` Sniper Headshot).
    pub crit_chance_bonus: f32,
    /// Critical threat range multiplier (`1` standard, `2/3/4` for Sniper Shot I–III).
    pub crit_threat_mult: u8,
    /// Bonus critical damage multiplier (`+1` for Power Blast).
    pub crit_dmg_mult_bonus: u8,
    /// Projectile speed in m/s (`48.0` for Sniper Shot, `0.0` for melee Gun-Kata).
    pub bolt_speed_mps: f32,
    /// 1-based index of this bolt inside its burst (`1..=burst_total`).
    pub burst_index: u8,
    /// Total bolts scheduled in this volley.
    pub burst_total: u8,
    /// Suppressive Pin slow fraction (`0.0..=0.45`) slowing charging foes.
    pub suppressive_slow: f32,
    /// Duration (seconds) of Suppressive Pin slow applied on hit.
    pub suppressive_duration_s: f32,
    /// Knockback impulse (meters) applied to hit target.
    pub knockback_m: f32,
    /// Stagger duration (seconds) applied on hit (`1.1` on CloseCombatGunKata).
    pub stagger_s: f32,
    /// Vault-back displacement (meters) applied to the shooter (`1.6` on CloseCombatGunKata).
    pub shooter_vault_back_m: f32,
    /// True if a critical hit triggers a Fortitude knockdown/stagger check (`SniperShot`).
    pub knockdown_on_crit: bool,
    /// True if `Quick-Draw` buff empowered this shot.
    pub quick_draw_empowered: bool,
    /// Close-range ranged attack penalty (`0` when `close_combat_feat == true` or `dist >= 2.2 m`).
    pub close_range_penalty: i32,
    /// True when the renderer should emit a crisp laser-lock glint VFX (`SniperShot`).
    pub laser_lock_glint: bool,
    /// True when the shot cracks enemy guard even on a grazed lightsaber deflection (`PowerBlast`).
    pub chips_guard_on_graze: bool,
    /// Suggested animation clip key for the playback controller.
    pub anim_clip: &'static str,
    /// Simulation timestamp (seconds) when this shot fired.
    pub emitted_at_s: f32,
}

/// Alias so downstream callers can refer to emitted shots as either `BlasterShotRequest` or `BlasterShotEvent`.
pub type BlasterShotEvent = BlasterShotRequest;

/// Distinct blaster feat `Y` special action identities:
/// - `SniperShot`: moveable `Y` scope + high-velocity precision headshot (high crit thermal load).
/// - `PowerBlast`: big charged overcharged blast scaling with charge time + guard shatter.
/// - `RapidShot`: sustained rapid-fire `Y` volley building substantial heat on every bolt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlasterYSpecial {
    SniperShot,
    PowerBlast,
    RapidShot,
}

impl BlasterYSpecial {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SniperShot => "SNIPER SCOPE",
            Self::PowerBlast => "CHARGED POWER BLAST",
            Self::RapidShot => "SUSTAINED RAPID FIRE",
        }
    }
}

/// Smooth moveable `Y` scope and thermal state snapshot exposed to camera/locomotion/HUD callers.
///
/// Invariant: `allow_movement` is ALWAYS `true` -- scoping NEVER locks player locomotion!
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlasterScopeState {
    /// True while the player is actively holding `Y` to scope (and weapon is not overheated).
    pub active: bool,
    /// Always `true`: player keeps moving smoothly while scoped.
    pub allow_movement: bool,
    /// Movement speed multiplier while scoped (`SCOPED_MOVE_SPEED_SCALE` when active, `1.0` otherwise).
    pub move_speed_scale: f32,
    /// Smoothly interpolated scope zoom factor (`0.0..=1.0`).
    pub zoom_frac: f32,
    /// Charge progress toward the `0.35 s` Sniper lock threshold (`0.0..=1.0`).
    pub charge_frac: f32,
    /// Extra overcharge progress beyond the lock threshold (`0.0..=1.0`) for charged blasts/steady aim.
    pub overcharge_frac: f32,
    /// True once `charge_frac >= 1.0`.
    pub locked: bool,
    /// Current normalized barrel heat (`0.0..=1.0`).
    pub heat_ratio: f32,
    /// True when barrel heat is in the thermal warning/bloom zone (`>= 0.70`) or overheated.
    pub overheat_warning: bool,
}

/// Computes the thermal heat-gain multiplier for high-crit / high-accuracy blaster builds:
/// - `style_kind == 1` (`MarksmanSniper`) starts at `MARKSMAN_CRIT_HEAT_MULT` (`1.45x`).
/// - High total crit chance (`> 20%`), high ranged accuracy bonus (`> +6`), and `Sniper Shot I-III`
///   further accelerate barrel heat buildup as a real risk-reward balance tradeoff, clamped to
///   `1.0..=CRIT_BUILD_MAX_HEAT_MULT` (`1.85x`).
#[inline]
pub fn crit_build_heat_multiplier(
    style_kind: u8,
    crit_chance_total: f32,
    accuracy_bonus: i32,
    sniper_shot_tier: u8,
) -> f32 {
    let base = if style_kind == 1 {
        MARKSMAN_CRIT_HEAT_MULT
    } else {
        1.0
    };
    let crit_clean = if crit_chance_total.is_finite() {
        crit_chance_total.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let crit_surcharge = ((crit_clean - 0.20).max(0.0) * 0.80).min(0.40);
    let acc_surcharge = ((accuracy_bonus - 6).max(0) as f32 * 0.025).min(0.30);
    let sniper_surcharge = (sniper_shot_tier.min(3) as f32) * 0.06;
    (base + crit_surcharge + acc_surcharge + sniper_surcharge).clamp(1.0, CRIT_BUILD_MAX_HEAT_MULT)
}

/// Internal queued follow-up bolt inside a multi-bolt `RapidShotBurst` or dual `SniperShot`.
#[derive(Clone, Copy, Debug)]
struct QueuedBurstBolt {
    time_until_fire_s: f32,
    heat_mult: f32,
    request: BlasterShotRequest,
}

/// Cadence speed multiplier from Force Speed tier (`0 = none`, `1 = Burst`, `2 = Knight`, `3 = Master`).
#[inline]
pub const fn master_speed_fire_tempo(master_speed_tier: u8) -> f32 {
    match master_speed_tier {
        0 => 1.00,
        1 => 1.05,
        2 => 1.18,
        _ => 1.30,
    }
}

/// Extra shots per volley granted by Knight Speed (`+1`) / Master Speed (`+2`).
#[inline]
pub const fn master_speed_extra_shots(master_speed_tier: u8) -> u8 {
    match master_speed_tier {
        0 | 1 => 0,
        2 => 1,
        _ => 2,
    }
}

/// Real-time Blasters-Only Gun-Fu state machine managing dual-pistol alternation, Rapid Shot burst
/// queuing, Quick-Draw post-roll empowerment, Sniper Shot charge-lock, Suppressive Pin heat, and
/// Close Combat Gun-Kata range transitions.
#[derive(Clone, Debug)]
pub struct BlasterCombatState {
    pub mode: BlasterMode,
    /// Next muzzle hand to fire (`Right -> Left -> Right` when `mode == BlasterMode::DualPistols`).
    pub next_muzzle_hand: HandSide,
    /// Remaining `Quick-Draw` window (seconds); armed to `1.5 s` by [`Self::on_gunslinger_roll`].
    pub quick_draw_s: f32,
    /// Remaining trigger cooldown (seconds) before next input is accepted (bypassed by `Quick-Draw`).
    pub shot_cooldown_s: f32,
    /// Accumulated `Y` heavy hold time (seconds) for `SniperShot` charge-lock (`>= 0.35 s`).
    pub sniper_charge_s: f32,
    /// True while Heavy (`Y`) is actively held to scope/charge a `SniperShot` or `PowerBlast`.
    pub sniper_holding: bool,
    /// Smoothly interpolated moveable-scope zoom fraction (`0.0..=1.0`); never locks player movement.
    pub scope_zoom_frac: f32,
    /// Build-level thermal heat multiplier (`1.0..=1.85`) raised for high-crit / high-accuracy setups.
    pub crit_heat_mult: f32,
    /// Normalized blaster barrel heat (`0.0..=1.0`): widens bloom > 70% and triggers Overheat Vent at 100%.
    pub suppressive_pin_heat: f32,
    /// True while weapon is locked out during an active `1.15 s` Overheat / Cooling Vent cycle.
    pub overheated: bool,
    /// Remaining Cooling Vent lockout timer (seconds) while `overheated == true`.
    pub overheat_vent_s: f32,
    /// Internal cooldown (seconds) before `on_gunslinger_roll` can arm `Quick-Draw` again (`2.5 s`).
    pub quick_draw_cooldown_s: f32,
    /// Cooldown (seconds) on `CloseCombatGunKata` vault-back displacement (`3.0 s`).
    pub gun_kata_vault_cd_s: f32,
    /// One-shot edge flag set whenever a shot triggers Overheat (consumed by renderer for steam vent VFX/SFX).
    pub just_overheated: bool,
    /// Current Gun-Fu combo step (`0..=2`); reaching `2` turns the next mid/long Heavy into a Step-3 `SniperShot`.
    pub combo_step: u8,
    /// Remaining inactivity timer (seconds) before `combo_step` resets to `0`.
    pub combo_reset_s: f32,
    /// Internal simulation clock (seconds) tracked across `fire_*` and `tick` calls.
    pub sim_time_s: f32,
    pending_burst: VecDeque<QueuedBurstBolt>,
}

impl Default for BlasterCombatState {
    fn default() -> Self {
        Self::new(BlasterMode::SinglePistol)
    }
}

impl BlasterCombatState {
    /// Creates a fresh Gun-Fu combat state for the specified [`BlasterMode`].
    pub fn new(mode: BlasterMode) -> Self {
        Self {
            mode,
            next_muzzle_hand: HandSide::Right,
            quick_draw_s: 0.0,
            shot_cooldown_s: 0.0,
            sniper_charge_s: 0.0,
            sniper_holding: false,
            scope_zoom_frac: 0.0,
            crit_heat_mult: 1.0,
            suppressive_pin_heat: 0.0,
            overheated: false,
            overheat_vent_s: 0.0,
            quick_draw_cooldown_s: 0.0,
            gun_kata_vault_cd_s: 0.0,
            just_overheated: false,
            combo_step: 0,
            combo_reset_s: 0.0,
            sim_time_s: 0.0,
            pending_burst: VecDeque::new(),
        }
    }

    /// Switches active blaster mode cleanly, cancelling any in-flight burst queue.
    pub fn set_mode(&mut self, mode: BlasterMode) {
        if self.mode != mode {
            self.mode = mode;
            self.next_muzzle_hand = HandSide::Right;
            self.pending_burst.clear();
        }
    }

    /// Updates moveable `Y` scope / charge state for the current frame and returns `true` once locked (`>= 0.35 s`).
    ///
    /// Scoping NEVER locks player movement: use [`Self::scope_state`] / [`Self::scoped_move_speed_scale`]
    /// to keep locomotion active while zoomed in. Overheating automatically exits scope cleanly.
    pub fn update_sniper_hold(&mut self, holding_heavy: bool, dt: f32) -> bool {
        let dt = sanitize_dt(dt);
        let active = holding_heavy && !self.overheated;
        self.sniper_holding = active;
        if active {
            self.sniper_charge_s = (self.sniper_charge_s + dt).min(1.5);
            self.scope_zoom_frac = (self.scope_zoom_frac + dt / SCOPED_ZOOM_IN_S).clamp(0.0, 1.0);
        } else {
            self.sniper_charge_s = (self.sniper_charge_s - dt * 1.6).max(0.0);
            self.scope_zoom_frac = (self.scope_zoom_frac - dt / SCOPED_ZOOM_OUT_S).clamp(0.0, 1.0);
        }
        self.is_sniper_locked()
    }

    /// Always returns `true`: scoping on `Y` NEVER locks the player in place!
    #[inline]
    pub const fn can_move_while_scoping(&self) -> bool {
        true
    }

    /// Smooth locomotion speed multiplier while scoping (`SCOPED_MOVE_SPEED_SCALE` when scoped, `1.0` otherwise).
    #[inline]
    pub fn scoped_move_speed_scale(&self) -> f32 {
        if self.sniper_holding && !self.overheated {
            SCOPED_MOVE_SPEED_SCALE
        } else {
            1.0
        }
    }

    /// Returns the complete smooth moveable-scope, charge, and thermal state for HUD/camera/locomotion.
    pub fn scope_state(&self) -> BlasterScopeState {
        let active = self.sniper_holding && !self.overheated;
        let charge_frac = (self.sniper_charge_s / SNIPER_CHARGE_THRESHOLD_S).clamp(0.0, 1.0);
        let overcharge_span = (1.5 - SNIPER_CHARGE_THRESHOLD_S).max(0.001);
        let overcharge_frac = ((self.sniper_charge_s - SNIPER_CHARGE_THRESHOLD_S) / overcharge_span)
            .clamp(0.0, 1.0);
        BlasterScopeState {
            active,
            allow_movement: true,
            move_speed_scale: self.scoped_move_speed_scale(),
            zoom_frac: self.scope_zoom_frac.clamp(0.0, 1.0),
            charge_frac,
            overcharge_frac,
            locked: self.is_sniper_locked(),
            heat_ratio: self.suppressive_pin_heat,
            overheat_warning: self.overheated
                || self.suppressive_pin_heat >= BLASTER_HEAT_WARN_THRESHOLD,
        }
    }

    /// Configures the build-level thermal heat scaling for high-crit / high-accuracy blaster builds.
    pub fn set_crit_heat_profile(
        &mut self,
        style_kind: u8,
        crit_chance_total: f32,
        accuracy_bonus: i32,
        sniper_shot_tier: u8,
    ) {
        self.crit_heat_mult = crit_build_heat_multiplier(
            style_kind,
            crit_chance_total,
            accuracy_bonus,
            sniper_shot_tier,
        );
    }

    /// Effective thermal heat multiplier for a shot under `style_kind` without double-applying
    /// `MARKSMAN_CRIT_HEAT_MULT` when `set_crit_heat_profile` was already configured.
    #[inline]
    pub fn effective_heat_mult(&self, style_kind: u8) -> f32 {
        let style_floor = if style_kind == 1 {
            MARKSMAN_CRIT_HEAT_MULT
        } else {
            1.0
        };
        let profile = if self.crit_heat_mult.is_finite() {
            self.crit_heat_mult.clamp(1.0, CRIT_BUILD_MAX_HEAT_MULT)
        } else {
            1.0
        };
        profile.max(style_floor)
    }

    /// True if Sniper Shot charge has reached the `0.35 s` lock threshold.
    #[inline]
    pub fn is_sniper_locked(&self) -> bool {
        self.sniper_charge_s >= SNIPER_CHARGE_THRESHOLD_S
    }

    /// Number of queued follow-up bolts waiting in the active Rapid Shot burst.
    #[inline]
    pub fn pending_burst_len(&self) -> usize {
        self.pending_burst.len()
    }

    /// Cancels any remaining queued follow-up burst bolts (e.g. on evade/hit-stun).
    pub fn cancel_burst(&mut self) {
        self.pending_burst.clear();
    }

    /// Shifts all queued follow-up burst bolts forward by `delay_s` seconds (e.g. when bolt #1 of a
    /// `DualPistols` `SniperShot` waits for an authored animation anticipation hit frame).
    pub fn delay_pending_burst(&mut self, delay_s: f32) {
        let d = sanitize_dt(delay_s);
        if d <= 0.0 {
            return;
        }
        for q in &mut self.pending_burst {
            q.time_until_fire_s += d;
            q.request.emitted_at_s += d;
        }
    }

    /// Resets all transient timers, heat, combo state, and queued bursts (e.g. arena reset).
    pub fn reset(&mut self) {
        self.next_muzzle_hand = HandSide::Right;
        self.quick_draw_s = 0.0;
        self.shot_cooldown_s = 0.0;
        self.sniper_charge_s = 0.0;
        self.sniper_holding = false;
        self.scope_zoom_frac = 0.0;
        self.suppressive_pin_heat = 0.0;
        self.overheated = false;
        self.overheat_vent_s = 0.0;
        self.quick_draw_cooldown_s = 0.0;
        self.gun_kata_vault_cd_s = 0.0;
        self.just_overheated = false;
        self.combo_step = 0;
        self.combo_reset_s = 0.0;
        self.pending_burst.clear();
    }

    /// Consumes the one-shot overheat trigger flag (true on the frame an overheat lockout starts).
    pub fn take_just_overheated(&mut self) -> bool {
        let was = self.just_overheated;
        self.just_overheated = false;
        was
    }

    /// Additional ballistic angular bloom (radians) incurred when barrel heat exceeds `70%`.
    #[inline]
    pub fn heat_spread_bloom_rad(&self) -> f32 {
        if self.suppressive_pin_heat <= BLASTER_HEAT_WARN_THRESHOLD {
            0.0
        } else {
            let t = ((self.suppressive_pin_heat - BLASTER_HEAT_WARN_THRESHOLD)
                / (1.0 - BLASTER_HEAT_WARN_THRESHOLD))
                .clamp(0.0, 1.0);
            t * 0.055
        }
    }

    /// Adds thermal heat; hitting `1.0` triggers a `1.15 s` Overheat / Cooling Vent lockout!
    fn add_heat(&mut self, amount: f32) {
        if amount <= 0.0 || self.overheated {
            return;
        }
        self.suppressive_pin_heat = (self.suppressive_pin_heat + amount).clamp(0.0, 1.0);
        if self.suppressive_pin_heat >= 1.0 - 1e-4 {
            self.suppressive_pin_heat = 1.0;
            self.overheated = true;
            self.overheat_vent_s = BLASTER_OVERHEAT_VENT_S;
            self.just_overheated = true;
            self.sniper_holding = false;
            self.sniper_charge_s = 0.0;
            self.scope_zoom_frac = 0.0;
            self.pending_burst.clear();
        }
    }

    /// Called when the gunslinger performs an evade roll:
    /// - NEVER bypasses an active `overheated` Cooling Vent lockout!
    /// - Cools active barrel heat by a fair chunk (`-0.38`), and arms `Quick-Draw` (`+12%` crit +
    ///   `0.80x` next cd + instant draw) subject to its `2.5 s` internal cooldown so roll-spam isn't infinite DPS.
    pub fn on_gunslinger_roll(&mut self) {
        self.sniper_holding = false;
        self.scope_zoom_frac = 0.0;
        self.pending_burst.clear();
        if self.overheated {
            return;
        }
        self.suppressive_pin_heat = (self.suppressive_pin_heat - ROLL_HEAT_COOL_CHUNK).max(0.0);
        if self.quick_draw_cooldown_s <= 0.0 {
            self.quick_draw_s = QUICK_DRAW_DURATION_S;
            self.quick_draw_cooldown_s = QUICK_DRAW_INTERNAL_CD_S;
            self.shot_cooldown_s = 0.0;
        }
    }

    /// Fires a light Gun-Fu input (`X` / LMB): `SnapShot` or multi-bolt `RapidShotBurst`.
    ///
    /// - Alternates `Right`/`Left` muzzle hands when `mode == BlasterMode::DualPistols`.
    /// - `RapidShot` tiers I–III emit 2–3 bolt bursts (`0.095 s` base interval, `0.68..=0.80` dmg mult)
    ///   and apply **Suppressive Pin** slowing charging foes.
    /// - Scales fire cadence and volley count with `Master Speed` (`+1` at Knight Speed tier 2,
    ///   `+2` at Master Speed tier 3).
    /// - Consumes `quick_draw_s` if active for an instant shot + `+20%` critical chance.
    pub fn fire_light(
        &mut self,
        now_s: f32,
        rapid_shot_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        master_speed_tier: u8,
    ) -> Option<BlasterShotRequest> {
        let heat_mult = self.effective_heat_mult(0);
        self.fire_light_inner(
            now_s,
            rapid_shot_tier,
            target_dist,
            close_combat_feat,
            master_speed_tier,
            heat_mult,
        )
    }

    fn fire_light_inner(
        &mut self,
        now_s: f32,
        rapid_shot_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        master_speed_tier: u8,
        heat_mult: f32,
    ) -> Option<BlasterShotRequest> {
        let now_s = if now_s.is_finite() { now_s } else { self.sim_time_s };
        self.sim_time_s = self.sim_time_s.max(now_s);
        let dist = target_dist.max(0.0);

        if self.overheated {
            return None;
        }

        let quick_draw_empowered = self.quick_draw_s > 0.0;
        if !quick_draw_empowered && self.shot_cooldown_s > 0.0 {
            return None;
        }
        if quick_draw_empowered {
            self.quick_draw_s = 0.0;
        }

        let rapid_tier = rapid_shot_tier.min(3);
        let speed_tempo = master_speed_fire_tempo(master_speed_tier);
        let speed_extra = master_speed_extra_shots(master_speed_tier);

        // Suppressive Pin slow is gated to HeavyRepeater, VanguardSuppress, or Rapid Shot II+
        // (capped <= 0.30 so melee rushers can always close distance cleanly!).
        let (kind, base_bolts, dmg_mult, suppressive_slow, suppressive_duration_s) = match rapid_tier {
            0 => {
                let slow = if self.mode == BlasterMode::HeavyRepeater { 0.14 } else { 0.0 };
                let dur = if slow > 0.0 { 1.1 } else { 0.0 };
                (BlasterShotKind::SnapShot, 1u8, 1.00f32, slow, dur)
            }
            1 => (BlasterShotKind::RapidShotBurst, 2u8, 0.68f32, 0.0f32, 0.0f32),
            2 => (BlasterShotKind::RapidShotBurst, 3u8, 0.74f32, 0.21f32, 1.45f32),
            _ => (BlasterShotKind::RapidShotBurst, 3u8, 0.80f32, 0.26f32, 1.65f32),
        };

        let burst_total = base_bolts
            .saturating_add(speed_extra)
            .saturating_add(if rapid_tier > 0 { self.mode.mode_burst_bonus() } else { 0 })
            .min(6);

        let base_burst_interval_s = if self.mode.is_dual() {
            DUAL_BURST_INTERVAL_S
        } else {
            RAPID_BURST_INTERVAL_S
        };
        let burst_interval_s = base_burst_interval_s / speed_tempo;
        let close_range_penalty = if dist < CLOSE_COMBAT_RANGE_M && !close_combat_feat { -4 } else { 0 };
        let crit_chance_bonus = if quick_draw_empowered { QUICK_DRAW_CRIT_BONUS } else { 0.0 };
        let bolt_speed_mps = self.mode.base_bolt_speed_mps();

        let anim_clip = match (self.mode, kind) {
            (BlasterMode::DualPistols, BlasterShotKind::RapidShotBurst) => "rk_blaster_dual_rapid",
            (BlasterMode::DualPistols, _) => "rk_blaster_dual_snap",
            (BlasterMode::HeavyRepeater, _) => "rk_hvy_rep_burst",
            (BlasterMode::BlasterRifle, BlasterShotKind::RapidShotBurst) => "rk_blaster_rifle_rapid",
            (BlasterMode::BlasterRifle, _) => "rk_blaster_rifle_snap",
            (BlasterMode::SinglePistol, BlasterShotKind::RapidShotBurst) => "rk_blaster_pistol_rapid",
            (BlasterMode::SinglePistol, _) => "rk_blaster_pistol_snap",
        };

        // First bolt emits immediately; follow-up bolts queue onto `pending_burst` on exact beat.
        let first_hand = self.take_muzzle_hand();
        let first_shot = BlasterShotRequest {
            kind,
            mode: self.mode,
            muzzle_hand: first_hand,
            dmg_mult,
            flat_dmg_bonus: 0,
            poise_dmg_mult: if rapid_tier >= 3 { 1.05 } else { 0.90 },
            crit_chance_bonus,
            crit_threat_mult: 1,
            crit_dmg_mult_bonus: 0,
            bolt_speed_mps,
            burst_index: 1,
            burst_total,
            suppressive_slow,
            suppressive_duration_s,
            knockback_m: 0.0,
            stagger_s: 0.0,
            shooter_vault_back_m: 0.0,
            knockdown_on_crit: false,
            quick_draw_empowered,
            close_range_penalty,
            laser_lock_glint: false,
            chips_guard_on_graze: false,
            anim_clip,
            emitted_at_s: now_s,
        };

        // Clear any leftover partial burst before queueing the fresh cadence.
        self.pending_burst.clear();
        for idx in 2..=burst_total {
            let hand = self.take_muzzle_hand();
            let mut follow = first_shot;
            follow.muzzle_hand = hand;
            follow.burst_index = idx;
            follow.emitted_at_s = now_s + (idx - 1) as f32 * burst_interval_s;
            self.pending_burst.push_back(QueuedBurstBolt {
                time_until_fire_s: (idx - 1) as f32 * burst_interval_s,
                heat_mult,
                request: follow,
            });
        }

        // Update thermal heat, Gun-Fu combo chain, and trigger cooldown.
        self.add_heat(self.mode.bolt_heat_gain(kind) * heat_mult);
        self.combo_step = self.combo_step.saturating_add(1).min(2);
        self.combo_reset_s = GUNFU_COMBO_RESET_S;

        let base_cd = self.mode.base_light_cooldown_s() / speed_tempo;
        let burst_tail_scale = if self.mode.is_dual() { 0.50 } else { 0.65 };
        let burst_tail_cd = (burst_total.saturating_sub(1) as f32) * burst_interval_s * burst_tail_scale;
        let qd_scale = if quick_draw_empowered { QUICK_DRAW_CD_SCALE } else { 1.0 };
        self.shot_cooldown_s = (base_cd + burst_tail_cd) * qd_scale;

        Some(first_shot)
    }

    /// Fires a heavy Gun-Fu input (`Y` / RMB):
    ///
    /// - **Close Range (`target_dist < 2.2 m`) -> `CloseCombatGunKata`:** Pistol-whip / rifle-butt
    ///   shock (`1.35×` poise damage, `1.1 s` stagger, `+1.6 m` shooter vault-back; zero penalty when
    ///   `close_combat_feat == true`).
    /// - **Mid/Long Range (hold `Y >= 0.35 s` or Step-3 combo) -> `SniperShot`:** Laser-lock glint,
    ///   `48 m/s` bolt, `×2/×3/×4` threat multiplier, `+20%` Headshot crit bonus, Fortitude
    ///   knockdown/stagger on crit.
    /// - **Mid/Long Range (tap `Y`) -> `PowerBlast`:** Overcharged heavy bolt (`+3/+7/+12` flat dmg,
    ///   `+1` crit mult, `1.65×` guard/poise shatter + knockback).
    pub fn fire_heavy(
        &mut self,
        now_s: f32,
        power_blast_tier: u8,
        sniper_shot_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        sniper_charged: bool,
    ) -> Option<BlasterShotRequest> {
        let heat_mult = self.effective_heat_mult(0);
        self.fire_heavy_inner(
            now_s,
            power_blast_tier,
            sniper_shot_tier,
            target_dist,
            close_combat_feat,
            sniper_charged,
            heat_mult,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn fire_heavy_inner(
        &mut self,
        now_s: f32,
        power_blast_tier: u8,
        sniper_shot_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        sniper_charged: bool,
        heat_mult: f32,
    ) -> Option<BlasterShotRequest> {
        let now_s = if now_s.is_finite() { now_s } else { self.sim_time_s };
        self.sim_time_s = self.sim_time_s.max(now_s);
        let dist = target_dist.max(0.0);

        let is_close_kata = dist < CLOSE_COMBAT_RANGE_M;
        if self.overheated && !is_close_kata {
            return None;
        }

        let quick_draw_empowered = self.quick_draw_s > 0.0;
        if !quick_draw_empowered && self.shot_cooldown_s > 0.0 {
            return None;
        }
        if quick_draw_empowered {
            self.quick_draw_s = 0.0;
        }

        let sniper_locked = sniper_charged
            || self.sniper_charge_s >= SNIPER_CHARGE_THRESHOLD_S
            || self.combo_step >= 2;
        self.sniper_charge_s = 0.0;
        self.sniper_holding = false;
        self.pending_burst.clear();

        let hand = self.take_muzzle_hand();
        let qd_crit = if quick_draw_empowered { QUICK_DRAW_CRIT_BONUS } else { 0.0 };
        let qd_cd_scale = if quick_draw_empowered { QUICK_DRAW_CD_SCALE } else { 1.0 };

        let shot = if is_close_kata {
            // Close Combat Gun-Kata: pistol-whip / rifle-butt shock (+ vault-back on 3.0 s cooldown)!
            let anim_clip = if self.mode.is_two_handed() {
                "rk_gunkata_rifle_butt"
            } else {
                "rk_gunkata_pistol_whip"
            };
            let vault_m = if self.gun_kata_vault_cd_s <= 0.0 {
                self.gun_kata_vault_cd_s = GUN_KATA_VAULT_CD_S;
                GUN_KATA_VAULT_BACK_M
            } else {
                0.0
            };
            self.shot_cooldown_s = (if close_combat_feat { 0.44 } else { 0.50 }) * qd_cd_scale;
            BlasterShotRequest {
                kind: BlasterShotKind::CloseCombatGunKata,
                mode: self.mode,
                muzzle_hand: hand,
                dmg_mult: if close_combat_feat { 1.15 } else { 1.00 },
                flat_dmg_bonus: 4,
                poise_dmg_mult: GUN_KATA_POISE_MULT,
                crit_chance_bonus: 0.05 + qd_crit,
                crit_threat_mult: 1,
                crit_dmg_mult_bonus: 0,
                bolt_speed_mps: 0.0,
                burst_index: 1,
                burst_total: 1,
                suppressive_slow: 0.0,
                suppressive_duration_s: 0.0,
                knockback_m: 1.25,
                stagger_s: GUN_KATA_STAGGER_S,
                shooter_vault_back_m: vault_m,
                knockdown_on_crit: false,
                quick_draw_empowered,
                close_range_penalty: if close_combat_feat { 0 } else { -2 },
                laser_lock_glint: false,
                chips_guard_on_graze: true,
                anim_clip,
                emitted_at_s: now_s,
            }
        } else if sniper_locked {
            // Sniper Shot: laser-lock glint, 48 m/s bolt, x2/x3/x4 threat, +20% Headshot crit, Fortitude knockdown!
            let tier = sniper_shot_tier.min(3);
            let crit_threat_mult = match tier {
                0 | 1 => 2,
                2 => 3,
                _ => 4,
            };
            let (dmg_mult, flat_dmg_bonus) = match tier {
                0 | 1 => (1.20, 2),
                2 => (1.30, 5),
                _ => (1.40, 8),
            };
            self.shot_cooldown_s = 0.62 * qd_cd_scale;
            let sniper_clip = match self.mode {
                BlasterMode::DualPistols => "rk_blaster_dual_sniper",
                BlasterMode::SinglePistol => "rk_blaster_pistol_sniper",
                BlasterMode::BlasterRifle => "rk_blaster_sniper",
                // Heavy Repeating Blasters brace at the hip for overcharged precision bursts —
                // NEVER kneeling sniper crouch (`rk_blaster_sniper`)!
                BlasterMode::HeavyRepeater => "rk_hvy_rep_power",
            };
            let is_dual_sniper = self.mode == BlasterMode::DualPistols;
            let req = BlasterShotRequest {
                kind: BlasterShotKind::SniperShot,
                mode: self.mode,
                muzzle_hand: hand,
                dmg_mult,
                flat_dmg_bonus,
                poise_dmg_mult: 1.25,
                crit_chance_bonus: SNIPER_HEADSHOT_CRIT_BONUS + qd_crit,
                crit_threat_mult,
                crit_dmg_mult_bonus: 0,
                bolt_speed_mps: SNIPER_BOLT_SPEED_MPS,
                burst_index: 1,
                burst_total: if is_dual_sniper { 2 } else { 1 },
                suppressive_slow: 0.0,
                suppressive_duration_s: 0.0,
                knockback_m: 0.65,
                stagger_s: 0.70,
                shooter_vault_back_m: 0.0,
                knockdown_on_crit: true,
                quick_draw_empowered,
                close_range_penalty: 0,
                laser_lock_glint: true,
                chips_guard_on_graze: false,
                anim_clip: sniper_clip,
                emitted_at_s: now_s,
            };
            if is_dual_sniper {
                // Dual Pistols Sniper Shot: crisp staggered twin-pistol double-tap (Right then Left 0.095 s later)!
                let mut follow = req;
                follow.muzzle_hand = self.take_muzzle_hand();
                follow.burst_index = 2;
                follow.emitted_at_s = now_s + DUAL_SNIPER_STAGGER_S;
                self.pending_burst.push_back(QueuedBurstBolt {
                    time_until_fire_s: DUAL_SNIPER_STAGGER_S,
                    heat_mult,
                    request: follow,
                });
            }
            req
        } else {
            // Power Blast: overcharged heavy crimson/amber bolt (+3/+7/+12 flat dmg, +1 crit mult, 1.65x poise shatter).
            let tier = power_blast_tier.min(3);
            let flat_dmg_bonus = match tier {
                0 | 1 => 3,
                2 => 7,
                _ => 12,
            };
            self.shot_cooldown_s = 0.54 * qd_cd_scale;
            let power_clip = match self.mode {
                BlasterMode::DualPistols => "rk_blaster_dual_power",
                BlasterMode::SinglePistol => "rk_blaster_pistol_power",
                BlasterMode::BlasterRifle => "rk_blaster_power",
                BlasterMode::HeavyRepeater => "rk_hvy_rep_power",
            };
            BlasterShotRequest {
                kind: BlasterShotKind::PowerBlast,
                mode: self.mode,
                muzzle_hand: hand,
                dmg_mult: 1.10,
                flat_dmg_bonus,
                poise_dmg_mult: POWER_BLAST_POISE_MULT,
                crit_chance_bonus: qd_crit,
                crit_threat_mult: 1,
                crit_dmg_mult_bonus: 1,
                bolt_speed_mps: 34.0,
                burst_index: 1,
                burst_total: if self.mode == BlasterMode::DualPistols { 2 } else { 1 },
                suppressive_slow: 0.0,
                suppressive_duration_s: 0.0,
                knockback_m: 1.55,
                stagger_s: 0.55,
                shooter_vault_back_m: 0.0,
                knockdown_on_crit: false,
                quick_draw_empowered,
                close_range_penalty: 0,
                laser_lock_glint: false,
                chips_guard_on_graze: true,
                anim_clip: power_clip,
                emitted_at_s: now_s,
            }
        };

        self.combo_step = 0;
        self.combo_reset_s = 0.0;
        self.add_heat(self.mode.bolt_heat_gain(shot.kind) * heat_mult);
        Some(shot)
    }

    /// Fires a light Gun-Fu input (`X` / LMB) customized by the player's active blaster style
    /// (with ZERO style-descriptor double-dipping — `StyleDescriptor` in `redeemed_classes.rs`
    /// is the single source of truth for style damage/flat/crit multipliers!):
    /// - `style_kind = 0` (**Gunslinger Fan**): ~`1.15x` tempo edge (`0.87x` cd), strictly feat-gated
    ///   Rapid Shot (no free Rapid Shot bursts at tier 0!).
    /// - `style_kind = 1` (**Marksman Sniper**): deliberate `0.76x` draw, `50 m/s` bolt, laser-lock glint,
    ///   NO basic light stagger (stagger/knockdown stays on Heavy `SniperShot` / `PowerBlast` / crits!).
    /// - `style_kind = 2` (**Vanguard Suppress**): `0.88x` braced cadence, guard-chipping bolts + capped
    ///   Suppressive Pin slow (`24%`) & light knockback (`0.45 m`).
    pub fn fire_light_with_style(
        &mut self,
        now_s: f32,
        rapid_shot_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        master_speed_tier: u8,
        style_kind: u8,
    ) -> Option<BlasterShotRequest> {
        // Strictly feat-gate Rapid Shot: GunslingerFan does NOT grant free Rapid Shot bursts at tier 0!
        let effective_rapid = match style_kind {
            1 => 0, // Marksman Sniper fires deliberate single high-precision marksman bolts!
            _ => rapid_shot_tier,
        };
        let heat_mult = self.effective_heat_mult(style_kind);
        let mut shot = self.fire_light_inner(
            now_s,
            effective_rapid,
            target_dist,
            close_combat_feat,
            master_speed_tier,
            heat_mult,
        )?;
        match style_kind {
            0 => {
                // Gunslinger Fan: ~1.15x tempo edge (`0.87x` cooldown) & crisp alternating bursts
                // when Rapid Shot I-III (or Master Speed) is owned!
                self.shot_cooldown_s *= 0.87;
                for q in &mut self.pending_burst {
                    q.time_until_fire_s *= 0.88;
                }
            }
            1 => {
                // Marksman Sniper: deliberate high-velocity precision bolts on Pistols & Rifles alike.
                // Damage & flat bonus come ONLY from `StyleDescriptor` (no double-dipping!), and basic
                // light shots do NOT hard-stagger (keep stagger/knockdown on Heavy SniperShot & crits!).
                self.pending_burst.clear();
                shot.kind = BlasterShotKind::SnapShot;
                shot.burst_total = 1;
                shot.dmg_mult = 1.00;
                shot.poise_dmg_mult = 1.15;
                shot.crit_chance_bonus += 0.04;
                shot.crit_threat_mult = 1;
                shot.bolt_speed_mps = 50.0;
                shot.stagger_s = 0.0;
                shot.laser_lock_glint = true;
                shot.knockdown_on_crit = false;
                shot.anim_clip = match self.mode {
                    BlasterMode::SinglePistol => "rk_blaster_pistol_sniper",
                    BlasterMode::DualPistols => "rk_blaster_dual_sniper",
                    BlasterMode::BlasterRifle => "rk_blaster_sniper",
                    BlasterMode::HeavyRepeater => "rk_hvy_rep_power",
                };
                self.shot_cooldown_s *= 1.32;
            }
            2 => {
                // Vanguard Suppress: braced stopping-power bolts with guard chip & capped Suppressive Pin!
                // Damage & flat bonus come ONLY from `StyleDescriptor` (no `1.34 * 1.22` double-dipping!).
                shot.poise_dmg_mult *= 1.20;
                shot.suppressive_slow = shot.suppressive_slow.max(0.24);
                shot.suppressive_duration_s = shot.suppressive_duration_s.max(1.50);
                shot.knockback_m = shot.knockback_m.max(0.45);
                shot.chips_guard_on_graze = true;
                for q in &mut self.pending_burst {
                    q.request.poise_dmg_mult *= 1.20;
                    q.request.suppressive_slow = q.request.suppressive_slow.max(0.24);
                    q.request.suppressive_duration_s = q.request.suppressive_duration_s.max(1.50);
                    q.request.knockback_m = q.request.knockback_m.max(0.45);
                    q.request.chips_guard_on_graze = true;
                }
                self.shot_cooldown_s *= 1.12;
            }
            _ => {}
        }
        Some(shot)
    }

    /// Fires a heavy Gun-Fu input (`Y` / RMB) customized by active blaster style:
    /// - In **Marksman Sniper (`style_kind == 1`)**, tapping OR holding `Y` at mid/long range
    ///   IMMEDIATELY fires a true Deadeye `SniperShot` (using `rk_blaster_pistol_sniper` on Single Pistol,
    ///   `rk_blaster_dual_sniper` on Dual Pistols, `rk_blaster_sniper` on Rifles!).
    /// - In **Vanguard Suppress (`style_kind == 2`)**, `Y` unleashes an enhanced Overcharged `PowerBlast`
    ///   (`1.36x` dmg, `1.90x` guard shatter, `2.0 m` knockback) unless explicitly sniper-charged!
    pub fn fire_heavy_with_style(
        &mut self,
        now_s: f32,
        power_blast_tier: u8,
        sniper_shot_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        sniper_charged: bool,
        style_kind: u8,
    ) -> Option<BlasterShotRequest> {
        let force_sniper = sniper_charged || style_kind == 1;
        let heat_mult = self.effective_heat_mult(style_kind);
        let mut shot = self.fire_heavy_inner(
            now_s,
            power_blast_tier,
            sniper_shot_tier,
            target_dist,
            close_combat_feat,
            force_sniper,
            heat_mult,
        )?;
        if shot.kind == BlasterShotKind::SniperShot {
            if self.mode == BlasterMode::SinglePistol {
                shot.anim_clip = "rk_blaster_pistol_sniper";
            }
            if style_kind == 1 {
                shot.dmg_mult *= 1.15;
                shot.flat_dmg_bonus += 4;
                shot.crit_chance_bonus += 0.14;
                shot.crit_threat_mult = shot.crit_threat_mult.max(3);
                shot.bolt_speed_mps = 52.0;
                shot.stagger_s = shot.stagger_s.max(0.95);
                for q in &mut self.pending_burst {
                    q.request.dmg_mult *= 1.15;
                    q.request.flat_dmg_bonus += 4;
                    q.request.crit_chance_bonus += 0.14;
                    q.request.crit_threat_mult = q.request.crit_threat_mult.max(3);
                    q.request.bolt_speed_mps = 52.0;
                    q.request.stagger_s = q.request.stagger_s.max(0.95);
                }
            }
        } else if shot.kind == BlasterShotKind::PowerBlast && style_kind == 2 {
            shot.dmg_mult = 1.36;
            shot.flat_dmg_bonus += 5;
            shot.poise_dmg_mult = 1.90;
            shot.knockback_m = 2.05;
            shot.stagger_s = 0.85;
        } else if shot.kind == BlasterShotKind::PowerBlast && style_kind == 0 {
            // Gunslinger Power Blast recovers snappier for aggressive follow-ups!
            self.shot_cooldown_s *= 0.84;
        }
        Some(shot)
    }

    /// Fires a distinct feat-specific `Y` special action ([`BlasterYSpecial`]):
    /// - `BlasterYSpecial::SniperShot`: scoped precision headshot (moveable scope, high crit thermal load).
    /// - `BlasterYSpecial::PowerBlast`: big charged overcharged blast scaling with `charge_frac` (`0..=1`)
    ///   for boosted damage, poise shatter, knockback, and heavy barrel heat.
    /// - `BlasterYSpecial::RapidShot`: sustained rapid-fire `Y` volley (`3..=6` bolts depending on tier
    ///   and mode), building substantial barrel heat on every bolt so pushing/spamming triggers overheat!
    #[allow(clippy::too_many_arguments)]
    pub fn fire_y_special(
        &mut self,
        now_s: f32,
        special: BlasterYSpecial,
        feat_tier: u8,
        target_dist: f32,
        close_combat_feat: bool,
        charge_frac: f32,
        style_kind: u8,
    ) -> Option<BlasterShotRequest> {
        let charge = if charge_frac.is_finite() {
            charge_frac.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tier = feat_tier.min(3);
        match special {
            BlasterYSpecial::SniperShot => {
                let mut shot = self.fire_heavy_with_style(
                    now_s,
                    0,
                    tier.max(1),
                    target_dist,
                    close_combat_feat,
                    true,
                    style_kind,
                )?;
                if shot.kind == BlasterShotKind::SniperShot && charge > 0.0 {
                    shot.dmg_mult *= 1.0 + charge * 0.15;
                    shot.crit_chance_bonus += charge * 0.06;
                    for q in &mut self.pending_burst {
                        q.request.dmg_mult *= 1.0 + charge * 0.15;
                        q.request.crit_chance_bonus += charge * 0.06;
                    }
                }
                Some(shot)
            }
            BlasterYSpecial::PowerBlast => {
                // Force PowerBlast identity even when combo_step == 2 or MarksmanSniper is selected.
                let prev_combo = self.combo_step;
                let prev_sniper_charge = self.sniper_charge_s;
                self.combo_step = 0;
                self.sniper_charge_s = 0.0;
                let heat_mult = self.effective_heat_mult(style_kind) * (1.0 + charge * 0.35);
                let mut shot = self.fire_heavy_inner(
                    now_s,
                    tier.max(1),
                    0,
                    target_dist,
                    close_combat_feat,
                    false,
                    heat_mult,
                );
                if shot.is_none() {
                    self.combo_step = prev_combo;
                    self.sniper_charge_s = prev_sniper_charge;
                    return None;
                }
                if let Some(ref mut s) = shot
                    && s.kind == BlasterShotKind::PowerBlast
                {
                    s.dmg_mult *= 1.0 + charge * 0.32;
                    s.flat_dmg_bonus += (charge * 6.0).round() as i32;
                    s.poise_dmg_mult *= 1.0 + charge * 0.25;
                    s.knockback_m += charge * 0.60;
                    if style_kind == 2 {
                        s.dmg_mult *= 1.15;
                        s.poise_dmg_mult *= 1.15;
                    }
                }
                shot
            }
            BlasterYSpecial::RapidShot => {
                // Sustained Rapid Fire Y special: launches a 3..=6 bolt high-heat volley!
                let now_s = if now_s.is_finite() { now_s } else { self.sim_time_s };
                self.sim_time_s = self.sim_time_s.max(now_s);
                let dist = target_dist.max(0.0);
                if dist < CLOSE_COMBAT_RANGE_M {
                    return self.fire_heavy_with_style(
                        now_s,
                        0,
                        0,
                        dist,
                        close_combat_feat,
                        false,
                        style_kind,
                    );
                }
                if self.overheated {
                    return None;
                }
                let quick_draw_empowered = self.quick_draw_s > 0.0;
                if !quick_draw_empowered && self.shot_cooldown_s > 0.0 {
                    return None;
                }
                if quick_draw_empowered {
                    self.quick_draw_s = 0.0;
                }
                self.sniper_charge_s = 0.0;
                self.sniper_holding = false;
                self.scope_zoom_frac = 0.0;

                let eff_tier = tier.max(1);
                let base_bolts = match eff_tier {
                    1 => 3u8,
                    2 => 4u8,
                    _ => 5u8,
                };
                let burst_total = base_bolts
                    .saturating_add(self.mode.mode_burst_bonus())
                    .min(6);
                let interval_s = if self.mode.is_dual() {
                    DUAL_BURST_INTERVAL_S
                } else {
                    RAPID_BURST_INTERVAL_S
                };
                let heat_mult = self.effective_heat_mult(style_kind) * Y_RAPID_SPECIAL_HEAT_MULT;
                let close_range_penalty =
                    if dist < CLOSE_COMBAT_RANGE_M && !close_combat_feat { -4 } else { 0 };
                let qd_crit = if quick_draw_empowered { QUICK_DRAW_CRIT_BONUS } else { 0.0 };
                let qd_cd_scale = if quick_draw_empowered { QUICK_DRAW_CD_SCALE } else { 1.0 };
                let anim_clip = match self.mode {
                    BlasterMode::DualPistols => "rk_blaster_dual_rapid",
                    BlasterMode::HeavyRepeater => "rk_hvy_rep_burst",
                    BlasterMode::BlasterRifle => "rk_blaster_rifle_rapid",
                    BlasterMode::SinglePistol => "rk_blaster_pistol_rapid",
                };
                let dmg_mult = match eff_tier {
                    1 => 0.72,
                    2 => 0.78,
                    _ => 0.84,
                };
                let suppressive_slow = match eff_tier {
                    1 => 0.14,
                    2 => 0.22,
                    _ => 0.28,
                };
                let first_hand = self.take_muzzle_hand();
                let first_shot = BlasterShotRequest {
                    kind: BlasterShotKind::RapidShotBurst,
                    mode: self.mode,
                    muzzle_hand: first_hand,
                    dmg_mult,
                    flat_dmg_bonus: 0,
                    poise_dmg_mult: 1.05,
                    crit_chance_bonus: qd_crit,
                    crit_threat_mult: 1,
                    crit_dmg_mult_bonus: 0,
                    bolt_speed_mps: self.mode.base_bolt_speed_mps(),
                    burst_index: 1,
                    burst_total,
                    suppressive_slow,
                    suppressive_duration_s: 1.60,
                    knockback_m: 0.20,
                    stagger_s: 0.0,
                    shooter_vault_back_m: 0.0,
                    knockdown_on_crit: false,
                    quick_draw_empowered,
                    close_range_penalty,
                    laser_lock_glint: false,
                    chips_guard_on_graze: false,
                    anim_clip,
                    emitted_at_s: now_s,
                };
                self.pending_burst.clear();
                for idx in 2..=burst_total {
                    let mut follow = first_shot;
                    follow.muzzle_hand = self.take_muzzle_hand();
                    follow.burst_index = idx;
                    follow.emitted_at_s = now_s + (idx - 1) as f32 * interval_s;
                    self.pending_burst.push_back(QueuedBurstBolt {
                        time_until_fire_s: (idx - 1) as f32 * interval_s,
                        heat_mult,
                        request: follow,
                    });
                }
                self.add_heat(self.mode.bolt_heat_gain(BlasterShotKind::RapidShotBurst) * heat_mult);
                self.combo_step = 0;
                self.combo_reset_s = 0.0;
                let volley_span = (burst_total.saturating_sub(1) as f32) * interval_s;
                self.shot_cooldown_s = (0.36 + volley_span * 0.70) * qd_cd_scale;
                Some(first_shot)
            }
        }
    }

    /// Advances timers, cools weapon heat / active Overheat Vent lockout, and pumps any queued
    /// `RapidShotBurst` / dual `SniperShot` follow-up bolts whose beat arrived.
    pub fn tick(&mut self, dt: f32) -> Vec<BlasterShotRequest> {
        let dt = sanitize_dt(dt);
        self.sim_time_s += dt;
        self.quick_draw_s = (self.quick_draw_s - dt).max(0.0);
        self.quick_draw_cooldown_s = (self.quick_draw_cooldown_s - dt).max(0.0);
        self.gun_kata_vault_cd_s = (self.gun_kata_vault_cd_s - dt).max(0.0);
        self.shot_cooldown_s = (self.shot_cooldown_s - dt).max(0.0);

        if self.overheated {
            self.overheat_vent_s = (self.overheat_vent_s - dt).max(0.0);
            self.suppressive_pin_heat = (self.overheat_vent_s / BLASTER_OVERHEAT_VENT_S).clamp(0.0, 1.0);
            if self.overheat_vent_s <= 0.0 {
                self.overheated = false;
                self.suppressive_pin_heat = 0.0;
            }
        } else {
            self.suppressive_pin_heat =
                (self.suppressive_pin_heat - dt * self.mode.passive_cool_rate_per_s()).max(0.0);
        }

        if self.sniper_holding && !self.overheated {
            self.sniper_charge_s = (self.sniper_charge_s + dt).min(1.5);
            self.scope_zoom_frac = (self.scope_zoom_frac + dt / SCOPED_ZOOM_IN_S).clamp(0.0, 1.0);
        } else {
            self.sniper_charge_s = (self.sniper_charge_s - dt * 1.6).max(0.0);
            self.scope_zoom_frac = (self.scope_zoom_frac - dt / SCOPED_ZOOM_OUT_S).clamp(0.0, 1.0);
        }

        if self.combo_reset_s > 0.0 {
            self.combo_reset_s = (self.combo_reset_s - dt).max(0.0);
            if self.combo_reset_s == 0.0 {
                self.combo_step = 0;
            }
        }

        let mut emitted = Vec::new();
        for queued in &mut self.pending_burst {
            queued.time_until_fire_s -= dt;
        }
        while let Some(front) = self.pending_burst.front() {
            if self.overheated {
                self.pending_burst.clear();
                break;
            }
            if front.time_until_fire_s <= 0.0 {
                if let Some(mut popped) = self.pending_burst.pop_front() {
                    popped.request.emitted_at_s = self.sim_time_s + popped.time_until_fire_s;
                    self.add_heat(self.mode.bolt_heat_gain(popped.request.kind) * popped.heat_mult);
                    emitted.push(popped.request);
                }
            } else {
                break;
            }
        }
        emitted
    }

    #[inline]
    fn take_muzzle_hand(&mut self) -> HandSide {
        if self.mode.is_dual() {
            let hand = self.next_muzzle_hand;
            self.next_muzzle_hand = hand.toggle();
            hand
        } else {
            HandSide::Right
        }
    }
}

// ============================================================================
// 1b. Anti-Jedi Blaster Deflection Counterplay
// ============================================================================

/// Result of resolving a player blaster shot against an enemy's lightsaber deflection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlasterDeflectOutcome {
    /// Bolt lands cleanly for `100%` damage and full status/poise effects.
    CleanHit,
    /// Target partially deflected the bolt (`dmg_mult = 0.45`); if `guard_cracked` is true
    /// (always true for `PowerBlast`!), the target's guard/poise still takes shatter damage.
    GrazedDeflect { dmg_mult: f32, guard_cracked: bool },
    /// Target cleanly caught and reflected the bolt back toward the shooter.
    Reflected,
}

impl BlasterDeflectOutcome {
    /// Damage multiplier applied to the bolt (`1.0` CleanHit, `0.45` GrazedDeflect, `0.0` Reflected).
    #[inline]
    pub const fn dmg_mult(self) -> f32 {
        match self {
            Self::CleanHit => 1.0,
            Self::GrazedDeflect { dmg_mult, .. } => dmg_mult,
            Self::Reflected => 0.0,
        }
    }

    /// True if this hit deals poise/guard-shatter damage to the target.
    #[inline]
    pub const fn cracks_guard(self) -> bool {
        match self {
            Self::CleanHit => true,
            Self::GrazedDeflect { guard_cracked, .. } => guard_cracked,
            Self::Reflected => false,
        }
    }
}

/// Complete context for evaluating whether an enemy can deflect an incoming blaster bolt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlasterDeflectInput {
    /// True only if the enemy is actively wielding a lightsaber.
    pub target_has_lightsaber: bool,
    /// True if the enemy is mid-swing (`attacking`).
    pub target_attacking: bool,
    /// True if the enemy is mid-Force-power cast.
    pub target_casting_force: bool,
    /// True if the enemy is stunned, staggered, or knocked down.
    pub target_stunned_or_staggered: bool,
    /// True if the enemy's guard/poise is currently shattered.
    pub target_guard_broken: bool,
    /// True if the bolt arrives from behind / outside the enemy's frontal deflection arc.
    pub is_flank: bool,
    /// Enemy's base lightsaber Blaster Deflection score (typically `10..=22` on a d20 scale).
    pub enemy_deflect_score: i32,
    /// Shooter's `Precise Shot` feat rank (`0..=5`, applying `-2 / -4 / -6 / -8 / -10`).
    pub precise_shot_tier: u8,
    /// Shot archetype (`PowerBlast` subtracts `-3` and cracks guard on graze; `SniperShot` subtracts `-5`).
    pub shot_kind: BlasterShotKind,
    /// Deterministic shooter penetration roll (`1..=20`, higher penetrates more reliably).
    pub attacker_roll_d20: i32,
}

/// Returns the KOTOR II `Precise Shot I–V` enemy deflection penalty (`0, 2, 4, 6, 8, 10`).
#[inline]
pub const fn precise_shot_deflect_penalty(tier: u8) -> i32 {
    let clamped = if tier > 5 { 5 } else { tier };
    (clamped as i32) * 2
}

/// Computes the net enemy deflection threshold after subtracting `Precise Shot I–V` (`-2..-10`)
/// and `PowerBlast` (`-3`) / `SniperShot` (`-5`) pierce bonuses.
#[inline]
pub const fn effective_enemy_deflect_score(
    enemy_deflect_score: i32,
    precise_shot_tier: u8,
    shot_kind: BlasterShotKind,
) -> i32 {
    enemy_deflect_score
        - precise_shot_deflect_penalty(precise_shot_tier)
        - shot_kind.deflect_pierce_bonus()
}

/// Resolves anti-Jedi blaster deflection counterplay so a skilled Blasters-Only purist can cleanly
/// defeat Sith Lords via bait-and-roll flanking, attack-window punishment, `Precise Shot I–V`,
/// `PowerBlast` guard-crack, and `SniperShot` pierce.
///
/// Rules:
/// 1. Non-lightsaber targets and `CloseCombatGunKata` strikes ALWAYS return [`BlasterDeflectOutcome::CleanHit`].
/// 2. Attacking, Force-casting, stunned/staggered, guard-broken, or flanked targets ALWAYS return
///    [`BlasterDeflectOutcome::CleanHit`].
/// 3. Otherwise, compares `attacker_roll_d20` against `effective_deflect = enemy_deflect_score
///    - precise_shot_penalty(0..=10) - shot_pierce(0/3/5)`:
///    - `effective_deflect <= 0` or `attacker_roll_d20 >= effective_deflect` -> `CleanHit`.
///    - `attacker_roll_d20 >= effective_deflect - 5` -> `GrazedDeflect { dmg_mult: 0.45, guard_cracked }`,
///      where `guard_cracked` is ALWAYS `true` for `PowerBlast`.
///    - Otherwise -> `Reflected`.
pub fn resolve_enemy_blaster_deflect(input: &BlasterDeflectInput) -> BlasterDeflectOutcome {
    if !input.target_has_lightsaber || input.shot_kind.is_melee_kata() {
        return BlasterDeflectOutcome::CleanHit;
    }

    if input.target_attacking
        || input.target_casting_force
        || input.target_stunned_or_staggered
        || input.target_guard_broken
        || input.is_flank
    {
        return BlasterDeflectOutcome::CleanHit;
    }

    let effective_deflect = effective_enemy_deflect_score(
        input.enemy_deflect_score,
        input.precise_shot_tier,
        input.shot_kind,
    );

    if effective_deflect <= 0 || input.attacker_roll_d20 >= effective_deflect {
        return BlasterDeflectOutcome::CleanHit;
    }

    let graze_floor = effective_deflect - 5;
    if input.attacker_roll_d20 >= graze_floor {
        return BlasterDeflectOutcome::GrazedDeflect {
            dmg_mult: GRAZED_DEFLECT_DMG_MULT,
            guard_cracked: input.shot_kind == BlasterShotKind::PowerBlast,
        };
    }

    BlasterDeflectOutcome::Reflected
}

/// Checks whether a shooter at `attacker_pos` is flanking a target at `target_pos` facing `target_facing_rad`
/// (true when the shot arrives outside the target's frontal ±75° saber deflection cone).
pub fn is_blaster_flank_angle(attacker_pos: Vec3, target_pos: Vec3, target_facing_rad: f32) -> bool {
    let to_attacker = Vec3::new(attacker_pos.x - target_pos.x, attacker_pos.y - target_pos.y, 0.0);
    let len_sq = to_attacker.length_squared();
    if len_sq < 1e-6 {
        return false;
    }
    let dir = to_attacker / len_sq.sqrt();
    let target_fwd = Vec3::new(target_facing_rad.cos(), target_facing_rad.sin(), 0.0);
    // cos(75°) ≈ 0.2588 -> shots behind or wide on the flank bypass frontal deflection.
    dir.dot(target_fwd) < 0.2588
}

// ============================================================================
// 2. Non-Jedi Tech & Grenade Combat Loadout
// ============================================================================

/// Controller chord slots (`RB + X/Y/A/B/LT`) mapped to the 5 iconic KOTOR tactical gadgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TechSlotButton {
    RbX,
    RbY,
    RbA,
    RbB,
    RbLt,
}

impl TechSlotButton {
    /// Short HUD button prompt.
    pub const fn chord_label(self) -> &'static str {
        match self {
            Self::RbX => "RB + X",
            Self::RbY => "RB + Y",
            Self::RbA => "RB + A",
            Self::RbB => "RB + B",
            Self::RbLt => "RB + LT",
        }
    }
}

/// Five iconic KOTOR II tactical gadgets for non-Jedi classes (`Soldier`, `Scout`, `Scoundrel`)
/// and purist Blasters-Only / Unarmed-Only runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TechGadgetKind {
    /// High AoE explosive + knockback + guard break (`8.0 s` CD).
    ThermalDetonator,
    /// AoE sonic stun `3.2 s` -> sets up Scoundrel/Watchman **Sneak Attack** (`6.0 s` CD).
    ConcussionGrenade,
    /// AoE freeze/slow `-50%` move speed + `+15%` crit vulnerability (`7.0 s` CD).
    CryoBanGrenade,
    /// Absorbs `120 + lvl*4` energy/blaster damage for `16 s` (`12.0 s` CD).
    MandalorianEnergyShield,
    /// `+4` STR/DEX/CON + `+18%` tempo + heals `30%` HP (`14.0 s` CD).
    HyperAdrenalStim,
}

impl TechGadgetKind {
    /// Canonical ordered list of all 5 tactical gadgets.
    pub const ALL: [Self; 5] = [
        Self::ThermalDetonator,
        Self::ConcussionGrenade,
        Self::CryoBanGrenade,
        Self::MandalorianEnergyShield,
        Self::HyperAdrenalStim,
    ];

    /// Fixed slot array index (`0..5`).
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::ThermalDetonator => 0,
            Self::ConcussionGrenade => 1,
            Self::CryoBanGrenade => 2,
            Self::MandalorianEnergyShield => 3,
            Self::HyperAdrenalStim => 4,
        }
    }

    /// Maps a `RB + X/Y/A/B/LT` button chord to its tactical gadget.
    #[inline]
    pub const fn from_slot(slot: TechSlotButton) -> Self {
        match slot {
            TechSlotButton::RbX => Self::ThermalDetonator,
            TechSlotButton::RbY => Self::ConcussionGrenade,
            TechSlotButton::RbA => Self::CryoBanGrenade,
            TechSlotButton::RbB => Self::MandalorianEnergyShield,
            TechSlotButton::RbLt => Self::HyperAdrenalStim,
        }
    }

    /// Controller chord assigned to this gadget.
    #[inline]
    pub const fn slot(self) -> TechSlotButton {
        match self {
            Self::ThermalDetonator => TechSlotButton::RbX,
            Self::ConcussionGrenade => TechSlotButton::RbY,
            Self::CryoBanGrenade => TechSlotButton::RbA,
            Self::MandalorianEnergyShield => TechSlotButton::RbB,
            Self::HyperAdrenalStim => TechSlotButton::RbLt,
        }
    }

    /// Base cooldown in seconds.
    #[inline]
    pub const fn cooldown_s(self) -> f32 {
        match self {
            Self::ThermalDetonator => 8.0,
            Self::ConcussionGrenade => 6.0,
            Self::CryoBanGrenade => 7.0,
            Self::MandalorianEnergyShield => 12.0,
            Self::HyperAdrenalStim => 14.0,
        }
    }

    /// Full HUD name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ThermalDetonator => "THERMAL DETONATOR",
            Self::ConcussionGrenade => "CONCUSSION GRENADE",
            Self::CryoBanGrenade => "CRYOBAN GRENADE",
            Self::MandalorianEnergyShield => "MANDALORIAN ENERGY SHIELD",
            Self::HyperAdrenalStim => "HYPER-ADRENAL STIM",
        }
    }

    /// True for thrown AoE grenades (vs self-applied defense/stim gadgets).
    #[inline]
    pub const fn is_grenade(self) -> bool {
        matches!(
            self,
            Self::ThermalDetonator | Self::ConcussionGrenade | Self::CryoBanGrenade
        )
    }
}

/// Computes the KOTOR II Intelligence tech-scaling multiplier (`int_tech_mult`) from effective INT:
/// `1.00` at INT `10`, `+10%` per `+1` INT modifier (`+2` INT), clamped to `0.75..=2.00`.
#[inline]
pub fn int_tech_mult(int_score: u8) -> f32 {
    let int_mod = (int_score as i32 - 10).div_euclid(2);
    (1.0 + int_mod as f32 * 0.10).clamp(0.75, 2.00)
}

/// Payload emitted when a tactical gadget activates cleanly from [`TechLoadoutState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TechGadgetActivation {
    pub kind: TechGadgetKind,
    pub slot: TechSlotButton,
    pub cooldown_s: f32,
    /// AoE blast radius in meters (`0.0` for self-applied Shield / Stim).
    pub aoe_radius_m: f32,
    /// Direct explosive / sonic / cryo damage scaled by level & `int_tech_mult`.
    pub damage: i32,
    /// Guard / poise damage dealt to affected enemies.
    pub poise_damage: f32,
    /// True if affected enemies suffer immediate guard break (`ThermalDetonator`).
    pub breaks_guard: bool,
    /// Radial blast knockback in meters (`ThermalDetonator`).
    pub knockback_m: f32,
    /// Stun duration in seconds (`3.2 s` base for `ConcussionGrenade`).
    pub stun_duration_s: f32,
    /// True when affected enemies are primed for Scoundrel/Watchman **Sneak Attack**!
    pub enables_sneak_attack: bool,
    /// Target movement speed multiplier (`0.50` = `-50%` move speed on `CryoBanGrenade`, `1.0` otherwise).
    pub target_move_speed_mult: f32,
    /// Bonus crit chance against affected targets (`+0.15` on `CryoBanGrenade`).
    pub target_crit_vuln_bonus: f32,
    /// Duration (seconds) of CryoBan freeze/slow & crit-vulnerability debuff.
    pub debuff_duration_s: f32,
    /// Energy/blaster damage shield capacity (`120 + lvl*4` scaled by `int_tech_mult`).
    pub shield_absorb_hp: i32,
    /// Duration (seconds) of the Mandalorian Energy Shield (`16.0 s`).
    pub shield_duration_s: f32,
    /// Flat attribute boost to STR/DEX/CON (`+4` for `HyperAdrenalStim`).
    pub stat_bonus_str_dex_con: i32,
    /// Additive combat tempo boost (`+0.18` = `+18%` for `HyperAdrenalStim`).
    pub tempo_bonus_mult: f32,
    /// Instant HP restored (`30%` of `caster_max_hp` for `HyperAdrenalStim`).
    pub heal_hp: i32,
    /// Duration (seconds) of the Hyper-Adrenal Stim stat/tempo buff.
    pub stim_duration_s: f32,
}

/// Evaluates whether a target is currently vulnerable to Scoundrel / Jedi Watchman **Sneak Attack**
/// (e.g. stunned by `ConcussionGrenade`, knocked down, or flanked from behind).
#[inline]
pub const fn is_sneak_attack_eligible(target_stunned: bool, target_knocked_down: bool, is_flank: bool) -> bool {
    target_stunned || target_knocked_down || is_flank
}

/// Computes deterministic KOTOR II Sneak Attack bonus damage (`sneak_tier * 1d6`, average `3.5` / tier,
/// or exact `sneak_tier * roll_d6_avg` scaled cleanly for tiers `1..=10`).
#[inline]
pub const fn sneak_attack_bonus_damage(sneak_tier: u8, roll_per_die: i32) -> i32 {
    if sneak_tier == 0 {
        return 0;
    }
    let die = if roll_per_die < 1 {
        1
    } else if roll_per_die > 6 {
        6
    } else {
        roll_per_die
    };
    (sneak_tier as i32) * die
}

/// Runtime cooldown & active self-buff state for the 5-slot Non-Jedi Tech & Grenade loadout.
#[derive(Clone, Debug, PartialEq)]
pub struct TechLoadoutState {
    pub cooldowns_s: [f32; 5],
    /// Remaining Mandalorian Energy Shield absorption HP.
    pub shield_hp_remaining: i32,
    /// Maximum shield HP of the currently active shield (for HUD bars).
    pub shield_max_hp: i32,
    /// Remaining Mandalorian Energy Shield duration (seconds).
    pub shield_remaining_s: f32,
    /// Remaining Hyper-Adrenal Stim duration (seconds).
    pub stim_remaining_s: f32,
    /// Active `+4` STR/DEX/CON bonus while Hyper-Adrenal Stim is active (`0` otherwise).
    pub stim_stat_bonus: i32,
    /// Active `+0.18` (`+18%`) tempo bonus while Hyper-Adrenal Stim is active (`0.0` otherwise).
    pub stim_tempo_bonus: f32,
}

impl Default for TechLoadoutState {
    fn default() -> Self {
        Self::new()
    }
}

impl TechLoadoutState {
    /// Creates a fresh tech loadout with all 5 gadgets off cooldown.
    pub const fn new() -> Self {
        Self {
            cooldowns_s: [0.0; 5],
            shield_hp_remaining: 0,
            shield_max_hp: 0,
            shield_remaining_s: 0.0,
            stim_remaining_s: 0.0,
            stim_stat_bonus: 0,
            stim_tempo_bonus: 0.0,
        }
    }

    /// True if `kind` is off cooldown and ready to activate.
    #[inline]
    pub fn is_ready(&self, kind: TechGadgetKind) -> bool {
        self.cooldowns_s[kind.index()] <= 0.0
    }

    /// Remaining cooldown (seconds) for `kind`.
    #[inline]
    pub fn cooldown_remaining(&self, kind: TechGadgetKind) -> f32 {
        self.cooldowns_s[kind.index()]
    }

    /// Normalized cooldown progress (`0.0` = ready, `1.0` = freshly triggered).
    #[inline]
    pub fn cooldown_fraction(&self, kind: TechGadgetKind) -> f32 {
        let max_cd = kind.cooldown_s().max(0.001);
        (self.cooldowns_s[kind.index()] / max_cd).clamp(0.0, 1.0)
    }

    /// Activates the gadget bound to `slot` (`RB + X/Y/A/B/LT`).
    pub fn activate_slot(
        &mut self,
        slot: TechSlotButton,
        caster_level: u8,
        caster_max_hp: i32,
        int_tech_mult: f32,
    ) -> Option<TechGadgetActivation> {
        self.activate(TechGadgetKind::from_slot(slot), caster_level, caster_max_hp, int_tech_mult)
    }

    /// Activates `kind` if off cooldown, starts its cooldown, updates live shield/stim timers, and
    /// returns the complete [`TechGadgetActivation`] payload scaled by `caster_level` and `int_tech_mult`.
    pub fn activate(
        &mut self,
        kind: TechGadgetKind,
        caster_level: u8,
        caster_max_hp: i32,
        int_tech_mult: f32,
    ) -> Option<TechGadgetActivation> {
        if !self.is_ready(kind) {
            return None;
        }
        let mult = if int_tech_mult.is_finite() {
            int_tech_mult.clamp(0.50, 2.50)
        } else {
            1.0
        };
        let lvl = caster_level as i32;
        let cd = kind.cooldown_s();
        self.cooldowns_s[kind.index()] = cd;

        let mut act = TechGadgetActivation {
            kind,
            slot: kind.slot(),
            cooldown_s: cd,
            aoe_radius_m: 0.0,
            damage: 0,
            poise_damage: 0.0,
            breaks_guard: false,
            knockback_m: 0.0,
            stun_duration_s: 0.0,
            enables_sneak_attack: false,
            target_move_speed_mult: 1.0,
            target_crit_vuln_bonus: 0.0,
            debuff_duration_s: 0.0,
            shield_absorb_hp: 0,
            shield_duration_s: 0.0,
            stat_bonus_str_dex_con: 0,
            tempo_bonus_mult: 0.0,
            heal_hp: 0,
            stim_duration_s: 0.0,
        };

        match kind {
            TechGadgetKind::ThermalDetonator => {
                act.aoe_radius_m = 5.0;
                act.damage = ((65 + lvl * 6) as f32 * mult).round() as i32;
                act.poise_damage = 140.0 * mult;
                act.breaks_guard = true;
                act.knockback_m = 2.8;
                act.stun_duration_s = 0.85;
            }
            TechGadgetKind::ConcussionGrenade => {
                act.aoe_radius_m = 4.5;
                act.damage = ((18 + lvl * 2) as f32 * mult).round() as i32;
                act.poise_damage = 38.0 * mult;
                act.stun_duration_s = 3.2 * (1.0 + (mult - 1.0) * 0.35);
                act.enables_sneak_attack = true;
            }
            TechGadgetKind::CryoBanGrenade => {
                act.aoe_radius_m = 4.2;
                act.damage = ((26 + lvl * 3) as f32 * mult).round() as i32;
                act.poise_damage = 28.0 * mult;
                act.target_move_speed_mult = 0.50;
                act.target_crit_vuln_bonus = 0.15;
                act.debuff_duration_s = 6.0 * (1.0 + (mult - 1.0) * 0.30);
            }
            TechGadgetKind::MandalorianEnergyShield => {
                let base_absorb = 120 + lvl * 4;
                let absorb = (base_absorb as f32 * mult).round() as i32;
                act.shield_absorb_hp = absorb;
                act.shield_duration_s = 16.0;
                self.shield_hp_remaining = absorb;
                self.shield_max_hp = absorb;
                self.shield_remaining_s = 16.0;
            }
            TechGadgetKind::HyperAdrenalStim => {
                let max_hp = caster_max_hp.max(0) as f32;
                let heal_scale = 1.0 + (mult - 1.0) * 0.25;
                let heal_hp = (max_hp * 0.30 * heal_scale).round() as i32;
                act.stat_bonus_str_dex_con = 4;
                act.tempo_bonus_mult = 0.18;
                act.heal_hp = heal_hp;
                act.stim_duration_s = 12.0;
                self.stim_remaining_s = 12.0;
                self.stim_stat_bonus = 4;
                self.stim_tempo_bonus = 0.18;
            }
        }

        Some(act)
    }

    /// Absorbs incoming energy/blaster damage through an active Mandalorian Energy Shield.
    /// Returns `(absorbed_hp, overflow_hp)`.
    pub fn absorb_energy_damage(&mut self, incoming_dmg: i32) -> (i32, i32) {
        if incoming_dmg <= 0 || self.shield_hp_remaining <= 0 || self.shield_remaining_s <= 0.0 {
            return (0, incoming_dmg.max(0));
        }
        let absorbed = incoming_dmg.min(self.shield_hp_remaining);
        self.shield_hp_remaining -= absorbed;
        if self.shield_hp_remaining <= 0 {
            self.shield_hp_remaining = 0;
            self.shield_remaining_s = 0.0;
        }
        (absorbed, incoming_dmg - absorbed)
    }

    /// Active STR/DEX/CON bonus (`+4` while Hyper-Adrenal Stim is active, `0` otherwise).
    #[inline]
    pub const fn active_stat_bonus(&self) -> i32 {
        if self.stim_remaining_s > 0.0 { self.stim_stat_bonus } else { 0 }
    }

    /// Active combat tempo multiplier (`1.18` while Hyper-Adrenal Stim is active, `1.0` otherwise).
    #[inline]
    pub fn active_tempo_mult(&self) -> f32 {
        if self.stim_remaining_s > 0.0 { 1.0 + self.stim_tempo_bonus } else { 1.0 }
    }

    /// True if a Mandalorian Energy Shield is actively absorbing damage.
    #[inline]
    pub fn is_shield_active(&self) -> bool {
        self.shield_hp_remaining > 0 && self.shield_remaining_s > 0.0
    }

    /// Advances all 5 gadget cooldowns and active shield/stim durations.
    pub fn tick(&mut self, dt: f32) {
        let dt = sanitize_dt(dt);
        for cd in &mut self.cooldowns_s {
            *cd = (*cd - dt).max(0.0);
        }
        if self.shield_remaining_s > 0.0 {
            self.shield_remaining_s = (self.shield_remaining_s - dt).max(0.0);
            if self.shield_remaining_s == 0.0 {
                self.shield_hp_remaining = 0;
            }
        }
        if self.stim_remaining_s > 0.0 {
            self.stim_remaining_s = (self.stim_remaining_s - dt).max(0.0);
            if self.stim_remaining_s == 0.0 {
                self.stim_stat_bonus = 0;
                self.stim_tempo_bonus = 0.0;
            }
        }
    }

    /// Clears all cooldowns and active buffs (e.g. arena restart).
    pub fn reset_all(&mut self) {
        *self = Self::new();
    }
}

// ============================================================================
// 3. Party Companion Combat Assist (Atton, Handmaiden & Generic Party Allies)
// ============================================================================

/// Combat AI role archetype for an active party companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompanionRole {
    /// Atton Rand: Scoundrel gunslinger maintaining a `5.5–9.0 m` flanking lane, sidestepping
    /// rushes (`< 3.8 m`), firing `RapidShot`/`SniperShot` bursts, and punishing stunned/downed
    /// targets with Scoundrel **Sneak Attack**!
    AttonGunslinger,
    /// Handmaiden (Brianna): Echani unarmed martial artist closing to `1.35 m` opposite the player
    /// (clear of the camera sightline), chaining `rk_jab -> rk_cross -> rk_roundhouse -> rk_knee`,
    /// and guarding/sidestepping telegraphed heavies!
    HandmaidenEchani,
    /// Generic Jedi party companion (e.g. Visas / Mira-Jedi): flanking lightsaber melee assist.
    JediGuardian,
    /// Generic Combat Droid party companion (e.g. HK-47 / T3-M4 / G0-T0): mid-long fire support.
    CombatDroid,
}

impl CompanionRole {
    /// Display name for HUD status / callouts.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::AttonGunslinger => "ATTON",
            Self::HandmaidenEchani => "HANDMAIDEN",
            Self::JediGuardian => "JEDI ALLY",
            Self::CombatDroid => "COMBAT DROID",
        }
    }
}

/// Jedi Master `Inspire Followers` scaling buff (`tier: 0..=5`) applied to companion tempo, crit, and damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InspireFollowersBuff {
    pub tier: u8,
    /// Attack & cooldown cadence multiplier (`1.0 + 0.06 * tier`).
    pub tempo_mult: f32,
    /// Additive critical hit chance bonus (`+0.04 * tier`).
    pub crit_chance_bonus: f32,
    /// Outgoing damage multiplier (`1.0 + 0.08 * tier`).
    pub dmg_mult: f32,
}

impl InspireFollowersBuff {
    /// Builds scaling modifiers for `inspire_tier` (`0..=5`, clamped above `5`).
    #[inline]
    pub fn from_tier(inspire_tier: u8) -> Self {
        let tier = inspire_tier.min(5);
        let t = tier as f32;
        Self {
            tier,
            tempo_mult: 1.0 + 0.06 * t,
            crit_chance_bonus: 0.04 * t,
            dmg_mult: 1.0 + 0.08 * t,
        }
    }
}

/// Lightweight per-enemy snapshot supplied to [`CompanionCombatBrain::update`] each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompanionEnemySnapshot {
    pub pos: Vec3,
    pub facing_rad: f32,
    pub hp: i32,
    pub max_hp: i32,
    pub alive: bool,
    /// True if enemy is actively hostile/aggroed.
    pub aggroed: bool,
    /// True if enemy is stunned (e.g. Concussion Grenade / Force Wave -> triggers Atton Sneak Attack!).
    pub stunned: bool,
    /// True if enemy is knocked down / guard-broken (triggers Atton Sneak Attack!).
    pub knocked_down: bool,
    /// True while enemy is telegraphing an unblockable/heavy strike (triggers Handmaiden guard/sidestep!).
    pub telegraphing_heavy: bool,
}

/// Shared party & encounter context supplied to [`CompanionCombatBrain::update`] each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompanionUpdateContext {
    pub player_pos: Vec3,
    pub player_facing_rad: f32,
    /// Player camera forward vector in XY (if zero-length, derived from `player_facing_rad`).
    pub camera_forward_xy: Vec3,
    /// Optional index of the enemy currently targeted by the player.
    pub player_target_idx: Option<usize>,
    /// True while dialogue/cutscene is open — companions hold fire when `true`.
    pub in_dialog: bool,
    /// True while an active combat encounter is underway — companions engage only when `!in_dialog && combat_active`.
    pub combat_active: bool,
    /// Jedi Master `Inspire Followers` rank (`0..=5`).
    pub inspire_tier: u8,
    /// Companion character level (scales base strike & blaster damage).
    pub companion_level: u8,
}

/// Concrete combat action emitted by [`CompanionCombatBrain::update`] for the runtime host to execute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompanionAction {
    /// Companion moves smoothly toward `target_pos` while facing `face_yaw_rad`.
    MoveTo {
        target_pos: Vec3,
        face_yaw_rad: f32,
        move_speed_mps: f32,
        strafing: bool,
    },
    /// Atton / CombatDroid fires a `RapidShot` or `SniperShot` bolt.
    FireBlaster {
        origin: Vec3,
        target_idx: usize,
        dmg: i32,
        is_crit: bool,
        is_sniper: bool,
    },
    /// Handmaiden / JediGuardian executes a melee combo strike with its authentic animation clip.
    MeleeStrike {
        target_idx: usize,
        clip: &'static str,
        dmg: i32,
        poise_dmg: f32,
        is_crit: bool,
    },
    /// Companion raises defensive guard against a telegraphed heavy strike.
    Guard {
        face_yaw_rad: f32,
        duration_s: f32,
    },
    /// Companion sidesteps laterally away from a rushing foe or telegraphed heavy.
    SidestepEvade {
        dest_pos: Vec3,
        face_yaw_rad: f32,
        clip: &'static str,
    },
}

/// Autonomous tactical combat brain driving a single active party companion (Atton, Handmaiden,
/// Jedi ally, or Combat Droid).
#[derive(Clone, Debug)]
pub struct CompanionCombatBrain {
    pub role: CompanionRole,
    pub pos: Vec3,
    pub facing_rad: f32,
    pub attack_cooldown_s: f32,
    pub evade_cooldown_s: f32,
    pub guard_remaining_s: f32,
    /// Current melee combo index (cycles [`ECHANI_COMBO_CLIPS`] for Handmaiden).
    pub combo_index: usize,
    /// Remaining queued bolts inside Atton's / Droid's active Rapid Shot burst.
    pub burst_shots_remaining: u8,
    pub burst_timer_s: f32,
    pub burst_target_idx: Option<usize>,
    /// Shot counter driving Atton's `RapidShot` vs `SniperShot` rhythm.
    pub volley_count: u32,
    /// Preferred lateral flank side (`+1.0` or `-1.0`).
    pub flank_sign: f32,
    /// Nonzero if the most recent shot fired by Atton triggered Scoundrel **Sneak Attack**!
    pub last_shot_sneak_bonus_dmg: i32,
    /// Deterministic PRNG state for reproducible critical rolls.
    rng_state: u64,
}

impl CompanionCombatBrain {
    /// Creates a new companion brain at `spawn_pos` for the given [`CompanionRole`].
    pub fn new(role: CompanionRole, spawn_pos: Vec3) -> Self {
        let (flank_sign, seed) = match role {
            CompanionRole::AttonGunslinger => (1.0, 0xA770_0E11_5EED_0001),
            CompanionRole::HandmaidenEchani => (-1.0, 0xB21A_0E22_5EED_0002),
            CompanionRole::JediGuardian => (1.0, 0x1ED1_0E33_5EED_0003),
            CompanionRole::CombatDroid => (-1.0, 0xD201_0E44_5EED_0004),
        };
        Self {
            role,
            pos: spawn_pos,
            facing_rad: 0.0,
            attack_cooldown_s: 0.0,
            evade_cooldown_s: 0.0,
            guard_remaining_s: 0.0,
            combo_index: 0,
            burst_shots_remaining: 0,
            burst_timer_s: 0.0,
            burst_target_idx: None,
            volley_count: 0,
            flank_sign,
            last_shot_sneak_bonus_dmg: 0,
            rng_state: seed,
        }
    }

    /// Overrides the internal deterministic PRNG seed (useful for deterministic playtests & unit tests).
    pub fn set_seed(&mut self, seed: u64) {
        self.rng_state = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
    }

    /// Synchronizes the brain's world position after the host clamps movement to the area walkmesh.
    #[inline]
    pub fn sync_position(&mut self, clamped_pos: Vec3) {
        self.pos = clamped_pos;
    }

    /// Resets transient cooldowns and burst queues (e.g. encounter reset).
    pub fn reset_combat_timers(&mut self) {
        self.attack_cooldown_s = 0.0;
        self.evade_cooldown_s = 0.0;
        self.guard_remaining_s = 0.0;
        self.combo_index = 0;
        self.burst_shots_remaining = 0;
        self.burst_timer_s = 0.0;
        self.burst_target_idx = None;
        self.last_shot_sneak_bonus_dmg = 0;
    }

    /// Advances the companion's AI for one frame (`dt` seconds) against live `enemies` and returns
    /// zero or more [`CompanionAction`] commands.
    ///
    /// Emits nothing whenever `ctx.in_dialog || !ctx.combat_active`.
    pub fn update(
        &mut self,
        dt: f32,
        ctx: &CompanionUpdateContext,
        enemies: &[CompanionEnemySnapshot],
    ) -> Vec<CompanionAction> {
        let dt = sanitize_dt(dt);
        let inspire = InspireFollowersBuff::from_tier(ctx.inspire_tier);

        // Always decay cooldown timers smoothly.
        self.attack_cooldown_s = (self.attack_cooldown_s - dt * inspire.tempo_mult).max(0.0);
        self.evade_cooldown_s = (self.evade_cooldown_s - dt).max(0.0);
        self.guard_remaining_s = (self.guard_remaining_s - dt).max(0.0);

        if ctx.in_dialog || !ctx.combat_active {
            self.burst_shots_remaining = 0;
            self.burst_target_idx = None;
            return Vec::new();
        }

        let Some(target_idx) = self.pick_target(ctx, enemies) else {
            self.burst_shots_remaining = 0;
            self.burst_target_idx = None;
            return Vec::new();
        };

        match self.role {
            CompanionRole::AttonGunslinger => {
                self.update_ranged_gunslinger(dt, ctx, enemies, target_idx, inspire, true)
            }
            CompanionRole::CombatDroid => {
                self.update_ranged_gunslinger(dt, ctx, enemies, target_idx, inspire, false)
            }
            CompanionRole::HandmaidenEchani => {
                self.update_handmaiden_echani(dt, ctx, enemies[target_idx], target_idx, inspire)
            }
            CompanionRole::JediGuardian => {
                self.update_jedi_guardian(dt, ctx, enemies[target_idx], target_idx, inspire)
            }
        }
    }

    fn pick_target(
        &self,
        ctx: &CompanionUpdateContext,
        enemies: &[CompanionEnemySnapshot],
    ) -> Option<usize> {
        // Atton strongly prioritizes stunned / knocked-down enemies for immediate Sneak Attack burst!
        if self.role == CompanionRole::AttonGunslinger {
            let mut best_sneak: Option<(usize, f32)> = None;
            for (idx, e) in enemies.iter().enumerate() {
                if !e.alive || !e.aggroed || (!e.stunned && !e.knocked_down) {
                    continue;
                }
                let d2 = horizontal_dist_sq(self.pos, e.pos);
                if d2 <= 16.0 * 16.0 && best_sneak.is_none_or(|(_, best_d2)| d2 < best_d2) {
                    best_sneak = Some((idx, d2));
                }
            }
            if let Some((idx, _)) = best_sneak {
                return Some(idx);
            }
        }

        // Handmaiden prioritizes flanking opposite the player's locked target when available.
        if self.role == CompanionRole::HandmaidenEchani
            && let Some(pt_idx) = ctx.player_target_idx
            && let Some(e) = enemies.get(pt_idx)
            && e.alive
            && e.aggroed
        {
            return Some(pt_idx);
        }

        // Fallback: closest alive aggroed enemy.
        let mut best: Option<(usize, f32)> = None;
        for (idx, e) in enemies.iter().enumerate() {
            if !e.alive || !e.aggroed {
                continue;
            }
            let d2 = horizontal_dist_sq(self.pos, e.pos);
            if best.is_none_or(|(_, best_d2)| d2 < best_d2) {
                best = Some((idx, d2));
            }
        }
        best.map(|(idx, _)| idx)
    }

    fn update_ranged_gunslinger(
        &mut self,
        dt: f32,
        ctx: &CompanionUpdateContext,
        enemies: &[CompanionEnemySnapshot],
        target_idx: usize,
        inspire: InspireFollowersBuff,
        is_atton: bool,
    ) -> Vec<CompanionAction> {
        let mut actions = Vec::new();
        let target = enemies[target_idx];

        let (lane_min, lane_max, lane_ideal, rush_dist) = if is_atton {
            (ATTON_LANE_MIN_M, ATTON_LANE_MAX_M, ATTON_LANE_IDEAL_M, ATTON_RUSH_EVADE_M)
        } else {
            (6.5, 10.5, 8.2, 4.0)
        };

        let to_target = Vec3::new(target.pos.x - self.pos.x, target.pos.y - self.pos.y, 0.0);
        let dist = to_target.length();
        let dir_to_target = if dist > 1e-4 { to_target / dist } else { Vec3::X };
        let face_yaw = dir_to_target.y.atan2(dir_to_target.x);
        self.facing_rad = face_yaw;

        // Lateral tangent perpendicular to line-of-fire for flanking & rush evasion.
        let lateral = Vec3::new(-dir_to_target.y, dir_to_target.x, 0.0) * self.flank_sign;

        // 1. Movement / Positioning: step laterally when rushed (< 3.8 m), otherwise hold 5.5–9.0 m lane!
        if dist < rush_dist {
            let retreat_dir = (lateral * 0.78 - dir_to_target * 0.62).normalize_or_zero();
            let step_dir = if retreat_dir.length_squared() > 1e-4 { retreat_dir } else { -Vec3::X };
            let dest_pos = Vec3::new(
                self.pos.x + step_dir.x * 2.2,
                self.pos.y + step_dir.y * 2.2,
                self.pos.z,
            );
            let move_speed = 5.6;
            self.advance_toward(dest_pos, move_speed * dt);
            if self.evade_cooldown_s <= 0.0 {
                // `lateral = (-dir.y, dir.x)` points LEFT when `flank_sign >= 0`, RIGHT when `< 0`.
                let evade_clip = if self.flank_sign >= 0.0 { "rk_evade_l" } else { "rk_evade_r" };
                self.evade_cooldown_s = 1.5;
                self.flank_sign = -self.flank_sign;
                actions.push(CompanionAction::SidestepEvade {
                    dest_pos,
                    face_yaw_rad: face_yaw,
                    clip: evade_clip,
                });
            } else {
                actions.push(CompanionAction::MoveTo {
                    target_pos: dest_pos,
                    face_yaw_rad: face_yaw,
                    move_speed_mps: move_speed,
                    strafing: true,
                });
            }
        } else {
            // Compute desired flanking lane anchor offset ~35° off the player-to-enemy vector.
            let desired_slot = compute_ranged_flank_slot(
                ctx.player_pos,
                target.pos,
                lane_ideal,
                self.flank_sign,
                self.pos.z,
            );
            if dist < lane_min {
                let back_dir = (lateral * 0.45 - dir_to_target * 0.89).normalize_or_zero();
                let target_pos = Vec3::new(
                    self.pos.x + back_dir.x * (lane_ideal - dist).max(1.0),
                    self.pos.y + back_dir.y * (lane_ideal - dist).max(1.0),
                    self.pos.z,
                );
                let speed = 4.4;
                self.advance_toward(target_pos, speed * dt);
                actions.push(CompanionAction::MoveTo {
                    target_pos,
                    face_yaw_rad: face_yaw,
                    move_speed_mps: speed,
                    strafing: true,
                });
            } else if dist > lane_max {
                let speed = 5.0;
                self.advance_toward(desired_slot, speed * dt);
                actions.push(CompanionAction::MoveTo {
                    target_pos: desired_slot,
                    face_yaw_rad: face_yaw,
                    move_speed_mps: speed,
                    strafing: false,
                });
            } else {
                // Inside 5.5..=9.0 m lane: hold crisp flanking orbit smoothly without drifting out of band!
                let slot_gap = horizontal_dist(self.pos, desired_slot);
                if slot_gap > 0.65 {
                    let speed = 2.6;
                    self.advance_toward(desired_slot, speed * dt);
                    // Clamp distance gently inside [lane_min, lane_max] when orbiting.
                    let post_to_t = Vec3::new(target.pos.x - self.pos.x, target.pos.y - self.pos.y, 0.0);
                    let post_d = post_to_t.length();
                    if post_d > 1e-4 && (post_d < lane_min || post_d > lane_max) {
                        let clamped_d = post_d.clamp(lane_min, lane_max);
                        let away = -post_to_t / post_d;
                        self.pos.x = target.pos.x + away.x * clamped_d;
                        self.pos.y = target.pos.y + away.y * clamped_d;
                    }
                    actions.push(CompanionAction::MoveTo {
                        target_pos: desired_slot,
                        face_yaw_rad: face_yaw,
                        move_speed_mps: speed,
                        strafing: true,
                    });
                }
            }
        }

        // 2. Active Rapid Shot follow-up burst pumping (controlled 2-bolt cadence, no Sneak Attack double-dip).
        if self.burst_shots_remaining > 0 {
            self.burst_timer_s -= dt * inspire.tempo_mult;
            if self.burst_timer_s <= 0.0 {
                let burst_idx = self
                    .burst_target_idx
                    .filter(|&i| enemies.get(i).is_some_and(|e| e.alive && e.aggroed))
                    .unwrap_or(target_idx);
                let bolt = self.build_companion_blaster_shot(
                    burst_idx,
                    enemies[burst_idx],
                    ctx.companion_level,
                    inspire,
                    is_atton,
                    false,
                    false,
                );
                actions.push(bolt);
                self.burst_shots_remaining -= 1;
                if self.burst_shots_remaining > 0 {
                    self.burst_timer_s = 0.18;
                } else {
                    self.burst_target_idx = None;
                }
            }
            return actions;
        }

        // 3. Initiate new Rapid Shot burst or Sniper Shot when cooldown is ready.
        if self.attack_cooldown_s <= 0.0 && dist <= 14.0 {
            let sniper_period = if is_atton { 3 } else { 4 };
            let is_sniper = (self.volley_count % sniper_period == sniper_period - 1) && dist >= 4.5;
            self.volley_count = self.volley_count.wrapping_add(1);

            let shot = self.build_companion_blaster_shot(
                target_idx,
                target,
                ctx.companion_level,
                inspire,
                is_atton,
                is_sniper,
                true,
            );
            actions.push(shot);

            if is_sniper {
                self.attack_cooldown_s = 2.30;
                self.burst_shots_remaining = 0;
                self.burst_target_idx = None;
            } else {
                // Queue 1 follow-up Rapid Shot bolt (measured 2-bolt tactical burst instead of 3-bolt hose).
                self.attack_cooldown_s = 1.85;
                self.burst_shots_remaining = 1;
                self.burst_timer_s = 0.18;
                self.burst_target_idx = Some(target_idx);
            }
        }

        actions
    }

    #[allow(clippy::too_many_arguments)]
    fn build_companion_blaster_shot(
        &mut self,
        target_idx: usize,
        target: CompanionEnemySnapshot,
        companion_level: u8,
        inspire: InspireFollowersBuff,
        is_atton: bool,
        is_sniper: bool,
        allow_sneak: bool,
    ) -> CompanionAction {
        let lvl = companion_level.max(1) as i32;
        let base_dmg = if is_sniper {
            14 + lvl
        } else {
            7 + (lvl / 2)
        };

        // Atton applies Scoundrel Sneak Attack once per volley (opening/sniper bolt) whenever the
        // target is stunned, knocked down, or flanked — rewarding tactical setup without shredding rooms!
        let sneak_bonus = if is_atton && allow_sneak {
            let flank = is_blaster_flank_angle(self.pos, target.pos, target.facing_rad);
            if is_sneak_attack_eligible(target.stunned, target.knocked_down, flank) {
                let sneak_tier = (1 + (companion_level / 3)).clamp(1, 6);
                let die_roll = 2; // balanced real-time Scoundrel bonus per tier
                sneak_attack_bonus_damage(sneak_tier, die_roll)
            } else {
                0
            }
        } else {
            0
        };
        if allow_sneak {
            self.last_shot_sneak_bonus_dmg = sneak_bonus;
        }

        let base_crit = if is_sniper { 0.24 } else { 0.10 };
        let crit_chance = (base_crit + inspire.crit_chance_bonus).clamp(0.05, 0.90);
        let is_crit = self.next_unit_f32() < crit_chance;
        let crit_mult = if is_crit { if is_sniper { 1.75 } else { 1.50 } } else { 1.0 };

        let dmg = (((base_dmg + sneak_bonus) as f32) * inspire.dmg_mult * crit_mult).round() as i32;

        let fwd = Vec3::new(self.facing_rad.cos(), self.facing_rad.sin(), 0.0);
        let origin = Vec3::new(
            self.pos.x + fwd.x * 0.42,
            self.pos.y + fwd.y * 0.42,
            self.pos.z + 1.28,
        );

        CompanionAction::FireBlaster {
            origin,
            target_idx,
            dmg: dmg.max(1),
            is_crit,
            is_sniper,
        }
    }

    fn update_handmaiden_echani(
        &mut self,
        dt: f32,
        ctx: &CompanionUpdateContext,
        target: CompanionEnemySnapshot,
        target_idx: usize,
        inspire: InspireFollowersBuff,
    ) -> Vec<CompanionAction> {
        let mut actions = Vec::new();
        let to_target = Vec3::new(target.pos.x - self.pos.x, target.pos.y - self.pos.y, 0.0);
        let dist_to_target = to_target.length();
        let dir_to_target = if dist_to_target > 1e-4 { to_target / dist_to_target } else { Vec3::X };
        let face_yaw = dir_to_target.y.atan2(dir_to_target.x);
        self.facing_rad = face_yaw;

        // 1. Defensive Echani reaction: sidestep or guard telegraphed heavy strikes!
        if target.telegraphing_heavy && dist_to_target <= 3.0 {
            if self.evade_cooldown_s <= 0.0 {
                let tangent = Vec3::new(-dir_to_target.y, dir_to_target.x, 0.0) * self.flank_sign;
                let dest_pos = Vec3::new(
                    self.pos.x + tangent.x * 1.45,
                    self.pos.y + tangent.y * 1.45,
                    self.pos.z,
                );
                self.advance_toward(dest_pos, 6.2 * dt);
                let evade_clip = if self.flank_sign >= 0.0 { "rk_evade_l" } else { "rk_evade_r" };
                self.evade_cooldown_s = 1.45;
                self.flank_sign = -self.flank_sign;
                actions.push(CompanionAction::SidestepEvade {
                    dest_pos,
                    face_yaw_rad: face_yaw,
                    clip: evade_clip,
                });
            } else {
                let guard_dur = 0.55;
                self.guard_remaining_s = self.guard_remaining_s.max(guard_dur);
                actions.push(CompanionAction::Guard {
                    face_yaw_rad: face_yaw,
                    duration_s: guard_dur,
                });
            }
            return actions;
        }

        // 2. Opposite-flank slot at 1.35 m behind target relative to player/camera sightline.
        let flank_slot = compute_opposite_flank_slot(
            ctx.player_pos,
            ctx.player_facing_rad,
            ctx.camera_forward_xy,
            target.pos,
            HANDMAIDEN_MELEE_DIST_M,
            self.flank_sign,
            self.pos.z,
        );
        let slot_gap = horizontal_dist(self.pos, flank_slot);

        if dist_to_target > HANDMAIDEN_STRIKE_REACH_M {
            let move_speed = 5.4 * (1.0 + 0.03 * inspire.tier as f32);
            self.advance_toward(flank_slot, move_speed * dt);
            actions.push(CompanionAction::MoveTo {
                target_pos: flank_slot,
                face_yaw_rad: face_yaw,
                move_speed_mps: move_speed,
                strafing: false,
            });
            return actions;
        }

        // Subtle opposite-flank positioning adjustment while already inside strike range.
        if slot_gap > 0.45 {
            let strafe_speed = 3.2;
            self.advance_toward(flank_slot, strafe_speed * dt);
            actions.push(CompanionAction::MoveTo {
                target_pos: flank_slot,
                face_yaw_rad: face_yaw,
                move_speed_mps: strafe_speed,
                strafing: true,
            });
        }

        // 3. Cycle authentic Echani unarmed clips: rk_jab -> rk_cross -> rk_roundhouse -> rk_knee!
        if self.attack_cooldown_s <= 0.0 {
            let step = self.combo_index % ECHANI_COMBO_CLIPS.len();
            let clip = ECHANI_COMBO_CLIPS[step];
            self.combo_index = (step + 1) % ECHANI_COMBO_CLIPS.len();

            let (step_mult, base_poise, base_cd) = match step {
                0 => (0.90f32, 10.0f32, 0.95f32), // rk_jab
                1 => (1.02f32, 13.0f32, 1.05f32), // rk_cross
                2 => (1.16f32, 18.0f32, 1.25f32), // rk_roundhouse
                _ => (1.28f32, 22.0f32, 1.50f32), // rk_knee
            };

            let lvl = ctx.companion_level.max(1) as f32;
            let raw_dmg = (9.0 + lvl * 0.75) * step_mult;
            let crit_chance = (0.12 + inspire.crit_chance_bonus).clamp(0.05, 0.90);
            let is_crit = self.next_unit_f32() < crit_chance;
            let crit_mult = if is_crit { 1.55 } else { 1.0 };

            let dmg = (raw_dmg * inspire.dmg_mult * crit_mult).round() as i32;
            let poise_dmg = base_poise * (1.0 + 0.04 * inspire.tier as f32);

            self.attack_cooldown_s = base_cd;
            actions.push(CompanionAction::MeleeStrike {
                target_idx,
                clip,
                dmg: dmg.max(1),
                poise_dmg,
                is_crit,
            });
        }

        actions
    }

    fn update_jedi_guardian(
        &mut self,
        dt: f32,
        ctx: &CompanionUpdateContext,
        target: CompanionEnemySnapshot,
        target_idx: usize,
        inspire: InspireFollowersBuff,
    ) -> Vec<CompanionAction> {
        let mut actions = Vec::new();
        let to_target = Vec3::new(target.pos.x - self.pos.x, target.pos.y - self.pos.y, 0.0);
        let dist_to_target = to_target.length();
        let dir_to_target = if dist_to_target > 1e-4 { to_target / dist_to_target } else { Vec3::X };
        let face_yaw = dir_to_target.y.atan2(dir_to_target.x);
        self.facing_rad = face_yaw;

        if target.telegraphing_heavy && dist_to_target <= 3.0 {
            let guard_dur = 0.60;
            self.guard_remaining_s = self.guard_remaining_s.max(guard_dur);
            actions.push(CompanionAction::Guard {
                face_yaw_rad: face_yaw,
                duration_s: guard_dur,
            });
            return actions;
        }

        let flank_slot = compute_opposite_flank_slot(
            ctx.player_pos,
            ctx.player_facing_rad,
            ctx.camera_forward_xy,
            target.pos,
            1.65,
            self.flank_sign,
            self.pos.z,
        );

        if dist_to_target > 2.05 {
            let speed = 5.2;
            self.advance_toward(flank_slot, speed * dt);
            actions.push(CompanionAction::MoveTo {
                target_pos: flank_slot,
                face_yaw_rad: face_yaw,
                move_speed_mps: speed,
                strafing: false,
            });
            return actions;
        }

        if self.attack_cooldown_s <= 0.0 {
            let step = self.combo_index % JEDI_COMPANION_CLIPS.len();
            let clip = JEDI_COMPANION_CLIPS[step];
            self.combo_index = (step + 1) % JEDI_COMPANION_CLIPS.len();

            let (step_mult, base_poise, base_cd) = match step {
                0 => (0.95f32, 12.0f32, 1.10f32),
                1 => (1.08f32, 15.0f32, 1.25f32),
                _ => (1.24f32, 22.0f32, 1.55f32),
            };
            let lvl = ctx.companion_level.max(1) as f32;
            let raw_dmg = (10.0 + lvl * 0.85) * step_mult;
            let crit_chance = (0.10 + inspire.crit_chance_bonus).clamp(0.05, 0.90);
            let is_crit = self.next_unit_f32() < crit_chance;
            let dmg = (raw_dmg * inspire.dmg_mult * if is_crit { 1.55 } else { 1.0 }).round() as i32;

            self.attack_cooldown_s = base_cd;
            actions.push(CompanionAction::MeleeStrike {
                target_idx,
                clip,
                dmg: dmg.max(1),
                poise_dmg: base_poise,
                is_crit,
            });
        }

        actions
    }

    fn advance_toward(&mut self, dest: Vec3, max_step: f32) {
        if max_step <= 0.0 {
            return;
        }
        let delta = Vec3::new(dest.x - self.pos.x, dest.y - self.pos.y, 0.0);
        let dist = delta.length();
        if dist <= 1e-5 {
            return;
        }
        let step = dist.min(max_step);
        self.pos.x += (delta.x / dist) * step;
        self.pos.y += (delta.y / dist) * step;
    }

    /// Deterministic xorshift64* returning `[0.0, 1.0)`.
    fn next_unit_f32(&mut self) -> f32 {
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        let out = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((out >> 40) as f32) / ((1u32 << 24) as f32)
    }
}

// ============================================================================
// Pure Geometry Helpers
// ============================================================================

#[inline]
fn sanitize_dt(dt: f32) -> f32 {
    if dt.is_finite() && dt > 0.0 { dt } else { 0.0 }
}

#[inline]
fn horizontal_dist_sq(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

#[inline]
fn horizontal_dist(a: Vec3, b: Vec3) -> f32 {
    horizontal_dist_sq(a, b).sqrt()
}

/// Computes a ranged flanking lane anchor at `ideal_dist` from `target_pos`, angled ~35° off the
/// `target -> player` line to establish clean crossfire without bunching on the player.
fn compute_ranged_flank_slot(
    player_pos: Vec3,
    target_pos: Vec3,
    ideal_dist: f32,
    flank_sign: f32,
    z: f32,
) -> Vec3 {
    let to_player = Vec3::new(player_pos.x - target_pos.x, player_pos.y - target_pos.y, 0.0);
    let base_dir = if to_player.length_squared() > 1e-4 {
        to_player.normalize()
    } else {
        Vec3::X
    };
    let angle = 0.61 * flank_sign; // ~35 degrees lateral offset
    let (sin_a, cos_a) = angle.sin_cos();
    let dir = Vec3::new(
        base_dir.x * cos_a - base_dir.y * sin_a,
        base_dir.x * sin_a + base_dir.y * cos_a,
        0.0,
    );
    Vec3::new(
        target_pos.x + dir.x * ideal_dist,
        target_pos.y + dir.y * ideal_dist,
        z,
    )
}

/// Computes Handmaiden's opposite-flank melee position at `melee_dist` (`1.35 m`) on the far side
/// of `target_pos` relative to the player & camera sightline so she never clutters the camera view.
fn compute_opposite_flank_slot(
    player_pos: Vec3,
    player_facing_rad: f32,
    camera_forward_xy: Vec3,
    target_pos: Vec3,
    melee_dist: f32,
    flank_sign: f32,
    z: f32,
) -> Vec3 {
    let p2t = Vec3::new(target_pos.x - player_pos.x, target_pos.y - player_pos.y, 0.0);
    let cam_xy = Vec3::new(camera_forward_xy.x, camera_forward_xy.y, 0.0);
    let axis = if p2t.length_squared() > 1e-4 {
        p2t.normalize()
    } else if cam_xy.length_squared() > 1e-4 {
        cam_xy.normalize()
    } else {
        Vec3::new(player_facing_rad.cos(), player_facing_rad.sin(), 0.0)
    };

    // Slight 22° lateral offset on the far side of the enemy keeps her off the exact camera center ray.
    let angle = 0.38 * flank_sign;
    let (sin_a, cos_a) = angle.sin_cos();
    let opposite_dir = Vec3::new(
        axis.x * cos_a - axis.y * sin_a,
        axis.x * sin_a + axis.y * cos_a,
        0.0,
    );
    Vec3::new(
        target_pos.x + opposite_dir.x * melee_dist,
        target_pos.y + opposite_dir.y * melee_dist,
        z,
    )
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dual_pistols_alternate_muzzle_hands_across_snap_and_rapid_burst() {
        let mut st = BlasterCombatState::new(BlasterMode::DualPistols);

        // Snap shots alternate Right -> Left -> Right.
        let s1 = st.fire_light(0.0, 0, 7.0, false, 0).expect("first snap shot");
        assert_eq!(s1.kind, BlasterShotKind::SnapShot);
        assert_eq!(s1.muzzle_hand, HandSide::Right);

        let _ = st.tick(0.5);
        let s2 = st.fire_light(0.5, 0, 7.0, false, 0).expect("second snap shot");
        assert_eq!(s2.muzzle_hand, HandSide::Left);

        // Rapid Shot II (3-bolt burst) starts Right, then pumps Left -> Right on 0.095 s beats.
        let _ = st.tick(0.5);
        let b1 = st.fire_light(1.0, 2, 7.0, false, 0).expect("burst bolt 1");
        assert_eq!(b1.kind, BlasterShotKind::RapidShotBurst);
        assert_eq!(b1.muzzle_hand, HandSide::Right);
        assert_eq!(b1.burst_index, 1);
        assert_eq!(b1.burst_total, 3);
        assert!((b1.dmg_mult - 0.74).abs() < 1e-4);
        assert!(b1.suppressive_slow > 0.20);
        assert_eq!(st.pending_burst_len(), 2);

        // Half-beat tick emits nothing yet.
        assert!(st.tick(0.05).is_empty());

        // Reaching 0.095 s emits bolt 2 (Left muzzle).
        let beat2 = st.tick(0.05);
        assert_eq!(beat2.len(), 1);
        assert_eq!(beat2[0].burst_index, 2);
        assert_eq!(beat2[0].muzzle_hand, HandSide::Left);

        // Next 0.095 s emits bolt 3 (Right muzzle).
        let beat3 = st.tick(0.10);
        assert_eq!(beat3.len(), 1);
        assert_eq!(beat3[0].burst_index, 3);
        assert_eq!(beat3[0].muzzle_hand, HandSide::Right);
        assert_eq!(st.pending_burst_len(), 0);
    }

    #[test]
    fn rapid_shot_tiers_and_master_speed_scale_burst_cadence() {
        let mut st = BlasterCombatState::new(BlasterMode::SinglePistol);

        // Tier I without Force Speed -> 2 bolts, 0.68x dmg_mult.
        let t1 = st.fire_light(0.0, 1, 8.0, false, 0).expect("tier 1");
        assert_eq!(t1.burst_total, 2);
        assert!((t1.dmg_mult - 0.68).abs() < 1e-4);

        // Master Speed (tier 3) + Rapid Shot III -> 3 + 2 = 5 bolts at 0.80x dmg_mult, tighter cadence!
        st.reset();
        let t3_ms = st.fire_light(1.0, 3, 8.0, false, 3).expect("tier 3 + master speed");
        assert_eq!(t3_ms.burst_total, 5);
        assert!((t3_ms.dmg_mult - 0.80).abs() < 1e-4);
        assert_eq!(st.pending_burst_len(), 4);

        // Under Master Speed (1.30x tempo), interval is ~0.073 s -> 4 follow-up bolts finish in 0.31 s.
        let pumped = st.tick(0.31);
        assert_eq!(pumped.len(), 4);
        assert_eq!(st.pending_burst_len(), 0);
    }

    #[test]
    fn close_combat_gun_kata_triggers_below_2_2m_with_vault_back_and_zero_feat_penalty() {
        let mut st = BlasterCombatState::new(BlasterMode::SinglePistol);

        let kata = st
            .fire_heavy(0.0, 3, 3, 1.85, true, false)
            .expect("close range gun-kata");
        assert_eq!(kata.kind, BlasterShotKind::CloseCombatGunKata);
        assert!((kata.poise_dmg_mult - 1.35).abs() < 1e-4);
        assert!((kata.stagger_s - 1.1).abs() < 1e-4);
        assert!((kata.shooter_vault_back_m - 1.6).abs() < 1e-4);
        assert_eq!(kata.close_range_penalty, 0);

        // Without Close Combat feat, light shots inside < 2.2 m carry a close-range penalty;
        // with the feat, zero penalty!
        st.reset();
        let no_feat_light = st.fire_light(1.0, 0, 1.5, false, 0).expect("no feat close shot");
        assert!(no_feat_light.close_range_penalty < 0);

        st.reset();
        let feat_light = st.fire_light(2.0, 0, 1.5, true, 0).expect("feat close shot");
        assert_eq!(feat_light.close_range_penalty, 0);
    }

    #[test]
    fn power_blast_and_sniper_shot_charge_lock_and_step3_combo() {
        let mut st = BlasterCombatState::new(BlasterMode::BlasterRifle);

        // Tap Y at mid/long range -> Power Blast III (+12 flat dmg, +1 crit mult, 1.65x poise shatter).
        let pb = st.fire_heavy(0.0, 3, 3, 7.5, false, false).expect("power blast III");
        assert_eq!(pb.kind, BlasterShotKind::PowerBlast);
        assert_eq!(pb.flat_dmg_bonus, 12);
        assert_eq!(pb.crit_dmg_mult_bonus, 1);
        assert!((pb.poise_dmg_mult - 1.65).abs() < 1e-4);
        assert!(pb.knockback_m > 1.0);
        assert!(pb.chips_guard_on_graze);

        // Verify Power Blast tiers I and II flat damage bonuses (+3 / +7).
        st.reset();
        assert_eq!(st.fire_heavy(1.0, 1, 1, 7.5, false, false).unwrap().flat_dmg_bonus, 3);
        st.reset();
        assert_eq!(st.fire_heavy(2.0, 2, 1, 7.5, false, false).unwrap().flat_dmg_bonus, 7);

        // Hold Y >= 0.35 s -> Sniper Shot III (48 m/s, x4 threat, +20% Headshot crit, knockdown on crit).
        st.reset();
        assert!(!st.update_sniper_hold(true, 0.20));
        assert!(st.update_sniper_hold(true, 0.18)); // 0.38 s >= 0.35 s
        let snipe = st.fire_heavy(3.0, 2, 3, 9.0, false, false).expect("charged sniper shot");
        assert_eq!(snipe.kind, BlasterShotKind::SniperShot);
        assert!((snipe.bolt_speed_mps - 48.0).abs() < 1e-4);
        assert_eq!(snipe.crit_threat_mult, 4);
        assert!((snipe.crit_chance_bonus - 0.20).abs() < 1e-4);
        assert!(snipe.knockdown_on_crit);
        assert!(snipe.laser_lock_glint);

        // Step-3 Gun-Fu combo (X -> X -> Y) triggers Sniper Shot automatically without holding Y!
        st.reset();
        assert!(st.fire_light(4.0, 0, 7.0, false, 0).is_some());
        let _ = st.tick(0.65);
        assert!(st.fire_light(4.65, 0, 7.0, false, 0).is_some());
        let _ = st.tick(0.65);
        assert_eq!(st.combo_step, 2);
        let step3 = st.fire_heavy(5.30, 1, 2, 7.0, false, false).expect("step-3 sniper");
        assert_eq!(step3.kind, BlasterShotKind::SniperShot);
        assert_eq!(step3.crit_threat_mult, 3);
    }

    #[test]
    fn gunslinger_roll_arms_quick_draw_resets_heat_and_grants_instant_shot() {
        let mut st = BlasterCombatState::new(BlasterMode::DualPistols);

        let _ = st.fire_light(0.0, 3, 6.0, false, 0).expect("initial burst");
        assert!(st.shot_cooldown_s > 0.0);
        let heat_before = st.suppressive_pin_heat;
        assert!(heat_before > 0.0);
        // Locked out by cooldown before rolling.
        assert!(st.fire_light(0.05, 0, 6.0, false, 0).is_none());

        // Gunslinger roll arms Quick-Draw (1.5 s, +12% crit, 2.5 s internal CD), cools heat by -0.38,
        // and permits instant firing!
        st.on_gunslinger_roll();
        assert!((st.quick_draw_s - 1.5).abs() < 1e-4);
        assert!(st.suppressive_pin_heat < heat_before);
        assert!((st.quick_draw_cooldown_s - QUICK_DRAW_INTERNAL_CD_S).abs() < 1e-4);

        let qd_shot = st.fire_light(0.1, 0, 6.0, false, 0).expect("instant quick-draw shot");
        assert!(qd_shot.quick_draw_empowered);
        assert!((qd_shot.crit_chance_bonus - QUICK_DRAW_CRIT_BONUS).abs() < 1e-4);
        assert_eq!(st.quick_draw_s, 0.0); // Consumed!

        // Immediate roll-spam while Quick-Draw internal CD (2.5 s) is active must NOT re-arm Quick-Draw!
        st.on_gunslinger_roll();
        assert_eq!(st.quick_draw_s, 0.0, "Quick-Draw internal 2.5 s cooldown must prevent roll-spam!");
    }

    #[test]
    fn enemy_blaster_deflect_counterplay_rewards_flanks_openings_and_precise_shot_v() {
        let base_sith = BlasterDeflectInput {
            target_has_lightsaber: true,
            target_attacking: false,
            target_casting_force: false,
            target_stunned_or_staggered: false,
            target_guard_broken: false,
            is_flank: false,
            enemy_deflect_score: 16,
            precise_shot_tier: 0,
            shot_kind: BlasterShotKind::SnapShot,
            attacker_roll_d20: 1, // worst possible roll!
        };

        // Non-lightsaber target NEVER deflects.
        let mut non_jedi = base_sith;
        non_jedi.target_has_lightsaber = false;
        assert_eq!(resolve_enemy_blaster_deflect(&non_jedi), BlasterDeflectOutcome::CleanHit);

        // Attacking, Force-casting, stunned, guard-broken, or flanked Sith NEVER deflect even on roll 1!
        let mut attacking = base_sith;
        attacking.target_attacking = true;
        assert_eq!(resolve_enemy_blaster_deflect(&attacking), BlasterDeflectOutcome::CleanHit);

        let mut casting = base_sith;
        casting.target_casting_force = true;
        assert_eq!(resolve_enemy_blaster_deflect(&casting), BlasterDeflectOutcome::CleanHit);

        let mut stunned = base_sith;
        stunned.target_stunned_or_staggered = true;
        assert_eq!(resolve_enemy_blaster_deflect(&stunned), BlasterDeflectOutcome::CleanHit);

        let mut guard_broken = base_sith;
        guard_broken.target_guard_broken = true;
        assert_eq!(resolve_enemy_blaster_deflect(&guard_broken), BlasterDeflectOutcome::CleanHit);

        let mut flanked = base_sith;
        flanked.is_flank = true;
        assert_eq!(resolve_enemy_blaster_deflect(&flanked), BlasterDeflectOutcome::CleanHit);

        // Stationary guarded Sith Lord (score 16) reflects a blind SnapShot with Precise Shot 0 on roll 5.
        let mut guarded = base_sith;
        guarded.attacker_roll_d20 = 5;
        assert_eq!(resolve_enemy_blaster_deflect(&guarded), BlasterDeflectOutcome::Reflected);

        // Precise Shot V (-10) drops effective deflect from 16 -> 6: punches cleanly through on rolls 6..=20 (75%!)
        // and NEVER reflects on rolls 1..=5 (all become GrazedDeflect)!
        let mut precise_v = base_sith;
        precise_v.precise_shot_tier = 5;
        let mut clean_hits = 0;
        let mut reflects = 0;
        for roll in 1..=20 {
            precise_v.attacker_roll_d20 = roll;
            match resolve_enemy_blaster_deflect(&precise_v) {
                BlasterDeflectOutcome::CleanHit => clean_hits += 1,
                BlasterDeflectOutcome::GrazedDeflect { dmg_mult, .. } => {
                    assert!((dmg_mult - GRAZED_DEFLECT_DMG_MULT).abs() < 1e-4);
                }
                BlasterDeflectOutcome::Reflected => reflects += 1,
            }
        }
        assert_eq!(reflects, 0);
        assert_eq!(clean_hits, 15);

        // PowerBlast on GrazedDeflect ALWAYS cracks enemy guard (25% grazed damage)!
        let mut pb_graze = base_sith;
        pb_graze.shot_kind = BlasterShotKind::PowerBlast; // 16 - 3 = 13 -> graze floor 8..=12
        pb_graze.attacker_roll_d20 = 10;
        assert_eq!(
            resolve_enemy_blaster_deflect(&pb_graze),
            BlasterDeflectOutcome::GrazedDeflect {
                dmg_mult: GRAZED_DEFLECT_DMG_MULT,
                guard_cracked: true,
            }
        );

        // Precise Shot V (-10) + Sniper Shot (-5) against a score-15 Sith Lord -> 100% CleanHit!
        let mut snipe_pierce = base_sith;
        snipe_pierce.enemy_deflect_score = 15;
        snipe_pierce.precise_shot_tier = 5;
        snipe_pierce.shot_kind = BlasterShotKind::SniperShot;
        snipe_pierce.attacker_roll_d20 = 1;
        assert_eq!(resolve_enemy_blaster_deflect(&snipe_pierce), BlasterDeflectOutcome::CleanHit);
    }

    #[test]
    fn non_jedi_tech_gadgets_cooldowns_int_scaling_and_sneak_attack_synergy() {
        let mut tech = TechLoadoutState::new();
        let mult_base = int_tech_mult(10); // 1.00
        let mult_high = int_tech_mult(18); // 1.40
        assert!((mult_base - 1.0).abs() < 1e-4);
        assert!((mult_high - 1.4).abs() < 1e-4);

        // Thermal Detonator (RB + X): 8.0 s CD, high AoE + knockback + guard break, scales with INT.
        let therm_lo = tech.activate_slot(TechSlotButton::RbX, 10, 200, mult_base).unwrap();
        assert_eq!(therm_lo.kind, TechGadgetKind::ThermalDetonator);
        assert!((therm_lo.cooldown_s - 8.0).abs() < 1e-4);
        assert!(therm_lo.breaks_guard);
        assert!(therm_lo.knockback_m > 2.0);
        // On cooldown immediately.
        assert!(tech.activate(TechGadgetKind::ThermalDetonator, 10, 200, mult_base).is_none());

        let mut tech_hi = TechLoadoutState::new();
        let therm_hi = tech_hi.activate(TechGadgetKind::ThermalDetonator, 10, 200, mult_high).unwrap();
        assert!(therm_hi.damage > therm_lo.damage);

        // Concussion Grenade (RB + Y): 6.0 s CD, 3.2 s sonic stun, sets up Sneak Attack!
        let conc = tech.activate_slot(TechSlotButton::RbY, 10, 200, mult_base).unwrap();
        assert_eq!(conc.kind, TechGadgetKind::ConcussionGrenade);
        assert!((conc.cooldown_s - 6.0).abs() < 1e-4);
        assert!((conc.stun_duration_s - 3.2).abs() < 1e-4);
        assert!(conc.enables_sneak_attack);
        assert!(is_sneak_attack_eligible(conc.stun_duration_s > 0.0, false, false));

        // CryoBan Grenade (RB + A): 7.0 s CD, -50% move speed + +15% crit vulnerability.
        let cryo = tech.activate_slot(TechSlotButton::RbA, 10, 200, mult_base).unwrap();
        assert_eq!(cryo.kind, TechGadgetKind::CryoBanGrenade);
        assert!((cryo.cooldown_s - 7.0).abs() < 1e-4);
        assert!((cryo.target_move_speed_mult - 0.50).abs() < 1e-4);
        assert!((cryo.target_crit_vuln_bonus - 0.15).abs() < 1e-4);

        // Mandalorian Energy Shield (RB + B): 12.0 s CD, absorbs 120 + lvl*4 for 16 s.
        let shield = tech.activate_slot(TechSlotButton::RbB, 10, 200, mult_base).unwrap();
        assert_eq!(shield.kind, TechGadgetKind::MandalorianEnergyShield);
        assert!((shield.cooldown_s - 12.0).abs() < 1e-4);
        assert_eq!(shield.shield_absorb_hp, 160); // 120 + 10*4
        assert!((shield.shield_duration_s - 16.0).abs() < 1e-4);
        assert_eq!(tech.absorb_energy_damage(100), (100, 0));
        assert_eq!(tech.absorb_energy_damage(90), (60, 30));
        assert!(!tech.is_shield_active());

        // Hyper-Adrenal Stim (RB + LT): 14.0 s CD, +4 STR/DEX/CON, +18% tempo, heals 30% HP.
        let stim = tech.activate_slot(TechSlotButton::RbLt, 10, 200, mult_base).unwrap();
        assert_eq!(stim.kind, TechGadgetKind::HyperAdrenalStim);
        assert!((stim.cooldown_s - 14.0).abs() < 1e-4);
        assert_eq!(stim.stat_bonus_str_dex_con, 4);
        assert!((stim.tempo_bonus_mult - 0.18).abs() < 1e-4);
        assert_eq!(stim.heal_hp, 60); // 30% of 200
        assert_eq!(tech.active_stat_bonus(), 4);
        assert!((tech.active_tempo_mult() - 1.18).abs() < 1e-4);

        // Cooldown ticks back to ready cleanly.
        tech.tick(6.0);
        assert!(tech.is_ready(TechGadgetKind::ConcussionGrenade));
        assert!(!tech.is_ready(TechGadgetKind::ThermalDetonator));
        tech.tick(8.5);
        assert!(tech.is_ready(TechGadgetKind::HyperAdrenalStim));
        assert_eq!(tech.active_stat_bonus(), 0);
    }

    #[test]
    fn atton_holds_flanking_lane_evades_rushes_and_applies_sneak_attack_on_stunned_foes() {
        let mut atton = CompanionCombatBrain::new(
            CompanionRole::AttonGunslinger,
            Vec3::new(0.0, 2.0, 0.0), // rushed! Only 2.0 m from enemy at origin
        );

        let enemy_normal = CompanionEnemySnapshot {
            pos: Vec3::new(0.0, 0.0, 0.0),
            facing_rad: std::f32::consts::FRAC_PI_2, // facing +Y toward Atton (not flanked)
            hp: 300,
            max_hp: 300,
            alive: true,
            aggroed: true,
            stunned: false,
            knocked_down: false,
            telegraphing_heavy: false,
        };

        let ctx_dialog = CompanionUpdateContext {
            player_pos: Vec3::new(-3.0, 0.0, 0.0),
            player_facing_rad: 0.0,
            camera_forward_xy: Vec3::X,
            player_target_idx: Some(0),
            in_dialog: true,
            combat_active: true,
            inspire_tier: 0,
            companion_level: 12,
        };
        // Holds fire cleanly in dialog!
        assert!(atton.update(0.1, &ctx_dialog, &[enemy_normal]).is_empty());

        let mut ctx = ctx_dialog;
        ctx.in_dialog = false;

        // Rushed (< 3.8 m): Atton steps laterally / sidesteps to reopen space!
        let rush_actions = atton.update(0.1, &ctx, &[enemy_normal]);
        assert!(
            rush_actions
                .iter()
                .any(|a| matches!(a, CompanionAction::SidestepEvade { .. })),
            "Atton should sidestep laterally when rushed < 3.8 m"
        );

        // Place Atton inside his 5.5–9.0 m flanking lane and verify he fires & stays in band.
        atton.sync_position(Vec3::new(0.0, 7.2, 0.0));
        atton.reset_combat_timers();
        atton.set_seed(42);
        let normal_actions = atton.update(0.1, &ctx, &[enemy_normal]);
        let normal_dmg = normal_actions
            .iter()
            .find_map(|a| match *a {
                CompanionAction::FireBlaster { dmg, .. } => Some(dmg),
                _ => None,
            })
            .expect("Atton fires blaster in 5.5-9.0 m lane");
        assert_eq!(atton.last_shot_sneak_bonus_dmg, 0);
        let d_after = horizontal_dist(atton.pos, enemy_normal.pos);
        assert!(
            (ATTON_LANE_MIN_M..=ATTON_LANE_MAX_M).contains(&d_after),
            "Atton should maintain 5.5..=9.0 m lane, got {d_after:.2}"
        );

        // Now player stuns enemy (e.g. Concussion Grenade) -> Atton triggers Sneak Attack!
        let mut enemy_stunned = enemy_normal;
        enemy_stunned.stunned = true;
        atton.reset_combat_timers();
        atton.set_seed(42); // Same PRNG roll so crit parity holds!
        let sneak_actions = atton.update(0.1, &ctx, &[enemy_stunned]);
        let sneak_dmg = sneak_actions
            .iter()
            .find_map(|a| match *a {
                CompanionAction::FireBlaster { dmg, .. } => Some(dmg),
                _ => None,
            })
            .expect("Atton fires Sneak Attack shot");
        assert!(atton.last_shot_sneak_bonus_dmg > 0);
        assert!(
            sneak_dmg > normal_dmg,
            "Sneak Attack shot ({sneak_dmg}) must out-damage normal shot ({normal_dmg})"
        );
    }

    #[test]
    fn handmaiden_closes_opposite_player_cycles_echani_clips_and_evades_telegraphed_heavies() {
        let mut hm = CompanionCombatBrain::new(
            CompanionRole::HandmaidenEchani,
            Vec3::new(0.0, 8.5, 0.0),
        );
        let enemy = CompanionEnemySnapshot {
            pos: Vec3::new(0.0, 4.0, 0.0),
            facing_rad: -std::f32::consts::FRAC_PI_2,
            hp: 400,
            max_hp: 400,
            alive: true,
            aggroed: true,
            stunned: false,
            knocked_down: false,
            telegraphing_heavy: false,
        };
        let ctx = CompanionUpdateContext {
            player_pos: Vec3::new(0.0, 0.0, 0.0),
            player_facing_rad: std::f32::consts::FRAC_PI_2, // looking +Y toward enemy at (0, 4)
            camera_forward_xy: Vec3::Y,
            player_target_idx: Some(0),
            in_dialog: false,
            combat_active: true,
            inspire_tier: 0,
            companion_level: 10,
        };

        // Advance until Handmaiden closes to her opposite-flank slot (y > 4.0, behind enemy from player).
        for _ in 0..40 {
            let _ = hm.update(0.05, &ctx, &[enemy]);
        }
        let dist = horizontal_dist(hm.pos, enemy.pos);
        assert!(dist <= HANDMAIDEN_STRIKE_REACH_M + 0.1, "Handmaiden closed to {dist:.2} m");
        assert!(
            hm.pos.y > enemy.pos.y,
            "Handmaiden should flank opposite the player (y > {}), got y = {}",
            enemy.pos.y,
            hm.pos.y
        );

        // Verify she cycles all 4 authentic Echani unarmed clips in order!
        hm.reset_combat_timers();
        let mut clips = Vec::new();
        for _ in 0..4 {
            hm.attack_cooldown_s = 0.0;
            let acts = hm.update(0.05, &ctx, &[enemy]);
            let clip = acts
                .iter()
                .find_map(|a| match *a {
                    CompanionAction::MeleeStrike { clip, .. } => Some(clip),
                    _ => None,
                })
                .expect("Handmaiden strikes in melee range");
            clips.push(clip);
        }
        assert_eq!(clips, vec!["rk_jab", "rk_cross", "rk_roundhouse", "rk_knee"]);

        // When enemy telegraphs a heavy strike, Handmaiden sidesteps (then guards on cooldown)!
        let mut heavy_enemy = enemy;
        heavy_enemy.telegraphing_heavy = true;
        hm.evade_cooldown_s = 0.0;
        let evade_acts = hm.update(0.05, &ctx, &[heavy_enemy]);
        assert!(
            evade_acts.iter().any(|a| matches!(a, CompanionAction::SidestepEvade { .. })),
            "Handmaiden should sidestep telegraphed heavy"
        );
        // Immediate second heavy telegraph while evade is on CD -> raises Guard!
        let guard_acts = hm.update(0.05, &ctx, &[heavy_enemy]);
        assert!(
            guard_acts.iter().any(|a| matches!(a, CompanionAction::Guard { .. })),
            "Handmaiden should guard telegraphed heavy while evade is on cooldown"
        );
    }

    #[test]
    fn jedi_master_inspire_followers_scales_tempo_crit_and_damage() {
        let buff0 = InspireFollowersBuff::from_tier(0);
        let buff5 = InspireFollowersBuff::from_tier(5);
        assert!((buff0.tempo_mult - 1.00).abs() < 1e-4);
        assert!((buff0.crit_chance_bonus - 0.00).abs() < 1e-4);
        assert!((buff0.dmg_mult - 1.00).abs() < 1e-4);

        // Tier 5: +30% tempo, +20% crit, +40% damage!
        assert!((buff5.tempo_mult - 1.30).abs() < 1e-4);
        assert!((buff5.crit_chance_bonus - 0.20).abs() < 1e-4);
        assert!((buff5.dmg_mult - 1.40).abs() < 1e-4);

        // Verify live Handmaiden damage and cooldown recovery scale cleanly under Inspire Tier 5.
        let enemy = CompanionEnemySnapshot {
            pos: Vec3::new(0.0, 0.0, 0.0),
            facing_rad: 0.0,
            hp: 500,
            max_hp: 500,
            alive: true,
            aggroed: true,
            stunned: false,
            knocked_down: false,
            telegraphing_heavy: false,
        };
        let mut ctx0 = CompanionUpdateContext {
            player_pos: Vec3::new(-2.0, 0.0, 0.0),
            player_facing_rad: 0.0,
            camera_forward_xy: Vec3::X,
            player_target_idx: Some(0),
            in_dialog: false,
            combat_active: true,
            inspire_tier: 0,
            companion_level: 14,
        };

        let mut hm0 = CompanionCombatBrain::new(CompanionRole::HandmaidenEchani, Vec3::new(1.35, 0.0, 0.0));
        hm0.set_seed(777);
        let mut hm5 = CompanionCombatBrain::new(CompanionRole::HandmaidenEchani, Vec3::new(1.35, 0.0, 0.0));
        hm5.set_seed(777);

        let dmg0 = hm0
            .update(0.05, &ctx0, &[enemy])
            .iter()
            .find_map(|a| match *a {
                CompanionAction::MeleeStrike { dmg, .. } => Some(dmg),
                _ => None,
            })
            .expect("hm0 strike");

        ctx0.inspire_tier = 5;
        let dmg5 = hm5
            .update(0.05, &ctx0, &[enemy])
            .iter()
            .find_map(|a| match *a {
                CompanionAction::MeleeStrike { dmg, .. } => Some(dmg),
                _ => None,
            })
            .expect("hm5 strike");

        assert!(dmg5 > dmg0, "Inspire Tier 5 dmg ({dmg5}) must exceed Tier 0 dmg ({dmg0})");

        // After 0.78 s, Tier 5 (0.78 * 1.30 = 1.014 >= 0.95) recovers faster than Tier 0!
        let _ = hm0.update(0.78, &ctx0_with_tier(&ctx0, 0), &[enemy]);
        let acts5 = hm5.update(0.78, &ctx0_with_tier(&ctx0, 5), &[enemy]);
        assert!(hm0.attack_cooldown_s > 0.0);
        assert!(
            acts5.iter().any(|a| matches!(a, CompanionAction::MeleeStrike { .. })),
            "Inspire Tier 5 should strike again sooner via +30% tempo"
        );

        // Verify Inspire Tier 5 (+20% crit chance) materially raises observed crit count over 200 strikes.
        let mut crits0 = 0u32;
        let mut crits5 = 0u32;
        let mut c0 = CompanionCombatBrain::new(CompanionRole::HandmaidenEchani, Vec3::new(1.35, 0.0, 0.0));
        let mut c5 = CompanionCombatBrain::new(CompanionRole::HandmaidenEchani, Vec3::new(1.35, 0.0, 0.0));
        c0.set_seed(12345);
        c5.set_seed(12345);
        for _ in 0..200 {
            c0.attack_cooldown_s = 0.0;
            c5.attack_cooldown_s = 0.0;
            for a in c0.update(0.05, &ctx0_with_tier(&ctx0, 0), &[enemy]) {
                if let CompanionAction::MeleeStrike { is_crit: true, .. } = a {
                    crits0 += 1;
                }
            }
            for a in c5.update(0.05, &ctx0_with_tier(&ctx0, 5), &[enemy]) {
                if let CompanionAction::MeleeStrike { is_crit: true, .. } = a {
                    crits5 += 1;
                }
            }
        }
        assert!(crits5 > crits0 + 20, "expected Inspire Tier 5 crits ({crits5}) >> Tier 0 ({crits0})");
    }

    #[test]
    fn atton_fires_rapid_burst_and_sniper_shots_and_flank_geometry_works() {
        // Enemy at origin facing +X (0 rad).
        assert!(!is_blaster_flank_angle(Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO, 0.0));
        assert!(is_blaster_flank_angle(Vec3::new(-5.0, 0.0, 0.0), Vec3::ZERO, 0.0));
        assert!(is_blaster_flank_angle(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO, 0.0));

        let mut atton = CompanionCombatBrain::new(CompanionRole::AttonGunslinger, Vec3::new(7.0, 0.0, 0.0));
        let enemy = CompanionEnemySnapshot {
            pos: Vec3::ZERO,
            facing_rad: 0.0,
            hp: 500,
            max_hp: 500,
            alive: true,
            aggroed: true,
            stunned: false,
            knocked_down: false,
            telegraphing_heavy: false,
        };
        let ctx = CompanionUpdateContext {
            player_pos: Vec3::new(3.0, -4.0, 0.0),
            player_facing_rad: 1.5,
            camera_forward_xy: Vec3::Y,
            player_target_idx: Some(0),
            in_dialog: false,
            combat_active: true,
            inspire_tier: 0,
            companion_level: 10,
        };

        let mut saw_rapid_bolts = 0u32;
        let mut saw_sniper = false;
        for _ in 0..160 {
            for a in atton.update(0.05, &ctx, &[enemy]) {
                if let CompanionAction::FireBlaster { is_sniper, .. } = a {
                    if is_sniper {
                        saw_sniper = true;
                    } else {
                        saw_rapid_bolts += 1;
                    }
                }
            }
        }
        assert!(saw_rapid_bolts >= 4, "Atton should emit measured Rapid Shot bursts, got {saw_rapid_bolts}");
        assert!(saw_sniper, "Atton should cycle SniperShot volleys cleanly");
    }

    #[test]
    fn generic_jedi_and_droid_companions_engage_cleanly_only_when_combat_active() {
        let mut jedi = CompanionCombatBrain::new(CompanionRole::JediGuardian, Vec3::new(1.5, 0.0, 0.0));
        let mut droid = CompanionCombatBrain::new(CompanionRole::CombatDroid, Vec3::new(8.0, 0.0, 0.0));
        let enemy = CompanionEnemySnapshot {
            pos: Vec3::ZERO,
            facing_rad: 0.0,
            hp: 300,
            max_hp: 300,
            alive: true,
            aggroed: true,
            stunned: false,
            knocked_down: false,
            telegraphing_heavy: false,
        };
        let mut ctx = CompanionUpdateContext {
            player_pos: Vec3::new(-2.0, 0.0, 0.0),
            player_facing_rad: 0.0,
            camera_forward_xy: Vec3::X,
            player_target_idx: Some(0),
            in_dialog: false,
            combat_active: false,
            inspire_tier: 2,
            companion_level: 10,
        };

        // Out of combat -> no actions.
        assert!(jedi.update(0.1, &ctx, &[enemy]).is_empty());
        assert!(droid.update(0.1, &ctx, &[enemy]).is_empty());

        // Active combat -> Jedi strikes & Droid fires!
        ctx.combat_active = true;
        assert!(jedi.update(0.1, &ctx, &[enemy]).iter().any(|a| matches!(a, CompanionAction::MeleeStrike { .. })));
        assert!(droid.update(0.1, &ctx, &[enemy]).iter().any(|a| matches!(a, CompanionAction::FireBlaster { .. })));
    }

    fn ctx0_with_tier(base: &CompanionUpdateContext, tier: u8) -> CompanionUpdateContext {
        let mut c = *base;
        c.inspire_tier = tier;
        c
    }

    #[test]
    fn companion_clip_constants_and_evade_clips_exist_in_authored_pack() {
        // 1. Directional evade clips alternate between rk_evade_l / rk_evade_r (never nonexistent rk_evade_side!).
        let mut atton = CompanionCombatBrain::new(CompanionRole::AttonGunslinger, Vec3::new(2.0, 0.0, 0.0));
        let enemy = CompanionEnemySnapshot {
            pos: Vec3::ZERO,
            facing_rad: 0.0,
            hp: 300,
            max_hp: 300,
            alive: true,
            aggroed: true,
            stunned: false,
            knocked_down: false,
            telegraphing_heavy: true,
        };
        let ctx = CompanionUpdateContext {
            player_pos: Vec3::new(-2.0, 0.0, 0.0),
            player_facing_rad: 0.0,
            camera_forward_xy: Vec3::X,
            player_target_idx: Some(0),
            in_dialog: false,
            combat_active: true,
            inspire_tier: 0,
            companion_level: 10,
        };
        let acts = atton.update(0.05, &ctx, &[enemy]);
        let evade_clip = acts
            .iter()
            .find_map(|a| match a {
                CompanionAction::SidestepEvade { clip, .. } => Some(*clip),
                _ => None,
            })
            .expect("Atton should sidestep evade when rushed < 3.8 m");
        assert!(
            matches!(evade_clip, "rk_evade_l" | "rk_evade_r"),
            "SidestepEvade must emit directional rk_evade_l/rk_evade_r, got {evade_clip:?}"
        );

        let mut hm = CompanionCombatBrain::new(CompanionRole::HandmaidenEchani, Vec3::new(1.5, 0.0, 0.0));
        let hm_acts = hm.update(0.05, &ctx, &[enemy]);
        let hm_evade_clip = hm_acts
            .iter()
            .find_map(|a| match a {
                CompanionAction::SidestepEvade { clip, .. } => Some(*clip),
                _ => None,
            })
            .expect("Handmaiden should sidestep evade heavy telegraph");
        assert!(
            matches!(hm_evade_clip, "rk_evade_l" | "rk_evade_r"),
            "Handmaiden SidestepEvade must emit directional rk_evade_l/rk_evade_r, got {hm_evade_clip:?}"
        );

        // 2. Verify EVERY companion & Gun-Fu clip constant exists in `pack/s_redeemed_combat.mdl` when present!
        let pack_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pack/s_redeemed_combat.mdl");
        if !pack_path.is_file() {
            return;
        }
        let mdl = std::fs::read(&pack_path).expect("read s_redeemed_combat.mdl");
        let mdx = std::fs::read(pack_path.with_extension("mdx")).unwrap_or_default();
        let model = tsl_formats::mdl::Model::load(&mdl, &mdx).expect("load s_redeemed_combat.mdl");
        let clip_names: std::collections::HashSet<String> =
            model.animations.iter().map(|a| a.name.to_ascii_lowercase()).collect();

        for &clip in ECHANI_COMBO_CLIPS
            .iter()
            .chain(JEDI_COMPANION_CLIPS.iter())
            .chain(
                [
                    "rk_evade_l",
                    "rk_evade_r",
                    "rk_evade_b",
                    "rk_blaster_pistol_snap",
                    "rk_blaster_pistol_rapid",
                    "rk_blaster_pistol_power",
                    "rk_blaster_pistol_sniper",
                    "rk_blaster_dual_snap",
                    "rk_blaster_dual_rapid",
                    "rk_blaster_dual_power",
                    "rk_blaster_dual_sniper",
                    "rk_blaster_rifle_snap",
                    "rk_blaster_rifle_rapid",
                    "rk_blaster_power",
                    "rk_blaster_sniper",
                    "rk_gf_pistol_stance",
                    "rk_gf_dual_stance",
                    "rk_gf_pistol_sniper_stance",
                    "rk_gf_rifle_stance",
                    "rk_gf_pistol_run_shoot",
                    "rk_gf_dual_run_shoot",
                    "rk_gf_rifle_run_shoot",
                    "rk_hvy_rep_stance",
                    "rk_hvy_rep_burst",
                    "rk_hvy_rep_power",
                    "rk_hvy_rep_run_shoot",
                    "rk_gunkata_pistol_whip",
                    "rk_gunkata_rifle_butt",
                ]
                .iter(),
            )
        {
            assert!(
                clip_names.contains(clip),
                "Clip constant {clip:?} in redeemed_gunfu.rs does NOT exist in pack/s_redeemed_combat.mdl!"
            );
        }
    }

    #[test]
    fn heavy_repeater_uses_hip_braced_clips_and_single_pistol_uses_sniper_and_power_clips() {
        let mut hvy = BlasterCombatState::new(BlasterMode::HeavyRepeater);
        let l_snap = hvy.fire_light(0.0, 0, 12.0, false, 0).expect("heavy repeater snap");
        assert_eq!(l_snap.anim_clip, "rk_hvy_rep_burst");
        hvy.reset();
        let l_rapid = hvy.fire_light(1.0, 2, 12.0, false, 0).expect("heavy repeater rapid");
        assert_eq!(l_rapid.anim_clip, "rk_hvy_rep_burst");
        hvy.reset();
        let h_pwr = hvy.fire_heavy(2.0, 2, 2, 12.0, false, false).expect("heavy repeater power");
        assert_eq!(h_pwr.anim_clip, "rk_hvy_rep_power");
        hvy.reset();
        let h_snipe = hvy.fire_heavy(3.0, 2, 2, 12.0, false, true).expect("heavy repeater precision");
        assert_eq!(h_snipe.anim_clip, "rk_hvy_rep_power");
        assert_ne!(h_snipe.anim_clip, "rk_blaster_sniper", "Heavy Repeater must NEVER kneel like a sniper!");
        hvy.reset();
        let style_snipe = hvy
            .fire_light_with_style(4.0, 0, 12.0, false, 0, 1)
            .expect("heavy repeater marksman style");
        assert_eq!(style_snipe.anim_clip, "rk_hvy_rep_power");

        let mut pistol = BlasterCombatState::new(BlasterMode::SinglePistol);
        let p_pwr = pistol.fire_heavy(0.0, 2, 2, 10.0, false, false).expect("pistol power");
        assert_eq!(p_pwr.anim_clip, "rk_blaster_pistol_power");
        pistol.reset();
        let p_snipe = pistol.fire_heavy(1.0, 2, 2, 10.0, false, true).expect("pistol sniper");
        assert_eq!(p_snipe.anim_clip, "rk_blaster_pistol_sniper");
    }

    #[test]
    fn dual_pistols_shoot_roughly_twice_as_fast_as_single_pistol_across_all_modes_and_styles() {
        // Simulates continuous sustained fire over 3.0 s (10 ms step) and counts actual emitted bolts
        // plus alternating hand parity for SinglePistol vs DualPistols.
        let measure_light = |mode: BlasterMode, rapid_tier: u8, style_opt: Option<u8>| -> (usize, usize, usize) {
            let mut st = BlasterCombatState::new(mode);
            let mut total = 0usize;
            let mut right_cnt = 0usize;
            let mut left_cnt = 0usize;
            let dt = 0.01f32;
            let mut t = 0.0f32;
            for _ in 0..300 {
                // Keep heat clear inside this pure-cadence benchmark (thermal overheat is verified
                // in its own dedicated test right below!).
                st.suppressive_pin_heat = 0.0;
                st.overheated = false;
                let fired = match style_opt {
                    Some(s) => st.fire_light_with_style(t, rapid_tier, 10.0, false, 0, s),
                    None => st.fire_light(t, rapid_tier, 10.0, false, 0),
                };
                if let Some(req) = fired {
                    total += 1;
                    match req.muzzle_hand {
                        HandSide::Right => right_cnt += 1,
                        HandSide::Left => left_cnt += 1,
                    }
                }
                for follow in st.tick(dt) {
                    total += 1;
                    match follow.muzzle_hand {
                        HandSide::Right => right_cnt += 1,
                        HandSide::Left => left_cnt += 1,
                    }
                }
                t += dt;
            }
            (total, right_cnt, left_cnt)
        };

        // 1. Base SnapShot, Rapid Shot I, Rapid Shot III, GunslingerFan, MarksmanSniper, VanguardSuppress!
        for (label, rapid, style) in [
            ("SnapShot", 0u8, None),
            ("RapidShot I", 1, None),
            ("RapidShot III", 3, None),
            ("GunslingerFan (rapid 0)", 0, Some(0)),
            ("GunslingerFan (rapid 2)", 2, Some(0)),
            ("MarksmanSniper", 0, Some(1)),
            ("VanguardSuppress (rapid 0)", 0, Some(2)),
            ("VanguardSuppress (rapid 2)", 2, Some(2)),
        ] {
            let (single_n, _, _) = measure_light(BlasterMode::SinglePistol, rapid, style);
            let (dual_n, r_cnt, l_cnt) = measure_light(BlasterMode::DualPistols, rapid, style);
            let ratio = dual_n as f32 / single_n.max(1) as f32;
            assert!(
                (1.70..=2.30).contains(&ratio),
                "{label}: DualPistols ({dual_n} bolts) must shoot ~1.85-2x as fast as SinglePistol ({single_n} bolts), ratio={ratio:.2}x"
            );
            assert!(
                r_cnt > 0 && l_cnt > 0 && (r_cnt as i32 - l_cnt as i32).abs() <= 2,
                "{label}: DualPistols must alternate Right ({r_cnt}) and Left ({l_cnt}) barrels evenly"
            );
        }

        // 2. Heavy Sniper Shot on DualPistols fires a 2-bolt staggered R->L double-tap (2x SinglePistol bolts)!
        let mut s_sn = BlasterCombatState::new(BlasterMode::SinglePistol);
        let mut d_sn = BlasterCombatState::new(BlasterMode::DualPistols);
        let s_req = s_sn.fire_heavy_with_style(0.0, 2, 2, 12.0, false, true, 1).expect("single sniper");
        assert_eq!(s_req.burst_total, 1);
        assert_eq!(s_sn.pending_burst_len(), 0);

        let d_req = d_sn.fire_heavy_with_style(0.0, 2, 2, 12.0, false, true, 1).expect("dual sniper");
        assert_eq!(d_req.burst_total, 2);
        assert_eq!(d_req.muzzle_hand, HandSide::Right);
        assert_eq!(d_sn.pending_burst_len(), 1);
        let follow = d_sn.tick(0.11);
        assert_eq!(follow.len(), 1);
        assert_eq!(follow[0].muzzle_hand, HandSide::Left);
        assert_eq!(follow[0].kind, BlasterShotKind::SniperShot);
        assert!((follow[0].bolt_speed_mps - 52.0).abs() < 1e-4, "Second dual sniper bolt must inherit MarksmanSniper buffs");

        // 3. Heavy Power Blast on DualPistols signals 2 simultaneous bolts (twin right+left volley)!
        let mut d_pb = BlasterCombatState::new(BlasterMode::DualPistols);
        let pb = d_pb.fire_heavy(0.0, 2, 2, 10.0, false, false).expect("dual power blast");
        assert_eq!(pb.kind, BlasterShotKind::PowerBlast);
        assert_eq!(pb.burst_total, 2);
    }

    #[test]
    fn blaster_heat_overheat_vent_feat_gated_rapid_and_no_style_double_dip() {
        // 1. Overheat lockout, thermal bloom above 70%, and roll cannot bypass overheat!
        let mut st = BlasterCombatState::new(BlasterMode::SinglePistol);
        let mut t = 0.0f32;
        let mut saw_warn_bloom = false;
        let mut triggered_overheat = false;
        for _ in 0..30 {
            let _ = st.fire_light(t, 0, 10.0, false, 0);
            if st.suppressive_pin_heat > BLASTER_HEAT_WARN_THRESHOLD && !st.overheated {
                assert!(st.heat_spread_bloom_rad() > 0.0, "Heat > 70% must widen thermal bloom");
                saw_warn_bloom = true;
            }
            if st.overheated {
                triggered_overheat = true;
                break;
            }
            // Fast-spam with short tick so heat climbs past 70% -> 100%!
            st.shot_cooldown_s = 0.0;
            t += 0.05;
        }
        assert!(saw_warn_bloom, "Sustained fire must pass through >70% thermal bloom zone");
        assert!(triggered_overheat, "Nonstop spamming must trigger 100% Overheat lockout");
        assert!(st.take_just_overheated(), "Overheat edge flag must fire once");
        assert!(!st.take_just_overheated());
        assert!(st.fire_light(t + 0.1, 0, 10.0, false, 0).is_none(), "Cannot fire ranged while overheated");

        // Rolling during overheat must NOT bypass the Cooling Vent lockout!
        st.on_gunslinger_roll();
        assert!(st.overheated, "Evade roll must NEVER bypass an active overheat vent lockout!");
        assert!(st.fire_light(t + 0.2, 0, 10.0, false, 0).is_none());

        // Close-combat Gun-Kata still works while overheated (once shot recovery finishes), with 3.0 s vault-back cooldown!
        st.shot_cooldown_s = 0.0;
        let kata1 = st.fire_heavy(t + 0.2, 2, 2, 1.9, true, false).expect("Gun-Kata still works when overheated");
        assert_eq!(kata1.kind, BlasterShotKind::CloseCombatGunKata);
        assert!(kata1.shooter_vault_back_m > 1.0, "First Gun-Kata grants vault-back");
        st.shot_cooldown_s = 0.0;
        let kata2 = st.fire_heavy(t + 0.5, 2, 2, 1.9, true, false).expect("Immediate second Gun-Kata strikes");
        assert_eq!(kata2.shooter_vault_back_m, 0.0, "Gun-Kata vault-back must respect 3.0 s cooldown!");

        // After 1.15 s vent completes, weapon cools cleanly to 0% and fires again!
        let _ = st.tick(BLASTER_OVERHEAT_VENT_S + 0.05);
        assert!(!st.overheated);
        assert_eq!(st.suppressive_pin_heat, 0.0);
        assert!(st.fire_light(t + 2.0, 0, 10.0, false, 0).is_some());

        // 2. Feat-gated Rapid Shot in GunslingerFan (no free Rapid Shot at tier 0!) & zero style double-dip!
        let mut gs = BlasterCombatState::new(BlasterMode::SinglePistol);
        let gs0 = gs.fire_light_with_style(0.0, 0, 10.0, false, 0, 0).expect("gs tier 0");
        assert_eq!(gs0.kind, BlasterShotKind::SnapShot, "GunslingerFan with rapid_shot_tier=0 must NOT grant free Rapid Shot!");
        assert_eq!(gs0.burst_total, 1);

        gs.reset();
        let gs1 = gs.fire_light_with_style(1.0, 1, 10.0, false, 0, 0).expect("gs tier 1");
        assert_eq!(gs1.kind, BlasterShotKind::RapidShotBurst);
        assert_eq!(gs1.burst_total, 2);
        assert_eq!(gs1.suppressive_slow, 0.0, "Rapid Shot tier I must not apply Suppressive Pin slow");

        let mut sn = BlasterCombatState::new(BlasterMode::SinglePistol);
        let sn0 = sn.fire_light_with_style(0.0, 0, 10.0, false, 0, 1).expect("sniper light");
        assert!((sn0.dmg_mult - 1.0).abs() < 1e-4, "MarksmanSniper must NOT double-dip dmg_mult");
        assert_eq!(sn0.flat_dmg_bonus, 0, "MarksmanSniper must NOT double-dip flat_dmg_bonus");
        assert_eq!(sn0.stagger_s, 0.0, "MarksmanSniper basic light shots must NOT hard-stagger");

        let mut sp = BlasterCombatState::new(BlasterMode::SinglePistol);
        let sp0 = sp.fire_light_with_style(0.0, 0, 10.0, false, 0, 2).expect("suppress light");
        assert!((sp0.dmg_mult - 1.0).abs() < 1e-4, "VanguardSuppress must NOT double-dip dmg_mult");
        assert_eq!(sp0.flat_dmg_bonus, 0, "VanguardSuppress must NOT double-dip flat_dmg_bonus");
        assert!(sp0.suppressive_slow > 0.0 && sp0.suppressive_slow <= 0.30);
    }

    #[test]
    fn all_y_specials_overheat_crit_builds_heat_faster_and_scope_keeps_movement() {
        // 1. Every blaster Y special (PowerBlast, SniperShot, RapidShot) across every BlasterMode
        //    must build real barrel heat and trigger overheat when pushed at normal cooldown pace!
        for mode in [
            BlasterMode::SinglePistol,
            BlasterMode::DualPistols,
            BlasterMode::BlasterRifle,
            BlasterMode::HeavyRepeater,
        ] {
            for special in [
                BlasterYSpecial::PowerBlast,
                BlasterYSpecial::SniperShot,
                BlasterYSpecial::RapidShot,
            ] {
                let mut st = BlasterCombatState::new(mode);
                let mut t = 0.0f32;
                let mut overheated = false;
                for _ in 0..160 {
                    if st.shot_cooldown_s <= 0.0 && !st.overheated {
                        let _ = st.fire_y_special(t, special, 3, 12.0, false, 0.5, 0);
                    }
                    let _ = st.tick(0.05);
                    t += 0.05;
                    if st.overheated {
                        overheated = true;
                        break;
                    }
                }
                assert!(
                    overheated,
                    "{mode:?} Y special {special:?} must trigger overheat under sustained spam (final heat={:.2})",
                    st.suppressive_pin_heat
                );
            }
        }

        // 2. Crit builds (MarksmanSniper / high-crit high-accuracy) overheat significantly faster
        //    than standard non-crit builds as a real risk-reward tradeoff!
        let base_mult = crit_build_heat_multiplier(0, 0.10, 4, 0);
        let crit_mult = crit_build_heat_multiplier(1, 0.45, 14, 3);
        assert!((base_mult - 1.0).abs() < 1e-4);
        assert!(crit_mult >= MARKSMAN_CRIT_HEAT_MULT + 0.25 && crit_mult <= CRIT_BUILD_MAX_HEAT_MULT);

        let mut std_gun = BlasterCombatState::new(BlasterMode::BlasterRifle);
        let mut crit_gun = BlasterCombatState::new(BlasterMode::BlasterRifle);
        crit_gun.set_crit_heat_profile(1, 0.45, 14, 3);

        let _ = std_gun.fire_heavy_with_style(0.0, 2, 2, 14.0, false, true, 0).expect("std sniper");
        let _ = crit_gun.fire_heavy_with_style(0.0, 2, 2, 14.0, false, true, 1).expect("crit sniper");
        assert!(
            crit_gun.suppressive_pin_heat > std_gun.suppressive_pin_heat * 1.40,
            "Crit build SniperShot heat ({:.2}) must greatly exceed standard ({:.2})",
            crit_gun.suppressive_pin_heat,
            std_gun.suppressive_pin_heat
        );

        // Count consecutive Sniper Shots to overheat: crit build overheats in strictly fewer shots!
        let shots_to_overheat = |style_kind: u8, crit_p: f32, acc: i32| -> u32 {
            let mut st = BlasterCombatState::new(BlasterMode::BlasterRifle);
            st.set_crit_heat_profile(style_kind, crit_p, acc, 3);
            let mut shots = 0u32;
            let mut t = 0.0f32;
            for _ in 0..200 {
                if st.shot_cooldown_s <= 0.0 && !st.overheated {
                    if st.fire_heavy_with_style(t, 2, 3, 14.0, false, true, style_kind).is_some() {
                        shots += 1;
                    }
                }
                let _ = st.tick(0.05);
                t += 0.05;
                if st.overheated {
                    return shots;
                }
            }
            999
        };
        let std_shots = shots_to_overheat(0, 0.10, 4);
        let crit_shots = shots_to_overheat(1, 0.50, 16);
        assert!(
            crit_shots < std_shots && crit_shots <= 2,
            "Crit build must overheat faster ({crit_shots} shots) than standard ({std_shots} shots)"
        );

        // 3. Moveable Y Scope: holding Y smoothly zooms and charges WITHOUT locking movement!
        let mut scoped = BlasterCombatState::new(BlasterMode::BlasterRifle);
        assert!(scoped.can_move_while_scoping());
        assert!((scoped.scoped_move_speed_scale() - 1.0).abs() < 1e-4);

        assert!(!scoped.update_sniper_hold(true, 0.15));
        let mid_scope = scoped.scope_state();
        assert!(mid_scope.active);
        assert!(mid_scope.allow_movement, "Scoping must NEVER lock player movement!");
        assert!((mid_scope.move_speed_scale - SCOPED_MOVE_SPEED_SCALE).abs() < 1e-4);
        assert!(mid_scope.zoom_frac > 0.5 && mid_scope.zoom_frac < 1.0);
        assert!(!mid_scope.locked);

        assert!(scoped.update_sniper_hold(true, 0.25));
        let locked_scope = scoped.scope_state();
        assert!(locked_scope.active && locked_scope.locked && locked_scope.allow_movement);
        assert!((locked_scope.zoom_frac - 1.0).abs() < 1e-4);
        assert!(locked_scope.charge_frac >= 1.0);

        // Releasing Y smoothly eases zoom back to 0.0 while keeping full movement speed.
        assert!(!scoped.update_sniper_hold(false, 0.25));
        let released = scoped.scope_state();
        assert!(!released.active && released.allow_movement);
        assert!((released.move_speed_scale - 1.0).abs() < 1e-4);
        assert!((released.zoom_frac - 0.0).abs() < 1e-4);

        // 4. Distinct Y identities: PowerBlast scales with charge, RapidShot fires multi-bolt stream,
        //    SniperShot fires high-speed piercing headshot!
        let mut id_st = BlasterCombatState::new(BlasterMode::BlasterRifle);
        let pb_lo = id_st
            .fire_y_special(0.0, BlasterYSpecial::PowerBlast, 2, 12.0, false, 0.0, 2)
            .expect("uncharged power blast");
        id_st.reset();
        let pb_hi = id_st
            .fire_y_special(0.0, BlasterYSpecial::PowerBlast, 2, 12.0, false, 1.0, 2)
            .expect("charged power blast");
        assert_eq!(pb_hi.kind, BlasterShotKind::PowerBlast);
        assert!(pb_hi.dmg_mult > pb_lo.dmg_mult && pb_hi.poise_dmg_mult > pb_lo.poise_dmg_mult);

        id_st.reset();
        let rapid_y = id_st
            .fire_y_special(0.0, BlasterYSpecial::RapidShot, 3, 12.0, false, 0.0, 0)
            .expect("sustained rapid fire Y");
        assert_eq!(rapid_y.kind, BlasterShotKind::RapidShotBurst);
        assert_eq!(rapid_y.burst_total, 5);
        assert_eq!(id_st.pending_burst_len(), 4);

        id_st.reset();
        let snipe_y = id_st
            .fire_y_special(0.0, BlasterYSpecial::SniperShot, 3, 12.0, false, 1.0, 1)
            .expect("scoped sniper Y");
        assert_eq!(snipe_y.kind, BlasterShotKind::SniperShot);
        assert!(snipe_y.bolt_speed_mps >= 52.0 && snipe_y.laser_lock_glint);

        // Pressing PowerBlast while on cooldown must preserve any active sniper_charge_s & combo_step!
        id_st.combo_step = 2;
        id_st.sniper_charge_s = 0.42;
        assert!(id_st.shot_cooldown_s > 0.0);
        assert!(id_st.fire_y_special(0.1, BlasterYSpecial::PowerBlast, 2, 12.0, false, 0.5, 0).is_none());
        assert_eq!(id_st.combo_step, 2);
        assert!((id_st.sniper_charge_s - 0.42).abs() < 1e-4);
    }
}
