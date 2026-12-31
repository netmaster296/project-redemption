//! Project Redemption -- Hybrid 6-DoF Space Controls x Swoop-HUD "GTA-in-Orbit" Local Flight,
//! Living Gridded Traffic, and Faction Patrol/Smuggling Engine for Telos IV Citadel Station
//! (`tsl-render`).
//!
//! Designed specifically for **local orbital urban flight** around Citadel Station's eight
//! separated orbital modules -- NOT open deep-space fleet warfare:
//! - **Full 6-DoF Controls** matching `space_combat.rs` (Pitch, Yaw, Roll, HybridAce/ExpertRoll,
//!   Flight Assist ON/OFF, Throttle, Afterburner Boost, Retro-Brake, and Hover-Dock Assist).
//! - **Swoop Racing-Style HUD** matching `phase_d_arcade.rs` visual energy (prominent digital
//!   `KM/H` speedometer, Afterburner Core Heat bar, boost speed-lines) fused with a live
//!   **Citadel Orbital Grid Tactical Map**, 3D gridded traffic-lane corridor guides, docking-bay
//!   approach rings, and hull/shield/weapon/ECM/sensor-heat telemetry.
//! - **Living Gridded Orbital Traffic**: civilian transit shuttles, commercial freighters,
//!   TSF patrol cutters, and Exchange courier skiffs cruising multi-altitude orbital highways
//!   with real headway spacing and player yield avoidance, scaling dynamically with `PR_CIT_PROSP`.
//! - **Local Shuttle Combat & Faction Ops**: Public Rapid Transit Hop, Free Roam & Module
//!   Discovery, TSF Interdiction Patrol (ion-disable Exchange runners weaving through traffic),
//!   Exchange Contraband Run (evade TSF sensor checkpoints with ECM), and Citadel Trade Hub Escort.

use std::collections::HashSet;
use std::f32::consts::{PI, TAU};

use glam::{Mat3, Mat4, Quat, Vec3};
use tsl_sim::citadel_orbital::{
    CITADEL_MODULES, CitadelMissionKind, CitadelMissionResult, CitadelModuleId,
    CitadelOrbitalState, EffectiveVehicleStats, ModuleArchStyle, OrbitalMapBounds,
    OrbitalTrafficLane, OrbitalVehicleId, VehicleBodyStyle, VehicleWeaponSuite,
    orbital_traffic_lanes, public_transit_route,
};
use winit::keyboard::KeyCode;

use crate::phase_d_arcade::{Hud2D, MeshBuilder, Uniforms3D, Vert2D, Vert3D};
use crate::space_combat::{
    FlightControlMode, FlightPadInput, RadarZoom, ShipIff, SpaceCameraMode,
};

// =================================================================================================
// Citadel Orbital Audio Channels (Non-overlapping with Swoop 0x5000_* & Space 0x5100_*)
// =================================================================================================

const CIT_CH_ENGINE: u32 = 0x5200_0001;
const CIT_CH_BOOST: u32 = 0x5200_0002;
const CIT_CH_SIREN: u32 = 0x5200_0003;
const CIT_CH_RADAR: u32 = 0x5200_0004;
const CIT_SFX_GROUP: u8 = 12;

fn citadel_mission_music(kind: CitadelMissionKind) -> &'static str {
    match kind {
        CitadelMissionKind::PublicTransitHop { .. }
        | CitadelMissionKind::FreeRoamDiscovery => "mus_a_202",
        CitadelMissionKind::TsfInterdictionPatrol
        | CitadelMissionKind::ExchangeContrabandRun => "mus_bat_200",
        CitadelMissionKind::TradeHubEscort => "mus_bat_800",
    }
}

pub(crate) fn start_citadel_music(kind: CitadelMissionKind) {
    crate::sound_calls::push(crate::sound_calls::Call::Area(
        crate::sound_calls::AreaCall::Music(false),
    ));
    crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(Some(
        citadel_mission_music(kind).to_string(),
    )));
}

pub(crate) fn stop_citadel_music() {
    crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(None));
    crate::sound_calls::push(crate::sound_calls::Call::Area(
        crate::sound_calls::AreaCall::Music(true),
    ));
}

pub(crate) fn stop_all_citadel_loops() {
    for ch in [CIT_CH_ENGINE, CIT_CH_BOOST, CIT_CH_SIREN, CIT_CH_RADAR] {
        crate::sound_calls::push(crate::sound_calls::Call::Loop2d {
            channel: ch,
            sound: None,
            group: CIT_SFX_GROUP,
            volume: 0,
            pitch_scale: 1.0,
        });
    }
}

fn play_citadel_sfx(name: &str, volume: u8) {
    crate::sound_calls::push(crate::sound_calls::Call::OneShot2d {
        sound: name.to_string(),
        group: CIT_SFX_GROUP,
        volume,
    });
}

fn set_citadel_loop(channel: u32, sound: Option<&str>, volume: u8, pitch_scale: f32) {
    crate::sound_calls::push(crate::sound_calls::Call::Loop2d {
        channel,
        sound: sound.map(str::to_string),
        group: CIT_SFX_GROUP,
        volume,
        pitch_scale,
    });
}

// =================================================================================================
// Helper Orientation & Panel Drawing Utilities
// =================================================================================================

#[inline]
fn to_vec3(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn orient_along(fwd_in: Vec3, bank_rad: f32) -> Quat {
    let fwd = fwd_in.normalize_or_zero();
    if fwd.length_squared() < 1e-4 {
        return Quat::IDENTITY;
    }
    let world_up = if fwd.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
    let right = fwd.cross(world_up).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    let base = Quat::from_mat3(&Mat3::from_cols(right, up, -fwd));
    if bank_rad.abs() > 1e-4 {
        (base * Quat::from_rotation_z(bank_rad)).normalize()
    } else {
        base.normalize()
    }
}

fn draw_citadel_panel(hud: &mut Hud2D, x: f32, y: f32, w: f32, h: f32, border: [f32; 4]) {
    let c = 9.0f32.min(w * 0.16).min(h * 0.25);
    let oct = [
        (x + c, y),
        (x + w - c, y),
        (x + w, y + c),
        (x + w, y + h - c),
        (x + w - c, y + h),
        (x + c, y + h),
        (x, y + h - c),
        (x, y + c),
    ];
    hud.poly_grad(
        &oct,
        y,
        y + h,
        [0.012, 0.048, 0.082, 0.85],
        [0.005, 0.018, 0.034, 0.91],
    );
    hud.poly_outline(&oct, 1.05, border);
    hud.line_px((x + w - c, y), (x + w, y + c), 1.4, [0.98, 0.82, 0.30, 0.90]);
    hud.line_px((x, y + h - c), (x + c, y + h), 1.4, [0.98, 0.82, 0.30, 0.90]);
}

// =================================================================================================
// Living Gridded Orbital Traffic & Mission Combat Entities
// =================================================================================================

/// Civilian, commercial, law-enforcement, and syndicate ambient craft cruising Citadel highways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrafficRole {
    CivilianShuttle,
    CommercialFreighter,
    TsfPatrolCutter,
    ExchangeCourier,
}

impl TrafficRole {
    pub const fn label(self) -> &'static str {
        match self {
            Self::CivilianShuttle => "CIV SHUTTLE",
            Self::CommercialFreighter => "FREIGHTER",
            Self::TsfPatrolCutter => "TSF PATROL",
            Self::ExchangeCourier => "COURIER SKIFF",
        }
    }

    pub const fn collision_radius(self) -> f32 {
        match self {
            Self::CivilianShuttle => 6.8,
            Self::CommercialFreighter => 12.5,
            Self::TsfPatrolCutter => 5.6,
            Self::ExchangeCourier => 5.2,
        }
    }

    pub const fn body_rgb(self) -> [f32; 3] {
        match self {
            Self::CivilianShuttle => [0.72, 0.78, 0.84],
            Self::CommercialFreighter => [0.74, 0.56, 0.34],
            Self::TsfPatrolCutter => [0.24, 0.38, 0.56],
            Self::ExchangeCourier => [0.24, 0.22, 0.28],
        }
    }

    pub const fn accent_rgb(self) -> [f32; 3] {
        match self {
            Self::CivilianShuttle => [0.26, 0.90, 0.96],
            Self::CommercialFreighter => [0.96, 0.74, 0.24],
            Self::TsfPatrolCutter => [0.34, 0.80, 1.0],
            Self::ExchangeCourier => [0.96, 0.32, 0.28],
        }
    }
}

/// Live ambient NPC traffic vessel navigating Citadel Station's structured multi-lane skyways.
#[derive(Clone, Debug)]
pub struct TrafficAgent {
    pub id: u32,
    pub role: TrafficRole,
    pub lane_idx: usize,
    /// Normalized parametric position along the lane (`0.0..1.0`).
    pub lane_t: f32,
    /// Travel direction along open spine lanes (`+1.0` or `-1.0`).
    pub dir_sign: f32,
    /// Assigned sub-lane lateral offset (meters) within the gridded corridor.
    pub base_lateral_m: f32,
    /// Dynamic lateral yield offset (meters) applied during collision avoidance.
    pub yield_offset_m: f32,
    pub nominal_speed_mps: f32,
    pub current_speed_mps: f32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orient: Quat,
    pub horn_cd: f32,
    pub avoiding_player: bool,
}

/// Active hostile/target craft in TSF Interdiction, Exchange Contraband Pursuit, or Escort Ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbitalHostileRole {
    /// Illicit Exchange runner weaving through gridded station lanes (TSF Interdiction target).
    ExchangeRunner,
    /// TSF Patrol Cutter scrambled when player's contraband sensor heat breaches 100%.
    TsfPursuer,
    /// Syndicate raider skiff attacking commercial convoys during Trade Hub Escort.
    ConvoyRaider,
}

impl OrbitalHostileRole {
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExchangeRunner => "EXCHANGE RUNNER",
            Self::TsfPursuer => "TSF INTERCEPTOR",
            Self::ConvoyRaider => "RAIDER SKIFF",
        }
    }
}

/// Combat-active orbital shuttle or skiff participating in local Citadel faction ops.
#[derive(Clone, Debug)]
pub struct OrbitalHostile {
    pub id: u32,
    pub callsign: &'static str,
    pub role: OrbitalHostileRole,
    pub iff: ShipIff,
    pub alive: bool,
    /// True when knocked out cleanly via ion cannons (TSF arrest bonus!).
    pub ion_disabled: bool,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orient: Quat,
    pub hull: f32,
    pub max_hull: f32,
    pub shield: f32,
    pub max_shield: f32,
    /// Ion disable saturation (`0.0..100.0`). At `>= 100.0` engines cut out cleanly!
    pub ion_meter: f32,
    pub lane_idx: usize,
    pub lane_t: f32,
    pub weave_phase: f32,
    pub speed_mps: f32,
    pub fire_cd: f32,
}

/// Escorted commercial freighter during `CitadelMissionKind::TradeHubEscort`.
#[derive(Clone, Debug)]
pub struct EscortConvoy {
    pub name: &'static str,
    pub pos: Vec3,
    pub orient: Quat,
    pub route: Vec<Vec3>,
    pub seg_idx: usize,
    pub seg_t: f32,
    pub speed_mps: f32,
    pub hull: f32,
    pub max_hull: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub arrived: bool,
    pub destroyed: bool,
}

impl EscortConvoy {
    pub fn progress_frac(&self) -> f32 {
        let segs = self.route.len().saturating_sub(1).max(1) as f32;
        ((self.seg_idx as f32 + self.seg_t) / segs).clamp(0.0, 1.0)
    }

    pub fn hull_pct(&self) -> u8 {
        ((self.hull / self.max_hull.max(1.0)) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    }
}

/// TSF Orbital Sensor Checkpoint array sweeping traffic corridors for contraband runs.
#[derive(Clone, Debug)]
pub struct TsfSensorCheckpoint {
    pub name: &'static str,
    pub pos: Vec3,
    pub radius_m: f32,
    pub sweep_phase: f32,
}

/// Orbital contraband nav ring waypoint for `CitadelMissionKind::ExchangeContrabandRun`.
#[derive(Clone, Debug)]
pub struct SmuggleWaypoint {
    pub label: &'static str,
    pub pos: Vec3,
    pub radius_m: f32,
    pub cleared: bool,
}

/// Energy blaster bolt or ion disable pulse flying through Citadel orbital lanes.
#[derive(Clone, Debug)]
pub struct OrbitalBolt {
    pub pos: Vec3,
    pub vel: Vec3,
    pub from_player: bool,
    pub is_ion: bool,
    pub damage: f32,
    pub ion_power: f32,
    pub ttl: f32,
    pub color: [f32; 3],
}

/// Short-lived spark/explosion flash for hits, ion arcs, or destroyed raiders.
#[derive(Clone, Debug)]
pub struct OrbitalBurstFx {
    pub pos: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub max_radius: f32,
    pub color: [f32; 3],
}

/// Active mission/session lifecycle phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CitadelFlightPhase {
    Active,
    Docked,
    MissionComplete,
    MissionFailed,
}

/// Transient HUD radio / dispatch banner message.
#[derive(Clone, Debug)]
pub struct DispatchBanner {
    pub speaker: &'static str,
    pub text: String,
    pub rgb: [f32; 3],
    pub ttl: f32,
}

// =================================================================================================
// Core Hybrid 6-DoF x Swoop-HUD Citadel Local Orbital Flight State
// =================================================================================================

pub struct CitadelFlightState {
    pub mission: CitadelMissionKind,
    pub phase: CitadelFlightPhase,
    pub orbital_state: CitadelOrbitalState,
    pub stats: EffectiveVehicleStats,
    pub live_audio: bool,
    pub elapsed: f32,

    // 6-DoF player vehicle kinematics (Right-handed: -Z forward, +X right, +Y up)
    pub player_pos: Vec3,
    pub player_vel: Vec3,
    pub player_orient: Quat,
    pub ang_vel: Vec3,
    pub speed_mps: f32,
    pub throttle: f32,
    pub boost_active: bool,
    pub brake_active: bool,
    pub boost_heat: f32,
    pub boost_overheated: bool,
    pub flight_assist: bool,
    pub hover_dock_assist: bool,
    pub control_mode: FlightControlMode,
    pub camera_mode: SpaceCameraMode,
    pub radar_zoom: RadarZoom,

    // Hull, shields, weapons & ECM stealth baffle
    pub hull: f32,
    pub shield: f32,
    pub shield_regen_delay: f32,
    pub shield_hit_flash: f32,
    pub primary_fire_cd: f32,
    pub ion_fire_cd: f32,
    pub ecm_active_timer: f32,
    pub ecm_cooldown_timer: f32,
    pub sensor_heat: f32,
    pub peak_sensor_heat: f32,
    pub wanted_level: u8,

    // Navigation, discovery, and docking
    pub launch_origin: CitadelModuleId,
    pub is_loaner_craft: bool,
    pub nav_target: CitadelModuleId,
    pub docking_candidate: Option<CitadelModuleId>,
    pub docked_destination: Option<CitadelModuleId>,
    pub transit_waypoints: Vec<Vec3>,
    pub transit_seg: usize,
    pub transit_t: f32,
    pub transit_dest: Option<CitadelModuleId>,
    pub newly_discovered: Vec<CitadelModuleId>,
    pub abort_confirm_timer: f32,

    // Living gridded orbital highways, traffic, and mission entities
    pub lanes: Vec<OrbitalTrafficLane>,
    pub traffic: Vec<TrafficAgent>,
    pub traffic_collisions: u32,
    pub hostiles: Vec<OrbitalHostile>,
    pub selected_hostile: Option<usize>,
    pub convoy: Option<EscortConvoy>,
    pub checkpoints: Vec<TsfSensorCheckpoint>,
    pub smuggle_waypoints: Vec<SmuggleWaypoint>,
    pub bolts: Vec<OrbitalBolt>,
    pub bursts: Vec<OrbitalBurstFx>,
    pub banner: Option<DispatchBanner>,

    // Mission telemetry
    pub runners_disabled: u8,
    pub runners_destroyed: u8,
    pub tsf_pursuers_spawned: bool,

    // Smooth camera state
    pub cam_pos: Vec3,
    pub cam_look: Vec3,
    pub cam_up: Vec3,
    pub cam_fov_deg: f32,

    // Controller / keyboard edge tracking
    pub pad_input: FlightPadInput,
    pad_dock_pulse: bool,
    pad_hover_pulse: bool,
    prev_keys: HashSet<KeyCode>,
    prev_rmb: bool,
}

