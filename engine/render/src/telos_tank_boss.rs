//! Telos Military Base (`232tel`) — Super-Tough Tank Droid Boss Overhaul (`DrdTank` / `c_drdmkfour001`).
//!
//! Overhauls the Shuttle Hangar Tank Droid (`C_TankDroid`, `appearance.2da` row `557`) into a
//! formidable, unforgettable multi-phase mechanical boss fight while remaining 100% synced 1:1
//! with the live `tsl-sim` `DrdTank` creature entity (so killing it ALWAYS satisfies `tr_shuttle.ncs`
//! and unlocks `TelosShuttle` -> `235TEL` with ZERO quest softlocks!):
//!
//! - **Significantly Reinforced Boss Tuning & Armored Plating:**
//!   - Scaled boss HP (`520 + (pc_level.clamp(6, 20) - 6) * 35`, e.g. `590–765 HP` on Telos),
//!     high AC (`24` / `25` Enraged), heavy armored droid damage resistance (`0.50x - 8 DR` vs
//!     kinetic/physical, `0.65x - 5 DR` vs standard blasters, `0.35x` vs fire, `0.85x` vs saber),
//!     and rewarding counterplay vulnerabilities (`1.65x` Ion, `1.55x` Force Lightning, `1.80x`
//!     Stun/Disable/Destroy Droid -> builds an Overcharge Short-Circuit Stagger exposing `1.35x`
//!     punish damage!). Mind/Poison immune.
//!   - **Enraged Overdrive Phase (`<= 50% HP`):** Fiery crimson chassis overdrive surge, `0.75x`
//!     cooldowns, wider flamethrower sweep (`65° -> 95°`), heavier grenade carpet salvos (`2 -> 3`),
//!     and extended twin shoulder rapid-fire bursts (`6 -> 10` bolts).
//!
//! - **5 Unmistakable, Fairly Telegraphed, Mechanically Real Boss Attacks (Mapped to Exact
//!   `C_TankDroid.mdl` Hardpoint Sockets):**
//!   1. **Sweeping Flamethrower Cone** (`handconjure` chassis nozzle): `0.65 s` ignition telegraph
//!      -> roaring flame jet cone sweeping across close-to-mid targets (`44` pooled 3D flame jet
//!      sprites + moving dynamic flame light + Burn DoT + `v_bem_flamespray`).
//!   2. **Infinite Grenade Barrages** (`headconjure` / `RocketBarrel` dorsal mortar pod): truly
//!      unlimited rotating `Concussion -> Frag -> Plasma` salvos with high-visibility ballistic
//!      projectiles, color-coded **glowing ground telegraph impact rings** (`1.05–1.25 s` warning
//!      window so skilled players can dodge/reposition!), and authentic explosive blast VFX + AoE
//!      damage/stun/burn.
//!   3. **Heavy Ground-Stomp Shockwave** (`L_Heel`/`R_Heel` feet): anti-melee punish when party
//!      members hug the Tank Droid (`<= 4.4 m`) — `0.85 s` wind-up telegraph with expanding radial
//!      floor danger ring -> massive mechanical slam (`fs_stomp3` + `bf_large_metal` +
//!      `VFX_FNF_FORCE_WAVE`), double-layer expanding 3D dust/spark shockwave rings, heavy screen
//!      shake, AoE knockback, and brief stun.
//!   4. **Twin Rapid-Fire Shoulder Blaster Turrets** (`lbullet` & `rbullet` shoulder sockets):
//!      independent alternating Left/Right red laser cannon bursts (`6` / `10` bolts at `0.13 s`
//!      cadence = `~7.7 rps`) laying down punishing suppressing fire against ranged targets while
//!      honoring Jedi blaster deflection!
//!   5. **Heavy Repulsor Thrusters** (`L_Piston01top` & `R_Piston01top` rear-flank pods): when
//!      party members crowd close (`<= 4.8 m`) and thruster cooldown is ready (`13.5 s` Phase 1 /
//!      `10.5 s` Enraged), the multi-ton droid spools its hydraulics (`0.45 s` telegraph), blasts
//!      twin roaring Mach plasma cones + scorching deck exhaust wash across the hangar (clamped
//!      strictly inside `232tel14` bounds — never clipping `TelosDoor3T` or `TelosShuttle`), and
//!      slams down at range ready for suppressing fire!
//!
//! - **75% HP Awakened Golem Cutscene Hook & Post-Defeat Narrative Handoff:**
//!   - At `<= 75% HP` (strictly once per fight), cleanly pauses Tank Droid combat, clears active
//!     mid-flight hazards/telegraphs, holds `DrdTank` invulnerable in `AwakenedCutscenePaused`, and
//!     emits `TriggerAwakenedGolemCutscene` with exact `talkdummy`/`camerahook` optical POV coords.
//!   - `resume_from_awakened_cutscene` transitions cleanly into `Phase1HonorAwakened` (or
//!     `Phase2Enraged` if HP already crossed 50%), and defeat pairs `SyncBossDeath` with
//!     `NotifyBossDefeatedForNarrative` while preserving 100% `tr_shuttle.ncs` quest integrity.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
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

// --- Verified `232tel` Tank Droid Constants & Retail Audio/VFX ResRefs ---------------------------

pub const MODULE_TELOS_MILITARY_BASE: &str = "232tel";
pub const TAG_TANK_DROID: &str = "drdtank";
pub const RESREF_TANK_DROID: &str = "c_drdmkfour001";
pub const MODEL_TANK_DROID: &str = "c_tankdroid";

/// Canonical `232tel` Shuttle Hangar arena rectangle (`WP_DrdTank_01..08` patrol perimeter).
/// South boundary kept cleanly inside the Hangar (`Y >= 79.0`) so `DrdTank` NEVER clips into
/// `TelosDoor3T`'s bulkhead frame!
pub const HANGAR_ARENA_MIN_XY: [f32; 2] = [53.5, 79.0];
pub const HANGAR_ARENA_MAX_XY: [f32; 2] = [85.0, 115.0];
pub const HANGAR_FLOOR_Z: f32 = 6.88;
/// Shuttle hull center & horizontal keepout radius inside `232tel14` (`plc_tel_shuttle`).
pub const SHUTTLE_CENTER_XY: [f32; 2] = [68.57, 97.73];
pub const SHUTTLE_KEEPOUT_RADIUS_M: f32 = 7.4;

/// Exact rest-pose local weapon, thruster & optical hardpoints verified from `C_TankDroid.mdl` (`+Y` forward).
const FALLBACK_LOCAL_LBULLET: Vec3 = Vec3::new(-0.36, 1.82, 2.13);
const FALLBACK_LOCAL_RBULLET: Vec3 = Vec3::new(0.25, 1.84, 2.12);
const FALLBACK_LOCAL_FLAMER_NOZZLE: Vec3 = Vec3::new(0.0, 1.72, 2.46);
const FALLBACK_LOCAL_GRENADE_POD: Vec3 = Vec3::new(0.0, 1.46, 4.41);
/// Twin outboard flank repulsor/rocket pods (`L_Piston01top` & `R_Piston01top` in `C_TankDroid.mdl`,
/// positioned clear outside the torso at `|X| = 1.46 m` so gimballed thrust cones never clip the hull).
const FALLBACK_LOCAL_THRUSTER_FLANK_L: Vec3 = Vec3::new(-1.46, -0.72, 3.25);
const FALLBACK_LOCAL_THRUSTER_FLANK_R: Vec3 = Vec3::new(1.46, -0.72, 3.25);
/// Twin ventral underbelly hover-lift thrusters (`TankDroidBody` underside `Z_min = 1.29 m`).
const FALLBACK_LOCAL_THRUSTER_VENTRAL_L: Vec3 = Vec3::new(-0.72, -0.45, 1.32);
const FALLBACK_LOCAL_THRUSTER_VENTRAL_R: Vec3 = Vec3::new(0.72, -0.45, 1.32);
/// Optical sensor head POV (`camerahook` / `talkdummy` in `C_TankDroid.mdl`) for Force-Sight vision.
const FALLBACK_LOCAL_OPTIC_POV: Vec3 = Vec3::new(0.0, 0.874, 4.273);

/// Verified retail `visualeffects.2da` IDs.
const VFX_FLAME_IMPACT: u16 = 1039;
const VFX_OVERDRIVE_SHELL: u16 = 2062;
const VFX_FORCE_WAVE: u16 = 3001;
const VFX_GRENADE_FRAG: u16 = 3003;
const VFX_GRENADE_STUN: u16 = 3004;
const VFX_GRENADE_PLASMA: u16 = 3010;
const VFX_SPARKS_LARGE: u16 = 4003;
const VFX_BLASTER_DEFLECT: u16 = 4023;
const VFX_SPARKS_BLASTER: u16 = 4033;
const VFX_DROID_EXPLODE_1: u16 = 4034;
const VFX_DROID_EXPLODE_2: u16 = 4035;

/// Verified retail `sounds.bif` WAV resrefs.
const SFX_FLAME_IGNITE: &str = "pl_flameburst";
const SFX_FLAME_SPRAY: &str = "v_bem_flamespray";
const SFX_FLAME_HIT: &str = "v_imp_flame";
const SFX_GRENADE_TOSS: &str = "cs_grentoss";
const SFX_GRENADE_BEEP: &str = "cs_grenbeep";
const SFX_GRENADE_FRAG: &str = "cb_gr_fragment";
const SFX_GRENADE_STUN: &str = "cb_gr_stun";
const SFX_GRENADE_PLASMA: &str = "cb_gr_plasma";
const SFX_STOMP: [&str; 3] = ["fs_stomp1", "fs_stomp2", "fs_stomp3"];
const SFX_METAL_SLAM: &str = "bf_large_metal";
const SFX_SHOCKWAVE: &str = "v_imp_frcwave";
const SFX_SHOULDER_L: &str = "cb_sh_hvybl1";
const SFX_SHOULDER_R: &str = "cb_sh_pwrblast1";
const SFX_TANK_DAMAGE: &str = "c_drdtank_dam";
const SFX_TANK_DIE: &str = "c_drdtank_die";
const SFX_ENRAGE_SHIELD: &str = "gen_shieldredon";
const SFX_SHORT_CIRCUIT: &str = "cs_droidbreak";
const SFX_EXPLODE_1: &str = "v_drdexpld_01";
const SFX_EXPLODE_2: &str = "v_drdexpld_02";
/// `chitin.key` (`sounds.bif`)-verified heavy repulsor thruster & hydraulic WAVs.
const SFX_THRUSTER_SPOOL: &str = "amb_hydrolics_01";
const SFX_THRUSTER_VENT: &str = "pl_steamburst";
const SFX_THRUSTER_IGNITE: &str = "mgs_basethrust03";
const SFX_THRUSTER_ROCKET: &str = "cb_sh_rocket1";
const SFX_THRUSTER_BURN: &str = "mgs_colenthrst";
const SFX_THRUSTER_ROAR: &str = "mgs_thrustloop01";
const SFX_THRUSTER_LIFT: &str = "al_ot_shiprise";
const SFX_METAL_DROID: &str = "bf_large_droid";
const SFX_HONOR_SERVO: &str = "cs_droidactive";

/// Bounded 3D Scene VFX pool capacities.
pub const FLAME_PARTICLE_POOL_SIZE: usize = 72;
pub const GRENADE_POOL_SIZE: usize = 8;
pub const TELEGRAPH_RING_POOL_SIZE: usize = 10;
pub const SHOCKWAVE_RING_POOL_SIZE: usize = 4;
pub const BOSS_BOLT_POOL_SIZE: usize = 20;
/// 4 synchronized thruster cones: 2 colossal rear backplate jets + 2 ventral hover-lift jets.
pub const THRUSTER_JET_POOL_SIZE: usize = 4;
pub const THRUSTER_PLUME_POOL_SIZE: usize = 32;

/// Boss tuning constants.
pub const TANK_BASE_HP_LVL6: i32 = 520;
pub const TANK_HP_PER_LEVEL: i32 = 35;
pub const TANK_AC_PHASE1: i32 = 24;
pub const TANK_AC_ENRAGED: i32 = 25;
pub const TANK_OVERCHARGE_THRESHOLD: f32 = 140.0;
pub const TANK_OVERCHARGE_STAGGER_S: f32 = 2.8;
pub const TANK_STAGGER_PUNISH_MULT: f32 = 1.35;

/// Attack timing & geometry tuning constants.
pub const FLAMER_WINDUP_S: f32 = 0.65;
pub const FLAMER_SWEEP_S_P1: f32 = 1.90;
pub const FLAMER_SWEEP_S_P2: f32 = 2.25;
pub const FLAMER_RANGE_M: f32 = 9.8;
pub const FLAMER_CONE_HALF_WIDTH_DEG: f32 = 22.0;

pub const GRENADE_FLIGHT_MIN_S: f32 = 1.05;
pub const GRENADE_FLIGHT_MAX_S: f32 = 1.25;
pub const GRENADE_GRAVITY: f32 = 14.0;

pub const STOMP_TRIGGER_RANGE_M: f32 = 4.4;
pub const STOMP_WINDUP_S: f32 = 0.85;
pub const STOMP_RADIUS_P1: f32 = 5.6;
pub const STOMP_RADIUS_P2: f32 = 6.8;

pub const TURRET_WINDUP_S: f32 = 0.40;
pub const TURRET_BOLT_CADENCE_S: f32 = 0.13;
pub const TURRET_BOLT_SPEED_MPS: f32 = 28.0;
pub const TURRET_BURST_P1: u8 = 6;
pub const TURRET_BURST_P2: u8 = 10;

/// Safe `232tel14` landing rectangle for Heavy Repulsor Thrusters (`>= 3.0 m` inside bulkheads,
/// strictly north of `TelosDoor3T` at `[68.49, 72.28]`).
pub const THRUSTER_ARENA_MIN_XY: [f32; 2] = [53.5, 76.5];
pub const THRUSTER_ARENA_MAX_XY: [f32; 2] = [83.5, 114.5];

/// Heavy Repulsor Thrusters ("it takes a lot of thrust to reposition the beast!") tuning.
pub const THRUSTER_TRIGGER_RANGE_M: f32 = 4.8;
pub const THRUSTER_SPOOL_S: f32 = 0.45;
pub const THRUSTER_BURN_S: f32 = 0.95;
pub const THRUSTER_LAND_S: f32 = 0.30;
pub const THRUSTER_COOLDOWN_P1_S: f32 = 13.5;
pub const THRUSTER_COOLDOWN_P2_S: f32 = 10.5;
pub const THRUSTER_PEAK_LIFT_M: f32 = 1.15;
pub const THRUSTER_TARGET_DIST_M: f32 = 11.0;
pub const THRUSTER_MIN_TRAVEL_M: f32 = 3.5;
pub const THRUSTER_EXHAUST_RANGE_M: f32 = 3.8;

// --- Public Contracts (Damage Types, Phase/AI State, Input Snapshot, Emitted Actions) ------------

/// Incoming attack damage classification for the Tank Droid's heavy armor resistance table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TankDamageKind {
    KineticPhysical,
    StandardBlaster,
    FireThermal,
    Lightsaber,
    Ion,
    ForceLightning,
    DestroyDroid,
    MindOrPoison,
}

/// Result of resolving an incoming hit against the Tank Droid's armored hull plating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankDamageResolution {
    pub final_damage: i32,
    pub multiplier: f32,
    pub flat_dr_applied: i32,
    pub overcharge_added: f32,
    pub immune: bool,
    pub armor_stripped_punish: bool,
}

/// Grenade warhead family rotated infinitely by the Tank Droid's dorsal launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TankGrenadeKind {
    Concussion,
    Frag,
    Plasma,
}

impl TankGrenadeKind {
    pub fn next(self) -> Self {
        match self {
            Self::Concussion => Self::Frag,
            Self::Frag => Self::Plasma,
            Self::Plasma => Self::Concussion,
        }
    }

    pub fn blast_radius(self) -> f32 {
        match self {
            Self::Concussion => 3.8,
            Self::Frag => 3.9,
            Self::Plasma => 4.2,
        }
    }

    pub fn base_damage(self, enraged: bool) -> i32 {
        let boost = if enraged { 6 } else { 0 };
        match self {
            Self::Concussion => 18 + boost,
            Self::Frag => 28 + boost,
            Self::Plasma => 32 + boost,
        }
    }

    pub fn telegraph_color(self) -> Vec3 {
        match self {
            Self::Concussion => Vec3::new(0.22, 0.78, 1.0),
            Self::Frag => Vec3::new(1.0, 0.28, 0.10),
            Self::Plasma => Vec3::new(1.0, 0.18, 0.62),
        }
    }

    fn vfx_id(self) -> u16 {
        match self {
            Self::Concussion => VFX_GRENADE_STUN,
            Self::Frag => VFX_GRENADE_FRAG,
            Self::Plasma => VFX_GRENADE_PLASMA,
        }
    }

    fn explode_sfx(self) -> &'static str {
        match self {
            Self::Concussion => SFX_GRENADE_STUN,
            Self::Frag => SFX_GRENADE_FRAG,
            Self::Plasma => SFX_GRENADE_PLASMA,
        }
    }
}

/// High-level combat phase of the Tank Droid boss encounter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TankBossPhase {
    Dormant,
    Phase1Armored,
    /// Paused & invulnerable at `<= 75% HP` while the Awakened Golem Force-Sight cutscene plays.
    AwakenedCutscenePaused,
    /// Post-cutscene honorable combat phase (`75% -> 50% HP`) with heightened combat cadence.
    Phase1HonorAwakened,
    Phase2Enraged,
    Dead,
}

/// Discrete combat action currently executed by the Tank Droid boss state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TankAttackKind {
    Flamethrower,
    GrenadeBarrage,
    GroundStomp,
    TwinShoulderTurrets,
    RepulsorThrusters,
}

/// Live party target snapshot evaluated by the Tank Droid boss AI.
#[derive(Clone, Debug)]
pub struct TankPartyTarget {
    pub sim_id: u32,
    pub pos: Vec3,
    pub is_alive: bool,
    pub is_deflecting: bool,
    pub is_evading: bool,
}

/// Live sim snapshot of the real `DrdTank` entity in `232tel`.
#[derive(Clone, Debug)]
pub struct TankBossSimInput {
    pub module_name: String,
    pub sim_id: u32,
    pub scene_inst: Option<usize>,
    pub tag: String,
    pub resref: String,
    pub model_name: String,
    pub pos: Vec3,
    pub facing: f32,
    pub is_hostile: bool,
    pub is_alive: bool,
    /// Optional external sim HP read (used only if external scripts damage `DrdTank` directly).
    pub sim_current_hp: Option<i32>,
    pub pc_level: i32,
    pub camera_pos: Vec3,
    pub party: Vec<TankPartyTarget>,
}

/// Authoritative combat/sim/HUD actions emitted by `TelosTankBossState::update` & `on_damaged`.
#[derive(Clone, Debug, PartialEq)]
pub enum TankBossAction {
    /// Syncs the reinforced boss `(hp, max_hp, ac)` back onto the real `DrdTank` sim entity.
    SyncBossStats {
        sim_id: u32,
        hp: i32,
        max_hp: i32,
        ac: i32,
        enraged: bool,
    },
    /// Updates the Tank Droid's world transform/facing & requests a `C_TankDroid.mdl` animation clip.
    SyncBossPose {
        sim_id: u32,
        pos: Vec3,
        facing: f32,
        anim_clip: &'static str,
    },
    /// Syncs authoritative death to `DrdTank` in `tsl-sim` so `tr_shuttle.ncs` unlocks `TelosShuttle`!
    SyncBossDeath {
        sim_id: u32,
    },
    /// Fires strictly ONCE when `DrdTank` crosses `<= 75% HP`, cleanly pausing boss combat & hazards
    /// so `telos_tank_golem_narrative.rs` can run the Awakened Golem Force-Sight vision cutscene.
    TriggerAwakenedGolemCutscene {
        sim_id: u32,
        boss_pos: Vec3,
        boss_facing: f32,
        boss_hp_frac: f32,
        optical_pov_pos: Vec3,
    },
    /// Paired with `SyncBossDeath` on defeat so Kreia's post-defeat confrontation triggers cleanly
    /// without ever blocking `tr_shuttle.ncs` / `TelosShuttle`.
    NotifyBossDefeatedForNarrative {
        sim_id: u32,
        boss_pos: Vec3,
        honor_awakened: bool,
    },
    /// Scorching plasma exhaust wash hit when the Tank Droid fires its heavy repulsor thrusters.
    ApplyThrusterExhaustHit {
        target_sim_id: u32,
        damage: i32,
        burn_duration_s: f32,
        push_vel: Vec3,
    },
    /// Sweeping flamethrower cone hit + lingering burn DoT.
    ApplyFlamethrowerHit {
        target_sim_id: u32,
        damage: i32,
        burn_duration_s: f32,
    },
    /// Periodic fire/plasma burn DoT tick on a burning party member.
    ApplyBurnDotTick {
        target_sim_id: u32,
        damage: i32,
        remaining_s: f32,
    },
    /// Infinite grenade launcher blast hit (Concussion stun / Frag knockback / Plasma burn).
    ApplyGrenadeExplosionHit {
        target_sim_id: u32,
        kind: TankGrenadeKind,
        damage: i32,
        stun_s: f32,
        burn_duration_s: f32,
        knockback_vel: Vec3,
    },
    /// Heavy Ground-Stomp shockwave anti-melee slam (damage + radial knockback + stun).
    ApplyGroundStompHit {
        target_sim_id: u32,
        damage: i32,
        stun_s: f32,
        knockback_vel: Vec3,
    },
    /// Twin Rapid-Fire Shoulder Blaster Turret laser bolt hit.
    ApplyShoulderBoltHit {
        target_sim_id: u32,
        damage: i32,
        from_left_shoulder: bool,
    },
    /// Emitted when an actively deflecting Jedi reflects a shoulder turret bolt.
    ShoulderBoltDeflected {
        target_sim_id: u32,
        impact_pos: Vec3,
        from_left_shoulder: bool,
    },
    /// Directional camera shake impulse (stomp slam, grenade blast, overdrive shift, core explosion).
    CameraShake {
        origin: Vec3,
        amplitude_m: f32,
        duration_s: f32,
    },
    /// Diegetic boss callout / telegraph HUD banner.
    BossBanner {
        text: String,
        urgent: bool,
        duration_s: f32,
    },
}

