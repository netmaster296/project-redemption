//! Telos IV Surface Restoration Zone (`231tel` / `233tel`) -- Mercenary Swoop Bike Drive-By Attacks.
//!
//! Deliverable 5 of the Telos Surface Restoration Zone overhaul. Turns the `231tel` mercenary
//! encampments (Camp #2 Lower Valley / Beach & Camp #1 Upper Plateau Outpost, plus `233tel`
//! Czerka Site exterior) into kinetic, multi-layered coastal ambushes:
//!
//! - **Opportunistic & Camp-Engagement Mounting:** Supports BOTH direct camp engagement (2-3
//!   mercenaries mounting parked swoops when combat starts) AND peer-to-peer opportunistic sprint-
//!   to-mount handoffs from `telos_merc_ai.rs` (`available_parked_swoops`, `try_request_mount`,
//!   `is_creature_mounted`) when an unengaged mercenary is near an unclaimed swoop bike.
//! - **Smooth Banked Flight Kinematics:** Centripetal Catmull-Rom closed splines over `@scout`'s
//!   walkmesh-certified `231tel` beach, coastal shallows, and plateau corridors (`bad_samples = 0`),
//!   dynamically biased toward the party's live position while enforcing rock/reef clearance,
//!   tracking ground/water surface smoothly at `0.90 m` hover height with centripetal banking roll
//!   (up to `+/-39 deg`), acceleration pitch, and damped hit-wobble springs.
//! - **Repulsor Surface Plumes & Live GPU Water Wakes:** Detects walkmesh surface material
//!   (`surfacemat.2da`: `mat 13` shallow coastal bay `Z = 94.12` -> turquoise/white water spray
//!   rooster-tails + live `SwoopWaterWake` pushed into `telos_surface::push_swoop_wake`; `mat 1`
//!   beach sand `Z < 100` -> sunlit golden sand dust plumes; `mat 3` grass -> warm turf dust).
//! - **Roaring Doppler Engine SFX & Telegraphed Twin Red Laser Bursts:** Authentic KOTOR II
//!   repulsorlift engine loops (`mgs_engine_03l`) with distance attenuation & Doppler pass-by
//!   pitch shift, firing sweeping telegraphed 6-bolt twin red laser bursts from the exact physical
//!   cannon muzzles of `pr_tel_surf_swoop.glb` (`(+/-0.46, -2.38, 0.42)`).
//! - **Combat Reactivity, Parryable Ram Passes, Bike Explosion Throw & Timed `[Y] FINISHER!`:**
//!   - Taking blaster, lightsaber, or Force damage plays metallic impact sparks/SFX and wobbles the bike.
//!   - Mounted swoops periodically dive into a telegraphed **Ram Charge** (`active_ram_telegraphs()`
//!     flashes `PARRY [LT]!` ~`0.45 s` before collision). A **Standard Parry** deflects the bike off-line
//!     with chip damage (`STANDARD_PARRY_BIKE_DAMAGE`); a **Perfect Parry** (`on_ram_parry(..., true, ...)`)
//!     shears straight through the hull (`PERFECT_PARRY_BIKE_DAMAGE`), **instantly blowing up the speeder**!
//!   - Whenever a swoop blows up (via Perfect Parry OR concentrated fire/Force damage while the rider still
//!     lives), it erupts in a fiery detonation (`v_drdexpld_01` + fireball/sparks/smoke) and **throws the
//!     mercenary prone onto a valid walkmesh point** (`CreatureThrownProne`) for a tight `2.60 s` window
//!     exposing **`[Y] FINISHER!`** (`active_finisher_prompt(exile_pos)`).
//!   - Pressing `[Y]` in range during `Prone` (`try_execute_ground_finisher(...)`) lunges into a lethal
//!     saber coup de grace (`cb_ls_hithard1` + `CreatureExecuted`). **THE INSTANT `prone_remaining_s` hits
//!     `0.0` and `GettingUp` (`getupdead`) begins, `active_finisher_prompt(...)` IMMEDIATELY returns `None`!**
//!   - Force Push/Wave, Stun/Knockdown, or low-HP heavy hits cleanly knock the rider onto valid walkmesh
//!     (`CreatureDismounted`). All kills sync 1:1 with `tsl-sim` (ZERO softlocks).
//!
//! ## Minimal Integrator Wiring (`telos_runtime.rs` / `redeemed_playtest.rs`)
//!
//! 1. `engine/render/src/lib.rs`: `pub mod swoop_driveby;`
//! 2. `pack/env_models.toml` (`[models]`): `pr_tel_surf_swoop = "models/pr_tel_surf_swoop.glb"`
//! 3. Area enter/leave: `swoop_driveby.init_for_module(&module_name, &mut scene);` / `shutdown(&mut scene);`
//! 4. Per-frame update & parry/finisher wiring (`telos_runtime.rs` + `redeemed_playtest.rs`):
//!    ```ignore
//!    // Populate ctx.player_guard_active / player_perfect_parry_active / player_evading from RedeemedPlaytest!
//!    swoop_driveby.update(dt, &ctx, &mut scene, walkmesh.as_ref());
//!    swoop_driveby.render(&mut scene);
//!    // HUD PARRY flash when any ram telegraph has `t.parry_window_open == true`:
//!    let ram_telegraphs = swoop_driveby.active_ram_telegraphs();
//!    // Explicit manual parry trigger (or drain auto-resolved `drain_ram_parry_outcomes()`):
//!    if let Some(outcome) = swoop_driveby.on_ram_parry(bike_idx, is_perfect, exile_pos, &mut scene, wm) {
//!        // trigger hitstop (outcome.hitstop_ms), slowmo (outcome.slowmo_s), camera shake, sparks!
//!    }
//!    // HUD `[Y] FINISHER!` world-projected prompt (immediately `None` once rider starts getting up!):
//!    let finisher_prompt = swoop_driveby.active_finisher_prompt(exile_pos);
//!    // On Heavy/[Y] press while prompt is `Some(p) if p.in_range`:
//!    if let Some(exec) = swoop_driveby.try_execute_ground_finisher(exile_pos, &mut scene) {
//!        // snap/lunge Exile to exec.exile_lunge_pos facing exec.exile_facing + hitstop + finisher anim!
//!    }
//!    for ev in swoop_driveby.drain_sim_events() { /* CreatureThrownProne / CreatureGettingUp / CreatureExecuted / ... */ }
//!    ```

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

use glam::{Quat, Vec2, Vec3};

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{Emitter, EmitterDef, Particle, ParticleBlend, Render, Update, Values, key};
use crate::resources::LoadedTexture;
use crate::scene::{Blend, Geometry, Light, Material, Scene, SceneEmitter};
use crate::sound_calls::{self, Call};

/// Re-exported canonical pure-Rust Telos Surface save-gated stagger threat API (`Spec 7.6`),
/// shared 1:1 with `telos_merc_ai` and Lane A's `engine/rules/src/stagger.rs` drop-in hook.
pub use crate::telos_merc_ai::{
    MAX_PENDING_STAGGER_EVENTS, StaggerSaveKind, TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S,
    TELOS_STAGGER_CLIP_NAME, TELOS_STAGGER_DURATION_S, TELOS_STAGGER_EVADE_CANCEL_AT_S,
    TELOS_STAGGER_MAX_WINDUP_S, TELOS_STAGGER_MIN_WINDUP_S, TelosStaggerThreat,
    TelosStaggerThreatKind, TelosStaggerThreatPhase, TelosStaggerThreatQueue,
};

/// Base Reflex/Fortitude (higher of the two, preferring Reflex on ties) DC for Telos Surface
/// swoop bike ram / low-pass strafe shockwave stagger threats.
pub const SWOOP_SHOCKWAVE_BASE_DC: i32 = 16;

/// Pure-ASCII bark used specifically for low-pass swoop strafe salvos (dodge/take-cover, distinct from parryable RamCharge).
const SWOOP_STRAFE_BARK_TEXT: &str = "Swoop strafe incoming -- dodge or take cover!";

/// Computes the scaled Reflex/Fortitude DC for a swoop ram or strafe shockwave (`16` base on
/// `231tel`, scaling to `17` for `233tel` elite camp ram charges).
#[inline]
pub fn swoop_shockwave_dc(module: &str, is_strafe_splash: bool) -> i32 {
    let camp_bonus = if !is_strafe_splash && module.eq_ignore_ascii_case("233tel") {
        1
    } else {
        0
    };
    (SWOOP_SHOCKWAVE_BASE_DC + camp_bonus).clamp(16, 18)
}

#[allow(clippy::too_many_arguments)]
fn make_swoop_strafe_threat(
    threat_id: u64,
    phase: TelosStaggerThreatPhase,
    attacker_sim_id: u32,
    target_sim_id: u32,
    origin_pos: Vec3,
    impact_pos: Vec3,
    save_dc: i32,
    attacker_level: u8,
    time_to_impact_s: f32,
) -> TelosStaggerThreat {
    let mut ev = TelosStaggerThreat::new(
        threat_id,
        TelosStaggerThreatKind::SwoopRamShockwave,
        phase,
        attacker_sim_id,
        target_sim_id,
        origin_pos,
        impact_pos,
        save_dc,
        attacker_level,
        2,
        time_to_impact_s,
    );
    // Strafe salvos are NOT accepted by `on_ram_parry`; use clear dodge/cover semantics!
    ev.parryable = false;
    ev.bark_text = SWOOP_STRAFE_BARK_TEXT;
    ev
}

// ============================================================================
// 1. Canonical Model Anchors, Constants & Certified 231tel Corridors
// ============================================================================

/// Custom weathered PBR assault swoop GLB resref (`pack/models/pr_tel_surf_swoop.glb`).
/// Named with `pr_tel_surf_` (never `swp_*` / `pr_swp*`, which `env_overhaul.rs` blocks).
pub const SWOOP_GLB_RESREF: &str = "pr_tel_surf_swoop";

/// Canonical target hover altitude above terrain / ocean surface (metres).
pub const SWOOP_HOVER_HEIGHT_M: f32 = 0.90;

/// Maximum simultaneous airborne mercenary swoop bikes (keeps combat thrilling & readable).
pub const MAX_ACTIVE_SWOOPS: usize = 3;

/// Default `231tel` coastal wading bay water elevation (`Box12`/`WOK mat 13` = `94.02..94.18`).
pub const CANONICAL_WATER_LEVEL_Z: f32 = 94.12;

/// Default structural hull HP for a mercenary assault swoop bike.
pub const DEFAULT_SWOOP_BIKE_HP: i32 = 65;

/// Rider HP fraction at or below which a heavy hit knocks them off onto ground combat.
pub const DISMOUNT_HP_FRACTION: f32 = 0.35;

/// Minimum single-hit damage that can force a dismount once rider is at/below `DISMOUNT_HP_FRACTION`.
pub const DISMOUNT_HEAVY_HIT_MIN: i32 = 8;

/// Cooldown before a dismounted mercenary may attempt to remount another parked swoop (seconds).
pub const REMOUNT_COOLDOWN_S: f32 = 12.0;

/// Maximum mount interaction radius when `telos_merc_ai` or camp-engagement mounts a parked bike.
pub const MOUNT_CLAIM_RADIUS_M: f32 = 14.5;

/// Distance within which a mercenary standing right beside a parked speeder swings immediately
/// onto the saddle; farther than this (`<= MOUNT_CLAIM_RADIUS_M`), they visibly sprint on foot
/// (`SwoopPhase::SprintingToMount`) to their parked Old Republic speeder first!
pub const SWOOP_IMMEDIATE_MOUNT_DIST_M: f32 = 2.25;

/// Foot sprint speed when a mercenary runs to mount their parked speeder upon detecting the Exile (m/s).
pub const SWOOP_MOUNT_SPRINT_SPEED_MPS: f32 = 5.8;

/// Camp #1 Upper Plateau broken idle speeder (`swpbike002`) reserved exclusively for `@party-speeder`
/// (`player_speeder.rs`) scavenge + Bao-Dur field-repair quest -- NEVER claimed or hidden by enemy riders!
pub const PARTY_BROKEN_SPEEDER_POS_231TEL: Vec3 = Vec3::new(257.54, 195.37, 110.35);

/// Readable parry telegraph window before swoop ram collision (seconds).
pub const SWOOP_RAM_TELEGRAPH_S: f32 = 0.45;

/// High-speed banking dive speed during a swoop ram pass (m/s).
pub const SWOOP_RAM_CHARGE_SPEED_MPS: f32 = 20.5;

/// Contact radius for an unparried ram impact against the Exile (metres).
pub const SWOOP_RAM_HIT_RADIUS_M: f32 = 2.35;

/// Generous parry deflection contact radius when the Exile guards/parries a charging swoop (metres).
pub const SWOOP_RAM_PARRY_CHECK_RADIUS_M: f32 = 3.50;

/// Cooldown between ram passes per swoop bike (seconds).
pub const SWOOP_RAM_COOLDOWN_S: f32 = 7.5;

/// Raw damage dealt by an unparried, unevaded swoop ram impact.
pub const SWOOP_RAM_UNPARRIED_DAMAGE: i32 = 26;

/// Vehicle hull damage dealt by a Standard Guard/Block deflection of a ram pass.
pub const STANDARD_PARRY_BIKE_DAMAGE: i32 = 22;

/// Vehicle hull damage dealt by a Perfect Parry against a charging swoop ram (100% lethal -> explodes speeder!).
pub const PERFECT_PARRY_BIKE_DAMAGE: i32 = DEFAULT_SWOOP_BIKE_HP;

/// Tight vulnerable prone duration after a mercenary is thrown from an exploding swoop (seconds).
/// The instant this reaches `0.0` and `GettingUp` begins, the `[Y] FINISHER!` prompt vanishes!
pub const SWOOP_THROWN_PRONE_WINDOW_S: f32 = 2.60;

/// Duration of the `getupdead` recovery animation after `Prone` expires (seconds).
pub const SWOOP_GETUP_ANIM_S: f32 = 0.95;

/// Immediate melee execution reach for a grounded `[Y] FINISHER!` (metres).
pub const SWOOP_FINISHER_RANGE_M: f32 = 3.20;

/// Extended sprint-lunge execution reach for a grounded `[Y] FINISHER!` (metres).
pub const SWOOP_FINISHER_LUNGE_RANGE_M: f32 = 4.50;

/// Maximum distance at which the world-space `[Y] FINISHER!` marker displays over a prone rider (metres).
pub const SWOOP_FINISHER_PROMPT_VISIBLE_RANGE_M: f32 = 16.0;

/// Canonical HUD prompt text for executing a thrown-prone swoop mercenary.
pub const SWOOP_FINISHER_PROMPT_LABEL: &str = "[Y] FINISHER!";

/// Exact local-space anchor offsets on `pr_tel_surf_swoop.glb` (`+Z` up, `-Y` forward, `+X` right).
pub const SWOOP_SADDLE_LOCAL: Vec3 = Vec3::new(0.0, 0.34, 0.58);
pub const SWOOP_HANDLEBAR_LEFT_LOCAL: Vec3 = Vec3::new(-0.34, -0.15, 0.98);
pub const SWOOP_HANDLEBAR_RIGHT_LOCAL: Vec3 = Vec3::new(0.34, -0.15, 0.98);
pub const SWOOP_FOOTPEG_LEFT_LOCAL: Vec3 = Vec3::new(-0.46, 0.04, 0.24);
pub const SWOOP_FOOTPEG_RIGHT_LOCAL: Vec3 = Vec3::new(0.46, 0.04, 0.24);
pub const SWOOP_CANNON_LEFT_LOCAL: Vec3 = Vec3::new(-0.46, -2.38, 0.42);
pub const SWOOP_CANNON_RIGHT_LOCAL: Vec3 = Vec3::new(0.46, -2.38, 0.42);
/// Twin outboard cylindrical ribbed Old Republic ion-turbine exhausts + central auxiliary repulsor vent.
pub const SWOOP_NOZZLES_LOCAL: [Vec3; 3] = [
    Vec3::new(-0.50, 1.84, 0.50),
    Vec3::new(0.50, 1.84, 0.50),
    Vec3::new(0.0, 1.76, 0.46),
];
pub const SWOOP_REPULSOR_LOCAL: [Vec3; 2] = [
    Vec3::new(0.0, -1.02, 0.14),
    Vec3::new(0.0, 0.84, 0.14),
];

/// Dedicated `sound_calls::Call::Loop2d` channel base (`COORDINATION.md` 3.4: disjoint from
/// arcade racing `0x5000_*`, space combat `0x5100_*`, tank boss `0x5200_*`, and player speeder `0x5300_*`).
const SWOOP_ENGINE_CH_BASE: u32 = 0x5310_0001;
const SWOOP_SFX_GROUP: u8 = 14;
const SWOOP_BOLT_GROUP: u8 = 15;
const LASER_BOLT_POOL_LEN: usize = 18;
const TELEGRAPH_GLOW_POOL_LEN: usize = MAX_ACTIVE_SWOOPS * 2;
const MAX_PARTICLES_PER_EMITTER: usize = 320;

/// Verified retail KOTOR II audio resrefs (`sounds.bif` via `chitin.key`).
const SFX_SWOOP_ENGINE_LOOP: &str = "mgs_engine_03l";
const SFX_SWOOP_HIT: &str = "mgs_bike_dmg";
const SFX_SWOOP_LASER_SHOT: &str = "cb_sh_hvybl1";
const SFX_SWOOP_LASER_HIT: &str = "cb_ht_blastmetal";
const SFX_SWOOP_FORCE_PUSH: &str = "v_imp_frcpush";
const SFX_SWOOP_EXPLOSION: &str = "v_drdexpld_01";
const SFX_SWOOP_RAM_BOOST: &str = "mgs_accelpad";
const SFX_SWOOP_PARRY_CLASH: &str = "cb_ls_clash1";
const SFX_SWOOP_PARRY_CRUNCH: &str = "bf_large_metal";
const SFX_SWOOP_FINISHER_EXEC: &str = "cb_ls_hithard1";

/// `231tel` rock/boulder obstacle exclusion cylinders `(cx, cy, radius_with_margin)` from `@scout` #23.
const OBSTACLE_CYLINDERS_231TEL: [(f32, f32, f32); 3] = [
    (368.3, 232.3, 10.4), // `231telD.Cylinder01` (r=8.2m + 2.2m flight safety margin)
    (397.0, 247.0, 9.4),  // `231telD.Cylinder03` (r=7.2m + 2.2m flight safety margin)
    (357.5, 319.0, 11.5), // Coastal rock reef north of wading bay (`X=340..375, Y=312..324`)
];

/// Corridor A -- `231tel` Beach & Coastal Shallows Oval (204.8 m, `bad=0/144`, `min_clear=+4.59 m`,
/// traverses Grass, Beach Sand `mat 1`, AND Shallow Bay Water `mat 13`!).
pub const CORRIDOR_A_BEACH_SHALLOWS: &[[f32; 3]] = &[
    [366.0, 262.0, 93.45],
    [386.0, 266.0, 93.65],
    [404.0, 282.0, 94.08],
    [408.0, 298.0, 94.12],
    [398.0, 310.0, 94.12],
    [382.0, 304.0, 94.12],
    [366.0, 300.0, 94.12],
    [344.0, 298.0, 94.12],
    [331.0, 295.0, 94.10],
    [330.0, 286.0, 94.02],
    [342.0, 280.0, 93.92],
    [356.0, 274.0, 93.65],
    [360.0, 266.0, 93.45],
];

/// Corridor B -- `231tel` Camp #2 Wide Beach + Flank Sweep (268.6 m, `bad=0/156`,
/// `>4 m` clearance from `Cylinder03`, sweeps through Camp #2, Beach Sand, and Coastal Shallows).
pub const CORRIDOR_B_CAMP2_SWEEP: &[[f32; 3]] = &[
    [357.0, 250.0, 93.35],
    [359.0, 261.0, 93.45],
    [372.0, 270.0, 93.55],
    [392.0, 277.0, 93.85],
    [408.0, 292.0, 94.12],
    [404.0, 306.0, 94.12],
    [392.0, 309.0, 94.12],
    [380.0, 300.0, 94.12],
    [376.0, 280.0, 93.90],
    [390.0, 261.0, 93.60],
    [409.0, 256.0, 93.85],
    [414.0, 241.0, 94.15],
    [399.0, 231.0, 94.10],
    [382.0, 240.0, 93.60],
    [367.0, 245.0, 93.35],
];

/// Corridor C -- `231tel` Upper Plateau Outpost #1 Circle (91.7 m, `bad=0/84`, `min_clear=+7.53 m`).
pub const CORRIDOR_C_PLATEAU_OUTPOST: &[[f32; 3]] = &[
    [238.0, 206.0, 110.65],
    [246.0, 218.0, 110.55],
    [258.0, 216.0, 110.45],
    [262.0, 204.0, 110.35],
    [262.0, 192.0, 110.38],
    [250.0, 188.0, 110.75],
    [238.0, 194.0, 110.85],
];

/// Corridor D -- `233tel` Czerka Site Exterior Perimeter Loop around `swpbike002` `(499.0, 245.1, 108.96)`.
pub const CORRIDOR_D_233TEL_EXTERIOR: &[[f32; 3]] = &[
    [486.0, 244.0, 108.90],
    [494.0, 258.0, 108.95],
    [510.0, 256.0, 108.95],
    [516.0, 242.0, 108.95],
    [508.0, 228.0, 108.92],
    [492.0, 230.0, 108.90],
];

/// Default parked enemy speeder slots in `231tel`: 3 Camp #2 Lower Valley/Beach Old Republic speeders.
/// (Camp #1 `swpbike002` at `[257.54, 195.37, 110.35]` is strictly reserved for `@party-speeder`!)
#[derive(Clone, Copy, Debug)]
struct DefaultParkedSpec {
    position: [f32; 3],
    facing: f32,
    corridor: CorridorId,
}

const PARKED_SPECS_231TEL: [DefaultParkedSpec; 3] = [
    // Camp #2 West (beside lower camp mercs; spawns weathered Old Republic surplus speeder)
    DefaultParkedSpec {
        position: [373.11, 245.18, 93.36],
        facing: -1.963,
        corridor: CorridorId::BeachShallowsA,
    },
    // Camp #2 East (flanking eastern camp rim)
    DefaultParkedSpec {
        position: [384.33, 251.91, 93.45],
        facing: -2.356,
        corridor: CorridorId::Camp2SweepB,
    },
    // Camp #2 North Beach Approach (facing directly toward coastal beach/shallows!)
    DefaultParkedSpec {
        position: [376.50, 257.50, 93.35],
        facing: 0.35,
        corridor: CorridorId::BeachShallowsA,
    },
];

const PARKED_SPECS_233TEL: [DefaultParkedSpec; 1] = [DefaultParkedSpec {
    position: [499.03, 245.15, 108.96],
    facing: -2.35,
    corridor: CorridorId::CzerkaSite233D,
}];

// ============================================================================
// 2. Public Inter-Module Contracts (`@merc-tactics`, `@water-cliffs`, Integrator)
// ============================================================================

/// Identifies which walkmesh-certified flight corridor a swoop bike owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CorridorId {
    BeachShallowsA,
    Camp2SweepB,
    PlateauOutpostC,
    CzerkaSite233D,
}

/// Public parked swoop descriptor shared 1:1 with `telos_merc_ai.rs` (`SwoopMountBridge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParkedSwoopRef {
    pub bike_index: usize,
    pub placeable_inst: Option<usize>,
    pub position: Vec3,
    pub facing: f32,
}

/// Live repulsor wake impact emitted whenever a swoop skims over coastal shallow water.
/// Feeds directly into `telos_surface::push_swoop_wake(w.world_xy, w.time_s, w.strength, w.radius_m)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopWaterWake {
    pub world_xy: [f32; 2],
    pub time_s: f32,
    pub strength: f32,
    pub radius_m: f32,
}

/// Surface material plume category beneath the swoop's ventral repulsors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfacePlumeKind {
    /// Sunlit golden beach sand dust plume (`surfacemat 1` at `Z < 100` / beach zone).
    SandDust,
    /// Sparkling turquoise & white coastal water spray wake (`surfacemat 13 | 6 | 11 | 12` / wading bay).
    WaterSpray,
    /// Warm highland earth & dry grass swirl (`surfacemat 3` / upland dirt).
    TurfDust,
}

/// Snapshot of a single live mercenary creature supplied each frame to `SwoopDrivebyState::update`.
#[derive(Clone, Debug)]
pub struct SwoopCreatureSnap {
    pub sim_id: u32,
    pub scene_inst: usize,
    pub tag: String,
    pub template: String,
    pub position: Vec3,
    pub current_hp: i32,
    pub max_hp: i32,
    pub hostile: bool,
    pub stunned: bool,
    pub in_combat: bool,
}

/// Snapshot of a party member targetable by swoop twin-laser strafing runs.
#[derive(Clone, Copy, Debug)]
pub struct SwoopPartyMemberSnap {
    pub sim_id: u32,
    pub position: Vec3,
    pub velocity: Vec3,
    pub alive: bool,
    pub wielding_saber: bool,
}

/// Frame input snapshot passed into `SwoopDrivebyState::update(...)`.
#[derive(Clone, Debug, Default)]
pub struct SwoopUpdateContext {
    pub module_name: String,
    pub listener_pos: Vec3,
    pub party_engaged_in_combat: bool,
    pub paused: bool,
    pub party: Vec<SwoopPartyMemberSnap>,
    pub creatures: Vec<SwoopCreatureSnap>,
    /// When `true`, `telos_merc_ai` is handling opportunistic sprint-to-mount decisions;
    /// camp-engagement auto-mount still acts as fallback if no bikes are claimed after combat starts.
    pub external_mount_ai_active: bool,
    /// True while the Exile is actively holding Guard / Block (`RedeemedPlaytest::guard_active`).
    pub player_guard_active: bool,
    /// True while the Exile is inside the timed Perfect Parry window (`guard_press_age_s <= parry_window_s`).
    pub player_perfect_parry_active: bool,
    /// True while the Exile has active Evade / Dodge i-frames (`is_player_invulnerable`).
    pub player_evading: bool,
}

/// Destroyed enemy Old Republic speeder wreck containing an intact repulsor regulator
/// salvageable by the Exile / Bao-Dur to repair the broken Camp #1 party speeder (`player_speeder.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopWreckSalvage {
    pub bike_index: usize,
    pub pos: Vec3,
    pub salvaged: bool,
}

/// Live HUD/gameplay telegraph emitted while a mounted swoop is diving into a parryable ram charge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopRamTelegraph {
    pub bike_index: usize,
    pub rider_sim_id: u32,
    pub bike_pos: Vec3,
    pub time_to_impact_s: f32,
    pub ram_dir: Vec3,
    /// True during initial thruster spool-up (`elapsed_s < telegraph_s`) as an early visual/audio warning.
    pub is_spooling: bool,
    /// Strictly monotonic parry window (`time_to_impact_s <= SWOOP_RAM_TELEGRAPH_S + 0.05`) when HUD
    /// flashes `PARRY [LT]!` -- guaranteed accepted by `on_ram_parry(...)` with zero long-range flicker!
    pub parry_window_open: bool,
}

/// Immediate combat feedback returned from `on_ram_parry(...)` (or drained via `drain_ram_parry_outcomes`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopRamParryOutcome {
    pub bike_index: usize,
    pub rider_sim_id: u32,
    pub is_perfect_parry: bool,
    pub bike_damage: i32,
    pub bike_destroyed: bool,
    /// World point of blade-vs-durasteel deflection clash (for HUD spark burst & popup).
    pub clash_pos: Vec3,
    /// Recommended hitstop freeze duration in milliseconds (`95 ms` perfect / `45 ms` standard).
    pub hitstop_ms: u32,
    /// Recommended camera shake impulse intensity (`0.0..=1.0`).
    pub camera_shake: f32,
    /// Recommended focus slow-mo pulse duration (`0.24 s` on Perfect Parry, matching `RedeemedPlaytest`).
    pub slowmo_s: f32,
    /// When the bike exploded and threw the rider prone, the walkmesh-valid downed rider position.
    pub thrown_rider_pos: Option<Vec3>,
}

/// Recovery state of a mercenary violently thrown from an exploding swoop bike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundedRiderState {
    /// Sprawled prone on valid walkmesh ground -- vulnerable to `[Y] FINISHER!` execution.
    Prone,
    /// Started rising (`getupdead`) -- `[Y] FINISHER!` prompt is IMMEDIATELY gone!
    GettingUp,
}

/// Live downed mercenary tracked for the timed `[Y] FINISHER!` follow-up execution window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundedFinisherTarget {
    pub sim_id: u32,
    pub creature_inst: usize,
    pub pos: Vec3,
    pub facing: f32,
    pub prone_remaining_s: f32,
    pub prone_total_s: f32,
    pub getup_remaining_s: f32,
    pub state: GroundedRiderState,
}

/// Live HUD prompt for executing a downed swoop rider with `[Y] FINISHER!`.
/// Strictly returns `None` from `active_finisher_prompt(...)` the instant `GettingUp` begins!
#[derive(Clone, Debug, PartialEq)]
pub struct SwoopFinisherPrompt {
    pub sim_id: u32,
    pub creature_inst: usize,
    /// World-space anchor floating cleanly above the prone mercenary for HUD projection.
    pub world_anchor: Vec3,
    pub rider_pos: Vec3,
    /// Horizontal distance from the Exile to the prone mercenary (metres).
    pub distance_m: f32,
    /// True when the Exile is close enough to execute (`<= SWOOP_FINISHER_LUNGE_RANGE_M`).
    pub in_range: bool,
    /// True when executing requires a forward lunge step (`> SWOOP_FINISHER_RANGE_M`).
    pub requires_lunge: bool,
    /// Remaining seconds before the rider starts getting up and cancels the finisher window.
    pub remaining_s: f32,
    /// Normalized remaining timer fraction (`0.0..=1.0`).
    pub remaining_frac: f32,
    /// Canonical HUD label (`"[Y] FINISHER!"`).
    pub label: &'static str,
}

/// Immediate lunge, hitstop, and execution feedback returned by `try_execute_ground_finisher(...)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopFinisherExecution {
    pub sim_id: u32,
    pub creature_inst: usize,
    pub target_pos: Vec3,
    /// Clean standing lunge position for the Exile (~`1.05 m` from `target_pos`).
    pub exile_lunge_pos: Vec3,
    /// Facing yaw (radians) orienting the Exile directly onto the prone mercenary.
    pub exile_facing: f32,
    /// Recommended hitstop freeze duration in milliseconds (`110 ms`).
    pub hitstop_ms: u32,
    /// Recommended camera shake intensity (`0.85`).
    pub camera_shake: f32,
    /// Recommended focus slow-mo pulse duration (`0.18 s`).
    pub slowmo_s: f32,
}

/// Result returned from `on_creature_damaged(...)` so combat HUD / hitstop can react immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwoopHitResponse {
    /// Creature is not currently riding a swoop.
    NotMounted,
    /// Hit landed on mounted swoop/rider (sparks + wobble played; rider still mounted).
    Wobbled,
    /// Rider was knocked cleanly off onto valid walkmesh ground (continuing ground combat).
    Dismounted,
    /// Swoop destroyed or rider killed -- dramatic fiery crash-slide explosion triggered!
    CrashDestroyed,
}

/// Fair resolved laser bolt hit against a party member (integrator applies RPG damage / saber deflection).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopPartyHit {
    pub target_sim_id: u32,
    pub attacker_sim_id: u32,
    pub hit_pos: Vec3,
    pub damage: i32,
    pub deflectable: bool,
}

/// 1:1 authoritative sim sync events guaranteeing ZERO quest softlocks or orphan immortal mercs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SwoopSimSyncEvent {
    /// Keeps the mounted mercenary's server position synced to their live swoop bike.
    CreaturePositionSync {
        sim_id: u32,
        pos: Vec3,
        facing: f32,
    },
    /// Rider was knocked off onto valid walkmesh ground and resumes normal ground combat.
    CreatureDismounted {
        sim_id: u32,
        creature_inst: usize,
        land_pos: Vec3,
        facing: f32,
        stunned_s: f32,
        knocked_down: bool,
    },
    /// Rider died (or perished in swoop destruction); caller MUST apply `EffectDeath` / `kill_sim_creature`
    /// at `death_pos` (guaranteed walkmesh-valid!).
    CreatureKilled {
        sim_id: u32,
        creature_inst: usize,
        death_pos: Vec3,
        caused_by_crash: bool,
    },
    /// Swoop bike exploded while the rider survived -- rider was violently thrown prone onto valid
    /// walkmesh ground (`land_pos`) for `prone_duration_s` seconds, opening `[Y] FINISHER!`.
    /// Caller should place rider at `land_pos`, clamp any blast damage so HP stays `>= 1`, and keep
    /// them sprawled prone until `CreatureGettingUp` or `CreatureExecuted` fires!
    CreatureThrownProne {
        sim_id: u32,
        creature_inst: usize,
        land_pos: Vec3,
        facing: f32,
        prone_duration_s: f32,
        nonlethal_blast_damage: i32,
    },
    /// Thrown-prone mercenary started getting up (`getupdead`) -- `[Y] FINISHER!` window is OVER and
    /// the mercenary resumes normal ground combat!
    CreatureGettingUp {
        sim_id: u32,
        creature_inst: usize,
        pos: Vec3,
    },
    /// Exile executed the downed mercenary via `[Y] FINISHER!` before they could get up.
    /// Caller MUST apply lethal `kill_sim_creature(sim_id)` at `pos` for 100% quest safety!
    CreatureExecuted {
        sim_id: u32,
        creature_inst: usize,
        pos: Vec3,
    },
}

