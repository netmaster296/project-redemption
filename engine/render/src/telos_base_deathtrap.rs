//! Telos Underground Military Base (`232tel`) -- HK-50 Style Automated Deathtrap Facility.
//!
//! Transforms the subterranean Republic/Czerka-contested military installation in `232tel` into a
//! clinical, lethal automated security killbox without spoiling any late-game story revelations:
//!
//! 1. **Poison Gas Vents (All 8 Authentic `232tel` Clusters / 36 `G_T_TRAP012` Nozzles):**
//!    - Drives unmistakable billowing toxic chartreuse-green and yellow-amber gas plumes in 3D
//!      (`Scene` pooled `Blend::Normal` billboards with procedural multi-octave soft fBM puff
//!      textures), pulsing industrial hazard warning point lights, spatial 3D hissing vent audio
//!      (`amb_steam_01..03`, `pl_steamburst`, `cb_gr_poison`), and lethal periodic gas damage +
//!      lingering Poisoned DoT ticking inside active gas chambers.
//!    - Escalates gas density and lethality when any of the 3 interlocking airlock chambers
//!      (`TelosDoor3A1/A2`, `TelosDoor3B1/B2`, `TelosDoor3C1/C2`) seals shut around the party.
//!    - Strictly respects authentic KOTOR II immunity rules (droids and poison-immune party members
//!      take zero gas damage) AND the vanilla `Security` terminal (`pnltel002` / `a_destroy_traps` /
//!      `LocalBoolean(30)`): shutting off/venting the gas smoothly purges the plumes, extinguishes
//!      the hazard strobes, plays a pressure-vent hiss, and halts all gas damage cleanly.
//!
//! 2. **Generator Power-Up (`232TEL_Reactor`) -> Coordinated Droid & Turret Awakening:**
//!    - Detects the exact transition when the base power generator comes online (`232TEL_Reactor`
//!      `0 -> 1` via `Reactor` terminal `pnltel001` / `a_ptel_reactor.ncs`).
//!    - Executes a dramatic 5.5-second multi-stage power-surge sequence: reactor ignition rumble +
//!      screen shake (`as_reactor_on`), flickering brownout-to-combat facility lighting across all
//!      `232tel` room lights, facility-wide klaxon/alarm sirens (`cs_warnsiren`, `amb_alarm_01`),
//!      mechanical servo boot-up cues (`cs_droidactive`), and coordinated activation commands for
//!      ALL surviving dormant security droids (`g_drd_inact`, `TDROID`, `TDROID2`, `DrdTank`) and
//!      automated turrets (`TurretI`, `TurretA1..4` unless disabled via `TermSA`).
//!    - Strictly respects player sabotage (`TermB1` `a_drd_boom` overloading `g_drd_inact` and
//!      `TermSA` deactivating `TurretA1..4`) -- never resurrects dead or disabled defenses.
//!
//! 3. **Relentless Automated Turret & Droid Crossfire Support:**
//!    - Coordinates active turrets and defense droids into staggered sector fireteams so they lay
//!      down relentless overlapping suppressing bursts rather than clumping in synchronized vanilla
//!      pauses, flagging Crossfire locks when firing arcs span `>= 60 deg` around a target.
//!    - Renders unmistakable 3D additive crimson laser targeting beams (`sweep -> pulsing lock`
//!      with crisp `"cs_grenbeep"` lock chirp) and live 3D red/ion blaster bolts in `Scene`, plus
//!      eerie electrical salvage-aftermath sparks around fallen Czerka salvage teams.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::rc::Rc;

use glam::{Mat4, Quat, Vec2, Vec3};
use tsl_formats::mdl::{Game, Model, NODE_HEADER, Node, Part};

use crate::anim::Pose;
use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::resources::LoadedTexture;
use crate::room_gob::GobInfo;
use crate::scene::{Blend, CreatureTrauma, DrawItem, Geometry, Instance, Light, Material, Scene};
use crate::sound_calls::{self, Call};
use crate::vfx::{On, Request as VfxRequest};

// --- Verified `232tel` Module Constants & Audio/VFX ResRefs --------------------------------------

/// Module identifier (lowercase) for the Telos Underground Military Base.
pub const MODULE_TELOS_MILITARY_BASE: &str = "232tel";
/// Retail KOTOR II global flipped `0 -> 1` by `Reactor` (`pnltel001`) -> `a_ptel_reactor.ncs`.
pub const GLOBAL_232_REACTOR: &str = "232TEL_Reactor";
/// Retail KOTOR II global toggled by `TurretsA` / `TermSA` (`k_ptel_sectrta` / `k_ptel_sectrma`).
pub const GLOBAL_232_TURRETS_A: &str = "232TEL_TurretsA";
/// Retail `Security` terminal (`pnltel002`) local boolean set by `security.dlg` when purging gas.
pub const LOCAL_SECURITY_GAS_OFF: u32 = 30;
/// Retail poison gas floor vent trigger tag destroyed by `a_destroy_traps.ncs`.
pub const TAG_GAS_VENT_TRAP: &str = "G_T_TRAP012";

/// Standard military decking floor elevation in `232tel` (`surfacemat 10 Metal`).
pub const BASE_DECK_Z: f32 = 6.88;

/// Verified retail `visualeffects.2da` IDs.
const VFX_POISON_IMPACT: u16 = 1049;
const VFX_POISON_BURST: u16 = 3006;
const VFX_SPARKS_LARGE: u16 = 4003;
const VFX_SPARKS_BLASTER: u16 = 4033;

/// Verified retail `sounds.bif` WAV resrefs.
const SFX_REACTOR_ON: &str = "as_reactor_on";
const SFX_WARN_SIREN: &str = "cs_warnsiren";
const SFX_ALARM_01: &str = "amb_alarm_01";
const SFX_ALARM_02: &str = "amb_alarm_02";
const SFX_DROID_ACTIVE: &str = "cs_droidactive";
const SFX_STEAM_BURST: &str = "pl_steamburst";
const SFX_STEAM_HISS: [&str; 3] = ["amb_steam_01", "amb_steam_02", "amb_steam_03"];
const SFX_POISON_BURST: &str = "cb_gr_poison";
const SFX_TARGET_LOCK_BEEP: &str = "cs_grenbeep";
const SFX_TURRET_HEAVY: &str = "cb_sh_hvybl1";
const SFX_TURRET_MED: &str = "cb_sh_medbl1";
const SFX_TURRET_LIGHT: &str = "cb_sh_blast1";
const SFX_CONDUIT_SPARK: &str = "cs_conduitexpl";

/// Pooled 3D VFX capacity caps (bounded memory & zero frame spikes).
pub const GAS_PLUME_POOL_SIZE: usize = 72;
pub const TARGET_LASER_POOL_SIZE: usize = 16;
pub const CROSSFIRE_BOLT_POOL_SIZE: usize = 24;

/// Periodic damage cadence (seconds) while standing inside an active toxic gas chamber.
pub const GAS_DAMAGE_TICK_S: f32 = 1.5;
/// Base poison gas damage per tick in an unsealed chamber.
pub const GAS_BASE_TICK_DAMAGE: i32 = 8;
/// Escalated poison gas damage per tick when interlocking airlock doors seal the chamber.
pub const GAS_SEALED_TICK_DAMAGE: i32 = 14;
/// Lingering Poisoned status duration (seconds) refreshed on gas exposure.
pub const GAS_POISON_DOT_DURATION_S: f32 = 6.0;
/// Lingering Poisoned DoT tick interval (seconds) and damage per tick.
pub const GAS_POISON_DOT_TICK_S: f32 = 2.0;
pub const GAS_POISON_DOT_DAMAGE: i32 = 4;
/// Smooth purge fade duration (seconds) once `Security` terminal disables the gas vents.
pub const GAS_PURGE_DURATION_S: f32 = 1.8;

/// Duration (seconds) of the facility-wide Generator Power-Up surge & awakening sequence.
pub const POWER_SURGE_DURATION_S: f32 = 5.5;
/// Angular separation threshold (degrees) between two firing units to establish Crossfire.
pub const CROSSFIRE_MIN_ANGLE_DEG: f32 = 60.0;

// --- Authentic `232tel` Gas Vent Chambers & Salvage Aftermath Coordinates ------------------------

/// Semantic identifier for each of the 8 verified poison gas vent sectors in `232tel.git`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GasChamberId {
    EntryVestibule,
    EntryTurretKillbox,
    AirlockChamberA,
    WorkbenchTurretRoom,
    BayControlApproach,
    AirlockChamberB,
    ReactorTurretCorridor,
    AirlockChamberC,
}

/// Static specification of one `232tel` gas vent chamber extracted from `232tel.git` `G_T_TRAP012`.
#[derive(Clone, Copy, Debug)]
pub struct GasChamberSpec {
    pub id: GasChamberId,
    pub label: &'static str,
    pub center: [f32; 3],
    pub half_extents: [f32; 2],
    /// Optional interlocking airlock door tags enclosing this chamber.
    pub airlock_doors: Option<(&'static str, &'static str)>,
    /// Exact floor vent nozzle coordinates (`G_T_TRAP012` trigger origins from `232tel.git`).
    pub nozzles: &'static [[f32; 3]],
}

const NOZZLES_ENTRY_VESTIBULE: &[[f32; 3]] = &[
    [-5.97, 0.44, 6.88],
    [-3.97, 0.32, 6.88],
    [-5.90, -1.79, 6.88],
    [-3.82, -1.63, 6.88],
];

const NOZZLES_ENTRY_TURRET_KILLBOX: &[[f32; 3]] = &[
    [-6.87, 17.44, 6.88],
    [-2.92, 17.32, 6.88],
    [-6.92, 22.12, 6.88],
    [-2.97, 22.07, 6.88],
    [-6.88, 26.64, 6.88],
    [-2.94, 26.58, 6.88],
    [-6.97, 32.68, 6.88],
    [-3.02, 32.77, 6.88],
    [-6.96, 37.30, 6.88],
    [-3.01, 37.25, 6.88],
    [-6.95, 41.83, 6.88],
    [-3.00, 41.85, 6.88],
];

const NOZZLES_AIRLOCK_A: &[[f32; 3]] = &[
    [-5.94, 78.07, 6.88],
    [-3.78, 78.13, 6.88],
    [-5.95, 82.81, 6.88],
    [-3.80, 82.88, 6.88],
];

const NOZZLES_WORKBENCH_ROOM: &[[f32; 3]] = &[
    [36.59, 95.46, 6.88],
    [36.59, 98.57, 6.88],
];

const NOZZLES_BAY_APPROACH: &[[f32; 3]] = &[
    [66.75, 121.51, 6.88],
    [70.35, 121.40, 6.88],
    [66.84, 124.46, 6.88],
    [70.44, 124.36, 6.88],
];

const NOZZLES_AIRLOCK_B: &[[f32; 3]] = &[
    [67.43, 177.64, 6.88],
    [69.58, 177.71, 6.88],
    [67.43, 182.51, 6.88],
    [69.58, 182.58, 6.88],
];

const NOZZLES_REACTOR_CORRIDOR: &[[f32; 3]] = &[
    [-74.41, 136.42, 6.88],
    [-71.00, 136.50, 6.88],
];

const NOZZLES_AIRLOCK_C: &[[f32; 3]] = &[
    [-73.71, 179.82, 6.88],
    [-71.56, 179.89, 6.88],
    [-73.77, 183.60, 6.88],
    [-71.62, 183.67, 6.88],
];

/// All 8 authentic `232tel` poison gas chambers (total: 36 exact `G_T_TRAP012` vents).
pub const GAS_CHAMBERS: &[GasChamberSpec] = &[
    GasChamberSpec {
        id: GasChamberId::EntryVestibule,
        label: "Entry Airlock Vestibule",
        center: [-4.90, -0.70, BASE_DECK_Z],
        half_extents: [3.2, 3.0],
        airlock_doors: None,
        nozzles: NOZZLES_ENTRY_VESTIBULE,
    },
    GasChamberSpec {
        id: GasChamberId::EntryTurretKillbox,
        label: "Entry Security Killbox",
        center: [-4.95, 29.60, BASE_DECK_Z],
        half_extents: [4.6, 14.5],
        airlock_doors: None,
        nozzles: NOZZLES_ENTRY_TURRET_KILLBOX,
    },
    GasChamberSpec {
        id: GasChamberId::AirlockChamberA,
        label: "Sector A Decontamination Airlock",
        center: [-4.90, 80.50, BASE_DECK_Z],
        half_extents: [3.4, 5.2],
        airlock_doors: Some(("TelosDoor3A1", "TelosDoor3A2")),
        nozzles: NOZZLES_AIRLOCK_A,
    },
    GasChamberSpec {
        id: GasChamberId::WorkbenchTurretRoom,
        label: "Maintenance Turret Bay",
        center: [36.60, 97.05, BASE_DECK_Z],
        half_extents: [3.2, 4.2],
        airlock_doors: None,
        nozzles: NOZZLES_WORKBENCH_ROOM,
    },
    GasChamberSpec {
        id: GasChamberId::BayControlApproach,
        label: "Hangar Control Corridor",
        center: [68.55, 122.95, BASE_DECK_Z],
        half_extents: [4.0, 3.8],
        airlock_doors: None,
        nozzles: NOZZLES_BAY_APPROACH,
    },
    GasChamberSpec {
        id: GasChamberId::AirlockChamberB,
        label: "Sector B Salvage Airlock",
        center: [68.50, 180.05, BASE_DECK_Z],
        half_extents: [3.4, 5.2],
        airlock_doors: Some(("TelosDoor3B1", "TelosDoor3B2")),
        nozzles: NOZZLES_AIRLOCK_B,
    },
    GasChamberSpec {
        id: GasChamberId::ReactorTurretCorridor,
        label: "Reactor Defense Corridor",
        center: [-72.70, 136.45, BASE_DECK_Z],
        half_extents: [4.2, 3.4],
        airlock_doors: None,
        nozzles: NOZZLES_REACTOR_CORRIDOR,
    },
    GasChamberSpec {
        id: GasChamberId::AirlockChamberC,
        label: "Sector C Containment Airlock",
        center: [-72.70, 181.75, BASE_DECK_Z],
        half_extents: [3.4, 4.6],
        airlock_doors: Some(("TelosDoor3C1", "TelosDoor3C2")),
        nozzles: NOZZLES_AIRLOCK_C,
    },
];

