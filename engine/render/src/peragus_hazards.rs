//! Peragus Mining Facility Tactical Hazards (Entry #104):
//!
//! 1. **Peragus Fire Suppression Turrets -- Ice Beams ONLY ([`FireSuppressionTurretCtrl`]):**
//!    Identifies Peragus (`102per`-`105per`) Fire Suppression Turrets (including retail
//!    `g_turretbl010` / `G_TURRETBL002` `"Automated Fire Extinguisher"`, `c_turret*` in Peragus
//!    fire-suppression modules, and explicit fire-suppression tags) and **strictly strips ALL
//!    blaster/bullet bolt attacks** (`allowed_attacks() == TurretAttackPolicy::CryoBeamOnly`,
//!    `suppress_blaster_bolts() == true`). Drives an audible/visual spin-up telegraph into a
//!    tracking cryo/carbonite ice beam that can be broken by pillars/walls (`has_los`), builds
//!    progressive chill slow (`movement_speed_mult` down to `0.45x`), and triggers a Fortitude
//!    save-gated Carbonite/Cryo Freeze (`tsl_rules::stagger` d20 contract) at `1.0` chill with
//!    clean Force/evade/damage shatter counterplay and instant shutdown on terminal deactivation.
//! 2. **Peragus Floating Mines -- Active Homing Approach + 2x Frag Contact Detonation ([`FloatingMineCtrl`]):**
//!    Identifies retail Peragus Floating Mines (`g_floatingmin001`, `g_floatingmin002`,
//!    `g_floatingmine`, `c_minefloating`), drives hover patrol -> active homing acceleration
//!    toward the player with escalating proximity warning alarm cadence (`proximity_alarm_hz`),
//!    and violently detonates on contact with **`2x Frag Grenade`** damage (`40` base / `8d6`
//!    double-frag roll, Reflex DC `15` for half / `0` with Evasion, `6.0 m` blast radius, strong
//!    radial knockback + `StaggerSource::GrenadeBlast` handoff). Full tactical counterplay:
//!    shootable mid-approach (detonates early, potentially damaging nearby droids), Force-Pushable
//!    away (`apply_force_push(impulse)`) into enemy packs for chain explosions, or evadable.
//!
//! # Ready-to-Drop Integration (`engine/render/src/redeemed_playtest.rs`)
//!
//! ```ignore
//! use tsl_render::peragus_hazards::{
//!     FireSuppressionTurretCtrl, FloatingMineCtrl, FloatingMineTickInput, TurretTickInput,
//!     is_fire_suppression_turret_ex, is_floating_mine_ex,
//! };
//!
//! // 1. Inside `if e.is_turret`:
//! if let Some(turret) = self.fire_turrets.get_mut(&e_id) {
//!     if turret.suppress_blaster_bolts() {
//!         let out = turret.tick(dt, &TurretTickInput::new(player_pos.to_array(), e.world_los_clear, fort_save, d20));
//!         // Render cryo beam VFX when `out.beam_active`, apply `out.movement_speed_mult`, `out.cryo_damage_this_tick`.
//!         continue; // NEVER fire blaster bolts!
//!     }
//! }
//!
//! // 2. Inside enemy update loop for floating mines:
//! if let Some(mine) = self.floating_mines.get_mut(&e_id) {
//!     let out = mine.tick(dt, &FloatingMineTickInput::new(player_pos.to_array(), e.world_los_clear, rng_seed));
//!     e.pos = Vec3::from(out.position);
//!     if let Some(blast) = out.blast_event {
//!         self.apply_floating_mine_blast(blast, scene, play);
//!     }
//! }
//! ```

use tsl_rules::stagger::{SaveKind, StaggerSource, resolve_stagger};

// ============================================================================
// 1. Verified Retail KOTOR II Constants & Classifiers
// ============================================================================

/// Retail KOTOR II Frag Grenade base blast damage (matches `redeemed_playtest.rs`
/// `GrenadeKind::Frag => (20, 15, false)`).
pub const RETAIL_FRAG_GRENADE_BASE_DAMAGE: i32 = 20;

/// Retail KOTOR II Frag Grenade Reflex Save DC (half damage on save; 0 with Evasion).
pub const RETAIL_FRAG_GRENADE_REFLEX_DC: i32 = 15;

/// Floating Mine contact detonation multiplier (`2x Frag Grenade`, Entry #104 #2).
pub const FLOATING_MINE_DAMAGE_MULT: i32 = 2;

/// Floating Mine base blast damage (`20 * 2 = 40`).
pub const FLOATING_MINE_BASE_DAMAGE: i32 =
    RETAIL_FRAG_GRENADE_BASE_DAMAGE * FLOATING_MINE_DAMAGE_MULT;

/// Floating Mine double-Frag dice expression (`4d6 * 2 = 8d6`, range `8..=48`, mean `28`).
pub const FLOATING_MINE_DOUBLE_FRAG_DICE: (u8, u8) = (8, 6);

/// Default Floating Mine detonation blast radius (meters).
pub const FLOATING_MINE_BLAST_RADIUS_M: f32 = 6.0;

/// Minimum movement speed multiplier while at full cryo chill right before freeze (`0.45x`).
pub const CRYO_CHILL_MIN_SPEED_MULT: f32 = 0.45;

/// Fortitude Save DC to resist Carbonite/Cryo Freeze when chill buildup reaches `1.0`.
pub const CRYO_FREEZE_FORTITUDE_DC: i32 = 14;

const _: () = {
    assert!(RETAIL_FRAG_GRENADE_BASE_DAMAGE == 20);
    assert!(FLOATING_MINE_BASE_DAMAGE == 40);
    assert!(FLOATING_MINE_DOUBLE_FRAG_DICE.0 == 8 && FLOATING_MINE_DOUBLE_FRAG_DICE.1 == 6);
    assert!(RETAIL_FRAG_GRENADE_REFLEX_DC == 15);
    assert!(CRYO_CHILL_MIN_SPEED_MULT > 0.0 && CRYO_CHILL_MIN_SPEED_MULT < 1.0);
};

#[inline]
fn dist_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[inline]
fn normalize_3d(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-5 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [1.0, 0.0, 0.0]
    }
}