// ============================================================================
// 3. Quest-Safe Mercenary Eligibility & Surface Material Classification
// ============================================================================

/// Returns `true` ONLY for quest-safe `231tel`/`233tel` mercenaries permitted to ride swoop bikes.
///
/// Explicitly excludes:
/// - Optional bounty hunters `rod_killer` / `dev_killer` (which run custom `k_killers_death` -> `200TEL_Killers_Dead`)
/// - Named bosses/controllers (`231_mercdm` Droid Master, `231_warbot*`, `231_mercc` leader)
/// - Party/NPCs (`BaoDur`, `Remote`, `IthorianDead`), wildlife (`c_cannok*`), droids (`231_D_Sentry*`), turrets (`g_turretbl*`)
pub fn is_swoop_eligible_mercenary(tag: &str, template: &str) -> bool {
    let t = tag.trim().to_ascii_lowercase();
    let tpl = template.trim().to_ascii_lowercase();

    // Hard quest-safety blocklist (NEVER mount!)
    for blocked in [
        "rod_killer",
        "dev_killer",
        "baodur",
        "remote",
        "ithorian",
        "cannok",
        "turret",
        "sentry",
        "warbot",
        "mercdm",
        "mercc",
    ] {
        if t.contains(blocked) || tpl.contains(blocked) {
            return false;
        }
    }

    // Verified `231tel` & `233tel` mercenary camp roster prefixes from `@scout` #23/#31
    t.starts_with("231_merc")
        || t.starts_with("231_cmerc")
        || t.starts_with("233_merc")
        || t.starts_with("merc_rep")
        || tpl.starts_with("g_mandalor")
        || tpl.starts_with("merc_rep")
}

/// Classifies the ground surface under `(x, y, ground_z)` into the exact repulsor plume material.
///
/// Matches `@scout` #21/#23 `231tel` ground truth:
/// - `surfacemat` `13` (`Mud`/`Puddles` = shallow coastal bay), `6`, `11`, `12` -> `WaterSpray`
/// - `surfacemat` `1` (`Dirt`) on the coastal beach (`ground_z < 100.0` or `y > 280.0`) -> `SandDust`
/// - Fallback geometric coastal zones when walkmesh is absent (e.g. unit tests / headless preview)
pub fn classify_surface_plume(
    pos: Vec3,
    walkmesh_material: Option<u32>,
    water_level_z: f32,
) -> SurfacePlumeKind {
    if let Some(mat) = walkmesh_material {
        match mat {
            6 | 11 | 12 | 13 => return SurfacePlumeKind::WaterSpray,
            1 => {
                if pos.z < 100.0 || pos.y > 280.0 {
                    return SurfacePlumeKind::SandDust;
                }
                return SurfacePlumeKind::TurfDust;
            }
            _ => {
                // Even if standing on a transitional lip near the wading bay water plane, check water Z
                if pos.x >= 300.0
                    && pos.x <= 426.0
                    && pos.y >= 294.0
                    && pos.y <= 326.0
                    && pos.z <= water_level_z + 0.10
                {
                    return SurfacePlumeKind::WaterSpray;
                }
                return SurfacePlumeKind::TurfDust;
            }
        }
    }

    // Geometric fallback matching `@scout` #21/#23 `231telD` coastal bay & beach polygons
    if pos.x >= 300.0 && pos.x <= 426.0 && pos.y >= 293.5 && pos.y <= 326.0 && pos.z <= water_level_z + 0.18 {
        SurfacePlumeKind::WaterSpray
    } else if pos.x >= 300.0 && pos.x <= 426.0 && pos.y >= 280.0 && pos.y < 293.5 && pos.z < 96.0 {
        SurfacePlumeKind::SandDust
    } else {
        SurfacePlumeKind::TurfDust
    }
}

/// Evaluates whether a world XY position collides with any known `231tel` large boulder / reef obstacle.
pub fn obstacle_clearance_231tel(xy: Vec2) -> f32 {
    let mut min_clear = f32::MAX;
    for &(ox, oy, rad) in &OBSTACLE_CYLINDERS_231TEL {
        let d = (xy - Vec2::new(ox, oy)).length() - rad;
        if d < min_clear {
            min_clear = d;
        }
    }
    min_clear
}

/// Pushes a candidate XY position smoothly outside `231tel` boulder/reef exclusion radii.
fn push_clear_of_obstacles(xy: Vec2) -> Vec2 {
    let mut p = xy;
    for &(ox, oy, rad) in &OBSTACLE_CYLINDERS_231TEL {
        let center = Vec2::new(ox, oy);
        let delta = p - center;
        let dist = delta.length();
        if dist < rad {
            let dir = if dist > 1e-4 { delta / dist } else { Vec2::Y };
            p = center + dir * (rad + 0.35);
        }
    }
    p
}

/// Queries walkmesh ground height and surface material at `(x, y, hint_z)`, falling back safely.
pub fn sample_ground_surface(
    x: f32,
    y: f32,
    hint_z: f32,
    water_level_z: f32,
    walkmesh: Option<&tsl_walkmesh::Area>,
) -> (f32, Option<u32>) {
    if let Some(wm) = walkmesh {
        let pt = [x, y, hint_z];
        let z = tsl_walkmesh::compute_height(wm, pt, false, None)
            .ok()
            .filter(|(h, found)| found.room.is_some() && h.is_finite() && *h > -8.5)
            .map(|(h, _)| h)
            .unwrap_or(hint_z);
        let mat = tsl_walkmesh::material_under(wm, [x, y, z]).ok();
        let surf_z = if matches!(mat, Some(6 | 11 | 12 | 13)) {
            z.max(water_level_z)
        } else {
            z
        };
        return (surf_z, mat);
    }
    // Without a loaded walkmesh, ensure coastal wading bay hovers cleanly above `water_level_z`
    let in_bay = (300.0..=426.0).contains(&x) && (293.5..=326.0).contains(&y) && hint_z < 98.0;
    let surf_z = if in_bay { hint_z.max(water_level_z) } else { hint_z };
    (surf_z, None)
}

/// Finds the nearest valid walkable ground coordinate for a dismounted or slain rider so no
/// mercenary EVER lands inside a boulder, cliff wall, deep ocean, or void!
pub fn find_nearest_valid_walkmesh_point(
    candidate: Vec3,
    walkmesh: Option<&tsl_walkmesh::Area>,
    fallback_anchor: Vec3,
) -> Vec3 {
    let is_ok = |p: Vec3, wm: Option<&tsl_walkmesh::Area>| -> Option<Vec3> {
        if obstacle_clearance_231tel(p.truncate()) < -1.0 {
            return None;
        }
        if let Some(area) = wm {
            let walkable = tsl_walkmesh::position_walkable(area, p.to_array(), |m| {
                Some(area.materials.walk(m))
            })
            .unwrap_or(false);
            if !walkable {
                return None;
            }
            let z = tsl_walkmesh::compute_height(area, p.to_array(), false, None)
                .ok()
                .filter(|(h, f)| f.room.is_some() && h.is_finite() && *h > -8.5)
                .map(|(h, _)| h)
                .unwrap_or(p.z);
            return Some(Vec3::new(p.x, p.y, z));
        }
        Some(p)
    };

    // 1. Check candidate directly first
    let clean_cand = push_clear_of_obstacles(candidate.truncate());
    if let Some(good) = is_ok(Vec3::new(clean_cand.x, clean_cand.y, candidate.z), walkmesh) {
        return good;
    }

    // 2. Concentric spiral search (`0.75 m .. 12.0 m` across 16 bearings)
    for ring in 1..=12 {
        let radius = ring as f32 * 1.0;
        for step in 0..16 {
            let ang = (step as f32 / 16.0) * TAU;
            let test = Vec3::new(
                candidate.x + ang.cos() * radius,
                candidate.y + ang.sin() * radius,
                candidate.z,
            );
            if let Some(good) = is_ok(test, walkmesh) {
                return good;
            }
        }
    }

    // 3. Guaranteed safe fallback anchor (parked bike / certified corridor point)
    if let Some(good) = is_ok(fallback_anchor, walkmesh) {
        return good;
    }
    fallback_anchor
}

// ============================================================================
// 4. Smooth Closed Catmull-Rom Spline with Curvature & Arc-Length Parameterization
// ============================================================================

/// Sampled kinematic frame along a closed Catmull-Rom flight spline.
#[derive(Clone, Copy, Debug)]
pub struct SplineSample {
    pub pos: Vec3,
    pub tangent: Vec3,
    /// Signed horizontal curvature `kappa = (x' y'' - y' x'') / (x'^2 + y'^2)^(3/2)` (rad/m).
    /// Positive = left (CCW) turn, negative = right (CW) turn.
    pub curvature_xy: f32,
}

/// Closed centripetal-friendly Catmull-Rom spline with uniform arc-length lookup table.
#[derive(Clone, Debug)]
pub struct ClosedCatmullRom {
    control: Vec<Vec3>,
    lut_s: Vec<f32>,
    lut_u: Vec<f32>,
    pub total_length: f32,
}

impl ClosedCatmullRom {
    pub fn from_points(points: &[[f32; 3]]) -> Self {
        let control: Vec<Vec3> = points.iter().map(|p| Vec3::from_array(*p)).collect();
        assert!(control.len() >= 4, "ClosedCatmullRom requires at least 4 control points");
        let n = control.len();
        let samples_per_seg = 16usize;
        let total_steps = n * samples_per_seg;
        let mut lut_s = Vec::with_capacity(total_steps + 1);
        let mut lut_u = Vec::with_capacity(total_steps + 1);
        lut_s.push(0.0);
        lut_u.push(0.0);
        let mut prev = Self::eval_raw(&control, 0.0).pos;
        let mut accum = 0.0f32;
        for i in 1..=total_steps {
            let u = (i as f32 / total_steps as f32) * (n as f32);
            let cur = Self::eval_raw(&control, u).pos;
            accum += (cur - prev).truncate().length();
            lut_s.push(accum);
            lut_u.push(u);
            prev = cur;
        }
        Self {
            control,
            lut_s,
            lut_u,
            total_length: accum.max(1.0),
        }
    }