/// Salvage-aftermath electrical hazard & fallen Czerka casualty spark sites in `232tel.git`.
pub const SALVAGE_AFTERMATH_SPARK_SITES: &[[f32; 3]] = &[
    [-2.54, 36.78, 7.20],   // Fallen Czerka scout in Entry Turret Hall
    [-5.56, 96.16, 7.20],   // Fallen Czerka salvage crew beyond Airlock A
    [75.43, 61.29, 7.25],   // Shorted droid wreckage in Tank Alcove (`plc_brokndrd`)
    [83.35, 163.10, 7.20],  // Fallen Czerka team in East Salvage sector
    [88.35, 195.66, 7.35],  // Booby-trapped sparking conduit (`plc_esparklg` / `CenterCylinder`)
    [-50.00, 167.03, 7.20], // Fallen salvage remains near West corridor
];

// --- Public Frame Input & Output Contracts (Clean 5-10 Line Integrator Surface) ------------------

/// Live state of an interlocking airlock door in `232tel`.
#[derive(Clone, Debug)]
pub struct AirlockDoorInput {
    pub tag: String,
    pub is_closed: bool,
}

/// Live party member snapshot (player + companions) evaluated against gas vents and crossfire.
#[derive(Clone, Debug)]
pub struct PartyMemberInput {
    pub sim_id: u32,
    pub pos: Vec3,
    pub is_droid: bool,
    pub is_alive: bool,
    pub poison_immune: bool,
    pub is_deflecting: bool,
    pub hp: i32,
    pub max_hp: i32,
}

/// Live security droid or automated turret entity snapshot in `232tel`.
#[derive(Clone, Debug)]
pub struct BaseDefenseUnitInput {
    pub sim_id: u32,
    pub scene_inst: Option<usize>,
    pub tag: String,
    pub resref: String,
    pub pos: Vec3,
    pub facing: f32,
    pub is_turret: bool,
    pub is_ion_weapon: bool,
    pub is_hostile: bool,
    pub is_alive: bool,
    /// True when currently dormant/offline (`FactionID != HOSTILE`, awaiting generator power-up).
    pub is_dormant: bool,
    /// True for `DrdTank` (handled in detail by `telos_tank_boss.rs`, woken cleanly on power-up).
    pub is_tank_droid: bool,
}

/// Complete per-frame read-only snapshot fed into `TelosBaseDeathtrapState::update`.
#[derive(Clone, Debug, Default)]
pub struct BaseDeathtrapContext {
    pub module_name: String,
    /// Authentic `232TEL_Reactor != 0` state from `tsl-sim`.
    pub reactor_online: bool,
    /// Authentic `232TEL_TurretsA != 0` state from `tsl-sim`.
    pub turrets_a_active: bool,
    /// True once `Security` terminal (`pnltel002`) has disabled the gas vents (`LocalBoolean(30)`
    /// or `a_destroy_traps.ncs` cleared all `G_T_TRAP012` triggers).
    pub security_gas_disabled: bool,
    /// Optional explicit positions of still-living `G_T_TRAP012` triggers in `tsl-sim`.
    /// When `Some`, a chamber stays active iff at least one trap exists inside its bounds.
    /// When `None`, all 8 chambers stay active whenever `!security_gas_disabled`.
    pub live_gas_trap_positions: Option<Vec<Vec3>>,
    pub airlock_doors: Vec<AirlockDoorInput>,
    pub party_members: Vec<PartyMemberInput>,
    pub defenses: Vec<BaseDefenseUnitInput>,
    pub camera_pos: Vec3,
}

/// Discrete gameplay actions emitted by `TelosBaseDeathtrapState::update` for `PlaySim` /
/// `RedeemedPlaytest` to execute authoritatively in `tsl-sim` (zero circular crate coupling!).
#[derive(Clone, Debug, PartialEq)]
pub enum BaseDeathtrapAction {
    /// Applies real poison gas damage (and refreshes Poisoned DoT) to a living non-droid target.
    ApplyPoisonGasDamage {
        target_sim_id: u32,
        damage: i32,
        poison_duration_s: f32,
        chamber: GasChamberId,
        sealed_airlock: bool,
    },
    /// Applies a lingering Poisoned DoT tick after exposure to toxic vent gas.
    ApplyPoisonDotTick {
        target_sim_id: u32,
        damage: i32,
        remaining_s: f32,
    },
    /// Flips a surviving dormant security droid or automated turret `HOSTILE` during Generator
    /// Power-Up awakening and optionally gives it a rally waypoint (e.g. `WP_tdroid2_07`).
    ActivateDefenseUnit {
        sim_id: u32,
        tag: String,
        is_turret: bool,
        rally_point: Option<Vec3>,
    },
    /// Requests that a reactor-powered security bulkhead door unlock/open (`TelosDoor3T` / `TelosDoor3U`).
    UnlockSecurityDoor {
        door_tag: &'static str,
    },
    /// Applies real turret/droid crossfire bolt impact damage to a party member.
    ApplyCrossfireHit {
        attacker_sim_id: u32,
        target_sim_id: u32,
        damage: i32,
        is_ion: bool,
        crossfire_bonus: bool,
    },
    /// Emitted when an actively parrying/deflecting Jedi deflects a turret/droid laser bolt.
    CrossfireBoltDeflected {
        attacker_sim_id: u32,
        target_sim_id: u32,
        impact_pos: Vec3,
    },
    /// Non-blocking tactical HUD alert banner (strictly spoiler-free!).
    HudAlert {
        text: String,
        severity: AlertSeverity,
        duration_s: f32,
    },
    /// Camera shake impulse for the generator startup surge or nearby conduit detonation.
    CameraShake {
        origin: Vec3,
        amplitude_m: f32,
        duration_s: f32,
    },
}

/// Visual priority tier for tactical HUD alerts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

/// Stage of the `232tel` Generator Power-Up awakening sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerSurgePhase {
    Offline,
    IgnitionSpikes,
    SecurityKlaxon,
    FullAwakening,
    CombatAlertActive,
}

// --- Internal Pooled Visual & Simulation Structs -------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct PoolSlot {
    inst: usize,
    item: usize,
}

#[derive(Clone, Copy, Debug)]
struct GasPlumeParticle {
    active: bool,
    chamber_idx: usize,
    pos: Vec3,
    vel: Vec3,
    age_s: f32,
    max_age_s: f32,
    base_scale: f32,
    roll_rad: f32,
    roll_speed: f32,
    /// `0.0` = chartreuse toxic green, `1.0` = sickly yellow-amber.
    amber_mix: f32,
}