/// Snapshot for boss health bar / phase HUD presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct TankBossHudSnapshot {
    pub sim_id: u32,
    pub name: &'static str,
    pub phase: TankBossPhase,
    pub honor_awakened: bool,
    pub hp: i32,
    pub max_hp: i32,
    pub ac: i32,
    pub overcharge_frac: f32,
    pub staggered: bool,
    pub active_attack: Option<TankAttackKind>,
    pub grenades_fired: u32,
}

// --- Internal State Machine & Pooled VFX Types ---------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct PoolSlot {
    inst: usize,
    item: usize,
}

#[derive(Clone, Debug)]
enum ActiveAttackState {
    None,
    Flamethrower {
        elapsed_s: f32,
        duration_s: f32,
        center_yaw: f32,
        sweep_half_rad: f32,
        sweep_sign: f32,
        ignited: bool,
        hit_tick_accum_s: f32,
        particle_accum_s: f32,
    },
    GrenadeBarrage {
        elapsed_s: f32,
        salvo_remaining: u8,
        next_launch_s: f32,
        target_center: Vec3,
    },
    GroundStomp {
        elapsed_s: f32,
        slammed: bool,
        radius: f32,
    },
    TwinShoulderTurrets {
        elapsed_s: f32,
        shots_remaining: u8,
        next_shot_s: f32,
        next_is_left: bool,
        target_sim_id: u32,
        last_target_pos: Vec3,
    },
    RepulsorThrusters {
        elapsed_s: f32,
        start_pos: Vec3,
        dest_pos: Vec3,
        ignited: bool,
        mid_burn_sfx_played: bool,
        landed: bool,
        exhaust_hit_applied: bool,
        plume_accum_s: f32,
    },
    OverchargeStagger {
        remaining_s: f32,
    },
}

#[derive(Clone, Copy, Debug, Default)]
struct ThrusterPlumeParticle {
    active: bool,
    pos: Vec3,
    vel: Vec3,
    age_s: f32,
    max_age_s: f32,
    base_scale: f32,
    roll_rad: f32,
    is_plasma_spark: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct FlameParticle {
    active: bool,
    pos: Vec3,
    vel: Vec3,
    age_s: f32,
    max_age_s: f32,
    base_scale: f32,
    roll_rad: f32,
}

#[derive(Clone, Copy, Debug)]
struct ActiveTankGrenade {
    active: bool,
    kind: TankGrenadeKind,
    start_pos: Vec3,
    target_pos: Vec3,
    pos: Vec3,
    vel: Vec3,
    elapsed_s: f32,
    flight_s: f32,
    blast_radius: f32,
    damage: i32,
    beep_cd_s: f32,
}

impl Default for ActiveTankGrenade {
    fn default() -> Self {
        Self {
            active: false,
            kind: TankGrenadeKind::Frag,
            start_pos: Vec3::ZERO,
            target_pos: Vec3::ZERO,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            elapsed_s: 0.0,
            flight_s: 1.15,
            blast_radius: 3.8,
            damage: 28,
            beep_cd_s: 0.35,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ShockwaveRing {
    active: bool,
    origin: Vec3,
    age_s: f32,
    duration_s: f32,
    start_radius: f32,
    max_radius: f32,
    is_spark_layer: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct ShoulderBolt {
    active: bool,
    from_left: bool,
    pos: Vec3,
    vel: Vec3,
    age_s: f32,
    max_age_s: f32,
    damage: i32,
}

#[derive(Clone, Copy, Debug, Default)]
struct BurnDotState {
    remaining_s: f32,
    tick_accum_s: f32,
    dmg_per_tick: i32,
}

// --- Main `TelosTankBossState` Controller --------------------------------------------------------

/// Full multi-phase boss controller for the `232tel` Shuttle Hangar Tank Droid (`DrdTank`).
pub struct TelosTankBossState {
    initialized_module: Option<String>,
    bound_sim_id: Option<u32>,
    scene_inst: Option<usize>,
    clock_s: f32,
    rng_state: u32,

    // --- Boss Vitals, Armor & Phase ---
    phase: TankBossPhase,
    hp: i32,
    max_hp: i32,
    ac: i32,
    overcharge_gauge: f32,
    awakened_cutscene_triggered: bool,
    honor_awakened: bool,
    enrage_triggered: bool,
    death_dispatched: bool,
    damage_sfx_cd_s: f32,

    // --- Transform, Footsteps & AI Cooldowns ---
    pos: Vec3,
    facing: f32,
    eval_pause_s: f32,
    close_dwell_s: f32,
    footstep_accum_m: f32,
    footstep_idx: usize,
    active_attack: ActiveAttackState,
    last_attack: Option<TankAttackKind>,
    cd_flamethrower: f32,
    cd_grenades: f32,
    cd_stomp: f32,
    cd_turrets: f32,
    cd_thrusters: f32,
    next_grenade_kind: TankGrenadeKind,
    grenades_fired_total: u32,
    shoulder_shots_left_total: u32,
    shoulder_shots_right_total: u32,
    thruster_jumps_total: u32,

    // --- Party Burn DoTs ---
    party_burns: HashMap<u32, BurnDotState>,

    // --- Pooled 3D Scene VFX & Dynamic Combat Lights ---
    flame_pool: Vec<PoolSlot>,
    flames: Vec<FlameParticle>,
    grenade_pool: Vec<PoolSlot>,
    grenades: Vec<ActiveTankGrenade>,
    telegraph_outer_pool: Vec<PoolSlot>,
    telegraph_inner_pool: Vec<PoolSlot>,
    shockwave_pool: Vec<PoolSlot>,
    shockwaves: Vec<ShockwaveRing>,
    bolt_pool: Vec<PoolSlot>,
    bolts: Vec<ShoulderBolt>,
    thruster_jet_pool: Vec<PoolSlot>,
    thruster_plume_pool: Vec<PoolSlot>,
    thruster_plumes: Vec<ThrusterPlumeParticle>,
    boss_fx_light_idx: Option<usize>,
    flash_light_idx: Option<usize>,
    flash_light_remaining_s: f32,
    flash_light_color: Vec3,
    flash_light_pos: Vec3,
}

impl Default for TelosTankBossState {
    fn default() -> Self {
        Self::new()
    }
}

impl TelosTankBossState {
    pub fn new() -> Self {
        Self {
            initialized_module: None,
            bound_sim_id: None,
            scene_inst: None,
            clock_s: 0.0,
            rng_state: 0x7A4C_D01D,
            phase: TankBossPhase::Dormant,
            hp: TANK_BASE_HP_LVL6,
            max_hp: TANK_BASE_HP_LVL6,
            ac: TANK_AC_PHASE1,
            overcharge_gauge: 0.0,
            awakened_cutscene_triggered: false,
            honor_awakened: false,
            enrage_triggered: false,
            death_dispatched: false,
            damage_sfx_cd_s: 0.0,
            pos: Vec3::new(68.62, 64.81, HANGAR_FLOOR_Z),
            facing: 0.0,
            eval_pause_s: 0.55,
            close_dwell_s: 0.0,
            footstep_accum_m: 0.0,
            footstep_idx: 0,
            active_attack: ActiveAttackState::None,
            last_attack: None,
            cd_flamethrower: 0.5,
            cd_grenades: 1.2,
            cd_stomp: 0.0,
            cd_turrets: 0.3,
            cd_thrusters: 4.5,
            next_grenade_kind: TankGrenadeKind::Concussion,
            grenades_fired_total: 0,
            shoulder_shots_left_total: 0,
            shoulder_shots_right_total: 0,
            thruster_jumps_total: 0,
            party_burns: HashMap::new(),
            flame_pool: Vec::new(),
            flames: vec![FlameParticle::default(); FLAME_PARTICLE_POOL_SIZE],
            grenade_pool: Vec::new(),
            grenades: vec![ActiveTankGrenade::default(); GRENADE_POOL_SIZE],
            telegraph_outer_pool: Vec::new(),
            telegraph_inner_pool: Vec::new(),
            shockwave_pool: Vec::new(),
            shockwaves: vec![ShockwaveRing::default(); SHOCKWAVE_RING_POOL_SIZE],
            bolt_pool: Vec::new(),
            bolts: vec![ShoulderBolt::default(); BOSS_BOLT_POOL_SIZE],
            thruster_jet_pool: Vec::new(),
            thruster_plume_pool: Vec::new(),
            thruster_plumes: vec![ThrusterPlumeParticle::default(); THRUSTER_PLUME_POOL_SIZE],
            boss_fx_light_idx: None,
            flash_light_idx: None,
            flash_light_remaining_s: 0.0,
            flash_light_color: Vec3::ZERO,
            flash_light_pos: Vec3::ZERO,
        }
    }

    /// Returns `true` iff this entity is the authentic `232tel` Military Base Tank Droid (`DrdTank`).
    pub fn is_tank_droid_entity(tag: &str, resref: &str, model_name: &str) -> bool {
        tag.trim().eq_ignore_ascii_case(TAG_TANK_DROID)
            || resref.trim().eq_ignore_ascii_case(RESREF_TANK_DROID)
            || model_name.trim().eq_ignore_ascii_case(MODEL_TANK_DROID)
    }

    /// Computes reinforced Tank Droid Max HP scaled cleanly to the player's current level.
    pub fn scaled_max_hp(pc_level: i32) -> i32 {
        let lvl = pc_level.clamp(6, 20);
        TANK_BASE_HP_LVL6 + (lvl - 6) * TANK_HP_PER_LEVEL
    }

    /// Pure deterministic armor-resistance & vulnerability resolver for the Tank Droid's hull.
    pub fn compute_damage_resolution(
        raw_damage: i32,
        kind: TankDamageKind,
        staggered: bool,
    ) -> TankDamageResolution {
        if raw_damage <= 0 || kind == TankDamageKind::MindOrPoison {
            return TankDamageResolution {
                final_damage: 0,
                multiplier: 0.0,
                flat_dr_applied: 0,
                overcharge_added: 0.0,
                immune: kind == TankDamageKind::MindOrPoison,
                armor_stripped_punish: false,
            };
        }

        let (base_mult, base_dr, overcharge_ratio): (f32, i32, f32) = match kind {
            TankDamageKind::KineticPhysical => (0.50, 8, 0.0),
            TankDamageKind::StandardBlaster => (0.65, 5, 0.0),
            TankDamageKind::FireThermal => (0.35, 6, 0.0),
            TankDamageKind::Lightsaber => (0.85, 0, 0.0),
            TankDamageKind::Ion => (1.65, 0, 1.0),
            TankDamageKind::ForceLightning => (1.55, 0, 0.90),
            TankDamageKind::DestroyDroid => (1.80, 0, 1.35),
            TankDamageKind::MindOrPoison => (0.0, 0, 0.0),
        };

        // During Overcharge Short-Circuit Stagger, armor plating drops and ALL non-immune hits
        // get `1.35x` punish scaling!
        let (mult, dr) = if staggered {
            ((base_mult.max(1.0)) * TANK_STAGGER_PUNISH_MULT, 0)
        } else {
            (base_mult, base_dr)
        };

        let scaled = ((raw_damage as f32) * mult).round() as i32;
        let final_damage = (scaled - dr).max(1);
        let overcharge_added = if !staggered && overcharge_ratio > 0.0 {
            (final_damage as f32) * overcharge_ratio
        } else {
            0.0
        };

        TankDamageResolution {
            final_damage,
            multiplier: mult,
            flat_dr_applied: dr,
            overcharge_added,
            immune: false,
            armor_stripped_punish: staggered,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn phase(&self) -> TankBossPhase {
        self.phase
    }

    pub fn hp(&self) -> i32 {
        self.hp
    }

    pub fn max_hp(&self) -> i32 {
        self.max_hp
    }

    pub fn ac(&self) -> i32 {
        self.ac
    }

    pub fn is_enraged(&self) -> bool {
        self.phase == TankBossPhase::Phase2Enraged
    }

    pub fn is_cutscene_paused(&self) -> bool {
        self.phase == TankBossPhase::AwakenedCutscenePaused
    }

    pub fn is_honor_awakened(&self) -> bool {
        self.honor_awakened
    }

    pub fn is_staggered(&self) -> bool {
        matches!(self.active_attack, ActiveAttackState::OverchargeStagger { .. })
    }

    pub fn active_attack_kind(&self) -> Option<TankAttackKind> {
        match self.active_attack {
            ActiveAttackState::Flamethrower { .. } => Some(TankAttackKind::Flamethrower),
            ActiveAttackState::GrenadeBarrage { .. } => Some(TankAttackKind::GrenadeBarrage),
            ActiveAttackState::GroundStomp { .. } => Some(TankAttackKind::GroundStomp),
            ActiveAttackState::TwinShoulderTurrets { .. } => Some(TankAttackKind::TwinShoulderTurrets),
            ActiveAttackState::RepulsorThrusters { .. } => Some(TankAttackKind::RepulsorThrusters),
            ActiveAttackState::None | ActiveAttackState::OverchargeStagger { .. } => None,
        }
    }

    pub fn grenades_fired_total(&self) -> u32 {
        self.grenades_fired_total
    }

    pub fn thruster_jumps_total(&self) -> u32 {
        self.thruster_jumps_total
    }

    pub fn shoulder_shot_counts(&self) -> (u32, u32) {
        (self.shoulder_shots_left_total, self.shoulder_shots_right_total)
    }

    pub fn active_grenade_count(&self) -> usize {
        self.grenades.iter().filter(|g| g.active).count()
    }

    pub fn active_flame_particle_count(&self) -> usize {
        self.flames.iter().filter(|f| f.active).count()
    }

    pub fn active_shockwave_count(&self) -> usize {
        self.shockwaves.iter().filter(|s| s.active).count()
    }

    pub fn active_shoulder_bolt_count(&self) -> usize {
        self.bolts.iter().filter(|b| b.active).count()
    }

    pub fn active_thruster_plume_count(&self) -> usize {
        self.thruster_plumes.iter().filter(|p| p.active).count()
    }

    /// World-space optical sensor head POV (`camerahook` -> `talkdummy` -> verified `C_TankDroid`
    /// local offset `[0.0, +0.874, 4.273]`) used to aim the 75% HP Force-Sight vision camera.
    pub fn optical_pov_world_pos(&self, scene: &Scene) -> Vec3 {
        if let Some(inst_idx) = self.scene_inst
            && let Some(inst) = scene.instances.get(inst_idx)
        {
            for hook in ["camerahook", "talkdummy"] {
                if let Some(node_idx) = inst.model.find(hook)
                    && let Some(m) = inst.world.get(node_idx)
                {
                    let p = m.w_axis.truncate();
                    if p.is_finite() && (p - self.pos).length() <= 7.0 {
                        return p;
                    }
                }
            }
        }
        let rot = Quat::from_rotation_z(self.facing);
        self.pos + rot * FALLBACK_LOCAL_OPTIC_POV
    }

    /// Selects an arena-safe heavy repulsor thruster landing destination that creates maximum
    /// separation from crowding party members while strictly respecting `232tel14` bulkhead bounds,
    /// `TelosDoor3T`, and `TelosShuttle`'s solid hull keepout along the entire flight segment.
    pub fn select_thruster_escape_destination(
        boss_pos: Vec3,
        party: &[TankPartyTarget],
    ) -> Option<Vec3> {
        let living: Vec<&TankPartyTarget> = party.iter().filter(|t| t.is_alive).collect();
        if living.is_empty() {
            return None;
        }
        let mut centroid = Vec2::ZERO;
        for t in &living {
            centroid += t.pos.truncate();
        }
        centroid /= living.len() as f32;

        let away = boss_pos.truncate() - centroid;
        let base_dir = if away.length_squared() > 1e-4 {
            away.normalize()
        } else {
            Vec2::Y
        };
        let base_angle = base_dir.y.atan2(base_dir.x);

        let angle_offsets_deg: [f32; 12] = [
            0.0, 25.0, -25.0, 50.0, -50.0, 75.0, -75.0, 105.0, -105.0, 135.0, -135.0, 180.0,
        ];
        let distances: [f32; 2] = [THRUSTER_TARGET_DIST_M, 7.5];

        let shuttle_xy = Vec2::from(SHUTTLE_CENTER_XY);
        let mut best: Option<(f32, Vec3)> = None;

        for &dist_req in &distances {
            for &deg in &angle_offsets_deg {
                let ang = base_angle + deg.to_radians();
                let cand_raw = boss_pos + Vec3::new(ang.cos() * dist_req, ang.sin() * dist_req, 0.0);
                let dest = clamp_thruster_landing(cand_raw);
                let travel_vec = (dest - boss_pos).truncate();
                let travel_dist = travel_vec.length();
                if travel_dist < THRUSTER_MIN_TRAVEL_M {
                    continue;
                }

                // Verify all 8 intermediate path samples avoid `TelosShuttle` and hangar bulkheads.
                let mut clear = true;
                for step in 1..=8 {
                    let frac = (step as f32) / 8.0;
                    let sample = boss_pos.truncate().lerp(dest.truncate(), frac);
                    if (sample - shuttle_xy).length() < SHUTTLE_KEEPOUT_RADIUS_M - 0.15 {
                        clear = false;
                        break;
                    }
                    if step >= 2
                        && (sample.x < HANGAR_ARENA_MIN_XY[0] - 0.05
                            || sample.x > HANGAR_ARENA_MAX_XY[0] + 0.05
                            || sample.y < HANGAR_ARENA_MIN_XY[1] - 0.05
                            || sample.y > HANGAR_ARENA_MAX_XY[1] + 0.05)
                    {
                        clear = false;
                        break;
                    }
                }
                if !clear {
                    continue;
                }

                let min_party_dist = living
                    .iter()
                    .map(|t| (t.pos - dest).truncate().length())
                    .fold(f32::MAX, f32::min);
                // Prefer backward/lateral separation over leaping straight over the player's head.
                let dir_align = (travel_vec / travel_dist).dot(base_dir);
                let score = min_party_dist * 2.0 + travel_dist * 0.9 + dir_align * 1.4;
                if best.is_none_or(|(best_score, _)| score > best_score) {
                    best = Some((score, dest));
                }
            }
        }

        best.map(|(_, dest)| dest)
    }

    /// Resumes boss combat after the 75% HP Awakened Golem cutscene concludes.
    /// Transitions cleanly into `Phase1HonorAwakened` (or `Phase2Enraged` if a massive single hit
    /// dropped HP past 50% when triggering the cutscene) with zero re-trigger risk.
    pub fn resume_from_awakened_cutscene(
        &mut self,
        early_force_sight_unlocked: bool,
        scene: &mut Scene,
    ) -> Vec<TankBossAction> {
        let mut actions = Vec::new();
        if self.phase != TankBossPhase::AwakenedCutscenePaused {
            return actions;
        }
        self.honor_awakened = true;
        self.active_attack = ActiveAttackState::None;
        self.eval_pause_s = 0.65;

        if self.hp <= 0 {
            self.enter_death_sequence(scene, &mut actions);
            return actions;
        }

        if !self.enrage_triggered && self.hp * 2 <= self.max_hp {
            self.enrage_triggered = true;
            self.phase = TankBossPhase::Phase2Enraged;
            self.ac = TANK_AC_ENRAGED;
            self.trigger_enrage_overdrive(scene, &mut actions);
        } else {
            self.phase = TankBossPhase::Phase1HonorAwakened;
            sound_calls::push(Call::OneShot {
                sound: SFX_STOMP[1].to_string(),
                at: self.pos.to_array(),
                group: 13,
                pitch: -0.18,
            });
            sound_calls::push(Call::OneShot {
                sound: SFX_HONOR_SERVO.to_string(),
                at: (self.pos + Vec3::Z * 3.0).to_array(),
                group: 13,
                pitch: -0.06,
            });
            self.trigger_flash_light(
                self.optical_pov_world_pos(scene),
                Vec3::new(0.42, 0.78, 1.0),
                0.45,
            );
            actions.push(TankBossAction::BossBanner {
                text: if early_force_sight_unlocked {
                    "FORCE SIGHT AWAKENED — THE TANK GOLEM HONORS YOU IN COMBAT!".to_string()
                } else {
                    "AWAKENED TANK GOLEM — HONORABLE COMBAT RESUMES!".to_string()
                },
                urgent: false,
                duration_s: 4.0,
            });
        }

        if let Some(sim_id) = self.bound_sim_id {
            actions.push(TankBossAction::SyncBossStats {
                sim_id,
                hp: self.hp,
                max_hp: self.max_hp,
                ac: self.ac,
                enraged: self.is_enraged(),
            });
        }
        actions
    }

    pub fn hud_snapshot(&self) -> Option<TankBossHudSnapshot> {
        let sim_id = self.bound_sim_id?;
        if matches!(
            self.phase,
            TankBossPhase::Dormant | TankBossPhase::AwakenedCutscenePaused | TankBossPhase::Dead
        ) {
            return None;
        }
        let name = match (self.phase, self.honor_awakened) {
            (TankBossPhase::Phase2Enraged, true) => "AWAKENED TANK GOLEM [OVERDRIVE]",
            (TankBossPhase::Phase2Enraged, false) => "TANK DROID [OVERDRIVE]",
            (TankBossPhase::Phase1HonorAwakened, _) => "AWAKENED TANK GOLEM",
            _ => "TELOS MILITARY TANK DROID",
        };
        Some(TankBossHudSnapshot {
            sim_id,
            name,
            phase: self.phase,
            honor_awakened: self.honor_awakened,
            hp: self.hp,
            max_hp: self.max_hp,
            ac: self.ac,
            overcharge_frac: (self.overcharge_gauge / TANK_OVERCHARGE_THRESHOLD).clamp(0.0, 1.0),
            staggered: self.is_staggered(),
            active_attack: self.active_attack_kind(),
            grenades_fired: self.grenades_fired_total,
        })
    }

    /// Applies player/companion combat damage through the Tank Droid's heavy armor resistance
    /// table, handling the 75% HP Awakened Golem cutscene pause, Overcharge Short-Circuit Stagger,
    /// Enraged Overdrive shift at `<= 50% HP`, hit recoil/audio reactivity, and 1:1 sim death sync!
    pub fn on_damaged(
        &mut self,
        raw_damage: i32,
        kind: TankDamageKind,
        from_pos: Vec3,
        scene: &mut Scene,
    ) -> (TankDamageResolution, Vec<TankBossAction>) {
        let mut actions = Vec::new();
        if self.phase == TankBossPhase::Dead
            || self.phase == TankBossPhase::AwakenedCutscenePaused
            || self.hp <= 0
        {
            return (
                TankDamageResolution {
                    final_damage: 0,
                    multiplier: 0.0,
                    flat_dr_applied: 0,
                    overcharge_added: 0.0,
                    immune: true,
                    armor_stripped_punish: false,
                },
                actions,
            );
        }

        let res = Self::compute_damage_resolution(raw_damage, kind, self.is_staggered());
        if res.immune || res.final_damage <= 0 {
            return (res, actions);
        }

        self.hp = (self.hp - res.final_damage).max(0);
        self.overcharge_gauge += res.overcharge_added;

        // Subtle heavy-chassis shudder recoil & impact sparks on the real `C_TankDroid` instance!
        if let Some(inst) = self.scene_inst {
            let to_hit = (from_pos - self.pos).truncate().normalize_or_zero();
            let yaw_kick = if to_hit.length_squared() > 1e-4 {
                to_hit.x * 0.06
            } else {
                0.04
            };
            scene.trigger_hit_recoil(inst, yaw_kick, -0.05, 0.16);
        }
        let hit_fx_pos = self.pos + Vec3::Z * 2.1;
        let _ = scene.add_visual_effect(&VfxRequest {
            visual: if res.overcharge_added > 0.0 {
                VFX_SPARKS_LARGE
            } else {
                VFX_SPARKS_BLASTER
            },
            once: true,
            on: On::Point(hit_fx_pos),
            other: None,
            source_flag: 0,
            target_flag: 0,
            size: None,
        });
        if self.damage_sfx_cd_s <= 0.0 && (res.final_damage >= 22 || res.overcharge_added > 0.0) {
            self.damage_sfx_cd_s = 1.65;
            sound_calls::push(Call::OneShot {
                sound: SFX_TANK_DAMAGE.to_string(),
                at: hit_fx_pos.to_array(),
                group: 13,
                pitch: -0.08 + self.rng_f32() * 0.12,
            });
        }

        // Check 75% HP Awakened Golem Cutscene Pause FIRST (strictly once per fight)!
        // Pauses boss cleanly BEFORE Overcharge/Enraged so dialogue is never stomped by attacks
        // or stray mid-flight grenades; Enraged Overdrive resumes cleanly if HP already crossed 50%.
        if self.hp > 0 && !self.awakened_cutscene_triggered && self.hp * 4 <= self.max_hp * 3 {
            self.awakened_cutscene_triggered = true;
            self.phase = TankBossPhase::AwakenedCutscenePaused;
            self.clear_all_active_hazards_for_cutscene(scene);
            let optical_pov_pos = self.optical_pov_world_pos(scene);
            let boss_hp_frac = (self.hp as f32 / self.max_hp.max(1) as f32).clamp(0.0, 1.0);
            if let Some(sim_id) = self.bound_sim_id {
                actions.push(TankBossAction::SyncBossStats {
                    sim_id,
                    hp: self.hp,
                    max_hp: self.max_hp,
                    ac: self.ac,
                    enraged: false,
                });
                actions.push(TankBossAction::TriggerAwakenedGolemCutscene {
                    sim_id,
                    boss_pos: self.pos,
                    boss_facing: self.facing,
                    boss_hp_frac,
                    optical_pov_pos,
                });
            }
            return (res, actions);
        }

        // Check Ion / Force Lightning / Destroy Droid Overcharge Short-Circuit Stagger!
        if self.hp > 0
            && !self.is_staggered()
            && self.overcharge_gauge >= TANK_OVERCHARGE_THRESHOLD
        {
            self.overcharge_gauge = 0.0;
            self.active_attack = ActiveAttackState::OverchargeStagger {
                remaining_s: TANK_OVERCHARGE_STAGGER_S,
            };
            sound_calls::push(Call::OneShot {
                sound: SFX_SHORT_CIRCUIT.to_string(),
                at: hit_fx_pos.to_array(),
                group: 13,
                pitch: -0.10,
            });
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: VFX_SPARKS_LARGE,
                once: true,
                on: On::Point(self.pos + Vec3::Z * 3.0),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
            actions.push(TankBossAction::BossBanner {
                text: "TANK DROID SYSTEMS OVERCHARGED — ARMOR PLATING COMPROMISED!".to_string(),
                urgent: false,
                duration_s: 2.8,
            });
        }

        // Check Enraged Overdrive Phase 2 shift at <= 50% HP!
        if self.hp > 0 && !self.enrage_triggered && self.hp * 2 <= self.max_hp {
            self.enrage_triggered = true;
            self.phase = TankBossPhase::Phase2Enraged;
            self.ac = TANK_AC_ENRAGED;
            self.trigger_enrage_overdrive(scene, &mut actions);
        }

        // Check Boss Defeat -> Dramatic Core Explosion + 1:1 Sim Death Sync (Zero Softlocks!).
        if self.hp <= 0 {
            self.enter_death_sequence(scene, &mut actions);
        } else if let Some(sim_id) = self.bound_sim_id {
            actions.push(TankBossAction::SyncBossStats {
                sim_id,
                hp: self.hp,
                max_hp: self.max_hp,
                ac: self.ac,
                enraged: self.is_enraged(),
            });
        }

        (res, actions)
    }

    /// Per-frame boss AI, hardpoint VFX, ballistic grenades, ground telegraphs, flamethrower
    /// sweep, stomp shockwaves, and twin shoulder rapid-fire turrets.
    pub fn update(
        &mut self,
        dt: f32,
        input: &TankBossSimInput,
        scene: &mut Scene,
    ) -> Vec<TankBossAction> {
        let mut actions = Vec::new();
        if !input.module_name.trim().eq_ignore_ascii_case(MODULE_TELOS_MILITARY_BASE)
            || !Self::is_tank_droid_entity(&input.tag, &input.resref, &input.model_name)
        {
            return actions;
        }

        let dt = dt.clamp(0.0, 0.25);
        self.ensure_initialized(input, scene);
        self.clock_s += dt;
        self.damage_sfx_cd_s = (self.damage_sfx_cd_s - dt).max(0.0);
        self.scene_inst = input.scene_inst;

        // If the real sim entity was killed externally (e.g., script/console/Classic death),
        // transition cleanly into Dead and clear all VFX immediately.
        if !input.is_alive && self.phase != TankBossPhase::Dead {
            self.hp = 0;
            self.enter_death_sequence(scene, &mut actions);
            self.step_all_vfx(dt, input, scene, &mut actions);
            return actions;
        }

        // Keep boss position synced while dormant; once engaged, step cleanly inside the Hangar
        // arena bounds (`Y >= 79.0`, clear of `TelosDoor3T`!) and drive pursuit cleanly.
        if self.phase == TankBossPhase::Dormant {
            self.pos = input.pos;
            self.facing = input.facing;
            if input.is_hostile && input.is_alive {
                self.pos = clamp_to_hangar_floor(self.pos);
                self.phase = TankBossPhase::Phase1Armored;
                self.max_hp = Self::scaled_max_hp(input.pc_level);
                self.hp = self.max_hp;
                self.ac = TANK_AC_PHASE1;
                self.bound_sim_id = Some(input.sim_id);
                actions.push(TankBossAction::SyncBossStats {
                    sim_id: input.sim_id,
                    hp: self.hp,
                    max_hp: self.max_hp,
                    ac: self.ac,
                    enraged: false,
                });
                actions.push(TankBossAction::BossBanner {
                    text: "HEAVY ARMORED TANK DROID ENGAGED — ION & LIGHTNING EFFECTIVE!".to_string(),
                    urgent: true,
                    duration_s: 4.5,
                });
                sound_calls::push(Call::OneShot {
                    sound: SFX_STOMP[2].to_string(),
                    at: self.pos.to_array(),
                    group: 13,
                    pitch: -0.25,
                });
            } else {
                self.step_all_vfx(dt, input, scene, &mut actions);
                return actions;
            }
        }

        if self.phase == TankBossPhase::Dead {
            self.step_all_vfx(dt, input, scene, &mut actions);
            return actions;
        }

        // While the 75% HP Awakened Golem Force-Sight cutscene plays, hold DrdTank invulnerably
        // paused in `"creadyr"` facing the Exile, pulse its Force-awakened optic light, and suppress
        // all attacks, cooldowns, burns, and active projectile hazards cleanly!
        if self.phase == TankBossPhase::AwakenedCutscenePaused {
            if let Some(nearest) = input.party.iter().filter(|t| t.is_alive).min_by(|a, b| {
                (a.pos - self.pos)
                    .length_squared()
                    .total_cmp(&(b.pos - self.pos).length_squared())
            }) {
                self.turn_toward(nearest.pos, dt, 2.0);
            }
            if let Some(sim_id) = self.bound_sim_id {
                actions.push(TankBossAction::SyncBossPose {
                    sim_id,
                    pos: self.pos,
                    facing: self.facing,
                    anim_clip: "creadyr",
                });
            }
            let pulse = 0.55 + 0.35 * (self.clock_s * 3.2).sin();
            self.set_boss_light(
                scene,
                self.optical_pov_world_pos(scene),
                Vec3::new(0.45, 0.72, 1.0) * pulse,
                8.5,
            );
            self.step_all_vfx(dt, input, scene, &mut actions);
            return actions;
        }

        // Respect external Classic-combat HP drops if sim HP is lower than our tracked HP
        // (while never letting vanilla's tiny base HP clobber our reinforced pool before SyncBossStats).
        if let Some(sim_hp) = input.sim_current_hp
            && sim_hp <= 0
        {
            self.hp = 0;
            self.enter_death_sequence(scene, &mut actions);
            self.step_all_vfx(dt, input, scene, &mut actions);
            return actions;
        }

        // Tick per-attack cooldowns (1.12x in Honor-Awakened, 1.33x in Enraged Overdrive!).
        let cd_rate = match self.phase {
            TankBossPhase::Phase2Enraged => 1.33,
            TankBossPhase::Phase1HonorAwakened => 1.12,
            _ => 1.0,
        };
        self.cd_flamethrower = (self.cd_flamethrower - dt * cd_rate).max(0.0);
        self.cd_grenades = (self.cd_grenades - dt * cd_rate).max(0.0);
        self.cd_stomp = (self.cd_stomp - dt * cd_rate).max(0.0);
        self.cd_turrets = (self.cd_turrets - dt * cd_rate).max(0.0);
        self.cd_thrusters = (self.cd_thrusters - dt * cd_rate).max(0.0);

        // Tick lingering Flamethrower/Plasma burn DoTs on party members.
        self.step_party_burns(dt, &input.party, &mut actions);

        // Step active boss attack state machine or pick next tactical attack.
        self.step_boss_ai(dt, input, scene, &mut actions);

        // Step and render all 3D flames, arcing grenades, ground telegraph rings, stomp
        // shockwaves, twin shoulder bolts, and dynamic combat lights!
        self.step_all_vfx(dt, input, scene, &mut actions);

        actions
    }

    // --- Initialization & Pool Setup -------------------------------------------------------------

    fn ensure_initialized(&mut self, input: &TankBossSimInput, scene: &mut Scene) {
        if self.initialized_module.as_deref() == Some(MODULE_TELOS_MILITARY_BASE)
            && self.bound_sim_id == Some(input.sim_id)
        {
            return;
        }
        self.reset();
        self.initialized_module = Some(MODULE_TELOS_MILITARY_BASE.to_string());
        self.bound_sim_id = Some(input.sim_id);
        self.scene_inst = input.scene_inst;
        self.pos = input.pos;
        self.facing = input.facing;
        self.max_hp = Self::scaled_max_hp(input.pc_level);
        self.hp = self.max_hp;

        let flame_tex = Rc::new(build_flame_puff_texture());
        let ring_tex = Rc::new(build_telegraph_ring_texture());
        let shock_tex = Rc::new(build_shockwave_ring_texture());
        let bolt_tex = Rc::new(build_heavy_laser_bolt_texture());
        let grenade_tex = Rc::new(build_grenade_orb_texture());
        let thruster_jet_tex = Rc::new(build_thruster_jet_texture());

        let quad_geom = Rc::new(build_unit_quad_xy());
        let disc_geom = Rc::new(build_unit_floor_disc());
        let beam_geom = Rc::new(build_unit_beam_cross());
        let thruster_jet_geom = Rc::new(build_unit_thruster_jet_cross());
        let oct_geom = Rc::new(build_unit_octahedron());

        for i in 0..FLAME_PARTICLE_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(flame_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.52, 0.08),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.58, 0.10),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 2.5,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.flame_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_flame_{i:02}"),
                quad_geom.clone(),
                mat,
            ));
        }

        for i in 0..GRENADE_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(grenade_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.35, 0.12),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.42, 0.15),
                alpha: 0.0,
                two_sided: false,
                neon_emissive_boost: 2.8,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.grenade_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_grenade_{i:02}"),
                oct_geom.clone(),
                mat,
            ));
        }

