//! Module 074 Outer Trade Concourse Vehicle Yard -- 2004 OG Xbox KOTOR II
//! Ship-Selector Terminal UI (`gui_ship_selector`).
//!
//! Pure-Rust, zero-overlap terminal state machine, responsive 2004 KOTOR II
//! teal/cyan chamfered UI renderer, and live `wgpu` 3D GLB turntable preview
//! viewport for the five canonical Module 074 personal orbital craft defined in
//! `tsl_sim::citadel_orbital` and `tsl_sim::citadel_hangar_shop`.
//!
//! Wiring into Module 074 terminal interaction (`play_ui.rs` / `window.rs`) requires
//! only opening [`ShipSelectorUi::open_from_runner`], forwarding key/mouse/gamepad
//! events, applying [`ShipSelectorAction`] via [`ShipSelectorUi::apply_action_to_runner`],
//! and calling [`ShipSelectorGpu::draw`].

use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use tsl_sim::citadel_hangar_shop::{
    self, effective_shop_vehicle_price, faction_loyalty_discount_pct, purchase_vehicle_at_yard,
};
use tsl_sim::citadel_orbital::{
    CitadelOrbitalState, CitadelPurchaseError, EffectiveVehicleStats,
    FACTION_VEHICLE_UNLOCK_REP, OrbitalVehicleId, TSF_HANGAR_UNLOCK_REP, VehicleBodyStyle,
    VehicleStandingGate, VehicleWeaponSuite, pc_credits, read_orbital_state, select_vehicle,
};
use tsl_sim::script::Runner;
use wgpu::util::DeviceExt;
use winit::keyboard::KeyCode;

use crate::gamepad::{self, PadFrame, button as pad_btn};
use crate::gui_colours;
use crate::redeemed_glb::GlbAsset;
use crate::resources::Resources;
use crate::space_models::{self, OrbitalShipModelRef};

// =================================================================================================
// 1. Canonical Module 074 Ship Catalog & Grounded Star Wars Hardware Dossier
// =================================================================================================

/// Static terminal presentation metadata for one purchasable Module 074 orbital craft.
#[derive(Clone, Copy, Debug)]
pub struct ShipCatalogEntry {
    pub vehicle: OrbitalVehicleId,
    /// Short uppercase class designation displayed in the stat card header badge.
    pub class_badge: &'static str,
    /// Apron showcase pad label (`PAD 01`..`PAD 05`).
    pub pad_label: &'static str,
    /// Cargo deck capacity in metric tons.
    pub cargo_tons: f32,
    /// Short hardpoint & utility summary shown beside the Cargo / Hardpoints bar.
    pub hardpoints_short: &'static str,
    /// Normalized base Cargo / Hardpoints utility score (`0.0..=1.0`).
    pub cargo_utility_norm: f32,
    /// Concise single-line tactical passive summary.
    pub tactical_passive: &'static str,
    /// Grounded, terse Star Wars hardware flavor text (pure 7-bit ASCII, Rule 12 compliant).
    pub flavor_text: &'static str,
}

/// Complete canonical 5-ship Module 074 Vehicle Yard terminal catalog matching
/// `OrbitalVehicleId::PURCHASABLE` 1:1.
pub const SHIP_CATALOG: [ShipCatalogEntry; 5] = [
    ShipCatalogEntry {
        vehicle: OrbitalVehicleId::CzerkaTs40,
        class_badge: "UTILITY SHUTTLE",
        pad_label: "PAD 01",
        cargo_tons: 4.2,
        hardpoints_short: "4.2T // 1 REPEATER",
        cargo_utility_norm: 0.84,
        tactical_passive: "OPEN LICENSE: ZERO STANDING GATE AND MAX DORSAL CARGO DECK",
        flavor_text: "Bolted together from Telos reconstruction salvage on a twin-boom durasteel frame. Slow off the pad and noisy in crosswind, but the dorsal rack hauls four tons and the thrusters start every cold morning.",
    },
    ShipCatalogEntry {
        vehicle: OrbitalVehicleId::CorellianCx9,
        class_badge: "INTERCEPTOR RUNABOUT",
        pad_label: "PAD 03",
        cargo_tons: 1.1,
        hardpoints_short: "1.1T // 2 BLASTERS",
        cargo_utility_norm: 0.42,
        tactical_passive: "ION OVERDRIVE: PEAK 965 KM/H BURN AND HIGHEST 6-DOF ROLL RATE",
        flavor_text: "Corellian yard frame stripped to bare hull plating around twin exposed ion-manifold cowls. Leaves almost no room for freight and runs hot at full burn, but nothing on the Citadel ring stays on its tail.",
    },
    ShipCatalogEntry {
        vehicle: OrbitalVehicleId::TsfAegisIv,
        class_badge: "PATROL CUTTER",
        pad_label: "PAD 04",
        cargo_tons: 2.4,
        hardpoints_short: "2.4T // 2 PODS + ION",
        cargo_utility_norm: 0.68,
        tactical_passive: "INTERDICTION SUITE: HIGH-DISCHARGE ION CANNONS FOR NON-LETHAL ARRESTS",
        flavor_text: "Rendili armored hull built to TSF pursuit specs with a triple-nozzle stern drive and dorsal strobe bar. Heavy enough to soak contraband fire while its ion pods strip runner engines cold.",
    },
    ShipCatalogEntry {
        vehicle: OrbitalVehicleId::ExchangeViperK,
        class_badge: "SMUGGLER SKIFF",
        pad_label: "PAD 02",
        cargo_tons: 2.8,
        hardpoints_short: "2.8T // 2 DISRUPT + ECM",
        cargo_utility_norm: 0.78,
        tactical_passive: "CARBON BAFFLE: 0.55X SENSOR SIGNATURE AND +2.5S EXTENDED ECM MASK",
        flavor_text: "Nar Shaddaa black-chrome hull with baffled ventral intakes and sensor-absorbent weave. Runs cold past TSF patrol checkpoints and answers pursuit with high-velocity twin disruptors.",
    },
    ShipCatalogEntry {
        vehicle: OrbitalVehicleId::IthorianVerdant7,
        class_badge: "ATMOSPHERIC CRUISER",
        pad_label: "PAD 05",
        cargo_tons: 3.6,
        hardpoints_short: "3.6T // 2 STUN + CAP",
        cargo_utility_norm: 0.88,
        tactical_passive: "HERDSHIP DEFLECTOR GRID: PEAK SHIELD POOL AND 12.5/S SHIELD REGEN",
        flavor_text: "Twin-hulled herdship tender tuned for Telos upper-atmosphere shear and heavy orbital wake. Trades raw top speed for oversized deflector ribs, rapid shield recovery, and steady repulsor trim.",
    },
];

/// Ownership and unlock status of a ship entry for the current player snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipOwnershipStatus {
    /// Currently selected active orbital craft (`PR_CIT_VEH`).
    Active,
    /// Purchased (`PR_CIT_VEH_OWN` bit set) and ready to equip at zero cost.
    Owned,
    /// Unowned, standing gate satisfied, and player has enough Republic credits.
    Purchasable { cost: u32 },
    /// Unowned, standing gate satisfied, but player lacks Republic credits.
    InsufficientCredits { cost: u32, deficit: u32 },
    /// Unowned and blocked by a faction standing requirement.
    StandingLocked { cost: u32, gate: VehicleStandingGate, required_rep: i8 },
}

/// One visual stat bar row on the right-half Stat Card.
#[derive(Clone, Debug, PartialEq)]
pub struct ShipStatBar {
    pub label: &'static str,
    /// Base vehicle fraction (`0.0..=1.0`, rendered in KOTOR II cyan-teal).
    pub base_frac: f32,
    /// Total upgraded fraction (`base_frac..=1.0`, delta rendered in KOTOR amber/gold).
    pub total_frac: f32,
    /// Formatted telemetry readout aligned on the right of the bar header.
    pub value_text: String,
}

/// Live snapshot of Module 074 terminal progression, pricing, and player credits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShipSelectorSnapshot {
    pub orbital: CitadelOrbitalState,
    pub credits: u32,
    /// Final Module 074 prices (prosperity + faction loyalty stacked) matching `SHIP_CATALOG` order.
    pub effective_prices: [u32; 5],
    /// Faction loyalty discount percentage (`0`, `5`, or `10`) matching `SHIP_CATALOG` order.
    pub loyalty_discounts_pct: [u32; 5],
    /// Citadel Trade Hub prosperity discount percentage (`0..=15`).
    pub prosperity_discount_pct: u32,
}

impl ShipSelectorSnapshot {
    /// Builds a snapshot purely from a [`CitadelOrbitalState`] and credit count (useful in tests
    /// and headless previews without a live `Runner`).
    pub fn from_orbital_state(orbital: CitadelOrbitalState, credits: u32) -> Self {
        let mut effective_prices = [0u32; 5];
        let mut loyalty_discounts_pct = [0u32; 5];
        for (i, entry) in SHIP_CATALOG.iter().enumerate() {
            let best_rep = match entry.vehicle {
                OrbitalVehicleId::CzerkaTs40 => orbital.rep_czerka,
                OrbitalVehicleId::CorellianCx9 => orbital.rep_republic,
                OrbitalVehicleId::TsfAegisIv => orbital.rep_tsf,
                OrbitalVehicleId::ExchangeViperK => orbital.rep_exchange.max(orbital.rep_hutts),
                OrbitalVehicleId::IthorianVerdant7 => orbital.rep_ithorians,
                OrbitalVehicleId::PublicRapidTransit => 0,
            };
            let loyalty = if best_rep >= 50 {
                10
            } else if best_rep >= 25 {
                5
            } else {
                0
            };
            let after_prosp = orbital.effective_vehicle_price(entry.vehicle);
            effective_prices[i] = after_prosp - (after_prosp * loyalty) / 100;
            loyalty_discounts_pct[i] = loyalty;
        }
        Self {
            orbital,
            credits,
            effective_prices,
            loyalty_discounts_pct,
            prosperity_discount_pct: orbital.prosperity_tier().yard_discount_pct(),
        }
    }

    /// Reads canonical Module 074 state, prices, faction loyalty discounts, and Republic credits
    /// directly from a live `tsl-sim` [`Runner`].
    pub fn from_runner(runner: &Runner) -> Self {
        let orbital = read_orbital_state(runner);
        let credits = pc_credits(runner);
        let mut effective_prices = [0u32; 5];
        let mut loyalty_discounts_pct = [0u32; 5];
        for (i, entry) in SHIP_CATALOG.iter().enumerate() {
            effective_prices[i] = effective_shop_vehicle_price(runner, entry.vehicle);
            loyalty_discounts_pct[i] = faction_loyalty_discount_pct(runner, entry.vehicle);
        }
        Self {
            orbital,
            credits,
            effective_prices,
            loyalty_discounts_pct,
            prosperity_discount_pct: orbital.prosperity_tier().yard_discount_pct(),
        }
    }

    /// Returns count of owned personal orbital vehicles (`0..=5`).
    pub const fn owned_count(&self) -> u32 {
        (self.orbital.owned_vehicles_mask & 0b0001_1111).count_ones()
    }

    /// Evaluates the exact ownership / credit / standing status of catalog slot `idx`.
    pub fn status_for_index(&self, idx: usize) -> ShipOwnershipStatus {
        let idx = idx % SHIP_CATALOG.len();
        let vehicle = SHIP_CATALOG[idx].vehicle;
        if self.orbital.owns_vehicle(vehicle) {
            if self.orbital.active_vehicle == vehicle {
                ShipOwnershipStatus::Active
            } else {
                ShipOwnershipStatus::Owned
            }
        } else {
            let cost = self.effective_prices[idx];
            if !self.orbital.meets_vehicle_standing(vehicle) {
                let gate = vehicle.spec().standing_gate;
                let required_rep = required_rep_for_gate(gate, self.orbital.tsf_hangar_unlocked);
                ShipOwnershipStatus::StandingLocked {
                    cost,
                    gate,
                    required_rep,
                }
            } else if self.credits >= cost {
                ShipOwnershipStatus::Purchasable { cost }
            } else {
                ShipOwnershipStatus::InsufficientCredits {
                    cost,
                    deficit: cost - self.credits,
                }
            }
        }
    }
}

/// Returns the signed-`i8` standing threshold needed to clear `gate` under the current TSF state.
pub const fn required_rep_for_gate(gate: VehicleStandingGate, tsf_hangar_unlocked: bool) -> i8 {
    match gate {
        VehicleStandingGate::Open => 0,
        VehicleStandingGate::TsfStanding => {
            if tsf_hangar_unlocked {
                TSF_HANGAR_UNLOCK_REP
            } else {
                FACTION_VEHICLE_UNLOCK_REP
            }
        }
        VehicleStandingGate::ExchangeOrHuttStanding | VehicleStandingGate::IthorianStanding => {
            FACTION_VEHICLE_UNLOCK_REP
        }
    }
}

/// Formats a terse standing lock label for the stat card badge and refusal banner.
pub fn format_standing_gate_label(gate: VehicleStandingGate, tsf_hangar_unlocked: bool) -> String {
    match gate {
        VehicleStandingGate::Open => "OPEN LICENSE".to_string(),
        VehicleStandingGate::TsfStanding => {
            if tsf_hangar_unlocked {
                format!("TSF REP +{TSF_HANGAR_UNLOCK_REP} (POST-POLAR)")
            } else {
                format!("TSF REP +{FACTION_VEHICLE_UNLOCK_REP}")
            }
        }
        VehicleStandingGate::ExchangeOrHuttStanding => {
            format!("EXCHANGE OR HUTTS +{FACTION_VEHICLE_UNLOCK_REP}")
        }
        VehicleStandingGate::IthorianStanding => {
            format!("ITHORIANS +{FACTION_VEHICLE_UNLOCK_REP}")
        }
    }
}

/// Computes the 5 structured stat bars for `entry` with live upgrade tiers applied.
pub fn compute_ship_stat_bars(
    entry: &ShipCatalogEntry,
    upgrades: tsl_sim::citadel_orbital::VehicleUpgrades,
) -> [ShipStatBar; 5] {
    let spec = entry.vehicle.spec();
    let base = EffectiveVehicleStats::compute(entry.vehicle, Default::default());
    let eff = EffectiveVehicleStats::compute(entry.vehicle, upgrades);

    // 1. Hull Integrity (reference ceiling 265 HP with max Tier-3 hull plating)
    let hull_base = (base.max_hull / 265.0).clamp(0.05, 1.0);
    let hull_tot = (eff.max_hull / 265.0).clamp(hull_base, 1.0);
    let hull_text = if upgrades.shield_tier > 0 {
        format!("{:.0} (+{:.0}) HP", eff.max_hull, eff.max_hull - base.max_hull)
    } else {
        format!("{:.0} HP", base.max_hull)
    };

    // 2. Shield Rating (reference ceiling 270 SHD with max Tier-3 deflector grid)
    let shd_base = (base.max_shield / 270.0).clamp(0.05, 1.0);
    let shd_tot = (eff.max_shield / 270.0).clamp(shd_base, 1.0);
    let shd_text = format!("{:.0} SHD // {:.1}/S", eff.max_shield, eff.shield_regen_per_s);

    // 3. Sublight Speed / Maneuver (65% afterburner top speed + 35% 6-DoF roll/pitch agility)
    let spd_score = |st: &EffectiveVehicleStats| -> f32 {
        let v_norm = (st.boost_kmh() / 1180.0).clamp(0.0, 1.0);
        let agi_norm = ((st.pitch_rate_rad + st.yaw_rate_rad + st.roll_rate_rad) / 6.9).clamp(0.0, 1.0);
        (v_norm * 0.65 + agi_norm * 0.35).clamp(0.05, 1.0)
    };
    let spd_base = spd_score(&base);
    let spd_tot = spd_score(&eff).max(spd_base);
    let spd_text = format!("{:.0} KM/H // {:.2} R/S", eff.boost_kmh(), eff.roll_rate_rad);

    // 4. Weapons / Firepower (primary DPS + ion disable potency)
    let wpn_score = |st: &EffectiveVehicleStats| -> f32 {
        let dps = st.primary_damage / st.fire_interval_s.max(0.10);
        let dps_norm = (dps / 360.0).clamp(0.0, 1.0);
        let ion_norm = (st.ion_disable_power / 62.0).clamp(0.0, 1.0);
        (dps_norm * 0.64 + ion_norm * 0.36).clamp(0.05, 1.0)
    };
    let wpn_base = wpn_score(&base);
    let wpn_tot = wpn_score(&eff).max(wpn_base);
    let wpn_text = format!(
        "{:.0} DMG // {:.0} ION ({})",
        eff.primary_damage,
        eff.ion_disable_power,
        weapon_suite_tag(spec.weapon_suite)
    );

    // 5. Cargo / Hardpoints (hull cargo deck + hardpoints + ECM avionics tier bonus)
    let cargo_base = entry.cargo_utility_norm.clamp(0.05, 1.0);
    let cargo_tot = (cargo_base + (upgrades.ecm_tier.min(3) as f32) * 0.04).clamp(cargo_base, 1.0);
    let cargo_text = if upgrades.ecm_tier > 0 {
        format!("{} [ECM T{}]", entry.hardpoints_short, upgrades.ecm_tier.min(3))
    } else {
        entry.hardpoints_short.to_string()
    };

    [
        ShipStatBar {
            label: "HULL INTEGRITY",
            base_frac: hull_base,
            total_frac: hull_tot,
            value_text: hull_text,
        },
        ShipStatBar {
            label: "SHIELD RATING",
            base_frac: shd_base,
            total_frac: shd_tot,
            value_text: shd_text,
        },
        ShipStatBar {
            label: "SUBLIGHT SPEED / MANEUVER",
            base_frac: spd_base,
            total_frac: spd_tot,
            value_text: spd_text,
        },
        ShipStatBar {
            label: "WEAPONS / FIREPOWER",
            base_frac: wpn_base,
            total_frac: wpn_tot,
            value_text: wpn_text,
        },
        ShipStatBar {
            label: "CARGO / HARDPOINTS",
            base_frac: cargo_base,
            total_frac: cargo_tot,
            value_text: cargo_text,
        },
    ]
}

const fn weapon_suite_tag(suite: VehicleWeaponSuite) -> &'static str {
    match suite {
        VehicleWeaponSuite::Unarmed => "NONE",
        VehicleWeaponSuite::LightDefenseRepeater => "REPEATER",
        VehicleWeaponSuite::TwinHotrodBlasters => "TWIN BLSTR",
        VehicleWeaponSuite::TsfBlasterAndIonDisable => "TSF ION",
        VehicleWeaponSuite::ExchangeDisruptorAndEcm => "DISRUPTOR",
        VehicleWeaponSuite::IthorianStunPulse => "STUN PULSE",
    }
}

/// Formats an integer credit figure with ASCII thousands commas (e.g. `4200 -> "4,200"`).
pub fn format_credits(amount: u32) -> String {
    let raw = amount.to_string();
    let mut out = String::with_capacity(raw.len() + raw.len() / 3);
    let len = raw.len();
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

// =================================================================================================
// 2. Live 3D Turntable Rig, Camera Frustum Framing & 3-Point Holographic Lighting Rig
// =================================================================================================

/// Minimum vertical camera pitch angle (radians) preventing floor-clipping under the turntable.
pub const PREVIEW_PITCH_MIN_RAD: f32 = -0.18;
/// Maximum vertical camera pitch angle (radians) for clean top-3/4 ship inspection.
pub const PREVIEW_PITCH_MAX_RAD: f32 = 0.72;
/// Minimum zoom distance multiplier (closest inspection).
pub const PREVIEW_ZOOM_MIN: f32 = 0.72;
/// Maximum zoom distance multiplier (widest silhouette overview).
pub const PREVIEW_ZOOM_MAX: f32 = 1.55;
/// Default heroic 3/4 front-starboard turntable azimuth (radians), facing the `-Z` ship nose.
pub const PREVIEW_DEFAULT_YAW_RAD: f32 = PI - 0.62;
/// Default elevated inspection pitch (radians).
pub const PREVIEW_DEFAULT_PITCH_RAD: f32 = 0.26;
/// Smooth auto-orbit angular velocity (rad/s) when idle.
pub const PREVIEW_AUTO_ORBIT_RAD_S: f32 = 0.36;
/// Seconds auto-orbit pauses after manual right-stick or mouse-drag rotation.
pub const PREVIEW_MANUAL_PAUSE_S: f32 = 2.4;

/// Live turntable orientation, zoom, and auto-orbit state for the left-half 3D ship viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipPreviewRig {
    pub preview_yaw_rad: f32,
    pub preview_pitch_rad: f32,
    pub preview_zoom: f32,
    pub auto_orbit_enabled: bool,
    pub manual_spin_cooldown_s: f32,
}