/// Ensures every non-transit orbital sortie launches in a real 6-DoF craft (never
/// `PublicRapidTransit`), issuing a mission-appropriate loaner when the pilot does not yet own
/// a personal vehicle. Returns `true` when flying an issued loaner craft.
fn resolve_flight_vehicle(
    mission: CitadelMissionKind,
    orbital_state: &mut CitadelOrbitalState,
) -> bool {
    match mission {
        CitadelMissionKind::PublicTransitHop { .. } => {
            orbital_state.active_vehicle = OrbitalVehicleId::PublicRapidTransit;
            false
        }
        CitadelMissionKind::TsfInterdictionPatrol => {
            if orbital_state.active_vehicle.is_personal_craft() {
                false
            } else {
                orbital_state.active_vehicle = OrbitalVehicleId::TsfAegisIv;
                !orbital_state.owns_vehicle(OrbitalVehicleId::TsfAegisIv)
            }
        }
        CitadelMissionKind::ExchangeContrabandRun => {
            if orbital_state.active_vehicle.is_personal_craft() {
                false
            } else if let Some(&owned) = OrbitalVehicleId::PURCHASABLE
                .iter()
                .rev()
                .find(|&&v| orbital_state.owns_vehicle(v))
            {
                orbital_state.active_vehicle = owned;
                false
            } else {
                orbital_state.active_vehicle = OrbitalVehicleId::ExchangeViperK;
                true
            }
        }
        CitadelMissionKind::FreeRoamDiscovery | CitadelMissionKind::TradeHubEscort => {
            if orbital_state.active_vehicle.is_personal_craft() {
                false
            } else if let Some(&owned) = OrbitalVehicleId::PURCHASABLE
                .iter()
                .rev()
                .find(|&&v| orbital_state.owns_vehicle(v))
            {
                orbital_state.active_vehicle = owned;
                false
            } else {
                orbital_state.active_vehicle = OrbitalVehicleId::CzerkaTs40;
                true
            }
        }
    }
}

impl CitadelFlightState {
    /// Creates a new local Citadel Station orbital flight session.
    pub fn new(
        mission: CitadelMissionKind,
        mut orbital_state: CitadelOrbitalState,
        launch_module: Option<CitadelModuleId>,
    ) -> Self {
        let is_loaner_craft = resolve_flight_vehicle(mission, &mut orbital_state);
        let stats = orbital_state.active_stats();
        let launch = launch_module.unwrap_or_else(|| mission.launch_module());
        let launch_spec = launch.spec();
        let spawn_pos = if mission == CitadelMissionKind::TsfInterdictionPatrol
            && launch == CitadelModuleId::Entertainment081
            && orbital_state.tsf_hangar_unlocked
        {
            to_vec3(
                launch_spec
                    .tsf_hangar_world_pos()
                    .unwrap_or_else(|| launch_spec.docking.entry_gate_pos()),
            ) + Vec3::new(0.0, 8.0, -45.0)
        } else {
            to_vec3(launch_spec.docking.entry_gate_pos())
        };
        let initial_fwd = to_vec3(launch_spec.docking.approach_dir).normalize_or_zero();
        let player_orient = orient_along(initial_fwd, 0.0);
        let init_speed = if matches!(mission, CitadelMissionKind::PublicTransitHop { .. }) {
            stats.cruise_mps
        } else {
            stats.cruise_mps * 0.45
        };

        let lanes = orbital_traffic_lanes();
        let traffic = Self::spawn_gridded_traffic(&lanes, orbital_state.prosperity);
        let checkpoints = Self::build_tsf_checkpoints();

        let (transit_waypoints, transit_dest, nav_target) = match mission {
            CitadelMissionKind::PublicTransitHop { from, to } => {
                let pts: Vec<Vec3> = public_transit_route(from, to)
                    .filter(|route| route.len() >= 2)
                    .map(|route| {
                        route
                            .iter()
                            .map(|m| to_vec3(m.spec().docking.entry_gate_pos()))
                            .collect()
                    })
                    .unwrap_or_default();
                let dest = if pts.len() >= 2 { Some(to) } else { None };
                (pts, dest, to)
            }
            CitadelMissionKind::FreeRoamDiscovery => (
                Vec::new(),
                None,
                if orbital_state.owns_any_personal_vehicle()
                    && !orbital_state.is_discovered(CitadelModuleId::OuterTrade074)
                {
                    CitadelModuleId::OuterTrade074
                } else {
                    CitadelModuleId::Docking126
                },
            ),
            CitadelMissionKind::TsfInterdictionPatrol => {
                (Vec::new(), None, CitadelModuleId::TsfCheckpost132)
            }
            CitadelMissionKind::ExchangeContrabandRun => {
                (Vec::new(), None, CitadelModuleId::Docking126)
            }
            CitadelMissionKind::TradeHubEscort => {
                (Vec::new(), None, CitadelModuleId::OuterTrade074)
            }
        };

        let mut st = Self {
            mission,
            phase: CitadelFlightPhase::Active,
            orbital_state,
            stats,
            live_audio: false,
            elapsed: 0.0,

            player_pos: spawn_pos,
            player_vel: initial_fwd * init_speed,
            player_orient,
            ang_vel: Vec3::ZERO,
            speed_mps: init_speed,
            throttle: 0.45,
            boost_active: false,
            brake_active: false,
            boost_heat: 0.0,
            boost_overheated: false,
            flight_assist: true,
            hover_dock_assist: false,
            control_mode: FlightControlMode::HybridAce,
            camera_mode: SpaceCameraMode::Chase,
            radar_zoom: RadarZoom::Middle,

            hull: stats.max_hull,
            shield: stats.max_shield,
            shield_regen_delay: 0.0,
            shield_hit_flash: 0.0,
            primary_fire_cd: 0.0,
            ion_fire_cd: 0.0,
            ecm_active_timer: 0.0,
            ecm_cooldown_timer: 0.0,
            sensor_heat: 0.0,
            peak_sensor_heat: 0.0,
            wanted_level: 0,

            launch_origin: launch,
            is_loaner_craft,
            nav_target,
            docking_candidate: None,
            docked_destination: None,
            transit_waypoints,
            transit_seg: 0,
            transit_t: 0.0,
            transit_dest,
            newly_discovered: Vec::new(),
            abort_confirm_timer: 0.0,

            lanes,
            traffic,
            traffic_collisions: 0,
            hostiles: Vec::new(),
            selected_hostile: None,
            convoy: None,
            checkpoints,
            smuggle_waypoints: Vec::new(),
            bolts: Vec::new(),
            bursts: Vec::new(),
            banner: None,

            runners_disabled: 0,
            runners_destroyed: 0,
            tsf_pursuers_spawned: false,

            cam_pos: spawn_pos - initial_fwd * 24.0 + Vec3::Y * 7.0,
            cam_look: spawn_pos + initial_fwd * 22.0,
            cam_up: Vec3::Y,
            cam_fov_deg: 64.0,

            pad_input: FlightPadInput::default(),
            pad_dock_pulse: false,
            pad_hover_pulse: false,
            prev_keys: HashSet::new(),
            prev_rmb: false,
        };

        st.setup_mission_entities();
        st
    }

    /// Enables live LucasArts KOTOR II audio loops/SFX when running in the desktop window.
    pub fn enable_live_audio(&mut self) {
        self.live_audio = true;
        start_citadel_music(self.mission);
    }

    pub fn stop_audio(&mut self) {
        if self.live_audio {
            stop_all_citadel_loops();
            stop_citadel_music();
            self.live_audio = false;
        }
    }

    fn setup_mission_entities(&mut self) {
        match self.mission {
            CitadelMissionKind::PublicTransitHop { from, to } => {
                if let Some(&start) = self.transit_waypoints.first() {
                    self.player_pos = start;
                }
                if self.transit_waypoints.len() >= 2 {
                    let dir = (self.transit_waypoints[1] - self.transit_waypoints[0])
                        .normalize_or_zero();
                    self.player_orient = orient_along(dir, 0.0);
                    self.player_vel = dir * self.stats.cruise_mps;
                    self.speed_mps = self.stats.cruise_mps;
                }
                self.say(
                    "CITADEL TRANSIT",
                    format!(
                        "BOARDED PUBLIC SHUTTLE: {} -> {}. ACQUIRE A PERSONAL CRAFT AT MODULE 074 FOR FULL ORBITAL FLIGHT.",
                        from.spec().short_label,
                        to.spec().short_label
                    ),
                    [0.28, 0.92, 1.0],
                    5.5,
                );
            }
            CitadelMissionKind::FreeRoamDiscovery => {
                self.say(
                    "ORBITAL TRAFFIC CONTROL",
                    format!(
                        "CLEAR FOR LOCAL ORBITAL FLIGHT IN {}. STAY CLEAR OF COMMERCIAL LANES OR DOCK AT ANY RING MODULE.",
                        self.orbital_state.active_vehicle.spec().callsign_tag
                    ),
                    [0.28, 0.94, 0.88],
                    5.0,
                );
            }
            CitadelMissionKind::TsfInterdictionPatrol => {
                // Spawn 3 illicit Exchange runners weaving through Citadel's gridded traffic lanes!
                let runner_specs: [(&'static str, usize, f32); 3] = [
                    ("RED-RUNNER 1", 1, 0.14),
                    ("RED-RUNNER 2", 2, 0.42),
                    ("RED-RUNNER 3", 1, 0.68),
                ];
                for (i, &(callsign, lane_idx, lane_t)) in runner_specs.iter().enumerate() {
                    let (p, d) = self.lanes[lane_idx].sample(lane_t);
                    let pos = to_vec3(p);
                    let dir = to_vec3(d);
                    self.hostiles.push(OrbitalHostile {
                        id: 100 + i as u32,
                        callsign,
                        role: OrbitalHostileRole::ExchangeRunner,
                        iff: ShipIff::Hostile,
                        alive: true,
                        ion_disabled: false,
                        pos,
                        vel: dir * 108.0,
                        orient: orient_along(dir, 0.0),
                        hull: 90.0,
                        max_hull: 90.0,
                        shield: 55.0,
                        max_shield: 55.0,
                        ion_meter: 0.0,
                        lane_idx,
                        lane_t,
                        weave_phase: i as f32 * 2.1,
                        speed_mps: 108.0 + (i as f32) * 8.0,
                        fire_cd: 1.8 + (i as f32) * 0.4,
                    });
                }
                self.selected_hostile = Some(0);
                self.say(
                    "TSF DISPATCH",
                    "THREE UNREGISTERED EXCHANGE RUNNERS WEAVING THROUGH STATION TRAFFIC! ION-DISABLE THEM [RMB] FOR CLEAN ARREST BONUS.",
                    [0.34, 0.82, 1.0],
                    6.0,
                );
            }
            CitadelMissionKind::ExchangeContrabandRun => {
                self.smuggle_waypoints = vec![
                    SmuggleWaypoint {
                        label: "SHADOW RING BYPASS",
                        pos: Vec3::new(-460.0, -145.0, 560.0),
                        radius_m: 115.0,
                        cleared: false,
                    },
                    SmuggleWaypoint {
                        label: "CORE SPINE CROSSOVER",
                        pos: Vec3::new(340.0, 55.0, 220.0),
                        radius_m: 115.0,
                        cleared: false,
                    },
                    SmuggleWaypoint {
                        label: "DOCKING 126 SMUGGLER SLIP",
                        pos: to_vec3(CitadelModuleId::Docking126.spec().docking.entry_gate_pos()),
                        radius_m: 120.0,
                        cleared: false,
                    },
                ];
                self.say(
                    "EXCHANGE FIXER",
                    "HOT CARGO LOADED AT SLIP 099. HIT ALL 3 NAV RINGS TO DOCKING 126 -- POP ECM [C] BEFORE TSF SENSOR SWEEPS LOCK YOU!",
                    [0.98, 0.42, 0.28],
                    6.0,
                );
            }
            CitadelMissionKind::TradeHubEscort => {
                let route = vec![
                    to_vec3(CitadelModuleId::Docking126.spec().docking.entry_gate_pos()),
                    Vec3::new(1120.0, 110.0, 340.0),
                    Vec3::new(860.0, 130.0, 740.0),
                    to_vec3(CitadelModuleId::OuterTrade074.spec().docking.entry_gate_pos()),
                ];
                let start = route[0];
                let dir = (route[1] - route[0]).normalize_or_zero();
                self.convoy = Some(EscortConvoy {
                    name: "TELOS PROSPERITY",
                    pos: start,
                    orient: orient_along(dir, 0.0),
                    route,
                    seg_idx: 0,
                    seg_t: 0.0,
                    speed_mps: 64.0,
                    hull: 260.0,
                    max_hull: 260.0,
                    shield: 120.0,
                    max_shield: 120.0,
                    arrived: false,
                    destroyed: false,
                });
                self.player_pos = start + Vec3::new(-45.0, 18.0, 35.0);
                self.player_orient = orient_along(dir, 0.0);

                // Spawn 3 raider skiffs closing on the Republic trade freighter!
                for i in 0..3 {
                    let ang = (i as f32) * 2.1 + 0.5;
                    let rpos = start + Vec3::new(ang.cos() * 340.0, 45.0 + (i as f32) * 18.0, ang.sin() * 340.0);
                    let rdir = (start - rpos).normalize_or_zero();
                    self.hostiles.push(OrbitalHostile {
                        id: 200 + i as u32,
                        callsign: match i {
                            0 => "RAIDER VIPER-1",
                            1 => "RAIDER VIPER-2",
                            _ => "RAIDER VIPER-3",
                        },
                        role: OrbitalHostileRole::ConvoyRaider,
                        iff: ShipIff::Hostile,
                        alive: true,
                        ion_disabled: false,
                        pos: rpos,
                        vel: rdir * 112.0,
                        orient: orient_along(rdir, 0.0),
                        hull: 85.0,
                        max_hull: 85.0,
                        shield: 50.0,
                        max_shield: 50.0,
                        ion_meter: 0.0,
                        lane_idx: 1,
                        lane_t: 0.25 + i as f32 * 0.12,
                        weave_phase: i as f32 * 1.7,
                        speed_mps: 112.0,
                        fire_cd: 2.0 + i as f32 * 0.5,
                    });
                }
                self.selected_hostile = Some(0);
                self.say(
                    "TELOS PROSPERITY",
                    "RAIDER SKIFFS ON INTERCEPT! KEEP OUR HULL INTACT UNTIL WE REACH MODULE 074 TRADE CONCOURSE!",
                    [0.98, 0.84, 0.30],
                    6.0,
                );
            }
        }
    }

    fn build_tsf_checkpoints() -> Vec<TsfSensorCheckpoint> {
        vec![
            TsfSensorCheckpoint {
                name: "TSF CHECKPOST 132 ARRAY",
                pos: Vec3::new(110.0, 170.0, -960.0),
                radius_m: 340.0,
                sweep_phase: 0.0,
            },
            TsfSensorCheckpoint {
                name: "HUB 081 SPINE SCANNER",
                pos: Vec3::new(40.0, 20.0, 220.0),
                radius_m: 265.0,
                sweep_phase: 1.9,
            },
            TsfSensorCheckpoint {
                name: "DOCKING 126 CUSTOMS GATE",
                pos: Vec3::new(760.0, 10.0, -90.0),
                radius_m: 245.0,
                sweep_phase: 3.7,
            },
        ]
    }

    fn spawn_gridded_traffic(lanes: &[OrbitalTrafficLane], prosperity: u8) -> Vec<TrafficAgent> {
        let count = tsl_sim::citadel_orbital::CitadelProsperityTier::from_score(prosperity)
            .traffic_density_count();
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let lane_idx = i % lanes.len();
            let lane = &lanes[lane_idx];
            let slot_in_lane = (i / lanes.len()) as f32;
            let per_lane = ((count + lanes.len() - 1) / lanes.len()).max(1) as f32;
            let lane_t = ((slot_in_lane + 0.17 * lane_idx as f32) / per_lane).rem_euclid(1.0);
            let dir_sign = if !lane.is_closed_loop && (i % 2 == 1) { -1.0 } else { 1.0 };
            let sub_lane = if (i % 2) == 0 { -1.0 } else { 1.0 };
            let base_lateral_m = sub_lane * (lane.half_width_m * 0.48);

            let role = match (lane_idx, i % 5) {
                (3, _) => TrafficRole::TsfPatrolCutter,
                (2, 0 | 2 | 4) => TrafficRole::CommercialFreighter,
                (2, _) => TrafficRole::ExchangeCourier,
                (0, _) => TrafficRole::CivilianShuttle,
                (_, 4) => TrafficRole::ExchangeCourier,
                (_, 1 | 3) => TrafficRole::CommercialFreighter,
                _ => TrafficRole::CivilianShuttle,
            };

            let (raw_p, raw_d) = lane.sample(lane_t);
            let dir = to_vec3(raw_d) * dir_sign;
            let right = dir.cross(Vec3::Y).normalize_or_zero();
            let pos = to_vec3(raw_p) + right * base_lateral_m;
            let spd_mult = match role {
                TrafficRole::CommercialFreighter => 0.78,
                TrafficRole::CivilianShuttle => 0.96,
                TrafficRole::TsfPatrolCutter => 1.12,
                TrafficRole::ExchangeCourier => 1.18,
            };
            let nom = lane.speed_limit_mps * spd_mult;

            out.push(TrafficAgent {
                id: (i + 1) as u32,
                role,
                lane_idx,
                lane_t,
                dir_sign,
                base_lateral_m,
                yield_offset_m: 0.0,
                nominal_speed_mps: nom,
                current_speed_mps: nom,
                pos,
                vel: dir * nom,
                orient: orient_along(dir, 0.0),
                horn_cd: 0.0,
                avoiding_player: false,
            });
        }
        out
    }

