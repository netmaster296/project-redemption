//! Telos IV Surface (`231tel` / `233tel`) -- Broken Idle Speeder Scavenge, Bao-Dur Field Repair,
//! and Player-Rideable Old Republic Utility Speeder (`PartySpeederState`).
//!
//! Deliverable 13 of the Telos IV Surface Restoration Zone overhaul. Turns the idle parked
//! speeder at Camp #1 (`swpbike002` at `[257.54, 195.37, 110.35]`, `231tel.git`) into a full
//! scavenge -> repair -> rideable party utility vehicle loop with zero merge conflicts:
//!
//! 1. **Visibly Broken Idle Speeder -> Repair Scavenge -> Bao-Dur Field-Repair Flow:**
//!    - Starts visibly **Broken / Disabled** (`PR_TEL_SPEEDER_ST == 0`): grounded askew on its
//!      skids with zero hover, intermittent blue-white electrical arc sparks (`amb_elecarc_01` /
//!      `amb_elecsprk_01`), rising dark vent smoke, and sputtering dead repulsor hum (`mgs_bike_idle`).
//!    - **Dual Scavenge Progression (`0 -> 1`):** Players can inspect the broken bike and pass a
//!      **Repair** diagnostic check (`REPAIR_SCAVENGE_DC = 6`) OR pull an intact repulsor
//!      regulator / power cell from any destroyed enemy mercenary swoop wreck (`WreckSalvageSpot`
//!      bridging `@swoop-ai`'s `SwoopWreckSalvage`).
//!    - **Bao-Dur Field-Repair Dialogue (`pr_baodur_spdr`, 100% pure ASCII, NWScript-driven):**
//!      - Every conditional link (`pr_spdr_c_*`) and mutating choice reply (`pr_spdr_scav`,
//!        `pr_spdr_rep`, `pr_spdr_col`, `pr_spdr_com`, `pr_spdr_solo`) is bound to a real
//!        `<= 16`-byte lowercase ASCII NWScript ResRef dispatched by
//!        [`eval_speeder_dialogue_script`] / [`run_speeder_dialogue_script`].
//!      - Pressing **Escape** (`end_abort`) or selecting `"Leave the wreck for now."` /
//!        `"Hold off on repairs for now."` runs ZERO mutating scripts, leaving `PR_TEL_SPEEDER_ST`
//!        unchanged and awarding `0` Bao-Dur Influence.
//!      - **High-Repair Collaborative Rebuild (`[Repair 10]`, `pr_spdr_col`):** Working alongside
//!        Bao-Dur to diagnose the stabilizer phase-lag and bridge the shunt awards idempotent
//!        **Bao-Dur Influence Gain** (`Influence Gained: Bao-Dur` synced directly to
//!        `party.table.influence[NPC_BAODUR]` and `summary_events`), plus tuned hull/shields
//!        (`135 / 70`).
//!      - **Non-Party Fallbacks:** Comlink step-by-step assist from Bao-Dur (`pr_spdr_com`) if
//!        recruited off-party, OR solo high-Repair field jury-rig (`pr_spdr_solo`, `[Repair 12]`,
//!        lowered to `10` with salvaged wreck regulator) so no party composition is locked out.
//!    - Persists cleanly across save/load in compact `GLOBALVARS.res` `KIND_NUMBER` globals:
//!      `PR_TEL_SPEEDER_ST` (`0=Broken`, `1=Scavenged`, `2=Repaired`) and `PR_TEL_SPEEDER_FL`
//!      (idempotent milestone & Bao-Dur influence bitmask, both `17 <= 21` ASCII bytes).
//!
//! 2. **Player-Rideable Old Republic Utility Speeder Kinematics (`PartySpeederState`):**
//!    - **Mount / Dismount:** Interact within `3.8 m` on `231tel` / `233tel` outdoor terrain to
//!      seat the Exile cleanly onto `SWOOP_SADDLE_LOCAL` with handlebars & footpegs aligned while
//!      companions hold safe walkmesh-validated trailing escort formation. Hop off anytime onto
//!      valid walkmesh ground, and auto-dismount + park safely outside indoor transitions
//!      (`to_232TEL` Military Base entrance, `231telF` shuttle cabin, or non-surface modules).
//!    - **Controlled Utility Speed & Swoop-Style Banking (NOT a 40 m/s Swoop Racer!):**
//!      Smooth repulsorlift momentum, responsive yaw steering, `+/-28 deg` centripetal banking roll,
//!      acceleration/recoil pitch, `0.85 m` terrain-following hover, `11.5 m/s` cruise (`15.5 m/s`
//!      boost), walkmesh + `extra_colliders` + solid-placeable obstacle clamping, and golden beach
//!      sand dust / turquoise coastal bay spray wakes feeding `telos_surface::push_swoop_wake`.
//!
//! 3. **Foot-Combat-Consistent Mounted Combat (`SpeederCombatInput`):**
//!    - **Light Attack (`LMB` / Light button):** Rapid twin light speeder blasters (`0.24 s` CD,
//!      `SWOOP_CANNON_LEFT/RIGHT`, `cb_sh_hvybl1`, real swept projectile hits against hostiles).
//!    - **Heavy Attack (`RMB` / Heavy button):** Overcharged **Heavy Twin Laser Cannon** (`0.22 s`
//!      charge flash, `1.35 s` CD, thick twin crimson bolts, heavy damage + kinetic stagger/knockback,
//!      `cb_sh_pwrblast1`).
//!    - **Force Powers (Hotbar / Force Cast button):** Cast directly from the saddle without
//!      forcing dismount (`CastForcePowerFromSpeeder`).
//!    - **Grenades (`G` / Grenade button):** Ballistic arc grenade throw directly from the saddle
//!      toward targeted enemy / reticle (`ThrowGrenadeFromSpeeder`, `cs_grentoss`).
//!    - **Durability & Safe Emergency Eject:** Deflector shield + chassis hull absorb incoming
//!      fire; on hull overload the speeder smokes and safely ejects the Exile onto valid walkmesh
//!      (never insta-killing the player) and can be field-patched back online.
//!
//! ## Clean Integration Hooks (`engine/render/src/lib.rs`, `telos_runtime.rs`, `redeemed_playtest.rs`)
//!
//! 1. `engine/render/src/lib.rs`: add 1 line `pub mod player_speeder;`
//! 2. `tsl-sim::dialogue::run_vm` (or external dialogue script hook):
//!    - Forward `pr_spdr_*` scripts directly to
//!      `tsl_render::player_speeder::eval_speeder_dialogue_script(runner, &name)` (or
//!      `run_speeder_dialogue_script(runner, &name)`).
//! 3. `telos_runtime.rs` (`TelosOverhaulRuntime`):
//!    - Own `party_speeder: PartySpeederState`.
//!    - On area enter: `party_speeder.init_for_module(&module, Some(&runner), scene, wm);`
//!    - On area exit: `party_speeder.shutdown(scene);`
//!    - Sync wrecks from `@swoop-ai`: `party_speeder.sync_enemy_wrecks(&wrecks);`
//!    - On `pr_baodur_spdr` dialog close: call ONLY `party_speeder.sync_from_runner(runner);`
//!      (NEVER blindly auto-repair or grant Influence on close -- only the real clicked reply
//!      scripts `pr_spdr_scav` / `pr_spdr_rep` / `pr_spdr_col` / `pr_spdr_com` / `pr_spdr_solo`
//!      mutate globals and Bao-Dur Influence!).
//!    - Each frame on `231tel`/`233tel`:
//!      ```ignore
//!      party_speeder.update(dt, &ctx, scene, wm);
//!      party_speeder.render(scene);
//!      for w in party_speeder.drain_water_wakes() {
//!          telos_surface::push_swoop_wake(w.world_xy, w.time_s, w.strength, w.radius_m);
//!      }
//!      // Dispatch `drain_combat_actions()` (Force powers / grenades), `drain_sim_events()`
//!      // (blaster hits / position sync / dismount), and `drain_events()` (HUD notices / Bao-Dur dlg).
//!      ```
//!    - On interact press near broken/repaired speeder or enemy wreck:
//!      - If near unsalvaged wreck -> `party_speeder.try_salvage_wreck(exile_pos, Some(&mut runner))`
//!      - If `Broken`/`Scavenged` -> register `build_baodur_speeder_dlg(&SpeederDialogueContext::from_runner(runner))`
//!        as `"pr_baodur_spdr"` and launch `ActionStartConversation`
//!      - If `DisabledInCombat` -> `party_speeder.field_repair_disabled(bao_dur_in_party, repair_skill)`
//!      - If `Operational` -> `party_speeder.toggle_mount(exile_sim_id, exile_inst, exile_pos, scene, wm, ...)`
//! 4. `redeemed_playtest.rs`:
//!    - While `party_speeder.is_mounted()`, route movement keys + LMB/RMB/Force hotbar/`G` into
//!      `SpeederDriveInput` / `SpeederCombatInput`, apply `party_speeder.mounted_rider_pose()` to
//!      Exile, and forward `CastForcePowerFromSpeeder` / `ThrowGrenadeFromSpeeder` straight into
//!      the existing Force cast & parabolic grenade handlers without dismounting.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

use glam::{Quat, Vec2, Vec3};
use tsl_dialogue::model::{
    Camera as DlgCamera, Dlg, Link, LocText, Node as DlgNode, Res, Stage, angle_cycle,
    res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_sim::area::Thing;
use tsl_sim::disturbances::{
    NPC_BAODUR, SKILL_REPAIR, SUMMARY_EVENT_INFLUENCE_GAINED, exile_pc,
};
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{Emitter, EmitterDef, Particle, ParticleBlend, Render, Update, Values, key};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Blend, Geometry, Light, Material, Scene, SceneEmitter};
use crate::sound_calls::{self, Call};
use crate::window::SimSolidObstacle;

// ============================================================================
// 1. Canonical Constants, Globals, Sockets & Verified Retail WAV ResRefs
// ============================================================================

/// Persistent `GLOBALVARS.res` `KIND_NUMBER` state for the Telos Surface party utility speeder:
/// - `0`: `Broken` (Camp #1 `swpbike002` smoking, sparking, grounded askew)
/// - `1`: `Scavenged` (diagnostic parts stripped or enemy wreck repulsor regulator recovered)
/// - `2`: `Repaired` (rebuilt into rideable Old Republic party utility speeder)
pub const GLOBAL_TELOS_SPEEDER_STATE: &str = "PR_TEL_SPEEDER_ST";

/// Persistent `GLOBALVARS.res` `KIND_NUMBER` milestone & idempotency bitmask:
/// - `0x01`: Broken Camp #1 speeder inspected
/// - `0x02`: Diagnostic parts scavenged from broken speeder (`Repair`)
/// - `0x04`: Intact repulsor regulator salvaged from destroyed mercenary swoop wreck
/// - `0x08`: High-Repair Bao-Dur collaborative rebuild Influence Gain awarded (idempotent!)
/// - `0x10`: Repaired solo via Exile High-Repair jury-rig (or Bao-Dur comlink assist)
pub const GLOBAL_TELOS_SPEEDER_FLAGS: &str = "PR_TEL_SPEEDER_FL";

/// Custom dialogue ResRef for Bao-Dur's field-repair conversation (`<= 16` ASCII bytes).
pub const DLG_BAODUR_SPEEDER: &str = "pr_baodur_spdr";

/// Real NWScript action ResRefs bound onto actual choice reply nodes inside `pr_baodur_spdr`
/// (all `<= 16` lowercase ASCII bytes; exit/leave replies & `end_abort` stay strictly empty!).
pub const SCRIPT_SPEEDER_INSPECT: &str = "pr_spdr_insp";
pub const SCRIPT_SPEEDER_SCAVENGE: &str = "pr_spdr_scav";
pub const SCRIPT_SPEEDER_REPAIR_STD: &str = "pr_spdr_rep";
pub const SCRIPT_SPEEDER_REPAIR_COLLAB: &str = "pr_spdr_col";
pub const SCRIPT_SPEEDER_REPAIR_COMLINK: &str = "pr_spdr_com";
pub const SCRIPT_SPEEDER_REPAIR_SOLO: &str = "pr_spdr_solo";

/// Real NWScript conditional ResRefs bound onto `Link::active` inside `pr_baodur_spdr`
/// so KOTOR II's native dialogue VM evaluates every branch live against `Runner` state.
pub const COND_SPEEDER_STATE_BROKEN: &str = "pr_spdr_c_st0";
pub const COND_SPEEDER_STATE_SCAV: &str = "pr_spdr_c_st1";
pub const COND_SPEEDER_STATE_SCAV_BAO: &str = "pr_spdr_c_s1b";
pub const COND_SPEEDER_CAN_SCAV: &str = "pr_spdr_c_r6";
pub const COND_SPEEDER_BAODUR_IN_PARTY: &str = "pr_spdr_c_bao";
pub const COND_SPEEDER_NOT_BAODUR: &str = "pr_spdr_c_nbao";
pub const COND_SPEEDER_HAS_COMLINK: &str = "pr_spdr_c_hcom";
pub const COND_SPEEDER_COMLINK_READY: &str = "pr_spdr_c_com";
pub const COND_SPEEDER_CAN_REPAIR_BAO: &str = "pr_spdr_c_rstd";
pub const COND_SPEEDER_CAN_COLLAB_R10: &str = "pr_spdr_c_r10";
pub const COND_SPEEDER_NEED_PARTS: &str = "pr_spdr_c_need";
pub const COND_SPEEDER_CAN_SOLO: &str = "pr_spdr_c_solo";

/// Shared Old Republic standard-issue speeder GLB resref owned by `@swoop-ai`.
pub const SPEEDER_GLB_RESREF: &str = "pr_tel_surf_swoop";

// Compile-time enforcement of KOTOR II `GLOBALVARS.res` (<= 21 B) and ResRef (<= 16 B) caps.
const _: () = {
    assert!(GLOBAL_TELOS_SPEEDER_STATE.len() <= 21);
    assert!(GLOBAL_TELOS_SPEEDER_FLAGS.len() <= 21);
    assert!(DLG_BAODUR_SPEEDER.len() <= 16);
    assert!(SCRIPT_SPEEDER_INSPECT.len() <= 16);
    assert!(SCRIPT_SPEEDER_SCAVENGE.len() <= 16);
    assert!(SCRIPT_SPEEDER_REPAIR_STD.len() <= 16);
    assert!(SCRIPT_SPEEDER_REPAIR_COLLAB.len() <= 16);
    assert!(SCRIPT_SPEEDER_REPAIR_COMLINK.len() <= 16);
    assert!(SCRIPT_SPEEDER_REPAIR_SOLO.len() <= 16);
    assert!(COND_SPEEDER_STATE_BROKEN.len() <= 16);
    assert!(COND_SPEEDER_STATE_SCAV.len() <= 16);
    assert!(COND_SPEEDER_STATE_SCAV_BAO.len() <= 16);
    assert!(COND_SPEEDER_CAN_SCAV.len() <= 16);
    assert!(COND_SPEEDER_BAODUR_IN_PARTY.len() <= 16);
    assert!(COND_SPEEDER_NOT_BAODUR.len() <= 16);
    assert!(COND_SPEEDER_HAS_COMLINK.len() <= 16);
    assert!(COND_SPEEDER_COMLINK_READY.len() <= 16);
    assert!(COND_SPEEDER_CAN_REPAIR_BAO.len() <= 16);
    assert!(COND_SPEEDER_CAN_COLLAB_R10.len() <= 16);
    assert!(COND_SPEEDER_NEED_PARTS.len() <= 16);
    assert!(COND_SPEEDER_CAN_SOLO.len() <= 16);
};

pub const SPEEDER_GLOBAL_BROKEN: u8 = 0;
pub const SPEEDER_GLOBAL_SCAVENGED: u8 = 1;
pub const SPEEDER_GLOBAL_REPAIRED: u8 = 2;

pub const SPEEDER_FLAG_INSPECTED: u8 = 0x01;
pub const SPEEDER_FLAG_SCAVENGED_BROKEN: u8 = 0x02;
pub const SPEEDER_FLAG_SALVAGED_WRECK: u8 = 0x04;
pub const SPEEDER_FLAG_BAODUR_INFLUENCE: u8 = 0x08;
pub const SPEEDER_FLAG_SOLO_OR_COMLINK: u8 = 0x10;

/// Exact retail `231tel.git` Camp #1 idle `swpbike002` spawn coordinates & bearing.
pub const CAMP1_BROKEN_SPEEDER_POS_231TEL: [f32; 3] = [257.54, 195.37, 110.35];
pub const CAMP1_BROKEN_SPEEDER_YAW_231TEL: f32 = -3.142;

/// Clean outdoor arrival parking spot when bringing the repaired speeder into `233tel` from `231tel`.
pub const ARRIVAL_PARK_POS_233TEL: [f32; 3] = [471.80, 195.50, 102.50];
pub const ARRIVAL_PARK_YAW_233TEL: f32 = 1.15;

/// Exact retail `233tel.git` `to_232TEL` subterranean Military Base entrance trigger coordinates.
pub const INDOOR_TRANSITION_TO_232TEL_POS: [f32; 3] = [523.84, 205.20, 107.11];
/// Radius around `to_232TEL` / indoor transitions triggering automatic safe dismount & parking.
pub const INDOOR_AUTO_DISMOUNT_RADIUS_M: f32 = 6.5;

/// Canonical `231tel` coastal wading bay water level (`surfacemat 13`, synced 1:1 with `telos_surface.rs` `94.090`).
pub const CANONICAL_WATER_LEVEL_Z: f32 = 94.09;
/// Deep-ocean offshore Y limit in `231tel` (keeps player inside shallow wading bay, never into deep void).
pub const TEL231_DEEP_OCEAN_MIN_Y: f32 = 324.5;

/// Repair skill DCs & RPG rewards.
pub const REPAIR_SCAVENGE_DC: i32 = 6;
pub const REPAIR_BAODUR_INFLUENCE_DC: i32 = 10;
pub const REPAIR_SOLO_JURYRIG_DC: i32 = 12;
pub const REPAIR_SOLO_WITH_WRECK_DC: i32 = 10;
pub const REPAIR_FIELD_PATCH_DC: i32 = 6;
pub const BAODUR_REPAIR_INFLUENCE_GAIN: i32 = 8;
pub const XP_SPEEDER_SCAVENGE: i32 = 100;
pub const XP_SPEEDER_REPAIR_STANDARD: i32 = 200;
pub const XP_SPEEDER_REPAIR_COLLAB: i32 = 300;
pub const XP_SPEEDER_REPAIR_SOLO: i32 = 250;
pub const XP_SPEEDER_REPAIR_COMLINK: i32 = 150;

/// Status-summary GUI event code for XP gained (`gui_summary::event::XP = 2`).
const SUMMARY_EVENT_XP_GAINED: u8 = 2;

/// Broken idle speeder physical pose (grounded askew on skids, zero hover).
pub const BROKEN_GROUND_OFFSET_Z: f32 = 0.04;
pub const BROKEN_TILT_ROLL_RAD: f32 = -0.24;
pub const BROKEN_TILT_PITCH_RAD: f32 = 0.11;

/// Controlled utility speeder kinematics (tactical combat speeder, NOT a 40 m/s swoop racer!).
pub const SPEEDER_HOVER_HEIGHT_M: f32 = 0.85;
pub const SPEEDER_MAX_CRUISE_SPEED_MPS: f32 = 11.5;
pub const SPEEDER_MAX_BOOST_SPEED_MPS: f32 = 15.5;
pub const SPEEDER_MAX_REVERSE_SPEED_MPS: f32 = 4.8;
pub const SPEEDER_MAX_BANK_ROLL_RAD: f32 = 28.0 * PI / 180.0;
pub const SPEEDER_MAX_PITCH_RAD: f32 = 9.5 * PI / 180.0;
pub const SPEEDER_MAX_YAW_RATE_RAD_S: f32 = 2.45;
pub const SPEEDER_COLLISION_RADIUS_M: f32 = 1.05;
pub const SPEEDER_MOUNT_RADIUS_M: f32 = 3.8;
pub const SPEEDER_WRECK_SALVAGE_RADIUS_M: f32 = 4.2;

/// Foot-combat-consistent weapon timings, damage, and ballistic tuning.
pub const LIGHT_BLASTER_COOLDOWN_S: f32 = 0.24;
pub const LIGHT_BLASTER_DAMAGE: i32 = 14;
pub const LIGHT_BLASTER_SPEED_MPS: f32 = 52.0;
pub const LIGHT_BLASTER_RANGE_M: f32 = 44.0;

pub const HEAVY_BLASTER_CHARGE_S: f32 = 0.22;
pub const HEAVY_BLASTER_COOLDOWN_S: f32 = 1.35;
pub const HEAVY_BLASTER_DAMAGE: i32 = 36;
pub const HEAVY_BLASTER_SPEED_MPS: f32 = 44.0;
pub const HEAVY_BLASTER_RANGE_M: f32 = 48.0;
pub const HEAVY_BLASTER_STAGGER_S: f32 = 0.75;
pub const HEAVY_BLASTER_KNOCKBACK_MPS: f32 = 4.5;

pub const FORCE_CAST_SADDLE_COOLDOWN_S: f32 = 0.35;
pub const GRENADE_THROW_COOLDOWN_S: f32 = 1.15;
pub const GRENADE_GRAVITY_MPS2: f32 = 14.5;
pub const GRENADE_MIN_RANGE_M: f32 = 4.0;
pub const GRENADE_MAX_RANGE_M: f32 = 24.0;

/// Speeder hull & deflector shield durability.
pub const SPEEDER_BASE_MAX_HULL_HP: i32 = 120;
pub const SPEEDER_TUNED_MAX_HULL_HP: i32 = 135;
pub const SPEEDER_BASE_MAX_SHIELD_HP: i32 = 60;
pub const SPEEDER_TUNED_MAX_SHIELD_HP: i32 = 70;
pub const SPEEDER_SHIELD_REGEN_DELAY_S: f32 = 5.0;
pub const SPEEDER_SHIELD_REGEN_PER_S: f32 = 8.0;
pub const SPEEDER_EMERGENCY_EJECT_CHIP_DMG: i32 = 8;

/// Exact local-space anchor offsets on `pr_tel_surf_swoop.glb` v6 Old Republic model
/// (`+Z` up, `-Y` forward, `+X` right), aligned 1:1 with `@swoop-ai` (`#134`).
pub const SWOOP_SADDLE_LOCAL: Vec3 = Vec3::new(0.0, 0.34, 0.58);
pub const SWOOP_HANDLEBAR_LEFT_LOCAL: Vec3 = Vec3::new(-0.34, -0.15, 0.98);
pub const SWOOP_HANDLEBAR_RIGHT_LOCAL: Vec3 = Vec3::new(0.34, -0.15, 0.98);
pub const SWOOP_FOOTPEG_LEFT_LOCAL: Vec3 = Vec3::new(-0.46, 0.04, 0.24);
pub const SWOOP_FOOTPEG_RIGHT_LOCAL: Vec3 = Vec3::new(0.46, 0.04, 0.24);
pub const SWOOP_CANNON_LEFT_LOCAL: Vec3 = Vec3::new(-0.46, -2.38, 0.42);
pub const SWOOP_CANNON_RIGHT_LOCAL: Vec3 = Vec3::new(0.46, -2.38, 0.42);
pub const SWOOP_NOZZLES_LOCAL: [Vec3; 3] = [
    Vec3::new(-0.50, 1.84, 0.50),
    Vec3::new(0.50, 1.84, 0.50),
    Vec3::new(0.0, 1.76, 0.46),
];
pub const SWOOP_REPULSOR_LOCAL: [Vec3; 2] = [
    Vec3::new(0.0, -1.02, 0.14),
    Vec3::new(0.0, 0.84, 0.14),
];

/// Runtime-overridable socket profile so any millimeter refinement from `@swoop-ai`'s
/// Old Republic GLB rework snaps straight into `PartySpeederState` without edits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeederSocketProfile {
    pub saddle: Vec3,
    pub handlebar_left: Vec3,
    pub handlebar_right: Vec3,
    pub footpeg_left: Vec3,
    pub footpeg_right: Vec3,
    pub cannon_left: Vec3,
    pub cannon_right: Vec3,
    pub nozzles: [Vec3; 3],
    pub repulsors: [Vec3; 2],
}

impl Default for SpeederSocketProfile {
    fn default() -> Self {
        Self {
            saddle: SWOOP_SADDLE_LOCAL,
            handlebar_left: SWOOP_HANDLEBAR_LEFT_LOCAL,
            handlebar_right: SWOOP_HANDLEBAR_RIGHT_LOCAL,
            footpeg_left: SWOOP_FOOTPEG_LEFT_LOCAL,
            footpeg_right: SWOOP_FOOTPEG_RIGHT_LOCAL,
            cannon_left: SWOOP_CANNON_LEFT_LOCAL,
            cannon_right: SWOOP_CANNON_RIGHT_LOCAL,
            nozzles: SWOOP_NOZZLES_LOCAL,
            repulsors: SWOOP_REPULSOR_LOCAL,
        }
    }
}

/// Dedicated `sound_calls::Call::Loop2d` channel IDs (strictly disjoint from `phase_d_arcade`
/// `0x5000_*`, `space_combat` / `swoop_driveby` `0x5100_*`, and `citadel_flight` `0x5200_*`).
const SPEEDER_CH_ENGINE: u32 = 0x5300_0001;
const SPEEDER_CH_AUX: u32 = 0x5300_0002;
const SPEEDER_SFX_GROUP: u8 = 14;
const SPEEDER_BOLT_GROUP: u8 = 15;

/// Verified retail KOTOR II `sounds.bif` (`chitin.key`) WAV resrefs -- every entry is validated
/// against live retail `chitin.key` in unit tests (zero silent missing WAVs!).
pub const SFX_SPEEDER_ENGINE_LOOP: &str = "mgs_engine_01l";
pub const SFX_SPEEDER_HOVER_LOOP: &str = "mgs_hover_07l";
pub const SFX_SPEEDER_BROKEN_SPUTTER: &str = "mgs_bike_idle";
pub const SFX_SPEEDER_BOOST: &str = "mgs_accelpad";
pub const SFX_SPEEDER_SPARK_ARC: &str = "amb_elecarc_01";
pub const SFX_SPEEDER_SPARK_POP: &str = "amb_elecsprk_01";
pub const SFX_SPEEDER_WELD: &str = "as_welding_01";
pub const SFX_SPEEDER_SCAVENGE: &str = "gui_actuse";
pub const SFX_SPEEDER_POWER_UP: &str = "cs_droidactive";
pub const SFX_SPEEDER_REPAIR_DONE: &str = "gui_complete";
pub const SFX_SPEEDER_LIGHT_BLASTER: &str = "cb_sh_hvybl1";
pub const SFX_SPEEDER_HEAVY_BLASTER: &str = "cb_sh_pwrblast1";
pub const SFX_SPEEDER_HEAVY_CHARGE: &str = "cb_ls_powerup";
pub const SFX_SPEEDER_BOLT_HIT_LIGHT: &str = "cb_ht_blastmetal";
pub const SFX_SPEEDER_BOLT_HIT_HEAVY: &str = "cb_ht_bllrgmetal";
pub const SFX_SPEEDER_FORCE_CAST: &str = "v_useforce";
pub const SFX_SPEEDER_GRENADE_THROW: &str = "cs_grentoss";
pub const SFX_SPEEDER_HULL_HIT: &str = "mgs_bike_dmg";
pub const SFX_SPEEDER_METAL_SCRAPE: &str = "bf_large_metal";
pub const SFX_SPEEDER_SHIELD_UP: &str = "gen_shieldbluon";
pub const SFX_SPEEDER_SHIELD_DOWN: &str = "gen_shieldbluoff";
pub const SFX_SPEEDER_DISABLED_BLAST: &str = "v_drdexpld_01";