impl Default for ShipPreviewRig {
    fn default() -> Self {
        Self {
            preview_yaw_rad: PREVIEW_DEFAULT_YAW_RAD,
            preview_pitch_rad: PREVIEW_DEFAULT_PITCH_RAD,
            preview_zoom: 1.0,
            auto_orbit_enabled: true,
            manual_spin_cooldown_s: 0.0,
        }
    }
}

impl ShipPreviewRig {
    /// Resets turntable pitch and zoom to hero framing when cycling to a new ship while
    /// preserving a pleasant starting 3/4 front-starboard azimuth.
    pub fn reset_for_ship(&mut self) {
        self.preview_yaw_rad = PREVIEW_DEFAULT_YAW_RAD;
        self.preview_pitch_rad = PREVIEW_DEFAULT_PITCH_RAD;
        self.preview_zoom = 1.0;
        self.manual_spin_cooldown_s = 0.0;
    }

    /// Advances smooth auto-orbit and cools down the post-manual-spin pause timer.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let dt = dt.min(0.25);
        if self.manual_spin_cooldown_s > 0.0 {
            self.manual_spin_cooldown_s = (self.manual_spin_cooldown_s - dt).max(0.0);
        } else if self.auto_orbit_enabled {
            self.preview_yaw_rad = wrap_angle_tau(self.preview_yaw_rad + PREVIEW_AUTO_ORBIT_RAD_S * dt);
        }
    }

    /// Applies manual right-stick spin (`rx`, `ry` in `-1..=1`) with deadzone filtering.
    pub fn apply_right_stick(&mut self, rx: f32, ry: f32, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 || !rx.is_finite() || !ry.is_finite() {
            return false;
        }
        let dt = dt.min(0.25);
        let mut moved = false;
        if rx.abs() > 0.01 {
            self.preview_yaw_rad = wrap_angle_tau(self.preview_yaw_rad + rx * 2.25 * dt);
            moved = true;
        }
        if ry.abs() > 0.01 {
            self.preview_pitch_rad = (self.preview_pitch_rad + ry * 1.35 * dt)
                .clamp(PREVIEW_PITCH_MIN_RAD, PREVIEW_PITCH_MAX_RAD);
            moved = true;
        }
        if moved {
            self.manual_spin_cooldown_s = PREVIEW_MANUAL_PAUSE_S;
        }
        moved
    }

    /// Applies manual mouse-drag deltas in pixels inside the 3D viewport.
    pub fn apply_mouse_drag(&mut self, dx_px: f32, dy_px: f32, viewport_w: f32, viewport_h: f32) {
        if !dx_px.is_finite() || !dy_px.is_finite() || !viewport_w.is_finite() || !viewport_h.is_finite() {
            return;
        }
        let scale_x = TAU / viewport_w.max(120.0);
        let scale_y = PI * 0.75 / viewport_h.max(120.0);
        self.preview_yaw_rad = wrap_angle_tau(self.preview_yaw_rad + dx_px * scale_x);
        self.preview_pitch_rad = (self.preview_pitch_rad + dy_px * scale_y)
            .clamp(PREVIEW_PITCH_MIN_RAD, PREVIEW_PITCH_MAX_RAD);
        self.manual_spin_cooldown_s = PREVIEW_MANUAL_PAUSE_S;
    }

    /// Adjusts camera zoom multiplier (positive zooms out, negative zooms in) within clamped bounds.
    pub fn apply_zoom_delta(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        self.preview_zoom = (self.preview_zoom + delta).clamp(PREVIEW_ZOOM_MIN, PREVIEW_ZOOM_MAX);
        self.manual_spin_cooldown_s = PREVIEW_MANUAL_PAUSE_S;
    }
}

#[inline]
fn wrap_angle_tau(a: f32) -> f32 {
    if !a.is_finite() {
        return PREVIEW_DEFAULT_YAW_RAD;
    }
    let r = a % TAU;
    if r < 0.0 { r + TAU } else { r }
}

/// 3-point holographic bay lighting rig illuminating the spinning 3D ship model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipLightingRig {
    pub key_dir: [f32; 3],
    pub key_rgb: [f32; 3],
    pub rim_dir: [f32; 3],
    pub rim_rgb: [f32; 3],
    pub uplight_dir: [f32; 3],
    pub uplight_rgb: [f32; 3],
    pub ambient_rgb: [f32; 3],
    pub fresnel_cyan: [f32; 3],
}

impl ShipLightingRig {
    /// Canonical Module 074 Vehicle Yard holographic bay 3-point lighting rig
    /// (front-starboard `-Z` key light on nose/cockpit, rear-port `+Z` warm rim light on stern).
    pub fn module_074_bay() -> Self {
        let key = Vec3::new(0.58, 0.72, -0.38).normalize();
        let rim = Vec3::new(-0.74, 0.32, 0.58).normalize();
        let up = Vec3::new(0.0, -1.0, -0.15).normalize();
        Self {
            key_dir: key.to_array(),
            key_rgb: [0.84, 0.96, 1.00],
            rim_dir: rim.to_array(),
            rim_rgb: [0.98, 0.74, 0.34],
            uplight_dir: up.to_array(),
            uplight_rgb: [0.16, 0.74, 0.78],
            ambient_rgb: [0.14, 0.22, 0.26],
            fresnel_cyan: [0.28, 0.94, 0.98],
        }
    }
}

/// Exact right-handed perspective camera framing the centered 3D ship inside `layout.viewport_3d`.
#[derive(Clone, Copy, Debug)]
pub struct ShipPreviewCamera {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_rad: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    pub distance: f32,
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
}

impl ShipPreviewCamera {
    /// Builds a perspective turntable camera guaranteed to frame a bounding sphere of radius
    /// `model_radius` centered at the origin with clean margin at `zoom = 1.0`.
    pub fn from_rig(rig: &ShipPreviewRig, model_radius: f32, aspect: f32) -> Self {
        let aspect = if aspect.is_finite() { aspect.clamp(0.45, 3.0) } else { 1.0 };
        let fov_y_rad: f32 = 38.0f32.to_radians();
        let half_v = (fov_y_rad * 0.5).sin().max(0.1);
        let half_h = ((fov_y_rad * 0.5).tan() * aspect).atan().sin().max(0.1);
        let limiting_sin = half_v.min(half_h);
        let r = if model_radius.is_finite() { model_radius.max(1.5) } else { 4.5 };
        let zoom = if rig.preview_zoom.is_finite() {
            rig.preview_zoom.clamp(PREVIEW_ZOOM_MIN, PREVIEW_ZOOM_MAX)
        } else {
            1.0
        };
        // 1.18x padding keeps wingtips & nose comfortably clear of the viewport border chevrons.
        let distance = (r / limiting_sin) * 1.18 * zoom;

        let pitch = if rig.preview_pitch_rad.is_finite() {
            rig.preview_pitch_rad.clamp(PREVIEW_PITCH_MIN_RAD, PREVIEW_PITCH_MAX_RAD)
        } else {
            PREVIEW_DEFAULT_PITCH_RAD
        };
        let yaw = wrap_angle_tau(rig.preview_yaw_rad);
        let cp = pitch.cos();
        let eye = Vec3::new(distance * cp * yaw.sin(), distance * pitch.sin(), distance * cp * yaw.cos());
        let target = Vec3::new(0.0, -r * 0.04, 0.0);
        let up = Vec3::Y;
        let near = (distance * 0.03).clamp(0.1, 1.0);
        let far = (distance + r * 6.0).max(80.0);
        let view = Mat4::look_at_rh(eye, target, up);
        let proj = Mat4::perspective_rh(fov_y_rad, aspect, near, far);
        let view_proj = proj * view;

        Self {
            eye,
            target,
            up,
            fov_y_rad,
            aspect,
            near,
            far,
            distance,
            view,
            proj,
            view_proj,
        }
    }

    /// Projects a 3D point in centered ship space into `wgpu` NDC (`x, y in [-1, 1], z in [0, 1]`).
    pub fn project_ndc(&self, p: Vec3) -> Option<[f32; 3]> {
        let clip = self.view_proj * Vec4::new(p.x, p.y, p.z, 1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        Some([clip.x / clip.w, clip.y / clip.w, clip.z / clip.w])
    }
}

/// Complete external-renderer descriptor for the left-half live 3D Ship Preview Viewport.
#[derive(Clone, Copy, Debug)]
pub struct ShipPreviewDescriptor {
    pub vehicle: OrbitalVehicleId,
    pub model_ref: OrbitalShipModelRef,
    pub viewport_rect: UiRect,
    pub rig: ShipPreviewRig,
    pub camera: ShipPreviewCamera,
    pub lighting: ShipLightingRig,
    pub nominal_bounding_radius_m: f32,
}

// =================================================================================================
// 3. Responsive Non-Overlapping Layout Geometry (16:9, 16:10, 4:3, 1280x720..2560x1440)
// =================================================================================================

/// Axis-aligned 2D UI rectangle in top-left pixel coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    #[inline]
    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    #[inline]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    /// True if `self` and `other` have strictly positive overlapping area (epsilon 0.25 px).
    #[inline]
    pub fn overlaps(self, other: Self) -> bool {
        let eps = 0.25;
        self.x + eps < other.right()
            && other.x + eps < self.right()
            && self.y + eps < other.bottom()
            && other.y + eps < self.bottom()
    }

    /// True if `self` lies completely inside `container` (within 0.5 px rounding tolerance).
    #[inline]
    pub fn inside(self, container: Self) -> bool {
        let eps = 0.5;
        self.x >= container.x - eps
            && self.y >= container.y - eps
            && self.right() <= container.right() + eps
            && self.bottom() <= container.bottom() + eps
    }
}

/// Complete computed pixel layout of the Module 074 Ship-Selector Terminal for any viewport size.
#[derive(Clone, Copy, Debug)]
pub struct ShipSelectorLayout {
    pub screen: UiRect,
    pub scale: f32,
    pub outer: UiRect,
    pub header: UiRect,
    pub header_title: UiRect,
    pub header_meta: UiRect,
    pub left_panel: UiRect,
    pub preview_header: UiRect,
    pub ship_pills: [UiRect; 5],
    pub viewport_3d: UiRect,
    pub btn_prev: UiRect,
    pub btn_next: UiRect,
    pub preview_footer: UiRect,
    pub feedback_banner: UiRect,
    pub right_panel: UiRect,
    pub stat_header: UiRect,
    pub stat_bars_box: UiRect,
    pub stat_rows: [UiRect; 5],
    pub passive_box: UiRect,
    pub flavor_box: UiRect,
    pub footer: UiRect,
    pub footer_prompts: UiRect,
    pub btn_primary: UiRect,
    pub btn_exit: UiRect,
}

impl ShipSelectorLayout {
    /// Computes crisp, strictly non-overlapping layout rectangles for `(width, height)`.
    pub fn compute(width: u32, height: u32) -> Self {
        let w = width.max(640) as f32;
        let h = height.max(480) as f32;
        let screen = UiRect::new(0.0, 0.0, w, h);

        let margin_x = (w * 0.022).clamp(14.0, 56.0);
        let margin_y = (h * 0.024).clamp(12.0, 44.0);
        let outer = UiRect::new(margin_x, margin_y, w - 2.0 * margin_x, h - 2.0 * margin_y);
        let scale = (outer.w / 1224.0).min(outer.h / 684.0).clamp(0.68, 2.5);

        let gap_y = (10.0 * scale).max(6.0);
        let gap_x = (14.0 * scale).max(8.0);

        // 1. Header bar
        let header_h = (56.0 * scale).clamp(42.0, outer.h * 0.11);
        let header = UiRect::new(outer.x, outer.y, outer.w, header_h);
        let h_pad = 14.0 * scale;
        let meta_w = (outer.w * 0.41).clamp(320.0 * scale, outer.w * 0.48);
        let header_meta = UiRect::new(
            header.right() - h_pad - meta_w,
            header.y + 6.0 * scale,
            meta_w,
            header.h - 12.0 * scale,
        );
        let header_title = UiRect::new(
            header.x + h_pad,
            header.y + 6.0 * scale,
            (header_meta.x - header.x - h_pad - 10.0 * scale).max(160.0),
            header.h - 12.0 * scale,
        );

        // 2. Footer controls bar
        let footer_h = (54.0 * scale).clamp(42.0, outer.h * 0.11);
        let footer = UiRect::new(outer.x, outer.bottom() - footer_h, outer.w, footer_h);
        let f_pad = 12.0 * scale;
        let btn_h = (footer.h - 14.0 * scale).max(26.0);
        let btn_y = footer.y + (footer.h - btn_h) * 0.5;
        let btn_exit_w = (156.0 * scale).min(footer.w * 0.18);
        let btn_primary_w = (224.0 * scale).min(footer.w * 0.27);
        let btn_gap = 10.0 * scale;
        let btn_exit = UiRect::new(footer.right() - f_pad - btn_exit_w, btn_y, btn_exit_w, btn_h);
        let btn_primary = UiRect::new(
            btn_exit.x - btn_gap - btn_primary_w,
            btn_y,
            btn_primary_w,
            btn_h,
        );
        let footer_prompts = UiRect::new(
            footer.x + f_pad,
            btn_y,
            (btn_primary.x - footer.x - f_pad - 12.0 * scale).max(120.0),
            btn_h,
        );

        // 3. Main split body (~48% left preview / ~48% right stat card)
        let body_y = header.bottom() + gap_y;
        let body_h = (footer.y - gap_y - body_y).max(240.0);
        let half_w = (outer.w - gap_x) * 0.5;
        let left_panel = UiRect::new(outer.x, body_y, half_w, body_h);
        let right_panel = UiRect::new(left_panel.right() + gap_x, body_y, half_w, body_h);

        // 4. Left Half -- Live 3D Ship Preview Viewport + Chevrons + Index Pills
        let lpad = 12.0 * scale;
        let ph_h = (34.0 * scale).max(24.0);
        let pf_h = (46.0 * scale).max(34.0);
        let preview_header = UiRect::new(
            left_panel.x + lpad,
            left_panel.y + lpad,
            left_panel.w - 2.0 * lpad,
            ph_h,
        );
        let preview_footer = UiRect::new(
            left_panel.x + lpad,
            left_panel.bottom() - lpad - pf_h,
            left_panel.w - 2.0 * lpad,
            pf_h,
        );

        // 5 clickable ship selector pills docked cleanly on the right side of preview_header
        let pill_w = (30.0 * scale).min((preview_header.w * 0.42) / 5.5);
        let pill_gap = 5.0 * scale;
        let pills_total = pill_w * 5.0 + pill_gap * 4.0;
        let pills_x0 = preview_header.right() - pills_total;
        let pill_h = (preview_header.h - 6.0 * scale).max(18.0);
        let pill_y = preview_header.y + (preview_header.h - pill_h) * 0.5;
        let mut ship_pills = [UiRect::default(); 5];
        for (i, slot) in ship_pills.iter_mut().enumerate() {
            *slot = UiRect::new(pills_x0 + (i as f32) * (pill_w + pill_gap), pill_y, pill_w, pill_h);
        }

        let vp_y = preview_header.bottom() + 8.0 * scale;
        let vp_h = (preview_footer.y - 8.0 * scale - vp_y).max(120.0);
        let viewport_3d = UiRect::new(
            left_panel.x + lpad,
            vp_y,
            left_panel.w - 2.0 * lpad,
            vp_h,
        );

        let chev_w = (42.0 * scale).clamp(28.0, viewport_3d.w * 0.14);
        let chev_h = (76.0 * scale).clamp(48.0, viewport_3d.h * 0.28);
        let chev_y = viewport_3d.cy() - chev_h * 0.5;
        let chev_inset = 8.0 * scale;
        let btn_prev = UiRect::new(viewport_3d.x + chev_inset, chev_y, chev_w, chev_h);
        let btn_next = UiRect::new(viewport_3d.right() - chev_inset - chev_w, chev_y, chev_w, chev_h);

        // Timed feedback toast banner docked inside lower viewport clear of chevrons & footer
        let fb_h = (32.0 * scale).max(22.0);
        let fb_pad = 10.0 * scale;
        let feedback_banner = UiRect::new(
            viewport_3d.x + fb_pad,
            viewport_3d.bottom() - fb_h - 8.0 * scale,
            viewport_3d.w - 2.0 * fb_pad,
            fb_h,
        );

        // 5. Right Half -- Structured Stat Card + Tactical Passive + Bottom Framed Flavor Box
        let rpad = 14.0 * scale;
        let rgap = (8.0 * scale).max(5.0);
        let rx = right_panel.x + rpad;
        let rw = right_panel.w - 2.0 * rpad;
        let usable_h = (right_panel.h - 2.0 * rpad - 3.0 * rgap).max(200.0);

        let stat_header_h = (usable_h * 0.215).max(74.0 * scale);
        let stat_bars_h = (usable_h * 0.435).max(145.0 * scale);
        let passive_h = (usable_h * 0.120).max(40.0 * scale);
        let flavor_h = (usable_h - stat_header_h - stat_bars_h - passive_h).max(68.0 * scale);

        let stat_header = UiRect::new(rx, right_panel.y + rpad, rw, stat_header_h);
        let stat_bars_box = UiRect::new(rx, stat_header.bottom() + rgap, rw, stat_bars_h);
        let passive_box = UiRect::new(rx, stat_bars_box.bottom() + rgap, rw, passive_h);
        let flavor_box = UiRect::new(rx, passive_box.bottom() + rgap, rw, flavor_h);

        let row_pad_y = 6.0 * scale;
        let row_inner_h = (stat_bars_box.h - 2.0 * row_pad_y).max(100.0);
        let row_gap = (4.0 * scale).max(2.0);
        let row_h = (row_inner_h - 4.0 * row_gap) / 5.0;
        let mut stat_rows = [UiRect::default(); 5];
        for (i, row) in stat_rows.iter_mut().enumerate() {
            *row = UiRect::new(
                stat_bars_box.x + 10.0 * scale,
                stat_bars_box.y + row_pad_y + (i as f32) * (row_h + row_gap),
                stat_bars_box.w - 20.0 * scale,
                row_h,
            );
        }

        Self {
            screen,
            scale,
            outer,
            header,
            header_title,
            header_meta,
            left_panel,
            preview_header,
            ship_pills,
            viewport_3d,
            btn_prev,
            btn_next,
            preview_footer,
            feedback_banner,
            right_panel,
            stat_header,
            stat_bars_box,
            stat_rows,
            passive_box,
            flavor_box,
            footer,
            footer_prompts,
            btn_primary,
            btn_exit,
        }
    }

    /// Maps a logical layout rectangle into clamped physical framebuffer pixels `(vx, vy, vw, vh)`
    /// for `size`, scaling uniformly when `size` is smaller than the `640x480` logical floor.
    pub fn to_physical_viewport(&self, rect: UiRect, size: (u32, u32)) -> (f32, f32, f32, f32) {
        let fw = size.0.max(1) as f32;
        let fh = size.1.max(1) as f32;
        let sx = fw / self.screen.w.max(1.0);
        let sy = fh / self.screen.h.max(1.0);
        let vx = (rect.x * sx).clamp(0.0, (fw - 1.0).max(0.0));
        let vy = (rect.y * sy).clamp(0.0, (fh - 1.0).max(0.0));
        let vw = (rect.w * sx).min(fw - vx).max(1.0);
        let vh = (rect.h * sy).min(fh - vy).max(1.0);
        (vx, vy, vw, vh)
    }

    /// Maps a physical window cursor coordinate `(px, py)` into logical layout coordinates.
    pub fn to_logical_point(&self, px: f32, py: f32, size: (u32, u32)) -> (f32, f32) {
        let fw = size.0.max(1) as f32;
        let fh = size.1.max(1) as f32;
        (px * (self.screen.w / fw), py * (self.screen.h / fh))
    }
}

// =================================================================================================
// 4. Interactive State Machine (`ShipSelectorUi`, `ShipSelectorAction`, Input Parity)
// =================================================================================================

/// High-level action emitted by [`ShipSelectorUi`] when the player equips, purchases, or exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipSelectorAction {
    None,
    EquipShip(OrbitalVehicleId),
    PurchaseShip(OrbitalVehicleId),
    Close,
}

