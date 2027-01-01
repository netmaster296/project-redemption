//! Project Redemption -- Expansion Phase D Simulation Layer:
//!
//! 1. **#9 Galactic NASCAR-Style Swoop Racing Circuit & Part Customization Garage (`PR_SWOOP_*`)**
//!    (`202tel`, `601dan`, `502ond`, `301nar`):
//!    Interactive Swoop Pit Kiosks (`pr_swoop_kiosk.glb`), Display Custom Swoop Racers
//!    (`pr_swoop_racer.glb`), and voiced Pit Chief *Rixx "Redline" Vorn*. Players can buy 3 Swoop
//!    Chassis tiers, upgrade 4 mechanical part slots (Engines, Ion Thrusters, Gyro Stabilizers,
//!    Repulsor Vanes) plus 4 visual racing liveries, and launch straight into our native 60 FPS
//!    `wgpu` 3D banked NASCAR oval races with drafting, boost/heat management, and real credit/XP
//!    payouts persisted to `GLOBALVARS.res`.
//!
//! 2. **#12 Native 3D Jedi Starfighter-Style Space Combat (`PR_SPACE_*`)** (`003ebo`):
//!    Interactive **Aegis-9 Tactical Starfighter Flight Deck Console** (`pr_flight_deck.glb`) aboard
//!    the Ebon Hawk offering 4 playable 3D arcade space-combat sorties linked directly to the
//!    campaign (Peragus Debris Skirmish, Nar Shaddaa IGBC Convoy Raid, Onderon Orbital Blockade,
//!    and Unknown Regions True Sith Dreadnought Vanguard).
//!
//! Zero retail game files on disk are modified; all globals (`<= 21` ASCII bytes) persist natively
//! through `GLOBALVARS.res`.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::phase_a::{PhaseALight, active_module_lower};
use crate::script::Runner;

// --- Persistent Globals (all <= 21 ASCII bytes for GLOBALVARS.res) ----------------------------------

/// Active Swoop Bike Chassis (`0` = Mobquet Flare-S, `1` = Aratech 74-Z, `2` = Corellian Zephyr-G).
pub const GLOBAL_SWOOP_BIKE: &str = "PR_SWOOP_BIKE";
/// Swoop Engine Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_ENG: &str = "PR_SWOOP_ENG";
/// Swoop Ion Thruster Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_THR: &str = "PR_SWOOP_THR";
/// Swoop Gyro Stabilizer Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_GYRO: &str = "PR_SWOOP_GYRO";
/// Swoop Repulsor Vanes Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_VANE: &str = "PR_SWOOP_VANE";
/// Swoop Paint Livery (`0`=Crimson GP, `1`=Republic Cyan-Gold, `2`=Sith Obsidian-Violet, `3`=Corellian Emerald).
pub const GLOBAL_SWOOP_PAINT: &str = "PR_SWOOP_PAINT";
/// Bitmask of won planetary NASCAR tracks (`bit0`=Telos, `bit1`=Dantooine, `bit2`=Onderon, `bit3`=Nar Shaddaa).
pub const GLOBAL_SWOOP_WINS: &str = "PR_SWOOP_WINS";
/// Bitmask of planetary Master Class Overdrive Gauntlets cleared (`bit0..=bit3`).
pub const GLOBAL_SWOOP_MASTER: &str = "PR_SWP_MSTR";
/// Bitmask of planetary Apex Overdrive No-Limits Legends cleared (`bit0..=bit3`).
pub const GLOBAL_SWOOP_APEX: &str = "PR_SWP_APEX";
/// `1` once the Nar Shaddaa Neon Super-Speedway Grand Prix Cup is won!
pub const GLOBAL_SWOOP_CUP: &str = "PR_SWOOP_CUP";
/// Bitmask of planetary Chief Swoop Mechanics the player has already met (`bit0`=Telos, `bit1`=Nar Shaddaa, `bit2`=Onderon).
pub const GLOBAL_SWOOP_MET: &str = "PR_SWOOP_MET";
/// Highest pit-bay rival tier beaten on each walkable swoop circuit (`0`=none, `1`=beat #3, `2`=beat #2, `3`=beat #1 Champion).
pub const GLOBAL_SWOOP_TIER_TEL: &str = "PR_SWP_T_TEL";
pub const GLOBAL_SWOOP_TIER_NAR: &str = "PR_SWP_T_NAR";
pub const GLOBAL_SWOOP_TIER_OND: &str = "PR_SWP_T_OND";
pub const GLOBAL_SWOOP_TIER_DAN: &str = "PR_SWP_T_DAN";
/// Player's recorded personal-best lap time per planet (seconds + hundredths, `0` = no time yet).
pub const GLOBAL_SWOOP_BS_TEL: &str = "PR_SWP_BS_TEL";
pub const GLOBAL_SWOOP_BM_TEL: &str = "PR_SWP_BM_TEL";
pub const GLOBAL_SWOOP_BS_NAR: &str = "PR_SWP_BS_NAR";
pub const GLOBAL_SWOOP_BM_NAR: &str = "PR_SWP_BM_NAR";
pub const GLOBAL_SWOOP_BS_OND: &str = "PR_SWP_BS_OND";
pub const GLOBAL_SWOOP_BM_OND: &str = "PR_SWP_BM_OND";
pub const GLOBAL_SWOOP_BS_DAN: &str = "PR_SWP_BS_DAN";
pub const GLOBAL_SWOOP_BM_DAN: &str = "PR_SWP_BM_DAN";

/// Entry #69 Living Swoop Leaderboards -- Player Top-4 Run Slots #2..#4 per planet
/// (Slot #1 reuses existing `PR_SWP_BS_*`/`PR_SWP_BM_*`; ALL `KIND_NUMBER` in `Image::extended`).
pub const GLOBAL_SWOOP_S2_TEL: &str = "PR_SWP_S2_TEL";
pub const GLOBAL_SWOOP_M2_TEL: &str = "PR_SWP_M2_TEL";
pub const GLOBAL_SWOOP_S3_TEL: &str = "PR_SWP_S3_TEL";
pub const GLOBAL_SWOOP_M3_TEL: &str = "PR_SWP_M3_TEL";
pub const GLOBAL_SWOOP_S4_TEL: &str = "PR_SWP_S4_TEL";
pub const GLOBAL_SWOOP_M4_TEL: &str = "PR_SWP_M4_TEL";

pub const GLOBAL_SWOOP_S2_NAR: &str = "PR_SWP_S2_NAR";
pub const GLOBAL_SWOOP_M2_NAR: &str = "PR_SWP_M2_NAR";
pub const GLOBAL_SWOOP_S3_NAR: &str = "PR_SWP_S3_NAR";
pub const GLOBAL_SWOOP_M3_NAR: &str = "PR_SWP_M3_NAR";
pub const GLOBAL_SWOOP_S4_NAR: &str = "PR_SWP_S4_NAR";
pub const GLOBAL_SWOOP_M4_NAR: &str = "PR_SWP_M4_NAR";

pub const GLOBAL_SWOOP_S2_OND: &str = "PR_SWP_S2_OND";
pub const GLOBAL_SWOOP_M2_OND: &str = "PR_SWP_M2_OND";
pub const GLOBAL_SWOOP_S3_OND: &str = "PR_SWP_S3_OND";
pub const GLOBAL_SWOOP_M3_OND: &str = "PR_SWP_M3_OND";
pub const GLOBAL_SWOOP_S4_OND: &str = "PR_SWP_S4_OND";
pub const GLOBAL_SWOOP_M4_OND: &str = "PR_SWP_M4_OND";

pub const GLOBAL_SWOOP_S2_DAN: &str = "PR_SWP_S2_DAN";
pub const GLOBAL_SWOOP_M2_DAN: &str = "PR_SWP_M2_DAN";
pub const GLOBAL_SWOOP_S3_DAN: &str = "PR_SWP_S3_DAN";
pub const GLOBAL_SWOOP_M3_DAN: &str = "PR_SWP_M3_DAN";
pub const GLOBAL_SWOOP_S4_DAN: &str = "PR_SWP_S4_DAN";
pub const GLOBAL_SWOOP_M4_DAN: &str = "PR_SWP_M4_DAN";

/// Entry #69 Dynamic Rival Comeback tiers (`0..=3`), active upset flags (`0`/`1`), and posted
/// rival comeback lap times `(sec, cs)` per track (`Image::extended`, `0` vanilla slots).
pub const GLOBAL_SWOOP_CB_TEL: &str = "PR_SWP_CB_TEL";
pub const GLOBAL_SWOOP_CB_NAR: &str = "PR_SWP_CB_NAR";
pub const GLOBAL_SWOOP_CB_OND: &str = "PR_SWP_CB_OND";
pub const GLOBAL_SWOOP_CB_DAN: &str = "PR_SWP_CB_DAN";

pub const GLOBAL_SWOOP_CA_TEL: &str = "PR_SWP_CA_TEL";
pub const GLOBAL_SWOOP_CA_NAR: &str = "PR_SWP_CA_NAR";
pub const GLOBAL_SWOOP_CA_OND: &str = "PR_SWP_CA_OND";
pub const GLOBAL_SWOOP_CA_DAN: &str = "PR_SWP_CA_DAN";

pub const GLOBAL_SWOOP_RS_TEL: &str = "PR_SWP_RS_TEL";
pub const GLOBAL_SWOOP_RM_TEL: &str = "PR_SWP_RM_TEL";
pub const GLOBAL_SWOOP_RS_NAR: &str = "PR_SWP_RS_NAR";
pub const GLOBAL_SWOOP_RM_NAR: &str = "PR_SWP_RM_NAR";
pub const GLOBAL_SWOOP_RS_OND: &str = "PR_SWP_RS_OND";
pub const GLOBAL_SWOOP_RM_OND: &str = "PR_SWP_RM_OND";
pub const GLOBAL_SWOOP_RS_DAN: &str = "PR_SWP_RS_DAN";
pub const GLOBAL_SWOOP_RM_DAN: &str = "PR_SWP_RM_DAN";

/// Cross-planet / cross-track swoop rival progression counter (`u8`), last visited planet bucket
/// (`0..=5`), and one-shot wire bark notification bitmask (`bits 0..=3`).
pub const GLOBAL_SWOOP_PROGR: &str = "PR_SWP_PROGR";
pub const GLOBAL_SWOOP_LAST_T: &str = "PR_SWP_LAST_T";
pub const GLOBAL_SWOOP_NOTIF: &str = "PR_SWP_NOTIF";

/// All 43 Entry #69 Living Swoop Leaderboard `Image::extended` globals (`<= 21` ASCII bytes).
pub const ALL_LIVING_SWOOP_GLOBALS: [&str; 43] = [
    GLOBAL_SWOOP_S2_TEL, GLOBAL_SWOOP_M2_TEL, GLOBAL_SWOOP_S3_TEL, GLOBAL_SWOOP_M3_TEL,
    GLOBAL_SWOOP_S4_TEL, GLOBAL_SWOOP_M4_TEL,
    GLOBAL_SWOOP_S2_NAR, GLOBAL_SWOOP_M2_NAR, GLOBAL_SWOOP_S3_NAR, GLOBAL_SWOOP_M3_NAR,
    GLOBAL_SWOOP_S4_NAR, GLOBAL_SWOOP_M4_NAR,
    GLOBAL_SWOOP_S2_OND, GLOBAL_SWOOP_M2_OND, GLOBAL_SWOOP_S3_OND, GLOBAL_SWOOP_M3_OND,
    GLOBAL_SWOOP_S4_OND, GLOBAL_SWOOP_M4_OND,
    GLOBAL_SWOOP_S2_DAN, GLOBAL_SWOOP_M2_DAN, GLOBAL_SWOOP_S3_DAN, GLOBAL_SWOOP_M3_DAN,
    GLOBAL_SWOOP_S4_DAN, GLOBAL_SWOOP_M4_DAN,
    GLOBAL_SWOOP_CB_TEL, GLOBAL_SWOOP_CB_NAR, GLOBAL_SWOOP_CB_OND, GLOBAL_SWOOP_CB_DAN,
    GLOBAL_SWOOP_CA_TEL, GLOBAL_SWOOP_CA_NAR, GLOBAL_SWOOP_CA_OND, GLOBAL_SWOOP_CA_DAN,
    GLOBAL_SWOOP_RS_TEL, GLOBAL_SWOOP_RM_TEL, GLOBAL_SWOOP_RS_NAR, GLOBAL_SWOOP_RM_NAR,
    GLOBAL_SWOOP_RS_OND, GLOBAL_SWOOP_RM_OND, GLOBAL_SWOOP_RS_DAN, GLOBAL_SWOOP_RM_DAN,
    GLOBAL_SWOOP_PROGR, GLOBAL_SWOOP_LAST_T, GLOBAL_SWOOP_NOTIF,
];

/// Bitmask of cleared Ebon Hawk Ace Combat space sorties (`bit0..=bit7` low byte, `bit8..=bit15` high byte).
pub const GLOBAL_SPACE_MISSIONS: &str = "PR_SPACE_MISSIONS";
pub const GLOBAL_SPACE_MISSIONS_HI: &str = "PR_SPC_MISS2";
/// Ace Pilot Rank (`0..=9`, total distinct sorties cleared).
pub const GLOBAL_SPACE_RANK: &str = "PR_SPACE_RANK";
/// `1` once the Ebon Hawk Ordnance Bay has been initialized with starter magazines.
pub const GLOBAL_SPACE_INIT: &str = "PR_SPC_INIT";
/// Remaining CM-3 Homing Concussion Missiles (`0..=24`).
pub const GLOBAL_SPACE_CMSL: &str = "PR_SPC_CMSL";
/// Remaining Heavy Proton Torpedoes (`0..=8`).
pub const GLOBAL_SPACE_PTOR: &str = "PR_SPC_PTOR";
/// Remaining S-4 Quad-Lock Cluster Concussion Pods (`0..=12`).
pub const GLOBAL_SPACE_CLST: &str = "PR_SPC_CLST";
/// Remaining Chaff & Sensor Decoy Flares (`0..=6`).
pub const GLOBAL_SPACE_FLAR: &str = "PR_SPC_FLAR";
/// Swiveling Dorsal/Ventral Turret & Heavy Laser Coil Tier (`0..=3`).
pub const GLOBAL_SPACE_TURR: &str = "PR_SPC_TURR";
/// Deflector Shield Capacitor & Hull Armor Tier (`0..=3`).
pub const GLOBAL_SPACE_SHLD: &str = "PR_SPC_SHLD";
/// Sublight Ion Drive & High-G Vector Thruster Tier (`0..=3`).
pub const GLOBAL_SPACE_ENG: &str = "PR_SPC_ENG";
/// Quick-Lock Targeting Computer & Seeker Avionics Tier (`0..=3`).
pub const GLOBAL_SPACE_AVION: &str = "PR_SPC_AVION";
/// Unlocked AC8 Special Weapons bitmask (`bit0`=QAAM High-Agility Missiles, `bit1`=Heavy Ion Pulse Cannon).
pub const GLOBAL_SPACE_SPW: &str = "PR_SPC_SPW";
/// Bitmask of discovered Galactic Space Combat Sidequests (`bit0..=bit7` low byte, `bit8..=bit15` high byte).
pub const GLOBAL_SPACE_DISCOVERED: &str = "PR_SPC_DISC";
pub const GLOBAL_SPACE_DISCOVERED_HI: &str = "PR_SPC_DISC2";
/// `1` once Galactic Economy & Republic Stability baseline globals have been initialized.
pub const GLOBAL_ECON_INIT: &str = "PR_ECON_INIT";
/// Republic Economic Stability Index (`0..=100`, starts at `38` -- directly drives G0-T0's goal of stabilizing the Republic!).
pub const GLOBAL_REP_STABILITY: &str = "PR_REP_STAB";
/// Galactic Faction Economic Superiority scores (`0..=100`): Republic, Exchange, Hutt Cartel, Mandalorians.
pub const GLOBAL_ECON_REPUBLIC: &str = "PR_ECON_REP";
pub const GLOBAL_ECON_EXCHANGE: &str = "PR_ECON_EXC";
pub const GLOBAL_ECON_HUTT: &str = "PR_ECON_HUT";
pub const GLOBAL_ECON_MANDO: &str = "PR_ECON_MND";
/// G0-T0 Republic Stabilization Dividend milestone tier claimed (`0..=3`: 55% / 75% / 90% stability!).
pub const GLOBAL_GOTO_STAB_TIER: &str = "PR_G0T0_STAB";
/// `1` once G0-T0 has introduced the Galactic Economy / Republic Stabilization mechanic in dialogue.
pub const GLOBAL_ECON_UNLOCKED: &str = "PR_ECON_UNLOCKED";
/// `1` once Mandalore / Kelborn has unlocked the Dxun Mandalorian live-fire space trials.
pub const GLOBAL_MANDO_TRIALS: &str = "PR_MANDO_TRIALS";
/// `1` once the Exile reaches the Onderon Iziz civil-war arc (`502ond`-`505ond` / `510ond`).
pub const GLOBAL_OND_ARC: &str = "PR_OND_ARC";

/// Vanilla KOTOR II `PARTYTABLE.res` companion slot indices (`0..=11`).
pub const NPC_MANDALORE: usize = 2;
pub const NPC_G0T0: usize = 3;

// --- Templates, Tags & Dialogues (<= 16 ASCII bytes) ------------------------------------------------

pub const TPL_SWOOP_KIOSK: &str = "pr_swoop_kiosk";
pub const TPL_SWOOP_RACER: &str = "pr_swoop_racer";
pub const TPL_SWOOP_PADDOCK: &str = "pr_swoop_paddock";
pub const TPL_FLIGHT_DECK: &str = "pr_flight_deck";

pub const TAG_SWOOP_KIOSK: &[u8] = b"pr_swoop_kiosk";
pub const TAG_SWOOP_RACER: &[u8] = b"pr_swoop_racer";
pub const TAG_SWOOP_PADDOCK: &[u8] = b"pr_swp_paddock";
pub const TAG_SWOOP_EXIT: &[u8] = b"pr_swp_exit";
pub const TAG_SWOOP_RIXX: &[u8] = b"pr_swp_rixx";
pub const TAG_SWOOP_MECH: &[u8] = b"pr_swp_mech";
pub const TAG_SWOOP_MERCH: &[u8] = b"pr_swp_merch";
pub const TAG_SWOOP_MARSHAL: &[u8] = b"pr_swp_marshal";
pub const TAG_SWOOP_STORE: &str = "pr_swp_store";
pub const TAG_FLIGHT_DECK: &[u8] = b"pr_flight_deck";

pub const DLG_SWOOP_GARAGE: &str = "pr_swp_garage";
pub const DLG_SWOOP_BIKE: &str = "pr_swp_bike";
pub const DLG_G0T0_ECON_INTRO: &str = "pr_g0t0_econ";
pub const DLG_MANDO_TRIAL_INTRO: &str = "pr_mndo_trl";
pub const DLG_MECH_TEL: &str = "pr_mech_tel";
pub const DLG_MECH_NAR: &str = "pr_mech_nar";
pub const DLG_MECH_OND: &str = "pr_mech_ond";
pub const DLG_MERCH_TEL: &str = "pr_merch_tel";
pub const DLG_MERCH_NAR: &str = "pr_merch_nar";
pub const DLG_MERCH_OND: &str = "pr_merch_ond";
pub const DLG_MARS_TEL: &str = "pr_mars_tel";
pub const DLG_MARS_NAR: &str = "pr_mars_nar";
pub const DLG_MARS_OND: &str = "pr_mars_ond";
pub const DLG_SPEC_ACCEL: &str = "pr_spec_accel";
pub const DLG_SPEC_TURN: &str = "pr_spec_turn";
pub const DLG_SPEC_GEAR: &str = "pr_spec_gear";
pub const DLG_RCR_TEL_3: &str = "pr_rcr_tel3";
pub const DLG_RCR_TEL_2: &str = "pr_rcr_tel2";
pub const DLG_RCR_TEL_1: &str = "pr_rcr_tel1";
pub const DLG_RCR_NAR_3: &str = "pr_rcr_nar3";
pub const DLG_RCR_NAR_2: &str = "pr_rcr_nar2";
pub const DLG_RCR_NAR_1: &str = "pr_rcr_nar1";
pub const DLG_RCR_OND_3: &str = "pr_rcr_ond3";
pub const DLG_RCR_OND_2: &str = "pr_rcr_ond2";
pub const DLG_RCR_OND_1: &str = "pr_rcr_ond1";
pub const DLG_FLIGHT_DECK: &str = "pr_flight_deck";

// --- Custom Object & Dialogue Script Names (<= 16 ASCII bytes) --------------------------------------

const S_OBJ_SWOOP_USE: &str = "pr_swp_use";
const S_OBJ_BIKE_USE: &str = "pr_swp_bike_u";
const S_OBJ_EXIT_USE: &str = "pr_swp_exit_u";
const S_OBJ_FLIGHT_USE: &str = "pr_flt_use";
const S_SWP_OPEN_SHOP: &str = "pr_swp_shop";
const S_SWP_LEAVE_HUB: &str = "pr_swp_leave";
const S_SWP_GO_HERE: &str = "pr_swp_gohere";
const S_SWP_MET_TEL: &str = "pr_swp_mt0";
const S_SWP_MET_NAR: &str = "pr_swp_mt1";
const S_SWP_MET_OND: &str = "pr_swp_mt2";
const S_SWP_SET_TEL: &str = "pr_swp_sm0";
const S_SWP_SET_NAR: &str = "pr_swp_sm1";
const S_SWP_SET_OND: &str = "pr_swp_sm2";
const S_SWP_TEL_GE1: &str = "pr_swp_t1";
const S_SWP_TEL_GE2: &str = "pr_swp_t2";
const S_SWP_TEL_GE3: &str = "pr_swp_t3";
const S_SWP_TEL_CHMP_F: &str = "pr_swp_t3f";
const S_SWP_NAR_GE1: &str = "pr_swp_n1";
const S_SWP_NAR_GE2: &str = "pr_swp_n2";
const S_SWP_NAR_GE3: &str = "pr_swp_n3";
const S_SWP_OND_GE1: &str = "pr_swp_o1";
const S_SWP_OND_GE2: &str = "pr_swp_o2";
const S_SWP_OND_GE3: &str = "pr_swp_o3";

const S_SWP_IS_CHMP: &str = "pr_swp_ischmp";
const S_SWP_CAN_B1: &str = "pr_swp_cb1";
const S_SWP_CAN_B2: &str = "pr_swp_cb2";
const S_SWP_BUY_B1: &str = "pr_swp_bb1";
const S_SWP_BUY_B2: &str = "pr_swp_bb2";
const S_SWP_UP_ENG: &str = "pr_swp_ueng";
const S_SWP_UP_THR: &str = "pr_swp_uthr";
const S_SWP_UP_GYR: &str = "pr_swp_ugyr";
const S_SWP_UP_VAN: &str = "pr_swp_uvan";
const S_SWP_PNT_0: &str = "pr_swp_pnt0";
const S_SWP_PNT_1: &str = "pr_swp_pnt1";
const S_SWP_PNT_2: &str = "pr_swp_pnt2";
const S_SWP_PNT_3: &str = "pr_swp_pnt3";
const S_SWP_PNT_4: &str = "pr_swp_pnt4";
const S_SWP_GO_TEL: &str = "pr_swp_gotel";
const S_SWP_GO_DAN: &str = "pr_swp_godan";
const S_SWP_GO_OND: &str = "pr_swp_goond";
const S_SWP_GO_NAR: &str = "pr_swp_gonar";
const S_SWP_MSTR_HERE: &str = "pr_swp_m_here";
const S_SWP_MSTR_ANY: &str = "pr_swp_m_any";
const S_SWP_MSTR_TEL: &str = "pr_swp_m_tel";
const S_SWP_MSTR_DAN: &str = "pr_swp_m_dan";
const S_SWP_MSTR_OND: &str = "pr_swp_m_ond";
const S_SWP_MSTR_NAR: &str = "pr_swp_m_nar";
const S_SWP_MSTR_CLR: &str = "pr_swp_m_clr";
const S_SWP_APEX_OK: &str = "pr_swp_apx_ok";
const S_SWP_GO_MHERE: &str = "pr_swp_gomh";
const S_SWP_GO_AHERE: &str = "pr_swp_goah";
const S_SWP_GO_MTEL: &str = "pr_swp_gomt";
const S_SWP_GO_MDAN: &str = "pr_swp_gomd";
const S_SWP_GO_MOND: &str = "pr_swp_gomo";
const S_SWP_GO_MNAR: &str = "pr_swp_gomn";
const S_SWP_GO_ATEL: &str = "pr_swp_goat";
const S_SWP_GO_ADAN: &str = "pr_swp_goad";
const S_SWP_GO_AOND: &str = "pr_swp_goao";
const S_SWP_GO_ANAR: &str = "pr_swp_goan";
const S_SWP_UP_ANY: &str = "pr_swp_upany";
const S_SWP_UP_HERE: &str = "pr_swp_uphr";

const S_SPC_GO_PER: &str = "pr_spc_goper";
const S_SPC_GO_NAR: &str = "pr_spc_gonar";
const S_SPC_GO_OND: &str = "pr_spc_goond";
const S_SPC_GO_UNK: &str = "pr_spc_gounk";
const S_SPC_GO_DXN: &str = "pr_spc_godxn";
const S_SPC_GO_HUT: &str = "pr_spc_gohut";
const S_SPC_GO_EXC: &str = "pr_spc_goexc";
const S_SPC_GO_REP: &str = "pr_spc_gorep";
const S_SPC_GO_TEL: &str = "pr_spc_gotel";
const S_SPC_RST_ALL: &str = "pr_spc_rstall";
const S_SPC_RST_CMSL: &str = "pr_spc_rcmsl";
const S_SPC_RST_PTOR: &str = "pr_spc_rptor";
const S_SPC_RST_CLST: &str = "pr_spc_rclst";
const S_SPC_RST_FLAR: &str = "pr_spc_rflar";
const S_SPC_UP_TURR: &str = "pr_spc_uturr";
const S_SPC_UP_SHLD: &str = "pr_spc_ushld";
const S_SPC_UP_ENG: &str = "pr_spc_ueng";
const S_SPC_UP_AVION: &str = "pr_spc_uavio";
const S_SPC_BUY_QAAM: &str = "pr_spc_bqaam";
const S_SPC_BUY_ION: &str = "pr_spc_bion";
const S_SPC_G0T0_CLM: &str = "pr_spc_g0clm";
const S_SPC_G0T0_INTRO: &str = "pr_spc_g0int";
const S_SPC_MANDO_INTRO: &str = "pr_spc_mndin";
const S_SPC_DISC_TEL: &str = "pr_spc_dtel";
const S_SPC_DISC_NAR: &str = "pr_spc_dnar";
const S_SPC_DISC_OND: &str = "pr_spc_dond";

/// Exported HoloNet Breaking Bulletins for Phase D!
pub const S_HN_SWP_CUP: &str = "pr_hn_swp_ok";
pub const S_HN_SWP_UPSET: &str = "pr_hn_swp_up";
pub const S_HN_SPC_ACE: &str = "pr_hn_spc_ok";
pub const S_HN_SPC_ECON: &str = "pr_hn_spc_ec";

// --- Entry #69 Living Swoop Leaderboards & Rival Reclaim Bounties (Portable Engine Core) ------------

pub const MAX_PLAYER_LEADERBOARD_RUNS: usize = 4;
pub const MAX_RIVAL_COMEBACK_TIERS: u8 = 3;
/// Championship Reclaim Prize Purses across Rival Comebacks `1..=3` (Entry #69).
pub const RECLAIM_PURSE_TIERS: [u32; 3] = [1000, 1750, 2500];
/// Minimum and maximum fair rival comeback time shaves in centiseconds (`0.35..=0.85 s`).
pub const MIN_COMEBACK_SHAVE_CS: u32 = 35;
pub const MAX_COMEBACK_SHAVE_CS: u32 = 85;
/// Modest one-time XP granted upon reclaiming a rival comeback record.
const RECLAIM_BOUNTY_XP: i32 = 50;

// Dry, grounded KOTOR II pit-crew VO lines staged silent (`sound = ""`, Rule 10) for Wave 6 Orpheus-3B.
const RIXX_UPSET_SPOKEN: &str =
    "Hold up, spacer -- the timing wire just lit up. Somebody beat your mark while you were off-station, and the circuit posted a reclaim purse.";
const RIXX_BOARDS_SPOKEN: &str =
    "Pick a circuit. I track the canon pros, your top four runs, and any live reclaim purse on the board.";
const MARSHAL_TEL_UPSET_SPOKEN: &str =
    "Bad news on the Citadel clock, pilot -- your #1 record just got beaten. Put a faster lap down and the reclaim purse is yours.";
const MARSHAL_NAR_UPSET_SPOKEN: &str =
    "Timing board just flipped on the neon strip, spacer. Your crown got taken, and the desk hung a reclaim purse on #1.";
const MARSHAL_OND_UPSET_SPOKEN: &str =
    "Iziz wire just posted a new #1 lap, offworlder. Beat the new mark on this skyway and you collect the reclaim purse.";

/// Entry #42 / Rule 10 per-line emotional acting direction entry for Wave 6 Swoop Leaderboard VO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwoopVoDirection {
    pub proposed_vo_resref: &'static str,
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub module: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub acting_direction: &'static str,
    pub line_text: &'static str,
}

pub const SWOOP_LEADERBOARD_VO_NOTES: [SwoopVoDirection; 5] = [
    SwoopVoDirection {
        proposed_vo_resref: "pr_w6_swp01",
        dlg_resref: DLG_SWOOP_GARAGE,
        node_id: "E8",
        module: "211tel/301nar/502ond",
        speaker_name: "Rixx 'Redline' Vorn",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Brisk, raspy pit-chief urgency cutting straight to business; wry competitive grin on 'reclaim purse', zero melodrama.",
        line_text: RIXX_UPSET_SPOKEN,
    },
    SwoopVoDirection {
        proposed_vo_resref: "pr_w6_swp02",
        dlg_resref: DLG_SWOOP_GARAGE,
        node_id: "E9",
        module: "211tel/301nar/502ond",
        speaker_name: "Rixx 'Redline' Vorn",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Casual, matter-of-fact pit-garage banter tapping a greasy datapad; grounded spacer cadence with zero hype.",
        line_text: RIXX_BOARDS_SPOKEN,
    },
    SwoopVoDirection {
        proposed_vo_resref: "pr_w6_swp03",
        dlg_resref: DLG_MARS_TEL,
        node_id: "E5",
        module: "211tel",
        speaker_name: "Reevo (Track Marshal)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Clipped, businesslike Citadel race-marshal callout over hangar engine hum; dry challenge daring the pilot back onto the line.",
        line_text: MARSHAL_TEL_UPSET_SPOKEN,
    },
    SwoopVoDirection {
        proposed_vo_resref: "pr_w6_swp04",
        dlg_resref: DLG_MARS_NAR,
        node_id: "E5",
        module: "371nar",
        speaker_name: "Borr-K (Circuit Marshal)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Gravelly, amused Nar Shaddaa track-boss delivery savoring fresh betting action; tough street cadence without shouting.",
        line_text: MARSHAL_NAR_UPSET_SPOKEN,
    },
    SwoopVoDirection {
        proposed_vo_resref: "pr_w6_swp05",
        dlg_resref: DLG_MARS_OND,
        node_id: "E5",
        module: "510ond",
        speaker_name: "Dax-Lo (Skyway Marshal)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Crisp, steady Iziz skyway official announcing a fresh track record with understated professional respect.",
        line_text: MARSHAL_OND_UPSET_SPOKEN,
    },
];

/// Exports all Wave 6 Living Swoop Leaderboard per-line VO acting notes for `@vo-director` & Lane C.
pub fn swoop_leaderboard_vo_notes() -> &'static [SwoopVoDirection] {
    &SWOOP_LEADERBOARD_VO_NOTES
}

const _: () = {
    const fn assert_ascii(s: &str) {
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            assert!(b[i] >= 0x20 && b[i] <= 0x7E);
            i += 1;
        }
    }
    const fn assert_resref_lower(s: &str) {
        let b = s.as_bytes();
        assert!(!b.is_empty() && b.len() <= 16);
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
            i += 1;
        }
    }
    let mut g = 0;
    while g < ALL_LIVING_SWOOP_GLOBALS.len() {
        let s = ALL_LIVING_SWOOP_GLOBALS[g];
        let b = s.as_bytes();
        assert!(b.len() >= 4 && b.len() <= 21);
        assert!(b[0] == b'P' && b[1] == b'R' && b[2] == b'_');
        assert_ascii(s);
        g += 1;
    }
    assert_resref_lower(S_SWP_UP_ANY);
    assert_resref_lower(S_SWP_UP_HERE);
    assert_resref_lower(S_HN_SWP_UPSET);
    let mut v = 0;
    while v < SWOOP_LEADERBOARD_VO_NOTES.len() {
        let n = &SWOOP_LEADERBOARD_VO_NOTES[v];
        assert_resref_lower(n.proposed_vo_resref);
        assert_resref_lower(n.dlg_resref);
        assert!(!n.canonical_no_clone);
        assert!(n.acting_direction.len() >= 40);
        assert_ascii(n.acting_direction);
        assert_ascii(n.line_text);
        v += 1;
    }
};

/// Single row on a circuit's sorted Living Swoop Leaderboard (shared by sim & `phase_d_arcade`).
#[derive(Clone, Debug, PartialEq)]
pub struct SwoopBoardRow {
    pub rank: u8,
    pub name: String,
    pub time_s: f32,
    pub is_player: bool,
    pub is_comeback_rival: bool,
    /// `Some(1..=4)` for the player's Top-4 recorded runs; `None` for canon track racers.
    pub run_slot: Option<u8>,
}

/// Immediate local result of applying a finished lap to a `SwoopLeaderboardSnapshot` (keeps
/// `phase_d_arcade.rs` `[R]` rematches synchronized with `tsl-sim` persistence!).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwoopRunOutcome {
    pub entered_top4: bool,
    pub new_personal_best: bool,
    pub beat_active_record: bool,
    pub reclaimed_comeback_bounty: bool,
    pub reclaim_credits_awarded: u32,
    pub new_rank: Option<u8>,
}

/// Diegetic upset announcement emitted when an original canon rival reclaims `#1` on a track.
#[derive(Clone, Debug, PartialEq)]
pub struct RivalComebackAlert {
    pub track: SwoopTrack,
    pub tier: u8,
    pub rival_name: &'static str,
    pub rival_time_s: f32,
    pub reclaim_credits: u32,
    pub headline: String,
}

/// Portable, pure-Rust snapshot of one circuit's Living Leaderboard & Rival Reclaim Bounty state.
/// Passed to `phase_d_arcade.rs` via `set_pending_swoop_board` / `take_pending_swoop_board` so
/// `ArcadeLaunch::Swoop` and `main.rs`/`window.rs` stay 0-diff!
#[derive(Clone, Debug, PartialEq)]
pub struct SwoopLeaderboardSnapshot {
    pub track: SwoopTrack,
    pub player_name: String,
    /// Up to 4 fastest recorded player laps on this circuit, sorted ascending (seconds).
    pub player_runs_s: Vec<f32>,
    /// Highest rival comeback tier triggered on this circuit (`0..=3`).
    pub comeback_tier: u8,
    /// `true` while a rival comeback currently holds `#1` with an unclaimed Reclaim Purse.
    pub rival_reclaim_active: bool,
    /// Name of the rival who posted the comeback record (or baseline `#1` canon champ when `tier == 0`).
    pub rival_reclaim_name: &'static str,
    /// Posted rival comeback time (seconds), if `comeback_tier >= 1`.
    pub rival_reclaim_time_s: Option<f32>,
    /// Active Reclaim Prize Purse (`1000` / `1750` / `2500` cr) when `rival_reclaim_active`, else `0`.
    pub reclaim_bounty_credits: u32,
    /// Exact Entry #69 wire alert (`"[TRACK RECORD BROKEN] ..."`), when `rival_reclaim_active`.
    pub upset_headline: Option<String>,
}

impl SwoopLeaderboardSnapshot {
    /// Standalone/fallback constructor when launching outside campaign sim (e.g., CLI `--swoop`).
    pub fn default_for_track(track: SwoopTrack, prev_best_s: Option<f32>) -> Self {
        let mut runs = Vec::new();
        if let Some(t) = prev_best_s.filter(|&x| x > 1.0 && x < 250.0) {
            runs.push(t);
        }
        Self {
            track,
            player_name: "YOU (The Exile)".to_string(),
            player_runs_s: runs,
            comeback_tier: 0,
            rival_reclaim_active: false,
            rival_reclaim_name: track.canon_racer_names()[2],
            rival_reclaim_time_s: None,
            reclaim_bounty_credits: 0,
            upset_headline: None,
        }
    }

    /// Active `#1` target record time for `league`: in `Standard`, returns the rival's comeback
    /// mark whenever an upset is active, otherwise the track's baseline record.
    pub fn active_record_s(&self, league: SwoopLeague) -> f32 {
        if league == SwoopLeague::Standard
            && self.rival_reclaim_active
            && let Some(rt) = self.rival_reclaim_time_s
        {
            return rt;
        }
        self.track.league_record_s(league)
    }

    /// Builds the full sorted Living Leaderboard combining the original canon KOTOR II track pros,
    /// any active/posted rival comeback mark, and up to the player's Top 4 recorded runs.
    pub fn rows(&self, player_name: &str) -> Vec<SwoopBoardRow> {
        let display_player = if player_name.trim().is_empty() {
            if self.player_name.trim().is_empty() {
                "YOU (The Exile)"
            } else {
                self.player_name.as_str()
            }
        } else {
            player_name
        };

        let times = self.track.racer_times_s();
        let names = self.track.canon_racer_names();
        let mut entries: Vec<(String, f32, bool, bool, Option<u8>)> = vec![
            (names[2].to_string(), times[2], false, false, None),
            (names[1].to_string(), times[1], false, false, None),
            (names[0].to_string(), times[0], false, false, None),
        ];

        if self.comeback_tier >= 1
            && let Some(rt) = self.rival_reclaim_time_s.filter(|&x| x > 1.0 && x < 250.0)
        {
            let mut upgraded = false;
            for entry in &mut entries {
                if entry.0.eq_ignore_ascii_case(self.rival_reclaim_name) {
                    if rt < entry.1 {
                        entry.1 = rt;
                    }
                    entry.3 = self.rival_reclaim_active;
                    upgraded = true;
                    break;
                }
            }
            if !upgraded {
                entries.push((
                    self.rival_reclaim_name.to_string(),
                    rt,
                    false,
                    self.rival_reclaim_active,
                    None,
                ));
            }
        }

        let mut player_runs: Vec<f32> = self
            .player_runs_s
            .iter()
            .copied()
            .filter(|&t| t > 1.0 && t < 250.0)
            .collect();
        player_runs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        player_runs.truncate(MAX_PLAYER_LEADERBOARD_RUNS);

        for (idx, pt) in player_runs.into_iter().enumerate() {
            let slot = (idx + 1) as u8;
            let label = if slot == 1 {
                display_player.to_string()
            } else {
                format!("{display_player} [RUN #{slot}]")
            };
            entries.push((label, pt, true, false, Some(slot)));
        }

        entries.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.cmp(&a.2)) // Tie goes to player!
                .then_with(|| a.4.cmp(&b.4))
        });

        entries
            .into_iter()
            .enumerate()
            .map(|(idx, (name, time_s, is_player, is_comeback_rival, run_slot))| SwoopBoardRow {
                rank: (idx + 1) as u8,
                name,
                time_s,
                is_player,
                is_comeback_rival,
                run_slot,
            })
            .collect()
    }

    /// Applies a locally completed lap to this snapshot (used by `phase_d_arcade.rs` so immediate
    /// post-race boards and `[R]` rematches stay 100% synced without double-displaying a bounty!).
    /// Standard Top-4 runs and Standard Rival Record-Reclaim Bounties strictly apply only to
    /// `SwoopLeague::Standard` so Gear-6 Master/Apex runs never pollute or cheese Standard boards.
    pub fn apply_local_run(&mut self, lap_s: f32, league: SwoopLeague) -> SwoopRunOutcome {
        if !(lap_s > 1.0 && lap_s < 250.0) {
            return SwoopRunOutcome::default();
        }
        let lap_cs = seconds_to_cs(lap_s);
        let target_cs = seconds_to_cs(self.active_record_s(league));
        let beat_active_record = lap_cs <= target_cs;

        if league != SwoopLeague::Standard {
            return SwoopRunOutcome {
                entered_top4: false,
                new_personal_best: false,
                beat_active_record,
                reclaimed_comeback_bounty: false,
                reclaim_credits_awarded: 0,
                new_rank: None,
            };
        }

        let prev_best_cs = self.player_runs_s.first().map(|&t| seconds_to_cs(t));
        let new_personal_best = prev_best_cs.is_none_or(|p| lap_cs < p);

        let prev_len = self.player_runs_s.len();
        let prev_fourth_cs = self
            .player_runs_s
            .get(MAX_PLAYER_LEADERBOARD_RUNS - 1)
            .map(|&t| seconds_to_cs(t));
        let entered_top4 = prev_len < MAX_PLAYER_LEADERBOARD_RUNS
            || prev_fourth_cs.is_none_or(|fourth| lap_cs < fourth);

        if entered_top4 {
            self.player_runs_s.push(cs_to_seconds(lap_cs));
            self.player_runs_s
                .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            self.player_runs_s.truncate(MAX_PLAYER_LEADERBOARD_RUNS);
        }

        let mut reclaimed_comeback_bounty = false;
        let mut reclaim_credits_awarded = 0u32;
        if self.rival_reclaim_active
            && let Some(rt) = self.rival_reclaim_time_s
            && lap_cs <= seconds_to_cs(rt)
        {
            reclaimed_comeback_bounty = true;
            reclaim_credits_awarded = self.reclaim_bounty_credits;
            self.rival_reclaim_active = false;
            self.reclaim_bounty_credits = 0;
            self.upset_headline = None;
        }

        let rows = self.rows(&self.player_name);
        let new_rank = rows
            .iter()
            .find(|r| r.is_player && (seconds_to_cs(r.time_s) == lap_cs))
            .map(|r| r.rank);

        SwoopRunOutcome {
            entered_top4,
            new_personal_best,
            beat_active_record,
            reclaimed_comeback_bounty,
            reclaim_credits_awarded,
            new_rank,
        }
    }
}

#[inline]
fn seconds_to_cs(secs: f32) -> u32 {
    (secs.clamp(0.0, 255.99) * 100.0).round() as u32
}

#[inline]
fn cs_to_seconds(cs: u32) -> f32 {
    (cs as f32) / 100.0
}

#[inline]
fn split_cs_to_u8(cs: u32) -> (u8, u8) {
    let clamped = cs.clamp(100, 25_000);
    ((clamped / 100).min(255) as u8, (clamped % 100).min(99) as u8)
}

#[inline]
fn join_u8_to_cs(sec: u8, cs: u8) -> Option<u32> {
    if sec == 0 && cs == 0 {
        None
    } else {
        Some((sec as u32) * 100 + (cs.min(99) as u32))
    }
}

/// Computes the fair rival comeback target time (centiseconds) for `next_tier` (`1..=3`), shaving
/// strictly `0.35..=0.85 s` off `player_best_cs` while clamping strictly at or above `track`'s
/// verified physical Standard minimum lap time (`None` if the player's mark is already too close
/// to the physical floor to shave a fair `>= 0.35 s`).
pub fn compute_rival_comeback_target_cs(
    track: SwoopTrack,
    player_best_cs: u32,
    next_tier: u8,
) -> Option<u32> {
    if !(1..=MAX_RIVAL_COMEBACK_TIERS).contains(&next_tier) {
        return None;
    }
    let floor_cs = track.min_beatable_standard_cs();
    if player_best_cs < floor_cs.saturating_add(MIN_COMEBACK_SHAVE_CS) {
        return None;
    }
    let track_offset_cs: u32 = match track {
        SwoopTrack::TelosOrbital => 0,
        SwoopTrack::DantooineTriOval => 4,
        SwoopTrack::OnderonColiseum => 8,
        SwoopTrack::NarShaddaaGrandPrix => 12,
    };
    let tier_base_shave_cs: u32 = match next_tier {
        1 => 42,
        2 => 58,
        _ => 72,
    };
    let desired_shave_cs = (tier_base_shave_cs + track_offset_cs)
        .clamp(MIN_COMEBACK_SHAVE_CS, MAX_COMEBACK_SHAVE_CS);
    let target_cs = player_best_cs.saturating_sub(desired_shave_cs).max(floor_cs);
    let actual_shave = player_best_cs.saturating_sub(target_cs);
    if (MIN_COMEBACK_SHAVE_CS..=MAX_COMEBACK_SHAVE_CS).contains(&actual_shave)
        && target_cs >= floor_cs
        && target_cs < player_best_cs
    {
        Some(target_cs)
    } else {
        None
    }
}

/// Returns the Entry #69 Championship Reclaim Prize Purse (`1,000 / 1,750 / 2,500 cr`) for comeback
/// tier `1..=3` (`0` otherwise).
pub const fn reclaim_purse_credits(tier: u8) -> u32 {
    match tier {
        1 => RECLAIM_PURSE_TIERS[0],
        2 => RECLAIM_PURSE_TIERS[1],
        3 => RECLAIM_PURSE_TIERS[2],
        _ => 0,
    }
}

/// Formats the exact Entry #69 pure-ASCII wire announcement string for a broken track record.
pub fn format_upset_headline(track: SwoopTrack, rival_name: &str, rival_time_s: f32, purse: u32) -> String {
    format!(
        "[TRACK RECORD BROKEN] {rival_name} reclaimed #1 on {} -- beat {} for {purse} cr!",
        track.short_name(),
        SwoopTrack::format_time(rival_time_s),
    )
}

// --- Track, Bike & Mission Specs Shared With `tsl-render::phase_d_arcade` ---------------------------

/// Swoop racing competition league / difficulty class.
/// - `Standard`: Standard Planetary Championship circuit (Gears 1-5).
/// - `Master`: Unlocks per planet after beating its #1 Champion! Unlocks Gear 6 Overdrive,
///   moving crimson plasma sweeper barriers, full-width jump hurdles, hotter core pressure, and
///   a one-time Master Class Purse + Obsidian-Gold Champion livery unlock.
/// - `Apex`: Ultimate No-Limits Galactic Legend Gauntlet -- unlocks once Champion on all 3 core
///   circuits (Telos, Onderon, Nar Shaddaa) OR after clearing any Master Class! 850-950+ KM/H
///   Gear 6 hyper-speed, fast sweeping plasma walls, and Phantom Legend par times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwoopLeague {
    #[default]
    Standard,
    Master,
    Apex,
}

impl SwoopLeague {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" | "std" | "normal" | "pro" => Some(Self::Standard),
            "master" | "mstr" | "overdrive" | "hard" => Some(Self::Master),
            "apex" | "legend" | "hyper" | "extreme" | "nolimits" => Some(Self::Apex),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Standard => "STANDARD CIRCUIT",
            Self::Master => "MASTER CLASS - GEAR 6",
            Self::Apex => "APEX OVERDRIVE - NO LIMITS",
        }
    }

    pub fn max_gear(self) -> u8 {
        match self {
            Self::Standard => 5,
            Self::Master | Self::Apex => 6,
        }
    }
}

/// Planetary NASCAR-style banked oval swoop circuits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwoopTrack {
    TelosOrbital,
    DantooineTriOval,
    OnderonColiseum,
    NarShaddaaGrandPrix,
}

impl SwoopTrack {
    pub const ALL: [SwoopTrack; 4] = [
        Self::TelosOrbital,
        Self::NarShaddaaGrandPrix,
        Self::OnderonColiseum,
        Self::DantooineTriOval,
    ];

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "telos" | "202tel" | "211tel" | "orbital" => Some(Self::TelosOrbital),
            "dantooine" | "601dan" | "khoonda" => Some(Self::DantooineTriOval),
            "onderon" | "502ond" | "510ond" | "iziz" => Some(Self::OnderonColiseum),
            "narshaddaa" | "nar" | "301nar" | "371nar" | "grandprix" | "gp" => Some(Self::NarShaddaaGrandPrix),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::TelosOrbital => "TELOS CITADEL SKYWAY CIRCUIT",
            Self::DantooineTriOval => "DANTOOINE KHOONDA CANYON RUN",
            Self::OnderonColiseum => "ONDERON IZIZ SKYWAY CIRCUIT",
            Self::NarShaddaaGrandPrix => "NAR SHADDAA NEON GRAND PRIX",
        }
    }

    /// Compact human-readable circuit name for wire alerts & dialogues (pure ASCII).
    pub fn short_name(self) -> &'static str {
        match self {
            Self::TelosOrbital => "Telos Citadel Skyway",
            Self::DantooineTriOval => "Dantooine Khoonda Run",
            Self::OnderonColiseum => "Onderon Iziz Skyway",
            Self::NarShaddaaGrandPrix => "Nar Shaddaa Grand Prix",
        }
    }

    /// Verified retail KOTOR II `dialog.tlk` original track racer ladder `[#3, #2, #1]`:
    /// - Telos (`dialog.tlk` `102655..102657`): `Nikylitis`, `Requel Sorm`, `Ov Darum`
    /// - Nar Shaddaa (`dialog.tlk` `19242`, `124856`, `25079`): `Queedle`, `Nodobo`, `Redros`
    /// - Onderon (`dialog.tlk` `105812..105832`): `Panar`, `M'sadaar`, `Jonra Far`
    /// - Dantooine (Khoonda circuit pros): `Verr-K`, `Doran`, `Kess`
    pub fn canon_racer_names(self) -> [&'static str; 3] {
        match self {
            Self::TelosOrbital => ["Nikylitis", "Requel Sorm", "Ov Darum"],
            Self::NarShaddaaGrandPrix => ["Queedle", "Nodobo", "Redros"],
            Self::OnderonColiseum => ["Panar", "M'sadaar", "Jonra Far"],
            Self::DantooineTriOval => ["Verr-K", "Doran", "Kess"],
        }
    }

    /// Escalating canon comeback contender (`#3 -> #2 -> #1`) for tiers `1..=3` on `self`.
    pub fn comeback_rival_name(self, tier: u8) -> &'static str {
        match (self, tier) {
            (Self::TelosOrbital, 1) => "Nikylitis",
            (Self::TelosOrbital, 2) => "Requel Sorm",
            (Self::TelosOrbital, _) => "Ov Darum",
            (Self::NarShaddaaGrandPrix, 1) => "Queedle",
            (Self::NarShaddaaGrandPrix, 2) => "Nodobo",
            (Self::NarShaddaaGrandPrix, _) => "Redros",
            (Self::OnderonColiseum, 1) => "Panar",
            (Self::OnderonColiseum, 2) => "M'sadaar",
            (Self::OnderonColiseum, _) => "Jonra Far",
            (Self::DantooineTriOval, 1) => "Verr-K",
            (Self::DantooineTriOval, 2) => "Doran",
            (Self::DantooineTriOval, _) => "Kess",
        }
    }

    /// Verified physical minimum Standard-league lap time (centiseconds) so rival comebacks are
    /// always strictly beatable in Standard Gear-5 racing (never dipping into impossible speeds).
    pub const fn min_beatable_standard_cs(self) -> u32 {
        match self {
            Self::TelosOrbital => 3250,        // 32.50 s
            Self::DantooineTriOval => 3150,    // 31.50 s
            Self::OnderonColiseum => 3025,     // 30.25 s
            Self::NarShaddaaGrandPrix => 2900, // 29.00 s
        }
    }

    /// Verified physical minimum Standard-league lap time (seconds).
    pub fn min_beatable_standard_s(self) -> f32 {
        cs_to_seconds(self.min_beatable_standard_cs())
    }

    /// 1-lap timed drag-strip + banked Podracer-style sweeping turn circuit!
    pub fn laps(self) -> u32 {
        1
    }

    /// Target track record time (seconds) to beat for 1st-place payout & vanilla swoop victory.
    pub fn target_record_s(self) -> f32 {
        match self {
            Self::TelosOrbital => 38.0,
            Self::DantooineTriOval => 37.0,
            Self::OnderonColiseum => 35.5,
            Self::NarShaddaaGrandPrix => 34.0,
        }
    }

    /// Pit-bay competing racer ladder times `[#3 Bronze, #2 Silver Rival, #1 Track Champion]` (seconds).
    pub fn racer_times_s(self) -> [f32; 3] {
        let champ = self.target_record_s();
        [champ + 6.0, champ + 3.0, champ]
    }

    /// Pit-bay competing racer names `[#3 Bronze, #2 Silver Rival, #1 Track Champion]`.
    pub fn racer_names(self) -> [&'static str; 3] {
        match self {
            Self::TelosOrbital => ["Teev-On", "Krex-Dorr", "Syla'na"],
            Self::DantooineTriOval => ["Verr-K", "Doran", "Kess"],
            Self::OnderonColiseum => ["Lorm-Va", "Krassk", "Vora-Tal"],
            Self::NarShaddaaGrandPrix => ["Greez-Ka", "Dax-Vex", "Ryla'vi"],
        }
    }

    /// Formats a lap time in seconds as `M:SS.CC` (e.g. `0:36.42`).
    pub fn format_time(secs: f32) -> String {
        let clamped = secs.clamp(0.0, 599.99);
        let mins = (clamped / 60.0).floor() as u32;
        let rem = clamped - (mins as f32) * 60.0;
        format!("{mins}:{rem:05.2}")
    }

    /// Builds the live sorted planetary standings `Vec<(rank 1..=4, name, time_s, is_player)>`.
    /// When `player_best_s` beats the existing champion, the player is listed at `#1` with their
    /// exact recorded time and the former champion shifts down to `#2`!
    pub fn standings(self, player_best_s: Option<f32>, player_name: &str) -> Vec<(u8, String, f32, bool)> {
        let times = self.racer_times_s();
        let names = self.racer_names();
        let mut rows: Vec<(String, f32, bool)> = vec![
            (names[2].to_string(), times[2], false),
            (names[1].to_string(), times[1], false),
            (names[0].to_string(), times[0], false),
        ];
        if let Some(pt) = player_best_s.filter(|&t| t > 1.0 && t < 250.0) {
            rows.push((player_name.to_string(), pt, true));
        }
        rows.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.cmp(&a.2)) // Tie goes to player!
        });
        rows.into_iter()
            .enumerate()
            .map(|(idx, (n, t, is_p))| ((idx + 1) as u8, n, t, is_p))
            .collect()
    }

    pub fn bit(self) -> u8 {
        match self {
            Self::TelosOrbital => 1 << 0,
            Self::DantooineTriOval => 1 << 1,
            Self::OnderonColiseum => 1 << 2,
            Self::NarShaddaaGrandPrix => 1 << 3,
        }
    }

    pub fn prize_credits(self) -> u32 {
        match self {
            Self::TelosOrbital => 750,
            Self::DantooineTriOval => 1100,
            Self::OnderonColiseum => 1600,
            Self::NarShaddaaGrandPrix => 3500,
        }
    }

    /// Target record time (seconds) for a specific competition league (`Standard`, `Master`, `Apex`).
    pub fn league_record_s(self, league: SwoopLeague) -> f32 {
        match (self, league) {
            (_, SwoopLeague::Standard) => self.target_record_s(),
            (Self::TelosOrbital, SwoopLeague::Master) => 31.5,
            (Self::DantooineTriOval, SwoopLeague::Master) => 30.5,
            (Self::OnderonColiseum, SwoopLeague::Master) => 29.5,
            (Self::NarShaddaaGrandPrix, SwoopLeague::Master) => 28.0,
            (Self::TelosOrbital, SwoopLeague::Apex) => 27.5,
            (Self::DantooineTriOval, SwoopLeague::Apex) => 26.8,
            (Self::OnderonColiseum, SwoopLeague::Apex) => 26.0,
            (Self::NarShaddaaGrandPrix, SwoopLeague::Apex) => 24.8,
        }
    }

    /// One-time credit purse for clearing `Master` or `Apex` on this track.
    pub fn league_prize_credits(self, league: SwoopLeague) -> u32 {
        match (self, league) {
            (_, SwoopLeague::Standard) => self.prize_credits(),
            (Self::TelosOrbital, SwoopLeague::Master) => 1800,
            (Self::DantooineTriOval, SwoopLeague::Master) => 2200,
            (Self::OnderonColiseum, SwoopLeague::Master) => 2800,
            (Self::NarShaddaaGrandPrix, SwoopLeague::Master) => 5000,
            (Self::TelosOrbital, SwoopLeague::Apex) => 3000,
            (Self::DantooineTriOval, SwoopLeague::Apex) => 3500,
            (Self::OnderonColiseum, SwoopLeague::Apex) => 4200,
            (Self::NarShaddaaGrandPrix, SwoopLeague::Apex) => 7500,
        }
    }

    /// One-time XP reward for clearing `Standard`, `Master`, or `Apex` on this track.
    /// Kept modest (`75`-`100 XP`) so swoop credit purses remain the headline reward.
    pub fn league_xp(self, league: SwoopLeague) -> i32 {
        match league {
            SwoopLeague::Standard => 75,
            SwoopLeague::Master => 100,
            SwoopLeague::Apex => 100,
        }
    }
}

/// Player's live customized swoop bike build snapshot (read directly from `GLOBALVARS.res`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwoopBuild {
    pub chassis: u8,     // 0..=2
    pub engine: u8,      // 0..=3
    pub thruster: u8,    // 0..=3
    pub gyro: u8,        // 0..=3
    pub vanes: u8,       // 0..=3
    pub paint: u8,       // 0..=3
}

impl Default for SwoopBuild {
    fn default() -> Self {
        Self {
            chassis: 0,
            engine: 0,
            thruster: 0,
            gyro: 0,
            vanes: 0,
            paint: 0,
        }
    }
}

impl SwoopBuild {
    pub fn chassis_name(self) -> &'static str {
        match self.chassis {
            1 => "ARATECH 74-Z INTERCEPTOR",
            2 => "CORELLIAN ZEPHYR-G GP",
            _ => "MOBQUET FLARE-S STOCK",
        }
    }

    /// Top cruising speed in km/h (scales meaningfully with Chassis + Engine tier).
    pub fn top_speed_kmh(self) -> f32 {
        410.0 + (self.chassis as f32) * 38.0 + (self.engine as f32) * 26.0
    }

    /// Afterburner boost surge multiplier.
    pub fn boost_bonus_kmh(self) -> f32 {
        125.0 + (self.thruster as f32) * 22.0 + (self.chassis as f32) * 12.0
    }

    /// Lateral cornering grip & bank recovery speed.
    pub fn steering_responsiveness(self) -> f32 {
        1.0 + (self.gyro as f32) * 0.14 + (self.chassis as f32) * 0.08
    }

    /// Slipstream drafting pull bonus when tucked behind an AI rival.
    pub fn draft_bonus_pct(self) -> f32 {
        0.16 + (self.vanes as f32) * 0.035
    }

    /// Primary RGB livery color for the 3D swoop bike cowling.
    pub fn livery_rgb(self) -> [f32; 3] {
        match self.paint {
            1 => [0.16, 0.72, 0.96], // Republic Cyan-Gold
            2 => [0.58, 0.18, 0.88], // Obsidian Sith Violet
            3 => [0.14, 0.82, 0.46], // Corellian Emerald-Chrome
            4 => [1.00, 0.78, 0.14], // Apex Champion Obsidian & Gold (Master Unlock!)
            _ => [0.90, 0.16, 0.14], // Crimson Grand Prix
        }
    }
}

/// Playable 3D Ace Combat 8 x KOTOR II multi-faction space-combat sorties & galactic sidequests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarfighterMission {
    PeragusDebris,
    NarShaddaaConvoy,
    OnderonBlockade,
    UnknownRegionsVanguard,
    /// Sidequest Contract: Dxun Orbit Mandalorian Neo-Crusader War-Games / Raid (`Davaab`, `Basilisk`, `Jehavey'ir`, `Kandosii`!)
    DxunMandalorianRaid,
    /// Sidequest Contract: Nal Hutta Cartel Luxury Yacht Heist (`Vaksai`, `Minstrel` Gilded Yacht, `Chelandion` Cruiser!)
    NalHuttaYachtHeist,
    /// Sidequest Contract: Nar Shaddaa Shadow Fleet -- G0-T0's *Vision* Raid (`Exchange` Enforcers, `Lethisk`, *Vision* Stealth Yacht!)
    ExchangeShadowFleet,
    /// Sidequest Contract: Corellian Trade Spine Republic Heavy Fleet Escort (`Swiftsure` Heavy Battleship, `Foray`, commerce convoy!)
    RepublicConvoyEscort,
    /// TSF Space Ambush Contract: Telos Asteroid Belt Exchange Contraband Convoy (disarm armed supply frigates, escort to Telos, plunder, let flee, or Undivided Force-Sight boarding tribunal!)
    TelosExchangeAmbush,
}

impl StarfighterMission {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "peragus" | "106per" | "debris" => Some(Self::PeragusDebris),
            "narshaddaa" | "nar" | "convoy" | "igbc" => Some(Self::NarShaddaaConvoy),
            "onderon" | "blockade" | "iziz" => Some(Self::OnderonBlockade),
            "unknown" | "dromund" | "emperor" | "vanguard" => Some(Self::UnknownRegionsVanguard),
            "dxun" | "mando" | "mandalorian" | "kandosii" | "basilisk" => Some(Self::DxunMandalorianRaid),
            "hutt" | "nalhutta" | "yacht" | "cartel" => Some(Self::NalHuttaYachtHeist),
            "exchange" | "goto" | "vision" | "shadow" => Some(Self::ExchangeShadowFleet),
            "republic" | "escort" | "battleship" | "swiftsure" => Some(Self::RepublicConvoyEscort),
            "telos" | "tsf" | "ambush" | "telos_ambush" | "contraband" | "frigate" => Some(Self::TelosExchangeAmbush),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::PeragusDebris => "PERAGUS DEBRIS SKIRMISH",
            Self::NarShaddaaConvoy => "NAR SHADDAA IGBC CONVOY RAID",
            Self::OnderonBlockade => "ONDERON ORBITAL BLOCKADE",
            Self::UnknownRegionsVanguard => "UNKNOWN REGIONS DREADNOUGHT VANGUARD",
            Self::DxunMandalorianRaid => "DXUN ORBIT: MANDALORIAN NEO-CRUSADER RAID",
            Self::NalHuttaYachtHeist => "HUTT SPACE: NAL HUTTA CARTEL YACHT HEIST",
            Self::ExchangeShadowFleet => "EXCHANGE SHADOW FLEET: G0-T0'S VISION",
            Self::RepublicConvoyEscort => "CORELLIAN SPINE: REPUBLIC FLEET CLASH",
            Self::TelosExchangeAmbush => "TELOS BELT: TSF EXCHANGE AMBUSH",
        }
    }

    pub fn enemy_count(self) -> usize {
        match self {
            Self::PeragusDebris => 8,
            Self::NarShaddaaConvoy => 12,
            Self::OnderonBlockade => 14,
            Self::UnknownRegionsVanguard => 18,
            Self::DxunMandalorianRaid => 14,
            Self::NalHuttaYachtHeist => 13,
            Self::ExchangeShadowFleet => 14,
            Self::RepublicConvoyEscort => 15,
            Self::TelosExchangeAmbush => 8,
        }
    }

    pub fn bit(self) -> u16 {
        match self {
            Self::PeragusDebris => 1 << 0,
            Self::NarShaddaaConvoy => 1 << 1,
            Self::OnderonBlockade => 1 << 2,
            Self::UnknownRegionsVanguard => 1 << 3,
            Self::DxunMandalorianRaid => 1 << 4,
            Self::NalHuttaYachtHeist => 1 << 5,
            Self::ExchangeShadowFleet => 1 << 6,
            Self::RepublicConvoyEscort => 1 << 7,
            Self::TelosExchangeAmbush => 1 << 8,
        }
    }

    pub fn reward_credits(self) -> u32 {
        match self {
            Self::PeragusDebris => 600,
            Self::NarShaddaaConvoy => 1250,
            Self::OnderonBlockade => 1800,
            Self::UnknownRegionsVanguard => 3000,
            Self::DxunMandalorianRaid => 2400,
            Self::NalHuttaYachtHeist => 2600,
            Self::ExchangeShadowFleet => 2800,
            Self::RepublicConvoyEscort => 2200,
            Self::TelosExchangeAmbush => 2400,
        }
    }

    pub const ALL: [StarfighterMission; 9] = [
        Self::PeragusDebris,
        Self::TelosExchangeAmbush,
        Self::RepublicConvoyEscort,
        Self::OnderonBlockade,
        Self::DxunMandalorianRaid,
        Self::NarShaddaaConvoy,
        Self::NalHuttaYachtHeist,
        Self::ExchangeShadowFleet,
        Self::UnknownRegionsVanguard,
    ];

    /// Compact Galaxy Map sector beacon tag (pure ASCII, <= 16 chars).
    pub fn short_map_label(self) -> &'static str {
        match self {
            Self::PeragusDebris => "PERAGUS BELT",
            Self::RepublicConvoyEscort => "CORELLIAN SPINE",
            Self::OnderonBlockade => "ONDERON ORBIT",
            Self::DxunMandalorianRaid => "DXUN MANDO RAID",
            Self::NarShaddaaConvoy => "IGBC CONVOY",
            Self::NalHuttaYachtHeist => "HUTT YACHT",
            Self::ExchangeShadowFleet => "G0-T0 VISION",
            Self::UnknownRegionsVanguard => "UNKNOWN RIM",
            Self::TelosExchangeAmbush => "TELOS TSF BELT",
        }
    }

    /// Interactive Galaxy Map `(x, y)` center in `galaxymap_p.gui` 800x600 coordinate space
    /// (cleanly positioned in open starfield beside each sector with ZERO overlap on retail planets!).
    pub fn galaxy_map_pos(self) -> (i32, i32) {
        match self {
            Self::PeragusDebris => (174, 266),
            Self::TelosExchangeAmbush => (272, 134),
            Self::RepublicConvoyEscort => (362, 166),
            Self::OnderonBlockade => (476, 184),
            Self::DxunMandalorianRaid => (372, 254),
            Self::NarShaddaaConvoy => (524, 258),
            Self::NalHuttaYachtHeist => (596, 286),
            Self::ExchangeShadowFleet => (540, 212),
            Self::UnknownRegionsVanguard => (182, 146),
        }
    }

    /// Matching retail 3D rotating hologram planet model shown in `3D_PlanetModel` when selected!
    pub fn galaxy_planet_model(self) -> &'static str {
        match self {
            Self::PeragusDebris => "planet_01",
            Self::RepublicConvoyEscort | Self::TelosExchangeAmbush => "planet_02",
            Self::OnderonBlockade => "planet_05",
            Self::DxunMandalorianRaid => "planet_04",
            Self::NarShaddaaConvoy | Self::NalHuttaYachtHeist | Self::ExchangeShadowFleet => "planet_03",
            Self::UnknownRegionsVanguard => "planet_09",
        }
    }

    /// Distinct faction color `[r, g, b]` for the Galaxy Map orbital contract beacon!
    pub fn faction_color_rgb(self) -> [f32; 3] {
        match self {
            Self::RepublicConvoyEscort | Self::OnderonBlockade => [0.24, 0.78, 1.00], // Republic Naval Blue
            Self::TelosExchangeAmbush => [0.68, 0.42, 1.00], // TSF / Undivided Amethyst-Blue Ambush Beacon
            Self::PeragusDebris | Self::UnknownRegionsVanguard => [0.84, 0.30, 0.96], // Sith Crimson-Violet
            Self::DxunMandalorianRaid => [0.96, 0.44, 0.16], // Mandalorian Neo-Crusader Forge Orange
            Self::NalHuttaYachtHeist => [0.96, 0.78, 0.22], // Hutt Cartel Gilded Gold
            Self::NarShaddaaConvoy | Self::ExchangeShadowFleet => [0.24, 0.94, 0.64], // Exchange Emerald-Cyan
        }
    }

    pub fn discovery_planet_hint(self) -> &'static str {
        match self {
            Self::PeragusDebris => "Telos Citadel / HoloNet",
            Self::TelosExchangeAmbush => "Telos Citadel (TSF Inspector Varek)",
            Self::RepublicConvoyEscort => "Telos Citadel (TSF / Docks)",
            Self::NarShaddaaConvoy => "Nar Shaddaa (Bazaar / Docks)",
            Self::NalHuttaYachtHeist => "Nar Shaddaa (Black Market)",
            Self::ExchangeShadowFleet => "Nar Shaddaa / Ebon Hawk",
            Self::OnderonBlockade => "Onderon Iziz (Merchant Quarter)",
            Self::DxunMandalorianRaid => "Dxun / Onderon Orbit",
            Self::UnknownRegionsVanguard => "Dantooine / Korriban / HoloNet",
        }
    }

    /// Economic impact tuple on clear: `(d_rep_stability, d_republic, d_exchange, d_hutt, d_mandalorian)`.
    pub fn economic_shift_on_win(self) -> (i16, i16, i16, i16, i16) {
        match self {
            Self::PeragusDebris => (10, 12, -4, -2, 0),
            Self::TelosExchangeAmbush => (16, 18, -18, -4, 0),
            Self::RepublicConvoyEscort => (18, 22, -6, -6, 0),
            Self::OnderonBlockade => (14, 16, -4, -4, 4),
            Self::DxunMandalorianRaid => (12, 4, -4, -6, 24),
            Self::NarShaddaaConvoy => (12, 14, -12, -4, 0),
            Self::NalHuttaYachtHeist => (12, 6, 14, -20, 0),
            Self::ExchangeShadowFleet => (10, 18, -22, 4, 0),
            Self::UnknownRegionsVanguard => (22, 20, 4, -6, 10),
        }
    }

    /// Pure ASCII tactical + economic briefing shown directly in the Galaxy Map `LBL_DESC` panel!
    pub fn galaxy_brief(self) -> &'static str {
        match self {
            Self::PeragusDebris =>
                "POST-DESTRUCTION SALVAGE [600 CR] - With the Peragus asteroid field vaporized, Exchange and Czerka black-market fuel scavengers are stripping surviving ore barges needed for Telos Citadel. Clearing the raiders boosts Republic Stability (+10%) and Telos fuel reserves (+12).",
            Self::TelosExchangeAmbush =>
                "TSF AMBUSH [2,400 CR] - Exchange supply frigates armed with missile launchers, defense turrets, and escort fighters are running contraband through the Telos asteroid field. Disarm the frigates and wipe out all escort fighters to board Iron Ledger unimpeded -- then decide their fate aboard (kill all & loot, arrest all for TSF, or line them up under Force Sight to execute only the culpable)!",
            Self::RepublicConvoyEscort =>
                "TELOS RELIEF CONVOY [2,200 CR] - Exchange-funded commerce raiders are ambushing a Republic Swiftsure battleship and Corellian relief freighters carrying critical Restoration Zone supplies to Telos. Securing the lane surges Republic Stability (+18%) and Republic Dominance (+22), advancing G0-T0's stabilization calculus.",
            Self::OnderonBlockade =>
                "ONDERON ORBITAL BLOCKADE [1,800 CR] - General Vaklu's separatist starfighters and an Ace Chela pilot are strangling Iziz orbital commerce. Breaking their interceptors restores Republic Stability (+14%); plundering neutral ships aids underworld cartels.",
            Self::DxunMandalorianRaid =>
                "DXUN WAR EXERCISES [2,400 CR] - Mandalore's Neo-Crusader Davaab squadrons, Basilisk war droids, and a Kandosii dreadnought challenge the Ebon Hawk to live-fire drills over Dxun. Victory cements Mandalorian Superiority (+24) and fortifies frontier stability (+12%).",
            Self::NarShaddaaConvoy =>
                "SMUGGLER'S MOON INTERDICTION [1,250 CR] - Exchange shell freighters and gunships are bleeding Outer Rim credit lanes over Nar Shaddaa. Interdicting their carrier lifts Republic Stability (+12%) and weakens Exchange grip (-12).",
            Self::NalHuttaYachtHeist =>
                "HUTT FUEL MONOPOLY RAID [2,600 CR] - A gilded Hutt Minstrel pleasure yacht and Chelandion cruiser are hauling monopolized Telos fuel credits out of Nal Hutta space. Shattering them crushes Hutt Cartel Dominance (-20), boosts Exchange share (+14), and lifts Republic Stability (+12%).",
            Self::ExchangeShadowFleet =>
                "EXCHANGE SHADOW FLEET [2,800 CR] - G0-T0's stealth-plated Vision command yacht and obsidian Enforcers dropped cloak over Nar Shaddaa after bounty hunters tracked the Ebon Hawk. Hitting them breaks Exchange monopoly (-22) while expanding sovereign Republic customs (+18, Stability +10%).",
            Self::UnknownRegionsVanguard =>
                "UNKNOWN REGIONS DERELICT BOSS [3,000 CR] - A rogue Centurion-class dreadnought left behind from the Jedi Civil War has emerged from the Unknown Regions frontier beyond Malachor, preying on Outer Rim lanes under an automated war-protocol. Crushing the megaship surges Republic Stability (+22%) and rallies Republic & Mandalorian fleets.",
        }
    }
}

/// Major 3951 BBY galactic economic blocs competing for hyperlane supremacy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalacticFaction {
    Republic,
    Exchange,
    HuttCartel,
    Mandalorian,
}

impl GalacticFaction {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Republic => "REPUBLIC NAVY & CORELLIAN TRADE",
            Self::Exchange => "EXCHANGE SYNDICATE (G0-T0)",
            Self::HuttCartel => "HUTT CARTEL MONOPOLY",
            Self::Mandalorian => "MANDALORIAN NEO-CRUSADERS",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Republic => "REPUBLIC",
            Self::Exchange => "EXCHANGE",
            Self::HuttCartel => "HUTT CARTEL",
            Self::Mandalorian => "MANDALORIAN",
        }
    }

    pub fn rgb(self) -> [f32; 3] {
        match self {
            Self::Republic => [0.24, 0.78, 1.00],
            Self::Exchange => [0.24, 0.94, 0.64],
            Self::HuttCartel => [0.96, 0.78, 0.22],
            Self::Mandalorian => [0.96, 0.44, 0.16],
        }
    }
}

/// Live Galactic Economic Superiority & G0-T0 Republic Stabilization snapshot persisted in `GLOBALVARS.res`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GalacticEconomy {
    pub republic_stability: u8,
    pub republic: u8,
    pub exchange: u8,
    pub hutt: u8,
    pub mandalorian: u8,
    pub discovered_mask: u16,
    pub cleared_mask: u16,
    pub goto_tier: u8,
}

impl Default for GalacticEconomy {
    fn default() -> Self {
        Self {
            republic_stability: 38,
            republic: 35,
            exchange: 40,
            hutt: 38,
            mandalorian: 22,
            discovered_mask: 0,
            cleared_mask: 0,
            goto_tier: 0,
        }
    }
}

impl GalacticEconomy {
    pub fn dominant_faction(self) -> GalacticFaction {
        let scores = [
            (GalacticFaction::Republic, self.republic),
            (GalacticFaction::Exchange, self.exchange),
            (GalacticFaction::HuttCartel, self.hutt),
            (GalacticFaction::Mandalorian, self.mandalorian),
        ];
        scores
            .into_iter()
            .max_by_key(|(_, s)| *s)
            .map_or(GalacticFaction::Republic, |(f, _)| f)
    }

    pub fn dominant_score(self) -> u8 {
        self.republic.max(self.exchange).max(self.hutt).max(self.mandalorian)
    }

    /// True once Republic Stabilization reaches >= 65% (unlocks galactic `-15%` Republic Trade Discount!).
    pub fn republic_discount_active(self) -> bool {
        self.republic_stability >= 65
    }

    /// Planetary store `nBonusMarkUp` adjustment applied automatically inside `items::open_store`!
    pub fn store_markup_delta(self) -> i32 {
        if self.republic_discount_active() {
            -15
        } else if self.dominant_faction() == GalacticFaction::HuttCartel
            && self.hutt >= 55
            && self.republic_stability < 35
        {
            10
        } else {
            0
        }
    }

    /// Starship part & SP.W price multiplier (`0.85` when Republic Stability >= 65%, else `1.0`).
    pub fn upgrade_cost_mult(self) -> f32 {
        if self.republic_discount_active() { 0.85 } else { 1.0 }
    }

    pub fn active_perk_summary(self) -> &'static str {
        if self.republic_discount_active() {
            "REPUBLIC TRADE DISCOUNT: -15% STORES & SHIP PARTS"
        } else if self.dominant_faction() == GalacticFaction::Exchange && self.exchange >= 55 {
            "EXCHANGE DIVIDENDS: +25% SPACE CONTRACT CREDITS"
        } else if self.dominant_faction() == GalacticFaction::HuttCartel && self.hutt >= 55 {
            "HUTT BLACK MARKET: +35% SPACE SALVAGE PLUNDER"
        } else if self.dominant_faction() == GalacticFaction::Mandalorian && self.mandalorian >= 55 {
            "MANDALORIAN WAR BOUNTY: +250 XP PER SORTIE"
        } else {
            "CONTESTED LANES: WIN SPACE BATTLES TO SHIFT ECONOMY"
        }
    }

    pub fn stability_label(self) -> &'static str {
        match self.republic_stability {
            0..=24 => "COLLAPSE",
            25..=44 => "FRAGILE",
            45..=64 => "RECOVERING",
            65..=84 => "STABILIZED",
            _ => "REVIVAL",
        }
    }

    pub fn discovered_count(self) -> u32 {
        self.discovered_mask.count_ones()
    }

    pub fn next_goto_milestone(self) -> Option<(u8, u8, u32, i32)> {
        // (tier_id, required_stability, credit_stipend, goto_influence_gain)
        match self.goto_tier {
            0 => Some((1, 55, 1000, 6)),
            1 => Some((2, 75, 2000, 8)),
            2 => Some((3, 90, 3500, 10)),
            _ => None,
        }
    }

    pub fn goto_assessment(self) -> &'static str {
        match self.republic_stability {
            0..=29 => "Your piracy along the hyperlanes is accelerating Republic economic collapse. Even my Exchange margins cannot survive a dead Republic.",
            30..=54 => "The Republic economy remains dangerously fragile. Secure key space lanes on your Galaxy Map to curb Hutt monopolies and Sith raiders.",
            55..=74 => "Satisfactory. Freight volume along the Corellian and Outer Rim corridors is stabilizing. Continue clearing orbital threats to lock in Republic solvency.",
            75..=89 => "Impressive efficiency. Trade deficits are reversing, planetary markets are discounting Corellian parts, and Senate collapse is no longer imminent.",
            _ => "Optimal projection achieved. The Republic trade grid is fully stabilized ahead of schedule. You have proven an extraordinarily profitable investment.",
        }
    }
}

/// Lore-accurate 3951 BBY Ebon Hawk ordnance bay capacities (auto-rearmed FREE every sortie!).
pub const MAX_CONCUSSION_MISSILES: u8 = 24;
pub const MAX_PROTON_TORPEDOES: u8 = 8;
pub const MAX_CLUSTER_PODS: u8 = 12;
pub const MAX_QAAM_MISSILES: u8 = 8;
pub const MAX_ION_BURSTS: u8 = 6;
pub const MAX_COUNTERMEASURE_FLARES: u8 = 6;

/// Munitions reset FREE before every sortie (`0 CR`); credits buy permanent AC8 ship parts & SP.W!
pub const COST_CONCUSSION_MISSILE: u32 = 0;
pub const COST_PROTON_TORPEDO: u32 = 0;
pub const COST_CLUSTER_POD: u32 = 0;
pub const COST_COUNTERMEASURE_FLARE: u32 = 0;

pub const SPW_BIT_QAAM: u8 = 1 << 0;
pub const SPW_BIT_ION_PULSE: u8 = 1 << 1;

pub const COST_SPW_QAAM: u32 = 900;
pub const COST_SPW_ION_PULSE: u32 = 1100;

/// Persistent 3951 BBY Ebon Hawk Ordnance Bay & Ace Combat 8-Inspired Ship Parts Upgrade state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceLoadout {
    /// Standard agile anti-starfighter homing warheads (CM-3 Concussion Missiles; free auto-rearm!).
    pub concussion: u8,
    /// Heavy anti-capital / shield-piercing guided ordnance (Proton Torpedoes; free auto-rearm!).
    pub proton_torps: u8,
    /// Multi-lock 4-target salvo concussion pods (S-4 Cluster Concussion Pods; free auto-rearm!).
    pub cluster_pods: u8,
    /// Unlockable AC8 High-Maneuverability Anti-Ace Homing Missiles (QAAM; free auto-rearm once unlocked!).
    pub qaam_missiles: u8,
    /// Unlockable AC8 Heavy Ion Pulse Disruptor Cannon bursts (free auto-rearm once unlocked!).
    pub ion_bursts: u8,
    /// Chaff & Sensor Decoy countermeasure flares (free auto-rearm; +1 max per Deflector tier!).
    pub flares: u8,
    /// Forward heavy laser coils & swiveling dorsal/ventral turret servo tier (`0..=3`).
    pub turret_tier: u8,
    /// Deflector shield capacitor & durasteel hull armor tier (`0..=3`).
    pub shield_tier: u8,
    /// Corellian hyper-tuned sublight ion drive & High-G thruster tier (`0..=3`).
    pub engine_tier: u8,
    /// Quick-Lock targeting computer & seeker avionics tier (`0..=3`).
    pub avionics_tier: u8,
    /// Unlocked AC8 special weapon bitmask (`SPW_BIT_QAAM | SPW_BIT_ION_PULSE`).
    pub spw_unlock_mask: u8,
    /// Player's live Republic credit balance at sortie launch (for permanent AC8 Parts & SP.W upgrades!).
    pub credits: u32,
    /// True once HK-47 has been repaired/assembled aboard the Ebon Hawk (`000_HK_Alive` / `NPC_HK_47`).
    /// While `false`, ONLY Bao-Dur's Dorsal Turret operates; HK-47's Ventral Turret remains offline!
    pub hk47_assembled: bool,
}

impl Default for SpaceLoadout {
    fn default() -> Self {
        Self {
            concussion: MAX_CONCUSSION_MISSILES,
            proton_torps: MAX_PROTON_TORPEDOES,
            cluster_pods: MAX_CLUSTER_PODS,
            qaam_missiles: 0,
            ion_bursts: 0,
            flares: MAX_COUNTERMEASURE_FLARES,
            turret_tier: 0,
            shield_tier: 0,
            engine_tier: 0,
            avionics_tier: 0,
            spw_unlock_mask: 0,
            credits: 2000,
            hk47_assembled: true,
        }
    }
}

impl SpaceLoadout {
    pub fn has_qaam(self) -> bool {
        (self.spw_unlock_mask & SPW_BIT_QAAM) != 0
    }

    pub fn has_ion_pulse(self) -> bool {
        (self.spw_unlock_mask & SPW_BIT_ION_PULSE) != 0
    }

    pub fn max_flares(self) -> u8 {
        MAX_COUNTERMEASURE_FLARES + self.shield_tier.min(3)
    }

    /// Automatically resets ALL ordnance magazines & countermeasures to 100% full for FREE (`0 CR`)!
    pub fn reset_magazines(&mut self) {
        self.concussion = MAX_CONCUSSION_MISSILES;
        self.proton_torps = MAX_PROTON_TORPEDOES;
        self.cluster_pods = MAX_CLUSTER_PODS;
        self.qaam_missiles = if self.has_qaam() { MAX_QAAM_MISSILES } else { 0 };
        self.ion_bursts = if self.has_ion_pulse() { MAX_ION_BURSTS } else { 0 };
        self.flares = self.max_flares();
    }

    pub fn missing_concussion(self) -> u8 {
        MAX_CONCUSSION_MISSILES.saturating_sub(self.concussion)
    }
    pub fn missing_proton_torps(self) -> u8 {
        MAX_PROTON_TORPEDOES.saturating_sub(self.proton_torps)
    }
    pub fn missing_cluster_pods(self) -> u8 {
        MAX_CLUSTER_PODS.saturating_sub(self.cluster_pods)
    }
    pub fn missing_flares(self) -> u8 {
        self.max_flares().saturating_sub(self.flares)
    }

    /// Munitions are always rearmed FREE between sorties (`0 CR`).
    pub fn restock_all_cost(self) -> u32 {
        0
    }

    pub fn restock_all(&mut self) -> u32 {
        self.reset_magazines();
        0
    }

    pub fn engine_upgrade_cost(self) -> Option<u32> {
        (self.engine_tier < 3).then(|| 500 * (self.engine_tier as u32 + 1))
    }

    pub fn turret_upgrade_cost(self) -> Option<u32> {
        (self.turret_tier < 3).then(|| 600 * (self.turret_tier as u32 + 1))
    }

    pub fn shield_upgrade_cost(self) -> Option<u32> {
        (self.shield_tier < 3).then(|| 550 * (self.shield_tier as u32 + 1))
    }

    pub fn avionics_upgrade_cost(self) -> Option<u32> {
        (self.avionics_tier < 3).then(|| 550 * (self.avionics_tier as u32 + 1))
    }

    pub fn buy_engine_upgrade(&mut self) -> u32 {
        if let Some(cost) = self.engine_upgrade_cost() && self.credits >= cost {
            self.credits -= cost;
            self.engine_tier += 1;
            return cost;
        }
        0
    }

    pub fn buy_turret_upgrade(&mut self) -> u32 {
        if let Some(cost) = self.turret_upgrade_cost() && self.credits >= cost {
            self.credits -= cost;
            self.turret_tier += 1;
            return cost;
        }
        0
    }

    pub fn buy_shield_upgrade(&mut self) -> u32 {
        if let Some(cost) = self.shield_upgrade_cost() && self.credits >= cost {
            self.credits -= cost;
            self.shield_tier += 1;
            self.flares = self.max_flares();
            return cost;
        }
        0
    }

    pub fn buy_avionics_upgrade(&mut self) -> u32 {
        if let Some(cost) = self.avionics_upgrade_cost() && self.credits >= cost {
            self.credits -= cost;
            self.avionics_tier += 1;
            return cost;
        }
        0
    }

    pub fn buy_qaam_unlock(&mut self) -> u32 {
        if !self.has_qaam() && self.credits >= COST_SPW_QAAM {
            self.credits -= COST_SPW_QAAM;
            self.spw_unlock_mask |= SPW_BIT_QAAM;
            self.qaam_missiles = MAX_QAAM_MISSILES;
            return COST_SPW_QAAM;
        }
        0
    }

    pub fn buy_ion_unlock(&mut self) -> u32 {
        if !self.has_ion_pulse() && self.credits >= COST_SPW_ION_PULSE {
            self.credits -= COST_SPW_ION_PULSE;
            self.spw_unlock_mask |= SPW_BIT_ION_PULSE;
            self.ion_bursts = MAX_ION_BURSTS;
            return COST_SPW_ION_PULSE;
        }
        0
    }

    pub fn turret_slew_rad_s(self) -> f32 {
        5.4 + (self.turret_tier.min(3) as f32) * 0.90 + (self.avionics_tier.min(3) as f32) * 0.45
    }

    pub fn turret_fire_cd_s(self) -> f32 {
        (0.112 - (self.turret_tier.min(3) as f32) * 0.013).max(0.068)
    }

    pub fn max_shield(self) -> f32 {
        110.0 + (self.shield_tier.min(3) as f32) * 30.0
    }

    pub fn max_hull(self) -> f32 {
        140.0 + (self.shield_tier.min(3) as f32) * 25.0
    }

    /// Canonical "Fastest Ship in the Galaxy" *Ebon Hawk* sublight top speed (`340 m/s` stock -> `430 m/s` Lv 3)!
    pub fn afterburner_speed_mps(self) -> f32 {
        340.0 + (self.engine_tier.min(3) as f32) * 30.0
    }

    pub fn cruise_speed_mps(self) -> f32 {
        195.0 + (self.engine_tier.min(3) as f32) * 18.0
    }

    pub fn turn_rate_mult(self) -> f32 {
        1.08 + (self.engine_tier.min(3) as f32) * 0.11
    }
}

/// Retail KOTOR II campaign space-turret modules replaced by full 6-DOF Ace Combat 8 space flight!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceTurretSegment {
    /// `421dxn`: Dxun / Onderon orbit first-arrival fighter ambush (`StartNewModule("003EBO")`).
    DxunApproach421,
    /// `505ond`: Onderon Civil War orbital blockade assault (`StartNewModule("504OND", "From_505OND")`).
    OnderonSkies505,
}

impl SpaceTurretSegment {
    pub fn from_module(module: &str) -> Option<Self> {
        match module.trim().to_ascii_lowercase().as_str() {
            "421dxn" => Some(Self::DxunApproach421),
            "505ond" => Some(Self::OnderonSkies505),
            _ => None,
        }
    }

    pub fn mission(self) -> StarfighterMission {
        match self {
            Self::DxunApproach421 => StarfighterMission::OnderonBlockade,
            Self::OnderonSkies505 => StarfighterMission::OnderonBlockade,
        }
    }

    pub fn display_banner(self) -> &'static str {
        match self {
            Self::DxunApproach421 => "DXUN / ONDERON APPROACH AMBUSH",
            Self::OnderonSkies505 => "ONDERON IZIZ ORBITAL ASSAULT",
        }
    }
}

/// Request queued by an in-world Phase D dialogue or campaign space turret module for `tsl-render`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcadeLaunch {
    Swoop {
        track: SwoopTrack,
        league: SwoopLeague,
        build: SwoopBuild,
        /// Player's previously saved personal-best lap time in centiseconds (`0` = none yet).
        best_cs: u32,
        /// True when Master Class is unlocked on `track` (for instant `[M]` post-race launch).
        master_unlocked: bool,
        /// True when Apex Overdrive is unlocked (for instant `[X]` post-race launch).
        apex_unlocked: bool,
    },
    Starfighter {
        mission: StarfighterMission,
        loadout: SpaceLoadout,
        campaign_segment: Option<SpaceTurretSegment>,
    },
}

/// Completed 3D arcade result sent back from `tsl-render` so `PlaySim::frame` persists payouts.
#[derive(Clone, Copy, Debug)]
pub enum ArcadeOutcome {
    Swoop {
        track: SwoopTrack,
        league: SwoopLeague,
        place: u8,
        best_lap_s: f32,
    },
    Starfighter {
        mission: StarfighterMission,
        won: bool,
        score: u32,
        final_loadout: SpaceLoadout,
        restock_spent: u32,
        loot_credits: u32,
        fighter_loot_drops: u8,
        neutral_loot_drops: u8,
        ace_killed: bool,
        escaped_to_dxun: bool,
        dark_side_points: u16,
        ambush_resolution: crate::telos_ambush::AmbushResolution,
        contraband_pods: u8,
        frigates_disarmed: u8,
        campaign_segment: Option<SpaceTurretSegment>,
    },
    Citadel(crate::citadel_orbital::CitadelMissionResult),
}

static PENDING_LAUNCH: Mutex<Option<ArcadeLaunch>> = Mutex::new(None);
static PENDING_SWOOP_BOARD: Mutex<Option<SwoopLeaderboardSnapshot>> = Mutex::new(None);
static PENDING_OUTCOME: Mutex<std::collections::VecDeque<ArcadeOutcome>> = Mutex::new(std::collections::VecDeque::new());
/// One-shot handoff flag: once `421dxn` finishes its Onderon escape & Dxun landing movies
/// (`OndScn03` + `OndMov03`) and loads `003ebo`, cleanly trigger canonical `ond_rece.dlg`!
static PENDING_DXUN_POSTLAND_DLG: AtomicBool = AtomicBool::new(false);

pub fn clear_pending_handoffs() {
    if let Ok(mut g) = PENDING_LAUNCH.lock() {
        *g = None;
    }
    if let Ok(mut g) = PENDING_SWOOP_BOARD.lock() {
        *g = None;
    }
    if let Ok(mut g) = PENDING_OUTCOME.lock() {
        g.clear();
    }
    PENDING_DXUN_POSTLAND_DLG.store(false, Ordering::SeqCst);
}

/// Side-channel handoff for `phase_d_arcade.rs` carrying the circuit's live Top-4 + Rival Comeback
/// leaderboard snapshot without breaking `ArcadeLaunch::Swoop` callers in `main.rs`/`window.rs`.
pub fn set_pending_swoop_board(snapshot: SwoopLeaderboardSnapshot) {
    if let Ok(mut guard) = PENDING_SWOOP_BOARD.lock() {
        *guard = Some(snapshot);
    }
}

/// Consumes the pending `SwoopLeaderboardSnapshot` populated when a swoop race launches.
pub fn take_pending_swoop_board() -> Option<SwoopLeaderboardSnapshot> {
    PENDING_SWOOP_BOARD.lock().ok().and_then(|mut g| g.take())
}

pub fn queue_arcade_launch(req: ArcadeLaunch) {
    if let Ok(mut guard) = PENDING_LAUNCH.lock() {
        *guard = Some(req);
    }
}

pub fn take_pending_arcade_launch() -> Option<ArcadeLaunch> {
    PENDING_LAUNCH.lock().ok().and_then(|mut g| g.take())
}

pub fn push_arcade_outcome(outcome: ArcadeOutcome) {
    if let Ok(mut guard) = PENDING_OUTCOME.lock() {
        guard.push_back(outcome);
    }
}

pub fn drain_arcade_outcomes(runner: &mut Runner) {
    let mut outcomes = Vec::new();
    if let Ok(mut guard) = PENDING_OUTCOME.lock() {
        while let Some(o) = guard.pop_front() {
            outcomes.push(o);
        }
    }
    for outcome in outcomes {
        match outcome {
            ArcadeOutcome::Swoop { track, league, place, best_lap_s } => {
                record_swoop_result_league(runner, track, league, place, best_lap_s);
            }
            ArcadeOutcome::Starfighter {
                mission,
                won,
                score,
                final_loadout,
                restock_spent,
                loot_credits,
                fighter_loot_drops,
                neutral_loot_drops,
                ace_killed,
                escaped_to_dxun,
                dark_side_points,
                ambush_resolution,
                contraband_pods,
                frigates_disarmed,
                campaign_segment,
            } => {
                record_starfighter_outcome_with_ambush(
                    runner,
                    mission,
                    won,
                    score,
                    final_loadout,
                    restock_spent,
                    loot_credits,
                    fighter_loot_drops,
                    neutral_loot_drops,
                    ace_killed,
                    escaped_to_dxun,
                    dark_side_points,
                    ambush_resolution,
                    contraband_pods,
                    frigates_disarmed,
                    campaign_segment,
                );
            }
            ArcadeOutcome::Citadel(res) => {
                let _ = crate::citadel_orbital::apply_mission_result(runner, res);
                let _ = crate::faction_bridge::poll_and_sync(runner);
                let _ = crate::telos_tsf_dispatch::ensure_module_hooks(runner);
                let _ = crate::citadel_hangar_shop::ensure_module_hooks(runner);
                let _ = crate::citadel_offgrid_rooms::ensure_module_hooks(runner);
                if res.succeeded
                    && let Some(dest) = res.docked_module
                {
                    let cur_mod = crate::phase_a::active_module_lower(runner);
                    let controlled_id = runner.server.party.controlled_creature();
                    let leader_id = if runner.creature_of(controlled_id).is_some() {
                        Some(controlled_id)
                    } else {
                        crate::disturbances::exile_pc(runner)
                    };
                    let pc_pos = leader_id
                        .and_then(|id| runner.creature_of(id))
                        .map(|c| c.data.object.position());
                    let in_yard = pc_pos.is_some_and(|p| p[0] > 160.0 && p[1] < -80.0);
                    let in_tsf_wing = pc_pos.is_some_and(|p| p[0] < -70.0 && p[1] > 40.0);
                    let mut load_retail_mod: Option<&str> = None;

                    match dest {
                        crate::citadel_orbital::CitadelModuleId::OuterTrade074 => {
                            if matches!(cur_mod.as_str(), "201tel" | "202tel") {
                                crate::citadel_hangar_shop::teleport_party_to_yard(runner);
                            } else {
                                crate::citadel_hangar_shop::request_arrive_at_yard_on_load();
                                load_retail_mod = Some("201TEL");
                            }
                        }
                        crate::citadel_orbital::CitadelModuleId::Docking126 => {
                            if cur_mod == "201tel" {
                                if in_yard {
                                    crate::citadel_hangar_shop::teleport_party_to(
                                        runner,
                                        crate::citadel_hangar_shop::PORT_201_RETURN,
                                        std::f32::consts::FRAC_PI_2,
                                    );
                                }
                            } else {
                                load_retail_mod = Some("201TEL");
                            }
                        }
                        crate::citadel_orbital::CitadelModuleId::Entertainment081 => {
                            if cur_mod == "202tel" {
                                if res.kind
                                    == crate::citadel_orbital::CitadelMissionKind::TsfInterdictionPatrol
                                {
                                    // Return TSF patrol pilots inside the 202tel TSF Shuttle Hangar
                                    // bay facing south toward Officer Mei-Lin Korr's Back Offices
                                    // for immediate warrant debrief (never dump them onto the Promenade).
                                    let hangar_return = [
                                        crate::telos_tsf_dispatch::TSF_HANGAR_TERM_POS[0],
                                        crate::telos_tsf_dispatch::TSF_HANGAR_TERM_POS[1] - 1.4,
                                        crate::telos_tsf_dispatch::TSF_WING_Z,
                                    ];
                                    crate::citadel_hangar_shop::teleport_party_to(
                                        runner,
                                        hangar_return,
                                        -std::f32::consts::FRAC_PI_2,
                                    );
                                } else if in_tsf_wing {
                                    crate::citadel_hangar_shop::teleport_party_to(
                                        runner,
                                        crate::telos_tsf_dispatch::TSF_PROMENADE_RETURN,
                                        -std::f32::consts::FRAC_PI_2,
                                    );
                                } else if in_yard {
                                    crate::citadel_hangar_shop::teleport_party_to(
                                        runner,
                                        crate::citadel_hangar_shop::PORT_202_RETURN,
                                        std::f32::consts::FRAC_PI_2,
                                    );
                                }
                            } else {
                                load_retail_mod = Some("202TEL");
                            }
                        }
                        crate::citadel_orbital::CitadelModuleId::Residential082 => {
                            if cur_mod != "203tel" {
                                load_retail_mod = Some("203TEL");
                            }
                        }
                        other => {
                            load_retail_mod = crate::citadel_offgrid_rooms::dock_at_offgrid_module(runner, other);
                        }
                    }

                    if let Some(dest_mod) = load_retail_mod {
                        let caller = leader_id.unwrap_or(0);
                        let _ = runner.engine_call(
                            "StartNewModule",
                            &[
                                Value::String(dest_mod.to_string()),
                                Value::String(String::new()),
                                Value::String(String::new()),
                                Value::String(String::new()),
                                Value::String(String::new()),
                                Value::String(String::new()),
                                Value::String(String::new()),
                                Value::String(String::new()),
                            ],
                            caller,
                        );
                    }
                }
            }
        }
    }
    trigger_pending_dxun_postland(runner);
    crate::telos_ambush::trigger_pending_boarding(runner);
}

/// After `421dxn` plays the retail Dxun escape & landing cinematics (`OndScn03` + `OndMov03`) and
/// loads `003ebo` with `003EBO_BACKGROUND = 4` (Dxun jungle), starts the canonical post-landing
/// cockpit conversation (`ond_rece.dlg`) with Atton & Kreia just like `a_dxun_cs(4)` does!
fn trigger_pending_dxun_postland(runner: &mut Runner) {
    if !PENDING_DXUN_POSTLAND_DLG.load(Ordering::SeqCst) {
        return;
    }
    if active_module_lower(runner) != "003ebo" {
        return;
    }
    if runner.server.movies.is_playing()
        || get_global(runner, "003EBO_BACKGROUND") != 4
        || get_global(runner, "401DXN_STARTED") != 3
    {
        return;
    }
    if crate::dialogue::running(runner).is_some() {
        return;
    }
    let atton_id = runner.server.area.as_ref().and_then(|area| {
        area.list.iter().copied().find_map(|oid| match area.get(oid) {
            Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(b"atton") => Some(oid.0),
            _ => None,
        })
    });
    let Some(atton) = atton_id else {
        return;
    };
    PENDING_DXUN_POSTLAND_DLG.store(false, Ordering::SeqCst);
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    // Position Exile/Kreia/Mira cleanly at the Dxun cockpit waypoints if present in 003ebo, matching `k_003ebo_enter`!
    let wp_pos = |r: &Runner, tag: &[u8]| -> Option<[f32; 3]> {
        let area = r.server.area.as_ref()?;
        area.list.iter().copied().find_map(|oid| match area.get(oid) {
            Some(Thing::Waypoint(w)) if w.object.tag.eq_ignore_ascii_case(tag) => Some(w.object.position()),
            _ => None,
        })
    };
    let move_creature = |r: &mut Runner, cid: u32, pos: [f32; 3]| {
        if let Some(area) = r.server.area.as_mut() {
            area.set_position(ObjectId(cid), pos.map(f32::to_bits), true);
        }
    };
    if let Some(p) = wp_pos(runner, b"WP_player_dxn") {
        move_creature(runner, pc, p);
    }
    if let Some(p) = wp_pos(runner, b"WP_kreia_dxn") {
        let kreia = runner.server.area.as_ref().and_then(|area| {
            area.list.iter().copied().find_map(|oid| match area.get(oid) {
                Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(b"kreia") => Some(oid.0),
                _ => None,
            })
        });
        if let Some(k) = kreia {
            move_creature(runner, k, p);
        }
    }
    let mut args = vec![
        Value::Object(pc),
        Value::String("ond_rece".to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(1), // bIgnoreStartRange = TRUE (matches retail `a_dxun_cs`)
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(atton, "ActionStartConversation", &args, None);
    println!("space_combat: Ebon Hawk landed on Dxun (003ebo) -> starting canonical post-landing scene `ond_rece.dlg`");
}

// --- Verified Appearances, Factions & Walkmesh Heights ----------------------------------------------

const PLC_APP_COMP_PANEL: u32 = 23;
const PLC_APP_CRATE: u32 = 25;
// Real KOTOR II `placeables.2da` Swoop Bikes, Track Monitors & Star Wars Mechanic Bay Props!
const PLC_APP_FOOTLOCKER: u32 = 39;      // PLC_FootLker
const PLC_APP_SWOOP_BIKE_1: u32 = 110;   // PLC_SwpBike1 (iconic rust-red Ebon Hawk swoop bike!)
const PLC_APP_SWOOP_BIKE_2: u32 = 111;   // PLC_SwpBike2 (gunmetal-blue rival swoop bike!)
const PLC_APP_SWOOP_ENGINE: u32 = 112;   // PLC_SwpEngin (exposed spare swoop engine!)
const PLC_APP_REPAIR_TABLE: u32 = 168;   // PLC_RepTab1  (mechanic repair table!)
const PLC_APP_BARREL_1: u32 = 285;       // PLC_barrel1  (fuel drum)
const PLC_APP_BARREL_2: u32 = 286;       // PLC_barrel2  (fuel drum)
const PLC_APP_LONG_BENCH: u32 = 305;     // PLC_Lbench   (pit-crew bench)
const PLC_APP_LOCKER: u32 = 306;         // PLC_lockers  (parts locker)
const PLC_APP_POWER_GEN: u32 = 314;      // PLC_pgen     (industrial power generator)
const PLC_APP_TOOLS: u32 = 329;          // PLC_tools    (mechanic tool kit)
const PLC_APP_WORK_TABLE: u32 = 335;     // PLC_wrkTable (parts counter / workbench)
const PLC_APP_COMP_DARK: u32 = 347;      // PLC_CompPnl_b (dark-grey exit console)
const PLC_APP_INFO_DARK: u32 = 349;      // PLC_InfoTerm_b (dark-grey pit telemetry terminal)
const PLC_APP_SWOOP_MON_1: u32 = 351;    // PLC_SwpMon01 (swoop track timing monitor!)
const PLC_APP_SWOOP_MON_2: u32 = 352;    // PLC_SwpMon02 (swoop track status monitor!)
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const APP_RIXX_VORN: u16 = 48; // Twi'lek_Male_01_C (alien!)
// Verified KOTOR II Alien appearances (`appearance.2da`) -- 100% ALL ALIENS at the swoop races!
const APP_QUARREN: u16 = 537;       // Alien_Quarren_01 (`N_Quarren`)
const APP_SULLUSTAN: u16 = 601;     // Alien_Sullustan (`N_Sullustan`)
const APP_ITHORIAN_1: u16 = 72;     // Alien_Ithorian_01 (`C_Ithorian`)
const APP_ITHORIAN_2: u16 = 243;    // Alien_Ithorian_02
const APP_TRANDOSHAN_1: u16 = 464;  // Alien_Trandoshan_01
const APP_TRANDOSHAN_2: u16 = 465;  // Alien_Trandoshan_02
const APP_DUROS_1: u16 = 24;        // Alien_Duros_01
const APP_DUROS_2: u16 = 373;       // Alien_Duros_02
const APP_DUROS_3: u16 = 374;       // Alien_Duros_03
const APP_RODIAN_2: u16 = 256;      // Alien_Rodian_02
const APP_RODIAN_3: u16 = 257;      // Alien_Rodian_03
const APP_RODIAN_4: u16 = 258;      // Alien_Rodian_04
const APP_GRAN: u16 = 565;          // Alien_Gran_01
const APP_BITH: u16 = 12;           // Alien_Bith_01
const APP_TWILEK_M2: u16 = 269;     // Twilek_Male_02_C (head=1)
const APP_TWILEK_CHAMP_TEL: u16 = 270; // Twilek_Female_02_B (golden-tan/yellow Twi'lek in dark teal-blue racing suit + blue-tipped lekku!)
const APP_TWILEK_CHAMP_NAR: u16 = 47;  // Twilek_Female_01_A (`N_TwilekF` / `N_TwilekFA` green Twi'lek racer champion!)

const OND_PIT_Z: f32 = 10.0015;
const NAR_PIT_Z: f32 = 9.6655;

/// Returns `true` for the three vanilla KOTOR II swoop track modules that now open as
/// walkable on-foot Alien Swoop Paddock hubs (`211tel`, `371nar`, `510ond`).
pub fn is_swoop_track_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "211tel" | "371nar" | "510ond"
    )
}

/// World-space center `[cx, cy, z]` of the walkable Alien Swoop Paddock deck in `211tel`,
/// `371nar`, or `510ond` (aligned to each module's real launch tunnel deck elevation).
pub fn swoop_paddock_center(module: &str) -> Option<[f32; 3]> {
    match module.to_ascii_lowercase().as_str() {
        "211tel" => Some([0.0, 12.0, 41.20]),
        "371nar" => Some([0.0, 14.0, 17.55]),
        "510ond" => Some([0.0, 16.0, 109.00]),
        _ => None,
    }
}

/// Player entry spot `(pos, dir_xy)` on the open launch-lane apron facing into both the
/// covered modular left-side Pit-Stop Bay and the open track tunnel straight ahead.
pub fn swoop_paddock_entry(module: &str) -> Option<([f32; 3], [f32; 2])> {
    let [cx, cy, z] = swoop_paddock_center(module)?;
    Some(([cx + 2.4, cy - 8.2, z], [-0.22, 0.975]))
}

/// Appends the `18 m x 26 m` walkable Swoop Pit Paddock floor room (`pr_swoop_paddock`) into
/// `walkmesh` for `211tel`, `371nar`, or `510ond` (shared by both server `tsl-sim` and client
/// `tsl-render` walkmeshes so the party can walk freely around the pit & talk to alien NPCs).
pub fn append_swoop_paddock_walkmesh(module: &str, walkmesh: &mut tsl_walkmesh::Area) {
    let Some([cx, cy, z]) = swoop_paddock_center(module) else {
        return;
    };
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case("pr_swoop_paddock"))
    {
        return;
    }
    // Strip the vanilla minigame track rooms' walkmeshes (preserving room indices for `.vis` and
    // lighting!) so walkmesh raycasts / `room_index` / `Play::new` never snap the party 5-35 m
    // down onto the non-walkable swoop tunnel floor underneath our launch paddock deck.
    for room in &mut walkmesh.rooms {
        room.walkmesh = None;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    let mat = if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        3u32
    };
    let half_x = 8.4f32;
    let half_y = 12.4f32;
    let x0 = cx - half_x;
    let x1 = cx + half_x;
    let y0 = cy - half_y;
    let y1 = cy + half_y;
    let vertices = vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
    let faces = vec![[0, 1, 2], [0, 2, 3]];
    let materials = vec![mat, mat];
    let normals = vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
    let distances = vec![-z, -z];
    let adjacency = vec![[-1, -1, 3], [2, -1, -1]];
    let edges = vec![
        tsl_formats::bwm::PerimeterEdge { edge: 0, transition: -1 },
        tsl_formats::bwm::PerimeterEdge { edge: 1, transition: -1 },
        tsl_formats::bwm::PerimeterEdge { edge: 4, transition: -1 },
        tsl_formats::bwm::PerimeterEdge { edge: 5, transition: -1 },
    ];
    let perimeters = vec![4];
    let aabbs = vec![
        tsl_formats::bwm::AabbNode {
            min: [x0, y0, z - 0.5],
            max: [x1, y1, z + 0.5],
            face: -1,
            unknown: 4,
            split_axis: 1,
            children: [1, 2],
        },
        tsl_formats::bwm::AabbNode {
            min: [x0, y0, z - 0.5],
            max: [x1, y1, z + 0.5],
            face: 0,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        },
        tsl_formats::bwm::AabbNode {
            min: [x0, y0, z - 0.5],
            max: [x1, y1, z + 0.5],
            face: 1,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        },
    ];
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
        aabb_root: 0,
        adjacency,
        edges,
        perimeters,
    };
    walkmesh.rooms.push(tsl_walkmesh::Room {
        model: tsl_formats::ResRef::new("pr_swoop_paddock"),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

pub fn is_phase_d_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "003ebo" | "202tel" | "601dan" | "502ond" | "301nar" | "211tel" | "371nar" | "510ond"
    )
}

pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    let m = module.to_ascii_lowercase();
    if let Some([cx, cy, z]) = swoop_paddock_center(&m) {
        return vec![
            // Warm industrial overhead hangar lamps inside the Covered Left-Side Pit-Stop Bay
            PhaseALight {
                position: [cx - 4.8, cy + 3.2, z + 3.6],
                colour: [1.0, 0.90, 0.72],
                radius: 13.0,
            },
            PhaseALight {
                position: [cx - 4.8, cy - 4.2, z + 3.6],
                colour: [0.98, 0.86, 0.68],
                radius: 13.0,
            },
            // Clean architectural fill over the open launch lane & starting signal truss
            PhaseALight {
                position: [cx + 3.2, cy + 5.5, z + 4.4],
                colour: [0.92, 0.94, 1.0],
                radius: 16.0,
            },
            PhaseALight {
                position: [cx + 2.5, cy - 6.5, z + 3.4],
                colour: [0.88, 0.90, 0.96],
                radius: 13.0,
            },
        ];
    }
    match m.as_str() {
        "003ebo" | "202tel" | "601dan" => Vec::new(),
        "502ond" => vec![PhaseALight {
            position: [17.5, -42.0, OND_PIT_Z + 2.4],
            colour: [1.0, 0.58, 0.20],
            radius: 9.5,
        }],
        "301nar" => vec![PhaseALight {
            position: [-56.6, 56.0, NAR_PIT_Z + 2.4],
            colour: [1.0, 0.42, 0.16],
            radius: 10.0,
        }],
        _ => Vec::new(),
    }
}

// --- Globals, Economy & Payouts ---------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for g in [
        GLOBAL_SWOOP_BIKE,
        GLOBAL_SWOOP_ENG,
        GLOBAL_SWOOP_THR,
        GLOBAL_SWOOP_GYRO,
        GLOBAL_SWOOP_VANE,
        GLOBAL_SWOOP_PAINT,
        GLOBAL_SWOOP_WINS,
        GLOBAL_SWOOP_MASTER,
        GLOBAL_SWOOP_APEX,
        GLOBAL_SWOOP_CUP,
        GLOBAL_SWOOP_MET,
        GLOBAL_SWOOP_TIER_TEL,
        GLOBAL_SWOOP_TIER_NAR,
        GLOBAL_SWOOP_TIER_OND,
        GLOBAL_SWOOP_TIER_DAN,
        GLOBAL_SWOOP_BS_TEL,
        GLOBAL_SWOOP_BM_TEL,
        GLOBAL_SWOOP_BS_NAR,
        GLOBAL_SWOOP_BM_NAR,
        GLOBAL_SWOOP_BS_OND,
        GLOBAL_SWOOP_BM_OND,
        GLOBAL_SWOOP_BS_DAN,
        GLOBAL_SWOOP_BM_DAN,
        GLOBAL_SPACE_MISSIONS,
        GLOBAL_SPACE_MISSIONS_HI,
        GLOBAL_SPACE_RANK,
        GLOBAL_SPACE_INIT,
        GLOBAL_SPACE_CMSL,
        GLOBAL_SPACE_PTOR,
        GLOBAL_SPACE_CLST,
        GLOBAL_SPACE_FLAR,
        GLOBAL_SPACE_TURR,
        GLOBAL_SPACE_SHLD,
        GLOBAL_SPACE_ENG,
        GLOBAL_SPACE_AVION,
        GLOBAL_SPACE_SPW,
        GLOBAL_SPACE_DISCOVERED,
        GLOBAL_SPACE_DISCOVERED_HI,
        GLOBAL_ECON_INIT,
        GLOBAL_REP_STABILITY,
        GLOBAL_ECON_REPUBLIC,
        GLOBAL_ECON_EXCHANGE,
        GLOBAL_ECON_HUTT,
        GLOBAL_ECON_MANDO,
        GLOBAL_GOTO_STAB_TIER,
        GLOBAL_ECON_UNLOCKED,
        GLOBAL_MANDO_TRIALS,
        GLOBAL_OND_ARC,
    ] {
        ensure_number_global(runner, g);
    }
    for g in ALL_LIVING_SWOOP_GLOBALS {
        ensure_number_global(runner, g);
    }
    if get_global(runner, GLOBAL_SPACE_INIT) == 0 {
        set_global(runner, GLOBAL_SPACE_INIT, 1);
        set_global(runner, GLOBAL_SPACE_CMSL, MAX_CONCUSSION_MISSILES);
        set_global(runner, GLOBAL_SPACE_PTOR, MAX_PROTON_TORPEDOES);
        set_global(runner, GLOBAL_SPACE_CLST, MAX_CLUSTER_PODS);
        set_global(runner, GLOBAL_SPACE_FLAR, MAX_COUNTERMEASURE_FLARES);
    }
    if get_global(runner, GLOBAL_ECON_INIT) == 0 {
        set_global(runner, GLOBAL_ECON_INIT, 1);
        set_global(runner, GLOBAL_REP_STABILITY, 38);
        set_global(runner, GLOBAL_ECON_REPUBLIC, 35);
        set_global(runner, GLOBAL_ECON_EXCHANGE, 40);
        set_global(runner, GLOBAL_ECON_HUTT, 38);
        set_global(runner, GLOBAL_ECON_MANDO, 22);
    }
}

fn get_space_mask16(runner: &Runner, lo: &str, hi: &str) -> u16 {
    (get_global(runner, lo) as u16) | ((get_global(runner, hi) as u16) << 8)
}

fn set_space_mask16(runner: &mut Runner, lo: &str, hi: &str, mask: u16) {
    set_global(runner, lo, (mask & 0xff) as u8);
    set_global(runner, hi, (mask >> 8) as u8);
}

/// Returns `true` once G0-T0 (`NPC_G0T0 = 3`) has been recruited / is available in `PARTYTABLE.res`.
pub fn is_goto_in_party(runner: &Runner) -> bool {
    let in_table = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.npcs.get(NPC_G0T0).is_some_and(|a| a.available));
    in_table || runner.server.party.npcs.contains(&(NPC_G0T0 as i32))
}

/// Returns `true` once Mandalore (`NPC_MANDALORE = 2`) has been recruited / is available in `PARTYTABLE.res`.
pub fn is_mandalore_in_party(runner: &Runner) -> bool {
    let in_table = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.npcs.get(NPC_MANDALORE).is_some_and(|a| a.available));
    in_table || runner.server.party.npcs.contains(&(NPC_MANDALORE as i32))
}

/// Marks the Galactic Economy / G0-T0 Republic Stabilization system introduced in-story (`PR_ECON_UNLOCKED = 1`).
pub fn unlock_galactic_economy(runner: &mut Runner) {
    ensure_globals(runner);
    set_global(runner, GLOBAL_ECON_UNLOCKED, 1);
}

/// Marks Mandalorian live-fire space trials unlocked in-story (`PR_MANDO_TRIALS = 1`).
pub fn unlock_mandalorian_space_trials(runner: &mut Runner) {
    ensure_globals(runner);
    set_global(runner, GLOBAL_MANDO_TRIALS, 1);
}

/// Returns `true` ONLY once **G0-T0 is recruited/available in the party** (`NPC_G0T0 = 3`) OR
/// G0-T0 has explicitly introduced the Republic stabilization / galactic economy mechanic in
/// dialogue (`PR_ECON_UNLOCKED > 0`).
///
/// Strictly `false` right after Peragus, on Telos, and anywhere before Nar Shaddaa G0-T0
/// recruitment so the Galaxy Map stays 100% pure & spoiler-free until introduced in-story!
pub fn is_galactic_economy_unlocked(runner: &Runner) -> bool {
    is_goto_in_party(runner) || get_global(runner, GLOBAL_ECON_UNLOCKED) > 0
}

/// Returns `true` once Mandalore is in the party (`NPC_MANDALORE = 2`) OR Mandalorian space
/// combat trials have been introduced on Dxun (`PR_MANDO_TRIALS > 0`).
pub fn is_mandalorian_space_ops_unlocked(runner: &Runner) -> bool {
    is_mandalore_in_party(runner) || get_global(runner, GLOBAL_MANDO_TRIALS) > 0
}

/// Returns `true` once either G0-T0 (galactic economy) or the Mandalorians (orbital combat trials)
/// have introduced optional space operations in-story.
pub fn is_space_ops_introduced(runner: &Runner) -> bool {
    is_galactic_economy_unlocked(runner) || is_mandalorian_space_ops_unlocked(runner)
}

/// Returns `true` once the Exile reaches the late-game Jedi Enclave / Masters revelation arc
/// (`000_Jedi_Found >= 3`, `650DAN_Revelation > 0`, `650DAN_Jedi_End > 0`, `PR_DISTURB_ALL > 0`,
/// or `852NIH_Nihilus_Dead > 0`).
pub fn is_late_game_enclave_reached(runner: &Runner) -> bool {
    get_global(runner, "000_Jedi_Found") >= 3
        || get_global(runner, "650DAN_Revelation") > 0
        || get_bool_global(runner, "650DAN_Revelation")
        || get_global(runner, "650DAN_Jedi_End") > 0
        || get_global(runner, crate::disturbances::GLOBAL_DISTURB_ALL) > 0
        || get_global(runner, "852NIH_Nihilus_Dead") > 0
}

/// Returns `true` once the Exile has entered or completed the Onderon Civil War arc (`502ond`-`505ond`).
pub fn is_onderon_civil_war_reached(runner: &Runner) -> bool {
    get_global(runner, GLOBAL_OND_ARC) > 0
        || get_global(runner, "505OND_Dead_Enemies") > 0
        || get_bool_global(runner, "505OND_Turret_Done")
        || get_global(runner, "500OND_Onderon_End") > 0
        || matches!(
            active_module_lower(runner).as_str(),
            "502ond" | "503ond" | "504ond" | "505ond" | "506ond" | "510ond" | "511ond" | "512ond"
        )
}

/// Returns `true` when `mission`'s in-world lore progression gate has been earned!
///
/// Prevents early-game spoilers on the Galaxy Map (e.g. `UnknownRegionsVanguard` or G0-T0
/// economy contracts showing up aboard the *Ebon Hawk* right after Peragus) and filters out
/// stale `PR_SPC_DISC` bits from saves created before progression gating was enforced.
pub fn is_mission_lore_eligible(runner: &Runner, mission: StarfighterMission) -> bool {
    match mission {
        // Post-Peragus debris salvage contract: never right after Peragus escape; requires
        // Telos arrival AND G0-T0 / Mandalorian space-ops introduction.
        StarfighterMission::PeragusDebris => {
            crate::load::has_arrived_on_telos(runner) && is_space_ops_introduced(runner)
        }
        // TSF / Exchange contraband ambush: only after arriving on Telos AND accepting/triggering
        // Inspector Varek's TSF ambush / piracy questline (or once G0-T0 unlocks space ops).
        StarfighterMission::TelosExchangeAmbush => {
            crate::load::has_arrived_on_telos(runner)
                && (crate::telos_ambush::get_global(runner, crate::telos_ambush::GLOBAL_TSF_AMBUSH) > 0
                    || get_global(runner, crate::phase_b::GLOBAL_PIR_TRACK) == 1
                    || is_galactic_economy_unlocked(runner))
        }
        // Mandalorian live-fire war exercises: only once Mandalore recruits/tests you on Dxun.
        StarfighterMission::DxunMandalorianRaid => is_mandalorian_space_ops_unlocked(runner),
        // G0-T0 / Galactic Economy & syndicate contracts: strictly gated behind G0-T0 recruitment/intro!
        StarfighterMission::NalHuttaYachtHeist
        | StarfighterMission::ExchangeShadowFleet
        | StarfighterMission::RepublicConvoyEscort
        | StarfighterMission::NarShaddaaConvoy => is_galactic_economy_unlocked(runner),
        // Onderon orbital blockade: only during/after the Onderon Civil War arc (`502ond`-`505ond`).
        StarfighterMission::OnderonBlockade => is_onderon_civil_war_reached(runner),
        // True Sith Centurion Dreadnought (Unknown Rim): strictly late-game Enclave/Masters + space ops!
        StarfighterMission::UnknownRegionsVanguard => {
            is_late_game_enclave_reached(runner) && is_space_ops_introduced(runner)
        }
    }
}

/// Bitmask of all `StarfighterMission`s currently eligible under in-world lore progression.
fn lore_eligible_mask(runner: &Runner) -> u16 {
    let mut mask = 0u16;
    for m in StarfighterMission::ALL {
        if is_mission_lore_eligible(runner, m) {
            mask |= m.bit();
        }
    }
    mask
}

/// Scrubs any premature `PR_SPC_DISC` / `PR_SPC_DISC2` bits from pre-existing saves whose lore
/// unlock prerequisites have NOT yet been met (e.g. `UnknownRegionsVanguard` stamped on an early
/// post-Peragus `003ebo` save). Returns the number of premature bits cleared.
pub fn sanitize_premature_space_discoveries(runner: &mut Runner) -> usize {
    let raw = get_space_mask16(runner, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI);
    if raw == 0 {
        return 0;
    }
    let clean = raw & lore_eligible_mask(runner);
    if clean == raw {
        return 0;
    }
    ensure_globals(runner);
    set_space_mask16(runner, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI, clean);
    let removed = (raw ^ clean).count_ones() as usize;
    println!(
        "phase_d: scrubbed {removed} premature Galaxy Map space contract bit(s) until lore unlock (raw={raw:#06x} -> clean={clean:#06x})"
    );
    removed
}

/// Reads the live Galactic Economic Superiority & Republic Stability snapshot from `GLOBALVARS.res`.
pub fn galactic_economy(runner: &Runner) -> GalacticEconomy {
    let eligible = lore_eligible_mask(runner);
    let discovered_mask =
        get_space_mask16(runner, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI) & eligible;
    let cleared_mask = get_space_mask16(runner, GLOBAL_SPACE_MISSIONS, GLOBAL_SPACE_MISSIONS_HI);
    if get_global(runner, GLOBAL_ECON_INIT) == 0 {
        return GalacticEconomy {
            discovered_mask,
            cleared_mask,
            goto_tier: get_global(runner, GLOBAL_GOTO_STAB_TIER),
            ..GalacticEconomy::default()
        };
    }
    GalacticEconomy {
        republic_stability: get_global(runner, GLOBAL_REP_STABILITY).min(100),
        republic: get_global(runner, GLOBAL_ECON_REPUBLIC).min(100),
        exchange: get_global(runner, GLOBAL_ECON_EXCHANGE).min(100),
        hutt: get_global(runner, GLOBAL_ECON_HUTT).min(100),
        mandalorian: get_global(runner, GLOBAL_ECON_MANDO).min(100),
        discovered_mask,
        cleared_mask,
        goto_tier: get_global(runner, GLOBAL_GOTO_STAB_TIER),
    }
}

/// Returns `true` when `mission` is lore-eligible AND has been discovered (or cleared), so it
/// should appear on the *Ebon Hawk* Galaxy Map.
pub fn is_mission_discovered(runner: &Runner, mission: StarfighterMission) -> bool {
    if !is_mission_lore_eligible(runner, mission) {
        return false;
    }
    let mask = get_space_mask16(runner, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI)
        | get_space_mask16(runner, GLOBAL_SPACE_MISSIONS, GLOBAL_SPACE_MISSIONS_HI);
    (mask & mission.bit()) != 0
}

/// Returns all genuinely discovered, lore-eligible Space Sidequest Contracts for the Galaxy Map.
/// Automatically filters out any premature bits stamped in older saves.
pub fn discovered_missions(runner: &Runner) -> Vec<StarfighterMission> {
    StarfighterMission::ALL
        .into_iter()
        .filter(|&m| is_mission_discovered(runner, m))
        .collect()
}

/// Returns `true` ONLY when at least one lore-unlocked Space Contract is genuinely discovered!
pub fn is_space_sorties_unlocked(runner: &Runner) -> bool {
    !discovered_missions(runner).is_empty()
}

/// Marks a Space Sidequest Contract discovered so it appears as an interactive sector node on the
/// *Ebon Hawk* Galaxy Map (`galaxymap_p.gui`). Refuses to stamp contracts whose lore-progression
/// prerequisites have not yet been reached. Returns `true` on first discovery.
pub fn discover_space_mission(runner: &mut Runner, mission: StarfighterMission) -> bool {
    ensure_globals(runner);
    if !is_mission_lore_eligible(runner, mission) {
        return false;
    }
    let mask = get_space_mask16(runner, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI);
    if (mask & mission.bit()) != 0 {
        return false;
    }
    set_space_mask16(runner, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI, mask | mission.bit());
    println!(
        "phase_d: NEW SPACE SIDEQUEST ADDED TO GALAXY MAP: {} ({})",
        mission.display_name(),
        mission.discovery_planet_hint()
    );
    true
}

/// Companion conversation trigger for G0-T0 (Galactic Economy / Republic Stabilization intro) and
/// Mandalore / Kelborn (Dxun Mandalorian live-fire space trials). Returns `true` if a lore unlock
/// or starter contract was activated.
pub fn handle_companion_space_intro(runner: &mut Runner, npc_tag: &str) -> bool {
    let tag = npc_tag.trim().to_ascii_lowercase();
    let module = active_module_lower(runner);
    match tag.as_str() {
        "g0t0" | "goto" if is_goto_in_party(runner) || module == "003ebo" => {
            let was_unlocked = is_galactic_economy_unlocked(runner);
            unlock_galactic_economy(runner);
            let disc = discover_space_mission(runner, StarfighterMission::ExchangeShadowFleet);
            !was_unlocked || disc
        }
        "mandalore" | "mand" | "kelborn"
            if is_mandalore_in_party(runner)
                || matches!(module.as_str(), "401dxn" | "402dxn" | "403dxn" | "003ebo") =>
        {
            let was_unlocked = is_mandalorian_space_ops_unlocked(runner);
            unlock_mandalorian_space_trials(runner);
            let disc = discover_space_mission(runner, StarfighterMission::DxunMandalorianRaid);
            !was_unlocked || disc
        }
        _ => false,
    }
}

/// Uncovers regional Space Sidequest Contracts ONLY when their in-world lore triggers are satisfied!
/// Also scrubs any premature discovery bits left over from older saves.
pub fn discover_missions_for_module(runner: &mut Runner, module: &str) -> usize {
    let _ = sanitize_premature_space_discoveries(runner);
    let m = module.trim().to_ascii_lowercase();
    // Latch Onderon Civil War arc global when reaching Iziz / blockade modules so `OnderonBlockade`
    // remains eligible when returning to the Ebon Hawk Galaxy Map.
    if matches!(m.as_str(), "502ond" | "503ond" | "504ond" | "505ond" | "510ond") {
        ensure_globals(runner);
        set_global(runner, GLOBAL_OND_ARC, 1);
    }
    let list: &[StarfighterMission] = match m.as_str() {
        // Never auto-discover anything on Peragus, Harbinger, or early post-Peragus `003ebo`!
        // Once late-game Enclave + G0-T0/Mandalorian space ops are reached, `003ebo` surfaces Unknown Rim.
        "003ebo" => &[StarfighterMission::UnknownRegionsVanguard],
        // Telos contracts are individually gated inside `is_mission_lore_eligible`:
        // - TelosExchangeAmbush requires accepting Varek's TSF Ambush quest (or G0-T0)
        // - PeragusDebris requires G0-T0/Mandalorian space ops intro
        // - RepublicConvoyEscort requires G0-T0 in party
        "202tel" | "207tel" | "211tel" | "201tel" | "203tel" => &[
            StarfighterMission::PeragusDebris,
            StarfighterMission::TelosExchangeAmbush,
            StarfighterMission::RepublicConvoyEscort,
        ],
        // Nar Shaddaa / Exchange / Hutt contracts strictly require G0-T0 recruitment/economy intro!
        "301nar" | "302nar" | "303nar" | "371nar" => &[
            StarfighterMission::NarShaddaaConvoy,
            StarfighterMission::NalHuttaYachtHeist,
            StarfighterMission::ExchangeShadowFleet,
        ],
        // Onderon civil-war arc unlocks OnderonBlockade (and DxunMandalorianRaid only if Mandalore unlocked).
        "502ond" | "503ond" | "504ond" | "505ond" | "510ond" => &[
            StarfighterMission::OnderonBlockade,
            StarfighterMission::DxunMandalorianRaid,
        ],
        // Dxun Mandalorian Camp (`403dxn` -- requires Mandalore recruited or trials unlocked!).
        "403dxn" => &[StarfighterMission::DxunMandalorianRaid],
        // Late-game Unknown Rim vanguard (requires Jedi Enclave / 3+ Masters / all Disturbances + space ops!).
        "601dan" | "605dan" | "701kor" | "702kor" => &[StarfighterMission::UnknownRegionsVanguard],
        _ => &[],
    };
    let mut newly = 0usize;
    for &mission in list {
        if discover_space_mission(runner, mission) {
            newly += 1;
        }
    }
    newly
}

/// Launches a discovered Space Sidequest directly from the *Ebon Hawk* Galaxy Map (`gui_galaxy.rs`)!
pub fn launch_space_mission_from_galaxy(runner: &mut Runner, mission: StarfighterMission) {
    ensure_globals(runner);
    discover_space_mission(runner, mission);
    queue_arcade_launch(ArcadeLaunch::Starfighter {
        mission,
        loadout: current_space_loadout(runner),
        campaign_segment: None,
    });
}

/// Adjusts G0-T0's (`NPC_G0T0 = 3`) companion influence in `PARTYTABLE.res` and pushes the
/// authentic KOTOR II Influence Gained (9) / Influence Lost (10) summary notice!
pub fn adjust_goto_influence(runner: &mut Runner, delta: i64) {
    const NPC_G0T0: usize = 3;
    if delta == 0 {
        return;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        while table.influence.len() <= NPC_G0T0 {
            table.influence.push(50);
        }
        let cur = if table.influence[NPC_G0T0] < 0 { 50 } else { table.influence[NPC_G0T0] };
        let next = (cur + delta).clamp(0, 100);
        if next != cur {
            table.influence[NPC_G0T0] = next;
            runner
                .server
                .summary_events
                .push((if delta > 0 { 9 } else { 10 }, NPC_G0T0 as u32));
        }
    }
}

fn clamp_econ(cur: u8, delta: i16) -> u8 {
    (cur as i16 + delta).clamp(0, 100) as u8
}

/// Claims the next eligible G0-T0 Republic Stabilization credit stipend, Influence reward & master bonus!
pub fn claim_goto_stabilization_dividend(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    let econ = galactic_economy(runner);
    let Some((tier, req_stab, stipend, inf_gain)) = econ.next_goto_milestone() else {
        return false;
    };
    if econ.republic_stability < req_stab {
        return false;
    }
    set_global(runner, GLOBAL_GOTO_STAB_TIER, tier);
    if adjust_pc_gold(runner, stipend as i32) {
        runner.server.summary_events.push((1, stipend));
    }
    adjust_goto_influence(runner, inf_gain as i64);
    award_xp(runner, 0, 600 * tier as i32);
    // Tier 3 (90%+ Republic Economic Revival): G0-T0 installs a free military Quick-Lock Avionics upgrade!
    if tier >= 3 {
        let avio = get_global(runner, GLOBAL_SPACE_AVION);
        if avio < 3 {
            set_global(runner, GLOBAL_SPACE_AVION, avio + 1);
        }
    }
    println!(
        "phase_d: G0-T0 REPUBLIC STABILIZATION TIER {tier} CLAIMED (Stability {}%) -> +{stipend} cr, +{inf_gain} G0-T0 Influence!",
        econ.republic_stability
    );
    true
}

/// Returns `true` once HK-47 has been fully repaired/assembled aboard the *Ebon Hawk*
/// (`PARTYTABLE.res` `NPC_HK_47 = 5` available, or retail globals `000_HK_Alive` / `000_HK47_Joined`).
/// Before HK-47 is put together, only Bao-Dur's dorsal turret operates in space combat!
pub fn is_hk47_assembled(runner: &Runner) -> bool {
    const NPC_HK_47: usize = 5;
    let in_party_table = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.npcs.get(NPC_HK_47).is_some_and(|a| a.available));
    in_party_table
        || get_bool_global(runner, "000_HK_Alive")
        || get_bool_global(runner, "000_HK47_Joined")
        || get_global(runner, "000_HK_Alive") != 0
        || get_global(runner, "000_HK47_Joined") != 0
}

pub fn current_space_loadout(runner: &Runner) -> SpaceLoadout {
    let mut loadout = SpaceLoadout {
        concussion: MAX_CONCUSSION_MISSILES,
        proton_torps: MAX_PROTON_TORPEDOES,
        cluster_pods: MAX_CLUSTER_PODS,
        qaam_missiles: 0,
        ion_bursts: 0,
        flares: MAX_COUNTERMEASURE_FLARES,
        turret_tier: get_global(runner, GLOBAL_SPACE_TURR).min(3),
        shield_tier: get_global(runner, GLOBAL_SPACE_SHLD).min(3),
        engine_tier: get_global(runner, GLOBAL_SPACE_ENG).min(3),
        avionics_tier: get_global(runner, GLOBAL_SPACE_AVION).min(3),
        spw_unlock_mask: get_global(runner, GLOBAL_SPACE_SPW),
        credits: pc_gold(runner),
        hk47_assembled: is_hk47_assembled(runner),
    };
    loadout.reset_magazines();
    loadout
}

fn persist_space_magazines(runner: &mut Runner, loadout: SpaceLoadout) {
    ensure_globals(runner);
    set_global(runner, GLOBAL_SPACE_INIT, 1);
    set_global(runner, GLOBAL_SPACE_CMSL, MAX_CONCUSSION_MISSILES);
    set_global(runner, GLOBAL_SPACE_PTOR, MAX_PROTON_TORPEDOES);
    set_global(runner, GLOBAL_SPACE_CLST, MAX_CLUSTER_PODS);
    set_global(runner, GLOBAL_SPACE_FLAR, loadout.max_flares());
    set_global(runner, GLOBAL_SPACE_TURR, loadout.turret_tier.min(3));
    set_global(runner, GLOBAL_SPACE_SHLD, loadout.shield_tier.min(3));
    set_global(runner, GLOBAL_SPACE_ENG, loadout.engine_tier.min(3));
    set_global(runner, GLOBAL_SPACE_AVION, loadout.avionics_tier.min(3));
    set_global(runner, GLOBAL_SPACE_SPW, loadout.spw_unlock_mask);
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

fn get_bool_global(runner: &Runner, name: &str) -> bool {
    globals::get_value_boolean(&runner.server.globals, name.as_bytes()).1 != 0
}

fn set_bool_global(runner: &mut Runner, name: &str, value: bool) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_BOOLEAN);
    }
    globals::set_value_boolean(&mut runner.server.globals, bytes, i32::from(value));
}

fn best_time_globals(track: SwoopTrack) -> (&'static str, &'static str) {
    match track {
        SwoopTrack::TelosOrbital => (GLOBAL_SWOOP_BS_TEL, GLOBAL_SWOOP_BM_TEL),
        SwoopTrack::NarShaddaaGrandPrix => (GLOBAL_SWOOP_BS_NAR, GLOBAL_SWOOP_BM_NAR),
        SwoopTrack::OnderonColiseum => (GLOBAL_SWOOP_BS_OND, GLOBAL_SWOOP_BM_OND),
        SwoopTrack::DantooineTriOval => (GLOBAL_SWOOP_BS_DAN, GLOBAL_SWOOP_BM_DAN),
    }
}

fn top4_time_globals(track: SwoopTrack) -> [(&'static str, &'static str); MAX_PLAYER_LEADERBOARD_RUNS] {
    match track {
        SwoopTrack::TelosOrbital => [
            (GLOBAL_SWOOP_BS_TEL, GLOBAL_SWOOP_BM_TEL),
            (GLOBAL_SWOOP_S2_TEL, GLOBAL_SWOOP_M2_TEL),
            (GLOBAL_SWOOP_S3_TEL, GLOBAL_SWOOP_M3_TEL),
            (GLOBAL_SWOOP_S4_TEL, GLOBAL_SWOOP_M4_TEL),
        ],
        SwoopTrack::NarShaddaaGrandPrix => [
            (GLOBAL_SWOOP_BS_NAR, GLOBAL_SWOOP_BM_NAR),
            (GLOBAL_SWOOP_S2_NAR, GLOBAL_SWOOP_M2_NAR),
            (GLOBAL_SWOOP_S3_NAR, GLOBAL_SWOOP_M3_NAR),
            (GLOBAL_SWOOP_S4_NAR, GLOBAL_SWOOP_M4_NAR),
        ],
        SwoopTrack::OnderonColiseum => [
            (GLOBAL_SWOOP_BS_OND, GLOBAL_SWOOP_BM_OND),
            (GLOBAL_SWOOP_S2_OND, GLOBAL_SWOOP_M2_OND),
            (GLOBAL_SWOOP_S3_OND, GLOBAL_SWOOP_M3_OND),
            (GLOBAL_SWOOP_S4_OND, GLOBAL_SWOOP_M4_OND),
        ],
        SwoopTrack::DantooineTriOval => [
            (GLOBAL_SWOOP_BS_DAN, GLOBAL_SWOOP_BM_DAN),
            (GLOBAL_SWOOP_S2_DAN, GLOBAL_SWOOP_M2_DAN),
            (GLOBAL_SWOOP_S3_DAN, GLOBAL_SWOOP_M3_DAN),
            (GLOBAL_SWOOP_S4_DAN, GLOBAL_SWOOP_M4_DAN),
        ],
    }
}

fn comeback_globals(track: SwoopTrack) -> (&'static str, &'static str, &'static str, &'static str) {
    match track {
        SwoopTrack::TelosOrbital => (
            GLOBAL_SWOOP_CB_TEL,
            GLOBAL_SWOOP_CA_TEL,
            GLOBAL_SWOOP_RS_TEL,
            GLOBAL_SWOOP_RM_TEL,
        ),
        SwoopTrack::NarShaddaaGrandPrix => (
            GLOBAL_SWOOP_CB_NAR,
            GLOBAL_SWOOP_CA_NAR,
            GLOBAL_SWOOP_RS_NAR,
            GLOBAL_SWOOP_RM_NAR,
        ),
        SwoopTrack::OnderonColiseum => (
            GLOBAL_SWOOP_CB_OND,
            GLOBAL_SWOOP_CA_OND,
            GLOBAL_SWOOP_RS_OND,
            GLOBAL_SWOOP_RM_OND,
        ),
        SwoopTrack::DantooineTriOval => (
            GLOBAL_SWOOP_CB_DAN,
            GLOBAL_SWOOP_CA_DAN,
            GLOBAL_SWOOP_RS_DAN,
            GLOBAL_SWOOP_RM_DAN,
        ),
    }
}

fn planet_bucket_for_module(module: &str) -> u8 {
    let m = module.trim().to_ascii_lowercase();
    if m.ends_with("tel") {
        1
    } else if m.ends_with("nar") {
        2
    } else if m.ends_with("ond") || m.ends_with("dxn") {
        3
    } else if m.ends_with("dan") {
        4
    } else if m.is_empty() {
        0
    } else {
        5
    }
}

fn planet_bucket_for_track(track: SwoopTrack) -> u8 {
    match track {
        SwoopTrack::TelosOrbital => 1,
        SwoopTrack::NarShaddaaGrandPrix => 2,
        SwoopTrack::OnderonColiseum => 3,
        SwoopTrack::DantooineTriOval => 4,
    }
}

/// Returns the player's Top-4 fastest saved lap times (seconds, ascending) on `track`.
pub fn player_top_runs_s(runner: &Runner, track: SwoopTrack) -> Vec<f32> {
    let mut runs_cs = Vec::with_capacity(MAX_PLAYER_LEADERBOARD_RUNS);
    for (g_sec, g_ms) in top4_time_globals(track) {
        if let Some(cs) = join_u8_to_cs(get_global(runner, g_sec), get_global(runner, g_ms))
            && (100..25_000).contains(&cs)
        {
            runs_cs.push(cs);
        }
    }
    runs_cs.sort_unstable();
    runs_cs.truncate(MAX_PLAYER_LEADERBOARD_RUNS);
    runs_cs.into_iter().map(cs_to_seconds).collect()
}

/// Inserts a valid lap time into the player's persistent Top-4 runs for `track` (keeps the 4
/// fastest laps sorted ascending; Slot #1 mirrors `PR_SWP_BS_*`/`PR_SWP_BM_*`).
fn record_player_top4_run(runner: &mut Runner, track: SwoopTrack, best_lap_s: f32) {
    let new_cs = seconds_to_cs(best_lap_s);
    if !(100..25_000).contains(&new_cs) {
        return;
    }
    let slots = top4_time_globals(track);
    let mut runs_cs: Vec<u32> = slots
        .iter()
        .filter_map(|&(g_sec, g_ms)| join_u8_to_cs(get_global(runner, g_sec), get_global(runner, g_ms)))
        .filter(|&cs| (100..25_000).contains(&cs))
        .collect();
    runs_cs.push(new_cs);
    runs_cs.sort_unstable();
    runs_cs.truncate(MAX_PLAYER_LEADERBOARD_RUNS);

    for (idx, &(g_sec, g_ms)) in slots.iter().enumerate() {
        if let Some(&cs) = runs_cs.get(idx) {
            let (s, m) = split_cs_to_u8(cs);
            set_global(runner, g_sec, s);
            set_global(runner, g_ms, m);
        } else {
            set_global(runner, g_sec, 0);
            set_global(runner, g_ms, 0);
        }
    }
}

/// Returns the active Rival Comeback alert on `track`, if a rival currently holds `#1`.
pub fn active_rival_upset(runner: &Runner, track: SwoopTrack) -> Option<RivalComebackAlert> {
    let (g_cb, g_ca, g_rs, g_rm) = comeback_globals(track);
    if get_global(runner, g_ca) == 0 {
        return None;
    }
    let tier = get_global(runner, g_cb).clamp(1, MAX_RIVAL_COMEBACK_TIERS);
    let cs = join_u8_to_cs(get_global(runner, g_rs), get_global(runner, g_rm))?;
    let rival_name = track.comeback_rival_name(tier);
    let rival_time_s = cs_to_seconds(cs);
    let reclaim_credits = reclaim_purse_credits(tier);
    let headline = format_upset_headline(track, rival_name, rival_time_s, reclaim_credits);
    Some(RivalComebackAlert {
        track,
        tier,
        rival_name,
        rival_time_s,
        reclaim_credits,
        headline,
    })
}

/// Returns the first active Rival Comeback alert across all 4 circuits (if any).
pub fn any_active_rival_upset(runner: &Runner) -> Option<RivalComebackAlert> {
    SwoopTrack::ALL
        .into_iter()
        .find_map(|t| active_rival_upset(runner, t))
}

/// Returns the exact pure-ASCII HoloNet Wire bulletin for the active swoop record upset, if any.
pub fn active_holonet_upset_bulletin(runner: &Runner) -> Option<String> {
    any_active_rival_upset(runner).map(|a| a.headline)
}

/// Builds the full live `SwoopLeaderboardSnapshot` for `track` from `GLOBALVARS.res`.
pub fn swoop_leaderboard_snapshot(runner: &Runner, track: SwoopTrack) -> SwoopLeaderboardSnapshot {
    let (g_cb, g_ca, g_rs, g_rm) = comeback_globals(track);
    let comeback_tier = get_global(runner, g_cb).min(MAX_RIVAL_COMEBACK_TIERS);
    let rival_reclaim_active = get_global(runner, g_ca) != 0 && comeback_tier >= 1;
    let rival_reclaim_time_s = if comeback_tier >= 1 {
        join_u8_to_cs(get_global(runner, g_rs), get_global(runner, g_rm)).map(cs_to_seconds)
    } else {
        None
    };
    let rival_reclaim_name = if comeback_tier >= 1 {
        track.comeback_rival_name(comeback_tier)
    } else {
        track.canon_racer_names()[2]
    };
    let reclaim_bounty_credits = if rival_reclaim_active {
        reclaim_purse_credits(comeback_tier)
    } else {
        0
    };
    let upset_headline = if rival_reclaim_active {
        rival_reclaim_time_s.map(|rt| {
            format_upset_headline(track, rival_reclaim_name, rt, reclaim_bounty_credits)
        })
    } else {
        None
    };
    SwoopLeaderboardSnapshot {
        track,
        player_name: exile_racer_name(runner),
        player_runs_s: player_top_runs_s(runner, track),
        comeback_tier,
        rival_reclaim_active,
        rival_reclaim_name,
        rival_reclaim_time_s,
        reclaim_bounty_credits,
        upset_headline,
    }
}

/// Attempts to trigger at most ONE fair Rival Comeback (`-0.35..-0.85 s`, clamped `>= physical min`,
/// capped at 3 escalating tiers per track) on a won track outside `excluded_bucket`.
fn try_trigger_one_rival_comeback(
    runner: &mut Runner,
    excluded_bucket: u8,
) -> Option<RivalComebackAlert> {
    let wins = get_global(runner, GLOBAL_SWOOP_WINS);
    if wins == 0 {
        return None;
    }
    let progr = get_global(runner, GLOBAL_SWOOP_PROGR) as usize;
    for offset in 0..SwoopTrack::ALL.len() {
        let track = SwoopTrack::ALL[(progr + offset) % SwoopTrack::ALL.len()];
        if (wins & track.bit()) == 0 {
            continue;
        }
        if planet_bucket_for_track(track) == excluded_bucket {
            continue;
        }
        let (g_cb, g_ca, g_rs, g_rm) = comeback_globals(track);
        if get_global(runner, g_ca) != 0 {
            continue;
        }
        let cur_tier = get_global(runner, g_cb).min(MAX_RIVAL_COMEBACK_TIERS);
        if cur_tier >= MAX_RIVAL_COMEBACK_TIERS {
            continue;
        }
        let Some(pb_s) = player_best_time_s(runner, track) else {
            continue;
        };
        let pb_cs = seconds_to_cs(pb_s);
        let next_tier = cur_tier + 1;
        let Some(target_cs) = compute_rival_comeback_target_cs(track, pb_cs, next_tier) else {
            continue;
        };

        let (rs, rm) = split_cs_to_u8(target_cs);
        set_global(runner, g_cb, next_tier);
        set_global(runner, g_ca, 1);
        set_global(runner, g_rs, rs);
        set_global(runner, g_rm, rm);

        let rival_name = track.comeback_rival_name(next_tier);
        let rival_time_s = cs_to_seconds(target_cs);
        let reclaim_credits = reclaim_purse_credits(next_tier);
        let headline = format_upset_headline(track, rival_name, rival_time_s, reclaim_credits);

        let notif = get_global(runner, GLOBAL_SWOOP_NOTIF);
        if (notif & track.bit()) == 0 {
            set_global(runner, GLOBAL_SWOOP_NOTIF, notif | track.bit());
            runner.server.barks.said.push(Said::Log {
                line: headline.as_bytes().to_vec(),
            });
        }
        return Some(RivalComebackAlert {
            track,
            tier: next_tier,
            rival_name,
            rival_time_s,
            reclaim_credits,
            headline,
        });
    }
    None
}

/// Advances living swoop rival progression when the Exile travels between distinct planets/hubs
/// (wired live in `ensure_module_spawns`). Same-planet reloads never trigger instant comebacks.
pub fn advance_swoop_rival_progression(
    runner: &mut Runner,
    current_module: &str,
) -> Option<RivalComebackAlert> {
    if get_global(runner, GLOBAL_SWOOP_WINS) == 0 {
        return None;
    }
    let bucket = planet_bucket_for_module(current_module);
    if bucket == 0 {
        return None;
    }
    ensure_globals(runner);
    let last_bucket = get_global(runner, GLOBAL_SWOOP_LAST_T);
    if last_bucket == bucket {
        return None;
    }
    set_global(runner, GLOBAL_SWOOP_LAST_T, bucket);
    if last_bucket == 0 {
        // First recorded planet after winning `#1` establishes baseline without instant ambush.
        return None;
    }
    let next_progr = get_global(runner, GLOBAL_SWOOP_PROGR).wrapping_add(1);
    set_global(runner, GLOBAL_SWOOP_PROGR, next_progr);
    try_trigger_one_rival_comeback(runner, bucket)
}

/// Advances rival progression when the Exile finishes a valid race on a *different* circuit from
/// one where they already hold `#1`.
fn advance_swoop_rival_progression_after_race(
    runner: &mut Runner,
    raced_track: SwoopTrack,
) -> Option<RivalComebackAlert> {
    let wins = get_global(runner, GLOBAL_SWOOP_WINS);
    let other_wins = wins & !raced_track.bit();
    if other_wins == 0 {
        return None;
    }
    let bucket = planet_bucket_for_track(raced_track);
    set_global(runner, GLOBAL_SWOOP_LAST_T, bucket);
    let next_progr = get_global(runner, GLOBAL_SWOOP_PROGR).wrapping_add(1);
    set_global(runner, GLOBAL_SWOOP_PROGR, next_progr);
    try_trigger_one_rival_comeback(runner, bucket)
}

/// Returns the player's best saved lap time (seconds) on `track`, if any valid run was completed.
pub fn player_best_time_s(runner: &Runner, track: SwoopTrack) -> Option<f32> {
    let (g_sec, g_ms) = best_time_globals(track);
    let sec = get_global(runner, g_sec);
    let ms = get_global(runner, g_ms);
    if sec == 0 && ms == 0 {
        None
    } else {
        Some(sec as f32 + (ms as f32) / 100.0)
    }
}

/// Returns the Exile's display name for planetary swoop leaderboards (defaults to `"The Exile"`).
pub fn exile_racer_name(runner: &Runner) -> String {
    if let Some(pc) = crate::disturbances::exile_pc(runner)
        && let Some(c) = runner.creature_of(pc)
        && let Some((_, raw)) = c.data.stats.first_name.strings.first()
    {
        let s = String::from_utf8_lossy(raw).trim().to_string();
        if !s.is_empty() {
            return format!("YOU ({s})");
        }
    }
    "YOU (The Exile)".to_string()
}

/// Formats a compact one-line planetary leaderboard summary for Track Marshal / Terminal dialogues.
pub fn format_board_line(runner: &Runner, track: SwoopTrack) -> String {
    let snap = swoop_leaderboard_snapshot(runner, track);
    snap.rows(&snap.player_name)
        .into_iter()
        .take(5)
        .map(|row| format!("#{} {} ({})", row.rank, row.name, SwoopTrack::format_time(row.time_s)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Formats a single compact Rule 13 telemetry chunk for one circuit inside Rixx / Kiosk dialogues.
pub fn format_living_board_chunk(snap: &SwoopLeaderboardSnapshot) -> String {
    let rows = snap
        .rows(&snap.player_name)
        .into_iter()
        .take(7)
        .map(|r| {
            let tag = if r.is_comeback_rival { " [BOUNTY]" } else { "" };
            format!("#{} {} -- {}{tag}", r.rank, r.name, SwoopTrack::format_time(r.time_s))
        })
        .collect::<Vec<_>>()
        .join(" | ");
    if let Some(ref headline) = snap.upset_headline {
        format!("{headline}\n\n{}: {rows}", snap.track.short_name())
    } else {
        format!(
            "{} Board (Comebacks cleared: {}/{}): {rows}",
            snap.track.short_name(),
            snap.comeback_tier,
            MAX_RIVAL_COMEBACK_TIERS,
        )
    }
}

pub fn is_master_unlocked(runner: &Runner, track: SwoopTrack) -> bool {
    let tier_global = match track {
        SwoopTrack::TelosOrbital => GLOBAL_SWOOP_TIER_TEL,
        SwoopTrack::NarShaddaaGrandPrix => GLOBAL_SWOOP_TIER_NAR,
        SwoopTrack::OnderonColiseum => GLOBAL_SWOOP_TIER_OND,
        SwoopTrack::DantooineTriOval => GLOBAL_SWOOP_TIER_DAN,
    };
    get_global(runner, tier_global) >= 3 || (get_global(runner, GLOBAL_SWOOP_WINS) & track.bit()) != 0
}

/// Unlocks once the player is planetary Champion on all 3 main circuits (Telos + Onderon + Nar Shaddaa)
/// OR has already cleared Master Class on any planet!
pub fn is_apex_unlocked(runner: &Runner) -> bool {
    let wins = get_global(runner, GLOBAL_SWOOP_WINS);
    let core_three = SwoopTrack::TelosOrbital.bit()
        | SwoopTrack::OnderonColiseum.bit()
        | SwoopTrack::NarShaddaaGrandPrix.bit();
    (wins & core_three) == core_three || get_global(runner, GLOBAL_SWOOP_MASTER) != 0
}

pub fn current_swoop_build(runner: &Runner) -> SwoopBuild {
    SwoopBuild {
        chassis: get_global(runner, GLOBAL_SWOOP_BIKE).min(2),
        engine: get_global(runner, GLOBAL_SWOOP_ENG).min(3),
        thruster: get_global(runner, GLOBAL_SWOOP_THR).min(3),
        gyro: get_global(runner, GLOBAL_SWOOP_GYRO).min(3),
        vanes: get_global(runner, GLOBAL_SWOOP_VANE).min(3),
        paint: get_global(runner, GLOBAL_SWOOP_PAINT).min(4),
    }
}

fn pc_gold(runner: &Runner) -> u32 {
    if let Some(table) = runner.server.party.table.as_ref() {
        return table.credits.clamp(0, 999_999_999) as u32;
    }
    crate::disturbances::exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map_or(0, |c| c.data.gold)
}

fn adjust_pc_gold(runner: &mut Runner, delta: i32) -> bool {
    if let Some(table) = runner.server.party.table.as_mut() {
        let cur = table.credits.clamp(0, 999_999_999);
        if delta < 0 {
            let cost = i64::from(-delta);
            if cur < cost {
                return false;
            }
            table.credits = cur - cost;
        } else {
            table.credits = cur.saturating_add(i64::from(delta)).min(999_999_999);
        }
        let synced = table.credits as u32;
        if let Some(exile) = crate::disturbances::exile_pc(runner)
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.gold = synced;
        }
        return true;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return false;
    };
    let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    else {
        return false;
    };
    if delta < 0 {
        let cost = (-delta) as u32;
        if c.data.gold < cost {
            return false;
        }
        c.data.gold -= cost;
    } else {
        c.data.gold = c.data.gold.saturating_add(delta as u32).min(999_999_999);
    }
    true
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let saved = runner.server.party.controlled;
    if saved.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
    runner.server.party.controlled = saved;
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

fn swoop_tier_credits(track: SwoopTrack, tier: u8) -> u32 {
    match tier {
        3 => track.prize_credits(),
        2 => track.prize_credits() / 2,
        1 => track.prize_credits() / 4,
        _ => 0,
    }
}

fn swoop_tier_xp(tier: u8) -> i32 {
    match tier {
        3 => 75,
        2 => 50,
        1 => 25,
        _ => 0,
    }
}

/// Persists a completed Standard 1-Lap Timed Swoop Race result back into `GLOBALVARS.res`.
pub fn record_swoop_result(runner: &mut Runner, track: SwoopTrack, place: u8, best_lap_s: f32) {
    record_swoop_result_league(runner, track, SwoopLeague::Standard, place, best_lap_s);
}

/// Persists a completed 1-Lap Timed Swoop Race result (`Standard`, `Master`, or `Apex`) back into
/// `GLOBALVARS.res`. All tier/league payouts & XP are strictly one-time per `(track, league)` so
/// repeating a track after already beating the record updates personal best without farming XP or
/// credits; early forfeits award nothing.
pub fn record_swoop_result_league(
    runner: &mut Runner,
    track: SwoopTrack,
    league: SwoopLeague,
    _place: u8,
    best_lap_s: f32,
) {
    ensure_globals(runner);
    let valid_lap = best_lap_s > 1.0 && best_lap_s < 250.0;
    let mut payout = 0u32;
    let mut xp = 0i32;
    let mut beat_record = false;

    match league {
        SwoopLeague::Standard => {
            let [t3, t2, t1] = track.racer_times_s();
            let beat_tier: u8 = if !valid_lap {
                0
            } else if best_lap_s <= t1 {
                3
            } else if best_lap_s <= t2 {
                2
            } else if best_lap_s <= t3 {
                1
            } else {
                0
            };
            let tier_global = match track {
                SwoopTrack::TelosOrbital => GLOBAL_SWOOP_TIER_TEL,
                SwoopTrack::NarShaddaaGrandPrix => GLOBAL_SWOOP_TIER_NAR,
                SwoopTrack::OnderonColiseum => GLOBAL_SWOOP_TIER_OND,
                SwoopTrack::DantooineTriOval => GLOBAL_SWOOP_TIER_DAN,
            };
            let prev_tier = {
                let saved = get_global(runner, tier_global).min(3);
                if (get_global(runner, GLOBAL_SWOOP_WINS) & track.bit()) != 0 {
                    saved.max(3)
                } else {
                    saved
                }
            };
            if beat_tier > prev_tier {
                set_global(runner, tier_global, beat_tier);
                payout = swoop_tier_credits(track, beat_tier)
                    .saturating_sub(swoop_tier_credits(track, prev_tier));
                xp = (swoop_tier_xp(beat_tier) - swoop_tier_xp(prev_tier)).max(0);
            }
            beat_record = beat_tier >= 3;

            // Entry #69 Rival Record-Reclaim Bounty: strictly Standard league, strictly one-time
            // per comeback tier (clears `PR_SWP_CA_* = 0` immediately so Master/Apex Gear-6 runs
            // can never cheese Standard reclaim purses or deadlock future Standard comebacks!).
            if valid_lap
                && let Some(alert) = active_rival_upset(runner, track)
                && seconds_to_cs(best_lap_s) <= seconds_to_cs(alert.rival_time_s)
            {
                let (_, g_ca, _, _) = comeback_globals(track);
                set_global(runner, g_ca, 0);
                let notif = get_global(runner, GLOBAL_SWOOP_NOTIF) & !track.bit();
                set_global(runner, GLOBAL_SWOOP_NOTIF, notif);
                payout = payout.saturating_add(alert.reclaim_credits);
                xp = xp.saturating_add(RECLAIM_BOUNTY_XP);
                beat_record = true;
                runner.server.barks.said.push(Said::Log {
                    line: format!(
                        "[RECORD RECLAIMED] Beat {} on {} ({}) -- +{} cr Reclaim Purse!",
                        alert.rival_name,
                        track.short_name(),
                        SwoopTrack::format_time(best_lap_s),
                        alert.reclaim_credits,
                    )
                    .into_bytes(),
                });
            }
        }
        SwoopLeague::Master => {
            if valid_lap && best_lap_s <= track.league_record_s(SwoopLeague::Master) {
                beat_record = true;
                let prev = get_global(runner, GLOBAL_SWOOP_MASTER);
                if (prev & track.bit()) == 0 {
                    set_global(runner, GLOBAL_SWOOP_MASTER, prev | track.bit());
                    payout = track.league_prize_credits(SwoopLeague::Master);
                    xp = track.league_xp(SwoopLeague::Master);
                }
            }
        }
        SwoopLeague::Apex => {
            if valid_lap && best_lap_s <= track.league_record_s(SwoopLeague::Apex) {
                beat_record = true;
                let prev = get_global(runner, GLOBAL_SWOOP_APEX);
                if (prev & track.bit()) == 0 {
                    set_global(runner, GLOBAL_SWOOP_APEX, prev | track.bit());
                    payout = track.league_prize_credits(SwoopLeague::Apex);
                    xp = track.league_xp(SwoopLeague::Apex);
                }
            }
        }
    }

    if payout > 0 && adjust_pc_gold(runner, payout as i32) {
        runner.server.summary_events.push((1, payout));
    }
    if xp > 0 {
        award_xp(runner, 0, xp);
    }
    // Persist player's Standard-league Top-4 fastest lap times per planet (ignoring early forfeits
    // >= 250 s and Gear-6 Master/Apex runs so 26-30 s overdrive laps never pollute Standard boards
    // or deadlock future Standard rival comebacks!). Slot #1 mirrors `PR_SWP_BS_*`/`PR_SWP_BM_*`.
    if valid_lap && league == SwoopLeague::Standard {
        record_player_top4_run(runner, track, best_lap_s);
        let cur_bucket = planet_bucket_for_track(track);
        if get_global(runner, GLOBAL_SWOOP_LAST_T) == 0 {
            set_global(runner, GLOBAL_SWOOP_LAST_T, cur_bucket);
        }
    }
    // Sync vanilla KOTOR II swoop timing & champion globals across Telos, Nar Shaddaa, and Onderon
    // (verified against globalcat.2da; omits bogus KOTOR I Tar_SwoopStatus).
    let clamped = best_lap_s.clamp(1.0, 250.0);
    let mins = (clamped / 60.0).floor() as u8;
    let secs = (clamped % 60.0).floor() as u8;
    let hundredths = ((clamped.fract() * 100.0).round() as u8).min(99);
    if valid_lap {
        set_global(runner, "MIN_TIME_MIN", mins);
        set_global(runner, "MIN_TIME_SEC", secs);
        set_global(runner, "MIN_TIME_MIL", hundredths);
        match track {
            SwoopTrack::TelosOrbital => {
                set_global(runner, "211TEL_SWOOP_MIN", mins);
                set_global(runner, "211TEL_SWOOP_SEC", secs);
                set_global(runner, "211TEL_SWOOP_MSEC", hundredths);
                set_global(runner, "211TEL_SWOOP_B_MIN", mins);
                set_global(runner, "211TEL_SWOOP_B_SEC", secs);
                set_global(runner, "211TEL_SWOOP_B_MSEC", hundredths);
                set_bool_global(runner, "211TEL_Swoop_Run", true);
                if beat_record {
                    set_global(runner, "207TEL_Swoop_Champ", 1);
                }
            }
            SwoopTrack::NarShaddaaGrandPrix => {
                set_global(runner, "371NAR_SWOOP_MIN", mins);
                set_global(runner, "371NAR_SWOOP_SEC", secs);
                set_global(runner, "371NAR_SWOOP_MSEC", hundredths);
                set_global(runner, "371NAR_SWOOP_B_MIN", mins);
                set_global(runner, "371NAR_SWOOP_B_SEC", secs);
                set_global(runner, "371NAR_SWOOP_B_MSEC", hundredths);
                if beat_record {
                    set_global(runner, "301NAR_Swoop_Champ", 1);
                }
            }
            SwoopTrack::OnderonColiseum => {
                set_global(runner, "510OND_SWOOP_MIN", mins);
                set_global(runner, "510OND_SWOOP_SEC", secs);
                set_global(runner, "510OND_SWOOP_MSEC", hundredths);
                set_global(runner, "510OND_SWOOP_B_MIN", mins);
                set_global(runner, "510OND_SWOOP_B_SEC", secs);
                set_global(runner, "510OND_SWOOP_B_MSEC", hundredths);
                if beat_record {
                    set_global(runner, "503OND_Swoop_Champ", 1);
                }
            }
            SwoopTrack::DantooineTriOval => {}
        }
    }
    if beat_record && league == SwoopLeague::Standard {
        let prev_wins = get_global(runner, GLOBAL_SWOOP_WINS);
        let mask = prev_wins | track.bit();
        set_global(runner, GLOBAL_SWOOP_WINS, mask);
        if (prev_wins & track.bit()) == 0 {
            match track {
                SwoopTrack::TelosOrbital => {
                    let _ = crate::faction_bridge::adjust_rep_with_notice(
                        runner,
                        crate::faction_bridge::FactionId::Tsf,
                        3,
                        "Won Telos Orbital Swoop Circuit",
                    );
                }
                SwoopTrack::DantooineTriOval => {
                    let _ = crate::faction_bridge::adjust_rep_with_notice(
                        runner,
                        crate::faction_bridge::FactionId::Republic,
                        3,
                        "Won Dantooine Tri-Oval Swoop Circuit",
                    );
                }
                SwoopTrack::OnderonColiseum => {
                    let _ = crate::faction_bridge::adjust_rep_with_notice(
                        runner,
                        crate::faction_bridge::FactionId::OnderonRoyalists,
                        3,
                        "Won Onderon Coliseum Swoop Circuit",
                    );
                }
                SwoopTrack::NarShaddaaGrandPrix => {
                    let _ = crate::faction_bridge::adjust_rep_with_notice(
                        runner,
                        crate::faction_bridge::FactionId::Hutts,
                        5,
                        "Won Nar Shaddaa Neon Super-Speedway",
                    );
                }
            }
        }
        if track == SwoopTrack::NarShaddaaGrandPrix && get_global(runner, GLOBAL_SWOOP_CUP) == 0 {
            set_global(runner, GLOBAL_SWOOP_CUP, 1);
            let _ = crate::faction_bridge::adjust_rep_with_notice(
                runner,
                crate::faction_bridge::FactionId::Hutts,
                6,
                "Claimed Nar Shaddaa Grand Prix Cup",
            );
            let _ = crate::faction_bridge::adjust_rep_with_notice(
                runner,
                crate::faction_bridge::FactionId::Exchange,
                5,
                "Claimed Nar Shaddaa Grand Prix Cup",
            );
        }
    }
    // Racing a different circuit can trigger a fair rival comeback on another won circuit.
    if valid_lap {
        let _ = advance_swoop_rival_progression_after_race(runner, track);
    }
    // Refresh live Track Marshal leaderboard dialogues & pit-bay rival rank labels immediately!
    register_dialogues(runner);
    refresh_paddock_racer_titles(runner);
    println!(
        "phase_d: Swoop Race finished ({} [{:?}], time {mins}:{secs:02}.{hundredths:02}, record={}s) -> +{payout} cr, +{xp} XP",
        track.display_name(),
        league,
        track.league_record_s(league)
    );
}

/// Replaces a vanilla KOTOR II campaign space-turret segment (`421dxn` or `505ond`) with our
/// full 6-DOF Ace Combat 8 Ebon Hawk space combat engagement.
pub fn launch_space_turret_segment(runner: &mut Runner, seg: SpaceTurretSegment) {
    ensure_globals(runner);
    queue_arcade_launch(ArcadeLaunch::Starfighter {
        mission: seg.mission(),
        loadout: current_space_loadout(runner),
        campaign_segment: Some(seg),
    });
}

/// Persists a completed 3D Ebon Hawk Space Combat sortie (plus spent/restocked ordnance)
/// back into `GLOBALVARS.res` and the player's Republic credit balance.
pub fn record_starfighter_result(runner: &mut Runner, mission: StarfighterMission, won: bool, score: u32) {
    let loadout = current_space_loadout(runner);
    record_starfighter_outcome_campaign(runner, mission, won, score, loadout, 0, None);
}

pub fn record_starfighter_outcome(
    runner: &mut Runner,
    mission: StarfighterMission,
    won: bool,
    score: u32,
    final_loadout: SpaceLoadout,
    restock_spent: u32,
) {
    record_starfighter_outcome_campaign(runner, mission, won, score, final_loadout, restock_spent, None);
}

pub fn record_starfighter_outcome_campaign(
    runner: &mut Runner,
    mission: StarfighterMission,
    won: bool,
    score: u32,
    final_loadout: SpaceLoadout,
    restock_spent: u32,
    campaign_segment: Option<SpaceTurretSegment>,
) {
    record_starfighter_outcome_full(
        runner,
        mission,
        won,
        score,
        final_loadout,
        restock_spent,
        0,
        0,
        0,
        false,
        false,
        0,
        campaign_segment,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn record_starfighter_outcome_full(
    runner: &mut Runner,
    mission: StarfighterMission,
    won: bool,
    score: u32,
    final_loadout: SpaceLoadout,
    restock_spent: u32,
    loot_credits: u32,
    fighter_loot_drops: u8,
    neutral_loot_drops: u8,
    ace_killed: bool,
    escaped_to_dxun: bool,
    dark_side_points: u16,
    campaign_segment: Option<SpaceTurretSegment>,
) {
    record_starfighter_outcome_with_ambush(
        runner,
        mission,
        won,
        score,
        final_loadout,
        restock_spent,
        loot_credits,
        fighter_loot_drops,
        neutral_loot_drops,
        ace_killed,
        escaped_to_dxun,
        dark_side_points,
        crate::telos_ambush::AmbushResolution::None,
        0,
        0,
        campaign_segment,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn record_starfighter_outcome_with_ambush(
    runner: &mut Runner,
    mission: StarfighterMission,
    won: bool,
    score: u32,
    final_loadout: SpaceLoadout,
    restock_spent: u32,
    loot_credits: u32,
    fighter_loot_drops: u8,
    neutral_loot_drops: u8,
    ace_killed: bool,
    escaped_to_dxun: bool,
    dark_side_points: u16,
    ambush_resolution: crate::telos_ambush::AmbushResolution,
    contraband_pods: u8,
    frigates_disarmed: u8,
    campaign_segment: Option<SpaceTurretSegment>,
) {
    ensure_globals(runner);
    discover_space_mission(runner, mission);
    let econ_before = galactic_economy(runner);
    let prev_cleared = get_space_mask16(runner, GLOBAL_SPACE_MISSIONS, GLOBAL_SPACE_MISSIONS_HI);
    let first_clear = (prev_cleared & mission.bit()) == 0;
    let is_telos_branch = mission == StarfighterMission::TelosExchangeAmbush
        && ambush_resolution != crate::telos_ambush::AmbushResolution::None;
    if won {
        let mask = prev_cleared | mission.bit();
        set_space_mask16(runner, GLOBAL_SPACE_MISSIONS, GLOBAL_SPACE_MISSIONS_HI, mask);
        let rank = mask.count_ones() as u8;
        set_global(runner, GLOBAL_SPACE_RANK, rank);
        if is_telos_branch {
            crate::telos_ambush::apply_space_resolution(
                runner,
                ambush_resolution,
                contraband_pods,
                frigates_disarmed,
            );
        } else {
            // Full bounty & XP on first clear; modest 35% repeat sortie purse/XP to prevent infinite farming.
            let raw_credits = if escaped_to_dxun {
                mission.reward_credits() / 2
            } else {
                mission.reward_credits()
            };
            let base_credits = if first_clear { raw_credits } else { (raw_credits * 35) / 100 };
            // Exchange Economic Superiority grants +25% bonus syndicate credit dividends!
            let exchange_bonus = if econ_before.dominant_faction() == GalacticFaction::Exchange
                && econ_before.exchange >= 55
            {
                base_credits / 4
            } else {
                0
            };
            let credits = base_credits + exchange_bonus;
            if credits > 0 && adjust_pc_gold(runner, credits as i32) {
                runner.server.summary_events.push((1, credits));
            }
            let mando_xp = if first_clear
                && econ_before.dominant_faction() == GalacticFaction::Mandalorian
                && econ_before.mandalorian >= 55
            {
                250
            } else {
                0
            };
            let base_xp = if first_clear {
                if escaped_to_dxun { 650 } else { 900 }
            } else {
                150
            };
            award_xp(runner, 0, base_xp + mando_xp);

            // Shift Galactic Economic Superiority & G0-T0's Republic Economic Stability Index!
            let (ds, dr, de, dh, dm) = mission.economic_shift_on_win();
            let scale = if escaped_to_dxun { 0.5 } else if first_clear { 1.0 } else { 0.35 };
            let scaled = |v: i16| (v as f32 * scale).round() as i16;
            let next_stab = clamp_econ(econ_before.republic_stability, scaled(ds));
            let next_rep = clamp_econ(econ_before.republic, scaled(dr));
            let next_exc = clamp_econ(econ_before.exchange, scaled(de));
            let next_hut = clamp_econ(econ_before.hutt, scaled(dh));
            let next_mnd = clamp_econ(econ_before.mandalorian, scaled(dm));
            set_global(runner, GLOBAL_REP_STABILITY, next_stab);
            set_global(runner, GLOBAL_ECON_REPUBLIC, next_rep);
            set_global(runner, GLOBAL_ECON_EXCHANGE, next_exc);
            set_global(runner, GLOBAL_ECON_HUTT, next_hut);
            set_global(runner, GLOBAL_ECON_MANDO, next_mnd);
            if first_clear && ds >= 12 && neutral_loot_drops == 0 {
                adjust_goto_influence(runner, 3);
            }
            println!(
                "phase_d: Space Sortie {} ({}, score={score}) -> +{credits} cr, Ace Rank {rank}/9 | Economy: RepStab {next_stab}% (Rep={next_rep} Exc={next_exc} Hut={next_hut} Mnd={next_mnd})",
                if escaped_to_dxun { "ESCAPED TO DXUN" } else { "CLEARED" },
                mission.display_name()
            );
        }
    } else if score > 0 {
        award_xp(runner, 0, 150);
        println!(
            "phase_d: Space Sortie aborted/retreated ({}, score={score}) -> +150 XP flight telemetry",
            mission.display_name()
        );
    } else {
        println!(
            "phase_d: Space Sortie aborted cleanly with 0 score ({}) -> no telemetry XP",
            mission.display_name()
        );
    }
    // Dark-Side piracy against neutral merchants destabilizes Republic commerce & feeds Hutt/Exchange cartels!
    if neutral_loot_drops > 0 || dark_side_points >= 8 {
        let cur = galactic_economy(runner);
        let penalty = (4 + (neutral_loot_drops as i16) * 3).min(14);
        set_global(runner, GLOBAL_REP_STABILITY, clamp_econ(cur.republic_stability, -penalty));
        set_global(runner, GLOBAL_ECON_HUTT, clamp_econ(cur.hutt, penalty));
        set_global(runner, GLOBAL_ECON_EXCHANGE, clamp_econ(cur.exchange, penalty / 2 + 2));
        adjust_goto_influence(runner, -4);
        println!(
            "phase_d: PIRACY ECONOMIC FALLOUT -> Republic Stability -{penalty}%, Hutt/Exchange Black Market surged! (G0-T0 disapproves)"
        );
    }
    let hutt_salvage_bonus = if loot_credits > 0
        && econ_before.dominant_faction() == GalacticFaction::HuttCartel
        && econ_before.hutt >= 55
    {
        (loot_credits * 35) / 100
    } else {
        0
    };
    let total_loot = loot_credits + hutt_salvage_bonus;
    if total_loot > 0 && adjust_pc_gold(runner, total_loot as i32) {
        runner.server.summary_events.push((1, total_loot));
        println!("space_combat: Salvaged +{total_loot} Republic credits from space wreckage");
    }
    // Grant real retail KOTOR II salvage items + SPECIAL NAMED ACE LOOT to the Exile's inventory!
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        const FIGHTER_LOOT_POOL: [&str; 4] = [
            "g_i_parts01",
            "g_i_progspike01",
            "g_i_medeqpmnt01",
            "g_i_secspike01",
        ];
        const NEUTRAL_LOOT_POOL: [&str; 4] = [
            "u_a_over_02",
            "g_i_medeqpmnt02",
            "g_i_upgrade003",
            "g_i_secspike02",
        ];
        for i in 0..fighter_loot_drops.min(6) {
            let tpl = FIGHTER_LOOT_POOL[i as usize % FIGHTER_LOOT_POOL.len()];
            let _ = runner.engine_call(
                "CreateItemOnObject",
                &[Value::String(tpl.to_string()), Value::Object(exile), Value::Int(1), Value::Int(0)],
                exile,
            );
        }
        for i in 0..neutral_loot_drops.min(6) {
            let tpl = NEUTRAL_LOOT_POOL[i as usize % NEUTRAL_LOOT_POOL.len()];
            let _ = runner.engine_call(
                "CreateItemOnObject",
                &[Value::String(tpl.to_string()), Value::Object(exile), Value::Int(1), Value::Int(0)],
                exile,
            );
        }
        // Special Named Ace Pilot Unique Loot Drop -- granted once on first mission clear to prevent item duplication!
        if ace_killed && first_clear {
            let ace_gear: [&str; 2] = match mission {
                StarfighterMission::OnderonBlockade => ["a_gloves_20", "u_a_over_20"],
                StarfighterMission::PeragusDebris => ["a_gloves_14", "u_a_over_12"],
                StarfighterMission::NarShaddaaConvoy => ["e_imp3_05", "u_a_over_16"],
                StarfighterMission::UnknownRegionsVanguard => ["a_gloves_28", "u_a_over_28"],
                StarfighterMission::DxunMandalorianRaid => ["a_gloves_24", "u_a_over_24"],
                StarfighterMission::NalHuttaYachtHeist => ["e_imp3_08", "u_a_over_22"],
                StarfighterMission::ExchangeShadowFleet => ["a_gloves_26", "u_a_over_26"],
                StarfighterMission::RepublicConvoyEscort => ["a_gloves_22", "u_a_over_22"],
                StarfighterMission::TelosExchangeAmbush => ["a_gloves_20", "u_a_over_20"],
            };
            for tpl in ace_gear {
                let _ = runner.engine_call(
                    "CreateItemOnObject",
                    &[Value::String(tpl.to_string()), Value::Object(exile), Value::Int(1), Value::Int(0)],
                    exile,
                );
            }
            award_xp(runner, 0, 500);
            println!(
                "space_combat: NAMED ACE SPLASHED! Awarded special KOTOR II Ace gear ({}, {}) + 500 XP!",
                ace_gear[0], ace_gear[1]
            );
        }
        // Apply authentic KOTOR II Dark Side alignment shift (`ALIGNMENT_DARK = 3`) for attacking neutral ships!
        if dark_side_points > 0 {
            ensure_number_global(runner, "G_PC_Light_Total");
            ensure_number_global(runner, "G_PC_Dark_Total");
            let _ = runner.engine_call(
                "AdjustAlignment",
                &[
                    Value::Object(exile),
                    Value::Int(3), // ALIGNMENT_DARK
                    Value::Int(dark_side_points as i32),
                    Value::Int(0),
                ],
                exile,
            );
            let _ = crate::faction_bridge::adjust_rep_no_econ_echo(
                runner,
                crate::faction_bridge::FactionId::Republic,
                -5,
                "Fired on Neutral Civilian Vessels",
            );
            let _ = crate::faction_bridge::adjust_rep_no_econ_echo(
                runner,
                crate::faction_bridge::FactionId::Tsf,
                -4,
                "Violated Republic Space-Lane Neutrality",
            );
            println!(
                "space_combat: DARK SIDE POINTS GAINED (+{dark_side_points}) for attacking neutral vessels!"
            );
        }
    }
    if restock_spent > 0 {
        let deduct = restock_spent.min(pc_gold(runner)) as i32;
        if deduct > 0 {
            let _ = adjust_pc_gold(runner, -deduct);
            println!("phase_d: Ordnance Bay post-engagement restock (-{deduct} cr)");
        }
    }
    persist_space_magazines(runner, final_loadout);
    let _ = crate::faction_bridge::poll_and_sync(runner);
    register_dialogues(runner);

    // Advance the exact retail KOTOR II campaign transition ONLY on victory (`won == true`) when
    // replacing `421dxn` or `505ond` (defeat/abort stays in module / allows retry instead of skipping!).
    if won
        && let Some(seg) = campaign_segment
    {
        let caller = crate::disturbances::exile_pc(runner).unwrap_or(0);
        let (dest, wp, mov1, mov2) = match seg {
            SpaceTurretSegment::DxunApproach421 => {
                // Match retail `a_dxun_cs(3)` so Onderon orbital combat flows DIRECTLY out of our
                // cinema fade-to-black into the existing retail cinematics:
                //   1. `OndScn03.bik` -- Ebon Hawk escapes Onderon orbit & dives for Dxun!
                //   2. `OndMov03.bik` -- Ebon Hawk swoops low over Dxun jungle & lands!
                // Then `003EBO` loads with Dxun jungle exterior (`003EBO_BACKGROUND = 4`,
                // `003EBO_RETURN_DEST = 4`, `401DXN_STARTED = 3` so `attond` does NOT replay)
                // and launches canonical post-landing `ond_rece.dlg`!
                set_bool_global(runner, "421DXN_Turret_Done", false);
                set_global(runner, "421DXN_Dead_Enemies", if won { 8 } else { 4 });
                set_global(runner, "401DXN_STARTED", 3);
                set_global(runner, "003EBO_BACKGROUND", 4);
                set_global(runner, "003EBO_RETURN_DEST", 4);
                PENDING_DXUN_POSTLAND_DLG.store(true, Ordering::SeqCst);
                ("003EBO", "", "OndScn03", "OndMov03")
            }
            SpaceTurretSegment::OnderonSkies505 => {
                set_bool_global(runner, "505OND_Turret_Done", false);
                set_global(runner, "505OND_Dead_Enemies", if won { 10 } else { 5 });
                ("504OND", "From_505OND", "", "")
            }
        };
        println!(
            "space_combat: Campaign space segment {:?} complete (won={won}) -> StartNewModule({dest}, {wp}, movies=[{mov1}, {mov2}])",
            seg
        );
        let _ = runner.engine_call(
            "StartNewModule",
            &[
                Value::String(dest.to_string()),
                Value::String(wp.to_string()),
                Value::String(mov1.to_string()),
                Value::String(mov2.to_string()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
            ],
            caller,
        );
    }
}

fn upgrade_part(runner: &mut Runner, global: &str, base_cost: i32) {
    ensure_globals(runner);
    let tier = get_global(runner, global);
    if tier >= 3 {
        return;
    }
    let mult = if matches!(global, GLOBAL_SPACE_TURR | GLOBAL_SPACE_SHLD | GLOBAL_SPACE_ENG | GLOBAL_SPACE_AVION) {
        galactic_economy(runner).upgrade_cost_mult()
    } else {
        1.0
    };
    let cost = ((base_cost * (tier as i32 + 1)) as f32 * mult).round() as i32;
    if adjust_pc_gold(runner, -cost) {
        set_global(runner, global, tier + 1);
        println!("phase_d: Upgraded {global} -> Tier {} (-{cost} cr)", tier + 1);
    }
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

fn start_conversation(runner: &mut Runner, self_object: u32, dlg_resref: &str) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(self_object, "ActionStartConversation", &args, None);
}

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name == S_OBJ_EXIT_USE {
        return_from_swoop_paddock(runner, self_object);
        return true;
    }
    let dlg = match name {
        S_OBJ_SWOOP_USE => DLG_SWOOP_GARAGE,
        S_OBJ_BIKE_USE => DLG_SWOOP_BIKE,
        S_OBJ_FLIGHT_USE => DLG_FLIGHT_DECK,
        _ => return false,
    };
    register_dialogues(runner);
    start_conversation(runner, self_object, dlg);
    true
}

fn return_from_swoop_paddock(runner: &mut Runner, caller: u32) {
    let m = active_module_lower(runner);
    let (dest, wp) = match m.as_str() {
        "211tel" => ("207tel", "211TEL_Swoop_Return"),
        "371nar" => ("301nar", "from_371"),
        "510ond" => ("503ond", "From_510OND"),
        _ => ("207tel", ""),
    };
    let _ = runner.engine_call(
        "StartNewModule",
        &[
            Value::String(dest.to_string()),
            Value::String(wp.to_string()),
            Value::String(String::new()),
            Value::String(String::new()),
            Value::String(String::new()),
            Value::String(String::new()),
            Value::String(String::new()),
            Value::String(String::new()),
        ],
        caller,
    );
}

fn open_paddock_store(runner: &mut Runner, owner: u32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let Some(store_id) = find_store_by_tag(runner, TAG_SWOOP_STORE.as_bytes()) else {
        return;
    };
    let _ = runner.engine_call(
        "OpenStore",
        &[Value::Object(store_id), Value::Object(pc), Value::Int(0), Value::Int(0)],
        owner,
    );
}

fn current_module_track(runner: &Runner) -> SwoopTrack {
    SwoopTrack::from_name(&active_module_lower(runner)).unwrap_or(SwoopTrack::TelosOrbital)
}

fn launch_swoop_for_runner(runner: &Runner, track: SwoopTrack, league: SwoopLeague) {
    let best_cs = player_best_time_s(runner, track)
        .map_or(0, |t| (t * 100.0).round() as u32);
    set_pending_swoop_board(swoop_leaderboard_snapshot(runner, track));
    queue_arcade_launch(ArcadeLaunch::Swoop {
        track,
        league,
        build: current_swoop_build(runner),
        best_cs,
        master_unlocked: is_master_unlocked(runner, track),
        apex_unlocked: is_apex_unlocked(runner),
    });
}

pub fn has_phase_d_swoop_payout(runner: &Runner, track: SwoopTrack) -> bool {
    let tier_global = match track {
        SwoopTrack::TelosOrbital => GLOBAL_SWOOP_TIER_TEL,
        SwoopTrack::NarShaddaaGrandPrix => GLOBAL_SWOOP_TIER_NAR,
        SwoopTrack::OnderonColiseum => GLOBAL_SWOOP_TIER_OND,
        SwoopTrack::DantooineTriOval => GLOBAL_SWOOP_TIER_DAN,
    };
    get_global(runner, tier_global) > 0
        || (get_global(runner, GLOBAL_SWOOP_WINS) & track.bit()) != 0
        || (get_global(runner, GLOBAL_SWOOP_MASTER) & track.bit()) != 0
        || (get_global(runner, GLOBAL_SWOOP_APEX) & track.bit()) != 0
}

fn vanilla_swoop_master_track(module: &str, tag: &[u8]) -> Option<SwoopTrack> {
    if module == "207tel" && tag.eq_ignore_ascii_case(b"SwoopMC") {
        Some(SwoopTrack::TelosOrbital)
    } else if module == "301nar" && tag.eq_ignore_ascii_case(b"Modo") {
        Some(SwoopTrack::NarShaddaaGrandPrix)
    } else if module == "503ond" && tag.eq_ignore_ascii_case(b"qimtiq") {
        Some(SwoopTrack::OnderonColiseum)
    } else {
        None
    }
}

/// Prevents vanilla hub Swoop Race Masters (`207tel` `SwoopMC`, `301nar` `Modo`, `503ond` `qimtiq`)
/// from paying duplicate credit prizes after Phase D has already paid the track purse inside the
/// pit bay, while preserving champion congratulations, track records, free re-entry, and quests.
fn sync_vanilla_swoop_master_payout_guards(runner: &mut Runner, module: &str) {
    if module == "207tel"
        && has_phase_d_swoop_payout(runner, SwoopTrack::TelosOrbital)
        && let Some(mc_id) = find_creature_by_tag(runner, b"SwoopMC")
    {
        // `207swpmc.dlg` E[34] gates R[34] ("What's my prize?" -> E[36] `a_givecredits(500)`) on
        // `c_local_set(36, Not=1)`. Marking local bool 36 already claimed keeps Champion greeting,
        // track records, and waived re-entry fee 100% intact without double-paying 500 credits.
        let _ = runner.engine_call(
            "SetLocalBoolean",
            &[Value::Object(mc_id), Value::Int(36), Value::Int(1)],
            mc_id,
        );
    }
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    if name == "a_givecredits" {
        let module = active_module_lower(runner);
        if let Some(tag) = runner.creature_of(owner).map(|c| c.data.object.tag.clone())
            && let Some(track) = vanilla_swoop_master_track(&module, &tag)
            && has_phase_d_swoop_payout(runner, track)
        {
            println!(
                "phase_d: suppressed duplicate vanilla swoop credit payout from {} in {} (already paid in Phase D)",
                String::from_utf8_lossy(&tag),
                module
            );
            return Some(None);
        }
        return None;
    }
    match name {
        S_SWP_OPEN_SHOP => {
            open_paddock_store(runner, owner);
            Some(None)
        }
        S_SWP_LEAVE_HUB => {
            return_from_swoop_paddock(runner, owner);
            Some(None)
        }
        S_SWP_GO_HERE => {
            launch_swoop_for_runner(runner, current_module_track(runner), SwoopLeague::Standard);
            Some(None)
        }
        S_SWP_GO_MHERE => {
            launch_swoop_for_runner(runner, current_module_track(runner), SwoopLeague::Master);
            Some(None)
        }
        S_SWP_GO_AHERE => {
            launch_swoop_for_runner(runner, current_module_track(runner), SwoopLeague::Apex);
            Some(None)
        }
        S_SWP_MSTR_HERE => {
            let track = current_module_track(runner);
            Some(Some(i32::from(is_master_unlocked(runner, track))))
        }
        S_SWP_MSTR_ANY => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_WINS) != 0))),
        S_SWP_MSTR_TEL => Some(Some(i32::from(is_master_unlocked(runner, SwoopTrack::TelosOrbital)))),
        S_SWP_MSTR_DAN => Some(Some(i32::from(is_master_unlocked(runner, SwoopTrack::DantooineTriOval)))),
        S_SWP_MSTR_OND => Some(Some(i32::from(is_master_unlocked(runner, SwoopTrack::OnderonColiseum)))),
        S_SWP_MSTR_NAR => Some(Some(i32::from(is_master_unlocked(runner, SwoopTrack::NarShaddaaGrandPrix)))),
        S_SWP_MSTR_CLR => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_MASTER) != 0))),
        S_SWP_APEX_OK => Some(Some(i32::from(is_apex_unlocked(runner)))),
        S_SWP_MET_TEL => Some(Some(i32::from((get_global(runner, GLOBAL_SWOOP_MET) & 1) != 0))),
        S_SWP_MET_NAR => Some(Some(i32::from((get_global(runner, GLOBAL_SWOOP_MET) & 2) != 0))),
        S_SWP_MET_OND => Some(Some(i32::from((get_global(runner, GLOBAL_SWOOP_MET) & 4) != 0))),
        S_SWP_SET_TEL => {
            let m = get_global(runner, GLOBAL_SWOOP_MET) | 1;
            set_global(runner, GLOBAL_SWOOP_MET, m);
            Some(None)
        }
        S_SWP_SET_NAR => {
            let m = get_global(runner, GLOBAL_SWOOP_MET) | 2;
            set_global(runner, GLOBAL_SWOOP_MET, m);
            Some(None)
        }
        S_SWP_SET_OND => {
            let m = get_global(runner, GLOBAL_SWOOP_MET) | 4;
            set_global(runner, GLOBAL_SWOOP_MET, m);
            Some(None)
        }
        S_SWP_TEL_GE1 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 1))),
        S_SWP_TEL_GE2 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 2))),
        S_SWP_TEL_GE3 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 3))),
        S_SWP_TEL_CHMP_F => {
            let beat_champ = get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 3;
            let pc_female = crate::disturbances::exile_pc(runner)
                .and_then(|id| runner.creature_of(id))
                .is_some_and(|c| c.data.stats.gender == 1);
            Some(Some(i32::from(beat_champ && pc_female)))
        }
        S_SWP_NAR_GE1 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_NAR) >= 1))),
        S_SWP_NAR_GE2 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_NAR) >= 2))),
        S_SWP_NAR_GE3 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_NAR) >= 3))),
        S_SWP_OND_GE1 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_OND) >= 1))),
        S_SWP_OND_GE2 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_OND) >= 2))),
        S_SWP_OND_GE3 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_OND) >= 3))),
        S_SWP_IS_CHMP => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_CUP) >= 1))),
        S_SWP_CAN_B1 => Some(Some(i32::from(
            get_global(runner, GLOBAL_SWOOP_BIKE) < 1 && pc_gold(runner) >= 1200,
        ))),
        S_SWP_CAN_B2 => Some(Some(i32::from(
            get_global(runner, GLOBAL_SWOOP_BIKE) < 2 && pc_gold(runner) >= 3000,
        ))),
        S_SWP_BUY_B1 => {
            if get_global(runner, GLOBAL_SWOOP_BIKE) < 1 && adjust_pc_gold(runner, -1200) {
                set_global(runner, GLOBAL_SWOOP_BIKE, 1);
            }
            Some(None)
        }
        S_SWP_BUY_B2 => {
            if get_global(runner, GLOBAL_SWOOP_BIKE) < 2 && adjust_pc_gold(runner, -3000) {
                set_global(runner, GLOBAL_SWOOP_BIKE, 2);
            }
            Some(None)
        }
        S_SWP_UP_ENG => {
            upgrade_part(runner, GLOBAL_SWOOP_ENG, 450);
            Some(None)
        }
        S_SWP_UP_THR => {
            upgrade_part(runner, GLOBAL_SWOOP_THR, 400);
            Some(None)
        }
        S_SWP_UP_GYR => {
            upgrade_part(runner, GLOBAL_SWOOP_GYRO, 350);
            Some(None)
        }
        S_SWP_UP_VAN => {
            upgrade_part(runner, GLOBAL_SWOOP_VANE, 350);
            Some(None)
        }
        S_SWP_PNT_0 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 0);
            Some(None)
        }
        S_SWP_PNT_1 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 1);
            Some(None)
        }
        S_SWP_PNT_2 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 2);
            Some(None)
        }
        S_SWP_PNT_3 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 3);
            Some(None)
        }
        S_SWP_PNT_4 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 4);
            Some(None)
        }
        S_SWP_GO_TEL => {
            launch_swoop_for_runner(runner, SwoopTrack::TelosOrbital, SwoopLeague::Standard);
            Some(None)
        }
        S_SWP_GO_DAN => {
            launch_swoop_for_runner(runner, SwoopTrack::DantooineTriOval, SwoopLeague::Standard);
            Some(None)
        }
        S_SWP_GO_OND => {
            launch_swoop_for_runner(runner, SwoopTrack::OnderonColiseum, SwoopLeague::Standard);
            Some(None)
        }
        S_SWP_GO_NAR => {
            launch_swoop_for_runner(runner, SwoopTrack::NarShaddaaGrandPrix, SwoopLeague::Standard);
            Some(None)
        }
        S_SWP_GO_MTEL => {
            launch_swoop_for_runner(runner, SwoopTrack::TelosOrbital, SwoopLeague::Master);
            Some(None)
        }
        S_SWP_GO_MDAN => {
            launch_swoop_for_runner(runner, SwoopTrack::DantooineTriOval, SwoopLeague::Master);
            Some(None)
        }
        S_SWP_GO_MOND => {
            launch_swoop_for_runner(runner, SwoopTrack::OnderonColiseum, SwoopLeague::Master);
            Some(None)
        }
        S_SWP_GO_MNAR => {
            launch_swoop_for_runner(runner, SwoopTrack::NarShaddaaGrandPrix, SwoopLeague::Master);
            Some(None)
        }
        S_SWP_GO_ATEL => {
            launch_swoop_for_runner(runner, SwoopTrack::TelosOrbital, SwoopLeague::Apex);
            Some(None)
        }
        S_SWP_GO_ADAN => {
            launch_swoop_for_runner(runner, SwoopTrack::DantooineTriOval, SwoopLeague::Apex);
            Some(None)
        }
        S_SWP_GO_AOND => {
            launch_swoop_for_runner(runner, SwoopTrack::OnderonColiseum, SwoopLeague::Apex);
            Some(None)
        }
        S_SWP_GO_ANAR => {
            launch_swoop_for_runner(runner, SwoopTrack::NarShaddaaGrandPrix, SwoopLeague::Apex);
            Some(None)
        }
        S_SPC_GO_PER => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::PeragusDebris,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_NAR => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::NarShaddaaConvoy,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_OND => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::OnderonBlockade,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_UNK => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::UnknownRegionsVanguard,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_DXN => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::DxunMandalorianRaid,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_HUT => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::NalHuttaYachtHeist,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_EXC => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::ExchangeShadowFleet,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_REP => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::RepublicConvoyEscort,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_GO_TEL => {
            ensure_globals(runner);
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::TelosExchangeAmbush,
                loadout: current_space_loadout(runner),
                campaign_segment: None,
            });
            Some(None)
        }
        S_SPC_RST_ALL | S_SPC_RST_CMSL | S_SPC_RST_PTOR | S_SPC_RST_CLST | S_SPC_RST_FLAR => {
            ensure_globals(runner);
            let mut l = current_space_loadout(runner);
            l.reset_magazines();
            persist_space_magazines(runner, l);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_UP_TURR => {
            upgrade_part(runner, GLOBAL_SPACE_TURR, 600);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_UP_SHLD => {
            upgrade_part(runner, GLOBAL_SPACE_SHLD, 550);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_UP_ENG => {
            upgrade_part(runner, GLOBAL_SPACE_ENG, 500);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_UP_AVION => {
            upgrade_part(runner, GLOBAL_SPACE_AVION, 550);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_BUY_QAAM => {
            ensure_globals(runner);
            let mask = get_global(runner, GLOBAL_SPACE_SPW);
            let cost = ((COST_SPW_QAAM as f32) * galactic_economy(runner).upgrade_cost_mult()).round() as u32;
            if (mask & SPW_BIT_QAAM) == 0 && pc_gold(runner) >= cost && adjust_pc_gold(runner, -(cost as i32)) {
                set_global(runner, GLOBAL_SPACE_SPW, mask | SPW_BIT_QAAM);
                register_dialogues(runner);
            }
            Some(None)
        }
        S_SPC_BUY_ION => {
            ensure_globals(runner);
            let mask = get_global(runner, GLOBAL_SPACE_SPW);
            let cost = ((COST_SPW_ION_PULSE as f32) * galactic_economy(runner).upgrade_cost_mult()).round() as u32;
            if (mask & SPW_BIT_ION_PULSE) == 0 && pc_gold(runner) >= cost && adjust_pc_gold(runner, -(cost as i32)) {
                set_global(runner, GLOBAL_SPACE_SPW, mask | SPW_BIT_ION_PULSE);
                register_dialogues(runner);
            }
            Some(None)
        }
        S_SPC_G0T0_CLM => {
            unlock_galactic_economy(runner);
            let _ = claim_goto_stabilization_dividend(runner);
            let _ = discover_space_mission(runner, StarfighterMission::ExchangeShadowFleet);
            let _ = discover_space_mission(runner, StarfighterMission::UnknownRegionsVanguard);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_G0T0_INTRO => {
            unlock_galactic_economy(runner);
            let _ = discover_space_mission(runner, StarfighterMission::ExchangeShadowFleet);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_MANDO_INTRO => {
            unlock_mandalorian_space_trials(runner);
            let _ = discover_space_mission(runner, StarfighterMission::DxunMandalorianRaid);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_DISC_TEL => {
            let _ = discover_space_mission(runner, StarfighterMission::PeragusDebris);
            let _ = discover_space_mission(runner, StarfighterMission::TelosExchangeAmbush);
            let _ = discover_space_mission(runner, StarfighterMission::RepublicConvoyEscort);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_DISC_NAR => {
            let _ = discover_space_mission(runner, StarfighterMission::NarShaddaaConvoy);
            let _ = discover_space_mission(runner, StarfighterMission::NalHuttaYachtHeist);
            let _ = discover_space_mission(runner, StarfighterMission::ExchangeShadowFleet);
            register_dialogues(runner);
            Some(None)
        }
        S_SPC_DISC_OND => {
            let _ = discover_space_mission(runner, StarfighterMission::OnderonBlockade);
            let _ = discover_space_mission(runner, StarfighterMission::DxunMandalorianRaid);
            register_dialogues(runner);
            Some(None)
        }
        S_SWP_UP_ANY => Some(Some(i32::from(any_active_rival_upset(runner).is_some()))),
        S_SWP_UP_HERE => {
            let track = current_module_track(runner);
            Some(Some(i32::from(active_rival_upset(runner, track).is_some())))
        }
        S_HN_SWP_CUP => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_CUP) >= 1))),
        S_HN_SWP_UPSET => Some(Some(i32::from(any_active_rival_upset(runner).is_some()))),
        S_HN_SPC_ACE => Some(Some(i32::from(get_global(runner, GLOBAL_SPACE_RANK) >= 1))),
        S_HN_SPC_ECON => Some(Some(i32::from(get_global(runner, GLOBAL_SPACE_RANK) >= 1))),
        _ => None,
    }
}

// --- Entity Spawners --------------------------------------------------------------------------------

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

fn find_store_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Store(s)) if s.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn spawn_paddock_store(runner: &mut Runner, display_name: &str, pos: [f32; 3], items: &[&str]) -> u32 {
    if let Some(existing) = find_store_by_tag(runner, TAG_SWOOP_STORE.as_bytes()) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut st = tsl_world::Store::new(id);
    st.object.tag = TAG_SWOOP_STORE.as_bytes().to_vec();
    st.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    st.object.set_position(pos.map(f32::to_bits), false);
    st.mark_up = 100;
    st.mark_down = 25;
    st.buy_sell_flag = 3;
    for tpl in items {
        let item_id = runner.server.ids.allocate(false);
        let mut item = tsl_world::Item::new(item_id);
        let name = resref16(tpl);
        let (loaded, _) = tsl_world::git::load_item_template(
            &mut item,
            &name,
            &mut runner.server.ids,
            &runner.server.resman,
            &tsl_world::NoTalk,
            &runner.server.rules,
        );
        if loaded {
            item.flags |= tsl_world::item::flags::IDENTIFIED | 0x4;
            item.stack_size = item.stack_size.max(1);
            st.inventory.push(item);
        } else {
            item.object.tag = tpl.as_bytes().to_vec();
            item.flags |= tsl_world::item::flags::IDENTIFIED | 0x4;
            item.stack_size = 1;
            st.inventory.push(item);
        }
    }
    runner.server.module.tags.add(&st.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        st.object.area = area.header.id;
        area.objects.insert(id, Thing::Store(Box::new(st)));
        area.add_to_list(id);
    }
    id.0
}

#[allow(clippy::too_many_arguments)]
fn spawn_paddock_deck(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    pos: [f32; 3],
) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        if !template.is_empty()
            && let Some(Thing::Placeable(p)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && (p.template[0] == 0
                || (template.starts_with("pr_pit_") && !p.template.starts_with(b"pr_pit_")))
        {
            p.template = resref16(template);
        }
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_CRATE;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object.set_orientation([0.0f32.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits()]);
    p.bearing = 0.0f32.to_bits();
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 0;
    p.has_inventory = 0;
    p.is_static = 1;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    for slot in &mut p.scripts {
        slot.clear();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    (id.0, true)
}

#[allow(clippy::too_many_arguments)]
fn spawn_alien_npc(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    appearance: u16,
    dlg: &str,
    pos: [f32; 3],
    yaw: f32,
) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object.set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = 160;
    c.object.current_hp = 160;
    c.current_hit_points_read = 160;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6;
    c.stats.gender = if matches!(appearance, APP_TWILEK_CHAMP_TEL | APP_TWILEK_CHAMP_NAR) {
        1
    } else {
        0
    };
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.object.plot = 1;
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    c.stats.head = 1; // Safe for modeltype=B aliens (e.g. Twi'lek) and ignored by full-body aliens.
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg);
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = 6;
    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[7] = b"k_hen_dialogue01".to_vec();
    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

fn snap_party_to_paddock(runner: &mut Runner, center: [f32; 3]) {
    let [cx, cy, z] = center;
    let party: Vec<u32> = runner.server.party.creatures.clone();
    let offsets: [[f32; 2]; 3] = [[2.4, -8.2], [0.8, -9.8], [4.0, -9.6]];
    for (idx, cid) in party.into_iter().enumerate() {
        let needs_snap = runner
            .creature_of(cid)
            .is_some_and(|c| (c.data.object.position()[2] - z).abs() > 1.2);
        if needs_snap {
            let [ox, oy] = offsets[idx.min(2)];
            let dst = [cx + ox, cy + oy, z];
            if let Some(area) = runner.server.area.as_mut() {
                area.set_position(ObjectId(cid), dst.map(f32::to_bits), true);
                if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(cid)) {
                    c.data
                        .object
                        .set_orientation([(-0.22f32).to_bits(), 0.975f32.to_bits(), 0.0f32.to_bits()]);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_placeable_app(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    appearance: u32,
    dlg: &str,
    use_script: &str,
    pos: [f32; 3],
    bearing_rad: f32,
    is_static: u32,
) -> (u32, bool) {
    // Overhead ceiling monitors (`pr_swp_mn1/mn2`) hang 3.25 m above the floor and must not block walking!
    let skip_pwk = tag.starts_with(b"pr_swp_mn");
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        if !template.is_empty()
            && let Some(Thing::Placeable(p)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && (p.template[0] == 0
                || (template.starts_with("pr_pit_") && !p.template.starts_with(b"pr_pit_")))
        {
            p.template = resref16(template);
        }
        if !skip_pwk {
            let s = &mut runner.server;
            if let Some(area) = s.area.as_mut() {
                let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
                area.ensure_placeable_collision(ObjectId(existing), &s.rules, &files);
            }
        }
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = appearance;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object
        .set_orientation([-bearing_rad.sin(), bearing_rad.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = u32::from(is_static == 0);
    p.has_inventory = 0;
    p.is_static = is_static;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = resref16(dlg);
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !use_script.is_empty() {
        p.scripts[12] = use_script.as_bytes().to_vec();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    let s = &mut runner.server;
    if let Some(area) = s.area.as_mut() {
        if skip_pwk {
            p.object.area = area.header.id;
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
        } else {
            let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
            area.place_placeable(p, &s.rules, &files);
        }
    }
    (id.0, true)
}

#[allow(clippy::too_many_arguments)]
fn spawn_placeable(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    dlg: &str,
    use_script: &str,
    pos: [f32; 3],
    bearing_rad: f32,
) -> (u32, bool) {
    // Always use authentic KOTOR II `placeables.2da` Swoop Bike (`PLC_SwpBike1`) & Dark Terminal
    // (`PLC_InfoTerm_b`) instead of procedural placeholder geometry!
    let (resolved_tpl, appearance) = if tag.eq_ignore_ascii_case(TAG_SWOOP_RACER) {
        ("", PLC_APP_SWOOP_BIKE_1)
    } else if tag.eq_ignore_ascii_case(TAG_SWOOP_KIOSK) {
        ("", PLC_APP_INFO_DARK)
    } else {
        (template, PLC_APP_COMP_PANEL)
    };
    spawn_placeable_app(
        runner,
        tag,
        resolved_tpl,
        display_name,
        appearance,
        dlg,
        use_script,
        pos,
        bearing_rad,
        0,
    )
}

fn spawn_rixx(runner: &mut Runner, pos: [f32; 3], yaw: f32) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, TAG_SWOOP_RIXX) {
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && c.data.object.current_hp <= 0
        {
            c.data.object.max_hp = 180;
            c.data.object.current_hp = 180;
            c.data.current_hit_points_read = 180;
        }
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = TAG_SWOOP_RIXX.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = 180;
    c.object.current_hp = 180;
    c.current_hit_points_read = 180;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Rixx 'Redline' Vorn".to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6;
    c.stats.gender = 0;
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.object.plot = 1;
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.stats.appearance_type = APP_RIXX_VORN;
    c.appearance.appearance_type = APP_RIXX_VORN;
    c.stats.head = 1; // Critical modeltype=B head-attachment invariant!
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(DLG_SWOOP_GARAGE);
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = 8;
    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[7] = b"k_hen_dialogue01".to_vec();
    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let garage_dlg = build_swoop_garage_dlg_for(runner);
    let tel_upset = active_rival_upset(runner, SwoopTrack::TelosOrbital)
        .map(|a| format!("{MARSHAL_TEL_UPSET_SPOKEN}\n\n{}", a.headline))
        .unwrap_or_else(|| MARSHAL_TEL_UPSET_SPOKEN.to_string());
    let nar_upset = active_rival_upset(runner, SwoopTrack::NarShaddaaGrandPrix)
        .map(|a| format!("{MARSHAL_NAR_UPSET_SPOKEN}\n\n{}", a.headline))
        .unwrap_or_else(|| MARSHAL_NAR_UPSET_SPOKEN.to_string());
    let ond_upset = active_rival_upset(runner, SwoopTrack::OnderonColiseum)
        .map(|a| format!("{MARSHAL_OND_UPSET_SPOKEN}\n\n{}", a.headline))
        .unwrap_or_else(|| MARSHAL_OND_UPSET_SPOKEN.to_string());
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_SWOOP_GARAGE, garage_dlg);
    d.register_custom_dlg(DLG_SWOOP_BIKE, build_swoop_bike_dlg());
    d.register_custom_dlg(DLG_MECH_TEL, build_mechanic_dlg(
        S_SWP_MET_TEL, S_SWP_SET_TEL,
        // Authentic KOTOR II Quarren alienese VO (`StreamVoice/avo/_Quar*`)!
        ("avo_quarangs1", "avo_quarcmntm1", "avo_quarcmntl1"),
        "avo_quarquess1", "avo_quarcmnts1", "avo_quarcmntm2", "avo_quarcmnts2",
        (
            "Hold everything, spacer -- pop that side cowling back up!",
            "Look at that intake manifold. That's a custom prototype accelerator -- never seen anything quite like it.",
            "Very unusual custom work. Top of the line eight years ago, though there are newer, faster aftermarket parts on the market now. Want me to tune her up?",
        ),
        "What else do you need?",
        "Pull her onto the Telos lift. Pick what you want bolted on -- modern coils, ion thrusters, drift gyros, or repulsor vanes.",
        "Bolts torqued and plasma lines bled. Keep her pinned in Gear 5 through the banked turn!",
    ));
    d.register_custom_dlg(DLG_MECH_NAR, build_mechanic_dlg(
        S_SWP_MET_NAR, S_SWP_SET_NAR,
        // Authentic KOTOR II Trandoshan alienese VO (`StreamVoice/avo/_Trod*`)!
        ("avo_trodgrets1", "avo_trodcmntm1", "avo_trodcmntl1"),
        "avo_trodcmnts1", "avo_trodcmnts2", "avo_trodcmntm2", "avo_trodcmnts3",
        (
            "Hsssk... step back from the cowling, outsider.",
            "Where did you get this custom prototype accelerator? No Hutt-sector tuner built a manifold this clean.",
            "Top of the line eight years ago -- rare custom work. Still hums sharp, though newer black-market coils and thrusters will push her much harder. Want upgrades?",
        ),
        "What else do you need?",
        "Hsssk -- show me what you want swapped on the Ebon Hawk's swoop: coils, illegal afterburners, drift gyros, or fresh paint.",
        "Done. Drift hard into the sweeping turn, hold high gear, and watch the odds boards melt!",
    ));
    d.register_custom_dlg(DLG_MECH_OND, build_mechanic_dlg(
        S_SWP_MET_OND, S_SWP_SET_OND,
        // Authentic KOTOR II Ithorian alienese VO (`StreamVoice/avo/_Itho*`)!
        ("avo_ithogrets1", "avo_ithocmntm1", "avo_ithocmntl1"),
        "avo_ithoquess1", "avo_ithocmnts1", "avo_ithocmntm2", "avo_ithocmnts2",
        (
            "Wait a moment, traveler... may I inspect your swoop bike's core?",
            "Remarkable. The harmonic hum inside comes from an unusual custom prototype accelerator -- a true artisan build.",
            "It would have been top of the line eight years ago. Newer aftermarket coils and skyway gyros have since surpassed it, however. Shall I fit modern components?",
        ),
        "What else do you need?",
        "Your swoop rests safely in the pit cradle. Choose which modern parts to pair with your custom frame.",
        "Balanced to the millimeter. Hold fifth gear out of the banked skyway turn and let her fly.",
    ));
    d.register_custom_dlg(DLG_MERCH_TEL, build_merchant_dlg(
        "avo_sullgrets1", "avo_sullhapym1",
        "Heh-heh! Nice swoop bike you rolled into the pit bay -- that's a really nice accelerator under the hood! Must be custom. I'm Nien-Ra, Telos pit-bay parts dealer. Need stims, pilot gear, or repair kits?",
        "Smart racer always packs spare repair kits and adrenaline stims. Have a look at my bench!",
        S_SPC_DISC_TEL,
        "Word from Citadel Traffic Control: Sith scavengers are picking off fuel rigs in the Peragus Debris Belt, and raiders just hit a Republic Swiftsure convoy on the Corellian Spine! I uploaded both Space Contract beacons straight to the Ebon Hawk's Galaxy Map.",
    ));
    d.register_custom_dlg(DLG_MERCH_NAR, build_merchant_dlg(
        "avo_durogrets1", "avo_durocmntm1",
        "Whoa -- easy on the throttle, friend! That's a seriously nice custom accelerator on your Ebon Hawk bike. Name's Kaelo-Vin. Want to browse pilot gear, shields, and pit-bay supplies?",
        "Step right up -- finest pilot gear and salvage parts in the Nar Shaddaa pit bay!",
        S_SPC_DISC_NAR,
        "Keep it quiet, pilot -- three fat orbital contracts just hit the Smuggler's Moon wires: an IGBC Convoy run, a gilded Hutt Minstrel Yacht slipping past customs, and G0-T0's stealth Vision shadow fleet! Uploaded all three vectors to your Galaxy Map.",
    ));
    d.register_custom_dlg(DLG_MERCH_OND, build_merchant_dlg(
        "avo_sullgrets2", "avo_sullcmntm1",
        "Greetings, pilot! Everyone in the pit bay is staring at your Ebon Hawk swoop -- what a remarkably custom accelerator! I am Teeb-Lo, pit quartermaster. Care to inspect pilot gear and field supplies?",
        "Right this way -- stocked fresh for the Onderon skyway racers.",
        S_SPC_DISC_OND,
        "Orbital chatter is wild tonight: Vaklu interceptors are locking down Iziz High Orbit, and Mandalorian Neo-Crusader clans above Dxun are running live-fire war-games with a Kandosii dreadnought! I transmitted both sector markers to the Ebon Hawk Galaxy Map.",
    ));
    let tel_board = format_board_line(runner, SwoopTrack::TelosOrbital);
    let tel_hi = if player_best_time_s(runner, SwoopTrack::TelosOrbital)
        .is_some_and(|t| t <= SwoopTrack::TelosOrbital.target_record_s())
    {
        format!("Telos Citadel Skyway Track -- Reevo on the flags! Make way for the NEW #1 TELOS CHAMPION! Live pit board: {tel_board}!")
    } else {
        format!("Telos Citadel Skyway Track -- Reevo on the flags! Heard you brought a custom-accelerator swoop into the pit bay. 1 LAP, TIMED: drag strip into the sweeping banked turn! Live pit board: {tel_board}!")
    };
    let nar_board = format_board_line(runner, SwoopTrack::NarShaddaaGrandPrix);
    let nar_hi = if player_best_time_s(runner, SwoopTrack::NarShaddaaGrandPrix)
        .is_some_and(|t| t <= SwoopTrack::NarShaddaaGrandPrix.target_record_s())
    {
        format!("Nar Shaddaa Neon Swoop Circuit -- Borr-K calling the start! Step aside for our NEW #1 GRAND PRIX CHAMPION! Live pit board: {nar_board}!")
    } else {
        format!("Nar Shaddaa Neon Swoop Circuit -- Borr-K calling the start! Nice custom accelerator on that Ebon Hawk rig! 1 LAP, TIMED! Live pit board: {nar_board}!")
    };
    let ond_board = format_board_line(runner, SwoopTrack::OnderonColiseum);
    let ond_hi = if player_best_time_s(runner, SwoopTrack::OnderonColiseum)
        .is_some_and(|t| t <= SwoopTrack::OnderonColiseum.target_record_s())
    {
        format!("Onderon Iziz Skyway Track -- Marshal Dax-Lo! All hail the NEW #1 IZIZ SKYWAY CHAMPION! Live pit board: {ond_board}!")
    } else {
        format!("Onderon Iziz Skyway Track -- Marshal Dax-Lo! Word traveled fast about your Ebon Hawk swoop's custom accelerator! 1 LAP, TIMED! Live pit board: {ond_board}!")
    };
    let loadout = current_space_loadout(runner);
    let econ = galactic_economy(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_MARS_TEL, build_marshal_dlg_with_upset(
        "avo_rodimgrets1", "avo_rodimcmntm1", "avo_rodimhapys1",
        &tel_hi,
        "Listen sharp: W/RT accelerates, E/RB/LMB shifts UP through Gears 1 to 5 in the green RPM sweet-spot -- MAINTAIN HIGH GEAR! Hold Shift/LT while steering to DRIFT the banked turn for an exit boost, Space/A to JUMP mines & ramps, and F/X/RMB for manual plasma BOOST!",
        "Grid is hot, lights are armed! Roll onto the checkered line -- GO!",
        &tel_upset,
    ));
    d.register_custom_dlg(DLG_MARS_NAR, build_marshal_dlg_with_upset(
        "avo_grancmnts1", "avo_grancmntm1", "avo_granquess1",
        &nar_hi,
        "Controls: Shift UP (E / RB / LMB) in the green RPM band to stay pinned in Gear 5! Hold Shift / LT + Steer to DRIFT the banked turn, Space / A to JUMP mines and kickers, and F / X / RMB for plasma BOOST without cooking the core!",
        "Engines screaming -- clear the launch truss! Hit the Nar Shaddaa strip!",
        &nar_upset,
    ));
    d.register_custom_dlg(DLG_MARS_OND, build_marshal_dlg_with_upset(
        "avo_durogrets2", "avo_durocmntm2", "avo_durocmnts1",
        &ond_hi,
        "Keep her in Gear 5 (shift with E / RB / LMB in the green RPM bar), DRIFT (Shift / LT + Steer) through the wide banked curve for an exit surge, JUMP (Space / A) cleanly over hazard barriers, and fire BOOST (F / X / RMB) down the straights!",
        "Iziz wind shear is clear! Mount up and burn sky!",
        &ond_upset,
    ));
    d.register_custom_dlg(DLG_SPEC_ACCEL, build_spectator_dlg(
        "avo_bithcmntm1",
        "Did you see the intake manifold on the Ebon Hawk's swoop bike? Oh, that has a really nice accelerator -- this must be custom! Nobody builds repulsor cores that clean anymore.",
    ));
    d.register_custom_dlg(DLG_SPEC_TURN, build_spectator_dlg(
        "avo_rodimcmntm2",
        "Watch out once you clear the drag strip! They added a huge banked swoop turn past the half-way arches -- kick the bike sideways into a drift and hold 5th gear out of the apex or you'll lose two seconds easy!",
    ));
    d.register_custom_dlg(DLG_SPEC_GEAR, build_spectator_dlg(
        "avo_grancmntm1",
        "You can jump right over the low plasma mines with your repulsors, and hitting a boost pad in Gear 5 launches you like a podracer! Talk to the chief mechanic inside the pit bay if you want newer coils bolted on.",
    ));
    // Competing Pit-Bay Swoop Racers (all 3 planets, with Telos hot #1/#2 rivalry + sultry female Twi'lek Champion!)
    d.register_custom_dlg(DLG_RCR_TEL_3, build_racer3_dlg(
        S_SWP_TEL_GE3, S_SWP_TEL_GE1,
        ("avo_bithcmntl1", "avo_bithcmntm2", "avo_bithgrets1"),
        "Unbelievable!! You blew past all three of us and took Syla'na's 0:38.00 crown! Every bettor on Citadel Station is scrambling to rewrite the odds board -- best racing I've seen in years!",
        "Whoa -- you smoked my 0:44.00 run! Finally, a hotshot new racer on the Telos circuit! Wait till you see Krex-Dorr's face if you knock him out of second place -- he's already losing his mind trying to catch Syla'na!",
        "Another pilot rolling into the Telos pit bay? Good luck cracking the board! My record sits at 0:44.00 -- beat that first before you even look at Krex-Dorr and Syla'na. Those two have been trading #1 back and forth all month!",
    ));
    d.register_custom_dlg(DLG_RCR_TEL_2, build_telos_rival2_dlg());
    d.register_custom_dlg(DLG_RCR_TEL_1, build_telos_champ_dlg());
    d.register_custom_dlg(DLG_RCR_NAR_3, build_racer3_dlg(
        S_SWP_NAR_GE3, S_SWP_NAR_GE1,
        ("avo_rodimhapyl1", "avo_rodimhapym1", "avo_rodimgrets2"),
        "Hutt's beard -- you actually took Ryla'vi's 0:34.00 Grand Prix record?! The whole Refugee Sector is buzzing about the new swoop ace!",
        "Ha! You beat my 0:40.00 time clean! Awesome to see fresh blood shaking up the Nar Shaddaa pit bay -- go rattle Dax-Vex in second place next!",
        "Nice custom accelerator on that bike, spacer. My time on the neon circuit is 0:40.00 -- beat that and the pit regulars will really start cheering!",
    ));
    d.register_custom_dlg(DLG_RCR_NAR_2, build_rival2_dlg(
        S_SWP_NAR_GE3, S_SWP_NAR_GE2,
        ("avo_twilmcmntm1", "avo_twilmangm1", "avo_twilmmockm1"),
        "Alright, alright... you beat my 0:37.00 AND Ryla'vi's 0:34.00. Fine! Take the glory -- I'm stripping my coils tonight and coming back faster.",
        "Hold on -- YOU knocked me out of second place?! Beat my 0:37.00 with some freighter swoop?! That's an insult! See how cocky you feel when you try catching Ryla'vi's 0:34.00!",
        "Stay out of my lane, rookie. I'm holding second place at 0:37.00 and Ryla'vi's been gloating from #1 all week. Beat 0:37.00 if you think you belong in this pit!",
    ));
    d.register_custom_dlg(DLG_RCR_NAR_1, build_racer1_dlg(
        S_SWP_NAR_GE3, S_SWP_NAR_GE2,
        ("avo_twilfhapym1", "avo_twilflaffm1", "avo_twilfgretm1"),
        "Incredible run, champion! Nobody has touched my 0:34.00 on Nar Shaddaa in two seasons -- you earned every credit of that Grand Prix crown!",
        "Ooh, you knocked Dax-Vex down to third? He's been fuming ever since! Step up and see if that custom manifold can beat my 0:34.00 Grand Prix record.",
        "Welcome to the Nar Shaddaa Grand Prix pit bay, newcomer. I'm Ryla'vi -- reigning champion at 0:34.00. Beat that and the entire moon will know your name.",
    ));
    d.register_custom_dlg(DLG_RCR_OND_3, build_racer3_dlg(
        S_SWP_OND_GE3, S_SWP_OND_GE1,
        ("avo_ithocmntl1", "avo_ithocmntm2", "avo_ithogrets2"),
        "Magnificent flying! You shattered Vora-Tal's 0:35.50 skyway record -- Iziz has a new champion to celebrate!",
        "Splendid! You surpassed my 0:41.50 time! How exciting to see a brilliant new racer shaking up the Iziz circuit -- Krassk is already growling in second place!",
        "Greetings, fellow pilot! My best lap over Iziz is 0:41.50. Beat my mark and you'll catch the attention of Krassk and Champion Vora-Tal!",
    ));
    d.register_custom_dlg(DLG_RCR_OND_2, build_rival2_dlg(
        S_SWP_OND_GE3, S_SWP_OND_GE2,
        ("avo_trodcmntm2", "avo_trodangm1", "avo_trodgrets2"),
        "Hsssk... you took my spot AND beat Vora-Tal's 0:35.50. I hate losing to an outsider, but you earned the skyway.",
        "Hsssk!! You knocked ME out of second place?! Beat my 0:38.50 on your first day?! Unacceptable! Go try beating Vora-Tal's 0:35.50 before you brag!",
        "Move aside, offworlder. My time is 0:38.50 -- second fastest in Iziz, and I'm about to rip #1 off Vora-Tal's board. Stay clear unless you can beat 0:38.50.",
    ));
    d.register_custom_dlg(DLG_RCR_OND_1, build_racer1_dlg(
        S_SWP_OND_GE3, S_SWP_OND_GE2,
        ("avo_rodimhapym1", "avo_rodimcmntm2", "avo_rodimgrets2"),
        "By the skies of Iziz -- you beat my 0:35.50! Cleanest banked drift I've ever seen on Onderon. The crown is yours!",
        "Hah! Heard you bumped Krassk out of second -- he's spitting sparks! Think your custom rig can beat my 0:35.50 skyway record?",
        "Vora-Tal, reigning Iziz Skyway Champion. My board time stands at 0:35.50 -- hold fifth gear through the wind shear if you want a shot at #1.",
    ));
    d.register_custom_dlg(DLG_FLIGHT_DECK, build_flight_deck_dlg_for_econ(loadout, econ));
    d.register_custom_dlg(DLG_G0T0_ECON_INTRO, build_goto_econ_intro_dlg());
    d.register_custom_dlg(DLG_MANDO_TRIAL_INTRO, build_mando_trial_intro_dlg());
}

/// Removes legacy custom props/NPCs matching `tags` whose position satisfies `pred`
/// (used to clean up pre-existing saves where props were relocated to a new room).
fn purge_legacy_objects_if<F>(runner: &mut Runner, tags: &[&[u8]], pred: F)
where
    F: Fn([f32; 3]) -> bool,
{
    let ids: Vec<ObjectId> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .copied()
                .filter(|&oid| {
                    let info = match area.get(oid) {
                        Some(Thing::Placeable(p)) => Some((
                            p.object.tag.as_slice(),
                            p.template.split(|&b| b == 0).next().unwrap_or(&[]),
                            p.object.position(),
                        )),
                        Some(Thing::Creature(c)) => Some((
                            c.data.object.tag.as_slice(),
                            &[][..],
                            c.data.object.position(),
                        )),
                        _ => None,
                    };
                    info.is_some_and(|(t, tpl, pos)| {
                        tags.iter()
                            .any(|want| t.eq_ignore_ascii_case(want) || tpl.eq_ignore_ascii_case(want))
                            && pred(pos)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    if let Some(area) = runner.server.area.as_mut() {
        for oid in &ids {
            area.remove_static_box(*oid);
            area.walkmeshes.remove(oid);
            area.objects.remove(oid);
            area.list.retain(|x| x != oid);
        }
    }
    for oid in ids {
        runner.server.module.tags.remove(oid.0);
        runner.server.ai.remove(oid.0);
        runner.server.states.remove(&oid.0);
        runner.server.dialogue.objects.remove(&oid.0);
    }
}

/// Removes legacy custom props/NPCs from areas where they have been relocated into cantinas
/// (so pre-existing saves immediately lose stale hallway terminals or corpses on load).
fn purge_legacy_hallway_objects(runner: &mut Runner, tags: &[&[u8]]) {
    purge_legacy_objects_if(runner, tags, |_| true);
}

/// Updates the 3 competing pit-bay racers' live overhead names whenever the player climbs the
/// planetary leaderboard (e.g. once you beat Syla'na's `0:38.00`, she shifts to `#2 Former Champion`!).
fn refresh_paddock_racer_titles(runner: &mut Runner) {
    let module = active_module_lower(runner);
    let track = match module.as_str() {
        "211tel" => SwoopTrack::TelosOrbital,
        "371nar" => SwoopTrack::NarShaddaaGrandPrix,
        "510ond" => SwoopTrack::OnderonColiseum,
        _ => return,
    };
    let best = player_best_time_s(runner, track);
    let [t3, t2, t1] = track.racer_times_s();
    let names = track.racer_names();
    let planet_lbl = match track {
        SwoopTrack::TelosOrbital => "Telos",
        SwoopTrack::NarShaddaaGrandPrix => "Nar Shaddaa",
        SwoopTrack::OnderonColiseum => "Onderon",
        SwoopTrack::DantooineTriOval => "Dantooine",
    };
    let beat_t1 = best.is_some_and(|t| t <= t1);
    let beat_t2 = best.is_some_and(|t| t <= t2);
    let beat_t3 = best.is_some_and(|t| t <= t3);
    let updated: [(&[u8], String); 3] = [
        (
            b"pr_swp_sp0",
            format!(
                "{} (#{} {planet_lbl} Racer - {})",
                names[0],
                if beat_t3 { 4 } else { 3 },
                SwoopTrack::format_time(t3)
            ),
        ),
        (
            b"pr_swp_sp1",
            format!(
                "{} (#{} {planet_lbl} Rival - {})",
                names[1],
                if beat_t2 { 3 } else { 2 },
                SwoopTrack::format_time(t2)
            ),
        ),
        (
            b"pr_swp_sp2",
            if beat_t1 {
                format!(
                    "{} (#2 Former {planet_lbl} Champion - {})",
                    names[2],
                    SwoopTrack::format_time(t1)
                )
            } else {
                format!(
                    "{} ({planet_lbl} Swoop Champion - {})",
                    names[2],
                    SwoopTrack::format_time(t1)
                )
            },
        ),
    ];
    for (tag, label) in updated {
        if let Some(cid) = find_creature_by_tag(runner, tag)
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
        {
            c.data.stats.first_name = tsl_world::loc::Loc {
                strref: u32::MAX,
                strings: vec![(0, label.into_bytes())],
                fetched: false,
            };
        }
    }
}

pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    let _ = discover_missions_for_module(runner, &module);
    sync_vanilla_swoop_master_payout_guards(runner, &module);
    let _ = advance_swoop_rival_progression(runner, &module);
    if !is_phase_d_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0;
    if let Some(center) = swoop_paddock_center(&module) {
        if let Some(area) = runner.server.area.as_mut() {
            append_swoop_paddock_walkmesh(&module, &mut area.walkmesh);
        }
        snap_party_to_paddock(runner, center);
        let [cx, cy, z] = center;

        // 1. Walkable Telos-Style Modular Covered Side Pit-Stop Bay (LEFT) + Open Launch Lane (RIGHT)
        added += usize::from(
            spawn_paddock_deck(
                runner,
                TAG_SWOOP_PADDOCK,
                TPL_SWOOP_PADDOCK,
                "Swoop Pit-Stop Bay & Launch Deck",
                [cx, cy, z],
            )
            .1,
        );
        // 2. The Exile's REAL KOTOR II Swoop Bike (`PLC_SwpBike1`, row 110) parked nose-out
        //    under the Covered Side Pit-Stop Bay roof, angled toward the open launch runway!
        added += usize::from(
            spawn_placeable_app(
                runner,
                TAG_SWOOP_RACER,
                "",
                "Ebon Hawk Swoop Bike (Custom Accelerator)",
                PLC_APP_SWOOP_BIKE_1,
                DLG_SWOOP_BIKE,
                S_OBJ_BIKE_USE,
                [cx - 5.0, cy + 1.6, z],
                1.85,
                0,
            )
            .1,
        );
        // 3. Real KOTOR II Pit-Bay Tuning & Telemetry Terminal (`pr_pit_info` -> `pr_env_info_terminal.glb`)
        added += usize::from(
            spawn_placeable_app(
                runner,
                TAG_SWOOP_KIOSK,
                "pr_pit_info",
                "Swoop Pit Tuning & Telemetry Terminal",
                PLC_APP_INFO_DARK,
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [cx - 7.6, cy + 5.8, z],
                -FRAC_PI_2,
                0,
            )
            .1,
        );
        // 4. Exit Return Console (`pr_pit_comp` -> `pr_env_comp_pnl.glb`) recessed cleanly at the rear of the pit bay
        let exit_label = match module.as_str() {
            "211tel" => "Exit Track - Return to Telos Cantina",
            "371nar" => "Exit Track - Return to Nar Shaddaa Hub",
            _ => "Exit Track - Return to Iziz Merchant Quarter",
        };
        added += usize::from(
            spawn_placeable_app(
                runner,
                TAG_SWOOP_EXIT,
                "pr_pit_comp",
                exit_label,
                PLC_APP_COMP_DARK,
                "",
                S_OBJ_EXIT_USE,
                [cx - 7.6, cy - 8.8, z],
                -FRAC_PI_2,
                0,
            )
            .1,
        );
        // 5. High-craft Swoop Pit-Stop Bay Set Dressing (`pr_pit_*` explicit templates mapped via
        //    `pack/redeemed_anim.toml` while authentic bikes/engine/tools/generator keep retail MDLs):
        for (ptag, ptpl, pname, papp, [ox, oy, oz], bearing) in [
            (b"pr_swp_bk2" as &[u8], "", "Rival Swoop Bike", PLC_APP_SWOOP_BIKE_2, [-4.1, -6.0, 0.0], 1.95),
            (b"pr_swp_eng", "", "Spare Swoop Engine", PLC_APP_SWOOP_ENGINE, [-7.4, 2.8, 0.0], -FRAC_PI_2),
            (b"pr_swp_rep", "pr_pit_rep", "Mechanic Repair Bench", PLC_APP_REPAIR_TABLE, [-7.5, 4.0, 0.0], -FRAC_PI_2),
            (b"pr_swp_tls", "", "Swoop Pit Tools", PLC_APP_TOOLS, [-6.0, 4.8, 0.0], 0.4),
            (b"pr_swp_wrk", "pr_pit_wrk", "Parts Merchant Counter", PLC_APP_WORK_TABLE, [-7.2, -1.2, 0.0], -FRAC_PI_2),
            (b"pr_swp_gen", "", "Pit Power Generator", PLC_APP_POWER_GEN, [-7.5, 8.8, 0.0], -FRAC_PI_2),
            (b"pr_swp_br1", "pr_pit_cyl", "Repulsor Fuel Drum", PLC_APP_BARREL_1, [-7.6, -7.4, 0.0], 0.0),
            (b"pr_swp_br2", "pr_pit_cyl", "Coolant Drum", PLC_APP_BARREL_2, [-7.5, 7.4, 0.0], 0.8),
            (b"pr_swp_lck", "pr_pit_lck", "Pit Crew Lockers", PLC_APP_LOCKER, [-7.8, -3.4, 0.0], -FRAC_PI_2),
            (b"pr_swp_flk", "pr_pit_flk", "Tool Footlocker", PLC_APP_FOOTLOCKER, [-6.8, -9.4, 0.0], 0.0),
            (b"pr_swp_bnc", "pr_pit_bnc", "Racer Pit Bench", PLC_APP_LONG_BENCH, [-5.0, -8.8, 0.0], 0.0),
            (b"pr_swp_mcn", "pr_pit_comp", "Marshal Launch Console", PLC_APP_COMP_DARK, [6.6, 5.2, 0.0], 2.55),
            // Ceiling-mounted overhead swoop track timing monitors hung neatly beneath the canopy fascia!
            (b"pr_swp_mn1", "pr_pit_mon", "Overhead Track Monitor", PLC_APP_SWOOP_MON_1, [-1.6, 0.0, 3.25], -FRAC_PI_2),
            (b"pr_swp_mn2", "pr_pit_mon", "Overhead Pit Telemetry", PLC_APP_SWOOP_MON_2, [-1.6, 6.8, 3.25], -FRAC_PI_2),
        ] {
            added += usize::from(
                spawn_placeable_app(
                    runner,
                    ptag,
                    ptpl,
                    pname,
                    papp,
                    "",
                    "",
                    [cx + ox, cy + oy, z + oz],
                    bearing,
                    1,
                )
                .1,
            );
        }

        // 6. Real Alien Swoop Parts & Pilot Gear Store + All-Alien Covered Pit-Stop Crew!
        let paddock_items = [
            "g_i_medeqpmnt02",
            "g_i_adrnaline001",
            "g_i_adrnaline002",
            "g_i_parts01",
            "g_i_progspike01",
            "g_i_secspike01",
            "a_gloves_03",
            "a_helmet_02",
            "a_shield_02",
            "a_belt_03",
        ];
        let (mech_name, mech_app, mech_dlg, merch_name, merch_app, merch_dlg, mars_name, mars_app, mars_dlg, specs) =
            match module.as_str() {
                "211tel" => (
                    "Vekk-To (Telos Swoop Mechanic)",
                    APP_QUARREN,
                    DLG_MECH_TEL,
                    "Nien-Ra (Swoop Parts Merchant)",
                    APP_SULLUSTAN,
                    DLG_MERCH_TEL,
                    "Reevo (Track Marshal)",
                    APP_RODIAN_4,
                    DLG_MARS_TEL,
                    [
                        ("Teev-On (#3 Telos Racer - 0:44.00)", APP_BITH, DLG_RCR_TEL_3, [-2.8, -7.8], 0.65),
                        ("Krex-Dorr (#2 Telos Rival - 0:41.00)", APP_DUROS_1, DLG_RCR_TEL_2, [-2.2, -2.0], 0.55),
                        ("Syla'na (Telos Swoop Champion - 0:38.00)", APP_TWILEK_CHAMP_TEL, DLG_RCR_TEL_1, [-2.2, 0.2], -0.45),
                        ("Gran Pit Bettor", APP_GRAN, DLG_SPEC_GEAR, [-4.6, 7.6], -0.85),
                    ],
                ),
                "371nar" => (
                    "Sskarn (Nar Shaddaa Swoop Mechanic)",
                    APP_TRANDOSHAN_1,
                    DLG_MECH_NAR,
                    "Kaelo-Vin (Black-Market Parts Dealer)",
                    APP_DUROS_2,
                    DLG_MERCH_NAR,
                    "Borr-K (Circuit Marshal)",
                    APP_GRAN,
                    DLG_MARS_NAR,
                    [
                        ("Greez-Ka (#3 Nar Shaddaa Racer - 0:40.00)", APP_RODIAN_2, DLG_RCR_NAR_3, [-2.8, -7.8], 0.65),
                        ("Dax-Vex (#2 Nar Shaddaa Rival - 0:37.00)", APP_TWILEK_M2, DLG_RCR_NAR_2, [-2.2, -2.0], 0.55),
                        ("Ryla'vi (Nar Shaddaa Champion - 0:34.00)", APP_TWILEK_CHAMP_NAR, DLG_RCR_NAR_1, [-2.2, 0.2], -0.45),
                        ("Quarren Track Scout", APP_QUARREN, DLG_SPEC_ACCEL, [-4.6, 7.6], -0.85),
                    ],
                ),
                _ => (
                    "Chodo-Vel (Iziz Swoop Engineer)",
                    APP_ITHORIAN_1,
                    DLG_MECH_OND,
                    "Teeb-Lo (Royal Pit Quartermaster)",
                    APP_SULLUSTAN,
                    DLG_MERCH_OND,
                    "Dax-Lo (Skyway Marshal)",
                    APP_DUROS_3,
                    DLG_MARS_OND,
                    [
                        ("Lorm-Va (#3 Iziz Racer - 0:41.50)", APP_ITHORIAN_2, DLG_RCR_OND_3, [-2.8, -7.8], 0.65),
                        ("Krassk (#2 Iziz Rival - 0:38.50)", APP_TRANDOSHAN_2, DLG_RCR_OND_2, [-2.2, -2.0], 0.55),
                        ("Vora-Tal (Onderon Champion - 0:35.50)", APP_RODIAN_3, DLG_RCR_OND_1, [-2.2, 0.2], -0.45),
                        ("Bith Telemetry Fan", APP_BITH, DLG_SPEC_ACCEL, [-4.6, 7.6], -0.85),
                    ],
                ),
            };
        let _ = spawn_paddock_store(runner, merch_name, [cx - 5.6, cy - 0.8, z], &paddock_items);
        // Mechanic stands right beside the open engine cowling of your Ebon Hawk swoop bike inside the covered pit bay!
        added += usize::from(
            spawn_alien_npc(runner, TAG_SWOOP_MECH, mech_name, mech_app, mech_dlg, [cx - 5.6, cy + 3.4, z], -0.20).1,
        );
        // Parts merchant stands behind the pit parts counter inside the covered bay!
        added += usize::from(
            spawn_alien_npc(runner, TAG_SWOOP_MERCH, merch_name, merch_app, merch_dlg, [cx - 5.6, cy - 0.6, z], 0.05).1,
        );
        // Track Marshal stands right at the trackside launch monitor beside the open starting line!
        added += usize::from(
            spawn_alien_npc(runner, TAG_SWOOP_MARSHAL, mars_name, mars_app, mars_dlg, [cx + 5.2, cy + 4.4, z], -2.35).1,
        );
        for (i, (sname, sapp, sdlg, [ox, oy], yaw)) in specs.into_iter().enumerate() {
            let tag = format!("pr_swp_sp{i}");
            let (cid, was_new) = spawn_alien_npc(runner, tag.as_bytes(), sname, sapp, sdlg, [cx + ox, cy + oy, z], yaw);
            // Upgrade any previously saved 211tel Syla'na off the old Twin Suns appearance (653)
            // straight onto her unique golden-tan/yellow + blue-tipped-lekku look (270) in place!
            if !was_new
                && module == "211tel"
                && i == 2
                && let Some(Thing::Creature(c)) = runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
                && c.data.stats.appearance_type != sapp
            {
                c.data.stats.appearance_type = sapp;
                c.data.appearance.appearance_type = sapp;
                c.data.stats.gender = 1;
                c.data.stats.head = 1;
            }
            added += usize::from(was_new);
        }
        refresh_paddock_racer_titles(runner);
        return added;
    }
    match module.as_str() {
        "003ebo" => {
            // Keep the Ebon Hawk interior 100% clean of custom terminals -- purge any legacy
            // saved Aegis-9 Flight Deck Console on load while preserving all space-combat transitions.
            purge_legacy_hallway_objects(runner, &[TAG_FLIGHT_DECK, TPL_FLIGHT_DECK.as_bytes()]);
        }
        "202tel" => {
            // Keep the Entertainment Promenade hallway 100% clean (Telos swoop racing & pit bay
            // live inside the Cantina `207tel` -> `211tel`, not in the promenade hallway!).
            // Purge any legacy saved terminals/corpse from older builds automatically on load.
            purge_legacy_hallway_objects(runner, &[
                TAG_SWOOP_KIOSK,
                TAG_SWOOP_RACER,
                TAG_SWOOP_RIXX,
                b"pr_holonet_term",
                b"pr_ufc_torv",
            ]);
        }
        "601dan" => {
            // Keep the Dantooine Ebon Hawk Landing Pad 100% clean -- purge any legacy saved
            // swoop terminals / bikes / HoloNet kiosks automatically on load!
            purge_legacy_hallway_objects(runner, &[
                TAG_SWOOP_KIOSK,
                TAG_SWOOP_RACER,
                TAG_SWOOP_RIXX,
                b"pr_holonet_term",
            ]);
        }
        "502ond" => {
            // Bearing -0.80 faces local -Y front directly NW/W toward Rixx & the Iziz plaza entrance!
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_KIOSK,
                TPL_SWOOP_KIOSK,
                "Iziz Coliseum Swoop Speedway Terminal",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [18.0, -44.0, OND_PIT_Z],
                -0.80,
            ).1);
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_RACER,
                TPL_SWOOP_RACER,
                "Custom Grand Prix Swoop Racer",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [18.0, -40.0, OND_PIT_Z],
                -2.2,
            ).1);
            added += usize::from(spawn_rixx(runner, [15.5, -42.0, OND_PIT_Z], 0.1).1);
        }
        "301nar" => {
            // Migrate pre-existing saves that baked Swoop sidequest assets out in the street
            // (`Y < 32.0`) so they relocate cleanly inside the Nar Shaddaa Swoop Den (`301nark`)
            // alongside Modo So and the C9-T9 sabotage room.
            purge_legacy_objects_if(
                runner,
                &[TAG_SWOOP_KIOSK, TAG_SWOOP_RACER, TAG_SWOOP_RIXX],
                |pos| pos[1] < 32.0,
            );
            // Inside Swoop Registration / Den (`301nark`, walkable metal floor Z=9.6655),
            // clear of crates (`X=-59.79`), east wall (`X=-52.47`), Door_09, Modo So & C9-T9.
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_KIOSK,
                TPL_SWOOP_KIOSK,
                "Nar Shaddaa Swoop Circuit Terminal",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [-58.4, 56.8, NAR_PIT_Z],
                0.28,
            ).1);
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_RACER,
                TPL_SWOOP_RACER,
                "Custom Grand Prix Swoop Racer",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [-54.3, 56.2, NAR_PIT_Z],
                3.05,
            ).1);
            added += usize::from(spawn_rixx(runner, [-56.8, 55.6, NAR_PIT_Z], -FRAC_PI_2).1);
        }
        _ => {}
    }
    let _ = PI;
    added
}

// --- Voiced Programmatic KOTOR II `.dlg` Builders ---------------------------------------------------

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

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn link(index: u32, active: &str) -> Link {
    Link {
        active: res(active),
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

fn rlink(index: u32) -> Link {
    link(index, "")
}

fn voiced_entry(text: &str, vo: &str, script: &str, replies: Vec<Link>) -> Node {
    let has_vo = !vo.is_empty();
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
        wait_flags: if has_vo { 2 } else { 0 },
        delay: 0,
        delay_source: 0,
        no_vo: u32::from(!has_vo),
        sound: res(vo),
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: u8::from(has_vo),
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

struct SwoopGarageBoardContext {
    upset_headline: Option<String>,
    telos_board: String,
    nar_board: String,
    onderon_board: String,
    dantooine_board: String,
    telos_race_reply: String,
    dantooine_race_reply: String,
    onderon_race_reply: String,
    nar_race_reply: String,
}

fn race_reply_label(snap: &SwoopLeaderboardSnapshot, default_label: &str) -> String {
    if snap.rival_reclaim_active
        && let Some(rt) = snap.rival_reclaim_time_s
    {
        format!(
            "[RECLAIM #1] {} (Beat {} {} | {} cr Purse!)",
            snap.track.short_name(),
            snap.rival_reclaim_name,
            SwoopTrack::format_time(rt),
            snap.reclaim_bounty_credits,
        )
    } else {
        default_label.to_string()
    }
}

impl Default for SwoopGarageBoardContext {
    fn default() -> Self {
        let tel = SwoopLeaderboardSnapshot::default_for_track(SwoopTrack::TelosOrbital, None);
        let nar = SwoopLeaderboardSnapshot::default_for_track(SwoopTrack::NarShaddaaGrandPrix, None);
        let ond = SwoopLeaderboardSnapshot::default_for_track(SwoopTrack::OnderonColiseum, None);
        let dan = SwoopLeaderboardSnapshot::default_for_track(SwoopTrack::DantooineTriOval, None);
        Self {
            upset_headline: None,
            telos_board: format_living_board_chunk(&tel),
            nar_board: format_living_board_chunk(&nar),
            onderon_board: format_living_board_chunk(&ond),
            dantooine_board: format_living_board_chunk(&dan),
            telos_race_reply: "[RACE] Telos Citadel Skyway Circuit (1 Lap Timed | Beat 0:38.00 | 750 cr)".to_string(),
            dantooine_race_reply: "[RACE] Dantooine Khoonda Canyon Run (1 Lap Timed | Beat 0:37.00 | 1,100 cr)".to_string(),
            onderon_race_reply: "[RACE] Onderon Iziz Skyway Circuit (1 Lap Timed | Beat 0:35.50 | 1,600 cr)".to_string(),
            nar_race_reply: "[GRAND PRIX] Nar Shaddaa Neon GP (1 Lap Timed | Beat 0:34.00 | 3,500 cr + Cup!)".to_string(),
        }
    }
}

/// 1. Galactic Swoop NASCAR Pit Garage & Race Dispatcher (`pr_swp_garage`).
pub fn build_swoop_garage_dlg() -> Dlg {
    build_swoop_garage_dlg_with_ctx(&SwoopGarageBoardContext::default())
}

/// Builds `pr_swp_garage` populated with live Top-4 Living Leaderboards & Rival Reclaim Bounties.
pub fn build_swoop_garage_dlg_for(runner: &Runner) -> Dlg {
    let tel = swoop_leaderboard_snapshot(runner, SwoopTrack::TelosOrbital);
    let nar = swoop_leaderboard_snapshot(runner, SwoopTrack::NarShaddaaGrandPrix);
    let ond = swoop_leaderboard_snapshot(runner, SwoopTrack::OnderonColiseum);
    let dan = swoop_leaderboard_snapshot(runner, SwoopTrack::DantooineTriOval);
    let ctx = SwoopGarageBoardContext {
        upset_headline: active_holonet_upset_bulletin(runner),
        telos_board: format_living_board_chunk(&tel),
        nar_board: format_living_board_chunk(&nar),
        onderon_board: format_living_board_chunk(&ond),
        dantooine_board: format_living_board_chunk(&dan),
        telos_race_reply: race_reply_label(
            &tel,
            "[RACE] Telos Citadel Skyway Circuit (1 Lap Timed | Beat 0:38.00 | 750 cr)",
        ),
        dantooine_race_reply: race_reply_label(
            &dan,
            "[RACE] Dantooine Khoonda Canyon Run (1 Lap Timed | Beat 0:37.00 | 1,100 cr)",
        ),
        onderon_race_reply: race_reply_label(
            &ond,
            "[RACE] Onderon Iziz Skyway Circuit (1 Lap Timed | Beat 0:35.50 | 1,600 cr)",
        ),
        nar_race_reply: race_reply_label(
            &nar,
            "[GRAND PRIX] Nar Shaddaa Neon GP (1 Lap Timed | Beat 0:34.00 | 3,500 cr + Cup!)",
        ),
    };
    build_swoop_garage_dlg_with_ctx(&ctx)
}

fn build_swoop_garage_dlg_with_ctx(ctx: &SwoopGarageBoardContext) -> Dlg {
    let upset_text = match &ctx.upset_headline {
        Some(h) => format!("{RIXX_UPSET_SPOKEN}\n\n{h}"),
        None => RIXX_UPSET_SPOKEN.to_string(),
    };
    let entries = vec![
        // E0: Champion greeting
        voiced_entry(
            "Unbelievable! You just swept the Nar Shaddaa Neon Super-Speedway Grand Prix! You're the undisputed Galactic Swoop Champion!",
            "pr_swp_chmp",
            "",
            vec![rlink(0), rlink(30), link(19, S_SWP_MSTR_ANY), link(20, S_SWP_APEX_OK), rlink(1), rlink(2), rlink(14)],
        ),
        // E1: Standard Pit Chief greeting
        voiced_entry(
            "Easy on the repulsors, spacer! Rixx Vorn, chief tuner for the Galactic Swoop Grand Prix. Banked ovals, wheel-to-wheel drafting, and zero speed limiters--you ready to buy a chassis or hit the grid?",
            "pr_swp_hi",
            "",
            vec![rlink(0), rlink(30), link(19, S_SWP_MSTR_ANY), link(20, S_SWP_APEX_OK), rlink(1), rlink(2), rlink(14)],
        ),
        // E2: Standard Race Track Selector
        voiced_entry(
            "Engines hot, booster coils charged! Remember--tuck behind a rival to catch their slipstream draft, watch your engine heat gauge, and don't scrape the outer rail! Hit the grid!",
            "pr_swp_go",
            "",
            vec![rlink(3), rlink(4), rlink(5), rlink(6), rlink(13)],
        ),
        // E3: Swoop Garage -- Chassis & Mechanical Part Upgrades!
        voiced_entry(
            "Pull up the tuning bay! Swap out your ion thrusters, gyros, repulsor vanes, or fresh racing livery. Every bolt you upgrade shows right up on the telemetry when you hit turn one!",
            "pr_swp_gar",
            "",
            vec![
                link(7, S_SWP_CAN_B1),
                link(8, S_SWP_CAN_B2),
                rlink(9),
                rlink(10),
                rlink(11),
                rlink(12),
                rlink(13),
            ],
        ),
        // E4: Paint Livery Selector
        voiced_entry(
            "Pull up the tuning bay! Swap out your ion thrusters, gyros, repulsor vanes, or fresh racing livery. Every bolt you upgrade shows right up on the telemetry when you hit turn one!",
            "pr_swp_gar",
            "",
            vec![rlink(15), rlink(16), rlink(17), rlink(18), link(29, S_SWP_MSTR_CLR), rlink(13)],
        ),
        // E5: Purchase / Upgrade confirmation
        voiced_entry(
            "She's a beauty, alright! Keys are yours, fresh off the lift. Take her out on the oval and let the drafting slipstream sing!",
            "pr_swp_buy",
            "",
            vec![rlink(0), rlink(1), rlink(14)],
        ),
        // E6: Master Class Selector (Gear 6, Moving Plasma Sweeper Gates, Phantom Ace!)
        voiced_entry(
            "Welcome to the Master Class Overdrive Gauntlet! Gear Six unlocked, moving crimson plasma sweepers live on the lanes, and the Phantom Ace is setting blistering par times. Pick your circuit!",
            "pr_pd_vo_swp06",
            "",
            vec![
                link(21, S_SWP_MSTR_TEL),
                link(22, S_SWP_MSTR_DAN),
                link(23, S_SWP_MSTR_OND),
                link(24, S_SWP_MSTR_NAR),
                rlink(13),
            ],
        ),
        // E7: Apex Overdrive Selector (No-Limits 900+ KM/H Legend Gauntlet!)
        voiced_entry(
            "No speed limiters, no mercy -- Apex Overdrive! Nine hundred kilometers an hour through banked tunnels packed with high-speed plasma walls. Show the galaxy what a true Swoop Legend looks like!",
            "pr_pd_vo_swp07",
            "",
            vec![rlink(25), rlink(26), rlink(27), rlink(28), rlink(13)],
        ),
        // E8: Entry #69 Active Rival Upset Alert Greeting (Rule 10 staged silent; `pr_w6_swp01`)
        voiced_entry(
            &upset_text,
            "",
            "",
            vec![rlink(30), rlink(0), link(19, S_SWP_MSTR_ANY), link(20, S_SWP_APEX_OK), rlink(1), rlink(2), rlink(14)],
        ),
        // E9: Entry #69 Living Leaderboards Directory (Rule 10 staged silent; `pr_w6_swp02`, Rule 13 1-chunk/track)
        voiced_entry(
            RIXX_BOARDS_SPOKEN,
            "",
            "",
            vec![rlink(31), rlink(32), rlink(33), rlink(34), rlink(13), rlink(14)],
        ),
        // E10..E13: Per-track Living Board Telemetry Chunks (1 short chunk per circuit, Rule 13)
        voiced_entry(&ctx.telos_board, "", "", vec![rlink(3), rlink(30), rlink(13), rlink(14)]),
        voiced_entry(&ctx.nar_board, "", "", vec![rlink(6), rlink(30), rlink(13), rlink(14)]),
        voiced_entry(&ctx.onderon_board, "", "", vec![rlink(5), rlink(30), rlink(13), rlink(14)]),
        voiced_entry(&ctx.dantooine_board, "", "", vec![rlink(4), rlink(30), rlink(13), rlink(14)]),
    ];

    let replies = vec![
        reply_node("[Hit the Grid] Choose a Banked NASCAR Swoop Circuit & Race!", "", vec![rlink(2)]),
        reply_node("[Swoop Garage] Buy Bike Chassis & Upgrade Engines / Thrusters / Gyros / Vanes", "", vec![rlink(3)]),
        reply_node("[Paint Shop] Select 3D Racing Livery Paint Scheme (Free)", "", vec![rlink(4)]),
        reply_node(&ctx.telos_race_reply, S_SWP_GO_TEL, vec![]),
        reply_node(&ctx.dantooine_race_reply, S_SWP_GO_DAN, vec![]),
        reply_node(&ctx.onderon_race_reply, S_SWP_GO_OND, vec![]),
        reply_node(&ctx.nar_race_reply, S_SWP_GO_NAR, vec![]),
        reply_node("[Buy Chassis - 1,200 cr] Aratech 74-Z Interceptor (+38 km/h top speed & tighter grip)", S_SWP_BUY_B1, vec![rlink(5)]),
        reply_node("[Buy Chassis - 3,000 cr] Corellian Zephyr-G Grand Prix (+76 km/h & elite boost)", S_SWP_BUY_B2, vec![rlink(5)]),
        reply_node("[Upgrade Engine] Next Tier (+26 km/h top speed | 450-1,350 cr)", S_SWP_UP_ENG, vec![rlink(5)]),
        reply_node("[Upgrade Ion Thrusters] Next Tier (+22 km/h boost & cooler redline | 400-1,200 cr)", S_SWP_UP_THR, vec![rlink(5)]),
        reply_node("[Upgrade Gyro Stabilizers] Next Tier (+14% banked steering grip | 350-1,050 cr)", S_SWP_UP_GYR, vec![rlink(5)]),
        reply_node("[Upgrade Repulsor Vanes] Next Tier (+3.5% slipstream draft pull | 350-1,050 cr)", S_SWP_UP_VAN, vec![rlink(5)]),
        reply_node("[Back to Pit Hub]", "", vec![rlink(1)]),
        reply_node("[Step away from the Swoop Pit]", "", vec![]),
        reply_node("[Livery] Crimson Grand Prix Red", S_SWP_PNT_0, vec![rlink(5)]),
        reply_node("[Livery] Republic Cyan & Gold", S_SWP_PNT_1, vec![rlink(5)]),
        reply_node("[Livery] Obsidian Sith Violet", S_SWP_PNT_2, vec![rlink(5)]),
        reply_node("[Livery] Corellian Emerald & Chrome", S_SWP_PNT_3, vec![rlink(5)]),
        // R19..R29: Master Class, Apex Overdrive, & Master Gold Livery!
        reply_node("[MASTER CLASS] Overdrive Gauntlet (Gear 6, Moving Plasma Gates, 1,800-5,000 cr)", "", vec![rlink(6)]),
        reply_node("[APEX OVERDRIVE] Galactic Legend Gauntlet (900+ km/h, No Limits, 3,000-7,500 cr!)", "", vec![rlink(7)]),
        reply_node("[MASTER] Telos Overdrive Gauntlet (Beat 0:31.50 | 1,800 cr + 100 XP)", S_SWP_GO_MTEL, vec![]),
        reply_node("[MASTER] Dantooine Overdrive Gauntlet (Beat 0:30.50 | 2,200 cr + 100 XP)", S_SWP_GO_MDAN, vec![]),
        reply_node("[MASTER] Onderon Overdrive Gauntlet (Beat 0:29.50 | 2,800 cr + 100 XP)", S_SWP_GO_MOND, vec![]),
        reply_node("[MASTER] Nar Shaddaa Overdrive GP (Beat 0:28.00 | 5,000 cr + 100 XP)", S_SWP_GO_MNAR, vec![]),
        reply_node("[APEX] Telos No-Limits Legend (Beat 0:27.50 | 3,000 cr + 100 XP)", S_SWP_GO_ATEL, vec![]),
        reply_node("[APEX] Dantooine No-Limits Legend (Beat 0:26.80 | 3,500 cr + 100 XP)", S_SWP_GO_ADAN, vec![]),
        reply_node("[APEX] Onderon No-Limits Legend (Beat 0:26.00 | 4,200 cr + 100 XP)", S_SWP_GO_AOND, vec![]),
        reply_node("[APEX] Nar Shaddaa No-Limits Legend (Beat 0:24.80 | 7,500 cr + 100 XP!)", S_SWP_GO_ANAR, vec![]),
        reply_node("[Livery] Apex Champion Obsidian & Gold (Master Unlock!)", S_SWP_PNT_4, vec![rlink(5)]),
        // R30..R34: Entry #69 Living Leaderboards & Reclaim Bounties (1 chunk per circuit!)
        reply_node("[Living Leaderboards & Reclaim Bounties] Check Top-4 Runs & Canon Standings", "", vec![rlink(9)]),
        reply_node("[Telos Citadel Board] Ov Darum, Requel Sorm, Nikylitis & Your Top 4", "", vec![rlink(10)]),
        reply_node("[Nar Shaddaa Board] Redros, Nodobo, Queedle & Your Top 4", "", vec![rlink(11)]),
        reply_node("[Onderon Iziz Board] Jonra Far, M'sadaar, Panar & Your Top 4", "", vec![rlink(12)]),
        reply_node("[Dantooine Khoonda Board] Kess, Doran, Verr-K & Your Top 4", "", vec![rlink(13)]),
    ];

    wrap_dlg(vec![link(8, S_SWP_UP_ANY), link(0, S_SWP_IS_CHMP), rlink(1)], entries, replies)
}

/// Parked Ebon Hawk Swoop Bike (`pr_swp_bike`) -- inspect the custom prototype accelerator or race!
pub fn build_swoop_bike_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Your default swoop bike from the Ebon Hawk's cargo bay hums quietly under the pit canopy. Beneath the side cowling sits an unusual custom prototype accelerator -- unmarked, finely milled, and still pulsing with crisp repulsor resonance.",
            "",
            "",
            vec![rlink(0), link(3, S_SWP_MSTR_HERE), link(4, S_SWP_APEX_OK), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Whoever built this manifold spared no expense, though its origin stamps have long been weathered away. Speak with this planet's Chief Swoop Mechanic beside the repair bench to pair newer aftermarket coils, thrusters, gyros, or repulsor vanes with the frame.",
            "",
            "",
            vec![rlink(0), link(3, S_SWP_MSTR_HERE), link(4, S_SWP_APEX_OK), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("[Mount Swoop Bike] Roll Out for 1-Lap Timed Swoop Race!", S_SWP_GO_HERE, vec![]),
        reply_node("[Inspect the custom prototype accelerator under the cowling]", "", vec![rlink(1)]),
        reply_node("[Step back into the Pit Bay]", "", vec![]),
        reply_node("[MASTER CLASS] Unlock Gear 6 & Enter Overdrive Gauntlet!", S_SWP_GO_MHERE, vec![]),
        reply_node("[APEX OVERDRIVE] No-Limits 900+ KM/H Legend Gauntlet!", S_SWP_GO_AHERE, vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Unique Alien Planetary Chief Swoop Mechanic dialogue (`pr_mech_tel` / `pr_mech_nar` / `pr_mech_ond`).
///
/// - **First meeting** (`met_cond` == 0): 3 short, natural KOTOR II-paced intro beats with player
///   responses (zero mention of Taris!) that set `met_action` on beat 3.
/// - **Returning visits** (`met_cond` != 0): crisp short `"What else do you need?"` straight to
///   upgrades, paint shop, or racing.
#[allow(clippy::too_many_arguments)]
pub fn build_mechanic_dlg(
    met_cond: &str,
    met_action: &str,
    vo_intro: (&str, &str, &str),
    vo_return: &str,
    vo_gar: &str,
    vo_buy: &str,
    vo_pnt: &str,
    intro_beats: (&str, &str, &str),
    return_line: &str,
    garage_line: &str,
    done_line: &str,
) -> Dlg {
    let entries = vec![
        // E0: Returning greeting (active when `met_cond` == 1)
        voiced_entry(return_line, vo_return, "", vec![rlink(0), rlink(1), rlink(2), rlink(13)]),
        // E1: First-meeting Beat 1
        voiced_entry(intro_beats.0, vo_intro.0, "", vec![rlink(15), rlink(16)]),
        // E2: First-meeting Beat 2
        voiced_entry(intro_beats.1, vo_intro.1, "", vec![rlink(17), rlink(18)]),
        // E3: First-meeting Beat 3 (sets `PR_SWOOP_MET` bit so intro plays once!)
        voiced_entry(intro_beats.2, vo_intro.2, met_action, vec![rlink(0), rlink(1), rlink(2), rlink(13)]),
        // E4: Upgrade Bench
        voiced_entry(
            garage_line,
            vo_gar,
            "",
            vec![
                link(3, S_SWP_CAN_B1),
                link(4, S_SWP_CAN_B2),
                rlink(5),
                rlink(6),
                rlink(7),
                rlink(8),
                rlink(12),
            ],
        ),
        // E5: Paint Shop
        voiced_entry(
            "Pick a fresh racing coat for the Ebon Hawk's swoop cowling -- on the house.",
            vo_pnt,
            "",
            vec![rlink(9), rlink(10), rlink(11), rlink(14), link(19, S_SWP_MSTR_CLR), rlink(12)],
        ),
        // E6: Upgrade / Paint Confirmation
        voiced_entry(done_line, vo_buy, "", vec![rlink(0), rlink(2), rlink(13)]),
    ];
    let replies = vec![
        reply_node("[Upgrade Swoop Bike] Swap Coils / Thrusters / Gyros / Repulsor Vanes / Chassis", "", vec![rlink(4)]),
        reply_node("[Paint Shop] Select 3D Swoop Livery (Free)", "", vec![rlink(5)]),
        reply_node("[Hit the Track] Launch 1-Lap Timed Race Right Now!", S_SWP_GO_HERE, vec![]),
        reply_node("[Buy Chassis - 1,200 cr] Aratech 74-Z Interceptor (+38 km/h & sharper drift)", S_SWP_BUY_B1, vec![rlink(6)]),
        reply_node("[Buy Chassis - 3,000 cr] Corellian Zephyr-G GP (+76 km/h & elite boost)", S_SWP_BUY_B2, vec![rlink(6)]),
        reply_node("[Upgrade Accelerator Coils / Engine] Next Tier (+26 km/h top speed | 450-1,350 cr)", S_SWP_UP_ENG, vec![rlink(6)]),
        reply_node("[Upgrade Ion Thrusters] Next Tier (+22 km/h boost & cooler core | 400-1,200 cr)", S_SWP_UP_THR, vec![rlink(6)]),
        reply_node("[Upgrade Gyro Stabilizers] Next Tier (+14% banked turn & drift grip | 350-1,050 cr)", S_SWP_UP_GYR, vec![rlink(6)]),
        reply_node("[Upgrade Repulsor Vanes] Next Tier (+jump lift & drift exit surge | 350-1,050 cr)", S_SWP_UP_VAN, vec![rlink(6)]),
        reply_node("[Livery] Crimson Grand Prix Red", S_SWP_PNT_0, vec![rlink(6)]),
        reply_node("[Livery] Republic Cyan & Gold", S_SWP_PNT_1, vec![rlink(6)]),
        reply_node("[Livery] Obsidian Sith Violet", S_SWP_PNT_2, vec![rlink(6)]),
        reply_node("[Back]", "", vec![rlink(0)]),
        reply_node("[Nothing right now.]", "", vec![]),
        reply_node("[Livery] Corellian Emerald & Chrome", S_SWP_PNT_3, vec![rlink(6)]),
        // R15..R18: First-meeting split dialogue player responses
        reply_node("Something wrong with my swoop bike?", "", vec![rlink(2)]),
        reply_node("Easy -- hands off the bike.", "", vec![rlink(2)]),
        reply_node("It came with the Ebon Hawk. Is it rare?", "", vec![rlink(3)]),
        reply_node("Can you work on it?", "", vec![rlink(3)]),
        reply_node("[Livery] Apex Champion Obsidian & Gold (Master Unlock!)", S_SWP_PNT_4, vec![rlink(6)]),
    ];
    wrap_dlg(vec![link(0, met_cond), rlink(1)], entries, replies)
}

/// Alien Swoop & Starship Parts Vendor dialogue (`pr_merch_tel` / `pr_merch_nar` / `pr_merch_ond`).
/// Lets players buy BOTH swoop gear AND permanent Ace Combat 8-style Ebon Hawk starship upgrades
/// & secondary weapons, PLUS discover local planetary Space Combat Sidequests onto the Galaxy Map!
pub fn build_merchant_dlg(
    vo_hi: &str,
    vo_shop: &str,
    hi: &str,
    shop: &str,
    disc_script: &str,
    intel_line: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(hi, vo_hi, "", vec![rlink(0), rlink(2), rlink(3), rlink(11), rlink(1)]),
        voiced_entry(shop, vo_shop, S_SWP_OPEN_SHOP, vec![rlink(1)]),
        // E2: In-World Planetary Starship Parts Vendor (Ion Drives, Laser Coils, Deflectors, Avionics!)
        voiced_entry(
            "Got military-grade Corellian starship hardware straight out of the drydocks -- hyper-tuned Ion Drives, Overcharged Laser Coils, Deflector Capacitors, and Quick-Lock Seeker Avionics for a Dynamic-class freighter. What do you want bolted onto the Ebon Hawk?",
            vo_shop,
            "",
            vec![rlink(4), rlink(5), rlink(6), rlink(7), rlink(10)],
        ),
        // E3: In-World Planetary Black-Market Special Weapons Vendor (QAAM + Heavy Ion Pulse!)
        voiced_entry(
            "Keep your voice down -- I've got black-market starfighter weapon racks that'll fit an Ebon Hawk hardpoint. Once installed, your ship's fab-rack auto-rearms them free every flight: QAAM High-Agility Anti-Ace Missiles or a Heavy Ion Pulse Disruptor Cannon!",
            vo_shop,
            "",
            vec![rlink(8), rlink(9), rlink(10)],
        ),
        // E4: Confirmation
        voiced_entry(
            "Deal! My loader droids are hauling the hardware straight to your landing pad -- the Ebon Hawk's flight deck will show it online.",
            vo_hi,
            "",
            vec![rlink(2), rlink(3), rlink(1)],
        ),
        // E5: Planetary Space Contract Discovery -> unlocks Galaxy Map sector beacons!
        voiced_entry(
            intel_line,
            vo_shop,
            disc_script,
            vec![rlink(2), rlink(3), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Browse Swoop Parts & Pilot Gear]", "", vec![rlink(1)]),
        reply_node("[Step away]", "", vec![]),
        reply_node("[Starship Vendor] Buy Ebon Hawk Parts (Ion Drives / Laser Coils / Deflectors / Avionics)", "", vec![rlink(2)]),
        reply_node("[Black-Market Ordnance] Unlock Ebon Hawk Secondary Weapons (QAAM / Ion Pulse)", "", vec![rlink(3)]),
        reply_node("[Install] Corellian Hyper-Tuned Ion Drives Next Tier (500-1,500 cr)", S_SPC_UP_ENG, vec![rlink(4)]),
        reply_node("[Install] Overcharged Laser Coils & Turret Servos Next Tier (600-1,800 cr)", S_SPC_UP_TURR, vec![rlink(4)]),
        reply_node("[Install] Military Deflector Shields & Hull Armor Next Tier (550-1,650 cr)", S_SPC_UP_SHLD, vec![rlink(4)]),
        reply_node("[Install] Quick-Lock Targeting Avionics Suite Next Tier (550-1,650 cr)", S_SPC_UP_AVION, vec![rlink(4)]),
        reply_node("[Unlock SPW3] QAAM High-Agility Anti-Ace Homing Missiles (900 cr)", S_SPC_BUY_QAAM, vec![rlink(4)]),
        reply_node("[Unlock SPW4] Heavy Ion Pulse Disruptor Cannon (1,100 cr)", S_SPC_BUY_ION, vec![rlink(4)]),
        reply_node("[Back]", "", vec![rlink(0)]),
        reply_node("[Space Contracts] Heard of any orbital bounties or trade-lane trouble for my Galaxy Map?", "", vec![rlink(5)]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Alien Track Marshal / Starter dialogue (`pr_mars_tel` / `pr_mars_nar` / `pr_mars_ond`).
pub fn build_marshal_dlg(
    vo_hi: &str,
    vo_rules: &str,
    vo_go: &str,
    hi: &str,
    rules: &str,
    go: &str,
) -> Dlg {
    build_marshal_dlg_with_upset(vo_hi, vo_rules, vo_go, hi, rules, go, MARSHAL_TEL_UPSET_SPOKEN)
}

#[allow(clippy::too_many_arguments)]
fn build_marshal_dlg_with_upset(
    vo_hi: &str,
    vo_rules: &str,
    vo_go: &str,
    hi: &str,
    rules: &str,
    go: &str,
    upset_line: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(
            hi,
            vo_hi,
            "",
            vec![rlink(0), link(4, S_SWP_MSTR_HERE), link(5, S_SWP_APEX_OK), rlink(1), rlink(2), rlink(3)],
        ),
        voiced_entry(
            rules,
            vo_rules,
            "",
            vec![rlink(0), link(4, S_SWP_MSTR_HERE), link(5, S_SWP_APEX_OK), rlink(2), rlink(3)],
        ),
        voiced_entry(go, vo_go, S_SWP_GO_HERE, vec![rlink(3)]),
        voiced_entry(
            "Gear Six limiter disengaged! Moving crimson plasma sweepers armed across the track -- show the Phantom Ace what a planetary champion can really do!",
            vo_go,
            S_SWP_GO_MHERE,
            vec![rlink(3)],
        ),
        voiced_entry(
            "Apex Overdrive cleared for launch! Zero speed limiters, dual sweeping plasma walls, and nine hundred kilometers an hour straight into the banked hairpin. Good luck, Legend!",
            vo_go,
            S_SWP_GO_AHERE,
            vec![rlink(3)],
        ),
        // E5: Entry #69 Local Track Rival Upset Alert (Rule 10 staged silent; `pr_w6_swp03..05`)
        voiced_entry(
            upset_line,
            "",
            "",
            vec![rlink(0), link(4, S_SWP_MSTR_HERE), link(5, S_SWP_APEX_OK), rlink(1), rlink(2), rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("[START RACE] Roll Onto the Drag Strip (1 Lap, Timed!)", "", vec![rlink(2)]),
        reply_node("[Track & Controls Briefing] Drag Strip, Banked Turn, Jump, Drift & High Gear", "", vec![rlink(1)]),
        reply_node("[Leave Swoop Track] Return to the Planetary Hub", S_SWP_LEAVE_HUB, vec![]),
        reply_node("[Keep exploring the Swoop Paddock]", "", vec![]),
        reply_node("[MASTER CLASS] Enter Overdrive Gauntlet! (Gear 6, Moving Plasma Gates!)", "", vec![rlink(3)]),
        reply_node("[APEX OVERDRIVE] No-Limits Galactic Legend Gauntlet! (900+ KM/H!)", "", vec![rlink(4)]),
    ];
    wrap_dlg(vec![link(5, S_SWP_UP_HERE), rlink(0)], entries, replies)
}

/// Alien Pit Spectator dialogue (`pr_spec_accel` / `pr_spec_turn` / `pr_spec_gear`).
pub fn build_spectator_dlg(vo: &str, line: &str) -> Dlg {
    let entries = vec![voiced_entry(line, vo, "", vec![rlink(0)])];
    let replies = vec![reply_node("[Nod and head back to the paddock]", "", vec![])];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// #3 Pit-Bay Challenger Racer dialogue (gets super excited when you beat their time & join the board!).
pub fn build_racer3_dlg(
    cond_beat_champ: &str,
    cond_beat_self: &str,
    vo: (&str, &str, &str),
    line_champ: &str,
    line_beaten: &str,
    line_before: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(line_champ, vo.0, "", vec![rlink(0)]),
        voiced_entry(line_beaten, vo.1, "", vec![rlink(0)]),
        voiced_entry(line_before, vo.2, "", vec![rlink(0)]),
    ];
    let replies = vec![reply_node("See you on the track.", "", vec![])];
    wrap_dlg(
        vec![link(0, cond_beat_champ), link(1, cond_beat_self), rlink(2)],
        entries,
        replies,
    )
}

/// Generic #2 Pit-Bay Rival Racer dialogue (gets visibly salty/offended when knocked out of 2nd place!).
pub fn build_rival2_dlg(
    cond_beat_champ: &str,
    cond_beat_self: &str,
    vo: (&str, &str, &str),
    line_champ: &str,
    line_offended: &str,
    line_before: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(line_champ, vo.0, "", vec![rlink(0)]),
        voiced_entry(line_offended, vo.1, "", vec![rlink(1), rlink(0)]),
        voiced_entry(line_before, vo.2, "", vec![rlink(0)]),
    ];
    let replies = vec![
        reply_node("Try keeping up next run.", "", vec![]),
        reply_node("The timing board doesn't lie.", "", vec![]),
    ];
    wrap_dlg(
        vec![link(0, cond_beat_champ), link(1, cond_beat_self), rlink(2)],
        entries,
        replies,
    )
}

/// Generic #1 Pit-Bay Champion Racer dialogue (Nar Shaddaa / Onderon).
pub fn build_racer1_dlg(
    cond_beat_champ: &str,
    cond_beat_rival2: &str,
    vo: (&str, &str, &str),
    line_defeated: &str,
    line_after_rival2: &str,
    line_before: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(line_defeated, vo.0, "", vec![rlink(0)]),
        voiced_entry(line_after_rival2, vo.1, "", vec![rlink(0)]),
        voiced_entry(line_before, vo.2, "", vec![rlink(0)]),
    ];
    let replies = vec![reply_node("We'll see whose name stays on top.", "", vec![])];
    wrap_dlg(
        vec![link(0, cond_beat_champ), link(1, cond_beat_rival2), rlink(2)],
        entries,
        replies,
    )
}

/// Telos #2 Hot-Headed Rival (`Krex-Dorr`, Duros) -- intense back-and-forth rivalry with Champion Syla'na;
/// gets genuinely offended when you bump him out of 2nd place!
pub fn build_telos_rival2_dlg() -> Dlg {
    let entries = vec![
        // E0: You beat BOTH him and Syla'na!
        voiced_entry(
            "I... I don't believe it. First you bump me off second place, and now you actually took Syla'na's 0:38.00 record too?! ...Fine. I'm still ticked off, but at least she's not rubbing #1 in my face anymore. Next heat, I'm coming for BOTH of you.",
            "avo_durocmntl1",
            "",
            vec![rlink(4)],
        ),
        // E1: You just beat HIM (currently 2nd place -> offended!)
        voiced_entry(
            "Wait a second -- YOU beat my 0:41.00?! With some dusty custom relic dragged off a freighter?! That's ridiculous! The crosswind must've shifted, or the beacons glitched -- there is NO WAY a newcomer just knocked me down to third while I'm chasing Syla'na!",
            "avo_durocmntm2",
            "",
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        // E2: Before you beat 0:41.00 -- heated rivalry banter
        voiced_entry(
            "Don't get in my way, rookie. I clocked 0:41.00 on this skyway, and I'm about to knock Syla'na right off her throne. She thinks a slick drift line and a wink buys her this track -- wait till next heat, I'm taking #1 back!",
            "avo_durogrets1",
            "",
            vec![rlink(0), rlink(4)],
        ),
        // E3: Elaborates on the heated back-and-forth rivalry with Syla'na
        voiced_entry(
            "Rivalry? She stole my record by half a second last cycle, I shaved two seconds off hers the very next night, and then she pulled a 0:38.00 out of thin air! Beat 0:41.00 if you think you belong in this pit bay -- otherwise stay out of my slipstream.",
            "avo_durocmntm1",
            "",
            vec![rlink(4)],
        ),
        // E4: Salty comeback after you rub it in
        voiced_entry(
            "Hmph! Don't get smug yet! Syla'na's still sitting up at 0:38.00 laughing at both of us. Go try taking HER crown if you think you're so hot!",
            "avo_durocmnts1",
            "",
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("Sounds like you and Syla'na have quite a rivalry.", "", vec![rlink(3)]),
        reply_node("Just checking the board.", "", vec![]),
        reply_node("The timing board doesn't lie, Krex-Dorr.", "", vec![rlink(4)]),
        reply_node("Maybe tune your coils instead of making excuses.", "", vec![rlink(4)]),
        reply_node("I'll see you on the track.", "", vec![]),
    ];
    wrap_dlg(
        vec![link(0, S_SWP_TEL_GE3), link(1, S_SWP_TEL_GE2), rlink(2)],
        entries,
        replies,
    )
}

/// Telos #1 Swoop Champion (`Syla'na`, sleek black-leather Twi'lek `Twilek_Assasin_02`) --
/// hot rivalry with #2 Krex-Dorr; when you beat her `0:38.00` record, she turns sultry and flirty
/// (for BOTH male AND female Exile!) using authentic retail `AVO_TwilFSedu*` seductive Twi'lek VO,
/// and our Exile's ONLY reply is deadpan `"I have to go."` (leads strictly nowhere!).
pub fn build_telos_champ_dlg() -> Dlg {
    let entries = vec![
        // E0: Defeated by FEMALE Exile -- still gets sultry & flirty!
        voiced_entry(
            "Nice racing, gorgeous -- don't hold back on my account, maybe you can take me out for a ride next?",
            "avo_twilfsedul1",
            "",
            vec![rlink(0)],
        ),
        // E1: Defeated by MALE Exile -- exact sultry flirty line!
        voiced_entry(
            "Nice racing, handsome, maybe you can take me out for a ride next?",
            "avo_twilfsedum1",
            "",
            vec![rlink(0)],
        ),
        // E2: You already beat #2 Krex-Dorr and bruised his ego, now challenging her 0:38.00!
        voiced_entry(
            "Well, well... look who just bruised poor Krex-Dorr's ego. He's been glaring across the pit bay ever since you stole his second-place time. Think you've got enough fire in that custom manifold to beat my 0:38.00, hotshot?",
            "avo_twilflaffm1",
            "",
            vec![rlink(1), rlink(2)],
        ),
        // E3: Default confident Champion greeting before you beat her
        voiced_entry(
            "New face in my pit bay? Careful, darling -- Krex-Dorr over there has been burning out repulsor coils all month trying to touch my 0:38.00 track record, and he still eats my exhaust on the banked turn. Put a real time on the board and maybe I'll remember your name.",
            "avo_twilfgretm1",
            "",
            vec![rlink(1), rlink(2)],
        ),
        // E4: Banter about her hot back-and-forth rivalry with Krex-Dorr
        voiced_entry(
            "Every week. He steals the crown by a blink, struts around like a Hutt, and then I take it right back in one clean lap. Keeps the credits flowing -- and the view from #1 is much better.",
            "avo_twilfmockm1",
            "",
            vec![rlink(2)],
        ),
    ];
    let replies = vec![
        // R0: The ONLY reply after defeating her -- deadpan, leads nowhere!
        reply_node("I have to go.", "", vec![]),
        reply_node("You and Krex-Dorr trade first place back and forth a lot?", "", vec![rlink(4)]),
        reply_node("Watch the timing board -- I'm coming for 0:38.00.", "", vec![]),
    ];
    wrap_dlg(
        vec![
            link(0, S_SWP_TEL_CHMP_F),
            link(1, S_SWP_TEL_GE3),
            link(2, S_SWP_TEL_GE2),
            rlink(3),
        ],
        entries,
        replies,
    )
}

/// 2. Ebon Hawk Aegis-9 Tactical Flight Deck, Galaxy Economy & G0-T0 Stabilization Console (`pr_flight_deck`).
pub fn build_flight_deck_dlg() -> Dlg {
    build_flight_deck_dlg_for_econ(SpaceLoadout::default(), GalacticEconomy::default())
}

pub fn build_flight_deck_dlg_for(loadout: SpaceLoadout) -> Dlg {
    build_flight_deck_dlg_for_econ(loadout, GalacticEconomy::default())
}

pub fn build_flight_deck_dlg_for_econ(loadout: SpaceLoadout, econ: GalacticEconomy) -> Dlg {
    let mult = econ.upgrade_cost_mult();
    let disc_tag = if econ.republic_discount_active() { " [-15% REPUBLIC DISCOUNT]" } else { "" };
    let qaam_cost = ((COST_SPW_QAAM as f32) * mult).round() as u32;
    let ion_cost = ((COST_SPW_ION_PULSE as f32) * mult).round() as u32;
    let spw_summary = format!(
        "Ebon Hawk Special Weapons Bay{disc_tag}. Standard racks auto-rearm FREE before every sortie! Unlock advanced AC8 ordnance: QAAM High-Agility Anti-Ace Missiles [{}] | Heavy Ion Pulse Disruptor Cannon [{}] | Credits: {} cr.",
        if loadout.has_qaam() { "OWNED".to_string() } else { format!("{qaam_cost} cr") },
        if loadout.has_ion_pulse() { "OWNED".to_string() } else { format!("{ion_cost} cr") },
        loadout.credits,
    );
    let upg_summary = format!(
        "Ebon Hawk Tactical Parts & Systems Bay{disc_tag}. Ion Drives Tier {}/3 | Laser Coils & Turrets Tier {}/3 | Deflector Shields Tier {}/3 | Quick-Lock Avionics Tier {}/3 | Credits: {} cr.",
        loadout.engine_tier,
        loadout.turret_tier,
        loadout.shield_tier,
        loadout.avionics_tier,
        loadout.credits,
    );
    let eng_cost = ((500 * (loadout.engine_tier as u32 + 1)) as f32 * mult).round() as u32;
    let turr_cost = ((600 * (loadout.turret_tier as u32 + 1)) as f32 * mult).round() as u32;
    let shld_cost = ((550 * (loadout.shield_tier as u32 + 1)) as f32 * mult).round() as u32;
    let avio_cost = ((550 * (loadout.avionics_tier as u32 + 1)) as f32 * mult).round() as u32;

    let goto_brief = format!(
        "G0-T0 Economic Telemetry: Republic Stability {}% [{}] | Dominant Bloc: {} (REP {} / EXC {} / HUTT {} / MANDO {}). {} Active Perk: {}.",
        econ.republic_stability,
        econ.stability_label(),
        econ.dominant_faction().short_label(),
        econ.republic,
        econ.exchange,
        econ.hutt,
        econ.mandalorian,
        econ.goto_assessment(),
        econ.active_perk_summary(),
    );
    let goto_claim_reply = match econ.next_goto_milestone() {
        Some((tier, req, stipend, inf)) if econ.republic_stability >= req => format!(
            "[G0-T0 DIVIDEND READY!] Claim Stabilization Tier {tier} (+{stipend} cr, +{inf} G0-T0 Influence)"
        ),
        Some((tier, req, stipend, _)) => format!(
            "[G0-T0 Goal] Reach {req}% Republic Stability for Tier {tier} Dividend (+{stipend} cr) + Sync Frontier Contracts"
        ),
        None => "[G0-T0] All Republic Stabilization Dividends Claimed (Sync Deep-Space Contracts)".to_string(),
    };

    let entries = vec![
        voiced_entry(
            "Aegis-Nine tactical flight deck online, General. Discovered planetary Space Contracts also appear directly on the Ebon Hawk Galaxy Map! Select a sortie, review G0-T0's Galactic Economic Stabilization telemetry, or upgrade starship systems.",
            "pr_spc_hi",
            "",
            vec![rlink(19), rlink(0), rlink(1), rlink(2), rlink(3), rlink(14), rlink(5), rlink(6), rlink(4)],
        ),
        voiced_entry(
            "Vector locked: Peragus Debris Field. Hostile Sith interceptors and a patrol corvette are sweeping the volatile fuel-gas belt. Engage forward cannons and swiveling turrets to clear the sector.",
            "pr_spc_per",
            S_SPC_GO_PER,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Vector locked: Nar Shaddaa Orbit. Exchange raiders and armored gunships are running contraband under orbital ion-smog cover. Intercept the carrier barge and neutralize their escorts!",
            "pr_spc_nar",
            S_SPC_GO_NAR,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Vector locked: Onderon High Orbit. Vaklu starfighters and blockade traffic are locked in chaos above Iziz. Break through their interceptor wings or run for the Dxun corridor!",
            "pr_spc_ond",
            S_SPC_GO_OND,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Warning: deep-space coordinates confirmed beyond the Outer Rim. A True Sith Centurion-class dreadnought and recon wings are emerging from the hyperspace storm front. Hold fast, General--clear the vanguard!",
            "pr_spc_unk",
            S_SPC_GO_UNK,
            vec![rlink(4)],
        ),
        // Entry 5: AC8 Secondary Special Weapons Vendor Bay
        voiced_entry(
            &spw_summary,
            "pr_pd_vo_flt05",
            "",
            vec![rlink(7), rlink(8), rlink(13)],
        ),
        // Entry 6: AC8 Starship Parts Upgrade Bay
        voiced_entry(
            &upg_summary,
            "pr_pd_vo_flt06",
            "",
            vec![rlink(9), rlink(10), rlink(11), rlink(12), rlink(13)],
        ),
        // Entry 7: Upgrade installation confirmation
        voiced_entry(
            "Hardware installed and flight-tested, General. All Ebon Hawk systems green.",
            "pr_pd_vo_flt07",
            "",
            vec![rlink(5), rlink(6), rlink(13), rlink(4)],
        ),
        // Entry 8: Galactic Sidequest Contracts Board (Telos TSF / Mandalorian / Hutt Cartel / Exchange / Republic!)
        voiced_entry(
            "Outer Rim Bounty & Sidequest Holo-Board online, General. Five live multi-faction contracts active -- discover contracts on Telos, Nar Shaddaa, Onderon, Dxun, and Dantooine to unlock them directly on the Galaxy Map!",
            "pr_pd_vo_flt08",
            "",
            vec![rlink(21), rlink(15), rlink(16), rlink(17), rlink(18), rlink(13)],
        ),
        // Entry 9: Dxun Mandalorian Raid launch
        voiced_entry(
            "Vector locked: Dxun High Orbit! Neo-Crusader Davaab fighters, Basilisk war droids, a Jehavey'ir frigate, and a Kandosii dreadnought await live-fire combat drills!",
            "pr_pd_vo_flt09",
            S_SPC_GO_DXN,
            vec![rlink(4)],
        ),
        // Entry 10: Nal Hutta Cartel Yacht Heist launch
        voiced_entry(
            "Vector locked: Hutt Space! A gilded Minstrel-class Hutt pleasure yacht is slipping past customs under Chelandion heavy cruiser escort. Watch for Cartel interceptors!",
            "pr_pd_vo_flt10",
            S_SPC_GO_HUT,
            vec![rlink(4)],
        ),
        // Entry 11: Exchange Shadow Fleet launch
        voiced_entry(
            "Vector locked: Nar Shaddaa Shadow Sector! G0-T0's stealth-plated Vision command yacht and obsidian-gold Exchange Enforcers just dropped cloak. Engage at will!",
            "pr_pd_vo_flt11",
            S_SPC_GO_EXC,
            vec![rlink(4)],
        ),
        // Entry 12: Republic Heavy Fleet Clash launch
        voiced_entry(
            "Vector locked: Corellian Trade Spine! A Republic Swiftsure heavy battleship and commercial tanker convoy are under ambush by Sith and Exchange raiders. Move to intercept!",
            "pr_pd_vo_flt12",
            S_SPC_GO_REP,
            vec![rlink(4)],
        ),
        // Entry 13: G0-T0 Galactic Economy & Republic Stabilization Briefing (Rule 10: muted canonical NPC)
        voiced_entry(
            &goto_brief,
            "",
            "",
            vec![rlink(20), rlink(13), rlink(4)],
        ),
        // Entry 14: G0-T0 Dividend Claim & Deep-Space Contract Upload confirmation (Rule 10: muted canonical NPC)
        voiced_entry(
            "Acknowledged. Accounts reconciled and frontier space-lane anomalies uploaded to the Ebon Hawk's Galaxy Map. Keep the Republic's trade corridors intact -- profit requires order.",
            "",
            S_SPC_G0T0_CLM,
            vec![rlink(13), rlink(4)],
        ),
        // Entry 15: Telos Asteroid Belt TSF Exchange Ambush launch!
        voiced_entry(
            "Vector locked: Telos Outer Asteroid Belt! TSF intelligence confirms two armed Exchange supply frigates hauling illegal contraband under fighter escort. Disarm their turrets and missile launchers for TSF arrest, plunder the cargo, let enemies flee, or spare fleeing fighters and board the frigate for Force-Sight justice!",
            "pr_pd_vo_flt15",
            S_SPC_GO_TEL,
            vec![rlink(4)],
        ),
    ];

    let replies = vec![
        reply_node("[LAUNCH SORTIE 1] Peragus Debris Skirmish (Sith Corvette | 600 cr)", "", vec![rlink(1)]),
        reply_node("[LAUNCH SORTIE 2] Nar Shaddaa IGBC Convoy Raid (Exchange Carrier | 1,250 cr)", "", vec![rlink(2)]),
        reply_node("[LAUNCH SORTIE 3] Onderon Orbital Blockade (Vaklu vs. Republic Chaos | 1,800 cr)", "", vec![rlink(3)]),
        reply_node("[LAUNCH SORTIE 4] Unknown Regions True Sith Vanguard (Centurion Dreadnought | 3,000 cr)", "", vec![rlink(4)]),
        reply_node("[Stand down from Flight Deck]", "", vec![]),
        reply_node("[SPECIAL WEAPONS BAY] Unlock AC8 Secondary Ordnance (QAAM / Ion Pulse Cannon)", "", vec![rlink(5)]),
        reply_node("[STARSHIP PARTS BAY] Upgrade Ion Drives, Laser Coils, Deflectors & Quick-Lock Avionics", "", vec![rlink(6)]),
        reply_node(
            &if loadout.has_qaam() {
                "[OWNED] SPW3: QAAM High-Agility Anti-Ace Missiles (8/sortie FREE)".to_string()
            } else {
                format!("[UNLOCK SPW3] QAAM High-Agility Anti-Ace Missiles ({qaam_cost} cr)")
            },
            S_SPC_BUY_QAAM,
            vec![rlink(7)],
        ),
        reply_node(
            &if loadout.has_ion_pulse() {
                "[OWNED] SPW4: Heavy Ion Pulse Disruptor Cannon (6/sortie FREE)".to_string()
            } else {
                format!("[UNLOCK SPW4] Heavy Ion Pulse Disruptor Cannon ({ion_cost} cr)")
            },
            S_SPC_BUY_ION,
            vec![rlink(7)],
        ),
        reply_node(
            &if loadout.engine_tier >= 3 {
                "[MAX] Corellian Hyper-Tuned Ion Drives (Tier 3/3)".to_string()
            } else {
                format!("[UPGRADE] Corellian Hyper-Tuned Ion Drives Tier {} ({eng_cost} cr)", loadout.engine_tier + 1)
            },
            S_SPC_UP_ENG,
            vec![rlink(7)],
        ),
        reply_node(
            &if loadout.turret_tier >= 3 {
                "[MAX] Overcharged Laser Coils & Turret Servos (Tier 3/3)".to_string()
            } else {
                format!("[UPGRADE] Overcharged Laser Coils & Turrets Tier {} ({turr_cost} cr)", loadout.turret_tier + 1)
            },
            S_SPC_UP_TURR,
            vec![rlink(7)],
        ),
        reply_node(
            &if loadout.shield_tier >= 3 {
                "[MAX] Military Deflector Shields & Hull Plating (Tier 3/3)".to_string()
            } else {
                format!("[UPGRADE] Military Deflector Shields Tier {} ({shld_cost} cr)", loadout.shield_tier + 1)
            },
            S_SPC_UP_SHLD,
            vec![rlink(7)],
        ),
        reply_node(
            &if loadout.avionics_tier >= 3 {
                "[MAX] Quick-Lock Targeting Avionics Suite (Tier 3/3)".to_string()
            } else {
                format!("[UPGRADE] Quick-Lock Targeting Avionics Tier {} ({avio_cost} cr)", loadout.avionics_tier + 1)
            },
            S_SPC_UP_AVION,
            vec![rlink(7)],
        ),
        reply_node("[Back to Sortie Select]", "", vec![rlink(0)]),
        reply_node("[SIDEQUEST CONTRACTS] Mandalorian / Hutt Cartel / Exchange Vision / Republic Fleet", "", vec![rlink(8)]),
        reply_node("[CONTRACT 5] Dxun Orbit: Mandalorian Neo-Crusader Raid (Kandosii + Basilisks | 2,400 cr)", "", vec![rlink(9)]),
        reply_node("[CONTRACT 6] Hutt Space: Nal Hutta Cartel Yacht Heist (Minstrel Yacht + Cruiser | 2,600 cr)", "", vec![rlink(10)]),
        reply_node("[CONTRACT 7] Exchange Shadow Fleet: G0-T0's Vision Raid (Stealth Yacht + Enforcers | 2,800 cr)", "", vec![rlink(11)]),
        reply_node("[CONTRACT 8] Corellian Spine: Republic Heavy Fleet Clash (Swiftsure Battleship | 2,200 cr)", "", vec![rlink(12)]),
        reply_node(
            &format!("[G0-T0 REPUBLIC ECONOMY] Stability {}% ({}) | Dominant: {}", econ.republic_stability, econ.stability_label(), econ.dominant_faction().short_label()),
            "",
            vec![rlink(13)],
        ),
        reply_node(&goto_claim_reply, "", vec![rlink(14)]),
        reply_node("[CONTRACT 9 - TSF] Telos Asteroid Belt: Exchange Contraband Ambush (Disarm Frigates / Board | 2,400 cr)", "", vec![rlink(15)]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Lore-accurate G0-T0 Galactic Economy & Republic Stabilization introduction dialogue (`pr_g0t0_econ`).
fn build_goto_econ_intro_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "My calculations confirm the Republic's hyperlane economy is hemorrhaging toward total collapse. If you intend to preserve this fragile government -- or profit from its survival -- I have linked my economic stabilization telemetry to your Ebon Hawk Galaxy Map.",
            "",
            S_SPC_G0T0_INTRO,
            vec![rlink(0), rlink(1)],
        ),
        voiced_entry(
            "Simple. Clear Exchange raiders, Hutt blockade runners, and Sith patrols along key trade corridors marked on your Galaxy Map. As Republic Stability climbs, planetary vendors discount parts and I authorize substantial stabilization dividends.",
            "",
            "",
            vec![rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("How do I influence galactic trade stability from the Ebon Hawk?", "", vec![rlink(1)]),
        reply_node("Understood, G0-T0. I will review the economic telemetry on the Galaxy Map.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Lore-accurate Mandalore live-fire Dxun orbital space-trial introduction dialogue (`pr_mndo_trl`).
fn build_mando_trial_intro_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Your freighter survived Peragus and Telos, General, but Neo-Crusader pilots do not take reputations on faith. I have transmitted orbital war-exercise vectors over Dxun to your Galaxy Map -- fly against my Davaab wings and prove the Ebon Hawk still has teeth.",
            "",
            S_SPC_MANDO_INTRO,
            vec![rlink(0)],
        ),
    ];
    let replies = vec![
        reply_node("I accept the challenge, Mandalore. I will check the Galaxy Map vector.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_dialogue::model::res_text;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, gold: u32) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module_name.to_string();
        server.module.entry_area = module_name.to_string();
        let area_id = server.ids.allocate(false);
        let mut area = crate::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.gold = gold;
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        server.area = Some(area);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        Runner::new(server, Definitions::parse("").unwrap())
    }

    #[test]
    fn phase_d_dialogues_garage_upgrades_and_payouts() {
        for (name, dlg) in [
            ("pr_swp_garage", build_swoop_garage_dlg()),
            ("pr_flight_deck", build_flight_deck_dlg()),
            ("pr_g0t0_econ", build_goto_econ_intro_dlg()),
            ("pr_mndo_trl", build_mando_trial_intro_dlg()),
        ] {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name}");
            for (i, e) in dlg.entries.iter().enumerate() {
                let is_muted_or_staged = matches!(
                    (name, i),
                    ("pr_swp_garage", 8..=13)
                        | ("pr_flight_deck", 13 | 14)
                        | ("pr_g0t0_econ", 0 | 1)
                        | ("pr_mndo_trl", 0)
                );
                let vo = res_text(&e.sound);
                if is_muted_or_staged {
                    assert_eq!(e.no_vo, 1, "{name} E{i} muted/staged node must have no_vo = 1");
                    assert_eq!(e.sound_exists, 0, "{name} E{i} muted/staged node sound_exists = 0");
                    assert!(vo.is_empty(), "{name} E{i} muted/staged node must have empty sound, got {vo}");
                } else {
                    assert_eq!(e.no_vo, 0, "{name} E{i} voiced");
                    assert_eq!(e.sound_exists, 1, "{name} E{i} sound_exists");
                    assert!(!vo.is_empty() && vo.len() <= 16);
                }
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} ASCII");
            }
        }

        let mut r = make_runner("301nar", 5000);
        ensure_globals(&mut r);
        let base_speed = current_swoop_build(&r).top_speed_kmh();
        let _ = run_custom_dialogue_script(&mut r, S_SWP_BUY_B1, 0);
        let _ = run_custom_dialogue_script(&mut r, S_SWP_UP_ENG, 0);
        let _ = run_custom_dialogue_script(&mut r, S_SWP_PNT_2, 0);
        let upgraded = current_swoop_build(&r);
        assert_eq!(upgraded.chassis, 1);
        assert_eq!(upgraded.engine, 1);
        assert_eq!(upgraded.paint, 2);
        assert!(upgraded.top_speed_kmh() > base_speed + 50.0);

        // Queue & consume race launch + record Grand Prix win
        let _ = run_custom_dialogue_script(&mut r, S_SWP_GO_NAR, 0);
        assert!(matches!(
            take_pending_arcade_launch(),
            Some(ArcadeLaunch::Swoop {
                track: SwoopTrack::NarShaddaaGrandPrix,
                ..
            })
        ));
        record_swoop_result(&mut r, SwoopTrack::NarShaddaaGrandPrix, 1, 24.5);
        assert_eq!(get_global(&r, GLOBAL_SWOOP_CUP), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SWP_CUP, 0), Some(Some(1)));

        // Starfighter sortie launch, FREE magazine reset, permanent AC8 ship-part upgrade & payout
        let _ = run_custom_dialogue_script(&mut r, S_SPC_GO_UNK, 0);
        let launched_loadout = match take_pending_arcade_launch() {
            Some(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::UnknownRegionsVanguard,
                loadout,
                campaign_segment: None,
            }) => loadout,
            other => panic!("unexpected launch: {other:?}"),
        };
        assert_eq!(launched_loadout.concussion, MAX_CONCUSSION_MISSILES);
        assert_eq!(launched_loadout.proton_torps, MAX_PROTON_TORPEDOES);
        assert_eq!(launched_loadout.restock_all_cost(), 0);
        let mut after = launched_loadout;
        after.concussion = 16; // fired 8 concussion missiles (resets FREE next combat!)
        after.proton_torps = 5; // fired 3 proton torpedoes
        let spent_parts = after.buy_engine_upgrade(); // 500 cr permanent Ion Drive Tier 1!
        assert_eq!(spent_parts, 500);
        assert_eq!(after.engine_tier, 1);
        let gold_before = pc_gold(&r);
        record_starfighter_outcome(
            &mut r,
            StarfighterMission::UnknownRegionsVanguard,
            true,
            4800,
            after,
            spent_parts,
        );
        assert_eq!(get_global(&r, GLOBAL_SPACE_RANK), 1);
        assert_eq!(get_global(&r, GLOBAL_SPACE_ENG), 1);
        // Next sortie auto-rearms ALL magazines to 100% full for FREE!
        let next_bay = current_space_loadout(&r);
        assert_eq!(next_bay.concussion, MAX_CONCUSSION_MISSILES);
        assert_eq!(next_bay.proton_torps, MAX_PROTON_TORPEDOES);
        assert_eq!(next_bay.engine_tier, 1);
        assert_eq!(
            pc_gold(&r),
            gold_before + StarfighterMission::UnknownRegionsVanguard.reward_credits() - spent_parts
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SPC_ACE, 0), Some(Some(1)));
        // Unlock AC8 QAAM High-Agility Anti-Ace Missiles at the Flight Deck Vendor!
        let gold_pre_qaam = pc_gold(&r);
        let _ = run_custom_dialogue_script(&mut r, S_SPC_BUY_QAAM, 0);
        let after_qaam = current_space_loadout(&r);
        assert!(after_qaam.has_qaam());
        assert_eq!(after_qaam.qaam_missiles, MAX_QAAM_MISSILES);
        assert_eq!(pc_gold(&r), gold_pre_qaam - COST_SPW_QAAM);
    }

    #[test]
    fn swoop_record_rewards_are_one_time_and_forfeits_give_nothing() {
        let mut r = make_runner("211tel", 1000);
        ensure_globals(&mut r);
        let pc_xp = |r: &Runner| {
            crate::disturbances::exile_pc(r)
                .and_then(|id| r.creature_of(id))
                .map_or(0, |c| c.data.stats.experience)
        };

        // 1. Early forfeit (Esc -> 999s) gives ZERO credits and ZERO XP.
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 4, 999.0);
        assert_eq!(pc_gold(&r), 1000);
        assert_eq!(pc_xp(&r), 0);

        // 2. First time beating #3 (42.5s <= 44.0s) gives Bronze tier (187 cr, 25 XP).
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 3, 42.5);
        assert_eq!(pc_gold(&r), 1000 + 750 / 4);
        assert_eq!(pc_xp(&r), 25);

        // 3. Repeating Bronze (42.0s) gives ZERO extra credits/XP, but updates personal best!
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 3, 42.0);
        assert_eq!(pc_gold(&r), 1000 + 750 / 4);
        assert_eq!(pc_xp(&r), 25);
        assert!((player_best_time_s(&r, SwoopTrack::TelosOrbital).unwrap() - 42.0).abs() < 0.02);

        // 3b. Beating #2 Silver (40.5s <= 41.0s) grants cumulative Silver delta (50 XP total).
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 2, 40.5);
        assert_eq!(pc_gold(&r), 1000 + 750 / 2);
        assert_eq!(pc_xp(&r), 50);

        // 4. First time breaking the #1 Track Record (36.8s <= 38.0s) grants ONLY the remaining tier delta
        //    so total earned across the track equals exactly 750 cr + 75 XP!
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, 36.8);
        assert_eq!(pc_gold(&r), 1750);
        assert_eq!(pc_xp(&r), 75);

        // 5. Beating the #1 Track Record AGAIN (35.1s) must grant ZERO extra credits & ZERO extra XP,
        //    while still saving the faster #1 personal best!
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, 35.1);
        assert_eq!(pc_gold(&r), 1750, "repeat track record must not farm credits");
        assert_eq!(pc_xp(&r), 75, "repeat track record must not farm XP");
        assert!((player_best_time_s(&r, SwoopTrack::TelosOrbital).unwrap() - 35.1).abs() < 0.02);

        // 6. Becoming #1 Champion on Telos unlocks Master Class on Telos (one-time 1800 cr + 100 XP)!
        assert!(is_master_unlocked(&r, SwoopTrack::TelosOrbital));
        assert!(!is_apex_unlocked(&r));
        record_swoop_result_league(&mut r, SwoopTrack::TelosOrbital, SwoopLeague::Master, 1, 30.8);
        assert_eq!(pc_gold(&r), 1750 + 1800);
        assert_eq!(pc_xp(&r), 75 + 100);
        // Clearing Master unlocks Apex Overdrive & repeating Master awards ZERO extra credits/XP!
        assert!(is_apex_unlocked(&r));
        record_swoop_result_league(&mut r, SwoopTrack::TelosOrbital, SwoopLeague::Master, 1, 29.9);
        assert_eq!(pc_gold(&r), 1750 + 1800, "repeat Master clear must not farm credits");
        assert_eq!(pc_xp(&r), 75 + 100, "repeat Master clear must not farm XP");
        // Clearing Apex Overdrive awards one-time Apex purse (3000 cr + 100 XP) and never repeats!
        record_swoop_result_league(&mut r, SwoopTrack::TelosOrbital, SwoopLeague::Apex, 1, 26.9);
        assert_eq!(pc_gold(&r), 1750 + 1800 + 3000);
        assert_eq!(pc_xp(&r), 75 + 100 + 100);
        record_swoop_result_league(&mut r, SwoopTrack::TelosOrbital, SwoopLeague::Apex, 1, 26.2);
        assert_eq!(pc_gold(&r), 1750 + 1800 + 3000);
        assert_eq!(pc_xp(&r), 75 + 100 + 100);

        // Every planet stays strictly in the 75-100 XP band across Standard, Master, and Apex.
        for track in [
            SwoopTrack::TelosOrbital,
            SwoopTrack::DantooineTriOval,
            SwoopTrack::OnderonColiseum,
            SwoopTrack::NarShaddaaGrandPrix,
        ] {
            assert_eq!(track.league_xp(SwoopLeague::Standard), 75);
            assert_eq!(track.league_xp(SwoopLeague::Master), 100);
            assert_eq!(track.league_xp(SwoopLeague::Apex), 100);
        }
    }

    #[test]
    fn ebon_hawk_omits_and_purges_legacy_flight_deck_console() {
        let mut r = make_runner("003ebo", 0);
        assert!(module_lights("003ebo").is_empty());
        assert_eq!(ensure_module_spawns(&mut r), 0);
        let has_flight_deck = |runner: &Runner| {
            runner.server.area.as_ref().unwrap().list.iter().any(|&oid| {
                matches!(
                    runner.server.area.as_ref().unwrap().get(oid),
                    Some(Thing::Placeable(p))
                        if p.object.tag.eq_ignore_ascii_case(TAG_FLIGHT_DECK)
                            || p.template
                                .split(|&b| b == 0)
                                .next()
                                .unwrap_or(&[])
                                .eq_ignore_ascii_case(TPL_FLIGHT_DECK.as_bytes())
                )
            })
        };
        assert!(!has_flight_deck(&r), "003ebo must not spawn pr_flight_deck");

        // Legacy save containing baked Flight Deck Console in 003ebo is purged cleanly on load.
        let (_, spawned_legacy) = spawn_placeable(
            &mut r,
            TAG_FLIGHT_DECK,
            TPL_FLIGHT_DECK,
            "Aegis-9 Starfighter Flight Deck Console",
            DLG_FLIGHT_DECK,
            S_OBJ_FLIGHT_USE,
            [45.0, 46.6, 1.8000],
            0.65,
        );
        assert!(spawned_legacy);
        assert!(has_flight_deck(&r));
        assert_eq!(ensure_module_spawns(&mut r), 0);
        assert!(!has_flight_deck(&r), "legacy pr_flight_deck in 003ebo must be purged on load");
    }

    #[test]
    fn live_phase_d_entities_spawn_grounded_across_all_five_modules() {
        let game = std::path::PathBuf::from(
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        );
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        for module in ["003ebo", "211tel", "502ond", "301nar"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            let spawned = ensure_module_spawns(&mut runner);
            if module == "003ebo" {
                assert_eq!(spawned, 0, "003ebo must not spawn pr_flight_deck");
                assert!(module_lights("003ebo").is_empty());
                continue;
            }
            assert!(spawned >= 1, "{module}: expected Phase D entities");
            let area = runner.server.area.as_ref().unwrap();
            let mut checked = 0usize;
            for &oid in &area.list {
                let (tag, pos) = match area.get(oid) {
                    Some(Thing::Placeable(p)) if p.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position())
                    }
                    Some(Thing::Creature(c)) if c.data.object.tag.starts_with(b"pr_") => {
                        assert_ne!(c.data.stats.head, 0, "{module}: Rixx missing head=1!");
                        (String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position())
                    }
                    _ => continue,
                };
                let pt = [pos[0], pos[1], pos[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "{module}/{tag} at {pos:?} is NOT walkable!"
                );
                let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
                if tag.starts_with("pr_swp_mn") {
                    // Overhead canopy ceiling monitors hang ~3.25 m above the walkable floor.
                    assert!(
                        (pos[2] - wz) >= 2.0 && (pos[2] - wz) <= 4.5,
                        "{module}/{tag}: ceiling monitor height {} above wok={wz}",
                        pos[2] - wz
                    );
                } else {
                    assert!(
                        (pos[2] - wz).abs() < 0.06,
                        "{module}/{tag}: z={} vs wok={wz}",
                        pos[2]
                    );
                }
                checked += 1;
            }
            assert!(checked >= 1, "{module}: no pr_* entities checked");
        }
    }

    #[test]
    fn post_peragus_ebon_hawk_hides_galactic_economy_and_sanitizes_premature_unknown_rim() {
        let mut r = make_runner("003ebo", 1000);
        // Post-Peragus hyperspace (`003EBO_BACKGROUND = 8`), no G0-T0, no Mandalore, no Telos arrival!
        set_global(&mut r, "003EBO_BACKGROUND", 8);
        ensure_globals(&mut r);

        assert!(!is_galactic_economy_unlocked(&r), "G0-T0 economy must stay locked right after Peragus");
        assert!(!is_space_sorties_unlocked(&r), "no space sorties unlocked right after Peragus");
        assert!(discovered_missions(&r).is_empty(), "post-Peragus 003ebo must have zero Galaxy Map contracts");
        assert_eq!(discover_missions_for_module(&mut r, "003ebo"), 0);
        assert!(
            !discover_space_mission(&mut r, StarfighterMission::UnknownRegionsVanguard),
            "UnknownRegionsVanguard must NOT be discoverable right after Peragus (e.g. talking to Kreia/T3)"
        );
        assert!(
            !discover_space_mission(&mut r, StarfighterMission::PeragusDebris),
            "PeragusDebris must NOT auto-show right after Peragus"
        );
        assert!(
            !discover_space_mission(&mut r, StarfighterMission::ExchangeShadowFleet),
            "G0-T0 contracts must NOT unlock before G0-T0 joins"
        );

        // Simulate an existing post-Peragus save that prematurely had UnknownRegionsVanguard +
        // PeragusDebris + ExchangeShadowFleet stamped in `PR_SPC_DISC`:
        let stale_mask = StarfighterMission::UnknownRegionsVanguard.bit()
            | StarfighterMission::PeragusDebris.bit()
            | StarfighterMission::ExchangeShadowFleet.bit();
        set_space_mask16(&mut r, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI, stale_mask);
        assert!(
            !is_mission_discovered(&r, StarfighterMission::UnknownRegionsVanguard),
            "premature UnknownRegionsVanguard bit in existing save must be filtered out"
        );
        assert!(discovered_missions(&r).is_empty(), "all premature bits must be hidden");
        assert_eq!(galactic_economy(&r).discovered_count(), 0);

        // Entering 003ebo scrubs the premature bits cleanly from `PR_SPC_DISC`.
        assert_eq!(ensure_module_spawns(&mut r), 0);
        assert_eq!(get_space_mask16(&r, GLOBAL_SPACE_DISCOVERED, GLOBAL_SPACE_DISCOVERED_HI), 0);

        // Arriving on Telos BEFORE Varek / G0-T0 / Mandalore still keeps Galaxy Map clean!
        r.server.module.name = "201tel".to_string();
        r.server.module.entry_area = "201tel".to_string();
        crate::load::sync_telos_arrival_flag(&mut r.server);
        assert!(!is_galactic_economy_unlocked(&r), "economy still locked on Telos before G0-T0");
        assert_eq!(discover_missions_for_module(&mut r, "201tel"), 0);
        assert!(discovered_missions(&r).is_empty());

        // Accepting Varek's TSF Ambush quest on Telos unlocks ONLY TelosExchangeAmbush!
        crate::telos_ambush::set_global(&mut r, crate::telos_ambush::GLOBAL_TSF_AMBUSH, 1);
        assert!(discover_space_mission(&mut r, StarfighterMission::TelosExchangeAmbush));
        assert_eq!(discovered_missions(&r), vec![StarfighterMission::TelosExchangeAmbush]);
        assert!(is_space_sorties_unlocked(&r));
        assert!(!is_galactic_economy_unlocked(&r));

        // Mandalore space-trial intro on Dxun (`403dxn`) unlocks DxunMandalorianRaid (still no G0-T0 economy)!
        r.server.module.name = "403dxn".to_string();
        r.server.module.entry_area = "403dxn".to_string();
        assert!(handle_companion_space_intro(&mut r, "mandalore"));
        assert!(is_mission_discovered(&r, StarfighterMission::DxunMandalorianRaid));
        assert!(!is_galactic_economy_unlocked(&r));
        assert!(
            !discover_space_mission(&mut r, StarfighterMission::UnknownRegionsVanguard),
            "UnknownRegionsVanguard still locked until late-game Enclave / 3+ Masters"
        );

        // G0-T0 recruitment/dialogue intro aboard `003ebo` unlocks Galactic Economy + G0-T0/Nar Shaddaa contracts!
        r.server.module.name = "003ebo".to_string();
        r.server.module.entry_area = "003ebo".to_string();
        assert!(handle_companion_space_intro(&mut r, "g0t0"));
        assert!(is_galactic_economy_unlocked(&r));
        assert!(is_mission_discovered(&r, StarfighterMission::ExchangeShadowFleet));
        assert!(discover_space_mission(&mut r, StarfighterMission::RepublicConvoyEscort));

        // Late-game Enclave (`000_Jedi_Found >= 3`) + space ops unlocks UnknownRegionsVanguard!
        set_global(&mut r, "000_Jedi_Found", 3);
        assert!(discover_space_mission(&mut r, StarfighterMission::UnknownRegionsVanguard));
        assert!(is_mission_discovered(&r, StarfighterMission::UnknownRegionsVanguard));
    }

    #[test]
    fn planetary_discovery_galactic_economy_and_goto_republic_stabilization() {
        let mut r = make_runner("202tel", 3000);
        // Attach a PartyTable with G0-T0 (NPC index 3) & Mandalore (NPC index 2) recruited
        // so lore-gated contracts and G0-T0 influence updates exercise the full post-recruitment flow!
        let mut npcs: Vec<tsl_formats::save::party::Availability> = (0..12)
            .map(|_| tsl_formats::save::party::Availability {
                available: false,
                selectable: false,
            })
            .collect();
        npcs[NPC_MANDALORE].available = true;
        npcs[NPC_G0T0].available = true;
        r.server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 3000,
            components: 0,
            chemicals: 0,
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
            influence: vec![50; 12],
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
        ensure_globals(&mut r);
        assert!(is_galactic_economy_unlocked(&r));
        assert!(is_mandalorian_space_ops_unlocked(&r));
        let init_econ = galactic_economy(&r);
        assert_eq!(init_econ.republic_stability, 38);
        assert_eq!(init_econ.discovered_count(), 0);
        assert_eq!(init_econ.store_markup_delta(), 0);

        // 1. With Telos arrived + G0-T0 & Mandalore recruited, visiting planetary hubs discovers regional Space Contracts!
        assert_eq!(discover_missions_for_module(&mut r, "202tel"), 3);
        assert!(is_mission_discovered(&r, StarfighterMission::PeragusDebris));
        assert!(is_mission_discovered(&r, StarfighterMission::TelosExchangeAmbush));
        assert!(is_mission_discovered(&r, StarfighterMission::RepublicConvoyEscort));
        assert!(!is_mission_discovered(&r, StarfighterMission::NalHuttaYachtHeist));
        assert_eq!(discover_missions_for_module(&mut r, "301nar"), 3);
        assert!(is_mission_discovered(&r, StarfighterMission::NalHuttaYachtHeist));
        assert!(is_mission_discovered(&r, StarfighterMission::ExchangeShadowFleet));
        assert_eq!(discover_missions_for_module(&mut r, "403dxn"), 1);
        assert!(is_mission_discovered(&r, StarfighterMission::DxunMandalorianRaid));

        // 2. Launching straight from Galaxy Map queues the exact sortie!
        launch_space_mission_from_galaxy(&mut r, StarfighterMission::RepublicConvoyEscort);
        assert!(matches!(
            take_pending_arcade_launch(),
            Some(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::RepublicConvoyEscort,
                ..
            })
        ));

        // 3. Clearing Republic Convoy Escort + Unknown Regions Vanguard stabilizes the Republic (>= 65%),
        //    boosts G0-T0 Influence, unlocks the -15% Republic Trade Discount & HoloNet Economy Wire!
        let lo = current_space_loadout(&r);
        record_starfighter_outcome(&mut r, StarfighterMission::RepublicConvoyEscort, true, 5200, lo, 0);
        let econ1 = galactic_economy(&r);
        assert_eq!(econ1.republic_stability, 38 + 18); // 56% -> eligible for G0-T0 Tier 1!
        assert_eq!(econ1.republic, 35 + 22);
        assert_eq!(r.server.party.table.as_ref().unwrap().influence[3], 53); // +3 auto G0-T0 Influence!
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SPC_ECON, 0), Some(Some(1)));

        // Claim G0-T0 Tier 1 Stabilization Dividend (+1,000 cr, +6 G0-T0 Influence)!
        let g_pre = pc_gold(&r);
        assert!(claim_goto_stabilization_dividend(&mut r));
        assert_eq!(pc_gold(&r), g_pre + 1000);
        assert_eq!(r.server.party.table.as_ref().unwrap().influence[3], 59);
        assert!(!claim_goto_stabilization_dividend(&mut r), "Tier 2 requires 75% stability");

        // Second clean victory pushes Republic Stability to 78% -> unlocks -15% store & ship-parts discount!
        record_starfighter_outcome(&mut r, StarfighterMission::UnknownRegionsVanguard, true, 6400, lo, 0);
        let econ2 = galactic_economy(&r);
        assert_eq!(econ2.republic_stability, 78);
        assert!(econ2.republic_discount_active());
        assert_eq!(econ2.store_markup_delta(), -15);
        assert!(claim_goto_stabilization_dividend(&mut r), "Tier 2 (75%) must now be claimable");

        // 4. Dark-Side piracy against neutral vessels drops Republic Stability & costs G0-T0 Influence!
        let inf_pre_piracy = r.server.party.table.as_ref().unwrap().influence[3];
        record_starfighter_outcome_full(
            &mut r,
            StarfighterMission::OnderonBlockade,
            false,
            800,
            lo,
            0,
            0,
            0,
            2,
            false,
            false,
            12,
            None,
        );
        let econ3 = galactic_economy(&r);
        assert!(econ3.republic_stability < econ2.republic_stability);
        assert!(econ3.hutt > econ2.hutt);
        assert!(r.server.party.table.as_ref().unwrap().influence[3] < inf_pre_piracy);

        // 5. HK-47 assembly check accurately gates the ventral turret on actual KOTOR II story state!
        assert!(!is_hk47_assembled(&r), "HK-47 starts unassembled before parts are collected");
        assert!(!current_space_loadout(&r).hk47_assembled);
        set_bool_global(&mut r, "000_HK_Alive", true);
        assert!(is_hk47_assembled(&r), "Assembling HK-47 (000_HK_Alive) must bring ventral turret online");
        assert!(current_space_loadout(&r).hk47_assembled);
    }

    #[test]
    fn onderon_421dxn_exit_queues_dxun_escape_and_landing_movies() {
        let candidates = [
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        ];
        let Some(game) = candidates
            .iter()
            .map(std::path::PathBuf::from)
            .find(|p| p.join("chitin.key").is_file())
        else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "421dxn").expect("load 421dxn");
        let mut r = Runner::new(server, defs);
        PENDING_DXUN_POSTLAND_DLG.store(false, Ordering::SeqCst);

        let lo = current_space_loadout(&r);
        record_starfighter_outcome_full(
            &mut r,
            StarfighterMission::OnderonBlockade,
            true,
            4200,
            lo,
            0,
            600,
            5,
            0,
            true,
            false,
            0,
            Some(SpaceTurretSegment::DxunApproach421),
        );

        // Exact retail Dxun post-escape globals (`a_dxun_cs` parity) so 003EBO arrives on Dxun
        // with jungle skybox & ramp to 401DXN without re-triggering pre-battle `attond.dlg`!
        assert_eq!(get_global(&r, "401DXN_STARTED"), 3);
        assert_eq!(get_global(&r, "003EBO_BACKGROUND"), 4);
        assert_eq!(get_global(&r, "003EBO_RETURN_DEST"), 4);
        assert!(PENDING_DXUN_POSTLAND_DLG.swap(false, Ordering::SeqCst));

        // Stepping one frame drains StartNewModule("003EBO", "", "OndScn03", "OndMov03", ...)
        // and requests PlayLoadModuleMovies with both existing retail Dxun cinematics!
        let mut obs = crate::script::Quiet;
        r.frame(16_000, &mut obs);
        assert_eq!(r.server.presentation.module, "003EBO");
        assert!(
            r.server.movies.requests.iter().any(|req| {
                req.movies == vec!["OndScn03".to_string(), "OndMov03".to_string()]
            }),
            "Onderon 421dxn completion must lead directly into existing Dxun escape & landing movies! requests={:?} load={:?}",
            r.server.movies.requests,
            r.server.movies.load
        );
    }

    #[test]
    fn nar_shaddaa_swoop_assets_spawn_in_swoop_den_and_migrate_legacy_street_saves() {
        let mut r = make_runner("301nar", 2000);
        // Simulate a legacy save with all 3 Swoop sidequest assets baked in the street (Y ~ 26.0).
        let _ = spawn_placeable(
            &mut r,
            TAG_SWOOP_KIOSK,
            TPL_SWOOP_KIOSK,
            "Legacy Street Terminal",
            DLG_SWOOP_GARAGE,
            S_OBJ_SWOOP_USE,
            [-64.0, 26.0, NAR_PIT_Z],
            0.85,
        );
        let _ = spawn_placeable(
            &mut r,
            TAG_SWOOP_RACER,
            TPL_SWOOP_RACER,
            "Legacy Street Racer",
            DLG_SWOOP_GARAGE,
            S_OBJ_SWOOP_USE,
            [-58.5, 26.0, NAR_PIT_Z],
            -2.0,
        );
        let _ = spawn_rixx(&mut r, [-61.2, 25.5, NAR_PIT_Z], -FRAC_PI_2);

        // Entering 301nar must purge all 3 legacy street objects and respawn them in Swoop Den (301nark).
        let spawned = ensure_module_spawns(&mut r);
        assert_eq!(spawned, 3, "legacy street assets must be purged and respawned inside 301nark");

        let area = r.server.area.as_ref().unwrap();
        let mut found = std::collections::BTreeMap::<String, Vec<[f32; 3]>>::new();
        for &oid in &area.list {
            let entry = match area.get(oid) {
                Some(Thing::Placeable(p)) => {
                    Some((String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position()))
                }
                Some(Thing::Creature(c)) if c.data.object.tag == TAG_SWOOP_RIXX => {
                    Some((String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position()))
                }
                _ => None,
            };
            if let Some((tag, pos)) = entry {
                found.entry(tag).or_default().push(pos);
            }
        }

        for want in ["pr_swoop_kiosk", "pr_swoop_racer", "pr_swp_rixx"] {
            let positions = found.get(want).unwrap_or_else(|| panic!("missing {want}"));
            assert_eq!(positions.len(), 1, "expected exactly 1 {want} after migration, got {positions:?}");
            let pos = positions[0];
            assert!(
                (-60.0..=-52.5).contains(&pos[0]) && (52.0..=60.0).contains(&pos[1]),
                "{want} must sit inside 301nark Swoop Den, got {pos:?}"
            );
        }

        // Light must also sit inside the 301nark Swoop Den bay.
        let lights = module_lights("301nar");
        assert_eq!(lights.len(), 1);
        assert!(
            (-60.0..=-52.5).contains(&lights[0].position[0])
                && (52.0..=60.0).contains(&lights[0].position[1]),
            "301nar swoop light must sit inside 301nark, got {:?}",
            lights[0].position
        );

        // Second pass must be idempotent (zero objects purged or duplicated once in Swoop Den).
        assert_eq!(ensure_module_spawns(&mut r), 0);
    }

    #[test]
    fn swoop_race_never_double_rewards_across_vanilla_race_masters() {
        let spawn_npc = |r: &mut Runner, tag: &[u8]| -> u32 {
            let id = r.server.ids.allocate(false);
            let mut c = tsl_world::Creature::new(id);
            c.object.tag = tag.to_vec();
            r.server.register_creature(c, None);
            id.0
        };

        // Test all 3 vanilla planetary Race Masters: Telos (SwoopMC), Nar Shaddaa (Modo), Onderon (qimtiq).
        for (hub, track, master_tag, champ_global, winning_s) in [
            ("207tel", SwoopTrack::TelosOrbital, b"SwoopMC" as &[u8], "207TEL_Swoop_Champ", 36.4),
            ("301nar", SwoopTrack::NarShaddaaGrandPrix, b"Modo", "301NAR_Swoop_Champ", 32.8),
            ("503ond", SwoopTrack::OnderonColiseum, b"qimtiq", "503OND_Swoop_Champ", 34.1),
        ] {
            let expected_prize = track.prize_credits();
            let mut r = make_runner(hub, 1000);
            ensure_globals(&mut r);
            let master_id = spawn_npc(&mut r, master_tag);
            let bystander_id = spawn_npc(&mut r, b"some_quest_npc");

            // Before winning in Phase D, vanilla `a_givecredits` passes through untouched (returns None).
            assert!(!has_phase_d_swoop_payout(&r, track));
            assert_eq!(run_custom_dialogue_script(&mut r, "a_givecredits", master_id), None);

            // Win the track once via Phase D -> pays exact single prize + 75 XP and sets vanilla Champion global.
            record_swoop_result(&mut r, track, 1, winning_s);
            assert_eq!(pc_gold(&r), 1000 + expected_prize, "{hub}: single payout mismatch");
            assert_eq!(get_global(&r, champ_global), 1, "{hub}: vanilla champion global preserved");
            assert!(has_phase_d_swoop_payout(&r, track));

            // Returning to the hub triggers `ensure_module_spawns`: on Telos it also sets `SwoopMC`
            // local bool 36 = 1 so `207swpmc.dlg` hides the duplicate "What's my prize?" (+500 cr) reply!
            let _ = ensure_module_spawns(&mut r);
            if hub == "207tel" {
                let b36 = r.engine_call(
                    "GetLocalBoolean",
                    &[Value::Object(master_id), Value::Int(36)],
                    master_id,
                );
                assert!(
                    matches!(b36, crate::script::Answer::Push(ref v) if matches!(v.first(), Some(Value::Int(bits)) if *bits != 0)),
                    "207tel SwoopMC local bool 36 must be set (bit 1<<4 = 16) to hide duplicate prize node, got {b36:?}"
                );
            }

            // Vanilla Race Master `a_givecredits` is intercepted (`Some(None)`) so credits stay strictly single-paid!
            assert_eq!(
                run_custom_dialogue_script(&mut r, "a_givecredits", master_id),
                Some(None),
                "{hub}: duplicate vanilla race master a_givecredits must be suppressed"
            );
            assert_eq!(pc_gold(&r), 1000 + expected_prize, "{hub}: gold must remain strictly single-paid");

            // Unrelated NPCs in the exact same module still pass `a_givecredits` through to vanilla VM!
            assert_eq!(
                run_custom_dialogue_script(&mut r, "a_givecredits", bystander_id),
                None,
                "{hub}: non-swoop NPC a_givecredits must never be suppressed"
            );
        }
    }

    #[test]
    fn swoop_pit_props_stamp_and_upgrade_pr_pit_templates() {
        let expected: [(&[u8], &str); 12] = [
            (TAG_SWOOP_KIOSK, "pr_pit_info"),
            (TAG_SWOOP_EXIT, "pr_pit_comp"),
            (b"pr_swp_mcn", "pr_pit_comp"),
            (b"pr_swp_lck", "pr_pit_lck"),
            (b"pr_swp_flk", "pr_pit_flk"),
            (b"pr_swp_bnc", "pr_pit_bnc"),
            (b"pr_swp_rep", "pr_pit_rep"),
            (b"pr_swp_wrk", "pr_pit_wrk"),
            (b"pr_swp_br1", "pr_pit_cyl"),
            (b"pr_swp_br2", "pr_pit_cyl"),
            (b"pr_swp_mn1", "pr_pit_mon"),
            (b"pr_swp_mn2", "pr_pit_mon"),
        ];
        let tpl_of = |r: &Runner, tag: &[u8]| -> String {
            let pid = find_placeable_by_tag(r, tag)
                .unwrap_or_else(|| panic!("missing placeable {}", String::from_utf8_lossy(tag)));
            let Some(Thing::Placeable(p)) = r.server.area.as_ref().unwrap().get(ObjectId(pid)) else {
                panic!("not a placeable");
            };
            let end = p.template.iter().position(|&b| b == 0).unwrap_or(p.template.len());
            String::from_utf8_lossy(&p.template[..end]).into_owned()
        };

        // 1. Fresh spawn stamps all 12 `pr_pit_*` templates across Telos, Nar Shaddaa, and Onderon pits.
        for module in ["211tel", "371nar", "510ond"] {
            let mut r = make_runner(module, 0);
            assert!(ensure_module_spawns(&mut r) > 0);
            for &(tag, want) in &expected {
                assert_eq!(
                    tpl_of(&r, tag),
                    want,
                    "{module}: fresh {} template mismatch",
                    String::from_utf8_lossy(tag)
                );
            }
            // Authentic retail bike / engine / tools / generator remain empty-template retail MDLs.
            for retail_tag in [TAG_SWOOP_RACER, b"pr_swp_bk2" as &[u8], b"pr_swp_eng", b"pr_swp_tls", b"pr_swp_gen"] {
                assert_eq!(tpl_of(&r, retail_tag), "", "{module}: retail prop must keep empty template");
            }
        }

        // 2. Existing save migration: wipe all 12 templates to empty (legacy save) and re-run
        //    `ensure_module_spawns` -> every placeable must upgrade in place with zero duplicates!
        let mut r_legacy = make_runner("211tel", 0);
        assert!(ensure_module_spawns(&mut r_legacy) > 0);
        for &(tag, _) in &expected {
            let pid = find_placeable_by_tag(&r_legacy, tag).unwrap();
            if let Some(Thing::Placeable(p)) = r_legacy.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pid)) {
                p.template = [0u8; 16];
            }
        }
        assert_eq!(ensure_module_spawns(&mut r_legacy), 0, "migration must upgrade in place without respawning");
        for &(tag, want) in &expected {
            assert_eq!(
                tpl_of(&r_legacy, tag),
                want,
                "legacy save {} must upgrade to {want}",
                String::from_utf8_lossy(tag)
            );
        }
    }

    #[test]
    fn citadel_return_uses_controlled_companion_leader_for_solo_mode_yard_and_tsf_wing() {
        let mut r = make_runner("201tel", 500);
        let exile_id = crate::disturbances::exile_pc(&r).unwrap();

        // Add companion Atton in party and make Atton the active Solo-Mode controlled leader!
        let comp_id = r.server.ids.allocate(false);
        let mut comp = tsl_world::Creature::new(comp_id);
        comp.object.tag = b"atton".to_vec();
        comp.party_member = 1;
        // Exile remains on the 201tel promenade while controlled companion Atton is inside Module 074 Yard.
        if let Some(area) = r.server.area.as_mut() {
            area.set_position(
                ObjectId(exile_id),
                crate::citadel_hangar_shop::PORT_201_RETURN.map(f32::to_bits),
                true,
            );
            comp.object
                .set_position(crate::citadel_hangar_shop::YARD_LAUNCH_POS.map(f32::to_bits), false);
            area.objects.insert(
                comp_id,
                Thing::Creature(Box::new(crate::area::Creature {
                    data: comp,
                    pathfind: tsl_walkmesh::Walker::new(comp_id.0, 0.4, 0.5, 1.8),
                })),
            );
            area.add_to_list(comp_id);
        }
        r.server.party.creatures.push(comp_id.0);
        r.server.party.controlled = Some(comp_id.0);

        // Docking back at Docking126 must detect controlled companion inside the Yard and return them cleanly!
        push_arcade_outcome(ArcadeOutcome::Citadel(
            crate::citadel_orbital::CitadelMissionResult {
                kind: crate::citadel_orbital::CitadelMissionKind::FreeRoamDiscovery,
                succeeded: true,
                docked_module: Some(crate::citadel_orbital::CitadelModuleId::Docking126),
                discovered_mask: crate::citadel_orbital::CANON_MODULES_MASK,
                runners_disabled: 0,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        ));
        drain_arcade_outcomes(&mut r);

        let comp_pos = r.creature_of(comp_id.0).unwrap().data.object.position();
        assert!(
            comp_pos[0] < 100.0 && comp_pos[1] > -60.0,
            "Solo-mode controlled companion must return from Module 074 Yard to 201tel Docking concourse, got {comp_pos:?}"
        );
    }

    #[test]
    fn tsf_interdiction_patrol_returns_party_inside_202tel_tsf_hangar_grounded_on_walkmesh() {
        let mut r = make_runner("202tel", 500);
        let exile_id = crate::disturbances::exile_pc(&r).unwrap();
        let _ = crate::telos_tsf_dispatch::ensure_module_hooks(&mut r);

        // Place Exile inside the 202tel TSF Shuttle Hangar before patrol scramble.
        if let Some(area) = r.server.area.as_mut() {
            area.set_position(
                ObjectId(exile_id),
                crate::telos_tsf_dispatch::TSF_HANGAR_TERM_POS.map(f32::to_bits),
                true,
            );
        }

        // Complete a real TSF Interdiction Patrol (2 runners ion-disabled).
        push_arcade_outcome(ArcadeOutcome::Citadel(
            crate::citadel_orbital::CitadelMissionResult {
                kind: crate::citadel_orbital::CitadelMissionKind::TsfInterdictionPatrol,
                succeeded: true,
                docked_module: Some(crate::citadel_orbital::CitadelModuleId::Entertainment081),
                discovered_mask: crate::citadel_orbital::CANON_MODULES_MASK,
                runners_disabled: 2,
                runners_destroyed: 1,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        ));
        drain_arcade_outcomes(&mut r);

        let pos = r.creature_of(exile_id).unwrap().data.object.position();
        assert!(
            pos[0] >= crate::telos_tsf_dispatch::TSF_HANGAR_X[0]
                && pos[0] <= crate::telos_tsf_dispatch::TSF_HANGAR_X[1]
                && pos[1] >= crate::telos_tsf_dispatch::TSF_HANGAR_Y[0]
                && pos[1] <= crate::telos_tsf_dispatch::TSF_HANGAR_Y[1],
            "Completed TSF patrol must return pilot inside 202tel TSF Shuttle Hangar for Korr debrief, got {pos:?}"
        );
        assert!(
            (pos[1] - crate::telos_tsf_dispatch::TSF_PROMENADE_RETURN[1]).abs() > 50.0,
            "Completed TSF patrol must NOT dump pilot onto the far-west Promenade"
        );
        let wm = &r.server.area.as_ref().unwrap().walkmesh;
        assert_eq!(
            wm.position_walkable(pos),
            Ok(true),
            "TSF Shuttle Hangar return point must sit on walkable TSF Back Offices floor"
        );
        let (floor_z, _) = wm.compute_height(pos, true, None).expect("height query");
        assert!(
            (floor_z - crate::telos_tsf_dispatch::TSF_WING_Z).abs() < 0.05,
            "TSF Shuttle Hangar return Z must match TSF_WING_Z, got {floor_z:?}"
        );
    }

    #[test]
    fn phase_d_rule10_muted_canonical_npcs_and_bespoke_vo_assets_are_valid() {
        let garage = build_swoop_garage_dlg();
        let deck = build_flight_deck_dlg();
        let goto_intro = build_goto_econ_intro_dlg();
        let mando_intro = build_mando_trial_intro_dlg();

        // 1. All 5 canonical G0-T0 / Mandalore nodes MUST be strictly muted (zero voice cloning,
        // zero mismatched retail VO).
        let muted: [(&str, &Node); 5] = [
            ("pr_flight_deck::E13", &deck.entries[13]),
            ("pr_flight_deck::E14", &deck.entries[14]),
            ("pr_g0t0_econ::E0", &goto_intro.entries[0]),
            ("pr_g0t0_econ::E1", &goto_intro.entries[1]),
            ("pr_mndo_trl::E0", &mando_intro.entries[0]),
        ];
        for (label, node) in muted {
            assert_eq!(res_text(&node.sound), "", "{label}: canonical NPC sound must be empty");
            assert_eq!(node.no_vo, 1, "{label}: no_vo must be 1");
            assert_eq!(node.sound_exists, 0, "{label}: sound_exists must be 0");
            assert_eq!(node.wait_flags, 0, "{label}: wait_flags must be 0");
        }

        // 2. All 11 bespoke Swoop Garage & Aegis-9 Flight Deck nodes MUST map uniquely to valid
        // 48 kHz mono PCM16 WAV + binary LIP V1.0 files in pack/override/.
        let expected: [(&str, &Node, &str); 11] = [
            ("pr_swp_garage::E6", &garage.entries[6], "pr_pd_vo_swp06"),
            ("pr_swp_garage::E7", &garage.entries[7], "pr_pd_vo_swp07"),
            ("pr_flight_deck::E5", &deck.entries[5], "pr_pd_vo_flt05"),
            ("pr_flight_deck::E6", &deck.entries[6], "pr_pd_vo_flt06"),
            ("pr_flight_deck::E7", &deck.entries[7], "pr_pd_vo_flt07"),
            ("pr_flight_deck::E8", &deck.entries[8], "pr_pd_vo_flt08"),
            ("pr_flight_deck::E9", &deck.entries[9], "pr_pd_vo_flt09"),
            ("pr_flight_deck::E10", &deck.entries[10], "pr_pd_vo_flt10"),
            ("pr_flight_deck::E11", &deck.entries[11], "pr_pd_vo_flt11"),
            ("pr_flight_deck::E12", &deck.entries[12], "pr_pd_vo_flt12"),
            ("pr_flight_deck::E15", &deck.entries[15], "pr_pd_vo_flt15"),
        ];

        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");

        let mut seen = std::collections::HashSet::new();
        for (label, node, resref) in expected {
            assert!(resref.len() <= 16 && resref.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
            assert!(seen.insert(resref), "duplicate bespoke resref {resref}");
            assert_eq!(res_text(&node.sound), resref, "{label}: expected bespoke VO {resref}");
            assert_eq!(node.no_vo, 0, "{label}: no_vo must be 0");
            assert_eq!(node.sound_exists, 1, "{label}: sound_exists must be 1");
            assert_eq!(node.wait_flags, 2, "{label}: wait_flags must be 2");

            let wav_path = override_dir.join(format!("{resref}.wav"));
            let lip_path = override_dir.join(format!("{resref}.lip"));
            let wav = std::fs::read(&wav_path)
                .unwrap_or_else(|e| panic!("{label}: missing {}: {e}", wav_path.display()));
            assert!(wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE", "{label}: invalid WAV header");
            assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "{label}: must be PCM");
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "{label}: must be mono");
            assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 48_000, "{label}: must be 48 kHz");
            assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "{label}: must be 16-bit PCM");

            let lip_bytes = std::fs::read(&lip_path)
                .unwrap_or_else(|e| panic!("{label}: missing {}: {e}", lip_path.display()));
            let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                .unwrap_or_else(|e| panic!("{label}: invalid LIP V1.0: {e}"));
            assert!(lip.length > 0.5 && lip.keys.len() >= 4, "{label}: degenerate LIP");
            assert!(lip.curve(0.0).is_some(), "{label}: Lip::curve(0.0) failed");
        }
    }

    #[test]
    fn living_swoop_leaderboards_persist_top4_runs_and_canon_racers_in_extended_globals() {
        let mut r = make_runner("371nar", 1000);
        ensure_globals(&mut r);

        // Verify all 43 new PR_SWP_* globals reside strictly in Image::extended (0 vanilla slots!).
        for key in ALL_LIVING_SWOOP_GLOBALS {
            let slot = globals::find(&r.server.globals, key.as_bytes()).expect("extended slot registered");
            assert!(
                slot >= globals::EXTENDED_SLOT_BASE,
                "{key} must live in Image::extended (slot={slot})"
            );
        }

        // Record 5 valid laps + 1 forfeit on Nar Shaddaa: Top-4 retains strictly the 4 fastest!
        for t in [39.50, 36.20, 999.0, 33.40, 35.10, 33.10] {
            record_swoop_result(&mut r, SwoopTrack::NarShaddaaGrandPrix, 1, t);
        }
        let runs = player_top_runs_s(&r, SwoopTrack::NarShaddaaGrandPrix);
        assert_eq!(runs.len(), 4);
        assert!((runs[0] - 33.10).abs() < 0.02);
        assert!((runs[1] - 33.40).abs() < 0.02);
        assert!((runs[2] - 35.10).abs() < 0.02);
        assert!((runs[3] - 36.20).abs() < 0.02);
        assert!((player_best_time_s(&r, SwoopTrack::NarShaddaaGrandPrix).unwrap() - 33.10).abs() < 0.02);

        // Living snapshot sorts BOTH original canon KOTOR II pros (Redros, Nodobo, Queedle) AND Top-4 runs!
        let snap = swoop_leaderboard_snapshot(&r, SwoopTrack::NarShaddaaGrandPrix);
        let rows = snap.rows(&snap.player_name);
        assert_eq!(rows.len(), 7);
        assert!(rows[0].is_player && rows[0].run_slot == Some(1));
        assert!(rows[1].is_player && rows[1].run_slot == Some(2));
        assert!(rows.iter().any(|row| row.name == "Redros" && !row.is_player));
        assert!(rows.iter().any(|row| row.name == "Nodobo" && !row.is_player));
        assert!(rows.iter().any(|row| row.name == "Queedle" && !row.is_player));

        // Verify all 4 circuits expose authentic canon KOTOR II pros & valid physical minimums.
        for track in SwoopTrack::ALL {
            let s = swoop_leaderboard_snapshot(&r, track);
            let rs = s.rows(&s.player_name);
            for canon in track.canon_racer_names() {
                assert!(rs.iter().any(|row| row.name == canon), "{track:?} missing canon {canon}");
            }
            assert!(track.min_beatable_standard_s() < track.target_record_s() - 4.0);
        }
    }

    #[test]
    fn rival_comebacks_enforce_shave_bounds_physical_floor_three_tier_cap_and_reclaim_purses() {
        let mut r = make_runner("211tel", 1000);
        ensure_globals(&mut r);

        // Win #1 on Telos (37.50 s <= 38.00 s -> +750 cr -> 1750 cr).
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, 37.50);
        assert_eq!(pc_gold(&r), 1750);
        assert!(active_rival_upset(&r, SwoopTrack::TelosOrbital).is_none());

        // Staying on Telos (`202tel` / `211tel` reload) MUST NOT trigger an instant comeback!
        assert!(advance_swoop_rival_progression(&mut r, "202tel").is_none());
        assert!(advance_swoop_rival_progression(&mut r, "211tel").is_none());

        // Traveling across planets triggers Escalating Comebacks 1 -> 2 -> 3 with exact 1000/1750/2500 cr purses!
        let expected_purses = [1000u32, 1750u32, 2500u32];
        let travel_modules = ["301nar", "502ond", "601dan"];
        let mut gold_expected = 1750u32;

        for (idx, (&purse, &dest_mod)) in expected_purses.iter().zip(travel_modules.iter()).enumerate() {
            let tier = (idx + 1) as u8;
            let prev_best_s = player_best_time_s(&r, SwoopTrack::TelosOrbital).unwrap();
            let alert = advance_swoop_rival_progression(&mut r, dest_mod)
                .unwrap_or_else(|| panic!("tier {tier} comeback must fire upon traveling to {dest_mod}"));
            assert_eq!(alert.track, SwoopTrack::TelosOrbital);
            assert_eq!(alert.tier, tier);
            assert_eq!(alert.reclaim_credits, purse);
            assert!(alert.headline.starts_with("[TRACK RECORD BROKEN] "));
            assert!(alert.headline.contains(&format!("{purse} cr!")));
            assert!(alert.headline.is_ascii());

            // Shave strictly in [0.35 s, 0.85 s] AND strictly >= verified physical minimum!
            let shave_s = prev_best_s - alert.rival_time_s;
            assert!(
                (0.349..=0.851).contains(&shave_s),
                "tier {tier} shave {shave_s:.3}s out of [0.35, 0.85] range"
            );
            assert!(
                alert.rival_time_s >= SwoopTrack::TelosOrbital.min_beatable_standard_s(),
                "tier {tier} rival time {:.2}s dipped below physical floor",
                alert.rival_time_s
            );

            // Rixx / Kiosk / HoloNet / Marshal upset conditionals flip LIVE to 1!
            assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SWP_UPSET, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_SWP_UP_ANY, 0), Some(Some(1)));
            assert_eq!(active_holonet_upset_bulletin(&r), Some(alert.headline.clone()));

            // Launching swoop populates side-channel snapshot with live upset & bounty!
            launch_swoop_for_runner(&r, SwoopTrack::TelosOrbital, SwoopLeague::Standard);
            let _ = take_pending_arcade_launch();
            let mut local_snap = take_pending_swoop_board().expect("pending board populated");
            assert!(local_snap.rival_reclaim_active);
            assert_eq!(local_snap.reclaim_bounty_credits, purse);
            assert!((local_snap.active_record_s(SwoopLeague::Standard) - alert.rival_time_s).abs() < 0.02);

            // Slower Standard lap MUST NOT claim the Standard Reclaim Purse!
            record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 2, alert.rival_time_s + 0.50);
            assert_eq!(pc_gold(&r), gold_expected, "slower run must not pay reclaim purse");
            assert!(active_rival_upset(&r, SwoopTrack::TelosOrbital).is_some());

            // On Tier 1, prove Gear-6 Master Class (30.80 s) MUST NOT claim the Standard Reclaim
            // Purse, MUST NOT clear PR_SWP_CA_TEL, and MUST NOT pollute Standard Top-4 / best time!
            if tier == 1 {
                let runs_before = player_top_runs_s(&r, SwoopTrack::TelosOrbital);
                let local_master = local_snap.apply_local_run(30.80, SwoopLeague::Master);
                assert!(!local_master.reclaimed_comeback_bounty);
                assert!(!local_master.entered_top4);
                assert!(local_snap.rival_reclaim_active);

                record_swoop_result_league(&mut r, SwoopTrack::TelosOrbital, SwoopLeague::Master, 1, 30.80);
                // Master pays its own 1,800 cr Master prize once, NEVER the Standard 1,000 cr reclaim purse!
                gold_expected += SwoopTrack::TelosOrbital.league_prize_credits(SwoopLeague::Master);
                assert_eq!(pc_gold(&r), gold_expected, "Master run must NOT pay Standard reclaim purse");
                assert!(
                    active_rival_upset(&r, SwoopTrack::TelosOrbital).is_some(),
                    "Master run must NOT clear active Standard comeback PR_SWP_CA_TEL"
                );
                assert_eq!(
                    player_top_runs_s(&r, SwoopTrack::TelosOrbital),
                    runs_before,
                    "Master 30.80 s lap must NOT pollute Standard Top-4 leaderboard!"
                );
                assert!(
                    (player_best_time_s(&r, SwoopTrack::TelosOrbital).unwrap() - prev_best_s).abs() < 0.02,
                    "Master lap must NOT overwrite Standard personal best!"
                );
            }

            // Verify consistent #3 -> #2 -> #1 canon comeback progression on Telos!
            let expected_telos_rival = match tier {
                1 => "Nikylitis",
                2 => "Requel Sorm",
                _ => "Ov Darum",
            };
            assert_eq!(alert.rival_name, expected_telos_rival);
            assert_eq!(local_snap.rows(&local_snap.player_name).len(), 3 + local_snap.player_runs_s.len());

            // Beating the comeback mark in Standard pays exact Reclaim Purse ONCE and clears upset!
            let winning_lap = alert.rival_time_s - 0.15;
            let local_out = local_snap.apply_local_run(winning_lap, SwoopLeague::Standard);
            assert!(local_out.reclaimed_comeback_bounty);
            assert_eq!(local_out.reclaim_credits_awarded, purse);
            assert!(!local_snap.rival_reclaim_active, "[R] rematch snapshot must clear claimed bounty");
            let rematch_out = local_snap.apply_local_run(winning_lap - 0.05, SwoopLeague::Standard);
            assert!(!rematch_out.reclaimed_comeback_bounty);

            record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, winning_lap);
            gold_expected += purse;
            assert_eq!(pc_gold(&r), gold_expected, "tier {tier} reclaim purse mismatch");
            assert!(active_rival_upset(&r, SwoopTrack::TelosOrbital).is_none());
            assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SWP_UPSET, 0), Some(Some(0)));

            // Repeating another fast run immediately pays ZERO duplicate reclaim credits!
            record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, winning_lap - 0.05);
            assert_eq!(pc_gold(&r), gold_expected, "repeat run must not double-pay reclaim purse");

            // Return to Telos bucket before next cross-planet jump.
            let _ = advance_swoop_rival_progression(&mut r, "202tel");
        }

        // After Tier 3 is cleared, a 4th comeback MUST NEVER trigger (hard 3-tier cap, zero farm)!
        assert!(advance_swoop_rival_progression(&mut r, "301nar").is_none());
        assert!(advance_swoop_rival_progression(&mut r, "502ond").is_none());
        assert_eq!(get_global(&r, GLOBAL_SWOOP_CB_TEL), MAX_RIVAL_COMEBACK_TIERS);
        assert_eq!(pc_gold(&r), gold_expected);

        // Physical-floor safety check: if Exile already ran at the physical floor (e.g. 29.10 s on
        // Nar Shaddaa whose floor is 29.00 s), compute_rival_comeback_target_cs returns None!
        assert_eq!(
            compute_rival_comeback_target_cs(SwoopTrack::NarShaddaaGrandPrix, 2910, 1),
            None
        );
        // At 29.40 s (0.40 s above 29.00 s floor), Tier 1 clamps cleanly to exact 29.00 s!
        assert_eq!(
            compute_rival_comeback_target_cs(SwoopTrack::NarShaddaaGrandPrix, 2940, 1),
            Some(2900)
        );
    }

    #[test]
    fn swoop_leaderboard_dialogues_and_vo_notes_obey_rules_10_12_and_13() {
        let mut r = make_runner("211tel", 2000);
        ensure_globals(&mut r);
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, 37.20);
        let alert = advance_swoop_rival_progression(&mut r, "301nar").expect("telos upset");
        register_dialogues(&mut r);

        // Verify Rixx garage dialogue (`pr_swp_garage`) E8..E13 + Marshal E5 obey Rule 10 empty
        // sound, pure ASCII, in-bounds links, and exact verbatim VO manifest parity!
        let garage = build_swoop_garage_dlg_for(&r);
        assert_eq!(garage.entries.len(), 14);
        for (ei, e) in garage.entries.iter().enumerate() {
            for lk in &e.links {
                assert!((lk.index as usize) < garage.replies.len(), "garage E{ei} link OOB");
            }
            if ei >= 8 {
                assert_eq!(e.sound, [0; 16], "garage E{ei} must keep sound empty per Rule 10");
                assert_eq!(e.no_vo, 1);
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii());
            }
        }
        let e8_txt = String::from_utf8_lossy(&garage.entries[8].text.as_ref().unwrap().strings[0].1);
        assert!(e8_txt.contains(RIXX_UPSET_SPOKEN));
        assert!(e8_txt.contains(&alert.headline));
        assert!(
            garage.entries[8].links.iter().any(|lk| lk.index == 2),
            "pr_swp_garage E8 upset greeting must keep [Paint Shop] reply R2 accessible"
        );
        let r3_txt = String::from_utf8_lossy(&garage.replies[3].text.as_ref().unwrap().strings[0].1);
        assert!(r3_txt.contains("[RECLAIM #1]") && r3_txt.contains("1000 cr Purse!"));

        // Verify Marshal upset hook (`S_SWP_UP_HERE`) activates on 211tel and stays 0 on 371nar!
        assert_eq!(run_custom_dialogue_script(&mut r, S_SWP_UP_HERE, 0), Some(Some(1)));
        r.server.module.name = "371nar".to_string();
        assert_eq!(run_custom_dialogue_script(&mut r, S_SWP_UP_HERE, 0), Some(Some(0)));

        // Verify all 5 Rule 10 VO acting notes have unique <=16 resrefs, >=40 char acting notes,
        // and zero AI-slop aphorisms.
        let notes = swoop_leaderboard_vo_notes();
        assert_eq!(notes.len(), 5);
        let mut seen = std::collections::HashSet::new();
        for n in notes {
            assert!(seen.insert(n.proposed_vo_resref));
            assert!(n.proposed_vo_resref.len() <= 16);
            assert!(!n.canonical_no_clone);
            assert!(n.acting_direction.len() >= 40 && n.acting_direction.is_ascii());
            assert!(n.line_text.is_ascii() && n.line_text.len() <= 180);
            assert!(!n.line_text.contains("ask permission"));
        }
    }
}
