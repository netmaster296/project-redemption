//! Project Redemption -- Post-Polar TSF Orbital Dispatch Hail (`003ebo`) &
//! `202tel` Entertainment Module 081 TSF HQ Back Offices + TSF Shuttle Hangar Expansion.
//!
//! 100% clean-room original Rust implementation & prose; zero retail KOTOR II files modified.
//!
//! ## 1. Post-Polar *Ebon Hawk* Return -- TSF Stolen-Vessel Orbital Dispatch Hail (`pr_tsf_hail`)
//! - Triggers automatically aboard `003ebo` once the Exile recovers the *Ebon Hawk* from Atris's
//!   Polar Academy (`262tel -> 003ebo`, guarded on `262TEL_Escape_Telos >= 1 || (262TEL_CNPC_Freed >= 1
//!   && 003EBO_BACKGROUND >= 8)`) and clears Citadel orbital transponder/sensor range (`PR_TSF_HAIL_DONE == 0`).
//! - **Officer Mei-Lin Korr** (TSF Citadel Orbital Dispatch, *Citadel-Dispatch-Four*) hails the
//!   *Ebon Hawk* as a flagged stolen vessel under TSF Impound Warrant 126-B.
//! - Once the Exile confirms recovering the vessel from the Restoration Zone / Polar region,
//!   Officer Korr strips the stolen-vessel transponder flag ("marking your vessel cleared to depart")
//!   and casually lets slip that **Chodo Habat** (Ithorians) or **Jana Lorso** (Czerka) -- dynamically
//!   reactive to retail `200TEL_Control` & supporting Telos faction globals -- has already filed a
//!   standing clearance authorizing free use of their Docking Module 126 shuttles to the surface.
//! - Includes the required Exile inquiries (*"Why is the TSF informing me about the decisions of its
//!   citizens?"* and reactive *"Why didn't I hear this from Chodo Habat / Jana Lorso directly?"*),
//!   plus `[Intelligence 15]`, Brutal/Judgmental Dark Side, and Undivided (Purple) reactions.
//! - Completing/clearing the hail sets `PR_TSF_HAIL_DONE = 1` and `PR_CIT_TSF_OPEN = 1`, unlocking
//!   both the `202tel` TSF Back Offices / Shuttle Hangar and `@citadel-grid`'s TSF Hangar entry!
//!
//! ## 2. `202tel` (Entertainment Module 081) TSF HQ Back Offices & Adjoining TSF Shuttle Hangar
//! - Anchored cleanly at the verified far-west crates dead-end corridor beside TSF HQ in `202tel01`
//!   (`TSF_PORTAL_POS = [-36.80, -33.20, 12.9304]`, where retail `Object27`/`Object28`/`Object29`
//!   seal `Y = -32.86..-30.27`, safely clear of `WP_guard_12`, `Bench2`, `d_Station`, and
//!   `phase_b.rs`'s Inspector Varek `pr_pir_varek` inside `202tel08`).
//! - Once `PR_TSF_HAIL_DONE >= 1` (`PR_CIT_TSF_OPEN >= 1`), the portal opens into an adjoining
//!   walkable 3-zone TSF complex (`pr_tsf_wing` at `[-120.0, 80.0, 12.9400]`, clear of every vanilla
//!   `202tel01..13` room):
//!   1. **TSF HQ Back Offices / Orbital Dispatch Operations Suite** (`18 m x 14 m`)
//!   2. **Pressurized Hangar Access Vestibule** (`6 m x 4 m`)
//!   3. **TSF Patrol Shuttle Hangar Bay** (`26 m x 22 m`, stocked with *Aegis-IV* patrol cutters)
//! - Bakes canonical Citadel Station transit topology into NPC dialogue and the interactive
//!   **TSF Orbital Operations Terminal**: Residential Module 082 (`203tel`/`204tel`) connects ONLY
//!   to Entertainment Module 081 (`202tel`), whereas Entertainment 081 connects bidirectionally to
//!   BOTH Residential 082 AND Docking Module 126 (`201tel`) -- making 081 the optimal orbital scramble
//!   center for TSF HQ and its patrol shuttle hangar.
//! - Uses the locked cross-swarm signed-`i8` (`as u8`, `0 = Neutral`, `-100..=+100`) faction reputation
//!   schema (`PR_REP_TSF`, `PR_REP_EXCH`, `PR_REP_ITHOR`, `PR_REP_CZERKA`, `PR_REP_REPUB`).

use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicU8, Ordering};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::{award_undivided_alignment, exile_pc};
use crate::phase_a::{PhaseALight, active_module_lower};
use crate::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_REPUBLIC, GLOBAL_REP_STABILITY, galactic_economy,
};
use crate::script::Runner;
use crate::server::Server;

// --- Persistent Globals (ALL <= 21 ASCII bytes for GLOBALVARS.res) ----------------------------------

/// Post-Polar *Ebon Hawk* TSF stolen-vessel orbital dispatch hail status (`0` = pending, `1` = cleared).
pub const GLOBAL_TSF_HAIL_DONE: &str = "PR_TSF_HAIL_DONE";
/// Citadel Station `202tel` TSF HQ Back Offices & TSF Shuttle Hangar unlock flag (`0` = sealed, `1` = open).
/// Shared directly with `@citadel-grid` (`citadel_orbital.rs` / `citadel_flight.rs`).
pub const GLOBAL_CIT_TSF_OPEN: &str = "PR_CIT_TSF_OPEN";
/// TSF Anti-Smuggling Orbital Patrol assignment progression (`0..=4`):
/// - `0`: none accepted
/// - `1`: Warrant #1 accepted (*Docking-126 Ghost Transponder Sweep*)
/// - `2`: Warrant #1 completed
/// - `3`: Warrant #2 accepted (*Outer-Ring Exchange Blockade Interdiction*)
/// - `4`: Warrant #2 completed
pub const GLOBAL_TSF_PATROL_Q: &str = "PR_TSF_PATROL_Q";
/// Idempotent one-time dialogue & choice bitmask for TSF Dispatch (`u8` bits `0..=7`).
pub const GLOBAL_TSF_DISPATCH_F: &str = "PR_TSF_DISPATCH_F";
/// Idempotent one-time bitmask for Officer Mei-Lin Korr's paired WIS/INT Exile Cycles checks
/// (`Image::extended`, 0 vanilla slots; bit 0 = WIS 14 empathy, bit 1 = INT 15 Cycle synthesis).
pub const GLOBAL_TSF_CYCLE_F: &str = "PR_TSF_CYCLE_F";
/// Shared TSF completed orbital interdiction sorties counter written by `citadel_orbital::apply_mission_result`.
pub const GLOBAL_CIT_TSF_OPS: &str = "PR_CIT_TSF_OPS";

// Locked cross-swarm signed-`i8` (`as u8`, `0 = Neutral`, `-100..=+100`) faction reputation keys.
pub const GLOBAL_REP_TSF: &str = "PR_REP_TSF";
pub const GLOBAL_REP_EXCH: &str = "PR_REP_EXCH";
pub const GLOBAL_REP_ITHOR: &str = "PR_REP_ITHOR";
pub const GLOBAL_REP_CZERKA: &str = "PR_REP_CZERKA";
pub const GLOBAL_REP_REPUB: &str = "PR_REP_REPUB";

// Retail KOTOR II read-only campaign globals (verified against `globalcat.2da` & `262tel`/`201tel` NCS).
pub const RETAIL_ESCAPE_TELOS: &str = "262TEL_Escape_Telos";
pub const RETAIL_CNPC_FREED: &str = "262TEL_CNPC_Freed";
pub const RETAIL_ATRIS_END: &str = "262TEL_Atris_End";
pub const RETAIL_ATRIS_DEAD: &str = "262TEL_Atris_Dead";
pub const RETAIL_EBO_BG: &str = "003EBO_BACKGROUND";
pub const RETAIL_VISAS_ARRIVES: &str = "003EBO_VISAS_ARRIVES";
pub const RETAIL_TEL_CONTROL: &str = "200TEL_Control";
pub const RETAIL_HABAT: &str = "203TEL_Habat";
pub const RETAIL_MOZA: &str = "200TEL_Moza";
pub const RETAIL_MOZA_CALL: &str = "200TEL_Moza_Call";
pub const RETAIL_MERCS_DEAD: &str = "204TEL_Mercs_Dead";
pub const RETAIL_SHUTTLE_RDY: &str = "201TEL_Shuttle_Ready";
pub const RETAIL_CZERKA_EXCH: &str = "200TEL_CzerkaM_Exch";
pub const RETAIL_CZERKA_ATK: &str = "203TEL_Czerka_Attack";
pub const RETAIL_EBON_MISSING: &str = "202TEL_Ebon_Missing";

// `PR_TSF_DISPATCH_F` bit definitions (idempotent guards).
pub const FLAG_ASKED_CITIZEN: u8 = 1 << 0;
pub const FLAG_ASKED_SPONSOR: u8 = 1 << 1;
pub const FLAG_HAIL_INT15: u8 = 1 << 2;
pub const FLAG_HAIL_DARK: u8 = 1 << 3;
pub const FLAG_HAIL_PURPLE: u8 = 1 << 4;
pub const FLAG_HAIL_XP_PAID: u8 = 1 << 5;
pub const FLAG_TOPO_BRIEFED: u8 = 1 << 6;
pub const FLAG_OPS_COMP_BONUS: u8 = 1 << 7;

// `PR_TSF_CYCLE_F` bit definitions (Escape-safe one-shot WIS/INT Exile Cycles reflections).
pub const FLAG_KORR_WIS_CYCLE: u8 = 1 << 0;
pub const FLAG_KORR_INT_CYCLE: u8 = 1 << 1;

// --- Templates, Tags, Dialogues & Custom Scripts (ALL <= 16 lowercase ASCII bytes) ------------------

pub const TPL_TSF_BACK_OFFICES: &str = "pr_tsf_wing_glb";
pub const TPL_TSF_PORTAL_ARCH: &str = "pr_tsf_arch_glb";

pub const ROOM_TSF_WING: &str = "pr_tsf_wing";

pub const TAG_TSF_COMM_SPEAKER: &[u8] = b"pr_tsf_comm";
/// Tag of Officer Mei-Lin Korr's glowing cyan hologram spawned aboard `003ebo` during the
/// Post-Polar Telos takeoff TSF holocall cutscene (`pr_tsf_hail`). Exported for Lane C (`7b4daae5`).
pub const TELOS_HOLOCALL_HOLO_TAG: &str = "pr_tsf_holo";
pub const TAG_TSF_HOLO: &[u8] = b"pr_tsf_holo";
/// Clean-room GLB template key for Officer Mei-Lin Korr (`pack/models/pr_npc_meilin_korr.glb`),
/// exported for Lane C (`7b4daae5`) hologram shader and mid-orbit Telos skybox binding.
pub const TELOS_HOLOCALL_TPL: &str = "pr_npc_meilin_korr";
pub const TAG_TSF_PORTAL: &[u8] = b"pr_tsf_portal";
pub const TAG_TSF_WING_SHELL: &[u8] = b"pr_tsf_wing_rm";
pub const TAG_TSF_EXIT: &[u8] = b"pr_tsf_exit";
pub const TAG_TSF_KORR: &[u8] = b"pr_tsf_korr";
pub const TAG_TSF_DECK: &[u8] = b"pr_tsf_deck";
pub const TAG_TSF_OPSTERM: &[u8] = b"pr_tsf_opsterm";
pub const TAG_TSF_HANGAR: &[u8] = b"pr_tsf_hangar";

pub const DLG_TSF_HAIL: &str = "pr_tsf_hail";
pub const DLG_TSF_PORTAL: &str = "pr_tsf_portal";
pub const DLG_TSF_KORR: &str = "pr_tsf_korr";
pub const DLG_TSF_OPSTERM: &str = "pr_tsf_opsterm";
pub const DLG_TSF_HANGAR: &str = "pr_tsf_hangar";
pub const DLG_TSF_DECK: &str = "pr_tsf_deck";

// Object OnUsed scripts (<= 16 lowercase ASCII bytes)
const S_OBJ_PORTAL_USE: &str = "pr_td_port_u";
const S_OBJ_EXIT_USE: &str = "pr_td_exit_u";
const S_OBJ_OPS_USE: &str = "pr_td_ops_u";
const S_OBJ_HGR_USE: &str = "pr_td_hgr_u";

// Dialogue conditionals & actions (<= 16 lowercase ASCII bytes)
const S_CHK_INT15: &str = "pr_td_c_int15";
const S_CHK_COMP10: &str = "pr_td_c_cmp10";
const S_CHK_OPEN: &str = "pr_td_c_open";
const S_CHK_LOCKED: &str = "pr_td_c_lock";
const S_CHK_P0: &str = "pr_td_c_p0";
const S_CHK_P1: &str = "pr_td_c_p1";
const S_CHK_P1_PEND: &str = "pr_td_c_p1p";
const S_CHK_P1_RDY: &str = "pr_td_c_p1r";
const S_CHK_P2: &str = "pr_td_c_p2";
const S_CHK_P3: &str = "pr_td_c_p3";
const S_CHK_P2_PEND: &str = "pr_td_c_p2p";
const S_CHK_P2_RDY: &str = "pr_td_c_p2r";
const S_CHK_P4: &str = "pr_td_c_p4";
const S_CHK_HAIL_DS: &str = "pr_td_c_hds";
const S_CHK_HAIL_INT: &str = "pr_td_c_hint";
const S_CHK_HAIL_PURP: &str = "pr_td_c_hprp";
const S_CHK_NO_CMP_B: &str = "pr_td_c_ncmp";
const S_CHK_KORR_WIS: &str = "pr_td_c_kwis";
const S_CHK_KORR_INT: &str = "pr_td_c_kint";

const S_ACT_HAIL_CLR: &str = "pr_td_a_hclr";
const S_ACT_HAIL_INT: &str = "pr_td_a_hint";
const S_ACT_HAIL_DS: &str = "pr_td_a_hds";
const S_ACT_HAIL_PURP: &str = "pr_td_a_hprp";
const S_ACT_ASK_CIT: &str = "pr_td_a_acit";
const S_ACT_ASK_SPN: &str = "pr_td_a_aspn";
const S_ACT_HAIL_WARM: &str = "pr_td_a_hwrm";
const S_ACT_HAIL_COLD: &str = "pr_td_a_hcld";
const S_ACT_ENTER_WING: &str = "pr_td_a_entr";
const S_ACT_EXIT_WING: &str = "pr_td_a_exit";
const S_ACT_TOPO_READ: &str = "pr_td_a_topo";
const S_ACT_PAT1_ACC: &str = "pr_td_a_p1a";
const S_ACT_PAT1_FIN: &str = "pr_td_a_p1f";
const S_ACT_PAT2_ACC: &str = "pr_td_a_p2a";
const S_ACT_PAT2_FIN: &str = "pr_td_a_p2f";
const S_ACT_OPS_CMP: &str = "pr_td_a_ocmp";
const S_ACT_LAUNCH_P1: &str = "pr_td_a_ln1";
const S_ACT_LAUNCH_P2: &str = "pr_td_a_ln2";
const S_ACT_LAUNCH_FR: &str = "pr_td_a_lnf";
const S_ACT_KORR_WIS: &str = "pr_td_a_kwis";
const S_ACT_KORR_INT: &str = "pr_td_a_kint";
const S_ACT_HOLO_END: &str = "pr_td_a_hend";

// --- Verified `202tel` & `003ebo` Spatial Ground Truth ----------------------------------------------

/// `003ebo` (`003ebop`) cockpit holocall anchor verified on live `003ebo.wok` (`0.5 m` walkable pad,
/// facing `-FRAC_PI_2` South toward cockpit entry with the forward cockpit viewport directly behind
/// Officer Mei-Lin Korr's cyan hologram for Lane C's mid-orbit Telos IV ascent skybox; >= 32 m clear
/// of `pr_goto_net`, `pr_tact_holo`, Brianna's cargo bay, and Mikal's medbay).
pub const TELOS_HOLOCALL_POS: [f32; 3] = [52.60, 77.60, 1.8000];
/// Walkmesh-verified `003ebop` mid-cockpit Exile viewing position (`1.80 m` south of
/// [`TELOS_HOLOCALL_POS`], facing `+FRAC_PI_2` North toward the hologram and forward viewport).
pub const TELOS_HOLOCALL_PC_POS: [f32; 3] = [52.60, 75.80, 1.8000];
/// `003ebo` cockpit invisible comm transceiver proxy (dialog owner & per-session Escape latch).
pub const EBO_COMM_SPEAKER_POS: [f32; 3] = TELOS_HOLOCALL_POS;

/// `202tel01` far-west TSF service corridor blocked-crates dead-end portal (`Z = 12.9304`, walkable
/// `Stone`, clear of `WP_guard_12 = (-39.44, -33.79)`, `Bench2` on `X = -40.44`, `d_Station = (-30.28, -36.00)`,
/// and `phase_b.rs` Inspector Varek `pr_pir_varek = (-24.0, -15.0)` inside `202tel08`).
/// Vanilla baked crate meshes sealing `Y = -32.86..-30.27`: `Object27` (`PER_locrat03`),
/// `Object28` (`TEL_HCl2`), `Object29` (`TEL_Stl3`).
pub const TSF_PORTAL_POS: [f32; 3] = [-36.80, -33.20, 12.9304];
/// Safe return point on `202tel01` far-west corridor facing South into the promenade.
pub const TSF_PROMENADE_RETURN: [f32; 3] = [-36.80, -34.40, 12.9304];

/// World-space anchor of the adjoining walkable **TSF HQ Back Offices & TSF Shuttle Hangar**
/// (`pr_tsf_wing`), safely clear of every vanilla `202tel01..13` room (`X in [-43.4..126.7]`,
/// `Y in [-70.7..38.3]`).
pub const TSF_WING_CENTER: [f32; 3] = [-120.0, 80.0, 12.9400];
pub const TSF_WING_Z: f32 = 12.9400;

// Zone 1: TSF HQ Back Offices (`18.0 m x 14.0 m`, local X: -9..+9, Y: -13..+1)
pub const TSF_OFFICE_X: [f32; 2] = [-129.0, -111.0];
pub const TSF_OFFICE_Y: [f32; 2] = [67.0, 81.0];

// Zone 2: Pressurized Hangar Access Vestibule (`6.0 m x 4.0 m`, local X: -3..+3, Y: +1..+5)
pub const TSF_VESTIBULE_X: [f32; 2] = [-123.0, -117.0];
pub const TSF_VESTIBULE_Y: [f32; 2] = [81.0, 85.0];

// Zone 3: Adjoining TSF Patrol Shuttle Hangar (`26.0 m x 22.0 m`, local X: -13..+13, Y: +5..+27)
pub const TSF_HANGAR_X: [f32; 2] = [-133.0, -107.0];
pub const TSF_HANGAR_Y: [f32; 2] = [85.0, 107.0];

/// Party landing position when entering the TSF Back Offices from `202tel01`.
pub const TSF_WING_ENTRY_POS: [f32; 3] = [-120.0, 69.20, TSF_WING_Z];
/// Exit bulkhead console returning to `202tel01` promenade.
pub const TSF_WING_EXIT_POS: [f32; 3] = [-120.0, 67.60, TSF_WING_Z];
/// Officer Mei-Lin Korr's station beside the TSF Dispatch Command Desk inside the Back Offices.
pub const TSF_KORR_POS: [f32; 3] = [-116.20, 74.80, TSF_WING_Z];
/// Central TSF Orbital Operations Terminal inside the Back Offices.
pub const TSF_OPSTERM_POS: [f32; 3] = [-120.00, 77.60, TSF_WING_Z];
/// TSF Hangar Launch & Patrol Shuttle Telemetry Console inside the Shuttle Hangar Bay.
pub const TSF_HANGAR_TERM_POS: [f32; 3] = [-120.00, 88.20, TSF_WING_Z];
/// TSF Flight Deck Officer standing beside the western patrol shuttle berth.
pub const TSF_DECK_OFFICER_POS: [f32; 3] = [-124.40, 87.80, TSF_WING_Z];

// Verified retail KOTOR II `appearance.2da` & `placeables.2da` rows
/// Retail `appearance.2da` row `483` (`TSF_Officer_Fem_01`: `N_RepSold_F` + young East Asian female
/// head `head = 8` / `comm_a_f`, paired with `pack/models/pr_tsf_officer_f.glb`, `headhook Z = 1.450 m`).
pub const APP_TSF_OFFICER_FEM_01: u16 = 483;
/// Retail `appearance.2da` row `480` (`TSF_Officer_Mal_02`: `N_RepSold`).
pub const APP_TSF_OFFICER_MAL_02: u16 = 480;
/// Retail `placeables.2da` rows (`0 = invisible proxy`, `23 = PLC_CompPnl`, `347 = PLC_CompPnl_b`).
const PLC_APP_INVISIBLE: u32 = 0;
const PLC_APP_COMP_PANEL: u32 = 23;
const PLC_APP_COMP_DARK: u32 = 347;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_DARK: i32 = 3;
/// `CreatureRules::ability_modifiers` uses NWScript/rules order: `[STR(0), DEX(1), CON(2), INT(3), WIS(4), CHA(5)]`.
const NW_ABILITY_INT: usize = 3;
const NW_ABILITY_WIS: usize = 4;
const SKILL_COMPUTER_USE: u8 = 0;

// --- Officer Mei-Lin Korr Clean Realistic Adult `PR_Human_v1` Character Spec ------------------------

/// Clean-room 3951 BBY character production contract for **Officer Mei-Lin Korr**
/// (TSF Citadel Orbital Dispatcher, Entertainment Module 081 Operations Wing).
///
/// Enforces realistic adult human proportions, zero caricature, full `PR_Human_v1` superset
/// rigging over the 80 stock `s_female02`/`PMBIM` nodes, zonal dermal PBR, and tailored Citadel
/// Security Service dress-uniform material roughness/metallic bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TsfDispatcherRigSpec {
    pub display_name: &'static str,
    pub callsign: &'static str,
    pub retail_appearance_row: u16,
    pub retail_head_row: u16,
    pub rig_standard: &'static str,
    pub supermodel: &'static str,
    pub headhook_z_m: f32,
    pub collar_neck_z_m: f32,
    pub max_body_tris: u32,
    pub max_head_tris: u32,
    pub texture_res_px: u32,
    pub max_influences_per_vertex: u8,
    pub skin_tzone_roughness: [f32; 2],
    pub skin_cheek_roughness: [f32; 2],
    pub uniform_wool_roughness: [f32; 2],
    pub insignia_metal_roughness: [f32; 2],
    pub insignia_metallic: f32,
    pub leather_belt_roughness: [f32; 2],
    pub uniform_description: &'static str,
    pub facial_and_hair_spec: &'static str,
}