        for i in 0..TELEGRAPH_RING_POOL_SIZE {
            let mat_outer = Material {
                diffuse_texture: Some(ring_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.25, 0.10),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.28, 0.10),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 2.6,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.telegraph_outer_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_tele_outer_{i:02}"),
                disc_geom.clone(),
                mat_outer.clone(),
            ));
            self.telegraph_inner_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_tele_inner_{i:02}"),
                disc_geom.clone(),
                mat_outer,
            ));
        }

        for i in 0..SHOCKWAVE_RING_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(shock_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.68, 0.26),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.72, 0.28),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 2.9,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.shockwave_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_shockwave_{i:02}"),
                disc_geom.clone(),
                mat,
            ));
        }

        for i in 0..BOSS_BOLT_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(bolt_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.14, 0.06),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.18, 0.08),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 3.2,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.bolt_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_shoulder_bolt_{i:02}"),
                beam_geom.clone(),
                mat,
            ));
        }

        for i in 0..THRUSTER_JET_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(thruster_jet_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(0.42, 0.84, 1.0),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(0.58, 0.90, 1.0),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 3.5,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.thruster_jet_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_thruster_jet_{i:02}"),
                thruster_jet_geom.clone(),
                mat,
            ));
        }

        for i in 0..THRUSTER_PLUME_POOL_SIZE {
            let mat = Material {
                diffuse_texture: Some(flame_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::new(1.0, 0.56, 0.18),
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.62, 0.22),
                alpha: 0.0,
                two_sided: true,
                neon_emissive_boost: 2.6,
                receive_sun_shadow: false,
                ..Material::default()
            };
            self.thruster_plume_pool.push(spawn_pooled_mesh(
                scene,
                &format!("pr_tank_thruster_plume_{i:02}"),
                quad_geom.clone(),
                mat,
            ));
        }

        // Dynamic combat lights: one attached to boss flamethrower/overdrive, one for blast flashes!
        if !scene.instances.is_empty() {
            let owner = 0usize;
            let li_boss = scene.lights.len();
            scene.lights.push(Light {
                position: self.pos + Vec3::Z * 2.5,
                colour: Vec3::ZERO,
                plain: Vec3::ZERO,
                radius: 12.0,
                lights_objects: false,
                affect_dynamic: true,
                dynamic_type: true,
                dyn_type: 1,
                priority: 4,
                owner,
                base: (Vec3::new(1.0, 0.42, 0.08), 12.0, 1.0),
                ..Light::default()
            });
            self.boss_fx_light_idx = Some(li_boss);

            let li_flash = scene.lights.len();
            scene.lights.push(Light {
                position: self.pos + Vec3::Z * 2.0,
                colour: Vec3::ZERO,
                plain: Vec3::ZERO,
                radius: 15.0,
                lights_objects: false,
                affect_dynamic: true,
                dynamic_type: true,
                dyn_type: 1,
                priority: 5,
                owner,
                base: (Vec3::new(1.0, 0.65, 0.25), 15.0, 1.0),
                ..Light::default()
            });
            self.flash_light_idx = Some(li_flash);
        }
    }

    // --- Smart Boss AI State Machine & Hangar Stalking -------------------------------------------

    fn step_boss_ai(
        &mut self,
        dt: f32,
        input: &TankBossSimInput,
        scene: &mut Scene,
        actions: &mut Vec<TankBossAction>,
    ) {
        let living_targets: Vec<&TankPartyTarget> =
            input.party.iter().filter(|t| t.is_alive).collect();
        if living_targets.is_empty() {
            // Party is downed: halt pursuit & active weapon barrages immediately so the boss
            // NEVER keeps marching over or through the camera after `PARTY MEMBER FALLEN`!
            self.active_attack = ActiveAttackState::None;
            if let Some(sim_id) = self.bound_sim_id {
                actions.push(TankBossAction::SyncBossPose {
                    sim_id,
                    pos: self.pos,
                    facing: self.facing,
                    anim_clip: "cpause1",
                });
            }
            return;
        }

        let nearest = living_targets
            .iter()
            .copied()
            .min_by(|a, b| {
                (a.pos - self.pos)
                    .length_squared()
                    .total_cmp(&(b.pos - self.pos).length_squared())
            })
            .unwrap();
        let nearest_dist = (nearest.pos - self.pos).truncate().length();

        if nearest_dist <= STOMP_TRIGGER_RANGE_M {
            self.close_dwell_s += dt;
        } else {
            self.close_dwell_s = (self.close_dwell_s - dt * 1.5).max(0.0);
        }

        let mut anim_clip: &'static str = "creadyr";
        let mut finished_attack = false;

        // Swap out `active_attack` cleanly so borrow checker stays spotless during mutations.
        let mut state = std::mem::replace(&mut self.active_attack, ActiveAttackState::None);

        match &mut state {
            ActiveAttackState::OverchargeStagger { remaining_s } => {
                *remaining_s -= dt;
                anim_clip = "disabled";
                if *remaining_s <= 0.0 {
                    finished_attack = true;
                    self.eval_pause_s = 0.40;
                }
            }

            // === ATTACK 1: SWEEPING FLAMETHROWER CONE ===
            ActiveAttackState::Flamethrower {
                elapsed_s,
                duration_s,
                center_yaw,
                sweep_half_rad,
                sweep_sign,
                ignited,
                hit_tick_accum_s,
                particle_accum_s,
            } => {
                *elapsed_s += dt;
                if *elapsed_s < FLAMER_WINDUP_S {
                    anim_clip = "castout1";
                    self.turn_toward(nearest.pos, dt, 3.2);
                    *center_yaw = self.facing;
                    // Build bright orange-amber ignition glow dead-center at front chassis nozzle!
                    let nozzle = self.pos + Quat::from_rotation_z(self.facing) * FALLBACK_LOCAL_FLAMER_NOZZLE;
                    self.set_boss_light(
                        scene,
                        nozzle,
                        Vec3::new(1.0, 0.48, 0.08) * (0.4 + 0.8 * (*elapsed_s / FLAMER_WINDUP_S)),
                        9.0,
                    );
                } else {
                    anim_clip = "castoutlp1";
                    let sweep_t = ((*elapsed_s - FLAMER_WINDUP_S) / *duration_s).clamp(0.0, 1.0);
                    let cur_yaw =
                        *center_yaw + *sweep_sign * (-*sweep_half_rad + 2.0 * *sweep_half_rad * sweep_t);
                    self.facing = cur_yaw;
                    let nozzle = self.pos + Quat::from_rotation_z(cur_yaw) * FALLBACK_LOCAL_FLAMER_NOZZLE;
                    let dir_xy = yaw_forward_xy(cur_yaw);

                    if !*ignited {
                        *ignited = true;
                        sound_calls::push(Call::OneShot {
                            sound: SFX_FLAME_SPRAY.to_string(),
                            at: nozzle.to_array(),
                            group: 13,
                            pitch: -0.10,
                        });
                    }

                    // Dynamic blazing flame light projected along the sweeping jet!
                    self.set_boss_light(
                        scene,
                        nozzle + Vec3::new(dir_xy.x * 3.8, dir_xy.y * 3.8, -0.6),
                        Vec3::new(1.0, 0.46, 0.06) * 1.45,
                        13.5,
                    );

                    // Emit dense, continuous volumetric fire-jet cone puffs (`~75/s`) straight from
                    // the chassis nozzle so the flamethrower reads as a roaring expanding wall of
                    // fire (`0.38 m -> 1.85 m`) rather than sparse beads!
                    *particle_accum_s += dt * 75.0;
                    let mut emitted = 0u32;
                    while *particle_accum_s >= 1.0 && emitted < 6 {
                        *particle_accum_s -= 1.0;
                        let spread = (self.rng_f32() - 0.5) * 0.30;
                        let (s, c) = spread.sin_cos();
                        let d2 = Vec2::new(dir_xy.x * c - dir_xy.y * s, dir_xy.x * s + dir_xy.y * c);
                        let speed = 9.5 + self.rng_f32() * 3.8;
                        let vz = -1.45 + self.rng_f32() * 1.15;
                        let jitter = Vec3::new(
                            (self.rng_f32() - 0.5) * 0.16,
                            (self.rng_f32() - 0.5) * 0.16,
                            (self.rng_f32() - 0.5) * 0.16,
                        );
                        self.spawn_flame_particle(nozzle + jitter, Vec3::new(d2.x * speed, d2.y * speed, vz));
                        emitted += 1;
                    }

                    // Real sweeping cone hit detection every `0.25 s`!
                    *hit_tick_accum_s += dt;
                    if *hit_tick_accum_s >= 0.25 {
                        *hit_tick_accum_s -= 0.25;
                        let cone_cos = FLAMER_CONE_HALF_WIDTH_DEG.to_radians().cos();
                        let tick_dmg = if self.is_enraged() { 15 } else { 12 };
                        for t in &living_targets {
                            if t.is_evading {
                                continue;
                            }
                            let delta = (t.pos - self.pos).truncate();
                            let dist = delta.length();
                            if dist <= FLAMER_RANGE_M && dist >= 0.4 {
                                let dot = (delta / dist).dot(dir_xy);
                                if dot >= cone_cos {
                                    self.apply_burn_dot(t.sim_id, 4.0, 5);
                                    actions.push(TankBossAction::ApplyFlamethrowerHit {
                                        target_sim_id: t.sim_id,
                                        damage: tick_dmg,
                                        burn_duration_s: 4.0,
                                    });
                                    sound_calls::push(Call::OneShot {
                                        sound: SFX_FLAME_HIT.to_string(),
                                        at: (t.pos + Vec3::Z * 1.1).to_array(),
                                        group: 13,
                                        pitch: 0.0,
                                    });
                                    let _ = scene.add_visual_effect(&VfxRequest {
                                        visual: VFX_FLAME_IMPACT,
                                        once: true,
                                        on: On::Point(t.pos + Vec3::Z * 1.1),
                                        other: None,
                                        source_flag: 0,
                                        target_flag: 0,
                                        size: None,
                                    });
                                }
                            }
                        }
                    }

                    if *elapsed_s >= FLAMER_WINDUP_S + *duration_s {
                        finished_attack = true;
                        self.cd_flamethrower = 6.2;
                        self.last_attack = Some(TankAttackKind::Flamethrower);
                        self.eval_pause_s = if self.is_enraged() { 0.55 } else { 0.85 };
                    }
                }
            }

            // === ATTACK 2: INFINITE GRENADE BARRAGES ===
            ActiveAttackState::GrenadeBarrage {
                elapsed_s,
                salvo_remaining,
                next_launch_s,
                target_center,
            } => {
                *elapsed_s += dt;
                anim_clip = "castout2";
                // Keep the barrage locked to `target_center` (set to live party coordinates at
                // barrage start) so players who spot the glowing ground rings can fairly dodge!
                self.turn_toward(*target_center, dt, 4.4);

                if *salvo_remaining > 0 && *elapsed_s >= *next_launch_s {
                    let pod_origin = self.resolve_hardpoint(
                        scene,
                        "headconjure",
                        FALLBACK_LOCAL_GRENADE_POD,
                    );
                    let kind = self.next_grenade_kind;
                    self.next_grenade_kind = kind.next();

                    let salvo_idx = self.grenades_fired_total;
                    let base_target = if *salvo_remaining == 1 && living_targets.len() > 1 {
                        living_targets[(salvo_idx as usize) % living_targets.len()].pos
                    } else {
                        *target_center
                    };
                    // First grenade of every salvo targets live player coordinates dead-center;
                    // follow-up grenades bracket tightly (`<= 1.6 m`) inside the Hangar arena!
                    let is_first_of_salvo = (*salvo_remaining >= 3 && self.is_enraged())
                        || (*salvo_remaining >= 2 && !self.is_enraged());
                    let scatter = if is_first_of_salvo {
                        Vec2::ZERO
                    } else {
                        let a = (salvo_idx as f32) * 2.15;
                        Vec2::new(a.cos() * 1.5, a.sin() * 1.5)
                    };
                    let land_pos = clamp_to_hangar_floor(
                        base_target + Vec3::new(scatter.x, scatter.y, 0.0),
                    );
                    self.launch_grenade(pod_origin, land_pos, kind);
                    *salvo_remaining -= 1;
                    *next_launch_s = *elapsed_s + 0.24;
                }

                if *salvo_remaining == 0 && *elapsed_s >= *next_launch_s + 0.20 {
                    finished_attack = true;
                    self.cd_grenades = 5.4;
                    self.last_attack = Some(TankAttackKind::GrenadeBarrage);
                    self.eval_pause_s = if self.is_enraged() { 0.50 } else { 0.75 };
                }
            }

            // === ATTACK 3: HEAVY GROUND-STOMP SHOCKWAVE ===
            ActiveAttackState::GroundStomp {
                elapsed_s,
                slammed,
                radius,
            } => {
                *elapsed_s += dt;
                if *elapsed_s < STOMP_WINDUP_S {
                    anim_clip = "ctaunt";
                    self.turn_toward(nearest.pos, dt, 2.2);
                    let p = (*elapsed_s / STOMP_WINDUP_S).clamp(0.0, 1.0);
                    self.set_boss_light(
                        scene,
                        self.pos + Vec3::Z * 1.4,
                        Vec3::new(1.0, 0.34, 0.06) * (0.4 + 1.1 * p),
                        *radius + 3.0,
                    );
                } else if !*slammed {
                    *slammed = true;
                    anim_clip = "g0a1";
                    let slam_origin = self.resolve_stomp_origin(scene);

                    sound_calls::push(Call::OneShot {
                        sound: SFX_STOMP[2].to_string(),
                        at: slam_origin.to_array(),
                        group: 13,
                        pitch: -0.20,
                    });
                    sound_calls::push(Call::OneShot {
                        sound: SFX_METAL_SLAM.to_string(),
                        at: slam_origin.to_array(),
                        group: 13,
                        pitch: -0.15,
                    });
                    sound_calls::push(Call::OneShot {
                        sound: SFX_SHOCKWAVE.to_string(),
                        at: slam_origin.to_array(),
                        group: 13,
                        pitch: -0.18,
                    });

                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_FORCE_WAVE,
                        once: true,
                        on: On::Point(slam_origin),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_SPARKS_LARGE,
                        once: true,
                        on: On::Point(slam_origin + Vec3::Z * 0.4),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });

                    // Spawn double-layer expanding radial dust + spark shockwave rings!
                    self.spawn_shockwave_ring(slam_origin, *radius, false);
                    self.spawn_shockwave_ring(slam_origin + Vec3::Z * 0.14, *radius * 1.08, true);
                    self.trigger_flash_light(slam_origin + Vec3::Z * 0.9, Vec3::new(1.0, 0.62, 0.20), 0.35);

                    // Heavy mechanical screen-shake impulse!
                    scene.vfx.shake.shake_camera(0, 680);
                    actions.push(TankBossAction::CameraShake {
                        origin: slam_origin,
                        amplitude_m: 0.34,
                        duration_s: 0.55,
                    });

                    // AoE Damage + Radial Knockback + Brief Stun to everyone hugging the boss!
                    let dmg = if self.is_enraged() { 34 } else { 26 };
                    for t in &living_targets {
                        if t.is_evading {
                            continue;
                        }
                        let away = (t.pos - slam_origin).truncate();
                        let dist = away.length();
                        if dist <= *radius {
                            let dir2 = if dist > 0.05 {
                                away / dist
                            } else {
                                yaw_forward_xy(self.facing)
                            };
                            let kb = Vec3::new(dir2.x * 9.5, dir2.y * 9.5, 2.4);
                            actions.push(TankBossAction::ApplyGroundStompHit {
                                target_sim_id: t.sim_id,
                                damage: dmg,
                                stun_s: 1.5,
                                knockback_vel: kb,
                            });
                        }
                    }
                } else {
                    anim_clip = "g0a1";
                    if *elapsed_s >= STOMP_WINDUP_S + 0.55 {
                        finished_attack = true;
                        self.cd_stomp = 6.8;
                        self.close_dwell_s = 0.0;
                        self.last_attack = Some(TankAttackKind::GroundStomp);
                        self.eval_pause_s = if self.is_enraged() { 0.50 } else { 0.80 };
                    }
                }
            }

            // === ATTACK 4: TWIN RAPID-FIRE SHOULDER BLASTER TURRETS ===
            ActiveAttackState::TwinShoulderTurrets {
                elapsed_s,
                shots_remaining,
                next_shot_s,
                next_is_left,
                target_sim_id,
                last_target_pos,
            } => {
                *elapsed_s += dt;
                anim_clip = if *next_is_left { "b0a1" } else { "b0a2" };

                // Track live target position smoothly during the rapid-fire burst.
                if let Some(t) = living_targets.iter().find(|t| t.sim_id == *target_sim_id) {
                    *last_target_pos = t.pos + Vec3::Z * 1.1;
                } else {
                    *target_sim_id = nearest.sim_id;
                    *last_target_pos = nearest.pos + Vec3::Z * 1.1;
                }
                self.turn_toward(*last_target_pos, dt, 4.5);

                if *shots_remaining > 0 && *elapsed_s >= *next_shot_s {
                    let from_left = *next_is_left;
                    *next_is_left = !*next_is_left;
                    *shots_remaining -= 1;
                    *next_shot_s = *elapsed_s + TURRET_BOLT_CADENCE_S;

                    let muzzle = if from_left {
                        self.shoulder_shots_left_total += 1;
                        self.resolve_hardpoint(scene, "lbullet", FALLBACK_LOCAL_LBULLET)
                    } else {
                        self.shoulder_shots_right_total += 1;
                        self.resolve_hardpoint(scene, "rbullet", FALLBACK_LOCAL_RBULLET)
                    };
                    let dmg = if self.is_enraged() { 14 } else { 11 };
                    self.spawn_shoulder_bolt(muzzle, *last_target_pos, dmg, from_left);
                    sound_calls::push(Call::OneShot {
                        sound: if from_left { SFX_SHOULDER_L } else { SFX_SHOULDER_R }.to_string(),
                        at: muzzle.to_array(),
                        group: 15,
                        pitch: if from_left { -0.05 } else { 0.05 },
                    });
                    self.set_boss_light(scene, muzzle, Vec3::new(1.0, 0.16, 0.08) * 1.2, 8.0);
                }

                if *shots_remaining == 0 && *elapsed_s >= *next_shot_s + 0.18 {
                    finished_attack = true;
                    self.cd_turrets = 3.8;
                    self.last_attack = Some(TankAttackKind::TwinShoulderTurrets);
                    self.eval_pause_s = if self.is_enraged() { 0.45 } else { 0.70 };
                }
            }

            // === ATTACK 5: HEAVY REPULSOR THRUSTERS (MAKE DISTANCE ON COOLDOWN) ===
            ActiveAttackState::RepulsorThrusters {
                elapsed_s,
                start_pos,
                dest_pos,
                ignited,
                mid_burn_sfx_played,
                landed,
                exhaust_hit_applied,
                plume_accum_s,
            } => {
                *elapsed_s += dt;
                let travel_xy = (*dest_pos - *start_pos).truncate();
                let travel_dir_xy = travel_xy.normalize_or_zero();
                let exhaust_dir = Vec3::new(-travel_dir_xy.x * 0.72, -travel_dir_xy.y * 0.72, -0.70)
                    .normalize_or_zero();

                if *elapsed_s < THRUSTER_SPOOL_S {
                    // Stage 1 (`0.0..0.45 s`): Heavy hydraulic spool-up & valve vent telegraph!
                    anim_clip = "ctaunt";
                    self.turn_toward(nearest.pos, dt, 2.6);
                    let p = (*elapsed_s / THRUSTER_SPOOL_S).clamp(0.0, 1.0);
                    let spool_col =
                        Vec3::new(0.42, 0.76, 1.0).lerp(Vec3::new(1.0, 0.56, 0.14), p);
                    self.set_boss_light(
                        scene,
                        self.pos + Vec3::Z * 1.6,
                        spool_col * (0.65 + 1.0 * p),
                        11.5,
                    );

                    // Emit pressurized pre-ignition deck sparks & vented steam plumes!
                    *plume_accum_s += dt * 18.0;
                    let mut emitted = 0u32;
                    while *plume_accum_s >= 1.0 && emitted < 3 {
                        *plume_accum_s -= 1.0;
                        let rot = Quat::from_rotation_z(self.facing);
                        let nozzle_local = if emitted & 1 == 0 {
                            FALLBACK_LOCAL_THRUSTER_VENTRAL_L
                        } else {
                            FALLBACK_LOCAL_THRUSTER_VENTRAL_R
                        };
                        let origin = self.pos + rot * nozzle_local;
                        let ang = self.rng_f32() * TAU;
                        let v = Vec3::new(ang.cos() * 3.2, ang.sin() * 3.2, -3.5 - self.rng_f32() * 2.0);
                        self.spawn_thruster_plume(origin, v, emitted & 1 == 0);
                        emitted += 1;
                    }
                } else if *elapsed_s < THRUSTER_SPOOL_S + THRUSTER_BURN_S {
                    // Stage 2 (`0.45..1.40 s`): Colossal sustained multi-ton thrust burn!
                    anim_clip = "crun";
                    self.turn_toward(nearest.pos, dt, 2.2);

                    if !*ignited {
                        *ignited = true;
                        self.thruster_jumps_total = self.thruster_jumps_total.wrapping_add(1);
                        sound_calls::push(Call::OneShot {
                            sound: SFX_THRUSTER_IGNITE.to_string(),
                            at: start_pos.to_array(),
                            group: 13,
                            pitch: -0.18,
                        });
                        sound_calls::push(Call::OneShot {
                            sound: SFX_THRUSTER_ROCKET.to_string(),
                            at: (*start_pos + Vec3::Z * 1.8).to_array(),
                            group: 13,
                            pitch: -0.22,
                        });
                        sound_calls::push(Call::OneShot {
                            sound: SFX_THRUSTER_LIFT.to_string(),
                            at: start_pos.to_array(),
                            group: 13,
                            pitch: -0.12,
                        });
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: VFX_SPARKS_LARGE,
                            once: true,
                            on: On::Point(*start_pos + Vec3::Z * 0.35),
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.spawn_shockwave_ring(*start_pos + Vec3::Z * 0.08, 4.4, true);
                        self.trigger_flash_light(
                            *start_pos + Vec3::Z * 1.4,
                            Vec3::new(0.52, 0.84, 1.0),
                            0.45,
                        );
                        scene.vfx.shake.shake_camera(0, 850);
                        actions.push(TankBossAction::CameraShake {
                            origin: *start_pos,
                            amplitude_m: 0.30,
                            duration_s: 0.75,
                        });
                        actions.push(TankBossAction::BossBanner {
                            text: "TANK DROID REPULSOR THRUSTERS IGNITED — STAND CLEAR OF EXHAUST WASH!"
                                .to_string(),
                            urgent: false,
                            duration_s: 2.4,
                        });
                    }

                    // Scorching exhaust wash hit check at ignition for crowding targets!
                    if !*exhaust_hit_applied {
                        *exhaust_hit_applied = true;
                        let wash_dmg = if self.is_enraged() { 24 } else { 18 };
                        for t in &living_targets {
                            if t.is_evading {
                                continue;
                            }
                            let delta = (t.pos - *start_pos).truncate();
                            let dist = delta.length();
                            if dist <= THRUSTER_EXHAUST_RANGE_M {
                                let push_dir = if dist > 0.05 {
                                    delta / dist
                                } else if travel_dir_xy.length_squared() > 1e-4 {
                                    -travel_dir_xy
                                } else {
                                    -yaw_forward_xy(self.facing)
                                };
                                let push_vel =
                                    Vec3::new(push_dir.x * 7.5, push_dir.y * 7.5, 1.6);
                                self.apply_burn_dot(t.sim_id, 3.0, 5);
                                actions.push(TankBossAction::ApplyThrusterExhaustHit {
                                    target_sim_id: t.sim_id,
                                    damage: wash_dmg,
                                    burn_duration_s: 3.0,
                                    push_vel,
                                });
                                sound_calls::push(Call::OneShot {
                                    sound: SFX_FLAME_HIT.to_string(),
                                    at: (t.pos + Vec3::Z * 1.1).to_array(),
                                    group: 13,
                                    pitch: -0.05,
                                });
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: VFX_FLAME_IMPACT,
                                    once: true,
                                    on: On::Point(t.pos + Vec3::Z * 1.0),
                                    other: None,
                                    source_flag: 0,
                                    target_flag: 0,
                                    size: None,
                                });
                            }
                        }
                    }

                    if !*mid_burn_sfx_played && *elapsed_s >= THRUSTER_SPOOL_S + 0.30 {
                        *mid_burn_sfx_played = true;
                        sound_calls::push(Call::OneShot {
                            sound: SFX_THRUSTER_BURN.to_string(),
                            at: self.pos.to_array(),
                            group: 13,
                            pitch: -0.16,
                        });
                        sound_calls::push(Call::OneShot {
                            sound: SFX_THRUSTER_ROAR.to_string(),
                            at: self.pos.to_array(),
                            group: 13,
                            pitch: -0.10,
                        });
                    }

                    // Heavy smoothstep XY translation + weighty `+1.15 m` parabolic hover-thrust arc!
                    let burn_t = ((*elapsed_s - THRUSTER_SPOOL_S) / THRUSTER_BURN_S).clamp(0.0, 1.0);
                    let ease = burn_t * burn_t * (3.0 - 2.0 * burn_t);
                    let xy_clamped = clamp_to_hangar_floor(start_pos.lerp(*dest_pos, ease));
                    let lift_z = 4.0 * burn_t * (1.0 - burn_t) * THRUSTER_PEAK_LIFT_M;
                    self.pos = Vec3::new(xy_clamped.x, xy_clamped.y, HANGAR_FLOOR_Z + lift_z);

                    // Blazing plasma-orange dynamic exhaust glow sweeping across the steel deck!
                    self.set_boss_light(
                        scene,
                        Vec3::new(self.pos.x, self.pos.y, HANGAR_FLOOR_Z + 1.2),
                        Vec3::new(0.88, 0.62, 0.28) * 1.55,
                        15.0,
                    );

                    // Continuous torrent of scorched smoke, plasma embers & floor sparks (`~42/s`)!
                    *plume_accum_s += dt * 42.0;
                    let mut emitted = 0u32;
                    while *plume_accum_s >= 1.0 && emitted < 4 {
                        *plume_accum_s -= 1.0;
                        let rot = Quat::from_rotation_z(self.facing);
                        let local_nozzle = match emitted & 3 {
                            0 => FALLBACK_LOCAL_THRUSTER_FLANK_L,
                            1 => FALLBACK_LOCAL_THRUSTER_FLANK_R,
                            2 => FALLBACK_LOCAL_THRUSTER_VENTRAL_L,
                            _ => FALLBACK_LOCAL_THRUSTER_VENTRAL_R,
                        };
                        let origin = self.pos + rot * local_nozzle;
                        let jitter = Vec3::new(
                            (self.rng_f32() - 0.5) * 3.8,
                            (self.rng_f32() - 0.5) * 3.8,
                            (self.rng_f32() - 0.5) * 1.4,
                        );
                        let speed = 8.5 + self.rng_f32() * 4.5;
                        let is_spark = (self.rng_u32() & 1) == 0;
                        self.spawn_thruster_plume(origin, exhaust_dir * speed + jitter, is_spark);
                        emitted += 1;
                    }
                } else {
                    // Stage 3 (`1.40..1.70 s`): Heavy multi-ton armored touchdown!
                    anim_clip = "g0a1";
                    self.turn_toward(nearest.pos, dt, 3.0);

                    if !*landed {
                        *landed = true;
                        let landed_floor = clamp_thruster_landing(*dest_pos);
                        self.pos = Vec3::new(landed_floor.x, landed_floor.y, HANGAR_FLOOR_Z);
                        sound_calls::push(Call::OneShot {
                            sound: SFX_STOMP[2].to_string(),
                            at: self.pos.to_array(),
                            group: 13,
                            pitch: -0.22,
                        });
                        sound_calls::push(Call::OneShot {
                            sound: SFX_METAL_SLAM.to_string(),
                            at: self.pos.to_array(),
                            group: 13,
                            pitch: -0.18,
                        });
                        sound_calls::push(Call::OneShot {
                            sound: SFX_METAL_DROID.to_string(),
                            at: self.pos.to_array(),
                            group: 13,
                            pitch: -0.14,
                        });
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: VFX_SPARKS_LARGE,
                            once: true,
                            on: On::Point(self.pos + Vec3::Z * 0.3),
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.spawn_shockwave_ring(self.pos + Vec3::Z * 0.08, 3.6, false);
                        self.spawn_shockwave_ring(self.pos + Vec3::Z * 0.14, 3.9, true);
                        self.trigger_flash_light(
                            self.pos + Vec3::Z * 0.8,
                            Vec3::new(1.0, 0.58, 0.18),
                            0.32,
                        );
                        scene.vfx.shake.shake_camera(0, 520);
                        actions.push(TankBossAction::CameraShake {
                            origin: self.pos,
                            amplitude_m: 0.24,
                            duration_s: 0.42,
                        });
                        for k in 0..6 {
                            let a = (k as f32 / 6.0) * TAU + self.rng_f32() * 0.35;
                            let vz = 1.2 + self.rng_f32() * 1.1;
                            self.spawn_thruster_plume(
                                self.pos + Vec3::new(a.cos() * 0.8, a.sin() * 0.8, 0.25),
                                Vec3::new(a.cos() * 6.5, a.sin() * 6.5, vz),
                                k % 2 == 0,
                            );
                        }
                    }

                    if *elapsed_s >= THRUSTER_SPOOL_S + THRUSTER_BURN_S + THRUSTER_LAND_S {
                        finished_attack = true;
                        self.cd_thrusters = if self.is_enraged() {
                            THRUSTER_COOLDOWN_P2_S
                        } else {
                            THRUSTER_COOLDOWN_P1_S
                        };
                        self.close_dwell_s = 0.0;
                        self.last_attack = Some(TankAttackKind::RepulsorThrusters);
                        // Immediately prime ranged punishing follow-up after creating distance!
                        self.cd_turrets = self.cd_turrets.min(0.25);
                        self.cd_grenades = self.cd_grenades.min(0.45);
                        self.eval_pause_s = 0.35;
                    }
                }
            }

            // === EVALUATING / STALKING PURSUIT ===
            ActiveAttackState::None => {
                self.turn_toward(nearest.pos, dt, 3.0);

                // Heavy bipedal pursuit step if target is beyond optimal mid-range (`> 7.0 m`).
                if nearest_dist > 7.0 {
                    let speed = if self.is_enraged() { 3.75 } else { 2.85 };
                    let step_dir = (nearest.pos - self.pos).truncate().normalize_or_zero();
                    let next_pos = clamp_to_hangar_floor(
                        self.pos + Vec3::new(step_dir.x * speed * dt, step_dir.y * speed * dt, 0.0),
                    );
                    let moved = (next_pos - self.pos).truncate().length();
                    self.pos = next_pos;
                    anim_clip = if self.is_enraged() { "crun" } else { "cwalk" };
                    self.footstep_accum_m += moved;
                    if self.footstep_accum_m >= 2.2 {
                        self.footstep_accum_m -= 2.2;
                        let sfx = SFX_STOMP[self.footstep_idx % SFX_STOMP.len()];
                        self.footstep_idx = self.footstep_idx.wrapping_add(1);
                        sound_calls::push(Call::OneShot {
                            sound: sfx.to_string(),
                            at: self.pos.to_array(),
                            group: 13,
                            pitch: -0.18,
                        });
                    }
                }

                self.eval_pause_s = (self.eval_pause_s - dt).max(0.0);
                if self.eval_pause_s <= 0.0 {
                    if let Some(chosen) =
                        self.choose_next_attack(&living_targets, &input.party, nearest)
                    {
                        state = chosen;
                    }
                }
            }
        }

        self.active_attack = if finished_attack {
            ActiveAttackState::None
        } else {
            state
        };

        if let Some(sim_id) = self.bound_sim_id {
            actions.push(TankBossAction::SyncBossPose {
                sim_id,
                pos: self.pos,
                facing: self.facing,
                anim_clip,
            });
        }
    }

    fn choose_next_attack(
        &mut self,
        living: &[&TankPartyTarget],
        party: &[TankPartyTarget],
        nearest: &TankPartyTarget,
    ) -> Option<ActiveAttackState> {
        let nearest_dist = (nearest.pos - self.pos).truncate().length();
        let ranged_target = living
            .iter()
            .copied()
            .max_by(|a, b| {
                (a.pos - self.pos)
                    .length_squared()
                    .total_cmp(&(b.pos - self.pos).length_squared())
            })
            .unwrap_or(nearest);

        // Detect clustered party members (`2+` within `4.5 m` of each other) for Grenade Barrage!
        let mut cluster_center: Option<Vec3> = None;
        for i in 0..living.len() {
            for j in (i + 1)..living.len() {
                if (living[i].pos - living[j].pos).truncate().length() <= 4.5 {
                    let mid = (living[i].pos + living[j].pos) * 0.5;
                    if (mid - self.pos).truncate().length() >= 5.0 {
                        cluster_center = Some(mid);
                        break;
                    }
                }
            }
        }

        // Priority 1A: Anti-melee punish! Heavy Ground-Stomp Shockwave when party hugs Tank Droid!
        if nearest_dist <= STOMP_TRIGGER_RANGE_M
            && self.cd_stomp <= 0.0
            && self.last_attack != Some(TankAttackKind::GroundStomp)
        {
            let radius = if self.is_enraged() {
                STOMP_RADIUS_P2
            } else {
                STOMP_RADIUS_P1
            };
            sound_calls::push(Call::OneShot {
                sound: SFX_STOMP[0].to_string(),
                at: self.pos.to_array(),
                group: 13,
                pitch: -0.25,
            });
            return Some(ActiveAttackState::GroundStomp {
                elapsed_s: 0.0,
                slammed: false,
                radius,
            });
        }

        // Priority 1B: Heavy Repulsor Thrusters — fire massive dorsal/ventral thrusters to blast
        // clear across the Shuttle Hangar when melee threats crowd in and thrusters are ready!
        if nearest_dist <= THRUSTER_TRIGGER_RANGE_M
            && self.cd_thrusters <= 0.0
            && self.last_attack != Some(TankAttackKind::RepulsorThrusters)
            && let Some(dest_pos) = Self::select_thruster_escape_destination(self.pos, party)
        {
            sound_calls::push(Call::OneShot {
                sound: SFX_THRUSTER_SPOOL.to_string(),
                at: (self.pos + Vec3::Z * 2.2).to_array(),
                group: 13,
                pitch: -0.14,
            });
            sound_calls::push(Call::OneShot {
                sound: SFX_THRUSTER_VENT.to_string(),
                at: (self.pos + Vec3::Z * 1.5).to_array(),
                group: 13,
                pitch: -0.10,
            });
            return Some(ActiveAttackState::RepulsorThrusters {
                elapsed_s: 0.0,
                start_pos: self.pos,
                dest_pos,
                ignited: false,
                mid_burn_sfx_played: false,
                landed: false,
                exhaust_hit_applied: false,
                plume_accum_s: 0.0,
            });
        }

        // Priority 2: Close-to-mid Sweeping Flamethrower Cone (`<= 9.5 m`).
        if nearest_dist <= 9.5
            && self.cd_flamethrower <= 0.0
            && self.last_attack != Some(TankAttackKind::Flamethrower)
        {
            sound_calls::push(Call::OneShot {
                sound: SFX_FLAME_IGNITE.to_string(),
                at: (self.pos + Vec3::Z * 2.4).to_array(),
                group: 13,
                pitch: -0.10,
            });
            return Some(ActiveAttackState::Flamethrower {
                elapsed_s: 0.0,
                duration_s: if self.is_enraged() {
                    FLAMER_SWEEP_S_P2
                } else {
                    FLAMER_SWEEP_S_P1
                },
                center_yaw: self.facing,
                sweep_half_rad: if self.is_enraged() {
                    47.5_f32.to_radians()
                } else {
                    32.5_f32.to_radians()
                },
                sweep_sign: if self.rng_u32() & 1 == 0 { 1.0 } else { -1.0 },
                ignited: false,
                hit_tick_accum_s: 0.15,
                particle_accum_s: 0.0,
            });
        }

        // Priority 3: Clustered party or mid/long range -> Infinite Grenade Barrage!
        if self.cd_grenades <= 0.0
            && (cluster_center.is_some()
                || ((ranged_target.pos - self.pos).truncate().length() >= 5.5
                    && self.last_attack != Some(TankAttackKind::GrenadeBarrage)))
        {
            let target_center = cluster_center.unwrap_or(ranged_target.pos);
            return Some(ActiveAttackState::GrenadeBarrage {
                elapsed_s: 0.0,
                salvo_remaining: if self.is_enraged() { 3 } else { 2 },
                next_launch_s: 0.22,
                target_center,
            });
        }

        // Priority 4: Twin Rapid-Fire Shoulder Blaster Turrets!
        if self.cd_turrets <= 0.0 {
            return Some(ActiveAttackState::TwinShoulderTurrets {
                elapsed_s: 0.0,
                shots_remaining: if self.is_enraged() {
                    TURRET_BURST_P2
                } else {
                    TURRET_BURST_P1
                },
                next_shot_s: TURRET_WINDUP_S,
                next_is_left: true,
                target_sim_id: ranged_target.sim_id,
                last_target_pos: ranged_target.pos + Vec3::Z * 1.1,
            });
        }

        // Fallback if stomp/turret/grenade are on brief cooldown: launch flamethrower if close or grenade barrage.
        if nearest_dist <= 9.5 && self.cd_flamethrower <= 0.0 {
            return Some(ActiveAttackState::Flamethrower {
                elapsed_s: 0.0,
                duration_s: if self.is_enraged() {
                    FLAMER_SWEEP_S_P2
                } else {
                    FLAMER_SWEEP_S_P1
                },
                center_yaw: self.facing,
                sweep_half_rad: if self.is_enraged() {
                    47.5_f32.to_radians()
                } else {
                    32.5_f32.to_radians()
                },
                sweep_sign: 1.0,
                ignited: false,
                hit_tick_accum_s: 0.15,
                particle_accum_s: 0.0,
            });
        }
        None
    }

    // --- Phase Transitions (Enraged Overdrive & Core Detonation Death) ---------------------------

    fn trigger_enrage_overdrive(&mut self, scene: &mut Scene, actions: &mut Vec<TankBossAction>) {
        // Immediate cooldown surge so Enraged Phase 2 hits with palpable menace!
        self.cd_flamethrower *= 0.5;
        self.cd_grenades *= 0.5;
        self.cd_stomp *= 0.5;
        self.cd_turrets *= 0.5;
        self.cd_thrusters *= 0.5;

        sound_calls::push(Call::OneShot {
            sound: SFX_ENRAGE_SHIELD.to_string(),
            at: (self.pos + Vec3::Z * 2.4).to_array(),
            group: 13,
            pitch: -0.22,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_TANK_DAMAGE.to_string(),
            at: (self.pos + Vec3::Z * 2.8).to_array(),
            group: 13,
            pitch: -0.18,
        });
        if let Some(inst) = self.scene_inst {
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: VFX_OVERDRIVE_SHELL,
                once: false,
                on: On::Instance(inst),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: Some(5),
            });
        }
        scene.vfx.shake.shake_camera(0, 620);
        self.trigger_flash_light(self.pos + Vec3::Z * 2.8, Vec3::new(1.0, 0.22, 0.05), 0.55);
        actions.push(TankBossAction::CameraShake {
            origin: self.pos,
            amplitude_m: 0.26,
            duration_s: 0.55,
        });
        actions.push(TankBossAction::BossBanner {
            text: "TANK DROID OVERDRIVE ENGAGED — WEAPONS SYSTEMS AT MAXIMUM OUTPUT!".to_string(),
            urgent: true,
            duration_s: 4.5,
        });
    }

    fn clear_all_active_hazards_for_cutscene(&mut self, scene: &mut Scene) {
        self.active_attack = ActiveAttackState::None;
        // Ground the chassis cleanly if cutscene triggered mid-thruster-leap!
        self.pos.z = HANGAR_FLOOR_Z;
        self.party_burns.clear();
        for f in &mut self.flames {
            f.active = false;
        }
        for g in &mut self.grenades {
            g.active = false;
        }
        for s in &mut self.shockwaves {
            s.active = false;
        }
        for b in &mut self.bolts {
            b.active = false;
        }
        for p in &mut self.thruster_plumes {
            p.active = false;
        }
        for &slot in &self.flame_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.grenade_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.telegraph_outer_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.telegraph_inner_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.shockwave_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.bolt_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.thruster_jet_pool {
            hide_pool_slot(scene, slot);
        }
        for &slot in &self.thruster_plume_pool {
            hide_pool_slot(scene, slot);
        }
    }

    fn enter_death_sequence(&mut self, scene: &mut Scene, actions: &mut Vec<TankBossAction>) {
        self.phase = TankBossPhase::Dead;
        self.active_attack = ActiveAttackState::None;
        self.pos.z = HANGAR_FLOOR_Z;
        // Cancel all un-detonated grenades cleanly so dead boss never cheap-shots during victory.
        for g in &mut self.grenades {
            g.active = false;
        }
        if let Some(inst) = self.scene_inst {
            let _ = scene.delete_visual_effect(On::Instance(inst), VFX_OVERDRIVE_SHELL);
        }

        if !self.death_dispatched {
            self.death_dispatched = true;
            let blast_pos = self.pos + Vec3::Z * 2.2;
            sound_calls::push(Call::OneShot {
                sound: SFX_TANK_DIE.to_string(),
                at: blast_pos.to_array(),
                group: 13,
                pitch: -0.08,
            });
            sound_calls::push(Call::OneShot {
                sound: SFX_EXPLODE_1.to_string(),
                at: blast_pos.to_array(),
                group: 13,
                pitch: -0.10,
            });
            sound_calls::push(Call::OneShot {
                sound: SFX_EXPLODE_2.to_string(),
                at: (blast_pos + Vec3::Z * 1.2).to_array(),
                group: 13,
                pitch: -0.16,
            });
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: VFX_DROID_EXPLODE_1,
                once: true,
                on: On::Point(blast_pos),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: VFX_DROID_EXPLODE_2,
                once: true,
                on: On::Point(blast_pos + Vec3::Z * 1.1),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
            self.spawn_shockwave_ring(self.pos + Vec3::Z * 0.2, 7.5, true);
            self.trigger_flash_light(blast_pos, Vec3::new(1.0, 0.55, 0.14), 0.75);
            scene.vfx.shake.shake_camera(0, 950);

            actions.push(TankBossAction::CameraShake {
                origin: blast_pos,
                amplitude_m: 0.42,
                duration_s: 0.85,
            });
            actions.push(TankBossAction::BossBanner {
                text: "TANK DROID DESTROYED — SHUTTLE HANGAR CLEAR!".to_string(),
                urgent: false,
                duration_s: 4.5,
            });
            if let Some(sim_id) = self.bound_sim_id {
                actions.push(TankBossAction::SyncBossDeath { sim_id });
                actions.push(TankBossAction::NotifyBossDefeatedForNarrative {
                    sim_id,
                    boss_pos: self.pos,
                    honor_awakened: self.honor_awakened,
                });
            }
        }
    }

    // --- Projectile / VFX Spawners ---------------------------------------------------------------

    fn spawn_thruster_plume(&mut self, origin: Vec3, vel: Vec3, is_plasma_spark: bool) {
        let Some(slot) = self.thruster_plumes.iter().position(|p| !p.active) else {
            return;
        };
        let roll = self.rng_f32() * TAU;
        let max_age = if is_plasma_spark {
            0.34 + self.rng_f32() * 0.22
        } else {
            0.55 + self.rng_f32() * 0.32
        };
        let scale = if is_plasma_spark {
            0.42 + self.rng_f32() * 0.28
        } else {
            0.78 + self.rng_f32() * 0.42
        };
        self.thruster_plumes[slot] = ThrusterPlumeParticle {
            active: true,
            pos: origin,
            vel,
            age_s: 0.0,
            max_age_s: max_age,
            base_scale: scale,
            roll_rad: roll,
            is_plasma_spark,
        };
    }

    fn spawn_flame_particle(&mut self, origin: Vec3, vel: Vec3) {
        let Some(slot) = self.flames.iter().position(|f| !f.active) else {
            return;
        };
        let roll = self.rng_f32() * TAU;
        let max_age = 0.65 + self.rng_f32() * 0.28;
        let scale = 0.62 + self.rng_f32() * 0.34;
        self.flames[slot] = FlameParticle {
            active: true,
            pos: origin,
            vel,
            age_s: 0.0,
            max_age_s: max_age,
            base_scale: scale,
            roll_rad: roll,
        };
    }

    fn launch_grenade(&mut self, start_pos: Vec3, target_pos: Vec3, kind: TankGrenadeKind) {
        let Some(slot) = self.grenades.iter().position(|g| !g.active) else {
            return;
        };
        let dist = (target_pos - start_pos).truncate().length();
        // Guaranteed `1.05..1.25 s` ballistic flight -> fair `~1.0–1.3 s` ground ring warning!
        let flight_s = (1.05 + (dist / 24.0) * 0.20).clamp(GRENADE_FLIGHT_MIN_S, GRENADE_FLIGHT_MAX_S);
        let vx = (target_pos.x - start_pos.x) / flight_s;
        let vy = (target_pos.y - start_pos.y) / flight_s;
        let vz = (target_pos.z - start_pos.z + 0.5 * GRENADE_GRAVITY * flight_s * flight_s) / flight_s;

        self.grenades[slot] = ActiveTankGrenade {
            active: true,
            kind,
            start_pos,
            target_pos,
            pos: start_pos,
            vel: Vec3::new(vx, vy, vz),
            elapsed_s: 0.0,
            flight_s,
            blast_radius: kind.blast_radius(),
            damage: kind.base_damage(self.is_enraged()),
            beep_cd_s: 0.32,
        };
        self.grenades_fired_total = self.grenades_fired_total.wrapping_add(1);

        sound_calls::push(Call::OneShot {
            sound: SFX_GRENADE_TOSS.to_string(),
            at: start_pos.to_array(),
            group: 14,
            pitch: -0.15,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_GRENADE_BEEP.to_string(),
            at: target_pos.to_array(),
            group: 13,
            pitch: 0.10,
        });
    }

    fn spawn_shockwave_ring(&mut self, origin: Vec3, max_radius: f32, is_spark_layer: bool) {
        let Some(slot) = self.shockwaves.iter().position(|s| !s.active) else {
            return;
        };
        self.shockwaves[slot] = ShockwaveRing {
            active: true,
            origin,
            age_s: 0.0,
            duration_s: if is_spark_layer { 0.42 } else { 0.56 },
            start_radius: 1.1,
            max_radius,
            is_spark_layer,
        };
    }

    fn spawn_shoulder_bolt(&mut self, origin: Vec3, target_pos: Vec3, damage: i32, from_left: bool) {
        let Some(slot) = self.bolts.iter().position(|b| !b.active) else {
            return;
        };
        let mut dir = (target_pos - origin).normalize_or_zero();
        if dir.length_squared() < 1e-4 {
            let f = yaw_forward_xy(self.facing);
            dir = Vec3::new(f.x, f.y, 0.0);
        }
        // Subtle twin-turret rapid-fire spread (`±2.2°`).
        let spread = (self.rng_f32() - 0.5) * 0.076;
        let (s, c) = spread.sin_cos();
        dir = Vec3::new(dir.x * c - dir.y * s, dir.x * s + dir.y * c, dir.z).normalize_or_zero();
        let max_age = ((target_pos - origin).length() / TURRET_BOLT_SPEED_MPS + 0.35).clamp(0.4, 1.3);

        self.bolts[slot] = ShoulderBolt {
            active: true,
            from_left,
            pos: origin,
            vel: dir * TURRET_BOLT_SPEED_MPS,
            age_s: 0.0,
            max_age_s: max_age,
            damage,
        };
    }

    fn apply_burn_dot(&mut self, sim_id: u32, duration_s: f32, dmg_per_tick: i32) {
        let entry = self.party_burns.entry(sim_id).or_default();
        entry.remaining_s = entry.remaining_s.max(duration_s);
        entry.dmg_per_tick = entry.dmg_per_tick.max(dmg_per_tick);
    }

    fn step_party_burns(
        &mut self,
        dt: f32,
        party: &[TankPartyTarget],
        actions: &mut Vec<TankBossAction>,
    ) {
        self.party_burns.retain(|&sim_id, burn| {
            let alive = party.iter().any(|t| t.sim_id == sim_id && t.is_alive);
            if !alive || burn.remaining_s <= 0.0 {
                return false;
            }
            burn.remaining_s = (burn.remaining_s - dt).max(0.0);
            burn.tick_accum_s += dt;
            if burn.tick_accum_s >= 1.0 {
                burn.tick_accum_s -= 1.0;
                actions.push(TankBossAction::ApplyBurnDotTick {
                    target_sim_id: sim_id,
                    damage: burn.dmg_per_tick,
                    remaining_s: burn.remaining_s,
                });
            }
            burn.remaining_s > 0.0
        });
    }

    // --- 3D Scene Visual & Projectile Stepping ---------------------------------------------------

    fn step_all_vfx(
        &mut self,
        dt: f32,
        input: &TankBossSimInput,
        scene: &mut Scene,
        actions: &mut Vec<TankBossAction>,
    ) {
        let cam_pos = input.camera_pos;

        // 1. Step & render sweeping Flamethrower cone sprites!
        for (i, f) in self.flames.iter_mut().enumerate() {
            let Some(&slot) = self.flame_pool.get(i) else {
                continue;
            };
            if !f.active {
                hide_pool_slot(scene, slot);
                continue;
            }
            f.age_s += dt;
            if f.age_s >= f.max_age_s {
                f.active = false;
                hide_pool_slot(scene, slot);
                continue;
            }
            let t01 = (f.age_s / f.max_age_s).clamp(0.0, 1.0);
            f.pos += f.vel * dt;
            // Clamp flame stream cleanly above hangar deck floor so it sweeps across boots!
            f.pos.z = f.pos.z.max(HANGAR_FLOOR_Z + 0.30);
            f.vel *= 1.0 - (dt * 1.15).min(0.4);
            f.roll_rad += 2.2 * dt;

            let scale = f.base_scale * (0.58 + 2.45 * t01);
            let alpha = ((1.0 - t01).powf(0.80) * 0.94).clamp(0.0, 0.96);
            // Hot white-yellow nozzle core -> incandescent orange -> deep crimson tip!
            let color = if t01 < 0.35 {
                Vec3::new(1.0, 0.94, 0.55).lerp(Vec3::new(1.0, 0.48, 0.06), t01 / 0.35)
            } else {
                Vec3::new(1.0, 0.48, 0.06).lerp(Vec3::new(0.82, 0.10, 0.02), (t01 - 0.35) / 0.65)
            };
            let rot = billboard_orientation(f.pos, cam_pos, f.roll_rad);
            let m = Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, f.pos);
            update_pool_slot(scene, slot, m, color, color, alpha, 2.7);
        }

        // 2. Step arcing Infinite Grenades + collect Glowing Ground Telegraph Rings!
        let mut telegraphs: Vec<(Vec3, f32, f32, Vec3)> = Vec::new();

        // Also show radial ground stomp telegraph ring during `GroundStomp` wind-up!
        if let ActiveAttackState::GroundStomp {
            elapsed_s,
            slammed: false,
            radius,
        } = self.active_attack
        {
            let p = (elapsed_s / STOMP_WINDUP_S).clamp(0.0, 1.0);
            telegraphs.push((
                Vec3::new(self.pos.x, self.pos.y, HANGAR_FLOOR_Z + 0.07),
                radius,
                p,
                Vec3::new(1.0, 0.24, 0.06),
            ));
        }

        // Also show pulsing blue-orange exhaust hazard ring during `RepulsorThrusters` spool!
        if let ActiveAttackState::RepulsorThrusters {
            elapsed_s,
            start_pos,
            ..
        } = self.active_attack
            && elapsed_s < THRUSTER_SPOOL_S
        {
            let p = (elapsed_s / THRUSTER_SPOOL_S).clamp(0.0, 1.0);
            let col = Vec3::new(0.28, 0.78, 1.0).lerp(Vec3::new(1.0, 0.46, 0.10), p);
            telegraphs.push((
                Vec3::new(start_pos.x, start_pos.y, HANGAR_FLOOR_Z + 0.07),
                THRUSTER_EXHAUST_RANGE_M,
                p,
                col,
            ));
        }

        // Also show a pulsing flame-zone telegraph arc ahead during `Flamethrower` wind-up!
        if let ActiveAttackState::Flamethrower {
            elapsed_s,
            center_yaw,
            ..
        } = self.active_attack
            && elapsed_s < FLAMER_WINDUP_S
        {
            let p = (elapsed_s / FLAMER_WINDUP_S).clamp(0.0, 1.0);
            let fwd = yaw_forward_xy(center_yaw);
            telegraphs.push((
                Vec3::new(
                    self.pos.x + fwd.x * 4.5,
                    self.pos.y + fwd.y * 4.5,
                    HANGAR_FLOOR_Z + 0.07,
                ),
                4.2,
                p,
                Vec3::new(1.0, 0.56, 0.08),
            ));
        }

        for i in 0..self.grenades.len() {
            let slot = self.grenade_pool.get(i).copied();
            if !self.grenades[i].active {
                if let Some(s) = slot {
                    hide_pool_slot(scene, s);
                }
                continue;
            }
            self.grenades[i].elapsed_s += dt;
            let g = self.grenades[i];
            let t = g.elapsed_s.min(g.flight_s);
            let pos = Vec3::new(
                g.start_pos.x + g.vel.x * t,
                g.start_pos.y + g.vel.y * t,
                g.start_pos.z + g.vel.z * t - 0.5 * GRENADE_GRAVITY * t * t,
            );
            self.grenades[i].pos = pos;
            self.grenades[i].beep_cd_s -= dt;
            if self.grenades[i].beep_cd_s <= 0.0 && g.elapsed_s < g.flight_s - 0.1 {
                self.grenades[i].beep_cd_s = 0.28;
                sound_calls::push(Call::OneShot {
                    sound: SFX_GRENADE_BEEP.to_string(),
                    at: g.target_pos.to_array(),
                    group: 13,
                    pitch: 0.22 + (g.elapsed_s / g.flight_s) * 0.28,
                });
            }

            if g.elapsed_s >= g.flight_s {
                self.grenades[i].active = false;
                if let Some(s) = slot {
                    hide_pool_slot(scene, s);
                }
                self.detonate_grenade(g, &input.party, scene, actions);
            } else {
                // Render glowing spinning grenade canister in mid-air!
                if let Some(s) = slot {
                    let spin = Quat::from_euler(
                        glam::EulerRot::XYZ,
                        self.clock_s * 9.0 + i as f32,
                        self.clock_s * 7.0,
                        0.0,
                    );
                    let m = Mat4::from_scale_rotation_translation(Vec3::splat(0.24), spin, pos);
                    let col = g.kind.telegraph_color();
                    update_pool_slot(scene, s, m, col, col, 0.96, 3.0);
                }
                // Queue its glowing ground telegraph impact ring (`0% -> 100%` warning fill)!
                let progress = (g.elapsed_s / g.flight_s).clamp(0.0, 1.0);
                telegraphs.push((
                    Vec3::new(g.target_pos.x, g.target_pos.y, HANGAR_FLOOR_Z + 0.06),
                    g.blast_radius,
                    progress,
                    g.kind.telegraph_color(),
                ));
            }
        }

        // Render all active glowing ground telegraph outer & inner filling rings!
        for i in 0..self.telegraph_outer_pool.len() {
            let outer_slot = self.telegraph_outer_pool[i];
            let inner_slot = self.telegraph_inner_pool[i];
            if let Some(&(pos, radius, progress, color)) = telegraphs.get(i) {
                let pulse = 0.65 + 0.35 * (self.clock_s * (10.0 + progress * 16.0)).sin().abs();
                let m_outer = Mat4::from_scale_rotation_translation(
                    Vec3::new(radius * 2.0, radius * 2.0, 1.0),
                    Quat::IDENTITY,
                    pos,
                );
                update_pool_slot(scene, outer_slot, m_outer, color, color, 0.78 * pulse, 2.7);

                let inner_r = (radius * (0.14 + 0.86 * progress)).max(0.25);
                let m_inner = Mat4::from_scale_rotation_translation(
                    Vec3::new(inner_r * 2.0, inner_r * 2.0, 1.0),
                    Quat::IDENTITY,
                    pos + Vec3::Z * 0.015,
                );
                let hot_col = color.lerp(Vec3::ONE, progress * 0.45);
                update_pool_slot(
                    scene,
                    inner_slot,
                    m_inner,
                    hot_col,
                    hot_col,
                    0.42 + 0.45 * progress,
                    2.4 + progress * 0.9,
                );
            } else {
                hide_pool_slot(scene, outer_slot);
                hide_pool_slot(scene, inner_slot);
            }
        }

        // 3. Step & render expanding radial Ground-Stomp Shockwave dust/spark rings!
        for (i, sw) in self.shockwaves.iter_mut().enumerate() {
            let Some(&slot) = self.shockwave_pool.get(i) else {
                continue;
            };
            if !sw.active {
                hide_pool_slot(scene, slot);
                continue;
            }
            sw.age_s += dt;
            if sw.age_s >= sw.duration_s {
                sw.active = false;
                hide_pool_slot(scene, slot);
                continue;
            }
            let t01 = (sw.age_s / sw.duration_s).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t01) * (1.0 - t01);
            let radius = sw.start_radius + (sw.max_radius - sw.start_radius) * ease;
            let alpha = ((1.0 - t01).powf(1.2) * 0.92).clamp(0.0, 0.95);
            let col = if sw.is_spark_layer {
                Vec3::new(1.0, 0.72, 0.24)
            } else {
                Vec3::new(0.86, 0.76, 0.62)
            };
            let m = Mat4::from_scale_rotation_translation(
                Vec3::new(radius * 2.0, radius * 2.0, 1.0),
                Quat::from_rotation_z(t01 * 1.4),
                Vec3::new(sw.origin.x, sw.origin.y, HANGAR_FLOOR_Z + 0.09),
            );
            update_pool_slot(scene, slot, m, col, col, alpha, 2.8);
        }

        // 4. Step & render Twin Rapid-Fire Shoulder Blaster Bolts + hit / deflection detection!
        for (i, b) in self.bolts.iter_mut().enumerate() {
            let Some(&slot) = self.bolt_pool.get(i) else {
                continue;
            };
            if !b.active {
                hide_pool_slot(scene, slot);
                continue;
            }
            let prev = b.pos;
            b.age_s += dt;
            b.pos += b.vel * dt;
            if b.age_s >= b.max_age_s {
                b.active = false;
                hide_pool_slot(scene, slot);
                continue;
            }

            let mut hit_target: Option<&TankPartyTarget> = None;
            for t in input.party.iter().filter(|t| t.is_alive && !t.is_evading) {
                let chest = t.pos + Vec3::Z * 1.12;
                if segment_point_dist_sq(prev, b.pos, chest) <= 0.58 * 0.58 {
                    hit_target = Some(t);
                    break;
                }
            }

            if let Some(t) = hit_target {
                b.active = false;
                hide_pool_slot(scene, slot);
                if t.is_deflecting {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_BLASTER_DEFLECT,
                        once: true,
                        on: On::Point(b.pos),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    actions.push(TankBossAction::ShoulderBoltDeflected {
                        target_sim_id: t.sim_id,
                        impact_pos: b.pos,
                        from_left_shoulder: b.from_left,
                    });
                } else {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_SPARKS_BLASTER,
                        once: true,
                        on: On::Point(b.pos),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    actions.push(TankBossAction::ApplyShoulderBoltHit {
                        target_sim_id: t.sim_id,
                        damage: b.damage,
                        from_left_shoulder: b.from_left,
                    });
                }
                continue;
            }

            let dir = b.vel.normalize_or_zero();
            let rot = beam_orientation(dir);
            let m = Mat4::from_scale_rotation_translation(
                Vec3::new(0.085, 1.85, 0.085),
                rot,
                b.pos,
            );
            let col = Vec3::new(1.0, 0.14, 0.06);
            update_pool_slot(scene, slot, m, col, col, 0.98, 3.4);
        }

        // 4B. Render 4 synchronized Heavy Repulsor Thruster Mach plasma jet cones (2 outboard flank + 2 ventral)!
        let jet_visual = match self.active_attack {
            ActiveAttackState::RepulsorThrusters {
                elapsed_s,
                start_pos,
                dest_pos,
                ..
            } => {
                let raw_travel = (dest_pos - start_pos).truncate();
                let travel_xy = if raw_travel.length_squared() > 1e-4 {
                    raw_travel.normalize()
                } else {
                    -yaw_forward_xy(self.facing)
                };
                // Newton's 3rd Law: exhaust blasts opposite travel direction AND downward to lift the beast!
                let flank_exhaust = Vec3::new(-travel_xy.x * 0.78, -travel_xy.y * 0.78, -0.62)
                    .normalize_or_zero();
                let ventral_exhaust = Vec3::new(-travel_xy.x * 0.42, -travel_xy.y * 0.42, -0.91)
                    .normalize_or_zero();
                if elapsed_s < THRUSTER_SPOOL_S {
                    let p = (elapsed_s / THRUSTER_SPOOL_S).clamp(0.0, 1.0);
                    let len = 0.45 + 1.40 * p;
                    let width = 0.38 + 0.24 * p;
                    let col = Vec3::new(0.45, 0.82, 1.0).lerp(Vec3::new(1.0, 0.62, 0.18), p * 0.5);
                    Some((flank_exhaust, ventral_exhaust, len, width, 0.65 + 0.30 * p, col))
                } else if elapsed_s < THRUSTER_SPOOL_S + THRUSTER_BURN_S {
                    let flicker = 0.88 + 0.24 * (self.clock_s * 48.0).sin().abs();
                    let len = 3.35 * flicker;
                    let width = 0.86 * (0.92 + 0.14 * (self.clock_s * 36.0).cos());
                    let col = Vec3::new(0.55, 0.88, 1.0);
                    Some((flank_exhaust, ventral_exhaust, len, width, 0.96, col))
                } else {
                    let tail = ((elapsed_s - THRUSTER_SPOOL_S - THRUSTER_BURN_S) / 0.14).clamp(0.0, 1.0);
                    if tail < 1.0 {
                        let fade = 1.0 - tail;
                        Some((
                            flank_exhaust,
                            ventral_exhaust,
                            1.5 * fade,
                            0.55 * fade,
                            0.85 * fade,
                            Vec3::new(1.0, 0.52, 0.14),
                        ))
                    } else {
                        None
                    }
                }
            }
            _ => None,
        };

        let jet_offsets = [
            FALLBACK_LOCAL_THRUSTER_FLANK_L,
            FALLBACK_LOCAL_THRUSTER_FLANK_R,
            FALLBACK_LOCAL_THRUSTER_VENTRAL_L,
            FALLBACK_LOCAL_THRUSTER_VENTRAL_R,
        ];
        if let Some((flank_dir, ventral_dir, len, width, alpha, col)) = jet_visual {
            let boss_rot = Quat::from_rotation_z(self.facing);
            let boss_right = boss_rot * Vec3::X;
            for (i, &slot) in self.thruster_jet_pool.iter().enumerate() {
                let local = jet_offsets[i % jet_offsets.len()];
                let is_ventral = i >= 2;
                let nozzle_pos = self.pos + boss_rot * local;
                // Subtle outward splay on left/right outboard flank nozzles guarantees zero hull self-clipping!
                let dir = if is_ventral {
                    ventral_dir
                } else {
                    let side_sign = if i == 0 { -1.0 } else { 1.0 };
                    (flank_dir + boss_right * (side_sign * 0.22)).normalize_or_zero()
                };
                let rot = beam_orientation(dir);
                let l = if is_ventral { len * 0.72 } else { len };
                let w = if is_ventral { width * 0.82 } else { width };
                let m = Mat4::from_scale_rotation_translation(Vec3::new(w, l, w), rot, nozzle_pos);
                update_pool_slot(scene, slot, m, col, col, alpha, 3.6);
            }
        } else {
            for &slot in &self.thruster_jet_pool {
                hide_pool_slot(scene, slot);
            }
        }

        // 4C. Step & render 32 billowing Heavy Repulsor Thruster smoke, plasma ember & spark plumes!
        for (i, p) in self.thruster_plumes.iter_mut().enumerate() {
            let Some(&slot) = self.thruster_plume_pool.get(i) else {
                continue;
            };
            if !p.active {
                hide_pool_slot(scene, slot);
                continue;
            }
            p.age_s += dt;
            if p.age_s >= p.max_age_s {
                p.active = false;
                hide_pool_slot(scene, slot);
                continue;
            }
            let t01 = (p.age_s / p.max_age_s).clamp(0.0, 1.0);
            p.pos += p.vel * dt;
            // Deflect downward exhaust plumes outward across the metal hangar deck!
            if p.pos.z <= HANGAR_FLOOR_Z + 0.20 {
                p.pos.z = HANGAR_FLOOR_Z + 0.20;
                if p.vel.z < 0.0 {
                    p.vel.z = -p.vel.z * 0.22;
                    p.vel.x *= 1.18;
                    p.vel.y *= 1.18;
                }
            }
            p.vel *= 1.0 - (dt * 1.45).min(0.45);
            p.roll_rad += 2.6 * dt;

            let scale = p.base_scale * (0.75 + 2.15 * t01);
            let alpha = ((1.0 - t01).powf(0.95) * if p.is_plasma_spark { 0.94 } else { 0.78 })
                .clamp(0.0, 0.96);
            let color = if p.is_plasma_spark {
                Vec3::new(0.60, 0.92, 1.0).lerp(Vec3::new(1.0, 0.56, 0.12), t01)
            } else {
                Vec3::new(1.0, 0.58, 0.16).lerp(Vec3::new(0.46, 0.22, 0.12), t01)
            };
            let rot = billboard_orientation(p.pos, cam_pos, p.roll_rad);
            let m = Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, p.pos);
            let boost = if p.is_plasma_spark { 3.1 } else { 2.0 };
            update_pool_slot(scene, slot, m, color, color, alpha, boost);
        }

        // 5. Update boss overdrive/ambient FX light and decaying explosion flash light!
        if self.phase == TankBossPhase::Phase2Enraged
            && matches!(self.active_attack, ActiveAttackState::None | ActiveAttackState::GrenadeBarrage { .. })
        {
            let pulse = 0.55 + 0.45 * (self.clock_s * 7.5).sin().abs();
            self.set_boss_light(
                scene,
                self.pos + Vec3::Z * 2.8,
                Vec3::new(1.0, 0.18, 0.05) * pulse,
                10.0,
            );
        } else if self.phase == TankBossPhase::Phase1HonorAwakened
            && matches!(self.active_attack, ActiveAttackState::None)
        {
            let pulse = 0.35 + 0.25 * (self.clock_s * 3.8).sin().abs();
            self.set_boss_light(
                scene,
                self.optical_pov_world_pos(scene),
                Vec3::new(0.38, 0.72, 1.0) * pulse,
                7.5,
            );
        } else if (matches!(self.active_attack, ActiveAttackState::None)
            && self.phase != TankBossPhase::AwakenedCutscenePaused)
            || self.phase == TankBossPhase::Dead
            || self.phase == TankBossPhase::Dormant
        {
            self.set_boss_light(scene, self.pos, Vec3::ZERO, 0.0);
        }

        if let Some(li) = self.flash_light_idx
            && let Some(light) = scene.lights.get_mut(li)
        {
            if self.flash_light_remaining_s > 0.0 {
                self.flash_light_remaining_s = (self.flash_light_remaining_s - dt).max(0.0);
                let fade = (self.flash_light_remaining_s / 0.40).clamp(0.0, 1.0);
                light.position = self.flash_light_pos;
                light.plain = self.flash_light_color * fade;
                light.colour = self.flash_light_color * fade * 1.6;
                light.lights_objects = fade > 0.02;
            } else {
                light.plain = Vec3::ZERO;
                light.colour = Vec3::ZERO;
                light.lights_objects = false;
            }
        }
    }

    fn detonate_grenade(
        &mut self,
        g: ActiveTankGrenade,
        party: &[TankPartyTarget],
        scene: &mut Scene,
        actions: &mut Vec<TankBossAction>,
    ) {
        let blast_pos = Vec3::new(g.target_pos.x, g.target_pos.y, HANGAR_FLOOR_Z + 0.25);

        sound_calls::push(Call::OneShot {
            sound: g.kind.explode_sfx().to_string(),
            at: blast_pos.to_array(),
            group: 13,
            pitch: -0.06 + self.rng_f32() * 0.12,
        });
        let _ = scene.add_visual_effect(&VfxRequest {
            visual: g.kind.vfx_id(),
            once: true,
            on: On::Point(blast_pos),
            other: None,
            source_flag: 0,
            target_flag: 0,
            size: None,
        });
        self.spawn_shockwave_ring(blast_pos, g.blast_radius, true);
        self.trigger_flash_light(blast_pos + Vec3::Z * 0.8, g.kind.telegraph_color(), 0.32);
        scene.vfx.shake.shake_camera(0, 320);
        actions.push(TankBossAction::CameraShake {
            origin: blast_pos,
            amplitude_m: 0.18,
            duration_s: 0.30,
        });

        for t in party.iter().filter(|t| t.is_alive && !t.is_evading) {
            let away = (t.pos - blast_pos).truncate();
            let dist = away.length();
            if dist <= g.blast_radius {
                // Smooth radial falloff: 100% core -> 55% outer perimeter.
                let falloff = 1.0 - 0.45 * (dist / g.blast_radius).clamp(0.0, 1.0);
                let dmg = ((g.damage as f32) * falloff).round().max(1.0) as i32;
                let dir2 = if dist > 0.05 { away / dist } else { Vec2::X };
                let (stun_s, burn_s, kb) = match g.kind {
                    TankGrenadeKind::Concussion => (2.0, 0.0, Vec3::new(dir2.x * 3.0, dir2.y * 3.0, 0.8)),
                    TankGrenadeKind::Frag => (0.0, 0.0, Vec3::new(dir2.x * 5.2, dir2.y * 5.2, 1.4)),
                    TankGrenadeKind::Plasma => {
                        self.apply_burn_dot(t.sim_id, 4.5, 7);
                        (0.0, 4.5, Vec3::new(dir2.x * 2.5, dir2.y * 2.5, 0.6))
                    }
                };
                actions.push(TankBossAction::ApplyGrenadeExplosionHit {
                    target_sim_id: t.sim_id,
                    kind: g.kind,
                    damage: dmg,
                    stun_s,
                    burn_duration_s: burn_s,
                    knockback_vel: kb,
                });
            }
        }
    }

    // --- Hardpoint Resolution, Turning & Lights Helpers ------------------------------------------

    fn resolve_hardpoint(&self, scene: &Scene, node_name: &str, local_fallback: Vec3) -> Vec3 {
        if let Some(inst_idx) = self.scene_inst
            && let Some(inst) = scene.instances.get(inst_idx)
            && let Some(node_idx) = inst.model.find(node_name)
            && let Some(m) = inst.world.get(node_idx)
        {
            let p = m.w_axis.truncate();
            if p.is_finite() && (p - self.pos).length() <= 7.0 {
                return p;
            }
        }
        // Rotate exact `C_TankDroid.mdl` local offset by boss Z-facing yaw (`+Y` forward).
        let rot = Quat::from_rotation_z(self.facing);
        self.pos + rot * local_fallback
    }

    fn resolve_stomp_origin(&self, scene: &Scene) -> Vec3 {
        if let Some(inst_idx) = self.scene_inst
            && let Some(inst) = scene.instances.get(inst_idx)
            && let (Some(l_idx), Some(r_idx)) = (inst.model.find("L_Heel"), inst.model.find("R_Heel"))
            && let (Some(ml), Some(mr)) = (inst.world.get(l_idx), inst.world.get(r_idx))
        {
            let mid = (ml.w_axis.truncate() + mr.w_axis.truncate()) * 0.5;
            if mid.is_finite() && (mid - self.pos).truncate().length() <= 4.0 {
                return Vec3::new(mid.x, mid.y, HANGAR_FLOOR_Z + 0.05);
            }
        }
        Vec3::new(self.pos.x, self.pos.y, HANGAR_FLOOR_Z + 0.05)
    }

    fn turn_toward(&mut self, target: Vec3, dt: f32, max_rad_per_s: f32) {
        let d = (target - self.pos).truncate();
        if d.length_squared() < 1e-4 {
            return;
        }
        // KOTOR yaw convention (`+Y` forward -> `atan2(-x, y)`).
        let desired = (-d.x).atan2(d.y);
        let mut diff = desired - self.facing;
        while diff > PI {
            diff -= TAU;
        }
        while diff < -PI {
            diff += TAU;
        }
        let step = (max_rad_per_s * dt).min(diff.abs());
        self.facing += diff.signum() * step;
    }

    fn set_boss_light(&self, scene: &mut Scene, pos: Vec3, color: Vec3, radius: f32) {
        if let Some(li) = self.boss_fx_light_idx
            && let Some(light) = scene.lights.get_mut(li)
        {
            light.position = pos;
            light.plain = color;
            light.colour = color * 1.4;
            light.radius = radius;
            light.lights_objects = radius > 0.1 && color.length_squared() > 1e-4;
        }
    }

    fn trigger_flash_light(&mut self, pos: Vec3, color: Vec3, duration_s: f32) {
        self.flash_light_pos = pos;
        self.flash_light_color = color;
        self.flash_light_remaining_s = duration_s;
    }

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