    #[inline]
    pub fn forward(&self) -> Vec3 {
        (self.player_orient * Vec3::NEG_Z).normalize()
    }

    #[inline]
    pub fn right(&self) -> Vec3 {
        (self.player_orient * Vec3::X).normalize()
    }

    #[inline]
    pub fn up(&self) -> Vec3 {
        (self.player_orient * Vec3::Y).normalize()
    }

    #[inline]
    pub fn speed_kmh(&self) -> f32 {
        self.speed_mps * 3.6
    }

    pub fn set_pad_input(&mut self, pad: FlightPadInput) {
        self.pad_input = pad;
    }

    /// Queues a one-shot gamepad docking clamp request (controller `[A]` inside a docking
    /// corridor during Free Roam), consumed on the next `step()`.
    pub fn request_pad_dock(&mut self) {
        if self.phase == CitadelFlightPhase::Active {
            self.pad_dock_pulse = true;
        }
    }

    /// Queues a one-shot Hover-Dock Assist toggle from gamepad input (D-Pad Right),
    /// consumed on the next `step()`.
    pub fn toggle_hover_dock_assist(&mut self) {
        if self.phase == CitadelFlightPhase::Active {
            self.pad_hover_pulse = true;
        }
    }

    /// Two-press abort safety gate for `[Esc]` and gamepad `[START]` during active orbital flight.
    /// Returns `true` when exit should proceed immediately (session already finished, or second
    /// confirmation press arrived within the 2.5 s warning window). On the first active press,
    /// arms the confirmation banner and returns `false`.
    pub fn request_abort_or_confirm(&mut self) -> bool {
        if self.phase != CitadelFlightPhase::Active {
            return true;
        }
        if self.abort_confirm_timer > 0.0 {
            self.abort_confirm_timer = 0.0;
            return true;
        }
        self.abort_confirm_timer = 2.5;
        if self.live_audio {
            play_citadel_sfx("as_el_cnsbeep_06", 94);
        }
        self.say(
            "FLIGHT SAFETY",
            "PRESS [START] OR [ESC] AGAIN WITHIN 2.5S TO ABORT SORTIE AND RETURN TO STATION.",
            [1.0, 0.72, 0.24],
            2.5,
        );
        false
    }

    #[inline]
    fn can_dock_module(&self, module: CitadelModuleId) -> bool {
        self.orbital_state.can_reach_module(module)
            || (self.is_loaner_craft && module == self.launch_origin)
    }

    pub fn say(&mut self, speaker: &'static str, text: impl Into<String>, rgb: [f32; 3], ttl: f32) {
        self.banner = Some(DispatchBanner {
            speaker,
            text: text.into(),
            rgb,
            ttl,
        });
    }

    /// Triggers active ECM Sensor Baffle (`[C]` / `[R]`) to hide from TSF checkpoints & break locks.
    pub fn trigger_ecm(&mut self) -> bool {
        if !self.orbital_state.active_vehicle.is_personal_craft()
            || self.ecm_cooldown_timer > 0.0
            || self.ecm_active_timer > 0.0
        {
            return false;
        }
        self.ecm_active_timer = self.stats.ecm_duration_s;
        self.ecm_cooldown_timer = self.stats.ecm_cooldown_s;
        self.sensor_heat = (self.sensor_heat - 24.0).max(0.0);
        if self.live_audio {
            play_citadel_sfx("as_el_cnsbeep_04", 104);
        }
        self.say(
            "ECM BAFFLE",
            "SENSOR MASK ENGAGED -- TRANSPONDER SIGNATURE DAMPED!",
            [0.62, 0.44, 1.0],
            2.6,
        );
        true
    }

    /// Cycles the active orbital navigation waypoint across reachable modules (`[N]` / D-Pad Left).
    pub fn cycle_nav_target(&mut self) {
        let reachable: Vec<CitadelModuleId> = CitadelModuleId::ALL
            .iter()
            .copied()
            .filter(|&m| self.can_dock_module(m))
            .collect();
        if reachable.is_empty() {
            return;
        }
        let pos = reachable
            .iter()
            .position(|&m| m == self.nav_target)
            .unwrap_or(0);
        self.nav_target = reachable[(pos + 1) % reachable.len()];
        if self.live_audio {
            play_citadel_sfx("as_el_cnsbeep_01", 84);
        }
    }

    /// Cycles locked combat hostile target (`[Tab]` / Controller `Y`).
    pub fn cycle_hostile_target(&mut self) {
        let active: Vec<usize> = self
            .hostiles
            .iter()
            .enumerate()
            .filter(|(_, h)| h.alive && !h.ion_disabled)
            .map(|(i, _)| i)
            .collect();
        if active.is_empty() {
            self.selected_hostile = None;
            return;
        }
        let cur = self
            .selected_hostile
            .and_then(|s| active.iter().position(|&idx| idx == s))
            .unwrap_or(active.len() - 1);
        self.selected_hostile = Some(active[(cur + 1) % active.len()]);
    }

    /// Attempts to engage docking clamps at the nearest reachable module's approach bay
    /// (`[F]` / `[Enter]` / Controller `[A]`).
    pub fn try_dock_now(&mut self) -> Option<CitadelModuleId> {
        let m = self.docking_candidate?;
        let spec = m.spec();
        if !self.can_dock_module(m) {
            return None;
        }
        if self.speed_mps > spec.docking.max_dock_speed_mps + 8.0 {
            self.say(
                "DOCKING CONTROL",
                format!(
                    "TOO FAST TO CLAMP ({:.0} KM/H) -- BRAKE OR TOGGLE HOVER ASSIST [H / D-PAD R]!",
                    self.speed_kmh()
                ),
                [1.0, 0.72, 0.24],
                2.4,
            );
            return None;
        }
        self.docked_destination = Some(m);
        if self.orbital_state.owns_any_personal_vehicle() {
            self.orbital_state.discovered_mask |= m.bit();
        }
        self.phase = CitadelFlightPhase::Docked;
        self.player_vel = Vec3::ZERO;
        self.speed_mps = 0.0;
        if self.live_audio {
            play_citadel_sfx("mgs_winmatch", 104);
        }
        Some(m)
    }

    /// Packages the session outcome for `tsl_sim::citadel_orbital::apply_mission_result`.
    pub fn build_mission_result(&self) -> CitadelMissionResult {
        let succeeded = match self.mission {
            CitadelMissionKind::PublicTransitHop { .. } => {
                self.phase == CitadelFlightPhase::Docked
                    && self.docked_destination.is_some()
                    && self.transit_waypoints.len() >= 2
            }
            CitadelMissionKind::FreeRoamDiscovery => {
                self.phase == CitadelFlightPhase::Docked && self.docked_destination.is_some()
            }
            CitadelMissionKind::TsfInterdictionPatrol => {
                self.phase == CitadelFlightPhase::MissionComplete
                    && !self.hostiles.is_empty()
                    && usize::from(
                        self.runners_disabled.saturating_add(self.runners_destroyed),
                    ) >= self.hostiles.len()
            }
            CitadelMissionKind::ExchangeContrabandRun => {
                self.phase == CitadelFlightPhase::MissionComplete
                    && !self.smuggle_waypoints.is_empty()
                    && self.smuggle_waypoints.iter().all(|w| w.cleared)
            }
            CitadelMissionKind::TradeHubEscort => {
                self.phase == CitadelFlightPhase::MissionComplete
                    && self
                        .convoy
                        .as_ref()
                        .is_some_and(|c| c.arrived && !c.destroyed)
            }
        };
        CitadelMissionResult {
            kind: self.mission,
            succeeded,
            docked_module: if succeeded {
                self.docked_destination
            } else {
                None
            },
            discovered_mask: self.orbital_state.discovered_mask,
            runners_disabled: self.runners_disabled,
            runners_destroyed: self.runners_destroyed,
            peak_sensor_heat: self.peak_sensor_heat.round().clamp(0.0, 100.0) as u8,
            convoy_hull_pct: self.convoy.as_ref().map_or(100, EscortConvoy::hull_pct),
        }
    }