/// Interactive controls supporting mouse hover and click hit-testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipSelectorControl {
    PrevShip,
    NextShip,
    ShipPill(usize),
    Viewport3D,
    PrimaryAction,
    Exit,
}

/// Severity tone for the transient terminal status/refusal toast banner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedbackTone {
    Info,
    Success,
    Warning,
    Error,
}

/// Timed status toast displayed cleanly inside the terminal when actions succeed or are refused.
#[derive(Clone, Debug, PartialEq)]
pub struct ShipSelectorFeedback {
    pub text: String,
    pub tone: FeedbackTone,
    pub remaining_s: f32,
}

/// Complete interactive state machine for the Module 074 Ship-Selector Terminal UI.
#[derive(Clone, Debug)]
pub struct ShipSelectorUi {
    pub open: bool,
    pub selected_idx: usize,
    pub snapshot: ShipSelectorSnapshot,
    pub rig: ShipPreviewRig,
    pub hovered: Option<ShipSelectorControl>,
    pub feedback: Option<ShipSelectorFeedback>,
    pub clock_s: f32,
    dragging_viewport: bool,
    last_mouse: (f32, f32),
    stick_cycle_latch: i8,
    key_spin_dir: f32,
}

impl ShipSelectorUi {
    /// Opens the terminal synchronized to `snapshot`, focusing the player's currently active
    /// personal ship (or Pad 1 Czerka TS-40 if the player still rides Public Rapid Transit).
    pub fn open(snapshot: ShipSelectorSnapshot) -> Self {
        let selected_idx = SHIP_CATALOG
            .iter()
            .position(|e| e.vehicle == snapshot.orbital.active_vehicle)
            .unwrap_or(0);
        Self {
            open: true,
            selected_idx,
            snapshot,
            rig: ShipPreviewRig::default(),
            hovered: None,
            feedback: None,
            clock_s: 0.0,
            dragging_viewport: false,
            last_mouse: (0.0, 0.0),
            stick_cycle_latch: 0,
            key_spin_dir: 0.0,
        }
    }

    /// Opens the terminal directly from a live `tsl-sim` [`Runner`].
    pub fn open_from_runner(runner: &Runner) -> Self {
        Self::open(ShipSelectorSnapshot::from_runner(runner))
    }

    /// Refreshes ownership, prices, upgrades, and credit count from an updated snapshot.
    pub fn sync_snapshot(&mut self, snapshot: ShipSelectorSnapshot) {
        self.snapshot = snapshot;
    }

    /// Currently highlighted catalog entry.
    pub fn current_entry(&self) -> &'static ShipCatalogEntry {
        &SHIP_CATALOG[self.selected_idx % SHIP_CATALOG.len()]
    }

    /// Currently highlighted `OrbitalVehicleId`.
    pub fn current_vehicle(&self) -> OrbitalVehicleId {
        self.current_entry().vehicle
    }

    /// Ownership/purchase status of the currently highlighted ship.
    pub fn current_status(&self) -> ShipOwnershipStatus {
        self.snapshot.status_for_index(self.selected_idx)
    }

    /// Model descriptor (`pack/models/pr_cit_*.glb`, template, display pad) for the active preview.
    pub fn current_model_ref(&self) -> OrbitalShipModelRef {
        space_models::orbital_ship_model_ref(self.current_vehicle())
            .unwrap_or(space_models::ORBITAL_SHIP_MODEL_REFS[0])
    }

    /// Computes the live 3D preview descriptor (viewport rect, camera frustum, GLB ref, lighting).
    pub fn preview_descriptor(&self, size: (u32, u32)) -> ShipPreviewDescriptor {
        let layout = ShipSelectorLayout::compute(size.0, size.1);
        let vehicle = self.current_vehicle();
        let mesh = &vehicle.spec().mesh;
        let nominal_radius = 0.5
            * (mesh.length_m * mesh.length_m
                + mesh.wingspan_m * mesh.wingspan_m
                + mesh.height_m * mesh.height_m)
                .sqrt();
        let (vx, vy, vw, vh) = layout.to_physical_viewport(layout.viewport_3d, size);
        let aspect = (vw / vh.max(1.0)).clamp(0.45, 3.0);
        let camera = ShipPreviewCamera::from_rig(&self.rig, nominal_radius, aspect);
        ShipPreviewDescriptor {
            vehicle,
            model_ref: self.current_model_ref(),
            viewport_rect: UiRect::new(vx, vy, vw, vh),
            rig: self.rig,
            camera,
            lighting: ShipLightingRig::module_074_bay(),
            nominal_bounding_radius_m: nominal_radius,
        }
    }

    /// Cycles the highlighted ship by `delta` (`-1` previous, `+1` next) with wrap-around.
    pub fn cycle_ship(&mut self, delta: isize) {
        let n = SHIP_CATALOG.len() as isize;
        let next = ((self.selected_idx as isize + delta).rem_euclid(n)) as usize;
        if next != self.selected_idx {
            self.selected_idx = next;
            self.rig.reset_for_ship();
            play_ui_sfx("gui_scroll", 84);
        }
    }

    /// Jumps directly to catalog index `idx` (`0..5`).
    pub fn select_index(&mut self, idx: usize) {
        if idx < SHIP_CATALOG.len() && idx != self.selected_idx {
            self.selected_idx = idx;
            self.rig.reset_for_ship();
            play_ui_sfx("gui_scroll", 84);
        }
    }

    /// Sets a timed status/refusal toast banner inside the terminal.
    pub fn set_feedback(&mut self, text: impl Into<String>, tone: FeedbackTone, duration_s: f32) {
        self.feedback = Some(ShipSelectorFeedback {
            text: text.into(),
            tone,
            remaining_s: duration_s.max(0.5),
        });
    }

    /// Evaluates the primary confirm press (`[A]`, `Enter`, `Space`, or primary button click).
    /// Performs immediate client-side credit & standing gate validation and emits refusal feedback
    /// when a locked craft cannot be purchased yet.
    pub fn trigger_primary_action(&mut self) -> ShipSelectorAction {
        let entry = self.current_entry();
        let vehicle = entry.vehicle;
        match self.current_status() {
            ShipOwnershipStatus::Active => {
                self.set_feedback(
                    format!("{} IS ALREADY YOUR ACTIVE ORBITAL CRAFT", vehicle.spec().callsign_tag),
                    FeedbackTone::Info,
                    2.6,
                );
                play_ui_sfx("gui_select", 72);
                ShipSelectorAction::None
            }
            ShipOwnershipStatus::Owned => {
                self.set_feedback(
                    format!("ACTIVE CRAFT SET TO {}", vehicle.spec().name.to_ascii_uppercase()),
                    FeedbackTone::Success,
                    3.0,
                );
                play_ui_sfx("gui_actuse", 96);
                ShipSelectorAction::EquipShip(vehicle)
            }
            ShipOwnershipStatus::Purchasable { cost } => {
                self.set_feedback(
                    format!(
                        "CONFIRMING PURCHASE: {} (-{} CR)",
                        vehicle.spec().callsign_tag,
                        format_credits(cost)
                    ),
                    FeedbackTone::Success,
                    3.2,
                );
                play_ui_sfx("gui_actuse", 104);
                ShipSelectorAction::PurchaseShip(vehicle)
            }
            ShipOwnershipStatus::InsufficientCredits { cost, deficit } => {
                self.set_feedback(
                    format!(
                        "INSUFFICIENT CREDITS: NEED {} CR ({} CR SHORT)",
                        format_credits(cost),
                        format_credits(deficit)
                    ),
                    FeedbackTone::Error,
                    3.4,
                );
                play_ui_sfx("gui_err", 100);
                ShipSelectorAction::None
            }
            ShipOwnershipStatus::StandingLocked { gate, .. } => {
                let req = format_standing_gate_label(gate, self.snapshot.orbital.tsf_hangar_unlocked);
                self.set_feedback(
                    format!("CLEARANCE DENIED: REQUIRES {}", req),
                    FeedbackTone::Warning,
                    3.6,
                );
                play_ui_sfx("gui_err", 100);
                ShipSelectorAction::None
            }
        }
    }

    /// Applies an emitted [`ShipSelectorAction`] directly against a live `tsl-sim` [`Runner`],
    /// updating `PR_CIT_VEH`, `PR_CIT_VEH_OWN`, `PR_CIT_MODS`, Republic credits, and syncing the
    /// terminal snapshot immediately. Returns `true` when the terminal should stay open.
    pub fn apply_action_to_runner(
        &mut self,
        runner: &mut Runner,
        action: ShipSelectorAction,
    ) -> bool {
        match action {
            ShipSelectorAction::None => true,
            ShipSelectorAction::Close => {
                self.open = false;
                false
            }
            ShipSelectorAction::EquipShip(vehicle) => {
                if select_vehicle(runner, vehicle) {
                    self.sync_snapshot(ShipSelectorSnapshot::from_runner(runner));
                    self.set_feedback(
                        format!("EQUIPPED {}", vehicle.spec().name.to_ascii_uppercase()),
                        FeedbackTone::Success,
                        3.0,
                    );
                } else {
                    self.set_feedback(
                        "CRAFT NOT OWNED -- PURCHASE AT BAY TERMINAL FIRST",
                        FeedbackTone::Error,
                        3.0,
                    );
                }
                true
            }
            ShipSelectorAction::PurchaseShip(vehicle) => {
                match purchase_vehicle_at_yard(runner, vehicle) {
                    Ok(paid) => {
                        self.sync_snapshot(ShipSelectorSnapshot::from_runner(runner));
                        self.set_feedback(
                            format!(
                                "PURCHASED & EQUIPPED {} (-{} CR)",
                                vehicle.spec().callsign_tag,
                                format_credits(paid)
                            ),
                            FeedbackTone::Success,
                            3.6,
                        );
                    }
                    Err(CitadelPurchaseError::InsufficientCredits { required, available }) => {
                        self.sync_snapshot(ShipSelectorSnapshot::from_runner(runner));
                        self.set_feedback(
                            format!(
                                "INSUFFICIENT CREDITS: NEED {} CR (HAVE {} CR)",
                                format_credits(required),
                                format_credits(available)
                            ),
                            FeedbackTone::Error,
                            3.6,
                        );
                    }
                    Err(CitadelPurchaseError::StandingRequired { gate }) => {
                        self.sync_snapshot(ShipSelectorSnapshot::from_runner(runner));
                        let req = format_standing_gate_label(
                            gate,
                            self.snapshot.orbital.tsf_hangar_unlocked,
                        );
                        self.set_feedback(
                            format!("CLEARANCE DENIED: REQUIRES {}", req),
                            FeedbackTone::Warning,
                            3.6,
                        );
                    }
                    Err(CitadelPurchaseError::AlreadyOwned) => {
                        let _ = select_vehicle(runner, vehicle);
                        self.sync_snapshot(ShipSelectorSnapshot::from_runner(runner));
                        self.set_feedback(
                            format!("ALREADY OWNED -- EQUIPPED {}", vehicle.spec().callsign_tag),
                            FeedbackTone::Info,
                            3.0,
                        );
                    }
                    Err(_) => {
                        self.set_feedback("CRAFT UNAVAILABLE AT THIS TERMINAL", FeedbackTone::Error, 3.0);
                    }
                }
                true
            }
        }
    }

    /// Advances turntable auto-orbit, held Q/E keyboard spin, pulse clock, and feedback fade.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let dt = dt.min(0.25);
        self.clock_s += dt;
        if self.key_spin_dir.abs() > 0.01 {
            self.rig.apply_right_stick(self.key_spin_dir * 0.85, 0.0, dt);
        }
        self.rig.step(dt);
        if let Some(ref mut fb) = self.feedback {
            fb.remaining_s -= dt;
            if fb.remaining_s <= 0.0 {
                self.feedback = None;
            }
        }
    }

    /// Handles keyboard input with full parity for OG Xbox D-Pad / A / B / RS controls.
    pub fn handle_key(&mut self, key: KeyCode, pressed: bool) -> ShipSelectorAction {
        if !self.open {
            return ShipSelectorAction::None;
        }
        match key {
            KeyCode::KeyQ => {
                self.key_spin_dir = if pressed { -1.0 } else if self.key_spin_dir < 0.0 { 0.0 } else { self.key_spin_dir };
                return ShipSelectorAction::None;
            }
            KeyCode::KeyE => {
                self.key_spin_dir = if pressed { 1.0 } else if self.key_spin_dir > 0.0 { 0.0 } else { self.key_spin_dir };
                return ShipSelectorAction::None;
            }
            _ => {}
        }
        if !pressed {
            return ShipSelectorAction::None;
        }
        match key {
            KeyCode::ArrowLeft | KeyCode::KeyA => {
                self.cycle_ship(-1);
                ShipSelectorAction::None
            }
            KeyCode::ArrowRight | KeyCode::KeyD => {
                self.cycle_ship(1);
                ShipSelectorAction::None
            }
            KeyCode::Digit1 => {
                self.select_index(0);
                ShipSelectorAction::None
            }
            KeyCode::Digit2 => {
                self.select_index(1);
                ShipSelectorAction::None
            }
            KeyCode::Digit3 => {
                self.select_index(2);
                ShipSelectorAction::None
            }
            KeyCode::Digit4 => {
                self.select_index(3);
                ShipSelectorAction::None
            }
            KeyCode::Digit5 => {
                self.select_index(4);
                ShipSelectorAction::None
            }
            KeyCode::KeyR => {
                self.rig.reset_for_ship();
                ShipSelectorAction::None
            }
            KeyCode::Equal | KeyCode::NumpadAdd => {
                self.rig.apply_zoom_delta(-0.10);
                ShipSelectorAction::None
            }
            KeyCode::Minus | KeyCode::NumpadSubtract => {
                self.rig.apply_zoom_delta(0.10);
                ShipSelectorAction::None
            }
            KeyCode::Enter | KeyCode::Space => self.trigger_primary_action(),
            KeyCode::Escape | KeyCode::Backspace => {
                self.open = false;
                play_ui_sfx("gui_select", 78);
                ShipSelectorAction::Close
            }
            _ => ShipSelectorAction::None,
        }
    }

    /// Handles OG Xbox / modern controller frames (`D-Pad L/R`, `LB/RB`, `LS`, `RS` turntable,
    /// `LT/RT` zoom, `A` confirm, `B` exit).
    pub fn handle_pad(&mut self, prev: &PadFrame, now: &PadFrame, dt: f32) -> ShipSelectorAction {
        if !self.open {
            return ShipSelectorAction::None;
        }
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt.min(0.25) } else { 0.0 };

        // Continuous Right-Stick 3D model orbit & pitch (reject non-finite hardware axis glitches)
        if safe_dt > 0.0 && now.right.0.is_finite() && now.right.1.is_finite() {
            let (rx, ry) = gamepad::look_input(now);
            let _ = self.rig.apply_right_stick(rx, ry, safe_dt);
        }

        // Triggers adjust turntable zoom cleanly
        let trig_r = if now.triggers.1.is_finite() && now.triggers.1 > 0.2 { now.triggers.1.min(1.0) } else { 0.0 };
        let trig_l = if now.triggers.0.is_finite() && now.triggers.0 > 0.2 { now.triggers.0.min(1.0) } else { 0.0 };
        if safe_dt > 0.0 && (trig_r - trig_l).abs() > 0.05 {
            self.rig.apply_zoom_delta((trig_l - trig_r) * 0.9 * safe_dt);
        }

        // Edge-triggered D-Pad Left (270 deg) / Right (90 deg)
        let hat_changed = prev.hat != now.hat;
        if hat_changed {
            match now.hat {
                Some(270) => self.cycle_ship(-1),
                Some(90) => self.cycle_ship(1),
                _ => {}
            }
        }

        // Edge-triggered LB / RB ship cycling
        if now.pressed(pad_btn::LEFT_SHOULDER) && !prev.pressed(pad_btn::LEFT_SHOULDER) {
            self.cycle_ship(-1);
        } else if now.pressed(pad_btn::RIGHT_SHOULDER) && !prev.pressed(pad_btn::RIGHT_SHOULDER) {
            self.cycle_ship(1);
        }

        // Left-Stick discrete cycle with deadzone re-arm latch
        if now.left.0.is_finite() && now.left.1.is_finite() {
            let (lx, _) = gamepad::drive_input(now);
            if lx <= -0.55 && self.stick_cycle_latch != -1 {
                self.stick_cycle_latch = -1;
                self.cycle_ship(-1);
            } else if lx >= 0.55 && self.stick_cycle_latch != 1 {
                self.stick_cycle_latch = 1;
                self.cycle_ship(1);
            } else if lx.abs() < 0.25 {
                self.stick_cycle_latch = 0;
            }
        }

        // R3 resets turntable framing
        if now.pressed(pad_btn::RIGHT_STICK) && !prev.pressed(pad_btn::RIGHT_STICK) {
            self.rig.reset_for_ship();
        }

        // [A] Confirm (Equip / Purchase) or [B] Exit Terminal
        if now.pressed(pad_btn::A) && !prev.pressed(pad_btn::A) {
            return self.trigger_primary_action();
        }
        if now.pressed(pad_btn::B) && !prev.pressed(pad_btn::B) {
            self.open = false;
            play_ui_sfx("gui_select", 78);
            return ShipSelectorAction::Close;
        }
        ShipSelectorAction::None
    }

    /// Hit-tests pixel coordinate `(x, y)` against every interactive control in `layout`.
    pub fn hit_test(layout: &ShipSelectorLayout, x: f32, y: f32) -> Option<ShipSelectorControl> {
        if layout.btn_prev.contains(x, y) {
            return Some(ShipSelectorControl::PrevShip);
        }
        if layout.btn_next.contains(x, y) {
            return Some(ShipSelectorControl::NextShip);
        }
        for (i, pill) in layout.ship_pills.iter().enumerate() {
            if pill.contains(x, y) {
                return Some(ShipSelectorControl::ShipPill(i));
            }
        }
        if layout.btn_primary.contains(x, y) {
            return Some(ShipSelectorControl::PrimaryAction);
        }
        if layout.btn_exit.contains(x, y) {
            return Some(ShipSelectorControl::Exit);
        }
        if layout.viewport_3d.contains(x, y) {
            return Some(ShipSelectorControl::Viewport3D);
        }
        None
    }

    /// Updates hover state and applies smooth turntable spin when dragging inside `viewport_3d`.
    pub fn handle_mouse_move(&mut self, x: f32, y: f32, size: (u32, u32)) {
        if !self.open || !x.is_finite() || !y.is_finite() {
            return;
        }
        let layout = ShipSelectorLayout::compute(size.0, size.1);
        let (lx, ly) = layout.to_logical_point(x, y, size);
        if self.dragging_viewport {
            let dx = lx - self.last_mouse.0;
            let dy = ly - self.last_mouse.1;
            self.rig.apply_mouse_drag(dx, dy, layout.viewport_3d.w, layout.viewport_3d.h);
        }
        self.last_mouse = (lx, ly);
        self.hovered = Self::hit_test(&layout, lx, ly);
    }

    /// Handles left mouse press/release on chevrons, ship pills, action/exit buttons, and 3D drag.
    pub fn handle_mouse_button(&mut self, down: bool, size: (u32, u32)) -> ShipSelectorAction {
        if !self.open {
            return ShipSelectorAction::None;
        }
        if !down {
            self.dragging_viewport = false;
            return ShipSelectorAction::None;
        }
        let layout = ShipSelectorLayout::compute(size.0, size.1);
        let hit = Self::hit_test(&layout, self.last_mouse.0, self.last_mouse.1);
        self.hovered = hit;
        match hit {
            Some(ShipSelectorControl::PrevShip) => {
                self.cycle_ship(-1);
                ShipSelectorAction::None
            }
            Some(ShipSelectorControl::NextShip) => {
                self.cycle_ship(1);
                ShipSelectorAction::None
            }
            Some(ShipSelectorControl::ShipPill(i)) => {
                self.select_index(i);
                ShipSelectorAction::None
            }
            Some(ShipSelectorControl::Viewport3D) => {
                self.dragging_viewport = true;
                ShipSelectorAction::None
            }
            Some(ShipSelectorControl::PrimaryAction) => self.trigger_primary_action(),
            Some(ShipSelectorControl::Exit) => {
                self.open = false;
                play_ui_sfx("gui_select", 78);
                ShipSelectorAction::Close
            }
            None => ShipSelectorAction::None,
        }
    }

    /// Adjusts 3D preview zoom via mouse scroll wheel (`up == true` zooms in).
    pub fn handle_wheel(&mut self, up: bool) {
        if !self.open {
            return;
        }
        self.rig.apply_zoom_delta(if up { -0.08 } else { 0.08 });
    }
}