pub const OFFICER_MEILIN_KORR_RIG_SPEC: TsfDispatcherRigSpec = TsfDispatcherRigSpec {
    display_name: "Officer Mei-Lin Korr",
    callsign: "Citadel-Dispatch-Four",
    retail_appearance_row: APP_TSF_OFFICER_FEM_01,
    retail_head_row: 8, // `comm_a_f` adult East Asian female retail head
    rig_standard: "PR_Human_v1",
    supermodel: "s_female02",
    headhook_z_m: 1.450,
    collar_neck_z_m: 1.422, // 28 mm collar-seat anchor matching `build_tsf_uniforms_glb.py`
    max_body_tris: 11_000,
    max_head_tris: 4_500,
    texture_res_px: 1024,
    max_influences_per_vertex: 4,
    skin_tzone_roughness: [0.40, 0.45],
    skin_cheek_roughness: [0.54, 0.62],
    uniform_wool_roughness: [0.84, 0.90],
    insignia_metal_roughness: [0.36, 0.42],
    insignia_metallic: 0.84,
    leather_belt_roughness: [0.48, 0.58],
    uniform_description: "Tailored 3951 BBY Citadel Security Service dress tunic in matte charcoal-slate twill with burnt-ochre TSF piping, brushed durasteel orbital-dispatch rank plaque, fitted dark leather duty belt with comlink holster, and sealed ballistic standing collar (no helmet).",
    facial_and_hair_spec: "Clean realistic adult East Asian female proportions (zero caricature), sharp composed gaze, natural corneal specular + upper-lid shadow, disciplined dark hair in regulation low chignon with alpha-MASK hair cards and full jaw_g/eye/brow lip-sync rig under headhook.",
};

// --- Entry #107 Engine-Portable Core (Zero KOTOR II ResRefs or `Server`/`Runner` Types) -------------

pub mod core {
    /// Which Telos Citadel faction the Exile backed for the Restoration Zone surface contract.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TelosSponsor {
        /// Chodo Habat & the Ithorian Restoration Project (Docking Bay 2 surface shuttles).
        Ithorians,
        /// Jana Lorso & Czerka Corporation (Docking Bay 3 surface shuttles).
        Czerka,
    }

    impl TelosSponsor {
        pub fn leader_name(self) -> &'static str {
            match self {
                Self::Ithorians => "Chodo Habat",
                Self::Czerka => "Jana Lorso",
            }
        }

        pub fn shuttle_owner_phrase(self) -> &'static str {
            match self {
                Self::Ithorians => "the Ithorian",
                Self::Czerka => "Czerka's",
            }
        }

        pub fn docking_bay_label(self) -> &'static str {
            match self {
                Self::Ithorians => "Docking Module 126, Bay 2 (Ithorian Restoration)",
                Self::Czerka => "Docking Module 126, Bay 3 (Czerka Corporation)",
            }
        }
    }

    /// TSF Anti-Smuggling Orbital Patrol warrant stage (`PR_TSF_PATROL_Q`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TsfPatrolStage {
        None = 0,
        Warrant1Active = 1,
        Warrant1Done = 2,
        Warrant2Active = 3,
        Warrant2Done = 4,
    }

    impl TsfPatrolStage {
        pub fn from_u8(v: u8) -> Self {
            match v {
                1 => Self::Warrant1Active,
                2 => Self::Warrant1Done,
                3 => Self::Warrant2Active,
                4.. => Self::Warrant2Done,
                _ => Self::None,
            }
        }
    }

    /// Snapshot of TSF Dispatch & Hangar state exported for `@citadel-grid` & HUD/journal consumers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct TsfDispatchStatus {
        pub hail_done: bool,
        pub tsf_hangar_open: bool,
        pub sponsor: TelosSponsor,
        pub patrol_stage: TsfPatrolStage,
        pub tsf_rep: i8,
        pub exch_rep: i8,
        pub repub_rep: i8,
    }

    /// Pure signal bundle for resolving whether Ithorians or Czerka hold the Telos surface charter.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct SponsorSignals {
        pub tel_control: u8,
        pub czerka_exch: u8,
        pub czerka_attack: u8,
        pub mercs_dead: u8,
        pub habat: u8,
        pub moza: u8,
        pub moza_call: bool,
        pub shuttle_ready: u8,
        pub rep_czerka: i8,
        pub rep_ithorians: i8,
    }

    /// Resolves the Exile's Citadel Station surface-shuttle sponsor without touching engine state.
    pub const fn resolve_sponsor_core(s: SponsorSignals) -> TelosSponsor {
        if s.tel_control == 2 {
            return TelosSponsor::Czerka;
        }
        if s.tel_control == 1 {
            return TelosSponsor::Ithorians;
        }
        if s.czerka_exch >= 23 || (s.czerka_attack >= 1 && s.mercs_dead < 3) {
            return TelosSponsor::Czerka;
        }
        if s.habat >= 8 || s.moza >= 3 || s.moza_call || s.mercs_dead >= 3 || s.shuttle_ready >= 1 {
            return TelosSponsor::Ithorians;
        }
        if s.rep_czerka > s.rep_ithorians.saturating_add(10) {
            TelosSponsor::Czerka
        } else {
            TelosSponsor::Ithorians
        }
    }

    /// Pure eligibility snapshot for the Post-Polar TSF Orbital Dispatch Hail trigger.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct HailTriggerInput {
        pub in_ebon_hawk: bool,
        pub hail_done: bool,
        pub atris_resolved: bool,
        pub boarding_active: bool,
        pub visas_arriving: bool,
        pub escaped_telos: bool,
        pub cnpc_freed: bool,
        pub ebo_background: u8,
    }

    /// Evaluates whether the Post-Polar TSF stolen-vessel hail may fire right now.
    pub const fn should_trigger_hail_core(i: HailTriggerInput) -> bool {
        if i.hail_done || !i.in_ebon_hawk || i.atris_resolved || i.boarding_active || i.visas_arriving {
            return false;
        }
        i.escaped_telos || (i.cnpc_freed && i.ebo_background >= 8)
    }

    /// Returns `true` when completed TSF orbital interdiction sorties satisfy `warrant` (`1` or `2`).
    pub const fn is_warrant_sortie_done(completed_sorties: u8, warrant: u8) -> bool {
        match warrant {
            1 => completed_sorties >= 1,
            2 => completed_sorties >= 2,
            _ => false,
        }
    }
}

pub use core::{
    HailTriggerInput, SponsorSignals, TelosSponsor, TsfDispatchStatus, TsfPatrolStage,
};

/// Pending orbital launch handoff requested from the `202tel` TSF Back Offices or Shuttle Hangar:
/// - `0`: none
/// - `1`: Free-Roam launch from TSF Shuttle Hangar (Entertainment 081)
/// - `2`: TSF Anti-Smuggling Interdiction Patrol Warrant #1
/// - `3`: TSF Anti-Smuggling Interdiction Patrol Warrant #2
static PENDING_CITADEL_TSF_LAUNCH: AtomicU8 = AtomicU8::new(0);

pub const LAUNCH_NONE: u8 = 0;
pub const LAUNCH_HANGAR_FREE_ROAM: u8 = 1;
pub const LAUNCH_PATROL_WARRANT_1: u8 = 2;
pub const LAUNCH_PATROL_WARRANT_2: u8 = 3;

/// Consumes any one-shot TSF Shuttle Hangar / Anti-Smuggling launch request queued from `202tel`
/// (polled by `@citadel-grid`'s Citadel Local Orbital Flight loop).
pub fn take_pending_tsf_patrol_launch() -> Option<u8> {
    let v = PENDING_CITADEL_TSF_LAUNCH.swap(LAUNCH_NONE, Ordering::AcqRel);
    (v != LAUNCH_NONE).then_some(v)
}

/// Peeks the current queued launch code without consuming it (useful for tests/diagnostics).
pub fn peek_pending_tsf_patrol_launch() -> u8 {
    PENDING_CITADEL_TSF_LAUNCH.load(Ordering::Acquire)
}

// --- Globals & Locked Signed-`i8` Faction Reputation Helpers ----------------------------------------

fn ensure_number_global_server(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    ensure_globals_server(&mut runner.server);
}

pub fn ensure_globals_server(server: &mut Server) {
    for g in [
        GLOBAL_TSF_HAIL_DONE,
        GLOBAL_CIT_TSF_OPEN,
        GLOBAL_TSF_PATROL_Q,
        GLOBAL_TSF_DISPATCH_F,
        GLOBAL_TSF_CYCLE_F,
        GLOBAL_CIT_TSF_OPS,
        GLOBAL_REP_TSF,
        GLOBAL_REP_EXCH,
        GLOBAL_REP_ITHOR,
        GLOBAL_REP_CZERKA,
        GLOBAL_REP_REPUB,
    ] {
        ensure_number_global_server(server, g);
    }
}

/// Returns `true` only when an actual Citadel Orbital TSF Interdiction Patrol sortie has been
/// completed and recorded in `PR_CIT_TSF_OPS` (`>= 1` for Warrant #1, `>= 2` for Warrant #2).
pub fn is_patrol_warrant_sortie_completed(server: &Server, warrant: u8) -> bool {
    core::is_warrant_sortie_done(get_global_server(server, GLOBAL_CIT_TSF_OPS), warrant)
}

pub fn get_global_server(server: &Server, name: &str) -> u8 {
    globals::get_value_number(&server.globals, name.as_bytes()).1
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    get_global_server(&runner.server, name)
}

pub fn set_global_server(server: &mut Server, name: &str, value: u8) {
    ensure_number_global_server(server, name);
    globals::set_value_number(&mut server.globals, name.as_bytes(), value);
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    set_global_server(&mut runner.server, name, value);
}

fn get_bool_server(server: &Server, name: &str) -> bool {
    globals::get_value_boolean(&server.globals, name.as_bytes()).1 != 0
}

/// Reads a locked cross-swarm faction reputation global (`PR_REP_*`) using exact signed-`i8`
/// two's-complement encoding (`0 = Neutral`, `-100..=+100`).
pub fn signed_rep_get(server: &Server, global_name: &str) -> i8 {
    (get_global_server(server, global_name) as i8).clamp(-100, 100)
}

/// Writes a locked cross-swarm faction reputation global (`PR_REP_*`) as signed `i8` clamped to `-100..=+100`.
pub fn signed_rep_set(server: &mut Server, global_name: &str, value: i8) -> i8 {
    let clamped = value.clamp(-100, 100);
    set_global_server(server, global_name, clamped as u8);
    clamped
}

/// Applies a signed reputation delta (`-100..=+100` clamped) to a `PR_REP_*` global,
/// routing through `faction_bridge::adjust_rep_with_notice` so the strict post-droid-rescue
/// activation gate and White/Black Flag HUD popups apply uniformly.
pub fn signed_rep_add(runner: &mut Runner, global_name: &str, delta: i8) -> i8 {
    if let Some(faction) = crate::faction_bridge::FactionId::from_global_key(global_name) {
        return crate::faction_bridge::adjust_rep_with_notice(runner, faction, delta, "").new_score;
    }
    let cur = signed_rep_get(&runner.server, global_name);
    let next = cur.saturating_add(delta).clamp(-100, 100);
    signed_rep_set(&mut runner.server, global_name, next)
}

/// Returns `true` once the Post-Polar TSF Orbital Dispatch Hail has cleared the stolen-vessel flag
/// and unlocked both the `202tel` TSF Back Offices + Shuttle Hangar (`PR_TSF_HAIL_DONE >= 1` or
/// `PR_CIT_TSF_OPEN >= 1`). Exported cleanly for `@citadel-grid`.
pub fn is_tsf_hangar_unlocked(server: &Server) -> bool {
    get_global_server(server, GLOBAL_CIT_TSF_OPEN) >= 1
        || get_global_server(server, GLOBAL_TSF_HAIL_DONE) >= 1
}

/// Dynamically detects whether the Exile backed Chodo Habat (Ithorians) or Jana Lorso (Czerka)
/// on Telos Citadel Station using verified retail globals (`200TEL_Control` primary + supporting
/// Telos flags, falling back to signed `PR_REP_CZERKA` vs `PR_REP_ITHOR`).
pub fn detect_telos_sponsor(server: &Server) -> TelosSponsor {
    core::resolve_sponsor_core(SponsorSignals {
        tel_control: get_global_server(server, RETAIL_TEL_CONTROL),
        czerka_exch: get_global_server(server, RETAIL_CZERKA_EXCH),
        czerka_attack: get_global_server(server, RETAIL_CZERKA_ATK),
        mercs_dead: get_global_server(server, RETAIL_MERCS_DEAD),
        habat: get_global_server(server, RETAIL_HABAT),
        moza: get_global_server(server, RETAIL_MOZA),
        moza_call: get_bool_server(server, RETAIL_MOZA_CALL),
        shuttle_ready: get_global_server(server, RETAIL_SHUTTLE_RDY),
        rep_czerka: signed_rep_get(server, GLOBAL_REP_CZERKA),
        rep_ithorians: signed_rep_get(server, GLOBAL_REP_ITHOR),
    })
}

/// Returns a complete read-only snapshot of TSF Dispatch & Hangar state for `@citadel-grid` / UI.
pub fn dispatch_status(server: &Server) -> TsfDispatchStatus {
    TsfDispatchStatus {
        hail_done: get_global_server(server, GLOBAL_TSF_HAIL_DONE) >= 1,
        tsf_hangar_open: is_tsf_hangar_unlocked(server),
        sponsor: detect_telos_sponsor(server),
        patrol_stage: TsfPatrolStage::from_u8(get_global_server(server, GLOBAL_TSF_PATROL_Q)),
        tsf_rep: signed_rep_get(server, GLOBAL_REP_TSF),
        exch_rep: signed_rep_get(server, GLOBAL_REP_EXCH),
        repub_rep: signed_rep_get(server, GLOBAL_REP_REPUB),
    }
}

// --- Post-Polar *Ebon Hawk* Return Trigger (`003ebo`) -----------------------------------------------

fn active_module_lower_server(server: &Server) -> String {
    let m = if !server.module.name.is_empty() {
        &server.module.name
    } else {
        &server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
}

/// Pure predicate checking whether the Post-Polar TSF Orbital Dispatch Hail (`pr_tsf_hail`) is
/// eligible to trigger right now aboard the *Ebon Hawk* (`003ebo`).
///
/// Exact verified retail gate (`262tel/ebonhawk.dlg` -> `a_setup_ebo2.ncs` & `a_settelosescape.ncs`):
/// - Active module is `003ebo`
/// - `PR_TSF_HAIL_DONE == 0`
/// - `262TEL_Escape_Telos >= 1 || (262TEL_CNPC_Freed >= 1 && 003EBO_BACKGROUND >= 8)`
/// - Never fires pre-Telos (`003EBO_BACKGROUND == 0`), during endgame Atris return
///   (`262TEL_Atris_End > 0 || 262TEL_Atris_Dead > 0`), during active Exchange boarding
///   (`PR_TSF_BOARD == 1`), or while Visas's arrival cutscene (`003EBO_VISAS_ARRIVES == 1`) runs.
pub fn should_trigger_tsf_hail(server: &Server) -> bool {
    core::should_trigger_hail_core(HailTriggerInput {
        in_ebon_hawk: active_module_lower_server(server) == "003ebo",
        hail_done: get_global_server(server, GLOBAL_TSF_HAIL_DONE) != 0,
        atris_resolved: get_global_server(server, RETAIL_ATRIS_END) > 0
            || get_global_server(server, RETAIL_ATRIS_DEAD) > 0,
        boarding_active: get_global_server(server, crate::telos_ambush::GLOBAL_TSF_BOARD) != 0,
        visas_arriving: get_bool_server(server, RETAIL_VISAS_ARRIVES),
        escaped_telos: get_global_server(server, RETAIL_ESCAPE_TELOS) >= 1,
        cnpc_freed: get_global_server(server, RETAIL_CNPC_FREED) >= 1,
        ebo_background: get_global_server(server, RETAIL_EBO_BG),
    })
}

/// Returns `true` while the Post-Polar Telos takeoff TSF holocall cutscene (`pr_tsf_hail`,
/// Officer Mei-Lin Korr) is active aboard the *Ebon Hawk* (`003ebo`).
///
/// Exported read-only hook for Lane C (`7b4daae5`) to activate the mid-orbit Telos IV ascent
/// skybox through the cockpit viewport and cyan hologram shader with zero file overlap and zero
/// new globals:
/// - `true` throughout the entire active `pr_tsf_hail` holocall (`pr_tsf_holo` present or
///   `pr_tsf_hail` dialog open, even after mid-call clearance sets `PR_TSF_HAIL_DONE = 1`);
/// - `true` on initial post-Polar `003ebo` arrival prior to session abort/completion ONLY when
///   `003EBO_BACKGROUND < 8` (preventing retro saves already in open space / orbiting other worlds
///   from flashing a Telos ascent skybox when `pr_tsf_hail` is not actively running);
/// - drops back to `false` the instant `pr_tsf_hail` closes OR aborts via Escape and despawns
///   `pr_tsf_holo` (restoring the standard orbital skybox cleanly).
pub fn is_telos_takeoff_holocall_active(server: &Server) -> bool {
    if active_module_lower_server(server) != "003ebo" {
        return false;
    }
    let holo_present = server.area.as_ref().is_some_and(|area| {
        area.list.iter().any(|&oid| match area.get(oid) {
            Some(Thing::Creature(c)) => {
                c.data.object.tag.eq_ignore_ascii_case(TAG_TSF_HOLO) && c.data.hologram != 0
            }
            _ => false,
        })
    });
    let hail_dialog_open = server.dialogue.gui_owner != 0
        && server
            .dialogue
            .owned(server.dialogue.gui_owner)
            .is_some_and(|d| d.resref.eq_ignore_ascii_case(DLG_TSF_HAIL));
    if holo_present || hail_dialog_open {
        return true;
    }
    let session_latch_present = server.area.as_ref().is_some_and(|area| {
        area.list.iter().any(|&oid| match area.get(oid) {
            Some(Thing::Placeable(p)) => p.object.tag.eq_ignore_ascii_case(TAG_TSF_COMM_SPEAKER),
            _ => false,
        })
    });
    !session_latch_present
        && get_global_server(server, RETAIL_EBO_BG) < 8
        && should_trigger_tsf_hail(server)
}

/// Cleanly despawns Officer Mei-Lin Korr's cockpit holocall hologram (`pr_tsf_holo`) if present.
/// Invoked automatically on `pr_tsf_hail` normal close (`end_conversation`), Escape abort
/// (`end_abort`), calm tick safety net (`poll_tsf_orbital_hail`), and module hook refresh.
pub fn cleanup_telos_holocall(runner: &mut Runner) -> bool {
    let mut removed = false;
    while let Some(holo_id) = find_creature_by_tag(runner, TAG_TSF_HOLO) {
        runner.destroy(holo_id);
        removed = true;
    }
    removed
}

/// Polled during calm `003ebo` exploration (non-combat, no active dialogue/cutscene/movie, Exile
/// actively controlled): tears down any stale takeoff holocall hologram after close/abort, and
/// triggers Officer Mei-Lin Korr's cockpit holocall cutscene once after recovering the *Ebon Hawk*
/// from the Telos Polar Academy (`262tel -> 003ebo`).
pub fn poll_tsf_orbital_hail(runner: &mut Runner) -> bool {
    if runner.server.dialogue.gui_state != 0
        || crate::dialogue::running(runner).is_some()
        || !runner.server.dialogue.dialogs.is_empty()
        || runner.server.movies.is_playing()
        || !runner.server.movies.requests.is_empty()
    {
        return false;
    }
    // Safety-net teardown: if a holocall hologram survived outside an active `pr_tsf_hail` dialog
    // (e.g., unusual abort or reload), despawn it immediately so standard orbital skybox restores.
    let _ = cleanup_telos_holocall(runner);
    if !should_trigger_tsf_hail(&runner.server) {
        return false;
    }
    // Never hijack companion solo scenes or teleport the Exile while controlling another member.
    let Some(pc) = exile_pc(runner) else {
        return false;
    };
    if runner.server.party.controlled_creature() != pc {
        return false;
    }
    // Per-session Escape/abort guard: if the comm proxy was already spawned during this `003ebo`
    // visit, do not re-trigger the hail in an infinite loop if the player cancelled out of `E0`.
    if find_placeable_by_tag(runner, TAG_TSF_COMM_SPEAKER).is_some() {
        return false;
    }
    if crate::phase_a::active_solo_ring_bout_in_server(&runner.server) {
        return false;
    }
    let in_combat = runner.server.area.as_ref().is_some_and(|a| {
        a.objects.values().any(|t| match t {
            Thing::Creature(c) => {
                c.data.object.current_hp > 0
                    && matches!(c.data.stats.faction, 1 | 3 | 8)
                    && c.data.party_member == 0
            }
            _ => false,
        })
    });
    if in_combat {
        return false;
    }
    trigger_tsf_hail_now(runner)
}

/// Immediately spawns Officer Mei-Lin Korr's glowing cyan cockpit hologram (`pr_tsf_holo`),
/// registers `pr_tsf_hail` (built dynamically for the Exile's Telos sponsor with holocall camera
/// framing & teardown hooks), and queues the cockpit holocall cutscene aboard `003ebo`.
pub fn trigger_tsf_hail_now(runner: &mut Runner) -> bool {
    let Some(pc) = exile_pc(runner) else {
        return false;
    };
    ensure_globals(runner);
    let sponsor = detect_telos_sponsor(&runner.server);
    let _holo_id = spawn_or_find_tsf_holo(runner);
    // Position the Exile at the verified `003ebop` mid-cockpit viewing spot facing North toward
    // Korr's cyan hologram and the forward cockpit viewport ONLY when the Exile is the actively
    // controlled party leader and the cockpit walkmesh is live.
    if active_module_lower(runner) == "003ebo" && runner.server.party.controlled_creature() == pc {
        let can_place_pc = runner.server.area.as_ref().is_some_and(|a| {
            a.walkmesh.rooms.is_empty()
                || a.walkmesh
                    .position_walkable([
                        TELOS_HOLOCALL_PC_POS[0],
                        TELOS_HOLOCALL_PC_POS[1],
                        TELOS_HOLOCALL_PC_POS[2] + 0.3,
                    ])
                    .unwrap_or(false)
        });
        if can_place_pc {
            let orient = [FRAC_PI_2.cos(), FRAC_PI_2.sin(), 0.0];
            if let Some(area) = runner.server.area.as_mut() {
                area.set_position(ObjectId(pc), TELOS_HOLOCALL_PC_POS.map(f32::to_bits), true);
                if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc)) {
                    c.data.object.set_orientation(orient.map(f32::to_bits));
                }
            }
            runner.clear_all_actions(pc, false);
        }
    }
    let speaker_tag: &[u8] = if find_creature_by_tag(runner, TAG_TSF_HOLO).is_some() {
        TAG_TSF_HOLO
    } else {
        b""
    };
    runner.server.dialogue.register_custom_dlg(
        DLG_TSF_HAIL,
        build_tsf_hail_dlg_with_speaker(sponsor, speaker_tag),
    );

    let owner = spawn_or_find_comm_speaker(runner);
    queue_conversation_ignore_range(runner, owner, pc, DLG_TSF_HAIL);
    println!(
        "tsf-dispatch: triggered post-Polar cockpit holocall ({DLG_TSF_HAIL}, sponsor={sponsor:?}, holo={TELOS_HOLOCALL_HOLO_TAG})"
    );
    true
}