/// Complete manifest of all retail WAV resrefs referenced by `player_speeder.rs`.
pub const ALL_SPEEDER_SFX_RESREFS: &[&str] = &[
    SFX_SPEEDER_ENGINE_LOOP,
    SFX_SPEEDER_HOVER_LOOP,
    SFX_SPEEDER_BROKEN_SPUTTER,
    SFX_SPEEDER_BOOST,
    SFX_SPEEDER_SPARK_ARC,
    SFX_SPEEDER_SPARK_POP,
    SFX_SPEEDER_WELD,
    SFX_SPEEDER_SCAVENGE,
    SFX_SPEEDER_POWER_UP,
    SFX_SPEEDER_REPAIR_DONE,
    SFX_SPEEDER_LIGHT_BLASTER,
    SFX_SPEEDER_HEAVY_BLASTER,
    SFX_SPEEDER_HEAVY_CHARGE,
    SFX_SPEEDER_BOLT_HIT_LIGHT,
    SFX_SPEEDER_BOLT_HIT_HEAVY,
    SFX_SPEEDER_FORCE_CAST,
    SFX_SPEEDER_GRENADE_THROW,
    SFX_SPEEDER_HULL_HIT,
    SFX_SPEEDER_METAL_SCRAPE,
    SFX_SPEEDER_SHIELD_UP,
    SFX_SPEEDER_SHIELD_DOWN,
    SFX_SPEEDER_DISABLED_BLAST,
];

/// `231tel` major rock/boulder obstacle cylinders `(cx, cy, radius_with_margin)` matching `swoop_driveby.rs`.
const OBSTACLE_CYLINDERS_231TEL: [(f32, f32, f32); 3] = [
    (368.3, 232.3, 9.2),  // `231telD.Cylinder01` (r=8.2m + 1.0m utility speeder clearance)
    (397.0, 247.0, 8.2),  // `231telD.Cylinder03` (r=7.2m + 1.0m clearance)
    (357.5, 319.0, 10.2), // Coastal rock reef north of wading bay
];

const BOLT_POOL_LEN: usize = 20;
const MAX_PARTICLES_PER_EMITTER: usize = 240;

// ============================================================================
// 2. Public Types -- State Machine, Input, Combat, Wakes, Wrecks & Events
// ============================================================================

/// Operational lifecycle state of the party's Telos Surface utility speeder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeederCondition {
    /// Initial Camp #1 state (`PR_TEL_SPEEDER_ST == 0`): smoking, sparking, grounded askew.
    Broken,
    /// Diagnostic parts stripped or enemy wreck regulator recovered (`PR_TEL_SPEEDER_ST == 1`).
    Scavenged,
    /// Repaired and rideable by the Exile (`PR_TEL_SPEEDER_ST == 2`).
    Operational,
    /// Knocked offline by heavy combat fire; Exile safely ejected, ready for field patch-up.
    DisabledInCombat,
}

impl SpeederCondition {
    #[inline]
    pub fn from_global_state(val: u8) -> Self {
        match val {
            SPEEDER_GLOBAL_SCAVENGED => Self::Scavenged,
            v if v >= SPEEDER_GLOBAL_REPAIRED => Self::Operational,
            _ => Self::Broken,
        }
    }

    #[inline]
    pub fn to_global_state(self) -> u8 {
        match self {
            Self::Broken => SPEEDER_GLOBAL_BROKEN,
            Self::Scavenged => SPEEDER_GLOBAL_SCAVENGED,
            Self::Operational | Self::DisabledInCombat => SPEEDER_GLOBAL_REPAIRED,
        }
    }
}

/// Surface plume & wake classification directly matching `telos_surface` / `swoop_driveby`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeederSurfaceKind {
    TurfDust,
    SandDust,
    WaterSpray,
}

/// Live expanding repulsor wake emitted over `231tel` shallow coastal bay water (`mat 13`),
/// ready for `telos_surface::push_swoop_wake(w.world_xy, w.time_s, w.strength, w.radius_m)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeederWaterWake {
    pub world_xy: [f32; 2],
    pub time_s: f32,
    pub strength: f32,
    pub radius_m: f32,
}

/// Destroyed enemy mercenary speeder wreck that can be scavenged for an intact repulsor regulator
/// (1:1 field parity with `@swoop-ai`'s `SwoopWreckSalvage` from `#134`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WreckSalvageSpot {
    pub bike_index: usize,
    pub pos: Vec3,
    pub salvaged: bool,
}

/// Optional caller-supplied indoor transition threshold (e.g. `to_232TEL`, bunker door, shuttle cabin).
#[derive(Clone, Debug, PartialEq)]
pub struct IndoorTransitionZone {
    pub label: String,
    pub pos: Vec3,
    pub radius_m: f32,
}

/// Familiar foot-combat-consistent driving controls while mounted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpeederDriveInput {
    /// Forward/reverse throttle (`-1.0..=1.0`, W/S or left-stick Y).
    pub throttle: f32,
    /// Steering yaw (`-1.0..=1.0`; positive = steer left/CCW, negative = steer right/CW).
    pub steer: f32,
    /// Boost/sprint modifier (`Shift` / sprint button) up to `15.5 m/s`.
    pub boost: bool,
    /// Optional reticle / camera aim direction (normalized world vector) for cannon gimbal assist.
    pub aim_dir: Option<Vec3>,
    /// Optional world-space point under cursor / locked target for cannon & grenade targeting.
    pub aim_world_point: Option<Vec3>,
    /// Optional currently locked hostile `sim_id` (shared with foot-combat lock-on).
    pub locked_target_sim_id: Option<u32>,
}

/// Foot-combat-consistent mounted combat input (`LMB`, `RMB`, Force hotbar, `G` grenade, dismount).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpeederCombatInput {
    /// `LMB` / Light Attack button: rapid-fire twin light built-in speeder blasters.
    pub light_attack: bool,
    /// `RMB` / Heavy Attack button: overcharged heavy twin laser cannon shot.
    pub heavy_attack: bool,
    /// Hotbar Force Power slot (`Some(0..=7)`) or Force Cast button pressed directly from the saddle.
    pub force_power_slot: Option<u8>,
    /// `G` / Grenade button pressed directly from the saddle.
    pub throw_grenade: bool,
    /// Equipped grenade item resref (e.g. `"g_w_fraggren01"`, `"g_w_iongren01"`).
    pub grenade_resref: Option<String>,
    /// Interact / Dismount button pressed while riding.
    pub dismount_pressed: bool,
}

/// Snapshot of a hostile actor targetable by speeder blasters, Force powers, and saddle grenades.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeederHostileSnap {
    pub sim_id: u32,
    pub position: Vec3,
    pub radius_m: f32,
    pub height_m: f32,
    pub alive: bool,
    pub is_droid_or_turret: bool,
    pub is_mounted_swoop: bool,
}

/// Snapshot of a party companion for safe trailing escort formation while the Exile rides.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeederCompanionSnap {
    pub sim_id: u32,
    pub scene_inst: Option<usize>,
    pub position: Vec3,
    pub alive: bool,
}

/// Per-frame runtime context passed into `PartySpeederState::update`.
#[derive(Clone, Debug, Default)]
pub struct SpeederUpdateContext<'a> {
    pub module_name: &'a str,
    pub paused: bool,
    pub in_dialog: bool,
    pub listener_pos: Vec3,
    pub exile_pos: Vec3,
    pub exile_sim_id: u32,
    pub exile_scene_inst: Option<usize>,
    pub drive: SpeederDriveInput,
    pub combat: SpeederCombatInput,
    pub hostiles: &'a [SpeederHostileSnap],
    pub companions: &'a [SpeederCompanionSnap],
    /// Non-saved synthetic room/prop AABB colliders matching `SimArea::extra_colliders`
    /// (`(min_xyz, max_xyz, pad_m)` from `env_overhaul::load_room_replacement_colliders_for_scene`).
    pub extra_colliders: &'a [([f32; 3], [f32; 3], f32)],
    /// Solid `.pwk` placeable obstacles extracted via `window::extract_solid_placeable_obstacles`.
    pub solid_obstacles: &'a [SimSolidObstacle],
    /// Additional indoor transition zones beyond built-in `233tel` `to_232TEL`.
    pub indoor_zones: &'a [IndoorTransitionZone],
}

/// Live world-space pose for seating the Exile cleanly on the speeder saddle with hand/foot anchors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountedRiderPose {
    pub root_pos: Vec3,
    pub root_rot: Quat,
    pub saddle_world: Vec3,
    pub left_hand_world: Vec3,
    pub right_hand_world: Vec3,
    pub left_foot_world: Vec3,
    pub right_foot_world: Vec3,
    pub casting_force: bool,
    pub throwing_grenade: bool,
}

/// Safe walkmesh-validated trailing escort waypoint computed for an active party companion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompanionEscortOrder {
    pub sim_id: u32,
    pub scene_inst: Option<usize>,
    pub target_pos: Vec3,
    pub target_yaw: f32,
    pub needs_catchup_warp: bool,
}

/// Damage kind dealt by the speeder's built-in twin blasters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeederShotKind {
    LightTwinBlaster,
    HeavyOverchargedCannon,
}

/// Direct saddle combat pass-through actions that keep the Exile mounted (zero forced dismount!).
#[derive(Clone, Debug, PartialEq)]
pub enum SpeederCombatAction {
    /// Cast a Jedi Force Power directly from atop the utility speeder.
    CastForcePowerFromSpeeder {
        power_slot: u8,
        target_sim_id: Option<u32>,
        cast_origin: Vec3,
        cast_dir: Vec3,
    },
    /// Throw an equipped grenade along a clean ballistic arc directly from the saddle.
    ThrowGrenadeFromSpeeder {
        grenade_resref: String,
        target_sim_id: Option<u32>,
        launch_origin: Vec3,
        launch_velocity: Vec3,
        target_pos: Vec3,
        flight_time_s: f32,
    },
}

/// Authoritative sim sync events emitted by the party speeder for `tsl-sim` / `telos_runtime.rs`.
#[derive(Clone, Debug, PartialEq)]
pub enum SpeederSimEvent {
    /// Keep Exile's `tsl-sim` creature position aligned with the mounted speeder.
    SyncRiderPosition {
        sim_id: u32,
        pos: Vec3,
        yaw: f32,
    },
    /// Built-in twin light or heavy overcharged blaster bolt struck a hostile actor.
    DamageHostile {
        target_sim_id: u32,
        damage: i32,
        kind: SpeederShotKind,
        hit_pos: Vec3,
        impulse: Vec3,
        stagger_s: f32,
    },
    /// Companion escort positioning order while the Exile rides.
    EscortCompanion(CompanionEscortOrder),
    /// Rider dismounted onto valid walkmesh ground.
    RiderDismounted {
        sim_id: u32,
        land_pos: Vec3,
        yaw: f32,
        emergency_eject: bool,
        nonlethal_chip_damage: i32,
    },
}

/// High-level gameplay & HUD notification events emitted by `PartySpeederState`.
#[derive(Clone, Debug, PartialEq)]
pub enum SpeederEvent {
    WreckPartSalvaged {
        bike_index: usize,
        pos: Vec3,
    },
    Mounted {
        pos: Vec3,
    },
    Dismounted {
        pos: Vec3,
    },
    AutoDismountedForIndoor {
        reason: String,
        parked_pos: Vec3,
        dismount_pos: Vec3,
    },
    ShieldDepleted,
    EmergencyEjected {
        eject_pos: Vec3,
        rider_chip_damage: i32,
    },
    FieldPatchedOnline {
        hull_hp: i32,
        shield_hp: i32,
    },
    HudNotice(String),
}

/// Result of incoming hostile fire hitting the mounted utility speeder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeederDamageOutcome {
    pub shield_absorbed: i32,
    pub hull_damage: i32,
    pub rider_splash_damage: i32,
    pub disabled_and_ejected: bool,
}

/// Contextual world-space interact prompt for the speeder or nearby enemy wreck.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeederInteractPrompt {
    pub label: String,
    pub world_pos: Vec3,
    pub distance_m: f32,
    pub kind: SpeederInteractKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeederInteractKind {
    InspectBrokenSpeeder,
    RepairScavengedSpeeder,
    SalvageEnemyWreck(usize),
    MountSpeeder,
    FieldPatchDisabledSpeeder,
}

/// Compact read-only HUD telemetry snapshot for mounted speeder UI gauges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeederHudSnapshot {
    pub condition: SpeederCondition,
    pub mounted: bool,
    pub speed_mps: f32,
    pub max_speed_mps: f32,
    pub boosting: bool,
    pub hull_hp: i32,
    pub hull_max_hp: i32,
    pub shield_hp: i32,
    pub shield_max_hp: i32,
    pub light_cd_frac: f32,
    pub heavy_cd_frac: f32,
    pub heavy_charging: bool,
    pub heavy_charging_frac: f32,
    pub grenade_cd_frac: f32,
    pub surface_kind: SpeederSurfaceKind,
}

// ============================================================================
// 3. Persistent Global Helpers & Bao-Dur Field-Repair Dialogue (`pr_baodur_spdr`)
// ============================================================================

/// Returns `true` for outdoor Telos IV Surface modules where the utility speeder operates.
#[inline]
pub fn is_telos_surface_speeder_module(module: &str) -> bool {
    let low = module.trim().to_ascii_lowercase();
    matches!(low.as_str(), "231tel" | "233tel")
}

/// Ensures `PR_TEL_SPEEDER_ST` and `PR_TEL_SPEEDER_FL` exist as `KIND_NUMBER` globals.
pub fn ensure_speeder_globals(runner: &mut Runner) {
    for key in [GLOBAL_TELOS_SPEEDER_STATE, GLOBAL_TELOS_SPEEDER_FLAGS] {
        let bytes = key.as_bytes();
        if globals::find(&runner.server.globals, bytes).is_none() {
            let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
        }
    }
}

pub fn get_speeder_global(runner: &Runner, name: &str) -> u8 {
    let (found, val) = globals::get_value_number(&runner.server.globals, name.as_bytes());
    if matches!(found, globals::Found::Index(_)) {
        val
    } else {
        0
    }
}

pub fn set_speeder_global(runner: &mut Runner, name: &str, value: u8) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
    globals::set_value_number(&mut runner.server.globals, bytes, value);
}

/// Reads effective Repair skill rank (`skill_ranks[SKILL_REPAIR] + INT modifier`, min `0`)
/// for a creature in `runner`.
pub fn effective_repair_skill(runner: &Runner, creature_id: u32) -> i32 {
    let Some(c) = runner.creature_of(creature_id) else {
        return 0;
    };
    let rank = i32::from(
        c.data
            .stats
            .rules
            .skill_ranks
            .get(usize::from(SKILL_REPAIR))
            .copied()
            .unwrap_or(0),
    );
    // GFF ability index 2 is Intelligence (`[STR, DEX, INT, WIS, CON, CHA]`).
    let int_score = i32::from(c.data.stats.abilities[2]);
    let int_mod = (int_score - 10).div_euclid(2);
    (rank + int_mod).max(0)
}

/// Awards Bao-Dur influence (`+delta`) cleanly in `PARTYTABLE.res` and queues the authentic
/// KOTOR II `statussummary_p` notice (`Influence Gained: Bao-Dur`).
pub fn apply_baodur_repair_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        let idx = NPC_BAODUR as usize;
        if table.influence.len() <= idx {
            table.influence.resize(12.max(idx + 1), -1);
        }
        let mut cur = table.influence[idx] as i32;
        if cur < 0 {
            cur = 50;
        }
        table.influence[idx] = i64::from((cur + delta).clamp(0, 100));
    }
    if delta > 0 {
        runner
            .server
            .summary_events
            .push((SUMMARY_EVENT_INFLUENCE_GAINED, NPC_BAODUR));
    }
}

fn award_exile_xp(runner: &mut Runner, amount: i32) {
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
    runner
        .server
        .summary_events
        .push((SUMMARY_EVENT_XP_GAINED, amount as u32));
}

/// Checks if Bao-Dur is currently in the active party or recruited/available on comlink.
pub fn detect_baodur_presence(runner: &Runner) -> (bool, bool) {
    let in_active_party = runner.server.party.creatures.iter().any(|&cid| {
        runner.creature_of(cid).is_some_and(|c| {
            let tag = String::from_utf8_lossy(&c.data.object.tag).to_ascii_lowercase();
            tag.contains("baodur") || tag == "bao_dur"
        })
    });
    let recruited = in_active_party
        || runner.server.party.table.as_ref().is_some_and(|t| {
            t.npcs
                .get(NPC_BAODUR as usize)
                .is_some_and(|n| n.available)
        });
    (in_active_party, recruited)
}

/// Snapshot of Exile + Bao-Dur skills & inventory parts driving `pr_baodur_spdr`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeederDialogueContext {
    pub exile_repair: i32,
    pub party_best_repair: i32,
    pub baodur_in_party: bool,
    pub baodur_on_comlink: bool,
    pub has_wreck_regulator: bool,
    pub already_scavenged_broken: bool,
    pub condition: SpeederCondition,
}

impl SpeederDialogueContext {
    /// Extracts live repair skills, Bao-Dur presence, and persistent quest state from `runner`.
    pub fn from_runner(runner: &Runner) -> Self {
        let exile_id = exile_pc(runner).unwrap_or(0);
        let exile_repair = effective_repair_skill(runner, exile_id);
        let mut party_best = exile_repair;
        for &cid in &runner.server.party.creatures {
            party_best = party_best.max(effective_repair_skill(runner, cid));
        }
        let (baodur_in_party, baodur_recruited) = detect_baodur_presence(runner);
        let st = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE);
        let flags = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
        Self {
            exile_repair,
            party_best_repair: party_best,
            baodur_in_party,
            baodur_on_comlink: !baodur_in_party && baodur_recruited,
            has_wreck_regulator: (flags & SPEEDER_FLAG_SALVAGED_WRECK) != 0,
            already_scavenged_broken: (flags & SPEEDER_FLAG_SCAVENGED_BROKEN) != 0,
            condition: SpeederCondition::from_global_state(st),
        }
    }

    #[inline]
    pub fn can_scavenge_broken(&self) -> bool {
        self.party_best_repair >= REPAIR_SCAVENGE_DC
    }

    #[inline]
    pub fn has_repair_parts(&self) -> bool {
        self.has_wreck_regulator || self.already_scavenged_broken
    }

    #[inline]
    pub fn can_baodur_collab_influence(&self) -> bool {
        self.baodur_in_party && self.exile_repair >= REPAIR_BAODUR_INFLUENCE_DC
    }

    #[inline]
    pub fn can_solo_juryrig(&self) -> bool {
        let dc = if self.has_wreck_regulator {
            REPAIR_SOLO_WITH_WRECK_DC
        } else {
            REPAIR_SOLO_JURYRIG_DC
        };
        self.exile_repair >= dc
    }
}

/// Evaluates a `pr_spdr_*` conditional or executes a `pr_spdr_*` action script from
/// `pr_baodur_spdr` directly against live `Runner` state (matching `tsl_sim::dialogue::run_vm`'s
/// exact `Option<Option<i32>>` convention):
/// - `None`: `script_name` is not owned by `player_speeder`.
/// - `Some(Some(0 | 1))`: conditional script evaluated cleanly.
/// - `Some(None)`: action script executed cleanly.
///
/// Only clicking an actual scavenge/repair/collab reply executes a mutating script; pressing
/// Escape (`end_abort`) or selecting any exit/leave reply executes zero mutating scripts.
pub fn eval_speeder_dialogue_script(runner: &mut Runner, script_name: &str) -> Option<Option<i32>> {
    let low = script_name.trim().to_ascii_lowercase();
    if !low.starts_with("pr_spdr_") {
        return None;
    }
    let ctx = SpeederDialogueContext::from_runner(runner);
    let b = |cond: bool| Some(Some(i32::from(cond)));

    match low.as_str() {
        // --- Link conditionals (`Link::active`) ---
        COND_SPEEDER_STATE_BROKEN => {
            b(ctx.condition == SpeederCondition::Broken && !ctx.has_repair_parts())
        }
        COND_SPEEDER_STATE_SCAV => b(ctx.condition == SpeederCondition::Scavenged
            || (ctx.condition == SpeederCondition::Broken && ctx.has_repair_parts())),
        COND_SPEEDER_STATE_SCAV_BAO => b(ctx.baodur_in_party
            && (ctx.condition == SpeederCondition::Scavenged
                || (ctx.condition == SpeederCondition::Broken && ctx.has_repair_parts()))),
        COND_SPEEDER_CAN_SCAV => b(ctx.can_scavenge_broken()),
        COND_SPEEDER_BAODUR_IN_PARTY => b(ctx.baodur_in_party),
        COND_SPEEDER_NOT_BAODUR => b(!ctx.baodur_in_party),
        COND_SPEEDER_HAS_COMLINK => b(ctx.baodur_on_comlink),
        COND_SPEEDER_COMLINK_READY => {
            b(ctx.baodur_on_comlink && (ctx.has_repair_parts() || ctx.can_scavenge_broken()))
        }
        COND_SPEEDER_CAN_REPAIR_BAO => {
            b(ctx.baodur_in_party && (ctx.has_repair_parts() || ctx.can_scavenge_broken()))
        }
        COND_SPEEDER_CAN_COLLAB_R10 => b(ctx.can_baodur_collab_influence()
            && (ctx.has_repair_parts() || ctx.can_scavenge_broken())),
        COND_SPEEDER_NEED_PARTS => b(!(ctx.has_repair_parts() || ctx.can_scavenge_broken())),
        COND_SPEEDER_CAN_SOLO => {
            b(ctx.can_solo_juryrig() && (ctx.has_repair_parts() || ctx.can_scavenge_broken()))
        }

        // --- Node action scripts (`DlgNode::script`) ---
        SCRIPT_SPEEDER_INSPECT => {
            ensure_speeder_globals(runner);
            let fl = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
            set_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS, fl | SPEEDER_FLAG_INSPECTED);
            Some(None)
        }
        SCRIPT_SPEEDER_SCAVENGE => {
            if ctx.can_scavenge_broken() {
                ensure_speeder_globals(runner);
                if get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE) < SPEEDER_GLOBAL_SCAVENGED
                {
                    set_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_SCAVENGED);
                    award_exile_xp(runner, XP_SPEEDER_SCAVENGE);
                }
                let fl = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
                set_speeder_global(
                    runner,
                    GLOBAL_TELOS_SPEEDER_FLAGS,
                    fl | SPEEDER_FLAG_INSPECTED | SPEEDER_FLAG_SCAVENGED_BROKEN,
                );
                play_sfx_2d(SFX_SPEEDER_SCAVENGE, 96);
            }
            Some(None)
        }
        SCRIPT_SPEEDER_REPAIR_STD => {
            if ctx.baodur_in_party && (ctx.has_repair_parts() || ctx.can_scavenge_broken()) {
                ensure_speeder_globals(runner);
                if get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE) < SPEEDER_GLOBAL_REPAIRED
                {
                    set_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_REPAIRED);
                    award_exile_xp(runner, XP_SPEEDER_REPAIR_STANDARD);
                }
                play_sfx_2d(SFX_SPEEDER_WELD, 98);
                play_sfx_2d(SFX_SPEEDER_POWER_UP, 105);
                play_sfx_2d(SFX_SPEEDER_REPAIR_DONE, 96);
            }
            Some(None)
        }
        SCRIPT_SPEEDER_REPAIR_COLLAB => {
            if ctx.can_baodur_collab_influence()
                && (ctx.has_repair_parts() || ctx.can_scavenge_broken())
            {
                ensure_speeder_globals(runner);
                if get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE) < SPEEDER_GLOBAL_REPAIRED
                {
                    set_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_REPAIRED);
                    award_exile_xp(runner, XP_SPEEDER_REPAIR_COLLAB);
                }
                let fl = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
                if (fl & SPEEDER_FLAG_BAODUR_INFLUENCE) == 0 {
                    set_speeder_global(
                        runner,
                        GLOBAL_TELOS_SPEEDER_FLAGS,
                        fl | SPEEDER_FLAG_BAODUR_INFLUENCE,
                    );
                    apply_baodur_repair_influence(runner, BAODUR_REPAIR_INFLUENCE_GAIN);
                }
                play_sfx_2d(SFX_SPEEDER_WELD, 100);
                play_sfx_2d(SFX_SPEEDER_POWER_UP, 108);
                play_sfx_2d(SFX_SPEEDER_REPAIR_DONE, 100);
            }
            Some(None)
        }
        SCRIPT_SPEEDER_REPAIR_COMLINK => {
            if ctx.baodur_on_comlink && (ctx.has_repair_parts() || ctx.can_scavenge_broken()) {
                ensure_speeder_globals(runner);
                if get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE) < SPEEDER_GLOBAL_REPAIRED
                {
                    set_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_REPAIRED);
                    award_exile_xp(runner, XP_SPEEDER_REPAIR_COMLINK);
                }
                let fl = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
                set_speeder_global(
                    runner,
                    GLOBAL_TELOS_SPEEDER_FLAGS,
                    fl | SPEEDER_FLAG_SOLO_OR_COMLINK,
                );
                play_sfx_2d(SFX_SPEEDER_WELD, 96);
                play_sfx_2d(SFX_SPEEDER_POWER_UP, 102);
                play_sfx_2d(SFX_SPEEDER_REPAIR_DONE, 96);
            }
            Some(None)
        }
        SCRIPT_SPEEDER_REPAIR_SOLO => {
            if ctx.can_solo_juryrig() && (ctx.has_repair_parts() || ctx.can_scavenge_broken()) {
                ensure_speeder_globals(runner);
                if get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE) < SPEEDER_GLOBAL_REPAIRED
                {
                    set_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_REPAIRED);
                    award_exile_xp(runner, XP_SPEEDER_REPAIR_SOLO);
                }
                let fl = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
                set_speeder_global(
                    runner,
                    GLOBAL_TELOS_SPEEDER_FLAGS,
                    fl | SPEEDER_FLAG_SOLO_OR_COMLINK,
                );
                play_sfx_2d(SFX_SPEEDER_WELD, 96);
                play_sfx_2d(SFX_SPEEDER_POWER_UP, 104);
                play_sfx_2d(SFX_SPEEDER_REPAIR_DONE, 96);
            }
            Some(None)
        }
        _ => None,
    }
}