    /// Advances the entire 6-DoF flight, gridded traffic, combat, and mission simulation by `dt` s.
    pub fn step(&mut self, dt: f32, keys: &HashSet<KeyCode>, lmb: bool, rmb: bool) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.05) } else { 0.0 };
        let prev_keys = self.prev_keys.clone();
        let just_pressed = |k: KeyCode| keys.contains(&k) && !prev_keys.contains(&k);
        let rmb_just = rmb && !self.prev_rmb;

        let pad = self.pad_input;
        let pad_dock = std::mem::take(&mut self.pad_dock_pulse);
        let pad_hover = std::mem::take(&mut self.pad_hover_pulse);
        self.pad_input.launch_spw = false;
        self.pad_input.switch_weapon = false;
        self.pad_input.deploy_flares = false;
        self.pad_input.switch_target = false;
        self.pad_input.toggle_fa = false;
        self.pad_input.switch_cam = false;
        self.pad_input.cycle_radar = false;

        if self.phase != CitadelFlightPhase::Active {
            self.prev_keys = keys.clone();
            self.prev_rmb = rmb;
            return;
        }

        self.elapsed += dt;
        self.abort_confirm_timer = (self.abort_confirm_timer - dt).max(0.0);
        self.shield_hit_flash = (self.shield_hit_flash - dt * 2.8).max(0.0);
        self.shield_regen_delay = (self.shield_regen_delay - dt).max(0.0);
        self.primary_fire_cd = (self.primary_fire_cd - dt).max(0.0);
        self.ion_fire_cd = (self.ion_fire_cd - dt).max(0.0);
        self.ecm_active_timer = (self.ecm_active_timer - dt).max(0.0);
        self.ecm_cooldown_timer = (self.ecm_cooldown_timer - dt).max(0.0);

        if let Some(ref mut b) = self.banner {
            b.ttl -= dt;
            if b.ttl <= 0.0 {
                self.banner = None;
            }
        }

        if self.shield_regen_delay <= 0.0 && self.ecm_active_timer <= 0.0 {
            self.shield = (self.shield + self.stats.shield_regen_per_s * dt)
                .min(self.stats.max_shield);
        }

        // Edge-triggered cockpit & avionics toggles (matching space_combat.rs bindings)
        if just_pressed(KeyCode::KeyV) || pad.switch_cam {
            self.camera_mode = self.camera_mode.next();
        }
        if just_pressed(KeyCode::KeyM) || pad.cycle_radar {
            self.radar_zoom = self.radar_zoom.next();
        }
        if just_pressed(KeyCode::KeyZ) || pad.toggle_fa {
            self.flight_assist = !self.flight_assist;
            if !self.flight_assist {
                self.hover_dock_assist = false;
            }
        }
        if just_pressed(KeyCode::KeyH) || pad_hover {
            self.hover_dock_assist = !self.hover_dock_assist;
            if self.hover_dock_assist {
                self.flight_assist = true;
            }
        }
        if just_pressed(KeyCode::F5) {
            self.control_mode = match self.control_mode {
                FlightControlMode::HybridAce => FlightControlMode::ExpertRoll,
                FlightControlMode::ExpertRoll => FlightControlMode::HybridAce,
            };
        }
        if just_pressed(KeyCode::KeyC) || just_pressed(KeyCode::KeyR) || pad.deploy_flares {
            let _ = self.trigger_ecm();
        }
        if just_pressed(KeyCode::KeyN) {
            self.cycle_nav_target();
        }
        if just_pressed(KeyCode::Tab) || pad.switch_target {
            self.cycle_hostile_target();
        }

        // --- 1. Player Kinematics (Public Transit Rail Autopilot vs Full 6-DoF Flight) ---
        if matches!(self.mission, CitadelMissionKind::PublicTransitHop { .. }) {
            self.step_public_transit_autopilot(dt);
        } else {
            self.step_six_dof_flight(dt, keys, pad);
        }

        // --- 2. Weapons (Primary Blasters + Secondary Ion Disable Pulse) ---
        let fire_primary = lmb || keys.contains(&KeyCode::Space) || pad.fire_blasters;
        let fire_ion = rmb_just || rmb || pad.launch_spw;
        if self.orbital_state.active_vehicle.is_personal_craft() {
            if fire_primary && self.primary_fire_cd <= 0.0 {
                self.fire_player_blasters();
            }
            if fire_ion && self.ion_fire_cd <= 0.0 {
                self.fire_player_ion_pulse();
            }
        }

        // --- 3. Living Gridded Orbital Traffic + Collision Avoidance ---
        self.step_gridded_traffic(dt);

        // --- 4. Module Sensor Discovery & Docking Approach Detection ---
        // Use [F] / [Enter] / Controller [A] so [Q]/[E] roll/yaw controls never snap docked.
        self.step_discovery_and_docking(
            just_pressed(KeyCode::KeyF) || just_pressed(KeyCode::Enter) || pad_dock,
        );

        // --- 5. Mission Combat, TSF Sensor Checkpoints & Escort Convoy ---
        self.step_checkpoints_and_missions(dt);
        self.step_hostiles(dt);
        self.step_bolts_and_fx(dt);

        // --- 6. Camera & Audio ---
        self.step_camera(dt);
        if self.live_audio {
            self.step_audio();
        }

        self.prev_keys = keys.clone();
        self.prev_rmb = rmb;
    }

    fn step_public_transit_autopilot(&mut self, dt: f32) {
        if self.transit_waypoints.len() < 2 {
            self.phase = CitadelFlightPhase::MissionFailed;
            self.docked_destination = None;
            self.player_vel = Vec3::ZERO;
            self.speed_mps = 0.0;
            return;
        }
        let a = self.transit_waypoints[self.transit_seg];
        let b = self.transit_waypoints[self.transit_seg + 1];
        let seg_len = (b - a).length().max(1.0);
        self.speed_mps = self.stats.cruise_mps;
        self.throttle = 0.65;
        self.transit_t += (self.speed_mps * dt) / seg_len;
        if self.transit_t >= 1.0 {
            self.transit_t = 0.0;
            self.transit_seg += 1;
            if self.transit_seg + 1 >= self.transit_waypoints.len() {
                self.player_pos = *self.transit_waypoints.last().unwrap();
                self.player_vel = Vec3::ZERO;
                self.speed_mps = 0.0;
                self.docked_destination = self.transit_dest;
                self.phase = CitadelFlightPhase::Docked;
                return;
            }
        }
        let cur_a = self.transit_waypoints[self.transit_seg];
        let cur_b = self.transit_waypoints[self.transit_seg + 1];
        let cur_dir = (cur_b - cur_a).normalize_or_zero();
        self.player_pos = cur_a.lerp(cur_b, self.transit_t.clamp(0.0, 1.0));
        self.player_vel = cur_dir * self.speed_mps;
        self.player_orient = self
            .player_orient
            .slerp(orient_along(cur_dir, 0.0), (4.0 * dt).min(1.0));
    }

    fn step_six_dof_flight(&mut self, dt: f32, keys: &HashSet<KeyCode>, pad: FlightPadInput) {
        // Exact space_combat.rs flight-stick pitch polarity: S/Down = Pitch UP (+1), W/Up = Pitch DOWN (-1)
        let kb_pitch: f32 = (if keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown) {
            1.0
        } else {
            0.0
        }) - (if keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp) {
            1.0
        } else {
            0.0
        });
        let kb_lat: f32 = (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) {
            1.0
        } else {
            0.0
        }) - (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) {
            1.0
        } else {
            0.0
        });
        let kb_qe: f32 = (if keys.contains(&KeyCode::KeyQ) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyE) { 1.0 } else { 0.0 });

        let pitch_in = (kb_pitch + pad.pitch).clamp(-1.0, 1.0);
        let lat_in = (kb_lat + pad.roll).clamp(-1.0, 1.0);
        let qe_in = (kb_qe + pad.yaw).clamp(-1.0, 1.0);

        let boost_req = keys.contains(&KeyCode::ShiftLeft)
            || keys.contains(&KeyCode::ShiftRight)
            || pad.throttle;
        let brake_req = keys.contains(&KeyCode::ControlLeft)
            || keys.contains(&KeyCode::ControlRight)
            || pad.brake;

        // Swoop Racing-style Afterburner Core Heat management!
        let can_boost = boost_req && !brake_req && !self.boost_overheated && !self.hover_dock_assist;
        self.boost_active = can_boost;
        self.brake_active = brake_req || self.hover_dock_assist;

        if self.boost_active {
            self.boost_heat = (self.boost_heat + self.stats.boost_heat_per_s * dt).min(100.0);
            if self.boost_heat >= 100.0 {
                self.boost_overheated = true;
                self.boost_active = false;
                if self.live_audio {
                    play_citadel_sfx("mgs_hottrst", 96);
                }
            }
        } else {
            self.boost_heat = (self.boost_heat - self.stats.boost_cool_per_s * dt).max(0.0);
            if self.boost_overheated && self.boost_heat <= 42.0 {
                self.boost_overheated = false;
            }
        }

        if self.flight_assist {
            let (want_p, want_y, want_r) = match self.control_mode {
                FlightControlMode::HybridAce => (
                    pitch_in * self.stats.pitch_rate_rad,
                    -lat_in * self.stats.yaw_rate_rad,
                    -lat_in * (self.stats.roll_rate_rad * 0.62) + qe_in * self.stats.roll_rate_rad,
                ),
                FlightControlMode::ExpertRoll => (
                    pitch_in * self.stats.pitch_rate_rad * 1.12,
                    qe_in * self.stats.yaw_rate_rad * 0.85,
                    -lat_in * self.stats.roll_rate_rad * 1.15,
                ),
            };
            let target_ang = Vec3::new(want_p, want_y, want_r);
            self.ang_vel = self.ang_vel.lerp(target_ang, (7.0 * dt).min(1.0));
            let dq = Quat::from_rotation_x(self.ang_vel.x * dt)
                * Quat::from_rotation_y(self.ang_vel.y * dt)
                * Quat::from_rotation_z(self.ang_vel.z * dt);
            self.player_orient = (self.player_orient * dq).normalize();

            // Gentle horizon leveling in HybridAce when pilot releases lateral roll
            if self.control_mode == FlightControlMode::HybridAce
                && lat_in.abs() < 0.05
                && qe_in.abs() < 0.05
                && self.forward().y.abs() < 0.85
            {
                let fwd = self.forward();
                let ideal_q = orient_along(fwd, 0.0);
                self.player_orient = self.player_orient.slerp(ideal_q, (1.35 * dt).min(1.0));
            }

            let target_spd = if self.hover_dock_assist {
                if brake_req { 0.0 } else { 22.0 }
            } else if self.boost_active {
                self.stats.boost_mps
            } else if brake_req {
                0.0
            } else {
                self.stats.cruise_mps
            };
            let target_thr = (target_spd / self.stats.boost_mps.max(1.0)).clamp(0.0, 1.0);
            self.throttle += (target_thr - self.throttle) * (5.2 * dt).min(1.0);

            let accel = if self.boost_active {
                self.stats.accel_mps2 * 1.45
            } else if self.brake_active {
                self.stats.accel_mps2 * 1.55
            } else {
                self.stats.accel_mps2
            };
            let dv = target_spd - self.speed_mps;
            self.speed_mps = (self.speed_mps + dv.clamp(-accel * dt, accel * dt)).max(0.0);

            let fwd = self.forward();
            let vel_align = if self.hover_dock_assist { 8.0 } else { 6.2 };
            let cur_dir = if self.player_vel.length_squared() > 1e-4 {
                self.player_vel.normalize()
            } else {
                fwd
            };
            let aligned_dir = cur_dir
                .lerp(fwd, (vel_align * dt).min(1.0))
                .normalize_or_zero();
            let dir = if aligned_dir.length_squared() > 1e-4 {
                aligned_dir
            } else {
                fwd
            };
            self.player_vel = dir * self.speed_mps;
        } else {
            // Flight Assist OFF: Pure Newtonian inertial drift around orbital structures!
            let (tp, ty, tr) = match self.control_mode {
                FlightControlMode::HybridAce => (
                    pitch_in * self.stats.pitch_rate_rad * 2.8,
                    -lat_in * self.stats.yaw_rate_rad * 2.5,
                    (-lat_in * 1.8 + qe_in * 3.4) * self.stats.roll_rate_rad,
                ),
                FlightControlMode::ExpertRoll => (
                    pitch_in * self.stats.pitch_rate_rad * 3.0,
                    qe_in * self.stats.yaw_rate_rad * 2.4,
                    -lat_in * self.stats.roll_rate_rad * 3.6,
                ),
            };
            self.ang_vel.x = (self.ang_vel.x + tp * dt).clamp(-2.8, 2.8);
            self.ang_vel.y = (self.ang_vel.y + ty * dt).clamp(-2.6, 2.6);
            self.ang_vel.z = (self.ang_vel.z + tr * dt).clamp(-3.2, 3.2);
            let dq = Quat::from_rotation_x(self.ang_vel.x * dt)
                * Quat::from_rotation_y(self.ang_vel.y * dt)
                * Quat::from_rotation_z(self.ang_vel.z * dt);
            self.player_orient = (self.player_orient * dq).normalize();

            let fwd = self.forward();
            if self.boost_active {
                self.player_vel += fwd * (self.stats.accel_mps2 * 1.55 * dt);
                self.throttle = (self.throttle + 3.0 * dt).min(1.0);
            } else if brake_req {
                self.player_vel -= fwd * (self.stats.accel_mps2 * 1.30 * dt);
                self.throttle = (self.throttle - 2.8 * dt).max(0.0);
            } else {
                self.throttle = (self.throttle - 1.5 * dt).max(0.0);
            }
            let max_newt = self.stats.boost_mps * 1.12;
            let spd = self.player_vel.length();
            if spd > max_newt {
                self.player_vel *= max_newt / spd;
            }
            self.speed_mps = self.player_vel.length();
        }

        self.player_pos += self.player_vel * dt;

        // Soft local orbital sector perimeter boundary (keeps player inside Citadel ring airspace)
        let ring_r = Vec3::new(self.player_pos.x, 0.0, self.player_pos.z).length();
        if ring_r > 2450.0 {
            let inward = -Vec3::new(self.player_pos.x, 0.0, self.player_pos.z).normalize();
            self.player_pos.x += inward.x * (ring_r - 2450.0);
            self.player_pos.z += inward.z * (ring_r - 2450.0);
            self.player_vel = self.player_vel.lerp(inward * self.speed_mps.min(90.0), 0.35);
        }
        self.player_pos.y = self.player_pos.y.clamp(-620.0, 620.0);
    }

    fn fire_player_blasters(&mut self) {
        let spec = self.orbital_state.active_vehicle.spec();
        if spec.weapon_suite == VehicleWeaponSuite::Unarmed
            || spec.mesh.weapon_hardpoints.is_empty()
        {
            return;
        }
        self.primary_fire_cd = self.stats.fire_interval_s;
        let xf = Mat4::from_translation(self.player_pos) * Mat4::from_quat(self.player_orient);
        let aim_dir = self.aim_dir_with_soft_lead();
        let col = match spec.weapon_suite {
            VehicleWeaponSuite::TsfBlasterAndIonDisable => [0.28, 0.88, 1.0],
            VehicleWeaponSuite::ExchangeDisruptorAndEcm => [1.0, 0.28, 0.24],
            VehicleWeaponSuite::IthorianStunPulse => [0.34, 1.0, 0.62],
            _ => [1.0, 0.82, 0.26],
        };
        for hp in spec.mesh.weapon_hardpoints {
            let muzzle = xf.transform_point3(to_vec3(*hp));
            self.bolts.push(OrbitalBolt {
                pos: muzzle,
                vel: aim_dir * 720.0 + self.player_vel * 0.25,
                from_player: true,
                is_ion: false,
                damage: self.stats.primary_damage,
                ion_power: 0.0,
                ttl: 1.6,
                color: col,
            });
        }
        if self.live_audio {
            play_citadel_sfx("w_blstr_fire_01", 86);
        }
    }

    fn fire_player_ion_pulse(&mut self) {
        let spec = self.orbital_state.active_vehicle.spec();
        if spec.weapon_suite == VehicleWeaponSuite::Unarmed || self.stats.ion_disable_power <= 0.0 {
            return;
        }
        self.ion_fire_cd = 0.55;
        let aim_dir = self.aim_dir_with_soft_lead();
        let muzzle = self.player_pos + self.forward() * 4.8;
        self.bolts.push(OrbitalBolt {
            pos: muzzle,
            vel: aim_dir * 640.0 + self.player_vel * 0.25,
            from_player: true,
            is_ion: true,
            damage: 4.0,
            ion_power: self.stats.ion_disable_power,
            ttl: 1.8,
            color: [0.36, 0.84, 1.0],
        });
        if self.live_audio {
            play_citadel_sfx("w_ionblstr_f01", 96);
        }
    }

    fn aim_dir_with_soft_lead(&self) -> Vec3 {
        let fwd = self.forward();
        if let Some(ti) = self.selected_hostile
            && let Some(h) = self.hostiles.get(ti)
            && h.alive
            && !h.ion_disabled
        {
            let rel = h.pos - self.player_pos;
            let dist = rel.length();
            if dist > 5.0 && dist < 850.0 {
                let lead_pos = h.pos + h.vel * (dist / 680.0);
                let to_lead = (lead_pos - self.player_pos).normalize_or_zero();
                if to_lead.dot(fwd) > 0.94 {
                    return to_lead;
                }
            }
        }
        fwd
    }

    fn step_gridded_traffic(&mut self, dt: f32) {
        let n = self.traffic.len();
        // Pre-snapshot positions & lanes for headway spacing checks
        let snaps: Vec<(usize, f32, f32, Vec3)> = self
            .traffic
            .iter()
            .map(|a| (a.lane_idx, a.lane_t, a.dir_sign, a.pos))
            .collect();

        for i in 0..n {
            let lane_idx = self.traffic[i].lane_idx;
            let lane_len = self.lanes[lane_idx].total_length_m().max(1.0);
            let lane_closed = self.lanes[lane_idx].is_closed_loop;
            let cur_pos = self.traffic[i].pos;
            let cur_dir_sign = self.traffic[i].dir_sign;
            let cur_t = self.traffic[i].lane_t;

            // 1. Headway spacing behind slower craft ahead in the same lane
            let mut headway_scale = 1.0f32;
            for (j, &(o_lane, o_t, o_dir, o_pos)) in snaps.iter().enumerate() {
                if i == j || o_lane != lane_idx || (o_dir - cur_dir_sign).abs() > 0.1 {
                    continue;
                }
                let ahead_dt = if cur_dir_sign > 0.0 {
                    (o_t - cur_t).rem_euclid(1.0)
                } else {
                    (cur_t - o_t).rem_euclid(1.0)
                };
                if ahead_dt > 0.0 && ahead_dt < 0.08 {
                    let dist = cur_pos.distance(o_pos);
                    if dist < 85.0 {
                        headway_scale = headway_scale.min((dist / 85.0).clamp(0.25, 1.0));
                    }
                }
            }

            // 2. Player proximity yield & collision avoidance!
            let to_player = self.player_pos - cur_pos;
            let dist_p = to_player.length();
            let fwd = (self.traffic[i].orient * Vec3::NEG_Z).normalize_or_zero();
            let right = (self.traffic[i].orient * Vec3::X).normalize_or_zero();
            let mut want_yield = 0.0f32;
            self.traffic[i].avoiding_player = false;
            self.traffic[i].horn_cd = (self.traffic[i].horn_cd - dt).max(0.0);

            if dist_p < 78.0 && to_player.normalize_or_zero().dot(fwd) > 0.20 {
                self.traffic[i].avoiding_player = true;
                headway_scale = headway_scale.min(0.45);
                let side = if to_player.dot(right) >= 0.0 { -1.0 } else { 1.0 };
                want_yield = side * 26.0;
                if self.traffic[i].horn_cd <= 0.0 && dist_p < 42.0 {
                    self.traffic[i].horn_cd = 3.2;
                    if self.live_audio {
                        play_citadel_sfx("as_el_cnsbeep_06", 78);
                    }
                }
            }

            // Actual traffic hull bump (elastic push + minor shield scrape, never instakill!)
            let min_sep = self.traffic[i].role.collision_radius() + 5.2;
            if dist_p < min_sep && dist_p > 0.01 {
                let push = to_player / dist_p;
                self.player_pos += push * (min_sep - dist_p + 1.5);
                self.player_vel += push * 28.0;
                self.apply_player_damage(8.0);
                self.traffic_collisions = self.traffic_collisions.saturating_add(1);
                self.sensor_heat = (self.sensor_heat + 12.0).min(100.0);
                self.peak_sensor_heat = self.peak_sensor_heat.max(self.sensor_heat);
                self.bursts.push(OrbitalBurstFx {
                    pos: cur_pos + push * (min_sep * 0.5),
                    age: 0.0,
                    max_age: 0.45,
                    max_radius: 10.0,
                    color: [1.0, 0.72, 0.24],
                });
            }

            let target_spd = self.traffic[i].nominal_speed_mps * headway_scale;
            self.traffic[i].current_speed_mps +=
                (target_spd - self.traffic[i].current_speed_mps) * (3.5 * dt).min(1.0);
            self.traffic[i].yield_offset_m +=
                (want_yield - self.traffic[i].yield_offset_m) * (3.2 * dt).min(1.0);

            let dt_param = (self.traffic[i].current_speed_mps * dt) / lane_len;
            let mut next_t = self.traffic[i].lane_t + dt_param * cur_dir_sign;
            if lane_closed {
                next_t = next_t.rem_euclid(1.0);
            } else if next_t >= 1.0 {
                next_t = 1.0;
                self.traffic[i].dir_sign = -1.0;
            } else if next_t <= 0.0 {
                next_t = 0.0;
                self.traffic[i].dir_sign = 1.0;
            }
            self.traffic[i].lane_t = next_t;

            let (raw_p, raw_d) = self.lanes[lane_idx].sample(next_t);
            let travel_dir = to_vec3(raw_d) * self.traffic[i].dir_sign;
            let lane_right = travel_dir.cross(Vec3::Y).normalize_or_zero();
            let lat = self.traffic[i].base_lateral_m + self.traffic[i].yield_offset_m;
            let target_pos = to_vec3(raw_p) + lane_right * lat;
            self.traffic[i].pos = self.traffic[i].pos.lerp(target_pos, (6.0 * dt).min(1.0));
            self.traffic[i].vel = travel_dir * self.traffic[i].current_speed_mps;
            self.traffic[i].orient = self
                .traffic[i]
                .orient
                .slerp(orient_along(travel_dir, 0.0), (5.0 * dt).min(1.0));
        }
    }

    fn step_discovery_and_docking(&mut self, dock_pressed: bool) {
        if let Some(found) = self
            .orbital_state
            .check_discovery_at(self.player_pos.to_array())
        {
            self.newly_discovered.push(found);
            if self.live_audio {
                play_citadel_sfx("as_el_medbeep_04", 104);
            }
            self.say(
                "NAV COMPUTER",
                format!("NEW ORBITAL MODULE CHARTED: {}!", found.spec().name.to_uppercase()),
                [0.98, 0.86, 0.30],
                5.0,
            );
        }

        // Check nearest reachable module docking approach corridor
        let mut best: Option<(CitadelModuleId, f32)> = None;
        for &m in &CitadelModuleId::ALL {
            if !self.can_dock_module(m) {
                continue;
            }
            let spec = m.spec();
            let pad = to_vec3(spec.docking.pad_pos);
            let gate = to_vec3(spec.docking.entry_gate_pos());
            let d_pad = self.player_pos.distance(pad);
            let d_gate = self.player_pos.distance(gate);
            let d = d_pad.min(d_gate);
            let capture = spec.docking.dock_radius_m + 36.0;
            if d <= capture && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((m, d));
            }
        }
        self.docking_candidate = best.map(|(m, _)| m);

        if dock_pressed && self.mission == CitadelMissionKind::FreeRoamDiscovery {
            let _ = self.try_dock_now();
        }
    }

    fn step_checkpoints_and_missions(&mut self, dt: f32) {
        let mut in_sweep = false;
        for cp in &mut self.checkpoints {
            cp.sweep_phase = (cp.sweep_phase + dt * 1.4) % TAU;
            let dist = self.player_pos.distance(cp.pos);
            if dist <= cp.radius_m {
                in_sweep = true;
            }
        }

        // Sensor heat builds inside TSF checkpoints during Exchange Contraband Runs!
        if self.mission == CitadelMissionKind::ExchangeContrabandRun {
            if in_sweep {
                let ecm_mult = if self.ecm_active_timer > 0.0 { 0.08 } else { 1.0 };
                let rate = 32.0 * self.stats.sensor_signature * ecm_mult;
                self.sensor_heat = (self.sensor_heat + rate * dt).min(100.0);
                self.peak_sensor_heat = self.peak_sensor_heat.max(self.sensor_heat);
            } else {
                self.sensor_heat = (self.sensor_heat - 14.0 * dt).max(0.0);
            }

            if self.sensor_heat >= 100.0 && !self.tsf_pursuers_spawned {
                self.tsf_pursuers_spawned = true;
                self.wanted_level = 2;
                for i in 0..2 {
                    let offset = Vec3::new(if i == 0 { -130.0 } else { 130.0 }, 45.0, -160.0);
                    let p = self.player_pos + offset;
                    let dir = (self.player_pos - p).normalize_or_zero();
                    self.hostiles.push(OrbitalHostile {
                        id: 300 + i as u32,
                        callsign: if i == 0 { "TSF PURSUIT-1" } else { "TSF PURSUIT-2" },
                        role: OrbitalHostileRole::TsfPursuer,
                        iff: ShipIff::Hostile,
                        alive: true,
                        ion_disabled: false,
                        pos: p,
                        vel: dir * 135.0,
                        orient: orient_along(dir, 0.0),
                        hull: 115.0,
                        max_hull: 115.0,
                        shield: 75.0,
                        max_shield: 75.0,
                        ion_meter: 0.0,
                        lane_idx: 3,
                        lane_t: 0.0,
                        weave_phase: i as f32 * 1.5,
                        speed_mps: 138.0,
                        fire_cd: 1.5,
                    });
                }
                self.selected_hostile = Some(0);
                self.say(
                    "TSF INTERDICTION",
                    "CONTRABAND TRANSPONDER FLAGGED! PATROL CUTTERS SCRAMBLED -- CUT THRUST OR BE DISABLED!",
                    [1.0, 0.28, 0.24],
                    5.5,
                );
            }

            // Advance smuggle nav rings in order
            if let Some(next_wp) = self.smuggle_waypoints.iter_mut().find(|w| !w.cleared) {
                if self.player_pos.distance(next_wp.pos) <= next_wp.radius_m {
                    next_wp.cleared = true;
                    if self.live_audio {
                        play_citadel_sfx("mgs_accelpad", 98);
                    }
                }
            }
            if !self.smuggle_waypoints.is_empty()
                && self.smuggle_waypoints.iter().all(|w| w.cleared)
            {
                self.docked_destination = Some(CitadelModuleId::Docking126);
                self.phase = CitadelFlightPhase::MissionComplete;
                self.say(
                    "EXCHANGE FIXER",
                    "CARGO SLIPPED INTO BAY 126 CLEAN! CREDITS WIRED TO YOUR LEDGER.",
                    [0.32, 0.96, 0.56],
                    5.0,
                );
            }
        } else {
            self.sensor_heat = (self.sensor_heat - 10.0 * dt).max(0.0);
        }

        // Trade Hub Escort Convoy movement & victory/failure checks
        if let Some(ref mut convoy) = self.convoy {
            if !convoy.destroyed && !convoy.arrived && convoy.route.len() >= 2 {
                let a = convoy.route[convoy.seg_idx];
                let b = convoy.route[convoy.seg_idx + 1];
                let len = (b - a).length().max(1.0);
                let dir = (b - a) / len;
                convoy.seg_t += (convoy.speed_mps * dt) / len;
                if convoy.seg_t >= 1.0 {
                    convoy.seg_t = 0.0;
                    convoy.seg_idx += 1;
                    if convoy.seg_idx + 1 >= convoy.route.len() {
                        convoy.pos = *convoy.route.last().unwrap();
                        convoy.arrived = true;
                    }
                }
                if !convoy.arrived {
                    let ca = convoy.route[convoy.seg_idx];
                    let cb = convoy.route[convoy.seg_idx + 1];
                    let cdir = (cb - ca).normalize_or_zero();
                    convoy.pos = ca.lerp(cb, convoy.seg_t.clamp(0.0, 1.0));
                    convoy.orient = convoy
                        .orient
                        .slerp(orient_along(cdir, 0.0), (2.5 * dt).min(1.0));
                }
                convoy.shield = (convoy.shield + 4.0 * dt).min(convoy.max_shield);
                let _ = dir;
            }
            if convoy.destroyed {
                self.phase = CitadelFlightPhase::MissionFailed;
            } else if convoy.arrived {
                self.docked_destination = Some(CitadelModuleId::OuterTrade074);
                self.phase = CitadelFlightPhase::MissionComplete;
            }
        }

        // TSF Interdiction Patrol completes once all Exchange runners are ion-disabled or neutralized!
        if self.mission == CitadelMissionKind::TsfInterdictionPatrol
            && !self.hostiles.is_empty()
            && self.hostiles.iter().all(|h| !h.alive || h.ion_disabled)
        {
            self.docked_destination = Some(CitadelModuleId::Entertainment081);
            self.phase = CitadelFlightPhase::MissionComplete;
            self.say(
                "TSF DISPATCH",
                format!(
                    "ALL RUNNERS NEUTRALIZED ({} ION-DISABLED FOR ARREST, {} DESTROYED). RETURN TO TSF HANGAR!",
                    self.runners_disabled, self.runners_destroyed
                ),
                [0.34, 0.94, 0.72],
                5.5,
            );
        }
    }

    fn step_hostiles(&mut self, dt: f32) {
        let convoy_pos = self.convoy.as_ref().map(|c| c.pos);
        let player_pos = self.player_pos;
        let mut new_bolts = Vec::new();

        for h in &mut self.hostiles {
            if !h.alive {
                continue;
            }
            if h.ion_disabled {
                // Disabled hull drifts slowly to a halt in orbital space waiting for TSF tractor tug!
                h.vel *= (1.0 - 1.2 * dt).max(0.0);
                h.pos += h.vel * dt;
                continue;
            }
            h.weave_phase += dt * 2.1;
            h.fire_cd = (h.fire_cd - dt).max(0.0);

            match h.role {
                OrbitalHostileRole::ExchangeRunner => {
                    let lane = &self.lanes[h.lane_idx];
                    let len = lane.total_length_m().max(1.0);
                    h.lane_t = (h.lane_t + (h.speed_mps * dt) / len).rem_euclid(1.0);
                    let (rp, rd) = lane.sample(h.lane_t);
                    let dir = to_vec3(rd);
                    let right = dir.cross(Vec3::Y).normalize_or_zero();
                    let weave = right * (h.weave_phase.sin() * 34.0)
                        + Vec3::Y * ((h.weave_phase * 0.7).cos() * 14.0);
                    let target_pos = to_vec3(rp) + weave;
                    let move_dir = (target_pos - h.pos).normalize_or_zero();
                    h.vel = move_dir * h.speed_mps;
                    h.pos += h.vel * dt;
                    h.orient = h
                        .orient
                        .slerp(orient_along(move_dir, -h.weave_phase.cos() * 0.45), (4.5 * dt).min(1.0));
                }
                OrbitalHostileRole::TsfPursuer => {
                    let to_p = player_pos - h.pos;
                    let dist = to_p.length().max(1.0);
                    let dir = to_p / dist;
                    let want_spd = if dist > 180.0 { h.speed_mps * 1.15 } else { h.speed_mps * 0.82 };
                    h.vel = h.vel.lerp(dir * want_spd, (3.6 * dt).min(1.0));
                    h.pos += h.vel * dt;
                    h.orient = h.orient.slerp(orient_along(dir, 0.0), (5.0 * dt).min(1.0));
                    if dist < 420.0 && h.fire_cd <= 0.0 && self.ecm_active_timer <= 0.0 {
                        h.fire_cd = 1.45;
                        new_bolts.push(OrbitalBolt {
                            pos: h.pos + dir * 6.0,
                            vel: dir * 520.0,
                            from_player: false,
                            is_ion: true,
                            damage: 9.0,
                            ion_power: 0.0,
                            ttl: 1.5,
                            color: [0.34, 0.84, 1.0],
                        });
                    }
                }
                OrbitalHostileRole::ConvoyRaider => {
                    let target = convoy_pos.unwrap_or(player_pos);
                    let orbit_off = Vec3::new(
                        h.weave_phase.cos() * 145.0,
                        (h.weave_phase * 0.8).sin() * 42.0,
                        h.weave_phase.sin() * 145.0,
                    );
                    let goal = target + orbit_off;
                    let to_g = (goal - h.pos).normalize_or_zero();
                    h.vel = h.vel.lerp(to_g * h.speed_mps, (3.2 * dt).min(1.0));
                    h.pos += h.vel * dt;
                    let to_tgt = (target - h.pos).normalize_or_zero();
                    h.orient = h.orient.slerp(orient_along(to_g, 0.35), (4.2 * dt).min(1.0));
                    if h.pos.distance(target) < 360.0 && h.fire_cd <= 0.0 {
                        h.fire_cd = 1.9;
                        new_bolts.push(OrbitalBolt {
                            pos: h.pos + to_tgt * 5.0,
                            vel: to_tgt * 480.0,
                            from_player: false,
                            is_ion: false,
                            damage: 11.0,
                            ion_power: 0.0,
                            ttl: 1.5,
                            color: [1.0, 0.32, 0.24],
                        });
                    }
                }
            }
        }
        self.bolts.extend(new_bolts);
    }

    fn apply_player_damage(&mut self, dmg: f32) {
        self.shield_regen_delay = 3.2;
        self.shield_hit_flash = 1.0;
        let absorbed = self.shield.min(dmg);
        self.shield -= absorbed;
        let rem = dmg - absorbed;
        if rem > 0.0 {
            self.hull = (self.hull - rem).max(0.0);
        }
        if self.hull <= 0.0 {
            self.phase = CitadelFlightPhase::MissionFailed;
        }
    }

    /// Direct damage helper (used both by live bolts and deterministic unit tests).
    pub fn damage_hostile(&mut self, idx: usize, hull_dmg: f32, ion_power: f32) {
        let Some(h) = self.hostiles.get_mut(idx) else {
            return;
        };
        if !h.alive || h.ion_disabled {
            return;
        }
        if ion_power > 0.0 {
            h.shield = (h.shield - ion_power * 0.65).max(0.0);
            h.ion_meter = (h.ion_meter + ion_power).min(100.0);
            if h.ion_meter >= 100.0 {
                h.ion_disabled = true;
                h.iff = ShipIff::Friendly;
                self.runners_disabled = self.runners_disabled.saturating_add(1);
                self.bursts.push(OrbitalBurstFx {
                    pos: h.pos,
                    age: 0.0,
                    max_age: 0.75,
                    max_radius: 18.0,
                    color: [0.34, 0.88, 1.0],
                });
                return;
            }
        }
        let abs_s = h.shield.min(hull_dmg);
        h.shield -= abs_s;
        let rem = hull_dmg - abs_s;
        if rem > 0.0 {
            h.hull = (h.hull - rem).max(0.0);
        }
        if h.hull <= 0.0 {
            h.alive = false;
            self.runners_destroyed = self.runners_destroyed.saturating_add(1);
            self.bursts.push(OrbitalBurstFx {
                pos: h.pos,
                age: 0.0,
                max_age: 0.90,
                max_radius: 26.0,
                color: [1.0, 0.54, 0.18],
            });
        }
    }

    fn step_bolts_and_fx(&mut self, dt: f32) {
        let mut hits: Vec<(usize, f32, f32)> = Vec::new();
        let mut player_hit = 0.0f32;
        let mut convoy_hit = 0.0f32;
        let convoy_pos = self.convoy.as_ref().map(|c| c.pos);

        for b in &mut self.bolts {
            b.pos += b.vel * dt;
            b.ttl -= dt;
            if b.ttl <= 0.0 {
                continue;
            }
            if b.from_player {
                for (hi, h) in self.hostiles.iter().enumerate() {
                    if h.alive && !h.ion_disabled && b.pos.distance(h.pos) <= 18.0 {
                        hits.push((hi, b.damage, b.ion_power));
                        b.ttl = 0.0;
                        break;
                    }
                }
            } else {
                if b.pos.distance(self.player_pos) <= 12.0 {
                    player_hit += b.damage;
                    b.ttl = 0.0;
                } else if let Some(cp) = convoy_pos
                    && b.pos.distance(cp) <= 24.0
                {
                    convoy_hit += b.damage;
                    b.ttl = 0.0;
                }
            }
        }
        self.bolts.retain(|b| b.ttl > 0.0);

        for (hi, dmg, ion) in hits {
            self.damage_hostile(hi, dmg, ion);
        }
        if player_hit > 0.0 {
            self.apply_player_damage(player_hit);
        }
        if convoy_hit > 0.0
            && let Some(ref mut c) = self.convoy
        {
            let abs = c.shield.min(convoy_hit);
            c.shield -= abs;
            let rem = convoy_hit - abs;
            if rem > 0.0 {
                c.hull = (c.hull - rem).max(0.0);
                if c.hull <= 0.0 {
                    c.destroyed = true;
                }
            }
        }

        for fx in &mut self.bursts {
            fx.age += dt;
        }
        self.bursts.retain(|fx| fx.age < fx.max_age);
    }

    fn step_camera(&mut self, dt: f32) {
        let fwd = self.forward();
        let up = self.up();
        let target_fov = if self.boost_active { 78.0 } else { 64.0 };
        self.cam_fov_deg += (target_fov - self.cam_fov_deg) * (4.5 * dt).min(1.0);

        match self.camera_mode {
            SpaceCameraMode::Chase => {
                let back = if self.boost_active { 24.0 } else { 19.5 };
                let desired = self.player_pos - fwd * back + up * 5.8;
                self.cam_pos = self.cam_pos.lerp(desired, (7.5 * dt).min(1.0));
                self.cam_look = self.cam_look.lerp(self.player_pos + fwd * 28.0, (10.0 * dt).min(1.0));
                let blended_up = self.cam_up.lerp(up, (5.5 * dt).min(1.0)).normalize_or_zero();
                self.cam_up = if blended_up.length_squared() > 1e-4 { blended_up } else { Vec3::Y };
            }
            SpaceCameraMode::Cockpit | SpaceCameraMode::HudOnly => {
                self.cam_pos = self.player_pos + fwd * 1.4 + up * 0.9;
                self.cam_look = self.player_pos + fwd * 120.0;
                self.cam_up = up;
            }
        }
    }

    fn step_audio(&self) {
        let ratio = (self.speed_mps / self.stats.boost_mps.max(1.0)).clamp(0.0, 1.0);
        let pitch = 0.78 + ratio * 0.65;
        let vol = (44.0 + ratio * 46.0).round() as u8;
        set_citadel_loop(CIT_CH_ENGINE, Some("mgs_engine_03l"), vol, pitch);
        if self.boost_active {
            set_citadel_loop(CIT_CH_BOOST, Some("mgs_thrustloop01"), 68, 1.12);
        } else {
            set_citadel_loop(CIT_CH_BOOST, None, 0, 1.0);
        }
        if self.wanted_level > 0 || self.sensor_heat > 65.0 {
            set_citadel_loop(CIT_CH_SIREN, Some("as_el_cnsbeep_02"), 56, 1.15);
        } else {
            set_citadel_loop(CIT_CH_SIREN, None, 0, 1.0);
        }
    }

}