// --- Reward, Ability, Skill & Economy Helpers -------------------------------------------------------

fn speaker_int_score(runner: &Runner) -> i32 {
    let Some(exile) = exile_pc(runner) else {
        return 10;
    };
    let Some(c) = runner.creature_of(exile) else {
        return 10;
    };
    // Sum base GFF INT (`abilities[2]`) + equipped implants/gear + active buffs so odd gear totals
    // (e.g. 14 base + 1 implant = 15) are never lost, while still honoring any caller-set
    // `rules.ability_modifiers[3]` (`NW_ABILITY_INT`) modifier.
    let effective = i32::from(crate::torment_philosophy::exile_effective_intelligence(runner));
    let bonus = i32::from(c.data.stats.rules.ability_modifiers[NW_ABILITY_INT]);
    effective.max(10 + bonus.saturating_mul(2))
}

fn speaker_wis_score(runner: &Runner) -> i32 {
    let Some(exile) = exile_pc(runner) else {
        return 10;
    };
    let Some(c) = runner.creature_of(exile) else {
        return 10;
    };
    // Sum base GFF WIS (`abilities[3]`) + equipped implants/gear + active buffs while honoring
    // `rules.ability_modifiers[4]` (`NW_ABILITY_WIS`) with zero INT/WIS index crossover.
    let effective = i32::from(crate::torment_philosophy::exile_effective_wisdom(runner));
    let bonus = i32::from(c.data.stats.rules.ability_modifiers[NW_ABILITY_WIS]);
    effective.max(10 + bonus.saturating_mul(2))
}

fn speaker_computer_use(runner: &mut Runner) -> i32 {
    use tsl_world::rules::Rules as _;
    let Some(exile) = exile_pc(runner) else {
        return 0;
    };
    let has_skills_2da = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(SKILL_COMPUTER_USE) < t.skills.len());
    let rank = if has_skills_2da {
        crate::bench::skill_rank(runner, exile, SKILL_COMPUTER_USE)
    } else {
        crate::bench::rank(runner, exile, SKILL_COMPUTER_USE)
    };
    i32::from(rank)
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        owner,
    );
    if !had_table
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.stats.experience = c.data.stats.experience.saturating_add(xp as u32);
    }
}

fn award_credits(runner: &mut Runner, owner: u32, amount: i32) {
    if amount <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "GiveGoldToCreature",
        &[Value::Object(exile), Value::Int(amount)],
        owner,
    );
    if runner.server.party.table.is_none()
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.gold = c.data.gold.saturating_add(amount as u32);
        runner.server.summary_events.push((1, amount as u32));
    }
}

fn shift_dark_alignment(runner: &mut Runner, owner: u32, pts: i32) {
    if pts <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    ensure_number_global_server(&mut runner.server, "G_PC_Light_Total");
    ensure_number_global_server(&mut runner.server, "G_PC_Dark_Total");
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(ALIGN_DARK),
            Value::Int(pts),
            Value::Int(0),
        ],
        owner,
    );
    // In blank tests without full nwscript defs, mirror the dark shift directly onto `good_evil`.
    if runner.scripts.defs.functions.is_empty()
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.stats.good_evil = c.data.stats.good_evil.saturating_sub(pts as u16);
        let cur_d = get_global(runner, "G_PC_Dark_Total");
        set_global(runner, "G_PC_Dark_Total", cur_d.saturating_add(pts as u8).min(127));
    }
}

fn shift_economy(runner: &mut Runner, d_stab: i16, d_rep: i16, d_exc: i16) {
    crate::phase_d::ensure_globals(runner);
    let e = galactic_economy(runner);
    let clamp = |cur: u8, d: i16| (cur as i16 + d).clamp(0, 100) as u8;
    crate::phase_d::set_global(runner, GLOBAL_REP_STABILITY, clamp(e.republic_stability, d_stab));
    crate::phase_d::set_global(runner, GLOBAL_ECON_REPUBLIC, clamp(e.republic, d_rep));
    crate::phase_d::set_global(runner, GLOBAL_ECON_EXCHANGE, clamp(e.exchange, d_exc));
}

fn set_dispatch_flag_once(runner: &mut Runner, bit: u8) -> bool {
    let cur = get_global(runner, GLOBAL_TSF_DISPATCH_F);
    if (cur & bit) != 0 {
        return false;
    }
    set_global(runner, GLOBAL_TSF_DISPATCH_F, cur | bit);
    true
}

fn has_dispatch_flag(runner: &Runner, bit: u8) -> bool {
    (get_global(runner, GLOBAL_TSF_DISPATCH_F) & bit) != 0
}

fn set_cycle_flag_once(runner: &mut Runner, bit: u8) -> bool {
    let cur = get_global(runner, GLOBAL_TSF_CYCLE_F);
    if (cur & bit) != 0 {
        return false;
    }
    set_global(runner, GLOBAL_TSF_CYCLE_F, cur | bit);
    true
}

fn has_cycle_flag(runner: &Runner, bit: u8) -> bool {
    (get_global(runner, GLOBAL_TSF_CYCLE_F) & bit) != 0
}

// --- Walkmesh & Dynamic Lighting (`202tel` Adjoining TSF Back Offices + Shuttle Hangar) -------------

fn build_3d_aabb_tree(
    faces: &[[u32; 3]],
    verts: &[[f32; 3]],
    indices: &mut [usize],
    out: &mut Vec<tsl_formats::bwm::AabbNode>,
) -> i32 {
    let node_idx = out.len() as i32;
    if indices.is_empty() {
        return -1;
    }
    if indices.len() == 1 {
        let f_idx = indices[0];
        let tri = faces[f_idx];
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for &vi in &tri {
            let v = verts[vi as usize];
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
        min[2] -= 0.5;
        max[2] += 0.5;
        out.push(tsl_formats::bwm::AabbNode {
            min,
            max,
            face: f_idx as i32,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        });
        return node_idx;
    }
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for &f_idx in indices.iter() {
        for &vi in &faces[f_idx] {
            let v = verts[vi as usize];
            for k in 0..3 {
                bmin[k] = bmin[k].min(v[k]);
                bmax[k] = bmax[k].max(v[k]);
            }
        }
    }
    let ext = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
    let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0usize
    } else if ext[1] >= ext[2] {
        1usize
    } else {
        2usize
    };
    indices.sort_by(|&a, &b| {
        let ca = (verts[faces[a][0] as usize][axis]
            + verts[faces[a][1] as usize][axis]
            + verts[faces[a][2] as usize][axis])
            / 3.0;
        let cb = (verts[faces[b][0] as usize][axis]
            + verts[faces[b][1] as usize][axis]
            + verts[faces[b][2] as usize][axis])
            / 3.0;
        ca.total_cmp(&cb)
    });
    out.push(tsl_formats::bwm::AabbNode {
        min: [0.0; 3],
        max: [0.0; 3],
        face: -1,
        unknown: 4,
        split_axis: 0,
        children: [-1, -1],
    });
    let mid = indices.len() / 2;
    let (left_slice, right_slice) = indices.split_at_mut(mid);
    let left = build_3d_aabb_tree(faces, verts, left_slice, out);
    let right = build_3d_aabb_tree(faces, verts, right_slice, out);
    let lmin = out[left as usize].min;
    let lmax = out[left as usize].max;
    let rmin = out[right as usize].min;
    let rmax = out[right as usize].max;
    let min = [lmin[0].min(rmin[0]), lmin[1].min(rmin[1]), lmin[2].min(rmin[2])];
    let max = [lmax[0].max(rmax[0]), lmax[1].max(rmax[1]), lmax[2].max(rmax[2])];
    out[node_idx as usize] = tsl_formats::bwm::AabbNode {
        min,
        max,
        face: -1,
        unknown: 4,
        split_axis: (axis as u32) + 1,
        children: [left, right],
    };
    node_idx
}

/// Appends the 3-zone walkable **TSF HQ Back Offices + Pressurized Vestibule + TSF Patrol Shuttle
/// Hangar** room (`pr_tsf_wing`, centered at `TSF_WING_CENTER = [-120.0, 80.0, 12.9400]`) into
/// `202tel`'s walkmesh (shared by both server `tsl-sim` and client `tsl-render` `Area::load`).
///
/// Builds a single contiguous vertex-welded triangle mesh with exact shared-edge adjacency across
/// all 3 zones (Back Offices `[-129..-111, 67..81]`, Vestibule `[-123..-117, 81..85]`, and
/// Hangar Bay `[-133..-107, 85..107]`) so pathfinding and LOS traverse the entire wing seamlessly!
pub fn append_tsf_back_offices_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case(ROOM_TSF_WING))
    {
        return;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    // Prefer `4` (Stone/Metal Citadel deck) when walkable, else first walkable surface material.
    let mat = if (walkable_mask & (1 << 4)) != 0 {
        4u32
    } else if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        4u32
    };

    let z = TSF_WING_Z;
    let [ox0, ox1] = TSF_OFFICE_X;
    let [oy0, oy1] = TSF_OFFICE_Y;
    let [vx0, vx1] = TSF_VESTIBULE_X;
    let [_vy0, vy1] = TSF_VESTIBULE_Y;
    let [hx0, hx1] = TSF_HANGAR_X;
    let [_hy0, hy1] = TSF_HANGAR_Y;

    // Split each wide rectangle along the exact vestibule X columns `[vx0, vx1]` so every shared
    // boundary edge between Back Offices <-> Vestibule <-> Hangar shares exact vertex indices!
    //
    // Row 0 (y = oy0 = 67): v0(ox0), v1(vx0), v2(vx1), v3(ox1)
    // Row 1 (y = oy1 = 81): v4(ox0), v5(vx0), v6(vx1), v7(ox1)
    // Row 2 (y = vy1 = 85): v8(hx0), v9(vx0), v10(vx1), v11(hx1)
    // Row 3 (y = hy1 = 107): v12(hx0), v13(vx0), v14(vx1), v15(hx1)
    let vertices: Vec<[f32; 3]> = vec![
        [ox0, oy0, z], [vx0, oy0, z], [vx1, oy0, z], [ox1, oy0, z], // 0..3
        [ox0, oy1, z], [vx0, oy1, z], [vx1, oy1, z], [ox1, oy1, z], // 4..7
        [hx0, vy1, z], [vx0, vy1, z], [vx1, vy1, z], [hx1, vy1, z], // 8..11
        [hx0, hy1, z], [vx0, hy1, z], [vx1, hy1, z], [hx1, hy1, z], // 12..15
    ];

    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(14);
    let mut push_quad = |a: u32, b: u32, c: u32, d: u32| {
        // CCW upward-facing (+Z) triangles
        faces.push([a, b, c]);
        faces.push([a, c, d]);
    };
    // Back Offices: 3 quads (west, center, east)
    push_quad(0, 1, 5, 4);
    push_quad(1, 2, 6, 5);
    push_quad(2, 3, 7, 6);
    // Vestibule: 1 center quad welded to Back Offices (5..6) and Hangar (9..10)
    push_quad(5, 6, 10, 9);
    // Hangar Bay: 3 quads (west, center, east)
    push_quad(8, 9, 13, 12);
    push_quad(9, 10, 14, 13);
    push_quad(10, 11, 15, 14);

    let f_cnt = faces.len();
    let materials = vec![mat; f_cnt];
    let normals = vec![[0.0, 0.0, 1.0]; f_cnt];
    let distances = vec![-z; f_cnt];

    // Derive exact face adjacency automatically from reversed directed edges (u -> v vs v -> u).
    let mut adjacency = vec![[-1i32; 3]; f_cnt];
    let mut edges = Vec::new();
    for fi in 0..f_cnt {
        for side in 0..3 {
            let u = faces[fi][side];
            let v = faces[fi][(side + 1) % 3];
            let mut found = -1i32;
            'search: for fj in 0..f_cnt {
                if fj == fi {
                    continue;
                }
                for sj in 0..3 {
                    if faces[fj][sj] == v && faces[fj][(sj + 1) % 3] == u {
                        found = (fj * 3 + sj) as i32;
                        break 'search;
                    }
                }
            }
            adjacency[fi][side] = found;
            if found < 0 {
                edges.push(tsl_formats::bwm::PerimeterEdge {
                    edge: (fi * 3 + side) as u32,
                    transition: -1,
                });
            }
        }
    }
    let perimeters = vec![edges.len() as u32];
    let mut all_indices: Vec<usize> = (0..f_cnt).collect();
    let mut aabbs = Vec::with_capacity(f_cnt * 2);
    let aabb_root = build_3d_aabb_tree(&faces, &vertices, &mut all_indices, &mut aabbs) as u32;

    let wm = tsl_formats::bwm::Walkmesh {
        mesh_type: tsl_formats::bwm::AREA_MESH,
        use_positions: [[0.0; 3]; 2],
        world_use_positions: [[0.0; 3]; 2],
        position: [0.0; 3],
        vertices,
        faces,
        materials,
        normals,
        distances,
        aabbs,
        aabb_root,
        adjacency,
        edges,
        perimeters,
    };
    walkmesh.rooms.push(tsl_walkmesh::Room {
        model: tsl_formats::ResRef::new(ROOM_TSF_WING),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

/// Atmospheric Citadel Station lighting for the `202tel` TSF Back Offices, portal, and Shuttle Hangar.
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    if !module.eq_ignore_ascii_case("202tel") {
        return Vec::new();
    }
    vec![
        // Subtle cyan TSF clearance beacon at the far-west corridor access bulkhead
        PhaseALight {
            position: [TSF_PORTAL_POS[0], TSF_PORTAL_POS[1] - 0.6, TSF_PORTAL_POS[2] + 2.4],
            colour: [0.34, 0.78, 0.98],
            radius: 6.5,
        },
        // Warm Citadel overhead key light in TSF HQ Back Offices (Officer Korr's Dispatch Desk)
        PhaseALight {
            position: [TSF_KORR_POS[0] - 1.2, TSF_KORR_POS[1] - 0.8, TSF_WING_Z + 3.4],
            colour: [0.96, 0.86, 0.72],
            radius: 12.0,
        },
        // Crisp cyan holographic glow over the central TSF Orbital Operations Terminal
        PhaseALight {
            position: [TSF_OPSTERM_POS[0], TSF_OPSTERM_POS[1], TSF_WING_Z + 2.2],
            colour: [0.28, 0.84, 1.00],
            radius: 9.5,
        },
        // TSF Shuttle Hangar central gantry amber flood
        PhaseALight {
            position: [-120.0, 95.0, TSF_WING_Z + 6.8],
            colour: [1.00, 0.78, 0.48],
            radius: 18.0,
        },
        // North orbital magnetic containment bay cyan wash
        PhaseALight {
            position: [-120.0, 105.5, TSF_WING_Z + 4.5],
            colour: [0.22, 0.76, 1.00],
            radius: 16.0,
        },
    ]
}

// --- Entity Spawners & Module Hooks -----------------------------------------------------------------

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn spawn_placeable(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    name: &str,
    appearance: u32,
    pos: [f32; 3],
    bearing: f32,
    usable: bool,
    on_used: &str,
    conversation: &str,
    strip_collision: bool,
) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        // Refresh label/scripts on re-entry (e.g. once PR_TSF_HAIL_DONE flips 0 -> 1!)
        if let Some(Thing::Placeable(p)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(existing)))
        {
            p.loc_name = tsl_world::loc::Loc {
                strref: u32::MAX,
                strings: vec![(0, name.as_bytes().to_vec())],
                fetched: false,
            };
            p.useable = u32::from(usable);
            p.scripts[12] = on_used.as_bytes().to_vec();
            p.conversation = resref16(conversation);
        }
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = appearance;
    p.object.set_position(pos.map(f32::to_bits), false);
    // KOTOR II placeable orientation vector is local +Y rotated by `bearing` = `(-sin b, cos b, 0)`.
    p.object
        .set_orientation([-bearing.sin(), bearing.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.object.plot = 1;
    p.useable = u32::from(usable);
    p.has_inventory = 0;
    p.is_static = u32::from(!usable);
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !on_used.is_empty() {
        p.scripts[12] = on_used.as_bytes().to_vec();
    }
    p.conversation = resref16(conversation);

    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        if strip_collision {
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
            area.statics.retain(|s| s.id != id.0);
            area.walkmeshes.remove(&id);
        } else {
            let resman = &runner.server.resman;
            let read_file =
                |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
            area.place_placeable(p, &runner.server.rules, &read_file);
        }
    }
    (id.0, true)
}

fn spawn_npc(
    runner: &mut Runner,
    tag: &[u8],
    name: &str,
    appearance: u16,
    gender: u8,
    dlg: &str,
    pos: [f32; 3],
    yaw: f32,
) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut cr = tsl_world::Creature::new(id);
    cr.object.tag = tag.to_vec();
    cr.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
        fetched: false,
    };
    cr.stats.is_pc = 0;
    cr.player_created = 0;
    cr.party_member = 0;
    cr.commandable = 1;
    cr.stats.interruptable = 1;
    cr.stats.appearance_type = appearance;
    cr.appearance.appearance_type = appearance;
    cr.stats.gender = gender;
    cr.stats.faction = FACTION_STANDARD_NEUTRAL;
    cr.stats.good_evil = 62;
    cr.stats.base_alignment = 62;
    cr.stats.race = 6;
    cr.stats.head = 1;
    cr.stats.duplicating_head = 0xff;
    cr.multiplier_set = 0;
    cr.stats.abilities = [12, 14, 15, 14, 12, 14];
    cr.stats.rules.ability_modifiers = [1, 2, 1, 2, 2, 2];
    cr.stats.rules.class_count = 1;
    cr.stats.rules.classes[0].class = 0;
    cr.stats.rules.classes[0].level = 8;
    cr.object.plot = 1;
    cr.object.max_hp = 180;
    cr.object.current_hp = 180;
    cr.current_hit_points_read = 180;
    cr.stats.conversation = resref16(dlg);
    cr.object.set_position(pos.map(f32::to_bits), false);
    let orient = [yaw.cos(), yaw.sin(), 0.0];
    cr.object.set_orientation(orient.map(f32::to_bits));
    for slot in &mut cr.scripts {
        slot.clear();
    }
    cr.scripts[7] = b"k_hen_dialogue01".to_vec();

    runner.server.register_creature(cr, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

fn spawn_or_find_tsf_holo(runner: &mut Runner) -> u32 {
    let (id, _) = spawn_npc(
        runner,
        TAG_TSF_HOLO,
        "Officer Mei-Lin Korr (TSF Orbital Dispatch)",
        OFFICER_MEILIN_KORR_RIG_SPEC.retail_appearance_row,
        1,
        DLG_TSF_HAIL,
        TELOS_HOLOCALL_POS,
        -FRAC_PI_2, // facing South toward the Exile with the forward cockpit viewport behind her
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        c.data.hologram = 1;
    }
    id
}

fn spawn_or_find_comm_speaker(runner: &mut Runner) -> u32 {
    spawn_placeable(
        runner,
        TAG_TSF_COMM_SPEAKER,
        "plc_invisobj",
        "Officer Mei-Lin Korr (TSF Orbital Dispatch)",
        PLC_APP_INVISIBLE,
        EBO_COMM_SPEAKER_POS,
        -FRAC_PI_2,
        false,
        "",
        DLG_TSF_HAIL,
        true,
    )
    .0
}

fn teleport_party_to(runner: &mut Runner, pos: [f32; 3], facing_rad: f32) {
    let orient = [facing_rad.cos(), facing_rad.sin(), 0.0];
    let members: Vec<u32> = runner.server.party.creatures.clone();
    for (idx, cid) in members.into_iter().enumerate() {
        let offset = match idx {
            0 => [0.0, 0.0, 0.0],
            1 => [-1.05, -0.75, 0.0],
            _ => [1.05, -0.75, 0.0],
        };
        let p = [pos[0] + offset[0], pos[1] + offset[1], pos[2]];
        if let Some(area) = runner.server.area.as_mut() {
            area.set_position(ObjectId(cid), p.map(f32::to_bits), true);
            if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(cid)) {
                c.data.object.set_orientation(orient.map(f32::to_bits));
            }
        }
        runner.clear_all_actions(cid, false);
    }
}

fn queue_conversation(runner: &mut Runner, owner: u32, pc: u32, dlg_resref: &str) {
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(owner, "ActionStartConversation", &args, None);
}

fn queue_conversation_ignore_range(runner: &mut Runner, owner: u32, pc: u32, dlg_resref: &str) {
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(1), // bIgnoreStartRange = TRUE (cockpit holocall starts immediately)
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(owner, "ActionStartConversation", &args, None);
}

/// Registers all dynamic TSF Dispatch dialogues for the current campaign state (reactive to
/// `TelosSponsor`, `PR_TSF_HAIL_DONE`, `PR_CIT_TSF_OPEN`, `PR_TSF_PATROL_Q`, and signed `PR_REP_*`).
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let _ = crate::faction_bridge::poll_and_sync(runner);
    let status = dispatch_status(&runner.server);
    let orb = crate::citadel_orbital::read_orbital_state(runner);
    let hail_speaker: &[u8] = if find_creature_by_tag(runner, TAG_TSF_HOLO).is_some() {
        TAG_TSF_HOLO
    } else {
        b""
    };
    let dossier_summary = crate::faction_bridge::format_faction_dossier_summary(runner);
    let dossier_dlg = crate::faction_bridge::build_faction_dossier_dlg(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(crate::faction_bridge::DLG_FACTION_DOSSIER, dossier_dlg);
    d.register_custom_dlg(
        DLG_TSF_HAIL,
        build_tsf_hail_dlg_with_speaker(status.sponsor, hail_speaker),
    );
    d.register_custom_dlg(DLG_TSF_PORTAL, build_portal_dlg());
    d.register_custom_dlg(
        DLG_TSF_KORR,
        build_korr_office_dlg_with_orbital(status, orb.prosperity, orb.tsf_ops_completed),
    );
    d.register_custom_dlg(
        DLG_TSF_OPSTERM,
        build_ops_terminal_dlg_with_dossier(status, &dossier_summary),
    );
    d.register_custom_dlg(DLG_TSF_HANGAR, build_hangar_terminal_dlg(status));
    d.register_custom_dlg(DLG_TSF_DECK, build_deck_officer_dlg(status));
}