impl Default for GasPlumeParticle {
    fn default() -> Self {
        Self {
            active: false,
            chamber_idx: 0,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            age_s: 0.0,
            max_age_s: 1.0,
            base_scale: 1.0,
            roll_rad: 0.0,
            roll_speed: 0.0,
            amber_mix: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
struct ChamberRuntime {
    spec: &'static GasChamberSpec,
    active: bool,
    sealed: bool,
    /// `0.0..=1.0` smooth gas cloud intensity (ramps down cleanly during Security purge!).
    density: f32,
    occupant_count: usize,
    hiss_cd_s: f32,
    spawn_accum_s: f32,
    next_nozzle: usize,
    light_idx: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
struct PartyGasExposure {
    in_gas_accum_s: f32,
    poison_remaining_s: f32,
    poison_tick_accum_s: f32,
    announced_exposure: bool,
}

impl Default for PartyGasExposure {
    fn default() -> Self {
        Self {
            in_gas_accum_s: 0.0,
            poison_remaining_s: 0.0,
            poison_tick_accum_s: 0.0,
            announced_exposure: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TurretLaserStage {
    Cooldown,
    Acquiring,
    Locked,
}

#[derive(Clone, Debug)]
struct DefenseFireState {
    stage: TurretLaserStage,
    timer_s: f32,
    target_sim_id: Option<u32>,
    target_pos: Vec3,
    origin_pos: Vec3,
    lock_beep_played: bool,
    burst_shots_left: u8,
    burst_shot_cd_s: f32,
    crossfire_locked: bool,
}

impl Default for DefenseFireState {
    fn default() -> Self {
        Self {
            stage: TurretLaserStage::Cooldown,
            timer_s: 0.45,
            target_sim_id: None,
            target_pos: Vec3::ZERO,
            origin_pos: Vec3::ZERO,
            lock_beep_played: false,
            burst_shots_left: 0,
            burst_shot_cd_s: 0.0,
            crossfire_locked: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CrossfireBolt {
    active: bool,
    attacker_sim_id: u32,
    pos: Vec3,
    vel: Vec3,
    age_s: f32,
    max_age_s: f32,
    damage: i32,
    is_ion: bool,
    crossfire_bonus: bool,
}

impl Default for CrossfireBolt {
    fn default() -> Self {
        Self {
            active: false,
            attacker_sim_id: 0,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            age_s: 0.0,
            max_age_s: 1.0,
            damage: 0,
            is_ion: false,
            crossfire_bonus: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SavedRoomLight {
    light_idx: usize,
    base_colour: Vec3,
    base_plain: Vec3,
    base_radius: f32,
}

// --- Main `TelosBaseDeathtrapState` Controller ---------------------------------------------------

/// Live runtime controller for the `232tel` Telos Military Base HK-50 Deathtrap Facility.
pub struct TelosBaseDeathtrapState {
    initialized_module: Option<String>,
    clock_s: f32,
    rng_state: u32,

    // --- Poison Gas Vents ---
    chambers: Vec<ChamberRuntime>,
    gas_globally_purged: bool,
    purge_banner_emitted: bool,
    party_exposure: HashMap<u32, PartyGasExposure>,
    gas_plume_pool: Vec<PoolSlot>,
    gas_plumes: Vec<GasPlumeParticle>,

    // --- Generator Power-Up & Coordinated Awakening ---
    reactor_seen_online: bool,
    power_surge_phase: PowerSurgePhase,
    power_surge_elapsed_s: f32,
    awakening_dispatched: bool,
    awakened_sim_ids: HashSet<u32>,
    saved_room_lights: Vec<SavedRoomLight>,
    klaxon_played: bool,
    servo_wave_played: bool,

    // --- Turret & Droid Crossfire Support ---
    defense_ai: HashMap<u32, DefenseFireState>,
    laser_beam_pool: Vec<PoolSlot>,
    bolt_pool: Vec<PoolSlot>,
    active_bolts: Vec<CrossfireBolt>,
    crossfire_active_last_frame: bool,
    crossfire_alert_cd_s: f32,

    // --- Salvage Aftermath Ambient Sparks ---
    salvage_spark_cd_s: f32,
    salvage_spark_cursor: usize,
}

impl Default for TelosBaseDeathtrapState {
    fn default() -> Self {
        Self::new()
    }
}

impl TelosBaseDeathtrapState {
    pub fn new() -> Self {
        Self {
            initialized_module: None,
            clock_s: 0.0,
            rng_state: 0x2327_E105,
            chambers: Vec::new(),
            gas_globally_purged: false,
            purge_banner_emitted: false,
            party_exposure: HashMap::new(),
            gas_plume_pool: Vec::new(),
            gas_plumes: vec![GasPlumeParticle::default(); GAS_PLUME_POOL_SIZE],
            reactor_seen_online: false,
            power_surge_phase: PowerSurgePhase::Offline,
            power_surge_elapsed_s: 0.0,
            awakening_dispatched: false,
            awakened_sim_ids: HashSet::new(),
            saved_room_lights: Vec::new(),
            klaxon_played: false,
            servo_wave_played: false,
            defense_ai: HashMap::new(),
            laser_beam_pool: Vec::new(),
            bolt_pool: Vec::new(),
            active_bolts: vec![CrossfireBolt::default(); CROSSFIRE_BOLT_POOL_SIZE],
            crossfire_active_last_frame: false,
            crossfire_alert_cd_s: 0.0,
            salvage_spark_cd_s: 2.2,
            salvage_spark_cursor: 0,
        }
    }

    /// Returns `true` iff `module_name` is the Telos Underground Military Base (`232tel`).
    pub fn is_telos_military_base(module_name: &str) -> bool {
        module_name.trim().eq_ignore_ascii_case(MODULE_TELOS_MILITARY_BASE)
    }

    /// Resets all module-scoped pools and timers cleanly on module transition or reload.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Current generator power-surge / combat-alert stage.
    pub fn power_surge_phase(&self) -> PowerSurgePhase {
        self.power_surge_phase
    }

    /// True once `Security` terminal has purged all poison gas vents.
    pub fn is_gas_purged(&self) -> bool {
        self.gas_globally_purged
    }

    /// Number of currently active toxic gas chambers.
    pub fn active_gas_chamber_count(&self) -> usize {
        self.chambers.iter().filter(|c| c.active).count()
    }

    /// Number of currently live billowing 3D gas plume sprites.
    pub fn active_gas_plume_count(&self) -> usize {
        self.gas_plumes.iter().filter(|p| p.active).count()
    }

    /// Number of currently active 3D turret/droid laser targeting sightlines.
    pub fn active_targeting_laser_count(&self) -> usize {
        self.defense_ai
            .values()
            .filter(|s| matches!(s.stage, TurretLaserStage::Acquiring | TurretLaserStage::Locked))
            .count()
    }

    /// Number of currently airborne turret/droid crossfire bolts.
    pub fn active_crossfire_bolt_count(&self) -> usize {
        self.active_bolts.iter().filter(|b| b.active).count()
    }

    /// True when 2+ turrets/droids currently hold a `>= 60 deg` Crossfire Lock on a party member.
    pub fn is_crossfire_active(&self) -> bool {
        self.crossfire_active_last_frame
    }

    /// Returns whether `pos` lies inside a given chamber's XY hazard footprint and deck Z band.
    pub fn point_in_chamber(spec: &GasChamberSpec, pos: Vec3) -> bool {
        (pos.x - spec.center[0]).abs() <= spec.half_extents[0]
            && (pos.y - spec.center[1]).abs() <= spec.half_extents[1]
            && (pos.z - spec.center[2]).abs() <= 2.6
    }

    /// Returns the chamber containing `pos`, if any.
    pub fn chamber_at(pos: Vec3) -> Option<GasChamberId> {
        GAS_CHAMBERS
            .iter()
            .find(|c| Self::point_in_chamber(c, pos))
            .map(|c| c.id)
    }

    /// Returns `true` when two firing origins establish a Crossfire arc (`>= 60 deg`) around `target`.
    pub fn is_crossfire_angle(origin_a: Vec3, origin_b: Vec3, target: Vec3) -> bool {
        let va = (origin_a - target).truncate().normalize_or_zero();
        let vb = (origin_b - target).truncate().normalize_or_zero();
        if va.length_squared() < 1e-4 || vb.length_squared() < 1e-4 {
            return false;
        }
        let cos_angle = va.dot(vb).clamp(-1.0, 1.0);
        cos_angle.acos().to_degrees() >= CROSSFIRE_MIN_ANGLE_DEG
    }

    /// Returns `true` if a `232tel` defense tag/resref belongs to the dormant generator-awakened
    /// garrison (`g_drd_inact`, `TurretI`, `TurretA1..4`, `TDROID`, `TDROID2`, `DrdTank`).
    pub fn is_generator_awakened_unit(tag: &str, resref: &str) -> bool {
        let t = tag.trim().to_ascii_lowercase();
        let r = resref.trim().to_ascii_lowercase();
        t == "g_drd_inact"
            || t == "turreti"
            || t == "tdroid"
            || t == "tdroid2"
            || t == "drdtank"
            || t.starts_with("turreta")
            || r == "g_drdtelmil004"
            || r == "g_trttel010"
            || r == "tdroid001"
            || r == "tdroid002"
            || r == "c_drdmkfour001"
    }

    /// Main per-frame update. Safe to call every frame on any module (immediate no-op outside
    /// `232tel`, auto-resets when switching modules).
    pub fn update(
        &mut self,
        dt: f32,
        ctx: &BaseDeathtrapContext,
        scene: &mut Scene,
    ) -> Vec<BaseDeathtrapAction> {
        let mut actions = Vec::new();
        if !Self::is_telos_military_base(&ctx.module_name) {
            if self.initialized_module.is_some() {
                self.reset();
            }
            return actions;
        }

        let dt = dt.clamp(0.0, 0.25);
        self.ensure_initialized(ctx, scene);
        self.clock_s += dt;
        self.crossfire_alert_cd_s = (self.crossfire_alert_cd_s - dt).max(0.0);

        self.step_poison_gas_vents(dt, ctx, scene, &mut actions);
        self.step_generator_power_surge(dt, ctx, scene, &mut actions);
        self.step_turret_droid_crossfire(dt, ctx, scene, &mut actions);
        self.step_salvage_aftermath_sparks(dt, ctx, scene);

        actions
    }

    // --- One-Time `232tel` Scene Pool & Light Initialization -------------------------------------

    fn ensure_initialized(&mut self, ctx: &BaseDeathtrapContext, scene: &mut Scene) {
        if self.initialized_module.as_deref() == Some(MODULE_TELOS_MILITARY_BASE) {
            return;
        }
        self.reset();
        self.initialized_module = Some(MODULE_TELOS_MILITARY_BASE.to_string());

        // Snapshot existing `232tel` room lights so generator surge flickers & combat-alert tints
        // modulate smoothly from authentic baseline values without ever drifting!
        self.saved_room_lights.clear();
        for (idx, l) in scene.lights.iter().enumerate() {
            if l.radius > 0.5 && (l.colour.length_squared() > 1e-4 || l.plain.length_squared() > 1e-4)
            {
                self.saved_room_lights.push(SavedRoomLight {
                    light_idx: idx,
                    base_colour: l.colour,
                    base_plain: l.plain,
                    base_radius: l.radius,
                });
            }
        }

        // If entering a save where the reactor is ALREADY online, start directly in CombatAlertActive
        // without replaying the one-shot startup explosion, while ensuring awakened units stay active.
        if ctx.reactor_online {
            self.reactor_seen_online = true;
            self.power_surge_phase = PowerSurgePhase::CombatAlertActive;
            self.power_surge_elapsed_s = POWER_SURGE_DURATION_S;
            self.awakening_dispatched = true;
            self.klaxon_played = true;
            self.servo_wave_played = true;
        }

        self.gas_globally_purged = ctx.security_gas_disabled;

        // Allocate procedural textures once for this module load.
        let gas_tex = Rc::new(build_toxic_gas_cloud_texture());
        let laser_tex = Rc::new(build_laser_beam_texture());
        let bolt_tex = Rc::new(build_blaster_bolt_texture());

        let quad_geom = Rc::new(build_unit_billboard_quad());
        let beam_geom = Rc::new(build_unit_beam_cross_mesh());

        // 1. Allocate 8 dedicated industrial toxic hazard warning point lights (one per gas chamber).
        let owner_inst = 0usize.min(scene.instances.len().saturating_sub(1));
        self.chambers = GAS_CHAMBERS
            .iter()
            .enumerate()
            .map(|(idx, spec)| {
                let light_idx = if !scene.instances.is_empty() {
                    let li = scene.lights.len();
                    scene.lights.push(Light {
                        position: Vec3::new(spec.center[0], spec.center[1], spec.center[2] + 2.75),
                        colour: Vec3::ZERO,
                        plain: Vec3::ZERO,
                        radius: 8.5,
                        ambient_only: false,
                        lights_objects: false,
                        affect_dynamic: true,
                        dynamic_type: true,
                        shadow: false,
                        dyn_type: 1,
                        priority: 3,
                        fading: false,
                        shadow_radius: 0.0,
                        vertical: 0.0,
                        owner: owner_inst,
                        node: None,
                        base: (Vec3::new(0.45, 0.92, 0.16), 8.5, 1.0),
                        flare_radius: 0.0,
                        flares: Vec::new(),
                    });
                    Some(li)
                } else {
                    None
                };
                ChamberRuntime {
                    spec,
                    active: !ctx.security_gas_disabled,
                    sealed: false,
                    density: if ctx.security_gas_disabled { 0.0 } else { 1.0 },
                    occupant_count: 0,
                    hiss_cd_s: 0.6 + (idx as f32) * 0.45,
                    spawn_accum_s: 0.0,
                    next_nozzle: 0,
                    light_idx,
                }
            })
            .collect();

        // 2. Allocate pooled 3D toxic gas plume billboards (`Blend::Normal`, depth-write disabled
        // in `gpu.rs` via `pr_232_gas_plume_` so overlapping soft vapor puffs NEVER slice hard
        // depth-buffer cutouts out of each other!).
        self.gas_plume_pool.clear();
        for i in 0..GAS_PLUME_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(gas_tex.clone()),
                blending: Blend::Normal,
                diffuse: Vec3::new(0.50, 0.84, 0.16),
                ambient: Vec3::new(0.24, 0.48, 0.10),
                self_illum: Vec3::new(0.22, 0.46, 0.08),
                alpha: 0.0,
                two_sided: false,
                neon_emissive_boost: 1.0,
                receive_sun_shadow: false,
                ..Material::default()
            };
            let slot = spawn_pooled_vfx_mesh(
                scene,
                &format!("pr_232_gas_plume_{i:02}"),
                quad_geom.clone(),
                mat,
            );
            self.gas_plume_pool.push(slot);
        }

        // 3. Allocate pooled 3D crimson laser targeting sightlines (`Blend::Additive`).
        self.laser_beam_pool.clear();
        for i in 0..TARGET_LASER_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(laser_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.12, 0.08),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.14, 0.08),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 2.2,
                receive_sun_shadow: false,
                ..Material::default()
            };
            let slot = spawn_pooled_vfx_mesh(
                scene,
                &format!("pr_232_target_laser_{i:02}"),
                beam_geom.clone(),
                mat,
            );
            self.laser_beam_pool.push(slot);
        }

        // 4. Allocate pooled 3D turret/droid crossfire bolts (`Blend::Additive`).
        self.bolt_pool.clear();
        for i in 0..CROSSFIRE_BOLT_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(bolt_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.18, 0.10),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.24, 0.12),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 2.8,
                receive_sun_shadow: false,
                ..Material::default()
            };
            let slot = spawn_pooled_vfx_mesh(
                scene,
                &format!("pr_232_crossfire_bolt_{i:02}"),
                beam_geom.clone(),
                mat,
            );
            self.bolt_pool.push(slot);
        }
    }

    // --- 1. Poison Gas Vents & Airlock Killbox Hazard System -------------------------------------

    fn step_poison_gas_vents(
        &mut self,
        dt: f32,
        ctx: &BaseDeathtrapContext,
        scene: &mut Scene,
        actions: &mut Vec<BaseDeathtrapAction>,
    ) {
        // Detect authentic `Security` terminal purge (`a_destroy_traps` / `LocalBoolean(30)`).
        let all_traps_gone = ctx
            .live_gas_trap_positions
            .as_ref()
            .is_some_and(|list| list.is_empty());
        let purged_now = ctx.security_gas_disabled || all_traps_gone;
        if purged_now && !self.gas_globally_purged {
            self.gas_globally_purged = true;
            // Audible facility-wide ventilation purge hiss at nearest chamber / camera!
            let sound_at = ctx
                .party_members
                .first()
                .map(|m| m.pos.to_array())
                .unwrap_or_else(|| ctx.camera_pos.to_array());
            sound_calls::push(Call::OneShot {
                sound: SFX_STEAM_BURST.to_string(),
                at: sound_at,
                group: 13,
                pitch: -0.18,
            });
            if !self.purge_banner_emitted {
                self.purge_banner_emitted = true;
                actions.push(BaseDeathtrapAction::HudAlert {
                    text: "SECURITY GAS VENTS PURGED -- ATMOSPHERE CLEARING".to_string(),
                    severity: AlertSeverity::Info,
                    duration_s: 4.0,
                });
            }
        } else if !purged_now && self.gas_globally_purged {
            // Supports reloading an earlier pre-purge save cleanly.
            self.gas_globally_purged = false;
            self.purge_banner_emitted = false;
        }

        // Update each chamber's live active/sealed status, density, hazard warning light,
        // hissing audio, and new gas plume births.
        let focus_pos = ctx
            .party_members
            .first()
            .map(|m| m.pos)
            .unwrap_or(ctx.camera_pos);

        let mut nearest_active_chamber: Option<(usize, f32)> = None;

        for c_idx in 0..self.chambers.len() {
            let spec = self.chambers[c_idx].spec;
            let chamber_has_trap = if self.gas_globally_purged {
                false
            } else if let Some(traps) = ctx.live_gas_trap_positions.as_ref() {
                traps.iter().any(|&p| Self::point_in_chamber(spec, p))
            } else {
                true
            };

            let sealed = spec.airlock_doors.is_some_and(|(d1, d2)| {
                let c1 = ctx
                    .airlock_doors
                    .iter()
                    .find(|d| d.tag.eq_ignore_ascii_case(d1))
                    .is_some_and(|d| d.is_closed);
                let c2 = ctx
                    .airlock_doors
                    .iter()
                    .find(|d| d.tag.eq_ignore_ascii_case(d2))
                    .is_some_and(|d| d.is_closed);
                c1 && c2
            });

            let occupants = ctx
                .party_members
                .iter()
                .filter(|m| m.is_alive && Self::point_in_chamber(spec, m.pos))
                .count();

            let ch = &mut self.chambers[c_idx];
            ch.active = chamber_has_trap;
            ch.sealed = sealed && chamber_has_trap;
            ch.occupant_count = occupants;

            let target_density = if !ch.active {
                0.0
            } else if ch.sealed {
                1.0
            } else {
                0.78
            };
            let rate = if target_density < ch.density {
                1.0 / GAS_PURGE_DURATION_S
            } else {
                1.25
            };
            if ch.density < target_density {
                ch.density = (ch.density + dt * rate).min(target_density);
            } else if ch.density > target_density {
                ch.density = (ch.density - dt * rate).max(target_density);
            }

            // Update pulsing industrial toxic hazard warning point light!
            if let Some(li) = ch.light_idx
                && let Some(light) = scene.lights.get_mut(li)
            {
                if ch.density > 0.01 {
                    let freq = if ch.sealed || ch.occupant_count > 0 { 2.4 } else { 1.35 };
                    let phase = self.clock_s * TAU * freq + (c_idx as f32) * 0.9;
                    let pulse = 0.45 + 0.55 * (0.5 + 0.5 * phase.sin());
                    let toxic_green = Vec3::new(0.36, 0.94, 0.14);
                    let hazard_amber = Vec3::new(0.98, 0.62, 0.08);
                    let mix = if ch.sealed {
                        0.55 + 0.35 * (phase * 0.5).sin().abs()
                    } else {
                        0.28 + 0.22 * (phase * 0.5).sin().abs()
                    };
                    let col = toxic_green.lerp(hazard_amber, mix) * pulse * ch.density;
                    light.plain = col;
                    light.colour = col * 1.35;
                    light.radius = if ch.sealed { 11.0 } else { 8.5 };
                    light.lights_objects = true;
                } else {
                    light.plain = Vec3::ZERO;
                    light.colour = Vec3::ZERO;
                    light.lights_objects = false;
                }
            }

            let dist = (Vec3::from(spec.center) - focus_pos).length();
            if ch.active && dist <= 26.0 && nearest_active_chamber.is_none_or(|(_, best)| dist < best)
            {
                nearest_active_chamber = Some((c_idx, dist));
            }

            // Spawn billowing gas plumes from active chambers within visible range (`<= 44 m`).
            let (spawn_active, sealed_now, nozzles_to_spawn) = {
                let ch = &mut self.chambers[c_idx];
                if ch.active && ch.density > 0.05 && dist <= 44.0 {
                    let spawn_rate_hz = if ch.sealed {
                        14.0
                    } else if dist <= 18.0 {
                        9.5
                    } else {
                        5.0
                    };
                    ch.spawn_accum_s += dt * spawn_rate_hz;
                    let mut list = [Vec3::ZERO; 4];
                    let mut count = 0usize;
                    while ch.spawn_accum_s >= 1.0 && count < 4 {
                        ch.spawn_accum_s -= 1.0;
                        let nozzle_idx = ch.next_nozzle % spec.nozzles.len();
                        ch.next_nozzle = ch.next_nozzle.wrapping_add(1);
                        list[count] = Vec3::from(spec.nozzles[nozzle_idx]);
                        count += 1;
                    }
                    (count, ch.sealed, list)
                } else {
                    (0, false, [Vec3::ZERO; 4])
                }
            };
            for nozzle in nozzles_to_spawn.into_iter().take(spawn_active) {
                self.spawn_gas_plume(c_idx, nozzle, sealed_now);
            }
        }

        // Spatial 3D hissing vent audio from the closest active vent chamber!
        if let Some((c_idx, _dist)) = nearest_active_chamber {
            let trigger_hiss = {
                let ch = &mut self.chambers[c_idx];
                ch.hiss_cd_s -= dt;
                if ch.hiss_cd_s <= 0.0 {
                    Some((ch.sealed, ch.spec.nozzles))
                } else {
                    None
                }
            };
            if let Some((sealed, nozzles)) = trigger_hiss {
                let nozzle_pos = nozzles[(self.rng_u32() as usize) % nozzles.len()];
                let sfx = if sealed {
                    SFX_STEAM_BURST
                } else {
                    SFX_STEAM_HISS[(self.rng_u32() as usize) % SFX_STEAM_HISS.len()]
                };
                let pitch = -0.12 + self.rng_f32() * 0.22;
                sound_calls::push(Call::OneShot {
                    sound: sfx.to_string(),
                    at: [nozzle_pos[0], nozzle_pos[1], nozzle_pos[2] + 0.6],
                    group: 13,
                    pitch,
                });
                let next_cd = if sealed {
                    1.65 + self.rng_f32() * 0.85
                } else {
                    2.6 + self.rng_f32() * 1.5
                };
                self.chambers[c_idx].hiss_cd_s = next_cd;
            }
        }

        // Evaluate real lethal gas damage & Poisoned DoT ticking for every party member!
        let mut live_party_ids = HashSet::with_capacity(ctx.party_members.len());
        for member in &ctx.party_members {
            live_party_ids.insert(member.sim_id);
            let entry = self.party_exposure.entry(member.sim_id).or_default();

            if !member.is_alive || member.is_droid || member.poison_immune {
                entry.in_gas_accum_s = 0.0;
                entry.poison_remaining_s = 0.0;
                entry.poison_tick_accum_s = 0.0;
                continue;
            }

            let active_chamber = self
                .chambers
                .iter()
                .find(|c| c.active && Self::point_in_chamber(c.spec, member.pos));

            if let Some(ch) = active_chamber {
                let chamber_id = ch.spec.id;
                let sealed = ch.sealed;
                let label = ch.spec.label;
                if !entry.announced_exposure {
                    entry.announced_exposure = true;
                    // Trigger immediate poison burst audio + retail poison puff on walking into gas!
                    sound_calls::push(Call::OneShot {
                        sound: SFX_POISON_BURST.to_string(),
                        at: (member.pos + Vec3::Z * 1.1).to_array(),
                        group: 13,
                        pitch: 0.0,
                    });
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_POISON_BURST,
                        once: true,
                        on: On::Point(member.pos + Vec3::Z * 0.4),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    let msg = if sealed {
                        format!(
                            "AIRLOCK SEALED -- CONCENTRATED TOXIC GAS IN {}!",
                            label.to_ascii_uppercase()
                        )
                    } else {
                        "TOXIC GAS VENTS ACTIVE -- DISABLE VIA SECURITY TERMINAL".to_string()
                    };
                    actions.push(BaseDeathtrapAction::HudAlert {
                        text: msg,
                        severity: AlertSeverity::Critical,
                        duration_s: 4.0,
                    });
                }

                entry.in_gas_accum_s += dt;
                if entry.in_gas_accum_s >= GAS_DAMAGE_TICK_S {
                    entry.in_gas_accum_s -= GAS_DAMAGE_TICK_S;
                    let dmg = if sealed {
                        GAS_SEALED_TICK_DAMAGE
                    } else {
                        GAS_BASE_TICK_DAMAGE
                    };
                    entry.poison_remaining_s = GAS_POISON_DOT_DURATION_S;
                    actions.push(BaseDeathtrapAction::ApplyPoisonGasDamage {
                        target_sim_id: member.sim_id,
                        damage: dmg,
                        poison_duration_s: GAS_POISON_DOT_DURATION_S,
                        chamber: chamber_id,
                        sealed_airlock: sealed,
                    });
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_POISON_IMPACT,
                        once: true,
                        on: On::Point(member.pos + Vec3::Z * 1.15),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
            } else {
                entry.in_gas_accum_s = 0.0;
                entry.announced_exposure = false;
                // Tick lingering Poisoned DoT briefly after stepping out of the gas cloud.
                if entry.poison_remaining_s > 0.0 {
                    entry.poison_remaining_s = (entry.poison_remaining_s - dt).max(0.0);
                    entry.poison_tick_accum_s += dt;
                    if entry.poison_tick_accum_s >= GAS_POISON_DOT_TICK_S {
                        entry.poison_tick_accum_s -= GAS_POISON_DOT_TICK_S;
                        actions.push(BaseDeathtrapAction::ApplyPoisonDotTick {
                            target_sim_id: member.sim_id,
                            damage: GAS_POISON_DOT_DAMAGE,
                            remaining_s: entry.poison_remaining_s,
                        });
                    }
                } else {
                    entry.poison_tick_accum_s = 0.0;
                }
            }
        }
        self.party_exposure.retain(|id, _| live_party_ids.contains(id));

        // Step and render all pooled 3D billowing gas cloud billboards!
        let cam_pos = ctx.camera_pos;
        for (idx, p) in self.gas_plumes.iter_mut().enumerate() {
            let Some(&slot) = self.gas_plume_pool.get(idx) else {
                continue;
            };
            if !p.active {
                hide_pool_slot(scene, slot);
                continue;
            }
            let chamber_density = self
                .chambers
                .get(p.chamber_idx)
                .map_or(0.0, |c| c.density);
            // When purged, accelerate upward vent suction so gas visibly clears!
            let age_rate = if self.gas_globally_purged || chamber_density < 0.05 {
                2.8
            } else {
                1.0
            };
            p.age_s += dt * age_rate;
            if p.age_s >= p.max_age_s || chamber_density <= 0.005 {
                p.active = false;
                hide_pool_slot(scene, slot);
                continue;
            }

            let life01 = (p.age_s / p.max_age_s).clamp(0.0, 1.0);
            let swirl = Vec3::new(
                (self.clock_s * 1.4 + idx as f32).cos() * 0.22,
                (self.clock_s * 1.1 + idx as f32 * 0.7).sin() * 0.22,
                if self.gas_globally_purged { 1.4 } else { 0.0 },
            );
            p.pos += (p.vel + swirl) * dt;
            p.roll_rad += p.roll_speed * dt;

            // Smooth bell-curve alpha fade-in (0..0.22) and gentle dissolve-out (0.60..1.0).
            let fade_in = (life01 / 0.22).min(1.0);
            let fade_out = ((1.0 - life01) / 0.40).min(1.0);
            let alpha = (fade_in * fade_out * 0.44 * chamber_density).clamp(0.0, 0.52);
            let scale = p.base_scale * (0.62 + 0.92 * life01);

            let green = Vec3::new(0.36, 0.82, 0.16);
            let amber = Vec3::new(0.84, 0.72, 0.14);
            let color = green.lerp(amber, p.amber_mix);

            let rot = billboard_orientation(p.pos, cam_pos, p.roll_rad);
            let mat4 = Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, p.pos);
            update_pool_slot(scene, slot, mat4, color, color * 0.58, alpha, 1.0);
        }
    }

    fn spawn_gas_plume(&mut self, chamber_idx: usize, nozzle: Vec3, sealed: bool) {
        let Some(slot_idx) = self.gas_plumes.iter().position(|p| !p.active) else {
            return;
        };
        let rx = (self.rng_f32() - 0.5) * 1.1;
        let ry = (self.rng_f32() - 0.5) * 1.1;
        let vx = (self.rng_f32() - 0.5) * 0.55;
        let vy = (self.rng_f32() - 0.5) * 0.55;
        let vz = if sealed {
            0.55 + self.rng_f32() * 0.45
        } else {
            0.75 + self.rng_f32() * 0.55
        };
        let max_age = if sealed {
            2.4 + self.rng_f32() * 1.2
        } else {
            1.7 + self.rng_f32() * 0.9
        };
        let base_scale = if sealed {
            1.45 + self.rng_f32() * 0.55
        } else {
            1.05 + self.rng_f32() * 0.45
        };
        let roll = self.rng_f32() * TAU;
        let roll_speed = (self.rng_f32() - 0.5) * 0.75;
        let amber_mix = self.rng_f32() * 0.72;

        self.gas_plumes[slot_idx] = GasPlumeParticle {
            active: true,
            chamber_idx,
            pos: nozzle + Vec3::new(rx, ry, 0.55 + self.rng_f32() * 0.35),
            vel: Vec3::new(vx, vy, vz),
            age_s: 0.0,
            max_age_s: max_age,
            base_scale,
            roll_rad: roll,
            roll_speed,
            amber_mix,
        };
    }

    // --- 2. Generator Power-Up -> Coordinated Droid & Turret Awakening ---------------------------

    fn step_generator_power_surge(
        &mut self,
        dt: f32,
        ctx: &BaseDeathtrapContext,
        scene: &mut Scene,
        actions: &mut Vec<BaseDeathtrapAction>,
    ) {
        if !ctx.reactor_online {
            if self.reactor_seen_online {
                // Restored earlier save before generator activation -> reset room lights cleanly.
                self.restore_room_lights(scene);
                self.reactor_seen_online = false;
                self.power_surge_phase = PowerSurgePhase::Offline;
                self.power_surge_elapsed_s = 0.0;
                self.awakening_dispatched = false;
                self.awakened_sim_ids.clear();
                self.klaxon_played = false;
                self.servo_wave_played = false;
            }
            return;
        }

        // Detect exact `0 -> 1` generator power-up edge!
        if !self.reactor_seen_online {
            self.reactor_seen_online = true;
            self.power_surge_phase = PowerSurgePhase::IgnitionSpikes;
            self.power_surge_elapsed_s = 0.0;
            self.awakening_dispatched = false;
            self.klaxon_played = false;
            self.servo_wave_played = false;

            let origin = Vec3::new(-68.14, 114.90, BASE_DECK_Z + 1.0);
            sound_calls::push(Call::OneShot {
                sound: SFX_REACTOR_ON.to_string(),
                at: origin.to_array(),
                group: 13,
                pitch: 0.0,
            });
            scene.vfx.shake.shake_camera(0, 950);
            actions.push(BaseDeathtrapAction::CameraShake {
                origin,
                amplitude_m: 0.24,
                duration_s: 0.90,
            });
            actions.push(BaseDeathtrapAction::HudAlert {
                text: "BASE GENERATOR ONLINE -- POWER SURGE DETECTED".to_string(),
                severity: AlertSeverity::Warning,
                duration_s: 3.5,
            });
        }

        self.power_surge_elapsed_s += dt;
        let t = self.power_surge_elapsed_s;

        // Advance phase state machine and fire audio + coordinated awakening commands!
        if t < 1.4 {
            self.power_surge_phase = PowerSurgePhase::IgnitionSpikes;
        } else if t < 3.6 {
            self.power_surge_phase = PowerSurgePhase::SecurityKlaxon;
            if !self.klaxon_played {
                self.klaxon_played = true;
                let listen_at = ctx
                    .party_members
                    .first()
                    .map(|m| m.pos.to_array())
                    .unwrap_or([-68.14, 114.90, 8.0]);
                sound_calls::push(Call::OneShot {
                    sound: SFX_WARN_SIREN.to_string(),
                    at: listen_at,
                    group: 13,
                    pitch: 0.0,
                });
                sound_calls::push(Call::OneShot {
                    sound: SFX_ALARM_01.to_string(),
                    at: listen_at,
                    group: 13,
                    pitch: -0.05,
                });
                actions.push(BaseDeathtrapAction::HudAlert {
                    text: "SECURITY LOCKDOWN -- AUTOMATED DEFENSES ACTIVATING!".to_string(),
                    severity: AlertSeverity::Critical,
                    duration_s: 4.5,
                });
            }
        } else if t < POWER_SURGE_DURATION_S {
            self.power_surge_phase = PowerSurgePhase::FullAwakening;
            if !self.servo_wave_played {
                self.servo_wave_played = true;
                let listen_at = ctx
                    .party_members
                    .first()
                    .map(|m| m.pos.to_array())
                    .unwrap_or([-68.14, 114.90, 8.0]);
                sound_calls::push(Call::OneShot {
                    sound: SFX_DROID_ACTIVE.to_string(),
                    at: listen_at,
                    group: 13,
                    pitch: -0.08,
                });
                sound_calls::push(Call::OneShot {
                    sound: SFX_ALARM_02.to_string(),
                    at: listen_at,
                    group: 13,
                    pitch: 0.0,
                });
            }
            if !self.awakening_dispatched {
                self.dispatch_coordinated_awakening(ctx, scene, actions);
            }
        } else {
            if !self.awakening_dispatched {
                self.dispatch_coordinated_awakening(ctx, scene, actions);
            }
            self.power_surge_phase = PowerSurgePhase::CombatAlertActive;
        }

        // Drive dramatic facility-wide lighting surge across all `232tel` room lights!
        self.apply_power_surge_lighting(scene, t);
    }

    fn dispatch_coordinated_awakening(
        &mut self,
        ctx: &BaseDeathtrapContext,
        scene: &mut Scene,
        actions: &mut Vec<BaseDeathtrapAction>,
    ) {
        self.awakening_dispatched = true;

        // Unlock security doors matching `a_ptel_reactor.ncs` (`TelosDoor3T` Tank Alcove, `TelosDoor3U` Droid Bay).
        actions.push(BaseDeathtrapAction::UnlockSecurityDoor {
            door_tag: "TelosDoor3T",
        });
        actions.push(BaseDeathtrapAction::UnlockSecurityDoor {
            door_tag: "TelosDoor3U",
        });

        let mut activated_count = 0usize;
        for unit in &ctx.defenses {
            if !unit.is_alive || self.awakened_sim_ids.contains(&unit.sim_id) {
                continue;
            }
            let tag_low = unit.tag.to_ascii_lowercase();
            // Respect `TermSA` manual turret deactivation for `TurretA1..4`!
            if tag_low.starts_with("turreta") && !ctx.turrets_a_active {
                continue;
            }
            if !unit.is_dormant && unit.is_hostile {
                continue;
            }
            if !Self::is_generator_awakened_unit(&unit.tag, &unit.resref) && !unit.is_dormant {
                continue;
            }

            let rally_point = if tag_low == "g_drd_inact" {
                // Authentic `a_ptel_reactor.ncs` Droid Bay march point (`WP_tdroid2_07`).
                Some(Vec3::new(0.82, 197.04, BASE_DECK_Z))
            } else if tag_low == "drdtank" {
                // Authentic `a_ptel_reactor.ncs` Hangar boss point (`WP_DrdTank_08`).
                Some(Vec3::new(55.82, 96.30, BASE_DECK_Z))
            } else if tag_low == "tdroid2" {
                // Reactor corridor ambush patrol (`WP_TDROID2_02`).
                Some(Vec3::new(-72.84, 136.54, BASE_DECK_Z))
            } else {
                None
            };

            self.awakened_sim_ids.insert(unit.sim_id);
            activated_count += 1;

            actions.push(BaseDeathtrapAction::ActivateDefenseUnit {
                sim_id: unit.sim_id,
                tag: unit.tag.clone(),
                is_turret: unit.is_turret,
                rally_point,
            });

            // Boot-up spark flash + mechanical servo cue at newly activated units near the player.
            if activated_count <= 8 {
                sound_calls::push(Call::OneShot {
                    sound: SFX_DROID_ACTIVE.to_string(),
                    at: (unit.pos + Vec3::Z * 1.2).to_array(),
                    group: 13,
                    pitch: -0.10 + (activated_count as f32) * 0.03,
                });
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: VFX_SPARKS_LARGE,
                    once: true,
                    on: On::Point(unit.pos + Vec3::Z * 1.3),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
            }
        }
    }

    fn apply_power_surge_lighting(&self, scene: &mut Scene, elapsed_s: f32) {
        if self.saved_room_lights.is_empty() {
            return;
        }
        let alert_red = Vec3::new(1.0, 0.16, 0.08);
        let surge_white = Vec3::new(1.0, 0.92, 0.78);

        for (k, saved) in self.saved_room_lights.iter().enumerate() {
            let Some(light) = scene.lights.get_mut(saved.light_idx) else {
                continue;
            };
            let phase_off = (k as f32) * 0.37;
            let (tint, mul) = match self.power_surge_phase {
                PowerSurgePhase::Offline => (saved.base_plain, 1.0),
                PowerSurgePhase::IgnitionSpikes => {
                    // Dramatic sputtering brownout dips followed by blinding surge snaps!
                    let flicker = ((elapsed_s * 19.0 + phase_off).sin()
                        * (elapsed_s * 7.3 + phase_off * 1.7).cos())
                    .abs();
                    if flicker < 0.28 {
                        (saved.base_plain * 0.18, 0.22)
                    } else if flicker > 0.72 {
                        (saved.base_plain.lerp(surge_white, 0.65), 1.45)
                    } else {
                        (saved.base_plain.lerp(alert_red, 0.45), 0.85)
                    }
                }
                PowerSurgePhase::SecurityKlaxon | PowerSurgePhase::FullAwakening => {
                    // Sweeping crimson emergency klaxon wave across sectors!
                    let wave = 0.5 + 0.5 * ((elapsed_s * TAU * 1.65) + phase_off).sin();
                    let col = saved.base_plain.lerp(alert_red, 0.55 + 0.35 * wave);
                    (col, 0.78 + 0.52 * wave)
                }
                PowerSurgePhase::CombatAlertActive => {
                    // Tense, readable combat-alert lighting: cold steel base + subtle red emergency pulse.
                    let pulse = 0.5 + 0.5 * ((self.clock_s * TAU * 0.72) + phase_off).sin();
                    let col = saved.base_plain.lerp(alert_red, 0.22 + 0.16 * pulse);
                    (col, 0.96 + 0.16 * pulse)
                }
            };
            light.plain = tint;
            light.colour = tint * (saved.base_colour.length().max(0.4) / saved.base_plain.length().max(0.4)) * mul;
            light.radius = saved.base_radius;
        }
    }

    fn restore_room_lights(&self, scene: &mut Scene) {
        for saved in &self.saved_room_lights {
            if let Some(light) = scene.lights.get_mut(saved.light_idx) {
                light.colour = saved.base_colour;
                light.plain = saved.base_plain;
                light.radius = saved.base_radius;
            }
        }
    }

    // --- 3. Relentless Automated Turret & Droid Crossfire Support --------------------------------

    fn step_turret_droid_crossfire(
        &mut self,
        dt: f32,
        ctx: &BaseDeathtrapContext,
        scene: &mut Scene,
        actions: &mut Vec<BaseDeathtrapAction>,
    ) {
        // Filter active hostile non-Tank-Droid security turrets & military droids within 26 m.
        let mut active_units: Vec<&BaseDefenseUnitInput> = Vec::new();
        let mut live_ids = HashSet::new();
        for u in &ctx.defenses {
            if !u.is_alive || !u.is_hostile || u.is_dormant || u.is_tank_droid {
                continue;
            }
            live_ids.insert(u.sim_id);
            let near_party = ctx
                .party_members
                .iter()
                .any(|m| m.is_alive && (m.pos - u.pos).length() <= 26.0);
            if near_party {
                active_units.push(u);
            }
        }
        self.defense_ai.retain(|id, _| live_ids.contains(id));

        // Sort deterministically by sim_id so fireteam stagger indices stay stable.
        active_units.sort_by_key(|u| u.sim_id);

        // Compute crossfire geometry: check which attackers flank a shared target by >= 60 deg!
        let mut crossfire_attackers: HashSet<u32> = HashSet::new();
        let mut any_crossfire = false;
        for m in ctx.party_members.iter().filter(|m| m.is_alive) {
            let engaging: Vec<&BaseDefenseUnitInput> = active_units
                .iter()
                .copied()
                .filter(|u| (u.pos - m.pos).length() <= 22.0)
                .collect();
            for i in 0..engaging.len() {
                for j in (i + 1)..engaging.len() {
                    if Self::is_crossfire_angle(engaging[i].pos, engaging[j].pos, m.pos) {
                        crossfire_attackers.insert(engaging[i].sim_id);
                        crossfire_attackers.insert(engaging[j].sim_id);
                        any_crossfire = true;
                    }
                }
            }
        }
        if any_crossfire && !self.crossfire_active_last_frame && self.crossfire_alert_cd_s <= 0.0 {
            self.crossfire_alert_cd_s = 8.0;
            actions.push(BaseDeathtrapAction::HudAlert {
                text: "WARNING: AUTOMATED CROSSFIRE LOCK -- BREAK LINE OF SIGHT!".to_string(),
                severity: AlertSeverity::Warning,
                duration_s: 3.0,
            });
        }
        self.crossfire_active_last_frame = any_crossfire;

        // Collect rendered laser sightlines for this frame.
        let mut beam_draws: Vec<(Vec3, Vec3, f32, bool)> = Vec::new();

        for (slot_order, unit) in active_units.iter().enumerate() {
            // Pick closest living party target within engagement range.
            let Some(target) = ctx
                .party_members
                .iter()
                .filter(|m| m.is_alive && (m.pos - unit.pos).length() <= 24.0)
                .min_by(|a, b| {
                    (a.pos - unit.pos)
                        .length_squared()
                        .total_cmp(&(b.pos - unit.pos).length_squared())
                })
            else {
                continue;
            };

            let muzzle = resolve_unit_muzzle(scene, unit);
            let target_chest = target.pos + Vec3::Z * 1.12;
            let has_crossfire = crossfire_attackers.contains(&unit.sim_id);
            let cadence_mult = if has_crossfire { 1.15 } else { 1.0 };

            let is_new = !self.defense_ai.contains_key(&unit.sim_id);
            let ai = self.defense_ai.entry(unit.sim_id).or_default();
            if is_new {
                // Stagger initial firing phases cleanly across the fireteam (`0.32 s` offset).
                ai.timer_s = 0.25 + ((slot_order % 5) as f32) * 0.32;
            }
            ai.origin_pos = muzzle;
            ai.target_sim_id = Some(target.sim_id);
            ai.target_pos = target_chest;
            ai.crossfire_locked = has_crossfire;

            let mut fire_bolt_now = false;

            match ai.stage {
                TurretLaserStage::Cooldown => {
                    ai.timer_s -= dt * cadence_mult;
                    if ai.timer_s <= 0.0 {
                        ai.stage = TurretLaserStage::Acquiring;
                        ai.timer_s = if unit.is_turret { 0.55 } else { 0.45 };
                        ai.lock_beep_played = false;
                    }
                }
                TurretLaserStage::Acquiring => {
                    ai.timer_s -= dt * cadence_mult;
                    beam_draws.push((muzzle, target_chest, 0.026, false));
                    if ai.timer_s <= 0.0 {
                        ai.stage = TurretLaserStage::Locked;
                        ai.timer_s = 0.30;
                        ai.burst_shots_left = if unit.is_turret { 3 } else { 2 };
                        ai.burst_shot_cd_s = 0.16;
                        if !ai.lock_beep_played {
                            ai.lock_beep_played = true;
                            sound_calls::push(Call::OneShot {
                                sound: SFX_TARGET_LOCK_BEEP.to_string(),
                                at: muzzle.to_array(),
                                group: 13,
                                pitch: 0.32,
                            });
                        }
                    }
                }
                TurretLaserStage::Locked => {
                    ai.timer_s -= dt * cadence_mult;
                    beam_draws.push((muzzle, target_chest, 0.048, true));
                    if ai.timer_s <= 0.0 {
                        ai.burst_shot_cd_s -= dt;
                        if ai.burst_shot_cd_s <= 0.0 && ai.burst_shots_left > 0 {
                            ai.burst_shots_left -= 1;
                            ai.burst_shot_cd_s = if unit.is_turret { 0.16 } else { 0.20 };
                            fire_bolt_now = true;
                        }
                        if ai.burst_shots_left == 0 {
                            ai.stage = TurretLaserStage::Cooldown;
                            // Coordinated staggered reset (`1.35..1.95 s`, faster under Crossfire).
                            ai.timer_s = if unit.is_turret { 1.35 } else { 1.75 }
                                + ((slot_order % 3) as f32) * 0.20;
                        }
                    }
                }
            }

            if fire_bolt_now {
                let damage = if unit.is_turret {
                    if has_crossfire { 13 } else { 11 }
                } else if has_crossfire {
                    10
                } else {
                    8
                };
                self.spawn_crossfire_bolt(
                    unit.sim_id,
                    muzzle,
                    target_chest,
                    damage,
                    unit.is_ion_weapon,
                    has_crossfire,
                );
                let sfx = if unit.is_turret {
                    if unit.is_ion_weapon { SFX_TURRET_MED } else { SFX_TURRET_HEAVY }
                } else {
                    SFX_TURRET_LIGHT
                };
                sound_calls::push(Call::OneShot {
                    sound: sfx.to_string(),
                    at: muzzle.to_array(),
                    group: 15,
                    pitch: -0.04 + self.rng_f32() * 0.08,
                });
            }
        }

        // Update 3D laser targeting beams in `Scene`!
        for (i, &slot) in self.laser_beam_pool.iter().enumerate() {
            if let Some(&(from, to, width, locked)) = beam_draws.get(i) {
                let delta = to - from;
                let len = delta.length();
                if len > 0.2 {
                    let mid = (from + to) * 0.5;
                    let rot = beam_orientation(delta / len);
                    let pulse = if locked {
                        0.72 + 0.28 * (self.clock_s * 34.0).sin().abs()
                    } else {
                        0.42
                    };
                    let color = if locked {
                        Vec3::new(1.0, 0.28, 0.16)
                    } else {
                        Vec3::new(1.0, 0.06, 0.04)
                    };
                    let mat4 = Mat4::from_scale_rotation_translation(
                        Vec3::new(width, len, width),
                        rot,
                        mid,
                    );
                    update_pool_slot(
                        scene,
                        slot,
                        mat4,
                        color,
                        color,
                        pulse,
                        if locked { 2.8 } else { 1.8 },
                    );
                } else {
                    hide_pool_slot(scene, slot);
                }
            } else {
                hide_pool_slot(scene, slot);
            }
        }

        // Advance airborne crossfire bolts and resolve real hits / Jedi deflection!
        for (idx, bolt) in self.active_bolts.iter_mut().enumerate() {
            let Some(&slot) = self.bolt_pool.get(idx) else {
                continue;
            };
            if !bolt.active {
                hide_pool_slot(scene, slot);
                continue;
            }
            let prev = bolt.pos;
            bolt.age_s += dt;
            bolt.pos += bolt.vel * dt;
            if bolt.age_s >= bolt.max_age_s {
                bolt.active = false;
                hide_pool_slot(scene, slot);
                continue;
            }

            // Check segment hit against living party members (`radius = 0.52 m`).
            let mut hit_member: Option<&PartyMemberInput> = None;
            for m in ctx.party_members.iter().filter(|m| m.is_alive) {
                let chest = m.pos + Vec3::Z * 1.1;
                if segment_point_dist_sq(prev, bolt.pos, chest) <= 0.52 * 0.52 {
                    hit_member = Some(m);
                    break;
                }
            }

            if let Some(m) = hit_member {
                bolt.active = false;
                hide_pool_slot(scene, slot);
                if m.is_deflecting {
                    actions.push(BaseDeathtrapAction::CrossfireBoltDeflected {
                        attacker_sim_id: bolt.attacker_sim_id,
                        target_sim_id: m.sim_id,
                        impact_pos: bolt.pos,
                    });
                } else {
                    actions.push(BaseDeathtrapAction::ApplyCrossfireHit {
                        attacker_sim_id: bolt.attacker_sim_id,
                        target_sim_id: m.sim_id,
                        damage: bolt.damage,
                        is_ion: bolt.is_ion,
                        crossfire_bonus: bolt.crossfire_bonus,
                    });
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_SPARKS_BLASTER,
                        once: true,
                        on: On::Point(bolt.pos),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
                continue;
            }

            // Render live 3D bolt (`len = 1.45 m`, crimson blaster vs cyan-blue ion bolt!).
            let dir = bolt.vel.normalize_or_zero();
            let rot = beam_orientation(dir);
            let color = if bolt.is_ion {
                Vec3::new(0.28, 0.72, 1.0)
            } else {
                Vec3::new(1.0, 0.16, 0.08)
            };
            let mat4 = Mat4::from_scale_rotation_translation(
                Vec3::new(0.065, 1.45, 0.065),
                rot,
                bolt.pos,
            );
            update_pool_slot(scene, slot, mat4, color, color, 0.96, 3.0);
        }
    }

    fn spawn_crossfire_bolt(
        &mut self,
        attacker_sim_id: u32,
        origin: Vec3,
        target_pos: Vec3,
        damage: i32,
        is_ion: bool,
        crossfire_bonus: bool,
    ) {
        let Some(slot_idx) = self.active_bolts.iter().position(|b| !b.active) else {
            return;
        };
        let mut dir = (target_pos - origin).normalize_or_zero();
        if dir.length_squared() < 1e-4 {
            dir = Vec3::Y;
        }
        // Subtle clinical dispersion (`+/-1.4 deg`) so bolts feel kinetic without unfair aimbot snapping.
        let spread_yaw = (self.rng_f32() - 0.5) * 0.048;
        let (s, c) = spread_yaw.sin_cos();
        dir = Vec3::new(dir.x * c - dir.y * s, dir.x * s + dir.y * c, dir.z).normalize_or_zero();
        let speed = 26.5;
        let max_age = ((target_pos - origin).length() / speed + 0.35).clamp(0.45, 1.4);

        self.active_bolts[slot_idx] = CrossfireBolt {
            active: true,
            attacker_sim_id,
            pos: origin,
            vel: dir * speed,
            age_s: 0.0,
            max_age_s: max_age,
            damage,
            is_ion,
            crossfire_bonus,
        };
    }

    // --- 4. Environmental Salvage-Aftermath Dread Sparks -----------------------------------------

    fn step_salvage_aftermath_sparks(
        &mut self,
        dt: f32,
        ctx: &BaseDeathtrapContext,
        scene: &mut Scene,
    ) {
        self.salvage_spark_cd_s -= dt;
        if self.salvage_spark_cd_s > 0.0 {
            return;
        }
        self.salvage_spark_cd_s = 3.2 + self.rng_f32() * 2.8;
        let focus = ctx
            .party_members
            .first()
            .map(|m| m.pos)
            .unwrap_or(ctx.camera_pos);

        for offset in 0..SALVAGE_AFTERMATH_SPARK_SITES.len() {
            let idx = (self.salvage_spark_cursor + offset) % SALVAGE_AFTERMATH_SPARK_SITES.len();
            let site = Vec3::from(SALVAGE_AFTERMATH_SPARK_SITES[idx]);
            if (site - focus).length() <= 28.0 {
                self.salvage_spark_cursor = (idx + 1) % SALVAGE_AFTERMATH_SPARK_SITES.len();
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: VFX_SPARKS_LARGE,
                    once: true,
                    on: On::Point(site),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
                sound_calls::push(Call::OneShot {
                    sound: SFX_CONDUIT_SPARK.to_string(),
                    at: site.to_array(),
                    group: 13,
                    pitch: 0.25 + self.rng_f32() * 0.20,
                });
                break;
            }
        }
    }

    // --- Deterministic PRNG ----------------------------------------------------------------------

    #[inline]
    fn rng_u32(&mut self) -> u32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        x
    }

    #[inline]
    fn rng_f32(&mut self) -> f32 {
        (self.rng_u32() & 0x00ff_ffff) as f32 / 16_777_215.0
    }
}

// --- Shared Geometry, Texture & Scene Helper Functions -------------------------------------------

fn resolve_unit_muzzle(scene: &Scene, unit: &BaseDefenseUnitInput) -> Vec3 {
    if let Some(inst_idx) = unit.scene_inst
        && let Some(inst) = scene.instances.get(inst_idx)
    {
        for hook in ["rbullet", "lbullet", "handconjure", "headconjure", "impact"] {
            if let Some(node_idx) = inst.model.find(hook)
                && let Some(m) = inst.world.get(node_idx)
            {
                let p = m.w_axis.truncate();
                if p.is_finite() && (p - unit.pos).length() <= 6.0 {
                    return p;
                }
            }
        }
    }
    let fwd = Vec2::new(-unit.facing.sin(), unit.facing.cos());
    let z_off = if unit.is_turret { 0.85 } else { 1.45 };
    unit.pos + Vec3::new(fwd.x * 0.75, fwd.y * 0.75, z_off)
}

fn billboard_orientation(pos: Vec3, target: Vec3, roll_rad: f32) -> Quat {
    let z_axis = (target - pos).normalize_or_zero();
    let z_axis = if z_axis.length_squared() > 1e-4 {
        z_axis
    } else {
        Vec3::Y
    };
    let up_ref = if z_axis.z.abs() > 0.96 { Vec3::Y } else { Vec3::Z };
    let x_axis = up_ref.cross(z_axis).normalize_or_zero();
    let y_axis = z_axis.cross(x_axis).normalize_or_zero();
    let base = Quat::from_mat3(&glam::Mat3::from_cols(x_axis, y_axis, z_axis));
    base * Quat::from_rotation_z(roll_rad)
}

/// Aligns a unit-length mesh extending along local `+Y` (`-0.5..+0.5`) with world unit direction `dir`.
fn beam_orientation(dir: Vec3) -> Quat {
    let fwd = dir.normalize_or_zero();
    let fwd = if fwd.length_squared() > 1e-4 {
        fwd
    } else {
        Vec3::Y
    };
    let up_ref = if fwd.z.abs() > 0.96 { Vec3::X } else { Vec3::Z };
    let right = fwd.cross(up_ref).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    Quat::from_mat3(&glam::Mat3::from_cols(right, fwd, up))
}

fn segment_point_dist_sq(a: Vec3, b: Vec3, p: Vec3) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-6 {
        return (p - a).length_squared();
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let closest = a + ab * t;
    (p - closest).length_squared()
}

fn spawn_pooled_vfx_mesh(
    scene: &mut Scene,
    name: &str,
    geometry: Rc<Geometry>,
    material: Material,
) -> PoolSlot {
    let inst_idx = scene.instances.len();
    let root = Node {
        flags: NODE_HEADER,
        supernode: 0,
        name_index: 0,
        name: name.to_string(),
        parent: None,
        children: Vec::new(),
        position: [0.0; 3],
        orientation: [1.0, 0.0, 0.0, 0.0],
        controllers: Vec::new(),
        part: Part::None,
    };
    let model = Rc::new(Model {
        game: Game::Kotor2,
        function_pointers: Game::KOTOR2_MODEL,
        name: name.to_string(),
        classification: 0,
        subclassification: 0,
        unknown: 0,
        affected_by_fog: false,
        node_count: 1,
        child_model_count: 0,
        bounding_box: [[-4.0; 3], [4.0; 3]],
        radius: 6.0,
        animation_scale: 1.0,
        supermodel: None,
        head_root: None,
        mdx_offset: 0,
        mdx_size: 0,
        names: vec![name.to_string()],
        nodes: vec![root],
        animations: Vec::new(),
    });
    let rest = Pose::rest(&model);
    let rest_model = vec![Mat4::IDENTITY];
    let gob = GobInfo::new(&model, &rest.local, false);

    scene.instances.push(Instance {
        placed: Placed {
            kind: ObjectKind::Room,
            object: None,
            model: name.to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: name.to_string(),
            weapons: Vec::new(),
            client: None,
        },
        model: model.clone(),
        chain: vec![model],
        chain_scales: vec![1.0],
        stunt_chain: Vec::new(),
        stunt_scales: Vec::new(),
        visual_slide: None,
        base: Mat4::IDENTITY,
        attach: None,
        animations: Vec::new(),
        started: 0.0,
        clock: 0.0,
        rate: 1.0,
        weight: 1.0,
        transition: 0.0,
        once: false,
        pose: Some(rest.clone()),
        overlay: None,
        then: None,
        world: vec![Mat4::IDENTITY],
        model_space: rest_model.clone(),
        skin_local: Vec::new(),
        rest_model,
        rest,
        chunk_of: None,
        scale: 1.0,
        gob_sphere: 8.0,
        client: None,
        gob,
        gob_node: false,
        hidden: true,
        unrendered: false,
        force_visible: true,
        attach_mode: 0,
        pins: Vec::new(),
        pin_points: Vec::new(),
        out_of_place: false,
        anim_base: crate::animbase::AnimBase::default(),
        gob_state: crate::animbase::GobState::default(),
        sight: crate::scene_rooms::Occlusion::default(),
        tilt_up: Vec3::Z,
        hit_cache: std::cell::OnceCell::new(),
        external_control: false,
        trauma: CreatureTrauma::default(),
        severed_limb: None,
        hit_recoil: None,
    });

    let item_idx = scene.items.len();
    scene.items.push(DrawItem {
        instance: inst_idx,
        node: 0,
        name: name.to_string(),
        geometry,
        skin: None,
        material,
        is_object: false,
        tweak: None,
        affected_by_fog: true,
        grass: None,
        dangly: None,
        is_skybox_bg: false,
    });

    PoolSlot {
        inst: inst_idx,
        item: item_idx,
    }
}

fn hide_pool_slot(scene: &mut Scene, slot: PoolSlot) {
    if let Some(inst) = scene.instances.get_mut(slot.inst) {
        inst.hidden = true;
    }
}

fn update_pool_slot(
    scene: &mut Scene,
    slot: PoolSlot,
    transform: Mat4,
    diffuse: Vec3,
    self_illum: Vec3,
    alpha: f32,
    boost: f32,
) {
    if let Some(inst) = scene.instances.get_mut(slot.inst) {
        inst.hidden = false;
        inst.base = transform;
        if let Some(w0) = inst.world.first_mut() {
            *w0 = transform;
        }
    }
    if let Some(item) = scene.items.get_mut(slot.item) {
        item.material.diffuse = diffuse;
        item.material.self_illum = self_illum;
        item.material.alpha = alpha;
        item.material.neon_emissive_boost = boost;
    }
}

/// Unit camera-facing XY quad (`-0.5..+0.5`) with normal `+Z`.
fn build_unit_billboard_quad() -> Geometry {
    Geometry {
        positions: vec![
            [-0.5, -0.5, 0.0],
            [0.5, -0.5, 0.0],
            [0.5, 0.5, 0.0],
            [-0.5, 0.5, 0.0],
        ],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        uv1: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// Crossed two-plane 3D beam (`Y = -0.5..+0.5`, width `1.0` in X and Z) so laser targeting beams
/// and blaster bolts stay razor-visible from every viewing elevation and flank angle!
fn build_unit_beam_cross_mesh() -> Geometry {
    Geometry {
        positions: vec![
            // Horizontal strip in XY plane
            [-0.5, -0.5, 0.0],
            [0.5, -0.5, 0.0],
            [0.5, 0.5, 0.0],
            [-0.5, 0.5, 0.0],
            // Vertical strip in YZ plane
            [0.0, -0.5, -0.5],
            [0.0, -0.5, 0.5],
            [0.0, 0.5, 0.5],
            [0.0, 0.5, -0.5],
        ],
        normals: vec![
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ],
        uv0: vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ],
        uv1: vec![[0.0, 0.0]; 8],
        indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
    }
}

/// Procedural `128x128` silky radial-Gaussian toxic cloud puff texture (strictly `alpha = 0`
/// by `r = 0.84`, leaving a 16% zero-alpha margin inside every quad edge -> ZERO clipped scraps!).
fn build_toxic_gas_cloud_texture() -> LoadedTexture {
    const W: u32 = 128;
    const H: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    // Five compact overlapping vapor lobes strictly inside `r <= 0.62`.
    const LOBES: [(f32, f32, f32, f32); 5] = [
        (0.00, 0.00, 0.42, 0.80),
        (-0.14, 0.10, 0.28, 0.58),
        (0.15, 0.07, 0.28, 0.56),
        (-0.09, -0.12, 0.26, 0.52),
        (0.12, -0.11, 0.25, 0.48),
    ];

    for y in 0..H {
        let ny = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        for x in 0..W {
            let nx = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let r_outer = (nx * nx + ny * ny).sqrt();
            // Smooth Gaussian + cubic Hermite zero cutoff by r = 0.84 -> 0% rectangular edge bleed!
            let t_edge = ((r_outer - 0.34) / 0.50).clamp(0.0, 1.0);
            let edge_mask = (1.0 - t_edge * t_edge * (3.0 - 2.0 * t_edge))
                * (-(r_outer / 0.58).powi(2)).exp();

            let mut density = 0.0f32;
            for &(lx, ly, lr, lw) in &LOBES {
                let d = ((nx - lx).powi(2) + (ny - ly).powi(2)).sqrt() / lr;
                if d < 1.0 {
                    let s = 1.0 - d * d;
                    density += s * s * lw;
                }
            }
            let wisp = 0.80
                + 0.12 * (nx * 6.5 + ny * 4.8).sin()
                + 0.08 * (nx * 11.0 - ny * 9.8).cos();
            let a = (density * wisp * edge_mask).clamp(0.0, 1.0);

            let core = (1.0 - (r_outer / 0.84).min(1.0)).powf(1.2);
            let r = (132.0 + 76.0 * core).clamp(0.0, 212.0) as u8;
            let g = (182.0 + 38.0 * core).clamp(0.0, 224.0) as u8;
            let b = (38.0 + 34.0 * core).clamp(0.0, 140.0) as u8;
            let alpha = (a * 220.0).clamp(0.0, 255.0) as u8;

            let i = ((y * W + x) * 4) as usize;
            rgba[i] = r;
            rgba[i + 1] = g;
            rgba[i + 2] = b;
            rgba[i + 3] = alpha;
        }
    }
    make_rgba_loaded_texture("pr_232_toxic_gas_cloud", W, H, rgba)
}

/// Procedural `64x32` glowing hot-core laser sightline texture (white-hot center, red halo).
fn build_laser_beam_texture() -> LoadedTexture {
    const W: u32 = 64;
    const H: u32 = 32;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let v = (y as f32 + 0.5) / H as f32;
        let end_fade = (v * 8.0).min(1.0) * ((1.0 - v) * 8.0).min(1.0);
        for x in 0..W {
            let u = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let d = u.abs();
            let core = (1.0 - (d / 0.28).min(1.0)).powf(1.6);
            let halo = (1.0 - d).powf(2.2);
            let alpha = (halo * end_fade).clamp(0.0, 1.0);
            let r = 255u8;
            let g = (60.0 + 195.0 * core).clamp(0.0, 255.0) as u8;
            let b = (36.0 + 219.0 * core).clamp(0.0, 255.0) as u8;
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = r;
            rgba[i + 1] = g;
            rgba[i + 2] = b;
            rgba[i + 3] = (alpha * 255.0) as u8;
        }
    }
    make_rgba_loaded_texture("pr_232_target_laser", W, H, rgba)
}

/// Procedural `64x64` luminous Star Wars blaster bolt texture (white core, bright tapered sheath).
fn build_blaster_bolt_texture() -> LoadedTexture {
    const W: u32 = 64;
    const H: u32 = 64;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let ny = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        let len_falloff = (1.0 - ny * ny).max(0.0).powf(0.8);
        for x in 0..W {
            let nx = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let rad = nx.abs();
            let core = (1.0 - (rad / 0.34).min(1.0)).powf(1.5) * len_falloff;
            let glow = (1.0 - rad).max(0.0).powf(2.0) * len_falloff;
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = (140.0 + 115.0 * core).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (120.0 + 135.0 * core).clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (glow * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    make_rgba_loaded_texture("pr_232_crossfire_bolt", W, H, rgba)
}

// --- Comprehensive Unit Tests (`cargo test -p tsl-render telos_base`) ----------------------------

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    fn test_scene_with_room_light() -> Scene {
        let mut scene = Scene::blank();
        // Push one minimal room anchor instance so Scene::lights owner=0 is valid.
        let _ = spawn_pooled_vfx_mesh(
            &mut scene,
            "232tel01",
            Rc::new(build_unit_billboard_quad()),
            Material::default(),
        );
        scene.lights.push(Light {
            position: Vec3::new(-4.9, 29.6, 10.5),
            colour: Vec3::new(0.65, 0.72, 0.78),
            plain: Vec3::new(0.65, 0.72, 0.78),
            radius: 18.0,
            lights_objects: true,
            affect_dynamic: true,
            dynamic_type: true,
            owner: 0,
            base: (Vec3::new(0.65, 0.72, 0.78), 18.0, 1.0),
            ..Light::default()
        });
        scene
    }

    fn party_member(sim_id: u32, pos: Vec3, is_droid: bool, poison_immune: bool) -> PartyMemberInput {
        PartyMemberInput {
            sim_id,
            pos,
            is_droid,
            is_alive: true,
            poison_immune,
            is_deflecting: false,
            hp: 120,
            max_hp: 120,
        }
    }

    #[test]
    fn telos_base_all_36_canonical_gas_vents_and_8_chambers_registered() {
        assert_eq!(GAS_CHAMBERS.len(), 8);
        let total_nozzles: usize = GAS_CHAMBERS.iter().map(|c| c.nozzles.len()).sum();
        assert_eq!(total_nozzles, 36, "232tel.git has 36 G_T_TRAP012 gas vents across 8 chambers");
        assert_eq!(
            TelosBaseDeathtrapState::chamber_at(Vec3::new(-4.9, 80.5, BASE_DECK_Z)),
            Some(GasChamberId::AirlockChamberA)
        );
        assert_eq!(
            TelosBaseDeathtrapState::chamber_at(Vec3::new(68.5, 180.0, BASE_DECK_Z)),
            Some(GasChamberId::AirlockChamberB)
        );
        assert_eq!(
            TelosBaseDeathtrapState::chamber_at(Vec3::new(-72.7, 181.8, BASE_DECK_Z)),
            Some(GasChamberId::AirlockChamberC)
        );
    }

    #[test]
    fn telos_base_noop_outside_232tel() {
        let mut state = TelosBaseDeathtrapState::new();
        let mut scene = test_scene_with_room_light();
        let initial_items = scene.items.len();
        let ctx = BaseDeathtrapContext {
            module_name: "231tel".to_string(),
            party_members: vec![party_member(1, Vec3::new(-4.9, 29.6, BASE_DECK_Z), false, false)],
            ..BaseDeathtrapContext::default()
        };
        let actions = state.update(0.2, &ctx, &mut scene);
        assert!(actions.is_empty());
        assert_eq!(scene.items.len(), initial_items);
        assert_eq!(state.active_gas_chamber_count(), 0);
    }

    #[test]
    fn telos_base_poison_gas_deals_damage_spawns_plumes_and_respects_security_purge() {
        let mut state = TelosBaseDeathtrapState::new();
        let mut scene = test_scene_with_room_light();

        // Exile (vulnerable), T3-M4 (droid -> immune), Kreia (poison_immune -> immune) in Entry Killbox!
        let mut ctx = BaseDeathtrapContext {
            module_name: "232tel".to_string(),
            security_gas_disabled: false,
            camera_pos: Vec3::new(-4.9, 20.0, 8.8),
            party_members: vec![
                party_member(10, Vec3::new(-4.9, 29.6, BASE_DECK_Z), false, false),
                party_member(11, Vec3::new(-4.5, 29.6, BASE_DECK_Z), true, false),
                party_member(12, Vec3::new(-5.3, 29.6, BASE_DECK_Z), false, true),
            ],
            ..BaseDeathtrapContext::default()
        };

        let mut damage_events = Vec::new();
        for _ in 0..18 {
            let acts = state.update(0.1, &ctx, &mut scene);
            for a in acts {
                if let BaseDeathtrapAction::ApplyPoisonGasDamage { .. } = a {
                    damage_events.push(a);
                }
            }
        }

        assert_eq!(state.active_gas_chamber_count(), 8);
        assert!(state.active_gas_plume_count() > 0, "active gas vents must spawn visible 3D plumes");
        assert_eq!(damage_events.len(), 1, "1.8s at 1.5s cadence must fire exactly 1 poison gas tick");
        assert_eq!(
            damage_events[0],
            BaseDeathtrapAction::ApplyPoisonGasDamage {
                target_sim_id: 10,
                damage: GAS_BASE_TICK_DAMAGE,
                poison_duration_s: GAS_POISON_DOT_DURATION_S,
                chamber: GasChamberId::EntryTurretKillbox,
                sealed_airlock: false,
            }
        );

        // Now slice Security (`pnltel002` -> `a_destroy_traps`): gas purges cleanly & stops damaging!
        ctx.security_gas_disabled = true;
        let mut saw_purge_banner = false;
        let mut post_purge_damage = 0usize;
        for _ in 0..25 {
            let acts = state.update(0.1, &ctx, &mut scene);
            for a in acts {
                match a {
                    BaseDeathtrapAction::HudAlert { text, .. } if text.contains("PURGED") => {
                        saw_purge_banner = true;
                    }
                    BaseDeathtrapAction::ApplyPoisonGasDamage { .. } => {
                        post_purge_damage += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(state.is_gas_purged());
        assert!(saw_purge_banner);
        assert_eq!(state.active_gas_chamber_count(), 0);
        assert_eq!(post_purge_damage, 0, "purged gas vents must deal zero further gas damage");
        assert_eq!(
            state.active_gas_plume_count(),
            0,
            "gas plumes must fully dissipate after purge duration"
        );
    }

    #[test]
    fn telos_base_sealed_airlock_chamber_escalates_gas_lethality() {
        let mut state = TelosBaseDeathtrapState::new();
        let mut scene = test_scene_with_room_light();

        let ctx = BaseDeathtrapContext {
            module_name: "232tel".to_string(),
            security_gas_disabled: false,
            airlock_doors: vec![
                AirlockDoorInput { tag: "TelosDoor3A1".into(), is_closed: true },
                AirlockDoorInput { tag: "TelosDoor3A2".into(), is_closed: true },
            ],
            party_members: vec![party_member(20, Vec3::new(-4.9, 80.5, BASE_DECK_Z), false, false)],
            camera_pos: Vec3::new(-4.9, 76.0, 8.8),
            ..BaseDeathtrapContext::default()
        };

        let mut sealed_tick = None;
        for _ in 0..17 {
            for a in state.update(0.1, &ctx, &mut scene) {
                if let BaseDeathtrapAction::ApplyPoisonGasDamage {
                    damage,
                    sealed_airlock,
                    chamber,
                    ..
                } = a
                {
                    sealed_tick = Some((damage, sealed_airlock, chamber));
                }
            }
        }
        assert_eq!(
            sealed_tick,
            Some((GAS_SEALED_TICK_DAMAGE, true, GasChamberId::AirlockChamberA))
        );
    }

    #[test]
    fn telos_base_generator_power_up_awakens_surviving_dormant_droids_and_respects_sabotage() {
        let mut state = TelosBaseDeathtrapState::new();
        let mut scene = test_scene_with_room_light();

        let mut ctx = BaseDeathtrapContext {
            module_name: "232tel".to_string(),
            reactor_online: false,
            turrets_a_active: false, // Player disabled TurretA1 at TermSA -> must stay off!
            security_gas_disabled: true,
            party_members: vec![party_member(1, Vec3::new(-68.0, 115.0, BASE_DECK_Z), false, false)],
            camera_pos: Vec3::new(-68.0, 110.0, 8.8),
            defenses: vec![
                // Dormant TurretI -> MUST awaken!
                BaseDefenseUnitInput {
                    sim_id: 101,
                    scene_inst: None,
                    tag: "TurretI".into(),
                    resref: "g_trttel010".into(),
                    pos: Vec3::new(-65.26, 140.87, BASE_DECK_Z),
                    facing: 0.0,
                    is_turret: true,
                    is_ion_weapon: false,
                    is_hostile: false,
                    is_alive: true,
                    is_dormant: true,
                    is_tank_droid: false,
                },
                // Surviving dormant g_drd_inact -> MUST awaken with WP_tdroid2_07 rally!
                BaseDefenseUnitInput {
                    sim_id: 102,
                    scene_inst: None,
                    tag: "g_drd_inact".into(),
                    resref: "g_drdtelmil004".into(),
                    pos: Vec3::new(-3.71, 208.90, BASE_DECK_Z),
                    facing: 0.0,
                    is_turret: false,
                    is_ion_weapon: false,
                    is_hostile: false,
                    is_alive: true,
                    is_dormant: true,
                    is_tank_droid: false,
                },
                // Overloaded dead g_drd_inact (via TermB1 a_drd_boom) -> MUST NOT awaken!
                BaseDefenseUnitInput {
                    sim_id: 103,
                    scene_inst: None,
                    tag: "g_drd_inact".into(),
                    resref: "g_drdtelmil004".into(),
                    pos: Vec3::new(9.61, 208.89, BASE_DECK_Z),
                    facing: 0.0,
                    is_turret: false,
                    is_ion_weapon: false,
                    is_hostile: false,
                    is_alive: false,
                    is_dormant: true,
                    is_tank_droid: false,
                },
                // Disabled TurretA1 (turrets_a_active == false) -> MUST respect TermSA!
                BaseDefenseUnitInput {
                    sim_id: 104,
                    scene_inst: None,
                    tag: "TurretA1".into(),
                    resref: "g_trttel006".into(),
                    pos: Vec3::new(-11.94, 29.60, BASE_DECK_Z),
                    facing: 0.0,
                    is_turret: true,
                    is_ion_weapon: false,
                    is_hostile: false,
                    is_alive: true,
                    is_dormant: true,
                    is_tank_droid: false,
                },
                // Tank Droid boss -> MUST awaken with hangar WP_DrdTank_08 rally!
                BaseDefenseUnitInput {
                    sim_id: 105,
                    scene_inst: None,
                    tag: "DrdTank".into(),
                    resref: "c_drdmkfour001".into(),
                    pos: Vec3::new(68.62, 64.81, BASE_DECK_Z),
                    facing: 0.0,
                    is_turret: false,
                    is_ion_weapon: false,
                    is_hostile: false,
                    is_alive: true,
                    is_dormant: true,
                    is_tank_droid: true,
                },
            ],
            ..BaseDeathtrapContext::default()
        };

        // Frame 0: generator still offline.
        let acts0 = state.update(0.1, &ctx, &mut scene);
        assert_eq!(state.power_surge_phase(), PowerSurgePhase::Offline);
        assert!(acts0.is_empty());

        // Turn on generator (`232TEL_Reactor = 1`) and step through full 5.8s surge sequence!
        ctx.reactor_online = true;
        let mut phases_seen = Vec::new();
        let mut awakened_ids = Vec::new();
        let mut unlocked_doors = Vec::new();
        let mut saw_shake = false;

        for _ in 0..58 {
            let acts = state.update(0.1, &ctx, &mut scene);
            if phases_seen.last() != Some(&state.power_surge_phase()) {
                phases_seen.push(state.power_surge_phase());
            }
            for a in acts {
                match a {
                    BaseDeathtrapAction::ActivateDefenseUnit { sim_id, .. } => {
                        awakened_ids.push(sim_id);
                    }
                    BaseDeathtrapAction::UnlockSecurityDoor { door_tag } => {
                        unlocked_doors.push(door_tag);
                    }
                    BaseDeathtrapAction::CameraShake { .. } => saw_shake = true,
                    _ => {}
                }
            }
        }

        assert!(saw_shake, "generator ignition must emit a camera shake impulse");
        assert_eq!(
            phases_seen,
            vec![
                PowerSurgePhase::IgnitionSpikes,
                PowerSurgePhase::SecurityKlaxon,
                PowerSurgePhase::FullAwakening,
                PowerSurgePhase::CombatAlertActive,
            ]
        );
        assert_eq!(awakened_ids, vec![101, 102, 105]);
        assert!(unlocked_doors.contains(&"TelosDoor3T"));
        assert!(unlocked_doors.contains(&"TelosDoor3U"));
    }

    #[test]
    fn telos_base_turret_crossfire_targeting_lasers_and_hits_fire_cleanly() {
        let mut state = TelosBaseDeathtrapState::new();
        let mut scene = test_scene_with_room_light();

        // Two hostile shielded turrets flanking the player at >90 degrees in Workbench Room!
        let ctx = BaseDeathtrapContext {
            module_name: "232tel".to_string(),
            security_gas_disabled: true,
            party_members: vec![party_member(50, Vec3::new(36.6, 97.0, BASE_DECK_Z), false, false)],
            camera_pos: Vec3::new(36.6, 90.0, 9.0),
            defenses: vec![
                BaseDefenseUnitInput {
                    sim_id: 201,
                    scene_inst: None,
                    tag: "g_trttel002".into(),
                    resref: "g_trttel002".into(),
                    pos: Vec3::new(31.82, 104.57, BASE_DECK_Z),
                    facing: 0.0,
                    is_turret: true,
                    is_ion_weapon: false,
                    is_hostile: true,
                    is_alive: true,
                    is_dormant: false,
                    is_tank_droid: false,
                },
                BaseDefenseUnitInput {
                    sim_id: 202,
                    scene_inst: None,
                    tag: "g_trttel002".into(),
                    resref: "g_trttel002".into(),
                    pos: Vec3::new(41.41, 89.60, BASE_DECK_Z),
                    facing: PI,
                    is_turret: true,
                    is_ion_weapon: true,
                    is_hostile: true,
                    is_alive: true,
                    is_dormant: false,
                    is_tank_droid: false,
                },
            ],
            ..BaseDeathtrapContext::default()
        };

        let mut saw_targeting_laser = false;
        let mut crossfire_hits = Vec::new();
        for _ in 0..50 {
            let acts = state.update(0.05, &ctx, &mut scene);
            if state.active_targeting_laser_count() > 0 {
                saw_targeting_laser = true;
            }
            for a in acts {
                if let BaseDeathtrapAction::ApplyCrossfireHit { .. } = a {
                    crossfire_hits.push(a);
                }
            }
        }

        assert!(state.is_crossfire_active(), "opposing turrets must establish Crossfire lock");
        assert!(saw_targeting_laser, "turrets must telegraph with 3D laser targeting beams");
        assert!(
            !crossfire_hits.is_empty(),
            "coordinated turret bursts must launch real bolts that strike the target"
        );
        assert!(
            crossfire_hits.iter().any(|h| matches!(
                h,
                BaseDeathtrapAction::ApplyCrossfireHit { crossfire_bonus: true, .. }
            ))
        );
    }

    #[test]
    fn telos_base_crossfire_angle_geometry_threshold() {
        let target = Vec3::new(0.0, 0.0, BASE_DECK_Z);
        let a = Vec3::new(10.0, 0.0, BASE_DECK_Z);
        let narrow = Vec3::new(9.5, 3.0, BASE_DECK_Z); // ~17 deg -> NOT crossfire
        let flank = Vec3::new(0.0, 10.0, BASE_DECK_Z); // 90 deg -> CROSSFIRE
        assert!(!TelosBaseDeathtrapState::is_crossfire_angle(a, narrow, target));
        assert!(TelosBaseDeathtrapState::is_crossfire_angle(a, flank, target));
    }

    #[test]
    fn telos_base_lingering_poison_dot_ticks_after_exit_and_alerts_contain_zero_spoilers() {
        let mut state = TelosBaseDeathtrapState::new();
        let mut scene = test_scene_with_room_light();

        // Step inside Entry Vestibule gas chamber until poisoned, then step cleanly outside.
        let mut ctx = BaseDeathtrapContext {
            module_name: "232tel".to_string(),
            security_gas_disabled: false,
            live_gas_trap_positions: Some(vec![Vec3::new(-5.97, 0.44, BASE_DECK_Z)]),
            party_members: vec![party_member(77, Vec3::new(-4.9, -0.7, BASE_DECK_Z), false, false)],
            camera_pos: Vec3::new(-4.9, -5.0, 8.8),
            ..BaseDeathtrapContext::default()
        };

        let mut all_banners = Vec::new();
        for _ in 0..18 {
            for a in state.update(0.1, &ctx, &mut scene) {
                if let BaseDeathtrapAction::HudAlert { text, .. } = a {
                    all_banners.push(text);
                }
            }
        }
        // Only Entry Vestibule had a live trap in `live_gas_trap_positions`.
        assert_eq!(state.active_gas_chamber_count(), 1);

        // Step safely outside the gas chamber: lingering Poisoned DoT should tick (~3 ticks over 6s).
        ctx.party_members[0].pos = Vec3::new(-4.9, -8.0, BASE_DECK_Z);
        let mut dot_ticks = 0usize;
        for _ in 0..65 {
            for a in state.update(0.1, &ctx, &mut scene) {
                if let BaseDeathtrapAction::ApplyPoisonDotTick { target_sim_id: 77, damage, .. } = a {
                    assert_eq!(damage, GAS_POISON_DOT_DAMAGE);
                    dot_ticks += 1;
                }
            }
        }
        assert!(dot_ticks >= 2, "exiting active gas must tick lingering Poisoned DoT cleanly");

        // Zero late-game spoilers in any player-facing alert string!
        for b in &all_banners {
            let low = b.to_ascii_lowercase();
            assert!(!low.contains("hk-50") && !low.contains("factory"), "spoiler leaked: {b}");
        }
    }

    #[test]
    fn telos_base_deathtrap_source_is_pure_ascii() {
        assert!(
            include_str!("telos_base_deathtrap.rs").is_ascii(),
            "telos_base_deathtrap.rs must contain strictly pure ASCII bytes for KOTOR II bitmap fonts"
        );
    }
}