/// Convenience boolean dispatcher for `tsl-sim::dialogue::run_vm` or live runtime callers:
/// - For `pr_spdr_c_*` conditionals: updates `runner.server.dialogue.vm_result` and returns `v != 0`.
/// - For `pr_spdr_*` action scripts: executes the action and returns `true`.
/// - For any unrelated script name: returns `false`.
pub fn run_speeder_dialogue_script(runner: &mut Runner, script_name: &str) -> bool {
    match eval_speeder_dialogue_script(runner, script_name) {
        Some(Some(v)) => {
            runner.server.dialogue.vm_result = (3, v as u32);
            v != 0
        }
        Some(None) => true,
        None => false,
    }
}

/// Builds the complete native KOTOR II [`Dlg`] tree for `pr_baodur_spdr` with real
/// `<= 16`-byte lowercase ASCII NWScript conditionals (`Link::active`) and action scripts
/// (`DlgNode::script`) bound onto every scavenge/repair/collab choice node.
///
/// Pressing Escape (`end_abort`) or selecting any exit/leave reply runs zero mutating scripts.
pub fn build_baodur_speeder_dlg(ctx: &SpeederDialogueContext) -> Dlg {
    let inspect_text = if ctx.baodur_in_party {
        "This standard-issue Old Republic utility speeder lies grounded askew on its skids. Blue arcs snap across a cracked forward repulsor shroud while dark smoke curls from the starboard vent. Bao-Dur crouches beside the cowling, his remote scanning the burned conduit bus."
    } else {
        "This standard-issue Old Republic utility speeder lies grounded askew on its skids. Blue arcs snap across a cracked forward repulsor shroud, dark smoke curls from the vent, and its repulsor coils sputter with a dead low hum."
    };

    let scav_text = if ctx.has_wreck_regulator {
        "The salvaged mercenary repulsor regulator and power cell match this Czerka-built Republic surplus chassis bolt for bolt. With the fused harness cleared out, the twin nose blasters and hover thrusters are ready to be bridged back online."
    } else {
        "You pull a handful of intact harness couplings and isolate the shorted coil bus. The primary repulsor regulator is scorched, though the frame, deflector emitters, and twin utility blasters are still sound. Either a skilled tech can bridge the surplus manifold or an intact regulator from a downed mercenary speeder would drop straight in."
    };

    let offer_text = if ctx.has_wreck_regulator {
        "General, that regulator you pulled off the mercenary wreck is a clean match. These are standard-issue Republic surplus frames -- Czerka stamps the same modular repulsor coils into half the utility bikes in the sector. Give me a minute with the hydrospanner and we will have steady hover, shield bracing, and live nose blasters."
    } else if ctx.already_scavenged_broken || ctx.can_scavenge_broken() {
        "Easy fix, General. Standard-issue Old Republic utility frame -- Czerka and Republic surplus coils use the exact same three-pin bridge. It will not outrun a swoop racer, and I would not want it to on these cliffs, but I can bring the repulsors, shields, and light twin blasters back online."
    } else {
        "The frame is solid, General, just standard-issue Republic surplus. Problem is the primary repulsor regulator fused straight through the housing. If we knock down one of the mercenary speeders patrolling the zone and scavenge its intact regulator -- or clear the shorted relays with some field Repair -- I can bridge these coils in no time."
    };

    let solo_dc = if ctx.has_wreck_regulator {
        REPAIR_SOLO_WITH_WRECK_DC
    } else {
        REPAIR_SOLO_JURYRIG_DC
    };

    // Replies (indices 0..=16) -- ONLY actual scavenge/repair/collab replies carry action scripts!
    let replies = vec![
        // 0: [Repair 6] Scavenge broken speeder -> pr_spdr_scav -> Entry 2 (Bao-Dur) or Entry 1
        dlg_node_script(
            "",
            &format!(
                "[Repair {}] Strip the fused relays and salvage intact manifold couplings.",
                REPAIR_SCAVENGE_DC
            ),
            SCRIPT_SPEEDER_SCAVENGE,
            vec![
                dlg_link_active(2, COND_SPEEDER_BAODUR_IN_PARTY),
                dlg_link_active(1, COND_SPEEDER_NOT_BAODUR),
            ],
        ),
        // 1: Ask Bao-Dur directly -> Entry 2 (non-mutating)
        dlg_node_script(
            "",
            "Bao-Dur, take a look at this frame. Can you get it airborne?",
            "",
            vec![dlg_link(2)],
        ),
        // 2: [Comlink] Patch Bao-Dur in -> Entry 1 (non-mutating)
        dlg_node_script(
            "",
            "[Comlink] Patch Bao-Dur in and transmit the chassis diagnostic.",
            "",
            vec![dlg_link(1)],
        ),
        // 3: Leave wreck (non-mutating exit -> zero state change, zero Influence!)
        dlg_node_script("", "Leave the wreck for now.", "", Vec::new()),
        // 4: From ScavengedDiagnosis -> Ask Bao-Dur (non-mutating)
        dlg_node_script(
            "",
            "We have usable parts now. Bao-Dur, can you bridge the coils?",
            "",
            vec![dlg_link(2)],
        ),
        // 5: [Comlink] Repair via Bao-Dur comlink -> pr_spdr_com -> Entry 4
        dlg_node_script(
            "",
            "[Comlink] Call Bao-Dur to walk through bridging the repulsor regulator.",
            SCRIPT_SPEEDER_REPAIR_COMLINK,
            vec![dlg_link(4)],
        ),
        // 6: [Repair 10/12] Solo field jury-rig -> pr_spdr_solo -> Entry 5
        dlg_node_script(
            "",
            &format!(
                "[Repair {}] Field-jury-rig the repulsor manifold and bypass the blown shunt solo.",
                solo_dc
            ),
            SCRIPT_SPEEDER_REPAIR_SOLO,
            vec![dlg_link(5)],
        ),
        // 7: Step back (non-mutating exit)
        dlg_node_script("", "Step back for now.", "", Vec::new()),
        // 8: [Repair 10] High-Repair collaborative rebuild w/ Bao-Dur -> pr_spdr_col -> Entry 3
        dlg_node_script(
            "",
            &format!(
                "[Repair {}] The stabilizer relay is lagging half a cycle behind the main coil. Let me bridge the secondary shunt while you weld the manifold.",
                REPAIR_BAODUR_INFLUENCE_DC
            ),
            SCRIPT_SPEEDER_REPAIR_COLLAB,
            vec![dlg_link(3)],
        ),
        // 9: Standard Bao-Dur repair -> pr_spdr_rep -> Entry 6 (0 Bao-Dur Influence)
        dlg_node_script(
            "",
            "Do it, Bao-Dur. Patch the coils and get us a ride.",
            SCRIPT_SPEEDER_REPAIR_STD,
            vec![dlg_link(6)],
        ),
        // 10: Ask Bao-Dur where to find parts -> Entry 7 (non-mutating)
        dlg_node_script(
            "",
            "Where do we find an intact regulator out here?",
            "",
            vec![dlg_link(7)],
        ),
        // 11: Hold off on repairs (non-mutating exit -> zero state change, zero Influence!)
        dlg_node_script("", "Hold off on repairs for now.", "", Vec::new()),
        // 12..16: Closing acknowledgements (non-mutating exits)
        dlg_node_script("", "Good work, Bao-Dur. Let us move.", "", Vec::new()),
        dlg_node_script("", "Repulsors are holding. Thanks, Bao-Dur.", "", Vec::new()),
        dlg_node_script("", "Ready to ride.", "", Vec::new()),
        dlg_node_script("", "Mount up when ready.", "", Vec::new()),
        dlg_node_script(
            "",
            "We will scavenge one from the mercenaries and come back.",
            "",
            Vec::new(),
        ),
    ];

    // Entries (indices 0..=7)
    let entries = vec![
        // 0: InspectChassis (marks inspected flag only via pr_spdr_insp)
        dlg_node_script(
            "",
            inspect_text,
            SCRIPT_SPEEDER_INSPECT,
            vec![
                dlg_link_active(0, COND_SPEEDER_CAN_SCAV),
                dlg_link_active(1, COND_SPEEDER_BAODUR_IN_PARTY),
                dlg_link_active(2, COND_SPEEDER_HAS_COMLINK),
                dlg_link(3),
            ],
        ),
        // 1: ScavengedDiagnosis
        dlg_node_script(
            "",
            scav_text,
            "",
            vec![
                dlg_link_active(4, COND_SPEEDER_BAODUR_IN_PARTY),
                dlg_link_active(5, COND_SPEEDER_COMLINK_READY),
                dlg_link_active(6, COND_SPEEDER_CAN_SOLO),
                dlg_link(7),
            ],
        ),
        // 2: BaoDurOffer
        dlg_node_script(
            "baodur",
            offer_text,
            "",
            vec![
                dlg_link_active(8, COND_SPEEDER_CAN_COLLAB_R10),
                dlg_link_active(9, COND_SPEEDER_CAN_REPAIR_BAO),
                dlg_link_active(10, COND_SPEEDER_NEED_PARTS),
                dlg_link(11),
            ],
        ),
        // 3: BaoDurCollabPraise
        dlg_node_script(
            "baodur",
            "Not bad, General... you still know your way around a repulsor manifold. Most people fry the coil bus on the first pass. Hold that shunt steady while I weld the brace -- there. Hover balance is rock-steady, deflector shield is holding an extra charge, and the twin blasters cycled green. She is ready whenever you want to mount up.",
            "",
            vec![dlg_link(12)],
        ),
        // 4: ComlinkWalkthrough
        dlg_node_script(
            "baodur",
            "I read the telemetry, General. Standard-issue Czerka-Republic surplus coils -- easy to bridge if you bypass the third pin first. Clamp the regulator lead to the auxiliary capacitor and cycle the ignition twice... there it is. I can hear the repulsors catching from here. Keep it steady on the turns and watch the base blast doors.",
            "",
            vec![dlg_link(13)],
        ),
        // 5: SoloJuryRigDone
        dlg_node_script(
            "",
            "Working methodically with hydrospanner and solder, you bypass the scorched regulator shunt and bridge the modular Old Republic repulsor coils. The chassis shudders, lifts off its skids into a steady 0.85 m hover, and the twin nose blasters cycle online with a crisp green charge indicator.",
            "",
            vec![dlg_link(14)],
        ),
        // 6: RepairComplete
        dlg_node_script(
            "baodur",
            "Repulsors are balanced, General. Keep it at utility speed around the cliffs -- you can fire the twin blasters, lob grenades, or channel the Force right from the saddle while we cover your flanks. Just park it outside before we head into the military base.",
            "",
            vec![dlg_link(15)],
        ),
        // 7: BaoDurSalvageHint
        dlg_node_script(
            "baodur",
            "The mercenary patrols down toward the beach and canyon ridge run the exact same Republic surplus frames. Knock one of their speeders out of the air and strip its repulsor regulator -- bring it back here and I will have this chassis hovering in under a minute.",
            "",
            vec![dlg_link(16)],
        ),
    ];

    // Live conditional starting list (evaluated dynamically by CSWSDialog::GetStartingEntry!)
    let starting = vec![
        dlg_link_active(2, COND_SPEEDER_STATE_SCAV_BAO),
        dlg_link_active(1, COND_SPEEDER_STATE_SCAV),
        dlg_link_active(0, COND_SPEEDER_STATE_BROKEN),
        dlg_link(0),
    ];
    finish_dlg(entries, replies, starting)
}

// ============================================================================
// 4. Internal Projectile, Particle & Visual Pool Types
// ============================================================================

#[derive(Clone, Debug)]
struct ActiveSpeederBolt {
    pos: Vec3,
    vel: Vec3,
    age_s: f32,
    max_age_s: f32,
    damage: i32,
    kind: SpeederShotKind,
    stagger_s: f32,
    knockback_mps: f32,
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
    colour: Vec3,
    radius: f32,
    age_s: f32,
    max_age_s: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct SpeederEmitters {
    anchor_inst: Option<usize>,
    sand_dust: Option<usize>,
    water_spray: Option<usize>,
    turf_dust: Option<usize>,
    thruster: Option<usize>,
    arc_sparks: Option<usize>,
    vent_smoke: Option<usize>,
}

// ============================================================================
// 5. PartySpeederState -- Complete Rideable Utility Speeder Controller
// ============================================================================

/// Owns the broken Camp #1 speeder, enemy-wreck salvage registry, Bao-Dur repair state,
/// player-rideable Old Republic utility speeder physics/kinematics, mounted light/heavy
/// blasters, saddle Force/grenade pass-through, durability/shield, and 3D VFX/audio.
pub struct PartySpeederState {
    enabled: bool,
    module_name: String,
    sockets: SpeederSocketProfile,
    condition: SpeederCondition,
    baodur_tuned: bool,
    mounted: bool,
    rider_sim_id: Option<u32>,
    rider_scene_inst: Option<usize>,

    // Vehicle physical transform & kinematics (`+Z` up, `yaw = 0` along `+X`, model `-Y` forward)
    pos: Vec3,
    vel: Vec3,
    yaw: f32,
    yaw_rate: f32,
    speed_mps: f32,
    roll: f32,
    pitch: f32,
    wobble_roll: f32,
    wobble_roll_vel: f32,
    wobble_pitch: f32,
    wobble_pitch_vel: f32,
    bob_phase: f32,
    boosting: bool,
    last_surface_z: f32,
    last_surface_kind: SpeederSurfaceKind,
    water_level_z: f32,
    clock_s: f32,

    // Hull & deflector shield durability
    hull_hp: i32,
    hull_max_hp: i32,
    shield_hp: f32,
    shield_max_hp: i32,
    time_since_hit_s: f32,

    // Mounted combat cooldowns & overcharged heavy cannon spool-up
    light_cd_s: f32,
    heavy_cd_s: f32,
    heavy_charge_remaining_s: f32,
    heavy_charge_aim_point: Option<Vec3>,
    heavy_charge_aim_dir: Option<Vec3>,
    force_cast_cd_s: f32,
    force_cast_pose_s: f32,
    grenade_cd_s: f32,
    grenade_pose_s: f32,
    muzzle_flash_s: f32,
    muzzle_flash_heavy: bool,
    light_barrel_toggle: bool,

    // Broken / disabled ambient VFX & audio timers
    spark_timer_s: f32,
    smoke_timer_s: f32,
    plume_accum_s: f32,
    wake_accum_s: f32,
    engine_audio_active: bool,
    aux_audio_active: bool,

    // Destroyed enemy speeder wrecks available to scavenge (`@swoop-ai` bridge)
    wrecks: Vec<WreckSalvageSpot>,
    has_salvaged_wreck_part: bool,
    scavenged_broken_parts: bool,

    // Scene instances & strictly append-only emitters / lights
    speeder_inst: Option<usize>,
    bolt_pool_insts: Vec<usize>,
    heavy_bolt_pool_insts: Vec<usize>,
    muzzle_glow_insts: [Option<usize>; 2],
    emitters: SpeederEmitters,
    light_pool_indices: Vec<usize>,

    // Active projectiles, particles & lights
    bolts: Vec<ActiveSpeederBolt>,
    sand_particles: Vec<SimParticle>,
    water_particles: Vec<SimParticle>,
    turf_particles: Vec<SimParticle>,
    thruster_particles: Vec<SimParticle>,
    spark_particles: Vec<SimParticle>,
    smoke_particles: Vec<SimParticle>,
    light_pulses: Vec<DynamicLightPulse>,

    // Outbound event queues
    water_wakes: Vec<SpeederWaterWake>,
    combat_actions: Vec<SpeederCombatAction>,
    sim_events: Vec<SpeederSimEvent>,
    events: Vec<SpeederEvent>,

    // Deterministic PRNG for particles & audio pitch jitter
    rng_state: u32,
}

impl Default for PartySpeederState {
    fn default() -> Self {
        Self::new()
    }
}

impl PartySpeederState {
    pub fn new() -> Self {
        Self {
            enabled: false,
            module_name: String::new(),
            sockets: SpeederSocketProfile::default(),
            condition: SpeederCondition::Broken,
            baodur_tuned: false,
            mounted: false,
            rider_sim_id: None,
            rider_scene_inst: None,
            pos: Vec3::from(CAMP1_BROKEN_SPEEDER_POS_231TEL),
            vel: Vec3::ZERO,
            yaw: CAMP1_BROKEN_SPEEDER_YAW_231TEL,
            yaw_rate: 0.0,
            speed_mps: 0.0,
            roll: BROKEN_TILT_ROLL_RAD,
            pitch: BROKEN_TILT_PITCH_RAD,
            wobble_roll: 0.0,
            wobble_roll_vel: 0.0,
            wobble_pitch: 0.0,
            wobble_pitch_vel: 0.0,
            bob_phase: 0.0,
            boosting: false,
            last_surface_z: CAMP1_BROKEN_SPEEDER_POS_231TEL[2],
            last_surface_kind: SpeederSurfaceKind::TurfDust,
            water_level_z: CANONICAL_WATER_LEVEL_Z,
            clock_s: 0.0,
            hull_hp: SPEEDER_BASE_MAX_HULL_HP,
            hull_max_hp: SPEEDER_BASE_MAX_HULL_HP,
            shield_hp: SPEEDER_BASE_MAX_SHIELD_HP as f32,
            shield_max_hp: SPEEDER_BASE_MAX_SHIELD_HP,
            time_since_hit_s: SPEEDER_SHIELD_REGEN_DELAY_S,
            light_cd_s: 0.0,
            heavy_cd_s: 0.0,
            heavy_charge_remaining_s: 0.0,
            heavy_charge_aim_point: None,
            heavy_charge_aim_dir: None,
            force_cast_cd_s: 0.0,
            force_cast_pose_s: 0.0,
            grenade_cd_s: 0.0,
            grenade_pose_s: 0.0,
            muzzle_flash_s: 0.0,
            muzzle_flash_heavy: false,
            light_barrel_toggle: false,
            spark_timer_s: 0.35,
            smoke_timer_s: 0.0,
            plume_accum_s: 0.0,
            wake_accum_s: 0.0,
            engine_audio_active: false,
            aux_audio_active: false,
            wrecks: Vec::new(),
            has_salvaged_wreck_part: false,
            scavenged_broken_parts: false,
            speeder_inst: None,
            bolt_pool_insts: Vec::new(),
            heavy_bolt_pool_insts: Vec::new(),
            muzzle_glow_insts: [None, None],
            emitters: SpeederEmitters::default(),
            light_pool_indices: Vec::new(),
            bolts: Vec::new(),
            sand_particles: Vec::new(),
            water_particles: Vec::new(),
            turf_particles: Vec::new(),
            thruster_particles: Vec::new(),
            spark_particles: Vec::new(),
            smoke_particles: Vec::new(),
            light_pulses: Vec::new(),
            water_wakes: Vec::new(),
            combat_actions: Vec::new(),
            sim_events: Vec::new(),
            events: Vec::new(),
            rng_state: 0x5EED_3951,
        }
    }

    // ------------------------------------------------------------------------
    // Configuration & Read-Only Accessors
    // ------------------------------------------------------------------------

    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[inline]
    pub fn condition(&self) -> SpeederCondition {
        self.condition
    }

    #[inline]
    pub fn is_mounted(&self) -> bool {
        self.mounted
    }

    #[inline]
    pub fn position(&self) -> Vec3 {
        self.pos
    }

    #[inline]
    pub fn velocity(&self) -> Vec3 {
        self.vel
    }

    #[inline]
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    #[inline]
    pub fn speed_mps(&self) -> f32 {
        self.speed_mps
    }

    #[inline]
    pub fn roll_rad(&self) -> f32 {
        self.roll
    }

    #[inline]
    pub fn pitch_rad(&self) -> f32 {
        self.pitch
    }

    #[inline]
    pub fn hull_hp(&self) -> (i32, i32) {
        (self.hull_hp, self.hull_max_hp)
    }

    #[inline]
    pub fn shield_hp(&self) -> (i32, i32) {
        (self.shield_hp.round() as i32, self.shield_max_hp)
    }

    #[inline]
    pub fn sockets(&self) -> SpeederSocketProfile {
        self.sockets
    }

    /// Updates local model anchor offsets (e.g. if `@swoop-ai` refines `pr_tel_surf_swoop.glb`).
    pub fn set_socket_profile(&mut self, profile: SpeederSocketProfile) {
        self.sockets = profile;
    }

    pub fn set_water_level_z(&mut self, z: f32) {
        if z.is_finite() {
            self.water_level_z = z;
        }
    }

    /// Current compact HUD telemetry snapshot.
    pub fn hud_snapshot(&self) -> SpeederHudSnapshot {
        SpeederHudSnapshot {
            condition: self.condition,
            mounted: self.mounted,
            speed_mps: self.speed_mps,
            max_speed_mps: if self.boosting {
                SPEEDER_MAX_BOOST_SPEED_MPS
            } else {
                SPEEDER_MAX_CRUISE_SPEED_MPS
            },
            boosting: self.boosting,
            hull_hp: self.hull_hp,
            hull_max_hp: self.hull_max_hp,
            shield_hp: self.shield_hp.round() as i32,
            shield_max_hp: self.shield_max_hp,
            light_cd_frac: (self.light_cd_s / LIGHT_BLASTER_COOLDOWN_S).clamp(0.0, 1.0),
            heavy_cd_frac: (self.heavy_cd_s / HEAVY_BLASTER_COOLDOWN_S).clamp(0.0, 1.0),
            heavy_charging: self.heavy_charge_remaining_s > 0.0,
            heavy_charging_frac: if self.heavy_charge_remaining_s > 0.0 {
                (1.0 - self.heavy_charge_remaining_s / HEAVY_BLASTER_CHARGE_S).clamp(0.05, 1.0)
            } else {
                0.0
            },
            grenade_cd_frac: (self.grenade_cd_s / GRENADE_THROW_COOLDOWN_S).clamp(0.0, 1.0),
            surface_kind: self.last_surface_kind,
        }
    }

    /// Returns exact world-space seat, handlebar, and footpeg pose while the Exile is mounted.
    pub fn mounted_rider_pose(&self) -> Option<MountedRiderPose> {
        if !self.mounted {
            return None;
        }
        let total_roll = self.roll + self.wobble_roll;
        let total_pitch = self.pitch + self.wobble_pitch;
        let bike_rot = speeder_orientation_quat(self.yaw, total_pitch, total_roll);
        let bike_up = bike_rot * Vec3::Z;
        let bike_fwd = bike_rot * Vec3::NEG_Y;

        let saddle_world = self.pos + bike_rot * self.sockets.saddle;
        let left_hand_world = self.pos + bike_rot * self.sockets.handlebar_left;
        let right_hand_world = self.pos + bike_rot * self.sockets.handlebar_right;
        let left_foot_world = self.pos + bike_rot * self.sockets.footpeg_left;
        let right_foot_world = self.pos + bike_rot * self.sockets.footpeg_right;

        // Seat Exile pelvis neatly into saddle with boots beside footpegs & torso leaning forward.
        let root_pos = saddle_world - bike_up * 0.56 + bike_fwd * 0.06;
        let root_rot = (Quat::from_rotation_z(self.yaw - FRAC_PI_2)
            * Quat::from_rotation_x(-0.16 + total_pitch * 0.45)
            * Quat::from_rotation_y(-total_roll * 0.85))
        .normalize();

        Some(MountedRiderPose {
            root_pos,
            root_rot,
            saddle_world,
            left_hand_world,
            right_hand_world,
            left_foot_world,
            right_foot_world,
            casting_force: self.force_cast_pose_s > 0.0,
            throwing_grenade: self.grenade_pose_s > 0.0,
        })
    }

    /// Returns particle counts `(sand, water, turf, thruster, sparks, smoke)` for telemetry/tests.
    pub fn particle_counts(&self) -> (usize, usize, usize, usize, usize, usize) {
        (
            self.sand_particles.len(),
            self.water_particles.len(),
            self.turf_particles.len(),
            self.thruster_particles.len(),
            self.spark_particles.len(),
            self.smoke_particles.len(),
        )
    }

    #[inline]
    pub fn active_bolt_count(&self) -> usize {
        self.bolts.len()
    }

    // ------------------------------------------------------------------------
    // Module Lifecycle (`init_for_module` / `shutdown`)
    // ------------------------------------------------------------------------

    /// Initializes the party utility speeder for `module` (`231tel` / `233tel`), syncing
    /// persistent repair status from `PR_TEL_SPEEDER_ST` / `PR_TEL_SPEEDER_FL` when `runner`
    /// is provided. Entering `232tel` (or any indoor/non-surface module) automatically dismounts
    /// and cleanly silences all loops.
    pub fn init_for_module(
        &mut self,
        module: &str,
        runner: Option<&Runner>,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        self.shutdown(scene);

        let low = module.trim().to_ascii_lowercase();
        if vanilla_lighting_override_disabled() || !is_telos_surface_speeder_module(&low) {
            self.enabled = false;
            self.module_name.clear();
            return;
        }

        // Sync persistent state from `GLOBALVARS.res` when available.
        if let Some(r) = runner {
            let st = get_speeder_global(r, GLOBAL_TELOS_SPEEDER_STATE);
            let fl = get_speeder_global(r, GLOBAL_TELOS_SPEEDER_FLAGS);
            self.condition = SpeederCondition::from_global_state(st);
            self.baodur_tuned = (fl & SPEEDER_FLAG_BAODUR_INFLUENCE) != 0;
            self.has_salvaged_wreck_part = (fl & SPEEDER_FLAG_SALVAGED_WRECK) != 0;
            self.scavenged_broken_parts = (fl & SPEEDER_FLAG_SCAVENGED_BROKEN) != 0;
            self.apply_tuning_caps();
        }

        // On `233tel`, only materialize the party speeder once repaired (`PR_TEL_SPEEDER_ST == 2`).
        if low == "233tel" && self.condition != SpeederCondition::Operational {
            self.enabled = false;
            self.module_name = low;
            return;
        }

        self.enabled = true;
        self.module_name = low.clone();

        // Hide vanilla static `swpbike002` placeable at Camp #1 on `231tel` so our PBR
        // `pr_tel_surf_swoop` replaces it cleanly without z-fighting.
        if low == "231tel" {
            let camp1_xy = Vec2::new(
                CAMP1_BROKEN_SPEEDER_POS_231TEL[0],
                CAMP1_BROKEN_SPEEDER_POS_231TEL[1],
            );
            for inst in &mut scene.instances {
                let mdl = inst.placed.model.to_ascii_lowercase();
                let tmpl = inst.placed.template.to_ascii_lowercase();
                if mdl.contains("swpbike") || tmpl.contains("swpbike") {
                    let p = Vec2::new(inst.placed.position[0], inst.placed.position[1]);
                    if (p - camp1_xy).length() <= 4.0 {
                        inst.hidden = true;
                    }
                }
            }
            let (spawn_pos, spawn_yaw) = (
                Vec3::from(CAMP1_BROKEN_SPEEDER_POS_231TEL),
                CAMP1_BROKEN_SPEEDER_YAW_231TEL,
            );
            self.place_at_ground(spawn_pos, spawn_yaw, walkmesh);
        } else {
            self.place_at_ground(
                Vec3::from(ARRIVAL_PARK_POS_233TEL),
                ARRIVAL_PARK_YAW_233TEL,
                walkmesh,
            );
        }

        self.spawn_scene_pools(scene);
    }