/// Ensures all `003ebo` / `202tel` TSF Dispatch hooks, walkmesh room, portal, Back Offices NPCs,
/// and Hangar terminals are registered and spawned cleanly. 100% idempotent across reloads.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let _ = crate::cut_the_threads::ensure_module_hooks(runner);
    register_dialogues(runner);
    let module = active_module_lower(runner);
    let mut spawned = 0usize;

    if module == "003ebo" && crate::dialogue::running(runner).is_none() {
        let _ = cleanup_telos_holocall(runner);
    }

    if module == "202tel" {
        if let Some(area) = runner.server.area.as_mut() {
            append_tsf_back_offices_walkmesh(&mut area.walkmesh);
        }
        let open = is_tsf_hangar_unlocked(&runner.server);
        let portal_label = if open {
            "TSF HQ Back Offices & Shuttle Hangar"
        } else {
            "TSF Service Bulkhead [Sealed - Freight Staging]"
        };
        if spawn_placeable(
            runner,
            TAG_TSF_PORTAL,
            TPL_TSF_PORTAL_ARCH,
            portal_label,
            PLC_APP_COMP_PANEL,
            TSF_PORTAL_POS,
            -FRAC_PI_2,
            true,
            S_OBJ_PORTAL_USE,
            DLG_TSF_PORTAL,
            false,
        )
        .1
        {
            spawned += 1;
        }
        // Visual architecture shell for the adjoining Back Offices + TSF Shuttle Hangar
        if spawn_placeable(
            runner,
            TAG_TSF_WING_SHELL,
            TPL_TSF_BACK_OFFICES,
            "TSF Operations Wing & Shuttle Hangar",
            PLC_APP_COMP_DARK,
            TSF_WING_CENTER,
            0.0,
            false,
            "",
            "",
            true,
        )
        .1
        {
            spawned += 1;
        }
        // Exit bulkhead back to `202tel01` far-west corridor
        if spawn_placeable(
            runner,
            TAG_TSF_EXIT,
            "plc_comppnl",
            "Return to Entertainment 081 Promenade",
            PLC_APP_COMP_PANEL,
            TSF_WING_EXIT_POS,
            FRAC_PI_2,
            true,
            S_OBJ_EXIT_USE,
            "",
            false,
        )
        .1
        {
            spawned += 1;
        }
        // Central TSF Orbital Operations Terminal
        if spawn_placeable(
            runner,
            TAG_TSF_OPSTERM,
            "plc_comppnl_b",
            "TSF Orbital Operations Terminal",
            PLC_APP_COMP_DARK,
            TSF_OPSTERM_POS,
            -FRAC_PI_2,
            true,
            S_OBJ_OPS_USE,
            DLG_TSF_OPSTERM,
            false,
        )
        .1
        {
            spawned += 1;
        }
        // Hangar Bay Patrol Shuttle Launch Terminal
        if spawn_placeable(
            runner,
            TAG_TSF_HANGAR,
            "plc_comppnl",
            "TSF Shuttle Hangar Launch Terminal",
            PLC_APP_COMP_PANEL,
            TSF_HANGAR_TERM_POS,
            -FRAC_PI_2,
            true,
            S_OBJ_HGR_USE,
            DLG_TSF_HANGAR,
            false,
        )
        .1
        {
            spawned += 1;
        }
        // Officer Mei-Lin Korr at her TSF Orbital Dispatch command desk
        if spawn_npc(
            runner,
            TAG_TSF_KORR,
            OFFICER_MEILIN_KORR_RIG_SPEC.display_name,
            OFFICER_MEILIN_KORR_RIG_SPEC.retail_appearance_row,
            1,
            DLG_TSF_KORR,
            TSF_KORR_POS,
            -2.35, // facing South-West toward the Ops floor entry
        )
        .1
        {
            spawned += 1;
        }
        // TSF Flight Deck Officer in the adjoining Shuttle Hangar
        if spawn_npc(
            runner,
            TAG_TSF_DECK,
            "TSF Flight Deck Chief",
            APP_TSF_OFFICER_MAL_02,
            0,
            DLG_TSF_DECK,
            TSF_DECK_OFFICER_POS,
            -0.78, // facing South-East toward incoming personnel
        )
        .1
        {
            spawned += 1;
        }
    }

    spawned
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

/// Dispatches `OnUsed` object scripts for `202tel` TSF Back Office & Hangar interactables.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, object: u32) -> bool {
    let Some(pc) = exile_pc(runner) else {
        return false;
    };
    match name {
        S_OBJ_PORTAL_USE => {
            register_dialogues(runner);
            queue_conversation(runner, object, pc, DLG_TSF_PORTAL);
            true
        }
        S_OBJ_EXIT_USE => {
            teleport_party_to(runner, TSF_PROMENADE_RETURN, -FRAC_PI_2);
            true
        }
        S_OBJ_OPS_USE => {
            register_dialogues(runner);
            queue_conversation(runner, object, pc, DLG_TSF_OPSTERM);
            true
        }
        S_OBJ_HGR_USE => {
            register_dialogues(runner);
            queue_conversation(runner, object, pc, DLG_TSF_HANGAR);
            true
        }
        _ => false,
    }
}