    /// Evaluates position, unit tangent, and signed XY curvature at raw parameter `u in [0, N)`
    /// using a **Closed Uniform Cubic B-Spline**:
    /// - Strictly **C2-continuous** (smooth position, smooth tangent, AND smooth banking roll with
    ///   zero cusp/snap across uneven waypoint chords!).
    /// - Convex-hull preserving (guaranteed to stay inside `@scout`'s certified walkable corridors!).
    fn eval_raw(pts: &[Vec3], u_in: f32) -> SplineSample {
        let n = pts.len();
        let nf = n as f32;
        let u = u_in.rem_euclid(nf);
        let seg = (u.floor() as usize) % n;
        let t = u - u.floor();

        let p0 = pts[(seg + n - 1) % n];
        let p1 = pts[seg];
        let p2 = pts[(seg + 1) % n];
        let p3 = pts[(seg + 2) % n];

        let t2 = t * t;
        let t3 = t2 * t;
        let omt = 1.0 - t;

        // Cubic B-spline basis & exact analytical 1st/2nd derivatives
        let b0 = (omt * omt * omt) / 6.0;
        let b1 = (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0;
        let b2 = (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0;
        let b3 = t3 / 6.0;
        let pos = p0 * b0 + p1 * b1 + p2 * b2 + p3 * b3;

        let d1_0 = -0.5 * omt * omt;
        let d1_1 = 1.5 * t2 - 2.0 * t;
        let d1_2 = -1.5 * t2 + t + 0.5;
        let d1_3 = 0.5 * t2;
        let d1 = p0 * d1_0 + p1 * d1_1 + p2 * d1_2 + p3 * d1_3;

        let d2_0 = omt;
        let d2_1 = 3.0 * t - 2.0;
        let d2_2 = -3.0 * t + 1.0;
        let d2_3 = t;
        let d2 = p0 * d2_0 + p1 * d2_1 + p2 * d2_2 + p3 * d2_3;

        let speed_xy_sq = d1.x * d1.x + d1.y * d1.y;
        let curvature_xy = if speed_xy_sq > 1e-4 {
            let cross = d1.x * d2.y - d1.y * d2.x;
            (cross / speed_xy_sq.powf(1.5)).clamp(-0.35, 0.35)
        } else {
            0.0
        };
        let tangent = d1.normalize_or(Vec3::Y);
        SplineSample {
            pos,
            tangent,
            curvature_xy,
        }
    }

    /// Evaluates spline smoothly at arc-length distance `s` (metres, wraps modulo `total_length`).
    pub fn sample_at_distance(&self, s: f32) -> SplineSample {
        let target = s.rem_euclid(self.total_length);
        let idx = self.lut_s.partition_point(|&v| v < target);
        let u = if idx == 0 {
            0.0
        } else if idx >= self.lut_s.len() {
            *self.lut_u.last().unwrap_or(&0.0)
        } else {
            let s0 = self.lut_s[idx - 1];
            let s1 = self.lut_s[idx];
            let frac = if (s1 - s0) > 1e-5 {
                ((target - s0) / (s1 - s0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.lut_u[idx - 1] + (self.lut_u[idx] - self.lut_u[idx - 1]) * frac
        };
        Self::eval_raw(&self.control, u)
    }

    /// Finds the closest arc-length coordinate `s` on the spline to `world_xy`.
    pub fn nearest_distance_to(&self, world_xy: Vec2) -> f32 {
        let mut best_s = 0.0;
        let mut best_d2 = f32::MAX;
        let steps = 96usize;
        for i in 0..steps {
            let s = (i as f32 / steps as f32) * self.total_length;
            let p = self.sample_at_distance(s).pos.truncate();
            let d2 = (p - world_xy).length_squared();
            if d2 < best_d2 {
                best_d2 = d2;
                best_s = s;
            }
        }
        best_s
    }
}

/// Computes realistic banking roll angle (radians) from forward speed `v` (m/s) and horizontal
/// path curvature `kappa` (rad/m): leans smoothly INTO the turn, clamped to `+/-39 deg` (`0.68 rad`).
pub fn compute_bank_roll_rad(speed_mps: f32, curvature_xy: f32) -> f32 {
    const G: f32 = 9.81;
    // Lateral centripetal acceleration `a_lat = v^2 * kappa` -> `bank = atan2(a_lat, g)`
    // With canonical `-Y` forward and `+X` right (so `+Y` is aft, local `-Y` roll right is negative
    // around `+Y` or positive around `-Y`), we return signed magnitude where `+` = lean left into CCW turn.
    let lat_accel = speed_mps * speed_mps * curvature_xy * 1.15;
    lat_accel.atan2(G).clamp(-0.68, 0.68)
}

/// Builds the full 3D orientation quaternion for `pr_tel_surf_swoop.glb` (canonical Odyssey `-Y` front,
/// `+Z` up, `+X` right) from horizontal flight heading `yaw_rad` (world angle where `0 = +X`, `pi/2 = +Y`),
/// nose pitch `pitch_rad` (`+` = nose up), and banking roll `roll_rad` (`+` = bank left into CCW turn).
pub fn swoop_orientation_quat(yaw_rad: f32, pitch_rad: f32, roll_rad: f32) -> Quat {
    // At identity rotation, model forward is `-Y` (heading = -PI/2).
    // So to point model `-Y` along `yaw_rad`, rotate around Z by `yaw_rad + FRAC_PI_2`.
    let q_yaw = Quat::from_rotation_z(yaw_rad + FRAC_PI_2);
    // In model local frame (`-Y` forward, `+X` right, `+Z` up):
    // - Nose-up pitch rotates around local `-X` (right-hand rule: `-X` lifts `-Y` up toward `+Z`).
    // - Bank left (into CCW turn) drops left side (`-X`) and lifts right side (`+X`): rotates around `+Y` by `+roll`.
    let q_pitch = Quat::from_rotation_x(-pitch_rad);
    let q_roll = Quat::from_rotation_y(roll_rad);
    (q_yaw * q_pitch * q_roll).normalize()
}

/// Computes Doppler-shifted repulsor engine pitch scale & distance-attenuated volume (`0..=110`).
pub fn compute_engine_audio_params(
    bike_pos: Vec3,
    bike_vel: Vec3,
    listener_pos: Vec3,
) -> (u8, f32) {
    let to_listener = listener_pos - bike_pos;
    let dist = to_listener.length();
    if dist >= 56.0 {
        return (0, 1.0);
    }
    let atten = 1.0 - ((dist - 4.0).max(0.0) / 52.0).clamp(0.0, 1.0);
    let volume = (atten * atten * 108.0).round().clamp(0.0, 110.0) as u8;

    let speed = bike_vel.length();
    let base_pitch = (0.82 + speed * 0.022).clamp(0.76, 1.32);
    let approach_v = if dist > 1e-3 {
        bike_vel.dot(to_listener / dist)
    } else {
        0.0
    };
    // Cinematic Star Wars pass-by Doppler curve (`c_eff = 72 m/s` -> noticeable "VROOOAAM-eeoww" drop!)
    const C_EFF: f32 = 72.0;
    let doppler = (C_EFF / (C_EFF - approach_v.clamp(-32.0, 32.0))).clamp(0.84, 1.24);
    let pitch_scale = (base_pitch * doppler).clamp(0.68, 1.55);
    (volume, pitch_scale)
}

// ============================================================================
// 5. Internal Runtime Entities (Parked Bikes, Active Riders, Bolts, Particles)
// ============================================================================

#[derive(Clone, Debug)]
struct ParkedSwoopSlot {
    bike_index: usize,
    placeable_inst: Option<usize>,
    /// Optional synthetic `pr_tel_surf_swoop` visual anchor shown while parked.
    visual_inst: Option<usize>,
    position: Vec3,
    facing: f32,
    corridor: CorridorId,
    claimed: bool,
    destroyed: bool,
}

#[derive(Clone, Debug)]
enum SwoopPhase {
    /// Mercenary detected the Exile while on foot and is visibly sprinting to their parked speeder!
    SprintingToMount {
        rider_pos: Vec3,
        rider_yaw: f32,
        bike_pos: Vec3,
        bike_yaw: f32,
        target_s: f32,
        elapsed_s: f32,
        max_sprint_s: f32,
    },
    Launching {
        elapsed_s: f32,
        duration_s: f32,
        start_pos: Vec3,
        start_yaw: f32,
        target_s: f32,
    },
    StrafeOrbit,
    TurnaroundLoop {
        remaining_s: f32,
    },
    TelegraphingStrafe {
        elapsed_s: f32,
        telegraph_s: f32,
        target_sim_id: u32,
        target_pos: Vec3,
        shots_remaining: u8,
        shot_cooldown_s: f32,
        sweep_sign: f32,
        total_shots: u8,
    },
    RamCharge {
        elapsed_s: f32,
        telegraph_s: f32,
        target_sim_id: u32,
        charge_origin: Vec3,
        charge_dir: Vec2,
        target_pos: Vec3,
        charge_dist_traveled: f32,
        max_charge_dist: f32,
        impact_resolved: bool,
    },
    CrashSlide {
        vel: Vec3,
        spin_rate: f32,
        elapsed_s: f32,
        slide_duration_s: f32,
        exploded: bool,
        rider_died_in_crash: bool,
    },
    Wrecked {
        smolder_s: f32,
    },
}

#[derive(Clone, Debug)]
struct ActiveSwoopRider {
    slot_id: usize,
    bike_index: usize,
    /// Authoritative `tsl-sim` creature ID mapped 1:1 (stays Some until Wrecked/cleaned up).
    rider_sim_id: Option<u32>,
    rider_inst: Option<usize>,
    /// Live scene instance of `pr_tel_surf_swoop` (moved every frame via `set_instance_world_rigid`).
    bike_inst: Option<usize>,
    corridor: CorridorId,
    /// Direction along spline (`+1.0` or `-1.0`) for varied crossing passes.
    spline_dir: f32,
    spline_s: f32,
    pos: Vec3,
    vel: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    speed_mps: f32,
    /// Dynamic lateral orbit blend offset pushing pass-bys toward party centroid safely.
    orbit_bias: Vec2,
    /// Damped harmonic hit-wobble spring state `(roll_off, roll_vel, pitch_off, pitch_vel)`.
    wobble_roll: f32,
    wobble_roll_vel: f32,
    wobble_pitch: f32,
    wobble_pitch_vel: f32,
    /// Structural swoop bike hull HP (destroying triggers fiery crash explosion!).
    bike_hp: i32,
    bike_max_hp: i32,
    /// Cached rider max HP for dismount HP threshold calculation.
    rider_max_hp: i32,
    phase: SwoopPhase,
    fire_cooldown_s: f32,
    ram_cooldown_s: f32,
    plume_accum_s: f32,
    wake_accum_s: f32,
    thruster_accum_s: f32,
    bob_phase: f32,
    /// Last verified surface plume kind beneath the repulsors (exposed for tests & telemetry).
    last_surface_plume: SurfacePlumeKind,
    /// Last sampled terrain/water surface elevation beneath this swoop (metres).
    last_surface_z: f32,
    /// Last audio parameters pushed for this bike's engine channel.
    last_audio_volume: u8,
    last_audio_pitch: f32,
    /// Fallback valid ground point from where this bike launched.
    launch_anchor: Vec3,
    /// Active stagger threat ID associated with this rider's current ram charge (if any).
    ram_threat_id: Option<u64>,
    /// Active stagger threat ID associated with this rider's current strafe pass (if any).
    strafe_threat_id: Option<u64>,
    /// Whether `CreatureKilled` / `CreatureDismounted` was already emitted for this rider.
    rider_resolved: bool,
}

/// Active 3D twin-cannon red laser bolt in flight.
#[derive(Clone, Debug)]
pub struct SwoopLaserBolt {
    pub origin: Vec3,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub vel: Vec3,
    pub ground_z_hint: f32,
    pub age_s: f32,
    pub max_age_s: f32,
    pub damage: i32,
    pub attacker_sim_id: u32,
    /// Strafe salvo stagger threat ID (ensures at most 1 stagger resolution per 6-bolt salvo).
    pub strafe_threat_id: Option<u64>,
    pub hit: bool,
}

#[derive(Clone, Copy, Debug)]
struct SimParticle {
    pos: Vec3,
    prev: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    rot: f32,
    rot_vel: f32,
    gravity: f32,
    drag: f32,
}

#[derive(Clone, Copy, Debug)]
struct DynamicLightPulse {
    pos: Vec3,
    color: Vec3,
    radius: f32,
    age_s: f32,
    max_age_s: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct EmitterIndices {
    anchor_inst: Option<usize>,
    sand_dust: Option<usize>,
    water_spray: Option<usize>,
    turf_dust: Option<usize>,
    thruster: Option<usize>,
    sparks: Option<usize>,
    explosion_fire: Option<usize>,
    explosion_smoke: Option<usize>,
}

// ============================================================================
// 6. Main Controller: `SwoopDrivebyState`
// ============================================================================

/// Complete runtime controller for Telos Surface (`231tel` / `233tel`) Mercenary Swoop Drive-Bys.
pub struct SwoopDrivebyState {
    active_module: String,
    enabled: bool,
    clock_s: f32,
    water_level_z: f32,
    corridors: HashMap<CorridorId, ClosedCatmullRom>,
    parked: Vec<ParkedSwoopSlot>,
    riders: Vec<ActiveSwoopRider>,
    /// Per-creature remount cooldown timers (`sim_id -> remaining_s`).
    dismount_cooldowns: HashMap<u32, f32>,
    /// Sim IDs that were already killed so they are never remounted or double-reported.
    killed_sim_ids: HashSet<u32>,
    /// Active 3D twin-cannon red laser bolts in flight.
    bolts: Vec<SwoopLaserBolt>,
    /// Pooled synthetic 3D scene instances for laser bolts & telegraph muzzle charge orbs.
    bolt_pool_insts: Vec<usize>,
    telegraph_pool_insts: Vec<usize>,
    /// Dynamic scene light indices managed by this controller (muzzle flashes + crash fireball).
    light_pool_indices: Vec<usize>,
    light_pulses: Vec<DynamicLightPulse>,
    /// Live 3D particle pools mirrored into `Scene::emitters` during `render(...)`.
    emitters: EmitterIndices,
    sand_particles: Vec<SimParticle>,
    water_particles: Vec<SimParticle>,
    turf_particles: Vec<SimParticle>,
    thruster_particles: Vec<SimParticle>,
    spark_particles: Vec<SimParticle>,
    fire_particles: Vec<SimParticle>,
    smoke_particles: Vec<SimParticle>,
    /// Outbound event queues drained by integrator each frame.
    water_wakes: Vec<SwoopWaterWake>,
    party_hits: Vec<SwoopPartyHit>,
    sim_events: Vec<SwoopSimSyncEvent>,
    ram_parry_outcomes: Vec<SwoopRamParryOutcome>,
    /// Save-gated swoop ram/strafe shockwave stagger threat queue + >= 3.5 s anti-stunlock tracker.
    stagger_queue: TelosStaggerThreatQueue,
    /// Strafe salvo threat IDs that have already resolved their single stagger check (prevents multi-bolt spam).
    resolved_strafe_threats: HashSet<u64>,
    /// Thrown-prone mercenaries vulnerable to timed `[Y] FINISHER!` until `GettingUp` begins.
    grounded_targets: Vec<GroundedFinisherTarget>,
    /// Destroyed enemy speeder wrecks holding salvageable repulsor regulators for `@party-speeder`.
    wreck_salvages: Vec<SwoopWreckSalvage>,
    /// Deterministic PRNG state for particle jitter & burst spread (zero external deps).
    rng_state: u32,
    /// Timer gating fallback camp-engagement auto-mount when combat starts.
    camp_engage_timer_s: f32,
}

impl Default for SwoopDrivebyState {
    fn default() -> Self {
        Self::new()
    }
}

impl SwoopDrivebyState {
    pub fn new() -> Self {
        let mut corridors = HashMap::new();
        corridors.insert(
            CorridorId::BeachShallowsA,
            ClosedCatmullRom::from_points(CORRIDOR_A_BEACH_SHALLOWS),
        );
        corridors.insert(
            CorridorId::Camp2SweepB,
            ClosedCatmullRom::from_points(CORRIDOR_B_CAMP2_SWEEP),
        );
        corridors.insert(
            CorridorId::PlateauOutpostC,
            ClosedCatmullRom::from_points(CORRIDOR_C_PLATEAU_OUTPOST),
        );
        corridors.insert(
            CorridorId::CzerkaSite233D,
            ClosedCatmullRom::from_points(CORRIDOR_D_233TEL_EXTERIOR),
        );
        Self {
            active_module: String::new(),
            enabled: false,
            clock_s: 0.0,
            water_level_z: CANONICAL_WATER_LEVEL_Z,
            corridors,
            parked: Vec::new(),
            riders: Vec::new(),
            dismount_cooldowns: HashMap::new(),
            killed_sim_ids: HashSet::new(),
            bolts: Vec::new(),
            bolt_pool_insts: Vec::new(),
            telegraph_pool_insts: Vec::new(),
            light_pool_indices: Vec::new(),
            light_pulses: Vec::new(),
            emitters: EmitterIndices::default(),
            sand_particles: Vec::new(),
            water_particles: Vec::new(),
            turf_particles: Vec::new(),
            thruster_particles: Vec::new(),
            spark_particles: Vec::new(),
            fire_particles: Vec::new(),
            smoke_particles: Vec::new(),
            water_wakes: Vec::new(),
            party_hits: Vec::new(),
            sim_events: Vec::new(),
            ram_parry_outcomes: Vec::new(),
            stagger_queue: TelosStaggerThreatQueue::new(),
            resolved_strafe_threats: HashSet::new(),
            grounded_targets: Vec::new(),
            wreck_salvages: Vec::new(),
            rng_state: 0x2317_E105,
            camp_engage_timer_s: 0.0,
        }
    }

    /// Updates the water elevation Z used for coastal water spray plumes and GPU wakes
    /// (aligns with `telos_surface::water_level_z()`).
    pub fn set_water_level_z(&mut self, z: f32) {
        if z.is_finite() {
            self.water_level_z = z;
        }
    }

    pub fn water_level_z(&self) -> f32 {
        self.water_level_z
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Initializes parked swoops, 3D VFX pools, and `SceneEmitter`s when entering `231tel` or `233tel`.
    /// Silently resets and stays dormant on all other modules (100% zero-cost outside Telos Surface).
    pub fn init_for_module(&mut self, module: &str, scene: &mut Scene) {
        self.stop_all_audio_loops();
        self.parked.clear();
        self.riders.clear();
        self.dismount_cooldowns.clear();
        self.killed_sim_ids.clear();
        self.bolts.clear();
        self.bolt_pool_insts.clear();
        self.telegraph_pool_insts.clear();
        self.light_pool_indices.clear();
        self.light_pulses.clear();
        self.emitters = EmitterIndices::default();
        self.clear_all_particles();
        self.water_wakes.clear();
        self.party_hits.clear();
        self.sim_events.clear();
        self.ram_parry_outcomes.clear();
        self.stagger_queue.clear();
        self.resolved_strafe_threats.clear();
        self.grounded_targets.clear();
        self.wreck_salvages.clear();
        self.camp_engage_timer_s = 0.0;
        self.clock_s = 0.0;

        let low = module.trim().to_ascii_lowercase();
        self.active_module = low.clone();
        let specs: &[DefaultParkedSpec] = match low.as_str() {
            "231tel" => &PARKED_SPECS_231TEL,
            "233tel" => &PARKED_SPECS_233TEL,
            _ => {
                self.enabled = false;
                return;
            }
        };
        self.enabled = true;

        // 1. Discover any vanilla parked swoop placeables in `scene` (`plc_swpbike*` / `swpbike*`),
        //    STRICTLY skipping Camp #1 `swpbike002` reserved for `@party-speeder`'s broken-speeder quest!
        let vanilla_swoop_insts: Vec<(usize, Vec3)> = scene
            .instances
            .iter()
            .enumerate()
            .filter(|(_, inst)| {
                if inst.placed.kind != ObjectKind::Placeable || inst.hidden {
                    return false;
                }
                let p = inst.base.w_axis.truncate();
                if low == "231tel" && (p - PARTY_BROKEN_SPEEDER_POS_231TEL).truncate().length() < 6.0 {
                    return false;
                }
                let m = inst.placed.model.to_ascii_lowercase();
                let t = inst.placed.template.to_ascii_lowercase();
                m.contains("swpbike") || t.contains("swpbike")
            })
            .map(|(idx, inst)| (idx, inst.base.w_axis.truncate()))
            .collect();

        // 2. Register parked swoop slots & spawn gleaming `pr_tel_surf_swoop` parked visuals
        for (bike_index, spec) in specs.iter().enumerate() {
            let pos = Vec3::from_array(spec.position);
            // Pair with nearest vanilla `PLC_SwpBike1` within 4 m if one exists
            let matched_vanilla = vanilla_swoop_insts
                .iter()
                .filter(|(_, vp)| (*vp - pos).truncate().length() < 4.5)
                .min_by(|a, b| {
                    (a.1 - pos)
                        .length_squared()
                        .total_cmp(&(b.1 - pos).length_squared())
                })
                .map(|(idx, _)| *idx);

            // Hide the low-poly vanilla parked bike if we're replacing it with our weathered PBR hero swoop
            if let Some(v_idx) = matched_vanilla
                && let Some(inst) = scene.instances.get_mut(v_idx)
            {
                inst.hidden = true;
            }

            let visual_inst = spawn_swoop_glb_instance(scene, pos, spec.facing);
            self.parked.push(ParkedSwoopSlot {
                bike_index,
                placeable_inst: matched_vanilla.or(Some(visual_inst)),
                visual_inst: Some(visual_inst),
                position: pos,
                facing: spec.facing,
                corridor: spec.corridor,
                claimed: false,
                destroyed: false,
            });
        }

        // 3. Allocate pooled 3D crimson laser bolts, telegraph glow orbs, dynamic lights, and SceneEmitters
        self.init_scene_vfx_pools(scene);
    }

    /// Stops all audio loops, clears all particle/event queues, zeroes dynamic lights,
    /// and silences emitters in-place (strictly preserving append-only `scene.emitters` indices).
    pub fn shutdown(&mut self, scene: &mut Scene) {
        self.stop_all_audio_loops();
        for &inst in &self.bolt_pool_insts {
            if let Some(i) = scene.instances.get_mut(inst) {
                i.hidden = true;
            }
        }
        for &inst in &self.telegraph_pool_insts {
            if let Some(i) = scene.instances.get_mut(inst) {
                i.hidden = true;
            }
        }
        if let Some(ai) = self.emitters.anchor_inst
            && let Some(i) = scene.instances.get_mut(ai)
        {
            i.hidden = true;
        }
        for &l_idx in &self.light_pool_indices {
            if let Some(light) = scene.lights.get_mut(l_idx) {
                light.colour = Vec3::ZERO;
                light.plain = Vec3::ZERO;
                light.radius = 0.0;
                light.lights_objects = false;
            }
        }
        for r in &self.riders {
            if let Some(ri) = r.rider_inst {
                scene.set_external_control(ri, false);
            }
        }
        self.clear_all_particles();
        sync_emitter_particles(scene, self.emitters.sand_dust, &self.sand_particles);
        sync_emitter_particles(scene, self.emitters.water_spray, &self.water_particles);
        sync_emitter_particles(scene, self.emitters.turf_dust, &self.turf_particles);
        sync_emitter_particles(scene, self.emitters.thruster, &self.thruster_particles);
        sync_emitter_particles(scene, self.emitters.sparks, &self.spark_particles);
        sync_emitter_particles(scene, self.emitters.explosion_fire, &self.fire_particles);
        sync_emitter_particles(scene, self.emitters.explosion_smoke, &self.smoke_particles);
        self.bolts.clear();
        self.light_pulses.clear();
        self.water_wakes.clear();
        self.party_hits.clear();
        self.sim_events.clear();
        self.grounded_targets.clear();
        self.ram_parry_outcomes.clear();
        self.stagger_queue.clear();
        self.resolved_strafe_threats.clear();
        self.wreck_salvages.clear();
        self.enabled = false;
    }

    // ------------------------------------------------------------------------
    // `@merc-tactics` Handoff Contract (`#11` / `#12` / `#14`)
    // ------------------------------------------------------------------------

    /// Lists every unclaimed, intact parked swoop bike available for opportunistic mounting.
    pub fn available_parked_swoops(&self) -> Vec<ParkedSwoopRef> {
        if !self.enabled || self.active_mounted_count() >= MAX_ACTIVE_SWOOPS {
            return Vec::new();
        }
        self.parked
            .iter()
            .filter(|s| !s.claimed && !s.destroyed)
            .map(|s| ParkedSwoopRef {
                bike_index: s.bike_index,
                placeable_inst: s.placeable_inst,
                position: s.position,
                facing: s.facing,
            })
            .collect()
    }

    /// Returns `true` while `sim_id` is actively riding a swoop bike (suspends ground AI/weapon swaps).
    pub fn is_creature_mounted(&self, sim_id: u32) -> bool {
        self.riders.iter().any(|r| {
            r.rider_sim_id == Some(sim_id)
                && !r.rider_resolved
                && !matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
        })
    }

    /// Returns all currently mounted mercenary sim IDs.
    pub fn mounted_sim_ids(&self) -> Vec<u32> {
        self.riders
            .iter()
            .filter(|r| {
                !r.rider_resolved
                    && !matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
            })
            .filter_map(|r| r.rider_sim_id)
            .collect()
    }

    /// Returns the world position of the nearest active airborne mounted swoop bike to `from`.
    pub fn nearest_mounted_swoop_pos(&self, from: Vec3) -> Option<Vec3> {
        self.riders
            .iter()
            .filter(|r| {
                !r.rider_resolved
                    && !matches!(
                        r.phase,
                        SwoopPhase::SprintingToMount { .. }
                            | SwoopPhase::CrashSlide { .. }
                            | SwoopPhase::Wrecked { .. }
                    )
            })
            .map(|r| r.pos)
            .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
    }

    /// Returns `true` while `sim_id` is actively sprinting on foot toward their parked speeder to mount up.
    pub fn is_sprinting_to_mount(&self, sim_id: u32) -> bool {
        self.riders.iter().any(|r| {
            r.rider_sim_id == Some(sim_id)
                && !r.rider_resolved
                && matches!(r.phase, SwoopPhase::SprintingToMount { .. })
        })
    }

    /// Returns `true` while `sim_id` is seated & airborne on a swoop bike (excludes on-foot mount sprint).
    pub fn is_airborne_mounted(&self, sim_id: u32) -> bool {
        self.riders.iter().any(|r| {
            r.rider_sim_id == Some(sim_id)
                && !r.rider_resolved
                && !matches!(
                    r.phase,
                    SwoopPhase::SprintingToMount { .. }
                        | SwoopPhase::CrashSlide { .. }
                        | SwoopPhase::Wrecked { .. }
                )
        })
    }

    /// Returns `true` while `sim_id` is actively sprawled prone or getting up after a swoop explosion.
    pub fn is_creature_grounded_finisher_target(&self, sim_id: u32) -> bool {
        self.grounded_targets.iter().any(|t| t.sim_id == sim_id)
    }

    /// Lists all unsalvaged destroyed enemy speeder wrecks (for `@party-speeder` scavenge & Bao-Dur repair).
    pub fn salvageable_wrecks(&self) -> Vec<SwoopWreckSalvage> {
        self.wreck_salvages
            .iter()
            .copied()
            .filter(|w| !w.salvaged)
            .collect()
    }

    /// Read-only view of all recorded enemy speeder wrecks (salvaged and unsalvaged).
    pub fn all_wrecks(&self) -> &[SwoopWreckSalvage] {
        &self.wreck_salvages
    }

    /// Returns the closest unsalvaged enemy speeder wreck within `max_dist_m` of `from`.
    pub fn nearest_salvageable_wreck(&self, from: Vec3, max_dist_m: f32) -> Option<SwoopWreckSalvage> {
        let max_sq = max_dist_m * max_dist_m;
        self.wreck_salvages
            .iter()
            .copied()
            .filter(|w| !w.salvaged && (w.pos.truncate() - from.truncate()).length_squared() <= max_sq)
            .min_by(|a, b| {
                (a.pos.truncate() - from.truncate())
                    .length_squared()
                    .total_cmp(&(b.pos.truncate() - from.truncate()).length_squared())
            })
    }

    /// Marks wreck `bike_index` as salvaged (idempotent: returns `None` if already claimed or unknown).
    pub fn claim_wreck_salvage(&mut self, bike_index: usize) -> Option<SwoopWreckSalvage> {
        let w = self
            .wreck_salvages
            .iter_mut()
            .find(|w| w.bike_index == bike_index && !w.salvaged)?;
        w.salvaged = true;
        Some(*w)
    }
    /// Number of currently airborne / launching / strafing swoop bikes.
    pub fn active_mounted_count(&self) -> usize {
        self.riders
            .iter()
            .filter(|r| {
                !matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
            })
            .count()
    }

    /// Attempts to mount `sim_id` onto parked bike `bike_index`.
    ///
    /// Strictly returns `false` if:
    /// - subsystem is disabled
    /// - `sim_id` is already mounted, already killed, or on remount cooldown
    /// - `bike_index` is invalid, already claimed, or destroyed
    /// - `creature_pos` is farther than `MOUNT_CLAIM_RADIUS_M` from the parked bike
    /// - `MAX_ACTIVE_SWOOPS` active airborne bikes are already flying
    pub fn try_request_mount(
        &mut self,
        sim_id: u32,
        creature_inst: usize,
        bike_index: usize,
        creature_pos: Vec3,
        scene: &mut Scene,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        if self.killed_sim_ids.contains(&sim_id)
            || self.is_creature_mounted(sim_id)
            || self.is_creature_grounded_finisher_target(sim_id)
            || self.dismount_cooldowns.get(&sim_id).copied().unwrap_or(0.0) > 0.0
            || self.active_mounted_count() >= MAX_ACTIVE_SWOOPS
        {
            return false;
        }
        let Some(slot) = self.parked.get_mut(bike_index) else {
            return false;
        };
        if slot.claimed || slot.destroyed {
            return false;
        }
        if (creature_pos - slot.position).truncate().length() > MOUNT_CLAIM_RADIUS_M {
            return false;
        }

        slot.claimed = true;
        // Consume/hide any separate vanilla parked placeable; take ownership of our PBR swoop visual!
        if let Some(p_inst) = slot.placeable_inst
            && Some(p_inst) != slot.visual_inst
            && let Some(inst) = scene.instances.get_mut(p_inst)
        {
            inst.hidden = true;
        }
        let bike_inst = match slot.visual_inst {
            Some(vi) if vi < scene.instances.len() => {
                scene.instances[vi].hidden = false;
                vi
            }
            _ => spawn_swoop_glb_instance(scene, slot.position, slot.facing),
        };
        slot.visual_inst = Some(bike_inst);

        let start_pos = slot.position;
        let start_yaw = slot.facing;
        let corridor = slot.corridor;
        let spline_dir = if self.riders.len() % 2 == 0 { 1.0 } else { -1.0 };
        let target_s = self
            .corridors
            .get(&corridor)
            .map(|c| c.nearest_distance_to(start_pos.truncate()))
            .unwrap_or(0.0);

        // Take smooth external control of the mercenary instance for sprint-to-mount -> saddle flight!
        scene.set_external_control(creature_inst, true);

        let slot_id = self.riders.len();
        let initial_rot = swoop_orientation_quat(start_yaw, 0.0, 0.0);
        let dist_to_bike = (creature_pos - start_pos).truncate().length();
        let needs_foot_sprint = dist_to_bike > SWOOP_IMMEDIATE_MOUNT_DIST_M;

        let (initial_phase, initial_bike_pos) = if needs_foot_sprint {
            // Keep the Old Republic speeder visibly parked on the ground while the merc sprints over!
            scene.set_instance_world_rigid(bike_inst, start_pos, initial_rot);
            let to_bike = (start_pos - creature_pos).truncate();
            let sprint_yaw = to_bike.y.atan2(to_bike.x);
            if creature_inst < scene.instances.len() {
                scene.set_transform(creature_inst, creature_pos, sprint_yaw - FRAC_PI_2);
                let _ = scene.set_animation(creature_inst, &["run", "crun", "walk"]);
            }
            (
                SwoopPhase::SprintingToMount {
                    rider_pos: creature_pos,
                    rider_yaw: sprint_yaw,
                    bike_pos: start_pos,
                    bike_yaw: start_yaw,
                    target_s,
                    elapsed_s: 0.0,
                    max_sprint_s: (dist_to_bike / SWOOP_MOUNT_SPRINT_SPEED_MPS + 2.5).clamp(3.0, 6.0),
                },
                start_pos,
            )
        } else {
            scene.set_instance_world_rigid(bike_inst, start_pos + Vec3::Z * 0.20, initial_rot);
            // Liftoff dust/spray burst & revving repulsor sound!
            sound_calls::push(Call::OneShot {
                sound: SFX_SWOOP_ENGINE_LOOP.to_string(),
                at: start_pos.to_array(),
                group: SWOOP_SFX_GROUP,
                pitch: 1.12,
            });
            (
                SwoopPhase::Launching {
                    elapsed_s: 0.0,
                    duration_s: 1.15,
                    start_pos: start_pos + Vec3::Z * 0.20,
                    start_yaw,
                    target_s,
                },
                start_pos + Vec3::Z * 0.20,
            )
        };

        self.riders.push(ActiveSwoopRider {
            slot_id,
            bike_index,
            rider_sim_id: Some(sim_id),
            rider_inst: Some(creature_inst),
            bike_inst: Some(bike_inst),
            corridor,
            spline_dir,
            spline_s: target_s,
            pos: initial_bike_pos,
            vel: Vec3::ZERO,
            yaw: start_yaw,
            pitch: 0.0,
            roll: 0.0,
            speed_mps: if needs_foot_sprint { 0.0 } else { 2.5 },
            orbit_bias: Vec2::ZERO,
            wobble_roll: 0.0,
            wobble_roll_vel: 0.0,
            wobble_pitch: 0.0,
            wobble_pitch_vel: 0.0,
            bike_hp: DEFAULT_SWOOP_BIKE_HP,
            bike_max_hp: DEFAULT_SWOOP_BIKE_HP,
            rider_max_hp: 45,
            phase: initial_phase,
            fire_cooldown_s: 1.35 + (slot_id as f32) * 0.55,
            ram_cooldown_s: 2.20 + (slot_id as f32) * 2.80,
            plume_accum_s: 0.0,
            wake_accum_s: 0.0,
            thruster_accum_s: 0.0,
            bob_phase: (slot_id as f32) * 2.1,
            last_surface_plume: SurfacePlumeKind::TurfDust,
            last_surface_z: start_pos.z,
            last_audio_volume: 0,
            last_audio_pitch: 1.0,
            launch_anchor: start_pos,
            ram_threat_id: None,
            strafe_threat_id: None,
            rider_resolved: false,
        });
        true
    }

    // ------------------------------------------------------------------------
    // Main Simulation Tick (`update`)
    // ------------------------------------------------------------------------

    /// Advances swoop flight kinematics, banking, terrain/water tracking, repulsor plumes,
    /// engine Doppler SFX, telegraphed twin-laser strafes, crash explosions, and sim death safety.
    pub fn update(
        &mut self,
        dt_raw: f32,
        ctx: &SwoopUpdateContext,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        if !self.enabled {
            return;
        }
        if ctx.paused {
            self.stop_all_audio_loops();
            return;
        }
        let dt = dt_raw.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return;
        }
        self.clock_s += dt;

        // 1. Tick dismount & per-target anti-stunlock stagger cooldowns
        self.dismount_cooldowns.retain(|_, rem| {
            *rem -= dt;
            *rem > 0.0
        });
        self.stagger_queue.tick(dt);

        // 2. Sync creature roster snapshots & orphan-death watchdog (ZERO immortal mercs!)
        let creature_map: HashMap<u32, &SwoopCreatureSnap> =
            ctx.creatures.iter().map(|c| (c.sim_id, c)).collect();

        // Check if any currently mounted mercenary died externally in `tsl-sim` or was stunned!
        let mut external_deaths: Vec<(usize, u32)> = Vec::new();
        let mut external_stuns: Vec<(usize, u32)> = Vec::new();
        for (ri, r) in self.riders.iter_mut().enumerate() {
            let Some(sid) = r.rider_sim_id else { continue };
            if r.rider_resolved
                || matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
            {
                continue;
            }
            if let Some(snap) = creature_map.get(&sid) {
                r.rider_max_hp = snap.max_hp.max(1);
                if snap.current_hp <= 0 {
                    external_deaths.push((ri, sid));
                } else if snap.stunned {
                    external_stuns.push((ri, sid));
                }
            } else {
                // Creature vanished from sim area -> crash/retire bike cleanly
                external_deaths.push((ri, sid));
            }
        }
        for (ri, sid) in external_deaths {
            if matches!(self.riders[ri].phase, SwoopPhase::SprintingToMount { .. }) {
                self.abort_sprint_mount(ri, sid, true, 0.0, scene);
            } else {
                self.trigger_rider_crash(ri, sid, true, scene, walkmesh);
            }
        }
        for (ri, sid) in external_stuns {
            if matches!(self.riders[ri].phase, SwoopPhase::SprintingToMount { .. }) {
                self.abort_sprint_mount(ri, sid, false, 2.0, scene);
            } else {
                self.dismount_rider(ri, sid, Vec3::ZERO, 2.0, true, scene, walkmesh);
            }
        }

        // 3. Fallback Camp-Engagement Mounting (ensures 2-3 mercs dynamically mount when the party
        //    engages Camp #2 or Camp #1 even if `telos_merc_ai` is not active or hasn't claimed yet!)
        let party_centroid = compute_party_centroid(&ctx.party);
        if let Some(pc_pos) = party_centroid {
            let any_merc_engaged = ctx.party_engaged_in_combat
                || ctx.creatures.iter().any(|c| {
                    c.hostile
                        && c.current_hp > 0
                        && is_swoop_eligible_mercenary(&c.tag, &c.template)
                        && (c.in_combat || (c.position - pc_pos).truncate().length() <= 26.0)
                });
            if any_merc_engaged {
                self.camp_engage_timer_s += dt;
                let auto_delay = if ctx.external_mount_ai_active { 1.4 } else { 0.45 };
                if self.camp_engage_timer_s >= auto_delay
                    && self.active_mounted_count() < MAX_ACTIVE_SWOOPS
                {
                    self.try_auto_mount_nearest_camp_mercs(ctx, pc_pos, scene);
                }
            }
        }

        // 4. Advance every active swoop bike (Launch -> StrafeOrbit / TurnaroundLoop / TelegraphingStrafe / RamCharge / CrashSlide)
        let party_list = &ctx.party;
        let listener = ctx.listener_pos;
        let clock_s = self.clock_s;
        let water_z = self.water_level_z;
        let player_guard = ctx.player_guard_active;
        let player_perfect_parry = ctx.player_perfect_parry_active;
        let player_evading = ctx.player_evading;

        let n_riders = self.riders.len();
        for idx in 0..n_riders {
            self.step_single_rider(
                idx,
                dt,
                party_centroid,
                party_list,
                listener,
                clock_s,
                water_z,
                player_guard,
                player_perfect_parry,
                player_evading,
                scene,
                walkmesh,
            );
        }

        // 5. Advance thrown-prone grounded finisher timers (`Prone` -> `GettingUp` -> cleared!)
        self.step_grounded_finisher_targets(dt, &creature_map, scene);

        // 6. Advance twin red laser bolts & resolve fair party hits + at-most-once strafe stagger
        self.step_laser_bolts(
            dt,
            party_list,
            ctx.player_guard_active,
            ctx.player_perfect_parry_active,
            walkmesh,
        );

        // 7. Step all live 3D particles & dynamic light pulses
        step_particle_vec(&mut self.sand_particles, dt);
        step_particle_vec(&mut self.water_particles, dt);
        step_particle_vec(&mut self.turf_particles, dt);
        step_particle_vec(&mut self.thruster_particles, dt);
        step_particle_vec(&mut self.spark_particles, dt);
        step_particle_vec(&mut self.fire_particles, dt);
        step_particle_vec(&mut self.smoke_particles, dt);

        self.light_pulses.retain_mut(|lp| {
            lp.age_s += dt;
            lp.age_s < lp.max_age_s
        });
    }

    // ------------------------------------------------------------------------
    // Rendering Synchronization (`render`)
    // ------------------------------------------------------------------------

    /// Synchronizes every active swoop bike, seated mercenary rider, pooled 3D twin laser bolt,
    /// telegraph muzzle glow, dynamic crash/muzzle light, and 3D `SceneEmitter` particle batch into `scene`.
    pub fn render(&mut self, scene: &mut Scene) {
        if !self.enabled {
            return;
        }

        // 1. Update parked swoop visual transforms (keep unclaimed parked bikes cleanly grounded!)
        for slot in &self.parked {
            if !slot.claimed && !slot.destroyed {
                if let Some(vi) = slot.visual_inst
                    && vi < scene.instances.len()
                {
                    scene.instances[vi].hidden = false;
                    let q = swoop_orientation_quat(slot.facing, 0.0, 0.0);
                    scene.set_instance_world_rigid(vi, slot.position, q);
                }
            }
        }

        // 2. Update active swoop bike & rider rigid transforms + telegraph muzzle charge glow orbs
        let mut glow_cursor = 0usize;
        for r in &self.riders {
            let total_roll = r.roll + r.wobble_roll;
            let total_pitch = r.pitch + r.wobble_pitch;
            let bike_rot = swoop_orientation_quat(r.yaw, total_pitch, total_roll);

            if let Some(bi) = r.bike_inst
                && bi < scene.instances.len()
            {
                let has_unsalvaged_wreck = self
                    .wreck_salvages
                    .iter()
                    .any(|w| w.bike_index == r.bike_index && !w.salvaged);
                let hide_wreck = matches!(r.phase, SwoopPhase::Wrecked { smolder_s } if smolder_s <= 0.0 && !has_unsalvaged_wreck);
                scene.instances[bi].hidden = hide_wreck;
                if !hide_wreck {
                    scene.set_instance_world_rigid(bi, r.pos, bike_rot);
                }
            }

            // Position mercenary either sprinting on foot toward their parked bike OR seated in the saddle!
            if !r.rider_resolved
                && !matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
                && let Some(ri) = r.rider_inst
                && ri < scene.instances.len()
            {
                if let SwoopPhase::SprintingToMount { rider_pos, rider_yaw, .. } = r.phase {
                    scene.set_transform(ri, rider_pos, rider_yaw - FRAC_PI_2);
                } else {
                    let saddle_world = r.pos + bike_rot * SWOOP_SADDLE_LOCAL;
                    let bike_up = bike_rot * Vec3::Z;
                    let bike_fwd = bike_rot * Vec3::NEG_Y;
                    // Offset creature origin down from pelvis saddle so boots sit beside footpegs
                    // and torso leans forward into the windscreen behind the handlebars.
                    let rider_world = saddle_world - bike_up * 0.56 + bike_fwd * 0.06;
                    // Creature model faces `+Y` at `facing = 0`, whereas bike faces `-Y` at identity:
                    // orient creature forward along `bike_fwd` with subtle forward crouch pitch + bank roll!
                    let q_rider = (Quat::from_rotation_z(r.yaw - FRAC_PI_2)
                        * Quat::from_rotation_x(-0.18 + total_pitch * 0.5)
                        * Quat::from_rotation_y(-total_roll * 0.85))
                    .normalize();
                    scene.set_instance_world_rigid(ri, rider_world, q_rider);
                }
            }

            // Telegraph muzzle/headlight charge glow orbs on twin forward cannon tips
            // (pulsing crimson during laser strafe telegraph, blazing amber-gold during parryable RamCharge!)
            let show_glow = match r.phase {
                SwoopPhase::TelegraphingStrafe { elapsed_s, telegraph_s, .. } => {
                    elapsed_s < telegraph_s + 0.22
                }
                SwoopPhase::RamCharge { impact_resolved, .. } => !impact_resolved,
                _ => false,
            };
            if show_glow {
                let is_ram = matches!(r.phase, SwoopPhase::RamCharge { .. });
                let freq = if is_ram { 46.0 } else { 34.0 };
                let pulse = 0.75 + 0.25 * (self.clock_s * freq).sin();
                for muzzle_local in [SWOOP_CANNON_LEFT_LOCAL, SWOOP_CANNON_RIGHT_LOCAL] {
                    if let Some(&g_inst) = self.telegraph_pool_insts.get(glow_cursor)
                        && g_inst < scene.instances.len()
                    {
                        let mp = r.pos + bike_rot * muzzle_local;
                        scene.instances[g_inst].hidden = false;
                        scene.instances[g_inst].scale = if is_ram {
                            1.30 + 0.55 * pulse
                        } else {
                            0.85 + 0.45 * pulse
                        };
                        scene.set_instance_world_rigid(g_inst, mp, bike_rot);
                    }
                    glow_cursor += 1;
                }
            }
        }
        for &g_inst in self.telegraph_pool_insts.iter().skip(glow_cursor) {
            if g_inst < scene.instances.len() {
                scene.instances[g_inst].hidden = true;
            }
        }

        // 3. Sync pooled 3D crimson laser bolts cleanly along each bolt's flight vector
        for (i, &b_inst) in self.bolt_pool_insts.iter().enumerate() {
            if b_inst >= scene.instances.len() {
                continue;
            }
            if let Some(bolt) = self.bolts.get(i).filter(|b| !b.hit) {
                let dir = bolt.vel.normalize_or(Vec3::Y);
                let q = Quat::from_rotation_arc(Vec3::Y, dir);
                scene.instances[b_inst].hidden = false;
                scene.set_instance_world_rigid(b_inst, bolt.pos, q);
            } else {
                scene.instances[b_inst].hidden = true;
            }
        }

        // 4. Sync dynamic muzzle-flash & fiery crash explosion point lights
        for (i, &l_idx) in self.light_pool_indices.iter().enumerate() {
            let Some(light) = scene.lights.get_mut(l_idx) else {
                continue;
            };
            if let Some(pulse) = self.light_pulses.get(i) {
                let t = (1.0 - pulse.age_s / pulse.max_age_s.max(0.01)).clamp(0.0, 1.0);
                let intensity = t * t;
                light.position = pulse.pos;
                light.colour = pulse.color * intensity * 2.4;
                light.plain = pulse.color * intensity;
                light.radius = pulse.radius * (0.65 + 0.35 * t);
                light.lights_objects = intensity > 0.02;
            } else {
                light.colour = Vec3::ZERO;
                light.plain = Vec3::ZERO;
                light.radius = 0.0;
                light.lights_objects = false;
            }
        }

        // 5. Mirror live 3D particle pools into `scene.emitters` (rendered depth-tested by `gpu.rs`!)
        sync_emitter_particles(scene, self.emitters.sand_dust, &self.sand_particles);
        sync_emitter_particles(scene, self.emitters.water_spray, &self.water_particles);
        sync_emitter_particles(scene, self.emitters.turf_dust, &self.turf_particles);
        sync_emitter_particles(scene, self.emitters.thruster, &self.thruster_particles);
        sync_emitter_particles(scene, self.emitters.sparks, &self.spark_particles);
        sync_emitter_particles(scene, self.emitters.explosion_fire, &self.fire_particles);
        sync_emitter_particles(scene, self.emitters.explosion_smoke, &self.smoke_particles);
    }

    // ------------------------------------------------------------------------
    // Combat Reactivity Entry Points (`on_creature_damaged`, `on_force_push`, `on_creature_stunned`)
    // ------------------------------------------------------------------------

    /// Called whenever a blaster bolt, lightsaber strike, grenade, or Force power damages a creature.
    ///
    /// - Plays metallic impact sparks + hit SFX + damped roll/pitch wobble.
    /// - Destroying the bike (`bike_hp <= 0`) OR killing the rider (`new_hp <= 0`) triggers a
    ///   dramatic fiery crash-slide explosion and emits `CreatureKilled` on valid walkmesh ground.
    /// - Heavy hits pushing the rider below `DISMOUNT_HP_FRACTION` cleanly knock them off onto the
    ///   nearest valid walkmesh point (`CreatureDismounted`) while the riderless bike crashes!
    #[allow(clippy::too_many_arguments)]
    pub fn on_creature_damaged(
        &mut self,
        sim_id: u32,
        damage: i32,
        hit_from: Vec3,
        new_hp: i32,
        max_hp: i32,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) -> SwoopHitResponse {
        let Some(idx) = self.riders.iter().position(|r| {
            r.rider_sim_id == Some(sim_id)
                && !r.rider_resolved
                && !matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
        }) else {
            return SwoopHitResponse::NotMounted;
        };

        // If the mercenary hasn't reached their parked speeder yet, never damage the parked bike!
        if matches!(self.riders[idx].phase, SwoopPhase::SprintingToMount { .. }) {
            if new_hp <= 0 {
                self.abort_sprint_mount(idx, sim_id, true, 0.0, scene);
            }
            return SwoopHitResponse::NotMounted;
        }

        let hit_pos = self.riders[idx].pos;
        let hit_dir = (hit_pos - hit_from).normalize_or(Vec3::X);
        let right_vec = Vec3::new(self.riders[idx].yaw.sin(), -self.riders[idx].yaw.cos(), 0.0);
        let side_sign = hit_dir.dot(right_vec).signum();

        // Impact sparks + metallic crunch SFX + dynamic wobble impulse!
        self.spawn_impact_sparks(hit_pos + Vec3::Z * 0.45, hit_dir, 14);
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_HIT.to_string(),
            at: hit_pos.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: 0.94 + self.next_rand01() * 0.20,
        });
        self.push_light_pulse(hit_pos + Vec3::Z * 0.4, Vec3::new(1.0, 0.55, 0.18), 5.5, 0.18);

        let eff_dmg = damage.max(1);
        let r = &mut self.riders[idx];
        r.rider_max_hp = max_hp.max(1);
        r.bike_hp = (r.bike_hp - eff_dmg).max(0);
        r.wobble_roll_vel += side_sign * (4.2 + (eff_dmg as f32 * 0.14).min(3.5));
        r.wobble_pitch_vel += 2.2;

        // 1. Fatal rider hit -> crash-slide detonation + quest-safe CreatureKilled!
        if new_hp <= 0 {
            self.trigger_rider_crash(idx, sim_id, true, scene, walkmesh);
            return SwoopHitResponse::CrashDestroyed;
        }

        // 2. Swoop hull destroyed while rider still lives -> fiery bike explosion + rider thrown PRONE
        //    onto valid walkmesh ground, opening the timed `[Y] FINISHER!` execution window!
        if r.bike_hp <= 0 {
            let _ = self.explode_bike_and_throw_rider_prone(
                idx,
                sim_id,
                hit_dir * 3.6,
                None,
                scene,
                walkmesh,
            );
            return SwoopHitResponse::CrashDestroyed;
        }

        // 3. Rider crossed dismount HP threshold on a heavy hit -> clean dismount onto walkmesh!
        let hp_frac = (new_hp as f32) / (max_hp.max(1) as f32);
        if hp_frac <= DISMOUNT_HP_FRACTION && eff_dmg >= DISMOUNT_HEAVY_HIT_MIN {
            self.dismount_rider(idx, sim_id, hit_dir * 4.0, 1.5, true, scene, walkmesh);
            return SwoopHitResponse::Dismounted;
        }

        SwoopHitResponse::Wobbled
    }

    /// Called whenever the player (or companion) casts Force Push, Force Whirlwind, or Force Wave.
    ///
    /// Pass `cone_cos = -1.0` for 360 deg Force Wave or `cone_cos = 0.35..0.55` for directional Force Push.
    /// Cleanly knocks every mounted mercenary inside the blast off their swoop onto the nearest
    /// valid walkmesh point, sends their unmanned swoop spinning into a fiery crash-slide, and
    /// returns all dismounted `sim_id`s.
    #[allow(clippy::too_many_arguments)]
    pub fn on_force_push(
        &mut self,
        origin: Vec3,
        forward: Vec3,
        radius: f32,
        cone_cos: f32,
        force_strength: f32,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) -> Vec<u32> {
        let mut knocked = Vec::new();
        if !self.enabled || radius <= 0.1 {
            return knocked;
        }
        let fwd_xy = forward.truncate().normalize_or(Vec2::Y);

        let mut victims: Vec<(usize, u32, Vec3)> = Vec::new();
        for (idx, r) in self.riders.iter().enumerate() {
            let Some(sid) = r.rider_sim_id else { continue };
            if r.rider_resolved
                || matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
            {
                continue;
            }
            let check_pos = match r.phase {
                SwoopPhase::SprintingToMount { rider_pos, .. } => rider_pos,
                _ => r.pos,
            };
            let delta_xy = (check_pos - origin).truncate();
            let dist = delta_xy.length();
            if dist > radius {
                continue;
            }
            let dir_xy = if dist > 1e-4 { delta_xy / dist } else { fwd_xy };
            if cone_cos > -0.99 && dir_xy.dot(fwd_xy) < cone_cos {
                continue;
            }
            let push_vec = Vec3::new(dir_xy.x, dir_xy.y, 0.0) * force_strength.clamp(3.0, 9.5);
            victims.push((idx, sid, push_vec));
        }

        for (idx, sid, push_vec) in victims {
            let sfx_pos = match self.riders[idx].phase {
                SwoopPhase::SprintingToMount { rider_pos, .. } => rider_pos,
                _ => self.riders[idx].pos,
            };
            sound_calls::push(Call::OneShot {
                sound: SFX_SWOOP_FORCE_PUSH.to_string(),
                at: sfx_pos.to_array(),
                group: SWOOP_SFX_GROUP,
                pitch: 1.0,
            });
            if matches!(self.riders[idx].phase, SwoopPhase::SprintingToMount { .. }) {
                self.abort_sprint_mount(idx, sid, false, 2.2, scene);
            } else {
                self.dismount_rider(idx, sid, push_vec, 2.2, true, scene, walkmesh);
            }
            knocked.push(sid);
        }
        knocked
    }

    /// Cleanly dismounts a mounted mercenary hit by Force Stun / Whirlwind / Insanity / Knockdown.
    pub fn on_creature_stunned(
        &mut self,
        sim_id: u32,
        stun_duration_s: f32,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) -> bool {
        let Some(idx) = self.riders.iter().position(|r| {
            r.rider_sim_id == Some(sim_id)
                && !r.rider_resolved
                && !matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
        }) else {
            return false;
        };
        if matches!(self.riders[idx].phase, SwoopPhase::SprintingToMount { .. }) {
            self.abort_sprint_mount(idx, sim_id, false, stun_duration_s.max(1.2), scene);
        } else {
            self.dismount_rider(idx, sim_id, Vec3::ZERO, stun_duration_s.max(1.2), true, scene, walkmesh);
        }
        true
    }

    // ------------------------------------------------------------------------
    // Parryable Ram Passes, Bike Explosion Throw & Timed `[Y] FINISHER!` API
    // ------------------------------------------------------------------------

    /// Explicitly initiates a telegraphed parryable ram pass for mounted bike `bike_index` toward `target_pos`.
    /// Also triggered organically during `StrafeOrbit` once `ram_cooldown_s` elapses.
    pub fn trigger_ram_pass(
        &mut self,
        bike_index: usize,
        target_sim_id: u32,
        target_pos: Vec3,
    ) -> bool {
        let Some(idx) = self.riders.iter().position(|r| {
            r.bike_index == bike_index
                && !r.rider_resolved
                && matches!(
                    r.phase,
                    SwoopPhase::StrafeOrbit
                        | SwoopPhase::TurnaroundLoop { .. }
                        | SwoopPhase::TelegraphingStrafe { .. }
                        | SwoopPhase::Launching { .. }
                )
        }) else {
            return false;
        };
        self.begin_ram_charge(idx, target_sim_id, target_pos);
        true
    }

    /// Returns every active incoming swoop ram telegraph sorted by soonest impact so the HUD
    /// can flash `PARRY [LT]!` cleanly ~`0.45 s` before collision.
    pub fn active_ram_telegraphs(&self) -> Vec<SwoopRamTelegraph> {
        let mut out = Vec::new();
        for r in &self.riders {
            if r.rider_resolved {
                continue;
            }
            let Some(rider_sim_id) = r.rider_sim_id else {
                continue;
            };
            if let SwoopPhase::RamCharge {
                elapsed_s,
                telegraph_s,
                charge_dir,
                target_pos,
                impact_resolved,
                ..
            } = r.phase
            {
                if impact_resolved {
                    continue;
                }
                let dist_xy = (target_pos.truncate() - r.pos.truncate()).length();
                let rem_telegraph = (telegraph_s - elapsed_s).max(0.0);
                let travel_time =
                    (dist_xy - SWOOP_RAM_HIT_RADIUS_M).max(0.0) / SWOOP_RAM_CHARGE_SPEED_MPS;
                let time_to_impact_s = rem_telegraph + travel_time;
                // Early visual/audio warning while thrusters spool up; `parry_window_open` is strictly
                // monotonic (`time_to_impact_s <= SWOOP_RAM_TELEGRAPH_S + 0.05`) so long-range rams NEVER flicker!
                let is_spooling = elapsed_s < telegraph_s;
                let parry_window_open = time_to_impact_s <= SWOOP_RAM_TELEGRAPH_S + 0.05;
                out.push(SwoopRamTelegraph {
                    bike_index: r.bike_index,
                    rider_sim_id,
                    bike_pos: r.pos,
                    time_to_impact_s,
                    ram_dir: Vec3::new(charge_dir.x, charge_dir.y, 0.0),
                    is_spooling,
                    parry_window_open,
                });
            }
        }
        out.sort_by(|a, b| a.time_to_impact_s.total_cmp(&b.time_to_impact_s));
        out
    }

    /// Resolves a player Parry / Guard deflection against a charging swoop ram!
    ///
    /// - **Standard Parry (`is_perfect_parry == false`):** Deflects the ram cleanly, kicks the
    ///   swoop off-line with bright clash sparks and reduced hull chip damage (`STANDARD_PARRY_BIKE_DAMAGE`).
    ///   If the bike was already battered down to `<= 0` hull HP, it still explodes and throws the rider prone!
    /// - **Perfect Parry (`is_perfect_parry == true`):** Massive saber-vs-durasteel spark burst,
    ///   `95 ms` hitstop impulse, `0.24 s` focus slow-mo, heavy camera shake, verified retail
    ///   `cb_ls_clash1` + `bf_large_metal` + `mgs_bike_dmg` SFX, and **`PERFECT_PARRY_BIKE_DAMAGE`**
    ///   (instantly blowing up the speeder and throwing the mercenary prone onto valid walkmesh for `[Y] FINISHER!`!).
    pub fn on_ram_parry(
        &mut self,
        bike_index: usize,
        is_perfect_parry: bool,
        exile_pos: Vec3,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) -> Option<SwoopRamParryOutcome> {
        let idx = self.riders.iter().position(|r| {
            r.bike_index == bike_index
                && !r.rider_resolved
                && matches!(r.phase, SwoopPhase::RamCharge { impact_resolved: false, .. })
        })?;

        let (rider_sim_id, bike_pos, charge_dir, elapsed_s, telegraph_s) = {
            let r = &self.riders[idx];
            let sid = r.rider_sim_id?;
            let SwoopPhase::RamCharge {
                elapsed_s,
                telegraph_s,
                charge_dir,
                ..
            } = r.phase
            else {
                return None;
            };
            (sid, r.pos, charge_dir, elapsed_s, telegraph_s)
        };

        // Accept strictly whenever `parry_window_open` is true OR bike is already within close parry distance!
        let dist_xy = (exile_pos.truncate() - bike_pos.truncate()).length();
        let rem_tele = (telegraph_s - elapsed_s).max(0.0);
        let tti = rem_tele + (dist_xy - SWOOP_RAM_HIT_RADIUS_M).max(0.0) / SWOOP_RAM_CHARGE_SPEED_MPS;
        let parry_open = tti <= SWOOP_RAM_TELEGRAPH_S + 0.05;
        if !parry_open && (dist_xy > 10.0 || tti > SWOOP_RAM_TELEGRAPH_S + 0.25) {
            return None;
        }

        let clash_pos = exile_pos.lerp(bike_pos, 0.45) + Vec3::Z * 0.95;
        let away_dir = (bike_pos - exile_pos).normalize_or(Vec3::new(charge_dir.x, charge_dir.y, 0.0));
        let bike_damage = if is_perfect_parry {
            PERFECT_PARRY_BIKE_DAMAGE
        } else {
            STANDARD_PARRY_BIKE_DAMAGE
        };

        // Mark ram impact resolved so it cannot double-trigger on the Exile
        let ram_tid = self.riders[idx].ram_threat_id.take().unwrap_or_else(|| self.stagger_queue.next_threat_id());
        let ram_target_id = if let SwoopPhase::RamCharge {
            impact_resolved,
            target_sim_id,
            ..
        } = &mut self.riders[idx].phase
        {
            *impact_resolved = true;
            *target_sim_id
        } else {
            0
        };

        // Emit parry stagger resolution:
        // - Perfect Parry NEGATES stagger against party AND REVERSES stagger onto the swoop rider!
        // - Standard Parry NEGATES stagger against party cleanly.
        let parry_dc = swoop_shockwave_dc(&self.active_module, false);
        let parry_lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
        let (parry_phase, parry_target) = if is_perfect_parry {
            (TelosStaggerThreatPhase::ReversedOnPerfectParry, rider_sim_id)
        } else {
            (TelosStaggerThreatPhase::NegatedByParry, ram_target_id)
        };
        self.stagger_queue.push(TelosStaggerThreat::new(
            ram_tid,
            TelosStaggerThreatKind::SwoopRamShockwave,
            parry_phase,
            rider_sim_id,
            parry_target,
            bike_pos,
            clash_pos,
            parry_dc,
            parry_lvl,
            2,
            0.0,
        ));

        // Massive saber-vs-durasteel deflection sparks, light flash & verified retail clash SFX!
        self.spawn_impact_sparks(clash_pos, away_dir, if is_perfect_parry { 36 } else { 18 });
        self.push_light_pulse(
            clash_pos,
            if is_perfect_parry {
                Vec3::new(0.45, 0.92, 1.0)
            } else {
                Vec3::new(1.0, 0.78, 0.30)
            },
            if is_perfect_parry { 11.5 } else { 6.5 },
            if is_perfect_parry { 0.38 } else { 0.20 },
        );
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_PARRY_CLASH.to_string(),
            at: clash_pos.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: if is_perfect_parry { 1.08 } else { 0.96 },
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_HIT.to_string(),
            at: bike_pos.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: if is_perfect_parry { 0.88 } else { 1.04 },
        });
        if is_perfect_parry {
            sound_calls::push(Call::OneShot {
                sound: SFX_SWOOP_PARRY_CRUNCH.to_string(),
                at: clash_pos.to_array(),
                group: SWOOP_SFX_GROUP,
                pitch: 0.95,
            });
        }

        self.riders[idx].bike_hp = (self.riders[idx].bike_hp - bike_damage).max(0);
        let bike_destroyed = self.riders[idx].bike_hp <= 0;

        if bike_destroyed {
            // Speeder blows up immediately & throws the mercenary prone onto valid walkmesh near the Exile!
            let throw_dir = Vec3::new(charge_dir.x, charge_dir.y, 0.0).normalize_or(away_dir);
            let land_pos = self.explode_bike_and_throw_rider_prone(
                idx,
                rider_sim_id,
                throw_dir * 3.4,
                Some(exile_pos),
                scene,
                walkmesh,
            );
            Some(SwoopRamParryOutcome {
                bike_index,
                rider_sim_id,
                is_perfect_parry,
                bike_damage,
                bike_destroyed: true,
                clash_pos,
                hitstop_ms: if is_perfect_parry { 95 } else { 60 },
                camera_shake: if is_perfect_parry { 0.92 } else { 0.62 },
                slowmo_s: if is_perfect_parry { 0.24 } else { 0.0 },
                thrown_rider_pos: Some(land_pos),
            })
        } else {
            // Standard Parry / Block: kick swoop off-line with heavy wobble & re-project spline_s cleanly!
            let deflect_sign = if self.next_rand01() < 0.5 { 1.0 } else { -1.0 };
            let corridor = self.riders[idx].corridor;
            let resume_s = self.corridors[&corridor].nearest_distance_to(bike_pos.truncate());
            let r = &mut self.riders[idx];
            r.spline_s = resume_s;
            r.yaw += deflect_sign * 0.58;
            r.wobble_roll_vel += deflect_sign * 7.5;
            r.wobble_pitch_vel += 3.2;
            r.ram_cooldown_s = SWOOP_RAM_COOLDOWN_S;
            r.fire_cooldown_s = 1.65;
            r.phase = SwoopPhase::StrafeOrbit;

            Some(SwoopRamParryOutcome {
                bike_index,
                rider_sim_id,
                is_perfect_parry: false,
                bike_damage,
                bike_destroyed: false,
                clash_pos,
                hitstop_ms: 45,
                camera_shake: 0.42,
                slowmo_s: 0.0,
                thrown_rider_pos: None,
            })
        }
    }

    /// Returns the active `[Y] FINISHER!` prompt for the closest thrown-prone mercenary.
    ///
    /// **Strict Cutoff Rule:** THE INSTANT `prone_remaining_s` hits `0.0` and the rider transitions
    /// to `GroundedRiderState::GettingUp`, this method IMMEDIATELY returns `None`!
    pub fn active_finisher_prompt(&self, exile_pos: Vec3) -> Option<SwoopFinisherPrompt> {
        self.grounded_targets
            .iter()
            .filter(|t| t.state == GroundedRiderState::Prone && t.prone_remaining_s > 0.0)
            .filter_map(|t| {
                let dist = (t.pos.truncate() - exile_pos.truncate()).length();
                if dist > SWOOP_FINISHER_PROMPT_VISIBLE_RANGE_M {
                    return None;
                }
                let in_range = dist <= SWOOP_FINISHER_LUNGE_RANGE_M;
                let requires_lunge = dist > SWOOP_FINISHER_RANGE_M && in_range;
                let remaining_frac =
                    (t.prone_remaining_s / t.prone_total_s.max(0.01)).clamp(0.0, 1.0);
                Some(SwoopFinisherPrompt {
                    sim_id: t.sim_id,
                    creature_inst: t.creature_inst,
                    world_anchor: t.pos + Vec3::Z * 1.15,
                    rider_pos: t.pos,
                    distance_m: dist,
                    in_range,
                    requires_lunge,
                    remaining_s: t.prone_remaining_s,
                    remaining_frac,
                    label: SWOOP_FINISHER_PROMPT_LABEL,
                })
            })
            .min_by(|a, b| a.distance_m.total_cmp(&b.distance_m))
    }

    /// Attempts to execute a downed swoop mercenary when the Exile presses `[Y]` (Heavy / Finisher).
    ///
    /// Succeeds ONLY while a thrown mercenary is strictly in `GroundedRiderState::Prone`
    /// (`prone_remaining_s > 0.0`) and within `SWOOP_FINISHER_LUNGE_RANGE_M` (`4.5 m`).
    /// Plays lethal execution sparks, flash light, and verified retail `cb_ls_hithard1` + `cb_ls_clash1`
    /// SFX, sets the target's death pose, and emits `SwoopSimSyncEvent::CreatureExecuted`!
    pub fn try_execute_ground_finisher(
        &mut self,
        exile_pos: Vec3,
        scene: &mut Scene,
    ) -> Option<SwoopFinisherExecution> {
        let best_idx = self
            .grounded_targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.state == GroundedRiderState::Prone && t.prone_remaining_s > 0.0)
            .filter_map(|(i, t)| {
                let d = (t.pos.truncate() - exile_pos.truncate()).length();
                (d <= SWOOP_FINISHER_LUNGE_RANGE_M).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)?;

        let target = self.grounded_targets.remove(best_idx);
        self.killed_sim_ids.insert(target.sim_id);

        let to_exile_xy = (exile_pos.truncate() - target.pos.truncate()).normalize_or(Vec2::Y);
        let exile_lunge_xy = target.pos.truncate() + to_exile_xy * 1.05;
        let exile_lunge_pos = Vec3::new(exile_lunge_xy.x, exile_lunge_xy.y, target.pos.z);
        let to_target = target.pos.truncate() - exile_lunge_xy;
        let exile_facing = to_target.y.atan2(to_target.x);

        // Visceral lethal coup-de-grace saber flash, spark shower & verified retail impact SFX!
        let impact_pt = target.pos + Vec3::Z * 0.45;
        self.spawn_impact_sparks(impact_pt, Vec3::Z, 28);
        self.push_light_pulse(impact_pt + Vec3::Z * 0.35, Vec3::new(1.0, 0.35, 0.16), 9.0, 0.34);
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_FINISHER_EXEC.to_string(),
            at: impact_pt.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: 0.96,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_PARRY_CLASH.to_string(),
            at: impact_pt.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: 1.12,
        });

        if target.creature_inst < scene.instances.len() {
            scene.set_external_control(target.creature_inst, false);
            let _ = scene.set_animation(target.creature_inst, &["dead", "dead1"]);
        }

        self.sim_events.push(SwoopSimSyncEvent::CreatureExecuted {
            sim_id: target.sim_id,
            creature_inst: target.creature_inst,
            pos: target.pos,
        });

        Some(SwoopFinisherExecution {
            sim_id: target.sim_id,
            creature_inst: target.creature_inst,
            target_pos: target.pos,
            exile_lunge_pos,
            exile_facing,
            hitstop_ms: 110,
            camera_shake: 0.85,
            slowmo_s: 0.18,
        })
    }