fn play_ui_sfx(name: &str, volume: u8) {
    crate::sound_calls::push(crate::sound_calls::Call::OneShot2d {
        sound: name.to_string(),
        group: 12,
        volume,
    });
}

// =================================================================================================
// 5. Authentic 2004 OG Xbox KOTOR II 2D Terminal Canvas & Font Atlas
// =================================================================================================

/// Vertex emitted by [`TerminalCanvas`] for the 2D KOTOR II UI pass.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TerminalVert2D {
    pub pos: [f32; 2],
    pub col: [f32; 4],
    /// Negative `uv.x` (`< -0.5`) renders untextured flat/gradient UI geometry;
    /// non-negative UVs sample the optional KOTOR II proportional bitmap font atlas.
    pub uv: [f32; 2],
}

/// Optional proportional KOTOR II bitmap font atlas (`fnt_d16x16b` / `dialogfont16x16b`)
/// loaded read-only from the user's retail install when available.
#[derive(Clone, Debug)]
pub struct TerminalFontAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub ul: Vec<[f32; 2]>,
    pub lr: Vec<[f32; 2]>,
    pub font_height: f32,
}

impl TerminalFontAtlas {
    /// Attempts to load KOTOR II's authentic proportional `fnt_d16x16b` bitmap font from `res`.
    pub fn from_kotor_resources(res: &mut Resources) -> Option<Self> {
        for name in ["fnt_d16x16b", "dialogfont16x16b", "fnt_d16x16", "dialogfont16x16"] {
            let Some(loaded) = res.texture(name) else { continue };
            let cells = extract_txi_glyphs(&loaded.txi).or_else(|| {
                let tpc = tsl_formats::ResType::from_extension("tpc")?;
                let data = res.resman.read(name, tpc).ok().flatten()?;
                let text = tsl_formats::texture::Texture::parse("tpc", &data).ok()?.txi?;
                extract_txi_glyphs(&tsl_formats::txi::Txi::parse(&text))
            });
            let Some((ul, lr, font_height)) = cells else { continue };
            let Ok(rgba) = loaded.texture.rgba(0, 0) else { continue };
            return Some(Self {
                width: loaded.texture.width,
                height: loaded.texture.height,
                rgba,
                ul,
                lr,
                font_height,
            });
        }
        None
    }
}

fn extract_txi_glyphs(txi: &tsl_formats::txi::Txi) -> Option<(Vec<[f32; 2]>, Vec<[f32; 2]>, f32)> {
    let list = |key: &str| -> Option<Vec<[f32; 2]>> {
        let rows = &txi.lists.iter().find(|(k, _)| k == key)?.1;
        Some(
            rows.iter()
                .map(|r| [r.first().copied().unwrap_or(0.0), r.get(1).copied().unwrap_or(0.0)])
                .collect(),
        )
    };
    let ul = list("upperleftcoords")?;
    let lr = list("lowerrightcoords")?;
    if ul.len() < 128 || lr.len() < 128 {
        return None;
    }
    let fh = txi
        .fields
        .iter()
        .rev()
        .find(|(k, _)| k == "fontheight")
        .and_then(|(_, v)| v.split_whitespace().next()?.parse::<f32>().ok())
        .unwrap_or(0.16)
        * 100.0;
    Some((ul, lr, fh.max(8.0)))
}

/// Immediate-mode 2D KOTOR II terminal canvas producing clip-space [`TerminalVert2D`] batches.
pub struct TerminalCanvas<'a> {
    pub verts: Vec<TerminalVert2D>,
    w: f32,
    h: f32,
    font: Option<&'a TerminalFontAtlas>,
}

impl<'a> TerminalCanvas<'a> {
    pub fn new(width: u32, height: u32, font: Option<&'a TerminalFontAtlas>) -> Self {
        Self {
            verts: Vec::with_capacity(6144),
            w: width.max(1) as f32,
            h: height.max(1) as f32,
            font,
        }
    }

    #[inline]
    fn ndc(&self, x: f32, y: f32) -> [f32; 2] {
        [(x / self.w) * 2.0 - 1.0, 1.0 - (y / self.h) * 2.0]
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: [f32; 4]) {
        if w <= 0.0 || h <= 0.0 || col[3] <= 0.0 {
            return;
        }
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        let uv = [-1.0, -1.0];
        self.verts.extend_from_slice(&[
            TerminalVert2D { pos: a, col, uv },
            TerminalVert2D { pos: b, col, uv },
            TerminalVert2D { pos: c, col, uv },
            TerminalVert2D { pos: a, col, uv },
            TerminalVert2D { pos: c, col, uv },
            TerminalVert2D { pos: d, col, uv },
        ]);
    }

    pub fn rect_outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, col: [f32; 4]) {
        self.rect(x, y, w, t, col);
        self.rect(x, y + h - t, w, t, col);
        self.rect(x, y + t, t, (h - 2.0 * t).max(0.0), col);
        self.rect(x + w - t, y + t, t, (h - 2.0 * t).max(0.0), col);
    }

    pub fn line_px(&mut self, a: (f32, f32), b: (f32, f32), half_w: f32, col: [f32; 4]) {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.05 {
            return;
        }
        let nx = (-dy / len) * half_w;
        let ny = (dx / len) * half_w;
        let p0 = self.ndc(a.0 - nx, a.1 - ny);
        let p1 = self.ndc(a.0 + nx, a.1 + ny);
        let p2 = self.ndc(b.0 + nx, b.1 + ny);
        let p3 = self.ndc(b.0 - nx, b.1 - ny);
        let uv = [-1.0, -1.0];
        self.verts.extend_from_slice(&[
            TerminalVert2D { pos: p0, col, uv },
            TerminalVert2D { pos: p1, col, uv },
            TerminalVert2D { pos: p2, col, uv },
            TerminalVert2D { pos: p0, col, uv },
            TerminalVert2D { pos: p2, col, uv },
            TerminalVert2D { pos: p3, col, uv },
        ]);
    }

    pub fn poly_grad(
        &mut self,
        pts: &[(f32, f32)],
        y_top: f32,
        y_bot: f32,
        col_top: [f32; 4],
        col_bot: [f32; 4],
    ) {
        if pts.len() < 3 {
            return;
        }
        let inv_h = 1.0 / (y_bot - y_top).max(1.0);
        let c_at = |y: f32| -> [f32; 4] {
            let t = ((y - y_top) * inv_h).clamp(0.0, 1.0);
            [
                col_top[0] + (col_bot[0] - col_top[0]) * t,
                col_top[1] + (col_bot[1] - col_top[1]) * t,
                col_top[2] + (col_bot[2] - col_top[2]) * t,
                col_top[3] + (col_bot[3] - col_top[3]) * t,
            ]
        };
        let p0 = self.ndc(pts[0].0, pts[0].1);
        let c0 = c_at(pts[0].1);
        let uv = [-1.0, -1.0];
        for i in 1..(pts.len() - 1) {
            let p1 = self.ndc(pts[i].0, pts[i].1);
            let p2 = self.ndc(pts[i + 1].0, pts[i + 1].1);
            self.verts.extend_from_slice(&[
                TerminalVert2D { pos: p0, col: c0, uv },
                TerminalVert2D { pos: p1, col: c_at(pts[i].1), uv },
                TerminalVert2D { pos: p2, col: c_at(pts[i + 1].1), uv },
            ]);
        }
    }

    pub fn poly_outline(&mut self, pts: &[(f32, f32)], half_w: f32, col: [f32; 4]) {
        if pts.len() < 2 {
            return;
        }
        for i in 0..pts.len() {
            self.line_px(pts[i], pts[(i + 1) % pts.len()], half_w, col);
        }
    }

    /// Draws an authentic 2004 OG Xbox KOTOR II dark-slate/teal corner-chamfered frame
    /// with subtle top sheen and golden diagonal corner accents.
    pub fn kotor_chamfer_panel(
        &mut self,
        r: UiRect,
        chamfer: f32,
        top_fill: [f32; 4],
        bot_fill: [f32; 4],
        border: [f32; 4],
        accent_corners: bool,
    ) {
        let c = chamfer.min(r.w * 0.18).min(r.h * 0.28).max(2.0);
        let oct = [
            (r.x + c, r.y),
            (r.right() - c, r.y),
            (r.right(), r.y + c),
            (r.right(), r.bottom() - c),
            (r.right() - c, r.bottom()),
            (r.x + c, r.bottom()),
            (r.x, r.bottom() - c),
            (r.x, r.y + c),
        ];
        self.poly_grad(&oct, r.y, r.bottom(), top_fill, bot_fill);
        // Subtle inner top-edge KOTOR II cyan highlight lip
        self.rect(
            r.x + c + 1.0,
            r.y + 1.5,
            (r.w - 2.0 * c - 2.0).max(0.0),
            2.0,
            [border[0], border[1], border[2], (border[3] * 0.45).min(0.55)],
        );
        self.poly_outline(&oct, 1.05, border);
        if accent_corners {
            let gold = rgba3(gui_colours::GOLD, 0.88);
            self.line_px((r.x, r.y + c), (r.x + c, r.y), 1.35, gold);
            self.line_px((r.right() - c, r.y), (r.right(), r.y + c), 1.35, gold);
            self.line_px((r.x, r.bottom() - c), (r.x + c, r.bottom()), 1.35, gold);
            self.line_px((r.right() - c, r.bottom()), (r.right(), r.bottom() - c), 1.35, gold);
        }
    }

    /// Decorative angular Star Wars Aurebesh-inspired micro-glyph strip for header chrome.
    pub fn aurebesh_strip(&mut self, x: f32, y: f32, h: f32, col: [f32; 4], count: usize) {
        let w = h * 0.82;
        let hw = (h * 0.09).clamp(0.45, 0.85);
        for i in 0..count {
            let gx = x + (i as f32) * (w + h * 0.32);
            match (i * 5 + 3) % 5 {
                0 => {
                    self.line_px((gx, y + h), (gx + w * 0.5, y), hw, col);
                    self.line_px((gx + w * 0.5, y), (gx + w, y + h), hw, col);
                }
                1 => {
                    self.line_px((gx, y), (gx + w, y), hw, col);
                    self.line_px((gx + w * 0.2, y), (gx + w * 0.2, y + h), hw, col);
                    self.line_px((gx + w * 0.2, y + h), (gx + w, y + h * 0.55), hw, col);
                }
                2 => {
                    self.line_px((gx, y + h * 0.2), (gx + w, y + h * 0.2), hw, col);
                    self.line_px((gx + w, y + h * 0.2), (gx + w * 0.35, y + h), hw, col);
                    self.line_px((gx, y + h), (gx + w, y + h), hw, col);
                }
                3 => {
                    self.line_px((gx, y), (gx, y + h), hw, col);
                    self.line_px((gx, y), (gx + w, y + h * 0.4), hw, col);
                    self.line_px((gx + w * 0.4, y + h * 0.6), (gx + w, y + h), hw, col);
                }
                _ => {
                    self.line_px((gx, y), (gx + w * 0.85, y + h * 0.5), hw, col);
                    self.line_px((gx + w * 0.85, y + h * 0.5), (gx, y + h), hw, col);
                    self.line_px((gx + w, y), (gx + w, y + h), hw, col);
                }
            }
        }
    }

    fn push_font_quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], col: [f32; 4]) {
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        let [u0, v0, u1, v1] = uv;
        self.verts.extend_from_slice(&[
            TerminalVert2D { pos: a, col, uv: [u0, v0] },
            TerminalVert2D { pos: b, col, uv: [u1, v0] },
            TerminalVert2D { pos: c, col, uv: [u1, v1] },
            TerminalVert2D { pos: a, col, uv: [u0, v0] },
            TerminalVert2D { pos: c, col, uv: [u1, v1] },
            TerminalVert2D { pos: d, col, uv: [u0, v1] },
        ]);
    }

    /// Measures the exact rendered pixel width of `s` at `scale`.
    pub fn measure_text_px(&self, scale: f32, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        if let Some(fd) = self.font {
            let height = (11.8 * scale).clamp(9.0, 42.0);
            let f_scale = height / fd.font_height;
            let tracking = 0.55 * scale;
            let mut w = 0.0f32;
            for b in s.bytes() {
                if b == b' ' {
                    w += height * 0.34 + tracking;
                    continue;
                }
                let idx = b as usize;
                if idx < fd.ul.len() && idx < fd.lr.len() {
                    let gw = (fd.lr[idx][0] - fd.ul[idx][0]).abs() * fd.width as f32 * f_scale;
                    w += gw.max(height * 0.28) + tracking;
                } else {
                    w += height * 0.42 + tracking;
                }
            }
            return (w - tracking).max(0.0);
        }
        (s.len() as f32 * 6.0 - 1.0).max(0.0) * scale
    }

    /// Renders crisp text using KOTOR II's proportional bitmap font when loaded, or clean
    /// geometric 5x7 vector strokes when headless/without retail files.
    pub fn text(&mut self, x: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some(fd) = self.font {
            let height = (11.8 * scale).clamp(9.0, 42.0);
            let f_scale = height / fd.font_height;
            let tracking = 0.55 * scale;
            let y_top = y - 1.4 * scale;
            let sh = (1.1 * scale).clamp(0.8, 2.2);
            let sh_col = [0.005, 0.012, 0.020, (col[3] * 0.84).clamp(0.0, 0.90)];
            let mut pen = x;
            for b in s.bytes() {
                if b == b' ' {
                    pen += height * 0.34 + tracking;
                    continue;
                }
                let idx = b as usize;
                if idx < fd.ul.len() && idx < fd.lr.len() {
                    let ul = fd.ul[idx];
                    let lr = fd.lr[idx];
                    let gw = (lr[0] - ul[0]).abs() * fd.width as f32 * f_scale;
                    let gh = (ul[1] - lr[1]).abs() * fd.height as f32 * f_scale;
                    let draw_h = if gh > 1.0 { gh } else { height };
                    let uv = [ul[0], ul[1], lr[0], lr[1]];
                    self.push_font_quad(pen + sh, y_top + sh, gw, draw_h, uv, sh_col);
                    self.push_font_quad(pen, y_top, gw, draw_h, uv, col);
                    pen += gw.max(height * 0.28) + tracking;
                } else {
                    pen += height * 0.42 + tracking;
                }
            }
            return;
        }
        let stroke = (scale * 0.88).clamp(0.9, 2.6);
        let mut pen = x;
        for ch in s.bytes() {
            let up = ch.to_ascii_uppercase();
            draw_vector_glyph(self, pen, y, scale, stroke, col, up);
            pen += 6.0 * scale;
        }
    }

    pub fn text_centered(&mut self, cx: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        let w = self.measure_text_px(scale, s);
        self.text(cx - w * 0.5, y, scale, col, s);
    }

    pub fn text_right(&mut self, rx: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        let w = self.measure_text_px(scale, s);
        self.text(rx - w, y, scale, col, s);
    }

    /// Shrinks `scale` cleanly if needed so single-line `s` never overflows `max_w`.
    pub fn text_fit(&mut self, x: f32, y: f32, scale: f32, max_w: f32, col: [f32; 4], s: &str) {
        let w = self.measure_text_px(scale, s);
        let eff_scale = if w > max_w && w > 1.0 {
            (scale * (max_w / w)).max(0.55)
        } else {
            scale
        };
        self.text(x, y, eff_scale, col, s);
    }

    /// Word-wraps `text` cleanly inside `(x..x+max_w, y..max_y)` and returns lines drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_wrapped_clipped(
        &mut self,
        x: f32,
        y: f32,
        max_w: f32,
        max_y: f32,
        scale: f32,
        line_h: f32,
        col: [f32; 4],
        text: &str,
    ) -> usize {
        let mut cur_y = y;
        let mut lines_drawn = 0usize;
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split_whitespace() {
                let cand = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && self.measure_text_px(scale, &cand) > max_w {
                    if cur_y + line_h * 0.85 > max_y {
                        return lines_drawn;
                    }
                    self.text(x, cur_y, scale, col, &line);
                    cur_y += line_h;
                    lines_drawn += 1;
                    line = word.to_string();
                } else {
                    line = cand;
                }
            }
            if !line.is_empty() {
                if cur_y + line_h * 0.85 > max_y {
                    return lines_drawn;
                }
                self.text(x, cur_y, scale, col, &line);
                cur_y += line_h;
                lines_drawn += 1;
            }
        }
        lines_drawn
    }
}

#[inline]
fn rgba3(rgb: [f32; 3], a: f32) -> [f32; 4] {
    [rgb[0], rgb[1], rgb[2], a]
}