#[inline]
fn dot_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross_3d(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn point_to_segment_dist_3d(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> (f32, [f32; 3]) {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ab_sq = dot_3d(ab, ab);
    if ab_sq <= 1e-8 {
        return (dist_3d(p, a), a);
    }
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let t = (dot_3d(ap, ab) / ab_sq).clamp(0.0, 1.0);
    let closest = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    (dist_3d(p, closest), closest)
}

/// Returns `true` for any Peragus Mining Facility module (`101per` through `106per`).
#[must_use]
pub fn is_peragus_module(area_resref: &str) -> bool {
    let m = area_resref.trim().to_ascii_lowercase();
    matches!(
        m.as_str(),
        "101per" | "102per" | "103per" | "104per" | "105per" | "106per"
    )
}

/// Returns `true` for Peragus interior modules hosting Fire Suppression Turrets (`102per`-`105per`).
#[must_use]
pub fn is_peragus_fire_suppression_module(area_resref: &str) -> bool {
    let m = area_resref.trim().to_ascii_lowercase();
    matches!(m.as_str(), "102per" | "103per" | "104per" | "105per")
}

/// Authoritative classifier identifying Peragus Fire Suppression Turrets that MUST fire
/// **Ice / Carbonite Cryo Beams ONLY** (strictly zero blaster/bullet bolts).
///
/// Matches:
/// - Retail Peragus `g_turretbl010` / `G_TURRETBL002` (`"Automated Fire Extinguisher"`),
///   any `c_turret*` or `*turret*` inside Peragus `102per`-`105per`.
/// - Any explicit fire-suppression / extinguisher / cryo-turret tag or template anywhere.
/// - Does NOT misclassify non-Peragus blaster defense turrets (e.g. Telos `232tel` `c_turret01`).
#[must_use]
pub fn is_fire_suppression_turret(area_resref: &str, tag: &str, template: &str) -> bool {
    is_fire_suppression_turret_ex(area_resref, tag, template, "", "")
}

/// Extended Fire Suppression Turret classifier also checking optional display name & model name.
#[must_use]
pub fn is_fire_suppression_turret_ex(
    area_resref: &str,
    tag: &str,
    template: &str,
    display_name: &str,
    model_name: &str,
) -> bool {
    let tl = tag.trim().to_ascii_lowercase();
    let tpl = template.trim().to_ascii_lowercase();
    let nl = display_name.trim().to_ascii_lowercase();
    let ml = model_name.trim().to_ascii_lowercase();

    let explicit_fire_supp = [tl.as_str(), tpl.as_str(), nl.as_str()]
        .into_iter()
        .any(|s| {
            s.contains("fire_supp")
                || s.contains("firesupp")
                || s.contains("fire_ext")
                || s.contains("extinguish")
                || s.contains("fire suppression")
                || s.contains("fire extinguisher")
                || s.contains("freeze ray")
                || s.contains("cryo_turret")
                || s.contains("carbonite_turret")
        });
    if explicit_fire_supp {
        return true;
    }

    // Retail `105per` `g_assassindrd007` ("Fire Suppression Droid Mark I{Freeze Ray}") uses a
    // repurposed mining-droid template specifically in Peragus Dormitories (`105per`).
    if area_resref.trim().eq_ignore_ascii_case("105per") && tpl == "g_assassindrd007" {
        return true;
    }

    // Retail `g_turretbl010` ("Automated Fire Extinguisher") or any turret in Peragus 102per-105per.
    if is_peragus_fire_suppression_module(area_resref) {
        let is_turret_id = tl.contains("turret")
            || tpl.contains("turret")
            || ml.starts_with("c_turret")
            || nl.contains("turret");
        if is_turret_id {
            return true;
        }
    }

    false
}

/// Authoritative classifier identifying Peragus Floating Mines (`g_floatingmin001`,
/// `g_floatingmin002`, `g_floatingmine`, `c_minefloating`, `fltmine*`).
///
/// Strictly excludes regular Mining Droids (`g_droid_mine_*`, `c_drdmine*`, `g_assassindrd*`)
/// and stationary floor trap mines (`g_t_trap*`).
#[must_use]
pub fn is_floating_mine(area_resref: &str, tag: &str, template: &str) -> bool {
    is_floating_mine_ex(area_resref, tag, template, "", "")
}

/// Extended Floating Mine classifier also inspecting optional display name and `.mdl` model name.
#[must_use]
pub fn is_floating_mine_ex(
    _area_resref: &str,
    tag: &str,
    template: &str,
    display_name: &str,
    model_name: &str,
) -> bool {
    let tl = tag.trim().to_ascii_lowercase();
    let tpl = template.trim().to_ascii_lowercase();
    let nl = display_name.trim().to_ascii_lowercase();
    let ml = model_name.trim().to_ascii_lowercase();

    // Exclude stationary floor traps & non-floating mining droids.
    if tpl.starts_with("g_t_trap")
        || tl.starts_with("g_t_trap")
        || tpl.starts_with("g_droid_mine")
        || tpl.starts_with("c_drdmine")
    {
        return false;
    }

    tl.contains("floatingmin")
        || tl.contains("floating_mine")
        || tl.contains("fltmine")
        || tl.contains("floatmine")
        || tpl.contains("floatingmin")
        || tpl.contains("floating_mine")
        || tpl.contains("fltmine")
        || tpl.contains("floatmine")
        || ml.starts_with("c_minefloating")
        || nl.contains("floating mine")
}

// ============================================================================
// 2. Peragus Fire Suppression Turret -- Cryo / Carbonite Ice Beam ONLY
// ============================================================================

/// Enforced weapon policy for Fire Suppression Turrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TurretAttackPolicy {
    /// Strictly Cryo / Carbonite Ice Beam only -- ZERO blaster or bullet bolts permitted.
    CryoBeamOnly,
}

/// Configuration for [`FireSuppressionTurretCtrl`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireSuppressionTurretConfig {
    pub acquire_range_m: f32,
    pub beam_range_m: f32,
    pub spinup_s: f32,
    pub max_burst_s: f32,
    pub cooldown_s: f32,
    /// Maximum angular sweep speed (radians/sec) so players can sprint/evade or duck behind cover.
    pub max_sweep_rad_s: f32,
    /// Beam hit cone cosine threshold (`cos(14 deg) ~ 0.970`).
    pub beam_hit_cone_cos: f32,
    /// Chill buildup per second while caught inside the cryo beam with unobstructed LOS.
    pub chill_buildup_per_s: f32,
    /// Chill decay per second while out of beam, behind cover, or turret deactivated.
    pub chill_decay_per_s: f32,
    /// Cryo beam damage per second while hitting target.
    pub cryo_dps: f32,
    /// Duration (seconds) of Carbonite/Cryo Freeze on failed Fortitude save.
    pub freeze_duration_s: f32,
    /// Fortitude Save DC against Carbonite/Cryo Freeze at `chill == 1.0`.
    pub freeze_fortitude_dc: i32,
    /// Post-thaw / post-resist grace immunity (seconds) preventing infinite freeze-lock.
    pub thaw_immunity_s: f32,
}

impl Default for FireSuppressionTurretConfig {
    fn default() -> Self {
        Self {
            acquire_range_m: 16.0,
            beam_range_m: 17.5,
            spinup_s: 0.85,
            max_burst_s: 4.5,
            cooldown_s: 1.80,
            max_sweep_rad_s: 1.05,
            beam_hit_cone_cos: 0.965,
            chill_buildup_per_s: 0.55,
            chill_decay_per_s: 0.35,
            cryo_dps: 6.0,
            freeze_duration_s: 3.2,
            freeze_fortitude_dc: CRYO_FREEZE_FORTITUDE_DC,
            thaw_immunity_s: 2.5,
        }
    }
}

/// Runtime state of a Peragus Fire Suppression Turret.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FireSuppressionTurretState {
    Idle,
    SpinningUp {
        remaining_s: f32,
        target_pos: [f32; 3],
    },
    FiringCryoBeam {
        beam_origin: [f32; 3],
        beam_dir: [f32; 3],
        beam_range_m: f32,
        sweep_angular_vel_rad_s: f32,
        active_s: f32,
    },
    CoolingDown {
        remaining_s: f32,
    },
    Deactivated,
}

/// Per-frame target telemetry passed to [`FireSuppressionTurretCtrl::tick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurretTickInput {
    pub target_pos: [f32; 3],
    /// True when unobstructed by pillars, bulkheads, or closed doors.
    pub has_los: bool,
    pub target_fortitude_save: i32,
    /// Deterministic d20 roll (`1..=20`) used if chill crosses `1.0` this tick.
    pub save_d20_roll: u8,
}

impl TurretTickInput {
    #[must_use]
    pub const fn new(
        target_pos: [f32; 3],
        has_los: bool,
        target_fortitude_save: i32,
        save_d20_roll: u8,
    ) -> Self {
        Self {
            target_pos,
            has_los,
            target_fortitude_save,
            save_d20_roll,
        }
    }
}

/// Result of a Carbonite/Cryo Freeze Fortitude save check when chill reaches `1.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryoFreezeSaveOutcome {
    None,
    Frozen { d20_roll: u8, total: i32, dc: i32 },
    Resisted { d20_roll: u8, total: i32, dc: i32 },
}

/// Per-frame output returned by [`FireSuppressionTurretCtrl::tick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurretTickOutput {
    pub state: FireSuppressionTurretState,
    pub spinup_telegraph_active: bool,
    pub beam_active: bool,
    pub beam_origin: [f32; 3],
    pub beam_dir: [f32; 3],
    pub beam_range_m: f32,
    pub sweep_angular_vel_rad_s: f32,
    pub target_hit_by_beam: bool,
    /// Accumulated cryo chill `[0.0, 1.0]`.
    pub chill: f32,
    /// Movement speed multiplier (`1.0` warm -> `0.45` full chill -> `0.0` frozen).
    pub movement_speed_mult: f32,
    /// Remaining Carbonite/Cryo Freeze lock duration (`0.0` when not frozen).
    pub frozen_s: f32,
    /// Cryo damage tick accrued this frame (integer HP to subtract, if `> 0`).
    pub cryo_damage_this_tick: i32,
    pub freeze_save_outcome: CryoFreezeSaveOutcome,
}