    /// Silences audio loops, clears active bolts/particles, releases Exile external control,
    /// and hides pooled instances in-place (NEVER shrinks `scene.emitters`, preserving `chunk_of`!).
    pub fn shutdown(&mut self, scene: &mut Scene) {
        if self.mounted
            && let Some(ri) = self.rider_scene_inst
        {
            scene.set_external_control(ri, false);
        }
        self.stop_all_audio_loops();
        self.mounted = false;
        self.rider_sim_id = None;
        self.rider_scene_inst = None;
        self.vel = Vec3::ZERO;
        self.speed_mps = 0.0;
        self.yaw_rate = 0.0;
        self.boosting = false;
        self.heavy_charge_remaining_s = 0.0;
        self.bolts.clear();
        self.sand_particles.clear();
        self.water_particles.clear();
        self.turf_particles.clear();
        self.thruster_particles.clear();
        self.spark_particles.clear();
        self.smoke_particles.clear();
        self.light_pulses.clear();
        self.wrecks.clear();

        if let Some(bi) = self.speeder_inst
            && bi < scene.instances.len()
        {
            scene.instances[bi].hidden = true;
        }
        for &inst in self
            .bolt_pool_insts
            .iter()
            .chain(self.heavy_bolt_pool_insts.iter())
        {
            if inst < scene.instances.len() {
                scene.instances[inst].hidden = true;
            }
        }
        for opt in self.muzzle_glow_insts {
            if let Some(inst) = opt
                && inst < scene.instances.len()
            {
                scene.instances[inst].hidden = true;
            }
        }
        if let Some(ai) = self.emitters.anchor_inst
            && ai < scene.instances.len()
        {
            scene.instances[ai].hidden = true;
        }
        // Silence our managed emitters strictly in-place (append-only `scene.emitters` invariant!).
        for opt in [
            self.emitters.sand_dust,
            self.emitters.water_spray,
            self.emitters.turf_dust,
            self.emitters.thruster,
            self.emitters.arc_sparks,
            self.emitters.vent_smoke,
        ] {
            if let Some(ei) = opt
                && let Some(slot) = scene.emitters.get_mut(ei)
            {
                slot.emitter.particles.clear();
            }
        }
        for &li in &self.light_pool_indices {
            if let Some(l) = scene.lights.get_mut(li) {
                l.radius = 0.0;
                l.colour = Vec3::ZERO;
                l.plain = Vec3::ZERO;
            }
        }

        self.speeder_inst = None;
        self.bolt_pool_insts.clear();
        self.heavy_bolt_pool_insts.clear();
        self.muzzle_glow_insts = [None, None];
        self.emitters = SpeederEmitters::default();
        self.light_pool_indices.clear();
        self.enabled = false;
    }

    // ------------------------------------------------------------------------
    // Scavenge, Enemy Wreck Salvage & Repair State Transitions
    // ------------------------------------------------------------------------

    /// Registers or refreshes destroyed enemy mercenary swoop wrecks emitted by `@swoop-ai`'s
    /// `SwoopDrivebyState::all_wrecks()` / `salvageable_wrecks()` so the Exile can scavenge an
    /// intact repulsor regulator directly from a downed speeder!
    pub fn sync_enemy_wrecks(&mut self, spots: &[WreckSalvageSpot]) {
        for &spot in spots {
            if let Some(existing) = self
                .wrecks
                .iter_mut()
                .find(|w| w.bike_index == spot.bike_index)
            {
                existing.pos = spot.pos;
                existing.salvaged |= spot.salvaged;
            } else {
                self.wrecks.push(spot);
            }
        }
    }

    /// Registers a single newly destroyed enemy mercenary speeder wreck at `pos`.
    pub fn register_enemy_wreck(&mut self, bike_index: usize, pos: Vec3) {
        if let Some(existing) = self.wrecks.iter_mut().find(|w| w.bike_index == bike_index) {
            existing.pos = pos;
        } else {
            self.wrecks.push(WreckSalvageSpot {
                bike_index,
                pos,
                salvaged: false,
            });
        }
    }

    /// Read-only view of all tracked enemy wrecks.
    pub fn tracked_wrecks(&self) -> &[WreckSalvageSpot] {
        &self.wrecks
    }

    /// Attempts to scavenge an intact repulsor regulator / power cell from the nearest unsalvaged
    /// enemy swoop wreck within `SPEEDER_WRECK_SALVAGE_RADIUS_M`, returning its `bike_index` so
    /// `telos_runtime.rs` can mirror `swoop_driveby.claim_wreck_salvage(bike_index)` 1:1.
    pub fn try_salvage_wreck(
        &mut self,
        exile_pos: Vec3,
        mut runner: Option<&mut Runner>,
    ) -> Option<usize> {
        let idx = self
            .wrecks
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.salvaged)
            .filter_map(|(i, w)| {
                let d = (w.pos - exile_pos).truncate().length();
                (d <= SPEEDER_WRECK_SALVAGE_RADIUS_M).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)?;

        self.wrecks[idx].salvaged = true;
        let bike_index = self.wrecks[idx].bike_index;
        let pos = self.wrecks[idx].pos;
        self.mark_scavenged(true);

        if let Some(r) = runner.as_deref_mut() {
            ensure_speeder_globals(r);
            let st = get_speeder_global(r, GLOBAL_TELOS_SPEEDER_STATE);
            if st < SPEEDER_GLOBAL_SCAVENGED {
                set_speeder_global(r, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_SCAVENGED);
                award_exile_xp(r, XP_SPEEDER_SCAVENGE);
            }
            let fl = get_speeder_global(r, GLOBAL_TELOS_SPEEDER_FLAGS);
            set_speeder_global(
                r,
                GLOBAL_TELOS_SPEEDER_FLAGS,
                fl | SPEEDER_FLAG_SALVAGED_WRECK,
            );
        }

        sound_calls::push(Call::OneShot {
            sound: SFX_SPEEDER_SCAVENGE.to_string(),
            at: pos.to_array(),
            group: SPEEDER_SFX_GROUP,
            pitch: 1.0,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_SPEEDER_METAL_SCRAPE.to_string(),
            at: pos.to_array(),
            group: SPEEDER_SFX_GROUP,
            pitch: 1.08,
        });
        self.events
            .push(SpeederEvent::WreckPartSalvaged { bike_index, pos });
        self.events.push(SpeederEvent::HudNotice(
            "Salvaged intact Republic repulsor regulator from mercenary speeder wreck.".into(),
        ));
        Some(bike_index)
    }

    /// Synchronizes live speeder condition and Bao-Dur tuning strictly from authoritative
    /// `GLOBALVARS.res` state (`PR_TEL_SPEEDER_ST` / `PR_TEL_SPEEDER_FL`) after `pr_baodur_spdr`
    /// closes (or after any external NWScript mutation).
    ///
    /// Never guesses or auto-repairs on close: if the player pressed Escape or chose an exit reply,
    /// `PR_TEL_SPEEDER_ST` is unchanged and `condition` remains untouched.
    pub fn sync_from_runner(&mut self, runner: &Runner) {
        let st = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_STATE);
        let fl = get_speeder_global(runner, GLOBAL_TELOS_SPEEDER_FLAGS);
        let tuned = (fl & SPEEDER_FLAG_BAODUR_INFLUENCE) != 0;
        self.has_salvaged_wreck_part = (fl & SPEEDER_FLAG_SALVAGED_WRECK) != 0;
        self.scavenged_broken_parts = (fl & SPEEDER_FLAG_SCAVENGED_BROKEN) != 0;

        if st >= SPEEDER_GLOBAL_REPAIRED {
            if matches!(
                self.condition,
                SpeederCondition::Broken | SpeederCondition::Scavenged
            ) {
                self.complete_field_repair(tuned);
            } else {
                self.baodur_tuned |= tuned;
                self.apply_tuning_caps();
            }
        } else if st == SPEEDER_GLOBAL_SCAVENGED && self.condition == SpeederCondition::Broken {
            self.condition = SpeederCondition::Scavenged;
        }
    }

    /// Transitions `Broken -> Scavenged` (called by dialogue or wreck salvage).
    pub fn mark_scavenged(&mut self, from_enemy_wreck: bool) {
        if from_enemy_wreck {
            self.has_salvaged_wreck_part = true;
        } else {
            self.scavenged_broken_parts = true;
        }
        if self.condition == SpeederCondition::Broken {
            self.condition = SpeederCondition::Scavenged;
        }
    }

    /// Completes the Bao-Dur / Exile field repair, bringing the speeder upright into steady hover
    /// with full hull & deflector shields.
    pub fn complete_field_repair(&mut self, baodur_high_repair_tuned: bool) {
        self.condition = SpeederCondition::Operational;
        self.baodur_tuned |= baodur_high_repair_tuned;
        self.apply_tuning_caps();
        self.hull_hp = self.hull_max_hp;
        self.shield_hp = self.shield_max_hp as f32;
        self.roll = 0.0;
        self.pitch = 0.0;
        self.pos.z = self.last_surface_z + SPEEDER_HOVER_HEIGHT_M * 0.45;
        self.smoke_particles.clear();
        self.events.push(SpeederEvent::HudNotice(
            if baodur_high_repair_tuned {
                "Utility speeder rebuilt with Bao-Dur! Enhanced deflector shields & hull online."
            } else {
                "Old Republic utility speeder repaired! Approach and press Interact to mount."
            }
            .into(),
        ));
    }

    /// Patches a combat-disabled utility speeder (`DisabledInCombat -> Operational`) back online.
    /// Always succeeds if Bao-Dur is in party or Exile meets `REPAIR_FIELD_PATCH_DC`; even with
    /// lower Repair, performs a partial emergency patch (`65%` hull) so the party is never stranded.
    pub fn field_repair_disabled(&mut self, baodur_in_party: bool, repair_skill: i32) -> bool {
        if self.condition != SpeederCondition::DisabledInCombat {
            return false;
        }
        self.condition = SpeederCondition::Operational;
        let full_patch = baodur_in_party || repair_skill >= REPAIR_FIELD_PATCH_DC;
        self.hull_hp = if full_patch {
            self.hull_max_hp
        } else {
            ((self.hull_max_hp as f32) * 0.65).round() as i32
        };
        self.shield_hp = if full_patch {
            self.shield_max_hp as f32
        } else {
            (self.shield_max_hp as f32) * 0.5
        };
        self.roll = 0.0;
        self.pitch = 0.0;
        self.smoke_particles.clear();

        sound_calls::push(Call::OneShot {
            sound: SFX_SPEEDER_WELD.to_string(),
            at: self.pos.to_array(),
            group: SPEEDER_SFX_GROUP,
            pitch: 1.0,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_SPEEDER_POWER_UP.to_string(),
            at: self.pos.to_array(),
            group: SPEEDER_SFX_GROUP,
            pitch: 1.02,
        });
        self.events.push(SpeederEvent::FieldPatchedOnline {
            hull_hp: self.hull_hp,
            shield_hp: self.shield_hp.round() as i32,
        });
        self.events.push(SpeederEvent::HudNotice(
            if baodur_in_party {
                "Bao-Dur patched the repulsor shunt -- utility speeder back at full integrity."
            } else if full_patch {
                "Field repair complete -- utility speeder hull and shields restored."
            } else {
                "Emergency jury-rig holding -- utility speeder operational at partial hull."
            }
            .into(),
        ));
        true
    }

    /// Computes the nearest contextual world-space interact prompt for the player.
    pub fn nearest_interact_prompt(&self, exile_pos: Vec3) -> Option<SpeederInteractPrompt> {
        if !self.enabled || self.mounted {
            return None;
        }
        // Check unsalvaged enemy wrecks first when the bike isn't yet repaired.
        if matches!(
            self.condition,
            SpeederCondition::Broken | SpeederCondition::Scavenged
        ) {
            let best_wreck = self
                .wrecks
                .iter()
                .filter(|w| !w.salvaged)
                .filter_map(|w| {
                    let d = (w.pos - exile_pos).truncate().length();
                    (d <= SPEEDER_WRECK_SALVAGE_RADIUS_M).then_some((w, d))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((w, dist)) = best_wreck {
                return Some(SpeederInteractPrompt {
                    label: "[E] Scavenge Intact Repulsor Regulator".into(),
                    world_pos: w.pos + Vec3::Z * 1.1,
                    distance_m: dist,
                    kind: SpeederInteractKind::SalvageEnemyWreck(w.bike_index),
                });
            }
        }

        let dist = (self.pos - exile_pos).truncate().length();
        if dist > SPEEDER_MOUNT_RADIUS_M {
            return None;
        }
        let (label, kind) = match self.condition {
            SpeederCondition::Broken => (
                "[E] Inspect Broken Republic Speeder",
                SpeederInteractKind::InspectBrokenSpeeder,
            ),
            SpeederCondition::Scavenged => (
                "[E] Field-Repair Republic Speeder",
                SpeederInteractKind::RepairScavengedSpeeder,
            ),
            SpeederCondition::Operational => (
                "[E] Mount Republic Utility Speeder",
                SpeederInteractKind::MountSpeeder,
            ),
            SpeederCondition::DisabledInCombat => (
                "[E] Patch Disabled Speeder",
                SpeederInteractKind::FieldPatchDisabledSpeeder,
            ),
        };
        Some(SpeederInteractPrompt {
            label: label.into(),
            world_pos: self.pos + Vec3::Z * 1.35,
            distance_m: dist,
            kind,
        })
    }

    // ------------------------------------------------------------------------
    // Mount, Dismount & Safe Emergency Eject
    // ------------------------------------------------------------------------

    /// Attempts to mount the Exile onto the repaired utility speeder.
    pub fn try_mount(
        &mut self,
        exile_sim_id: u32,
        exile_scene_inst: Option<usize>,
        exile_pos: Vec3,
        scene: &mut Scene,
    ) -> bool {
        if !self.enabled
            || self.mounted
            || self.condition != SpeederCondition::Operational
        {
            return false;
        }
        if (self.pos - exile_pos).truncate().length() > SPEEDER_MOUNT_RADIUS_M {
            return false;
        }
        self.mounted = true;
        self.rider_sim_id = Some(exile_sim_id);
        self.rider_scene_inst = exile_scene_inst;
        self.vel = Vec3::ZERO;
        self.speed_mps = 0.0;
        self.yaw_rate = 0.0;
        self.roll = 0.0;
        self.pitch = 0.04;
        self.pos.z = self.last_surface_z + SPEEDER_HOVER_HEIGHT_M;

        if let Some(ri) = exile_scene_inst {
            scene.set_external_control(ri, true);
        }
        sound_calls::push(Call::OneShot {
            sound: SFX_SPEEDER_POWER_UP.to_string(),
            at: self.pos.to_array(),
            group: SPEEDER_SFX_GROUP,
            pitch: 1.0,
        });
        sound_calls::push(Call::OneShot {
            sound: SFX_SPEEDER_SHIELD_UP.to_string(),
            at: self.pos.to_array(),
            group: SPEEDER_SFX_GROUP,
            pitch: 1.05,
        });
        self.events.push(SpeederEvent::Mounted { pos: self.pos });
        self.events.push(SpeederEvent::HudNotice(
            "Mounted Republic Utility Speeder: LMB Light Blasters | RMB Heavy Cannon | Force Hotbar | G Grenade | E Dismount".into(),
        ));
        true
    }

    /// Cleanly dismounts the Exile onto verified walkable ground beside the speeder.
    pub fn dismount(
        &mut self,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) -> Option<Vec3> {
        if !self.mounted {
            return None;
        }
        let land_pos = self.compute_safe_dismount_point(
            walkmesh,
            extra_colliders,
            solid_obstacles,
        );
        let sim_id = self.rider_sim_id.unwrap_or(0);
        let yaw = self.yaw;
        self.finish_dismount_internal(scene, land_pos, sim_id, yaw, false, 0);
        self.events
            .push(SpeederEvent::Dismounted { pos: land_pos });
        Some(land_pos)
    }

    /// Convenience interact toggle: mounts if on foot beside operational speeder, dismounts if mounted.
    pub fn toggle_mount(
        &mut self,
        exile_sim_id: u32,
        exile_scene_inst: Option<usize>,
        exile_pos: Vec3,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) -> bool {
        if self.mounted {
            self.dismount(scene, walkmesh, extra_colliders, solid_obstacles)
                .is_some()
        } else {
            self.try_mount(exile_sim_id, exile_scene_inst, exile_pos, scene)
        }
    }

    /// Applies incoming enemy blaster/grenade/melee damage while the speeder is active.
    /// Deflector shield absorbs first; chassis hull absorbs `75%` of overflow while rider takes
    /// only `25%` splash. If hull hits `0`, NEVER insta-kills the Exile -- smokes and performs a
    /// safe emergency eject onto valid walkmesh ground!
    pub fn apply_incoming_damage(
        &mut self,
        raw_damage: i32,
        hit_from: Vec3,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) -> SpeederDamageOutcome {
        let dmg = raw_damage.max(0);
        if dmg == 0 || !self.enabled || self.condition != SpeederCondition::Operational {
            return SpeederDamageOutcome {
                shield_absorbed: 0,
                hull_damage: 0,
                rider_splash_damage: 0,
                disabled_and_ejected: false,
            };
        }

        self.time_since_hit_s = 0.0;
        let hit_dir = (self.pos - hit_from).normalize_or(Vec3::X);
        let right_vec = Vec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0);
        let side_sign = hit_dir.dot(right_vec).signum();
        self.wobble_roll_vel += side_sign * (2.6 + (dmg as f32 * 0.09).min(2.4));
        self.wobble_pitch_vel += 1.4;
        self.spawn_arc_sparks(self.pos + Vec3::Z * 0.5, hit_dir, 10);
        self.push_light_pulse(self.pos + Vec3::Z * 0.55, Vec3::new(0.35, 0.72, 1.0), 6.0, 0.16);

        let had_shield = self.shield_hp > 0.5;
        let shield_absorbed = (dmg as f32).min(self.shield_hp);
        self.shield_hp = (self.shield_hp - shield_absorbed).max(0.0);
        let overflow = (dmg - shield_absorbed.round() as i32).max(0);

        if had_shield && self.shield_hp <= 0.5 {
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_SHIELD_DOWN.to_string(),
                at: self.pos.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 1.0,
            });
            self.events.push(SpeederEvent::ShieldDepleted);
        }