// =================================================================================================
// 3D Procedural Scene (All 8 Citadel Modules, Gridded Traffic Lanes, Docking Rings & Craft)
// =================================================================================================

impl CitadelFlightState {
    pub(crate) fn build_scene(
        &self,
        aspect: f32,
    ) -> (Uniforms3D, Vec<Vert3D>, Vec<Vert3D>, Vec<Vert2D>, (u32, u32)) {
        let mut mb = MeshBuilder::new();
        let mut add_fx = MeshBuilder::new();

        let proj = Mat4::perspective_rh(self.cam_fov_deg.to_radians(), aspect.max(0.2), 0.4, 7200.0);
        let safe_up = if self.cam_up.length_squared() > 1e-4 {
            self.cam_up.normalize()
        } else {
            Vec3::Y
        };
        let view = Mat4::look_at_rh(self.cam_pos, self.cam_look, safe_up);
        let vp = proj * view;

        // 1. Telos IV Azure Planetary Horizon far below (-Y nadir)
        let telos_xf = Mat4::from_translation(Vec3::new(0.0, -2450.0, -350.0))
            * Mat4::from_rotation_x(PI * 0.5);
        mb.push_frustum_z(telos_xf, -220.0, 2900.0, 220.0, 2600.0, 24, [0.16, 0.42, 0.68, 0.0]);
        add_fx.push_frustum_z(
            Mat4::from_translation(Vec3::new(0.0, -2200.0, -350.0)) * Mat4::from_rotation_x(PI * 0.5),
            -25.0,
            2740.0,
            25.0,
            2680.0,
            24,
            [0.24, 0.68, 0.96, 0.42],
        );

        // 2. All Eight Realistic Citadel Station Orbital Modules + Docking Approach Rings
        for spec in &CITADEL_MODULES {
            let discovered = self.orbital_state.is_discovered(spec.id);
            self.emit_orbital_module(&mut mb, &mut add_fx, spec, discovered);
        }

        // 3. Illuminated Gridded Orbital Traffic-Lane Corridor Guides
        for lane in &self.lanes {
            self.emit_traffic_lane_grid(&mut add_fx, lane);
        }

        // 4. Living Gridded NPC Orbital Traffic Craft
        for ag in &self.traffic {
            let xf = Mat4::from_translation(ag.pos) * Mat4::from_quat(ag.orient);
            let col = ag.role.body_rgb();
            let acc = ag.role.accent_rgb();
            let half = match ag.role {
                TrafficRole::CommercialFreighter => Vec3::new(4.2, 2.8, 10.5),
                TrafficRole::CivilianShuttle => Vec3::new(2.4, 1.7, 5.2),
                TrafficRole::TsfPatrolCutter => Vec3::new(2.2, 1.2, 4.5),
                TrafficRole::ExchangeCourier => Vec3::new(2.5, 1.0, 4.2),
            };
            mb.push_box(xf, half, [col[0], col[1], col[2], 0.0]);
            mb.push_wedge(
                xf * Mat4::from_translation(Vec3::new(0.0, 0.0, -half.z)),
                half.x * 0.85,
                half.y * 0.85,
                -half.z * 0.45,
                [acc[0], acc[1], acc[2], 0.0],
            );
            add_fx.push_cone_z(
                xf * Mat4::from_translation(Vec3::new(0.0, 0.0, half.z)),
                0.0,
                half.y * 0.55,
                4.2,
                6,
                [acc[0], acc[1], acc[2], 1.0],
            );
        }

        // 5. Player Lore-Accurate Old Republic Orbital Vehicle (in Chase Camera)
        if self.camera_mode == SpaceCameraMode::Chase {
            let pxf = Mat4::from_translation(self.player_pos) * Mat4::from_quat(self.player_orient);
            self.emit_player_vehicle_mesh(&mut mb, &mut add_fx, pxf);
        }

        // 6. Mission Hostiles, Escort Convoy, Smuggle Waypoints & TSF Sensor Sweeps
        for h in &self.hostiles {
            if !h.alive {
                continue;
            }
            let hxf = Mat4::from_translation(h.pos) * Mat4::from_quat(h.orient);
            let (hull_c, glow_c) = match h.role {
                OrbitalHostileRole::ExchangeRunner | OrbitalHostileRole::ConvoyRaider => {
                    ([0.22, 0.16, 0.20, 0.0], [1.0, 0.30, 0.22, 1.0])
                }
                OrbitalHostileRole::TsfPursuer => {
                    ([0.22, 0.36, 0.54, 0.0], [0.28, 0.82, 1.0, 1.0])
                }
            };
            mb.push_wedge(hxf, 3.2, 1.3, -6.5, hull_c);
            add_fx.push_cone_z(
                hxf * Mat4::from_translation(Vec3::new(0.0, 0.0, 3.4)),
                0.0,
                0.9,
                if h.ion_disabled { 0.8 } else { 5.2 },
                6,
                if h.ion_disabled { [0.36, 0.88, 1.0, 1.0] } else { glow_c },
            );
        }

        if let Some(ref c) = self.convoy
            && !c.destroyed
        {
            let cxf = Mat4::from_translation(c.pos) * Mat4::from_quat(c.orient);
            mb.push_box(cxf, Vec3::new(7.5, 4.8, 18.0), [0.76, 0.72, 0.64, 0.0]);
            mb.push_box(
                cxf * Mat4::from_translation(Vec3::new(0.0, 4.8, -8.5)),
                Vec3::new(3.8, 2.2, 4.2),
                [0.24, 0.86, 0.94, 0.0],
            );
            add_fx.push_cone_z(
                cxf * Mat4::from_translation(Vec3::new(0.0, 0.0, 18.5)),
                0.0,
                3.2,
                14.0,
                8,
                [0.36, 0.88, 1.0, 1.0],
            );
        }

        for wp in &self.smuggle_waypoints {
            if wp.cleared {
                continue;
            }
            self.emit_ring_hoop(&mut add_fx, wp.pos, Vec3::Z, 44.0, [0.98, 0.78, 0.24, 0.92]);
        }

        for b in &self.bolts {
            let dir = b.vel.normalize_or_zero();
            let bxf = Mat4::from_translation(b.pos) * Mat4::from_quat(orient_along(dir, 0.0));
            add_fx.push_frustum_z(
                bxf,
                -4.2,
                if b.is_ion { 0.55 } else { 0.26 },
                4.2,
                if b.is_ion { 0.55 } else { 0.26 },
                6,
                [b.color[0], b.color[1], b.color[2], 1.0],
            );
        }

        for fx in &self.bursts {
            let t = (fx.age / fx.max_age).clamp(0.0, 1.0);
            let r = fx.max_radius * (0.25 + 0.75 * t);
            let fade = 1.0 - t;
            self.emit_ring_hoop(
                &mut add_fx,
                fx.pos,
                Vec3::Y,
                r,
                [fx.color[0] * fade, fx.color[1] * fade, fx.color[2] * fade, 1.0],
            );
        }

        let hud = self.build_hud(vp);
        let spec = self.orbital_state.active_vehicle.spec();
        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            cam_pos: [self.cam_pos.x, self.cam_pos.y, self.cam_pos.z, 1.0],
            light_dir: [-0.28, 0.56, -0.78, 0.0],
            sky_top: [0.006, 0.014, 0.032, 1.0],
            sky_horizon: [0.028, 0.088, 0.168, 1.0],
            sky_accent: [0.34, 0.84, 1.0, 1.0],
            params: [
                self.elapsed,
                1.0,
                if self.boost_active { 1.0 } else { 0.0 },
                2.0,
            ],
            bike_light_pos: [
                self.player_pos.x,
                self.player_pos.y,
                self.player_pos.z,
                if self.boost_active { 2.8 } else { 1.3 },
            ],
            bike_light_col: [
                spec.mesh.engine_glow_rgb[0],
                spec.mesh.engine_glow_rgb[1],
                spec.mesh.engine_glow_rgb[2],
                1.0,
            ],
            planet_light: [0.30, 0.72, 0.98, 0.65],
            sun_color: [0.96, 0.96, 1.0, 0.0],
        };