/// Authoritative controller for a single Peragus Fire Suppression Turret (Ice Beams ONLY).
#[derive(Clone, Debug, PartialEq)]
pub struct FireSuppressionTurretCtrl {
    pub sim_id: u32,
    pub origin: [f32; 3],
    pub config: FireSuppressionTurretConfig,
    pub state: FireSuppressionTurretState,
    beam_dir: [f32; 3],
    chill: f32,
    frozen_s: f32,
    thaw_immunity_s: f32,
    cryo_dps_accum: f32,
    los_lost_s: f32,
}

impl FireSuppressionTurretCtrl {
    #[must_use]
    pub fn new(sim_id: u32, origin: [f32; 3], initial_yaw_rad: f32, config: FireSuppressionTurretConfig) -> Self {
        Self {
            sim_id,
            origin,
            config,
            state: FireSuppressionTurretState::Idle,
            beam_dir: [initial_yaw_rad.cos(), initial_yaw_rad.sin(), 0.0],
            chill: 0.0,
            frozen_s: 0.0,
            thaw_immunity_s: 0.0,
            cryo_dps_accum: 0.0,
            los_lost_s: 0.0,
        }
    }

    /// Strict attack policy invariant: Peragus Fire Suppression Turrets fire Cryo Beams ONLY.
    #[inline]
    #[must_use]
    pub const fn allowed_attacks(&self) -> TurretAttackPolicy {
        TurretAttackPolicy::CryoBeamOnly
    }

    /// Strict bullet/blaster suppression invariant: ALWAYS `true` (zero blaster bolts ever!).
    #[inline]
    #[must_use]
    pub const fn suppress_blaster_bolts(&self) -> bool {
        true
    }

    #[inline]
    #[must_use]
    pub const fn chill(&self) -> f32 {
        self.chill
    }

    #[inline]
    #[must_use]
    pub const fn frozen_s(&self) -> f32 {
        self.frozen_s
    }

    #[inline]
    #[must_use]
    pub const fn is_deactivated(&self) -> bool {
        matches!(self.state, FireSuppressionTurretState::Deactivated)
    }

    /// Current target movement speed multiplier (`1.0` -> `0.45` at full chill, `0.0` while frozen).
    #[must_use]
    pub fn movement_speed_mult(&self) -> f32 {
        if self.frozen_s > 0.0 {
            return 0.0;
        }
        let c = self.chill.clamp(0.0, 1.0);
        1.0 - c * (1.0 - CRYO_CHILL_MIN_SPEED_MULT)
    }

    /// Shuts down the turret via Peragus security terminal (immediately kills beam & starts thaw).
    pub fn deactivate_by_terminal(&mut self) {
        self.state = FireSuppressionTurretState::Deactivated;
        self.frozen_s = 0.0;
        self.cryo_dps_accum = 0.0;
        self.los_lost_s = 0.0;
    }

    /// Marks the turret destroyed in combat (immediately kills beam & starts thaw).
    pub fn mark_destroyed(&mut self) {
        self.deactivate_by_terminal();
    }

    /// Breaks active Carbonite/Cryo Freeze via Force power / evade-break counterplay.
    pub fn break_freeze_by_force_or_evade(&mut self) -> bool {
        if self.frozen_s > 0.0 {
            self.frozen_s = 0.0;
            self.chill = self.chill.min(0.35);
            self.thaw_immunity_s = self.config.thaw_immunity_s;
            true
        } else {
            false
        }
    }

    /// Heavy damage (`>= 12` HP) shatters Carbonite/Cryo Freeze early.
    pub fn on_frozen_target_damaged(&mut self, damage: i32) -> bool {
        if self.frozen_s > 0.0 && damage >= 12 {
            self.frozen_s = 0.0;
            self.chill = self.chill.min(0.40);
            self.thaw_immunity_s = self.config.thaw_immunity_s;
            true
        } else {
            false
        }
    }

    /// Steps turret tracking, cryo beam sweep, chill buildup/decay, and Fortitude-gated freeze.
    pub fn tick(&mut self, dt: f32, input: &TurretTickInput) -> TurretTickOutput {
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        let dist = dist_3d(self.origin, input.target_pos);
        let desired_dir = normalize_3d([
            input.target_pos[0] - self.origin[0],
            input.target_pos[1] - self.origin[1],
            input.target_pos[2] - self.origin[2],
        ]);

        if self.thaw_immunity_s > 0.0 {
            self.thaw_immunity_s = (self.thaw_immunity_s - safe_dt).max(0.0);
        }
        if self.frozen_s > 0.0 {
            self.frozen_s = (self.frozen_s - safe_dt).max(0.0);
            if self.frozen_s <= 0.0 {
                self.chill = 0.35;
                self.thaw_immunity_s = self.config.thaw_immunity_s;
            }
        }

        let mut spinup_telegraph_active = false;
        let mut beam_active = false;
        let mut sweep_angular_vel_rad_s = 0.0;
        let mut target_hit_by_beam = false;

        match self.state {
            FireSuppressionTurretState::Deactivated => {}
            FireSuppressionTurretState::Idle => {
                if input.has_los && dist <= self.config.acquire_range_m {
                    self.beam_dir = desired_dir;
                    self.los_lost_s = 0.0;
                    self.state = FireSuppressionTurretState::SpinningUp {
                        remaining_s: self.config.spinup_s,
                        target_pos: input.target_pos,
                    };
                    spinup_telegraph_active = true;
                }
            }
            FireSuppressionTurretState::SpinningUp { mut remaining_s, .. } => {
                if !input.has_los || dist > self.config.beam_range_m {
                    self.state = FireSuppressionTurretState::Idle;
                } else {
                    self.beam_dir = step_direction_towards(
                        self.beam_dir,
                        desired_dir,
                        self.config.max_sweep_rad_s * 1.4 * safe_dt,
                    );
                    remaining_s -= safe_dt;
                    if remaining_s <= 0.0 {
                        beam_active = true;
                        self.los_lost_s = 0.0;
                        self.state = FireSuppressionTurretState::FiringCryoBeam {
                            beam_origin: self.origin,
                            beam_dir: self.beam_dir,
                            beam_range_m: self.config.beam_range_m,
                            sweep_angular_vel_rad_s: 0.0,
                            active_s: 0.0,
                        };
                    } else {
                        spinup_telegraph_active = true;
                        self.state = FireSuppressionTurretState::SpinningUp {
                            remaining_s,
                            target_pos: input.target_pos,
                        };
                    }
                }
            }
            FireSuppressionTurretState::FiringCryoBeam { mut active_s, .. } => {
                active_s += safe_dt;
                let prev_dir = self.beam_dir;
                if input.has_los {
                    self.los_lost_s = 0.0;
                    self.beam_dir = step_direction_towards(
                        self.beam_dir,
                        desired_dir,
                        self.config.max_sweep_rad_s * safe_dt,
                    );
                } else {
                    self.los_lost_s += safe_dt;
                }
                let cos_step = dot_3d(prev_dir, self.beam_dir).clamp(-1.0, 1.0);
                if safe_dt > 1e-5 {
                    sweep_angular_vel_rad_s = cos_step.acos() / safe_dt;
                }

                if active_s >= self.config.max_burst_s || self.los_lost_s >= 1.10 {
                    self.state = FireSuppressionTurretState::CoolingDown {
                        remaining_s: self.config.cooldown_s,
                    };
                } else {
                    beam_active = true;
                    if input.has_los
                        && dist <= self.config.beam_range_m
                        && dot_3d(self.beam_dir, desired_dir) >= self.config.beam_hit_cone_cos
                    {
                        target_hit_by_beam = true;
                    }
                    self.state = FireSuppressionTurretState::FiringCryoBeam {
                        beam_origin: self.origin,
                        beam_dir: self.beam_dir,
                        beam_range_m: self.config.beam_range_m,
                        sweep_angular_vel_rad_s,
                        active_s,
                    };
                }
            }
            FireSuppressionTurretState::CoolingDown { mut remaining_s } => {
                remaining_s -= safe_dt;
                if remaining_s <= 0.0 {
                    self.state = FireSuppressionTurretState::Idle;
                } else {
                    self.state = FireSuppressionTurretState::CoolingDown { remaining_s };
                }
            }
        }

        // Progressive chill buildup when hit by beam, clean decay when behind cover or deactivated.
        let mut cryo_damage_this_tick = 0;
        let mut freeze_save_outcome = CryoFreezeSaveOutcome::None;
        if target_hit_by_beam {
            self.chill = (self.chill + self.config.chill_buildup_per_s * safe_dt).clamp(0.0, 1.0);
            self.cryo_dps_accum += self.config.cryo_dps * safe_dt;
            if self.cryo_dps_accum >= 1.0 {
                let whole = self.cryo_dps_accum.floor() as i32;
                self.cryo_dps_accum -= whole as f32;
                cryo_damage_this_tick = whole;
            }
            if self.chill >= 1.0 && self.frozen_s <= 0.0 && self.thaw_immunity_s <= 0.0 {
                let save_res = resolve_stagger(
                    StaggerSource::ForceWaveImpact,
                    SaveKind::Fortitude,
                    input.save_d20_roll,
                    input.target_fortitude_save,
                    self.config.freeze_fortitude_dc,
                    false,
                    false,
                );
                if !save_res.staggered {
                    self.chill = 0.65;
                    self.thaw_immunity_s = self.config.thaw_immunity_s * 0.8;
                    freeze_save_outcome = CryoFreezeSaveOutcome::Resisted {
                        d20_roll: save_res.d20_roll,
                        total: save_res.save_total,
                        dc: save_res.dc,
                    };
                } else {
                    self.frozen_s = self.config.freeze_duration_s;
                    freeze_save_outcome = CryoFreezeSaveOutcome::Frozen {
                        d20_roll: save_res.d20_roll,
                        total: save_res.save_total,
                        dc: save_res.dc,
                    };
                }
            }
        } else if self.frozen_s <= 0.0 {
            self.chill = (self.chill - self.config.chill_decay_per_s * safe_dt).max(0.0);
            self.cryo_dps_accum = 0.0;
        }

        TurretTickOutput {
            state: self.state,
            spinup_telegraph_active,
            beam_active,
            beam_origin: self.origin,
            beam_dir: self.beam_dir,
            beam_range_m: self.config.beam_range_m,
            sweep_angular_vel_rad_s,
            target_hit_by_beam,
            chill: self.chill,
            movement_speed_mult: self.movement_speed_mult(),
            frozen_s: self.frozen_s,
            cryo_damage_this_tick,
            freeze_save_outcome,
        }
    }
}