    /// Read-only view of all currently tracked thrown-prone / getting-up finisher targets.
    pub fn grounded_finisher_targets(&self) -> &[GroundedFinisherTarget] {
        &self.grounded_targets
    }

    /// Drains any ram parry outcomes automatically resolved inside `update(...)` via `SwoopUpdateContext` flags.
    pub fn drain_ram_parry_outcomes(&mut self) -> Vec<SwoopRamParryOutcome> {
        std::mem::take(&mut self.ram_parry_outcomes)
    }

    // ------------------------------------------------------------------------
    // Outbound Queue Drains & Read-Only Inspection Helpers
    // ------------------------------------------------------------------------

    /// Drains live repulsor water wake impacts for `telos_surface::push_swoop_wake(...)`.
    pub fn drain_water_ripples(&mut self) -> Vec<SwoopWaterWake> {
        std::mem::take(&mut self.water_wakes)
    }

    /// Drains fair resolved laser bolt hits against party members.
    pub fn drain_party_hits(&mut self) -> Vec<SwoopPartyHit> {
        std::mem::take(&mut self.party_hits)
    }

    /// Drains authoritative sim sync events (`CreaturePositionSync`, `CreatureDismounted`, `CreatureKilled`).
    pub fn drain_sim_events(&mut self) -> Vec<SwoopSimSyncEvent> {
        std::mem::take(&mut self.sim_events)
    }

    /// Drains all outbound [`TelosStaggerThreat`] events emitted by swoop ram/strafe shockwaves,
    /// perfect-parry reversals, dodges, and anti-stunlock suppressions.
    pub fn drain_stagger_threats(&mut self) -> Vec<TelosStaggerThreat> {
        self.stagger_queue.drain()
    }

    /// Returns live snapshots of every active swoop ram/strafe stagger telegraph for HUD/VFX warning rings.
    pub fn active_stagger_telegraphs(&self) -> Vec<TelosStaggerThreat> {
        let mut out = Vec::new();
        let dc_ram = swoop_shockwave_dc(&self.active_module, false);
        let dc_strafe = swoop_shockwave_dc(&self.active_module, true);
        let lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
        for r in &self.riders {
            let Some(rider_id) = r.rider_sim_id else {
                continue;
            };
            if r.rider_resolved {
                continue;
            }
            match r.phase {
                SwoopPhase::RamCharge {
                    elapsed_s,
                    telegraph_s,
                    target_sim_id,
                    target_pos,
                    impact_resolved: false,
                    ..
                } => {
                    let Some(tid) = r.ram_threat_id else {
                        continue;
                    };
                    let dist_xy = (target_pos.truncate() - r.pos.truncate()).length();
                    let rem_tele = (telegraph_s - elapsed_s).max(0.0);
                    let tti = rem_tele
                        + (dist_xy - SWOOP_RAM_HIT_RADIUS_M).max(0.0) / SWOOP_RAM_CHARGE_SPEED_MPS;
                    out.push(TelosStaggerThreat::new(
                        tid,
                        TelosStaggerThreatKind::SwoopRamShockwave,
                        TelosStaggerThreatPhase::Telegraphing,
                        rider_id,
                        target_sim_id,
                        r.pos,
                        target_pos,
                        dc_ram,
                        lvl,
                        2,
                        tti,
                    ));
                }
                SwoopPhase::TelegraphingStrafe {
                    elapsed_s,
                    telegraph_s,
                    target_sim_id,
                    target_pos,
                    ..
                } if elapsed_s < telegraph_s => {
                    let Some(tid) = r.strafe_threat_id else {
                        continue;
                    };
                    out.push(make_swoop_strafe_threat(
                        tid,
                        TelosStaggerThreatPhase::Telegraphing,
                        rider_id,
                        target_sim_id,
                        r.pos,
                        target_pos,
                        dc_strafe,
                        lvl,
                        (telegraph_s - elapsed_s).max(0.0),
                    ));
                }
                _ => {}
            }
        }
        out
    }

    /// Cross-controller anti-stunlock bridge: arms or extends `target_sim_id`'s anti-stunlock
    /// immunity cooldown (`>= 3.5 s`) strictly when `target_sim_id` **fails** a stagger save
    /// (from this controller, `TelosMercTacticsController`, or `RedeemedPlaytest`). Resisted hits
    /// must NOT call this method.
    pub fn record_target_stagger_cooldown(&mut self, target_sim_id: u32, cooldown_s: f32) {
        self.stagger_queue
            .record_target_stagger_cooldown(target_sim_id, cooldown_s);
    }

    /// Evaluates a deterministic d20 save for `threat` (honoring higher-of-`Reflex`/`Fortitude`,
    /// preferring `Reflex` on ties) and arms `target_sim_id`'s `>= 3.5 s` anti-stunlock cooldown
    /// strictly if the save fails (resisted hits leave cooldown unarmed).
    pub fn resolve_stagger_save_and_record_cooldown(
        &mut self,
        threat: &TelosStaggerThreat,
        fort_bonus: i32,
        reflex_bonus: i32,
        will_bonus: i32,
        d20_roll: u8,
        defender_immune: bool,
    ) -> (tsl_rules::Save, bool) {
        self.stagger_queue.resolve_save_and_record_cooldown(
            threat,
            fort_bonus,
            reflex_bonus,
            will_bonus,
            d20_roll,
            defender_immune,
        )
    }

    /// Returns `true` while `target_sim_id` is protected by the swoop `>= 3.5 s` anti-stunlock grace window.
    #[inline]
    pub fn is_target_on_stagger_cooldown(&self, target_sim_id: u32) -> bool {
        self.stagger_queue.is_target_on_stagger_cooldown(target_sim_id)
    }

    /// Returns remaining swoop anti-stunlock immunity time (seconds) for `target_sim_id`.
    #[inline]
    pub fn target_stagger_cooldown_remaining_s(&self, target_sim_id: u32) -> f32 {
        self.stagger_queue.target_cooldown_remaining_s(target_sim_id)
    }

    /// Read-only view of active laser bolts (useful for HUD/overlay or unit tests).
    pub fn active_laser_bolts(&self) -> &[SwoopLaserBolt] {
        &self.bolts
    }

    /// Returns `(pos, hover_altitude_above_surface, roll_rad, surface_plume)` for a mounted rider.
    pub fn rider_telemetry(&self, sim_id: u32) -> Option<(Vec3, f32, f32, SurfacePlumeKind)> {
        self.riders.iter().find(|r| r.rider_sim_id == Some(sim_id)).map(|r| {
            (r.pos, r.pos.z - r.last_surface_z, r.roll, r.last_surface_plume)
        })
    }

    /// Returns `(bike_hp, bike_max_hp)` structural hull integrity for a mounted rider's swoop.
    pub fn rider_bike_hp(&self, sim_id: u32) -> Option<(i32, i32)> {
        self.riders
            .iter()
            .find(|r| r.rider_sim_id == Some(sim_id))
            .map(|r| (r.bike_hp, r.bike_max_hp))
    }

    /// Returns `true` if any active swoop is currently in `CrashSlide` or `Wrecked` explosion state.
    pub fn has_crashed_swoop(&self) -> bool {
        self.riders.iter().any(|r| {
            r.bike_inst.is_some()
                && matches!(r.phase, SwoopPhase::CrashSlide { .. } | SwoopPhase::Wrecked { .. })
        })
    }

    /// Returns total live VFX particle counts `(sand, water, sparks, fire, smoke)`.
    pub fn particle_counts(&self) -> (usize, usize, usize, usize, usize) {
        (
            self.sand_particles.len(),
            self.water_particles.len(),
            self.spark_particles.len(),
            self.fire_particles.len(),
            self.smoke_particles.len(),
        )
    }

    // ------------------------------------------------------------------------
    // Internal Step, Dismount, Crash Explosion & VFX Implementations
    // ------------------------------------------------------------------------