        (uniforms, mb.verts, add_fx.verts, hud.verts, (1280, 720))
    }

    fn emit_orbital_module(
        &self,
        mb: &mut MeshBuilder,
        add_fx: &mut MeshBuilder,
        spec: &tsl_sim::citadel_orbital::CitadelModuleSpec,
        discovered: bool,
    ) {
        let p = to_vec3(spec.world_pos);
        let r = spec.hull_radius_m;
        let base_xf = Mat4::from_translation(p);
        let acc = spec.accent_rgb;
        let hull = if discovered {
            [0.44, 0.48, 0.54, 0.0]
        } else {
            [0.24, 0.28, 0.34, 0.0]
        };

        match spec.arch_style {
            ModuleArchStyle::ResidentialRing => {
                mb.push_frustum_z(
                    base_xf * Mat4::from_rotation_x(PI * 0.5),
                    -24.0,
                    r * 0.85,
                    24.0,
                    r * 0.80,
                    12,
                    hull,
                );
                // Vertical elevator shaft down to the lower shuttle pad!
                mb.push_box(
                    base_xf * Mat4::from_translation(Vec3::new(r * 0.68, -22.0, 0.0)),
                    Vec3::new(14.0, 26.0, 14.0),
                    [0.36, 0.42, 0.48, 0.0],
                );
            }
            ModuleArchStyle::EntertainmentHub => {
                // Iconic central domed hub + TSF HQ Shuttle Hangar wing
                mb.push_frustum_z(
                    base_xf * Mat4::from_rotation_x(PI * 0.5),
                    -28.0,
                    r * 0.92,
                    32.0,
                    r * 0.64,
                    14,
                    hull,
                );
                if let Some(hp) = spec.tsf_hangar_world_pos() {
                    let hxf = Mat4::from_translation(to_vec3(hp));
                    let bay_col = if self.orbital_state.tsf_hangar_unlocked {
                        [0.26, 0.68, 0.98, 0.0]
                    } else {
                        [0.32, 0.34, 0.38, 0.0]
                    };
                    mb.push_box(hxf, Vec3::new(34.0, 14.0, 28.0), bay_col);
                }
            }
            ModuleArchStyle::StarportDocking => {
                mb.push_box(base_xf, Vec3::new(r * 0.92, 22.0, 32.0), hull);
                mb.push_box(base_xf, Vec3::new(34.0, 24.0, r * 0.88), hull);
            }
            ModuleArchStyle::TradeConcourseYard => {
                mb.push_frustum_z(
                    base_xf * Mat4::from_rotation_x(PI * 0.5),
                    -18.0,
                    r * 0.90,
                    22.0,
                    r * 0.95,
                    10,
                    [0.48, 0.46, 0.42, 0.0],
                );
                add_fx.push_box(
                    base_xf * Mat4::from_translation(Vec3::new(0.0, 30.0, 0.0)),
                    Vec3::new(38.0, 5.0, 38.0),
                    [acc[0], acc[1], acc[2], 0.85],
                );
            }
            ModuleArchStyle::SalvageBlackMarket => {
                mb.push_box(base_xf, Vec3::new(r * 0.72, 28.0, r * 0.62), [0.30, 0.28, 0.30, 0.0]);
            }
            ModuleArchStyle::IthorianBioPod => {
                mb.push_frustum_z(
                    base_xf * Mat4::from_rotation_x(PI * 0.5),
                    -36.0,
                    r * 0.52,
                    24.0,
                    r * 0.82,
                    12,
                    [0.46, 0.56, 0.48, 0.0],
                );
            }
            ModuleArchStyle::TsfInterdictionSpire => {
                mb.push_frustum_z(
                    base_xf * Mat4::from_rotation_x(PI * 0.5),
                    -65.0,
                    r * 0.42,
                    75.0,
                    r * 0.22,
                    10,
                    [0.32, 0.40, 0.52, 0.0],
                );
            }
            ModuleArchStyle::CzerkaCargoVault => {
                mb.push_frustum_z(
                    base_xf * Mat4::from_rotation_x(PI * 0.5),
                    -32.0,
                    r * 0.84,
                    32.0,
                    r * 0.84,
                    6,
                    [0.48, 0.44, 0.38, 0.0],
                );
            }
        }

        // Docking-bay approach corridor rings (3 glowing hoops from entry gate into shuttle pad!)
        let is_cand = self.docking_candidate == Some(spec.id);
        let ring_col = if is_cand && self.speed_mps <= spec.docking.max_dock_speed_mps {
            [0.24, 1.0, 0.54, 0.96]
        } else if discovered {
            [acc[0], acc[1], acc[2], 0.72]
        } else {
            [0.52, 0.58, 0.68, 0.38]
        };
        let axis = to_vec3(spec.docking.approach_dir);
        for &frac in &[0.25f32, 0.60, 0.95] {
            let hp = to_vec3(spec.docking.sample(frac));
            self.emit_ring_hoop(add_fx, hp, axis, 22.0 + frac * 10.0, ring_col);
        }
    }

    fn emit_ring_hoop(
        &self,
        add_fx: &mut MeshBuilder,
        center: Vec3,
        normal: Vec3,
        radius: f32,
        col: [f32; 4],
    ) {
        let n = normal.normalize_or_zero();
        let ref_u = if n.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let t1 = ref_u.cross(n).normalize_or_zero();
        let t2 = n.cross(t1).normalize_or_zero();
        let segs = 12usize;
        let thick = 1.6;
        for i in 0..segs {
            let a0 = TAU * (i as f32) / (segs as f32);
            let a1 = TAU * ((i + 1) as f32) / (segs as f32);
            let p0 = center + (t1 * a0.cos() + t2 * a0.sin()) * radius;
            let p1 = center + (t1 * a1.cos() + t2 * a1.sin()) * radius;
            add_fx.push_quad(p0, p1, p1 + n * thick, p0 + n * thick, col);
        }
    }

    fn emit_traffic_lane_grid(&self, add_fx: &mut MeshBuilder, lane: &OrbitalTrafficLane) {
        let c = [
            lane.color_rgb[0] * 0.42,
            lane.color_rgb[1] * 0.42,
            lane.color_rgb[2] * 0.42,
            0.55,
        ];
        let segs = 28usize;
        for s in 0..segs {
            let t0 = s as f32 / segs as f32;
            let t1 = (s + 1) as f32 / segs as f32;
            if !lane.is_closed_loop && s + 1 == segs {
                continue;
            }
            let (p0, d0) = lane.sample(t0);
            let (p1, d1) = lane.sample(t1);
            let v0 = to_vec3(p0);
            let v1 = to_vec3(p1);
            let r0 = to_vec3(d0).cross(Vec3::Y).normalize_or_zero() * lane.half_width_m;
            let r1 = to_vec3(d1).cross(Vec3::Y).normalize_or_zero() * lane.half_width_m;
            // Left and right holographic skyway lane rail ribbons
            for side in [-1.0f32, 1.0] {
                let a = v0 + r0 * side;
                let b = v1 + r1 * side;
                add_fx.push_quad(a, b, b + Vec3::Y * 1.4, a + Vec3::Y * 1.4, c);
            }
        }
    }

    fn emit_player_vehicle_mesh(
        &self,
        mb: &mut MeshBuilder,
        add_fx: &mut MeshBuilder,
        xf: Mat4,
    ) {
        let spec = self.orbital_state.active_vehicle.spec();
        let m = &spec.mesh;
        let hull = [m.hull_rgb[0], m.hull_rgb[1], m.hull_rgb[2], 0.0];
        let trim = [m.trim_rgb[0], m.trim_rgb[1], m.trim_rgb[2], 0.0];
        let glass = [m.cockpit_tint_rgb[0], m.cockpit_tint_rgb[1], m.cockpit_tint_rgb[2], 0.0];
        let glow = m.engine_glow_rgb;

        match m.style {
            VehicleBodyStyle::CorellianMuscleRunabout => {
                // Iconic 3951 BBY Old Republic "Orbital Muscle Car":
                // Swept crimson-bronze prow, low aggressive fuselage, twin EXPOSED glowing ion-manifold cowls!
                mb.push_wedge(xf, 1.9, 0.85, -4.4, hull);
                mb.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.8)), Vec3::new(1.55, 0.62, 2.4), hull);
                mb.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 0.62, 0.4)), Vec3::new(0.92, 0.36, 1.45), glass);
                for sx in [-1.25f32, 1.25] {
                    // Exposed twin Corellian ion-manifold intake cowls flanking the nose & flank!
                    mb.push_frustum_z(
                        xf * Mat4::from_translation(Vec3::new(sx, 0.14, 0.0)),
                        -2.6,
                        0.42,
                        4.15,
                        0.58,
                        10,
                        trim,
                    );
                }
            }
            VehicleBodyStyle::TsfPatrolCutter => {
                mb.push_wedge(xf, 2.6, 1.05, -4.7, hull);
                mb.push_box(xf, Vec3::new(2.8, 0.42, 1.6), trim);
                mb.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 0.72, -0.4)), Vec3::new(1.05, 0.42, 1.6), glass);
                // Pulsing TSF law-enforcement dorsal strobe bar
                let strobe = if ((self.elapsed * 7.0) as i32) % 2 == 0 {
                    [0.24, 0.86, 1.0, 1.0]
                } else {
                    [1.0, 0.32, 0.24, 1.0]
                };
                add_fx.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 1.25, 0.3)), Vec3::new(0.95, 0.18, 0.22), strobe);
            }
            VehicleBodyStyle::ExchangeSmugglerSkiff => {
                mb.push_wedge(xf, 3.3, 0.72, -4.6, hull);
                mb.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 0.12, 1.2)), Vec3::new(3.1, 0.26, 1.1), trim);
                mb.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 0.56, -0.3)), Vec3::new(0.88, 0.32, 1.7), glass);
            }
            VehicleBodyStyle::IthorianCruiser => {
                for sx in [-1.65f32, 1.65] {
                    mb.push_frustum_z(
                        xf * Mat4::from_translation(Vec3::new(sx, 0.0, 0.0)),
                        -4.8,
                        0.68,
                        4.9,
                        0.92,
                        10,
                        hull,
                    );
                }
                mb.push_box(xf, Vec3::new(1.9, 0.65, 2.5), trim);
                mb.push_box(xf * Mat4::from_translation(Vec3::new(0.0, 0.85, -1.2)), Vec3::new(1.25, 0.45, 1.8), glass);
            }
            VehicleBodyStyle::UtilityShuttle | VehicleBodyStyle::MunicipalShuttle => {
                mb.push_box(xf, Vec3::new(m.wingspan_m * 0.38, m.height_m * 0.38, m.length_m * 0.44), hull);
                mb.push_box(
                    xf * Mat4::from_translation(Vec3::new(0.0, 0.4, -m.length_m * 0.36)),
                    Vec3::new(m.wingspan_m * 0.28, m.height_m * 0.24, 1.2),
                    glass,
                );
            }
        }

        // Afterburner exhaust plumes out every registered stern nozzle
        let plume_len = if self.boost_active { 6.2 } else { 2.4 + self.throttle * 2.2 };
        for noz in m.engine_nozzles {
            let nxf = xf * Mat4::from_translation(to_vec3(*noz));
            add_fx.push_cone_z(
                nxf,
                0.0,
                if self.boost_active { 0.54 } else { 0.36 },
                plume_len,
                8,
                [glow[0], glow[1], glow[2], 1.0],
            );
        }
    }

    // =============================================================================================
    // Hybrid Swoop Racing Speedometer + Live Citadel Orbital Grid Tactical Map HUD
    // =============================================================================================

    pub(crate) fn build_hud(&self, vp: Mat4) -> Hud2D {
        let mut hud = Hud2D::new(1280, 720);
        let project = |p: Vec3| -> Option<(f32, f32, bool)> {
            let clip = vp * p.extend(1.0);
            if clip.w <= 0.1 {
                return None;
            }
            let nx = clip.x / clip.w;
            let ny = clip.y / clip.w;
            let on = nx.abs() < 0.96 && ny.abs() < 0.96;
            Some(((nx * 0.5 + 0.5) * 1280.0, (0.5 - ny * 0.5) * 720.0, on))
        };

        let cyan = [0.24, 0.92, 1.0, 0.92];
        let gold = [0.98, 0.84, 0.30, 0.95];
        let emerald = [0.24, 1.0, 0.54, 0.95];
        let crimson = [1.0, 0.28, 0.24, 0.95];
        let violet = [0.76, 0.44, 1.0, 0.95];

        // Screen edge Swoop-style boost speed-lines & ECM / hit visors
        if self.boost_active {
            for i in 0..16 {
                let ang = (i as f32 / 16.0) * TAU + self.elapsed * 1.1;
                let r0 = 520.0;
                let r1 = 685.0;
                hud.line_px(
                    (640.0 + ang.cos() * r0, 360.0 + ang.sin() * (r0 * 0.62)),
                    (640.0 + ang.cos() * r1, 360.0 + ang.sin() * (r1 * 0.62)),
                    1.2,
                    [0.36, 0.94, 1.0, 0.42],
                );
            }
        }
        if self.ecm_active_timer > 0.0 {
            hud.rect_outline(0.0, 0.0, 1280.0, 720.0, 12.0, [0.54, 0.32, 1.0, 0.26]);
        }
        if self.shield_hit_flash > 0.05 {
            hud.rect_outline(0.0, 0.0, 1280.0, 720.0, 14.0, [1.0, 0.22, 0.18, self.shield_hit_flash * 0.34]);
        }

        // 1. Center Optical Flight Visor + Projected Module & Hostile 3D Beacons
        let fwd = self.forward();
        let (bx, by) = project(self.player_pos + fwd * 320.0)
            .filter(|&(_, _, ok)| ok)
            .map(|(x, y, _)| (x.clamp(120.0, 1160.0), y.clamp(80.0, 640.0)))
            .unwrap_or((640.0, 360.0));
        hud.arc_px(bx, by, 16.0, 16.0, 0.0, TAU, 16, 1.0, [0.24, 0.92, 0.86, 0.65]);
        hud.line_px((bx - 22.0, by), (bx - 8.0, by), 1.2, gold);
        hud.line_px((bx + 8.0, by), (bx + 22.0, by), 1.2, gold);
        hud.line_px((bx, by - 18.0), (bx, by - 8.0), 1.1, gold);

        for spec in &CITADEL_MODULES {
            let discovered = self.orbital_state.is_discovered(spec.id);
            let is_nav = self.nav_target == spec.id;
            if let Some((sx, sy, true)) = project(to_vec3(spec.world_pos)) {
                let dist_km = self.player_pos.distance(to_vec3(spec.world_pos)) / 1000.0;
                let col = if is_nav {
                    gold
                } else if discovered {
                    [spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 0.84]
                } else {
                    [0.64, 0.70, 0.78, 0.56]
                };
                hud.rect_outline(sx - 9.0, sy - 9.0, 18.0, 18.0, 1.2, col);
                let tag = if discovered {
                    format!("{} {:.1}KM", spec.short_label, dist_km)
                } else {
                    format!("??? {:.1}KM", dist_km)
                };
                hud.text_centered(sx, sy - 20.0, 1.05, col, &tag);
            }
        }

        for (hi, h) in self.hostiles.iter().enumerate() {
            if !h.alive {
                continue;
            }
            if let Some((hx, hy, true)) = project(h.pos) {
                let selected = self.selected_hostile == Some(hi);
                let col = if h.ion_disabled {
                    emerald
                } else if selected {
                    crimson
                } else {
                    gold
                };
                hud.rect_outline(hx - 13.0, hy - 13.0, 26.0, 26.0, if selected { 2.0 } else { 1.2 }, col);
                let lbl = if h.ion_disabled {
                    format!("{} [DISABLED]", h.callsign)
                } else {
                    format!("{} ION:{:02.0}%", h.callsign, h.ion_meter)
                };
                hud.text_centered(hx, hy - 24.0, 1.05, col, &lbl);
            }
        }

        // Docking Corridor Prompt Banner (shown only during active Free Roam when clamps can fire)
        if self.phase == CitadelFlightPhase::Active
            && self.mission == CitadelMissionKind::FreeRoamDiscovery
            && let Some(m) = self.docking_candidate
        {
            let spec = m.spec();
            let safe = self.speed_mps <= spec.docking.max_dock_speed_mps + 8.0;
            let pcol = if safe { emerald } else { gold };
            draw_citadel_panel(&mut hud, 380.0, 488.0, 520.0, 44.0, pcol);
            let txt = if safe {
                format!("[F / A] DOCK AT {} (CLAMPS READY)", spec.short_label)
            } else {
                format!(
                    "APPROACHING {} -- SLOW TO <{:.0} KM/H [H / D-PAD R] HOVER",
                    spec.short_label,
                    spec.docking.max_dock_speed_mps * 3.6
                )
            };
            hud.text_centered(640.0, 504.0, 1.4, pcol, &txt);
        }

        // 2. Top-Left Vessel, Weapon/Shield/ECM Pips & Mission Telemetry Panel
        draw_citadel_panel(&mut hud, 18.0, 16.0, 386.0, 142.0, cyan);
        let vspec = self.orbital_state.active_vehicle.spec();
        hud.text(32.0, 26.0, 1.35, gold, self.mission.title());
        let craft_lbl = if self.is_loaner_craft {
            format!("{} [LOANER]", vspec.name)
        } else {
            vspec.name.to_string()
        };
        hud.text(32.0, 44.0, 1.15, cyan, &craft_lbl);

        let hull_f = (self.hull / self.stats.max_hull.max(1.0)).clamp(0.0, 1.0);
        let shd_f = (self.shield / self.stats.max_shield.max(1.0)).clamp(0.0, 1.0);
        hud.text(32.0, 64.0, 1.05, [0.80, 0.92, 0.98, 1.0], "SHIELD");
        hud.rect(96.0, 66.0, 130.0, 9.0, [0.08, 0.12, 0.18, 0.92]);
        hud.rect(96.0, 66.0, 130.0 * shd_f, 9.0, cyan);
        hud.text(32.0, 80.0, 1.05, [0.80, 0.92, 0.98, 1.0], "HULL");
        hud.rect(96.0, 82.0, 130.0, 9.0, [0.08, 0.12, 0.18, 0.92]);
        hud.rect(96.0, 82.0, 130.0 * hull_f, 9.0, if hull_f < 0.35 { crimson } else { emerald });

        // Weapon / Ion / ECM readiness pips
        let ecm_txt = if self.ecm_active_timer > 0.0 {
            format!("ECM: ACTIVE {:.1}S", self.ecm_active_timer)
        } else if self.ecm_cooldown_timer > 0.0 {
            format!("ECM: CD {:.0}S", self.ecm_cooldown_timer)
        } else {
            "ECM [C]: READY".to_string()
        };
        hud.text(238.0, 64.0, 1.0, if self.ecm_active_timer > 0.0 { violet } else { cyan }, &ecm_txt);
        let ion_txt = if self.ion_fire_cd <= 0.0 { "ION [RMB]: READY" } else { "ION: CHARGING" };
        hud.text(238.0, 80.0, 1.0, if self.ion_fire_cd <= 0.0 { emerald } else { gold }, ion_txt);

        // Sensor Heat / Wanted bar + Citadel Prosperity readout
        let tier = self.orbital_state.prosperity_tier();
        let heat_f = (self.sensor_heat / 100.0).clamp(0.0, 1.0);
        hud.text(
            32.0,
            100.0,
            1.05,
            if self.sensor_heat > 65.0 { crimson } else { gold },
            &format!("SENSOR HEAT {:02.0}%", self.sensor_heat),
        );
        hud.rect(176.0, 102.0, 210.0, 10.0, [0.08, 0.12, 0.18, 0.92]);
        hud.rect(
            176.0,
            102.0,
            210.0 * heat_f,
            10.0,
            if heat_f > 0.70 { crimson } else { gold },
        );
        hud.text(
            32.0,
            122.0,
            1.05,
            [0.74, 0.92, 0.88, 1.0],
            &format!("CITADEL: {} ({}%)", tier.label(), self.orbital_state.prosperity),
        );

        // 3. Bottom-Left Live Citadel Orbital Grid Tactical Map
        let mx = 18.0;
        let my = 456.0;
        let mw = 266.0;
        let mh = 216.0;
        draw_citadel_panel(&mut hud, mx, my, mw, mh, cyan);
        hud.text(mx + 14.0, my + 8.0, 1.12, gold, "CITADEL ORBITAL GRID MAP");
        hud.text(mx + 14.0, my + 24.0, 0.92, cyan, self.radar_zoom.label());

        let inner_x = mx + 16.0;
        let inner_y = my + 40.0;
        let inner_w = mw - 32.0;
        let inner_h = mh - 56.0;
        let bounds = OrbitalMapBounds::STANDARD;
        let to_map = |wp: [f32; 3]| -> (f32, f32) {
            let (u, v) = bounds.project_xz(wp);
            (inner_x + u * inner_w, inner_y + v * inner_h)
        };

        // Gridded background hairlines
        for g in 1..4 {
            let gx = inner_x + inner_w * (g as f32 / 4.0);
            let gy = inner_y + inner_h * (g as f32 / 4.0);
            hud.line_px((gx, inner_y), (gx, inner_y + inner_h), 0.5, [0.18, 0.56, 0.72, 0.24]);
            hud.line_px((inner_x, gy), (inner_x + inner_w, gy), 0.5, [0.18, 0.56, 0.72, 0.24]);
        }

        // Public rapid-transit spine edges: 082 <-> 081 <-> 126
        let p082 = to_map(CitadelModuleId::Residential082.spec().world_pos);
        let p081 = to_map(CitadelModuleId::Entertainment081.spec().world_pos);
        let p126 = to_map(CitadelModuleId::Docking126.spec().world_pos);
        hud.line_px(p082, p081, 1.4, [0.24, 0.92, 1.0, 0.65]);
        hud.line_px(p081, p126, 1.4, [0.24, 0.92, 1.0, 0.65]);

        // Ambient living traffic blips
        for ag in &self.traffic {
            let tp = to_map(ag.pos.to_array());
            let ac = ag.role.accent_rgb();
            hud.rect(tp.0 - 1.5, tp.1 - 1.5, 3.0, 3.0, [ac[0], ac[1], ac[2], 0.72]);
        }

        // TSF sensor checkpoint sweep rings on map
        for cp in &self.checkpoints {
            let cp_pt = to_map(cp.pos.to_array());
            hud.arc_px(cp_pt.0, cp_pt.1, 14.0, 12.0, 0.0, TAU, 14, 0.85, [0.32, 0.72, 1.0, 0.48]);
        }

        // All 8 orbital module nodes
        let map_nodes = self.orbital_state.build_tactical_map(bounds);
        for node in map_nodes {
            let nx = inner_x + node.map_x * inner_w;
            let ny = inner_y + node.map_y * inner_h;
            let spec = node.id.spec();
            let col = if self.nav_target == node.id {
                gold
            } else if node.discovered {
                [spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 0.95]
            } else {
                [0.48, 0.54, 0.62, 0.55]
            };
            hud.rect(nx - 3.5, ny - 3.5, 7.0, 7.0, col);
            let lbl = if node.discovered { spec.short_label } else { "???" };
            hud.text(nx + 6.0, ny - 4.0, 0.85, col, lbl);
        }

        // Hostiles on tactical map
        for h in &self.hostiles {
            if !h.alive {
                continue;
            }
            let hp = to_map(h.pos.to_array());
            let col = if h.ion_disabled { emerald } else { crimson };
            hud.rect(hp.0 - 3.0, hp.1 - 3.0, 6.0, 6.0, col);
        }

        // Live player marker on tactical map
        let pp = to_map(self.player_pos.to_array());
        hud.rect(pp.0 - 4.5, pp.1 - 4.5, 9.0, 9.0, [1.0, 1.0, 1.0, 1.0]);
        hud.rect(pp.0 - 3.0, pp.1 - 3.0, 6.0, 6.0, emerald);

        // 4. Bottom-Right Swoop Racing-Style Speedometer + Boost Core Heat Cockpit Cluster!
        let sx = 904.0;
        let sy = 524.0;
        let sw = 358.0;
        let sh = 152.0;
        let border = if self.boost_overheated {
            crimson
        } else if self.boost_active {
            gold
        } else if self.hover_dock_assist {
            emerald
        } else {
            cyan
        };
        draw_citadel_panel(&mut hud, sx, sy, sw, sh, border);

        let spd_str = format!("{:03.0} KM/H", self.speed_kmh());
        hud.text(sx + 18.0, sy + 16.0, 3.3, if self.boost_active { gold } else { cyan }, &spd_str);
        let mps_str = format!("{:03.0} M/S | {}", self.speed_mps, if self.flight_assist { "FA:ON" } else { "FA:OFF" });
        hud.text(sx + 20.0, sy + 56.0, 1.2, [0.80, 0.90, 0.96, 1.0], &mps_str);

        if self.hover_dock_assist {
            hud.text(sx + 210.0, sy + 56.0, 1.2, emerald, "HOVER-DOCK ON");
        }

        // Throttle gauge bar
        hud.text(sx + 18.0, sy + 78.0, 1.05, [0.76, 0.88, 0.96, 1.0], "SUBLIGHT THROTTLE");
        hud.rect(sx + 18.0, sy + 94.0, 322.0, 12.0, [0.08, 0.11, 0.16, 0.95]);
        hud.rect(
            sx + 18.0,
            sy + 94.0,
            322.0 * self.throttle.clamp(0.0, 1.0),
            12.0,
            if self.boost_active { gold } else { cyan },
        );

        // Swoop Racing-style Afterburner Core Heat bar!
        hud.text(
            sx + 18.0,
            sy + 114.0,
            1.05,
            if self.boost_overheated { crimson } else { [0.76, 0.86, 0.94, 1.0] },
            if self.boost_overheated {
                "CORE OVERHEAT -- VENTING!"
            } else {
                "AFTERBURNER CORE HEAT [SHIFT]"
            },
        );
        hud.rect(sx + 18.0, sy + 130.0, 322.0, 12.0, [0.08, 0.11, 0.16, 0.95]);
        let bh_f = (self.boost_heat / 100.0).clamp(0.0, 1.0);
        let bh_col = if self.boost_overheated || bh_f > 0.80 {
            crimson
        } else if bh_f > 0.50 {
            gold
        } else {
            cyan
        };
        hud.rect(sx + 18.0, sy + 130.0, 322.0 * bh_f, 12.0, bh_col);

        // 5. Top-Center Dispatch / Radio Banner
        if let Some(ref b) = self.banner {
            let bcol = [b.rgb[0], b.rgb[1], b.rgb[2], 0.96];
            draw_citadel_panel(&mut hud, 424.0, 16.0, 620.0, 56.0, bcol);
            hud.text(440.0, 24.0, 1.15, bcol, b.speaker);
            hud.text(440.0, 44.0, 1.05, [0.92, 0.96, 1.0, 1.0], &b.text);
        }

        // 6. Centered Two-Press Abort Confirmation OR Post-Sortie Overlay
        if self.phase == CitadelFlightPhase::Active && self.abort_confirm_timer > 0.0 {
            draw_citadel_panel(&mut hud, 340.0, 308.0, 600.0, 86.0, gold);
            hud.text_centered(640.0, 324.0, 1.55, gold, "ABORT ORBITAL SORTIE?");
            hud.text_centered(
                640.0,
                356.0,
                1.2,
                [0.94, 0.96, 1.0, 1.0],
                &format!(
                    "PRESS [START] OR [ESC] AGAIN TO CONFIRM ({:.1}S)",
                    self.abort_confirm_timer
                ),
            );
        } else if self.phase != CitadelFlightPhase::Active {
            let (title, sub, col) = match self.phase {
                CitadelFlightPhase::Docked => {
                    let dst = self
                        .docked_destination
                        .map(|m| m.spec().short_label)
                        .unwrap_or("STATION");
                    (
                        "DOCKING CLAMPS LOCKED",
                        format!("ARRIVED AT {} -- PRESS [ENTER / A] TO DISEMBARK", dst),
                        emerald,
                    )
                }
                CitadelFlightPhase::MissionComplete => (
                    "ORBITAL SORTIE COMPLETE",
                    "OBJECTIVE CLEARED -- PRESS [ENTER / A] TO RETURN TO STATION".to_string(),
                    emerald,
                ),
                CitadelFlightPhase::MissionFailed => (
                    "ORBITAL SORTIE FAILED",
                    "RETURN VECTOR ENGAGED -- PRESS [ENTER / A] TO EXIT".to_string(),
                    crimson,
                ),
                CitadelFlightPhase::Active => unreachable!(),
            };
            draw_citadel_panel(&mut hud, 310.0, 304.0, 660.0, 92.0, col);
            hud.text_centered(640.0, 322.0, 1.65, col, title);
            hud.text_centered(640.0, 358.0, 1.18, [0.94, 0.96, 1.0, 1.0], &sub);
        }

        // Bottom Controls Strip
        hud.rect(294.0, 682.0, 968.0, 28.0, [0.01, 0.03, 0.06, 0.82]);
        hud.text(
            302.0,
            690.0,
            1.04,
            [0.82, 0.90, 0.96, 1.0],
            "WASD/QE 6-DOF | SHIFT BOOST | CTRL BRAKE | H/DPAD-R HOVER | F/A DOCK | LMB/RMB FIRE/ION | C ECM | ESC/STARTx2 ABORT",
        );

        hud
    }
}