fn step_direction_towards(cur: [f32; 3], target: [f32; 3], max_angle_rad: f32) -> [f32; 3] {
    if !max_angle_rad.is_finite() || max_angle_rad <= 0.0 {
        return normalize_3d(cur);
    }
    let a = normalize_3d(cur);
    let b = normalize_3d(target);
    let dot = dot_3d(a, b).clamp(-1.0, 1.0);
    let angle = dot.acos();
    if angle <= max_angle_rad || angle <= 1e-5 {
        return b;
    }
    let raw_axis = cross_3d(a, b);
    let raw_len_sq = dot_3d(raw_axis, raw_axis);
    let axis = if dot < -0.999 || raw_len_sq < 1e-8 {
        // Antiparallel (180 deg behind turret): construct a unit axis strictly orthogonal to `a`
        // that sweeps horizontally around the turret (falling back to +Y when pointing along Z)
        // so even sloped 180-deg turns rotate at exact `max_angle_rad` without gimbal deadlock!
        let side = cross_3d([0.0, 0.0, 1.0], a);
        if dot_3d(side, side) > 1e-6 {
            normalize_3d(cross_3d(a, normalize_3d(side)))
        } else {
            [0.0, 1.0, 0.0]
        }
    } else {
        normalize_3d(raw_axis)
    };
    let (sin_t, cos_t) = max_angle_rad.sin_cos();
    let k_cross_a = cross_3d(axis, a);
    let k_dot_a = dot_3d(axis, a);
    normalize_3d([
        a[0] * cos_t + k_cross_a[0] * sin_t + axis[0] * k_dot_a * (1.0 - cos_t),
        a[1] * cos_t + k_cross_a[1] * sin_t + axis[1] * k_dot_a * (1.0 - cos_t),
        a[2] * cos_t + k_cross_a[2] * sin_t + axis[2] * k_dot_a * (1.0 - cos_t),
    ])
}

// ============================================================================
// 3. Peragus Floating Mines -- Homing Approach + 2x Frag Contact Detonation
// ============================================================================

/// Configuration for [`FloatingMineCtrl`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingMineConfig {
    pub aggro_radius_m: f32,
    pub leash_radius_m: f32,
    pub contact_radius_m: f32,
    pub blast_radius_m: f32,
    pub max_speed_mps: f32,
    pub accel_mps2: f32,
    pub hover_height_m: f32,
    pub hover_bob_amp_m: f32,
    pub hover_bob_hz: f32,
    pub base_damage: i32,
    pub reflex_dc: i32,
    pub knockback_mps: f32,
    pub min_alarm_hz: f32,
    pub max_alarm_hz: f32,
    pub hp_to_detonate_on_shot: i32,
}

impl Default for FloatingMineConfig {
    fn default() -> Self {
        Self {
            aggro_radius_m: 13.5,
            leash_radius_m: 26.0,
            contact_radius_m: 1.35,
            blast_radius_m: FLOATING_MINE_BLAST_RADIUS_M,
            max_speed_mps: 4.6,
            accel_mps2: 7.5,
            hover_height_m: 1.15,
            hover_bob_amp_m: 0.14,
            hover_bob_hz: 1.35,
            base_damage: FLOATING_MINE_BASE_DAMAGE,
            reflex_dc: RETAIL_FRAG_GRENADE_REFLEX_DC,
            knockback_mps: 8.5,
            min_alarm_hz: 1.5,
            max_alarm_hz: 9.0,
            hp_to_detonate_on_shot: 1,
        }
    }
}

/// Lifecycle state of a Peragus Floating Mine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloatingMineState {
    HoverPatrol {
        phase_s: f32,
    },
    Homing {
        velocity: [f32; 3],
        phase_s: f32,
        alarm_hz: f32,
    },
    PushedBack {
        velocity: [f32; 3],
        remaining_s: f32,
        friendly_fire_armed: bool,
    },
    Detonated,
}

/// Reason a Floating Mine detonated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MineDetonationReason {
    ContactWithTarget,
    ShotMidApproach,
    ForcePushCollision,
    ChainExplosion,
}

/// Deterministic `8d6` (`4d6 * 2`) double-Frag damage roll for a Floating Mine blast.
#[must_use]
pub fn roll_double_frag_damage(mut seed: u32) -> i32 {
    if seed == 0 {
        seed = 0x51a7_9b3d;
    }
    let mut total = 0i32;
    for _ in 0..FLOATING_MINE_DOUBLE_FRAG_DICE.0 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let die = ((seed >> 16) % u32::from(FLOATING_MINE_DOUBLE_FRAG_DICE.1)) as i32 + 1;
        total += die;
    }
    total
}

/// Resolves Floating Mine `2x Frag` blast damage at `dist_m` with smooth radial falloff
/// (`100%` point-blank -> `50%` at rim) and KOTOR II Reflex save (`DC 15` default, half on save;
/// `0` with Evasion). Returns `(damage, reflex_saved)`.
#[must_use]
pub fn resolve_floating_mine_blast_damage(
    dist_m: f32,
    blast_radius_m: f32,
    base_damage: i32,
    reflex_save_bonus: i32,
    d20_roll: u8,
    has_evasion: bool,
) -> (i32, bool) {
    resolve_floating_mine_blast_damage_with_dc(
        dist_m,
        blast_radius_m,
        base_damage,
        RETAIL_FRAG_GRENADE_REFLEX_DC,
        reflex_save_bonus,
        d20_roll,
        has_evasion,
    )
}