/// Crisp 5x7 pixel-grid bitmap fallback glyphs covering printable ASCII `0x20..=0x7E`.
fn draw_vector_glyph(
    c: &mut TerminalCanvas<'_>,
    x: f32,
    y: f32,
    s: f32,
    px: f32,
    col: [f32; 4],
    ch: u8,
) {
    let rows: [u8; 7] = match ch {
        b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b01010, 0b00100, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        b':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        b'.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        b',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000],
        b'-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        b'+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        b']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        b'>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b'&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        b'|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        b'\'' => [0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        _ => return,
    };
    for (ri, &bits) in rows.iter().enumerate() {
        for ci in 0..5 {
            if (bits & (1 << (4 - ci))) != 0 {
                c.rect(x + (ci as f32) * s, y + (ri as f32) * s * 1.15, px, px * 1.05, col);
            }
        }
    }
}

// =================================================================================================
// 6. Terminal UI Draw-List Builders (Background Chrome Pass + Foreground Viewport Overlay Pass)
// =================================================================================================

/// Builds the 2D background terminal chrome (backdrop, header, left frame, right stat card,
/// segmented KOTOR bars, tactical passive, bottom flavor text dossier, and footer controls bar).
pub fn build_terminal_background_verts(
    ui: &ShipSelectorUi,
    size: (u32, u32),
    font: Option<&TerminalFontAtlas>,
) -> Vec<TerminalVert2D> {
    let layout = ShipSelectorLayout::compute(size.0, size.1);
    let s = layout.scale;
    let mut c = TerminalCanvas::new(layout.screen.w.round() as u32, layout.screen.h.round() as u32, font);

    let entry = ui.current_entry();
    let spec = entry.vehicle.spec();
    let status = ui.current_status();
    let pulse = 0.5 + 0.5 * (ui.clock_s * 3.2).sin();

    // Canonical 2004 OG Xbox KOTOR II palette (`gui_colours.rs`)
    let col_teal = rgba3(gui_colours::NORMAL, 0.94);
    let col_cyan = rgba3(gui_colours::CYAN, 0.98);
    let col_blue = rgba3(gui_colours::BLUE, 0.95);
    let col_dark_teal = rgba3(gui_colours::DARK, 0.90);
    let col_gold = rgba3(gui_colours::GOLD, 0.98);
    let col_amber = rgba3(gui_colours::AMBER, 0.98);
    let col_green = rgba3(gui_colours::HEAL_GREEN, 0.98);
    let col_red = rgba3(gui_colours::RED, 0.98);
    let col_white = rgba3(gui_colours::WHITE, 0.96);
    let col_dim = [0.66, 0.80, 0.82, 0.92];
    let col_grey = rgba3(gui_colours::GREY, 0.92);

    let panel_top = [0.012, 0.044, 0.056, 0.93];
    let panel_bot = [0.006, 0.020, 0.030, 0.96];
    let inner_top = [0.008, 0.030, 0.042, 0.92];
    let inner_bot = [0.004, 0.014, 0.022, 0.96];

    // Dimmed full-screen modal veil behind the terminal
    c.rect(0.0, 0.0, layout.screen.w, layout.screen.h, [0.004, 0.012, 0.018, 0.78]);

    // ---------------------------------------------------------------------------------------------
    // A. HEADER BAR (`CITADEL STATION // MODULE 074 VEHICLE TERMINAL`)
    // ---------------------------------------------------------------------------------------------
    c.kotor_chamfer_panel(layout.header, 10.0 * s, panel_top, panel_bot, col_teal, true);
    let title_y = layout.header_title.y + 4.0 * s;
    c.text_fit(
        layout.header_title.x,
        title_y,
        1.52 * s,
        layout.header_title.w,
        col_cyan,
        "CITADEL STATION // MODULE 074 VEHICLE TERMINAL",
    );
    c.aurebesh_strip(
        layout.header_title.x,
        layout.header_title.y + 26.0 * s,
        8.5 * s,
        [col_teal[0], col_teal[1], col_teal[2], 0.52],
        10,
    );
    c.text(
        layout.header_title.x + 110.0 * s,
        layout.header_title.y + 25.0 * s,
        0.96 * s,
        col_dim,
        "OUTER TRADE CONCOURSE // DARO TALIN BAY BROKERAGE",
    );

    // Header right telemetry strip: Active Craft | Owned N/5 | Credits
    let active_tag = if ui.snapshot.orbital.has_active_personal_vehicle() {
        ui.snapshot.orbital.active_vehicle.spec().callsign_tag
    } else {
        "CTA-TRANSIT"
    };
    let meta_line1 = format!(
        "ACTIVE: {}  |  OWNED: {}/5",
        active_tag,
        ui.snapshot.owned_count()
    );
    let meta_line2 = format!("CREDITS: {} CR", format_credits(ui.snapshot.credits));
    c.text_right(layout.header_meta.right(), layout.header_meta.y + 3.0 * s, 1.12 * s, col_white, &meta_line1);
    c.text_right(layout.header_meta.right(), layout.header_meta.y + 23.0 * s, 1.24 * s, col_gold, &meta_line2);

    // ---------------------------------------------------------------------------------------------
    // B. LEFT HALF -- HOLOGRAPHIC 3D SHIP PREVIEW FRAME & INDEX PILLS
    // ---------------------------------------------------------------------------------------------
    c.kotor_chamfer_panel(layout.left_panel, 11.0 * s, panel_top, panel_bot, col_teal, true);
    c.text_fit(
        layout.preview_header.x,
        layout.preview_header.y + 8.0 * s,
        1.16 * s,
        (layout.ship_pills[0].x - layout.preview_header.x - 8.0 * s).max(80.0),
        col_cyan,
        &format!("BAY PREVIEW // {} ({})", entry.pad_label, spec.callsign_tag),
    );

    // 5 clickable ship selector index pills (`1..5`)
    for (i, &pill) in layout.ship_pills.iter().enumerate() {
        let is_sel = i == ui.selected_idx;
        let is_hov = ui.hovered == Some(ShipSelectorControl::ShipPill(i));
        let owned = ui.snapshot.orbital.owns_vehicle(SHIP_CATALOG[i].vehicle);
        let fill = if is_sel {
            [0.06, 0.24, 0.28, 0.96]
        } else if is_hov {
            [0.04, 0.16, 0.20, 0.92]
        } else {
            [0.014, 0.052, 0.068, 0.88]
        };
        let bcol = if is_sel {
            col_gold
        } else if is_hov {
            col_cyan
        } else if owned {
            col_green
        } else {
            col_dark_teal
        };
        c.rect(pill.x, pill.y, pill.w, pill.h, fill);
        c.rect_outline(pill.x, pill.y, pill.w, pill.h, if is_sel { 1.8 } else { 1.0 }, bcol);
        c.text_centered(
            pill.cx(),
            pill.y + (pill.h - 9.0 * s) * 0.5,
            1.02 * s,
            if is_sel { col_gold } else if owned { col_green } else { col_dim },
            &format!("{}", i + 1),
        );
    }

    // Recessed dark holographic viewport well (3D GLB renders directly into `layout.viewport_3d`)
    c.kotor_chamfer_panel(
        layout.viewport_3d,
        8.0 * s,
        [0.005, 0.022, 0.032, 0.98],
        [0.002, 0.010, 0.018, 0.98],
        col_blue,
        false,
    );
    // Subtle holographic horizon grid lines behind the 3D ship
    let grid_col = [0.08, 0.44, 0.52, 0.18];
    for step in 1..6 {
        let gy = layout.viewport_3d.y + layout.viewport_3d.h * (step as f32 / 6.0);
        c.line_px((layout.viewport_3d.x + 8.0 * s, gy), (layout.viewport_3d.right() - 8.0 * s, gy), 0.6, grid_col);
    }
    for step in 1..6 {
        let gx = layout.viewport_3d.x + layout.viewport_3d.w * (step as f32 / 6.0);
        c.line_px((gx, layout.viewport_3d.y + 8.0 * s), (gx, layout.viewport_3d.bottom() - 8.0 * s), 0.6, grid_col);
    }

    // Preview footer telemetry strip (Yaw, Pitch, Zoom, GLB path)
    c.kotor_chamfer_panel(layout.preview_footer, 6.0 * s, inner_top, inner_bot, col_dark_teal, false);
    let mref = ui.current_model_ref();
    let yaw_deg = ui.rig.preview_yaw_rad.to_degrees().rem_euclid(360.0);
    let pitch_deg = ui.rig.preview_pitch_rad.to_degrees();
    let orbit_lbl = if ui.rig.manual_spin_cooldown_s > 0.0 { "MANUAL" } else { "AUTO-ORBIT" };
    c.text_fit(
        layout.preview_footer.x + 10.0 * s,
        layout.preview_footer.y + 6.0 * s,
        0.96 * s,
        layout.preview_footer.w - 20.0 * s,
        col_cyan,
        &format!(
            "YAW {:03.0} DEG  |  PITCH {:+.0} DEG  |  ZOOM {:.2}X  |  {}",
            yaw_deg, pitch_deg, ui.rig.preview_zoom, orbit_lbl
        ),
    );
    c.text_fit(
        layout.preview_footer.x + 10.0 * s,
        layout.preview_footer.y + 24.0 * s,
        0.88 * s,
        layout.preview_footer.w - 20.0 * s,
        col_dim,
        &format!(
            "ASSET: {}  |  HULL {:.1}M X {:.1}M X {:.1}M",
            mref.glb_rel_path, spec.mesh.length_m, spec.mesh.wingspan_m, spec.mesh.height_m
        ),
    );

    // ---------------------------------------------------------------------------------------------
    // C. RIGHT HALF -- STRUCTURED STAT CARD + TACTICAL PASSIVE + FRAMED FLAVOR TEXT
    // ---------------------------------------------------------------------------------------------
    c.kotor_chamfer_panel(layout.right_panel, 11.0 * s, panel_top, panel_bot, col_teal, true);

    // C1. Ship Identity & Status Header
    c.kotor_chamfer_panel(layout.stat_header, 7.0 * s, inner_top, inner_bot, col_dark_teal, false);
    let sh = layout.stat_header;
    let pad_in = 10.0 * s;

    // Class badge pill (top-left) + Status badge pill (top-right)
    let badge_h = (22.0 * s).min(sh.h * 0.30);
    let class_w = (c.measure_text_px(0.95 * s, entry.class_badge) + 18.0 * s).min(sh.w * 0.44);
    let class_rect = UiRect::new(sh.x + pad_in, sh.y + 8.0 * s, class_w, badge_h);
    c.rect(class_rect.x, class_rect.y, class_rect.w, class_rect.h, [0.04, 0.16, 0.22, 0.94]);
    c.rect_outline(class_rect.x, class_rect.y, class_rect.w, class_rect.h, 1.1, col_blue);
    c.text_centered(class_rect.cx(), class_rect.y + (class_rect.h - 9.0 * s) * 0.5, 0.92 * s, col_cyan, entry.class_badge);

    let (status_text, status_col) = match status {
        ShipOwnershipStatus::Active => ("ACTIVE".to_string(), col_green),
        ShipOwnershipStatus::Owned => ("OWNED".to_string(), col_cyan),
        ShipOwnershipStatus::Purchasable { cost } => {
            (format!("AVAILABLE - {} CR", format_credits(cost)), col_gold)
        }
        ShipOwnershipStatus::InsufficientCredits { cost, .. } => {
            (format!("LOCKED - {} CR", format_credits(cost)), col_amber)
        }
        ShipOwnershipStatus::StandingLocked { cost, .. } => {
            (format!("LOCKED - {} CR", format_credits(cost)), col_red)
        }
    };
    let st_w = (c.measure_text_px(0.95 * s, &status_text) + 18.0 * s).min(sh.w * 0.48);
    let st_rect = UiRect::new(sh.right() - pad_in - st_w, sh.y + 8.0 * s, st_w, badge_h);
    c.rect(st_rect.x, st_rect.y, st_rect.w, st_rect.h, [status_col[0] * 0.14, status_col[1] * 0.14, status_col[2] * 0.14, 0.95]);
    c.rect_outline(st_rect.x, st_rect.y, st_rect.w, st_rect.h, 1.3, status_col);
    c.text_centered(st_rect.cx(), st_rect.y + (st_rect.h - 9.0 * s) * 0.5, 0.92 * s, status_col, &status_text);

    // Ship Name + Manufacturer + Pricing/Standing Subtitle
    c.text_fit(
        sh.x + pad_in,
        class_rect.bottom() + 9.0 * s,
        1.44 * s,
        sh.w - 2.0 * pad_in,
        col_white,
        &spec.name.to_ascii_uppercase(),
    );

    let sub_line = match status {
        ShipOwnershipStatus::StandingLocked { gate, .. } => {
            format!(
                "{}  //  GATE: {}",
                spec.manufacturer.to_ascii_uppercase(),
                format_standing_gate_label(gate, ui.snapshot.orbital.tsf_hangar_unlocked)
            )
        }
        _ => {
            let loy = ui.snapshot.loyalty_discounts_pct[ui.selected_idx];
            let prosp = ui.snapshot.prosperity_discount_pct;
            if loy > 0 || prosp > 0 {
                format!(
                    "{}  //  DISCOUNT: -{}% PROSP -{}% LOYALTY",
                    spec.manufacturer.to_ascii_uppercase(),
                    prosp,
                    loy
                )
            } else {
                format!(
                    "{}  //  {}",
                    spec.manufacturer.to_ascii_uppercase(),
                    spec.role.to_ascii_uppercase()
                )
            }
        }
    };
    c.text_fit(
        sh.x + pad_in,
        sh.bottom() - 18.0 * s,
        0.92 * s,
        sh.w - 2.0 * pad_in,
        match status {
            ShipOwnershipStatus::StandingLocked { .. } => col_red,
            _ => col_dim,
        },
        &sub_line,
    );

    // C2. 5 Segmented 2004 KOTOR II Cyan/Amber Visual Stat Bars
    c.kotor_chamfer_panel(layout.stat_bars_box, 7.0 * s, inner_top, inner_bot, col_dark_teal, false);
    let bars = compute_ship_stat_bars(entry, ui.snapshot.orbital.upgrades);
    const SEGMENTS: usize = 20;
    for (bar, &row) in bars.iter().zip(layout.stat_rows.iter()) {
        // Row header: label left, numeric readout right
        c.text_fit(row.x, row.y + 1.0 * s, 0.96 * s, row.w * 0.56, col_cyan, bar.label);
        c.text_right(row.right(), row.y + 1.0 * s, 0.92 * s, col_white, &bar.value_text);

        // Segmented bar trough
        let bar_y = row.y + (row.h * 0.46).max(14.0 * s);
        let bar_h = (row.bottom() - bar_y - 2.0 * s).clamp(7.0, 16.0 * s);
        c.rect(row.x, bar_y, row.w, bar_h, [0.008, 0.024, 0.034, 0.95]);
        c.rect_outline(row.x, bar_y, row.w, bar_h, 0.9, col_dark_teal);

        let seg_pad = 2.0 * s;
        let seg_gap = (2.2 * s).max(1.2);
        let avail_w = (row.w - 2.0 * seg_pad - ((SEGMENTS - 1) as f32) * seg_gap).max(20.0);
        let seg_w = avail_w / (SEGMENTS as f32);
        let base_lit = (bar.base_frac * SEGMENTS as f32).round().clamp(1.0, SEGMENTS as f32) as usize;
        let tot_lit = (bar.total_frac * SEGMENTS as f32).round().clamp(base_lit as f32, SEGMENTS as f32) as usize;

        for seg in 0..SEGMENTS {
            let sx = row.x + seg_pad + (seg as f32) * (seg_w + seg_gap);
            let seg_col = if seg < base_lit {
                // Classic KOTOR II teal-to-cyan energy bar gradient across active pips
                let t = seg as f32 / (SEGMENTS as f32);
                [
                    gui_colours::NORMAL[0] + (gui_colours::CYAN[0] - gui_colours::NORMAL[0]) * t,
                    gui_colours::NORMAL[1] + (gui_colours::CYAN[1] - gui_colours::NORMAL[1]) * t,
                    gui_colours::NORMAL[2] + (gui_colours::CYAN[2] - gui_colours::NORMAL[2]) * t,
                    0.96,
                ]
            } else if seg < tot_lit {
                // Installed upgrade-tier bonus pips glow warm amber/gold
                col_amber
            } else {
                [0.03, 0.11, 0.13, 0.55]
            };
            c.rect(sx, bar_y + 2.0, seg_w, (bar_h - 4.0).max(3.0), seg_col);
        }
    }

    // C3. Special Tactical Passive Band
    c.kotor_chamfer_panel(layout.passive_box, 6.0 * s, [0.018, 0.054, 0.068, 0.94], inner_bot, col_gold, false);
    c.text(
        layout.passive_box.x + 10.0 * s,
        layout.passive_box.y + 6.0 * s,
        0.90 * s,
        col_gold,
        "TACTICAL PASSIVE",
    );
    c.draw_wrapped_clipped(
        layout.passive_box.x + 10.0 * s,
        layout.passive_box.y + 21.0 * s,
        layout.passive_box.w - 20.0 * s,
        layout.passive_box.bottom() - 4.0 * s,
        0.92 * s,
        14.0 * s,
        col_white,
        entry.tactical_passive,
    );

    // C4. Bottom Framed Flavor Text Box (`HARDWARE DOSSIER`)
    c.kotor_chamfer_panel(layout.flavor_box, 7.0 * s, inner_top, inner_bot, col_teal, false);
    c.text(
        layout.flavor_box.x + 10.0 * s,
        layout.flavor_box.y + 7.0 * s,
        0.92 * s,
        col_cyan,
        "HARDWARE DOSSIER",
    );
    c.line_px(
        (layout.flavor_box.x + 10.0 * s, layout.flavor_box.y + 21.0 * s),
        (layout.flavor_box.right() - 10.0 * s, layout.flavor_box.y + 21.0 * s),
        0.8,
        col_dark_teal,
    );
    c.draw_wrapped_clipped(
        layout.flavor_box.x + 10.0 * s,
        layout.flavor_box.y + 27.0 * s,
        layout.flavor_box.w - 20.0 * s,
        layout.flavor_box.bottom() - 6.0 * s,
        0.94 * s,
        15.0 * s,
        [0.82, 0.92, 0.94, 0.96],
        entry.flavor_text,
    );

    // ---------------------------------------------------------------------------------------------
    // D. FOOTER CONTROLS BAR (OG XBOX GLYPHS + INTERACTIVE ACTION & EXIT BUTTONS)
    // ---------------------------------------------------------------------------------------------
    c.kotor_chamfer_panel(layout.footer, 9.0 * s, panel_top, panel_bot, col_teal, true);
    let prompts_text = if layout.footer_prompts.w >= 540.0 * s {
        "[D-PAD L/R] CYCLE SHIP   [RS] ROTATE MODEL   [A] SELECT / EQUIP / BUY   [B] EXIT"
    } else {
        "[D-PAD L/R] SHIP  [RS] ROTATE  [A] SELECT  [B] EXIT"
    };
    c.text_fit(
        layout.footer_prompts.x,
        layout.footer_prompts.y + (layout.footer_prompts.h - 10.0 * s) * 0.5,
        1.04 * s,
        layout.footer_prompts.w,
        col_dim,
        prompts_text,
    );

    // Primary Action Button (`[A] EQUIP`, `[A] BUY <COST> CR`, `[A] ACTIVE`, or `[A] LOCKED`)
    let (prim_label, prim_col) = match status {
        ShipOwnershipStatus::Active => ("[A] ACTIVE CRAFT".to_string(), col_green),
        ShipOwnershipStatus::Owned => ("[A] EQUIP CRAFT".to_string(), col_cyan),
        ShipOwnershipStatus::Purchasable { cost } => {
            (format!("[A] BUY ({} CR)", format_credits(cost)), col_gold)
        }
        ShipOwnershipStatus::InsufficientCredits { .. } => ("[A] NEED CREDITS".to_string(), col_amber),
        ShipOwnershipStatus::StandingLocked { .. } => ("[A] LOCKED".to_string(), col_grey),
    };
    let prim_hov = ui.hovered == Some(ShipSelectorControl::PrimaryAction);
    let prim_border = if prim_hov {
        rgba3(gui_colours::HIGHLIGHT, 0.95 + 0.05 * pulse)
    } else {
        prim_col
    };
    c.kotor_chamfer_panel(
        layout.btn_primary,
        6.0 * s,
        [prim_col[0] * 0.16, prim_col[1] * 0.16, prim_col[2] * 0.16, if prim_hov { 0.98 } else { 0.88 }],
        [0.01, 0.03, 0.04, 0.94],
        prim_border,
        false,
    );
    c.text_centered(
        layout.btn_primary.cx(),
        layout.btn_primary.y + (layout.btn_primary.h - 10.0 * s) * 0.5,
        1.06 * s,
        prim_col,
        &prim_label,
    );

    // Exit Button (`[B] EXIT TERMINAL`)
    let exit_hov = ui.hovered == Some(ShipSelectorControl::Exit);
    let exit_border = if exit_hov { col_gold } else { col_teal };
    c.kotor_chamfer_panel(
        layout.btn_exit,
        6.0 * s,
        if exit_hov { [0.06, 0.18, 0.22, 0.96] } else { inner_top },
        inner_bot,
        exit_border,
        false,
    );
    c.text_centered(
        layout.btn_exit.cx(),
        layout.btn_exit.y + (layout.btn_exit.h - 10.0 * s) * 0.5,
        1.04 * s,
        if exit_hov { col_gold } else { col_white },
        "[B] EXIT",
    );

    c.verts
}

/// Builds the 2D foreground overlay drawn strictly ON TOP of the live 3D ship preview viewport
/// (subtle translucent scanlines, corner reticle ticks, `< [D-PAD] >` cycle chevrons, and timed
/// status/refusal feedback banner).
pub fn build_terminal_foreground_verts(
    ui: &ShipSelectorUi,
    size: (u32, u32),
    font: Option<&TerminalFontAtlas>,
) -> Vec<TerminalVert2D> {
    let layout = ShipSelectorLayout::compute(size.0, size.1);
    let s = layout.scale;
    let mut c = TerminalCanvas::new(layout.screen.w.round() as u32, layout.screen.h.round() as u32, font);

    let col_cyan = rgba3(gui_colours::CYAN, 0.96);
    let col_teal = rgba3(gui_colours::NORMAL, 0.90);
    let col_gold = rgba3(gui_colours::GOLD, 0.98);
    let col_green = rgba3(gui_colours::HEAL_GREEN, 0.98);
    let col_amber = rgba3(gui_colours::AMBER, 0.98);
    let col_red = rgba3(gui_colours::RED, 0.98);
    let col_white = rgba3(gui_colours::WHITE, 0.98);

    // 1. Subtle holographic scanlines across the 3D viewport (never obscuring ship silhouette)
    let vp = layout.viewport_3d;
    let line_step = (6.0 * s).max(4.0);
    let mut sy = vp.y + 4.0;
    while sy < vp.bottom() - 4.0 {
        c.rect(vp.x + 3.0, sy, (vp.w - 6.0).max(0.0), 1.0, [0.16, 0.78, 0.88, 0.055]);
        sy += line_step;
    }

    // 2. Corner optical reticle brackets inside `viewport_3d`
    let tk = 16.0 * s;
    let br = 10.0 * s;
    for &(cx, cy, dx, dy) in &[
        (vp.x + br, vp.y + br, 1.0f32, 1.0f32),
        (vp.right() - br, vp.y + br, -1.0, 1.0),
        (vp.x + br, vp.bottom() - br, 1.0, -1.0),
        (vp.right() - br, vp.bottom() - br, -1.0, -1.0),
    ] {
        c.line_px((cx, cy), (cx + dx * tk, cy), 1.2, col_cyan);
        c.line_px((cx, cy), (cx, cy + dy * tk), 1.2, col_cyan);
    }

    // 3. Left & Right `< [D-PAD] >` interactive cycle chevron buttons
    for &(rect, ctrl, glyph, sub) in &[
        (layout.btn_prev, ShipSelectorControl::PrevShip, "<", "L"),
        (layout.btn_next, ShipSelectorControl::NextShip, ">", "R"),
    ] {
        let hov = ui.hovered == Some(ctrl);
        let fill = if hov { [0.06, 0.24, 0.30, 0.90] } else { [0.012, 0.056, 0.074, 0.78] };
        let bcol = if hov { col_gold } else { col_teal };
        c.kotor_chamfer_panel(rect, 6.0 * s, fill, [0.006, 0.022, 0.032, 0.86], bcol, false);
        c.text_centered(rect.cx(), rect.cy() - 16.0 * s, 2.0 * s, if hov { col_gold } else { col_cyan }, glyph);
        c.text_centered(rect.cx(), rect.cy() + 12.0 * s, 0.82 * s, col_white, sub);
    }

    // 4. Optional timed feedback / refusal toast banner inside lower viewport
    if let Some(ref fb) = ui.feedback {
        let fb_col = match fb.tone {
            FeedbackTone::Info => col_cyan,
            FeedbackTone::Success => col_green,
            FeedbackTone::Warning => col_amber,
            FeedbackTone::Error => col_red,
        };
        let b = layout.feedback_banner;
        c.kotor_chamfer_panel(
            b,
            6.0 * s,
            [fb_col[0] * 0.16, fb_col[1] * 0.16, fb_col[2] * 0.16, 0.94],
            [0.01, 0.02, 0.03, 0.96],
            fb_col,
            false,
        );
        c.text_centered(b.cx(), b.y + (b.h - 10.0 * s) * 0.5, 0.98 * s, fb_col, &fb.text);
    }

    c.verts
}

// =================================================================================================
// 7. Live `wgpu` 3D GLB Turntable + 2D KOTOR Terminal Renderer (`ShipSelectorGpu`)
// =================================================================================================

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ShipPreviewVert {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    emissive: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ShipPreviewUniforms {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    key_dir_i: [f32; 4],
    key_rgb: [f32; 4],
    rim_dir_i: [f32; 4],
    rim_rgb: [f32; 4],
    uplight_rgb: [f32; 4],
    ambient_fresnel: [f32; 4],
}

const SHADER_SHIP_3D: &str = r#"
struct ShipUniforms {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    cam_pos: vec4<f32>,
    key_dir_i: vec4<f32>,
    key_rgb: vec4<f32>,
    rim_dir_i: vec4<f32>,
    rim_rgb: vec4<f32>,
    uplight_rgb: vec4<f32>,
    ambient_fresnel: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: ShipUniforms;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) emissive: f32,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_n: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) emissive: f32,
};