// --- Arena Clamp, Geometry & Procedural Texture Helpers ------------------------------------------

#[inline]
fn yaw_forward_xy(yaw: f32) -> Vec2 {
    Vec2::new(-yaw.sin(), yaw.cos())
}

/// Clamps a point cleanly inside the `232tel` Shuttle Hangar arena (`WP_DrdTank_01..08`) and
/// outside `TelosShuttle`'s solid hull footprint so the Tank Droid and grenades never clip into walls.
pub fn clamp_to_hangar_floor(p: Vec3) -> Vec3 {
    let mut x = p.x.clamp(HANGAR_ARENA_MIN_XY[0], HANGAR_ARENA_MAX_XY[0]);
    let mut y = p.y.clamp(HANGAR_ARENA_MIN_XY[1], HANGAR_ARENA_MAX_XY[1]);
    let dx = x - SHUTTLE_CENTER_XY[0];
    let dy = y - SHUTTLE_CENTER_XY[1];
    let d2 = dx * dx + dy * dy;
    if d2 < SHUTTLE_KEEPOUT_RADIUS_M * SHUTTLE_KEEPOUT_RADIUS_M {
        let d = d2.sqrt();
        let (nx, ny) = if d > 1e-4 { (dx / d, dy / d) } else { (-1.0, 0.0) };
        x = (SHUTTLE_CENTER_XY[0] + nx * SHUTTLE_KEEPOUT_RADIUS_M)
            .clamp(HANGAR_ARENA_MIN_XY[0], HANGAR_ARENA_MAX_XY[0]);
        y = (SHUTTLE_CENTER_XY[1] + ny * SHUTTLE_KEEPOUT_RADIUS_M)
            .clamp(HANGAR_ARENA_MIN_XY[1], HANGAR_ARENA_MAX_XY[1]);
    }
    Vec3::new(x, y, HANGAR_FLOOR_Z)
}