/// Resolves Floating Mine blast damage honoring an explicit `reflex_dc` (e.g. from
/// [`FloatingMineConfig::reflex_dc`] or [`FloatingMineBlastEvent::reflex_dc`]).
///
/// Non-finite or negative `dist_m` / `blast_radius_m` cleanly return `(0, false)`.
#[must_use]
pub fn resolve_floating_mine_blast_damage_with_dc(
    dist_m: f32,
    blast_radius_m: f32,
    base_damage: i32,
    reflex_dc: i32,
    reflex_save_bonus: i32,
    d20_roll: u8,
    has_evasion: bool,
) -> (i32, bool) {
    if !dist_m.is_finite()
        || !blast_radius_m.is_finite()
        || blast_radius_m <= 0.0
        || dist_m < 0.0
        || dist_m > blast_radius_m
        || base_damage <= 0
    {
        return (0, false);
    }
    let frac = (dist_m / blast_radius_m).clamp(0.0, 1.0);
    let falloff = 1.0 - 0.50 * frac;
    let scaled = ((base_damage as f32) * falloff).round().max(1.0) as i32;
    let roll = d20_roll.clamp(1, 20);
    let dc = reflex_dc.max(1);
    let total = i32::from(roll) + reflex_save_bonus;
    let saved = roll == 20 || (roll != 1 && total >= dc);
    let final_dmg = if saved {
        if has_evasion { 0 } else { (scaled / 2).max(1) }
    } else {
        scaled
    };
    (final_dmg, saved)
}

/// Authoritative detonation event emitted once when a Floating Mine explodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingMineBlastEvent {
    pub sim_id: u32,
    pub origin: [f32; 3],
    pub blast_radius_m: f32,
    /// Authoritative `2x Frag Grenade` base damage (`40`).
    pub base_damage: i32,
    /// Deterministic `8d6` (`4d6 * 2`) rolled variant for d20 variance callers.
    pub rolled_double_frag_damage: i32,
    pub reflex_dc: i32,
    pub knockback_mps: f32,
    pub stagger_source: StaggerSource,
    /// True so shooting or Force-Pushing a mine into droids blasts enemies too!
    pub can_damage_enemies: bool,
    pub trigger_reason: MineDetonationReason,
}

impl FloatingMineBlastEvent {
    /// Resolves blast damage for an actor at `dist_m` honoring this event's configured `reflex_dc`.
    #[must_use]
    pub fn resolve_damage_at(
        &self,
        dist_m: f32,
        reflex_save_bonus: i32,
        d20_roll: u8,
        has_evasion: bool,
    ) -> (i32, bool) {
        resolve_floating_mine_blast_damage_with_dc(
            dist_m,
            self.blast_radius_m,
            self.base_damage,
            self.reflex_dc,
            reflex_save_bonus,
            d20_roll,
            has_evasion,
        )
    }
}

/// Per-frame environment snapshot passed into [`FloatingMineCtrl::tick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingMineTickInput {
    pub target_pos: [f32; 3],
    pub has_los: bool,
    /// Ground elevation under the mine for obstacle/floor hover clearance.
    pub ground_z: f32,
    /// True when the mine hit a solid wall/obstacle or another hostile while Force-Pushed.
    pub collided_with_obstacle_or_enemy: bool,
    pub rng_seed: u32,
}

impl FloatingMineTickInput {
    #[must_use]
    pub const fn new(target_pos: [f32; 3], has_los: bool, ground_z: f32, rng_seed: u32) -> Self {
        Self {
            target_pos,
            has_los,
            ground_z,
            collided_with_obstacle_or_enemy: false,
            rng_seed,
        }
    }

    #[must_use]
    pub const fn with_collision(mut self, collided: bool) -> Self {
        self.collided_with_obstacle_or_enemy = collided;
        self
    }
}

/// Per-frame motion, proximity alarm, and detonation output from [`FloatingMineCtrl::tick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingMineTickOutput {
    pub state: FloatingMineState,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    /// Escalating proximity warning beep cadence in Hz (`0.0` while idle patrol).
    pub proximity_alarm_hz: f32,
    /// Fires on frames where a warning beep pulse triggers.
    pub alarm_pulse_fired: bool,
    pub blast_event: Option<FloatingMineBlastEvent>,
}

/// Authoritative controller for a single Peragus Floating Mine.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingMineCtrl {
    pub sim_id: u32,
    pub home_pos: [f32; 3],
    pub pos: [f32; 3],
    pub config: FloatingMineConfig,
    pub state: FloatingMineState,
    alarm_phase: f32,
}

impl FloatingMineCtrl {
    #[must_use]
    pub fn new(sim_id: u32, home_pos: [f32; 3], config: FloatingMineConfig) -> Self {
        let mut start = home_pos;
        start[2] = home_pos[2] + config.hover_height_m;
        Self {
            sim_id,
            home_pos,
            pos: start,
            config,
            state: FloatingMineState::HoverPatrol { phase_s: 0.0 },
            alarm_phase: 0.0,
        }
    }

    #[inline]
    #[must_use]
    pub const fn is_detonated(&self) -> bool {
        matches!(self.state, FloatingMineState::Detonated)
    }

    /// Tactical counterplay: player shoots the floating mine mid-approach, detonating it early
    /// at its current position (capable of blasting nearby mining droids!).
    pub fn detonate_by_weapon_hit(
        &mut self,
        damage: i32,
        rng_seed: u32,
    ) -> Option<FloatingMineBlastEvent> {
        if self.is_detonated() || damage < self.config.hp_to_detonate_on_shot {
            return None;
        }
        Some(self.emit_detonation(MineDetonationReason::ShotMidApproach, rng_seed))
    }

    /// Tactical counterplay: detonates immediately due to an adjacent mine or grenade explosion.
    pub fn detonate_by_chain_explosion(&mut self, rng_seed: u32) -> Option<FloatingMineBlastEvent> {
        if self.is_detonated() {
            return None;
        }
        Some(self.emit_detonation(MineDetonationReason::ChainExplosion, rng_seed))
    }

    /// Tactical counterplay: Force Push / Whirlwind / Wave launches the mine away along `impulse`,
    /// arming it to detonate on collision with enemies or walls for chain explosions!
    pub fn apply_force_push(&mut self, impulse: [f32; 3], duration_s: f32) -> bool {
        if self.is_detonated() {
            return false;
        }
        let mag_sq = impulse[0] * impulse[0] + impulse[1] * impulse[1] + impulse[2] * impulse[2];
        if !mag_sq.is_finite() || mag_sq < 1e-4 {
            return false;
        }
        let safe_duration = if duration_s.is_finite() {
            duration_s.clamp(0.20, 1.50)
        } else {
            0.55
        };
        self.state = FloatingMineState::PushedBack {
            velocity: impulse,
            remaining_s: safe_duration,
            friendly_fire_armed: true,
        };
        true
    }