    fn try_auto_mount_nearest_camp_mercs(
        &mut self,
        ctx: &SwoopUpdateContext,
        party_pos: Vec3,
        scene: &mut Scene,
    ) {
        let slots = self.available_parked_swoops();
        for slot in slots {
            if self.active_mounted_count() >= MAX_ACTIVE_SWOOPS {
                break;
            }
            // Only mount camp bikes within active encounter range of the party (`<= 58 m`)
            if (slot.position - party_pos).truncate().length() > 58.0 {
                continue;
            }
            let best_merc = ctx
                .creatures
                .iter()
                .filter(|c| {
                    c.hostile
                        && c.current_hp > 0
                        && !c.stunned
                        && is_swoop_eligible_mercenary(&c.tag, &c.template)
                        && !self.is_creature_mounted(c.sim_id)
                        && !self.killed_sim_ids.contains(&c.sim_id)
                        && self.dismount_cooldowns.get(&c.sim_id).copied().unwrap_or(0.0) <= 0.0
                        // Prefer unengaged mercs (> 4.5 m from party) near the parked bike!
                        && (c.position - party_pos).truncate().length() > 4.5
                        && (c.position - slot.position).truncate().length() <= MOUNT_CLAIM_RADIUS_M
                })
                .min_by(|a, b| {
                    (a.position - slot.position)
                        .length_squared()
                        .total_cmp(&(b.position - slot.position).length_squared())
                });

            if let Some(m) = best_merc {
                self.try_request_mount(m.sim_id, m.scene_inst, slot.bike_index, m.position, scene);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_single_rider(
        &mut self,
        idx: usize,
        dt: f32,
        party_centroid: Option<Vec3>,
        party: &[SwoopPartyMemberSnap],
        listener_pos: Vec3,
        clock_s: f32,
        water_z: f32,
        player_guard: bool,
        player_perfect_parry: bool,
        player_evading: bool,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        // Tick damped hit-wobble harmonic spring (`omega = 13 rad/s, zeta = 0.35`)
        {
            let r = &mut self.riders[idx];
            let k = 169.0f32;
            let c = 9.2f32;
            let acc_r = -k * r.wobble_roll - c * r.wobble_roll_vel;
            r.wobble_roll_vel += acc_r * dt;
            r.wobble_roll = (r.wobble_roll + r.wobble_roll_vel * dt).clamp(-0.55, 0.55);

            let acc_p = -k * r.wobble_pitch - c * r.wobble_pitch_vel;
            r.wobble_pitch_vel += acc_p * dt;
            r.wobble_pitch = (r.wobble_pitch + r.wobble_pitch_vel * dt).clamp(-0.35, 0.35);
            r.bob_phase += dt * 4.4;
        }

        // Branch by current phase
        let phase_clone = self.riders[idx].phase.clone();
        match phase_clone {
            SwoopPhase::SprintingToMount {
                mut rider_pos,
                mut rider_yaw,
                bike_pos,
                bike_yaw,
                target_s,
                mut elapsed_s,
                max_sprint_s,
            } => {
                elapsed_s += dt;
                let to_bike = bike_pos.truncate() - rider_pos.truncate();
                let dist = to_bike.length();
                if dist > 0.05 {
                    let dir = to_bike / dist;
                    let step = (SWOOP_MOUNT_SPRINT_SPEED_MPS * dt).min(dist);
                    rider_pos.x += dir.x * step;
                    rider_pos.y += dir.y * step;
                    let (gz, _) = sample_ground_surface(rider_pos.x, rider_pos.y, rider_pos.z, water_z, walkmesh);
                    rider_pos.z = gz;
                    rider_yaw = dir.y.atan2(dir.x);
                }

                // Keep parked Old Republic speeder completely stationary on its landing skids until arrival!
                self.riders[idx].pos = bike_pos;
                self.riders[idx].yaw = bike_yaw;
                self.riders[idx].vel = Vec3::ZERO;
                self.riders[idx].speed_mps = 0.0;

                if let Some(ri) = self.riders[idx].rider_inst
                    && ri < scene.instances.len()
                {
                    scene.set_transform(ri, rider_pos, rider_yaw - FRAC_PI_2);
                }
                if let Some(sim_id) = self.riders[idx].rider_sim_id {
                    self.sim_events.push(SwoopSimSyncEvent::CreaturePositionSync {
                        sim_id,
                        pos: rider_pos,
                        facing: rider_yaw,
                    });
                }

                if dist <= 1.65 || elapsed_s >= max_sprint_s {
                    // Arrived at parked speeder -> swing onto saddle, fire up repulsors & launch!
                    let (surf_z, surf_mat) =
                        sample_ground_surface(bike_pos.x, bike_pos.y, bike_pos.z, water_z, walkmesh);
                    let kind = classify_surface_plume(Vec3::new(bike_pos.x, bike_pos.y, surf_z), surf_mat, water_z);
                    self.spawn_surface_plume_burst(
                        Vec3::new(bike_pos.x, bike_pos.y, surf_z + 0.14),
                        Vec3::Z * 2.5,
                        kind,
                        8,
                    );
                    sound_calls::push(Call::OneShot {
                        sound: SFX_SWOOP_ENGINE_LOOP.to_string(),
                        at: bike_pos.to_array(),
                        group: SWOOP_SFX_GROUP,
                        pitch: 1.14,
                    });
                    let r = &mut self.riders[idx];
                    r.pos = bike_pos + Vec3::Z * 0.20;
                    r.speed_mps = 2.5;
                    r.phase = SwoopPhase::Launching {
                        elapsed_s: 0.0,
                        duration_s: 1.05,
                        start_pos: bike_pos + Vec3::Z * 0.20,
                        start_yaw: bike_yaw,
                        target_s,
                    };
                } else {
                    self.riders[idx].phase = SwoopPhase::SprintingToMount {
                        rider_pos,
                        rider_yaw,
                        bike_pos,
                        bike_yaw,
                        target_s,
                        elapsed_s,
                        max_sprint_s,
                    };
                }
            }

            SwoopPhase::Launching {
                mut elapsed_s,
                duration_s,
                start_pos,
                start_yaw,
                target_s,
            } => {
                elapsed_s += dt;
                let u = (elapsed_s / duration_s.max(0.1)).clamp(0.0, 1.0);
                let ease = u * u * (3.0 - 2.0 * u);

                let corridor = self.riders[idx].corridor;
                let dir = self.riders[idx].spline_dir;
                let sample = self.corridors[&corridor].sample_at_distance(target_s + dir * 6.0 * ease);
                let (surf_z, surf_mat) = sample_ground_surface(
                    start_pos.x + (sample.pos.x - start_pos.x) * ease,
                    start_pos.y + (sample.pos.y - start_pos.y) * ease,
                    sample.pos.z,
                    water_z,
                    walkmesh,
                );
                let next_xy = start_pos.truncate().lerp(sample.pos.truncate(), ease);
                let next_z = start_pos.z + (surf_z + SWOOP_HOVER_HEIGHT_M - start_pos.z) * ease;
                let next_pos = Vec3::new(next_xy.x, next_xy.y, next_z);
                let target_tan = sample.tangent * dir;
                let target_yaw = target_tan.y.atan2(target_tan.x);
                let next_yaw = lerp_angle(start_yaw, target_yaw, ease);

                let prev_pos = self.riders[idx].pos;
                let vel = (next_pos - prev_pos) / dt.max(1e-4);
                let r = &mut self.riders[idx];
                r.pos = next_pos;
                r.vel = vel;
                r.yaw = next_yaw;
                r.speed_mps = vel.truncate().length().max(4.0);
                r.pitch = 0.10 * (1.0 - ease); // subtle nose-up liftoff flair
                r.roll = lerp_f32(r.roll, compute_bank_roll_rad(r.speed_mps, sample.curvature_xy * dir), dt * 4.5);
                r.spline_s = target_s + dir * 6.0 * ease;
                r.last_surface_plume = classify_surface_plume(Vec3::new(next_pos.x, next_pos.y, surf_z), surf_mat, water_z);
                r.last_surface_z = surf_z;

                if u >= 1.0 {
                    r.phase = SwoopPhase::StrafeOrbit;
                } else {
                    r.phase = SwoopPhase::Launching {
                        elapsed_s,
                        duration_s,
                        start_pos,
                        start_yaw,
                        target_s,
                    };
                }

                self.emit_flight_plumes_and_audio(idx, dt, surf_z, listener_pos, clock_s);
                self.emit_rider_position_sync(idx);
            }

            SwoopPhase::StrafeOrbit
            | SwoopPhase::TurnaroundLoop { .. }
            | SwoopPhase::TelegraphingStrafe { .. } => {
                self.step_airborne_strafe(idx, dt, party_centroid, party, listener_pos, clock_s, water_z, walkmesh);
            }

            SwoopPhase::RamCharge { .. } => {
                self.step_ram_charge(
                    idx,
                    dt,
                    party,
                    listener_pos,
                    clock_s,
                    water_z,
                    player_guard,
                    player_perfect_parry,
                    player_evading,
                    scene,
                    walkmesh,
                );
            }

            SwoopPhase::CrashSlide {
                mut vel,
                spin_rate,
                mut elapsed_s,
                slide_duration_s,
                exploded,
                rider_died_in_crash,
            } => {
                // Silence roaring cruise engine loop immediately during crash
                self.silence_rider_audio(idx);
                elapsed_s += dt;

                // Gravity + ground slide physics with bright scraping sparks & smoke trail
                let prev_pos = self.riders[idx].pos;
                let (surf_z, surf_mat) = sample_ground_surface(prev_pos.x, prev_pos.y, prev_pos.z, water_z, walkmesh);
                vel.z -= 16.0 * dt;
                let mut next = prev_pos + vel * dt;
                // Keep crash slide outside boulder centers
                let clean_xy = push_clear_of_obstacles(next.truncate());
                next.x = clean_xy.x;
                next.y = clean_xy.y;
                if next.z <= surf_z + 0.16 {
                    next.z = surf_z + 0.16;
                    vel.z = vel.z.abs() * 0.18;
                    vel.x *= (1.0 - 2.6 * dt).max(0.2);
                    vel.y *= (1.0 - 2.6 * dt).max(0.2);
                    // Sparks & spray/sand billowing violently as hull scrapes the beach/water!
                    let plume_kind = classify_surface_plume(Vec3::new(next.x, next.y, surf_z), surf_mat, water_z);
                    self.spawn_impact_sparks(next, -vel.normalize_or(Vec3::X), 4);
                    self.spawn_surface_plume_burst(Vec3::new(next.x, next.y, surf_z), vel, plume_kind, 2);
                }

                let r = &mut self.riders[idx];
                r.pos = next;
                r.vel = vel;
                r.yaw += spin_rate * dt;
                r.pitch = lerp_f32(r.pitch, -0.34, dt * 6.0); // nose-down fiery skid
                r.roll = lerp_f32(r.roll, 0.88 * spin_rate.signum(), dt * 5.0);

                // Trailing black smoke & fire embers while skidding
                self.spawn_crash_trail_smoke(next + Vec3::Z * 0.35);

                if !exploded && elapsed_s >= slide_duration_s {
                    self.detonate_swoop_explosion(idx, next, rider_died_in_crash, scene, walkmesh);
                } else if exploded && elapsed_s >= slide_duration_s {
                    let bi = self.riders[idx].bike_index;
                    let anchor = self.riders[idx].launch_anchor;
                    self.riders[idx].phase = SwoopPhase::Wrecked { smolder_s: 3.5 };
                    self.record_wreck_salvage(bi, next, walkmesh, anchor);
                } else {
                    self.riders[idx].phase = SwoopPhase::CrashSlide {
                        vel,
                        spin_rate,
                        elapsed_s,
                        slide_duration_s,
                        exploded,
                        rider_died_in_crash,
                    };
                }
            }

            SwoopPhase::Wrecked { mut smolder_s } => {
                self.silence_rider_audio(idx);
                if smolder_s > 0.0 {
                    smolder_s = (smolder_s - dt).max(0.0);
                    let pos = self.riders[idx].pos;
                    if self.next_rand01() < dt * 9.0 {
                        self.spawn_crash_trail_smoke(pos + Vec3::Z * 0.25);
                    }
                    self.riders[idx].phase = SwoopPhase::Wrecked { smolder_s };
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_airborne_strafe(
        &mut self,
        idx: usize,
        dt: f32,
        party_centroid: Option<Vec3>,
        party: &[SwoopPartyMemberSnap],
        listener_pos: Vec3,
        clock_s: f32,
        water_z: f32,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let corridor = self.riders[idx].corridor;
        let spline_dir = self.riders[idx].spline_dir;
        let cur_s = self.riders[idx].spline_s;
        let sample = self.corridors[&corridor].sample_at_distance(cur_s);
        let signed_curv = sample.curvature_xy * spline_dir;

        // Smooth realistic speed modulation: fast down straightaways (17.5 m/s), leaning cleanly at 12.8 m/s in turns
        let turn_slow = (signed_curv.abs() * 11.0).clamp(0.0, 1.0);
        let desired_speed = lerp_f32(17.2, 12.6, turn_slow);
        let cur_speed = lerp_f32(self.riders[idx].speed_mps, desired_speed, (dt * 3.2).clamp(0.0, 1.0));
        let next_s = cur_s + spline_dir * cur_speed * dt;
        let next_sample = self.corridors[&corridor].sample_at_distance(next_s);

        // Dynamic pass-by lead / circling attraction toward party's live position (clamped safely
        // to <= 5.5 m lateral pull + obstacle repulsion so swoops actively circle/strafe the party
        // without EVER leaving walkmesh-safe ground or hitting boulders!)
        let desired_bias = if let Some(pc) = party_centroid {
            let to_party = pc.truncate() - next_sample.pos.truncate();
            let d = to_party.length();
            if (10.0..=36.0).contains(&d) {
                // Keep comfortable strafing standoff (~13.5 m) while leaning orbit toward party
                let pull = ((d - 13.5) * 0.25).clamp(-3.0, 5.2);
                (to_party / d.max(1e-3)) * pull
            } else {
                Vec2::ZERO
            }
        } else {
            Vec2::ZERO
        };

        let smoothed_bias = self.riders[idx]
            .orbit_bias
            .lerp(desired_bias, (dt * 1.4).clamp(0.0, 1.0));
        let mut target_xy = push_clear_of_obstacles(next_sample.pos.truncate() + smoothed_bias);
        // Validate against walkmesh if present; fall back smoothly to pure certified spline point if off-mesh
        if let Some(wm) = walkmesh {
            let ok = tsl_walkmesh::position_walkable(
                wm,
                [target_xy.x, target_xy.y, next_sample.pos.z],
                |m| Some(wm.materials.walk(m)),
            )
            .unwrap_or(false);
            if !ok {
                target_xy = next_sample.pos.truncate();
            }
        }

        let (surf_z, surf_mat) = sample_ground_surface(
            target_xy.x,
            target_xy.y,
            next_sample.pos.z,
            water_z,
            walkmesh,
        );
        let bob = (self.riders[idx].bob_phase).sin() * 0.055;
        let target_z = surf_z + SWOOP_HOVER_HEIGHT_M + bob;

        let prev_pos = self.riders[idx].pos;
        let smooth_z = lerp_f32(prev_pos.z, target_z, (dt * 7.5).clamp(0.0, 1.0));
        let next_pos = Vec3::new(target_xy.x, target_xy.y, smooth_z);
        let vel = (next_pos - prev_pos) / dt.max(1e-4);

        let heading_vec = if vel.truncate().length_squared() > 0.25 {
            vel.truncate().normalize()
        } else {
            (next_sample.tangent * spline_dir).truncate().normalize_or(Vec2::Y)
        };
        let target_yaw = heading_vec.y.atan2(heading_vec.x);
        let next_yaw = lerp_angle(self.riders[idx].yaw, target_yaw, (dt * 7.2).clamp(0.0, 1.0));

        // Realistic centripetal banking roll + acceleration nose pitch!
        let yaw_rate = angle_delta(self.riders[idx].yaw, next_yaw) / dt.max(1e-4);
        let eff_curvature = (signed_curv * 0.65 + (yaw_rate / cur_speed.max(4.0)) * 0.35).clamp(-0.35, 0.35);
        let target_roll = compute_bank_roll_rad(cur_speed, eff_curvature);
        let accel = (cur_speed - self.riders[idx].speed_mps) / dt.max(1e-4);
        let target_pitch = (accel * 0.015 + ((smooth_z - prev_pos.z) / dt.max(1e-4)) * 0.04).clamp(-0.14, 0.14);

        let surf_kind = classify_surface_plume(Vec3::new(next_pos.x, next_pos.y, surf_z), surf_mat, water_z);

        let r = &mut self.riders[idx];
        r.spline_s = next_s;
        r.orbit_bias = smoothed_bias;
        r.pos = next_pos;
        r.vel = vel;
        r.yaw = next_yaw;
        r.speed_mps = cur_speed;
        r.roll = lerp_f32(r.roll, target_roll, (dt * 6.0).clamp(0.0, 1.0));
        r.pitch = lerp_f32(r.pitch, target_pitch, (dt * 5.0).clamp(0.0, 1.0));
        r.last_surface_plume = surf_kind;
        r.last_surface_z = surf_z;
        r.fire_cooldown_s = (r.fire_cooldown_s - dt).max(0.0);
        r.ram_cooldown_s = (r.ram_cooldown_s - dt).max(0.0);

        // Phase transitions: StrafeOrbit <-> RamCharge <-> TurnaroundLoop <-> TelegraphingStrafe
        let cur_phase = r.phase.clone();
        let ram_ready = r.ram_cooldown_s <= 0.0;
        let fire_ready = r.fire_cooldown_s <= 0.0;
        match cur_phase {
            SwoopPhase::StrafeOrbit => {
                let bike_fwd = Vec2::new(next_yaw.cos(), next_yaw.sin());

                // 1. Check for a dramatic, parryable Ram Charge dive toward the Exile (`party[0]` preferred)!
                let ram_candidate = if ram_ready {
                    party
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.alive)
                        .filter_map(|(pi, p)| {
                            let d = p.position.truncate() - next_pos.truncate();
                            let dist = d.length();
                            if !(7.5..=26.0).contains(&dist) {
                                return None;
                            }
                            let align = (d / dist).dot(bike_fwd);
                            if align < 0.30 {
                                return None;
                            }
                            // Strongly prefer charging the Exile (`pi == 0`) so the player gets the Parry -> Finisher loop!
                            let priority = align + if pi == 0 { 0.75 } else { 0.0 };
                            Some((p, priority))
                        })
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(p, _)| *p)
                } else {
                    None
                };

                if let Some(tgt) = ram_candidate {
                    self.begin_ram_charge(idx, tgt.sim_id, tgt.position);
                } else {
                    // 2. Otherwise check forward gimbal strafe firing arc (`6..38 m`, forward cone >= 0.20)
                    let best_target = if fire_ready {
                        party
                            .iter()
                            .filter(|p| p.alive)
                            .filter_map(|p| {
                                let d = p.position.truncate() - next_pos.truncate();
                                let dist = d.length();
                                if !(6.0..=38.0).contains(&dist) {
                                    return None;
                                }
                                let align = (d / dist).dot(bike_fwd);
                                (align >= 0.20).then_some((p, dist, align))
                            })
                            .max_by(|a, b| a.2.total_cmp(&b.2))
                    } else {
                        None
                    };

                    if let Some((tgt, _dist, _align)) = best_target {
                        let sweep_sign = if self.next_rand01() < 0.5 { 1.0 } else { -1.0 };
                        let lead_pos = tgt.position + tgt.velocity * 0.25 + Vec3::Z * 0.95;
                        let rider_id = self.riders[idx].rider_sim_id.unwrap_or(0);
                        let rider_pos = self.riders[idx].pos;
                        // Keep `strafe_threat_id` and `active_stagger_telegraphs()` strictly consistent
                        // with anti-stunlock cooldown gating (no phantom telegraph when on cooldown).
                        let strafe_tid = if self.stagger_queue.is_target_on_stagger_cooldown(tgt.sim_id) {
                            None
                        } else {
                            let tid = self.stagger_queue.next_threat_id();
                            let dc = swoop_shockwave_dc(&self.active_module, true);
                            let lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
                            self.stagger_queue.push(make_swoop_strafe_threat(
                                tid,
                                TelosStaggerThreatPhase::Telegraphing,
                                rider_id,
                                tgt.sim_id,
                                rider_pos,
                                lead_pos,
                                dc,
                                lvl,
                                0.45,
                            ));
                            Some(tid)
                        };
                        self.riders[idx].strafe_threat_id = strafe_tid;
                        self.riders[idx].phase = SwoopPhase::TelegraphingStrafe {
                            elapsed_s: 0.0,
                            telegraph_s: 0.45,
                            target_sim_id: tgt.sim_id,
                            target_pos: lead_pos,
                            shots_remaining: 3, // 3 twin salvos = 6 sweeping red laser bolts!
                            shot_cooldown_s: 0.0,
                            sweep_sign,
                            total_shots: 3,
                        };
                    } else if eff_curvature.abs() > 0.13 {
                        self.riders[idx].phase = SwoopPhase::TurnaroundLoop { remaining_s: 0.55 };
                    }
                }
            }
            SwoopPhase::TurnaroundLoop { mut remaining_s } => {
                remaining_s -= dt;
                if remaining_s <= 0.0 || eff_curvature.abs() < 0.095 {
                    self.riders[idx].phase = SwoopPhase::StrafeOrbit;
                } else {
                    self.riders[idx].phase = SwoopPhase::TurnaroundLoop { remaining_s };
                }
            }
            SwoopPhase::TelegraphingStrafe {
                mut elapsed_s,
                telegraph_s,
                target_sim_id,
                mut target_pos,
                mut shots_remaining,
                mut shot_cooldown_s,
                sweep_sign,
                total_shots,
            } => {
                elapsed_s += dt;
                // Track live party target smoothly during telegraph (not unfair instant snap)
                if let Some(live_tgt) = party.iter().find(|p| p.sim_id == target_sim_id && p.alive) {
                    let desired = live_tgt.position + live_tgt.velocity * 0.20 + Vec3::Z * 0.95;
                    target_pos = target_pos.lerp(desired, (dt * 4.0).clamp(0.0, 1.0));
                }

                if elapsed_s >= telegraph_s {
                    shot_cooldown_s -= dt;
                    if shot_cooldown_s <= 0.0 && shots_remaining > 0 {
                        let shot_idx = total_shots.saturating_sub(shots_remaining);
                        // Sweeping strafe arc across the party: starts slightly wide, sweeps across!
                        let sweep_t = (shot_idx as f32 / (total_shots.max(2) - 1) as f32) * 2.0 - 1.0;
                        let lateral = Vec3::new(-next_yaw.sin(), next_yaw.cos(), 0.0) * (sweep_t * sweep_sign * 1.35);
                        self.fire_twin_laser_salvo(idx, target_pos + lateral);
                        shots_remaining -= 1;
                        shot_cooldown_s = 0.16;
                    }
                }

                if shots_remaining == 0 {
                    let r = &mut self.riders[idx];
                    r.fire_cooldown_s = 2.6 + (r.slot_id as f32) * 0.45;
                    r.strafe_threat_id = None;
                    r.phase = SwoopPhase::StrafeOrbit;
                } else {
                    self.riders[idx].phase = SwoopPhase::TelegraphingStrafe {
                        elapsed_s,
                        telegraph_s,
                        target_sim_id,
                        target_pos,
                        shots_remaining,
                        shot_cooldown_s,
                        sweep_sign,
                        total_shots,
                    };
                }
            }
            _ => {}
        }

        self.emit_flight_plumes_and_audio(idx, dt, surf_z, listener_pos, clock_s);
        self.emit_rider_position_sync(idx);
    }

    fn begin_ram_charge(&mut self, idx: usize, target_sim_id: u32, target_pos: Vec3) {
        let origin = self.riders[idx].pos;
        let to_tgt = target_pos.truncate() - origin.truncate();
        let dist = to_tgt.length();
        let charge_dir = if dist > 1e-3 {
            to_tgt / dist
        } else {
            Vec2::new(self.riders[idx].yaw.cos(), self.riders[idx].yaw.sin())
        };
        let max_charge_dist = (dist + 6.5).clamp(14.0, 30.0);
        let ram_tid = self.stagger_queue.next_threat_id();
        let rider_id = self.riders[idx].rider_sim_id.unwrap_or(0);
        self.riders[idx].ram_threat_id = Some(ram_tid);
        self.riders[idx].phase = SwoopPhase::RamCharge {
            elapsed_s: 0.0,
            telegraph_s: SWOOP_RAM_TELEGRAPH_S,
            target_sim_id,
            charge_origin: origin,
            charge_dir,
            target_pos,
            charge_dist_traveled: 0.0,
            max_charge_dist,
            impact_resolved: false,
        };
        let ram_dc = swoop_shockwave_dc(&self.active_module, false);
        let ram_lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
        self.stagger_queue.push(TelosStaggerThreat::new(
            ram_tid,
            TelosStaggerThreatKind::SwoopRamShockwave,
            TelosStaggerThreatPhase::Telegraphing,
            rider_id,
            target_sim_id,
            origin,
            target_pos,
            ram_dc,
            ram_lvl,
            2,
            SWOOP_RAM_TELEGRAPH_S,
        ));
        // Unmistakable thruster boost telegraph flash + revving repulsor / spark crackle SFX!
        self.push_light_pulse(origin + Vec3::Z * 0.55, Vec3::new(1.0, 0.72, 0.14), 9.0, SWOOP_RAM_TELEGRAPH_S);
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_RAM_BOOST.to_string(),
            at: origin.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: 1.12,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_FORCE_PUSH.to_string(),
            at: origin.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: 0.88,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn step_ram_charge(
        &mut self,
        idx: usize,
        dt: f32,
        party: &[SwoopPartyMemberSnap],
        listener_pos: Vec3,
        clock_s: f32,
        water_z: f32,
        player_guard: bool,
        player_perfect_parry: bool,
        player_evading: bool,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let SwoopPhase::RamCharge {
            mut elapsed_s,
            telegraph_s,
            target_sim_id,
            charge_origin,
            mut charge_dir,
            mut target_pos,
            mut charge_dist_traveled,
            max_charge_dist,
            mut impact_resolved,
        } = self.riders[idx].phase.clone()
        else {
            return;
        };

        elapsed_s += dt;
        // Track target smoothly during early telegraph (`< 0.26 s`), then lock heading for fair Parry/Evade!
        let live_tgt = party.iter().find(|p| p.sim_id == target_sim_id && p.alive).copied();
        if let Some(lt) = live_tgt {
            target_pos = lt.position;
            if elapsed_s < telegraph_s * 0.58 {
                let d = lt.position.truncate() - self.riders[idx].pos.truncate();
                if d.length() > 0.5 {
                    charge_dir = charge_dir.lerp(d.normalize(), (dt * 9.0).clamp(0.0, 1.0)).normalize_or(charge_dir);
                }
            }
        }

        let prev_pos = self.riders[idx].pos;
        let in_telegraph = elapsed_s < telegraph_s;
        let desired_speed = if in_telegraph { 6.5 } else { SWOOP_RAM_CHARGE_SPEED_MPS };
        let cur_speed = lerp_f32(self.riders[idx].speed_mps, desired_speed, (dt * 8.0).clamp(0.0, 1.0));
        let step_xy = charge_dir * (cur_speed * dt);
        let mut next_xy = prev_pos.truncate() + step_xy;
        let blocked_by_obstacle = obstacle_clearance_231tel(next_xy) < 0.0;
        let mut off_walkmesh = false;
        if let Some(wm) = walkmesh {
            let ok = tsl_walkmesh::position_walkable(
                wm,
                [next_xy.x, next_xy.y, prev_pos.z],
                |m| Some(wm.materials.walk(m)),
            )
            .unwrap_or(false);
            if !ok {
                off_walkmesh = true;
                next_xy = prev_pos.truncate();
            }
        }
        if blocked_by_obstacle {
            next_xy = push_clear_of_obstacles(prev_pos.truncate());
        }

        let (surf_z, surf_mat) = sample_ground_surface(next_xy.x, next_xy.y, prev_pos.z, water_z, walkmesh);
        let target_z = surf_z + SWOOP_HOVER_HEIGHT_M * (if in_telegraph { 1.05 } else { 0.88 });
        let smooth_z = lerp_f32(prev_pos.z, target_z, (dt * 9.5).clamp(0.0, 1.0));
        let next_pos = Vec3::new(next_xy.x, next_xy.y, smooth_z);
        let vel = (next_pos - prev_pos) / dt.max(1e-4);
        let target_yaw = charge_dir.y.atan2(charge_dir.x);
        let next_yaw = lerp_angle(self.riders[idx].yaw, target_yaw, (dt * 12.0).clamp(0.0, 1.0));
        let surf_kind = classify_surface_plume(Vec3::new(next_pos.x, next_pos.y, surf_z), surf_mat, water_z);

        if !in_telegraph {
            charge_dist_traveled += (next_pos.truncate() - prev_pos.truncate()).length();
        }

        {
            let r = &mut self.riders[idx];
            r.pos = next_pos;
            r.vel = vel;
            r.yaw = next_yaw;
            r.speed_mps = cur_speed;
            r.pitch = lerp_f32(r.pitch, if in_telegraph { 0.14 } else { -0.18 }, (dt * 8.0).clamp(0.0, 1.0));
            r.roll = lerp_f32(r.roll, 0.0, (dt * 7.0).clamp(0.0, 1.0));
            r.last_surface_plume = surf_kind;
            r.last_surface_z = surf_z;
        }

        // Check ram collision / auto-parry window against the target during active charge!
        let dist_to_target = (target_pos.truncate() - next_pos.truncate()).length();
        if !in_telegraph && !impact_resolved {
            let is_exile_target = party.first().is_some_and(|p| p.sim_id == target_sim_id);
            if is_exile_target && player_evading && dist_to_target <= SWOOP_RAM_HIT_RADIUS_M {
                // Clean evade whoosh -- zero damage and zero stagger!
                impact_resolved = true;
                let ram_tid = self.riders[idx].ram_threat_id.take().unwrap_or_else(|| self.stagger_queue.next_threat_id());
                let attacker_sim_id = self.riders[idx].rider_sim_id.unwrap_or(0);
                let ram_dc = swoop_shockwave_dc(&self.active_module, false);
                let ram_lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
                self.stagger_queue.push(TelosStaggerThreat::new(
                    ram_tid,
                    TelosStaggerThreatKind::SwoopRamShockwave,
                    TelosStaggerThreatPhase::NegatedByDodge,
                    attacker_sim_id,
                    target_sim_id,
                    next_pos,
                    target_pos,
                    ram_dc,
                    ram_lvl,
                    2,
                    0.0,
                ));
            } else if is_exile_target
                && (player_perfect_parry || player_guard)
                && dist_to_target <= SWOOP_RAM_PARRY_CHECK_RADIUS_M
            {
                let bike_index = self.riders[idx].bike_index;
                if let Some(outcome) =
                    self.on_ram_parry(bike_index, player_perfect_parry, target_pos, scene, walkmesh)
                {
                    self.ram_parry_outcomes.push(outcome);
                    return;
                }
            } else if dist_to_target <= SWOOP_RAM_HIT_RADIUS_M {
                impact_resolved = true;
                let ram_tid = self.riders[idx].ram_threat_id.take().unwrap_or_else(|| self.stagger_queue.next_threat_id());
                let attacker_sim_id = self.riders[idx].rider_sim_id.unwrap_or(0);
                let hit_pos = target_pos + Vec3::Z * 0.95;
                self.party_hits.push(SwoopPartyHit {
                    target_sim_id,
                    attacker_sim_id,
                    hit_pos,
                    damage: SWOOP_RAM_UNPARRIED_DAMAGE,
                    deflectable: false,
                });
                let ram_dc = swoop_shockwave_dc(&self.active_module, false);
                let ram_lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
                let _ = self.stagger_queue.emit_impact_or_cooldown(
                    ram_tid,
                    TelosStaggerThreatKind::SwoopRamShockwave,
                    attacker_sim_id,
                    target_sim_id,
                    next_pos,
                    hit_pos,
                    ram_dc,
                    ram_lvl,
                    2,
                );
                self.spawn_impact_sparks(hit_pos, Vec3::new(charge_dir.x, charge_dir.y, 0.4), 20);
                sound_calls::push(Call::OneShot {
                    sound: SFX_SWOOP_PARRY_CRUNCH.to_string(),
                    at: hit_pos.to_array(),
                    group: SWOOP_SFX_GROUP,
                    pitch: 0.92,
                });
            }
        }

        let finished_charge = blocked_by_obstacle
            || off_walkmesh
            || charge_dist_traveled >= max_charge_dist
            || (impact_resolved && charge_dist_traveled >= 4.0)
            || elapsed_s >= telegraph_s + 1.85;

        if finished_charge {
            // If the ram charge completed without colliding (e.g. player cleanly sidestepped),
            // emit NegatedByDodge and clear `ram_threat_id` so no stale telegraph lingers!
            if !impact_resolved
                && let Some(ram_tid) = self.riders[idx].ram_threat_id.take()
            {
                let attacker_sim_id = self.riders[idx].rider_sim_id.unwrap_or(0);
                let ram_dc = swoop_shockwave_dc(&self.active_module, false);
                let ram_lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
                self.stagger_queue.push(TelosStaggerThreat::new(
                    ram_tid,
                    TelosStaggerThreatKind::SwoopRamShockwave,
                    TelosStaggerThreatPhase::NegatedByDodge,
                    attacker_sim_id,
                    target_sim_id,
                    next_pos,
                    target_pos,
                    ram_dc,
                    ram_lvl,
                    2,
                    0.0,
                ));
            }
            let corridor = self.riders[idx].corridor;
            let resume_s = self.corridors[&corridor].nearest_distance_to(next_pos.truncate());
            let r = &mut self.riders[idx];
            r.ram_threat_id = None;
            r.spline_s = resume_s;
            r.ram_cooldown_s = SWOOP_RAM_COOLDOWN_S;
            r.fire_cooldown_s = 1.4;
            r.phase = SwoopPhase::StrafeOrbit;
        } else {
            self.riders[idx].phase = SwoopPhase::RamCharge {
                elapsed_s,
                telegraph_s,
                target_sim_id,
                charge_origin,
                charge_dir,
                target_pos,
                charge_dist_traveled,
                max_charge_dist,
                impact_resolved,
            };
        }

        self.emit_flight_plumes_and_audio(idx, dt, surf_z, listener_pos, clock_s);
        self.emit_rider_position_sync(idx);
    }

    fn step_grounded_finisher_targets(
        &mut self,
        dt: f32,
        creature_map: &HashMap<u32, &SwoopCreatureSnap>,
        scene: &mut Scene,
    ) {
        let mut newly_getting_up: Vec<(u32, usize, Vec3)> = Vec::new();
        self.grounded_targets.retain_mut(|t| {
            // Drop immediately if the downed mercenary died externally (e.g. companion blaster / Force Lightning)
            if self.killed_sim_ids.contains(&t.sim_id) {
                return false;
            }
            if let Some(snap) = creature_map.get(&t.sim_id)
                && snap.current_hp <= 0
            {
                return false;
            }

            match t.state {
                GroundedRiderState::Prone => {
                    t.prone_remaining_s = (t.prone_remaining_s - dt).max(0.0);
                    if t.prone_remaining_s <= 0.0 {
                        // STRICT CUTOFF: transitioning to `GettingUp` IMMEDIATELY ends `[Y] FINISHER!`
                        t.state = GroundedRiderState::GettingUp;
                        t.getup_remaining_s = SWOOP_GETUP_ANIM_S;
                        newly_getting_up.push((t.sim_id, t.creature_inst, t.pos));
                    }
                    true
                }
                GroundedRiderState::GettingUp => {
                    t.getup_remaining_s = (t.getup_remaining_s - dt).max(0.0);
                    t.getup_remaining_s > 0.0
                }
            }
        });

        for (sim_id, creature_inst, pos) in newly_getting_up {
            if creature_inst < scene.instances.len() {
                let _ = scene.play_once(
                    creature_inst,
                    &["getupdead", "getupdead1"],
                    &["creadyr", "cpause1"],
                    &[],
                );
            }
            self.sim_events.push(SwoopSimSyncEvent::CreatureGettingUp {
                sim_id,
                creature_inst,
                pos,
            });
        }
    }

    fn emit_flight_plumes_and_audio(
        &mut self,
        idx: usize,
        dt: f32,
        surf_z: f32,
        listener_pos: Vec3,
        clock_s: f32,
    ) {
        let (pos, vel, yaw, pitch, roll, surf_kind, slot_id) = {
            let r = &self.riders[idx];
            (r.pos, r.vel, r.yaw, r.pitch, r.roll, r.last_surface_plume, r.slot_id)
        };
        let rot = swoop_orientation_quat(yaw, pitch, roll);

        // 1. Repulsor surface plumes (lush billowing sunlit sand/turf dust clouds OR coastal water spray wake!)
        self.riders[idx].plume_accum_s += dt;
        if self.riders[idx].plume_accum_s >= 0.015 {
            self.riders[idx].plume_accum_s = 0.0;
            for rep_local in SWOOP_REPULSOR_LOCAL {
                let rep_w = pos + rot * rep_local;
                let ground_pt = Vec3::new(rep_w.x, rep_w.y, surf_z + 0.14);
                self.spawn_surface_plume_burst(ground_pt, vel, surf_kind, 3);
            }
        }

        // 2. Live GPU water wake ripples fed directly to `@water-cliffs`'s `telos_surface::push_swoop_wake`
        if surf_kind == SurfacePlumeKind::WaterSpray {
            self.riders[idx].wake_accum_s += dt;
            if self.riders[idx].wake_accum_s >= 0.14 {
                self.riders[idx].wake_accum_s = 0.0;
                let speed = vel.truncate().length();
                let strength = (0.75 + speed * 0.04).clamp(0.75, 1.55);
                let radius_m = (2.8 + speed * 0.18).clamp(2.8, 6.0);
                self.water_wakes.push(SwoopWaterWake {
                    world_xy: [pos.x, pos.y],
                    time_s: clock_s,
                    strength,
                    radius_m,
                });
            }
        }

        // 3. Tri-nozzle cyan afterburner plasma trails from exact physical nozzles
        self.riders[idx].thruster_accum_s += dt;
        if self.riders[idx].thruster_accum_s >= 0.025 {
            self.riders[idx].thruster_accum_s = 0.0;
            let aft_dir = rot * Vec3::Y;
            for nozzle_local in SWOOP_NOZZLES_LOCAL {
                let np = pos + rot * nozzle_local;
                let jitter = self.rand_vec3(0.28);
                let p_rot = self.next_rand01() * TAU;
                let sp = SimParticle {
                    pos: np,
                    prev: np - aft_dir * 0.25,
                    vel: aft_dir * 8.5 + vel * 0.25 + jitter,
                    age: 0.0,
                    life: 0.18,
                    rot: p_rot,
                    rot_vel: 3.0,
                    gravity: 0.0,
                    drag: 2.0,
                };
                push_capped(&mut self.thruster_particles, sp);
            }
        }

        // 4. Roaring repulsorlift engine SFX with distance attenuation & Doppler pass-by pitch shift!
        let (vol, pitch_scale) = compute_engine_audio_params(pos, vel, listener_pos);
        self.riders[idx].last_audio_volume = vol;
        self.riders[idx].last_audio_pitch = pitch_scale;
        let ch = SWOOP_ENGINE_CH_BASE + (slot_id as u32);
        sound_calls::push(Call::Loop2d {
            channel: ch,
            sound: (vol > 2).then(|| SFX_SWOOP_ENGINE_LOOP.to_string()),
            group: SWOOP_SFX_GROUP,
            volume: vol,
            pitch_scale,
        });
    }

    fn fire_twin_laser_salvo(&mut self, idx: usize, aim_world: Vec3) {
        let (pos, yaw, pitch, roll, attacker_sim_id, ground_z_hint, strafe_threat_id) = {
            let r = &self.riders[idx];
            (
                r.pos,
                r.yaw,
                r.pitch,
                r.roll,
                r.rider_sim_id.unwrap_or(0),
                r.last_surface_z,
                r.strafe_threat_id,
            )
        };
        let rot = swoop_orientation_quat(yaw, pitch, roll);
        let bolt_speed = 46.0f32;

        for muzzle_local in [SWOOP_CANNON_LEFT_LOCAL, SWOOP_CANNON_RIGHT_LOCAL] {
            let muzzle_world = pos + rot * muzzle_local;
            let jitter = self.rand_vec3(0.28);
            let dir = (aim_world + jitter - muzzle_world).normalize_or(rot * Vec3::NEG_Y);
            if self.bolts.len() < LASER_BOLT_POOL_LEN {
                self.bolts.push(SwoopLaserBolt {
                    origin: muzzle_world,
                    pos: muzzle_world,
                    prev_pos: muzzle_world,
                    vel: dir * bolt_speed,
                    ground_z_hint,
                    age_s: 0.0,
                    max_age_s: 1.35,
                    damage: 7, // Fair per-bolt damage (telegraphed & deflectable!)
                    attacker_sim_id,
                    strafe_threat_id,
                    hit: false,
                });
            }
        }

        // Dynamic crimson muzzle flash light & authentic KOTOR II twin blaster shot SFX
        let flash_pos = pos + rot * Vec3::new(0.0, -2.35, 0.42);
        self.push_light_pulse(flash_pos, Vec3::new(1.0, 0.16, 0.10), 7.0, 0.12);
        sound_calls::push(Call::Bolt {
            sound: SFX_SWOOP_LASER_SHOT.to_string(),
            at: flash_pos.to_array(),
            group: SWOOP_BOLT_GROUP,
        });
    }

    fn step_laser_bolts(
        &mut self,
        dt: f32,
        party: &[SwoopPartyMemberSnap],
        player_guard: bool,
        player_perfect_parry: bool,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let mut new_hits = Vec::new();
        // (threat_id, attacker_sim_id, target_sim_id, origin_pos, hit_pos, actively_deflected)
        let mut strafe_stagger_hits: Vec<(u64, u32, u32, Vec3, Vec3, bool)> = Vec::new();
        let mut impact_vfx: Vec<(Vec3, Vec3, SurfacePlumeKind)> = Vec::new();
        let water_z = self.water_level_z;
        let exile_id = party.first().map(|p| p.sim_id);

        for b in &mut self.bolts {
            if b.hit {
                continue;
            }
            b.prev_pos = b.pos;
            b.pos += b.vel * dt;
            b.age_s += dt;

            // Check party hit cylinder (`r = 0.72 m`, `z = 0.0..1.85 m`)
            for member in party {
                if !member.alive {
                    continue;
                }
                let target_center = member.position + Vec3::Z * 0.95;
                let dist = point_segment_distance(target_center, b.prev_pos, b.pos);
                if dist <= 0.72 {
                    b.hit = true;
                    new_hits.push(SwoopPartyHit {
                        target_sim_id: member.sim_id,
                        attacker_sim_id: b.attacker_sim_id,
                        hit_pos: b.pos,
                        damage: b.damage,
                        deflectable: member.wielding_saber,
                    });
                    // Only actively guarding/parrying with a saber negates strafe shockwave stagger;
                    // standing AFK holding a saber does NOT grant free immunity!
                    if let Some(tid) = b.strafe_threat_id {
                        let is_exile = exile_id == Some(member.sim_id);
                        let actively_deflected =
                            is_exile && member.wielding_saber && (player_guard || player_perfect_parry);
                        strafe_stagger_hits.push((
                            tid,
                            b.attacker_sim_id,
                            member.sim_id,
                            b.origin,
                            b.pos,
                            actively_deflected,
                        ));
                    }
                    impact_vfx.push((b.pos, -b.vel.normalize_or(Vec3::Y), SurfacePlumeKind::TurfDust));
                    sound_calls::push(Call::Bolt {
                        sound: SFX_SWOOP_LASER_HIT.to_string(),
                        at: b.pos.to_array(),
                        group: SWOOP_SFX_GROUP,
                    });
                    break;
                }
            }

            // Check ground/water impact -> kicks up sand puff or turquoise water splash!
            if !b.hit {
                let (surf_z, surf_mat) =
                    sample_ground_surface(b.pos.x, b.pos.y, b.ground_z_hint, water_z, walkmesh);
                if b.pos.z <= surf_z + 0.06 {
                    b.hit = true;
                    let kind = classify_surface_plume(Vec3::new(b.pos.x, b.pos.y, surf_z), surf_mat, water_z);
                    impact_vfx.push((Vec3::new(b.pos.x, b.pos.y, surf_z + 0.06), Vec3::Z, kind));
                }
            }
        }

        self.bolts.retain(|b| !b.hit && b.age_s < b.max_age_s);
        let strafe_dc = swoop_shockwave_dc(&self.active_module, true);
        let strafe_lvl = if self.active_module.eq_ignore_ascii_case("233tel") { 9 } else { 8 };
        if self.resolved_strafe_threats.len() > 64 {
            self.resolved_strafe_threats.clear();
        }
        for (tid, attacker_sim_id, target_sim_id, origin_pos, hit_pos, actively_deflected) in
            strafe_stagger_hits
        {
            // Strictly at most 1 stagger resolution per 6-bolt strafe salvo (zero multi-bolt spam!).
            if !self.resolved_strafe_threats.insert(tid) {
                continue;
            }
            if actively_deflected {
                self.stagger_queue.push(make_swoop_strafe_threat(
                    tid,
                    TelosStaggerThreatPhase::NegatedByParry,
                    attacker_sim_id,
                    target_sim_id,
                    origin_pos,
                    hit_pos,
                    strafe_dc,
                    strafe_lvl,
                    0.0,
                ));
            } else {
                // Do NOT pre-arm anti-stunlock cooldown before the d20 save roll: resisted strafe
                // hits must NOT suppress subsequent staggers. Callers arm cooldown via
                // `record_target_stagger_cooldown` / `resolve_stagger_save_and_record_cooldown`
                // strictly when the save fails.
                let phase = if self.stagger_queue.is_target_on_stagger_cooldown(target_sim_id) {
                    TelosStaggerThreatPhase::SuppressedByCooldown
                } else {
                    TelosStaggerThreatPhase::Impact
                };
                self.stagger_queue.push(make_swoop_strafe_threat(
                    tid,
                    phase,
                    attacker_sim_id,
                    target_sim_id,
                    origin_pos,
                    hit_pos,
                    strafe_dc,
                    strafe_lvl,
                    0.0,
                ));
            }
        }
        self.party_hits.extend(new_hits);
        for (p, dir, kind) in impact_vfx {
            self.spawn_impact_sparks(p, dir, 6);
            self.spawn_surface_plume_burst(p, dir * 2.5, kind, 3);
        }
    }

    fn dismount_rider(
        &mut self,
        idx: usize,
        sim_id: u32,
        push_impulse: Vec3,
        stunned_s: f32,
        knocked_down: bool,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let (pos, vel, yaw, rider_inst, launch_anchor, bike_index) = {
            let r = &mut self.riders[idx];
            if r.rider_resolved {
                return;
            }
            r.rider_resolved = true;
            r.ram_threat_id = None;
            r.strafe_threat_id = None;
            (r.pos, r.vel, r.yaw, r.rider_inst, r.launch_anchor, r.bike_index)
        };

        // Release external control & place rider cleanly onto the nearest valid walkmesh point!
        let land_candidate = pos + push_impulse.truncate().extend(0.0);
        let land_pos = find_nearest_valid_walkmesh_point(land_candidate, walkmesh, launch_anchor);

        if let Some(ri) = rider_inst {
            scene.set_external_control(ri, false);
            if ri < scene.instances.len() {
                scene.set_transform(ri, land_pos, yaw - FRAC_PI_2);
            }
        }

        self.dismount_cooldowns.insert(sim_id, REMOUNT_COOLDOWN_S);
        self.sim_events.push(SwoopSimSyncEvent::CreatureDismounted {
            sim_id,
            creature_inst: rider_inst.unwrap_or(0),
            land_pos,
            facing: yaw,
            stunned_s,
            knocked_down,
        });

        // Mark bike destroyed & send the unmanned swoop spinning away into a fiery crash-slide!
        if let Some(slot) = self.parked.get_mut(bike_index) {
            slot.destroyed = true;
        }
        let spin_sign = if self.next_rand01() < 0.5 { 1.0 } else { -1.0 };
        let slide_vel = if vel.truncate().length() > 3.0 {
            vel * 0.85 + Vec3::new(0.0, 0.0, -1.5)
        } else {
            Vec3::new(yaw.cos() * 11.0, yaw.sin() * 11.0, -1.5)
        };
        self.riders[idx].phase = SwoopPhase::CrashSlide {
            vel: slide_vel,
            spin_rate: spin_sign * 4.6,
            elapsed_s: 0.0,
            slide_duration_s: 0.72,
            exploded: false,
            rider_died_in_crash: false,
        };
        self.silence_rider_audio(idx);
    }

    fn trigger_rider_crash(
        &mut self,
        idx: usize,
        sim_id: u32,
        caused_by_crash: bool,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let (pos, vel, yaw, rider_inst, launch_anchor, bike_index) = {
            let r = &mut self.riders[idx];
            if r.rider_resolved {
                return;
            }
            r.rider_resolved = true;
            r.ram_threat_id = None;
            r.strafe_threat_id = None;
            (r.pos, r.vel, r.yaw, r.rider_inst, r.launch_anchor, r.bike_index)
        };

        self.killed_sim_ids.insert(sim_id);
        let death_pos = find_nearest_valid_walkmesh_point(pos, walkmesh, launch_anchor);
        if let Some(ri) = rider_inst {
            scene.set_external_control(ri, false);
            if ri < scene.instances.len() {
                scene.set_transform(ri, death_pos, yaw - FRAC_PI_2);
            }
        }
        if let Some(slot) = self.parked.get_mut(bike_index) {
            slot.destroyed = true;
        }

        // Immediately sync quest-safe death to `tsl-sim` (ZERO softlocks, ZERO floating corpses!)
        self.sim_events.push(SwoopSimSyncEvent::CreatureKilled {
            sim_id,
            creature_inst: rider_inst.unwrap_or(0),
            death_pos,
            caused_by_crash,
        });

        // Dramatic fiery crash-slide followed by full explosion detonation!
        let spin_sign = if self.next_rand01() < 0.5 { 1.0 } else { -1.0 };
        let slide_vel = if vel.truncate().length() > 3.5 {
            vel * 0.90 + Vec3::new(0.0, 0.0, -2.0)
        } else {
            Vec3::new(yaw.cos() * 12.5, yaw.sin() * 12.5, -2.0)
        };
        self.riders[idx].phase = SwoopPhase::CrashSlide {
            vel: slide_vel,
            spin_rate: spin_sign * 5.8,
            elapsed_s: 0.0,
            slide_duration_s: 0.65,
            exploded: false,
            rider_died_in_crash: true,
        };
        self.spawn_impact_sparks(pos, Vec3::Z, 22);
        self.silence_rider_audio(idx);
    }

    /// Immediately blows up the swoop bike in a fiery detonation AND throws the living mercenary
    /// rider violently onto a valid walkmesh spot in `GroundedRiderState::Prone`, opening `[Y] FINISHER!`.
    fn explode_bike_and_throw_rider_prone(
        &mut self,
        idx: usize,
        sim_id: u32,
        throw_impulse: Vec3,
        exile_pos: Option<Vec3>,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) -> Vec3 {
        let (pos, vel, yaw, rider_inst, launch_anchor, bike_index) = {
            let r = &mut self.riders[idx];
            r.rider_resolved = true;
            r.ram_threat_id = None;
            r.strafe_threat_id = None;
            (r.pos, r.vel, r.yaw, r.rider_inst, r.launch_anchor, r.bike_index)
        };

        // Pick a walkmesh-certified throw landing spot close enough for a thrilling sprint-and-execute!
        let throw_dir_xy = throw_impulse.truncate().normalize_or(Vec2::new(yaw.cos(), yaw.sin()));
        let side_xy = Vec2::new(-throw_dir_xy.y, throw_dir_xy.x);
        let fallback_anchor = exile_pos.unwrap_or(launch_anchor);
        let land_pos = if let Some(ex) = exile_pos {
            let candidates = [
                ex + Vec3::new(throw_dir_xy.x * 3.2 + side_xy.x * 0.55, throw_dir_xy.y * 3.2 + side_xy.y * 0.55, 0.0),
                ex + Vec3::new(throw_dir_xy.x * 2.8 - side_xy.x * 0.85, throw_dir_xy.y * 2.8 - side_xy.y * 0.85, 0.0),
                ex + Vec3::new(-throw_dir_xy.x * 2.8, -throw_dir_xy.y * 2.8, 0.0),
            ];
            let mut best = find_nearest_valid_walkmesh_point(candidates[0], walkmesh, fallback_anchor);
            if (best.truncate() - ex.truncate()).length() > 6.0 {
                for &cand in &candidates[1..] {
                    let alt = find_nearest_valid_walkmesh_point(cand, walkmesh, fallback_anchor);
                    if (alt.truncate() - ex.truncate()).length() < (best.truncate() - ex.truncate()).length() {
                        best = alt;
                    }
                }
            }
            best
        } else {
            let candidate = pos + Vec3::new(throw_impulse.x, throw_impulse.y, 0.0);
            find_nearest_valid_walkmesh_point(candidate, walkmesh, launch_anchor)
        };

        // Release bike control, place downed rider cleanly at `land_pos` in sprawled prone pose!
        if let Some(ri) = rider_inst {
            scene.set_external_control(ri, false);
            if ri < scene.instances.len() {
                scene.set_transform(ri, land_pos, yaw - FRAC_PI_2);
                let _ = scene.set_animation(ri, &["dead1", "dead", "kneel"]);
            }
        }
        if let Some(slot) = self.parked.get_mut(bike_index) {
            slot.destroyed = true;
        }
        self.dismount_cooldowns.insert(sim_id, REMOUNT_COOLDOWN_S);

        // Kick up an impact landing dust/spray plume right where the mercenary hits the ground!
        let (land_z, land_mat) =
            sample_ground_surface(land_pos.x, land_pos.y, land_pos.z, self.water_level_z, walkmesh);
        let land_kind = classify_surface_plume(Vec3::new(land_pos.x, land_pos.y, land_z), land_mat, self.water_level_z);
        self.spawn_surface_plume_burst(
            Vec3::new(land_pos.x, land_pos.y, land_z + 0.12),
            Vec3::new(throw_dir_xy.x * 4.0, throw_dir_xy.y * 4.0, 2.2),
            land_kind,
            8,
        );

        // Track as live `Prone` finisher target (strict `SWOOP_THROWN_PRONE_WINDOW_S = 2.6 s` timer!)
        self.grounded_targets.retain(|t| t.sim_id != sim_id);
        self.grounded_targets.push(GroundedFinisherTarget {
            sim_id,
            creature_inst: rider_inst.unwrap_or(0),
            pos: land_pos,
            facing: yaw,
            prone_remaining_s: SWOOP_THROWN_PRONE_WINDOW_S,
            prone_total_s: SWOOP_THROWN_PRONE_WINDOW_S,
            getup_remaining_s: 0.0,
            state: GroundedRiderState::Prone,
        });

        self.sim_events.push(SwoopSimSyncEvent::CreatureThrownProne {
            sim_id,
            creature_inst: rider_inst.unwrap_or(0),
            land_pos,
            facing: yaw,
            prone_duration_s: SWOOP_THROWN_PRONE_WINDOW_S,
            nonlethal_blast_damage: 12,
        });

        // IMMEDIATELY erupt the speeder in a fiery explosion & record salvageable wreck for `@party-speeder`!
        self.detonate_swoop_explosion_vfx(pos, walkmesh);
        self.record_wreck_salvage(bike_index, pos, walkmesh, launch_anchor);
        let spin_sign = if self.next_rand01() < 0.5 { 1.0 } else { -1.0 };
        let slide_vel = if vel.truncate().length() > 3.5 {
            vel * 0.72 + Vec3::new(side_xy.x * spin_sign * 4.2, side_xy.y * spin_sign * 4.2, 2.4)
        } else {
            Vec3::new(throw_dir_xy.x * 11.5, throw_dir_xy.y * 11.5, 2.2)
        };
        self.riders[idx].phase = SwoopPhase::CrashSlide {
            vel: slide_vel,
            spin_rate: spin_sign * 6.4,
            elapsed_s: 0.0,
            slide_duration_s: 0.58,
            exploded: true,
            rider_died_in_crash: false,
        };
        self.silence_rider_audio(idx);
        land_pos
    }

    fn abort_sprint_mount(
        &mut self,
        idx: usize,
        sim_id: u32,
        killed: bool,
        stunned_s: f32,
        scene: &mut Scene,
    ) {
        let (rider_pos, rider_yaw, rider_inst, bike_index, bike_pos, bike_yaw) = {
            let r = &mut self.riders[idx];
            if r.rider_resolved {
                return;
            }
            r.rider_resolved = true;
            r.ram_threat_id = None;
            r.strafe_threat_id = None;
            let (rp, ry, bp, by) = match r.phase {
                SwoopPhase::SprintingToMount { rider_pos, rider_yaw, bike_pos, bike_yaw, .. } => {
                    (rider_pos, rider_yaw, bike_pos, bike_yaw)
                }
                _ => (r.pos, r.yaw, r.launch_anchor, r.yaw),
            };
            (rp, ry, r.rider_inst, r.bike_index, bp, by)
        };

        // Release parked bike cleanly so it stays intact & parked on the ground (never explodes unmounted!)
        if let Some(slot) = self.parked.get_mut(bike_index) {
            slot.claimed = false;
        }
        self.riders[idx].pos = bike_pos;
        self.riders[idx].yaw = bike_yaw;
        self.riders[idx].phase = SwoopPhase::Wrecked { smolder_s: 0.0 };
        self.riders[idx].bike_inst = None;

        if let Some(ri) = rider_inst {
            scene.set_external_control(ri, false);
            if ri < scene.instances.len() {
                scene.set_transform(ri, rider_pos, rider_yaw - FRAC_PI_2);
            }
        }
        if killed {
            self.killed_sim_ids.insert(sim_id);
            self.sim_events.push(SwoopSimSyncEvent::CreatureKilled {
                sim_id,
                creature_inst: rider_inst.unwrap_or(0),
                death_pos: rider_pos,
                caused_by_crash: false,
            });
        } else {
            self.dismount_cooldowns.insert(sim_id, REMOUNT_COOLDOWN_S);
            self.sim_events.push(SwoopSimSyncEvent::CreatureDismounted {
                sim_id,
                creature_inst: rider_inst.unwrap_or(0),
                land_pos: rider_pos,
                facing: rider_yaw,
                stunned_s,
                knocked_down: stunned_s > 0.0,
            });
        }
    }

    fn record_wreck_salvage(
        &mut self,
        bike_index: usize,
        raw_pos: Vec3,
        walkmesh: Option<&tsl_walkmesh::Area>,
        fallback: Vec3,
    ) {
        let ground_pos = find_nearest_valid_walkmesh_point(raw_pos, walkmesh, fallback);
        if let Some(existing) = self.wreck_salvages.iter_mut().find(|w| w.bike_index == bike_index) {
            existing.pos = ground_pos;
        } else {
            self.wreck_salvages.push(SwoopWreckSalvage {
                bike_index,
                pos: ground_pos,
                salvaged: false,
            });
        }
    }

    fn detonate_swoop_explosion(
        &mut self,
        idx: usize,
        pos: Vec3,
        _rider_died: bool,
        _scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let bi = self.riders[idx].bike_index;
        let anchor = self.riders[idx].launch_anchor;
        self.riders[idx].phase = SwoopPhase::Wrecked { smolder_s: 3.5 };
        self.detonate_swoop_explosion_vfx(pos, walkmesh);
        self.record_wreck_salvage(bi, pos, walkmesh, anchor);
    }

    fn detonate_swoop_explosion_vfx(
        &mut self,
        pos: Vec3,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let (surf_z, surf_mat) = sample_ground_surface(pos.x, pos.y, pos.z, self.water_level_z, walkmesh);
        let boom = Vec3::new(pos.x, pos.y, surf_z + 0.55);

        // 1. Massive fiery explosion fireball + dark smoke plume + blazing radial sparks!
        for _ in 0..28 {
            let dir = self.rand_hemisphere_dir();
            let spd = 2.8 + self.next_rand01() * 6.5;
            let off = self.rand_vec3(0.45);
            let life = 0.65 + self.next_rand01() * 0.45;
            let rot = self.next_rand01() * TAU;
            let rot_vel = (self.next_rand01() - 0.5) * 4.0;
            let sp = SimParticle {
                pos: boom + off,
                prev: boom,
                vel: dir * spd + Vec3::Z * 2.2,
                age: 0.0,
                life,
                rot,
                rot_vel,
                gravity: -1.8,
                drag: 2.2,
            };
            push_capped(&mut self.fire_particles, sp);
        }
        for _ in 0..20 {
            let dir = self.rand_hemisphere_dir();
            let spd = 1.6 + self.next_rand01() * 3.8;
            let off = self.rand_vec3(0.55);
            let life = 1.5 + self.next_rand01() * 1.1;
            let rot = self.next_rand01() * TAU;
            let rot_vel = (self.next_rand01() - 0.5) * 1.8;
            let sp = SimParticle {
                pos: boom + off,
                prev: boom,
                vel: dir * spd + Vec3::Z * 3.4,
                age: 0.0,
                life,
                rot,
                rot_vel,
                gravity: -0.6, // buoyant rising smoke!
                drag: 1.1,
            };
            push_capped(&mut self.smoke_particles, sp);
        }
        self.spawn_impact_sparks(boom, Vec3::Z, 34);

        // Kick up a huge shockwave spray or sand crater plume at ground level!
        let kind = classify_surface_plume(Vec3::new(pos.x, pos.y, surf_z), surf_mat, self.water_level_z);
        self.spawn_surface_plume_burst(Vec3::new(pos.x, pos.y, surf_z + 0.12), Vec3::Z * 5.0, kind, 14);
        if kind == SurfacePlumeKind::WaterSpray {
            self.water_wakes.push(SwoopWaterWake {
                world_xy: [pos.x, pos.y],
                time_s: self.clock_s,
                strength: 1.85,
                radius_m: 6.5,
            });
        }

        // Dynamic blazing orange explosion light & authentic KOTOR II fragmentation explosion SFX!
        self.push_light_pulse(boom + Vec3::Z * 0.8, Vec3::new(1.0, 0.45, 0.10), 16.0, 0.72);
        sound_calls::push(Call::OneShot {
            sound: SFX_SWOOP_EXPLOSION.to_string(),
            at: boom.to_array(),
            group: SWOOP_SFX_GROUP,
            pitch: 0.90 + self.next_rand01() * 0.12,
        });
    }

    fn emit_rider_position_sync(&mut self, idx: usize) {
        let r = &self.riders[idx];
        if r.rider_resolved {
            return;
        }
        if let Some(sim_id) = r.rider_sim_id {
            self.sim_events.push(SwoopSimSyncEvent::CreaturePositionSync {
                sim_id,
                pos: r.pos,
                facing: r.yaw,
            });
        }
    }

    fn silence_rider_audio(&mut self, idx: usize) {
        if self.riders[idx].last_audio_volume > 0 {
            let ch = SWOOP_ENGINE_CH_BASE + (self.riders[idx].slot_id as u32);
            self.riders[idx].last_audio_volume = 0;
            sound_calls::push(Call::Loop2d {
                channel: ch,
                sound: None,
                group: SWOOP_SFX_GROUP,
                volume: 0,
                pitch_scale: 1.0,
            });
        }
    }

    fn stop_all_audio_loops(&mut self) {
        for idx in 0..self.riders.len() {
            self.silence_rider_audio(idx);
        }
        for slot in 0..MAX_ACTIVE_SWOOPS {
            sound_calls::push(Call::Loop2d {
                channel: SWOOP_ENGINE_CH_BASE + (slot as u32),
                sound: None,
                group: SWOOP_SFX_GROUP,
                volume: 0,
                pitch_scale: 1.0,
            });
        }
    }

    // ------------------------------------------------------------------------
    // Particle & Light Spawn Helpers
    // ------------------------------------------------------------------------

    fn spawn_surface_plume_burst(
        &mut self,
        ground_pos: Vec3,
        bike_vel: Vec3,
        kind: SurfacePlumeKind,
        count: usize,
    ) {
        let aft = -bike_vel.truncate().normalize_or(Vec2::Y);
        let right = Vec2::new(-aft.y, aft.x);
        for _ in 0..count {
            let side = (self.next_rand01() - 0.5) * 2.0;
            let (out_spd, up_spd, life, grav, drag) = match kind {
                SurfacePlumeKind::WaterSpray => (
                    2.6 + self.next_rand01() * 3.8,
                    3.2 + self.next_rand01() * 3.4,
                    0.55 + self.next_rand01() * 0.35,
                    7.8,
                    1.6,
                ),
                SurfacePlumeKind::SandDust => (
                    2.0 + self.next_rand01() * 3.0,
                    1.6 + self.next_rand01() * 2.2,
                    0.95 + self.next_rand01() * 0.50,
                    1.2,
                    2.1,
                ),
                SurfacePlumeKind::TurfDust => (
                    1.7 + self.next_rand01() * 2.6,
                    1.4 + self.next_rand01() * 1.9,
                    0.85 + self.next_rand01() * 0.45,
                    1.4,
                    2.2,
                ),
            };
            let v_xy = aft * (out_spd * 0.75) + right * (side * out_spd);
            let p = ground_pos + Vec3::new(side * 0.35, (self.next_rand01() - 0.5) * 0.35, 0.05);
            let sp = SimParticle {
                pos: p,
                prev: p,
                vel: Vec3::new(v_xy.x, v_xy.y, up_spd),
                age: 0.0,
                life,
                rot: self.next_rand01() * TAU,
                rot_vel: (self.next_rand01() - 0.5) * 3.2,
                gravity: grav,
                drag,
            };
            match kind {
                SurfacePlumeKind::WaterSpray => push_capped(&mut self.water_particles, sp),
                SurfacePlumeKind::SandDust => push_capped(&mut self.sand_particles, sp),
                SurfacePlumeKind::TurfDust => push_capped(&mut self.turf_particles, sp),
            }
        }
    }

    fn spawn_impact_sparks(&mut self, origin: Vec3, bias_dir: Vec3, count: usize) {
        let bias = bias_dir.normalize_or(Vec3::Z);
        for _ in 0..count {
            let dir = (self.rand_hemisphere_dir() + bias * 0.55).normalize_or(Vec3::Z);
            let spd = 4.5 + self.next_rand01() * 9.5;
            let life = 0.25 + self.next_rand01() * 0.32;
            let sp = SimParticle {
                pos: origin,
                prev: origin - dir * 0.15,
                vel: dir * spd,
                age: 0.0,
                life,
                rot: 0.0,
                rot_vel: 0.0,
                gravity: 9.2,
                drag: 1.4,
            };
            push_capped(&mut self.spark_particles, sp);
        }
    }

    fn spawn_crash_trail_smoke(&mut self, origin: Vec3) {
        let off = self.rand_vec3(0.22);
        let vx = (self.next_rand01() - 0.5) * 1.4;
        let vy = (self.next_rand01() - 0.5) * 1.4;
        let life = 1.15 + self.next_rand01() * 0.55;
        let rot = self.next_rand01() * TAU;
        let rot_vel = (self.next_rand01() - 0.5) * 2.0;
        let sp = SimParticle {
            pos: origin + off,
            prev: origin,
            vel: Vec3::new(vx, vy, 2.4),
            age: 0.0,
            life,
            rot,
            rot_vel,
            gravity: -0.4,
            drag: 1.2,
        };
        push_capped(&mut self.smoke_particles, sp);
    }

    fn push_light_pulse(&mut self, pos: Vec3, color: Vec3, radius: f32, max_age_s: f32) {
        if self.light_pulses.len() >= self.light_pool_indices.len().max(4) {
            self.light_pulses.remove(0);
        }
        self.light_pulses.push(DynamicLightPulse {
            pos,
            color,
            radius,
            age_s: 0.0,
            max_age_s,
        });
    }

    fn clear_all_particles(&mut self) {
        self.sand_particles.clear();
        self.water_particles.clear();
        self.turf_particles.clear();
        self.thruster_particles.clear();
        self.spark_particles.clear();
        self.fire_particles.clear();
        self.smoke_particles.clear();
    }

    fn init_scene_vfx_pools(&mut self, scene: &mut Scene) {
        // 1. Pooled 3D volumetric crimson laser bolts (dual crossed glowing planes + white core!)
        let bolt_geom = build_laser_bolt_geometry(1.65, 0.085);
        let bolt_mat = Material {
            blending: Blend::Additive,
            diffuse: Vec3::new(1.0, 0.20, 0.14),
            ambient: Vec3::new(1.0, 0.20, 0.14),
            self_illum: Vec3::new(1.0, 0.22, 0.15),
            alpha: 0.95,
            two_sided: true,
            receive_sun_shadow: false,
            ..Material::default()
        };
        for i in 0..LASER_BOLT_POOL_LEN {
            let placed = make_placed(ObjectKind::Placeable, format!("__pr_swoop_bolt_{i}"), [0.0; 3], 0.0, String::new());
            let inst = scene.add_synthetic_item(
                &format!("__pr_swoop_bolt_{i}"),
                placed,
                bolt_geom.clone(),
                bolt_mat.clone(),
                false,
                true,
                false,
            );
            scene.instances[inst].hidden = true;
            self.bolt_pool_insts.push(inst);
        }

        // 2. Pooled crimson telegraph muzzle-charge glow orbs
        let glow_geom = build_laser_bolt_geometry(0.32, 0.14);
        let glow_mat = Material {
            blending: Blend::Additive,
            diffuse: Vec3::new(1.0, 0.35, 0.18),
            ambient: Vec3::new(1.0, 0.35, 0.18),
            self_illum: Vec3::new(1.0, 0.38, 0.18),
            alpha: 0.88,
            two_sided: true,
            receive_sun_shadow: false,
            ..Material::default()
        };
        for i in 0..TELEGRAPH_GLOW_POOL_LEN {
            let placed = make_placed(ObjectKind::Placeable, format!("__pr_swoop_glow_{i}"), [0.0; 3], 0.0, String::new());
            let inst = scene.add_synthetic_item(
                &format!("__pr_swoop_glow_{i}"),
                placed,
                glow_geom.clone(),
                glow_mat.clone(),
                false,
                true,
                false,
            );
            scene.instances[inst].hidden = true;
            self.telegraph_pool_insts.push(inst);
        }

        // 3. Dedicated invisible world-origin anchor owning all 7 live 3D `SceneEmitter`s
        let anchor_placed = make_placed(ObjectKind::Placeable, "__pr_swoop_vfx_anchor".into(), [0.0; 3], 0.0, String::new());
        let anchor_inst = scene.add_synthetic_item(
            "__pr_swoop_vfx_anchor",
            anchor_placed,
            Geometry::default(),
            Material::default(),
            false,
            true,
            false,
        );
        let soft_puff = Rc::new(build_soft_radial_texture("pr_swoop_puff", 64, 1.8));
        let crisp_drop = Rc::new(build_soft_radial_texture("pr_swoop_spray", 64, 2.6));
        let hot_spark = Rc::new(build_soft_radial_texture("pr_swoop_spark", 32, 3.2));

        self.emitters = EmitterIndices {
            anchor_inst: Some(anchor_inst),
            sand_dust: Some(add_managed_emitter(
                scene,
                anchor_inst,
                soft_puff.clone(),
                ParticleBlend::Normal,
                Render::Normal,
                [0.84, 0.74, 0.52],
                [0.78, 0.68, 0.46],
                [0.70, 0.60, 0.40],
                [0.64, 0.46, 0.0],
                [0.62, 1.55, 2.35],
                1.20,
            )),
            water_spray: Some(add_managed_emitter(
                scene,
                anchor_inst,
                crisp_drop.clone(),
                ParticleBlend::Normal,
                Render::Normal,
                [0.72, 0.86, 0.88],
                [0.44, 0.78, 0.84],
                [0.80, 0.86, 0.88],
                [0.74, 0.52, 0.0],
                [0.48, 1.24, 1.78],
                0.85,
            )),
            turf_dust: Some(add_managed_emitter(
                scene,
                anchor_inst,
                soft_puff.clone(),
                ParticleBlend::Normal,
                Render::Normal,
                [0.68, 0.62, 0.46],
                [0.60, 0.54, 0.40],
                [0.52, 0.47, 0.34],
                [0.58, 0.38, 0.0],
                [0.52, 1.28, 1.92],
                1.05,
            )),
            thruster: Some(add_managed_emitter(
                scene,
                anchor_inst,
                hot_spark.clone(),
                ParticleBlend::Lighten,
                Render::MotionBlur,
                [0.70, 0.96, 1.00],
                [0.24, 0.74, 0.98],
                [0.10, 0.32, 0.82],
                [0.85, 0.45, 0.0],
                [0.18, 0.14, 0.06],
                0.18,
            )),
            sparks: Some(add_managed_emitter(
                scene,
                anchor_inst,
                hot_spark.clone(),
                ParticleBlend::Lighten,
                Render::MotionBlur,
                [1.00, 0.94, 0.68],
                [1.00, 0.52, 0.14],
                [0.86, 0.18, 0.04],
                [0.96, 0.72, 0.0],
                [0.12, 0.09, 0.04],
                0.45,
            )),
            explosion_fire: Some(add_managed_emitter(
                scene,
                anchor_inst,
                soft_puff.clone(),
                ParticleBlend::Lighten,
                Render::Normal,
                [1.00, 0.92, 0.60],
                [1.00, 0.46, 0.10],
                [0.72, 0.12, 0.03],
                [0.94, 0.66, 0.0],
                [0.85, 2.45, 3.60],
                0.90,
            )),
            explosion_smoke: Some(add_managed_emitter(
                scene,
                anchor_inst,
                soft_puff,
                ParticleBlend::Normal,
                Render::Normal,
                [0.16, 0.14, 0.13],
                [0.11, 0.10, 0.10],
                [0.08, 0.08, 0.08],
                [0.64, 0.44, 0.0],
                [0.95, 2.50, 3.85],
                2.0,
            )),
        };

        // 4. Pooled dynamic lights for laser muzzle flashes & fiery crash explosions
        for _ in 0..4 {
            let l_idx = scene.lights.len();
            scene.lights.push(Light {
                position: Vec3::ZERO,
                colour: Vec3::ZERO,
                plain: Vec3::ZERO,
                radius: 0.0,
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
                owner: anchor_inst,
                node: None,
                base: (Vec3::ZERO, 0.0, 1.0),
                flare_radius: 0.0,
                flares: Vec::new(),
            });
            self.light_pool_indices.push(l_idx);
        }
    }

    // Deterministic Xorshift32 PRNG helpers
    fn next_rand01(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32) / (u32::MAX as f32)
    }

    fn rand_vec3(&mut self, scale: f32) -> Vec3 {
        Vec3::new(
            (self.next_rand01() * 2.0 - 1.0) * scale,
            (self.next_rand01() * 2.0 - 1.0) * scale,
            (self.next_rand01() * 2.0 - 1.0) * scale,
        )
    }

    fn rand_hemisphere_dir(&mut self) -> Vec3 {
        let az = self.next_rand01() * TAU;
        let z = 0.15 + self.next_rand01() * 0.85;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(az.cos() * r, az.sin() * r, z)
    }
}

// ============================================================================
// 7. Pure Geometry, Particle & Math Helpers
// ============================================================================

fn make_placed(
    kind: ObjectKind,
    model: String,
    position: [f32; 3],
    facing: f32,
    template: String,
) -> Placed {
    Placed {
        kind,
        object: None,
        model,
        position,
        facing,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template,
    }
}

fn spawn_swoop_glb_instance(scene: &mut Scene, pos: Vec3, facing: f32) -> usize {
    let placed = make_placed(
        ObjectKind::Placeable,
        SWOOP_GLB_RESREF.to_string(),
        pos.to_array(),
        facing,
        SWOOP_GLB_RESREF.to_string(),
    );
    scene.add_synthetic_item(
        SWOOP_GLB_RESREF,
        placed,
        Geometry::default(),
        Material::default(),
        false,
        true,
        true,
    )
}

/// Builds a crisp crossed-quad 3D laser bolt mesh along local `+Y` (centered at origin).
fn build_laser_bolt_geometry(length: f32, half_width: f32) -> Geometry {
    let hl = length * 0.5;
    let hw = half_width;
    let positions = vec![
        // Horizontal blade
        [-hw, -hl, 0.0],
        [hw, -hl, 0.0],
        [hw, hl, 0.0],
        [-hw, hl, 0.0],
        // Vertical blade
        [0.0, -hl, -hw],
        [0.0, -hl, hw],
        [0.0, hl, hw],
        [0.0, hl, -hw],
    ];
    let normals = vec![
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ];
    let uv0 = vec![
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
    ];
    let uv1 = uv0.clone();
    let indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
    Geometry {
        positions,
        normals,
        uv0,
        uv1,
        indices,
    }
}

/// Generates a soft procedural circular radial puff/spray/spark RGBA8 `LoadedTexture`.
fn build_soft_radial_texture(name: &str, size: u32, falloff_pow: f32) -> LoadedTexture {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let half = (size as f32) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5 - half) / half;
            let dy = (y as f32 + 0.5 - half) / half;
            let r = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
            let a = (1.0 - r).powf(falloff_pow);
            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = 255;
            rgba[idx + 1] = 255;
            rgba[idx + 2] = 255;
            rgba[idx + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    make_rgba_loaded_texture(name, size, size, rgba)
}

#[allow(clippy::too_many_arguments)]
fn add_managed_emitter(
    scene: &mut Scene,
    anchor_inst: usize,
    texture: Rc<LoadedTexture>,
    blend: ParticleBlend,
    render: Render,
    col_start: [f32; 3],
    col_mid: [f32; 3],
    col_end: [f32; 3],
    alphas: [f32; 3],
    sizes: [f32; 3],
    life_exp: f32,
) -> usize {
    let def = EmitterDef {
        update: Update::Explosion, // `detonate == false` -> Scene::step_particles won't auto-birth
        render,
        blend,
        spawn_type: 0,
        flags: 0,
        grid: (1, 1),
        texture: texture.name.clone(),
        chunk: None,
        two_sided: true,
        looping: false,
        render_order: 2,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    };
    let mut vals = Values::default();
    vals.set(key::BIRTHRATE, &[0.0]);
    vals.set(key::LIFE_EXP, &[life_exp.max(0.05)]);
    vals.set(key::COLOR_START, &col_start);
    vals.set(key::COLOR_MID, &col_mid);
    vals.set(key::COLOR_END, &col_end);
    vals.set(key::ALPHA_START, &[alphas[0]]);
    vals.set(key::ALPHA_MID, &[alphas[1]]);
    vals.set(key::ALPHA_END, &[alphas[2]]);
    vals.set(key::SIZE_START, &[sizes[0]]);
    vals.set(key::SIZE_MID, &[sizes[1]]);
    vals.set(key::SIZE_END, &[sizes[2]]);
    vals.set(key::PERCENT_START, &[0.0]);
    vals.set(key::PERCENT_MID, &[45.0]);
    vals.set(key::PERCENT_END, &[100.0]);

    let mut emitter = Emitter::new(def, vals);
    emitter.placed = true;
    emitter.radius = 5000.0;

    let idx = scene.emitters.len();
    scene.emitters.push(SceneEmitter {
        instance: anchor_inst,
        node: 0,
        emitter,
        texture: Some(texture),
        fogged: blend != ParticleBlend::Lighten,
        anim_time: None,
        target: None,
    });
    idx
}

fn sync_emitter_particles(scene: &mut Scene, emitter_idx: Option<usize>, src: &[SimParticle]) {
    let Some(ei) = emitter_idx else { return };
    let Some(slot) = scene.emitters.get_mut(ei) else { return };
    let life_exp = slot.emitter.values.get(key::LIFE_EXP).max(0.05);
    slot.emitter.particles.clear();
    slot.emitter.particles.reserve(src.len());
    for sp in src {
        let norm_age = ((sp.age / sp.life.max(0.01)) * life_exp).clamp(0.0, life_exp * 0.999);
        slot.emitter.particles.push(Particle {
            pos: sp.pos,
            rot: sp.rot,
            prev: sp.prev,
            dir: sp.vel.normalize_or(Vec3::Z),
            vel: sp.vel,
            age: norm_age,
            q: Quat::IDENTITY,
            ..Particle::default()
        });
    }
}

fn push_capped(vec: &mut Vec<SimParticle>, p: SimParticle) {
    if vec.len() >= MAX_PARTICLES_PER_EMITTER {
        vec.remove(0);
    }
    vec.push(p);
}

fn step_particle_vec(vec: &mut Vec<SimParticle>, dt: f32) {
    vec.retain_mut(|p| {
        p.prev = p.pos;
        p.vel.z -= p.gravity * dt;
        let damp = (1.0 - p.drag * dt).clamp(0.1, 1.0);
        p.vel *= damp;
        p.pos += p.vel * dt;
        p.rot += p.rot_vel * dt;
        p.age += dt;
        p.age < p.life
    });
}

fn compute_party_centroid(party: &[SwoopPartyMemberSnap]) -> Option<Vec3> {
    let mut sum = Vec3::ZERO;
    let mut n = 0u32;
    for p in party {
        if p.alive {
            sum += p.position;
            n += 1;
        }
    }
    (n > 0).then(|| sum / (n as f32))
}

fn point_segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-6 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn angle_delta(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

#[inline]
fn lerp_angle(from: f32, to: f32, t: f32) -> f32 {
    from + angle_delta(from, to) * t
}

// ============================================================================
// 8. Comprehensive Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn test_scene_with_mercs() -> (Scene, Vec<usize>) {
        let mut scene = Scene::blank();
        let mut insts = Vec::new();
        for i in 0..4 {
            let placed = make_placed(
                ObjectKind::Creature,
                format!("g_mandalor00{i}"),
                [375.0 + i as f32 * 2.0, 248.0, 93.4],
                0.0,
                format!("g_mandalor00{i}"),
            );
            let idx = scene.add_synthetic_item(
                &format!("merc_{i}"),
                placed,
                Geometry::default(),
                Material::default(),
                false,
                true,
                true,
            );
            insts.push(idx);
        }
        (scene, insts)
    }

    #[test]
    fn spline_smoothness_curvature_and_banking_roll_angles() {
        for (name, pts) in [
            ("Corridor A Beach/Shallows", CORRIDOR_A_BEACH_SHALLOWS),
            ("Corridor B Camp #2 Sweep", CORRIDOR_B_CAMP2_SWEEP),
            ("Corridor C Plateau Outpost", CORRIDOR_C_PLATEAU_OUTPOST),
        ] {
            let spline = ClosedCatmullRom::from_points(pts);
            assert!(
                spline.total_length > 65.0,
                "{name} should be a full flight loop (got {:.1} m)",
                spline.total_length
            );

            let mut prev = spline.sample_at_distance(0.0);
            let mut max_bank = 0.0f32;
            let mut max_tan_step = 0.0f32;
            let steps = 160;
            for i in 1..=steps {
                let s = (i as f32 / steps as f32) * spline.total_length;
                let cur = spline.sample_at_distance(s);
                let tan_dot = prev.tangent.truncate().normalize().dot(cur.tangent.truncate().normalize());
                max_tan_step = max_tan_step.max(1.0 - tan_dot);
                let bank = compute_bank_roll_rad(15.5, cur.curvature_xy).abs();
                max_bank = max_bank.max(bank);
                assert!(bank <= 0.681, "{name} banking roll {bank:.3} rad must stay within +/-39 deg");
                // Every sample on certified 231tel corridors must clear boulders Cylinder01 & Cylinder03!
                assert!(
                    obstacle_clearance_231tel(cur.pos.truncate()) > -2.5,
                    "{name} sample {:?} clips boulder obstacle!",
                    cur.pos
                );
                prev = cur;
            }
            assert!(
                max_tan_step < 0.05,
                "{name} spline tangent must remain C1-smooth (max 1-dot = {max_tan_step:.4})"
            );
            assert!(
                max_bank > 0.14,
                "{name} turns must generate noticeable banking lean (max_bank = {max_bank:.3} rad)"
            );
        }
    }

    #[test]
    fn hover_height_tracking_at_0_9m_over_terrain_and_water() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        assert!(state.is_enabled());
        // 3 Camp #2 enemy speeders (Camp #1 `swpbike002` at [257.54,195.37,110.35] reserved for `@party-speeder`!)
        assert_eq!(state.available_parked_swoops().len(), 3);

        let sim_id = 0x1001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 0, Vec3::new(374.0, 246.0, 93.4), &mut scene));
        assert!(state.is_creature_mounted(sim_id));

        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: Vec3::new(380.0, 285.0, 94.1),
            party_engaged_in_combat: true,
            paused: false,
            party: vec![SwoopPartyMemberSnap {
                sim_id: 0x0001,
                position: Vec3::new(380.0, 285.0, 94.1),
                velocity: Vec3::ZERO,
                alive: true,
                wielding_saber: true,
            }],
            creatures: vec![SwoopCreatureSnap {
                sim_id,
                scene_inst: merc_insts[0],
                tag: "231_merc01".into(),
                template: "g_mandalor002".into(),
                position: Vec3::new(374.0, 246.0, 93.4),
                current_hp: 45,
                max_hp: 45,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            external_mount_ai_active: true,
            ..SwoopUpdateContext::default()
        };

        // Advance past launch into steady flight (3.0 s) and confirm hover altitude tracks ~0.90 m!
        for _ in 0..90 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            state.render(&mut scene);
        }
        let (pos, hover_alt, _roll, _plume) = state.rider_telemetry(sim_id).expect("mounted rider telemetry");
        assert!(pos.is_finite());
        assert!(
            (hover_alt - SWOOP_HOVER_HEIGHT_M).abs() < 0.22,
            "hover altitude {hover_alt:.3} m must track ~{SWOOP_HOVER_HEIGHT_M:.2} m smoothly"
        );
    }

    #[test]
    fn sand_vs_water_vs_turf_plume_classification_and_wakes() {
        // Explicit walkmesh material IDs from `@scout` #21/#23
        assert_eq!(
            classify_surface_plume(Vec3::new(380.0, 304.0, 94.10), Some(13), CANONICAL_WATER_LEVEL_Z),
            SurfacePlumeKind::WaterSpray,
            "surfacemat 13 (231tel wading bay) must produce turquoise/white WaterSpray"
        );
        assert_eq!(
            classify_surface_plume(Vec3::new(365.0, 288.0, 94.05), Some(1), CANONICAL_WATER_LEVEL_Z),
            SurfacePlumeKind::SandDust,
            "surfacemat 1 on beach (Z < 100) must produce sunlit SandDust"
        );
        assert_eq!(
            classify_surface_plume(Vec3::new(250.0, 200.0, 110.6), Some(1), CANONICAL_WATER_LEVEL_Z),
            SurfacePlumeKind::TurfDust,
            "surfacemat 1 on upper crash crater (Z > 100) must produce TurfDust"
        );
        assert_eq!(
            classify_surface_plume(Vec3::new(360.0, 260.0, 93.5), Some(3), CANONICAL_WATER_LEVEL_Z),
            SurfacePlumeKind::TurfDust,
            "surfacemat 3 (grass) must produce TurfDust"
        );

        // Drive a mounted bike all the way around Corridor A (crosses beach sand AND coastal shallows!)
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        let sim_id = 0x2001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 0, Vec3::new(373.5, 245.5, 93.4), &mut scene));

        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: Vec3::new(378.0, 296.0, 94.12),
            party_engaged_in_combat: true,
            paused: false,
            party: vec![SwoopPartyMemberSnap {
                sim_id: 1,
                position: Vec3::new(378.0, 296.0, 94.12),
                velocity: Vec3::ZERO,
                alive: true,
                wielding_saber: false,
            }],
            creatures: vec![SwoopCreatureSnap {
                sim_id,
                scene_inst: merc_insts[0],
                tag: "231_merc01".into(),
                template: "g_mandalor002".into(),
                position: Vec3::new(373.5, 245.5, 93.4),
                current_hp: 50,
                max_hp: 50,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            external_mount_ai_active: true,
            ..SwoopUpdateContext::default()
        };

        let mut saw_sand = false;
        let mut saw_water = false;
        let mut total_wakes = 0usize;
        for _ in 0..420 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            state.render(&mut scene);
            let (sand_n, water_n, _, _, _) = state.particle_counts();
            if sand_n > 0 {
                saw_sand = true;
            }
            if water_n > 0 {
                saw_water = true;
            }
            total_wakes += state.drain_water_ripples().len();
        }
        assert!(saw_sand, "Corridor A swoop pass must kick up sunlit beach SandDust plumes");
        assert!(saw_water, "Corridor A swoop pass must kick up turquoise/white WaterSpray plumes");
        assert!(total_wakes > 0, "skimming over coastal shallows must emit SwoopWaterWake events for GPU ripples");
    }

    #[test]
    fn telegraphed_strafe_firing_arc_and_doppler_audio() {
        // Verify Doppler pitch increases on approach and drops on recede
        let (vol_near, pitch_approach) = compute_engine_audio_params(
            Vec3::new(370.0, 290.0, 95.0),
            Vec3::new(16.0, 0.0, 0.0),
            Vec3::new(385.0, 290.0, 94.1),
        );
        let (_vol_recede, pitch_recede) = compute_engine_audio_params(
            Vec3::new(400.0, 290.0, 95.0),
            Vec3::new(16.0, 0.0, 0.0),
            Vec3::new(385.0, 290.0, 94.1),
        );
        assert!(vol_near > 50, "nearby swoop engine must be clearly audible");
        assert!(
            pitch_approach > pitch_recede + 0.15,
            "Doppler pass-by pitch must drop from approach ({pitch_approach:.3}) to recede ({pitch_recede:.3})"
        );

        // Verify twin red laser salvos fire during a beach strafing run toward the party
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        let sim_id = 0x3001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 0, Vec3::new(373.2, 245.2, 93.4), &mut scene));

        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: Vec3::new(386.0, 286.0, 94.0),
            party_engaged_in_combat: true,
            paused: false,
            party: vec![SwoopPartyMemberSnap {
                sim_id: 1,
                position: Vec3::new(386.0, 286.0, 94.0),
                velocity: Vec3::ZERO,
                alive: true,
                wielding_saber: true,
            }],
            creatures: vec![SwoopCreatureSnap {
                sim_id,
                scene_inst: merc_insts[0],
                tag: "231_cmerc03".into(),
                template: "g_mandalor004".into(),
                position: Vec3::new(373.2, 245.2, 93.4),
                current_hp: 50,
                max_hp: 50,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            external_mount_ai_active: true,
            ..SwoopUpdateContext::default()
        };

        let mut max_bolts_in_flight = 0usize;
        for _ in 0..360 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            state.render(&mut scene);
            max_bolts_in_flight = max_bolts_in_flight.max(state.active_laser_bolts().len());
        }
        assert!(
            max_bolts_in_flight >= 2,
            "strafing swoop must fire twin red laser cannon bursts (saw max {max_bolts_in_flight} bolts)"
        );
    }

    #[test]
    fn force_push_dismounts_rider_onto_valid_walkmesh_and_crashes_bike() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        let sim_id = 0x4001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 0, Vec3::new(373.2, 245.2, 93.4), &mut scene));
        assert!(scene.instances[merc_insts[0]].external_control);

        let bike_pos = state.rider_telemetry(sim_id).unwrap().0;
        let push_origin = bike_pos - Vec3::new(4.0, 0.0, 0.0);
        let dismounted = state.on_force_push(push_origin, Vec3::X, 10.0, 0.35, 6.0, &mut scene, None);

        assert_eq!(dismounted, vec![sim_id]);
        assert!(!state.is_creature_mounted(sim_id), "Force Push must immediately dismount rider");
        assert!(
            !scene.instances[merc_insts[0]].external_control,
            "Force Push dismount must restore normal ground combat control"
        );
        assert!(state.has_crashed_swoop(), "unmanned swoop must enter crash-slide after Force Push");

        let events = state.drain_sim_events();
        let dm = events.iter().find_map(|e| match *e {
            SwoopSimSyncEvent::CreatureDismounted { sim_id: s, land_pos, knocked_down, stunned_s, .. }
                if s == sim_id =>
            {
                Some((land_pos, knocked_down, stunned_s))
            }
            _ => None,
        });
        let (land_pos, knocked_down, stunned_s) = dm.expect("CreatureDismounted event must fire");
        assert!(knocked_down && stunned_s >= 1.5);
        assert!(
            obstacle_clearance_231tel(land_pos.truncate()) >= -0.5,
            "dismounted rider must land clear of boulders (land_pos = {land_pos:?})"
        );
        // Defense-in-depth remount cooldown blocks immediate spam remount
        assert!(!state.try_request_mount(sim_id, merc_insts[0], 1, Vec3::new(384.0, 252.0, 93.4), &mut scene));
    }

    #[test]
    fn damage_wobble_crash_explosion_and_quest_safe_death_sync() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        let sim_id = 0x5001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 1, Vec3::new(384.0, 251.5, 93.5), &mut scene));

        // 1. Non-fatal hit produces wobble + impact sparks while rider stays mounted
        let resp1 = state.on_creature_damaged(
            sim_id,
            12,
            Vec3::new(380.0, 250.0, 94.0),
            38,
            50,
            &mut scene,
            None,
        );
        assert_eq!(resp1, SwoopHitResponse::Wobbled);
        assert_eq!(state.rider_bike_hp(sim_id), Some((DEFAULT_SWOOP_BIKE_HP - 12, DEFAULT_SWOOP_BIKE_HP)));
        assert!(state.is_creature_mounted(sim_id));
        assert!(state.particle_counts().2 >= 10, "hit must emit metallic impact sparks");

        // 2. Fatal hit destroys swoop & emits quest-safe CreatureKilled on valid ground (no orphan immortal merc!)
        let resp2 = state.on_creature_damaged(
            sim_id,
            40,
            Vec3::new(380.0, 250.0, 94.0),
            0,
            50,
            &mut scene,
            None,
        );
        assert_eq!(resp2, SwoopHitResponse::CrashDestroyed);
        assert!(!state.is_creature_mounted(sim_id));
        assert!(!scene.instances[merc_insts[0]].external_control);

        let killed_ev = state.drain_sim_events().into_iter().find_map(|e| match e {
            SwoopSimSyncEvent::CreatureKilled { sim_id: s, death_pos, caused_by_crash, .. }
                if s == sim_id =>
            {
                Some((death_pos, caused_by_crash))
            }
            _ => None,
        });
        let (death_pos, caused_by_crash) = killed_ev.expect("CreatureKilled MUST be emitted for sim sync");
        assert!(caused_by_crash);
        assert!(death_pos.is_finite());

        // 3. Step through crash-slide until detonation -> fiery explosion fireball + smoke MUST erupt!
        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: death_pos,
            ..SwoopUpdateContext::default()
        };
        for _ in 0..35 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            state.render(&mut scene);
        }
        let (_, _, sparks, fire, smoke) = state.particle_counts();
        assert!(fire > 0, "crash explosion must spawn fiery fireball particles");
        assert!(smoke > 0, "crash explosion must spawn dark billowing smoke particles");
        assert!(sparks > 0, "crash explosion must spawn blazing radial sparks");

        // 4. Verify quest-critical bounty hunters & story NPCs are NEVER eligible for swoop mounting!
        assert!(!is_swoop_eligible_mercenary("rod_killer", "rod_killer"));
        assert!(!is_swoop_eligible_mercenary("dev_killer", "dev_killer"));
        assert!(!is_swoop_eligible_mercenary("BaoDur", "p_baodur"));
        assert!(!is_swoop_eligible_mercenary("231_mercdm", "231_mercdm"));
        assert!(!is_swoop_eligible_mercenary("c_cannok01", "c_cannok1"));
        assert!(is_swoop_eligible_mercenary("231_merc01", "g_mandalor002"));
        assert!(is_swoop_eligible_mercenary("231_cmerc03", "g_mandalor004"));
        assert!(is_swoop_eligible_mercenary("merc_rep1", "merc_rep1"));
    }

    #[test]
    fn orphan_sim_death_watchdog_prevents_immortal_mounted_mercenary() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        let sim_id = 0x6001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 2, Vec3::new(376.5, 257.0, 93.4), &mut scene));
        assert!(state.is_creature_mounted(sim_id));

        // Simulate external sim death (e.g. Force Lightning / script / companion blaster bypassing on_creature_damaged)
        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: Vec3::new(374.0, 258.0, 93.5),
            party_engaged_in_combat: true,
            creatures: vec![SwoopCreatureSnap {
                sim_id,
                scene_inst: merc_insts[0],
                tag: "231_merc01".into(),
                template: "g_mandalor002".into(),
                position: Vec3::new(376.5, 257.0, 93.4),
                current_hp: 0,
                max_hp: 45,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            ..SwoopUpdateContext::default()
        };
        state.update(1.0 / 30.0, &ctx, &mut scene, None);
        assert!(!state.is_creature_mounted(sim_id), "watchdog must crash/release bike when sim creature dies");
        assert!(!scene.instances[merc_insts[0]].external_control);
        assert!(
            state
                .drain_sim_events()
                .iter()
                .any(|e| matches!(e, SwoopSimSyncEvent::CreatureKilled { sim_id: s, .. } if *s == sim_id)),
            "watchdog must emit CreatureKilled sync event"
        );
    }

    #[test]
    fn mount_request_guards_double_claim_and_active_cap() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);

        // Out-of-range claim rejected
        assert!(!state.try_request_mount(101, merc_insts[0], 0, Vec3::new(200.0, 200.0, 93.4), &mut scene));
        // Valid claim succeeds
        assert!(state.try_request_mount(101, merc_insts[0], 0, Vec3::new(374.0, 246.0, 93.4), &mut scene));
        // Double-claim same bike or same rider rejected
        assert!(!state.try_request_mount(102, merc_insts[1], 0, Vec3::new(374.0, 246.0, 93.4), &mut scene));
        assert!(!state.try_request_mount(101, merc_insts[0], 1, Vec3::new(384.0, 251.0, 93.4), &mut scene));
        // Up to MAX_ACTIVE_SWOOPS (3) succeeds, 4th rejected cleanly
        assert!(state.try_request_mount(102, merc_insts[1], 1, Vec3::new(384.0, 251.5, 93.4), &mut scene));
        assert!(state.try_request_mount(103, merc_insts[2], 2, Vec3::new(376.5, 257.0, 93.4), &mut scene));
        assert!(!state.try_request_mount(104, merc_insts[3], 3, Vec3::new(257.0, 195.5, 110.3), &mut scene));
        assert!(state.available_parked_swoops().is_empty());
    }

    #[test]
    fn retail_231tel_walkmesh_corridors_plumes_and_dismount_safety() {
        let Some(game) = crate::steam_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Ok(mut res) = crate::resources::Resources::new(
            &game,
            Some("231tel"),
            crate::resources::DEFAULT_TEXTURE_PACK,
        ) else {
            return;
        };
        let Ok(area) = crate::area::Area::load(&mut res, "231tel", false) else {
            return;
        };
        let Ok(wm_area) = crate::walk::load(&mut res, &area.layout) else {
            return;
        };
        let wm = &wm_area;

        // 1. Verify Corridor A hits real `231tel` SandDust (mat 1) AND WaterSpray (mat 13) on walkable faces!
        let corr_a = ClosedCatmullRom::from_points(CORRIDOR_A_BEACH_SHALLOWS);
        let mut saw_sand = false;
        let mut saw_water = false;
        let mut walkable_hits = 0usize;
        for i in 0..96 {
            let s = (i as f32 / 96.0) * corr_a.total_length;
            let p = corr_a.sample_at_distance(s).pos;
            let (surf_z, mat) = sample_ground_surface(p.x, p.y, p.z, CANONICAL_WATER_LEVEL_Z, Some(wm));
            if tsl_walkmesh::position_walkable(wm, [p.x, p.y, surf_z], |m| Some(wm.materials.walk(m)))
                .unwrap_or(false)
            {
                walkable_hits += 1;
            }
            match classify_surface_plume(Vec3::new(p.x, p.y, surf_z), mat, CANONICAL_WATER_LEVEL_Z) {
                SurfacePlumeKind::SandDust => saw_sand = true,
                SurfacePlumeKind::WaterSpray => saw_water = true,
                SurfacePlumeKind::TurfDust => {}
            }
        }
        assert!(
            walkable_hits >= 92,
            "Corridor A must stay on real walkable 231tel WOK ({walkable_hits}/96 walkable)"
        );
        assert!(saw_sand, "Corridor A must pass over real 231tel mat 1 beach sand");
        assert!(saw_water, "Corridor A must pass over real 231tel mat 13 coastal shallows");

        // Verify Corridor B & C stay strictly walkable on real 231tel WOK too!
        for (cname, cpts) in [
            ("Corridor B", CORRIDOR_B_CAMP2_SWEEP),
            ("Corridor C", CORRIDOR_C_PLATEAU_OUTPOST),
        ] {
            let sp = ClosedCatmullRom::from_points(cpts);
            let mut ok_n = 0usize;
            for i in 0..64 {
                let p = sp.sample_at_distance((i as f32 / 64.0) * sp.total_length).pos;
                let (sz, _) = sample_ground_surface(p.x, p.y, p.z, CANONICAL_WATER_LEVEL_Z, Some(wm));
                if tsl_walkmesh::position_walkable(wm, [p.x, p.y, sz], |m| Some(wm.materials.walk(m)))
                    .unwrap_or(false)
                {
                    ok_n += 1;
                }
            }
            assert!(ok_n >= 60, "{cname} must stay on real walkable 231tel WOK ({ok_n}/64)");
        }

        // 2. Verify Force Push dismount into boulder `Cylinder01 (368.3, 232.3)` snaps to valid walkable ground!
        let snapped = find_nearest_valid_walkmesh_point(
            Vec3::new(368.3, 232.3, 94.0),
            Some(wm),
            Vec3::new(373.11, 245.18, 93.36),
        );
        assert!(
            tsl_walkmesh::position_walkable(wm, snapped.to_array(), |m| Some(wm.materials.walk(m)))
                .unwrap_or(false),
            "snapped dismount point {snapped:?} must be strictly walkable on real 231tel WOK!"
        );

        // 3. Verify Perfect Parry ram explosion throws the rider onto STRICTLY WALKABLE real 231tel WOK!
        {
            let (mut scene, merc_insts) = test_scene_with_mercs();
            let mut state = SwoopDrivebyState::new();
            state.init_for_module("231tel", &mut scene);
            let sim_id = 0x7701;
            let exile_pos = Vec3::new(374.5, 250.0, 93.4);
            assert!(state.try_request_mount(sim_id, merc_insts[0], 0, Vec3::new(373.5, 245.5, 93.4), &mut scene));
            assert!(state.trigger_ram_pass(0, 1, exile_pos));
            let outcome = state
                .on_ram_parry(0, true, exile_pos, &mut scene, Some(wm))
                .expect("Perfect Parry on live 231tel ram must succeed");
            assert!(outcome.bike_destroyed);
            let thrown_pos = outcome.thrown_rider_pos.expect("Perfect Parry must throw rider prone");
            assert!(
                tsl_walkmesh::position_walkable(wm, thrown_pos.to_array(), |m| Some(wm.materials.walk(m)))
                    .unwrap_or(false),
                "Perfect Parry thrown rider pos {thrown_pos:?} must be strictly walkable on real 231tel WOK!"
            );
            let prompt = state
                .active_finisher_prompt(exile_pos)
                .expect("thrown prone rider must immediately expose [Y] FINISHER! prompt");
            assert_eq!(prompt.label, SWOOP_FINISHER_PROMPT_LABEL);
            assert!(prompt.in_range, "Perfect Parry throw should land within sprint-finisher reach");
        }

        // 4. Verify EVERY retail SFX resref resolves to a non-empty WAV in retail `chitin.key`/`sounds.bif`!
        for sfx in [
            SFX_SWOOP_ENGINE_LOOP,
            SFX_SWOOP_HIT,
            SFX_SWOOP_LASER_SHOT,
            SFX_SWOOP_LASER_HIT,
            SFX_SWOOP_FORCE_PUSH,
            SFX_SWOOP_EXPLOSION,
            SFX_SWOOP_RAM_BOOST,
            SFX_SWOOP_PARRY_CLASH,
            SFX_SWOOP_PARRY_CRUNCH,
            SFX_SWOOP_FINISHER_EXEC,
        ] {
            let wav = res.read(sfx, "wav").ok().flatten();
            assert!(
                wav.as_ref().is_some_and(|b| !b.is_empty()),
                "retail SFX resref `{sfx}.wav` must exist in KOTOR II chitin.key / sounds.bif!"
            );
        }
    }

    #[test]
    fn ram_telegraph_window_and_standard_vs_perfect_parry_destroys_bike() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);

        let exile_pos = Vec3::new(376.0, 250.0, 93.4);
        let sim_a = 0x8001;
        let sim_b = 0x8002;
        assert!(state.try_request_mount(sim_a, merc_insts[0], 0, Vec3::new(373.5, 245.5, 93.4), &mut scene));
        assert!(state.try_request_mount(sim_b, merc_insts[1], 1, Vec3::new(384.0, 251.5, 93.5), &mut scene));

        // 1. Verify long-range ram (`22 m`) sets `is_spooling == true` WITHOUT prematurely flickering `parry_window_open`!
        let far_exile = Vec3::new(373.1, 267.5, 93.4);
        assert!(state.trigger_ram_pass(0, 1, far_exile));
        let far_t = state
            .active_ram_telegraphs()
            .into_iter()
            .find(|t| t.bike_index == 0)
            .expect("far ram telegraph");
        assert!(far_t.is_spooling, "initial ram spool-up sets is_spooling");
        assert!(
            !far_t.parry_window_open,
            "parry_window_open must NOT flash true 22 m away (`tti = {:.2}s`)",
            far_t.time_to_impact_s
        );
        assert!(
            state.on_ram_parry(0, true, far_exile, &mut scene, None).is_none(),
            "premature parry at 22 m before window opens must be rejected cleanly"
        );

        // Step bike 0 closer until `parry_window_open` flips monotonically `false -> true` and stays true!
        let mut opened_once = false;
        let approach_ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: far_exile,
            party_engaged_in_combat: true,
            party: vec![SwoopPartyMemberSnap {
                sim_id: 1,
                position: far_exile,
                velocity: Vec3::ZERO,
                alive: true,
                wielding_saber: true,
            }],
            creatures: vec![
                SwoopCreatureSnap {
                    sim_id: sim_a,
                    scene_inst: merc_insts[0],
                    tag: "231_merc01".into(),
                    template: "g_mandalor002".into(),
                    position: far_exile,
                    current_hp: 45,
                    max_hp: 45,
                    hostile: true,
                    stunned: false,
                    in_combat: true,
                },
                SwoopCreatureSnap {
                    sim_id: sim_b,
                    scene_inst: merc_insts[1],
                    tag: "231_merc02".into(),
                    template: "g_mandalor002".into(),
                    position: Vec3::new(384.0, 251.5, 93.5),
                    current_hp: 45,
                    max_hp: 45,
                    hostile: true,
                    stunned: false,
                    in_combat: true,
                },
            ],
            ..SwoopUpdateContext::default()
        };
        for _ in 0..45 {
            state.update(1.0 / 30.0, &approach_ctx, &mut scene, None);
            if let Some(t) = state.active_ram_telegraphs().into_iter().find(|t| t.bike_index == 0) {
                if opened_once {
                    assert!(
                        t.parry_window_open,
                        "parry_window_open must remain strictly monotonic (no true->false flicker!)"
                    );
                }
                if t.parry_window_open {
                    opened_once = true;
                    break;
                }
            }
        }
        assert!(opened_once, "charging swoop must enter monotonic parry_window_open before impact");

        // 2. Standard Parry / Block on bike 0: deflects cleanly, re-projects spline_s, bike survives!
        let std_outcome = state
            .on_ram_parry(0, false, far_exile, &mut scene, None)
            .expect("standard parry during parry_window_open must ALWAYS succeed");
        assert!(!std_outcome.is_perfect_parry);
        assert_eq!(std_outcome.bike_damage, STANDARD_PARRY_BIKE_DAMAGE);
        assert!(!std_outcome.bike_destroyed);
        assert_eq!(std_outcome.thrown_rider_pos, None);
        assert!(std_outcome.hitstop_ms > 0);
        assert!(state.is_creature_mounted(sim_a), "standard parry on healthy bike deflects without destroying it");
        assert_eq!(
            state.rider_bike_hp(sim_a),
            Some((DEFAULT_SWOOP_BIKE_HP - STANDARD_PARRY_BIKE_DAMAGE, DEFAULT_SWOOP_BIKE_HP))
        );

        // 3. PERFECT PARRY on bike 1: trigger close-range ram toward `exile_b` inside parry window -> INSTANT blowout!
        let bike1_live_pos = state.rider_telemetry(sim_b).unwrap().0;
        let exile_b = bike1_live_pos + Vec3::new(-4.0, 0.0, 0.0);
        assert!(state.trigger_ram_pass(1, 1, exile_b));
        let perf_outcome = state
            .on_ram_parry(1, true, exile_b, &mut scene, None)
            .expect("perfect parry must shatter charging swoop");
        assert!(perf_outcome.is_perfect_parry);
        assert_eq!(perf_outcome.bike_damage, PERFECT_PARRY_BIKE_DAMAGE);
        assert!(perf_outcome.bike_destroyed);
        assert!(perf_outcome.hitstop_ms >= 90);
        assert!(perf_outcome.slowmo_s >= 0.20);
        assert!(perf_outcome.camera_shake >= 0.85);
        let land_pos = perf_outcome.thrown_rider_pos.expect("rider must be thrown onto ground");
        assert!(land_pos.is_finite());
        assert!(!state.is_creature_mounted(sim_b));
        assert!(state.is_creature_grounded_finisher_target(sim_b));
        assert!(state.has_crashed_swoop());

        let (_, _, sparks, fire, smoke) = state.particle_counts();
        assert!(sparks >= 30, "perfect parry + explosion must shower sparks");
        assert!(fire > 0 && smoke > 0, "perfect parry destruction must erupt fireball & smoke immediately");

        let thrown_ev = state.drain_sim_events().into_iter().find_map(|e| match e {
            SwoopSimSyncEvent::CreatureThrownProne {
                sim_id,
                prone_duration_s,
                nonlethal_blast_damage,
                ..
            } if sim_id == sim_b => Some((prone_duration_s, nonlethal_blast_damage)),
            _ => None,
        });
        let (prone_s, blast_dmg) = thrown_ev.expect("CreatureThrownProne must fire on bike explosion");
        assert!((prone_s - SWOOP_THROWN_PRONE_WINDOW_S).abs() < 1e-3);
        assert!(blast_dmg > 0);

        // 4. Context-driven auto Perfect Parry during `update(...)` on bike 0 when it charges into contact
        assert!(state.trigger_ram_pass(0, 1, exile_pos));
        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: exile_pos,
            party_engaged_in_combat: true,
            player_perfect_parry_active: true,
            party: vec![SwoopPartyMemberSnap {
                sim_id: 1,
                position: exile_pos,
                velocity: Vec3::ZERO,
                alive: true,
                wielding_saber: true,
            }],
            creatures: vec![SwoopCreatureSnap {
                sim_id: sim_a,
                scene_inst: merc_insts[0],
                tag: "231_merc01".into(),
                template: "g_mandalor002".into(),
                position: exile_pos,
                current_hp: 45,
                max_hp: 45,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            ..SwoopUpdateContext::default()
        };
        for _ in 0..45 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            if !state.is_creature_mounted(sim_a) {
                break;
            }
        }
        let auto_outcomes = state.drain_ram_parry_outcomes();
        assert!(
            auto_outcomes.iter().any(|o| o.rider_sim_id == sim_a && o.is_perfect_parry && o.bike_destroyed),
            "player_perfect_parry_active during charging ram collision must auto-trigger Perfect Parry blowout!"
        );
    }

    #[test]
    fn grounded_finisher_prompt_vanishes_instantly_on_getup_and_executes_when_in_time() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);

        let exile_pos = Vec3::new(376.0, 250.0, 93.4);
        let sim_missed = 0x9001;
        assert!(state.try_request_mount(sim_missed, merc_insts[0], 0, Vec3::new(373.5, 245.5, 93.4), &mut scene));
        assert!(state.trigger_ram_pass(0, 1, exile_pos));
        let out1 = state
            .on_ram_parry(0, true, exile_pos, &mut scene, None)
            .expect("perfect parry blows up bike 0");
        let thrown_pos = out1.thrown_rider_pos.unwrap();
        let _ = state.drain_sim_events();

        // While `Prone`, `[Y] FINISHER!` prompt MUST be visible & in range!
        let p_start = state
            .active_finisher_prompt(thrown_pos + Vec3::X * 2.0)
            .expect("prompt must be active while rider is prone");
        assert_eq!(p_start.sim_id, sim_missed);
        assert_eq!(p_start.label, SWOOP_FINISHER_PROMPT_LABEL);
        assert!(p_start.in_range);
        assert!(!p_start.requires_lunge);
        assert!((p_start.remaining_s - SWOOP_THROWN_PRONE_WINDOW_S).abs() < 1e-3);

        // Step just shy of expiration (`2.50 s` out of `2.60 s`) -> STILL executable!
        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: exile_pos,
            ..SwoopUpdateContext::default()
        };
        for _ in 0..50 {
            state.update(0.05, &ctx, &mut scene, None);
        }
        let p_late = state
            .active_finisher_prompt(thrown_pos + Vec3::X * 2.0)
            .expect("prompt must stay active right up until prone window expires");
        assert!(p_late.remaining_s > 0.0 && p_late.remaining_s <= 0.15);

        // Step past the `2.60 s` prone cutoff -> rider transitions to `GettingUp` and prompt MUST VANISH INSTANTLY!
        for _ in 0..4 {
            state.update(0.05, &ctx, &mut scene, None);
        }
        assert_eq!(
            state.grounded_finisher_targets().first().map(|t| t.state),
            Some(GroundedRiderState::GettingUp),
            "rider must now be in GettingUp state"
        );
        assert!(
            state.active_finisher_prompt(thrown_pos).is_none(),
            "STRICT CUTOFF: [Y] FINISHER! prompt MUST immediately vanish once GettingUp starts!"
        );
        assert!(
            state.try_execute_ground_finisher(thrown_pos, &mut scene).is_none(),
            "STRICT CUTOFF: pressing [Y] after GettingUp starts MUST fail cleanly!"
        );
        assert!(
            state.drain_sim_events().iter().any(|e| matches!(
                e,
                SwoopSimSyncEvent::CreatureGettingUp { sim_id, .. } if *sim_id == sim_missed
            )),
            "CreatureGettingUp event must fire when prone expires"
        );

        // Finish `GettingUp` animation (`~0.95 s`) -> target leaves grounded list back into normal ground combat!
        for _ in 0..22 {
            state.update(0.05, &ctx, &mut scene, None);
        }
        assert!(state.grounded_finisher_targets().is_empty());

        // Now test SUCCESSFUL `[Y] FINISHER!` execution while `Prone` on bike 1!
        let sim_exec = 0x9002;
        let exile_b = Vec3::new(380.0, 251.5, 93.5);
        assert!(state.try_request_mount(sim_exec, merc_insts[1], 1, Vec3::new(384.0, 251.5, 93.5), &mut scene));
        assert!(state.trigger_ram_pass(1, 1, exile_b));
        let out2 = state
            .on_ram_parry(1, true, exile_b, &mut scene, None)
            .expect("perfect parry blows up bike 1");
        let exec_target_pos = out2.thrown_rider_pos.unwrap();
        let _ = state.drain_sim_events();

        // Out of reach (`8.0 m`) -> prompt still displays as sprint beacon with `in_range == false`, execute fails!
        let far_pos = exec_target_pos + Vec3::X * 8.0;
        let p_far = state.active_finisher_prompt(far_pos).expect("prompt beacon visible at 8 m");
        assert!(!p_far.in_range);
        assert!(state.try_execute_ground_finisher(far_pos, &mut scene).is_none());

        // Sprint into lunge range (`3.8 m`) -> `in_range == true`, `requires_lunge == true` -> `[Y]` EXECUTES!
        let lunge_pos = exec_target_pos + Vec3::X * 3.8;
        let p_lunge = state.active_finisher_prompt(lunge_pos).expect("prompt in lunge range");
        assert!(p_lunge.in_range && p_lunge.requires_lunge);

        let exec = state
            .try_execute_ground_finisher(lunge_pos, &mut scene)
            .expect("pressing [Y] in range while Prone must insta-execute downed rider!");
        assert_eq!(exec.sim_id, sim_exec);
        assert!(exec.hitstop_ms >= 100);
        assert!((exec.exile_lunge_pos.truncate() - exec_target_pos.truncate()).length() <= 1.2);
        assert!(state.active_finisher_prompt(lunge_pos).is_none());
        assert!(
            state.drain_sim_events().iter().any(|e| matches!(
                e,
                SwoopSimSyncEvent::CreatureExecuted { sim_id, .. } if *sim_id == sim_exec
            )),
            "CreatureExecuted must fire for quest-safe sim kill!"
        );
        // Executed merc can never remount another bike!
        assert!(!state.try_request_mount(sim_exec, merc_insts[1], 2, Vec3::new(376.5, 257.0, 93.4), &mut scene));
    }

    #[test]
    fn bike_destroyed_by_concentrated_fire_throws_live_rider_prone_for_finisher() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);

        let sim_id = 0xA001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 0, Vec3::new(373.5, 245.5, 93.4), &mut scene));

        // Concentrated blaster/Force fire reduces bike hull to 0 HP while rider still has 20/50 HP (> 35% dismount)!
        let r1 = state.on_creature_damaged(sim_id, 35, Vec3::new(370.0, 246.0, 94.0), 35, 50, &mut scene, None);
        assert_eq!(r1, SwoopHitResponse::Wobbled);
        let r2 = state.on_creature_damaged(sim_id, 35, Vec3::new(370.0, 246.0, 94.0), 20, 50, &mut scene, None);
        assert_eq!(r2, SwoopHitResponse::CrashDestroyed);
        assert!(state.is_creature_grounded_finisher_target(sim_id));

        let evs = state.drain_sim_events();
        assert!(
            evs.iter().any(|e| matches!(e, SwoopSimSyncEvent::CreatureThrownProne { sim_id: s, .. } if *s == sim_id)),
            "destroying the bike while rider lives must throw rider prone for [Y] FINISHER!"
        );
        assert!(
            !evs.iter().any(|e| matches!(e, SwoopSimSyncEvent::CreatureKilled { .. })),
            "surviving thrown rider must stay alive for the finisher prompt!"
        );

        let pos = state.grounded_finisher_targets()[0].pos;
        assert!(state.active_finisher_prompt(pos + Vec3::X * 2.0).is_some());

        // If a companion kills the downed rider externally (current_hp <= 0), prompt clears cleanly on next tick!
        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: pos,
            creatures: vec![SwoopCreatureSnap {
                sim_id,
                scene_inst: merc_insts[0],
                tag: "231_merc01".into(),
                template: "g_mandalor002".into(),
                position: pos,
                current_hp: 0,
                max_hp: 50,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            ..SwoopUpdateContext::default()
        };
        state.update(0.05, &ctx, &mut scene, None);
        assert!(
            state.active_finisher_prompt(pos).is_none(),
            "externally killed prone rider must never leave a phantom [Y] FINISHER! prompt"
        );
    }

    #[test]
    fn mercenary_starts_parked_and_sprints_to_mount_on_detection_and_abort_keeps_bike_intact() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        // Add Camp #1 `swpbike002` placeholder at exact reserved coordinates to verify we NEVER hide/touch it!
        let camp1_placed = make_placed(
            ObjectKind::Placeable,
            "swpbike002".into(),
            PARTY_BROKEN_SPEEDER_POS_231TEL.to_array(),
            -3.142,
            "PLC_SwpBike1".into(),
        );
        let camp1_inst = scene.add_synthetic_item(
            "camp1_broken_speeder",
            camp1_placed,
            Geometry::default(),
            Material::default(),
            false,
            true,
            true,
        );

        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        assert!(
            !scene.instances[camp1_inst].hidden,
            "Camp #1 swpbike002 must stay 100% untouched for @party-speeder!"
        );
        assert_eq!(state.available_parked_swoops().len(), 3);
        assert_eq!(state.active_mounted_count(), 0, "all enemy speeders MUST start parked at area load!");

        // Mercenary stands 9.0 m away from Camp #2 West parked speeder `(373.11, 245.18)`
        let bike0_pos = state.available_parked_swoops()[0].position;
        let merc_start = bike0_pos + Vec3::new(-9.0, 0.0, 0.0);
        let sim_id = 0xB001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 0, merc_start, &mut scene));
        assert!(
            state.is_sprinting_to_mount(sim_id),
            "merc 9 m away must visibly sprint on foot to parked speeder (NO teleport mount!)"
        );
        assert!(!state.is_airborne_mounted(sim_id));

        // Interrupting sprinting merc with Force Push cancels mount & releases parked bike intact!
        let pushed = state.on_force_push(merc_start - Vec3::X * 2.0, Vec3::X, 14.0, -1.0, 6.0, &mut scene, None);
        assert_eq!(pushed, vec![sim_id]);
        assert!(!state.is_sprinting_to_mount(sim_id));
        assert!(!state.has_crashed_swoop(), "interrupting a foot sprint must NOT explode an unmounted parked bike!");
        assert_eq!(
            state.available_parked_swoops().len(),
            3,
            "parked bike must return cleanly to available pool when sprint mount is interrupted"
        );

        // Now a second mercenary detects the Exile and runs uninterrupted 8.5 m to mount bike 0!
        let sim_id2 = 0xB002;
        let merc2_start = bike0_pos + Vec3::new(-8.5, 0.0, 0.0);
        assert!(state.try_request_mount(sim_id2, merc_insts[1], 0, merc2_start, &mut scene));
        assert!(state.is_sprinting_to_mount(sim_id2));

        let ctx = SwoopUpdateContext {
            module_name: "231tel".into(),
            listener_pos: bike0_pos + Vec3::Y * 15.0,
            party_engaged_in_combat: true,
            creatures: vec![SwoopCreatureSnap {
                sim_id: sim_id2,
                scene_inst: merc_insts[1],
                tag: "231_merc02".into(),
                template: "g_mandalor002".into(),
                position: merc2_start,
                current_hp: 45,
                max_hp: 45,
                hostile: true,
                stunned: false,
                in_combat: true,
            }],
            external_mount_ai_active: true,
            ..SwoopUpdateContext::default()
        };

        // After 0.5 s: still sprinting on foot closer to bike, bike still stationary on ground!
        for _ in 0..15 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            state.render(&mut scene);
        }
        assert!(state.is_sprinting_to_mount(sim_id2));
        let bike_pos_mid = state.rider_telemetry(sim_id2).unwrap().0;
        assert!(
            (bike_pos_mid - bike0_pos).length() < 0.05,
            "parked speeder must stay grounded until sprinting merc arrives!"
        );

        // After ~1.8 s total: merc reaches bike, mounts saddle, spools repulsors & launches into flight!
        for _ in 0..45 {
            state.update(1.0 / 30.0, &ctx, &mut scene, None);
            state.render(&mut scene);
        }
        assert!(!state.is_sprinting_to_mount(sim_id2));
        assert!(state.is_airborne_mounted(sim_id2), "merc must launch into airborne attack after reaching speeder");
    }

    #[test]
    fn destroyed_enemy_speeder_exposes_claimable_wreck_salvage() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);
        assert!(state.salvageable_wrecks().is_empty());

        let exile_pos = Vec3::new(380.0, 252.0, 93.4);
        let sim_id = 0xC001;
        assert!(state.try_request_mount(sim_id, merc_insts[0], 1, Vec3::new(384.0, 251.5, 93.4), &mut scene));
        assert!(state.trigger_ram_pass(1, 1, exile_pos));

        let out = state
            .on_ram_parry(1, true, exile_pos, &mut scene, None)
            .expect("perfect parry destroys bike 1");
        assert!(out.bike_destroyed);

        // Destroyed enemy speeder immediately exposes salvageable repulsor wreck for `@party-speeder`!
        let wrecks = state.salvageable_wrecks();
        assert_eq!(wrecks.len(), 1);
        assert_eq!(wrecks[0].bike_index, 1);
        assert!(!wrecks[0].salvaged);

        let nearest = state
            .nearest_salvageable_wreck(wrecks[0].pos + Vec3::X * 2.0, 5.0)
            .expect("nearest unsalvaged wreck within 5 m");
        assert_eq!(nearest.bike_index, 1);

        // Claiming salvage marks it salvaged & is strictly idempotent
        let claimed = state.claim_wreck_salvage(1).expect("first salvage claim succeeds");
        assert!(claimed.salvaged);
        assert!(state.claim_wreck_salvage(1).is_none(), "double-claim must return None");
        assert!(state.salvageable_wrecks().is_empty());
        assert_eq!(state.all_wrecks().len(), 1);

        // Verify audio channel reservation & shutdown clears live particles without shrinking scene.emitters!
        assert_eq!(SWOOP_ENGINE_CH_BASE, 0x5310_0001);
        let em_count_before = scene.emitters.len();
        state.shutdown(&mut scene);
        assert!(!state.is_enabled());
        assert_eq!(state.particle_counts(), (0, 0, 0, 0, 0));
        assert_eq!(
            scene.emitters.len(),
            em_count_before,
            "shutdown must preserve append-only scene.emitters indices"
        );
    }

    #[test]
    fn swoop_ram_stagger_telegraph_perfect_parry_reversal_dodge_and_anti_stunlock() {
        let (mut scene, merc_insts) = test_scene_with_mercs();
        let mut state = SwoopDrivebyState::new();
        state.init_for_module("231tel", &mut scene);

        let exile_pos = Vec3::new(378.5, 248.5, 93.4);
        let rider_a = 0xD101;
        let rider_b = 0xD102;
        assert!(state.try_request_mount(rider_a, merc_insts[0], 0, Vec3::new(373.2, 245.2, 93.4), &mut scene));
        assert!(state.try_request_mount(rider_b, merc_insts[1], 1, Vec3::new(384.2, 251.8, 93.4), &mut scene));

        // 1. Triggering ram pass emits a 0.45 s Reflex/Fortitude DC 16 telegraph with parry & dodge windows open.
        assert!(state.trigger_ram_pass(0, 1, exile_pos));
        let active = state.active_stagger_telegraphs();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].kind, TelosStaggerThreatKind::SwoopRamShockwave);
        assert_eq!(active[0].save_kind, StaggerSaveKind::ReflexOrFortitude);
        assert_eq!(active[0].save_dc, 16);
        assert!((active[0].windup_total_s - SWOOP_RAM_TELEGRAPH_S).abs() < 1e-4);

        let drained_tele = state.drain_stagger_threats();
        assert_eq!(drained_tele.len(), 1);
        assert_eq!(drained_tele[0].phase, TelosStaggerThreatPhase::Telegraphing);

        // 2. Perfect parry NEGATES stagger against Exile AND REVERSES stagger onto the swoop rider!
        let parry_out = state
            .on_ram_parry(0, true, exile_pos, &mut scene, None)
            .expect("perfect parry succeeds");
        assert!(parry_out.bike_destroyed);
        let rev_events = state.drain_stagger_threats();
        assert_eq!(rev_events.len(), 1);
        assert_eq!(rev_events[0].phase, TelosStaggerThreatPhase::ReversedOnPerfectParry);
        assert!(rev_events[0].reversed_onto_attacker);
        assert_eq!(rev_events[0].target_sim_id, rider_a);
        assert!(!rev_events[0].is_save_check_due());
        assert!(!state.is_target_on_stagger_cooldown(1));

        // 3. Unparried ram from bike 1 emits ReflexOrFortitude DC 16 Impact WITHOUT pre-arming cooldown!
        assert!(state.trigger_ram_pass(1, 1, exile_pos));
        let _ = state.drain_stagger_threats();
        let ctx_unparried = SwoopUpdateContext {
            module_name: "231tel".to_string(),
            party: vec![SwoopPartyMemberSnap {
                sim_id: 1,
                position: exile_pos,
                velocity: Vec3::ZERO,
                alive: true,
                wielding_saber: false,
            }],
            creatures: vec![SwoopCreatureSnap {
                sim_id: rider_b,
                scene_inst: merc_insts[1],
                tag: "231_merc01".to_string(),
                template: "g_mandalor002".to_string(),
                position: Vec3::new(384.2, 251.8, 93.4),
                current_hp: 100,
                max_hp: 100,
                hostile: true,
                in_combat: true,
                stunned: false,
            }],
            listener_pos: exile_pos,
            party_engaged_in_combat: true,
            external_mount_ai_active: true,
            paused: false,
            player_guard_active: false,
            player_perfect_parry_active: false,
            player_evading: false,
        };
        let mut ram_impact = None;
        for _ in 0..45 {
            state.update(1.0 / 30.0, &ctx_unparried, &mut scene, None);
            for ev in state.drain_stagger_threats() {
                if ev.phase == TelosStaggerThreatPhase::Impact {
                    assert_eq!(ev.save_kind, StaggerSaveKind::ReflexOrFortitude);
                    assert_eq!(ev.save_dc, 16);
                    assert!(ev.is_save_check_due());
                    ram_impact = Some(ev);
                }
            }
            if ram_impact.is_some() {
                break;
            }
        }
        let ram_impact = ram_impact.expect("unparried swoop ram must emit ReflexOrFortitude DC 16 Impact");
        assert!(
            !state.is_target_on_stagger_cooldown(1),
            "unparried swoop ram Impact must NOT pre-arm cooldown before save resolution"
        );
        // Resisted Fortitude save (Fort 12 > Reflex 4 -> chooses Fort, 6+12=18 >= 16) leaves cooldown unarmed!
        assert_eq!(
            state.resolve_stagger_save_and_record_cooldown(&ram_impact, 12, 4, 3, 6, false),
            (tsl_rules::Save::Fort, false)
        );
        assert!(!state.is_target_on_stagger_cooldown(1));
        // Tie prefers Reflex (Fort 5 == Reflex 5 -> chooses Reflex, 11+5=16 >= 16) and still leaves cooldown unarmed!
        assert_eq!(
            state.resolve_stagger_save_and_record_cooldown(&ram_impact, 5, 5, 3, 11, false),
            (tsl_rules::Save::Reflex, false)
        );
        assert!(!state.is_target_on_stagger_cooldown(1));
        // Failed save (Reflex 6 > Fort 4 -> chooses Reflex, 5+6=11 < 16) strictly arms >= 3.5 s cooldown!
        assert_eq!(
            state.resolve_stagger_save_and_record_cooldown(&ram_impact, 4, 6, 3, 5, false),
            (tsl_rules::Save::Reflex, true)
        );
        assert!(state.is_target_on_stagger_cooldown(1));
        assert!(state.target_stagger_cooldown_remaining_s(1) >= TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S - 0.1);

        // 4. Second immediate ram impact while on cooldown is suppressed by anti-stunlock immunity!
        let suppressed = state.stagger_queue.emit_impact_or_cooldown(
            999,
            TelosStaggerThreatKind::SwoopRamShockwave,
            rider_b,
            1,
            exile_pos + Vec3::X * 2.0,
            exile_pos,
            16,
            8,
            2,
        );
        assert_eq!(suppressed.phase, TelosStaggerThreatPhase::SuppressedByCooldown);
        assert!(!suppressed.is_save_check_due());

        // 5. Verify DC scaling (233tel elite camp ram -> DC 17), standard parry -> NegatedByParry,
        //    and clean player evade -> NegatedByDodge!
        assert_eq!(swoop_shockwave_dc("231tel", false), 16);
        assert_eq!(swoop_shockwave_dc("233tel", false), 17);
        assert_eq!(swoop_shockwave_dc("233tel", true), 16);

        let (mut scene2, mercs2) = test_scene_with_mercs();
        let mut state2 = SwoopDrivebyState::new();
        state2.init_for_module("231tel", &mut scene2);
        assert!(state2.try_request_mount(0xD201, mercs2[0], 0, Vec3::new(373.2, 245.2, 93.4), &mut scene2));
        assert!(state2.trigger_ram_pass(0, 1, exile_pos));
        let _ = state2.drain_stagger_threats();
        let std_parry = state2
            .on_ram_parry(0, false, exile_pos, &mut scene2, None)
            .expect("standard parry negates ram");
        assert!(!std_parry.is_perfect_parry);
        let std_evs = state2.drain_stagger_threats();
        assert_eq!(std_evs.len(), 1);
        assert_eq!(std_evs[0].phase, TelosStaggerThreatPhase::NegatedByParry);
        assert!(!std_evs[0].reversed_onto_attacker);

        // Clean dodge (player_evading = true) emits NegatedByDodge with zero stagger!
        assert!(state2.try_request_mount(0xD202, mercs2[1], 1, Vec3::new(384.2, 251.8, 93.4), &mut scene2));
        assert!(state2.trigger_ram_pass(1, 1, exile_pos));
        let _ = state2.drain_stagger_threats();
        let mut ctx_evade = ctx_unparried.clone();
        ctx_evade.creatures[0].sim_id = 0xD202;
        ctx_evade.creatures[0].scene_inst = mercs2[1];
        ctx_evade.player_evading = true;
        let mut saw_dodge = false;
        for _ in 0..45 {
            state2.update(1.0 / 30.0, &ctx_evade, &mut scene2, None);
            if state2
                .drain_stagger_threats()
                .iter()
                .any(|e| e.phase == TelosStaggerThreatPhase::NegatedByDodge)
            {
                saw_dodge = true;
                break;
            }
        }
        assert!(saw_dodge, "evading a swoop ram must emit NegatedByDodge");
        assert!(state2.active_stagger_telegraphs().is_empty(), "ram_threat_id must clear after ram finishes");

        // 6. Verify AFK saber-holder eating multi-bolt strafe salvo receives EXACTLY 1 Impact (with true
        //    cannon origin != hit_pos) and ZERO multi-bolt SuppressedByCooldown spam, while cross-controller
        //    `record_target_stagger_cooldown` blocks Swoop -> Merc and Merc -> Swoop stunlocks!
        let (mut scene3, mercs3) = test_scene_with_mercs();
        let mut state3 = SwoopDrivebyState::new();
        state3.init_for_module("231tel", &mut scene3);
        assert!(state3.try_request_mount(0xD301, mercs3[0], 0, Vec3::new(373.2, 245.2, 93.4), &mut scene3));
        let target_pos = Vec3::new(378.0, 248.0, 93.4);
        let bolt_origin = Vec3::new(373.2, 245.2, 94.3);
        let dir = (target_pos + Vec3::Z * 0.95 - bolt_origin).normalize();
        let tid = state3.stagger_queue.next_threat_id();
        // Spawn 2 simultaneous salvo bolts with same strafe_threat_id hitting an AFK saber-wielding Exile!
        for _ in 0..2 {
            state3.bolts.push(SwoopLaserBolt {
                origin: bolt_origin,
                pos: target_pos + Vec3::Z * 0.95 - dir * 0.3,
                prev_pos: target_pos + Vec3::Z * 0.95 - dir * 0.6,
                vel: dir * 46.0,
                ground_z_hint: 93.4,
                age_s: 0.0,
                max_age_s: 1.35,
                damage: 7,
                attacker_sim_id: 0xD301,
                strafe_threat_id: Some(tid),
                hit: false,
            });
        }
        let afk_saber_party = [SwoopPartyMemberSnap {
            sim_id: 1,
            position: target_pos,
            velocity: Vec3::ZERO,
            alive: true,
            wielding_saber: true,
        }];
        state3.step_laser_bolts(1.0 / 60.0, &afk_saber_party, false, false, None);
        let strafe_evs = state3.drain_stagger_threats();
        assert_eq!(
            strafe_evs.len(),
            1,
            "multi-bolt strafe salvo must emit strictly 1 stagger event (zero spam)"
        );
        assert_eq!(strafe_evs[0].phase, TelosStaggerThreatPhase::Impact);
        assert_eq!(strafe_evs[0].save_kind, StaggerSaveKind::ReflexOrFortitude);
        assert!(!strafe_evs[0].parryable, "strafe threat must not falsely advertise ram-parry");
        assert!(
            !state3.is_target_on_stagger_cooldown(1),
            "strafe Impact must NOT pre-arm cooldown before save resolution"
        );
        // Resisted strafe save leaves cooldown unarmed; failed save arms >= 3.5 s cooldown!
        assert_eq!(
            state3.resolve_stagger_save_and_record_cooldown(&strafe_evs[0], 10, 4, 2, 8, false),
            (tsl_rules::Save::Fort, false)
        );
        assert!(!state3.is_target_on_stagger_cooldown(1));
        assert_eq!(
            state3.resolve_stagger_save_and_record_cooldown(&strafe_evs[0], 2, 4, 2, 5, false),
            (tsl_rules::Save::Reflex, true)
        );
        assert!(state3.is_target_on_stagger_cooldown(1));
        assert!(
            (strafe_evs[0].origin_pos - strafe_evs[0].impact_pos).length() > 1.0,
            "strafe origin_pos must reflect swoop firing origin, not hit_pos"
        );

        // Active saber guard on a new salvo negates strafe shockwave stagger via NegatedByParry!
        let tid_guard = state3.stagger_queue.next_threat_id();
        state3.bolts.push(SwoopLaserBolt {
            origin: bolt_origin,
            pos: target_pos + Vec3::Z * 0.95 - dir * 0.3,
            prev_pos: target_pos + Vec3::Z * 0.95 - dir * 0.6,
            vel: dir * 46.0,
            ground_z_hint: 93.4,
            age_s: 0.0,
            max_age_s: 1.35,
            damage: 7,
            attacker_sim_id: 0xD301,
            strafe_threat_id: Some(tid_guard),
            hit: false,
        });
        state3.step_laser_bolts(1.0 / 60.0, &afk_saber_party, true, false, None);
        let guard_evs = state3.drain_stagger_threats();
        assert_eq!(guard_evs.len(), 1);
        assert_eq!(guard_evs[0].phase, TelosStaggerThreatPhase::NegatedByParry);

        // Cross-controller anti-stunlock bridge (Swoop -> Merc and Merc -> Swoop):
        let mut merc_ctrl = crate::telos_merc_ai::TelosMercTacticsController::default();
        merc_ctrl.record_target_stagger_cooldown(1, strafe_evs[0].anti_stunlock_cooldown_s);
        assert!(merc_ctrl.is_target_on_stagger_cooldown(1));
        assert!(merc_ctrl.target_stagger_cooldown_remaining_s(1) >= TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S - 1e-4);

        let mut state4 = SwoopDrivebyState::new();
        state4.record_target_stagger_cooldown(1, 1.0); // Floored strictly to >= 3.5 s!
        assert!(state4.is_target_on_stagger_cooldown(1));
        assert!(state4.target_stagger_cooldown_remaining_s(1) >= TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S - 1e-4);
    }
}