/// Stricter thruster landing clamp inside `232tel14` (`X=[53.5..83.5], Y=[76.5..114.5]`) keeping
/// `>= 3.0 m` inside hangar bulkheads, strictly north of `TelosDoor3T`, and `>= 7.4 m` clear of
/// `TelosShuttle`.
pub fn clamp_thruster_landing(p: Vec3) -> Vec3 {
    let mut x = p.x.clamp(THRUSTER_ARENA_MIN_XY[0], THRUSTER_ARENA_MAX_XY[0]);
    let mut y = p.y.clamp(THRUSTER_ARENA_MIN_XY[1], THRUSTER_ARENA_MAX_XY[1]);
    let dx = x - SHUTTLE_CENTER_XY[0];
    let dy = y - SHUTTLE_CENTER_XY[1];
    let d2 = dx * dx + dy * dy;
    if d2 < SHUTTLE_KEEPOUT_RADIUS_M * SHUTTLE_KEEPOUT_RADIUS_M {
        let d = d2.sqrt();
        let (nx, ny) = if d > 1e-4 { (dx / d, dy / d) } else { (-1.0, 0.0) };
        x = (SHUTTLE_CENTER_XY[0] + nx * SHUTTLE_KEEPOUT_RADIUS_M)
            .clamp(THRUSTER_ARENA_MIN_XY[0], THRUSTER_ARENA_MAX_XY[0]);
        y = (SHUTTLE_CENTER_XY[1] + ny * SHUTTLE_KEEPOUT_RADIUS_M)
            .clamp(THRUSTER_ARENA_MIN_XY[1], THRUSTER_ARENA_MAX_XY[1]);
    }
    Vec3::new(x, y, HANGAR_FLOOR_Z)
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
    (p - (a + ab * t)).length_squared()
}