    /// Steps hover patrol, active homing approach, Force-Push flight, and contact detonation.
    pub fn tick(&mut self, dt: f32, input: &FloatingMineTickInput) -> FloatingMineTickOutput {
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if self.is_detonated() {
            return FloatingMineTickOutput {
                state: FloatingMineState::Detonated,
                position: self.pos,
                velocity: [0.0; 3],
                proximity_alarm_hz: 0.0,
                alarm_pulse_fired: false,
                blast_event: None,
            };
        }

        let target_hover_pos = [
            input.target_pos[0],
            input.target_pos[1],
            input.target_pos[2] + 0.95,
        ];
        let dist_to_target = dist_3d(self.pos, target_hover_pos);

        match self.state {
            FloatingMineState::Detonated => unreachable!(),
            FloatingMineState::HoverPatrol { mut phase_s } => {
                phase_s += safe_dt;
                let bob = (phase_s * self.config.hover_bob_hz * std::f32::consts::TAU).sin()
                    * self.config.hover_bob_amp_m;
                self.pos[2] = input.ground_z + self.config.hover_height_m + bob;

                if input.has_los && dist_to_target <= self.config.aggro_radius_m {
                    let alarm_hz = self.compute_alarm_hz(dist_to_target);
                    self.state = FloatingMineState::Homing {
                        velocity: [0.0; 3],
                        phase_s,
                        alarm_hz,
                    };
                    FloatingMineTickOutput {
                        state: self.state,
                        position: self.pos,
                        velocity: [0.0; 3],
                        proximity_alarm_hz: alarm_hz,
                        alarm_pulse_fired: true,
                        blast_event: None,
                    }
                } else {
                    self.state = FloatingMineState::HoverPatrol { phase_s };
                    FloatingMineTickOutput {
                        state: self.state,
                        position: self.pos,
                        velocity: [0.0; 3],
                        proximity_alarm_hz: 0.0,
                        alarm_pulse_fired: false,
                        blast_event: None,
                    }
                }
            }
            FloatingMineState::Homing {
                mut velocity,
                mut phase_s,
                ..
            } => {
                phase_s += safe_dt;
                if dist_to_target > self.config.leash_radius_m {
                    self.state = FloatingMineState::HoverPatrol { phase_s };
                    return FloatingMineTickOutput {
                        state: self.state,
                        position: self.pos,
                        velocity: [0.0; 3],
                        proximity_alarm_hz: 0.0,
                        alarm_pulse_fired: false,
                        blast_event: None,
                    };
                }

                // Smoothly accelerate toward the target with obstacle/ground hover clearance.
                let dir = normalize_3d([
                    target_hover_pos[0] - self.pos[0],
                    target_hover_pos[1] - self.pos[1],
                    0.0,
                ]);
                let desired_vx = dir[0] * self.config.max_speed_mps;
                let desired_vy = dir[1] * self.config.max_speed_mps;
                let max_dv = self.config.accel_mps2 * safe_dt;
                let dvx = (desired_vx - velocity[0]).clamp(-max_dv, max_dv);
                let dvy = (desired_vy - velocity[1]).clamp(-max_dv, max_dv);
                velocity[0] += dvx;
                velocity[1] += dvy;

                let bob = (phase_s * self.config.hover_bob_hz * std::f32::consts::TAU).sin()
                    * self.config.hover_bob_amp_m;
                let desired_z = (input.ground_z + self.config.hover_height_m + bob)
                    .max(input.ground_z + 0.55);
                velocity[2] = ((desired_z - self.pos[2]) * 4.5).clamp(-3.0, 3.0);

                let prev_pos = self.pos;
                self.pos[0] += velocity[0] * safe_dt;
                self.pos[1] += velocity[1] * safe_dt;
                self.pos[2] += velocity[2] * safe_dt;

                let (post_dist, closest_pt) =
                    point_to_segment_dist_3d(target_hover_pos, prev_pos, self.pos);
                let alarm_hz = self.compute_alarm_hz(post_dist);
                let prev_cycles = self.alarm_phase.floor();
                self.alarm_phase += alarm_hz * safe_dt;
                let alarm_pulse_fired = self.alarm_phase.floor() > prev_cycles;

                if post_dist <= self.config.contact_radius_m {
                    self.pos = closest_pt;
                    let blast = self.emit_detonation(MineDetonationReason::ContactWithTarget, input.rng_seed);
                    return FloatingMineTickOutput {
                        state: FloatingMineState::Detonated,
                        position: self.pos,
                        velocity: [0.0; 3],
                        proximity_alarm_hz: alarm_hz,
                        alarm_pulse_fired: true,
                        blast_event: Some(blast),
                    };
                }

                self.state = FloatingMineState::Homing {
                    velocity,
                    phase_s,
                    alarm_hz,
                };
                FloatingMineTickOutput {
                    state: self.state,
                    position: self.pos,
                    velocity,
                    proximity_alarm_hz: alarm_hz,
                    alarm_pulse_fired,
                    blast_event: None,
                }
            }
            FloatingMineState::PushedBack {
                mut velocity,
                mut remaining_s,
                friendly_fire_armed,
            } => {
                self.pos[0] += velocity[0] * safe_dt;
                self.pos[1] += velocity[1] * safe_dt;
                self.pos[2] = (self.pos[2] + velocity[2] * safe_dt).max(input.ground_z + 0.45);
                // Mild air drag during Force Push flight.
                let drag = (1.0 - 1.2 * safe_dt).clamp(0.2, 1.0);
                velocity[0] *= drag;
                velocity[1] *= drag;
                velocity[2] *= drag;
                remaining_s -= safe_dt;

                if friendly_fire_armed && input.collided_with_obstacle_or_enemy {
                    let blast = self.emit_detonation(MineDetonationReason::ForcePushCollision, input.rng_seed);
                    return FloatingMineTickOutput {
                        state: FloatingMineState::Detonated,
                        position: self.pos,
                        velocity: [0.0; 3],
                        proximity_alarm_hz: self.config.max_alarm_hz,
                        alarm_pulse_fired: true,
                        blast_event: Some(blast),
                    };
                }

                if remaining_s <= 0.0 {
                    let post_dist = dist_3d(self.pos, target_hover_pos);
                    let alarm_hz = self.compute_alarm_hz(post_dist);
                    self.state = FloatingMineState::Homing {
                        velocity,
                        phase_s: 0.0,
                        alarm_hz,
                    };
                } else {
                    self.state = FloatingMineState::PushedBack {
                        velocity,
                        remaining_s,
                        friendly_fire_armed,
                    };
                }
                FloatingMineTickOutput {
                    state: self.state,
                    position: self.pos,
                    velocity,
                    proximity_alarm_hz: self.config.max_alarm_hz,
                    alarm_pulse_fired: false,
                    blast_event: None,
                }
            }
        }
    }

    fn compute_alarm_hz(&self, dist_m: f32) -> f32 {
        let span = (self.config.aggro_radius_m - self.config.contact_radius_m).max(0.5);
        let closeness = (1.0 - (dist_m - self.config.contact_radius_m) / span).clamp(0.0, 1.0);
        self.config.min_alarm_hz + closeness * (self.config.max_alarm_hz - self.config.min_alarm_hz)
    }