@vertex
fn vs_ship(in: VIn) -> VOut {
    let wp = (u.model * vec4<f32>(in.pos, 1.0)).xyz;
    let wn = normalize((u.model * vec4<f32>(in.normal, 0.0)).xyz);
    var out: VOut;
    out.clip = u.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_n = wn;
    out.color = in.color;
    out.emissive = in.emissive;
    return out;
}

@fragment
fn fs_ship(in: VOut) -> @location(0) vec4<f32> {
    let n = normalize(in.world_n);
    let v = normalize(u.cam_pos.xyz - in.world_pos);
    let key_l = normalize(u.key_dir_i.xyz);
    let rim_l = normalize(u.rim_dir_i.xyz);

    let ndl_key = max(dot(n, key_l), 0.0);
    let ndl_rim = max(dot(n, rim_l), 0.0);
    let up_bounce = max(-n.y, 0.0) * 0.45 + 0.12;

    let h_key = normalize(key_l + v);
    let spec = pow(max(dot(n, h_key), 0.0), 28.0) * 0.42;

    let fresnel = pow(1.0 - max(dot(n, v), 0.0), 2.6) * u.ambient_fresnel.w;

    let lit = in.color * (
        u.ambient_fresnel.xyz
        + u.key_rgb.xyz * (ndl_key * 0.92)
        + u.rim_rgb.xyz * (ndl_rim * 0.56)
        + u.uplight_rgb.xyz * up_bounce
    ) + u.key_rgb.xyz * spec + vec3<f32>(0.24, 0.92, 0.96) * fresnel;

    let col = mix(lit, in.color * 1.45, clamp(in.emissive, 0.0, 1.0));
    let mapped = col / (col + vec3<f32>(0.65));
    return vec4<f32>(clamp(mapped * 1.28, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const SHADER_TERMINAL_2D: &str = r#"
@group(0) @binding(0) var font_tex: texture_2d<f32>;
@group(0) @binding(1) var font_samp: sampler;

struct VIn2D {
    @location(0) pos: vec2<f32>,
    @location(1) col: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

struct VOut2D {
    @builtin(position) clip: vec4<f32>,
    @location(0) col: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_2d(in: VIn2D) -> VOut2D {
    var out: VOut2D;
    out.clip = vec4<f32>(in.pos, 0.0, 1.0);
    out.col = in.col;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_2d(in: VOut2D) -> @location(0) vec4<f32> {
    let texel = textureSample(font_tex, font_samp, clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    if (in.uv.x < -0.5) {
        return in.col;
    }
    return vec4<f32>(in.col.rgb * texel.rgb, in.col.a * texel.a);
}
"#;

/// Baked centered 3D mesh for one Module 074 orbital ship (loaded from real `.glb` when present).
pub struct BakedShipPreviewMesh {
    pub vehicle: OrbitalVehicleId,
    pub loaded_from_glb: bool,
    pub glb_path: Option<PathBuf>,
    pub bounding_radius: f32,
    pub deck_y: f32,
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
    verts: Vec<ShipPreviewVert>,
}

impl BakedShipPreviewMesh {
    pub fn vertex_count(&self) -> usize {
        self.verts.len()
    }

    /// Loads the real binary glTF 2.0 `.glb` for `vehicle` and bakes centered Y-up turntable
    /// geometry with embedded baseColor PNG sampling, falling back to a procedural silhouette if
    /// the pack file is absent.
    pub fn load_or_fallback(vehicle: OrbitalVehicleId, pack_dir: Option<&Path>) -> Self {
        if let Some(path) = space_models::resolve_orbital_ship_glb_path(vehicle, pack_dir)
            && let Ok(asset) = GlbAsset::load(&path)
            && let Some(baked) = Self::from_glb_asset(vehicle, &asset, path)
        {
            return baked;
        }
        Self::procedural_fallback(vehicle)
    }

    fn from_glb_asset(vehicle: OrbitalVehicleId, asset: &GlbAsset, path: PathBuf) -> Option<Self> {
        let mut raw_verts: Vec<ShipPreviewVert> = Vec::new();
        let mut bmin = Vec3::splat(f32::MAX);
        let mut bmax = Vec3::splat(f32::MIN);

        for prim in &asset.primitives {
            if prim.positions.is_empty() || prim.indices.len() < 3 {
                continue;
            }
            let xf = asset.rest_world.get(prim.node_idx).copied().unwrap_or(Mat4::IDENTITY);
            let mat = prim.material_idx.and_then(|i| asset.materials.get(i));
            let bc_img = mat
                .and_then(|m| m.base_color_image)
                .and_then(|i| asset.images.get(i));
            let bc_factor = mat.map_or([0.75, 0.80, 0.84, 1.0], |m| m.base_color_factor);
            let em_factor = mat.map_or([0.0; 3], |m| m.emissive_factor);
            let em_strength = em_factor[0].max(em_factor[1]).max(em_factor[2]);

            for tri in prim.indices.chunks_exact(3) {
                let i0 = tri[0] as usize;
                let i1 = tri[1] as usize;
                let i2 = tri[2] as usize;
                if i0 >= prim.positions.len() || i1 >= prim.positions.len() || i2 >= prim.positions.len() {
                    continue;
                }
                let to_y_up = |p: Vec3| -> Vec3 {
                    let wp = xf.transform_point3(p);
                    // Right-handed Odyssey (+Z up, +Y fwd) -> Turntable (+Y up, -Z fwd), det = +1
                    Vec3::new(wp.x, wp.z, -wp.y)
                };
                let p0 = to_y_up(prim.positions[i0]);
                let p1 = to_y_up(prim.positions[i1]);
                let p2 = to_y_up(prim.positions[i2]);
                let face_n = (p1 - p0).cross(p2 - p0).normalize_or_zero();

                for (idx, wp) in [(i0, p0), (i1, p1), (i2, p2)] {
                    bmin = bmin.min(wp);
                    bmax = bmax.max(wp);
                    let wn = prim
                        .normals
                        .get(idx)
                        .map(|&n| {
                            let tr = xf.transform_vector3(n);
                            let yn = Vec3::new(tr.x, tr.z, -tr.y).normalize_or_zero();
                            if yn.length_squared() > 0.1 { yn } else { face_n }
                        })
                        .unwrap_or(face_n);
                    let uv = prim.uvs.get(idx).copied().unwrap_or([0.5, 0.5]);
                    let mut rgb = if let Some(img) = bc_img {
                        let s = sample_glb_image_rgb(img, uv);
                        [s[0] * bc_factor[0], s[1] * bc_factor[1], s[2] * bc_factor[2]]
                    } else {
                        [bc_factor[0], bc_factor[1], bc_factor[2]]
                    };
                    if em_strength > 0.35 {
                        rgb = [
                            rgb[0].max(em_factor[0]),
                            rgb[1].max(em_factor[1]),
                            rgb[2].max(em_factor[2]),
                        ];
                    }
                    raw_verts.push(ShipPreviewVert {
                        pos: wp.to_array(),
                        normal: if wn.length_squared() > 0.05 { wn.to_array() } else { [0.0, 1.0, 0.0] },
                        color: rgb,
                        emissive: if em_strength > 0.35 { 0.85 } else { 0.0 },
                    });
                }
            }
        }

        if raw_verts.is_empty() || !bmin.x.is_finite() || !bmax.x.is_finite() {
            return None;
        }
        let center = (bmin + bmax) * 0.5;
        let mut max_r2 = 0.0f32;
        for v in &mut raw_verts {
            let p = Vec3::from_array(v.pos) - center;
            v.pos = p.to_array();
            max_r2 = max_r2.max(p.length_squared());
        }
        let aabb_min = bmin - center;
        let aabb_max = bmax - center;
        Some(Self {
            vehicle,
            loaded_from_glb: true,
            glb_path: Some(path),
            bounding_radius: max_r2.sqrt().max(1.5),
            deck_y: aabb_min.y,
            aabb_min,
            aabb_max,
            verts: raw_verts,
        })
    }

    fn procedural_fallback(vehicle: OrbitalVehicleId) -> Self {
        let m = &vehicle.spec().mesh;
        let mut verts = Vec::with_capacity(256);
        let hull = m.hull_rgb;
        let trim = m.trim_rgb;
        let glass = m.cockpit_tint_rgb;
        let glow = m.engine_glow_rgb;

        match m.style {
            VehicleBodyStyle::CorellianMuscleRunabout => {
                push_ship_box(&mut verts, Vec3::new(0.0, 0.0, -0.1), Vec3::new(1.55, 0.58, 3.8), hull, 0.0);
                push_ship_box(&mut verts, Vec3::new(0.0, 0.58, -0.35), Vec3::new(0.9, 0.34, 1.5), glass, 0.0);
                for sx in [-1.35f32, 1.35] {
                    push_ship_box(&mut verts, Vec3::new(sx, 0.10, 0.15), Vec3::new(0.45, 0.42, 3.1), trim, 0.0);
                }
            }
            VehicleBodyStyle::TsfPatrolCutter => {
                push_ship_box(&mut verts, Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.2, 0.72, 4.3), hull, 0.0);
                push_ship_box(&mut verts, Vec3::new(0.0, 0.1, 0.4), Vec3::new(2.9, 0.28, 1.5), trim, 0.0);
                push_ship_box(&mut verts, Vec3::new(0.0, 0.72, -0.5), Vec3::new(1.0, 0.40, 1.6), glass, 0.0);
            }
            VehicleBodyStyle::ExchangeSmugglerSkiff => {
                push_ship_box(&mut verts, Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.1, 0.55, 4.2), hull, 0.0);
                push_ship_box(&mut verts, Vec3::new(0.0, 0.05, 0.9), Vec3::new(3.3, 0.22, 1.2), trim, 0.0);
                push_ship_box(&mut verts, Vec3::new(0.0, 0.52, -0.4), Vec3::new(0.88, 0.30, 1.7), glass, 0.0);
            }
            VehicleBodyStyle::IthorianCruiser => {
                for sx in [-1.8f32, 1.8] {
                    push_ship_box(&mut verts, Vec3::new(sx, 0.0, 0.0), Vec3::new(0.82, 0.72, 4.8), hull, 0.0);
                }
                push_ship_box(&mut verts, Vec3::new(0.0, 0.05, 0.0), Vec3::new(1.9, 0.62, 2.5), trim, 0.0);
                push_ship_box(&mut verts, Vec3::new(0.0, 0.76, -1.1), Vec3::new(1.2, 0.42, 1.8), glass, 0.0);
            }
            VehicleBodyStyle::UtilityShuttle | VehicleBodyStyle::MunicipalShuttle => {
                push_ship_box(
                    &mut verts,
                    Vec3::ZERO,
                    Vec3::new(m.wingspan_m * 0.40, m.height_m * 0.38, m.length_m * 0.44),
                    hull,
                    0.0,
                );
                push_ship_box(
                    &mut verts,
                    Vec3::new(0.0, 0.45, -m.length_m * 0.28),
                    Vec3::new(m.wingspan_m * 0.28, m.height_m * 0.22, 1.3),
                    glass,
                    0.0,
                );
            }
        }
        for &noz in m.engine_nozzles {
            push_ship_box(&mut verts, Vec3::from_array(noz), Vec3::new(0.32, 0.32, 0.36), glow, 0.95);
        }

        let mut bmin = Vec3::splat(f32::MAX);
        let mut bmax = Vec3::splat(f32::MIN);
        let mut max_r2 = 0.0f32;
        for v in &verts {
            let p = Vec3::from_array(v.pos);
            bmin = bmin.min(p);
            bmax = bmax.max(p);
            max_r2 = max_r2.max(p.length_squared());
        }
        Self {
            vehicle,
            loaded_from_glb: false,
            glb_path: None,
            bounding_radius: max_r2.sqrt().max(2.0),
            deck_y: bmin.y,
            aabb_min: bmin,
            aabb_max: bmax,
            verts,
        }
    }
}

fn sample_glb_image_rgb(img: &crate::redeemed_glb::GlbImage, uv: [f32; 2]) -> [f32; 3] {
    if img.width == 0 || img.height == 0 || img.rgba.len() < 4 {
        return [0.75, 0.78, 0.82];
    }
    let u = uv[0].rem_euclid(1.0);
    let v = uv[1].rem_euclid(1.0);
    let x = ((u * (img.width - 1) as f32).round() as usize).min(img.width as usize - 1);
    let y = ((v * (img.height - 1) as f32).round() as usize).min(img.height as usize - 1);
    let off = (y * img.width as usize + x) * 4;
    if off + 2 < img.rgba.len() {
        [
            img.rgba[off] as f32 / 255.0,
            img.rgba[off + 1] as f32 / 255.0,
            img.rgba[off + 2] as f32 / 255.0,
        ]
    } else {
        [0.75, 0.78, 0.82]
    }
}

fn push_ship_box(
    out: &mut Vec<ShipPreviewVert>,
    center: Vec3,
    half: Vec3,
    color: [f32; 3],
    emissive: f32,
) {
    let corners = [
        center + Vec3::new(-half.x, -half.y, -half.z),
        center + Vec3::new(half.x, -half.y, -half.z),
        center + Vec3::new(half.x, half.y, -half.z),
        center + Vec3::new(-half.x, half.y, -half.z),
        center + Vec3::new(-half.x, -half.y, half.z),
        center + Vec3::new(half.x, -half.y, half.z),
        center + Vec3::new(half.x, half.y, half.z),
        center + Vec3::new(-half.x, half.y, half.z),
    ];
    let faces = [
        ([4, 5, 6, 7], [0.0, 0.0, 1.0]),
        ([1, 0, 3, 2], [0.0, 0.0, -1.0]),
        ([5, 1, 2, 6], [1.0, 0.0, 0.0]),
        ([0, 4, 7, 3], [-1.0, 0.0, 0.0]),
        ([7, 6, 2, 3], [0.0, 1.0, 0.0]),
        ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
    ];
    for (idx, n) in faces {
        let a = corners[idx[0]].to_array();
        let b = corners[idx[1]].to_array();
        let c = corners[idx[2]].to_array();
        let d = corners[idx[3]].to_array();
        for p in [a, b, c, a, c, d] {
            out.push(ShipPreviewVert { pos: p, normal: n, color, emissive });
        }
    }
}

/// Generates a holographic KOTOR II cyan display pedestal ring & radial grid under the ship.
fn build_turntable_pedestal_verts(radius: f32) -> Vec<ShipPreviewVert> {
    let mut out = Vec::with_capacity(512);
    let ring_col = [0.22, 0.88, 0.96];
    let dim_col = [0.08, 0.44, 0.52];
    let segs = 36usize;
    for &(r0, r1, col, em) in &[
        (radius * 0.92, radius * 1.00, ring_col, 0.90),
        (radius * 0.62, radius * 0.66, dim_col, 0.65),
    ] {
        for i in 0..segs {
            let a0 = TAU * (i as f32) / (segs as f32);
            let a1 = TAU * ((i + 1) as f32) / (segs as f32);
            let p0 = [a0.cos() * r0, 0.0, a0.sin() * r0];
            let p1 = [a0.cos() * r1, 0.0, a0.sin() * r1];
            let p2 = [a1.cos() * r1, 0.0, a1.sin() * r1];
            let p3 = [a1.cos() * r0, 0.0, a1.sin() * r0];
            for p in [p0, p1, p2, p0, p2, p3] {
                out.push(ShipPreviewVert { pos: p, normal: [0.0, 1.0, 0.0], color: col, emissive: em });
            }
        }
    }
    // 8 radial azimuth spokes
    let spoke_w = radius * 0.018;
    for k in 0..8 {
        let a = TAU * (k as f32) / 8.0;
        let dx = a.cos();
        let dz = a.sin();
        let nx = -dz * spoke_w;
        let nz = dx * spoke_w;
        let r_in = radius * 0.18;
        let r_out = radius * 0.94;
        let p0 = [dx * r_in - nx, 0.0, dz * r_in - nz];
        let p1 = [dx * r_in + nx, 0.0, dz * r_in + nz];
        let p2 = [dx * r_out + nx, 0.0, dz * r_out + nz];
        let p3 = [dx * r_out - nx, 0.0, dz * r_out - nz];
        for p in [p0, p1, p2, p0, p2, p3] {
            out.push(ShipPreviewVert { pos: p, normal: [0.0, 1.0, 0.0], color: dim_col, emissive: 0.55 });
        }
    }
    out
}

struct GpuShipMesh {
    buf: wgpu::Buffer,
    count: u32,
    bounding_radius: f32,
    deck_y: f32,
}

/// Self-contained pure-`wgpu` renderer drawing BOTH the 2004 OG Xbox KOTOR II 2D terminal chrome
/// and the live spinning 3D GLB ship model directly into `layout.viewport_3d`.
pub struct ShipSelectorGpu {
    format: wgpu::TextureFormat,
    pipe_3d: wgpu::RenderPipeline,
    pipe_2d: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    font_bg: wgpu::BindGroup,
    font_atlas: Option<TerminalFontAtlas>,
    depth_size: (u32, u32),
    depth_view: wgpu::TextureView,
    pedestal_buf: wgpu::Buffer,
    pedestal_count: u32,
    ship_meshes: [GpuShipMesh; 5],
}

impl ShipSelectorGpu {
    /// Initializes GPU pipelines and caches all 5 Module 074 vehicle GLB meshes up front.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        font_atlas: Option<TerminalFontAtlas>,
        pack_dir: Option<&Path>,
    ) -> Self {
        let shader_3d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ship_selector_3d"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SHIP_3D.into()),
        });
        let shader_2d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ship_selector_2d"),
            source: wgpu::ShaderSource::Wgsl(SHADER_TERMINAL_2D.into()),
        });

        let u_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ship_selector_3d_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ship_selector_3d_ubuf"),
            size: std::mem::size_of::<ShipPreviewUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ship_selector_3d_bg"),
            layout: &u_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let pl_3d = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ship_selector_3d_pl"),
            bind_group_layouts: &[&u_bgl],
            push_constant_ranges: &[],
        });
        let pipe_3d = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ship_selector_3d_pipe"),
            layout: Some(&pl_3d),
            vertex: wgpu::VertexState {
                module: &shader_3d,
                entry_point: Some("vs_ship"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ShipPreviewVert>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x3,
                        3 => Float32
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader_3d,
                entry_point: Some("fs_ship"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // 2D KOTOR II UI pipeline + optional bitmap font texture
        let f_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ship_selector_2d_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let (fw, fh, frgba) = match font_atlas.as_ref() {
            Some(fa) => (fa.width.max(1), fa.height.max(1), fa.rgba.as_slice()),
            None => (1u32, 1u32, &[255u8, 255, 255, 255][..]),
        };
        let font_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ship_selector_font_tex"),
            size: wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &font_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            frgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(fw * 4),
                rows_per_image: Some(fh),
            },
            wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
        );
        let font_view = font_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let font_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let font_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ship_selector_2d_bg"),
            layout: &f_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&font_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&font_samp) },
            ],
        });

        let pl_2d = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ship_selector_2d_pl"),
            bind_group_layouts: &[&f_bgl],
            push_constant_ranges: &[],
        });
        let pipe_2d = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ship_selector_2d_pipe"),
            layout: Some(&pl_2d),
            vertex: wgpu::VertexState {
                module: &shader_2d,
                entry_point: Some("vs_2d"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TerminalVert2D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2,
                        1 => Float32x4,
                        2 => Float32x2
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader_2d,
                entry_point: Some("fs_2d"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let ped_verts = build_turntable_pedestal_verts(1.0);
        let pedestal_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ship_selector_pedestal_vb"),
            contents: bytemuck::cast_slice(&ped_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let pedestal_count = ped_verts.len() as u32;

        let ship_meshes = std::array::from_fn(|i| {
            let baked = BakedShipPreviewMesh::load_or_fallback(SHIP_CATALOG[i].vehicle, pack_dir);
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ship_selector_mesh_vb"),
                contents: bytemuck::cast_slice(&baked.verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            GpuShipMesh {
                buf,
                count: baked.verts.len() as u32,
                bounding_radius: baked.bounding_radius,
                deck_y: baked.deck_y,
            }
        });

        let depth_size = (1280, 720);
        let depth_view = create_depth_view(device, depth_size);

        Self {
            format,
            pipe_3d,
            pipe_2d,
            uniform_buf,
            uniform_bg,
            font_bg,
            font_atlas,
            depth_size,
            depth_view,
            pedestal_buf,
            pedestal_count,
            ship_meshes,
        }
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    fn ensure_depth(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        let clamped = (size.0.max(1), size.1.max(1));
        if self.depth_size != clamped {
            self.depth_size = clamped;
            self.depth_view = create_depth_view(device, clamped);
        }
    }

    /// Renders the complete 2004 OG Xbox KOTOR II Module 074 Ship-Selector Terminal
    /// (background UI chrome -> live 3D spinning GLB ship inside `layout.viewport_3d` ->
    /// foreground scanlines, chevrons, and feedback banner) onto `target`.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        size: (u32, u32),
        ui: &ShipSelectorUi,
    ) {
        if !ui.open || size.0 == 0 || size.1 == 0 {
            return;
        }
        self.ensure_depth(device, size);

        let layout = ShipSelectorLayout::compute(size.0, size.1);
        let bg_verts = build_terminal_background_verts(ui, size, self.font_atlas.as_ref());
        let fg_verts = build_terminal_foreground_verts(ui, size, self.font_atlas.as_ref());

        let bg_vb = (!bg_verts.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ship_selector_bg_vb"),
                contents: bytemuck::cast_slice(&bg_verts),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let fg_vb = (!fg_verts.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ship_selector_fg_vb"),
                contents: bytemuck::cast_slice(&fg_verts),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        let mesh = &self.ship_meshes[ui.selected_idx % self.ship_meshes.len()];
        let (vx, vy, vw, vh) = layout.to_physical_viewport(layout.viewport_3d, size);
        let sx = (vx.floor() as u32).min(size.0.saturating_sub(1));
        let sy = (vy.floor() as u32).min(size.1.saturating_sub(1));
        let sw = (vw.floor() as u32).max(1).min(size.0.saturating_sub(sx));
        let sh = (vh.floor() as u32).max(1).min(size.1.saturating_sub(sy));
        let aspect = (vw / vh.max(1.0)).clamp(0.45, 3.0);
        let cam = ShipPreviewCamera::from_rig(&ui.rig, mesh.bounding_radius, aspect);
        let light = ShipLightingRig::module_074_bay();

        // Subtle live hover bob on the holographic pedestal
        let clock = if ui.clock_s.is_finite() { ui.clock_s } else { 0.0 };
        let bob_y = (clock * 1.8).sin() * mesh.bounding_radius * 0.015;
        let ship_u = ShipPreviewUniforms {
            view_proj: cam.view_proj.to_cols_array_2d(),
            model: Mat4::from_translation(Vec3::new(0.0, bob_y, 0.0)).to_cols_array_2d(),
            cam_pos: [cam.eye.x, cam.eye.y, cam.eye.z, 1.0],
            key_dir_i: [light.key_dir[0], light.key_dir[1], light.key_dir[2], 1.0],
            key_rgb: [light.key_rgb[0], light.key_rgb[1], light.key_rgb[2], 1.0],
            rim_dir_i: [light.rim_dir[0], light.rim_dir[1], light.rim_dir[2], 1.0],
            rim_rgb: [light.rim_rgb[0], light.rim_rgb[1], light.rim_rgb[2], 1.0],
            uplight_rgb: [light.uplight_rgb[0], light.uplight_rgb[1], light.uplight_rgb[2], 1.0],
            ambient_fresnel: [light.ambient_rgb[0], light.ambient_rgb[1], light.ambient_rgb[2], 0.34],
        };
        let ped_r = mesh.bounding_radius * 1.06;
        let ped_model = Mat4::from_translation(Vec3::new(0.0, mesh.deck_y - 0.14, 0.0))
            * Mat4::from_rotation_y(-clock * 0.22)
            * Mat4::from_scale(Vec3::splat(ped_r));
        let ped_u = ShipPreviewUniforms {
            model: ped_model.to_cols_array_2d(),
            ..ship_u
        };

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ship_selector_enc"),
        });

        // Pass 1: 2D Terminal Background Chrome (Header, Panels, Stat Card, Flavor Box, Footer)
        if let Some(ref vb) = bg_vb {
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ship_selector_bg_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rpass.set_pipeline(&self.pipe_2d);
            rpass.set_bind_group(0, &self.font_bg, &[]);
            rpass.set_vertex_buffer(0, vb.slice(..));
            rpass.draw(0..bg_verts.len() as u32, 0..1);
        }

        // Pass 2a & 2b: Live 3D Holographic Pedestal + Spinning Ship GLB inside physical viewport
        // Upload pedestal uniform and submit pass 2a, then ship uniform for pass 2b cleanly
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&ped_u));
        {
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ship_selector_3d_pedestal"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rpass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
            rpass.set_scissor_rect(sx, sy, sw, sh);
            rpass.set_pipeline(&self.pipe_3d);
            rpass.set_bind_group(0, &self.uniform_bg, &[]);
            rpass.set_vertex_buffer(0, self.pedestal_buf.slice(..));
            rpass.draw(0..self.pedestal_count, 0..1);
        }
        queue.submit(Some(enc.finish()));

        let mut enc2 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ship_selector_enc_ship"),
        });
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&ship_u));
        {
            let mut rpass = enc2.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ship_selector_3d_ship"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rpass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
            rpass.set_scissor_rect(sx, sy, sw, sh);
            rpass.set_pipeline(&self.pipe_3d);
            rpass.set_bind_group(0, &self.uniform_bg, &[]);
            rpass.set_vertex_buffer(0, mesh.buf.slice(..));
            rpass.draw(0..mesh.count, 0..1);
        }

        // Pass 3: 2D Foreground Viewport Overlay (Scanlines, Reticles, `< [D-PAD] >` Chevrons, Toast)
        if let Some(ref vb) = fg_vb {
            let mut rpass = enc2.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ship_selector_fg_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rpass.set_pipeline(&self.pipe_2d);
            rpass.set_bind_group(0, &self.font_bg, &[]);
            rpass.set_vertex_buffer(0, vb.slice(..));
            rpass.draw(0..fg_verts.len() as u32, 0..1);
        }

        queue.submit(Some(enc2.finish()));
    }
}