/// Dispatches custom dialogue conditionals and action scripts (`dialogue::run_vm`).
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    object: u32,
) -> Option<Option<i32>> {
    match name {
        // --- Conditionals ---
        S_CHK_INT15 => Some(Some(i32::from(speaker_int_score(runner) >= 15))),
        S_CHK_COMP10 => Some(Some(i32::from(speaker_computer_use(runner) >= 10))),
        S_CHK_OPEN => Some(Some(i32::from(is_tsf_hangar_unlocked(&runner.server)))),
        S_CHK_LOCKED => Some(Some(i32::from(!is_tsf_hangar_unlocked(&runner.server)))),
        S_CHK_P0 => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_PATROL_Q) == 0))),
        S_CHK_P1 => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_PATROL_Q) == 1))),
        S_CHK_P1_PEND => Some(Some(i32::from(
            get_global(runner, GLOBAL_TSF_PATROL_Q) == 1
                && !is_patrol_warrant_sortie_completed(&runner.server, 1),
        ))),
        S_CHK_P1_RDY => Some(Some(i32::from(
            get_global(runner, GLOBAL_TSF_PATROL_Q) == 1
                && is_patrol_warrant_sortie_completed(&runner.server, 1),
        ))),
        S_CHK_P2 => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_PATROL_Q) == 2))),
        S_CHK_P3 => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_PATROL_Q) == 3))),
        S_CHK_P2_PEND => Some(Some(i32::from(
            get_global(runner, GLOBAL_TSF_PATROL_Q) == 3
                && !is_patrol_warrant_sortie_completed(&runner.server, 2),
        ))),
        S_CHK_P2_RDY => Some(Some(i32::from(
            get_global(runner, GLOBAL_TSF_PATROL_Q) == 3
                && is_patrol_warrant_sortie_completed(&runner.server, 2),
        ))),
        S_CHK_P4 => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_PATROL_Q) >= 4))),
        S_CHK_HAIL_DS => Some(Some(i32::from(has_dispatch_flag(runner, FLAG_HAIL_DARK)))),
        S_CHK_HAIL_INT => Some(Some(i32::from(has_dispatch_flag(runner, FLAG_HAIL_INT15)))),
        S_CHK_HAIL_PURP => Some(Some(i32::from(has_dispatch_flag(runner, FLAG_HAIL_PURPLE)))),
        S_CHK_NO_CMP_B => Some(Some(i32::from(
            speaker_computer_use(runner) >= 10 && !has_dispatch_flag(runner, FLAG_OPS_COMP_BONUS),
        ))),
        S_CHK_KORR_WIS => Some(Some(i32::from(
            speaker_wis_score(runner) >= 14 && !has_cycle_flag(runner, FLAG_KORR_WIS_CYCLE),
        ))),
        S_CHK_KORR_INT => Some(Some(i32::from(
            speaker_int_score(runner) >= 15 && !has_cycle_flag(runner, FLAG_KORR_INT_CYCLE),
        ))),

        // --- Post-Polar Hail Actions ---
        S_ACT_HAIL_CLR => {
            mark_hail_cleared(runner);
            Some(None)
        }
        S_ACT_HAIL_INT => {
            mark_hail_cleared(runner);
            if set_dispatch_flag_once(runner, FLAG_HAIL_INT15) {
                award_xp(runner, object, 150);
                signed_rep_add(runner, GLOBAL_REP_TSF, 2);
            }
            Some(None)
        }
        S_ACT_HAIL_DS => {
            mark_hail_cleared(runner);
            if set_dispatch_flag_once(runner, FLAG_HAIL_DARK) {
                shift_dark_alignment(runner, object, 4);
                signed_rep_add(runner, GLOBAL_REP_TSF, -4);
            }
            Some(None)
        }
        S_ACT_HAIL_PURP => {
            mark_hail_cleared(runner);
            if set_dispatch_flag_once(runner, FLAG_HAIL_PURPLE) {
                award_undivided_alignment(runner, 1);
            }
            Some(None)
        }
        S_ACT_ASK_CIT => {
            set_dispatch_flag_once(runner, FLAG_ASKED_CITIZEN);
            Some(None)
        }
        S_ACT_ASK_SPN => {
            set_dispatch_flag_once(runner, FLAG_ASKED_SPONSOR);
            Some(None)
        }
        S_ACT_HAIL_WARM => {
            mark_hail_cleared(runner);
            if set_dispatch_flag_once(runner, FLAG_HAIL_XP_PAID) {
                award_xp(runner, object, 250);
                signed_rep_add(runner, GLOBAL_REP_TSF, 3);
            }
            Some(None)
        }
        S_ACT_HAIL_COLD => {
            mark_hail_cleared(runner);
            if set_dispatch_flag_once(runner, FLAG_HAIL_XP_PAID) {
                award_xp(runner, object, 250);
            }
            Some(None)
        }

        // --- `202tel` Back Offices & Shuttle Hangar Actions ---
        S_ACT_ENTER_WING => {
            if is_tsf_hangar_unlocked(&runner.server) {
                if let Some(area) = runner.server.area.as_mut() {
                    append_tsf_back_offices_walkmesh(&mut area.walkmesh);
                }
                teleport_party_to(runner, TSF_WING_ENTRY_POS, FRAC_PI_2);
            }
            Some(None)
        }
        S_ACT_EXIT_WING => {
            teleport_party_to(runner, TSF_PROMENADE_RETURN, -FRAC_PI_2);
            Some(None)
        }
        S_ACT_TOPO_READ => {
            if set_dispatch_flag_once(runner, FLAG_TOPO_BRIEFED) {
                award_xp(runner, object, 100);
            }
            Some(None)
        }
        S_ACT_OPS_CMP => {
            if set_dispatch_flag_once(runner, FLAG_OPS_COMP_BONUS) {
                award_xp(runner, object, 200);
                signed_rep_add(runner, GLOBAL_REP_TSF, 4);
                signed_rep_add(runner, GLOBAL_REP_EXCH, -3);
                shift_economy(runner, 2, 2, -2);
            }
            Some(None)
        }
        S_ACT_PAT1_ACC => {
            if get_global(runner, GLOBAL_TSF_PATROL_Q) == 0 {
                set_global(runner, GLOBAL_TSF_PATROL_Q, TsfPatrolStage::Warrant1Active as u8);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_PAT1_FIN => {
            complete_patrol_warrant(runner, object, 1);
            Some(None)
        }
        S_ACT_PAT2_ACC => {
            if get_global(runner, GLOBAL_TSF_PATROL_Q) == 2 {
                set_global(runner, GLOBAL_TSF_PATROL_Q, TsfPatrolStage::Warrant2Active as u8);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_PAT2_FIN => {
            complete_patrol_warrant(runner, object, 2);
            Some(None)
        }
        S_ACT_LAUNCH_FR => {
            if is_tsf_hangar_unlocked(&runner.server) {
                PENDING_CITADEL_TSF_LAUNCH.store(LAUNCH_HANGAR_FREE_ROAM, Ordering::Release);
            }
            Some(None)
        }
        S_ACT_LAUNCH_P1 => {
            if is_tsf_hangar_unlocked(&runner.server) {
                if get_global(runner, GLOBAL_TSF_PATROL_Q) == 0 {
                    set_global(runner, GLOBAL_TSF_PATROL_Q, TsfPatrolStage::Warrant1Active as u8);
                }
                PENDING_CITADEL_TSF_LAUNCH.store(LAUNCH_PATROL_WARRANT_1, Ordering::Release);
            }
            Some(None)
        }
        S_ACT_LAUNCH_P2 => {
            if is_tsf_hangar_unlocked(&runner.server) {
                if get_global(runner, GLOBAL_TSF_PATROL_Q) == 2 {
                    set_global(runner, GLOBAL_TSF_PATROL_Q, TsfPatrolStage::Warrant2Active as u8);
                }
                PENDING_CITADEL_TSF_LAUNCH.store(LAUNCH_PATROL_WARRANT_2, Ordering::Release);
            }
            Some(None)
        }
        S_ACT_KORR_WIS => {
            if speaker_wis_score(runner) >= 14 && set_cycle_flag_once(runner, FLAG_KORR_WIS_CYCLE) {
                award_xp(runner, object, 150);
                signed_rep_add(runner, GLOBAL_REP_TSF, 2);
            }
            Some(None)
        }
        S_ACT_KORR_INT => {
            if speaker_int_score(runner) >= 15 && set_cycle_flag_once(runner, FLAG_KORR_INT_CYCLE) {
                award_xp(runner, object, 175);
                signed_rep_add(runner, GLOBAL_REP_TSF, 3);
                signed_rep_add(runner, GLOBAL_REP_REPUB, 2);
            }
            Some(None)
        }
        S_ACT_HOLO_END => {
            let _ = cleanup_telos_holocall(runner);
            Some(None)
        }
        _ => None,
    }
}

/// Marks the Post-Polar TSF Orbital Dispatch Hail cleared (`PR_TSF_HAIL_DONE = 1`,
/// `PR_CIT_TSF_OPEN = 1`) and refreshes `202tel` portal/dialogues if currently loaded.
pub fn mark_hail_cleared(runner: &mut Runner) {
    set_global(runner, GLOBAL_TSF_HAIL_DONE, 1);
    set_global(runner, GLOBAL_CIT_TSF_OPEN, 1);
    if active_module_lower(runner) == "202tel" {
        ensure_module_hooks(runner);
    }
}

/// Completes a TSF Anti-Smuggling Orbital Patrol Warrant (`warrant == 1` or `2`), callable both
/// from the TSF Operations Terminal / Officer Korr debrief and by `@citadel-grid` after a live
/// orbital interdiction sortie. Strictly idempotent!
pub fn complete_patrol_warrant(runner: &mut Runner, owner: u32, warrant: u8) -> bool {
    ensure_globals(runner);
    if !is_patrol_warrant_sortie_completed(&runner.server, warrant) {
        return false;
    }
    let cur = get_global(runner, GLOBAL_TSF_PATROL_Q);
    match warrant {
        1 if cur == TsfPatrolStage::Warrant1Active as u8 => {
            set_global(runner, GLOBAL_TSF_PATROL_Q, TsfPatrolStage::Warrant1Done as u8);
            signed_rep_add(runner, GLOBAL_REP_TSF, 12);
            signed_rep_add(runner, GLOBAL_REP_EXCH, -8);
            signed_rep_add(runner, GLOBAL_REP_REPUB, 6);
            shift_economy(runner, 4, 4, -5);
            award_credits(runner, owner, 600);
            award_xp(runner, owner, 450);
            register_dialogues(runner);
            true
        }
        2 if cur == TsfPatrolStage::Warrant2Active as u8 => {
            set_global(runner, GLOBAL_TSF_PATROL_Q, TsfPatrolStage::Warrant2Done as u8);
            signed_rep_add(runner, GLOBAL_REP_TSF, 15);
            signed_rep_add(runner, GLOBAL_REP_EXCH, -10);
            signed_rep_add(runner, GLOBAL_REP_REPUB, 8);
            shift_economy(runner, 6, 5, -7);
            award_credits(runner, owner, 1000);
            award_xp(runner, owner, 650);
            register_dialogues(runner);
            true
        }
        _ => false,
    }
}

// --- Pure-ASCII KOTOR II Dialogue Construction Helpers ----------------------------------------------

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn default_camera() -> Camera {
    Camera {
        listener: Vec::new(),
        angle: 0,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect: -1,
    }
}

fn holocall_camera() -> Camera {
    Camera {
        listener: Vec::new(),
        // Angle 1 = speaker over-the-shoulder framing looking from the Exile toward Officer
        // Mei-Lin Korr's glowing cyan hologram with the forward cockpit viewport directly behind.
        angle: 1,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect: -1,
    }
}

fn rlink(index: u32) -> Link {
    Link {
        active: [0; 16],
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

fn clink(index: u32, active: &str) -> Link {
    Link {
        active: res(active),
        ..rlink(index)
    }
}

fn entry_node(text: &str, script: &str, replies: Vec<Link>) -> Node {
    let link_count = replies.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: 0,
        delay_source: 0,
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
        camera: default_camera(),
        links: replies,
        link_count,
        source: 0,
    }
}

fn entry_node_vo(text: &str, script: &str, vo_resref: &str, replies: Vec<Link>) -> Node {
    let mut node = entry_node(text, script, replies);
    node.no_vo = 0;
    node.sound = res(vo_resref);
    node.sound_exists = 1;
    node.wait_flags = 2;
    node
}

fn reply_node(text: &str, script: &str, entries: Vec<Link>) -> Node {
    let link_count = entries.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: 0,
        delay_source: 0,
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
        camera: default_camera(),
        links: entries,
        link_count,
        source: 0,
    }
}

fn wrap_dlg(starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let cycle = angle_cycle(&[0; 16]);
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
        entry_count: entries.len() as u32,
        entries,
        entries_allocated: true,
        reply_count: replies.len() as u32,
        replies,
        replies_allocated: true,
        starting_count: starting.len() as u32,
        starting,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

// --- 1. Post-Polar *Ebon Hawk* Orbital Dispatch Hail (`pr_tsf_hail`) --------------------------------

/// Builds Officer Mei-Lin Korr's Post-Polar *Ebon Hawk* stolen-vessel orbital transponder hail
/// (`pr_tsf_hail`), dynamically reactive to whether the Exile backed Chodo Habat or Jana Lorso.
/// Uses fallback `speaker = ""` when no hologram creature is mounted (zero `GetSpeaker` aborts).
pub fn build_tsf_hail_dlg(sponsor: TelosSponsor) -> Dlg {
    build_tsf_hail_dlg_with_speaker(sponsor, b"")
}

/// Builds Officer Mei-Lin Korr's Post-Polar Telos takeoff cockpit holocall dialogue (`pr_tsf_hail`)
/// with explicit speaker tag binding (`b"pr_tsf_holo"` when hologram is spawned, else `b""`
/// fallback), holocall speaker camera framing, and automatic teardown on both normal close
/// (`end_conversation`) and Escape abort (`end_abort`).
pub fn build_tsf_hail_dlg_with_speaker(sponsor: TelosSponsor, speaker_tag: &[u8]) -> Dlg {
    let leader = sponsor.leader_name();
    let owner_phrase = sponsor.shuttle_owner_phrase();
    let sponsor_aside = match sponsor {
        TelosSponsor::Ithorians => "Habat's aides are still drafting the docking voucher",
        TelosSponsor::Czerka => "Lorso's office never forgets who pays for the fuel",
    };

    let hub_links = vec![rlink(5), rlink(6), rlink(7), rlink(8), rlink(9)];

    let e1_text = format!(
        "That explains a flagged hull leaving the polar cap at full burn. Officer Mei-Lin Korr -- Warrant 126-B is cleared, and {leader} logged a Module 126 pass for {owner_phrase} bay."
    );
    let e2_text = format!(
        "Biometrics matched past the ionosphere, but regs require a verbal purge for Warrant 126-B. Officer Mei-Lin Korr -- cleared, and {leader} opened {owner_phrase} Module 126 shuttle bay."
    );
    let e3_text = format!(
        "Save threats for the Exchange; I track forty lanes without bargaining. Officer Mei-Lin Korr -- Warrant 126-B is cleared, and {leader} opened {owner_phrase} Module 126 shuttles."
    );
    let e4_text = format!(
        "Officer Mei-Lin Korr, Citadel Dispatch -- Warrant 126-B is purged and your departure lane is green. {leader} also logged a Module 126 shuttle pass for {owner_phrase} bay."
    );
    let e6_text = format!(
        "Oh, you will next time you dock -- {sponsor_aside}; surface-charter clearances route straight through TSF Traffic Control once signed."
    );

    let entries = vec![
        // E0: Flagged stolen vessel hitting Citadel orbital sensor/transponder range (FROZEN `pr_tel_vo_kor01`)
        entry_node_vo(
            "[Static breaks across the Ebon Hawk's comm array, sharpening into a crisp, composed voice] Unidentified freighter ascending from Telos polar vector -- hold course. Citadel Orbital Control has your hull transponder flagged under TSF Impound Warrant 126-B: stolen vessel, last logged departing Docking Module 126 without clearance. Identify yourself before I scramble patrol cutters.",
            "",
            "pr_tel_vo_kor01",
            vec![
                rlink(0),
                rlink(1),
                clink(2, S_CHK_INT15),
                rlink(3),
                rlink(4),
            ],
        ),
        // E1: Standard recovery reply -> clears flag + reveals reactive Chodo Habat / Jana Lorso shuttle authorization
        entry_node(&e1_text, S_ACT_HAIL_CLR, hub_links.clone()),
        // E2: High-INT [Intelligence 15] reply -> respectful candor + clears flag + sponsor authorization
        entry_node(&e2_text, S_ACT_HAIL_INT, hub_links.clone()),
        // E3: Brutal/Judgmental Dark Side reply -> calm steel + clears flag + sponsor authorization
        entry_node(&e3_text, S_ACT_HAIL_DS, hub_links.clone()),
        // E4: Undivided (Purple) reply -> sharp recognition + clears flag + sponsor authorization
        entry_node(&e4_text, S_ACT_HAIL_PURP, hub_links.clone()),
        // E5: Reply to "Why is the TSF informing me about the decisions of its citizens?" (FROZEN `pr_tel_vo_kor02`)
        entry_node_vo(
            "Because nothing drops through Telos's atmospheric shield grid without crossing my console first. Private bargains belong to citizens; descent vectors, transponder unlocks, and docking-bay flight plans belong to TSF Traffic Control. The minute a sponsor authorizes a shuttle voucher, it hits orbital dispatch before the fuel clamps are even off. I'm just saving you a wasted argument with customs.",
            S_ACT_ASK_CIT,
            "pr_tel_vo_kor02",
            vec![rlink(6), rlink(7), rlink(8), rlink(9)],
        ),
        // E6: Reply to "Why didn't I hear this from Chodo Habat / Jana Lorso directly?"
        entry_node(&e6_text, S_ACT_ASK_SPN, vec![rlink(5), rlink(7), rlink(8), rlink(9)]),
        // E7: Lore bridge to 202tel TSF HQ Back Offices & Shuttle Hangar
        entry_node(
            "Entertainment Module 081, down the west service corridor behind Grenn's desk. It's the sole hub linking 082 and Docking 126, and I've cleared the crates off your security hold.",
            "",
            vec![rlink(5), rlink(6), rlink(8), rlink(9)],
        ),
        // E8: Warm departure close -> sets PR_TSF_HAIL_DONE=1, PR_CIT_TSF_OPEN=1, +250 XP, +3 PR_REP_TSF (FROZEN `pr_tel_vo_kor03`)
        entry_node_vo(
            "Transponder green, departure corridor clear. Keep your nose clean out there -- and if you want patrol work or shuttle hangar clearance, my desk is past the west service corridor in Entertainment 081. Citadel Dispatch out.",
            S_ACT_HAIL_WARM,
            "pr_tel_vo_kor03",
            vec![],
        ),
        // E9: Curt departure close -> sets PR_TSF_HAIL_DONE=1, PR_CIT_TSF_OPEN=1, +250 XP
        entry_node(
            "Departure corridor is yours and Warrant 126-B is purged. Our west passage in Entertainment 081 stays logged open to your ID if you want patrol work.",
            S_ACT_HAIL_COLD,
            vec![],
        ),
    ];

    let ask_sponsor_reply = format!("Why didn't I hear this from {leader} directly?");

    let replies = vec![
        // R0: Standard recovery report
        reply_node(
            "This is the Ebon Hawk's rightful owner. I tracked the ship to the polar region and took it back.",
            "",
            vec![rlink(1)],
        ),
        // R1: Dry pragmatic recovery report
        reply_node(
            "Call off your cutters, Control. Whoever stole my ship out of Docking 126 lost it in the polar wastes.",
            "",
            vec![rlink(1)],
        ),
        // R2: High-INT [Intelligence 15] analytical deduction grounded in Docking 126 impound telemetry
        reply_node(
            "[Intelligence 15] Your sensor board matched my biometric lock against Docking 126 impound logs the second my transponder cleared the polar cap.",
            "",
            vec![rlink(2)],
        ),
        // R3: Brutal / Judgmental Dark Side reaction
        reply_node(
            "[Dark Side] Scramble your cutters if you want to file salvage reports. TSF lost my ship inside its own bay; I settled it myself.",
            "",
            vec![rlink(3)],
        ),
        // R4: Undivided / Purple conviction reaction
        reply_node(
            "[Undivided] That warrant expired when I took the ship back from the polar plateau. Clear the lock or try to hold me -- I'm leaving orbit either way.",
            "",
            vec![rlink(4)],
        ),
        // R5: Required Exile Inquiry #1
        reply_node(
            "Why is the TSF informing me about the decisions of its citizens?",
            "",
            vec![rlink(5)],
        ),
        // R6: Required Exile Inquiry #2 (reactive to Chodo Habat / Jana Lorso)
        reply_node(&ask_sponsor_reply, "", vec![rlink(6)]),
        // R7: Lore inquiry unlocking knowledge of 202tel Back Offices & Hangar
        reply_node(
            "Where are you hailing from? I didn't see an Orbital Control deck inside Lieutenant Grenn's precinct.",
            "",
            vec![rlink(7)],
        ),
        // R8: Warm sign-off
        reply_node(
            "Understood, Officer Korr. Thanks for clearing the transponder -- I'll stop by Entertainment 081 when I'm back on Citadel.",
            "",
            vec![rlink(8)],
        ),
        // R9: Curt / guarded sign-off
        reply_node(
            "Logged. Keep your patrol cutters clear of my departure vector.",
            "",
            vec![rlink(9)],
        ),
    ];

    let mut dlg = wrap_dlg(vec![rlink(0)], entries, replies);
    for entry in &mut dlg.entries {
        entry.speaker = speaker_tag.to_vec();
        entry.camera = holocall_camera();
    }
    dlg.end_conversation = res(S_ACT_HOLO_END);
    dlg.end_abort = res(S_ACT_HOLO_END);
    dlg
}

// --- 2. `202tel` Far-West Corridor Access Portal (`pr_tsf_portal`) ----------------------------------

pub fn build_portal_dlg() -> Dlg {
    let entries = vec![
        // E0: Unlocked (PR_TSF_HAIL_DONE >= 1 / PR_CIT_TSF_OPEN >= 1)
        entry_node(
            "[TSF Service Bulkhead -- Clearance Green] Freight crates along Entertainment 081's west passage are cleared under Officer Korr's order. Beyond lie the TSF Back Offices and Shuttle Hangar.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E1: Sealed before Post-Polar orbital hail
        entry_node(
            "[TSF Service Bulkhead -- Sealed] Cargo crates block the west corridor behind Grenn's precinct. Plaque reads: 'TSF ORBITAL OPS & SHUTTLE HANGAR -- CLEARANCE DENIED: TRANSPONDER HOLD.'",
            "",
            vec![rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node(
            "[Enter TSF HQ Back Offices & Shuttle Hangar]",
            S_ACT_ENTER_WING,
            vec![],
        ),
        reply_node("[Stay in Entertainment Module 081]", "", vec![]),
        reply_node("[Step back from the sealed crates]", "", vec![]),
    ];
    wrap_dlg(
        vec![clink(0, S_CHK_OPEN), clink(1, S_CHK_LOCKED)],
        entries,
        replies,
    )
}

// --- 3. Officer Mei-Lin Korr In-Person Back Office Dialogue (`pr_tsf_korr`) -------------------------

pub fn build_korr_office_dlg(status: TsfDispatchStatus) -> Dlg {
    build_korr_office_dlg_with_orbital(status, crate::citadel_orbital::BASELINE_PROSPERITY, 0)
}

pub fn build_korr_office_dlg_with_orbital(
    status: TsfDispatchStatus,
    orbital_prosperity: u8,
    tsf_ops_completed: u8,
) -> Dlg {
    let leader = status.sponsor.leader_name();
    let bay = status.sponsor.docking_bay_label();
    let cycle_brief = crate::citadel_orbital::orbital_cycle_chokepoint_brief(
        orbital_prosperity,
        tsf_ops_completed,
    );

    let e0_text = format!(
        "Officer Mei-Lin Korr -- live without static. Your transponder is green and {leader}'s pass at {bay} is active. What do you need?"
    );
    let e1_dark = format!(
        "Past the crates without threatening a customs droid. Officer Mei-Lin Korr -- your pass at {bay} is active. Talk if you want patrol work."
    );
    let e11_int = format!(
        "The pilot who caught my biometric check mid-hail. Officer Mei-Lin Korr -- {leader}'s pass at {bay} is green. What brings you here?"
    );
    let e12_purp = format!(
        "Still setting your own course past station regs. Officer Mei-Lin Korr -- {leader}'s pass at {bay} is active. What do you need?"
    );
    // FROZEN WAVE 5 (`pr_w5_kor02..05`) -- DO NOT MODIFY!
    let e16_int_cycle = format!(
        "[She studies the orbital ring projection for a long beat, then gives a dry, impressed nod] That's the memo Lieutenant Grenn hates reading twice. {cycle_brief} I can't redraw the Republic's trade routes from a back office, Exile -- all I can do is make sure our cutters reach Docking 126 faster than the next syndicate or warship does. Still... it's rare to meet a pilot who sees the pattern before the alarms sound."
    );

    let main_links = vec![
        rlink(0),
        clink(1, S_CHK_P0),
        clink(11, S_CHK_P1_PEND),
        clink(2, S_CHK_P1_RDY),
        clink(3, S_CHK_P2),
        clink(12, S_CHK_P2_PEND),
        clink(4, S_CHK_P2_RDY),
        clink(5, S_CHK_P4),
        clink(13, S_CHK_KORR_WIS),
        clink(14, S_CHK_KORR_INT),
        rlink(6),
        rlink(7),
    ];

    let entries = vec![
        // E0: Standard greeting
        entry_node(&e0_text, "", main_links.clone()),
        // E1: Alternate greeting if Exile took Brutal Dark Side threat during the hail
        entry_node(&e1_dark, "", main_links.clone()),
        // E2: Canon Citadel Station urban/transit hub explanation (082 <-> 081 <-> 126)
        entry_node(
            "Pure geometry: Residential 082 only links to Entertainment 081, the sole hub bridging 082 and Docking 126. Putting ops and our hangar behind 081 halves cutter response time.",
            S_ACT_TOPO_READ,
            vec![
                clink(13, S_CHK_KORR_WIS),
                clink(14, S_CHK_KORR_INT),
                rlink(6),
                rlink(7),
            ],
        ),
        // E3: Patrol Warrant #1 briefing
        entry_node(
            "Exchange skiffs are tailgating ore barges on the 126-to-081 lane, dropping transponders behind transfer pylons. Sweep the lane under Warrant One for six hundred credits.",
            "",
            vec![rlink(8), rlink(9)],
        ),
        // E4: Warrant #1 accepted confirmation (FROZEN `pr_tel_vo_kor04`)
        entry_node_vo(
            "Warrant One logged on your ID. Our Orbital Operations Terminal right across the deck has the transponder drift vectors, and the Shuttle Hangar through the north blast arch is cleared for your launch whenever you're ready.",
            S_ACT_PAT1_ACC,
            "pr_tel_vo_kor04",
            vec![rlink(7)],
        ),
        // E5: Warrant #1 completion debrief
        entry_node(
            "Telemetry verified -- two Exchange runners disabled and three ore barges docked intact. Six hundred credits wired, and your TSF and Republic standing is updated.",
            S_ACT_PAT1_FIN,
            vec![
                clink(13, S_CHK_KORR_WIS),
                clink(14, S_CHK_KORR_INT),
                rlink(7),
            ],
        ),
        // E6: Patrol Warrant #2 briefing
        entry_node(
            "Now Exchange couriers are spoofing Republic diplomatic transponders outside the ring to slip heavy contraband past customs. Warrant Two pays a thousand credits for interdiction.",
            "",
            vec![rlink(10), rlink(9)],
        ),
        // E7: Warrant #2 accepted confirmation
        entry_node(
            "Warrant Two is live. Watch the outer trade pylons -- those stripped-down skiffs won't stand down for a hail; Hangar Bay is open.",
            S_ACT_PAT2_ACC,
            vec![rlink(7)],
        ),
        // E8: Warrant #2 completion debrief (FROZEN `pr_tel_vo_kor06`)
        entry_node_vo(
            "Every spoofed transponder just went dark across the outer arc. That's the cleanest orbital grid Citadel has seen since the Mandalorian Wars ended. One thousand credits wired to your account, and Citadel Security owes you one. Whenever you fly out of this hangar, TSF lanes are yours.",
            S_ACT_PAT2_FIN,
            "pr_tel_vo_kor06",
            vec![
                clink(13, S_CHK_KORR_WIS),
                clink(14, S_CHK_KORR_INT),
                rlink(7),
            ],
        ),
        // E9: All patrol warrants complete status
        entry_node(
            "The main smuggling lanes are clear thanks to your sweeps. The north Shuttle Hangar stays open to your transponder for free-roam launches.",
            "",
            vec![
                clink(13, S_CHK_KORR_WIS),
                clink(14, S_CHK_KORR_INT),
                rlink(7),
            ],
        ),
        // E10: Shuttle Hangar overview (FROZEN `pr_tel_vo_kor05`)
        entry_node_vo(
            "Through the north pressurized arch. We keep three patrol craft fueled on deck -- including our Aegis-IV interceptor cutter. Once you're flying your own orbital craft around the Citadel grid, you can dock and scramble directly through Entertainment 081 without touching the public transit cars.",
            "",
            "pr_tel_vo_kor05",
            vec![rlink(7)],
        ),
        // E11: Alternate greeting if Exile caught biometric cross-check ([Intelligence 15])
        entry_node(&e11_int, "", main_links.clone()),
        // E12: Alternate greeting if Exile took Undivided (Purple) stance during the hail
        entry_node(&e12_purp, "", main_links),
        // E13: Warrant #1 still awaiting orbital sortie telemetry
        entry_node(
            "Warrant One shows zero confirmed interdictions on the 126-to-081 lane. Scramble a patrol cutter from the north Shuttle Hangar first, then return once telemetry logs the disabled runners.",
            "",
            vec![rlink(7)],
        ),
        // E14: Warrant #2 still awaiting orbital sortie telemetry
        entry_node(
            "Those spoofed diplomatic transponders are still active on the outer ring. Scramble from the north Shuttle Hangar first -- Finance won't release a thousand credits without interdiction logs.",
            "",
            vec![rlink(7)],
        ),
        // E15: [Wisdom 14] Exile Cycles empathy response (FROZEN WAVE 5 `pr_w5_kor01`)
        entry_node(
            "[Mei-Lin's hand stills over the transponder board; the crisp dispatcher cadence softens by a degree] Most pilots only notice the fines and the red lights. You're right. Half the people riding those transit cars think the war ended when Malak fell, or when the Mandalorians broke. They don't sit in a dark room watching freight traffic thin out every time a Rim relay goes quiet. You keep the locks tight because once panic hits a ring station, there's nowhere for anyone to run.",
            "",
            vec![clink(14, S_CHK_KORR_INT), rlink(6), rlink(7)],
        ),
        // E16: [Intelligence 15] Exile Cycles chokepoint synthesis (FROZEN WAVE 5 `pr_w5_kor02..05`)
        entry_node(
            &e16_int_cycle,
            "",
            vec![clink(13, S_CHK_KORR_WIS), rlink(6), rlink(7)],
        ),
    ];

    let replies = vec![
        // R0: Transit hub lore question
        reply_node(
            "Why did TSF bury its headquarters and shuttle hangar inside Entertainment Module 081 instead of Docking 126?",
            "",
            vec![rlink(2)],
        ),
        // R1: Warrant #1 offer (stage 0)
        reply_node(
            "You mentioned anti-smuggling orbital patrol work. What's on the board?",
            "",
            vec![rlink(3)],
        ),
        // R2: Warrant #1 report complete (stage 1)
        reply_node(
            "[Debrief Warrant #1] I've cleared the unflagged-transponder Exchange couriers along the 126-to-081 lane.",
            "",
            vec![rlink(5)],
        ),
        // R3: Warrant #2 offer (stage 2)
        reply_node(
            "Any heavier orbital interdiction warrants ready for assignment?",
            "",
            vec![rlink(6)],
        ),
        // R4: Warrant #2 report complete (stage 3)
        reply_node(
            "[Debrief Warrant #2] The outer-ring contraband runners using spoofed transponders have been neutralized.",
            "",
            vec![rlink(8)],
        ),
        // R5: All done status (stage 4)
        reply_node("How are Citadel's orbital patrol lanes holding up?", "", vec![rlink(9)]),
        // R6: Ask about the Shuttle Hangar
        reply_node("Tell me about the TSF Shuttle Hangar beyond that north bulkhead.", "", vec![rlink(10)]),
        // R7: Leave
        reply_node("I'll leave you to the sensor board, Officer Korr.", "", vec![]),
        // R8: Accept Warrant #1
        reply_node("Assign Warrant One to my transponder. I'll sweep the corridor.", "", vec![rlink(4)]),
        // R9: Decline for now
        reply_node("Not right now -- I'll check the board later.", "", vec![]),
        // R10: Accept Warrant #2
        reply_node("Log Warrant Two under my callsign. I'll break their outer-ring run.", "", vec![rlink(7)]),
        // R11: Warrant #1 active, sortie not yet flown
        reply_node("Remind me how to launch Warrant One against the 126-to-081 runners.", "", vec![rlink(13)]),
        // R12: Warrant #2 active, sortie not yet flown
        reply_node("Remind me where to scramble for Warrant Two on the outer ring.", "", vec![rlink(14)]),
        // R13: [Wisdom 14] Grounded in freight-traffic & Rim-relay board evidence (Escape-safe commit!)
        reply_node(
            "[Wisdom 14] You lock down every Entertainment 081 lane because you watch freight counts drop whenever an Outer Rim relay goes dark. You're waiting for the next fleet.",
            S_ACT_KORR_WIS,
            vec![rlink(15)],
        ),
        // R14: [Intelligence 15] Grounded in Module 081 supply choke-point logistics (Escape-safe commit!)
        reply_node(
            "[Intelligence 15] Funneling all Citadel transit and supply through Module 081 repeats the pre-Mandalorian choke point. Centralize one Rim hub, and the next fleet cuts it first.",
            S_ACT_KORR_INT,
            vec![rlink(16)],
        ),
    ];

    wrap_dlg(
        vec![
            clink(1, S_CHK_HAIL_DS),
            clink(11, S_CHK_HAIL_INT),
            clink(12, S_CHK_HAIL_PURP),
            rlink(0),
        ],
        entries,
        replies,
    )
}

// --- 4. TSF Orbital Operations Terminal (`pr_tsf_opsterm`) ------------------------------------------

pub fn build_ops_terminal_dlg(status: TsfDispatchStatus) -> Dlg {
    build_ops_terminal_dlg_with_dossier(
        status,
        "[GALACTIC FACTION STANDINGS DOSSIER] Standing ledger synced with Citadel Orbital Dispatch.",
    )
}

pub fn build_ops_terminal_dlg_with_dossier(status: TsfDispatchStatus, dossier_summary: &str) -> Dlg {
    let patrol_label = match status.patrol_stage {
        TsfPatrolStage::None => "NONE (Warrant #1 Open)",
        TsfPatrolStage::Warrant1Active => "Warrant #1 Active (126-081)",
        TsfPatrolStage::Warrant1Done => "Warrant #1 Cleared (#2 Open)",
        TsfPatrolStage::Warrant2Active => "Warrant #2 Active (Outer Ring)",
        TsfPatrolStage::Warrant2Done => "All Warrants Cleared",
    };

    let dock_banner = if status.tsf_rep <= crate::cut_the_threads::TSF_EMBARGO_THRESHOLD {
        "EMBARGO ACTIVE -- DOCKING 126 DENIED"
    } else {
        "CLEARED -- WARRANT 126-B PURGED"
    };
    let charter_tag = match status.sponsor {
        TelosSponsor::Ithorians => "Habat (Bay 2)",
        TelosSponsor::Czerka => "Lorso (Bay 3)",
    };
    let e0_text = format!(
        "[TSF OPS -- MOD 081] EBON HAWK [{dock_banner}]. Charter: {charter_tag}. TSF {:+} | Exch {:+}. Patrol: {patrol_label}.",
        status.tsf_rep,
        status.exch_rep,
    );

    let entries = vec![
        // E0: Main menu
        entry_node(
            &e0_text,
            "",
            vec![
                rlink(0),
                clink(1, S_CHK_NO_CMP_B),
                clink(2, S_CHK_P0),
                clink(8, S_CHK_P1_PEND),
                clink(3, S_CHK_P1_RDY),
                clink(4, S_CHK_P2),
                clink(9, S_CHK_P2_PEND),
                clink(5, S_CHK_P2_RDY),
                rlink(10),
                rlink(6),
                rlink(7),
            ],
        ),
        // E1: Citadel Station Transit Hub & Scramble Doctrine readout
        entry_node(
            "[TOPOLOGY -- MOD 081] Spine: 082 <-> 081 (TSF HQ/Hangar) <-> 126. No direct 082-to-126 rail gives Module 081 symmetric scramble coverage to both arcs.",
            S_ACT_TOPO_READ,
            vec![rlink(7)],
        ),
        // E2: [Computer Use 10] Smuggling corridor triangulation bonus
        entry_node(
            "[GRID RECALIBRATED] Comparing 126-to-081 freight timestamps flagged three pylon blind spots. Alerts uploaded to Korr's board (+200 XP, +4 TSF, -3 Exchange).",
            S_ACT_OPS_CMP,
            vec![rlink(7)],
        ),
        // E3: Accept Warrant #1 via terminal
        entry_node(
            "[PATROL DISPATCH] Warrant #1 (126-to-081 Unflagged Transponder Sweep) logged to your ID. Launch from the north Shuttle Hangar and return once runners are disabled.",
            S_ACT_PAT1_ACC,
            vec![rlink(7)],
        ),
        // E4: Upload Warrant #1 telemetry
        entry_node(
            "[TELEMETRY VERIFIED] Warrant #1 Exchange runners confirmed disabled. Bounty (600 cr) disbursed and orbital patrol logs updated.",
            S_ACT_PAT1_FIN,
            vec![rlink(7)],
        ),
        // E5: Accept Warrant #2 via terminal
        entry_node(
            "[PATROL DISPATCH] Warrant #2 (Outer-Ring Blockade Interdiction) logged to your ID. North Hangar Bay clearance is active for immediate scramble.",
            S_ACT_PAT2_ACC,
            vec![rlink(7)],
        ),
        // E6: Upload Warrant #2 telemetry
        entry_node(
            "[TELEMETRY VERIFIED] Warrant #2 spoofed diplomatic transponders neutralized on the outer ring. Bounty (1,000 cr) disbursed.",
            S_ACT_PAT2_FIN,
            vec![rlink(7)],
        ),
        // E7: Orbital Grid & Hangar Link status
        entry_node(
            "[ORBITAL GRID INTERFACE] Mod 081 Shuttle Hangar: OPEN. Berths 1-3 are green for scramble across 082, 081, 126, and outer orbital modules via the north Launch Terminal.",
            "",
            vec![rlink(7)],
        ),
        // E8: Warrant #1 awaiting sortie completion
        entry_node(
            "[TELEMETRY PENDING] Warrant #1 shows zero completed interdiction sorties. Launch a patrol cutter from the north Shuttle Hangar first.",
            "",
            vec![rlink(7)],
        ),
        // E9: Warrant #2 awaiting sortie completion
        entry_node(
            "[TELEMETRY PENDING] Warrant #2 outer-ring telemetry has not cleared Orbital Control. Launch from the north Shuttle Hangar to break the spoofed runners first.",
            "",
            vec![rlink(7)],
        ),
        // E10: Live Galactic Faction Standings Dossier (`pr_fac_doss` mirror)
        entry_node(dossier_summary, "pr_fac_sync", vec![rlink(7)]),
    ];

    let replies = vec![
        reply_node(
            "[Review Citadel Station Transit Topology & TSF Scramble Doctrine]",
            "",
            vec![rlink(1)],
        ),
        reply_node(
            "[Computer Use 10] Cross-correlate orbital transponder logs to expose Exchange blind spots.",
            "",
            vec![rlink(2)],
        ),
        reply_node(
            "[Accept Patrol Warrant #1] Docking-126 Unflagged Transponder Sweep (600 cr)",
            "",
            vec![rlink(3)],
        ),
        reply_node(
            "[Upload Warrant #1 Patrol Telemetry] Claim 600 cr TSF bounty",
            "",
            vec![rlink(4)],
        ),
        reply_node(
            "[Accept Patrol Warrant #2] Outer-Ring Blockade Interdiction (1,000 cr)",
            "",
            vec![rlink(5)],
        ),
        reply_node(
            "[Upload Warrant #2 Patrol Telemetry] Claim 1,000 cr TSF bounty",
            "",
            vec![rlink(6)],
        ),
        reply_node(
            "[Inspect TSF Shuttle Hangar & Citadel Orbital Grid Link Status]",
            "",
            vec![rlink(7)],
        ),
        reply_node("[Log out of TSF Orbital Operations Terminal]", "", vec![]),
        reply_node(
            "[Check Warrant #1 Status -- Orbital Sortie Pending in Hangar]",
            "",
            vec![rlink(8)],
        ),
        reply_node(
            "[Check Warrant #2 Status -- Orbital Sortie Pending in Hangar]",
            "",
            vec![rlink(9)],
        ),
        reply_node(
            "[Review Galactic Faction Standings Dossier]",
            "",
            vec![rlink(10)],
        ),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

// --- 5. TSF Shuttle Hangar Launch Terminal (`pr_tsf_hangar`) ----------------------------------------

pub fn build_hangar_terminal_dlg(status: TsfDispatchStatus) -> Dlg {
    let bay_tag = match status.sponsor {
        TelosSponsor::Ithorians => "126 Bay 2 (Ithorians)",
        TelosSponsor::Czerka => "126 Bay 3 (Czerka)",
    };
    let e0_text = format!(
        "[TSF HANGAR -- MOD 081] Field: NOMINAL | TSF {:+} | Bay: {bay_tag}. Craft: Aegis-IV Cutter [Center] + Citadel-Two/Three; launch lanes green.",
        status.tsf_rep,
    );
    let entries = vec![
        entry_node(
            &e0_text,
            "",
            vec![
                rlink(0),
                clink(1, S_CHK_P1),
                clink(2, S_CHK_P3),
                rlink(3),
            ],
        ),
        entry_node(
            "[LAUNCH QUEUED -- ORBITAL GRID] Mod 081 departure vector locked. Containment field cycling for free-roam egress.",
            S_ACT_LAUNCH_FR,
            vec![],
        ),
        entry_node(
            "[SCRAMBLE QUEUED -- WARRANT #1] Patrol Cutter locked onto the 126-to-081 smuggling corridor. Launch beacon transmitted to Orbital Control.",
            S_ACT_LAUNCH_P1,
            vec![],
        ),
        entry_node(
            "[SCRAMBLE QUEUED -- WARRANT #2] Patrol Cutter locked onto the outer Citadel orbital ring. Launch beacon transmitted to Orbital Control.",
            S_ACT_LAUNCH_P2,
            vec![],
        ),
    ];

    let replies = vec![
        reply_node(
            "[Queue Orbital Departure] Enter Citadel Local Orbital Grid (Free Roam)",
            "",
            vec![rlink(1)],
        ),
        reply_node(
            "[Scramble Patrol Cutter -- Warrant #1] Sweep 126-to-081 Unflagged Transponders",
            "",
            vec![rlink(2)],
        ),
        reply_node(
            "[Scramble Patrol Cutter -- Warrant #2] Interdict Outer-Ring Smugglers",
            "",
            vec![rlink(3)],
        ),
        reply_node("[Step away from Hangar Launch Terminal]", "", vec![]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

// --- 6. TSF Flight Deck Officer Ambient Briefing (`pr_tsf_deck`) ------------------------------------

pub fn build_deck_officer_dlg(status: TsfDispatchStatus) -> Dlg {
    let rep_comment = if status.tsf_rep >= 15 {
        "Officer Korr says you fly cleaner than half our reservists. Cutters are fueled whenever you need a launch."
    } else if status.tsf_rep <= -10 {
        "Officer Korr signed your hangar clearance, so I won't touch your pass. Just don't ding the Aegis-IV."
    } else {
        "Watch the yellow deck lines -- containment runs hot when we're cycling shuttles between 081 and 126."
    };

    let entries = vec![
        entry_node(rep_comment, "", vec![rlink(0), rlink(1)]),
        entry_node(
            "Three rapid-response berths straight behind the main transit hub. Residential 082 and Docking 126 both feed into 081, so a cutter reaches either approach lane in forty seconds flat.",
            "",
            vec![rlink(1)],
        ),
    ];

    let replies = vec![
        reply_node("Impressive hangar to hide behind an entertainment promenade.", "", vec![rlink(1)]),
        reply_node("Carry on, Officer.", "", vec![]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

// --- Unit Tests -------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, int_score: u8, comp_rank: u8) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module_name.to_string();
        server.module.entry_area = module_name.to_string();
        let _mod_id = server.ids.allocate(false); // ID 0 is the module; real areas always have id >= 1
        let area_id = server.ids.allocate(false);
        let mut area = crate::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.area = area_id;
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = 50;
        // GFF ability order: [STR(0), DEX(1), INT(2), WIS(3), CON(4), CHA(5)]
        pc.stats.abilities = [12, 12, int_score, 12, 12, 12];
        pc.stats.rules.skill_ranks = vec![comp_rank as i8, 0, 0, 0, 0, 0, 0, 0];
        pc.gold = 500;
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        server.area = Some(area);
        Runner::new(server, Definitions::parse("").unwrap())
    }

    fn retail_game_dir() -> Option<PathBuf> {
        let env_dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from);
        let candidates = [
            env_dir,
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|p| p.join("chitin.key").exists())
    }

    fn assert_dlg_valid_ascii(name: &str, dlg: &Dlg) {
        assert!(name.len() <= 16 && name.is_ascii() && name == name.to_ascii_lowercase());
        assert!(dlg.ok && dlg.stage == Stage::Done);
        assert!(!dlg.starting.is_empty(), "{name}: missing starting links");
        for l in &dlg.starting {
            assert!((l.index as usize) < dlg.entries.len(), "{name}: broken starting link");
        }
        for (i, n) in dlg.entries.iter().enumerate() {
            let txt = std::str::from_utf8(&n.text.as_ref().unwrap().strings[0].1).unwrap();
            assert!(txt.is_ascii(), "{name} E{i} non-ASCII: {txt}");
            assert!(!txt.is_empty(), "{name} E{i} empty text");
            // Ensure zero raw engine module/global IDs or lowercase sentence starts leak into player prose
            for leak in ["201tel", "202tel", "203tel", "204tel", "PR_CIT_", "PR_TSF_", ". the "] {
                assert!(
                    !txt.contains(leak),
                    "{name} E{i} leaked non-diegetic or uncapitalized token {leak:?}: {txt}"
                );
            }
            for l in &n.links {
                assert!(
                    (l.index as usize) < dlg.replies.len(),
                    "{name} E{i} broken reply link {}",
                    l.index
                );
            }
        }
        for (i, n) in dlg.replies.iter().enumerate() {
            let txt = std::str::from_utf8(&n.text.as_ref().unwrap().strings[0].1).unwrap();
            assert!(txt.is_ascii(), "{name} R{i} non-ASCII: {txt}");
            assert!(!txt.is_empty(), "{name} R{i} empty text");
            for l in &n.links {
                assert!(
                    (l.index as usize) < dlg.entries.len(),
                    "{name} R{i} broken entry link {}",
                    l.index
                );
            }
        }
    }

    #[test]
    fn globals_resrefs_scripts_and_all_dialogues_meet_odyssey_and_ascii_invariants() {
        for g in [
            GLOBAL_TSF_HAIL_DONE,
            GLOBAL_CIT_TSF_OPEN,
            GLOBAL_TSF_PATROL_Q,
            GLOBAL_TSF_DISPATCH_F,
            GLOBAL_TSF_CYCLE_F,
            GLOBAL_CIT_TSF_OPS,
            GLOBAL_REP_TSF,
            GLOBAL_REP_EXCH,
            GLOBAL_REP_ITHOR,
            GLOBAL_REP_CZERKA,
            GLOBAL_REP_REPUB,
        ] {
            assert!(g.len() <= 21 && g.is_ascii(), "global > 21 bytes: {g}");
        }
        for resref in [
            TPL_TSF_BACK_OFFICES,
            TPL_TSF_PORTAL_ARCH,
            ROOM_TSF_WING,
            DLG_TSF_HAIL,
            DLG_TSF_PORTAL,
            DLG_TSF_KORR,
            DLG_TSF_OPSTERM,
            DLG_TSF_HANGAR,
            DLG_TSF_DECK,
            S_OBJ_PORTAL_USE,
            S_OBJ_EXIT_USE,
            S_OBJ_OPS_USE,
            S_OBJ_HGR_USE,
            S_CHK_INT15,
            S_CHK_COMP10,
            S_CHK_OPEN,
            S_CHK_LOCKED,
            S_CHK_P0,
            S_CHK_P1,
            S_CHK_P1_PEND,
            S_CHK_P1_RDY,
            S_CHK_P2,
            S_CHK_P3,
            S_CHK_P2_PEND,
            S_CHK_P2_RDY,
            S_CHK_P4,
            S_CHK_HAIL_DS,
            S_CHK_HAIL_INT,
            S_CHK_HAIL_PURP,
            S_CHK_NO_CMP_B,
            S_CHK_KORR_WIS,
            S_CHK_KORR_INT,
            S_ACT_HAIL_CLR,
            S_ACT_HAIL_INT,
            S_ACT_HAIL_DS,
            S_ACT_HAIL_PURP,
            S_ACT_ASK_CIT,
            S_ACT_ASK_SPN,
            S_ACT_HAIL_WARM,
            S_ACT_HAIL_COLD,
            S_ACT_ENTER_WING,
            S_ACT_EXIT_WING,
            S_ACT_TOPO_READ,
            S_ACT_PAT1_ACC,
            S_ACT_PAT1_FIN,
            S_ACT_PAT2_ACC,
            S_ACT_PAT2_FIN,
            S_ACT_OPS_CMP,
            S_ACT_LAUNCH_P1,
            S_ACT_LAUNCH_P2,
            S_ACT_LAUNCH_FR,
            S_ACT_KORR_WIS,
            S_ACT_KORR_INT,
            S_ACT_HOLO_END,
            TELOS_HOLOCALL_HOLO_TAG,
        ] {
            assert!(
                resref.len() <= 16 && resref.is_ascii() && resref == resref.to_ascii_lowercase(),
                "invalid resref/script: {resref}"
            );
        }
        for tag in [
            TAG_TSF_COMM_SPEAKER,
            TAG_TSF_HOLO,
            TAG_TSF_PORTAL,
            TAG_TSF_WING_SHELL,
            TAG_TSF_EXIT,
            TAG_TSF_KORR,
            TAG_TSF_DECK,
            TAG_TSF_OPSTERM,
            TAG_TSF_HANGAR,
        ] {
            let s = std::str::from_utf8(tag).unwrap();
            assert!(s.len() <= 16 && s.is_ascii() && s == s.to_ascii_lowercase());
        }

        // Verify PR_Human_v1 character spec bounds
        assert_eq!(OFFICER_MEILIN_KORR_RIG_SPEC.rig_standard, "PR_Human_v1");
        assert!(OFFICER_MEILIN_KORR_RIG_SPEC.max_body_tris <= 11_000);
        assert!(OFFICER_MEILIN_KORR_RIG_SPEC.max_head_tris <= 4_500);
        assert_eq!(OFFICER_MEILIN_KORR_RIG_SPEC.max_influences_per_vertex, 4);
        assert!((OFFICER_MEILIN_KORR_RIG_SPEC.headhook_z_m - 1.450).abs() < 1e-4);

        // Verify every dialogue variant (Ithorians vs Czerka, open vs locked, all patrol stages)
        for sponsor in [TelosSponsor::Ithorians, TelosSponsor::Czerka] {
            let hail = build_tsf_hail_dlg(sponsor);
            assert_dlg_valid_ascii(DLG_TSF_HAIL, &hail);

            // Verify required Exile inquiries and reactive sponsor naming!
            let replies_text: Vec<String> = hail
                .replies
                .iter()
                .map(|r| String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1).into_owned())
                .collect();
            assert!(
                replies_text
                    .iter()
                    .any(|t| t == "Why is the TSF informing me about the decisions of its citizens?"),
                "missing required citizen-decision inquiry"
            );
            let expected_sponsor_q = format!(
                "Why didn't I hear this from {} directly?",
                sponsor.leader_name()
            );
            assert!(
                replies_text.iter().any(|t| t == &expected_sponsor_q),
                "missing reactive sponsor inquiry: {expected_sponsor_q}"
            );
            assert!(replies_text.iter().any(|t| t.contains("[Intelligence 15]")));
            assert!(replies_text.iter().any(|t| t.contains("[Dark Side]")));
            assert!(replies_text.iter().any(|t| t.contains("[Undivided]")));

            // Verify her candid reply contains the required surface-charter Traffic Control line!
            let e6 = String::from_utf8_lossy(&hail.entries[6].text.as_ref().unwrap().strings[0].1);
            assert!(e6.contains("Oh, you will next time you dock"));
            assert!(e6.contains("surface-charter clearances route straight through TSF Traffic Control"));

            for stage in [
                TsfPatrolStage::None,
                TsfPatrolStage::Warrant1Active,
                TsfPatrolStage::Warrant1Done,
                TsfPatrolStage::Warrant2Active,
                TsfPatrolStage::Warrant2Done,
            ] {
                let st = TsfDispatchStatus {
                    hail_done: true,
                    tsf_hangar_open: true,
                    sponsor,
                    patrol_stage: stage,
                    tsf_rep: 12,
                    exch_rep: -8,
                    repub_rep: 6,
                };
                assert_dlg_valid_ascii(DLG_TSF_KORR, &build_korr_office_dlg(st));
                assert_dlg_valid_ascii(DLG_TSF_OPSTERM, &build_ops_terminal_dlg(st));
                assert_dlg_valid_ascii(DLG_TSF_HANGAR, &build_hangar_terminal_dlg(st));
                assert_dlg_valid_ascii(DLG_TSF_DECK, &build_deck_officer_dlg(st));
            }
        }
        assert_dlg_valid_ascii(DLG_TSF_PORTAL, &build_portal_dlg());
        assert!(!module_lights("202tel").is_empty());
        assert!(module_lights("003ebo").is_empty());
    }

    #[test]
    fn signed_i8_reputation_encoding_clamps_and_roundtrips_cleanly() {
        let mut r = make_runner("202tel", 12, 0);
        set_global(&mut r, crate::faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), 0);
        assert_eq!(signed_rep_add(&mut r, GLOBAL_REP_TSF, -45), -45);
        assert_eq!(get_global(&r, GLOBAL_REP_TSF), (-45i8) as u8);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), -45);
        assert_eq!(signed_rep_add(&mut r, GLOBAL_REP_TSF, -90), -100);
        assert_eq!(signed_rep_add(&mut r, GLOBAL_REP_TSF, 120), 20);
        assert_eq!(signed_rep_add(&mut r, GLOBAL_REP_TSF, 120), 100);
    }

    #[test]
    fn post_polar_trigger_gating_and_sponsor_detection_follow_retail_globals() {
        let mut r = make_runner("003ebo", 16, 12);
        // Pre-Telos 003ebo must NOT trigger
        set_global(&mut r, RETAIL_EBO_BG, 0);
        assert!(!should_trigger_tsf_hail(&r.server));
        set_global(&mut r, RETAIL_EBO_BG, 8);
        assert!(!should_trigger_tsf_hail(&r.server));

        // Freed party on 262tel + space background 8 -> triggers!
        set_global(&mut r, RETAIL_CNPC_FREED, 1);
        assert!(should_trigger_tsf_hail(&r.server));

        // Explicit 262TEL_Escape_Telos == 1 -> triggers!
        set_global(&mut r, RETAIL_CNPC_FREED, 0);
        set_global(&mut r, RETAIL_ESCAPE_TELOS, 1);
        assert!(should_trigger_tsf_hail(&r.server));

        // Endgame Atris return must NOT re-trigger
        set_global(&mut r, RETAIL_ATRIS_END, 1);
        assert!(!should_trigger_tsf_hail(&r.server));
        set_global(&mut r, RETAIL_ATRIS_END, 0);

        // Non-003ebo module must NOT trigger
        r.server.module.name = "202tel".to_string();
        assert!(!should_trigger_tsf_hail(&r.server));
        r.server.module.name = "003ebo".to_string();

        // Sponsor detection: 200TEL_Control == 1 (Ithorians) vs 2 (Czerka) + supporting globals
        set_global(&mut r, RETAIL_TEL_CONTROL, 1);
        assert_eq!(detect_telos_sponsor(&r.server), TelosSponsor::Ithorians);
        set_global(&mut r, RETAIL_TEL_CONTROL, 2);
        assert_eq!(detect_telos_sponsor(&r.server), TelosSponsor::Czerka);
        set_global(&mut r, RETAIL_TEL_CONTROL, 0);
        set_global(&mut r, RETAIL_CZERKA_EXCH, 23);
        assert_eq!(detect_telos_sponsor(&r.server), TelosSponsor::Czerka);
        set_global(&mut r, RETAIL_CZERKA_EXCH, 0);
        set_global(&mut r, RETAIL_HABAT, 12);
        assert_eq!(detect_telos_sponsor(&r.server), TelosSponsor::Ithorians);

        // Trigger hail -> per-session Escape guard prevents infinite loop on E0 cancel!
        assert!(poll_tsf_orbital_hail(&mut r));
        assert!(r.server.dialogue.custom_dlgs.contains_key(DLG_TSF_HAIL));
        assert!(
            !poll_tsf_orbital_hail(&mut r),
            "per-session Escape guard must prevent hail loop if E0 is aborted before PR_TSF_HAIL_DONE"
        );
        run_custom_dialogue_script(&mut r, S_ACT_HAIL_WARM, 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_HAIL_DONE), 1);
        assert_eq!(get_global(&r, GLOBAL_CIT_TSF_OPEN), 1);
        assert!(is_tsf_hangar_unlocked(&r.server));
        assert!(!should_trigger_tsf_hail(&r.server));
    }

    #[test]
    fn hail_high_int_dark_side_and_purple_reactions_are_idempotent_and_use_signed_i8_rep() {
        // 1. High-INT [Intelligence 15] path (GFF index 2 = INT, index 3 = WIS!)
        let mut r_int = make_runner("003ebo", 15, 4);
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_INT15, 0), Some(Some(1)));
        let mut r_low = make_runner("003ebo", 14, 4);
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_CHK_INT15, 0), Some(Some(0)));
        // Regression test: high WIS (20 at GFF index 3) with low INT (10 at GFF index 2) MUST FAIL S_CHK_INT15!
        let mut r_wis_only = make_runner("003ebo", 10, 4);
        let wis_pc = exile_pc(&r_wis_only).unwrap();
        if let Some(Thing::Creature(c)) = r_wis_only
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(wis_pc))
        {
            c.data.stats.abilities = [12, 12, 10, 20, 12, 12]; // INT=10, WIS=20
            c.data.stats.rules.ability_modifiers = [1, 1, 1, 0, 5, 1]; // NW INT=+0, WIS=+5
        }
        assert_eq!(
            run_custom_dialogue_script(&mut r_wis_only, S_CHK_INT15, 0),
            Some(Some(0)),
            "high WIS with low INT must NOT pass [Intelligence 15]"
        );
        // Regression test: base INT 14 + odd +1 INT implant (modifier still +2) MUST pass [Intelligence 15]!
        let mut r_odd_gear = make_runner("003ebo", 14, 4);
        let odd_pc = exile_pc(&r_odd_gear).unwrap();
        let mut imp = tsl_world::Item::new(r_odd_gear.server.ids.allocate(false));
        imp.properties[0].push(tsl_world::properties::ItemProperty {
            kind: 0, // ITEM_PROP_ABILITY_BONUS
            subtype: 3, // NW_ABILITY_INT
            cost_table: 1,
            cost_value: 1,
            param1: 0xff,
            param1_value: 0,
            chance: 100,
            uses_per_day: 0xff,
            useable: 1,
            upgrade_type: 0xff,
            prop_upgrade: 0xff,
        });
        if let Some(Thing::Creature(c)) = r_odd_gear
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(odd_pc))
        {
            c.data.equipment.push((0x200, imp));
        }
        assert_eq!(
            run_custom_dialogue_script(&mut r_odd_gear, S_CHK_INT15, 0),
            Some(Some(1)),
            "base INT 14 + odd +1 INT implant must evaluate to 15 and pass [Intelligence 15]"
        );

        let xp0 = r_int.creature_of(exile_pc(&r_int).unwrap()).unwrap().data.stats.experience;
        run_custom_dialogue_script(&mut r_int, S_ACT_HAIL_INT, 0);
        run_custom_dialogue_script(&mut r_int, S_ACT_HAIL_INT, 0); // idempotent!
        let xp1 = r_int.creature_of(exile_pc(&r_int).unwrap()).unwrap().data.stats.experience;
        assert_eq!(xp1, xp0 + 150);
        assert_eq!(signed_rep_get(&r_int.server, GLOBAL_REP_TSF), 2);
        assert_eq!(get_global(&r_int, GLOBAL_TSF_HAIL_DONE), 1);
        assert_eq!(get_global(&r_int, GLOBAL_CIT_TSF_OPEN), 1);

        // 2. Brutal / Judgmental Dark Side path -> negative signed i8 PR_REP_TSF (-4 == 0xFC u8)
        let mut r_ds = make_runner("003ebo", 12, 4);
        set_global(&mut r_ds, crate::faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        run_custom_dialogue_script(&mut r_ds, S_ACT_HAIL_DS, 0);
        run_custom_dialogue_script(&mut r_ds, S_ACT_HAIL_DS, 0); // idempotent!
        assert_eq!(signed_rep_get(&r_ds.server, GLOBAL_REP_TSF), -4);
        assert_eq!(get_global(&r_ds, GLOBAL_REP_TSF), (-4i8) as u8);
        assert!(r_ds.creature_of(exile_pc(&r_ds).unwrap()).unwrap().data.stats.good_evil < 50);

        // 3. Undivided (Purple) path -> awards PR_UNDIVIDED_PTS + SUMMARY_EVENT_UNDIVIDED (6)
        let mut r_p = make_runner("003ebo", 12, 4);
        let ge0 = r_p.creature_of(exile_pc(&r_p).unwrap()).unwrap().data.stats.good_evil;
        run_custom_dialogue_script(&mut r_p, S_ACT_HAIL_PURP, 0);
        run_custom_dialogue_script(&mut r_p, S_ACT_HAIL_PURP, 0); // idempotent!
        assert_eq!(get_global(&r_p, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 1);
        assert_eq!(r_p.creature_of(exile_pc(&r_p).unwrap()).unwrap().data.stats.good_evil, ge0);
        assert!(r_p.server.summary_events.iter().any(|&(k, _)| k == 6));
    }

    #[test]
    fn back_offices_patrol_warrants_launch_queue_and_walkmesh_work_end_to_end() {
        let mut r = make_runner("202tel", 14, 12);
        let added = ensure_module_hooks(&mut r);
        assert!(added >= 7, "expected portal, shell, exit, 2 terminals, 2 NPCs");
        assert_eq!(ensure_module_hooks(&mut r), 0, "second ensure must be idempotent");

        // Verify full runtime spawner registration (area ID, Server::states, commandable/interruptable, placeable quat)
        let area_id = r.server.area.as_ref().unwrap().header.id;
        for npc_tag in [TAG_TSF_KORR, TAG_TSF_DECK] {
            let cid = find_creature_by_tag(&r, npc_tag).expect("NPC spawned");
            let cr = &r.creature_of(cid).unwrap().data;
            assert_eq!(cr.object.area, area_id, "NPC area ID must be wired");
            assert_eq!(cr.commandable, 1);
            assert_eq!(cr.stats.interruptable, 1);
            let st = r.server.states.get(&cid).expect("Server::states entry exists");
            assert!(st.spawned && st.commandable);
        }
        for plc_tag in [TAG_TSF_PORTAL, TAG_TSF_OPSTERM, TAG_TSF_HANGAR, TAG_TSF_EXIT] {
            let pid = find_placeable_by_tag(&r, plc_tag).expect("placeable spawned");
            let Some(Thing::Placeable(p)) = r.server.area.as_ref().unwrap().get(ObjectId(pid)) else {
                panic!("expected placeable");
            };
            assert_eq!(p.object.area, area_id, "placeable area ID must be wired");
            let q = p.orientation_quaternion.map(f32::from_bits);
            let q_norm = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            assert!((q_norm - 1.0).abs() < 0.01, "placeable quaternion must be unit-length");
        }

        // Portal is locked until hail clears
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_LOCKED, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_OPEN, 0), Some(Some(0)));

        // Clear hail -> unlocks 202tel Back Offices & Shuttle Hangar
        mark_hail_cleared(&mut r);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_OPEN, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_ENTER_WING, 0);
        let pc = exile_pc(&r).unwrap();
        let pos = r.creature_of(pc).unwrap().data.object.position.map(f32::from_bits);
        assert!((pos[0] - TSF_WING_ENTRY_POS[0]).abs() < 0.01);
        assert!((pos[1] - TSF_WING_ENTRY_POS[1]).abs() < 0.01);

        // Verify contiguous 3-zone walkmesh inside Back Offices, Vestibule, and Shuttle Hangar!
        {
            let wm = &r.server.area.as_ref().unwrap().walkmesh;
            for pt in [
                TSF_WING_ENTRY_POS,
                TSF_WING_EXIT_POS,
                TSF_KORR_POS,
                TSF_OPSTERM_POS,
                [-120.0, 83.0, TSF_WING_Z], // Vestibule center
                TSF_HANGAR_TERM_POS,
                TSF_DECK_OFFICER_POS,
                [-120.0, 96.0, TSF_WING_Z], // Hangar center pad
                [-130.0, 104.0, TSF_WING_Z], // Hangar NW corner
                [-110.0, 104.0, TSF_WING_Z], // Hangar NE corner
            ] {
                let probe = [pt[0], pt[1], pt[2] + 0.3];
                assert!(
                    wm.position_walkable(probe).unwrap_or(false),
                    "TSF wing point {pt:?} must be walkable"
                );
                let (hz, _) = wm.compute_height(probe, true, None).unwrap();
                assert!((hz - TSF_WING_Z).abs() < 0.02);
            }
            // Outside vestibule side walls must NOT be walkable
            assert!(!wm.position_walkable([-126.0, 83.0, TSF_WING_Z + 0.3]).unwrap_or(false));
            assert!(!wm.position_walkable([-114.0, 83.0, TSF_WING_Z + 0.3]).unwrap_or(false));
        }

        // Computer Use 10 Ops Terminal bonus + Patrol Warrants #1 & #2 + Signed i8 Rep + Economy
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_NO_CMP_B, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_OPS_CMP, 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_NO_CMP_B, 0), Some(Some(0)));
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), 4);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_EXCH), -3);

        run_custom_dialogue_script(&mut r, S_ACT_PAT1_ACC, 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_PATROL_Q), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_P1_PEND, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_P1_RDY, 0), Some(Some(0)));

        // Exploit guard: attempting to debrief Warrant #1 BEFORE completing an orbital sortie MUST fail with ZERO payout!
        let cr_before = crate::citadel_orbital::pc_credits(&r);
        let rep_before = signed_rep_get(&r.server, GLOBAL_REP_TSF);
        run_custom_dialogue_script(&mut r, S_ACT_PAT1_FIN, 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_PATROL_Q), 1, "Warrant #1 cannot debrief before sortie");
        assert_eq!(crate::citadel_orbital::pc_credits(&r), cr_before);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), rep_before);

        run_custom_dialogue_script(&mut r, S_ACT_LAUNCH_P1, 0);
        assert_eq!(take_pending_tsf_patrol_launch(), Some(LAUNCH_PATROL_WARRANT_1));
        assert_eq!(take_pending_tsf_patrol_launch(), None);

        // Complete an actual orbital patrol sortie via citadel_orbital -> unlocks Warrant #1 debrief!
        let _ = crate::citadel_orbital::apply_mission_result(
            &mut r,
            crate::citadel_orbital::CitadelMissionResult {
                kind: crate::citadel_orbital::CitadelMissionKind::TsfInterdictionPatrol,
                succeeded: true,
                docked_module: Some(crate::citadel_orbital::CitadelModuleId::Entertainment081),
                discovered_mask: 0,
                runners_disabled: 2,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_P1_RDY, 0), Some(Some(1)));
        let tsf_post_sortie1 = signed_rep_get(&r.server, GLOBAL_REP_TSF);
        let exch_post_sortie1 = signed_rep_get(&r.server, GLOBAL_REP_EXCH);
        let rep_post_sortie1 = signed_rep_get(&r.server, GLOBAL_REP_REPUB);

        run_custom_dialogue_script(&mut r, S_ACT_PAT1_FIN, 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_PATROL_Q), 2);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), tsf_post_sortie1 + 12);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_EXCH), exch_post_sortie1 - 8);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_REPUB), rep_post_sortie1 + 6);

        // Warrant #2 likewise refuses debrief until a second orbital patrol sortie completes!
        run_custom_dialogue_script(&mut r, S_ACT_PAT2_ACC, 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_P2_PEND, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_P2_RDY, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_ACT_PAT2_FIN, 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_PATROL_Q), 3, "Warrant #2 cannot debrief before 2nd sortie");

        let _ = crate::citadel_orbital::apply_mission_result(
            &mut r,
            crate::citadel_orbital::CitadelMissionResult {
                kind: crate::citadel_orbital::CitadelMissionKind::TsfInterdictionPatrol,
                succeeded: true,
                docked_module: Some(crate::citadel_orbital::CitadelModuleId::Entertainment081),
                discovered_mask: 0,
                runners_disabled: 3,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_P2_RDY, 0), Some(Some(1)));
        let tsf_post_sortie2 = signed_rep_get(&r.server, GLOBAL_REP_TSF);
        let exch_post_sortie2 = signed_rep_get(&r.server, GLOBAL_REP_EXCH);
        let rep_post_sortie2 = signed_rep_get(&r.server, GLOBAL_REP_REPUB);

        run_custom_dialogue_script(&mut r, S_ACT_PAT2_FIN, 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_PATROL_Q), 4);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), tsf_post_sortie2 + 15);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_EXCH), exch_post_sortie2 - 10);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_REPUB), rep_post_sortie2 + 8);
        assert!(r.server.dialogue.custom_dlgs.contains_key(crate::faction_bridge::DLG_FACTION_DOSSIER));

        // Exit returns party cleanly back to 202tel01 promenade
        assert!(run_custom_object_script(&mut r, S_OBJ_EXIT_USE, 0));
        let back = r.creature_of(pc).unwrap().data.object.position.map(f32::from_bits);
        assert!((back[0] - TSF_PROMENADE_RETURN[0]).abs() < 0.01);
        assert!((back[1] - TSF_PROMENADE_RETURN[1]).abs() < 0.01);
    }

    #[test]
    fn live_202tel_walkmesh_verifies_portal_return_and_wing_zero_collision() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "202tel").expect("load 202tel");
        let mut r = Runner::new(server, defs);
        ensure_module_hooks(&mut r);

        let wm = &r.server.area.as_ref().unwrap().walkmesh;
        // 1. Both portal and return points sit flush on retail `202tel01` far-west corridor walkmesh!
        for (label, pt) in [
            ("TSF_PORTAL_POS", TSF_PORTAL_POS),
            ("TSF_PROMENADE_RETURN", TSF_PROMENADE_RETURN),
        ] {
            let probe = [pt[0], pt[1], pt[2] + 0.3];
            assert!(
                wm.position_walkable(probe).unwrap_or(false),
                "{label} {pt:?} must be walkable on live 202tel"
            );
            let (wz, _) = wm.compute_height(probe, true, None).unwrap();
            assert!(
                (pt[2] - wz).abs() < 0.05,
                "{label} Z mismatch: expected {:.4}, got {:.4}",
                pt[2],
                wz
            );
        }

        // 2. Verify geometric clearance from retail WP_guard_12, d_Station, Bench2, and Inspector Varek!
        let dist2d = |a: [f32; 3], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(dist2d(TSF_PORTAL_POS, [-39.44, -33.79]) > 2.5, "clear of WP_guard_12");
        assert!(dist2d(TSF_PORTAL_POS, [-30.28, -36.00]) > 6.5, "clear of d_Station");
        assert!(dist2d(TSF_PORTAL_POS, [-24.00, -15.00]) > 20.0, "clear of Inspector Varek");

        // 3. Verify appended `pr_tsf_wing` room walkmesh queries succeed inside live `202tel`!
        for pt in [
            TSF_WING_ENTRY_POS,
            TSF_KORR_POS,
            TSF_OPSTERM_POS,
            [-120.0, 83.0, TSF_WING_Z],
            TSF_HANGAR_TERM_POS,
            TSF_DECK_OFFICER_POS,
            [-120.0, 96.0, TSF_WING_Z],
        ] {
            let probe = [pt[0], pt[1], pt[2] + 0.3];
            assert!(
                wm.position_walkable(probe).unwrap_or(false),
                "live 202tel wing point {pt:?} must be walkable"
            );
            let (wz, _) = wm.compute_height(probe, true, None).unwrap();
            assert!((wz - TSF_WING_Z).abs() < 0.02);
        }

        // 4. Entry #29 Blocker #2: Officer Mei-Lin Korr spawns with tag `pr_tsf_korr`
        //    so `area.rs` derives `placed.template = "pr_tsf_korr"` directly on load/reload.
        let korr_id = find_creature_by_tag(&r, TAG_TSF_KORR).expect("pr_tsf_korr spawned");
        assert!(
            r.creature_of(korr_id)
                .unwrap()
                .data
                .object
                .tag
                .eq_ignore_ascii_case(TAG_TSF_KORR)
        );
    }

    #[test]
    fn epiphany_placeable_on_used_script_starts_conversation() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "202tel").expect("load 202tel");
        let mut r = Runner::new(server, defs);
        let pc = r.server.ids.allocate(false);
        let mut cr = tsl_world::Creature::new(pc);
        cr.player_created = 1;
        cr.stats.is_pc = 1;
        cr.commandable = 1;
        cr.object.set_position([0.0f32; 3].map(f32::to_bits), false);
        r.server.register_creature(cr, None);
        r.server.party.creatures.push(pc.0);
        r.server.party.controlled = Some(pc.0);

        r.server
            .dialogue
            .register_custom_dlg("pr_tel_epi1", build_portal_dlg());

        let pid = r.server.ids.allocate(false);
        let mut pl = tsl_world::Placeable::new(pid);
        pl.object.tag = b"pr_epi_surf".to_vec();
        pl.template = resref16("pr_epi_surf");
        pl.useable = 1;
        pl.scripts[12] = b"pr_epi_use".to_vec();
        pl.conversation = resref16("pr_tel_epi1");
        pl.object.set_position([0.5f32, 0.0, 0.0].map(f32::to_bits), false);
        if let Some(area) = r.server.area.as_mut() {
            pl.object.area = area.header.id;
            area.objects.insert(pid, Thing::Placeable(Box::new(pl)));
            area.add_to_list(pid);
        }
        r.server.state_mut(pid.0).records.used_by = pc.0;
        let ran = r.run_script(b"pr_epi_use", pid.0, &mut crate::script::Quiet);
        assert!(ran.is_some(), "pr_epi_use must dispatch via custom script handler");
        let queued = !r.server.state(pid.0).unwrap().actions.nodes.is_empty();
        assert!(
            queued
                || r.server
                    .dialogue
                    .dialogs
                    .values()
                    .any(|d| d.resref.eq_ignore_ascii_case("pr_tel_epi1")),
            "clicking pr_epi_surf (pr_epi_use) must queue or start ActionStartConversation for pr_tel_epi1"
        );
    }

    #[test]
    fn korr_paired_wis_int_cycles_are_escape_safe_idempotent_and_non_crossover() {
        // 1. GFF INT[2] vs WIS[3] non-crossover verification:
        //    High INT (16) + Low WIS (10) passes INT 15 ONLY, fails WIS 14.
        let mut r_int = make_runner("202tel", 16, 4);
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_KORR_INT, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_KORR_WIS, 0), Some(Some(0)));

        //    High WIS (14) + Low INT (10) passes WIS 14 ONLY, fails INT 15.
        let mut r_wis = make_runner("202tel", 10, 4);
        let wis_pc = exile_pc(&r_wis).unwrap();
        if let Some(Thing::Creature(c)) = r_wis
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(wis_pc))
        {
            c.data.stats.abilities = [12, 12, 10, 14, 12, 12]; // INT=10, WIS=14
            c.data.stats.rules.ability_modifiers = [1, 1, 1, 0, 2, 1];
        }
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_CHK_KORR_WIS, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_CHK_KORR_INT, 0), Some(Some(0)));

        // 2. Live Escape-safety + one-shot idempotent commit through `tsl-sim::dialogue` VM!
        let mut r = make_runner("202tel", 16, 4);
        set_global(&mut r, crate::faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        set_global(&mut r, crate::citadel_orbital::GLOBAL_CIT_PROSP, 72);
        set_global(&mut r, GLOBAL_CIT_TSF_OPS, 2);
        mark_hail_cleared(&mut r);
        ensure_module_hooks(&mut r);
        let pc = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc))
        {
            c.data.stats.abilities = [12, 12, 16, 15, 12, 12]; // INT=16, WIS=15
            c.data.stats.rules.ability_modifiers = [1, 1, 1, 3, 2, 1];
        }
        let korr = find_creature_by_tag(&r, TAG_TSF_KORR).expect("Korr spawned");
        let xp0 = r.creature_of(pc).unwrap().data.stats.experience;
        let ge0 = r.creature_of(pc).unwrap().data.stats.good_evil;
        let tsf0 = signed_rep_get(&r.server, GLOBAL_REP_TSF);
        let rep0 = signed_rep_get(&r.server, GLOBAL_REP_REPUB);

        // Start Korr's dialogue and Escape immediately (reply = -1, end = 0): MUST close & grant 0 XP/rep/flags!
        let mut quiet = crate::script::Quiet;
        assert!(crate::dialogue::start(&mut r, &mut quiet, korr, pc, DLG_TSF_KORR, 0));
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        crate::dialogue::reply_dialog(&mut r, &mut quiet, korr, crate::dialogue::PLAYER, -1, 0, 0, 0);
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None, "Escape must close Korr dialogue cleanly");
        assert_eq!(get_global(&r, GLOBAL_TSF_CYCLE_F), 0, "Escape must not set PR_TSF_CYCLE_F");
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0, "Escape must award 0 XP");
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), tsf0, "Escape must award 0 TSF rep");
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_REPUB), rep0, "Escape must award 0 Republic rep");

        // Verify live orbital telemetry is woven into Korr's E16 prose!
        let korr_dlg = r.server.dialogue.custom_dlgs.get(DLG_TSF_KORR).expect("Korr DLG").clone();
        let e16 = std::str::from_utf8(&korr_dlg.entries[16].text.as_ref().unwrap().strings[0].1).unwrap();
        assert!(e16.contains(crate::citadel_orbital::orbital_cycle_chokepoint_brief(72, 2)));

        // Re-open Korr's dialogue and pick R13 ([Wisdom 14]), then pick R14 ([Intelligence 15]) from E15!
        assert!(crate::dialogue::start(&mut r, &mut quiet, korr, pc, DLG_TSF_KORR, 0));
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let view0 = crate::dialogue::view(&mut r).expect("Korr E0 view");
        let r13_link = view0
            .replies
            .iter()
            .find(|&&(_, reply_idx, _, live)| reply_idx == 13 && live)
            .expect("R13 [Wisdom 14] must be offered live in Korr E0")
            .0;
        crate::dialogue::reply(&mut r, &mut quiet, korr, crate::dialogue::PLAYER, r13_link);
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        assert_eq!(get_global(&r, GLOBAL_TSF_CYCLE_F) & FLAG_KORR_WIS_CYCLE, FLAG_KORR_WIS_CYCLE);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0 + 150);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), tsf0 + 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.good_evil, ge0, "WIS Cycles check is alignment-neutral");

        // Now pick R14 ([Intelligence 15]) offered live on E15!
        let view15 = crate::dialogue::view(&mut r).expect("Korr E15 view");
        assert_eq!(view15.entry.as_ref().map(|e| e.0), Some(15));
        let r14_link = view15
            .replies
            .iter()
            .find(|&&(_, reply_idx, _, live)| reply_idx == 14 && live)
            .expect("R14 [Intelligence 15] must be offered live on Korr E15")
            .0;
        crate::dialogue::reply(&mut r, &mut quiet, korr, crate::dialogue::PLAYER, r14_link);
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let view16 = crate::dialogue::view(&mut r).expect("Korr E16 view");
        assert_eq!(view16.entry.as_ref().map(|e| e.0), Some(16));
        assert_eq!(
            get_global(&r, GLOBAL_TSF_CYCLE_F),
            FLAG_KORR_WIS_CYCLE | FLAG_KORR_INT_CYCLE
        );
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0 + 150 + 175);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), tsf0 + 5);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_REPUB), rep0 + 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.good_evil, ge0, "INT Cycles check is alignment-neutral");

        // Both conditionals hide once spent and action scripts remain strictly idempotent!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_KORR_WIS, korr), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_KORR_INT, korr), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_ACT_KORR_WIS, korr);
        run_custom_dialogue_script(&mut r, S_ACT_KORR_INT, korr);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0 + 325);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_TSF), tsf0 + 5);
        assert_eq!(signed_rep_get(&r.server, GLOBAL_REP_REPUB), rep0 + 2);
    }

    #[test]
    fn rule10_vo_audit_allows_only_verified_bespoke_korr_lines() {
        let allowed_vo: &[(&str, usize, &str)] = &[
            (DLG_TSF_HAIL, 0, "pr_tel_vo_kor01"),
            (DLG_TSF_HAIL, 5, "pr_tel_vo_kor02"),
            (DLG_TSF_HAIL, 8, "pr_tel_vo_kor03"),
            (DLG_TSF_KORR, 4, "pr_tel_vo_kor04"),
            (DLG_TSF_KORR, 8, "pr_tel_vo_kor06"),
            (DLG_TSF_KORR, 10, "pr_tel_vo_kor05"),
        ];
        let st = TsfDispatchStatus {
            hail_done: true,
            tsf_hangar_open: true,
            sponsor: TelosSponsor::Ithorians,
            patrol_stage: TsfPatrolStage::Warrant2Done,
            tsf_rep: 25,
            exch_rep: -10,
            repub_rep: 10,
        };
        let dlgs: Vec<(&str, Dlg)> = vec![
            (DLG_TSF_HAIL, build_tsf_hail_dlg(TelosSponsor::Ithorians)),
            (DLG_TSF_PORTAL, build_portal_dlg()),
            (DLG_TSF_KORR, build_korr_office_dlg_with_orbital(st, 72, 2)),
            (DLG_TSF_OPSTERM, build_ops_terminal_dlg(st)),
            (DLG_TSF_HANGAR, build_hangar_terminal_dlg(st)),
            (DLG_TSF_DECK, build_deck_officer_dlg(st)),
        ];
        let mut seen_vo = 0usize;
        for (name, dlg) in dlgs {
            for (idx, e) in dlg.entries.iter().enumerate() {
                if let Some(&(_, _, expected)) =
                    allowed_vo.iter().find(|&&(d, i, _)| d == name && i == idx)
                {
                    assert_eq!(e.sound, res(expected), "{name} E{idx} bespoke VO mismatch");
                    assert_eq!(e.no_vo, 0);
                    assert_eq!(e.sound_exists, 1);
                    seen_vo += 1;
                } else {
                    assert_eq!(e.sound, [0; 16], "Rule 10 violation: {name} E{idx} has unexpected sound");
                    assert_eq!(e.no_vo, 1, "Rule 10 violation: {name} E{idx} must set no_vo=1");
                    assert_eq!(e.sound_exists, 0);
                }
            }
            for (idx, r) in dlg.replies.iter().enumerate() {
                assert_eq!(r.sound, [0; 16], "Rule 10 violation: {name} R{idx} has unexpected sound");
                assert_eq!(r.no_vo, 1);
                assert_eq!(r.sound_exists, 0);
            }
        }
        assert_eq!(seen_vo, allowed_vo.len(), "all 6 verified bespoke Orpheus-3B Korr VO entries accounted for");
    }

    #[test]
    fn telos_takeoff_holocall_spawns_hologram_tracks_state_and_tears_down_on_complete_and_escape() {
        // 1. Escape-abort path: pre-Telos inactive -> post-Polar active -> trigger spawns hologram ->
        //    Escape closes dialog, despawns hologram immediately, restores inactive state, no re-loop!
        let mut r = make_runner("003ebo", 14, 4);
        assert!(!is_telos_takeoff_holocall_active(&r.server));
        set_global(&mut r, RETAIL_ESCAPE_TELOS, 1);
        assert!(
            is_telos_takeoff_holocall_active(&r.server),
            "post-Polar 003ebo arrival with PR_TSF_HAIL_DONE==0 must activate takeoff skybox state"
        );
        assert!(poll_tsf_orbital_hail(&mut r));
        let holo_id = find_creature_by_tag(&r, TAG_TSF_HOLO).expect("pr_tsf_holo hologram spawned");
        {
            let holo = &r.creature_of(holo_id).unwrap().data;
            assert_eq!(holo.hologram, 1, "Officer Korr must spawn with hologram flag enabled");
            assert_eq!(holo.stats.appearance_type, APP_TSF_OFFICER_FEM_01);
            assert!(holo.object.tag.eq_ignore_ascii_case(TELOS_HOLOCALL_HOLO_TAG.as_bytes()));
        }
        let owner = find_placeable_by_tag(&r, TAG_TSF_COMM_SPEAKER).expect("comm proxy owner");
        let pc = exile_pc(&r).unwrap();
        let mut quiet = crate::script::Quiet;
        assert!(crate::dialogue::start(&mut r, &mut quiet, owner, pc, DLG_TSF_HAIL, 0));
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let v0 = crate::dialogue::view(&mut r).expect("holocall E0 active");
        assert_eq!(v0.entry.as_ref().map(|e| e.3.as_str()), Some(TELOS_HOLOCALL_HOLO_TAG));
        assert!(r.server.dialogue.start_trace.speaker_misses.is_empty(), "zero GetSpeaker misses");
        assert!(is_telos_takeoff_holocall_active(&r.server));

        // Escape abort on E0 (`reply = -1, end = 0`): must despawn hologram & restore orbital skybox!
        crate::dialogue::reply_dialog(&mut r, &mut quiet, owner, crate::dialogue::PLAYER, -1, 0, 0, 0);
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None, "Escape must close pr_tsf_hail");
        assert_eq!(find_creature_by_tag(&r, TAG_TSF_HOLO), None, "Escape must despawn pr_tsf_holo");
        assert!(!is_telos_takeoff_holocall_active(&r.server), "Escape must restore orbital skybox");
        assert_eq!(get_global(&r, GLOBAL_TSF_HAIL_DONE), 0, "Escape on E0 must not mark hail done");
        assert!(!poll_tsf_orbital_hail(&mut r), "per-session latch must block Escape re-loop");

        // 2. Full completion path (`E0 -> R0 -> E1 -> R8 -> E8 -> Close`): stays active mid-call even
        //    after E1 sets PR_TSF_HAIL_DONE=1, then despawns hologram & restores skybox on close!
        let mut r2 = make_runner("003ebo", 14, 4);
        set_global(&mut r2, RETAIL_ESCAPE_TELOS, 1);
        set_global(&mut r2, crate::faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        assert!(poll_tsf_orbital_hail(&mut r2));
        let owner2 = find_placeable_by_tag(&r2, TAG_TSF_COMM_SPEAKER).unwrap();
        let pc2 = exile_pc(&r2).unwrap();
        assert!(crate::dialogue::start(&mut r2, &mut quiet, owner2, pc2, DLG_TSF_HAIL, 0));
        crate::dialogue::advance(&mut r2, &mut quiet, true, 60_000);
        // Pick R0 (standard recovery) -> E1 sets PR_TSF_HAIL_DONE = 1 mid-call
        crate::dialogue::reply(&mut r2, &mut quiet, owner2, crate::dialogue::PLAYER, 0);
        crate::dialogue::advance(&mut r2, &mut quiet, true, 60_000);
        assert_eq!(get_global(&r2, GLOBAL_TSF_HAIL_DONE), 1);
        assert!(
            is_telos_takeoff_holocall_active(&r2.server),
            "holocall skybox & hologram must remain active mid-conversation until sign-off!"
        );
        // Pick R8 (warm sign-off -> E8 -> conversation ends -> S_ACT_HOLO_END despawns hologram!)
        let v1 = crate::dialogue::view(&mut r2).expect("holocall E1 view");
        let r8_link = v1
            .replies
            .iter()
            .find(|&&(_, reply_idx, _, live)| reply_idx == 8 && live)
            .expect("R8 warm sign-off live in E1")
            .0;
        crate::dialogue::reply(&mut r2, &mut quiet, owner2, crate::dialogue::PLAYER, r8_link);
        crate::dialogue::advance(&mut r2, &mut quiet, true, 60_000);
        if crate::dialogue::running(&r2).is_some() {
            crate::dialogue::reply_dialog(&mut r2, &mut quiet, owner2, crate::dialogue::PLAYER, -1, 0, 8, 0);
            crate::dialogue::update(&mut r2, &mut quiet);
        }
        assert_eq!(crate::dialogue::running(&r2), None);
        assert_eq!(find_creature_by_tag(&r2, TAG_TSF_HOLO), None, "normal close must despawn hologram");
        assert!(!is_telos_takeoff_holocall_active(&r2.server), "normal close must restore skybox");
        assert_eq!(get_global(&r2, GLOBAL_CIT_TSF_OPEN), 1);

        // 3. Fallback empty-speaker safety & calm-tick safety-net cleanup
        let fallback_dlg = build_tsf_hail_dlg(TelosSponsor::Czerka);
        assert!(fallback_dlg.entries.iter().all(|e| e.speaker.is_empty()));
        assert_eq!(fallback_dlg.end_conversation, res(S_ACT_HOLO_END));
        assert_eq!(fallback_dlg.end_abort, res(S_ACT_HOLO_END));
        let _ = spawn_or_find_tsf_holo(&mut r2);
        assert!(find_creature_by_tag(&r2, TAG_TSF_HOLO).is_some());
        assert!(!poll_tsf_orbital_hail(&mut r2));
        assert_eq!(find_creature_by_tag(&r2, TAG_TSF_HOLO), None, "calm tick must sweep stray holo");
    }

    #[test]
    fn live_003ebo_walkmesh_verifies_telos_takeoff_holocall_cockpit_anchor_and_clearances() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "003ebo").expect("load 003ebo");
        let mut r = Runner::new(server, defs);
        let pc = r.server.ids.allocate(false);
        let mut cr = tsl_world::Creature::new(pc);
        cr.player_created = 1;
        cr.stats.is_pc = 1;
        cr.party_member = 1;
        cr.commandable = 1;
        r.server.register_creature(cr, None);
        r.server.party.creatures.push(pc.0);
        r.server.party.controlled = Some(pc.0);

        {
            let wm = &r.server.area.as_ref().unwrap().walkmesh;
            for (label, pt) in [
                ("TELOS_HOLOCALL_POS", TELOS_HOLOCALL_POS),
                ("TELOS_HOLOCALL_PC_POS", TELOS_HOLOCALL_PC_POS),
            ] {
                let probe = [pt[0], pt[1], pt[2] + 0.3];
                assert!(
                    wm.position_walkable(probe).unwrap_or(false),
                    "{label} {pt:?} must be walkable on live 003ebo.wok"
                );
                let (wz, _) = wm.compute_height(probe, true, None).unwrap();
                assert!(
                    (pt[2] - wz).abs() < 0.06,
                    "{label} Z mismatch on 003ebo.wok: expected {:.4}, got {:.4}",
                    pt[2],
                    wz
                );
            }
        }

        // Verify generous clearance from pr_goto_net, pr_tact_holo, Brianna, Mikal, and Atton's seat!
        let dist2d = |a: [f32; 3], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(dist2d(TELOS_HOLOCALL_POS, [44.80, 46.20]) > 30.0, "clear of pr_goto_net");
        assert!(dist2d(TELOS_HOLOCALL_POS, [44.20, 43.20]) > 30.0, "clear of pr_tact_holo");
        assert!(dist2d(TELOS_HOLOCALL_POS, [34.71, 27.71]) > 50.0, "clear of Brianna cargo bay");
        assert!(dist2d(TELOS_HOLOCALL_POS, [45.49, 35.36]) > 40.0, "clear of Mikal medbay");
        assert!(dist2d(TELOS_HOLOCALL_POS, [51.13, 80.87]) > 3.0, "clear of Atton pilot seat");

        // Trigger holocall live on 003ebo and verify hologram spawns cleanly on cockpit deck!
        set_global(&mut r, RETAIL_ESCAPE_TELOS, 1);
        assert!(poll_tsf_orbital_hail(&mut r));
        assert!(find_creature_by_tag(&r, TAG_TSF_HOLO).is_some());
        assert!(is_telos_takeoff_holocall_active(&r.server));
        assert!(cleanup_telos_holocall(&mut r));
        assert!(!is_telos_takeoff_holocall_active(&r.server));
    }

    #[test]
    fn holocall_respects_movies_dialogs_controlled_leader_and_retro_bg_guards() {
        // 1. Movie playback (`movies.is_playing()` and pending `movies.requests`) must block hail!
        let mut r = make_runner("003ebo", 14, 4);
        set_global(&mut r, RETAIL_ESCAPE_TELOS, 1);
        r.server.movies.load_playing = true;
        assert!(r.server.movies.is_playing());
        assert!(
            !poll_tsf_orbital_hail(&mut r),
            "load movie playback must block poll_tsf_orbital_hail"
        );
        assert_eq!(find_creature_by_tag(&r, TAG_TSF_HOLO), None);
        assert_eq!(find_placeable_by_tag(&r, TAG_TSF_COMM_SPEAKER), None);
        r.server.movies.load_playing = false;

        r.server.movies.requests.push(crate::movies::Request {
            source: crate::movies::Source::PlayMovie,
            movies: vec!["003ebo_takeoff".to_string()],
            skippable: vec![true],
            allow_skips: true,
            streaming_music: false,
            pauses_music: true,
        });
        assert!(
            !poll_tsf_orbital_hail(&mut r),
            "queued movie requests must block poll_tsf_orbital_hail"
        );
        assert_eq!(find_creature_by_tag(&r, TAG_TSF_HOLO), None);
        r.server.movies.requests.clear();

        // 2. Non-empty `server.dialogue.dialogs` (even when gui_state/gui_owner == 0) must block hail!
        let dummy_owner = spawn_placeable(
            &mut r,
            b"pr_test_busy_dlg",
            "plc_invisobj",
            "Busy Cutscene Dummy",
            PLC_APP_INVISIBLE,
            [2.0, 2.0, 0.0],
            0.0,
            false,
            "",
            "pr_test_busy",
            true,
        )
        .0;
        let busy_dlg = wrap_dlg(
            vec![rlink(0)],
            vec![entry_node("Hold position, Exile.", "", vec![rlink(0), rlink(1)])],
            vec![
                reply_node("Understood.", "", vec![]),
                reply_node("Later.", "", vec![]),
            ],
        );
        r.server.dialogue.register_custom_dlg("pr_test_busy", busy_dlg);
        let pc = exile_pc(&r).unwrap();
        let mut quiet = crate::script::Quiet;
        assert!(crate::dialogue::start(&mut r, &mut quiet, dummy_owner, pc, "pr_test_busy", 0));
        r.server.dialogue.gui_state = 0;
        r.server.dialogue.gui_owner = 0;
        assert_eq!(crate::dialogue::running(&r), None);
        assert!(!r.server.dialogue.dialogs.is_empty());
        assert!(
            !poll_tsf_orbital_hail(&mut r),
            "non-empty dialogue.dialogs must block poll_tsf_orbital_hail"
        );
        assert_eq!(find_creature_by_tag(&r, TAG_TSF_HOLO), None);
        r.server.dialogue.dialogs.clear();
        r.server.dialogue.objects.clear();

        // 3. Controlled-leader guard: controlling a companion blocks `poll_tsf_orbital_hail` AND
        //    prevents `trigger_tsf_hail_now` from forcibly teleporting the Exile to the cockpit!
        let pc_start = [1.5f32, 1.5, 0.0];
        if let Some(area) = r.server.area.as_mut() {
            area.set_position(ObjectId(pc), pc_start.map(f32::to_bits), false);
        }
        let comp_id = r.server.ids.allocate(false);
        let area_id = r.creature_of(pc).unwrap().data.object.area;
        let mut comp = tsl_world::Creature::new(comp_id);
        comp.object.area = area_id;
        comp.object.tag = b"atton".to_vec();
        comp.party_member = 1;
        comp.stats.is_pc = 0;
        comp.player_created = 0;
        r.server.register_creature(comp, None);
        r.server.party.creatures.push(comp_id.0);
        r.server.party.controlled = Some(comp_id.0);
        assert_eq!(r.server.party.controlled_creature(), comp_id.0);
        assert!(
            !poll_tsf_orbital_hail(&mut r),
            "companion-controlled party leader must block poll_tsf_orbital_hail"
        );
        assert_eq!(find_creature_by_tag(&r, TAG_TSF_HOLO), None);

        // Even a direct `trigger_tsf_hail_now` call while controlling a companion must NOT teleport Exile!
        r.server.area.as_mut().unwrap().walkmesh.rooms.clear();
        assert!(trigger_tsf_hail_now(&mut r));
        let pc_pos_after = r.creature_of(pc).unwrap().data.object.position.map(f32::from_bits);
        assert_eq!(
            pc_pos_after, pc_start,
            "trigger_tsf_hail_now must not teleport Exile while a companion is controlled"
        );

        // With Exile controlled on a fresh runner, cockpit teleport fires cleanly!
        let mut r_exile = make_runner("003ebo", 14, 4);
        r_exile.server.area.as_mut().unwrap().walkmesh.rooms.clear();
        let pc_e = exile_pc(&r_exile).unwrap();
        if let Some(area) = r_exile.server.area.as_mut() {
            area.set_position(ObjectId(pc_e), pc_start.map(f32::to_bits), false);
        }
        set_global(&mut r_exile, RETAIL_ESCAPE_TELOS, 1);
        assert!(poll_tsf_orbital_hail(&mut r_exile));
        let pc_e_pos = r_exile.creature_of(pc_e).unwrap().data.object.position.map(f32::from_bits);
        assert_eq!(
            pc_e_pos, TELOS_HOLOCALL_PC_POS,
            "controlled Exile must be positioned at TELOS_HOLOCALL_PC_POS for the cockpit holocall"
        );

        // 4. Retro-save `003EBO_BACKGROUND >= 8` guard in `is_telos_takeoff_holocall_active`:
        let mut r_bg = make_runner("003ebo", 14, 4);
        set_global(&mut r_bg, RETAIL_ESCAPE_TELOS, 1);
        set_global(&mut r_bg, RETAIL_EBO_BG, 0);
        assert!(
            is_telos_takeoff_holocall_active(&r_bg.server),
            "fresh post-Polar arrival (003EBO_BACKGROUND < 8) must activate ascent skybox pre-trigger"
        );
        set_global(&mut r_bg, RETAIL_EBO_BG, 2);
        assert!(is_telos_takeoff_holocall_active(&r_bg.server));
        set_global(&mut r_bg, RETAIL_EBO_BG, 8);
        assert!(
            !is_telos_takeoff_holocall_active(&r_bg.server),
            "retro save in open space (003EBO_BACKGROUND == 8) must NOT flash Telos ascent skybox while idle"
        );
        set_global(&mut r_bg, RETAIL_EBO_BG, 9);
        assert!(
            !is_telos_takeoff_holocall_active(&r_bg.server),
            "retro save at Malachor (003EBO_BACKGROUND == 9) must NOT flash Telos ascent skybox while idle"
        );
        // Once `pr_tsf_hail` IS actively running (hologram/dialog live), stays `true` until teardown!
        set_global(&mut r_bg, RETAIL_EBO_BG, 8);
        assert!(poll_tsf_orbital_hail(&mut r_bg));
        assert!(
            is_telos_takeoff_holocall_active(&r_bg.server),
            "active holocall with pr_tsf_holo spawned must remain true regardless of 003EBO_BACKGROUND"
        );
        assert!(cleanup_telos_holocall(&mut r_bg));
        assert!(
            !is_telos_takeoff_holocall_active(&r_bg.server),
            "skybox must drop back to false immediately after holocall teardown"
        );
    }

    #[test]
    fn entry138_rule12_13_wave5_freeze_and_entry107_core_invariants() {
        // 1. Entry #107 pure core predicates work cleanly without engine state.
        assert_eq!(
            core::resolve_sponsor_core(SponsorSignals {
                tel_control: 2,
                czerka_exch: 0,
                czerka_attack: 0,
                mercs_dead: 0,
                habat: 9,
                moza: 4,
                moza_call: true,
                shuttle_ready: 1,
                rep_czerka: -10,
                rep_ithorians: 40,
            }),
            TelosSponsor::Czerka
        );
        assert!(!core::should_trigger_hail_core(HailTriggerInput {
            in_ebon_hawk: true,
            hail_done: false,
            atris_resolved: false,
            boarding_active: true,
            visas_arriving: false,
            escaped_telos: true,
            cnpc_freed: true,
            ebo_background: 8,
        }));
        assert!(core::should_trigger_hail_core(HailTriggerInput {
            in_ebon_hawk: true,
            hail_done: false,
            atris_resolved: false,
            boarding_active: false,
            visas_arriving: false,
            escaped_telos: true,
            cnpc_freed: false,
            ebo_background: 0,
        }));
        assert!(!core::is_warrant_sortie_done(0, 1));
        assert!(core::is_warrant_sortie_done(1, 1));
        assert!(!core::is_warrant_sortie_done(1, 2));
        assert!(core::is_warrant_sortie_done(2, 2));

        // 2. Wave 5 & bespoke VO frozen verbatim checks (11/11 lines per #423).
        let hail = build_tsf_hail_dlg(TelosSponsor::Ithorians);
        let txt_of = |n: &Node| String::from_utf8_lossy(&n.text.as_ref().unwrap().strings[0].1).into_owned();
        assert_eq!(
            txt_of(&hail.entries[0]),
            "[Static breaks across the Ebon Hawk's comm array, sharpening into a crisp, composed voice] Unidentified freighter ascending from Telos polar vector -- hold course. Citadel Orbital Control has your hull transponder flagged under TSF Impound Warrant 126-B: stolen vessel, last logged departing Docking Module 126 without clearance. Identify yourself before I scramble patrol cutters."
        );
        assert_eq!(
            txt_of(&hail.entries[5]),
            "Because nothing drops through Telos's atmospheric shield grid without crossing my console first. Private bargains belong to citizens; descent vectors, transponder unlocks, and docking-bay flight plans belong to TSF Traffic Control. The minute a sponsor authorizes a shuttle voucher, it hits orbital dispatch before the fuel clamps are even off. I'm just saving you a wasted argument with customs."
        );
        assert_eq!(
            txt_of(&hail.entries[8]),
            "Transponder green, departure corridor clear. Keep your nose clean out there -- and if you want patrol work or shuttle hangar clearance, my desk is past the west service corridor in Entertainment 081. Citadel Dispatch out."
        );

        let st = TsfDispatchStatus {
            hail_done: true,
            tsf_hangar_open: true,
            sponsor: TelosSponsor::Ithorians,
            patrol_stage: TsfPatrolStage::Warrant1Active,
            tsf_rep: 12,
            exch_rep: -6,
            repub_rep: 8,
        };
        let korr = build_korr_office_dlg_with_orbital(st, 72, 2);
        assert_eq!(
            txt_of(&korr.entries[4]),
            "Warrant One logged on your ID. Our Orbital Operations Terminal right across the deck has the transponder drift vectors, and the Shuttle Hangar through the north blast arch is cleared for your launch whenever you're ready."
        );
        assert_eq!(
            txt_of(&korr.entries[8]),
            "Every spoofed transponder just went dark across the outer arc. That's the cleanest orbital grid Citadel has seen since the Mandalorian Wars ended. One thousand credits wired to your account, and Citadel Security owes you one. Whenever you fly out of this hangar, TSF lanes are yours."
        );
        assert_eq!(
            txt_of(&korr.entries[10]),
            "Through the north pressurized arch. We keep three patrol craft fueled on deck -- including our Aegis-IV interceptor cutter. Once you're flying your own orbital craft around the Citadel grid, you can dock and scramble directly through Entertainment 081 without touching the public transit cars."
        );
        assert_eq!(
            txt_of(&korr.entries[15]),
            "[Mei-Lin's hand stills over the transponder board; the crisp dispatcher cadence softens by a degree] Most pilots only notice the fines and the red lights. You're right. Half the people riding those transit cars think the war ended when Malak fell, or when the Mandalorians broke. They don't sit in a dark room watching freight traffic thin out every time a Rim relay goes quiet. You keep the locks tight because once panic hits a ring station, there's nowhere for anyone to run."
        );
        assert!(txt_of(&korr.entries[16]).starts_with(
            "[She studies the orbital ring projection for a long beat, then gives a dry, impressed nod] That's the memo Lieutenant Grenn hates reading twice."
        ));

        // 3. Entry #138 Hardened Rule 12 banned-slop & Rule 13 strict <= 190c lint on all non-frozen nodes
        //    across both sponsors, every patrol stage, and embargo vs cleared states!
        let banned = [
            "echo",
            "wound",
            "cold fracture",
            "cold shear",
            "hollow pull",
            "unbroken chain",
            "ghost-transponder",
            "ghost transponder",
            "ghosting",
            "ghost runners",
            "a brief rhythm of console",
            "a quiet, sharp laugh",
            "her voice stays steady",
            "a measured pause",
        ];
        for sponsor in [TelosSponsor::Ithorians, TelosSponsor::Czerka] {
            for stage in [
                TsfPatrolStage::None,
                TsfPatrolStage::Warrant1Active,
                TsfPatrolStage::Warrant1Done,
                TsfPatrolStage::Warrant2Active,
                TsfPatrolStage::Warrant2Done,
            ] {
                for tsf_rep in [12i8, -30] {
                    let s = TsfDispatchStatus {
                        hail_done: true,
                        tsf_hangar_open: true,
                        sponsor,
                        patrol_stage: stage,
                        tsf_rep,
                        exch_rep: -6,
                        repub_rep: 8,
                    };
                    let dlgs: [(&str, Dlg, &[usize]); 6] = [
                        ("pr_tsf_hail", build_tsf_hail_dlg(sponsor), &[0, 5, 8]),
                        ("pr_tsf_portal", build_portal_dlg(), &[]),
                        ("pr_tsf_korr", build_korr_office_dlg_with_orbital(s, 72, 2), &[4, 8, 10, 15, 16]),
                        ("pr_tsf_opsterm", build_ops_terminal_dlg(s), &[10]),
                        ("pr_tsf_hangar", build_hangar_terminal_dlg(s), &[]),
                        ("pr_tsf_deck", build_deck_officer_dlg(s), &[]),
                    ];
                    for (name, dlg, frozen) in dlgs {
                        for (i, e) in dlg.entries.iter().enumerate() {
                            if frozen.contains(&i) {
                                continue;
                            }
                            let t = txt_of(e);
                            let low = t.to_ascii_lowercase();
                            assert!(
                                t.len() <= 190,
                                "{name} ({sponsor:?}/{stage:?}/rep={tsf_rep}) E{i} exceeds Rule 13 <=190c ceiling ({} chars): {t}",
                                t.len()
                            );
                            for b in banned {
                                assert!(!low.contains(b), "{name} E{i} contains Entry #138 banned phrase `{b}`");
                            }
                        }
                        for (i, rep) in dlg.replies.iter().enumerate() {
                            let t = txt_of(rep);
                            let low = t.to_ascii_lowercase();
                            assert!(
                                t.len() <= 190,
                                "{name} ({sponsor:?}/{stage:?}) R{i} exceeds Rule 13 <=190c ceiling ({} chars): {t}",
                                t.len()
                            );
                            for b in banned {
                                assert!(!low.contains(b), "{name} R{i} contains Entry #138 banned phrase `{b}`");
                            }
                        }
                    }
                }
            }
        }
    }
}