    fn emit_detonation(
        &mut self,
        trigger_reason: MineDetonationReason,
        rng_seed: u32,
    ) -> FloatingMineBlastEvent {
        self.state = FloatingMineState::Detonated;
        FloatingMineBlastEvent {
            sim_id: self.sim_id,
            origin: self.pos,
            blast_radius_m: self.config.blast_radius_m,
            base_damage: self.config.base_damage,
            rolled_double_frag_damage: roll_double_frag_damage(rng_seed),
            reflex_dc: self.config.reflex_dc,
            knockback_mps: self.config.knockback_mps,
            stagger_source: StaggerSource::GrenadeBlast,
            can_damage_enemies: true,
            trigger_reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifiers_match_retail_peragus_turrets_and_floating_mines_without_false_positives() {
        // Retail Peragus Fire Suppression Turrets (`102per`-`105per`).
        assert!(is_fire_suppression_turret("105per", "G_TURRETBL002", "g_turretbl010"));
        assert!(is_fire_suppression_turret("102per", "c_turret01", "c_turret01"));
        assert!(is_fire_suppression_turret("103per", "fire_supp_01", "c_turret02"));
        assert!(is_fire_suppression_turret("104per", "turret_cryo", "c_turret03"));
        assert!(is_fire_suppression_turret_ex(
            "105per",
            "g_assassindrd01",
            "g_assassindrd007",
            "Fire Suppression Droid Mark I{Freeze Ray}",
            "c_drdmkone"
        ));
        // Non-Peragus blaster defense turrets MUST NOT be hijacked into ice beams!
        assert!(!is_fire_suppression_turret("232tel", "c_turret01", "c_turret01"));
        assert!(!is_fire_suppression_turret("301nar", "g_turret01", "c_turret02"));

        // Retail Peragus Floating Mines (`101per`, `103per`).
        assert!(is_floating_mine("103per", "g_floatingmine", "g_floatingmin001"));
        assert!(is_floating_mine("101per", "g_floatingmine", "g_floatingmin002"));
        assert!(is_floating_mine_ex("103per", "mine_a", "c_minefloating", "Floating Mine", "c_minefloating"));
        // Floor traps and Mining Droids MUST NOT match Floating Mines!
        assert!(!is_floating_mine("103per", "Mk2Droid1", "g_droid_mine_003"));
        assert!(!is_floating_mine("102per", "c_drdmine01", "c_drdmine01"));
        assert!(!is_floating_mine("231tel", "g_t_trap004", "g_t_trap004"));
    }

    #[test]
    fn fire_suppression_turret_enforces_cryo_beam_only_builds_chill_freezes_and_breaks_on_cover_or_terminal() {
        let mut turret = FireSuppressionTurretCtrl::new(
            501,
            [0.0, 0.0, 1.5],
            0.0,
            FireSuppressionTurretConfig::default(),
        );

        // Strict bullet-suppression invariants.
        assert_eq!(turret.allowed_attacks(), TurretAttackPolicy::CryoBeamOnly);
        assert!(turret.suppress_blaster_bolts());

        let player_pos = [8.0, 0.0, 1.5];

        // 1. Target enters sight -> Spin-up telegraph first (NO beam yet!).
        let spin = turret.tick(0.05, &TurretTickInput::new(player_pos, true, 2, 5));
        assert!(spin.spinup_telegraph_active);
        assert!(!spin.beam_active);
        assert_eq!(spin.chill, 0.0);

        // 2. Finish spin-up -> Active Cryo Beam builds chill slow toward 0.45x!
        let _ = turret.tick(0.85, &TurretTickInput::new(player_pos, true, 2, 5));
        let mid = turret.tick(1.0, &TurretTickInput::new(player_pos, true, 2, 5));
        assert!(mid.beam_active);
        assert!(mid.target_hit_by_beam);
        assert!(mid.chill > 0.50 && mid.chill < 1.0);
        assert!(mid.movement_speed_mult < 0.75 && mid.movement_speed_mult > CRYO_CHILL_MIN_SPEED_MULT);
        assert!(mid.cryo_damage_this_tick >= 5);

        // 3. Duck behind pillar (`has_los = false`) -> chill decays cleanly!
        let behind_cover = turret.tick(0.50, &TurretTickInput::new(player_pos, false, 2, 5));
        assert!(!behind_cover.target_hit_by_beam);
        assert!(behind_cover.chill < mid.chill, "breaking LOS behind cover must decay chill");

        // 4. Re-expose to beam until chill hits 1.0 with failed Fortitude save -> Carbonite Freeze!
        let mut froze = false;
        for _ in 0..20 {
            let out = turret.tick(0.20, &TurretTickInput::new(player_pos, true, 2, 3));
            if matches!(out.freeze_save_outcome, CryoFreezeSaveOutcome::Frozen { .. }) {
                assert!(out.frozen_s > 3.0);
                assert_eq!(out.movement_speed_mult, 0.0);
                froze = true;
                break;
            }
        }
        assert!(froze, "sustained cryo beam with failed Fortitude save must trigger Carbonite Freeze");

        // 5. Force/evade counterplay shatters freeze and grants thaw grace!
        assert!(turret.break_freeze_by_force_or_evade());
        assert_eq!(turret.frozen_s(), 0.0);
        assert!(turret.movement_speed_mult() > 0.70);

        // 6. Terminal deactivation immediately kills beam and allows full thaw!
        turret.deactivate_by_terminal();
        assert!(turret.is_deactivated());
        let after_off = turret.tick(2.0, &TurretTickInput::new(player_pos, true, 2, 1));
        assert!(!after_off.beam_active);
        assert!(!after_off.spinup_telegraph_active);
        assert_eq!(after_off.chill, 0.0);
        assert_eq!(after_off.movement_speed_mult, 1.0);
    }

    #[test]
    fn fire_suppression_turret_nat20_and_high_fortitude_resist_freeze() {
        let mut turret = FireSuppressionTurretCtrl::new(
            502,
            [0.0, 0.0, 1.5],
            0.0,
            FireSuppressionTurretConfig::default(),
        );
        let target = [6.0, 0.0, 1.5];
        let _ = turret.tick(0.05, &TurretTickInput::new(target, true, 0, 20));
        let _ = turret.tick(0.85, &TurretTickInput::new(target, true, 0, 20));

        let mut saw_resist = false;
        for _ in 0..15 {
            let out = turret.tick(0.20, &TurretTickInput::new(target, true, 0, 20));
            if matches!(out.freeze_save_outcome, CryoFreezeSaveOutcome::Resisted { d20_roll: 20, .. }) {
                assert_eq!(out.frozen_s, 0.0);
                saw_resist = true;
                break;
            }
        }
        assert!(saw_resist, "Natural 20 Fortitude save must resist Carbonite Freeze");
    }

    #[test]
    fn floating_mine_homes_escalates_alarm_and_detonates_with_2x_frag_damage_on_contact() {
        let mut mine = FloatingMineCtrl::new(601, [10.0, 0.0, 0.0], FloatingMineConfig::default());
        let player_pos = [0.0, 0.0, 0.0];

        // 1. Out of aggro range -> calm hover patrol, zero alarm.
        let idle = mine.tick(0.10, &FloatingMineTickInput::new([30.0, 0.0, 0.0], true, 0.0, 42));
        assert!(matches!(idle.state, FloatingMineState::HoverPatrol { .. }));
        assert_eq!(idle.proximity_alarm_hz, 0.0);

        // 2. Player enters aggro range -> switches to Homing and accelerates inward with rising alarm!
        let aggro = mine.tick(0.05, &FloatingMineTickInput::new(player_pos, true, 0.0, 42));
        assert!(matches!(aggro.state, FloatingMineState::Homing { .. }));
        let initial_alarm = aggro.proximity_alarm_hz;
        assert!(initial_alarm >= 1.5);

        let mut max_alarm = initial_alarm;
        let mut blast = None;
        for step_idx in 0..120 {
            let out = mine.tick(
                0.05,
                &FloatingMineTickInput::new(player_pos, true, 0.0, 100 + step_idx),
            );
            if out.proximity_alarm_hz > max_alarm {
                max_alarm = out.proximity_alarm_hz;
            }
            if let Some(ev) = out.blast_event {
                blast = Some(ev);
                break;
            }
        }

        let ev = blast.expect("homing floating mine must reach contact detonation");
        assert!(max_alarm > initial_alarm + 3.0, "alarm cadence must escalate near contact");
        assert_eq!(ev.trigger_reason, MineDetonationReason::ContactWithTarget);
        assert_eq!(ev.base_damage, FLOATING_MINE_BASE_DAMAGE);
        assert_eq!(ev.base_damage, RETAIL_FRAG_GRENADE_BASE_DAMAGE * 2);
        assert_eq!(ev.reflex_dc, 15);
        assert!((ev.blast_radius_m - 6.0).abs() < 1e-4);
        assert_eq!(ev.stagger_source, StaggerSource::GrenadeBlast);
        assert!((8..=48).contains(&ev.rolled_double_frag_damage));
        assert!(ev.can_damage_enemies);

        // Must never double-detonate after exploding!
        assert!(mine.is_detonated());
        assert!(mine.detonate_by_weapon_hit(50, 99).is_none());
        assert!(mine.tick(0.10, &FloatingMineTickInput::new(player_pos, true, 0.0, 99)).blast_event.is_none());
    }

    #[test]
    fn floating_mine_counterplay_mid_air_shoot_force_push_and_2x_frag_reflex_math() {
        // 1. Mid-approach weapon shot detonates mine early at current pos (can damage enemies!).
        let mut mine_shot = FloatingMineCtrl::new(602, [8.0, 0.0, 0.0], FloatingMineConfig::default());
        let ev_shot = mine_shot
            .detonate_by_weapon_hit(10, 777)
            .expect("shooting mine must detonate early");
        assert_eq!(ev_shot.trigger_reason, MineDetonationReason::ShotMidApproach);
        assert!(ev_shot.can_damage_enemies);
        assert_eq!(ev_shot.base_damage, 40);

        // 2. Force Push launches mine backward into enemy pack -> ForcePushCollision detonation!
        let mut mine_push = FloatingMineCtrl::new(603, [4.0, 0.0, 0.0], FloatingMineConfig::default());
        let _ = mine_push.tick(0.05, &FloatingMineTickInput::new([0.0, 0.0, 0.0], true, 0.0, 1));
        assert!(mine_push.apply_force_push([14.0, 0.0, 1.0], 0.65));
        let fly = mine_push.tick(0.10, &FloatingMineTickInput::new([0.0, 0.0, 0.0], true, 0.0, 2));
        assert!(matches!(fly.state, FloatingMineState::PushedBack { .. }));
        assert!(fly.position[0] > 5.0, "Force Push must knock mine away from player");
        assert!(fly.blast_event.is_none());

        let impact = mine_push.tick(
            0.05,
            &FloatingMineTickInput::new([0.0, 0.0, 0.0], true, 0.0, 3).with_collision(true),
        );
        let push_blast = impact
            .blast_event
            .expect("Force-Pushed mine colliding with enemy/wall must detonate");
        assert_eq!(push_blast.trigger_reason, MineDetonationReason::ForcePushCollision);
        assert!(push_blast.can_damage_enemies);

        // 3. Exact 2x Frag blast damage math (point-blank vs rim, Reflex DC 15 half, Evasion 0).
        let (dmg_fail, saved_fail) =
            resolve_floating_mine_blast_damage(0.0, 6.0, FLOATING_MINE_BASE_DAMAGE, 2, 1, false);
        assert!(!saved_fail);
        assert_eq!(dmg_fail, 40);

        let (dmg_half, saved_ok) =
            resolve_floating_mine_blast_damage(0.0, 6.0, FLOATING_MINE_BASE_DAMAGE, 10, 10, false);
        assert!(saved_ok);
        assert_eq!(dmg_half, 20);

        let (dmg_evasion, saved_ev) =
            resolve_floating_mine_blast_damage(0.0, 6.0, FLOATING_MINE_BASE_DAMAGE, 0, 20, true);
        assert!(saved_ev);
        assert_eq!(dmg_evasion, 0);

        let (dmg_rim, _) =
            resolve_floating_mine_blast_damage(6.0, 6.0, FLOATING_MINE_BASE_DAMAGE, 0, 1, false);
        assert_eq!(dmg_rim, 20);

        let (dmg_outside, _) =
            resolve_floating_mine_blast_damage(6.5, 6.0, FLOATING_MINE_BASE_DAMAGE, 0, 1, false);
        assert_eq!(dmg_outside, 0);

        // 4. Nat-1 auto-fails even with huge Reflex (+25); Nat-20 auto-saves even with negative Reflex (-5)!
        let (dmg_nat1, saved_nat1) =
            resolve_floating_mine_blast_damage(0.0, 6.0, FLOATING_MINE_BASE_DAMAGE, 25, 1, false);
        assert!(!saved_nat1);
        assert_eq!(dmg_nat1, 40);

        let (dmg_nat20, saved_nat20) =
            resolve_floating_mine_blast_damage(0.0, 6.0, FLOATING_MINE_BASE_DAMAGE, -5, 20, false);
        assert!(saved_nat20);
        assert_eq!(dmg_nat20, 20);

        // 5. Chain explosion triggers cleanly once and refuses double detonation!
        let mut mine_chain = FloatingMineCtrl::new(604, [3.0, 0.0, 0.0], FloatingMineConfig::default());
        let chain_ev = mine_chain
            .detonate_by_chain_explosion(55)
            .expect("chain explosion must detonate mine");
        assert_eq!(chain_ev.trigger_reason, MineDetonationReason::ChainExplosion);
        assert!(mine_chain.detonate_by_chain_explosion(55).is_none());

        // 6. Heavy damage shatters active Carbonite Freeze early and NaN/Inf dt never corrupts state!
        let mut turret = FireSuppressionTurretCtrl::new(
            503,
            [0.0, 0.0, 1.5],
            0.0,
            FireSuppressionTurretConfig::default(),
        );
        let _ = turret.tick(f32::NAN, &TurretTickInput::new([6.0, 0.0, 1.5], true, 0, 1));
        let _ = turret.tick(f32::INFINITY, &TurretTickInput::new([6.0, 0.0, 1.5], true, 0, 1));
        assert!(turret.chill().is_finite());
        let _ = turret.tick(0.05, &TurretTickInput::new([6.0, 0.0, 1.5], true, 0, 1));
        let _ = turret.tick(0.85, &TurretTickInput::new([6.0, 0.0, 1.5], true, 0, 1));
        for _ in 0..12 {
            let _ = turret.tick(0.20, &TurretTickInput::new([6.0, 0.0, 1.5], true, 0, 1));
        }
        assert!(turret.frozen_s() > 0.0);
        assert!(!turret.on_frozen_target_damaged(5), "light chip must not shatter freeze");
        assert!(turret.on_frozen_target_damaged(15), "heavy hit >= 12 dmg must shatter freeze");
        assert_eq!(turret.frozen_s(), 0.0);
    }

    #[test]
    fn fire_suppression_turret_180_degree_antiparallel_sweep_never_deadlocks_and_tracks_behind() {
        let mut turret = FireSuppressionTurretCtrl::new(
            504,
            [0.0, 0.0, 1.5],
            0.0, // Initially facing +X
            FireSuppressionTurretConfig::default(),
        );
        // Acquire and spin up on a +X target so beam locks onto +X (`[1, 0, 0]`).
        let front = [8.0, 0.0, 1.5];
        let _ = turret.tick(0.05, &TurretTickInput::new(front, true, 0, 10));
        let _ = turret.tick(0.85, &TurretTickInput::new(front, true, 0, 10));

        // Player sprints directly behind the turret onto exact antiparallel -X (`[-8, 0, 1.5]`)!
        let behind = [-8.0, 0.0, 1.5];
        let first_turn = turret.tick(0.10, &TurretTickInput::new(behind, true, 0, 10));
        assert!(
            first_turn.sweep_angular_vel_rad_s > 0.90,
            "180-deg antiparallel sweep must rotate at full angular speed, got {}",
            first_turn.sweep_angular_vel_rad_s
        );
        assert!(
            first_turn.beam_dir[0] < 0.998,
            "beam must immediately leave +X instead of gimbal-deadlocking: {:?}",
            first_turn.beam_dir
        );

        // Within ~3.2 s at 1.05 rad/s (> PI rad), beam must smoothly acquire the -X target!
        let mut acquired_behind = false;
        for _ in 0..40 {
            let out = turret.tick(0.10, &TurretTickInput::new(behind, true, 0, 10));
            if out.target_hit_by_beam && out.beam_dir[0] < -0.95 {
                acquired_behind = true;
                break;
            }
        }
        assert!(acquired_behind, "turret must smoothly sweep 180 deg onto a player behind it");
    }

    #[test]
    fn retail_105per_g_assassindrd007_nan_safety_and_custom_reflex_dc() {
        // Retail 105per g_assassindrd007 ("Fire Suppression Droid Mark I{Freeze Ray}") -> turret true!
        assert!(is_fire_suppression_turret("105per", "g_assassindrd01", "g_assassindrd007"));
        assert!(!is_fire_suppression_turret("102per", "g_assassindrd01", "g_assassindrd007"));

        // NaN duration_s in apply_force_push must never strand mine in PushedBack forever!
        let mut mine = FloatingMineCtrl::new(605, [5.0, 0.0, 0.0], FloatingMineConfig::default());
        assert!(mine.apply_force_push([10.0, 0.0, 0.0], f32::NAN));
        for _ in 0..10 {
            let _ = mine.tick(0.10, &FloatingMineTickInput::new([0.0, 0.0, 0.0], true, 0.0, 7));
        }
        assert!(
            matches!(mine.state, FloatingMineState::Homing { .. }),
            "NaN Force Push duration must recover cleanly to Homing, got {:?}",
            mine.state
        );

        // NaN / negative dist_m returns (0, false) cleanly without panic or bogus blast damage.
        assert_eq!(resolve_floating_mine_blast_damage(f32::NAN, 6.0, 40, 0, 1, false), (0, false));
        assert_eq!(resolve_floating_mine_blast_damage(-1.0, 6.0, 40, 0, 1, false), (0, false));

        // Custom config.reflex_dc is honored through FloatingMineBlastEvent::resolve_damage_at!
        let mut cfg = FloatingMineConfig::default();
        cfg.reflex_dc = 22;
        let mut mine_dc = FloatingMineCtrl::new(606, [5.0, 0.0, 0.0], cfg);
        let ev = mine_dc.detonate_by_weapon_hit(10, 99).unwrap();
        assert_eq!(ev.reflex_dc, 22);
        // Roll 10 + bonus 8 = 18: would save against default DC 15, MUST fail against custom DC 22!
        let (dmg_fail, saved_fail) = ev.resolve_damage_at(0.0, 8, 10, false);
        assert!(!saved_fail);
        assert_eq!(dmg_fail, 40);
        // Roll 14 + bonus 8 = 22: meets custom DC 22 -> saves for half!
        let (dmg_ok, saved_ok) = ev.resolve_damage_at(0.0, 8, 14, false);
        assert!(saved_ok);
        assert_eq!(dmg_ok, 20);
    }
}