fn spawn_pooled_mesh(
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
        gob_sphere: 10.0,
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

fn build_unit_quad_xy() -> Geometry {
    Geometry {
        positions: vec![
            [-0.5, -0.5, 0.0],
            [0.5, -0.5, 0.0],
            [0.5, 0.5, 0.0],
            [-0.5, 0.5, 0.0],
        ],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        uv1: vec![[0.0, 0.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// Horizontal floor-aligned quad (`-0.5..+0.5` in XY, `Z=0`) for ground telegraph & shockwave rings.
fn build_unit_floor_disc() -> Geometry {
    build_unit_quad_xy()
}

fn build_unit_beam_cross() -> Geometry {
    Geometry {
        positions: vec![
            [-0.5, -0.5, 0.0],
            [0.5, -0.5, 0.0],
            [0.5, 0.5, 0.0],
            [-0.5, 0.5, 0.0],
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

/// Crossed tapered Mach-cone geometry (`Y = 0.0` at thruster nozzle throat -> `Y = 1.0` flared tail).
fn build_unit_thruster_jet_cross() -> Geometry {
    Geometry {
        positions: vec![
            // Horizontal plane (`Z = 0`), narrow throat at `Y=0`, flaring outward toward `Y=1`.
            [-0.28, 0.0, 0.0],
            [0.28, 0.0, 0.0],
            [0.68, 1.0, 0.0],
            [-0.68, 1.0, 0.0],
            // Vertical plane (`X = 0`), perpendicular crossed plume.
            [0.0, 0.0, -0.28],
            [0.0, 0.0, 0.28],
            [0.0, 1.0, 0.68],
            [0.0, 1.0, -0.68],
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

/// 3D octahedral ordnance canister for visible arcing Tank Droid grenades.
fn build_unit_octahedron() -> Geometry {
    let positions = vec![
        [0.0, 0.0, 0.65],
        [0.55, 0.0, 0.0],
        [0.0, 0.55, 0.0],
        [-0.55, 0.0, 0.0],
        [0.0, -0.55, 0.0],
        [0.0, 0.0, -0.65],
    ];
    let normals: Vec<[f32; 3]> = positions
        .iter()
        .map(|&p| Vec3::from(p).normalize_or_zero().to_array())
        .collect();
    let uv0 = vec![[0.5, 0.5]; 6];
    let uv1 = uv0.clone();
    let indices = vec![
        0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1,
        5, 2, 1, 5, 3, 2, 5, 4, 3, 5, 1, 4,
    ];
    Geometry {
        positions,
        normals,
        uv0,
        uv1,
        indices,
    }
}

/// Procedural `128x128` roaring fire-jet puff sprite texture (incandescent core + turbulent flames).
fn build_flame_puff_texture() -> LoadedTexture {
    const W: u32 = 128;
    const H: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let ny = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        for x in 0..W {
            let nx = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx);
            let lick = 0.86 + 0.14 * (ang * 5.0 + r * 6.0).sin() * (ang * 3.0 - r * 4.0).cos();
            let intensity = ((1.0 - r / lick).max(0.0)).powf(1.55);
            let hot_core = ((1.0 - r / 0.45).max(0.0)).powf(2.0);
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = (90.0 + 165.0 * (intensity * 0.65 + hot_core * 0.35)).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (18.0 + 235.0 * hot_core).clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (intensity * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    make_rgba_loaded_texture("pr_tank_flame_puff", W, H, rgba)
}

/// Procedural `128x128` crisp military ground-telegraph danger ring (outer hazard rim + segmented ticks).
fn build_telegraph_ring_texture() -> LoadedTexture {
    const W: u32 = 128;
    const H: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let ny = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        for x in 0..W {
            let nx = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx) + FRAC_PI_2;
            // Sharp glowing outer ring (`r = 0.84..0.98`) + translucent danger interior fill + 8 reticle ticks.
            let outer_band = (1.0 - ((r - 0.91).abs() / 0.085).min(1.0)).powf(1.4);
            let inner_band = (1.0 - ((r - 0.72).abs() / 0.045).min(1.0)).powf(1.8) * 0.45;
            let interior = if r < 0.88 { 0.16 * (r / 0.88) } else { 0.0 };
            let tick = if (0.70..=0.92).contains(&r) && (ang * 8.0).cos() > 0.92 {
                0.55
            } else {
                0.0
            };
            let a = (outer_band + inner_band + interior + tick).clamp(0.0, 1.0);
            let core = (outer_band + tick).clamp(0.0, 1.0);
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = (180.0 + 75.0 * core).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (160.0 + 95.0 * core).clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (a * 245.0).clamp(0.0, 255.0) as u8;
        }
    }
    make_rgba_loaded_texture("pr_tank_telegraph_ring", W, H, rgba)
}

/// Procedural `128x128` expanding radial shockwave dust & electric spark wavefront texture.
fn build_shockwave_ring_texture() -> LoadedTexture {
    const W: u32 = 128;
    const H: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let ny = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        for x in 0..W {
            let nx = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx);
            let ripple = 0.80 + 0.20 * (ang * 12.0).sin();
            let wave = (1.0 - ((r - 0.84).abs() / 0.16).min(1.0)).powf(1.5) * ripple;
            let trail = if (0.50..0.84).contains(&r) {
                ((r - 0.50) / 0.34).powf(2.0) * 0.40
            } else {
                0.0
            };
            let a = (wave + trail).clamp(0.0, 1.0);
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = (200.0 + 55.0 * wave).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (140.0 + 115.0 * wave).clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    make_rgba_loaded_texture("pr_tank_shockwave_ring", W, H, rgba)
}

/// Procedural `64x64` heavy crimson shoulder-cannon laser bolt texture.
fn build_heavy_laser_bolt_texture() -> LoadedTexture {
    const W: u32 = 64;
    const H: u32 = 64;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let ny = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        let axial = (1.0 - ny * ny).max(0.0).powf(0.75);
        for x in 0..W {
            let nx = (x as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let d = nx.abs();
            let core = (1.0 - (d / 0.36).min(1.0)).powf(1.4) * axial;
            let sheath = (1.0 - d).max(0.0).powf(1.8) * axial;
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = (90.0 + 165.0 * core).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (65.0 + 190.0 * core).clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (sheath * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    make_rgba_loaded_texture("pr_tank_shoulder_bolt", W, H, rgba)
}

/// Procedural `64x128` supersonic Mach plasma jet cone texture (white-cyan nozzle core with
/// shock diamonds tapering into fiery incandescent amber-orange exhaust).
fn build_thruster_jet_texture() -> LoadedTexture {
    const W: u32 = 64;
    const H: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let v = (y as f32 + 0.5) / H as f32; // `0.0` at nozzle -> `1.0` at exhaust tip
        let axial_fade = (1.0 - v).powf(0.85);
        let mach_diamond = 0.78 + 0.22 * (v * TAU * 3.5).cos().abs();
        for x in 0..W {
            let nx = ((x as f32 + 0.5) / W as f32) * 2.0 - 1.0;
            let d = nx.abs();
            let core_w = 0.28 + 0.34 * v;
            let core = (1.0 - (d / core_w).min(1.0)).powf(1.4) * axial_fade * mach_diamond;
            let sheath = (1.0 - d).max(0.0).powf(1.7) * axial_fade;
            let tail_warmth = v.powf(0.75);
            let r = (180.0 + 75.0 * (core + tail_warmth * (1.0 - core))).clamp(0.0, 255.0);
            let g = (210.0 * (1.0 - tail_warmth * 0.42) + 45.0 * core).clamp(0.0, 255.0);
            let b = (255.0 * (1.0 - tail_warmth * 0.78) + 60.0 * core).clamp(0.0, 255.0);
            let a = ((sheath * 0.72 + core * 0.55) * 255.0).clamp(0.0, 255.0);
            let i = ((y * W + x) * 4) as usize;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = a as u8;
        }
    }
    make_rgba_loaded_texture("pr_tank_thruster_jet", W, H, rgba)
}

/// Procedural `32x32` glowing ordnance canister texture.
fn build_grenade_orb_texture() -> LoadedTexture {
    const W: u32 = 32;
    const H: u32 = 32;
    let mut rgba = vec![255u8; (W * H * 4) as usize];
    make_rgba_loaded_texture("pr_tank_grenade_orb", W, H, rgba.split_off(0))
}

// --- Comprehensive Unit Tests (`cargo test -p tsl-render telos_tank`) ----------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn test_scene() -> Scene {
        let mut scene = Scene::blank();
        let _ = spawn_pooled_mesh(
            &mut scene,
            "232tel14",
            Rc::new(build_unit_quad_xy()),
            Material::default(),
        );
        scene
    }

    fn base_input(party: Vec<TankPartyTarget>) -> TankBossSimInput {
        TankBossSimInput {
            module_name: "232tel".to_string(),
            sim_id: 9001,
            scene_inst: None,
            tag: "DrdTank".to_string(),
            resref: "c_drdmkfour001".to_string(),
            model_name: "C_TankDroid".to_string(),
            pos: Vec3::new(56.0, 96.0, HANGAR_FLOOR_Z),
            facing: 0.0,
            is_hostile: true,
            is_alive: true,
            sim_current_hp: None,
            pc_level: 10,
            camera_pos: Vec3::new(56.0, 82.0, 9.2),
            party,
        }
    }

    fn target(sim_id: u32, pos: Vec3, deflecting: bool, evading: bool) -> TankPartyTarget {
        TankPartyTarget {
            sim_id,
            pos,
            is_alive: true,
            is_deflecting: deflecting,
            is_evading: evading,
        }
    }

    #[test]
    fn telos_tank_boss_tuning_armor_resistance_ion_vulnerability_and_stagger() {
        assert!(TelosTankBossState::is_tank_droid_entity("DrdTank", "", ""));
        assert!(TelosTankBossState::is_tank_droid_entity("", "c_drdmkfour001", ""));
        assert!(TelosTankBossState::is_tank_droid_entity("", "", "C_TankDroid"));
        assert!(!TelosTankBossState::is_tank_droid_entity("g_drdtelmil", "g_drdtelmil001", "C_Drdmkone"));

        // Significantly tougher than vanilla (~660 HP at level 10 vs vanilla ~120 HP!).
        let hp10 = TelosTankBossState::scaled_max_hp(10);
        assert_eq!(hp10, 660);

        // Armor resists kinetic/physical & fire heavily, rewards Ion / Force Lightning / Destroy Droid!
        let kin = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::KineticPhysical, false);
        let fire = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::FireThermal, false);
        let ion = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::Ion, false);
        let light = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::ForceLightning, false);
        let destroy = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::DestroyDroid, false);
        let mind = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::MindOrPoison, false);

        assert_eq!(kin.final_damage, 12, "40 * 0.50 - 8 DR = 12");
        assert_eq!(fire.final_damage, 8, "40 * 0.35 - 6 DR = 8");
        assert_eq!(ion.final_damage, 66, "40 * 1.65 = 66");
        assert_eq!(light.final_damage, 62, "40 * 1.55 = 62");
        assert_eq!(destroy.final_damage, 72, "40 * 1.80 = 72");
        assert!(mind.immune && mind.final_damage == 0);

        // Stagger strips armor and multiplies punish damage by 1.35x!
        let kin_stagger = TelosTankBossState::compute_damage_resolution(40, TankDamageKind::KineticPhysical, true);
        assert!(kin_stagger.armor_stripped_punish);
        assert_eq!(kin_stagger.final_damage, 54);
    }

    #[test]
    fn telos_tank_boss_enraged_phase_shift_overcharge_stagger_and_quest_safe_death() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        let input = base_input(vec![target(1, Vec3::new(56.0, 108.0, HANGAR_FLOOR_Z), false, false)]);
        let _ = boss.update(0.05, &input, &mut scene);
        assert_eq!(boss.phase(), TankBossPhase::Phase1Armored);
        assert_eq!(boss.hp(), 660);

        // Two Destroy Droid casts (72 dmg each -> 194.4 overcharge >= 140) trigger Overcharge Stagger!
        let (_r1, _a1) = boss.on_damaged(40, TankDamageKind::DestroyDroid, Vec3::new(56.0, 106.0, HANGAR_FLOOR_Z), &mut scene);
        let (_r2, a2) = boss.on_damaged(40, TankDamageKind::DestroyDroid, Vec3::new(56.0, 106.0, HANGAR_FLOOR_Z), &mut scene);
        assert!(boss.is_staggered(), "cumulative Ion/Destroy Droid must trigger Overcharge Stagger");
        assert!(a2.iter().any(|a| matches!(a, TankBossAction::BossBanner { text, .. } if text.contains("OVERCHARGED"))));

        // Drop boss below 50% HP in one big burst -> pauses cleanly at 75% HP Awakened Golem
        // cutscene first, then resumes directly into Enraged Overdrive Phase 2!
        let (_r3, a3) = boss.on_damaged(220, TankDamageKind::Ion, Vec3::new(56.0, 106.0, HANGAR_FLOOR_Z), &mut scene);
        assert_eq!(boss.phase(), TankBossPhase::AwakenedCutscenePaused);
        assert!(a3.iter().any(|a| matches!(a, TankBossAction::TriggerAwakenedGolemCutscene { sim_id: 9001, .. })));

        let a3_resume = boss.resume_from_awakened_cutscene(true, &mut scene);
        assert_eq!(boss.phase(), TankBossPhase::Phase2Enraged);
        assert!(boss.is_honor_awakened());
        assert_eq!(boss.ac(), TANK_AC_ENRAGED);
        assert!(a3_resume.iter().any(|a| matches!(a, TankBossAction::BossBanner { text, .. } if text.contains("OVERDRIVE"))));

        // Kill boss -> MUST emit BOTH SyncBossDeath (tr_shuttle.ncs!) AND NotifyBossDefeatedForNarrative!
        let (_r4, a4) = boss.on_damaged(500, TankDamageKind::Ion, Vec3::new(56.0, 106.0, HANGAR_FLOOR_Z), &mut scene);
        assert_eq!(boss.phase(), TankBossPhase::Dead);
        assert_eq!(boss.hp(), 0);
        assert!(a4.contains(&TankBossAction::SyncBossDeath { sim_id: 9001 }));
        assert!(a4.iter().any(|a| matches!(
            a,
            TankBossAction::NotifyBossDefeatedForNarrative { sim_id: 9001, honor_awakened: true, .. }
        )));
    }

    #[test]
    fn telos_tank_boss_ground_stomp_punishes_melee_huggers_with_knockback_stun_and_shake() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        // Melee target hugging Tank Droid (`2.8 m` away)!
        let input = base_input(vec![target(1, Vec3::new(56.0, 98.8, HANGAR_FLOOR_Z), false, false)]);

        let mut stomp_hit = None;
        let mut saw_shake = false;
        let mut saw_shockwave = false;
        for _ in 0..45 {
            let acts = boss.update(0.05, &input, &mut scene);
            if boss.active_shockwave_count() > 0 {
                saw_shockwave = true;
            }
            for a in acts {
                match a {
                    TankBossAction::ApplyGroundStompHit { target_sim_id, damage, stun_s, knockback_vel } => {
                        stomp_hit = Some((target_sim_id, damage, stun_s, knockback_vel));
                    }
                    TankBossAction::CameraShake { amplitude_m, .. } if amplitude_m >= 0.30 => {
                        saw_shake = true;
                    }
                    _ => {}
                }
            }
        }

        let (tid, dmg, stun_s, kb) = stomp_hit.expect("hugging Tank Droid must trigger Ground-Stomp hit");
        assert_eq!(tid, 1);
        assert!(dmg >= 26);
        assert!(stun_s >= 1.4);
        assert!(kb.truncate().length() > 8.0, "stomp must deliver strong radial knockback");
        assert!(saw_shake, "stomp must trigger heavy camera shake impulse");
        assert!(saw_shockwave, "stomp must spawn expanding 3D shockwave dust/spark ring");
    }

    #[test]
    fn telos_tank_boss_sweeping_flamethrower_emits_flame_cone_and_applies_burn_dot() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        // Mid-close target (`6.5 m` in front, outside stomp range -> selects Flamethrower!).
        let input = base_input(vec![target(2, Vec3::new(56.0, 102.5, HANGAR_FLOOR_Z), false, false)]);
        let _ = boss.update(0.05, &input, &mut scene);
        boss.cd_flamethrower = 0.0;
        boss.eval_pause_s = 0.0;

        let mut flame_hits = 0usize;
        let mut burn_ticks = 0usize;
        let mut max_flames = 0usize;
        for _ in 0..85 {
            let acts = boss.update(0.05, &input, &mut scene);
            max_flames = max_flames.max(boss.active_flame_particle_count());
            for a in acts {
                match a {
                    TankBossAction::ApplyFlamethrowerHit { target_sim_id: 2, .. } => flame_hits += 1,
                    TankBossAction::ApplyBurnDotTick { target_sim_id: 2, .. } => burn_ticks += 1,
                    _ => {}
                }
            }
        }

        assert!(max_flames >= 8, "flamethrower must stream visible 3D flame jet cone particles");
        assert!(flame_hits >= 1, "target inside sweeping flame cone must take fire hits");
        assert!(burn_ticks >= 1, "flamethrower hits must apply lingering Burn DoT ticks");
    }

    #[test]
    fn telos_tank_boss_infinite_grenades_rotate_warheads_telegraph_and_never_run_out() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        // Clustered ranged party (`13 m` north -> prioritizes Infinite Grenade Barrages!).
        let input = base_input(vec![
            target(3, Vec3::new(56.0, 109.0, HANGAR_FLOOR_Z), false, false),
            target(4, Vec3::new(58.0, 109.5, HANGAR_FLOOR_Z), false, false),
        ]);
        let _ = boss.update(0.05, &input, &mut scene);

        let mut exploded_kinds = Vec::new();
        let mut saw_midflight_grenade = false;
        // Run 4 full barrage cycles (8+ grenades) to prove truly unlimited rotating ammo!
        for _ in 0..420 {
            if boss.active_attack_kind().is_none() && boss.cd_grenades > 0.05 {
                boss.cd_grenades = 0.0;
                boss.cd_turrets = 10.0;
                boss.eval_pause_s = 0.0;
            }
            let acts = boss.update(0.05, &input, &mut scene);
            if boss.active_grenade_count() > 0 {
                saw_midflight_grenade = true;
            }
            for a in acts {
                if let TankBossAction::ApplyGrenadeExplosionHit { kind, .. } = a {
                    exploded_kinds.push(kind);
                }
            }
        }

        assert!(saw_midflight_grenade, "grenade barrage must launch visible arcing projectiles");
        assert!(boss.grenades_fired_total() >= 8, "grenade launcher must have unlimited ammo");
        assert!(exploded_kinds.contains(&TankGrenadeKind::Concussion));
        assert!(exploded_kinds.contains(&TankGrenadeKind::Frag));
        assert!(exploded_kinds.contains(&TankGrenadeKind::Plasma));
    }

    #[test]
    fn telos_tank_boss_twin_rapid_fire_shoulder_turrets_alternate_and_honor_deflection() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        let mut input = base_input(vec![target(5, Vec3::new(56.0, 111.0, HANGAR_FLOOR_Z), false, false)]);
        let _ = boss.update(0.05, &input, &mut scene);
        boss.cd_grenades = 99.0;
        boss.cd_flamethrower = 99.0;
        boss.cd_turrets = 0.0;
        boss.eval_pause_s = 0.0;

        let mut left_hits = 0usize;
        let mut right_hits = 0usize;
        for _ in 0..55 {
            for a in boss.update(0.05, &input, &mut scene) {
                if let TankBossAction::ApplyShoulderBoltHit { from_left_shoulder, .. } = a {
                    if from_left_shoulder { left_hits += 1; } else { right_hits += 1; }
                }
            }
        }
        let (sl, sr) = boss.shoulder_shot_counts();
        assert_eq!(sl, 3, "Phase 1 6-bolt burst must fire 3 from Left shoulder (lbullet)");
        assert_eq!(sr, 3, "Phase 1 6-bolt burst must fire 3 from Right shoulder (rbullet)");
        assert!(left_hits >= 1 && right_hits >= 1, "alternating shoulder bolts must hit ranged target");

        // Now test Enraged Phase 2 burst (10 bolts = 5L + 5R) against a deflecting Jedi!
        let _ = boss.on_damaged(350, TankDamageKind::Ion, Vec3::new(56.0, 108.0, HANGAR_FLOOR_Z), &mut scene);
        assert!(boss.is_cutscene_paused());
        let _ = boss.resume_from_awakened_cutscene(true, &mut scene);
        assert!(boss.is_enraged());
        boss.active_attack = ActiveAttackState::None;
        boss.cd_grenades = 99.0;
        boss.cd_turrets = 0.0;
        boss.eval_pause_s = 0.0;
        input.party[0].is_deflecting = true;

        let mut deflected = 0usize;
        for _ in 0..65 {
            for a in boss.update(0.05, &input, &mut scene) {
                if let TankBossAction::ShoulderBoltDeflected { .. } = a {
                    deflected += 1;
                }
            }
        }
        let (sl2, sr2) = boss.shoulder_shot_counts();
        assert_eq!(sl2 - sl, 5, "Enraged 10-bolt burst must fire 5 from Left shoulder");
        assert_eq!(sr2 - sr, 5, "Enraged 10-bolt burst must fire 5 from Right shoulder");
        assert!(deflected >= 4, "actively deflecting Jedi must deflect shoulder cannon bolts");
    }

    #[test]
    fn telos_tank_boss_telegraphed_grenades_and_flamethrower_are_fairly_dodgeable_and_arena_clamped() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        // Start with player at `11 m` north to trigger a Grenade Barrage!
        let mut input = base_input(vec![target(8, Vec3::new(56.0, 107.0, HANGAR_FLOOR_Z), false, false)]);
        let _ = boss.update(0.05, &input, &mut scene);
        boss.cd_grenades = 0.0;
        boss.cd_turrets = 99.0;
        boss.eval_pause_s = 0.0;

        // Advance until grenades launch and ground telegraph rings appear.
        let mut launched = false;
        for _ in 0..20 {
            let _ = boss.update(0.05, &input, &mut scene);
            if boss.active_grenade_count() > 0 {
                launched = true;
                break;
            }
        }
        assert!(launched, "grenades must launch with visible telegraph rings");

        // Skilled player sees the ~1.15s glowing ground telegraph ring and repositions 9m east!
        input.party[0].pos = Vec3::new(66.0, 109.0, HANGAR_FLOOR_Z);
        let mut grenade_hits_after_dodge = 0usize;
        for _ in 0..35 {
            for a in boss.update(0.05, &input, &mut scene) {
                if let TankBossAction::ApplyGrenadeExplosionHit { .. } = a {
                    grenade_hits_after_dodge += 1;
                }
            }
        }
        assert_eq!(
            grenade_hits_after_dodge, 0,
            "dodging out of the ground telegraph ring before impact must avoid grenade damage"
        );

        // Verify Shuttle Hangar arena clamp keeps boss & grenades outside TelosShuttle hull!
        let inside_shuttle = Vec3::new(SHUTTLE_CENTER_XY[0], SHUTTLE_CENTER_XY[1], HANGAR_FLOOR_Z);
        let clamped = clamp_to_hangar_floor(inside_shuttle);
        let dist_from_shuttle = (clamped.truncate() - Vec2::from(SHUTTLE_CENTER_XY)).length();
        assert!(
            dist_from_shuttle >= SHUTTLE_KEEPOUT_RADIUS_M - 0.05,
            "hangar clamp must keep Tank Droid & grenades outside TelosShuttle keepout hull"
        );
    }

    #[test]
    fn telos_tank_boss_heavy_repulsor_thrusters_create_distance_stay_in_hangar_and_scorch_exhaust() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        // Party crowds close (`2.6 m` away) right after Ground-Stomp is on cooldown!
        let input = base_input(vec![target(10, Vec3::new(56.0, 98.6, HANGAR_FLOOR_Z), false, false)]);
        let _ = boss.update(0.05, &input, &mut scene);
        let start_pos = boss.pos;
        boss.cd_stomp = 6.0;
        boss.cd_thrusters = 0.0;
        boss.eval_pause_s = 0.0;

        let mut saw_thruster_state = false;
        let mut peak_z = HANGAR_FLOOR_Z;
        let mut saw_exhaust_hit = false;
        let mut saw_shake = false;
        let mut max_plumes = 0usize;
        let mut min_shuttle_clearance = f32::MAX;
        let mut min_y_seen = f32::MAX;

        for _ in 0..45 {
            let acts = boss.update(0.05, &input, &mut scene);
            if boss.active_attack_kind() == Some(TankAttackKind::RepulsorThrusters) {
                saw_thruster_state = true;
            }
            peak_z = peak_z.max(boss.pos.z);
            max_plumes = max_plumes.max(boss.active_thruster_plume_count());
            min_y_seen = min_y_seen.min(boss.pos.y);
            let shuttle_d = (boss.pos.truncate() - Vec2::from(SHUTTLE_CENTER_XY)).length();
            min_shuttle_clearance = min_shuttle_clearance.min(shuttle_d);
            assert!(
                boss.pos.x >= HANGAR_ARENA_MIN_XY[0] - 0.05
                    && boss.pos.x <= HANGAR_ARENA_MAX_XY[0] + 0.05
                    && boss.pos.y >= HANGAR_ARENA_MIN_XY[1] - 0.05
                    && boss.pos.y <= HANGAR_ARENA_MAX_XY[1] + 0.05,
                "thruster leap must stay strictly inside 232tel14 hangar bounds: {:?}",
                boss.pos
            );
            for a in acts {
                match a {
                    TankBossAction::ApplyThrusterExhaustHit {
                        target_sim_id: 10,
                        damage,
                        burn_duration_s,
                        push_vel,
                    } => {
                        assert!(damage >= 18);
                        assert!(burn_duration_s >= 2.5);
                        assert!(push_vel.truncate().length() >= 7.0);
                        saw_exhaust_hit = true;
                    }
                    TankBossAction::CameraShake { amplitude_m, .. } if amplitude_m >= 0.24 => {
                        saw_shake = true;
                    }
                    _ => {}
                }
            }
        }

        let travel_dist = (boss.pos - start_pos).truncate().length();
        let new_party_dist = (boss.pos - input.party[0].pos).truncate().length();

        assert!(saw_thruster_state, "crowded Tank Droid must fire Heavy Repulsor Thrusters");
        assert_eq!(boss.thruster_jumps_total(), 1);
        assert!(
            peak_z >= HANGAR_FLOOR_Z + 0.95,
            "multi-ton thruster burn must lift boss on heavy parabolic hover arc (peak_z={peak_z})"
        );
        assert!(
            (boss.pos.z - HANGAR_FLOOR_Z).abs() < 0.02,
            "boss must land cleanly back on hangar floor z={HANGAR_FLOOR_Z}"
        );
        assert!(
            travel_dist >= 6.0 && new_party_dist >= 6.5,
            "thrusters must create decisive separation (travel={travel_dist:.2}m, dist={new_party_dist:.2}m)"
        );
        assert!(
            min_shuttle_clearance >= SHUTTLE_KEEPOUT_RADIUS_M - 0.20,
            "thruster trajectory must never clip TelosShuttle (min clearance={min_shuttle_clearance:.2}m)"
        );
        assert!(
            min_y_seen >= THRUSTER_ARENA_MIN_XY[1] - 0.05,
            "thruster trajectory must stay north of TelosDoor3T (y=72.28); min_y={min_y_seen:.2}"
        );
        assert!(saw_exhaust_hit, "crowding party member must take scorching exhaust wash hit");
        assert!(saw_shake, "thruster ignition & touchdown must trigger camera rumble");
        assert!(max_plumes >= 6, "thrusters must emit pooled smoke/ember exhaust plumes");
        assert!(
            boss.cd_thrusters >= 11.0,
            "Phase 1 thruster cooldown must be set to ~13.5s after landing (got {:.2})",
            boss.cd_thrusters
        );

        // Edge case 1: Pushed straight toward TelosShuttle -> must skirt around shuttle hull cleanly!
        let south_of_shuttle = Vec3::new(68.5, 89.0, HANGAR_FLOOR_Z);
        let pushing_north = [target(10, Vec3::new(68.5, 86.0, HANGAR_FLOOR_Z), false, false)];
        let skirt_dest = TelosTankBossState::select_thruster_escape_destination(
            south_of_shuttle,
            &pushing_north,
        )
        .expect("must find flanking thruster escape around TelosShuttle");
        for step in 1..=8 {
            let sample = south_of_shuttle.truncate().lerp(skirt_dest.truncate(), step as f32 / 8.0);
            assert!(
                (sample - Vec2::from(SHUTTLE_CENTER_XY)).length() >= SHUTTLE_KEEPOUT_RADIUS_M - 0.20,
                "shuttle-skirt trajectory must never clip TelosShuttle hull at sample {step}"
            );
        }

        // Edge case 2: Backed against TelosDoor3T (y=72.28) -> must bank laterally inside hangar!
        let near_door = Vec3::new(68.5, 76.8, HANGAR_FLOOR_Z);
        let pushing_south = [target(10, Vec3::new(68.5, 79.5, HANGAR_FLOOR_Z), false, false)];
        let bank_dest =
            TelosTankBossState::select_thruster_escape_destination(near_door, &pushing_south)
                .expect("must find lateral bank escape north of TelosDoor3T");
        assert!(
            bank_dest.y >= THRUSTER_ARENA_MIN_XY[1] - 0.05,
            "lateral thruster escape must stay strictly north of TelosDoor3T (y={:.2})",
            bank_dest.y
        );
    }

    #[test]
    fn telos_tank_boss_75_percent_cutscene_pauses_invulnerably_resumes_honor_awakened_and_notifies_death() {
        let mut boss = TelosTankBossState::new();
        let mut scene = test_scene();
        let input = base_input(vec![target(11, Vec3::new(56.0, 109.0, HANGAR_FLOOR_Z), false, false)]);
        let _ = boss.update(0.05, &input, &mut scene);
        assert_eq!(boss.hp(), 660);

        // Launch a mid-flight grenade first so we verify cutscene pause cleanly clears hazards!
        boss.cd_grenades = 0.0;
        boss.cd_turrets = 99.0;
        boss.eval_pause_s = 0.0;
        for _ in 0..10 {
            let _ = boss.update(0.05, &input, &mut scene);
            if boss.active_grenade_count() > 0 {
                break;
            }
        }
        assert!(boss.active_grenade_count() > 0, "precondition: grenade in flight before 75% pause");

        // Deal 110 Ion damage -> 182 final dmg -> HP drops from 660 -> 478 (72.4% <= 75% AND > 50%)!
        let (res, acts) = boss.on_damaged(
            110,
            TankDamageKind::Ion,
            Vec3::new(56.0, 108.0, HANGAR_FLOOR_Z),
            &mut scene,
        );
        assert_eq!(res.final_damage, 182);
        assert_eq!(boss.hp(), 478);
        assert_eq!(boss.phase(), TankBossPhase::AwakenedCutscenePaused);
        assert!(boss.is_cutscene_paused());
        assert_eq!(boss.active_grenade_count(), 0, "cutscene pause must clear mid-flight hazards");
        assert!(boss.hud_snapshot().is_none(), "boss bar hides cleanly during cutscene");

        let expected_optic = boss.optical_pov_world_pos(&scene);
        let trig = acts.iter().find_map(|a| match a {
            TankBossAction::TriggerAwakenedGolemCutscene {
                sim_id,
                boss_hp_frac,
                optical_pov_pos,
                ..
            } => Some((*sim_id, *boss_hp_frac, *optical_pov_pos)),
            _ => None,
        });
        let (sim_id, hp_frac, optic_pos) =
            trig.expect("crossing <= 75% HP must emit TriggerAwakenedGolemCutscene");
        assert_eq!(sim_id, 9001);
        assert!((hp_frac - (478.0 / 660.0)).abs() < 0.005);
        assert!((optic_pos - expected_optic).length() < 1e-4);
        assert!(
            (optic_pos.z - (HANGAR_FLOOR_Z + FALLBACK_LOCAL_OPTIC_POV.z)).abs() < 0.05,
            "optical_pov_pos must align with C_TankDroid camerahook sensor elevation"
        );

        // Boss MUST be strictly invulnerable & hold combat while paused!
        let (paused_res, paused_dmg_acts) = boss.on_damaged(
            200,
            TankDamageKind::DestroyDroid,
            Vec3::new(56.0, 108.0, HANGAR_FLOOR_Z),
            &mut scene,
        );
        assert!(paused_res.immune && paused_res.final_damage == 0);
        assert!(paused_dmg_acts.is_empty());
        assert_eq!(boss.hp(), 478);

        for _ in 0..10 {
            let tick_acts = boss.update(0.05, &input, &mut scene);
            assert!(
                tick_acts.iter().all(|a| matches!(a, TankBossAction::SyncBossPose { anim_clip: "creadyr", .. })),
                "paused boss must emit only creadyr pose sync, never attacks"
            );
        }

        // Resume from cutscene -> transitions cleanly into Phase1HonorAwakened!
        let resume_acts = boss.resume_from_awakened_cutscene(true, &mut scene);
        assert_eq!(boss.phase(), TankBossPhase::Phase1HonorAwakened);
        assert!(boss.is_honor_awakened());
        assert!(resume_acts.iter().any(|a| matches!(
            a,
            TankBossAction::BossBanner { text, .. } if text.contains("FORCE SIGHT AWAKENED")
        )));
        let hud = boss.hud_snapshot().expect("HUD resumes after cutscene");
        assert_eq!(hud.name, "AWAKENED TANK GOLEM");
        assert!(hud.honor_awakened);

        // Next damage below 75% MUST NOT re-trigger the cutscene!
        let (_r2, a2) = boss.on_damaged(
            20,
            TankDamageKind::Ion,
            Vec3::new(56.0, 108.0, HANGAR_FLOOR_Z),
            &mut scene,
        );
        assert!(!a2.iter().any(|a| matches!(a, TankBossAction::TriggerAwakenedGolemCutscene { .. })));
        assert_eq!(boss.phase(), TankBossPhase::Phase1HonorAwakened);

        // Defeat -> emits BOTH SyncBossDeath (tr_shuttle.ncs!) AND NotifyBossDefeatedForNarrative!
        let (_r_kill, a_kill) = boss.on_damaged(
            600,
            TankDamageKind::Ion,
            Vec3::new(56.0, 108.0, HANGAR_FLOOR_Z),
            &mut scene,
        );
        assert_eq!(boss.phase(), TankBossPhase::Dead);
        assert!(a_kill.contains(&TankBossAction::SyncBossDeath { sim_id: 9001 }));
        assert!(a_kill.iter().any(|a| matches!(
            a,
            TankBossAction::NotifyBossDefeatedForNarrative {
                sim_id: 9001,
                honor_awakened: true,
                ..
            }
        )));
    }
}