fn create_depth_view(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ship_selector_depth"),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24Plus,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

// =================================================================================================
// 8. Module 074 Terminal Integration Helpers
// =================================================================================================

/// Returns the Module 074 vehicle yard terminal placeable tag (`pr_m074_term`) for clean
/// `< 15`-line integration from `play_ui.rs` / `window.rs`.
pub const fn module_074_terminal_tag() -> &'static [u8] {
    citadel_hangar_shop::TAG_YARD_TERM
}

/// Convenience helper checking whether `tag` matches the Module 074 Vehicle Sales Terminal.
pub fn is_module_074_vehicle_terminal(tag: &[u8]) -> bool {
    tag.eq_ignore_ascii_case(citadel_hangar_shop::TAG_YARD_TERM)
}

/// Exposes `citadel_orbital::OrbitalVehicleId::PURCHASABLE` count for catalog parity checks.
pub const fn ship_catalog_len() -> usize {
    SHIP_CATALOG.len()
}

// =================================================================================================
// 9. Comprehensive Unit & Live DX12 Offscreen GPU Verification Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_sim::citadel_hangar_shop::YARD_DISPLAY_PADS;
    use tsl_sim::citadel_orbital::{CANON_MODULES_MASK, VehicleUpgrades};

    fn test_snapshot(
        owned_mask: u8,
        active: OrbitalVehicleId,
        credits: u32,
        rep_tsf: i8,
        tsf_open: bool,
    ) -> ShipSelectorSnapshot {
        let orbital = CitadelOrbitalState {
            discovered_mask: CANON_MODULES_MASK,
            active_vehicle: active,
            owned_vehicles_mask: owned_mask,
            upgrades: VehicleUpgrades::default(),
            prosperity: 25,
            tsf_hangar_unlocked: tsf_open,
            rep_tsf,
            rep_exchange: 0,
            rep_ithorians: 0,
            rep_czerka: 0,
            rep_republic: 0,
            rep_hutts: 0,
            ..CitadelOrbitalState::default()
        };
        ShipSelectorSnapshot::from_orbital_state(orbital, credits)
    }

    #[test]
    fn catalog_matches_all_five_module074_ships_real_glbs_and_rule12_pure_ascii() {
        assert_eq!(ship_catalog_len(), OrbitalVehicleId::PURCHASABLE.len());
        assert_eq!(SHIP_CATALOG.len(), YARD_DISPLAY_PADS.len());
        assert!(is_module_074_vehicle_terminal(module_074_terminal_tag()));

        // Rule 12 anti-AI-slop forbidden cliche tokens
        const BANNED_SLOP: [&str; 12] = [
            "testament",
            "tapestry",
            "symphony",
            "unparalleled",
            "cutting-edge",
            "whispers",
            "beacon of",
            "forged in",
            "masterpiece",
            "enigmatic",
            "delve",
            "seamless",
        ];

        for (i, entry) in SHIP_CATALOG.iter().enumerate() {
            assert_eq!(entry.vehicle, OrbitalVehicleId::PURCHASABLE[i]);

            // Pure 7-bit ASCII across every visible string
            for text in [
                entry.class_badge,
                entry.pad_label,
                entry.hardpoints_short,
                entry.tactical_passive,
                entry.flavor_text,
                entry.vehicle.spec().name,
                entry.vehicle.spec().manufacturer,
            ] {
                assert!(!text.is_empty());
                assert!(
                    text.bytes().all(|b| (0x20..=0x7E).contains(&b)),
                    "non-ASCII byte in visible terminal text: {text:?}"
                );
            }
            let lower_flavor = entry.flavor_text.to_ascii_lowercase();
            for bad in BANNED_SLOP {
                assert!(
                    !lower_flavor.contains(bad),
                    "Rule 12 slop token '{bad}' found in {} flavor text",
                    entry.vehicle.spec().name
                );
            }

            // Real GLB exists on disk, loads cleanly via GlbAsset, and produces valid geometry!
            let mref = space_models::orbital_ship_model_ref(entry.vehicle)
                .expect("every catalog ship must have a space_models GLB ref");
            assert_eq!(format!("PAD {:02}", mref.display_pad), entry.pad_label);
            let baked = BakedShipPreviewMesh::load_or_fallback(entry.vehicle, None);
            assert!(
                baked.loaded_from_glb,
                "expected real GLB load for {} ({})",
                entry.vehicle.spec().name,
                mref.glb_rel_path
            );
            assert!(baked.vertex_count() >= 300, "real GLB must contain triangles");
            assert!(baked.bounding_radius > 2.5 && baked.bounding_radius < 15.0);

            // Base and upgraded stat bars strictly within [0.05, 1.0] and monotonic under upgrades
            let base_bars = compute_ship_stat_bars(entry, VehicleUpgrades::default());
            let max_bars = compute_ship_stat_bars(
                entry,
                VehicleUpgrades {
                    engine_tier: 3,
                    weapon_tier: 3,
                    shield_tier: 3,
                    ecm_tier: 3,
                },
            );
            for (b0, b1) in base_bars.iter().zip(max_bars.iter()) {
                assert!((0.05..=1.0).contains(&b0.base_frac));
                assert!(b0.total_frac >= b0.base_frac);
                assert!(b1.total_frac >= b0.total_frac);
                assert!(b1.value_text.bytes().all(|b| (0x20..=0x7E).contains(&b)));
            }
        }
    }

    #[test]
    fn dpad_and_keyboard_cycling_wraps_cleanly_in_both_directions() {
        let mut ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 5000, 0, false));
        assert_eq!(ui.selected_idx, 0);

        // D-Pad Left from index 0 wraps to index 4 (Ithorian Verdant-7)
        let idle = PadFrame::default();
        let dpad_left = PadFrame { hat: Some(270), ..PadFrame::default() };
        let dpad_right = PadFrame { hat: Some(90), ..PadFrame::default() };

        assert_eq!(ui.handle_pad(&idle, &dpad_left, 1.0 / 60.0), ShipSelectorAction::None);
        assert_eq!(ui.selected_idx, 4);
        assert_eq!(ui.current_vehicle(), OrbitalVehicleId::IthorianVerdant7);

        // D-Pad Right from index 4 wraps cleanly back to index 0 (Czerka TS-40)
        assert_eq!(ui.handle_pad(&idle, &dpad_right, 1.0 / 60.0), ShipSelectorAction::None);
        assert_eq!(ui.selected_idx, 0);
        assert_eq!(ui.current_vehicle(), OrbitalVehicleId::CzerkaTs40);

        // Holding D-Pad Right (prev == now) must not double-fire
        assert_eq!(ui.handle_pad(&dpad_right, &dpad_right, 1.0 / 60.0), ShipSelectorAction::None);
        assert_eq!(ui.selected_idx, 0);

        // Keyboard ArrowRight steps 0 -> 1 -> 2 -> 3 -> 4 -> 0
        for expected in [1, 2, 3, 4, 0] {
            assert_eq!(ui.handle_key(KeyCode::ArrowRight, true), ShipSelectorAction::None);
            assert_eq!(ui.selected_idx, expected);
        }
        // Keyboard ArrowLeft from 0 wraps to 4
        assert_eq!(ui.handle_key(KeyCode::ArrowLeft, true), ShipSelectorAction::None);
        assert_eq!(ui.selected_idx, 4);

        // Escape closes cleanly
        assert_eq!(ui.handle_key(KeyCode::Escape, true), ShipSelectorAction::Close);
        assert!(!ui.open);
    }

    #[test]
    fn ownership_credit_refusal_standing_gate_and_post_polar_tsf_unlock() {
        // Player owns TS-40 (active), has 2000 credits (short of 3400 CX-9), TSF rep +18, post-Polar OFF
        let ts40_bit = OrbitalVehicleId::CzerkaTs40.owned_bit().unwrap();
        let mut ui = ShipSelectorUi::open(test_snapshot(
            ts40_bit,
            OrbitalVehicleId::CzerkaTs40,
            2000,
            18,
            false,
        ));
        // Focused automatically on active ship (index 0: TS-40)
        assert_eq!(ui.selected_idx, 0);
        assert_eq!(ui.current_status(), ShipOwnershipStatus::Active);
        assert_eq!(ui.handle_key(KeyCode::Enter, true), ShipSelectorAction::None);
        assert!(ui.feedback.as_ref().unwrap().text.contains("ALREADY YOUR ACTIVE"));

        // Cycle to CX-9 (index 1, 3400 cr): insufficient credits -> refusal feedback + Action::None!
        ui.cycle_ship(1);
        assert_eq!(
            ui.current_status(),
            ShipOwnershipStatus::InsufficientCredits { cost: 3400, deficit: 1400 }
        );
        assert_eq!(ui.handle_key(KeyCode::Enter, true), ShipSelectorAction::None);
        let fb = ui.feedback.as_ref().expect("credit refusal banner must appear");
        assert_eq!(fb.tone, FeedbackTone::Error);
        assert!(fb.text.contains("INSUFFICIENT CREDITS") && fb.text.contains("1,400"));

        // Cycle to TSF Aegis-IV (index 2): rep +18 < 25 before post-Polar -> StandingLocked!
        ui.cycle_ship(1);
        assert!(matches!(
            ui.current_status(),
            ShipOwnershipStatus::StandingLocked { required_rep: 25, .. }
        ));
        assert_eq!(ui.handle_key(KeyCode::Enter, true), ShipSelectorAction::None);
        assert_eq!(ui.feedback.as_ref().unwrap().tone, FeedbackTone::Warning);

        // Unlock post-Polar TSF Hangar (`PR_TSF_HAIL_DONE` / `PR_CIT_TSF_OPEN`) + give 5000 CR:
        // TSF rep +18 >= 15 now unlocks Aegis-IV for purchase!
        ui.sync_snapshot(test_snapshot(ts40_bit, OrbitalVehicleId::CzerkaTs40, 5000, 18, true));
        assert_eq!(ui.current_status(), ShipOwnershipStatus::Purchasable { cost: 4200 });
        assert_eq!(
            ui.handle_key(KeyCode::Enter, true),
            ShipSelectorAction::PurchaseShip(OrbitalVehicleId::TsfAegisIv)
        );

        // Once owned (not active), pressing [A] / Enter equips cleanly!
        let both_bits = ts40_bit | OrbitalVehicleId::TsfAegisIv.owned_bit().unwrap();
        ui.sync_snapshot(test_snapshot(both_bits, OrbitalVehicleId::CzerkaTs40, 800, 18, true));
        assert_eq!(ui.current_status(), ShipOwnershipStatus::Owned);
        let idle = PadFrame::default();
        let press_a = PadFrame { buttons: 1 << pad_btn::A, ..PadFrame::default() };
        assert_eq!(
            ui.handle_pad(&idle, &press_a, 1.0 / 60.0),
            ShipSelectorAction::EquipShip(OrbitalVehicleId::TsfAegisIv)
        );
    }

    #[test]
    fn mouse_hitboxes_chevron_clicks_pill_jumps_viewport_drag_and_exit() {
        let size = (1280u32, 720u32);
        let layout = ShipSelectorLayout::compute(size.0, size.1);
        let mut ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 6000, 30, true));

        // Click next chevron
        ui.handle_mouse_move(layout.btn_next.cx(), layout.btn_next.cy(), size);
        assert_eq!(ui.hovered, Some(ShipSelectorControl::NextShip));
        assert_eq!(ui.handle_mouse_button(true, size), ShipSelectorAction::None);
        ui.handle_mouse_button(false, size);
        assert_eq!(ui.selected_idx, 1);

        // Click prev chevron
        ui.handle_mouse_move(layout.btn_prev.cx(), layout.btn_prev.cy(), size);
        assert_eq!(ui.hovered, Some(ShipSelectorControl::PrevShip));
        ui.handle_mouse_button(true, size);
        ui.handle_mouse_button(false, size);
        assert_eq!(ui.selected_idx, 0);

        // Click ship pill #4 (index 3 -> Exchange Viper-K)
        ui.handle_mouse_move(layout.ship_pills[3].cx(), layout.ship_pills[3].cy(), size);
        assert_eq!(ui.hovered, Some(ShipSelectorControl::ShipPill(3)));
        ui.handle_mouse_button(true, size);
        ui.handle_mouse_button(false, size);
        assert_eq!(ui.selected_idx, 3);

        // Click-drag inside 3D preview viewport spins turntable yaw and pitch cleanly
        let yaw0 = ui.rig.preview_yaw_rad;
        let pitch0 = ui.rig.preview_pitch_rad;
        ui.handle_mouse_move(layout.viewport_3d.cx(), layout.viewport_3d.cy(), size);
        assert_eq!(ui.hovered, Some(ShipSelectorControl::Viewport3D));
        ui.handle_mouse_button(true, size);
        ui.handle_mouse_move(layout.viewport_3d.cx() + 80.0, layout.viewport_3d.cy() + 30.0, size);
        ui.handle_mouse_button(false, size);
        assert!((ui.rig.preview_yaw_rad - yaw0).abs() > 0.4);
        assert!(ui.rig.preview_pitch_rad > pitch0);

        // Click Primary Action on purchasable CX-9 (index 1)
        ui.select_index(1);
        ui.handle_mouse_move(layout.btn_primary.cx(), layout.btn_primary.cy(), size);
        assert_eq!(
            ui.handle_mouse_button(true, size),
            ShipSelectorAction::PurchaseShip(OrbitalVehicleId::CorellianCx9)
        );
        ui.handle_mouse_button(false, size);

        // Click Exit button closes cleanly
        ui.handle_mouse_move(layout.btn_exit.cx(), layout.btn_exit.cy(), size);
        assert_eq!(ui.handle_mouse_button(true, size), ShipSelectorAction::Close);
        assert!(!ui.open);
    }

    #[test]
    fn turntable_right_stick_auto_orbit_clamps_and_frustum_frames_all_five_glbs() {
        let mut ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 5000, 0, false));
        let yaw_start = ui.rig.preview_yaw_rad;

        // Auto-orbit advances yaw smoothly when idle
        for _ in 0..30 {
            ui.step(1.0 / 30.0);
        }
        assert!(ui.rig.preview_yaw_rad > yaw_start + 0.30);

        // Extreme right-stick pitch clamps cleanly inside [PREVIEW_PITCH_MIN_RAD, PREVIEW_PITCH_MAX_RAD]
        let idle = PadFrame::default();
        let rs_up = PadFrame { right: (0.8, 1.0), ..PadFrame::default() };
        for _ in 0..90 {
            ui.handle_pad(&idle, &rs_up, 1.0 / 30.0);
        }
        assert!((ui.rig.preview_pitch_rad - PREVIEW_PITCH_MAX_RAD).abs() < 1e-4);
        assert!(ui.rig.manual_spin_cooldown_s > 2.0);

        // Wheel zoom clamps strictly inside [PREVIEW_ZOOM_MIN, PREVIEW_ZOOM_MAX]
        for _ in 0..40 {
            ui.handle_wheel(true);
        }
        assert!((ui.rig.preview_zoom - PREVIEW_ZOOM_MIN).abs() < 1e-4);
        for _ in 0..40 {
            ui.handle_wheel(false);
        }
        assert!((ui.rig.preview_zoom - PREVIEW_ZOOM_MAX).abs() < 1e-4);

        // Verify hero camera faces the `-Z` ship nose (NOT rear tailpipes) and key light hits the bow!
        let hero_rig = ShipPreviewRig::default();
        let hero_cam = ShipPreviewCamera::from_rig(&hero_rig, 5.0, 1.4);
        assert!(
            hero_cam.eye.normalize().dot(Vec3::NEG_Z) > 0.5,
            "hero camera must face front -Z nose, got eye={:?}",
            hero_cam.eye
        );
        let light = ShipLightingRig::module_074_bay();
        assert!(
            Vec3::from_array(light.key_dir).dot(Vec3::NEG_Z) > 0.25,
            "key light must illuminate front -Z nose hemisphere, got {:?}",
            light.key_dir
        );
        assert!(
            Vec3::from_array(light.rim_dir).dot(Vec3::Z) > 0.25,
            "rim light must backlight rear +Z stern silhouette, got {:?}",
            light.rim_dir
        );

        // Reset to hero zoom=1.0 and prove ALL 8 AABB corners of ALL 5 real GLBs project strictly
        // inside NDC [-1, 1] x [-1, 1] x [0, 1] at both 1280x720 and 2560x1440!
        for &(w, h) in &[(1280u32, 720u32), (2560u32, 1440u32)] {
            let layout = ShipSelectorLayout::compute(w, h);
            let aspect = layout.viewport_3d.w / layout.viewport_3d.h;
            let rig = ShipPreviewRig::default();
            for entry in &SHIP_CATALOG {
                let baked = BakedShipPreviewMesh::load_or_fallback(entry.vehicle, None);
                let cam = ShipPreviewCamera::from_rig(&rig, baked.bounding_radius, aspect);
                for &sx in &[baked.aabb_min.x, baked.aabb_max.x] {
                    for &sy in &[baked.aabb_min.y, baked.aabb_max.y] {
                        for &sz in &[baked.aabb_min.z, baked.aabb_max.z] {
                            let ndc = cam
                                .project_ndc(Vec3::new(sx, sy, sz))
                                .expect("ship AABB corner must stay in front of near plane");
                            assert!(
                                ndc[0].abs() <= 0.96 && ndc[1].abs() <= 0.96 && (0.0..=1.0).contains(&ndc[2]),
                                "{} corner ({sx:.2},{sy:.2},{sz:.2}) clipped at {w}x{h}: ndc={ndc:?}",
                                entry.vehicle.spec().name
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn layout_has_zero_overlapping_boxes_across_16_9_16_10_and_4_3_resolutions() {
        for &(w, h) in &[
            (1280u32, 720u32),
            (2560u32, 1440u32),
            (1920u32, 1200u32),
            (1024u32, 768u32),
        ] {
            let l = ShipSelectorLayout::compute(w, h);

            // Top-level panels must sit strictly inside `outer` and never overlap each other
            let top_panels = [l.header, l.left_panel, l.right_panel, l.footer];
            for &p in &top_panels {
                assert!(p.inside(l.outer), "panel {p:?} escaped outer {:?} at {w}x{h}", l.outer);
                assert!(p.w > 80.0 && p.h > 30.0);
            }
            for i in 0..top_panels.len() {
                for j in (i + 1)..top_panels.len() {
                    assert!(
                        !top_panels[i].overlaps(top_panels[j]),
                        "top panels {i} and {j} overlap at {w}x{h}"
                    );
                }
            }

            // Header title and meta must not overlap
            assert!(!l.header_title.overlaps(l.header_meta), "header overlap at {w}x{h}");

            // Left panel children: preview_header, viewport_3d, preview_footer strictly disjoint
            assert!(!l.preview_header.overlaps(l.viewport_3d), "preview_header overlaps viewport at {w}x{h}");
            assert!(!l.viewport_3d.overlaps(l.preview_footer), "viewport overlaps preview_footer at {w}x{h}");
            assert!(!l.btn_prev.overlaps(l.btn_next), "chevrons overlap at {w}x{h}");
            assert!(!l.btn_prev.overlaps(l.feedback_banner), "prev chevron overlaps feedback at {w}x{h}");
            assert!(!l.btn_next.overlaps(l.feedback_banner), "next chevron overlaps feedback at {w}x{h}");
            for i in 0..5 {
                assert!(l.ship_pills[i].inside(l.preview_header));
                for j in (i + 1)..5 {
                    assert!(!l.ship_pills[i].overlaps(l.ship_pills[j]));
                }
            }

            // Right stat card children: stat_header, stat_bars_box, passive_box, flavor_box disjoint & inside right_panel
            let right_kids = [l.stat_header, l.stat_bars_box, l.passive_box, l.flavor_box];
            for &rk in &right_kids {
                assert!(rk.inside(l.right_panel), "right child {rk:?} escaped right_panel at {w}x{h}");
            }
            for i in 0..right_kids.len() {
                for j in (i + 1)..right_kids.len() {
                    assert!(!right_kids[i].overlaps(right_kids[j]), "right children {i}/{j} overlap at {w}x{h}");
                }
            }
            for i in 0..5 {
                assert!(l.stat_rows[i].inside(l.stat_bars_box));
                for j in (i + 1)..5 {
                    assert!(!l.stat_rows[i].overlaps(l.stat_rows[j]), "stat rows {i}/{j} overlap at {w}x{h}");
                }
            }

            // Footer controls strictly disjoint
            assert!(!l.footer_prompts.overlaps(l.btn_primary), "footer prompts overlap primary btn at {w}x{h}");
            assert!(!l.btn_primary.overlaps(l.btn_exit), "primary btn overlaps exit btn at {w}x{h}");

            // Draw lists emit substantial geometry with finite clip-space vertices
            let mut ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 4000, 25, true));
            ui.set_feedback("TEST STATUS BANNER", FeedbackTone::Info, 2.0);
            let bg = build_terminal_background_verts(&ui, (w, h), None);
            let fg = build_terminal_foreground_verts(&ui, (w, h), None);
            assert!(bg.len() > 2000, "background 2D draw list too small at {w}x{h}: {}", bg.len());
            assert!(fg.len() > 200, "foreground 2D draw list too small at {w}x{h}: {}", fg.len());
            assert!(bg.iter().chain(fg.iter()).all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));
        }
    }

    #[test]
    fn gpu_offscreen_renders_real_3d_ship_inside_left_viewport_and_kotor_chrome_across_screen() {
        let instance = wgpu::Instance::default();
        let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()
        else {
            return;
        };
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        else {
            return;
        };

        let (w, h) = (1280u32, 720u32);
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ship_selector_test_target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut gpu = ShipSelectorGpu::new(&device, &queue, format, None, None);
        let mut ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 5500, 30, true));
        ui.select_index(1); // Corellian CX-9 crimson/gold hero interceptor!
        ui.set_feedback("BAY 03 LOCKED -- READY FOR INSPECTION", FeedbackTone::Info, 3.0);

        // Clear target to black, then render full Ship Selector Terminal
        {
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            queue.submit(Some(enc.finish()));
        }
        gpu.draw(&device, &queue, &view, (w, h), &ui);

        // Read back rendered RGBA pixels and verify real 3D ship pixels in left viewport + KOTOR UI chrome!
        let bytes_per_row = w * 4;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ship_selector_readback"),
            size: (bytes_per_row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit(Some(enc.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = device.poll(wgpu::PollType::Wait);
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range();

        let layout = ShipSelectorLayout::compute(w, h);
        let vp = layout.viewport_3d;
        let mut ship_lit_pixels = 0u32;
        for y in (vp.y as u32 + 24)..(vp.bottom() as u32 - 48) {
            for x in (vp.x as u32 + 56)..(vp.right() as u32 - 56) {
                let off = ((y * w + x) * 4) as usize;
                let (r, g, b) = (data[off], data[off + 1], data[off + 2]);
                if r > 45 || g > 65 || b > 80 {
                    ship_lit_pixels += 1;
                }
            }
        }
        assert!(
            ship_lit_pixels > 4000,
            "3D ship preview inside left viewport rendered too few lit pixels: {ship_lit_pixels}"
        );

        // Verify right-half Stat Card rendered vivid KOTOR II cyan segmented bars
        let sb = layout.stat_bars_box;
        let mut cyan_bar_pixels = 0u32;
        for y in (sb.y as u32)..(sb.bottom() as u32) {
            for x in (sb.x as u32)..(sb.right() as u32) {
                let off = ((y * w + x) * 4) as usize;
                let (r, g, b) = (data[off], data[off + 1], data[off + 2]);
                if g > 140 && b > 140 && g > r.saturating_add(40) {
                    cyan_bar_pixels += 1;
                }
            }
        }
        assert!(
            cyan_bar_pixels > 3000,
            "right stat card rendered too few KOTOR cyan segmented-bar pixels: {cyan_bar_pixels}"
        );
    }

    #[test]
    fn runner_purchase_equip_and_refusal_roundtrip_persists_globals_and_credits() {
        use tsl_nwscript::nss::Definitions;
        use tsl_sim::area::{Creature, Thing};
        use tsl_sim::citadel_orbital::CitadelModuleId;
        use tsl_sim::server::{Server, SimArea};

        let mut server = Server::blank_for_test();
        server.module.name = "201tel".to_string();
        server.module.entry_area = "201tel".to_string();
        let area_id = server.ids.allocate(false);
        let mut area = SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.gold = 5000;
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        server.area = Some(area);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        let mut runner = Runner::new(server, Definitions::parse("").unwrap());

        // Open terminal from live Runner: starts with 5,000 CR, 0 personal ships owned
        let mut ui = ShipSelectorUi::open_from_runner(&runner);
        assert_eq!(ui.snapshot.credits, 5000);
        assert_eq!(ui.snapshot.owned_count(), 0);
        assert_eq!(ui.current_vehicle(), OrbitalVehicleId::CzerkaTs40);

        // Purchase Czerka TS-40 (index 0): 1,200 CR deducted, owned_count == 1, active == CzerkaTs40
        let act_buy_ts40 = ui.handle_key(KeyCode::Enter, true);
        assert_eq!(act_buy_ts40, ShipSelectorAction::PurchaseShip(OrbitalVehicleId::CzerkaTs40));
        assert!(ui.apply_action_to_runner(&mut runner, act_buy_ts40));
        assert_eq!(pc_credits(&runner), 3800);
        assert_eq!(ui.snapshot.credits, 3800);
        assert_eq!(ui.snapshot.owned_count(), 1);
        let st1 = read_orbital_state(&runner);
        assert_eq!(st1.active_vehicle, OrbitalVehicleId::CzerkaTs40);
        assert!(st1.is_discovered(CitadelModuleId::OuterTrade074));

        // Cycle to Corellian CX-9 (index 1, 3,400 CR) and buy it too -> 400 CR left, active == CX-9
        ui.cycle_ship(1);
        let act_buy_cx9 = ui.handle_key(KeyCode::Enter, true);
        assert_eq!(act_buy_cx9, ShipSelectorAction::PurchaseShip(OrbitalVehicleId::CorellianCx9));
        assert!(ui.apply_action_to_runner(&mut runner, act_buy_cx9));
        assert_eq!(pc_credits(&runner), 400);
        assert_eq!(ui.snapshot.owned_count(), 2);
        assert_eq!(read_orbital_state(&runner).active_vehicle, OrbitalVehicleId::CorellianCx9);

        // Cycle back to owned TS-40 and equip it cleanly at zero credit cost!
        ui.cycle_ship(-1);
        assert_eq!(ui.current_status(), ShipOwnershipStatus::Owned);
        let act_equip = ui.handle_key(KeyCode::Enter, true);
        assert_eq!(act_equip, ShipSelectorAction::EquipShip(OrbitalVehicleId::CzerkaTs40));
        assert!(ui.apply_action_to_runner(&mut runner, act_equip));
        assert_eq!(pc_credits(&runner), 400);
        assert_eq!(read_orbital_state(&runner).active_vehicle, OrbitalVehicleId::CzerkaTs40);
        assert_eq!(ui.current_status(), ShipOwnershipStatus::Active);

        // Close action sets open=false and returns false from apply_action_to_runner
        let act_close = ui.handle_key(KeyCode::Escape, true);
        assert_eq!(act_close, ShipSelectorAction::Close);
        assert!(!ui.apply_action_to_runner(&mut runner, act_close));
        assert!(!ui.open);
    }

    #[test]
    fn non_finite_dt_and_inputs_never_poison_rig_or_ui_state() {
        let mut ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 4000, 0, false));
        ui.set_feedback("TEST TOAST", FeedbackTone::Info, 2.5);
        let snap_rig = ui.rig;
        let snap_clock = ui.clock_s;

        for bad_dt in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
            ui.step(bad_dt);
            assert_eq!(ui.clock_s, snap_clock);
            assert_eq!(ui.rig, snap_rig);
            assert!(ui.feedback.as_ref().is_some_and(|f| f.remaining_s == 2.5));

            assert!(!ui.rig.apply_right_stick(0.8, 0.5, bad_dt));
            assert_eq!(ui.rig, snap_rig);
        }

        for bad_val in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!ui.rig.apply_right_stick(bad_val, 0.2, 1.0 / 60.0));
            assert!(!ui.rig.apply_right_stick(0.2, bad_val, 1.0 / 60.0));
            ui.rig.apply_mouse_drag(bad_val, 10.0, 400.0, 300.0);
            ui.rig.apply_mouse_drag(10.0, bad_val, 400.0, 300.0);
            ui.rig.apply_mouse_drag(10.0, 10.0, bad_val, 300.0);
            ui.rig.apply_zoom_delta(bad_val);
            ui.handle_mouse_move(bad_val, 100.0, (1280, 720));
            ui.handle_mouse_move(100.0, bad_val, (1280, 720));

            let idle = PadFrame::default();
            let poisoned = PadFrame {
                left: (bad_val, bad_val),
                right: (bad_val, bad_val),
                triggers: (bad_val, bad_val),
                ..PadFrame::default()
            };
            assert_eq!(ui.handle_pad(&idle, &poisoned, bad_val), ShipSelectorAction::None);
            assert_eq!(ui.handle_pad(&idle, &poisoned, 1.0 / 60.0), ShipSelectorAction::None);
        }

        assert!(ui.clock_s.is_finite());
        assert!(ui.rig.preview_yaw_rad.is_finite());
        assert!(ui.rig.preview_pitch_rad.is_finite());
        assert!(ui.rig.preview_zoom.is_finite());
        assert!(ui.rig.manual_spin_cooldown_s.is_finite());
        assert_eq!(ui.rig, snap_rig);
    }

    #[test]
    fn gpu_offscreen_handles_small_windows_320x200_and_1x1_without_clipping_or_panic() {
        let instance = wgpu::Instance::default();
        let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()
        else {
            return;
        };
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        else {
            return;
        };

        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut gpu = ShipSelectorGpu::new(&device, &queue, format, None, None);
        let ui = ShipSelectorUi::open(test_snapshot(0, OrbitalVehicleId::PublicRapidTransit, 5000, 25, true));

        // 1. Tiny (1, 1) minimized window must never panic or produce invalid viewport/scissor
        let tex_1 = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ship_selector_1x1"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view_1 = tex_1.create_view(&wgpu::TextureViewDescriptor::default());
        gpu.draw(&device, &queue, &view_1, (1, 1), &ui);
        let desc_1 = ui.preview_descriptor((1, 1));
        assert!(desc_1.camera.aspect.is_finite() && desc_1.camera.view_proj.to_cols_array().iter().all(|v| v.is_finite()));

        // 2. Small (320, 200) window (< 640x480 logical floor) scales uniformly into full screen without clipping right half!
        let (w, h) = (320u32, 200u32);
        let tex_sm = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ship_selector_320x200"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view_sm = tex_sm.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear_320x200"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_sm,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            queue.submit(Some(enc.finish()));
        }
        gpu.draw(&device, &queue, &view_sm, (w, h), &ui);

        // Verify all 2D clip-space vertices stay inside [-1.01, 1.01] NDC at 320x200 (zero right-half clipping!)
        let bg = build_terminal_background_verts(&ui, (w, h), None);
        let fg = build_terminal_foreground_verts(&ui, (w, h), None);
        assert!(
            bg.iter().chain(fg.iter()).all(|v| v.pos[0].abs() <= 1.01 && v.pos[1].abs() <= 1.01),
            "2D vertices escaped NDC [-1, 1] at 320x200"
        );

        // Read back 320x200 framebuffer and confirm right half (x >= 165) contains rendered KOTOR II cyan stat card pixels!
        let bytes_per_row = w * 4; // 1280 == 5 * 256
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ship_selector_320x200_rb"),
            size: (bytes_per_row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex_sm,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit(Some(enc.finish()));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = device.poll(wgpu::PollType::Wait);
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range();

        let mut right_half_cyan = 0u32;
        for y in 20..(h - 20) {
            for x in (w / 2 + 5)..(w - 6) {
                let off = ((y * w + x) * 4) as usize;
                let (r, g, b) = (data[off], data[off + 1], data[off + 2]);
                if g > 120 && b > 120 && g > r.saturating_add(30) {
                    right_half_cyan += 1;
                }
            }
        }
        assert!(
            right_half_cyan > 200,
            "right-half stat card clipped off-screen at 320x200: cyan pixels={right_half_cyan}"
        );
    }
}