// =================================================================================================
// Unit Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_sim::citadel_orbital::{CANON_MODULES_MASK, CitadelProsperityTier, VehicleUpgrades};

    fn personal_state(vehicle: OrbitalVehicleId, prosperity: u8) -> CitadelOrbitalState {
        CitadelOrbitalState {
            discovered_mask: CANON_MODULES_MASK | CitadelModuleId::OuterTrade074.bit(),
            active_vehicle: vehicle,
            owned_vehicles_mask: vehicle.owned_bit().unwrap_or(0),
            upgrades: VehicleUpgrades::default(),
            prosperity,
            tsf_hangar_unlocked: true,
            ..CitadelOrbitalState::default()
        }
    }

    #[test]
    fn public_transit_autopilot_transfers_082_to_126_via_entertainment_081() {
        let st = CitadelOrbitalState::default();
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::PublicTransitHop {
                from: CitadelModuleId::Residential082,
                to: CitadelModuleId::Docking126,
            },
            st,
            Some(CitadelModuleId::Residential082),
        );
        // Must have 3 waypoints: 082 -> 081 -> 126!
        assert_eq!(fl.transit_waypoints.len(), 3);
        let keys = HashSet::new();
        for _ in 0..1600 {
            if fl.phase != CitadelFlightPhase::Active {
                break;
            }
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(fl.phase, CitadelFlightPhase::Docked);
        assert_eq!(fl.docked_destination, Some(CitadelModuleId::Docking126));
    }

    #[test]
    fn six_dof_controls_pitch_roll_boost_heat_fa_off_and_hover_dock_assist() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            personal_state(OrbitalVehicleId::CorellianCx9, 50),
            Some(CitadelModuleId::Entertainment081),
        );
        let start_orient = fl.player_orient;
        let start_pos = fl.player_pos;

        // 1. Boost + pitch up + roll -> CX-9 accelerates above 800 km/h and builds boost core heat!
        let mut keys = HashSet::new();
        keys.insert(KeyCode::ShiftLeft);
        keys.insert(KeyCode::KeyS);
        keys.insert(KeyCode::KeyD);
        for _ in 0..90 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(fl.speed_kmh() > 780.0, "CX-9 boost must push >780 km/h, got {:.1}", fl.speed_kmh());
        assert!(fl.boost_heat > 40.0, "Sustained afterburner must heat core");
        assert!(fl.player_orient.angle_between(start_orient) > 0.25);
        assert!(fl.player_pos.distance(start_pos) > 250.0);

        // 2. Toggle Flight Assist OFF ([Z]) -> preserves inertial momentum even when releasing keys!
        keys.clear();
        keys.insert(KeyCode::KeyZ);
        fl.step(1.0 / 30.0, &keys, false, false);
        assert!(!fl.flight_assist);
        let coast_spd = fl.speed_mps;
        keys.clear();
        for _ in 0..30 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(
            (fl.speed_mps - coast_spd).abs() < 2.0,
            "FA OFF must preserve Newtonian inertial velocity"
        );

        // 3. Toggle Hover-Dock Assist ([H]) + Brake -> smoothly drops speed below docking clamp limit!
        keys.insert(KeyCode::KeyH);
        fl.step(1.0 / 30.0, &keys, false, false);
        assert!(fl.hover_dock_assist && fl.flight_assist);
        keys.clear();
        keys.insert(KeyCode::ControlLeft);
        for _ in 0..90 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(fl.speed_mps < 25.0, "Hover-Dock + Brake must bring craft to safe docking speed");
    }

    #[test]
    fn swoop_style_boost_overheats_at_100_and_cools_back_to_ready() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            personal_state(OrbitalVehicleId::CorellianCx9, 50),
            Some(CitadelModuleId::Entertainment081),
        );
        let mut keys = HashSet::new();
        keys.insert(KeyCode::ShiftLeft);
        for _ in 0..140 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(fl.boost_overheated, "Sustained boost past thermal cap must trigger overheat");
        assert!(!fl.boost_active, "Overheated core must cut afterburner until vented");

        keys.clear();
        for _ in 0..120 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(!fl.boost_overheated, "Cooling off boost must clear overheat latch");
        assert!(fl.boost_heat < 42.0);
    }

    #[test]
    fn gridded_traffic_density_scales_with_prosperity_and_avoids_player() {
        let fl_low = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            personal_state(OrbitalVehicleId::CzerkaTs40, 15),
            None,
        );
        let mut fl_high = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            personal_state(OrbitalVehicleId::CzerkaTs40, 92),
            None,
        );
        assert_eq!(
            fl_low.traffic.len(),
            CitadelProsperityTier::AusterityReconstruction.traffic_density_count()
        );
        assert_eq!(
            fl_high.traffic.len(),
            CitadelProsperityTier::GalacticTradeHub.traffic_density_count()
        );
        assert!(fl_high.traffic.len() > fl_low.traffic.len() * 3);

        // Park player directly in front of traffic agent 0 -> agent triggers collision avoidance yield!
        let ag_fwd = (fl_high.traffic[0].orient * Vec3::NEG_Z).normalize();
        fl_high.player_pos = fl_high.traffic[0].pos + ag_fwd * 38.0;
        fl_high.player_vel = Vec3::ZERO;
        fl_high.speed_mps = 0.0;
        let keys = HashSet::new();
        for _ in 0..10 {
            fl_high.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(
            fl_high.traffic[0].avoiding_player || fl_high.traffic[0].yield_offset_m.abs() > 0.5,
            "Traffic craft must yield laterally around obstacle in its gridded lane"
        );
    }

    #[test]
    fn free_roam_discovers_outer_module_and_docks_cleanly() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            personal_state(OrbitalVehicleId::IthorianVerdant7, 45),
            Some(CitadelModuleId::Entertainment081),
        );
        assert!(!fl.orbital_state.is_discovered(CitadelModuleId::IthorianRelay118));

        // Fly into Module 118's docking entry gate at safe hover-dock speed
        let spec_118 = CitadelModuleId::IthorianRelay118.spec();
        fl.player_pos = to_vec3(spec_118.docking.entry_gate_pos());
        fl.player_vel = Vec3::ZERO;
        fl.speed_mps = 12.0;

        let mut keys = HashSet::new();
        fl.step(1.0 / 30.0, &keys, false, false);
        assert!(fl.orbital_state.is_discovered(CitadelModuleId::IthorianRelay118));
        assert_eq!(fl.docking_candidate, Some(CitadelModuleId::IthorianRelay118));

        // Tapping [E] (roll/yaw alignment) must NOT prematurely snap the craft docked!
        keys.insert(KeyCode::KeyE);
        fl.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(fl.phase, CitadelFlightPhase::Active);
        assert_eq!(fl.docked_destination, None);

        // Press [F] to engage docking clamps cleanly!
        keys.clear();
        keys.insert(KeyCode::KeyF);
        fl.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(fl.phase, CitadelFlightPhase::Docked);
        assert_eq!(fl.docked_destination, Some(CitadelModuleId::IthorianRelay118));
    }

    #[test]
    fn tsf_interdiction_patrol_ion_disables_all_three_runners_for_victory() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::TsfInterdictionPatrol,
            personal_state(OrbitalVehicleId::TsfAegisIv, 40),
            Some(CitadelModuleId::Entertainment081),
        );
        assert_eq!(fl.hostiles.len(), 3);
        for i in 0..3 {
            fl.damage_hostile(i, 0.0, 120.0);
        }
        fl.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert_eq!(fl.runners_disabled, 3);
        assert_eq!(fl.runners_destroyed, 0);
        assert_eq!(fl.phase, CitadelFlightPhase::MissionComplete);
        let res = fl.build_mission_result();
        assert!(res.succeeded && res.runners_disabled == 3);
    }

    #[test]
    fn exchange_contraband_run_ecm_masks_sensor_heat_and_clears_nav_rings() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::ExchangeContrabandRun,
            personal_state(OrbitalVehicleId::ExchangeViperK, 55),
            Some(CitadelModuleId::UndercitySalvage099),
        );
        let cp_pos = fl.checkpoints[0].pos;
        fl.player_pos = cp_pos;
        fl.player_vel = Vec3::ZERO;

        // Without ECM inside TSF checkpoint, sensor heat builds rapidly
        for _ in 0..30 {
            fl.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        let heat_unmasked = fl.sensor_heat;
        assert!(heat_unmasked > 10.0, "Checkpoint sweep must raise sensor heat");

        // Trigger ECM [C] -> immediately drops heat & suppresses sweep accumulation!
        assert!(fl.trigger_ecm());
        let heat_after_ecm = fl.sensor_heat;
        for _ in 0..30 {
            fl.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert!(
            fl.sensor_heat - heat_after_ecm < 3.0,
            "Active Viper-K ECM baffle must suppress TSF checkpoint sensor lock"
        );

        // Fly through all 3 smuggle nav rings -> mission succeeds cleanly!
        for i in 0..fl.smuggle_waypoints.len() {
            fl.player_pos = fl.smuggle_waypoints[i].pos;
            fl.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert_eq!(fl.phase, CitadelFlightPhase::MissionComplete);
        assert_eq!(fl.docked_destination, Some(CitadelModuleId::Docking126));
    }

    #[test]
    fn trade_hub_escort_completes_when_freighter_reaches_module_074_and_renders_scene_hud() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::TradeHubEscort,
            personal_state(OrbitalVehicleId::CorellianCx9, 62),
            Some(CitadelModuleId::Docking126),
        );
        assert!(fl.convoy.is_some());
        assert_eq!(fl.hostiles.len(), 3);

        // Verify 3D procedural scene + Swoop/Tactical Map HUD generate clean non-empty geometry!
        let (uniforms, solid, add_fx, hud_v, dims) = fl.build_scene(16.0 / 9.0);
        assert_eq!(dims, (1280, 720));
        assert!(uniforms.cam_pos[0].is_finite());
        assert!(solid.len() > 200, "Must emit 3D modules, traffic, convoy, and player vehicle");
        assert!(add_fx.len() > 200, "Must emit gridded lane guides, docking rings, and plumes");
        assert!(hud_v.len() > 200, "Must emit Swoop speedometer, tactical grid map, and visor HUD");

        // Neutralize raiders & let convoy complete transit to Module 074
        for i in 0..3 {
            fl.damage_hostile(i, 500.0, 0.0);
        }
        for _ in 0..1200 {
            if fl.phase != CitadelFlightPhase::Active {
                break;
            }
            fl.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert_eq!(fl.phase, CitadelFlightPhase::MissionComplete);
        assert_eq!(fl.docked_destination, Some(CitadelModuleId::OuterTrade074));
    }

    #[test]
    fn unowned_tsf_patrol_loans_aegis_and_forbids_frame1_instant_win_exploit() {
        // Fresh pilot with ZERO personal craft (`PublicRapidTransit` active, `owned_vehicles_mask == 0`).
        let unowned = CitadelOrbitalState {
            tsf_hangar_unlocked: true,
            ..CitadelOrbitalState::default()
        };
        assert_eq!(unowned.active_vehicle, OrbitalVehicleId::PublicRapidTransit);

        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::TsfInterdictionPatrol,
            unowned,
            Some(CitadelModuleId::Entertainment081),
        );
        assert_eq!(fl.orbital_state.active_vehicle, OrbitalVehicleId::TsfAegisIv);
        assert!(fl.is_loaner_craft);
        assert_eq!(fl.hostiles.len(), 3);

        // Stepping Frame 1 (and 30+ frames) must NEVER auto-dock or win!
        let keys = HashSet::new();
        for _ in 0..30 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(fl.phase, CitadelFlightPhase::Active);
        assert_eq!(fl.docked_destination, None);

        // Aborting on Frame 1 / mid-patrol must yield `succeeded == false` and `docked_module == None`.
        let aborted = fl.build_mission_result();
        assert!(!aborted.succeeded);
        assert_eq!(aborted.docked_module, None);
        assert_eq!(aborted.runners_disabled, 0);
        assert_eq!(aborted.runners_destroyed, 0);

        // Unowned Module 074 Yard Test Flight loans `CzerkaTs40`, stays 6-DoF Active, and can dock back at 074.
        let mut test_fl = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            CitadelOrbitalState::default(),
            Some(CitadelModuleId::OuterTrade074),
        );
        assert_eq!(test_fl.orbital_state.active_vehicle, OrbitalVehicleId::CzerkaTs40);
        assert!(test_fl.is_loaner_craft);
        test_fl.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(test_fl.phase, CitadelFlightPhase::Active);
        test_fl.player_pos = to_vec3(CitadelModuleId::OuterTrade074.spec().docking.entry_gate_pos());
        test_fl.player_vel = Vec3::ZERO;
        test_fl.speed_mps = 10.0;
        test_fl.request_pad_dock();
        test_fl.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(test_fl.phase, CitadelFlightPhase::Docked);
        assert_eq!(test_fl.docked_destination, Some(CitadelModuleId::OuterTrade074));
    }

    #[test]
    fn invalid_public_transit_route_fails_instead_of_frame1_docking() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::PublicTransitHop {
                from: CitadelModuleId::Entertainment081,
                to: CitadelModuleId::OuterTrade074,
            },
            CitadelOrbitalState::default(),
            Some(CitadelModuleId::Entertainment081),
        );
        assert!(fl.transit_waypoints.is_empty());
        fl.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert_eq!(fl.phase, CitadelFlightPhase::MissionFailed);
        assert_eq!(fl.docked_destination, None);
        let res = fl.build_mission_result();
        assert!(!res.succeeded);
        assert_eq!(res.docked_module, None);
    }

    #[test]
    fn gamepad_dock_hover_and_two_press_abort_confirmation_gate_work_cleanly() {
        let mut fl = CitadelFlightState::new(
            CitadelMissionKind::FreeRoamDiscovery,
            personal_state(OrbitalVehicleId::CorellianCx9, 60),
            Some(CitadelModuleId::Entertainment081),
        );
        let keys = HashSet::new();

        // 1. Two-press abort safety gate: 1st press arms 2.5s timer without aborting.
        assert!(!fl.request_abort_or_confirm());
        assert!(fl.abort_confirm_timer > 2.0);
        assert_eq!(fl.phase, CitadelFlightPhase::Active);

        // Letting 2.6 s elapse expires the confirmation window cleanly!
        for _ in 0..80 {
            fl.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(fl.abort_confirm_timer, 0.0);
        assert!(!fl.request_abort_or_confirm(), "Expired window must re-arm rather than abort");
        assert!(fl.request_abort_or_confirm(), "Second press within 2.5 s must confirm abort");

        // 2. Gamepad hover toggle + gamepad dock pulse docks cleanly inside Module 126 corridor!
        assert!(!fl.hover_dock_assist);
        fl.toggle_hover_dock_assist();
        fl.step(1.0 / 30.0, &keys, false, false);
        assert!(fl.hover_dock_assist);

        fl.player_pos = to_vec3(CitadelModuleId::Docking126.spec().docking.entry_gate_pos());
        fl.player_vel = Vec3::ZERO;
        fl.speed_mps = 10.0;
        fl.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(fl.docking_candidate, Some(CitadelModuleId::Docking126));

        fl.request_pad_dock();
        fl.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(fl.phase, CitadelFlightPhase::Docked);
        assert_eq!(fl.docked_destination, Some(CitadelModuleId::Docking126));
        assert!(fl.build_mission_result().succeeded);
    }
}