        let hull_damage = ((overflow as f32) * 0.75).ceil() as i32;
        let rider_splash_damage = (overflow - hull_damage).max(0);
        if overflow > 0 {
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_HULL_HIT.to_string(),
                at: self.pos.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 0.94 + self.next_rand01() * 0.14,
            });
            self.hull_hp = (self.hull_hp - hull_damage).max(0);
        }

        let mut disabled_and_ejected = false;
        if self.hull_hp <= 0 {
            disabled_and_ejected = true;
            self.condition = SpeederCondition::DisabledInCombat;
            self.roll = BROKEN_TILT_ROLL_RAD * 0.85;
            self.pitch = BROKEN_TILT_PITCH_RAD * 0.85;
            self.spawn_arc_sparks(self.pos + Vec3::Z * 0.55, Vec3::Z, 26);
            self.spawn_vent_smoke(self.pos + Vec3::Z * 0.5, 16);
            self.push_light_pulse(self.pos + Vec3::Z * 0.7, Vec3::new(1.0, 0.48, 0.14), 12.0, 0.48);
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_DISABLED_BLAST.to_string(),
                at: self.pos.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 0.96,
            });

            if self.mounted {
                let eject_pos = self.compute_safe_dismount_point(
                    walkmesh,
                    extra_colliders,
                    solid_obstacles,
                );
                let sim_id = self.rider_sim_id.unwrap_or(0);
                let yaw = self.yaw;
                self.finish_dismount_internal(
                    scene,
                    eject_pos,
                    sim_id,
                    yaw,
                    true,
                    SPEEDER_EMERGENCY_EJECT_CHIP_DMG,
                );
                self.events.push(SpeederEvent::EmergencyEjected {
                    eject_pos,
                    rider_chip_damage: SPEEDER_EMERGENCY_EJECT_CHIP_DMG,
                });
                self.events.push(SpeederEvent::HudNotice(
                    "Speeder repulsor overloaded! Safely ejected -- patch chassis when clear."
                        .into(),
                ));
            }
        }

        SpeederDamageOutcome {
            shield_absorbed: shield_absorbed.round() as i32,
            hull_damage,
            rider_splash_damage,
            disabled_and_ejected,
        }
    }

    // ------------------------------------------------------------------------
    // Main Simulation Tick (`update`)
    // ------------------------------------------------------------------------

    /// Advances broken/disabled VFX, mounted swoop-style utility kinematics, walkmesh & obstacle
    /// clamping, indoor auto-dismount (`to_232TEL`), light/heavy blasters, Force/grenade saddle
    /// pass-through, companion escort waypoints, and surface dust/water spray wakes.
    pub fn update(
        &mut self,
        dt_raw: f32,
        ctx: &SpeederUpdateContext<'_>,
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

        // 1. Tick weapon, Force, grenade, muzzle-flash & shield-regen timers
        self.light_cd_s = (self.light_cd_s - dt).max(0.0);
        self.heavy_cd_s = (self.heavy_cd_s - dt).max(0.0);
        self.force_cast_cd_s = (self.force_cast_cd_s - dt).max(0.0);
        self.force_cast_pose_s = (self.force_cast_pose_s - dt).max(0.0);
        self.grenade_cd_s = (self.grenade_cd_s - dt).max(0.0);
        self.grenade_pose_s = (self.grenade_pose_s - dt).max(0.0);
        self.muzzle_flash_s = (self.muzzle_flash_s - dt).max(0.0);
        self.time_since_hit_s += dt;
        self.bob_phase += dt * 3.8;

        if self.condition == SpeederCondition::Operational
            && self.time_since_hit_s >= SPEEDER_SHIELD_REGEN_DELAY_S
            && self.shield_hp < self.shield_max_hp as f32
        {
            self.shield_hp =
                (self.shield_hp + SPEEDER_SHIELD_REGEN_PER_S * dt).min(self.shield_max_hp as f32);
        }

        // Tick damped hit-wobble springs
        let k = 144.0f32;
        let c = 9.6f32;
        let acc_r = -k * self.wobble_roll - c * self.wobble_roll_vel;
        self.wobble_roll_vel += acc_r * dt;
        self.wobble_roll = (self.wobble_roll + self.wobble_roll_vel * dt).clamp(-0.42, 0.42);
        let acc_p = -k * self.wobble_pitch - c * self.wobble_pitch_vel;
        self.wobble_pitch_vel += acc_p * dt;
        self.wobble_pitch = (self.wobble_pitch + self.wobble_pitch_vel * dt).clamp(-0.28, 0.28);

        // 2. Broken / Scavenged / Combat-Disabled grounded ambient smoke, arc sparks & sputter hum
        if matches!(
            self.condition,
            SpeederCondition::Broken
                | SpeederCondition::Scavenged
                | SpeederCondition::DisabledInCombat
        ) {
            self.step_broken_ambient(dt, ctx.listener_pos);
        } else if self.mounted && !ctx.in_dialog {
            // 3. Check explicit manual dismount
            if ctx.combat.dismount_pressed {
                let _ = self.dismount(scene, walkmesh, ctx.extra_colliders, ctx.solid_obstacles);
            } else {
                // 4. Advance player-controlled utility speeder kinematics & banking
                self.step_mounted_flight(dt, ctx, walkmesh);

                // 5. Auto-dismount & park cleanly outside indoor transitions (`to_232TEL`, shuttle cabin, etc.)
                if let Some(reason) = self.check_indoor_transition_proximity(ctx) {
                    self.auto_dismount_for_indoor(
                        reason,
                        scene,
                        walkmesh,
                        ctx.extra_colliders,
                        ctx.solid_obstacles,
                    );
                } else {
                    // 6. Mounted combat (Light twin blasters, Heavy overcharged cannon, Force Powers, Grenades)
                    self.step_mounted_combat(dt, ctx);

                    // 7. Compute companion safe trailing escort formation waypoints
                    self.emit_companion_escort_orders(ctx, walkmesh);

                    // 8. Sync Exile sim position & emit repulsor plumes / shallow-water wakes / audio
                    self.sim_events.push(SpeederSimEvent::SyncRiderPosition {
                        sim_id: self.rider_sim_id.unwrap_or(ctx.exile_sim_id),
                        pos: self.pos,
                        yaw: self.yaw,
                    });
                    self.emit_mounted_plumes_and_audio(dt, ctx.listener_pos);
                }
            }
        } else {
            // Operational & parked (or in dialogue): settle gently onto low idle hover cushion
            self.vel = self.vel.lerp(Vec3::ZERO, (dt * 6.0).clamp(0.0, 1.0));
            self.speed_mps = self.vel.truncate().length();
            self.boosting = false;
            self.roll = lerp_f32(self.roll, 0.0, (dt * 6.0).clamp(0.0, 1.0));
            self.pitch = lerp_f32(self.pitch, 0.0, (dt * 6.0).clamp(0.0, 1.0));
            let idle_z = self.last_surface_z
                + SPEEDER_HOVER_HEIGHT_M * 0.42
                + (self.bob_phase * 0.75).sin() * 0.025;
            self.pos.z = lerp_f32(self.pos.z, idle_z, (dt * 6.0).clamp(0.0, 1.0));
            self.update_idle_parked_audio(ctx.listener_pos, ctx.in_dialog);
        }

        // 9. Advance live speeder laser bolts & resolve hostile hits
        self.step_laser_bolts(dt, ctx.hostiles, walkmesh);

        // 10. Advance particles & dynamic light pulses
        step_particle_vec(&mut self.sand_particles, dt);
        step_particle_vec(&mut self.water_particles, dt);
        step_particle_vec(&mut self.turf_particles, dt);
        step_particle_vec(&mut self.thruster_particles, dt);
        step_particle_vec(&mut self.spark_particles, dt);
        step_particle_vec(&mut self.smoke_particles, dt);
        self.light_pulses.retain_mut(|lp| {
            lp.age_s += dt;
            lp.age_s < lp.max_age_s
        });
    }

    // ------------------------------------------------------------------------
    // Scene Rendering Synchronization (`render`)
    // ------------------------------------------------------------------------

    /// Synchronizes the utility speeder mesh, seated Exile pose, twin laser bolts, heavy charge
    /// / muzzle glow orbs, dynamic lights, and managed 3D emitters into `scene`.
    pub fn render(&mut self, scene: &mut Scene) {
        if !self.enabled {
            return;
        }
        let total_roll = self.roll + self.wobble_roll;
        let total_pitch = self.pitch + self.wobble_pitch;
        let bike_rot = speeder_orientation_quat(self.yaw, total_pitch, total_roll);

        if let Some(bi) = self.speeder_inst
            && bi < scene.instances.len()
        {
            scene.instances[bi].hidden = false;
            scene.set_instance_world_rigid(bi, self.pos, bike_rot);
        }

        if let Some(pose) = self.mounted_rider_pose()
            && let Some(ri) = self.rider_scene_inst
            && ri < scene.instances.len()
        {
            scene.set_instance_world_rigid(ri, pose.root_pos, pose.root_rot);
        }

        // Muzzle flash / heavy charge glow orbs at exact physical cannon tips
        let show_muzzle = self.muzzle_flash_s > 0.0 || self.heavy_charge_remaining_s > 0.0;
        let glow_scale = if self.heavy_charge_remaining_s > 0.0 {
            let frac = 1.0 - (self.heavy_charge_remaining_s / HEAVY_BLASTER_CHARGE_S).clamp(0.0, 1.0);
            0.75 + 0.95 * frac
        } else if self.muzzle_flash_heavy {
            1.45
        } else {
            0.85
        };
        for (i, muzzle_local) in [self.sockets.cannon_left, self.sockets.cannon_right]
            .into_iter()
            .enumerate()
        {
            if let Some(gi) = self.muzzle_glow_insts[i]
                && gi < scene.instances.len()
            {
                if show_muzzle {
                    let wp = self.pos + bike_rot * muzzle_local;
                    scene.instances[gi].hidden = false;
                    scene.instances[gi].base = glam::Mat4::from_scale_rotation_translation(
                        Vec3::splat(glow_scale),
                        bike_rot,
                        wp,
                    );
                } else {
                    scene.instances[gi].hidden = true;
                }
            }
        }

        // Pooled 3D laser bolts (light vs. thick overcharged heavy crimson bolts)
        let mut light_cursor = 0usize;
        let mut heavy_cursor = 0usize;
        for b in &self.bolts {
            let dir = b.vel.normalize_or(Vec3::Y);
            let rot = Quat::from_rotation_arc(Vec3::Y, dir);
            match b.kind {
                SpeederShotKind::LightTwinBlaster => {
                    if let Some(&inst) = self.bolt_pool_insts.get(light_cursor)
                        && inst < scene.instances.len()
                    {
                        scene.instances[inst].hidden = false;
                        scene.set_instance_world_rigid(inst, b.pos, rot);
                        light_cursor += 1;
                    }
                }
                SpeederShotKind::HeavyOverchargedCannon => {
                    if let Some(&inst) = self.heavy_bolt_pool_insts.get(heavy_cursor)
                        && inst < scene.instances.len()
                    {
                        scene.instances[inst].hidden = false;
                        scene.set_instance_world_rigid(inst, b.pos, rot);
                        heavy_cursor += 1;
                    }
                }
            }
        }
        for &inst in self.bolt_pool_insts.iter().skip(light_cursor) {
            if inst < scene.instances.len() {
                scene.instances[inst].hidden = true;
            }
        }
        for &inst in self.heavy_bolt_pool_insts.iter().skip(heavy_cursor) {
            if inst < scene.instances.len() {
                scene.instances[inst].hidden = true;
            }
        }

        // Sync 3D managed particle emitters
        sync_emitter_particles(scene, self.emitters.sand_dust, &self.sand_particles);
        sync_emitter_particles(scene, self.emitters.water_spray, &self.water_particles);
        sync_emitter_particles(scene, self.emitters.turf_dust, &self.turf_particles);
        sync_emitter_particles(scene, self.emitters.thruster, &self.thruster_particles);
        sync_emitter_particles(scene, self.emitters.arc_sparks, &self.spark_particles);
        sync_emitter_particles(scene, self.emitters.vent_smoke, &self.smoke_particles);

        // Sync pooled dynamic lights
        for (slot_i, &li) in self.light_pool_indices.iter().enumerate() {
            let Some(l) = scene.lights.get_mut(li) else { continue };
            if let Some(pulse) = self.light_pulses.get(slot_i) {
                let fade = (1.0 - pulse.age_s / pulse.max_age_s.max(0.01)).clamp(0.0, 1.0);
                l.position = pulse.pos;
                l.colour = pulse.colour * fade;
                l.plain = pulse.colour * fade;
                l.radius = pulse.radius * (0.65 + 0.35 * fade);
            } else {
                l.radius = 0.0;
                l.colour = Vec3::ZERO;
                l.plain = Vec3::ZERO;
            }
        }
    }

    // ------------------------------------------------------------------------
    // Outbound Queue Drains
    // ------------------------------------------------------------------------

    /// Drains shallow-water repulsor wakes for `telos_surface::push_swoop_wake(...)`.
    pub fn drain_water_wakes(&mut self) -> Vec<SpeederWaterWake> {
        std::mem::take(&mut self.water_wakes)
    }

    /// Drains Force Power and Grenade saddle pass-through actions (never forces dismount!).
    pub fn drain_combat_actions(&mut self) -> Vec<SpeederCombatAction> {
        std::mem::take(&mut self.combat_actions)
    }

    /// Drains authoritative sim sync events (`SyncRiderPosition`, `DamageHostile`, `EscortCompanion`, `RiderDismounted`).
    pub fn drain_sim_events(&mut self) -> Vec<SpeederSimEvent> {
        std::mem::take(&mut self.sim_events)
    }

    /// Drains gameplay & HUD notices (`WreckPartSalvaged`, `Mounted`, `AutoDismountedForIndoor`, etc.).
    pub fn drain_events(&mut self) -> Vec<SpeederEvent> {
        std::mem::take(&mut self.events)
    }

    // ------------------------------------------------------------------------
    // Internal Kinematics, Combat, Collision, VFX & Audio Helpers
    // ------------------------------------------------------------------------

    fn apply_tuning_caps(&mut self) {
        if self.baodur_tuned {
            self.hull_max_hp = SPEEDER_TUNED_MAX_HULL_HP;
            self.shield_max_hp = SPEEDER_TUNED_MAX_SHIELD_HP;
        } else {
            self.hull_max_hp = SPEEDER_BASE_MAX_HULL_HP;
            self.shield_max_hp = SPEEDER_BASE_MAX_SHIELD_HP;
        }
        self.hull_hp = self.hull_hp.min(self.hull_max_hp);
        self.shield_hp = self.shield_hp.min(self.shield_max_hp as f32);
    }

    fn place_at_ground(&mut self, pos: Vec3, yaw: f32, walkmesh: Option<&tsl_walkmesh::Area>) {
        let (surf_z, surf_mat) =
            sample_ground_surface(pos.x, pos.y, pos.z, self.water_level_z, walkmesh);
        self.last_surface_z = surf_z;
        self.last_surface_kind =
            classify_surface_kind(Vec3::new(pos.x, pos.y, surf_z), surf_mat, self.water_level_z);
        self.yaw = yaw;
        let z_off = match self.condition {
            SpeederCondition::Broken
            | SpeederCondition::Scavenged
            | SpeederCondition::DisabledInCombat => BROKEN_GROUND_OFFSET_Z,
            SpeederCondition::Operational => SPEEDER_HOVER_HEIGHT_M * 0.42,
        };
        self.pos = Vec3::new(pos.x, pos.y, surf_z + z_off);
        self.vel = Vec3::ZERO;
        self.speed_mps = 0.0;
        if matches!(
            self.condition,
            SpeederCondition::Broken
                | SpeederCondition::Scavenged
                | SpeederCondition::DisabledInCombat
        ) {
            self.roll = BROKEN_TILT_ROLL_RAD;
            self.pitch = BROKEN_TILT_PITCH_RAD;
        } else {
            self.roll = 0.0;
            self.pitch = 0.0;
        }
    }

    fn step_broken_ambient(&mut self, dt: f32, listener_pos: Vec3) {
        // Keep chassis grounded askew with zero hover.
        self.pos.z = self.last_surface_z + BROKEN_GROUND_OFFSET_Z;
        self.roll = BROKEN_TILT_ROLL_RAD;
        self.pitch = BROKEN_TILT_PITCH_RAD;
        self.vel = Vec3::ZERO;
        self.speed_mps = 0.0;

        // Rising dark vent smoke column from damaged repulsor housing.
        self.smoke_timer_s -= dt;
        if self.smoke_timer_s <= 0.0 {
            self.smoke_timer_s = 0.14;
            let vent_pos = self.pos + Vec3::new(0.28, -0.35, 0.56);
            self.spawn_vent_smoke(vent_pos, 1);
        }

        // Intermittent blue-white electrical arc sparks + audio pop.
        self.spark_timer_s -= dt;
        if self.spark_timer_s <= 0.0 {
            self.spark_timer_s = 0.72 + self.next_rand01() * 0.95;
            let arc_pos = self.pos + Vec3::new(-0.22, -0.65, 0.48);
            self.spawn_arc_sparks(arc_pos, Vec3::new(0.0, 0.0, 1.0), 10);
            self.push_light_pulse(arc_pos, Vec3::new(0.45, 0.80, 1.0), 5.5, 0.18);
            if (listener_pos - self.pos).length() <= 24.0 {
                let sfx = if self.next_rand01() < 0.5 {
                    SFX_SPEEDER_SPARK_ARC
                } else {
                    SFX_SPEEDER_SPARK_POP
                };
                sound_calls::push(Call::OneShot {
                    sound: sfx.to_string(),
                    at: arc_pos.to_array(),
                    group: SPEEDER_SFX_GROUP,
                    pitch: 0.92 + self.next_rand01() * 0.22,
                });
            }
        }

        // Sputtering dead repulsor hum when listener is nearby (`<= 18 m`).
        let dist = (listener_pos - self.pos).length();
        if dist <= 18.0 {
            let sputter = (self.clock_s * 5.2).sin() * 0.5 + 0.5;
            let atten = (1.0 - dist / 18.0).clamp(0.0, 1.0);
            let vol = (atten * (14.0 + 18.0 * sputter)).round().clamp(0.0, 38.0) as u8;
            let pitch = 0.62 + 0.14 * (self.clock_s * 3.1).cos();
            sound_calls::push(Call::Loop2d {
                channel: SPEEDER_CH_AUX,
                sound: Some(SFX_SPEEDER_BROKEN_SPUTTER.to_string()),
                group: SPEEDER_SFX_GROUP,
                volume: vol,
                pitch_scale: pitch,
            });
            self.aux_audio_active = true;
        } else if self.aux_audio_active {
            self.stop_aux_audio();
        }
        if self.engine_audio_active {
            self.stop_engine_audio();
        }
    }

    fn step_mounted_flight(
        &mut self,
        dt: f32,
        ctx: &SpeederUpdateContext<'_>,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let throttle = ctx.drive.throttle.clamp(-1.0, 1.0);
        let steer = ctx.drive.steer.clamp(-1.0, 1.0);
        let prev_boost = self.boosting;
        self.boosting = ctx.drive.boost && throttle > 0.15;

        if self.boosting && !prev_boost {
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_BOOST.to_string(),
                at: self.pos.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 0.96,
            });
        }

        // Responsive utility steering (full maneuverability at low speed, smooth sweeping carve at boost).
        let speed_ratio = (self.speed_mps / SPEEDER_MAX_BOOST_SPEED_MPS).clamp(0.0, 1.0);
        let steer_scale = 1.0 - 0.24 * speed_ratio;
        let target_yaw_rate = steer * SPEEDER_MAX_YAW_RATE_RAD_S * steer_scale;
        self.yaw_rate = lerp_f32(self.yaw_rate, target_yaw_rate, (dt * 10.5).clamp(0.0, 1.0));
        self.yaw = wrap_angle(self.yaw + self.yaw_rate * dt);

        let fwd_xy = Vec2::new(self.yaw.cos(), self.yaw.sin());
        let right_xy = Vec2::new(fwd_xy.y, -fwd_xy.x);

        // Smooth repulsorlift momentum along forward axis + gentle lateral drift damping!
        let max_fwd = if self.boosting {
            SPEEDER_MAX_BOOST_SPEED_MPS
        } else {
            SPEEDER_MAX_CRUISE_SPEED_MPS
        };
        let mut vel_xy = self.vel.truncate();
        let mut fwd_speed = vel_xy.dot(fwd_xy);
        let mut lat_speed = vel_xy.dot(right_xy);

        if throttle > 0.02 {
            let target_spd = throttle * max_fwd;
            let accel = if self.boosting { 23.0 } else { 16.0 };
            if fwd_speed < target_spd {
                fwd_speed = (fwd_speed + accel * dt).min(target_spd);
            } else {
                // Smooth deceleration from boost back down to cruise cap
                fwd_speed = (fwd_speed - 14.0 * dt).max(target_spd);
            }
        } else if throttle < -0.02 {
            let target_rev = throttle * SPEEDER_MAX_REVERSE_SPEED_MPS;
            let brake = if fwd_speed > 0.0 { 24.0 } else { 13.0 };
            fwd_speed = (fwd_speed - brake * dt).max(target_rev);
        } else {
            // Smooth repulsor coast drag
            let drag = (-3.8 * dt).exp();
            fwd_speed *= drag;
            if fwd_speed.abs() < 0.05 {
                fwd_speed = 0.0;
            }
        }

        // Clamp strictly within utility speed envelope!
        fwd_speed = fwd_speed.clamp(-SPEEDER_MAX_REVERSE_SPEED_MPS, max_fwd);
        // Repulsor lateral grip (subtle swoop carve feel without icy skidding)
        lat_speed *= (-7.2 * dt).exp();
        vel_xy = fwd_xy * fwd_speed + right_xy * lat_speed;
        let clamped_len = vel_xy.length();
        if clamped_len > max_fwd {
            vel_xy = vel_xy * (max_fwd / clamped_len);
        }

        // Candidate step with swept walkmesh + `extra_colliders` + `.pwk` + `231tel` rock clamping & wall-slide!
        let prev_xy = self.pos.truncate();
        let desired_xy = prev_xy + vel_xy * dt;
        let (resolved_xy, bumped) = self.resolve_clamped_xy(
            prev_xy,
            desired_xy,
            self.last_surface_z,
            walkmesh,
            ctx.extra_colliders,
            ctx.solid_obstacles,
        );

        let actual_vel_xy = (resolved_xy - prev_xy) / dt.max(1e-4);
        if bumped {
            // Damp velocity into obstacle & trigger brief tactile chassis scrape wobble
            let bump_speed = vel_xy.length();
            if bump_speed > 4.5 && self.wobble_roll_vel.abs() < 1.2 {
                self.wobble_roll_vel += if steer >= 0.0 { -1.8 } else { 1.8 };
                self.spawn_arc_sparks(self.pos + Vec3::Z * 0.35, Vec3::Z, 5);
                sound_calls::push(Call::OneShot {
                    sound: SFX_SPEEDER_METAL_SCRAPE.to_string(),
                    at: self.pos.to_array(),
                    group: SPEEDER_SFX_GROUP,
                    pitch: 1.05,
                });
            }
        }

        // Smooth terrain-following hover (`0.85 m` over walkmesh / bay surface + gentle harmonic hover bob)
        let (surf_z, surf_mat) = sample_ground_surface(
            resolved_xy.x,
            resolved_xy.y,
            self.last_surface_z,
            self.water_level_z,
            walkmesh,
        );
        let bob = (self.bob_phase).sin() * 0.032;
        let target_z = surf_z + SPEEDER_HOVER_HEIGHT_M + bob;
        let next_z = lerp_f32(self.pos.z, target_z, (dt * 10.5).clamp(0.0, 1.0));
        let next_pos = Vec3::new(resolved_xy.x, resolved_xy.y, next_z);

        let next_vel = Vec3::new(
            actual_vel_xy.x,
            actual_vel_xy.y,
            (next_z - self.pos.z) / dt.max(1e-4),
        );
        self.pos = next_pos;
        self.vel = next_vel;
        self.speed_mps = actual_vel_xy.length().min(max_fwd);
        self.last_surface_z = surf_z;
        self.last_surface_kind =
            classify_surface_kind(Vec3::new(next_pos.x, next_pos.y, surf_z), surf_mat, self.water_level_z);

        // Swoop-race centripetal banking roll (`+/-28 deg`) & acceleration/braking pitch!
        let bank_factor = (0.35 + 0.65 * (self.speed_mps / SPEEDER_MAX_CRUISE_SPEED_MPS).clamp(0.0, 1.2))
            .clamp(0.0, 1.0);
        let target_roll = ((self.yaw_rate / SPEEDER_MAX_YAW_RATE_RAD_S)
            * SPEEDER_MAX_BANK_ROLL_RAD
            * bank_factor)
            .clamp(-SPEEDER_MAX_BANK_ROLL_RAD, SPEEDER_MAX_BANK_ROLL_RAD);
        self.roll = lerp_f32(self.roll, target_roll, (dt * 7.5).clamp(0.0, 1.0));

        let accel_pitch = if self.boosting {
            0.12
        } else if throttle > 0.1 {
            0.06 * throttle
        } else if throttle < -0.1 {
            -0.08 * throttle.abs()
        } else {
            0.0
        };
        let target_pitch = accel_pitch.clamp(-SPEEDER_MAX_PITCH_RAD, SPEEDER_MAX_PITCH_RAD);
        self.pitch = lerp_f32(self.pitch, target_pitch, (dt * 6.5).clamp(0.0, 1.0));
    }

    fn step_mounted_combat(&mut self, dt: f32, ctx: &SpeederUpdateContext<'_>) {
        // 1. Complete any spooling Heavy Overcharged Twin Laser Cannon charge (`0.22 s`)
        if self.heavy_charge_remaining_s > 0.0 {
            self.heavy_charge_remaining_s = (self.heavy_charge_remaining_s - dt).max(0.0);
            if ctx.drive.aim_world_point.is_some() {
                self.heavy_charge_aim_point = ctx.drive.aim_world_point;
            }
            if ctx.drive.aim_dir.is_some() {
                self.heavy_charge_aim_dir = ctx.drive.aim_dir;
            }
            if self.heavy_charge_remaining_s <= 0.0 {
                self.fire_heavy_overcharged_salvo(ctx);
            }
        }

        // 2. Heavy Attack (`RMB` / Heavy button): initiate overcharged heavy twin cannon charge!
        if ctx.combat.heavy_attack && self.heavy_cd_s <= 0.0 && self.heavy_charge_remaining_s <= 0.0
        {
            self.heavy_charge_remaining_s = HEAVY_BLASTER_CHARGE_S;
            self.heavy_charge_aim_point = ctx.drive.aim_world_point;
            self.heavy_charge_aim_dir = ctx.drive.aim_dir;
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_HEAVY_CHARGE.to_string(),
                at: self.pos.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 1.15,
            });
            self.push_light_pulse(self.pos + self.forward_vec() * 2.2, Vec3::new(1.0, 0.25, 0.12), 6.0, HEAVY_BLASTER_CHARGE_S);
        }

        // 3. Light Attack (`LMB` / Light button): rapid-fire twin light speeder blasters!
        if ctx.combat.light_attack && self.light_cd_s <= 0.0 && self.heavy_charge_remaining_s <= 0.0
        {
            self.fire_light_twin_blaster(ctx);
        }

        // 4. Force Powers directly from the saddle (zero forced dismount!)
        if let Some(slot) = ctx.combat.force_power_slot
            && self.force_cast_cd_s <= 0.0
        {
            let target_sim_id = self.resolve_combat_target_id(ctx);
            let cast_origin = self
                .mounted_rider_pose()
                .map(|p| p.saddle_world + Vec3::Z * 0.55)
                .unwrap_or(self.pos + Vec3::Z * 1.15);
            let cast_dir = self.resolve_aim_direction(ctx, cast_origin);

            self.force_cast_cd_s = FORCE_CAST_SADDLE_COOLDOWN_S;
            self.force_cast_pose_s = 0.45;
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_FORCE_CAST.to_string(),
                at: cast_origin.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 1.0,
            });
            self.combat_actions
                .push(SpeederCombatAction::CastForcePowerFromSpeeder {
                    power_slot: slot,
                    target_sim_id,
                    cast_origin,
                    cast_dir,
                });
        }

        // 5. Grenades directly from the saddle with ballistic arc!
        if ctx.combat.throw_grenade && self.grenade_cd_s <= 0.0 {
            let target_sim_id = self.resolve_combat_target_id(ctx);
            let launch_origin = self
                .mounted_rider_pose()
                .map(|p| p.right_hand_world + Vec3::Z * 0.42)
                .unwrap_or(self.pos + Vec3::Z * 1.25);
            let target_pos = self.resolve_grenade_target_pos(ctx, launch_origin, target_sim_id);
            let (launch_velocity, flight_time_s) =
                compute_saddle_grenade_arc(launch_origin, target_pos, self.vel);
            let grenade_resref = ctx
                .combat
                .grenade_resref
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "g_w_fraggren01".to_string());

            self.grenade_cd_s = GRENADE_THROW_COOLDOWN_S;
            self.grenade_pose_s = 0.40;
            sound_calls::push(Call::OneShot {
                sound: SFX_SPEEDER_GRENADE_THROW.to_string(),
                at: launch_origin.to_array(),
                group: SPEEDER_SFX_GROUP,
                pitch: 1.0,
            });
            self.combat_actions
                .push(SpeederCombatAction::ThrowGrenadeFromSpeeder {
                    grenade_resref,
                    target_sim_id,
                    launch_origin,
                    launch_velocity,
                    target_pos,
                    flight_time_s,
                });
        }
    }

    fn fire_light_twin_blaster(&mut self, ctx: &SpeederUpdateContext<'_>) {
        self.light_cd_s = LIGHT_BLASTER_COOLDOWN_S;
        self.muzzle_flash_s = 0.09;
        self.muzzle_flash_heavy = false;
        self.light_barrel_toggle = !self.light_barrel_toggle;

        let bike_rot = speeder_orientation_quat(
            self.yaw,
            self.pitch + self.wobble_pitch,
            self.roll + self.wobble_roll,
        );
        let aim_point = self.resolve_blaster_aim_point(ctx, LIGHT_BLASTER_RANGE_M);
        let muzzles = if self.light_barrel_toggle {
            [self.sockets.cannon_left, self.sockets.cannon_right]
        } else {
            [self.sockets.cannon_right, self.sockets.cannon_left]
        };

        // Twin linked rapid-fire light blaster bolts (`7` + `7` = `14` total per twin pulse, or
        // individual bolt hits deal `LIGHT_BLASTER_DAMAGE` each with tight convergence).
        for (idx, local_muzzle) in muzzles.into_iter().enumerate() {
            let origin = self.pos + bike_rot * local_muzzle;
            let raw_dir = (aim_point - origin).normalize_or(self.forward_vec());
            let dir = clamp_gimbal_dir(self.forward_vec(), raw_dir, 38.0_f32.to_radians());
            let bolt_dmg = if idx == 0 {
                LIGHT_BLASTER_DAMAGE
            } else {
                (LIGHT_BLASTER_DAMAGE / 2).max(1)
            };
            self.bolts.push(ActiveSpeederBolt {
                pos: origin,
                vel: dir * LIGHT_BLASTER_SPEED_MPS,
                age_s: 0.0,
                max_age_s: LIGHT_BLASTER_RANGE_M / LIGHT_BLASTER_SPEED_MPS,
                damage: bolt_dmg,
                kind: SpeederShotKind::LightTwinBlaster,
                stagger_s: 0.0,
                knockback_mps: 0.0,
            });
        }

        let mid_muzzle = self.pos + bike_rot * ((self.sockets.cannon_left + self.sockets.cannon_right) * 0.5);
        self.push_light_pulse(mid_muzzle, Vec3::new(1.0, 0.34, 0.16), 5.5, 0.10);
        sound_calls::push(Call::Bolt {
            sound: SFX_SPEEDER_LIGHT_BLASTER.to_string(),
            at: mid_muzzle.to_array(),
            group: SPEEDER_BOLT_GROUP,
        });
    }

    fn fire_heavy_overcharged_salvo(&mut self, ctx: &SpeederUpdateContext<'_>) {
        self.heavy_cd_s = HEAVY_BLASTER_COOLDOWN_S;
        self.muzzle_flash_s = 0.16;
        self.muzzle_flash_heavy = true;
        // Crisp cannon recoil kick!
        self.wobble_pitch_vel += 1.9;

        let bike_rot = speeder_orientation_quat(
            self.yaw,
            self.pitch + self.wobble_pitch,
            self.roll + self.wobble_roll,
        );
        let aim_point = self
            .heavy_charge_aim_point
            .or(ctx.drive.aim_world_point)
            .unwrap_or_else(|| self.resolve_blaster_aim_point(ctx, HEAVY_BLASTER_RANGE_M));

        for (idx, local_muzzle) in [self.sockets.cannon_left, self.sockets.cannon_right]
            .into_iter()
            .enumerate()
        {
            let origin = self.pos + bike_rot * local_muzzle;
            let raw_dir = (aim_point - origin).normalize_or(
                self.heavy_charge_aim_dir
                    .or(ctx.drive.aim_dir)
                    .unwrap_or_else(|| self.forward_vec()),
            );
            let dir = clamp_gimbal_dir(self.forward_vec(), raw_dir, 40.0_f32.to_radians());
            let bolt_dmg = if idx == 0 {
                HEAVY_BLASTER_DAMAGE
            } else {
                (HEAVY_BLASTER_DAMAGE / 2).max(1)
            };
            self.bolts.push(ActiveSpeederBolt {
                pos: origin,
                vel: dir * HEAVY_BLASTER_SPEED_MPS,
                age_s: 0.0,
                max_age_s: HEAVY_BLASTER_RANGE_M / HEAVY_BLASTER_SPEED_MPS,
                damage: bolt_dmg,
                kind: SpeederShotKind::HeavyOverchargedCannon,
                stagger_s: HEAVY_BLASTER_STAGGER_S,
                knockback_mps: HEAVY_BLASTER_KNOCKBACK_MPS,
            });
        }

        let mid_muzzle = self.pos + bike_rot * ((self.sockets.cannon_left + self.sockets.cannon_right) * 0.5);
        self.push_light_pulse(mid_muzzle, Vec3::new(1.0, 0.18, 0.10), 9.5, 0.22);
        sound_calls::push(Call::Bolt {
            sound: SFX_SPEEDER_HEAVY_BLASTER.to_string(),
            at: mid_muzzle.to_array(),
            group: SPEEDER_BOLT_GROUP,
        });
    }

    fn step_laser_bolts(
        &mut self,
        dt: f32,
        hostiles: &[SpeederHostileSnap],
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let mut i = 0usize;
        while i < self.bolts.len() {
            let prev = self.bolts[i].pos;
            let vel = self.bolts[i].vel;
            let next = prev + vel * dt;
            self.bolts[i].pos = next;
            self.bolts[i].age_s += dt;

            // Swept-segment hit test against living hostile mercs / droids / turrets / swoops.
            let mut hit_target: Option<(u32, Vec3, bool)> = None;
            for h in hostiles {
                if !h.alive {
                    continue;
                }
                let center = h.position + Vec3::Z * (h.height_m.max(1.2) * 0.55);
                let hit_r = h.radius_m.max(0.65)
                    + if self.bolts[i].kind == SpeederShotKind::HeavyOverchargedCannon {
                        0.45
                    } else {
                        0.28
                    };
                let closest = closest_point_on_segment(prev, next, center);
                if (closest - center).length() <= hit_r {
                    hit_target = Some((h.sim_id, closest, h.is_droid_or_turret || h.is_mounted_swoop));
                    break;
                }
            }

            if let Some((target_sim_id, hit_pos, armored)) = hit_target {
                let bolt = self.bolts.swap_remove(i);
                let bonus_dmg = if bolt.kind == SpeederShotKind::HeavyOverchargedCannon && armored {
                    6
                } else {
                    0
                };
                let dir_xy = Vec3::new(vel.x, vel.y, 0.0).normalize_or(Vec3::X);
                let impulse = dir_xy * bolt.knockback_mps;
                let sfx = match bolt.kind {
                    SpeederShotKind::LightTwinBlaster => SFX_SPEEDER_BOLT_HIT_LIGHT,
                    SpeederShotKind::HeavyOverchargedCannon => SFX_SPEEDER_BOLT_HIT_HEAVY,
                };
                sound_calls::push(Call::Bolt {
                    sound: sfx.to_string(),
                    at: hit_pos.to_array(),
                    group: SPEEDER_SFX_GROUP,
                });
                let spark_count = if bolt.kind == SpeederShotKind::HeavyOverchargedCannon {
                    18
                } else {
                    8
                };
                self.spawn_arc_sparks(hit_pos, -vel.normalize_or(Vec3::Z), spark_count);
                self.push_light_pulse(
                    hit_pos,
                    Vec3::new(1.0, 0.42, 0.14),
                    if bolt.kind == SpeederShotKind::HeavyOverchargedCannon {
                        7.5
                    } else {
                        4.2
                    },
                    0.16,
                );
                self.sim_events.push(SpeederSimEvent::DamageHostile {
                    target_sim_id,
                    damage: bolt.damage + bonus_dmg,
                    kind: bolt.kind,
                    hit_pos,
                    impulse,
                    stagger_s: bolt.stagger_s,
                });
                continue;
            }

            // Ground / terrain impact cleanup
            let hit_ground = if let Some(wm) = walkmesh {
                let (gz, _) = sample_ground_surface(next.x, next.y, next.z, self.water_level_z, Some(wm));
                next.z <= gz + 0.05
            } else {
                next.z <= self.last_surface_z - 3.0
            };
            if hit_ground || self.bolts[i].age_s >= self.bolts[i].max_age_s {
                if hit_ground {
                    self.spawn_arc_sparks(next, Vec3::Z, 6);
                }
                self.bolts.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn emit_companion_escort_orders(
        &mut self,
        ctx: &SpeederUpdateContext<'_>,
        walkmesh: Option<&tsl_walkmesh::Area>,
    ) {
        let fwd_xy = Vec2::new(self.yaw.cos(), self.yaw.sin());
        let right_xy = Vec2::new(fwd_xy.y, -fwd_xy.x);

        for (idx, comp) in ctx.companions.iter().enumerate() {
            if !comp.alive {
                continue;
            }
            let side = if idx % 2 == 0 { -1.0 } else { 1.0 };
            let rank = (idx / 2) as f32;
            let back_m = 4.2 + rank * 2.2;
            let lateral_m = 2.1 * side;
            let desired_xy = self.pos.truncate() - fwd_xy * back_m + right_xy * lateral_m;
            let desired = Vec3::new(desired_xy.x, desired_xy.y, self.last_surface_z);
            let safe = find_nearest_valid_walkmesh_point(
                desired,
                walkmesh,
                Vec3::new(self.pos.x, self.pos.y, self.last_surface_z),
                self.module_name == "231tel",
            );
            let dist = (comp.position - self.pos).truncate().length();
            self.sim_events
                .push(SpeederSimEvent::EscortCompanion(CompanionEscortOrder {
                    sim_id: comp.sim_id,
                    scene_inst: comp.scene_inst,
                    target_pos: safe,
                    target_yaw: self.yaw,
                    needs_catchup_warp: dist > 18.0,
                }));
        }
    }

    fn check_indoor_transition_proximity(&self, ctx: &SpeederUpdateContext<'_>) -> Option<String> {
        // 1. Built-in `233tel` subterranean Military Base entrance (`to_232TEL`)
        if self.module_name == "233tel" {
            let base_door = Vec3::from(INDOOR_TRANSITION_TO_232TEL_POS);
            if (self.pos - base_door).truncate().length() <= INDOOR_AUTO_DISMOUNT_RADIUS_M {
                return Some("to_232TEL (Telos Military Base Entrance)".into());
            }
        }
        // 2. Caller-provided indoor transition triggers/doors
        for z in ctx.indoor_zones {
            if (self.pos - z.pos).truncate().length() <= z.radius_m.max(2.0) {
                return Some(z.label.clone());
            }
        }
        None
    }

    fn auto_dismount_for_indoor(
        &mut self,
        reason: String,
        scene: &mut Scene,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) {
        // Park speeder ~2.2 m back from the threshold along reverse heading so it never blocks the door!
        let back_xy = Vec2::new(-self.yaw.cos(), -self.yaw.sin());
        let parked_candidate = self.pos.truncate() + back_xy * 2.2;
        let (parked_xy, _) = self.resolve_clamped_xy(
            self.pos.truncate(),
            parked_candidate,
            self.pos.z,
            walkmesh,
            extra_colliders,
            solid_obstacles,
        );
        let (pz, _) = sample_ground_surface(
            parked_xy.x,
            parked_xy.y,
            self.pos.z,
            self.water_level_z,
            walkmesh,
        );
        self.pos = Vec3::new(parked_xy.x, parked_xy.y, pz + SPEEDER_HOVER_HEIGHT_M * 0.42);
        self.last_surface_z = pz;

        let dismount_pos =
            self.compute_safe_dismount_point(walkmesh, extra_colliders, solid_obstacles);
        let sim_id = self.rider_sim_id.unwrap_or(0);
        let yaw = self.yaw;
        self.finish_dismount_internal(scene, dismount_pos, sim_id, yaw, false, 0);

        self.events.push(SpeederEvent::AutoDismountedForIndoor {
            reason: reason.clone(),
            parked_pos: self.pos,
            dismount_pos,
        });
        self.events.push(SpeederEvent::HudNotice(format!(
            "Parked utility speeder safely outside {reason}."
        )));
    }

    fn finish_dismount_internal(
        &mut self,
        scene: &mut Scene,
        land_pos: Vec3,
        sim_id: u32,
        yaw: f32,
        emergency_eject: bool,
        nonlethal_chip_damage: i32,
    ) {
        if let Some(ri) = self.rider_scene_inst {
            scene.set_external_control(ri, false);
            if ri < scene.instances.len() {
                scene.set_transform(ri, land_pos, yaw - FRAC_PI_2);
            }
        }
        self.mounted = false;
        self.rider_sim_id = None;
        self.rider_scene_inst = None;
        self.vel = Vec3::ZERO;
        self.speed_mps = 0.0;
        self.yaw_rate = 0.0;
        self.boosting = false;
        self.heavy_charge_remaining_s = 0.0;
        self.stop_engine_audio();

        self.sim_events.push(SpeederSimEvent::RiderDismounted {
            sim_id,
            land_pos,
            yaw,
            emergency_eject,
            nonlethal_chip_damage,
        });
    }

    fn compute_safe_dismount_point(
        &self,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) -> Vec3 {
        let fwd_xy = Vec2::new(self.yaw.cos(), self.yaw.sin());
        let left_xy = Vec2::new(-fwd_xy.y, fwd_xy.x);
        let candidates = [
            self.pos.truncate() + left_xy * 1.85,
            self.pos.truncate() - left_xy * 1.85,
            self.pos.truncate() - fwd_xy * 2.25,
            self.pos.truncate() + fwd_xy * 2.25,
            self.pos.truncate(),
        ];
        for cand_xy in candidates {
            if self.point_is_clear(
                cand_xy,
                self.last_surface_z,
                0.45,
                walkmesh,
                extra_colliders,
                solid_obstacles,
            ) {
                let (gz, _) = sample_ground_surface(
                    cand_xy.x,
                    cand_xy.y,
                    self.last_surface_z,
                    self.water_level_z,
                    walkmesh,
                );
                return Vec3::new(cand_xy.x, cand_xy.y, gz);
            }
        }
        find_nearest_valid_walkmesh_point(
            Vec3::new(self.pos.x, self.pos.y, self.last_surface_z),
            walkmesh,
            Vec3::new(self.pos.x, self.pos.y, self.last_surface_z),
            self.module_name == "231tel",
        )
    }

    fn resolve_clamped_xy(
        &self,
        from_xy: Vec2,
        to_xy: Vec2,
        z_hint: f32,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) -> (Vec2, bool) {
        let total_delta = to_xy - from_xy;
        let dist = total_delta.length();
        if dist <= 1e-6 {
            return (from_xy, false);
        }
        // Swept sub-stepping (`<= 0.35 m` per substep) prevents tunneling through thin walls/colliders.
        let steps = ((dist / 0.35).ceil() as usize).clamp(1, 6);
        let mut cur = from_xy;
        let mut bumped = false;
        let step_vec = total_delta / (steps as f32);

        for _ in 0..steps {
            let next = cur + step_vec;
            if self.point_is_clear(
                next,
                z_hint,
                SPEEDER_COLLISION_RADIUS_M,
                walkmesh,
                extra_colliders,
                solid_obstacles,
            ) {
                cur = next;
                continue;
            }
            bumped = true;
            // Wall-slide attempts along X-only, Y-only, and half-step.
            let slides = [
                Vec2::new(next.x, cur.y),
                Vec2::new(cur.x, next.y),
                cur + step_vec * 0.5,
            ];
            let mut slid = false;
            for cand in slides {
                if (cand - cur).length_squared() > 1e-6
                    && self.point_is_clear(
                        cand,
                        z_hint,
                        SPEEDER_COLLISION_RADIUS_M,
                        walkmesh,
                        extra_colliders,
                        solid_obstacles,
                    )
                {
                    cur = cand;
                    slid = true;
                    break;
                }
            }
            if !slid {
                break;
            }
        }
        (cur, bumped)
    }

    fn point_is_clear(
        &self,
        xy: Vec2,
        z_hint: f32,
        radius_m: f32,
        walkmesh: Option<&tsl_walkmesh::Area>,
        extra_colliders: &[([f32; 3], [f32; 3], f32)],
        solid_obstacles: &[SimSolidObstacle],
    ) -> bool {
        // 1. Deep ocean safety fence on `231tel` (shallow coastal wading bay stays rideable!)
        if self.module_name == "231tel" && xy.y >= TEL231_DEEP_OCEAN_MIN_Y {
            return false;
        }
        // 2. `231tel` boulder/reef exclusion cylinders
        if self.module_name == "231tel" {
            for &(cx, cy, r) in &OBSTACLE_CYLINDERS_231TEL {
                if (xy - Vec2::new(cx, cy)).length() < r {
                    return false;
                }
            }
        }
        // 3. `SimArea::extra_colliders` AABBs (`(min_xyz, max_xyz, pad_m)`)
        for &(bmin, bmax, pad) in extra_colliders {
            let eff_pad = pad.max(0.0) + radius_m;
            if xy.x >= bmin[0] - eff_pad
                && xy.x <= bmax[0] + eff_pad
                && xy.y >= bmin[1] - eff_pad
                && xy.y <= bmax[1] + eff_pad
                && z_hint >= bmin[2] - 1.5
                && z_hint <= bmax[2] + 2.5
            {
                return false;
            }
        }
        // 4. Solid `.pwk` placeable obstacles
        for obs in solid_obstacles {
            if xy.x >= obs.min[0] - radius_m
                && xy.x <= obs.max[0] + radius_m
                && xy.y >= obs.min[1] - radius_m
                && xy.y <= obs.max[1] + radius_m
                && z_hint >= obs.min[2] - 1.5
                && z_hint <= obs.max[2] + 2.5
            {
                return false;
            }
        }
        // 5. Real KOTOR II walkmesh check (position_walkable + max cliff step delta)
        if let Some(wm) = walkmesh {
            let ok = tsl_walkmesh::position_walkable(wm, [xy.x, xy.y, z_hint], |m| {
                Some(wm.materials.walk(m))
            })
            .unwrap_or(false);
            if !ok {
                return false;
            }
            if let Ok((gz, _)) = tsl_walkmesh::compute_height(wm, [xy.x, xy.y, z_hint], true, None)
                && (gz - self.last_surface_z).abs() > 2.4
            {
                return false;
            }
        }
        true
    }

    fn resolve_combat_target_id(&self, ctx: &SpeederUpdateContext<'_>) -> Option<u32> {
        if let Some(lid) = ctx.drive.locked_target_sim_id
            && ctx.hostiles.iter().any(|h| h.sim_id == lid && h.alive)
        {
            return Some(lid);
        }
        let fwd_xy = Vec2::new(self.yaw.cos(), self.yaw.sin());
        ctx.hostiles
            .iter()
            .filter(|h| h.alive)
            .filter_map(|h| {
                let d = h.position.truncate() - self.pos.truncate();
                let dist = d.length();
                if !(1.5..=34.0).contains(&dist) {
                    return None;
                }
                let align = (d / dist).dot(fwd_xy);
                (align >= 0.45).then_some((h.sim_id, dist - align * 8.0))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    fn resolve_aim_direction(&self, ctx: &SpeederUpdateContext<'_>, origin: Vec3) -> Vec3 {
        if let Some(pt) = ctx.drive.aim_world_point {
            return (pt - origin).normalize_or(self.forward_vec());
        }
        if let Some(tid) = self.resolve_combat_target_id(ctx)
            && let Some(h) = ctx.hostiles.iter().find(|h| h.sim_id == tid && h.alive)
        {
            let target_pt = h.position + Vec3::Z * (h.height_m.max(1.4) * 0.55);
            return (target_pt - origin).normalize_or(self.forward_vec());
        }
        ctx.drive
            .aim_dir
            .filter(|v| v.length_squared() > 1e-4)
            .map(Vec3::normalize)
            .unwrap_or_else(|| self.forward_vec())
    }

    fn resolve_blaster_aim_point(&self, ctx: &SpeederUpdateContext<'_>, range_m: f32) -> Vec3 {
        if let Some(pt) = ctx.drive.aim_world_point {
            return pt;
        }
        if let Some(tid) = self.resolve_combat_target_id(ctx)
            && let Some(h) = ctx.hostiles.iter().find(|h| h.sim_id == tid && h.alive)
        {
            return h.position + Vec3::Z * (h.height_m.max(1.4) * 0.55);
        }
        let dir = ctx
            .drive
            .aim_dir
            .filter(|v| v.length_squared() > 1e-4)
            .map(Vec3::normalize)
            .unwrap_or_else(|| self.forward_vec());
        self.pos + Vec3::Z * 0.55 + dir * range_m
    }

    fn resolve_grenade_target_pos(
        &self,
        ctx: &SpeederUpdateContext<'_>,
        origin: Vec3,
        target_sim_id: Option<u32>,
    ) -> Vec3 {
        let raw_target = if let Some(tid) = target_sim_id
            && let Some(h) = ctx.hostiles.iter().find(|h| h.sim_id == tid && h.alive)
        {
            h.position
        } else if let Some(pt) = ctx.drive.aim_world_point {
            pt
        } else {
            let dir = ctx
                .drive
                .aim_dir
                .filter(|v| v.length_squared() > 1e-4)
                .map(Vec3::normalize)
                .unwrap_or_else(|| self.forward_vec());
            Vec3::new(
                origin.x + dir.x * 13.0,
                origin.y + dir.y * 13.0,
                self.last_surface_z,
            )
        };
        let delta_xy = raw_target.truncate() - origin.truncate();
        let dist = delta_xy.length();
        let clamped_dist = dist.clamp(GRENADE_MIN_RANGE_M, GRENADE_MAX_RANGE_M);
        let dir_xy = if dist > 1e-3 {
            delta_xy / dist
        } else {
            Vec2::new(self.yaw.cos(), self.yaw.sin())
        };
        Vec3::new(
            origin.x + dir_xy.x * clamped_dist,
            origin.y + dir_xy.y * clamped_dist,
            raw_target.z,
        )
    }

    #[inline]
    fn forward_vec(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0)
    }

    fn emit_mounted_plumes_and_audio(&mut self, dt: f32, listener_pos: Vec3) {
        let bike_rot = speeder_orientation_quat(
            self.yaw,
            self.pitch + self.wobble_pitch,
            self.roll + self.wobble_roll,
        );
        let back_dir = bike_rot * Vec3::Y;

        // Subtle cyan-blue Old Republic ion-thruster particles from rear nozzles
        let nozzles = self.sockets.nozzles;
        self.plume_accum_s += dt * (12.0 + self.speed_mps * 2.2);
        while self.plume_accum_s >= 1.0 {
            self.plume_accum_s -= 1.0;
            for noz in nozzles {
                let wp = self.pos + bike_rot * noz;
                let jitter = self.rand_vec3(0.18);
                let sp = SimParticle {
                    pos: wp,
                    prev: wp,
                    vel: back_dir * (3.5 + self.speed_mps * 0.45) + jitter,
                    age: 0.0,
                    life: if self.boosting { 0.22 } else { 0.14 },
                    rot: self.next_rand01() * TAU,
                    rot_vel: 0.0,
                    gravity: 0.0,
                    drag: 3.0,
                };
                push_capped(&mut self.thruster_particles, sp);
            }

            // Ground repulsor surface plume (golden sand dust, turquoise coastal bay spray, or turf dust)
            if self.speed_mps > 0.8 {
                let side_spread = self.rand_vec3(0.45);
                let base_ground = Vec3::new(self.pos.x, self.pos.y, self.last_surface_z + 0.14);
                let sp = SimParticle {
                    pos: base_ground + Vec3::new(side_spread.x, side_spread.y, 0.0),
                    prev: base_ground,
                    vel: back_dir * (1.8 + self.speed_mps * 0.22)
                        + Vec3::new(side_spread.x * 2.4, side_spread.y * 2.4, 1.3 + self.next_rand01() * 1.4),
                    age: 0.0,
                    life: match self.last_surface_kind {
                        SpeederSurfaceKind::WaterSpray => 0.68,
                        SpeederSurfaceKind::SandDust => 0.95,
                        SpeederSurfaceKind::TurfDust => 0.80,
                    },
                    rot: self.next_rand01() * TAU,
                    rot_vel: (self.next_rand01() - 0.5) * 2.4,
                    gravity: if self.last_surface_kind == SpeederSurfaceKind::WaterSpray {
                        3.4
                    } else {
                        0.45
                    },
                    drag: 1.8,
                };
                match self.last_surface_kind {
                    SpeederSurfaceKind::WaterSpray => push_capped(&mut self.water_particles, sp),
                    SpeederSurfaceKind::SandDust => push_capped(&mut self.sand_particles, sp),
                    SpeederSurfaceKind::TurfDust => push_capped(&mut self.turf_particles, sp),
                }
            }
        }

        // Shallow-water repulsor wakes feeding `telos_surface::push_swoop_wake(...)`!
        if self.last_surface_kind == SpeederSurfaceKind::WaterSpray {
            self.wake_accum_s += dt;
            let interval = if self.speed_mps > 4.0 { 0.16 } else { 0.34 };
            if self.wake_accum_s >= interval {
                self.wake_accum_s = 0.0;
                let strength =
                    (0.55 + (self.speed_mps / SPEEDER_MAX_BOOST_SPEED_MPS) * 0.85).clamp(0.45, 1.45);
                let radius_m = (2.4 + (self.speed_mps / SPEEDER_MAX_BOOST_SPEED_MPS) * 2.2)
                    .clamp(2.2, 4.8);
                self.water_wakes.push(SpeederWaterWake {
                    world_xy: [self.pos.x, self.pos.y],
                    time_s: self.clock_s,
                    strength,
                    radius_m,
                });
            }
        } else {
            self.wake_accum_s = 0.0;
        }

        // Smooth utility repulsorlift audio loop (lower-RPM utility hum scaling cleanly with throttle!)
        let dist = (listener_pos - self.pos).length();
        let atten = (1.0 - dist / 48.0).clamp(0.25, 1.0);
        let spd_frac = (self.speed_mps / SPEEDER_MAX_BOOST_SPEED_MPS).clamp(0.0, 1.0);
        let vol = ((42.0 + 46.0 * spd_frac) * atten).round().clamp(16.0, 96.0) as u8;
        let pitch = 0.78 + 0.44 * spd_frac + if self.boosting { 0.12 } else { 0.0 };
        sound_calls::push(Call::Loop2d {
            channel: SPEEDER_CH_ENGINE,
            sound: Some(SFX_SPEEDER_ENGINE_LOOP.to_string()),
            group: SPEEDER_SFX_GROUP,
            volume: vol,
            pitch_scale: pitch,
        });
        self.engine_audio_active = true;
        if self.aux_audio_active {
            self.stop_aux_audio();
        }
    }

    fn update_idle_parked_audio(&mut self, listener_pos: Vec3, in_dialog: bool) {
        if self.engine_audio_active {
            self.stop_engine_audio();
        }
        let dist = (listener_pos - self.pos).length();
        if !in_dialog && self.condition == SpeederCondition::Operational && dist <= 14.0 {
            let vol = ((1.0 - dist / 14.0) * 26.0).round().clamp(0.0, 26.0) as u8;
            sound_calls::push(Call::Loop2d {
                channel: SPEEDER_CH_AUX,
                sound: Some(SFX_SPEEDER_HOVER_LOOP.to_string()),
                group: SPEEDER_SFX_GROUP,
                volume: vol,
                pitch_scale: 0.90,
            });
            self.aux_audio_active = true;
        } else if self.aux_audio_active {
            self.stop_aux_audio();
        }
    }

    fn stop_engine_audio(&mut self) {
        sound_calls::push(Call::Loop2d {
            channel: SPEEDER_CH_ENGINE,
            sound: None,
            group: SPEEDER_SFX_GROUP,
            volume: 0,
            pitch_scale: 1.0,
        });
        self.engine_audio_active = false;
    }

    fn stop_aux_audio(&mut self) {
        sound_calls::push(Call::Loop2d {
            channel: SPEEDER_CH_AUX,
            sound: None,
            group: SPEEDER_SFX_GROUP,
            volume: 0,
            pitch_scale: 1.0,
        });
        self.aux_audio_active = false;
    }

    fn stop_all_audio_loops(&mut self) {
        if self.engine_audio_active {
            self.stop_engine_audio();
        }
        if self.aux_audio_active {
            self.stop_aux_audio();
        }
    }

    fn spawn_arc_sparks(&mut self, origin: Vec3, bias_dir: Vec3, count: usize) {
        let up_bias = bias_dir.normalize_or(Vec3::Z);
        for _ in 0..count {
            let dir = (self.rand_hemisphere_dir() + up_bias * 0.65).normalize_or(Vec3::Z);
            let spd = 2.4 + self.next_rand01() * 5.2;
            let sp = SimParticle {
                pos: origin + self.rand_vec3(0.14),
                prev: origin,
                vel: dir * spd,
                age: 0.0,
                life: 0.24 + self.next_rand01() * 0.26,
                rot: self.next_rand01() * TAU,
                rot_vel: 0.0,
                gravity: 8.5,
                drag: 1.6,
            };
            push_capped(&mut self.spark_particles, sp);
        }
    }

    fn spawn_vent_smoke(&mut self, origin: Vec3, count: usize) {
        for _ in 0..count {
            let sp = SimParticle {
                pos: origin + self.rand_vec3(0.16),
                prev: origin,
                vel: Vec3::new(
                    (self.next_rand01() - 0.5) * 0.55,
                    (self.next_rand01() - 0.5) * 0.55,
                    1.25 + self.next_rand01() * 0.95,
                ),
                age: 0.0,
                life: 1.45 + self.next_rand01() * 0.85,
                rot: self.next_rand01() * TAU,
                rot_vel: (self.next_rand01() - 0.5) * 1.4,
                gravity: -0.25,
                drag: 0.85,
            };
            push_capped(&mut self.smoke_particles, sp);
        }
    }

    fn push_light_pulse(&mut self, pos: Vec3, colour: Vec3, radius: f32, max_age_s: f32) {
        if self.light_pulses.len() >= 4 {
            self.light_pulses.remove(0);
        }
        self.light_pulses.push(DynamicLightPulse {
            pos,
            colour,
            radius,
            age_s: 0.0,
            max_age_s: max_age_s.max(0.05),
        });
    }

    fn spawn_scene_pools(&mut self, scene: &mut Scene) {
        // 1. Utility speeder GLB instance (`pr_tel_surf_swoop`, shared with `@swoop-ai`)
        let placed = make_placed(
            ObjectKind::Placeable,
            SPEEDER_GLB_RESREF.to_string(),
            self.pos.to_array(),
            self.yaw,
            SPEEDER_GLB_RESREF.to_string(),
        );
        self.speeder_inst = Some(scene.add_synthetic_item(
            SPEEDER_GLB_RESREF,
            placed,
            Geometry::default(),
            Material::default(),
            false,
            true,
            true,
        ));

        // 2. Pooled 3D light blaster bolts (crisp orange-red) + heavy overcharged bolts (thick crimson)
        let light_geom = build_laser_bolt_geometry(1.65, 0.065);
        let light_mat = Material {
            blending: Blend::Additive,
            diffuse: Vec3::new(1.0, 0.34, 0.14),
            self_illum: Vec3::new(1.0, 0.38, 0.16),
            alpha: 0.94,
            two_sided: true,
            receive_sun_shadow: false,
            ..Material::default()
        };
        for i in 0..BOLT_POOL_LEN {
            let p = make_placed(
                ObjectKind::Placeable,
                format!("__pr_pspeeder_lbolt_{i}"),
                [0.0; 3],
                0.0,
                String::new(),
            );
            let inst = scene.add_synthetic_item(
                &format!("__pr_pspeeder_lbolt_{i}"),
                p,
                light_geom.clone(),
                light_mat.clone(),
                false,
                true,
                false,
            );
            scene.instances[inst].hidden = true;
            self.bolt_pool_insts.push(inst);
        }

        let heavy_geom = build_laser_bolt_geometry(2.55, 0.135);
        let heavy_mat = Material {
            blending: Blend::Additive,
            diffuse: Vec3::new(1.0, 0.14, 0.08),
            self_illum: Vec3::new(1.0, 0.22, 0.12),
            alpha: 0.98,
            two_sided: true,
            receive_sun_shadow: false,
            ..Material::default()
        };
        for i in 0..6 {
            let p = make_placed(
                ObjectKind::Placeable,
                format!("__pr_pspeeder_hbolt_{i}"),
                [0.0; 3],
                0.0,
                String::new(),
            );
            let inst = scene.add_synthetic_item(
                &format!("__pr_pspeeder_hbolt_{i}"),
                p,
                heavy_geom.clone(),
                heavy_mat.clone(),
                false,
                true,
                false,
            );
            scene.instances[inst].hidden = true;
            self.heavy_bolt_pool_insts.push(inst);
        }

        // 3. Muzzle charge / flash glow orbs at both cannons
        let glow_geom = build_laser_bolt_geometry(0.32, 0.16);
        let glow_mat = Material {
            blending: Blend::Additive,
            diffuse: Vec3::new(1.0, 0.45, 0.18),
            self_illum: Vec3::new(1.0, 0.42, 0.18),
            alpha: 0.90,
            two_sided: true,
            receive_sun_shadow: false,
            ..Material::default()
        };
        for i in 0..2 {
            let p = make_placed(
                ObjectKind::Placeable,
                format!("__pr_pspeeder_muzzle_{i}"),
                [0.0; 3],
                0.0,
                String::new(),
            );
            let inst = scene.add_synthetic_item(
                &format!("__pr_pspeeder_muzzle_{i}"),
                p,
                glow_geom.clone(),
                glow_mat.clone(),
                false,
                true,
                false,
            );
            scene.instances[inst].hidden = true;
            self.muzzle_glow_insts[i] = Some(inst);
        }

        // 4. Dedicated append-only `SceneEmitter` anchor & 6 managed emitters
        let anchor_placed = make_placed(
            ObjectKind::Placeable,
            "__pr_pspeeder_vfx_anchor".into(),
            [0.0; 3],
            0.0,
            String::new(),
        );
        let anchor_inst = scene.add_synthetic_item(
            "__pr_pspeeder_vfx_anchor",
            anchor_placed,
            Geometry::default(),
            Material::default(),
            false,
            true,
            false,
        );
        let soft_puff = Rc::new(build_soft_radial_texture("pr_pspeeder_puff", 64, 1.8));
        let crisp_drop = Rc::new(build_soft_radial_texture("pr_pspeeder_spray", 64, 2.5));
        let hot_spark = Rc::new(build_soft_radial_texture("pr_pspeeder_spark", 32, 3.0));

        self.emitters = SpeederEmitters {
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
                [0.60, 0.42, 0.0],
                [0.52, 1.35, 2.05],
                1.0,
            )),
            water_spray: Some(add_managed_emitter(
                scene,
                anchor_inst,
                crisp_drop,
                ParticleBlend::Normal,
                Render::Normal,
                [0.74, 0.88, 0.90],
                [0.44, 0.80, 0.86],
                [0.82, 0.88, 0.90],
                [0.72, 0.48, 0.0],
                [0.44, 1.12, 1.65],
                0.75,
            )),
            turf_dust: Some(add_managed_emitter(
                scene,
                anchor_inst,
                soft_puff.clone(),
                ParticleBlend::Normal,
                Render::Normal,
                [0.66, 0.60, 0.44],
                [0.58, 0.52, 0.38],
                [0.50, 0.45, 0.32],
                [0.54, 0.34, 0.0],
                [0.46, 1.15, 1.75],
                0.90,
            )),
            thruster: Some(add_managed_emitter(
                scene,
                anchor_inst,
                hot_spark.clone(),
                ParticleBlend::Lighten,
                Render::MotionBlur,
                [0.72, 0.96, 1.00],
                [0.24, 0.74, 0.98],
                [0.10, 0.32, 0.82],
                [0.82, 0.42, 0.0],
                [0.16, 0.12, 0.05],
                0.20,
            )),
            arc_sparks: Some(add_managed_emitter(
                scene,
                anchor_inst,
                hot_spark,
                ParticleBlend::Lighten,
                Render::MotionBlur,
                [0.85, 0.95, 1.00],
                [0.45, 0.78, 1.00],
                [0.95, 0.48, 0.14],
                [0.95, 0.68, 0.0],
                [0.11, 0.08, 0.04],
                0.40,
            )),
            vent_smoke: Some(add_managed_emitter(
                scene,
                anchor_inst,
                soft_puff,
                ParticleBlend::Normal,
                Render::Normal,
                [0.18, 0.17, 0.16],
                [0.13, 0.12, 0.12],
                [0.09, 0.09, 0.09],
                [0.56, 0.36, 0.0],
                [0.42, 1.25, 2.05],
                1.8,
            )),
        };

        // 5. Pooled dynamic lights for sparks, muzzle flashes & emergency eject burst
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
// 6. Pure Kinematics, Surface, Ballistics, Dialogue & Geometry Helpers
// ============================================================================

/// Builds the right-handed speeder orientation quaternion matching `pr_tel_surf_swoop.glb`
/// (`+Z` up, `-Y` forward, `+X` right).
pub fn speeder_orientation_quat(yaw_rad: f32, pitch_rad: f32, roll_rad: f32) -> Quat {
    let q_yaw = Quat::from_rotation_z(yaw_rad + FRAC_PI_2);
    let q_pitch = Quat::from_rotation_x(-pitch_rad);
    let q_roll = Quat::from_rotation_y(roll_rad);
    (q_yaw * q_pitch * q_roll).normalize()
}

/// Classifies ground surface material under the utility speeder into `WaterSpray`, `SandDust`,
/// or `TurfDust` (1:1 aligned with `telos_surface.rs` & `swoop_driveby.rs`).
pub fn classify_surface_kind(
    pos: Vec3,
    walkmesh_material: Option<u32>,
    water_level_z: f32,
) -> SpeederSurfaceKind {
    if let Some(mat) = walkmesh_material {
        match mat {
            6 | 11 | 12 | 13 => return SpeederSurfaceKind::WaterSpray,
            1 => {
                if pos.z < 100.0 || pos.y > 280.0 {
                    return SpeederSurfaceKind::SandDust;
                }
                return SpeederSurfaceKind::TurfDust;
            }
            _ => {
                if pos.x >= 300.0
                    && pos.x <= 426.0
                    && pos.y >= 294.0
                    && pos.y <= 325.0
                    && (pos.z - water_level_z).abs() <= 0.45
                {
                    return SpeederSurfaceKind::WaterSpray;
                }
                return SpeederSurfaceKind::TurfDust;
            }
        }
    }
    // Geometric fallback when running without walkmesh
    if pos.x >= 315.0 && pos.x <= 425.0 && pos.y >= 295.0 && pos.y <= 325.0 {
        SpeederSurfaceKind::WaterSpray
    } else if pos.x >= 310.0 && pos.x <= 430.0 && pos.y >= 265.0 && pos.z < 100.0 {
        SpeederSurfaceKind::SandDust
    } else {
        SpeederSurfaceKind::TurfDust
    }
}

/// Computes an intuitive parabolic grenade throw velocity `(initial_vel, flight_time_s)` from
/// the saddle toward `target_pos`, factoring in a smooth fraction of speeder momentum.
pub fn compute_saddle_grenade_arc(
    origin: Vec3,
    target_pos: Vec3,
    speeder_vel: Vec3,
) -> (Vec3, f32) {
    let delta = target_pos - origin;
    let horiz_dist = delta.truncate().length().clamp(GRENADE_MIN_RANGE_M, GRENADE_MAX_RANGE_M);
    let flight_time_s = (0.48 + horiz_dist / 22.0).clamp(0.55, 1.45);
    let vx = delta.x / flight_time_s + speeder_vel.x * 0.15;
    let vy = delta.y / flight_time_s + speeder_vel.y * 0.15;
    let vz = (delta.z + 0.5 * GRENADE_GRAVITY_MPS2 * flight_time_s * flight_time_s) / flight_time_s;
    (Vec3::new(vx, vy, vz), flight_time_s)
}

fn sample_ground_surface(
    x: f32,
    y: f32,
    z_hint: f32,
    water_level_z: f32,
    walkmesh: Option<&tsl_walkmesh::Area>,
) -> (f32, Option<u32>) {
    if let Some(wm) = walkmesh {
        let z = tsl_walkmesh::compute_height(wm, [x, y, z_hint], false, None)
            .ok()
            .filter(|(h, found)| found.room.is_some() && h.is_finite() && *h > -8.5)
            .map(|(h, _)| h)
            .unwrap_or(z_hint);
        let mat = tsl_walkmesh::material_under(wm, [x, y, z]).ok();
        let eff_z = if matches!(mat, Some(6 | 11 | 12 | 13)) {
            z.max(water_level_z)
        } else {
            z
        };
        return (eff_z, mat);
    }
    let in_bay = (300.0..=426.0).contains(&x) && (293.5..=326.0).contains(&y) && z_hint < 98.0;
    let surf_z = if in_bay { z_hint.max(water_level_z) } else { z_hint };
    (surf_z, None)
}

fn find_nearest_valid_walkmesh_point(
    desired: Vec3,
    walkmesh: Option<&tsl_walkmesh::Area>,
    fallback: Vec3,
    enforce_231_ocean: bool,
) -> Vec3 {
    let Some(wm) = walkmesh else {
        return desired;
    };
    let is_ok = |p: Vec3| -> bool {
        if enforce_231_ocean && p.y >= TEL231_DEEP_OCEAN_MIN_Y {
            return false;
        }
        tsl_walkmesh::position_walkable(wm, p.to_array(), |m| Some(wm.materials.walk(m)))
            .unwrap_or(false)
    };
    if is_ok(desired) {
        let (z, _) = sample_ground_surface(desired.x, desired.y, desired.z, CANONICAL_WATER_LEVEL_Z, Some(wm));
        return Vec3::new(desired.x, desired.y, z);
    }
    for ring in 1..=8 {
        let r = (ring as f32) * 0.9;
        for step in 0..12 {
            let a = (step as f32) * (TAU / 12.0);
            let cand = Vec3::new(desired.x + a.cos() * r, desired.y + a.sin() * r, desired.z);
            if is_ok(cand) {
                let (z, _) = sample_ground_surface(cand.x, cand.y, cand.z, CANONICAL_WATER_LEVEL_Z, Some(wm));
                return Vec3::new(cand.x, cand.y, z);
            }
        }
    }
    fallback
}

fn clamp_gimbal_dir(forward: Vec3, desired: Vec3, max_angle_rad: f32) -> Vec3 {
    let fwd = forward.normalize_or(Vec3::X);
    let des = desired.normalize_or(fwd);
    let cos_a = fwd.dot(des).clamp(-1.0, 1.0);
    let angle = cos_a.acos();
    if angle <= max_angle_rad || angle < 1e-4 {
        return des;
    }
    let axis = fwd.cross(des).normalize_or(Vec3::Z);
    (Quat::from_axis_angle(axis, max_angle_rad) * fwd).normalize_or(fwd)
}

fn closest_point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let ab = b - a;
    let denom = ab.length_squared();
    if denom <= 1e-6 {
        return a;
    }
    let t = ((p - a).dot(ab) / denom).clamp(0.0, 1.0);
    a + ab * t
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn wrap_angle(mut a: f32) -> f32 {
    while a > PI {
        a -= TAU;
    }
    while a < -PI {
        a += TAU;
    }
    a
}

fn play_sfx_2d(sound: &str, volume: u8) {
    sound_calls::push(Call::OneShot2d {
        sound: sound.to_string(),
        group: SPEEDER_SFX_GROUP,
        volume,
    });
}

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

fn build_laser_bolt_geometry(length: f32, half_width: f32) -> Geometry {
    let hl = length * 0.5;
    let hw = half_width;
    let positions = vec![
        [-hw, -hl, 0.0],
        [hw, -hl, 0.0],
        [hw, hl, 0.0],
        [-hw, hl, 0.0],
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
        update: Update::Explosion,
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

// --- Native KOTOR II `Dlg` Builders (`tsl_dialogue::model`) -------------------------------------

fn res(name: &str) -> Res {
    res_from_text(name.as_bytes())
}

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn dlg_link(index: u32) -> Link {
    dlg_link_active(index, "")
}

fn dlg_link_active(index: u32, active_script: &str) -> Link {
    Link {
        active: res(active_script),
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

fn dlg_node_script(speaker: &str, text: &str, script_name: &str, links: Vec<Link>) -> DlgNode {
    let link_count = links.len() as u32;
    DlgNode {
        speaker: speaker.as_bytes().to_vec(),
        text: loc_text(text),
        script: res(script_name),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: u32::MAX,
        delay_source: u32::MAX,
        no_vo: 1,
        sound: [0; 16],
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: 0,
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
            video_effect: -1,
        },
        links,
        link_count,
        source: 0,
    }
}

fn finish_dlg(entries: Vec<DlgNode>, replies: Vec<DlgNode>, starting: Vec<Link>) -> Dlg {
    let entry_count = entries.len() as u32;
    let reply_count = replies.len() as u32;
    let starting_count = starting.len() as u32;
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
        entry_count,
        entries,
        entries_allocated: true,
        replies,
        reply_count,
        replies_allocated: true,
        starting,
        starting_count,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: angle_cycle(&res(DLG_BAODUR_SPEEDER)),
        second_cycle: angle_cycle(&res(DLG_BAODUR_SPEEDER)),
    }
}

// ============================================================================
// 7. Unit Tests (State Machine, Bao-Dur Influence, Kinematics, Combat, Wakes,
//    Indoor Auto-Dismount, Pure ASCII Prose & Live Retail `chitin.key` WAVs)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::save::PartyTable;
    use tsl_formats::save::party::Availability;
    use tsl_nwscript::nss::Definitions;
    use tsl_sim::area::{Area as SimArea, Creature as SimCreature, Thing};
    use tsl_sim::server::Server;
    use tsl_world::Creature as WorldCreature;

    fn test_scene() -> (Scene, usize) {
        let mut scene = Scene::blank();
        let exile_placed = make_placed(
            ObjectKind::Creature,
            "p_exile".into(),
            CAMP1_BROKEN_SPEEDER_POS_231TEL,
            0.0,
            "p_exile".into(),
        );
        let exile_inst = scene.add_synthetic_item(
            "p_exile",
            exile_placed,
            Geometry::default(),
            Material::default(),
            false,
            true,
            true,
        );
        (scene, exile_inst)
    }

    fn test_runner_with_exile_and_baodur(
        exile_repair_rank: i8,
        exile_int: u8,
        baodur_in_party: bool,
        baodur_recruited: bool,
    ) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = "231tel".into();
        server.module.entry_area = "231tel".into();
        let area_id = server.ids.allocate(false);
        let mut area = SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );

        let exile_id = ObjectId(100);
        let mut exile = WorldCreature::new(exile_id);
        exile.object.tag = b"exile".to_vec();
        exile.object.current_hp = 110;
        exile.object.max_hp = 110;
        exile.current_hit_points_read = 110;
        exile.player_created = 1;
        exile.party_member = 1;
        exile.commandable = 1;
        exile.stats.is_pc = 1;
        exile.stats.abilities = [12, 14, exile_int, 14, 12, 12];
        exile.stats.rules.skill_ranks = vec![0; usize::from(SKILL_REPAIR) + 3];
        exile.stats.rules.skill_ranks[usize::from(SKILL_REPAIR)] = exile_repair_rank;
        area.objects.insert(
            exile_id,
            Thing::Creature(Box::new(SimCreature {
                data: exile,
                pathfind: tsl_walkmesh::Walker::new(exile_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(exile_id);
        server.party.creatures.push(exile_id.0);
        server.party.controlled = Some(exile_id.0);

        if baodur_in_party {
            let bao_id = ObjectId(101);
            let mut bao = WorldCreature::new(bao_id);
            bao.object.tag = b"baodur".to_vec();
            bao.object.current_hp = 85;
            bao.object.max_hp = 85;
            bao.current_hit_points_read = 85;
            bao.party_member = 1;
            bao.commandable = 1;
            bao.stats.abilities = [14, 12, 16, 12, 14, 10];
            bao.stats.rules.skill_ranks = vec![0; usize::from(SKILL_REPAIR) + 3];
            bao.stats.rules.skill_ranks[usize::from(SKILL_REPAIR)] = 10;
            area.objects.insert(
                bao_id,
                Thing::Creature(Box::new(SimCreature {
                    data: bao,
                    pathfind: tsl_walkmesh::Walker::new(bao_id.0, 0.4, 0.5, 1.8),
                })),
            );
            area.add_to_list(bao_id);
            server.party.creatures.push(bao_id.0);
        }

        let mut npcs = vec![
            Availability {
                available: false,
                selectable: false,
            };
            12
        ];
        if baodur_recruited || baodur_in_party {
            npcs[NPC_BAODUR as usize] = Availability {
                available: true,
                selectable: true,
            };
        }

        server.party.table = Some(PartyTable {
            pc_name: "Exile".into(),
            credits: 500,
            components: 25,
            chemicals: 10,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs,
            puppets_available: Vec::new(),
            influence: vec![50i64; 12],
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
        Runner::new(server, Definitions::parse("").unwrap())
    }

    fn res_str(r: &Res) -> String {
        let len = r.iter().position(|&b| b == 0).unwrap_or(r.len());
        String::from_utf8_lossy(&r[..len]).to_ascii_lowercase()
    }

    fn eval_dlg_start_entry(dlg: &Dlg, runner: &mut Runner) -> usize {
        for link in &dlg.starting {
            let cond = res_str(&link.active);
            if cond.is_empty() || run_speeder_dialogue_script(runner, &cond) {
                let entry_idx = link.index as usize;
                let entry_script = res_str(&dlg.entries[entry_idx].script);
                if !entry_script.is_empty() {
                    assert!(run_speeder_dialogue_script(runner, &entry_script));
                }
                return entry_idx;
            }
        }
        panic!("no active starting entry in pr_baodur_spdr");
    }

    fn active_reply_indices(dlg: &Dlg, entry_idx: usize, runner: &mut Runner) -> Vec<usize> {
        let mut out = Vec::new();
        for link in &dlg.entries[entry_idx].links {
            let cond = res_str(&link.active);
            if cond.is_empty() || run_speeder_dialogue_script(runner, &cond) {
                out.push(link.index as usize);
            }
        }
        out
    }

    fn choose_dlg_reply(dlg: &Dlg, reply_idx: usize, runner: &mut Runner) -> Option<usize> {
        let r_script = res_str(&dlg.replies[reply_idx].script);
        if !r_script.is_empty() {
            assert!(run_speeder_dialogue_script(runner, &r_script));
        }
        for link in &dlg.replies[reply_idx].links {
            let cond = res_str(&link.active);
            if cond.is_empty() || run_speeder_dialogue_script(runner, &cond) {
                let next_entry = link.index as usize;
                let e_script = res_str(&dlg.entries[next_entry].script);
                if !e_script.is_empty() {
                    assert!(run_speeder_dialogue_script(runner, &e_script));
                }
                return Some(next_entry);
            }
        }
        None
    }

    #[test]
    fn escape_and_leave_replies_grant_zero_repair_and_zero_baodur_influence() {
        // High-Repair Exile + Bao-Dur in active party: worst-case exploit scenario!
        let mut runner = test_runner_with_exile_and_baodur(8, 14, true, true);
        let (mut scene, _exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", Some(&runner), &mut scene, None);

        let dctx = SpeederDialogueContext::from_runner(&runner);
        let dlg = build_baodur_speeder_dlg(&dctx);
        assert!(res_str(&dlg.end_abort).is_empty(), "Escape abort must run no mutating script");
        assert!(res_str(&dlg.end_conversation).is_empty(), "Dialog close must run no mutating script");

        // 1. Open dialogue -> immediately press Escape (no reply clicked) -> sync_from_runner
        let entry0 = eval_dlg_start_entry(&dlg, &mut runner);
        assert_eq!(entry0, 0, "Broken speeder opens on InspectChassis");
        speeder.sync_from_runner(&runner);
        assert_eq!(get_speeder_global(&runner, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_BROKEN);
        assert_eq!(
            get_speeder_global(&runner, GLOBAL_TELOS_SPEEDER_FLAGS) & SPEEDER_FLAG_BAODUR_INFLUENCE,
            0
        );
        assert_eq!(runner.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize], 50);
        assert!(runner.server.summary_events.is_empty(), "Escape must emit 0 XP/Influence events");
        assert_eq!(speeder.condition(), SpeederCondition::Broken);

        // 2. Open dialogue -> click "Leave the wreck for now." (reply 3) -> zero state change!
        let replies0 = active_reply_indices(&dlg, entry0, &mut runner);
        assert!(replies0.contains(&3));
        assert!(res_str(&dlg.replies[3].script).is_empty());
        assert_eq!(choose_dlg_reply(&dlg, 3, &mut runner), None);
        speeder.sync_from_runner(&runner);
        assert_eq!(get_speeder_global(&runner, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_BROKEN);
        assert_eq!(runner.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize], 50);
        assert_eq!(speeder.condition(), SpeederCondition::Broken);

        // 3. Open -> ask Bao-Dur (reply 1 -> Entry 2) -> click "Hold off on repairs for now." (reply 11)
        let entry2 = choose_dlg_reply(&dlg, 1, &mut runner).expect("BaoDurOffer");
        assert_eq!(entry2, 2);
        let replies2 = active_reply_indices(&dlg, entry2, &mut runner);
        assert!(replies2.contains(&8), "High-Repair collab reply offered");
        assert!(replies2.contains(&9), "Standard Bao-Dur repair reply offered");
        assert!(replies2.contains(&11), "Hold off exit reply offered");
        assert!(res_str(&dlg.replies[11].script).is_empty());
        assert_eq!(choose_dlg_reply(&dlg, 11, &mut runner), None);
        speeder.sync_from_runner(&runner);
        assert_eq!(get_speeder_global(&runner, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_BROKEN);
        assert_eq!(runner.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize], 50);
        assert!(runner.server.summary_events.is_empty());
        assert_eq!(speeder.condition(), SpeederCondition::Broken);

        // 4. Standard Bao-Dur repair (reply 9 -> pr_spdr_rep) repairs speeder with 0 Bao-Dur Influence!
        let mut runner_std = test_runner_with_exile_and_baodur(8, 14, true, true);
        let mut sp_std = PartySpeederState::new();
        sp_std.init_for_module("231tel", Some(&runner_std), &mut scene, None);
        let entry6 = choose_dlg_reply(&dlg, 9, &mut runner_std).expect("RepairComplete");
        assert_eq!(entry6, 6);
        sp_std.sync_from_runner(&runner_std);
        assert_eq!(get_speeder_global(&runner_std, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_REPAIRED);
        assert_eq!(
            runner_std.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize],
            50,
            "Standard Bao-Dur repair must NOT grant the High-Repair Influence bonus"
        );
        assert_eq!(sp_std.condition(), SpeederCondition::Operational);
        assert_eq!(sp_std.hull_hp(), (SPEEDER_BASE_MAX_HULL_HP, SPEEDER_BASE_MAX_HULL_HP));

        // 5. Low-Repair Exile cannot spoof pr_spdr_col even if script is called directly!
        let mut runner_low = test_runner_with_exile_and_baodur(2, 10, true, true);
        assert!(run_speeder_dialogue_script(&mut runner_low, SCRIPT_SPEEDER_REPAIR_COLLAB));
        assert_eq!(get_speeder_global(&runner_low, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_BROKEN);
        assert_eq!(runner_low.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize], 50);
        assert!(!run_speeder_dialogue_script(&mut runner_low, "unrelated_script"));
    }

    #[test]
    fn broken_scavenge_baodur_high_repair_influence_and_persistence() {
        // High-Repair Exile (rank 8 + INT 14 mod +2 = 10 effective Repair) + Bao-Dur in party
        let mut runner = test_runner_with_exile_and_baodur(8, 14, true, true);
        let (mut scene, exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", Some(&runner), &mut scene, None);

        assert!(speeder.is_enabled());
        assert_eq!(speeder.condition(), SpeederCondition::Broken);
        assert!((speeder.roll_rad() - BROKEN_TILT_ROLL_RAD).abs() < 1e-4);

        // Broken bike emits smoke & electrical arc sparks over time, zero hover
        let ctx_idle = SpeederUpdateContext {
            module_name: "231tel",
            listener_pos: Vec3::from(CAMP1_BROKEN_SPEEDER_POS_231TEL) + Vec3::new(2.0, 0.0, 1.0),
            exile_pos: Vec3::from(CAMP1_BROKEN_SPEEDER_POS_231TEL) + Vec3::new(2.0, 0.0, 0.0),
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            ..SpeederUpdateContext::default()
        };
        let mut max_sparks = 0usize;
        let mut max_smoke = 0usize;
        for _ in 0..40 {
            speeder.update(0.05, &ctx_idle, &mut scene, None);
            let (_, _, _, _, sparks, smoke) = speeder.particle_counts();
            max_sparks = max_sparks.max(sparks);
            max_smoke = max_smoke.max(smoke);
        }
        assert!(max_smoke > 0, "broken speeder must emit rising dark vent smoke");
        assert!(max_sparks > 0, "broken speeder must emit intermittent electrical arc sparks");
        assert!(!speeder.try_mount(100, Some(exile_inst), ctx_idle.exile_pos, &mut scene));

        // Scavenge intact repulsor regulator from a destroyed enemy mercenary swoop wreck!
        let wreck_pos = Vec3::new(374.0, 248.0, 93.4);
        speeder.register_enemy_wreck(7, wreck_pos);
        assert_eq!(
            speeder.try_salvage_wreck(wreck_pos + Vec3::new(1.5, 0.0, 0.0), Some(&mut runner)),
            Some(7)
        );
        assert_eq!(speeder.condition(), SpeederCondition::Scavenged);
        assert_eq!(get_speeder_global(&runner, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_SCAVENGED);

        // Open native pr_baodur_spdr Dlg and select the actual [Repair 10] collab reply (reply 8 -> pr_spdr_col)
        let dlg_ctx = SpeederDialogueContext::from_runner(&runner);
        assert!(dlg_ctx.can_baodur_collab_influence());
        let dlg = build_baodur_speeder_dlg(&dlg_ctx);
        let start_entry = eval_dlg_start_entry(&dlg, &mut runner);
        assert_eq!(start_entry, 2, "Scavenged + Bao-Dur opens directly on BaoDurOffer");
        let active = active_reply_indices(&dlg, start_entry, &mut runner);
        assert!(active.contains(&8), "[Repair 10] collab reply must be active");
        assert_eq!(res_str(&dlg.replies[8].script), SCRIPT_SPEEDER_REPAIR_COLLAB);
        let praise_entry = choose_dlg_reply(&dlg, 8, &mut runner).expect("BaoDurCollabPraise");
        assert_eq!(praise_entry, 3);
        speeder.sync_from_runner(&runner);

        // Verify Bao-Dur influence gain + persistent globals + tuned shield/hull upgrade
        assert_eq!(get_speeder_global(&runner, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_REPAIRED);
        assert_eq!(
            runner.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize],
            50 + i64::from(BAODUR_REPAIR_INFLUENCE_GAIN)
        );
        assert_eq!(
            runner
                .server
                .summary_events
                .iter()
                .filter(|&&(k, n)| k == SUMMARY_EVENT_INFLUENCE_GAINED && n == NPC_BAODUR)
                .count(),
            1,
            "High-Repair rebuild with Bao-Dur must queue Influence Gained: Bao-Dur exactly once"
        );
        assert_eq!(speeder.condition(), SpeederCondition::Operational);
        assert_eq!(speeder.hull_hp(), (SPEEDER_TUNED_MAX_HULL_HP, SPEEDER_TUNED_MAX_HULL_HP));
        assert_eq!(speeder.shield_hp(), (SPEEDER_TUNED_MAX_SHIELD_HP, SPEEDER_TUNED_MAX_SHIELD_HP));

        // Re-running pr_spdr_col is strictly idempotent (zero duplicate Influence or XP!)
        let xp_before = runner.creature_of(100).unwrap().data.stats.experience;
        assert!(run_speeder_dialogue_script(&mut runner, SCRIPT_SPEEDER_REPAIR_COLLAB));
        assert_eq!(
            runner.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize],
            50 + i64::from(BAODUR_REPAIR_INFLUENCE_GAIN)
        );
        assert_eq!(runner.creature_of(100).unwrap().data.stats.experience, xp_before);

        // Verify save/load persistence when reloading onto `233tel`
        let mut reloaded = PartySpeederState::new();
        reloaded.init_for_module("233tel", Some(&runner), &mut scene, None);
        assert!(reloaded.is_enabled());
        assert_eq!(reloaded.condition(), SpeederCondition::Operational);
        assert_eq!(reloaded.hull_hp().1, SPEEDER_TUNED_MAX_HULL_HP);
    }

    #[test]
    fn solo_high_repair_and_comlink_fallback_paths_work_without_baodur_in_party() {
        // Case A: Broken bike -> [Repair 6] scavenge (reply 0 -> pr_spdr_scav) -> Comlink assist (reply 5 -> pr_spdr_com)
        let mut runner_com = test_runner_with_exile_and_baodur(6, 10, false, true);
        let (mut scene, _exile_inst) = test_scene();
        let mut sp_com = PartySpeederState::new();
        sp_com.init_for_module("231tel", Some(&runner_com), &mut scene, None);

        let ctx_com = SpeederDialogueContext::from_runner(&runner_com);
        assert!(!ctx_com.baodur_in_party && ctx_com.baodur_on_comlink);
        let dlg_com = build_baodur_speeder_dlg(&ctx_com);
        let e0 = eval_dlg_start_entry(&dlg_com, &mut runner_com);
        assert_eq!(e0, 0);
        let active0 = active_reply_indices(&dlg_com, e0, &mut runner_com);
        assert!(active0.contains(&0), "[Repair 6] scavenge reply must be active");
        assert_eq!(res_str(&dlg_com.replies[0].script), SCRIPT_SPEEDER_SCAVENGE);
        let e1 = choose_dlg_reply(&dlg_com, 0, &mut runner_com).expect("ScavengedDiagnosis");
        assert_eq!(e1, 1);
        assert_eq!(get_speeder_global(&runner_com, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_SCAVENGED);

        let active1 = active_reply_indices(&dlg_com, e1, &mut runner_com);
        assert!(active1.contains(&5), "Comlink walkthrough reply must be active");
        assert_eq!(res_str(&dlg_com.replies[5].script), SCRIPT_SPEEDER_REPAIR_COMLINK);
        let e4 = choose_dlg_reply(&dlg_com, 5, &mut runner_com).expect("ComlinkWalkthrough");
        assert_eq!(e4, 4);
        sp_com.sync_from_runner(&runner_com);
        assert_eq!(get_speeder_global(&runner_com, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_REPAIRED);
        assert_eq!(sp_com.condition(), SpeederCondition::Operational);
        assert_eq!(runner_com.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize], 50);

        // Case B: No Bao-Dur at all, Exile Repair 12 -> solo jury-rig (reply 6 -> pr_spdr_solo) works!
        let mut runner_solo = test_runner_with_exile_and_baodur(10, 14, false, false);
        let mut sp_solo = PartySpeederState::new();
        sp_solo.init_for_module("231tel", Some(&runner_solo), &mut scene, None);
        set_speeder_global(&mut runner_solo, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_SCAVENGED);
        set_speeder_global(&mut runner_solo, GLOBAL_TELOS_SPEEDER_FLAGS, SPEEDER_FLAG_SCAVENGED_BROKEN);

        let ctx_solo = SpeederDialogueContext::from_runner(&runner_solo);
        assert!(ctx_solo.can_solo_juryrig());
        let dlg_solo = build_baodur_speeder_dlg(&ctx_solo);
        let e_scav = eval_dlg_start_entry(&dlg_solo, &mut runner_solo);
        assert_eq!(e_scav, 1);
        let active_solo = active_reply_indices(&dlg_solo, e_scav, &mut runner_solo);
        assert!(active_solo.contains(&6), "Solo Repair 12 reply must be active");
        assert_eq!(res_str(&dlg_solo.replies[6].script), SCRIPT_SPEEDER_REPAIR_SOLO);
        let e5 = choose_dlg_reply(&dlg_solo, 6, &mut runner_solo).expect("SoloJuryRigDone");
        assert_eq!(e5, 5);
        sp_solo.sync_from_runner(&runner_solo);
        assert_eq!(get_speeder_global(&runner_solo, GLOBAL_TELOS_SPEEDER_STATE), SPEEDER_GLOBAL_REPAIRED);
        assert_eq!(sp_solo.condition(), SpeederCondition::Operational);
    }

    #[test]
    fn source_file_is_strictly_pure_ascii_and_all_scripts_valid_resrefs() {
        let src = include_str!("player_speeder.rs");
        assert!(src.is_ascii(), "player_speeder.rs must contain 0 non-ASCII bytes");
        for s in [
            DLG_BAODUR_SPEEDER,
            SCRIPT_SPEEDER_INSPECT,
            SCRIPT_SPEEDER_SCAVENGE,
            SCRIPT_SPEEDER_REPAIR_STD,
            SCRIPT_SPEEDER_REPAIR_COLLAB,
            SCRIPT_SPEEDER_REPAIR_COMLINK,
            SCRIPT_SPEEDER_REPAIR_SOLO,
            COND_SPEEDER_STATE_BROKEN,
            COND_SPEEDER_STATE_SCAV,
            COND_SPEEDER_STATE_SCAV_BAO,
            COND_SPEEDER_CAN_SCAV,
            COND_SPEEDER_BAODUR_IN_PARTY,
            COND_SPEEDER_NOT_BAODUR,
            COND_SPEEDER_HAS_COMLINK,
            COND_SPEEDER_COMLINK_READY,
            COND_SPEEDER_CAN_REPAIR_BAO,
            COND_SPEEDER_CAN_COLLAB_R10,
            COND_SPEEDER_NEED_PARTS,
            COND_SPEEDER_CAN_SOLO,
        ] {
            assert!(s.len() <= 16, "ResRef `{s}` exceeds 16 bytes");
            assert!(
                s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "ResRef `{s}` must be strictly lowercase ASCII/digits/underscore"
            );
        }
    }

    #[test]
    fn controlled_utility_speed_limits_banking_roll_and_hover_height() {
        let (mut scene, exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", None, &mut scene, None);
        speeder.complete_field_repair(false);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));

        // 1. Full cruise throttle + steering -> speed caps at ~11.5 m/s (NOT 40 m/s racer!), banks cleanly <= 28 deg
        for _ in 0..80 {
            let ctx = SpeederUpdateContext {
                module_name: "231tel",
                exile_sim_id: 100,
                exile_scene_inst: Some(exile_inst),
                drive: SpeederDriveInput {
                    throttle: 1.0,
                    steer: 1.0,
                    boost: false,
                    ..SpeederDriveInput::default()
                },
                ..SpeederUpdateContext::default()
            };
            speeder.update(0.05, &ctx, &mut scene, None);
        }
        assert!(
            speeder.speed_mps() >= 10.5 && speeder.speed_mps() <= SPEEDER_MAX_CRUISE_SPEED_MPS + 0.05,
            "cruise speed must settle near 11.5 m/s, got {}",
            speeder.speed_mps()
        );
        assert!(
            speeder.roll_rad().abs() > 0.25 && speeder.roll_rad().abs() <= SPEEDER_MAX_BANK_ROLL_RAD + 1e-3,
            "turning speeder must exhibit swoop-style banking roll <= 28 deg, got {} deg",
            speeder.roll_rad().to_degrees()
        );

        // 2. Boost throttle -> caps cleanly at ~15.5 m/s
        for _ in 0..60 {
            let ctx = SpeederUpdateContext {
                module_name: "231tel",
                exile_sim_id: 100,
                exile_scene_inst: Some(exile_inst),
                drive: SpeederDriveInput {
                    throttle: 1.0,
                    steer: 0.0,
                    boost: true,
                    ..SpeederDriveInput::default()
                },
                ..SpeederUpdateContext::default()
            };
            speeder.update(0.05, &ctx, &mut scene, None);
        }
        assert!(
            speeder.speed_mps() >= 14.8 && speeder.speed_mps() <= SPEEDER_MAX_BOOST_SPEED_MPS + 0.05,
            "boost speed must stay controlled near 15.5 m/s, got {}",
            speeder.speed_mps()
        );
        let hover_alt = speeder.position().z - speeder.last_surface_z;
        assert!(
            (hover_alt - SPEEDER_HOVER_HEIGHT_M).abs() <= 0.12,
            "utility speeder must hover near 0.85 m, got {hover_alt}"
        );
        assert!(speeder.mounted_rider_pose().is_some());
    }

    #[test]
    fn extra_collider_clamping_and_232tel_indoor_auto_dismount() {
        let (mut scene, exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", None, &mut scene, None);
        speeder.complete_field_repair(false);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));

        // 1. Place an `extra_colliders` wall dead ahead along -X (bearing = -PI)
        let start = speeder.position();
        let wall = ([start.x - 4.0, start.y - 6.0, start.z - 2.0], [start.x - 2.0, start.y + 6.0, start.z + 4.0], 0.2);
        for _ in 0..40 {
            let ctx = SpeederUpdateContext {
                module_name: "231tel",
                exile_sim_id: 100,
                exile_scene_inst: Some(exile_inst),
                drive: SpeederDriveInput {
                    throttle: 1.0,
                    ..SpeederDriveInput::default()
                },
                extra_colliders: &[wall],
                ..SpeederUpdateContext::default()
            };
            speeder.update(0.05, &ctx, &mut scene, None);
        }
        assert!(
            speeder.position().x >= wall.1[0] + SPEEDER_COLLISION_RADIUS_M - 0.1,
            "speeder must clamp cleanly against extra_colliders wall (x={}, wall_max={})",
            speeder.position().x,
            wall.1[0]
        );

        // 2. Riding near `233tel` `to_232TEL` Military Base entrance automatically dismounts & parks!
        let mut runner = test_runner_with_exile_and_baodur(8, 14, true, true);
        set_speeder_global(&mut runner, GLOBAL_TELOS_SPEEDER_STATE, SPEEDER_GLOBAL_REPAIRED);
        speeder.init_for_module("233tel", Some(&runner), &mut scene, None);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));

        // Place speeder approaching `to_232TEL` (`[523.84, 205.20, 107.11]`)
        speeder.pos = Vec3::new(519.0, 205.0, 107.9);
        speeder.yaw = 0.0;
        let ctx_door = SpeederUpdateContext {
            module_name: "233tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            drive: SpeederDriveInput {
                throttle: 1.0,
                ..SpeederDriveInput::default()
            },
            ..SpeederUpdateContext::default()
        };
        speeder.update(0.05, &ctx_door, &mut scene, None);
        assert!(!speeder.is_mounted(), "approaching to_232TEL must auto-dismount Exile");
        assert!(
            speeder
                .drain_events()
                .iter()
                .any(|e| matches!(e, SpeederEvent::AutoDismountedForIndoor { .. })),
            "must emit AutoDismountedForIndoor event"
        );
    }

    #[test]
    fn light_vs_heavy_blasters_force_powers_grenades_and_safe_emergency_eject() {
        let (mut scene, exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", None, &mut scene, None);
        speeder.complete_field_repair(false);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));

        // Target mercenary directly ahead along speeder's facing (`yaw = -PI` -> `-X`)
        let merc_pos = speeder.position() + Vec3::new(-14.0, 0.0, -0.8);
        let hostile = SpeederHostileSnap {
            sim_id: 9001,
            position: merc_pos,
            radius_m: 0.75,
            height_m: 1.8,
            alive: true,
            is_droid_or_turret: false,
            is_mounted_swoop: false,
        };

        // 1. Light Attack (`LMB`) -> rapid twin light bolts (`0.24 s` CD), hits hostile cleanly
        let ctx_light = SpeederUpdateContext {
            module_name: "231tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            drive: SpeederDriveInput {
                locked_target_sim_id: Some(9001),
                ..SpeederDriveInput::default()
            },
            combat: SpeederCombatInput {
                light_attack: true,
                ..SpeederCombatInput::default()
            },
            hostiles: &[hostile.clone()],
            ..SpeederUpdateContext::default()
        };
        speeder.update(0.02, &ctx_light, &mut scene, None);
        assert_eq!(speeder.active_bolt_count(), 2, "Light attack fires twin bolts");
        // Immediate second press is blocked by 0.24 s cooldown
        speeder.update(0.05, &ctx_light, &mut scene, None);
        assert_eq!(speeder.active_bolt_count(), 2, "Light cooldown prevents double-firing at 0.05 s");

        // Advance bolts to impact
        let ctx_coast = SpeederUpdateContext {
            module_name: "231tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            hostiles: &[hostile.clone()],
            ..SpeederUpdateContext::default()
        };
        let mut light_hits = 0usize;
        let mut light_dmg = 0i32;
        for _ in 0..20 {
            speeder.update(0.04, &ctx_coast, &mut scene, None);
            for ev in speeder.drain_sim_events() {
                if let SpeederSimEvent::DamageHostile {
                    target_sim_id,
                    damage,
                    kind: SpeederShotKind::LightTwinBlaster,
                    ..
                } = ev
                {
                    assert_eq!(target_sim_id, 9001);
                    light_hits += 1;
                    light_dmg += damage;
                }
            }
        }
        assert!(light_hits >= 1 && light_dmg >= LIGHT_BLASTER_DAMAGE);

        // 2. Heavy Attack (`RMB`) -> 0.22 s charge flash -> thick crimson twin cannon bolts w/ stagger & knockback
        let ctx_heavy = SpeederUpdateContext {
            module_name: "231tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            drive: SpeederDriveInput {
                locked_target_sim_id: Some(9001),
                ..SpeederDriveInput::default()
            },
            combat: SpeederCombatInput {
                heavy_attack: true,
                ..SpeederCombatInput::default()
            },
            hostiles: &[hostile.clone()],
            ..SpeederUpdateContext::default()
        };
        speeder.update(0.02, &ctx_heavy, &mut scene, None);
        assert_eq!(speeder.active_bolt_count(), 0, "Heavy shot charges for 0.22 s before firing");
        assert!(speeder.hud_snapshot().heavy_charging_frac > 0.0);

        let mut heavy_dmg = 0i32;
        let mut heavy_stagger = 0.0f32;
        for _ in 0..25 {
            speeder.update(0.04, &ctx_coast, &mut scene, None);
            for ev in speeder.drain_sim_events() {
                if let SpeederSimEvent::DamageHostile {
                    damage,
                    kind: SpeederShotKind::HeavyOverchargedCannon,
                    stagger_s,
                    ..
                } = ev
                {
                    heavy_dmg += damage;
                    heavy_stagger = heavy_stagger.max(stagger_s);
                }
            }
        }
        assert!(heavy_dmg >= HEAVY_BLASTER_DAMAGE, "Heavy cannon damage must exceed light shot");
        assert!(heavy_stagger >= HEAVY_BLASTER_STAGGER_S);

        // 3. Force Power + Grenade pass-through directly from the saddle (stays mounted!)
        let ctx_abilities = SpeederUpdateContext {
            module_name: "231tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            drive: SpeederDriveInput {
                locked_target_sim_id: Some(9001),
                ..SpeederDriveInput::default()
            },
            combat: SpeederCombatInput {
                force_power_slot: Some(1),
                throw_grenade: true,
                grenade_resref: Some("g_w_iongren01".into()),
                ..SpeederCombatInput::default()
            },
            hostiles: &[hostile],
            ..SpeederUpdateContext::default()
        };
        speeder.update(0.04, &ctx_abilities, &mut scene, None);
        assert!(speeder.is_mounted(), "Casting Force Powers and throwing grenades must NOT force dismount");
        let actions = speeder.drain_combat_actions();
        assert!(actions.iter().any(|a| matches!(
            a,
            SpeederCombatAction::CastForcePowerFromSpeeder {
                power_slot: 1,
                target_sim_id: Some(9001),
                ..
            }
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            SpeederCombatAction::ThrowGrenadeFromSpeeder {
                grenade_resref,
                target_sim_id: Some(9001),
                flight_time_s,
                ..
            } if grenade_resref == "g_w_iongren01" && *flight_time_s > 0.4
        )));

        // 4. Heavy enemy fire depletes shield -> hull -> safe non-lethal emergency eject + patch-up
        let d1 = speeder.apply_incoming_damage(40, merc_pos, &mut scene, None, &[], &[]);
        assert_eq!(d1.shield_absorbed, 40);
        assert_eq!(d1.hull_damage, 0);
        assert!(!d1.disabled_and_ejected);

        let d2 = speeder.apply_incoming_damage(260, merc_pos, &mut scene, None, &[], &[]);
        assert!(d2.disabled_and_ejected);
        assert!(!speeder.is_mounted(), "Overloaded speeder safely ejects Exile");
        assert_eq!(speeder.condition(), SpeederCondition::DisabledInCombat);
        assert!(speeder.field_repair_disabled(true, 10));
        assert_eq!(speeder.condition(), SpeederCondition::Operational);
    }

    #[test]
    fn sand_vs_water_wake_classification_and_pure_ascii_dialogue_prose() {
        assert_eq!(
            classify_surface_kind(Vec3::new(380.0, 304.0, 94.10), Some(13), CANONICAL_WATER_LEVEL_Z),
            SpeederSurfaceKind::WaterSpray
        );
        assert_eq!(
            classify_surface_kind(Vec3::new(365.0, 286.0, 94.05), Some(1), CANONICAL_WATER_LEVEL_Z),
            SpeederSurfaceKind::SandDust
        );
        assert_eq!(
            classify_surface_kind(Vec3::new(257.5, 195.4, 110.35), Some(1), CANONICAL_WATER_LEVEL_Z),
            SpeederSurfaceKind::TurfDust
        );

        // Verify riding over coastal shallows emits `SpeederWaterWake` for `telos_surface::push_swoop_wake`
        let (mut scene, exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", None, &mut scene, None);
        speeder.complete_field_repair(false);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));
        speeder.pos = Vec3::new(376.0, 304.0, CANONICAL_WATER_LEVEL_Z + SPEEDER_HOVER_HEIGHT_M);
        speeder.yaw = 0.0;
        let ctx_bay = SpeederUpdateContext {
            module_name: "231tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            drive: SpeederDriveInput {
                throttle: 1.0,
                ..SpeederDriveInput::default()
            },
            ..SpeederUpdateContext::default()
        };
        for _ in 0..16 {
            speeder.update(0.05, &ctx_bay, &mut scene, None);
        }
        let wakes = speeder.drain_water_wakes();
        assert!(!wakes.is_empty(), "skimming shallow coastal bay must emit SpeederWaterWake");

        // Verify EVERY dialogue node & native `Dlg` string across all Bao-Dur / solo / comlink paths is 100% pure ASCII!
        let contexts = [
            SpeederDialogueContext {
                exile_repair: 12,
                party_best_repair: 12,
                baodur_in_party: true,
                baodur_on_comlink: false,
                has_wreck_regulator: true,
                already_scavenged_broken: true,
                condition: SpeederCondition::Scavenged,
            },
            SpeederDialogueContext {
                exile_repair: 4,
                party_best_repair: 4,
                baodur_in_party: false,
                baodur_on_comlink: true,
                has_wreck_regulator: false,
                already_scavenged_broken: false,
                condition: SpeederCondition::Broken,
            },
        ];
        for ctx in &contexts {
            let dlg = build_baodur_speeder_dlg(ctx);
            assert!(dlg.ok && !dlg.entries.is_empty() && !dlg.replies.is_empty());
            for node in dlg.entries.iter().chain(dlg.replies.iter()) {
                if let Some(lt) = &node.text {
                    for (_, bytes) in &lt.strings {
                        let s = std::str::from_utf8(bytes).expect("valid utf8");
                        assert!(
                            s.is_ascii(),
                            "non-ASCII char breaks KOTOR II bitmap font: {s:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn retail_chitin_wavs_and_231tel_233tel_walkmesh_integrity() {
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

        // 1. Verify EVERY retail WAV resref exists and is non-empty in KOTOR II `chitin.key` (`sounds.bif`)!
        for &sfx in ALL_SPEEDER_SFX_RESREFS {
            let wav = res.read(sfx, "wav").ok().flatten();
            assert!(
                wav.as_ref().is_some_and(|b| !b.is_empty()),
                "missing retail SFX WAV `{sfx}.wav` in KOTOR II chitin.key / sounds.bif!"
            );
        }

        // 2. Verify Camp #1 broken speeder & coastal beach/bay points on live retail `231tel` WOK!
        let Ok(area) = crate::area::Area::load(&mut res, "231tel", false) else {
            return;
        };
        let Ok(wm) = crate::walk::load(&mut res, &area.layout) else {
            return;
        };
        let (mut scene, exile_inst) = test_scene();
        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", None, &mut scene, Some(&wm));
        speeder.complete_field_repair(false);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));

        // Dismount beside Camp #1 must land on a strictly walkable retail `231tel` WOK triangle!
        let land = speeder
            .dismount(&mut scene, Some(&wm), &[], &[])
            .expect("safe dismount point");
        assert!(
            tsl_walkmesh::position_walkable(&wm, land.to_array(), |m| Some(wm.materials.walk(m)))
                .unwrap_or(false),
            "dismount point {land:?} must sit on walkable retail 231tel WOK"
        );

        // Verify live `231tel` WOK sand (`mat 1`) and shallow bay (`mat 13`) wake classification
        let (bay_z, bay_mat) = sample_ground_surface(380.0, 304.0, 94.1, CANONICAL_WATER_LEVEL_Z, Some(&wm));
        assert_eq!(
            classify_surface_kind(Vec3::new(380.0, 304.0, bay_z), bay_mat, CANONICAL_WATER_LEVEL_Z),
            SpeederSurfaceKind::WaterSpray
        );
        let (sand_z, sand_mat) = sample_ground_surface(368.0, 286.0, 94.0, CANONICAL_WATER_LEVEL_Z, Some(&wm));
        assert_eq!(
            classify_surface_kind(Vec3::new(368.0, 286.0, sand_z), sand_mat, CANONICAL_WATER_LEVEL_Z),
            SpeederSurfaceKind::SandDust
        );
    }

    #[test]
    fn mounted_rider_sockets_companion_escort_and_append_only_emitters() {
        let (mut scene, exile_inst) = test_scene();
        let initial_emitters = scene.emitters.len();

        let mut speeder = PartySpeederState::new();
        speeder.init_for_module("231tel", None, &mut scene, None);
        let after_init_emitters = scene.emitters.len();
        assert_eq!(after_init_emitters, initial_emitters + 6);

        // Verify v6 Old Republic socket profile matches `@swoop-ai` `#134` 1:1
        assert_eq!(speeder.sockets().saddle, SWOOP_SADDLE_LOCAL);
        assert_eq!(speeder.sockets().cannon_left, SWOOP_CANNON_LEFT_LOCAL);
        assert_eq!(speeder.sockets().cannon_right, SWOOP_CANNON_RIGHT_LOCAL);
        assert_eq!(speeder.sockets().nozzles[0], Vec3::new(-0.50, 1.84, 0.50));
        assert_eq!(speeder.sockets().nozzles[1], Vec3::new(0.50, 1.84, 0.50));

        speeder.complete_field_repair(false);
        assert!(speeder.try_mount(100, Some(exile_inst), speeder.position(), &mut scene));
        let pose = speeder.mounted_rider_pose().expect("mounted pose");
        assert!(pose.left_hand_world.z > pose.saddle_world.z, "handlebars sit above saddle");
        assert!(pose.left_foot_world.z < pose.saddle_world.z, "footpegs sit below saddle");

        // Companion escort orders keep Bao-Dur & Atton in safe trailing V-formation & detect catch-up warps
        let companions = [
            SpeederCompanionSnap {
                sim_id: 101,
                scene_inst: None,
                position: speeder.position() + Vec3::new(5.0, 0.0, 0.0),
                alive: true,
            },
            SpeederCompanionSnap {
                sim_id: 102,
                scene_inst: None,
                position: speeder.position() + Vec3::new(26.0, 0.0, 0.0),
                alive: true,
            },
        ];
        let ctx = SpeederUpdateContext {
            module_name: "231tel",
            exile_sim_id: 100,
            exile_scene_inst: Some(exile_inst),
            companions: &companions,
            ..SpeederUpdateContext::default()
        };
        speeder.update(0.04, &ctx, &mut scene, None);
        speeder.render(&mut scene);
        let escorts: Vec<CompanionEscortOrder> = speeder
            .drain_sim_events()
            .into_iter()
            .filter_map(|e| match e {
                SpeederSimEvent::EscortCompanion(o) => Some(o),
                _ => None,
            })
            .collect();
        assert_eq!(escorts.len(), 2);
        assert!(!escorts[0].needs_catchup_warp);
        assert!(escorts[1].needs_catchup_warp);

        // Shutdown silences emitters in-place WITHOUT shrinking `scene.emitters` (`#124` invariant!)
        speeder.shutdown(&mut scene);
        assert_eq!(
            scene.emitters.len(),
            after_init_emitters,
            "shutdown must keep scene.emitters strictly append-only (never shift chunk_of!)"
        );
    }
}
