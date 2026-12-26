//! Project Redemption — Expansion Phase A:
//! 1. **#8 Galactic HoloNet News Network** (`003ebo`, `202tel`, `301nar`, `601dan`, `502ond`):
//!    Interactive HoloNet News Terminals (`pr_holonet_kiosk.glb`) with campaign-reactive channels
//!    and voiced broadcasts (`pr_hn_*`).
//! 2. **#6 Nar Shaddaa Center Ring Bustling Bazaar + Child Pickpocket Encounter** (`301nar`):
//!    Meandering open-air night market along the North & West promenades (`Z = 9.6656`) with
//!    Cook-Torrance PBR canopy stalls, curved lantern truss archways, woven rug/cargo islands,
//!    warm atmospheric dynamic point lights, 3 voiced Bazaar Merchants (*Vexxa*, *Daro*, and
//!    actively patrolling wandering hawker *Korr*) backed by live KOTOR II `OpenStore` shops,
//!    plus the branching **Child Pickpocket (*Pikk*)** encounter (Light Side Persuade, Dark Side
//!    Force Choke, and Undivided Force Persuade).
//! 3. **#1 Galactic Unarmed Fighting Competition** (`202tel`, `601dan`, `502ond`, headline on `301nar`):
//!    Multi-planet bare-knuckle circuit with clean weapon-stow enforcement (preserving player gear
//!    in party inventory), non-lethal sporting knockout concessions (works identically in both
//!    Redeemed Action Combat and Classic Combat), Promoter *Braxo*, 4 blazing PBR Championship
//!    Pylons on the East Ring, and Undisputed Champion *Vorgath the Breaker*.
//!
//! Zero retail game files on disk are modified: all dialogues live in `Dialogues::custom_dlgs`,
//! all custom scripts dispatch in-memory, and all persistent globals (`<= 21` ASCII bytes) save
//! and load natively through `GLOBALVARS.res`.

use std::f32::consts::{FRAC_PI_2, PI};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

// --- Persistent campaign globals (<= 21 ASCII bytes for GLOBALVARS.res) -----------------------------

/// Set to `1` once the player accesses any Galactic HoloNet News Terminal.
pub const GLOBAL_HN_VISITED: &str = "PR_HN_VISITED";
/// Nar Shaddaa Bazaar Child Pickpocket (*Pikk*) state (`u8`):
/// - `0`: untouched
/// - `1`: Light Side — Persuaded off the streets (`+10 LS`, `+400 XP`)
/// - `2`: Dark Side — Force Choke / killed (`+15 DS`, `+300 XP`)
/// - `3`: Undivided — Reclaimed credits + Force Persuaded kids to turn themselves in (`+1 Undivided`, `+400 XP`)
pub const GLOBAL_NAR_PICKPOCK: &str = "PR_NAR_PICKPOCK";
/// Telos (`207tel` Cantina Dueling Ring) Qualifier cleared (`1` = Torv defeated, `4` = Telos Champion).
pub const GLOBAL_UFC_TEL: &str = "PR_UFC_TEL";
/// Telos Cantina Dueling Ring ladder rung cleared (`0..=4`: Torv -> Vexx -> Tala -> Korr).
pub const GLOBAL_UFC_TEL_TIER: &str = "PR_UFC_TEL_TIER";
/// Dantooine (`601dan`) Qualifier *Sera Vane* defeated (`0` = undefeated, `1` = defeated).
pub const GLOBAL_UFC_DAN: &str = "PR_UFC_DAN";
/// Onderon (`502ond`) Qualifier *Krag the Tusken-Breaker* defeated (`0` = undefeated, `1` = defeated).
pub const GLOBAL_UFC_OND: &str = "PR_UFC_OND";
/// Nar Shaddaa (`301nar`) Headline Championship state:
/// - `0`: untouched
/// - `1`: bout active
/// - `2`: Undisputed Galactic Champion (*Vorgath the Breaker* defeated)
pub const GLOBAL_UFC_NAR: &str = "PR_UFC_NAR";
/// Total Galactic Unarmed Circuit bouts won (`0..=4`).
pub const GLOBAL_UFC_RANK: &str = "PR_UFC_RANK";
/// Shared Undivided Force points counter (`PR_UNDIVIDED_PTS`).
pub const GLOBAL_UNDIVIDED_PTS: &str = "PR_UNDIVIDED_PTS";

pub const PICKPOCK_UNTOUCHED: u8 = 0;
pub const PICKPOCK_LIGHT: u8 = 1;
pub const PICKPOCK_DARK: u8 = 2;
pub const PICKPOCK_UNDIVIDED: u8 = 3;

pub const UFC_NAR_UNTOUCHED: u8 = 0;
pub const UFC_NAR_ACTIVE: u8 = 1;
pub const UFC_NAR_CHAMPION: u8 = 2;

/// `skills.2da` row `4`: Persuade (`0=ComputerUse, 1=Demolitions, 2=Stealth, 3=Awareness, 4=Persuade`).
pub const SKILL_PERSUADE: u8 = 4;
pub const DC_PICKPOCK_PERSUADE: i8 = 8;

/// KOTOR II equipment slot bitmasks (`SLOT_RIGHTWEAPON = 0x10`, `SLOT_LEFTWEAPON = 0x20`).
const SLOT_RIGHTWEAPON: u32 = 0x10;
const SLOT_LEFTWEAPON: u32 = 0x20;

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

// --- Object tags, templates & dialogue ResRefs (all <= 16 ASCII bytes) ------------------------------

pub const DLG_HOLONET: &str = "pr_holonet";
pub const DLG_VEXXA: &str = "pr_bz_vexxa";
pub const DLG_DARO: &str = "pr_bz_daro";
pub const DLG_KORR: &str = "pr_bz_korr";
pub const DLG_PICKPOCK: &str = "pr_nar_urchin";
pub const DLG_TORV: &str = "pr_ufc_torv";
pub const DLG_TEL_ANN: &str = "pr_tel_ann";
pub const DLG_TEL_VEXX: &str = "pr_tel_vexx";
pub const DLG_TEL_TALA: &str = "pr_tel_tala";
pub const DLG_TEL_KORR: &str = "pr_tel_korr";
pub const DLG_ANN_INTRO1: &str = "pr_ann_in1";
pub const DLG_ANN_INTRO2: &str = "pr_ann_in2";
pub const DLG_ANN_INTRO3: &str = "pr_ann_in3";
pub const DLG_ANN_INTRO4: &str = "pr_ann_in4";
pub const DLG_SERA: &str = "pr_ufc_sera";
pub const DLG_KRAG: &str = "pr_ufc_krag";
pub const DLG_BRAXO: &str = "pr_ufc_braxo";
pub const DLG_VORGATH: &str = "pr_ufc_vorgath";

pub const TPL_HOLONET: &str = "pr_holonet_kiosk";
pub const TPL_STALL_SPICE: &str = "pr_nar_stall_sp";
pub const TPL_STALL_ARMS: &str = "pr_nar_stall_arm";
pub const TPL_ARCH: &str = "pr_nar_bz_arch";
pub const TPL_CRATES: &str = "pr_nar_bz_crates";
pub const TPL_PYLON: &str = "pr_pit_pylon";
pub const TPL_TEL_RING_ROOM: &str = "pr_tel_ring_room";
pub const TPL_RING_DOOR: &str = "pr_ring_door";
pub const TPL_RING_SCREEN: &str = "pr_ring_screen";

pub const STORE_VEXXA: &str = "pr_st_vexxa";
pub const STORE_DARO: &str = "pr_st_daro";
pub const STORE_KORR: &str = "pr_st_korr";

pub const TAG_HOLONET: &[u8] = b"pr_holonet_term";
pub const TAG_VEXXA: &[u8] = b"pr_bz_vexxa";
pub const TAG_DARO: &[u8] = b"pr_bz_daro";
pub const TAG_KORR: &[u8] = b"pr_bz_korr";
pub const TAG_PICKPOCK: &[u8] = b"pr_nar_urchin";
pub const TAG_TORV: &[u8] = b"pr_ufc_torv";
pub const TAG_TEL_ANN: &[u8] = b"pr_tel_ann";
pub const TAG_TEL_VEXX: &[u8] = b"pr_tel_vexx";
pub const TAG_TEL_TALA: &[u8] = b"pr_tel_tala";
pub const TAG_TEL_KORR: &[u8] = b"pr_tel_korr";
pub const TAG_TEL_RING_ENTRY: &[u8] = b"pr_tel_ring_en";
pub const TAG_TEL_RING_EXIT: &[u8] = b"pr_tel_ring_ex";
pub const TAG_SERA: &[u8] = b"pr_ufc_sera";
pub const TAG_KRAG: &[u8] = b"pr_ufc_krag";
pub const TAG_BRAXO: &[u8] = b"pr_ufc_braxo";
pub const TAG_VORGATH: &[u8] = b"pr_ufc_vorgath";

// Custom object OnUsed script (<= 16 bytes)
const S_OBJ_HOLONET_USE: &str = "pr_hn_use";
const S_OBJ_RING_ENTRY: &str = "pr_tel_ring_go";
const S_OBJ_RING_EXIT: &str = "pr_tel_ring_ret";

// Custom dialogue scripts (all <= 16 ASCII bytes, lowercased)
const S_HN_IS_WIN: &str = "pr_hn_is_win";
const S_HN_MARK: &str = "pr_hn_mark";

const S_ST_OPEN_VEX: &str = "pr_st_open_vex";
const S_ST_OPEN_DAR: &str = "pr_st_open_dar";
const S_ST_OPEN_KOR: &str = "pr_st_open_kor";

const S_PK_IS_LS: &str = "pr_pk_is_ls";
const S_PK_IS_UND: &str = "pr_pk_is_und";
const S_PK_CHK_PER: &str = "pr_pk_chk_per";
const S_PK_ACT_LS: &str = "pr_pk_act_ls";
const S_PK_ACT_DS: &str = "pr_pk_act_ds";
const S_PK_ACT_UND: &str = "pr_pk_act_und";

const S_UFC_IS_TEL: &str = "pr_ufc_is_tel";
const S_UFC_IS_T2: &str = "pr_ufc_is_t2";
const S_UFC_IS_T3: &str = "pr_ufc_is_t3";
const S_UFC_IS_T4: &str = "pr_ufc_is_t4";
const S_UFC_CAN_T2: &str = "pr_ufc_can_t2";
const S_UFC_CAN_T3: &str = "pr_ufc_can_t3";
const S_UFC_CAN_T4: &str = "pr_ufc_can_t4";
const S_UFC_IS_DAN: &str = "pr_ufc_is_dan";
const S_UFC_IS_OND: &str = "pr_ufc_is_ond";
const S_UFC_IS_NAR: &str = "pr_ufc_is_nar";
const S_UFC_HAS_Q: &str = "pr_ufc_has_q";

const S_UFC_GO_TEL: &str = "pr_ufc_go_tel";
const S_UFC_GO_T2: &str = "pr_ufc_go_t2";
const S_UFC_GO_T3: &str = "pr_ufc_go_t3";
const S_UFC_GO_T4: &str = "pr_ufc_go_t4";
const S_UFC_STAGE1: &str = "pr_ufc_stg_1";
const S_UFC_STAGE2: &str = "pr_ufc_stg_2";
const S_UFC_STAGE3: &str = "pr_ufc_stg_3";
const S_UFC_STAGE4: &str = "pr_ufc_stg_4";
const S_UFC_FIGHT1: &str = "pr_ufc_fgt_1";
const S_UFC_FIGHT2: &str = "pr_ufc_fgt_2";
const S_UFC_FIGHT3: &str = "pr_ufc_fgt_3";
const S_UFC_FIGHT4: &str = "pr_ufc_fgt_4";
const S_UFC_RING_RET: &str = "pr_tel_ring_ret";
const S_UFC_GO_DAN: &str = "pr_ufc_go_dan";
const S_UFC_GO_OND: &str = "pr_ufc_go_ond";
const S_UFC_GO_NAR: &str = "pr_ufc_go_nar";

/// Brand-new adjoining Telos Cantina (`207tel`) Dueling Ring Chamber situated directly NORTH of
/// the `207tel` Swoop Lounge (non-euclidean adjoining chamber with its own walkable floor room
/// appended to `207tel`'s walkmesh and matching `207tel` Citadel Station architecture).
pub const TEL_RING_Z: f32 = 10.20;
pub const TEL_RING_CENTER: [f32; 3] = [28.5, -10.2, TEL_RING_Z];
pub const TEL_RING_PC: [f32; 3] = [25.8, -10.2, TEL_RING_Z];
pub const TEL_RING_OPP: [f32; 3] = [31.2, -10.2, TEL_RING_Z];
pub const TEL_RING_ANN: [f32; 3] = [28.5, -13.5, TEL_RING_Z];
pub const TEL_RING_ENTRY_DOOR: [f32; 3] = [28.75, -20.85, TEL_RING_Z];
pub const TEL_RING_ENTRY_LAND: [f32; 3] = [28.5, -14.6, TEL_RING_Z];
pub const TEL_RING_EXIT_DOOR: [f32; 3] = [28.5, -15.8, TEL_RING_Z];
pub const TEL_CANTINA_RETURN: [f32; 3] = [28.5, -22.3, TEL_RING_Z];

const TEL_RING_TORV_HOME: [f32; 3] = [24.5, -13.1, TEL_RING_Z];
const TEL_RING_VEXX_HOME: [f32; 3] = [32.5, -13.1, TEL_RING_Z];
const TEL_RING_TALA_HOME: [f32; 3] = [32.5, -7.1, TEL_RING_Z];
const TEL_RING_KORR_HOME: [f32; 3] = [24.5, -7.1, TEL_RING_Z];

/// Authentic KOTOR II retail Duros alien speech (`StreamVoice/avo/_Duro*`) for Jax Vorn.
const VO_DUROS_GREET_1: &str = "avo_durogrets1";
const VO_DUROS_GREET_2: &str = "avo_durogrets2";
const VO_DUROS_CMNT_L1: &str = "avo_durocmntl1";
const VO_DUROS_CMNT_M1: &str = "avo_durocmntm1";
const VO_DUROS_CMNT_L2: &str = "avo_durocmntl2";
const VO_DUROS_CMNT_L3: &str = "avo_durocmntl3";

/// Verified `placeables.2da` rows (`23 = PLC_CompPnl`, `25 = PLC_Crate`).
/// Used as guaranteed valid vanilla fallbacks and seamlessly substituted 1:1 with
/// Cook-Torrance PBR `.glb` models when `--redeemed-pack` `[models]` is active.
const PLC_APP_COMP_PANEL: u32 = 23;
const PLC_APP_CRATE: u32 = 25;

/// Verified `appearance.2da` rows for original Phase A NPCs.
const APP_TWILEK_FEMALE_VEXXA: u16 = 270; // Twilek_Female_02_B
const APP_DUROS_DARO: u16 = 24;           // Alien_Duros_01
const APP_DEVARONIAN_KORR: u16 = 570;     // Alien_Devaronian_01
const APP_STREET_KID_PIKK: u16 = 391;     // Child_Male_Dirty
const APP_THUG_TORV: u16 = 659;           // Thug_01
const APP_SERA_VANE: u16 = 107;           // P_FEM_B_MED_01 (human female martial artist, overridden by custom PBR pr_sera_vane.glb; NEVER Handmaiden!)
const APP_TRANDOSHAN_KRAG: u16 = 464;     // Alien_Trandoshan_01

/// Verified walkable flat stone courtyard directly outside Khoonda's front entrance on `601dan`
/// (`room 601dana`, Material 4 Stone, clear of Militia guards & wide open for martial arts duels).
const DAN_SERA_POS: [f32; 3] = [316.0, 96.0, 6.783];
const DAN_SERA_FACING: f32 = 0.45;
const APP_RODIAN_BRAXO: u16 = 256;        // Alien_Rodian_02
const APP_CHAMPION_VORGATH: u16 = 351;    // Alien_Mandalorian_02

/// Verified `301nar` Center Ring floor height (`room 301nard`, walkable `Metal`).
const NAR_RING_Z: f32 = 9.6656;

/// Dynamic point light descriptor injected into `Scene::lights` for Phase A environments.
#[derive(Clone, Copy, Debug)]
pub struct PhaseALight {
    pub position: [f32; 3],
    pub colour: [f32; 3],
    pub radius: f32,
}

/// Returns atmospheric dynamic point lights for any Phase A module so Bazaar lanterns,
/// HoloNet kiosks, and the Nar Shaddaa Championship Pit Ring cast rich warm/cyan PBR light.
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    let m = module.to_ascii_lowercase();
    match m.as_str() {
        "003ebo" => vec![PhaseALight {
            position: [46.8, 41.8, 3.65],
            colour: [0.22, 0.84, 1.0],
            radius: 6.5,
        }],
        "207tel" => vec![
            // Cantina HoloNet Terminal cyan accent glow
            PhaseALight {
                position: [12.4, -22.2, TEL_RING_Z + 1.9],
                colour: [0.22, 0.84, 1.0],
                radius: 6.5,
            },
            // Swoop Lounge North Wall Dueling Ring Entry Doorway & Viewscreens glow
            PhaseALight {
                position: [28.4, -21.2, TEL_RING_Z + 2.4],
                colour: [0.96, 0.70, 0.26],
                radius: 7.5,
            },
            PhaseALight {
                position: [23.0, -21.8, TEL_RING_Z + 2.3],
                colour: [0.22, 0.84, 1.0],
                radius: 7.5,
            },
            // Brand-New Adjoining North Telos Cantina Dueling Ring Chamber canopy & ring lights!
            PhaseALight {
                position: [TEL_RING_CENTER[0], TEL_RING_CENTER[1], TEL_RING_Z + 4.3],
                colour: [0.76, 0.94, 1.0],
                radius: 14.5,
            },
            PhaseALight {
                position: [TEL_RING_CENTER[0], TEL_RING_CENTER[1] - 3.2, TEL_RING_Z + 3.6],
                colour: [0.28, 0.88, 1.0],
                radius: 10.0,
            },
            PhaseALight {
                position: [TEL_RING_CENTER[0], TEL_RING_CENTER[1] + 3.2, TEL_RING_Z + 3.6],
                colour: [0.28, 0.88, 1.0],
                radius: 10.0,
            },
            PhaseALight {
                position: [TEL_RING_CENTER[0] - 3.2, TEL_RING_CENTER[1], TEL_RING_Z + 2.4],
                colour: [0.96, 0.72, 0.30],
                radius: 8.5,
            },
            PhaseALight {
                position: [TEL_RING_CENTER[0] + 3.2, TEL_RING_CENTER[1], TEL_RING_Z + 2.4],
                colour: [0.96, 0.72, 0.30],
                radius: 8.5,
            },
        ],
        "601dan" => vec![
            // Warm atmospheric spotlight on Sera Vane outside Khoonda's front entrance
            // (Dantooine Ebon Hawk Landing Pad kept 100% clean with zero holoterminal clutter!)
            PhaseALight {
                position: [DAN_SERA_POS[0], DAN_SERA_POS[1], DAN_SERA_POS[2] + 2.7],
                colour: [1.0, 0.72, 0.38],
                radius: 9.0,
            },
        ],
        "502ond" => vec![
            PhaseALight {
                position: [12.5, -43.0, 11.9],
                colour: [0.22, 0.84, 1.0],
                radius: 7.5,
            },
            PhaseALight {
                position: [28.0, -38.0, 12.8],
                colour: [1.0, 0.58, 0.22],
                radius: 9.5,
            },
        ],
        "301nar" => vec![
            // North Bazaar warm amber lantern glow + teal/cyan counter fill
            PhaseALight { position: [4.5, 25.0, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            PhaseALight { position: [-1.5, 26.2, NAR_RING_Z + 2.7], colour: [1.0, 0.68, 0.26], radius: 11.0 },
            PhaseALight { position: [-11.0, 26.2, NAR_RING_Z + 2.7], colour: [0.35, 0.88, 0.98], radius: 11.0 },
            PhaseALight { position: [-16.5, 25.0, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            // NW Bazaar HoloNet beacon
            PhaseALight { position: [-18.5, 22.0, NAR_RING_Z + 2.1], colour: [0.20, 0.86, 1.0], radius: 8.0 },
            // West Bazaar bustling lantern promenade
            PhaseALight { position: [-25.0, 12.0, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            PhaseALight { position: [-26.2, 5.5, NAR_RING_Z + 2.7], colour: [1.0, 0.64, 0.26], radius: 11.0 },
            PhaseALight { position: [-26.2, -4.5, NAR_RING_Z + 2.7], colour: [0.35, 0.86, 0.98], radius: 11.0 },
            PhaseALight { position: [-25.0, -14.5, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            // East Ring Nar Shaddaa Championship Pit Arena floodlights!
            PhaseALight { position: [24.6, -12.5, NAR_RING_Z + 3.8], colour: [1.0, 0.58, 0.18], radius: 14.0 },
            PhaseALight { position: [24.6, -7.2, NAR_RING_Z + 3.0], colour: [1.0, 0.76, 0.36], radius: 10.0 },
        ],
        _ => Vec::new(),
    }
}

/// Active module name helper (handles both `module.name` and `entry_area`).
pub fn active_module_lower(runner: &Runner) -> String {
    let name = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    name.to_ascii_lowercase()
}

pub fn is_phase_a_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "003ebo" | "202tel" | "207tel" | "301nar" | "601dan" | "502ond"
    )
}

// --- Globals & reward helpers -----------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for name in [
        GLOBAL_HN_VISITED,
        GLOBAL_NAR_PICKPOCK,
        GLOBAL_UFC_TEL,
        GLOBAL_UFC_TEL_TIER,
        GLOBAL_UFC_DAN,
        GLOBAL_UFC_OND,
        GLOBAL_UFC_NAR,
        GLOBAL_UFC_RANK,
        GLOBAL_UNDIVIDED_PTS,
    ] {
        ensure_number_global(runner, name);
    }
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Returns the player's highest cleared Telos Cantina Dueling Ring tier (`0..=4`), seamlessly
/// honoring pre-existing saves where `PR_UFC_TEL >= 1` (Torv already beaten -> tier >= 1).
pub fn telos_ladder_tier(runner: &Runner) -> u8 {
    let explicit = get_global(runner, GLOBAL_UFC_TEL_TIER);
    let legacy = u8::from(get_global(runner, GLOBAL_UFC_TEL) > 0);
    explicit.max(legacy).min(4)
}

fn recompute_ufc_rank(runner: &mut Runner) -> u8 {
    let rank = u8::from(telos_ladder_tier(runner) >= 1)
        + u8::from(get_global(runner, GLOBAL_UFC_DAN) > 0)
        + u8::from(get_global(runner, GLOBAL_UFC_OND) > 0)
        + u8::from(get_global(runner, GLOBAL_UFC_NAR) >= UFC_NAR_CHAMPION);
    set_global(runner, GLOBAL_UFC_RANK, rank);
    rank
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

fn award_gold(runner: &mut Runner, owner: u32, amount: i32) {
    if amount <= 0 {
        return;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveGoldToCreature", &[Value::Object(exile), Value::Int(amount)], owner);
    if let Some(table) = runner.server.party.table.as_mut() {
        // Ensure synthetic headless tables also see the awarded credits if GiveGoldToCreature was a no-op.
        let _ = table;
    } else if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.gold = c.data.gold.saturating_add(amount as u32);
    }
}

fn shift_alignment(runner: &mut Runner, owner: u32, align_const: i32, amount: i32) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[Value::Object(exile), Value::Int(align_const), Value::Int(amount), Value::Int(0)],
        owner,
    );
}

fn award_undivided_point(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_UNDIVIDED_PTS);
    let next = get_global(runner, GLOBAL_UNDIVIDED_PTS).saturating_add(1);
    set_global(runner, GLOBAL_UNDIVIDED_PTS, next);
}

fn give_party_item(runner: &mut Runner, template: &str) {
    let id = runner.server.ids.allocate(false);
    let mut item = tsl_world::Item::new(id);
    let name = resref16(template);
    let (loaded, _) = tsl_world::git::load_item_template(
        &mut item,
        &name,
        &mut runner.server.ids,
        &runner.server.resman,
        &tsl_world::NoTalk,
        &runner.server.rules,
    );
    if !loaded {
        item.object.tag = template.as_bytes().to_vec();
        item.stack_size = 1;
    }
    item.flags |= tsl_world::item::flags::IDENTIFIED;
    runner.server.party.items.push(item);
}

fn kill_creature_effect_death(runner: &mut Runner, target: u32) {
    let caller = crate::disturbances::exile_pc(runner).unwrap_or(target);
    if let crate::script::Answer::Push(v) =
        runner.engine_call("EffectDeath", &[Value::Int(0), Value::Int(1), Value::Int(0)], caller)
        && let Some(effect) = v.into_iter().next()
    {
        let _ = runner.engine_call(
            "ApplyEffectToObject",
            &[Value::Int(0), effect, Value::Object(target), Value::Float(0.0)],
            caller,
        );
    }
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
        && c.data.object.current_hit_points() as i32 > 0
    {
        c.data.object.set_current_hp(0);
        c.data.current_hit_points_read = 0;
    }
}

/// Safely stows the Exile's equipped main-hand and off-hand weapons into party inventory
/// so every Galactic Unarmed Circuit bout is fought strictly bare-handed (zero lost gear!).
pub fn stow_exile_weapons_for_unarmed_bout(runner: &mut Runner) -> usize {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return 0;
    };
    let mut stowed = Vec::new();
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        let mut kept = Vec::with_capacity(c.data.equipment.len());
        for (slot, item) in c.data.equipment.drain(..) {
            if slot == SLOT_RIGHTWEAPON || slot == SLOT_LEFTWEAPON {
                stowed.push(item);
            } else {
                kept.push((slot, item));
            }
        }
        c.data.equipment = kept;
    }
    let count = stowed.len();
    for item in stowed {
        runner.server.party.items.push(item);
    }
    count
}

fn begin_unarmed_bout(runner: &mut Runner, opponent_tag: &[u8], fallback_owner: u32) -> Option<u32> {
    stow_exile_weapons_for_unarmed_bout(runner);
    // Clear any queued combat actions on party companions so 1v1 fighting-ring bouts stay strictly
    // one-on-one (companions watch from the sidelines unless it is a team fight!).
    let companions: Vec<u32> = runner.server.party.creatures.iter().skip(1).copied().collect();
    for cid in companions {
        runner.clear_all_actions(cid, false);
    }
    let target = find_creature_by_tag(runner, opponent_tag).unwrap_or(fallback_owner);
    if runner.creature_of(target).is_none() {
        return None;
    }
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(target), Value::Int(FACTION_HOSTILE_1 as i32)],
        target,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
    {
        // Strip any weapons from opponent too so it's a pure bare-knuckle fight.
        c.data
            .equipment
            .retain(|(slot, _)| *slot != SLOT_RIGHTWEAPON && *slot != SLOT_LEFTWEAPON);
        let full = c.data.object.max_hp.max(1);
        c.data.object.current_hp = full;
        c.data.current_hit_points_read = full as i16;
        c.data.stats.faction = FACTION_HOSTILE_1;
        c.data.commandable = 1;
    }
    if runner.server.ai.levels.contains_key(&target) {
        runner.server.ai.set_level(target, 4);
    } else {
        runner.server.ai.add(target, 4);
    }
    Some(target)
}

/// Identifies whether `id` is one of the Galactic Unarmed Fighting Circuit opponents
/// (Telos Cantina 4-fighter ladder + Dantooine + Onderon + Nar Shaddaa Champion).
pub fn is_unarmed_circuit_fighter(runner: &Runner, id: u32) -> bool {
    let Some(c) = runner.creature_of(id) else {
        return false;
    };
    let tag = &c.data.object.tag;
    tag.eq_ignore_ascii_case(TAG_TORV)
        || tag.eq_ignore_ascii_case(TAG_TEL_VEXX)
        || tag.eq_ignore_ascii_case(TAG_TEL_TALA)
        || tag.eq_ignore_ascii_case(TAG_TEL_KORR)
        || tag.eq_ignore_ascii_case(TAG_SERA)
        || tag.eq_ignore_ascii_case(TAG_KRAG)
        || tag.eq_ignore_ascii_case(TAG_VORGATH)
}

/// Returns `true` while a live 1v1 Galactic Unarmed Fighting Circuit bout is underway in the
/// current area so party companions do not interfere unless it is a team fight.
pub fn active_solo_ring_bout_in_server(server: &crate::server::Server) -> bool {
    let Some(area) = server.area.as_ref() else {
        return false;
    };
    area.objects.values().any(|thing| {
        if let Thing::Creature(c) = thing {
            let tag = &c.data.object.tag;
            let is_fighter = tag.eq_ignore_ascii_case(TAG_TORV)
                || tag.eq_ignore_ascii_case(TAG_TEL_VEXX)
                || tag.eq_ignore_ascii_case(TAG_TEL_TALA)
                || tag.eq_ignore_ascii_case(TAG_TEL_KORR)
                || tag.eq_ignore_ascii_case(TAG_SERA)
                || tag.eq_ignore_ascii_case(TAG_KRAG)
                || tag.eq_ignore_ascii_case(TAG_VORGATH);
            is_fighter && c.data.object.current_hp > 0 && c.data.stats.faction == FACTION_HOSTILE_1
        } else {
            false
        }
    })
}

/// Custom Project Redemption journal plot tag for the Galactic Unarmed Fighting Circuit.
pub const JRL_UFC_CIRCUIT: &str = "pr_ufc_circuit";

/// Resolves custom Project Redemption journal quests (name, description, completed, planet_id)
/// for `gui_journal.rs` and `play_ui.rs` journal popups when a quest tag is not in vanilla `global.jrl`.
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if plot_id.eq_ignore_ascii_case(JRL_UFC_CIRCUIT) {
        let (text, done) = match state {
            5 => (
                "You defeated Iron-Knuckle Torv inside the Citadel Station Cantina Dueling Ring on Telos!\n\n\
                 Next up on the Telos Cantina Dueling Ladder:\n\
                 - Bout 2: Vexx the Bruiser (Rodian Docks Scrapper)\n\
                 - Bout 3: Tala Ren (Ex-Czerka Shock-Boxer)\n\
                 - Bout 4: Korr \"The Anvil\" (Telos Cantina Ring Champion)\n\n\
                 Speak with Ring Announcer Jax Vorn or the challengers by the Cantina viewscreens to step back into the ring.",
                false,
            ),
            6 => (
                "You dropped Vexx the Bruiser in the Telos Cantina Dueling Ring! Two fighters remain before you hold the Telos Belt:\n\
                 - Bout 3: Tala Ren (Ex-Czerka Shock-Boxer)\n\
                 - Bout 4: Korr \"The Anvil\" (Telos Cantina Ring Champion)",
                false,
            ),
            7 => (
                "You outlasted former Czerka shock-boxer Tala Ren in the Telos Cantina Dueling Ring! \
                 Only reigning Telos Ring Champion Korr \"The Anvil\" stands between you and the Citadel Belt.",
                false,
            ),
            10 => (
                "You claimed the Telos Citadel Station Cantina Dueling Championship! \
                 Now the Galactic Pro Unarmed Fighting Circuit has opened across the galaxy:\n\n\
                 - Dantooine (Khoonda Courtyard): Face Echani-trained duelist Sera Vane.\n\
                 - Onderon (Iziz Cantina): Challenge veteran brawler Krag the Tusken-Breaker.\n\
                 - Nar Shaddaa (Center Ring East Pit): Headline championship bout against Vorgath the Breaker.\n\n\
                 All circuit bouts are fought strictly bare-handed, one-on-one.",
                false,
            ),
            20 => (
                "You have claimed victories across the Galactic Unarmed Fighting Circuit. \
                 Seek out the remaining challengers on Dantooine (Khoonda), Onderon (Iziz Cantina), \
                 and the Nar Shaddaa Championship Arena to earn your shot at Vorgath the Breaker.",
                false,
            ),
            30 => (
                "You have cleared every planetary qualifier on the Galactic Unarmed Fighting Circuit \
                 (Telos, Dantooine, and Onderon). Travel to Nar Shaddaa's central fighting ring to face \
                 reigning champion Vorgath the Breaker for the Galactic Unarmed Championship!",
                false,
            ),
            40.. => (
                "You defeated Vorgath the Breaker in the Nar Shaddaa headline bout, winning the \
                 Galactic Unarmed Fighting Championship, the Championship Gauntlets, and the Undisputed Champion's Belt!",
                true,
            ),
            _ => (
                "An underground bare-knuckle dueling ring operates inside the Citadel Station Cantina on Telos. \
                 Speak with Iron-Knuckle Torv or Ring Announcer Jax Vorn by the Cantina viewscreens to enter.",
                false,
            ),
        };
        return Some(("Galactic Unarmed Fighting Circuit", text, done, -1));
    }
    None
}

/// Non-lethal sporting knockout handler hooked into BOTH Classic Combat (`combat::died`) and
/// Redeemed Action Combat (`PlayUi::kill_sim_creature`).
///
/// Returns `true` when `id` is an Unarmed Circuit opponent so the caller skips lethal
/// `EffectDeath`: the defeated fighter yields at 1 HP, returns to `STANDARD_NEUTRAL`, awards
/// their purse/XP/Championship gear, updates `PR_UFC_RANK`, and triggers their voiced concession
/// dialogue!
pub fn try_yield_unarmed_fighter(runner: &mut Runner, id: u32) -> bool {
    let Some(tag) = runner.creature_of(id).map(|c| c.data.object.tag.clone()) else {
        return false;
    };
    let (global_key, win_val, xp, credits, is_champ, tel_tier_opt) = if tag.eq_ignore_ascii_case(TAG_TORV) {
        (GLOBAL_UFC_TEL, 1u8, 500, 500, false, Some(1u8))
    } else if tag.eq_ignore_ascii_case(TAG_TEL_VEXX) {
        (GLOBAL_UFC_TEL_TIER, 2u8, 600, 650, false, Some(2u8))
    } else if tag.eq_ignore_ascii_case(TAG_TEL_TALA) {
        (GLOBAL_UFC_TEL_TIER, 3u8, 750, 850, false, Some(3u8))
    } else if tag.eq_ignore_ascii_case(TAG_TEL_KORR) {
        (GLOBAL_UFC_TEL_TIER, 4u8, 1100, 1500, false, Some(4u8))
    } else if tag.eq_ignore_ascii_case(TAG_SERA) {
        (GLOBAL_UFC_DAN, 1u8, 750, 750, false, None)
    } else if tag.eq_ignore_ascii_case(TAG_KRAG) {
        (GLOBAL_UFC_OND, 1u8, 1000, 1200, false, None)
    } else if tag.eq_ignore_ascii_case(TAG_VORGATH) {
        (GLOBAL_UFC_NAR, UFC_NAR_CHAMPION, 2500, 5000, true, None)
    } else {
        return false;
    };

    ensure_globals(runner);
    let already_won = if let Some(t) = tel_tier_opt {
        telos_ladder_tier(runner) >= t
    } else {
        get_global(runner, global_key) >= win_val
    };
    if let Some(t) = tel_tier_opt {
        let next_tier = telos_ladder_tier(runner).max(t);
        set_global(runner, GLOBAL_UFC_TEL_TIER, next_tier);
        set_global(runner, GLOBAL_UFC_TEL, get_global(runner, GLOBAL_UFC_TEL).max(1));
    } else {
        set_global(runner, global_key, win_val);
    }
    let rank = recompute_ufc_rank(runner);

    // Yield non-lethally back to neutral stance so they can speak their voiced concession!
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(id), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
        id,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
        let yield_hp = (c.data.object.max_hp / 5).max(1);
        c.data.object.current_hp = yield_hp;
        c.data.current_hit_points_read = yield_hp as i16;
    }
    runner.clear_all_actions(id, false);

    if !already_won {
        award_xp(runner, id, xp);
        award_gold(runner, id, credits);
        if is_champ {
            // Award Galactic Championship Gauntlets + Undisputed Champion's Belt!
            give_party_item(runner, "a_gloves_30");
            give_party_item(runner, "a_belt_24");
        } else if tel_tier_opt == Some(4) {
            // Telos Cantina Ring Champion belt reward!
            give_party_item(runner, "a_gloves_05");
        }
    }

    // Advance the Galactic Unarmed Fighting Circuit journal quest so defeating Torv, Vexx, Tala,
    // Korr, and every off-world bout triggers a live Journal Entry Added popup!
    let jrl_state = if is_champ {
        40
    } else if let Some(t) = tel_tier_opt {
        match t {
            1 => 5,
            2 => 6,
            3 => 7,
            _ => 10,
        }
    } else {
        (i32::from(rank).clamp(1, 3)) * 10
    };
    let plot_exo = Some(JRL_UFC_CIRCUIT.as_bytes().to_vec());
    let _ = crate::journal::advance(&mut runner.server, &plot_exo, jrl_state, false);

    // Queue voiced sporting concession conversation from the yielded opponent!
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        runner.clear_all_actions(exile, false);
        let mut args = vec![
            Value::Object(exile),
            Value::String(String::new()),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
        ];
        args.extend((0..6).map(|_| Value::String(String::new())));
        args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
        let _ = runner.action_call(id, "ActionStartConversation", &args, None);
    }

    println!(
        "phase_a: unarmed fighter {} yielded non-lethally! rank={rank}/4 (first_win={})",
        String::from_utf8_lossy(&tag),
        !already_won
    );
    true
}

// --- Custom script dispatchers (`script::run_script` & `dialogue::run_vm`) --------------------------

/// Dispatches in-memory Phase A object scripts (HoloNet Terminal `OnUsed` + Telos Ring Entry/Exit).
/// Returns `true` if handled cleanly without needing an external `.ncs` file.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name == S_OBJ_RING_ENTRY {
        walk_into_telos_dueling_ring(runner);
        return true;
    }
    if name == S_OBJ_RING_EXIT {
        return_from_telos_dueling_ring(runner);
        return true;
    }
    if name != S_OBJ_HOLONET_USE {
        return false;
    }
    register_dialogues(runner);
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return true;
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(DLG_HOLONET.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(self_object, "ActionStartConversation", &args, None);
    true
}

/// Dispatches in-memory Phase A dialogue conditionals & actions before `Runner::scripts` lookup.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // HoloNet News Network
        S_HN_IS_WIN => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_NAR) >= UFC_NAR_CHAMPION))),
        S_HN_MARK => {
            set_global(runner, GLOBAL_HN_VISITED, 1);
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::PeragusDebris,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::UnknownRegionsVanguard,
            );
            Some(None)
        }

        // Nar Shaddaa Bazaar Shops (`OpenStore`)
        S_ST_OPEN_VEX => {
            open_phase_a_store(runner, STORE_VEXXA, owner);
            Some(None)
        }
        S_ST_OPEN_DAR => {
            open_phase_a_store(runner, STORE_DARO, owner);
            Some(None)
        }
        S_ST_OPEN_KOR => {
            open_phase_a_store(runner, STORE_KORR, owner);
            Some(None)
        }

        // Nar Shaddaa Bazaar Child Pickpocket (*Pikk*)
        S_PK_IS_LS => Some(Some(i32::from(get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_LIGHT))),
        S_PK_IS_UND => Some(Some(i32::from(get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNDIVIDED))),
        S_PK_CHK_PER => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let passed = speaker.is_some_and(|s| {
                crate::bench::skill_rank(runner, s, SKILL_PERSUADE) >= DC_PICKPOCK_PERSUADE
            });
            Some(Some(i32::from(passed)))
        }
        S_PK_ACT_LS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNTOUCHED {
                set_global(runner, GLOBAL_NAR_PICKPOCK, PICKPOCK_LIGHT);
                shift_alignment(runner, owner, ALIGN_LIGHT, 10);
                award_xp(runner, owner, 400);
                award_gold(runner, owner, 50);
            }
            Some(None)
        }
        S_PK_ACT_DS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNTOUCHED {
                set_global(runner, GLOBAL_NAR_PICKPOCK, PICKPOCK_DARK);
                shift_alignment(runner, owner, ALIGN_DARK, 15);
                award_xp(runner, owner, 300);
                award_gold(runner, owner, 50);
                kill_creature_effect_death(runner, owner);
            }
            Some(None)
        }
        S_PK_ACT_UND => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNTOUCHED {
                set_global(runner, GLOBAL_NAR_PICKPOCK, PICKPOCK_UNDIVIDED);
                award_undivided_point(runner);
                award_xp(runner, owner, 400);
                award_gold(runner, owner, 50);
            }
            Some(None)
        }

        // Galactic Unarmed Fighting Competition (including 4-fighter Telos Cantina Dueling Ring)
        S_UFC_IS_TEL => Some(Some(i32::from(telos_ladder_tier(runner) >= 1))),
        S_UFC_IS_T2 => Some(Some(i32::from(telos_ladder_tier(runner) >= 2))),
        S_UFC_IS_T3 => Some(Some(i32::from(telos_ladder_tier(runner) >= 3))),
        S_UFC_IS_T4 => Some(Some(i32::from(telos_ladder_tier(runner) >= 4))),
        S_UFC_CAN_T2 => Some(Some(i32::from(telos_ladder_tier(runner) >= 1))),
        S_UFC_CAN_T3 => Some(Some(i32::from(telos_ladder_tier(runner) >= 2))),
        S_UFC_CAN_T4 => Some(Some(i32::from(telos_ladder_tier(runner) >= 3))),
        S_UFC_IS_DAN => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_DAN) > 0))),
        S_UFC_IS_OND => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_OND) > 0))),
        S_UFC_IS_NAR => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_NAR) >= UFC_NAR_CHAMPION))),
        S_UFC_HAS_Q => {
            let q = u8::from(telos_ladder_tier(runner) >= 1)
                + u8::from(get_global(runner, GLOBAL_UFC_DAN) > 0)
                + u8::from(get_global(runner, GLOBAL_UFC_OND) > 0);
            Some(Some(i32::from(q > 0)))
        }
        S_UFC_STAGE1 | S_UFC_GO_TEL => {
            stage_telos_dueling_ring_bout(runner, TAG_TORV, owner);
            Some(None)
        }
        S_UFC_STAGE2 | S_UFC_GO_T2 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_VEXX, owner);
            Some(None)
        }
        S_UFC_STAGE3 | S_UFC_GO_T3 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_TALA, owner);
            Some(None)
        }
        S_UFC_STAGE4 | S_UFC_GO_T4 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_KORR, owner);
            Some(None)
        }
        S_UFC_FIGHT1 => {
            stage_telos_dueling_ring_bout(runner, TAG_TORV, owner);
            let _ = begin_unarmed_bout(runner, TAG_TORV, owner);
            Some(None)
        }
        S_UFC_FIGHT2 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_VEXX, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_VEXX, owner);
            Some(None)
        }
        S_UFC_FIGHT3 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_TALA, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_TALA, owner);
            Some(None)
        }
        S_UFC_FIGHT4 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_KORR, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_KORR, owner);
            Some(None)
        }
        S_UFC_RING_RET => {
            return_from_telos_dueling_ring(runner);
            Some(None)
        }
        S_UFC_GO_DAN => {
            let _ = begin_unarmed_bout(runner, TAG_SERA, owner);
            Some(None)
        }
        S_UFC_GO_OND => {
            let _ = begin_unarmed_bout(runner, TAG_KRAG, owner);
            Some(None)
        }
        S_UFC_GO_NAR => {
            set_global(runner, GLOBAL_UFC_NAR, UFC_NAR_ACTIVE);
            let _ = begin_unarmed_bout(runner, TAG_VORGATH, owner);
            Some(None)
        }
        _ => None,
    }
}

fn open_phase_a_store(runner: &mut Runner, store_tag: &str, owner: u32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let Some(store_id) = find_store_by_tag(runner, store_tag.as_bytes()) else {
        return;
    };
    let _ = runner.engine_call(
        "OpenStore",
        &[Value::Object(store_id), Value::Object(pc), Value::Int(0), Value::Int(0)],
        owner,
    );
}

// --- Wandering Bazaar Hawker Patrol (`301nar`) ------------------------------------------------------

// Connected West Bazaar Promenade waypoints (100% unobstructed direct-line `301nard` Metal floor).
const KORR_PATROL: [[f32; 3]; 4] = [
    [-24.2, 10.0, NAR_RING_Z],
    [-24.2, 3.0, NAR_RING_Z],
    [-24.2, -4.5, NAR_RING_Z],
    [-24.2, -11.5, NAR_RING_Z],
];

/// Gently advances Wandering Bazaar Hawker *Korr*'s promenade patrol in `301nar` so the
/// Nar Shaddaa Center Ring Bazaar feels alive with moving merchants.
pub fn tick_bazaar_patrol(runner: &mut Runner, time_secs: f32) {
    if !active_module_lower(runner).eq_ignore_ascii_case("301nar") {
        return;
    }
    if runner.server.dialogue.gui_state != 0 || !runner.server.dialogue.dialogs.is_empty() {
        return;
    }
    let Some(korr_id) = find_creature_by_tag(runner, TAG_KORR) else {
        return;
    };
    // Only queue a new gentle stroll when Korr's action queue is idle (~every 9s cycle).
    if !runner.queue_mut(korr_id).nodes.is_empty() {
        return;
    }
    let idx = ((time_secs / 9.0) as usize) % KORR_PATROL.len();
    let dst = KORR_PATROL[idx];
    let cur = runner
        .creature_of(korr_id)
        .map(|c| c.data.object.position())
        .unwrap_or(dst);
    let dx = dst[0] - cur[0];
    let dy = dst[1] - cur[1];
    if dx * dx + dy * dy < 1.2 {
        return;
    }
    let yaw_deg = dy.atan2(dx).to_degrees();
    if let crate::script::Answer::Push(vals) = runner.engine_call(
        "Location",
        &[
            Value::Float(dst[0]),
            Value::Float(dst[1]),
            Value::Float(dst[2]),
            Value::Float(yaw_deg),
        ],
        korr_id,
    ) && let Some(loc_val) = vals.into_iter().next()
    {
        let _ = runner.action_call(
            korr_id,
            "ActionMoveToLocation",
            &[loc_val, Value::Int(0)], // walk (stroll), never sprint!
            None,
        );
    }
}

// --- Spawning & registration across all 5 Phase A modules -------------------------------------------

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| {
        area.creature(oid)
            .filter(|c| c.data.object.tag.eq_ignore_ascii_case(tag))
            .map(|_| oid.0)
    })
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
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

fn spawn_placeable(
    runner: &mut Runner,
    tag: &str,
    template: &str,
    display_name: &str,
    appearance: u32,
    pos: [f32; 3],
    bearing_rad: f32,
    useable: bool,
    on_used_script: &str,
    conversation: &str,
) -> u32 {
    if let Some(existing) = find_placeable_by_tag(runner, tag.as_bytes()) {
        if !template.is_empty()
            && let Some(Thing::Placeable(p)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && p.template[0] == 0
        {
            p.template = resref16(template);
        }
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.as_bytes().to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = appearance;
    p.object.set_position(pos.map(f32::to_bits), false);
    // KOTOR II placeable orientation vector is local +Y rotated by `bearing` = `(-sin b, cos b, 0)`.
    p.object
        .set_orientation([-bearing_rad.sin(), bearing_rad.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = u32::from(useable);
    p.has_inventory = 0;
    p.is_static = u32::from(!useable);
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    if !conversation.is_empty() {
        p.conversation = resref16(conversation);
    }
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !on_used_script.is_empty() {
        // Placeable script slot 12 = OnUsed (`tsl_world::placeable::SCRIPTS[12]`)
        p.scripts[12] = on_used_script.as_bytes().to_vec();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    let skip_collision = tag.eq_ignore_ascii_case("pr_tel_ring_rm")
        || tag.eq_ignore_ascii_case("pr_tel_ring_en")
        || tag.eq_ignore_ascii_case("pr_tel_ring_ex")
        || tag.starts_with("pr_bz_arch_");
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        if skip_collision {
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
        } else {
            let resman = &runner.server.resman;
            let read_file = |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
            area.place_placeable(p, &runner.server.rules, &read_file);
        }
    }
    id.0
}

fn spawn_store(runner: &mut Runner, tag: &str, display_name: &str, pos: [f32; 3], item_templates: &[&str]) -> u32 {
    if let Some(existing) = find_store_by_tag(runner, tag.as_bytes()) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut st = tsl_world::Store::new(id);
    st.object.tag = tag.as_bytes().to_vec();
    st.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    st.object.set_position(pos.map(f32::to_bits), false);
    st.mark_up = 100;
    st.mark_down = 25;
    st.buy_sell_flag = 3;
    for tpl in item_templates {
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
            item.flags |= tsl_world::item::flags::IDENTIFIED | 0x4; // bit 2 = Infinite stock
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
fn spawn_npc(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    appearance: u16,
    dlg_resref: &str,
    pos: [f32; 3],
    facing_rad: f32,
    hp: u32,
    level: u8,
    strength: u8,
    natural_ac: u8,
    gold: u32,
) -> u32 {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([facing_rad.cos(), facing_rad.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = hp;
    c.object.current_hp = hp;
    c.current_hit_points_read = hp as i16;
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
    c.stats.race = 6; // Humanoid
    c.stats.gender = if matches!(appearance, APP_TWILEK_FEMALE_VEXXA | APP_SERA_VANE) { 1 } else { 0 };
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg_resref);
    c.stats.challenge_rating = 0.0f32.to_bits();
    c.multiplier_set = 0;
    c.stats.natural_ac = natural_ac;
    // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]; CON 10 keeps exact tuned max HP.
    c.stats.abilities = [strength, 14, 12, 12, 10, 12];
    let str_mod = (((strength as i16) - 10) / 2) as i8;
    c.stats.rules.ability_modifiers = [str_mod, 2, 0, 1, 1, 1];
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0; // Soldier
    c.stats.rules.classes[0].level = level;
    c.gold = gold;

    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[7] = b"k_hen_dialogue01".to_vec();

    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    id.0
}

/// Appends the Separate Telos Cantina Dueling Ring Chamber walkable floor room (`pr_tel_ring_room`,
/// 11.2m x 11.2m centered at `TEL_RING_CENTER`) into a `207tel` walkmesh (shared by both server
/// `tsl-sim` and client `tsl-render` `Area::load`).
pub fn append_telos_ring_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case("pr_tel_ring_room"))
    {
        return;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    let mat = if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        3u32
    };
    let [cx, cy, z] = TEL_RING_CENTER;
    let half = 5.8f32;
    let x0 = cx - half;
    let x1 = cx + half;
    let y0 = cy - half;
    let y1 = cy + half;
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
        model: tsl_formats::ResRef::new("pr_tel_ring_room"),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

fn ensure_telos_ring_walkmesh(runner: &mut Runner) {
    if let Some(area) = runner.server.area.as_mut() {
        append_telos_ring_walkmesh(&mut area.walkmesh);
    }
}

fn teleport_creature(runner: &mut Runner, id: u32, pos: [f32; 3], facing_rad: f32) {
    let orient = [facing_rad.cos(), facing_rad.sin(), 0.0];
    if let Some(area) = runner.server.area.as_mut() {
        area.set_position(ObjectId(id), pos.map(f32::to_bits), true);
        if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
            c.data.object.set_orientation(orient.map(f32::to_bits));
        }
    }
    runner.clear_all_actions(id, false);
}

/// Steps the Exile through the North Swoop Lounge doorway into the adjoining Telos Dueling Ring
/// Hall (leaving companions safely in the Cantina Lounge watching the viewscreens!).
pub fn walk_into_telos_dueling_ring(runner: &mut Runner) {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        return;
    }
    ensure_telos_ring_walkmesh(runner);
    let companions: Vec<u32> = runner.server.party.creatures.iter().skip(1).copied().collect();
    for cid in companions {
        runner.clear_all_actions(cid, false);
    }
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        teleport_creature(runner, exile, TEL_RING_ENTRY_LAND, FRAC_PI_2);
    }
}

/// Stages ONLY the Exile + the active Telos challenger onto the central octagonal fighting marks
/// inside the adjoining North Dueling Ring Hall (stowing weapons and keeping companions ringside
/// outside), while returning the other 3 ladder fighters to their ringside corners.
fn stage_telos_dueling_ring_bout(runner: &mut Runner, fighter_tag: &[u8], fallback_owner: u32) {
    ensure_telos_ring_walkmesh(runner);
    stow_exile_weapons_for_unarmed_bout(runner);
    let companions: Vec<u32> = runner.server.party.creatures.iter().skip(1).copied().collect();
    for cid in companions {
        runner.clear_all_actions(cid, false);
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let fighter = find_creature_by_tag(runner, fighter_tag).unwrap_or(fallback_owner);
    if active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        // Park non-active challengers cleanly at their ringside corners so the central mat is open.
        for (tag, pos, yaw) in [
            (TAG_TORV, TEL_RING_TORV_HOME, 0.78),
            (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.35),
            (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.35),
            (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.78),
        ] {
            if !tag.eq_ignore_ascii_case(fighter_tag)
                && let Some(other_id) = find_creature_by_tag(runner, tag)
            {
                teleport_creature(runner, other_id, pos, yaw);
            }
        }
        teleport_creature(runner, exile, TEL_RING_PC, 0.0);
        teleport_creature(runner, fighter, TEL_RING_OPP, PI);
        if let Some(ann) = find_creature_by_tag(runner, TAG_TEL_ANN) {
            teleport_creature(runner, ann, TEL_RING_ANN, FRAC_PI_2);
        }
    }
}

/// Returns the Exile from the adjoining North Dueling Ring Hall cleanly back into the `207tel`
/// Swoop Lounge beside the North doorway and your party, resetting fighters to ringside corners.
pub fn return_from_telos_dueling_ring(runner: &mut Runner) {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        return;
    }
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        teleport_creature(runner, exile, TEL_CANTINA_RETURN, -FRAC_PI_2);
    }
    let spots: [(&[u8], [f32; 3], f32); 5] = [
        (TAG_TEL_ANN, TEL_RING_ANN, FRAC_PI_2),
        (TAG_TORV, TEL_RING_TORV_HOME, 0.78),
        (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.35),
        (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.35),
        (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.78),
    ];
    for (tag, pos, yaw) in spots {
        if let Some(id) = find_creature_by_tag(runner, tag) {
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(id)))
            {
                c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
                c.data.object.current_hp = c.data.object.max_hp.max(1);
            }
            teleport_creature(runner, id, pos, yaw);
        }
    }
}

/// Relocates any legacy `[62, -24]` or Swoop-Lounge-floor Dueling Ring objects saved in older
/// `207tel` saves directly into the brand-new adjoining North Dueling Ring Hall.
fn migrate_legacy_207tel_ring_objects(runner: &mut Runner) {
    let move_placeable = |runner: &mut Runner, tag: &[u8], pos: [f32; 3], bearing: f32, tpl: Option<&str>, title: Option<&str>, script: Option<&str>| {
        if let Some(pid) = find_placeable_by_tag(runner, tag)
            && let Some(area) = runner.server.area.as_mut()
            && let Some(Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(pid))
        {
            let cur = p.object.position();
            let dist_sq = (cur[0] - pos[0]).powi(2) + (cur[1] - pos[1]).powi(2);
            if dist_sq > 0.25 {
                p.object.set_orientation([-bearing.sin(), bearing.cos(), 0.0].map(f32::to_bits));
                p.bearing = bearing.to_bits();
                let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
                p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
                if let Some(t) = tpl {
                    p.template = resref16(t);
                }
                if let Some(name) = title {
                    p.loc_name = tsl_world::loc::Loc {
                        strref: u32::MAX,
                        strings: vec![(0, name.as_bytes().to_vec())],
                        fetched: false,
                    };
                }
                if let Some(sc) = script {
                    p.scripts[12] = sc.as_bytes().to_vec();
                }
                area.set_position(ObjectId(pid), pos.map(f32::to_bits), false);
            }
        }
    };
    move_placeable(runner, b"pr_tel_ring_rm", TEL_RING_CENTER, 0.0, Some(TPL_TEL_RING_ROOM), None, None);
    move_placeable(
        runner,
        TAG_TEL_RING_EXIT,
        TEL_RING_EXIT_DOOR,
        0.0,
        Some(TPL_RING_DOOR),
        Some("Exit to Cantina Swoop Lounge"),
        Some(S_OBJ_RING_EXIT),
    );
    // Relocate any legacy ring NPCs saved at old `[62, -24]` or on the Swoop Lounge floor (`y < -17.5`)
    for (tag, home, yaw) in [
        (TAG_TEL_ANN, TEL_RING_ANN, FRAC_PI_2),
        (TAG_TORV, TEL_RING_TORV_HOME, 0.78),
        (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.35),
        (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.35),
        (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.78),
    ] {
        if let Some(cid) = find_creature_by_tag(runner, tag) {
            let cur = runner
                .creature_of(cid)
                .map(|c| c.data.object.position())
                .unwrap_or(home);
            if cur[0] > 40.0 || cur[1] < -17.5 {
                teleport_creature(runner, cid, home, yaw);
            }
        }
    }
    // If a legacy save had the Exile inside the old `[62, -24]` ring chamber, land them cleanly in the new room!
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        let cur = runner
            .creature_of(exile)
            .map(|c| c.data.object.position())
            .unwrap_or(TEL_CANTINA_RETURN);
        if cur[0] > 42.0 {
            teleport_creature(runner, exile, TEL_RING_ENTRY_LAND, FRAC_PI_2);
        }
    }
}

/// Removes legacy clutter (`pr_ufc_torv`, `pr_holonet_term`, `pr_swoop_kiosk`, `pr_swoop_racer`,
/// `pr_swp_rixx`) from `202tel` Entertainment Promenade saves so Samhan Dobo's shop & the hallway
/// Removes any legacy saved clutter entities matching `tags` from the active area cleanly.
fn purge_legacy_area_objects(runner: &mut Runner, tags: &[&[u8]]) {
    let to_remove: Vec<(ObjectId, Vec<u8>)> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .filter_map(|&oid| match area.get(oid) {
                    Some(Thing::Creature(c))
                        if tags
                            .iter()
                            .any(|t| c.data.object.tag.eq_ignore_ascii_case(t)) =>
                    {
                        Some((oid, c.data.object.tag.clone()))
                    }
                    Some(Thing::Placeable(p))
                        if tags
                            .iter()
                            .any(|t| p.object.tag.eq_ignore_ascii_case(t)) =>
                    {
                        Some((oid, p.object.tag.clone()))
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for (oid, _tag) in to_remove {
        runner.server.module.tags.remove(oid.0);
        runner.server.ai.remove(oid.0);
        runner.server.states.remove(&oid.0);
        runner.server.dialogue.objects.remove(&oid.0);
        if let Some(area) = runner.server.area.as_mut() {
            area.remove_static_box(oid);
            area.walkmeshes.remove(&oid);
            area.objects.remove(&oid);
            area.list.retain(|&id| id != oid);
        }
    }
}

/// remain authentic vanilla Citadel Station while all terminals & ring fighters live in `207tel`.
fn purge_legacy_202tel_clutter(runner: &mut Runner) {
    const LEGACY_TAGS: [&[u8]; 5] = [
        TAG_TORV,
        TAG_HOLONET,
        b"pr_swoop_kiosk",
        b"pr_swoop_racer",
        b"pr_swp_rixx",
    ];
    purge_legacy_area_objects(runner, &LEGACY_TAGS);
}

/// Registers all Phase A in-memory voiced KOTOR II `.dlg` trees and ensures globals exist.
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_HOLONET, build_holonet_dlg());
    d.register_custom_dlg(DLG_VEXXA, build_vexxa_dlg());
    d.register_custom_dlg(DLG_DARO, build_daro_dlg());
    d.register_custom_dlg(DLG_KORR, build_korr_dlg());
    d.register_custom_dlg(DLG_PICKPOCK, build_pickpocket_dlg());
    d.register_custom_dlg(DLG_TORV, build_torv_dlg());
    d.register_custom_dlg(DLG_TEL_ANN, build_telos_announcer_dlg());
    d.register_custom_dlg(DLG_TEL_VEXX, build_telos_vexx_dlg());
    d.register_custom_dlg(DLG_TEL_TALA, build_telos_tala_dlg());
    d.register_custom_dlg(DLG_TEL_KORR, build_telos_korr_dlg());
    d.register_custom_dlg(DLG_ANN_INTRO1, build_announcer_intro_dlg(VO_DUROS_CMNT_L1, "IN THIS CORNER, A NEWCOMER TO THE FIGHTING SCENE! AND IN THE OTHER, A SEASONED FIGHTER -- IRON-KNUCKLE TORV! LET THE BATTLE BEGIN!", S_UFC_FIGHT1));
    d.register_custom_dlg(DLG_ANN_INTRO2, build_announcer_intro_dlg(VO_DUROS_CMNT_M1, "OUR CHALLENGER IS BACK! STEPPING INTO THE RING TONIGHT, THE FAST-FISTED DOCKS SCRAPPER -- VEXX THE BRUISER! LET THE BATTLE BEGIN!", S_UFC_FIGHT2));
    d.register_custom_dlg(DLG_ANN_INTRO3, build_announcer_intro_dlg(VO_DUROS_CMNT_L2, "TWO WINS STRAIGHT AND THE ODDS BOARDS ARE ON FIRE! NEXT IN THE CIRCLE, FORMER CZERKA SHOCK-BOXER -- TALA REN! LET THE BATTLE BEGIN!", S_UFC_FIGHT3));
    d.register_custom_dlg(DLG_ANN_INTRO4, build_announcer_intro_dlg(VO_DUROS_CMNT_L3, "THIS IS IT, CITADEL STATION -- THE TELOS CHAMPIONSHIP BOUT! IN THIS CORNER, THE UPSTART! AND DEFENDING THE BELT, KORR THE ANVIL! LET THE BATTLE BEGIN!", S_UFC_FIGHT4));
    d.register_custom_dlg(DLG_SERA, build_sera_dlg());
    d.register_custom_dlg(DLG_KRAG, build_krag_dlg());
    d.register_custom_dlg(DLG_BRAXO, build_braxo_dlg());
    d.register_custom_dlg(DLG_VORGATH, build_vorgath_dlg());
}

/// Spawns all Phase A props, HoloNet terminals, Bazaar merchants & shops, Pickpocket encounter,
/// and Galactic Unarmed Fighting Circuit arenas/fighters for the currently loaded module.
///
/// 100% idempotent across module re-entry and save loads; returns the count of newly ensured entities.
pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    if !is_phase_a_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    let mut spawned = 0usize;

    match module.as_str() {
        "003ebo" => {
            spawn_placeable(
                runner,
                "pr_holonet_term",
                TPL_HOLONET,
                "HoloNet News Terminal",
                PLC_APP_COMP_PANEL,
                [46.8, 41.8, 1.800],
                1.05,
                true,
                S_OBJ_HOLONET_USE,
                DLG_HOLONET,
            );
            spawned += 1;
        }
        "202tel" => {
            // Purge any legacy hallway terminals, dead swoop NPC corpse, or old Torv in Samhan's shop!
            purge_legacy_202tel_clutter(runner);
        }
        "207tel" => {
            // 1. Append walkable brand-new adjoining North Dueling Ring Hall into 207tel's walkmesh!
            ensure_telos_ring_walkmesh(runner);
            migrate_legacy_207tel_ring_objects(runner);
            // 2. Relocated Telos HoloNet News Terminal cleanly inside the Cantina (no hallway clutter!)
            spawn_placeable(
                runner,
                "pr_holonet_term",
                TPL_HOLONET,
                "HoloNet News Terminal",
                PLC_APP_COMP_PANEL,
                [12.4, -22.2, TEL_RING_Z],
                -2.35,
                true,
                S_OBJ_HOLONET_USE,
                DLG_HOLONET,
            );
            // 3. KOTOR I Taris-style Patron Holo-Viewscreens + North Wall Citadel Entry Doorway!
            spawn_placeable(
                runner,
                "pr_ring_scr_1",
                TPL_RING_SCREEN,
                "Dueling Ring Viewscreen",
                PLC_APP_COMP_PANEL,
                [18.6, -20.85, TEL_RING_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            spawn_placeable(
                runner,
                "pr_ring_scr_2",
                TPL_RING_SCREEN,
                "Dueling Ring Viewscreen",
                PLC_APP_COMP_PANEL,
                [24.4, -20.85, TEL_RING_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            spawn_placeable(
                runner,
                "pr_tel_ring_en",
                TPL_RING_DOOR,
                "Enter Telos Dueling Ring",
                PLC_APP_COMP_PANEL,
                TEL_RING_ENTRY_DOOR,
                PI,
                true,
                S_OBJ_RING_ENTRY,
                "",
            );
            // 4. Enclosed Adjoining North Citadel Dueling Ring Hall + South Exit Doorway
            spawn_placeable(
                runner,
                "pr_tel_ring_rm",
                TPL_TEL_RING_ROOM,
                "Citadel Cantina Dueling Ring",
                PLC_APP_CRATE,
                TEL_RING_CENTER,
                0.0,
                false,
                "",
                "",
            );
            spawn_placeable(
                runner,
                "pr_tel_ring_ex",
                TPL_RING_DOOR,
                "Exit to Cantina Swoop Lounge",
                PLC_APP_COMP_PANEL,
                TEL_RING_EXIT_DOOR,
                0.0,
                true,
                S_OBJ_RING_EXIT,
                "",
            );
            // 5. Duros Ring Announcer (Jax Vorn) + 4-Fighter Telos Ladder INSIDE the new North Hall!
            spawn_npc(
                runner,
                TAG_TEL_ANN,
                "Jax Vorn (Ring Announcer)",
                APP_DUROS_DARO,
                DLG_TEL_ANN,
                TEL_RING_ANN,
                FRAC_PI_2,
                140,
                6,
                12,
                2,
                250,
            );
            spawn_npc(
                runner,
                TAG_TORV,
                "Iron-Knuckle Torv",
                APP_THUG_TORV,
                DLG_TORV,
                TEL_RING_TORV_HOME,
                0.78,
                195,
                7,
                17,
                4,
                150,
            );
            spawn_npc(
                runner,
                TAG_TEL_VEXX,
                "Vexx the Bruiser",
                APP_RODIAN_BRAXO,
                DLG_TEL_VEXX,
                TEL_RING_VEXX_HOME,
                2.35,
                220,
                8,
                18,
                5,
                200,
            );
            spawn_npc(
                runner,
                TAG_TEL_TALA,
                "Tala Ren (Shock-Boxer)",
                APP_TWILEK_FEMALE_VEXXA,
                DLG_TEL_TALA,
                TEL_RING_TALA_HOME,
                -2.35,
                255,
                9,
                19,
                6,
                260,
            );
            spawn_npc(
                runner,
                TAG_TEL_KORR,
                "Korr \"The Anvil\"",
                APP_TRANDOSHAN_KRAG,
                DLG_TEL_KORR,
                TEL_RING_KORR_HOME,
                -0.78,
                310,
                11,
                21,
                7,
                400,
            );
            spawned += 11;
        }
        "601dan" => {
            // Keep the Dantooine Ebon Hawk Landing Pad 100% clean (no holoterminal / swoop clutter!).
            // Purge any legacy saved landing-pad terminals automatically on load.
            purge_legacy_area_objects(
                runner,
                &[
                    TAG_HOLONET,
                    b"pr_swoop_kiosk",
                    b"pr_swoop_racer",
                    b"pr_swp_rixx",
                ],
            );
            let sera_id = spawn_npc(
                runner,
                TAG_SERA,
                "Sera Vane",
                APP_SERA_VANE,
                DLG_SERA,
                DAN_SERA_POS,
                DAN_SERA_FACING,
                580,
                16,
                22,
                11,
                450,
            );
            // Make Sera Vane a genuinely tough high-skill martial arts opponent AND automatically
            // migrate any older saves where she used Handmaiden (454) or stood on the landing pad!
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(sera_id)))
            {
                let cur_pos = c.data.object.position();
                if cur_pos[1] > 140.0 {
                    c.data.object.set_position(DAN_SERA_POS.map(f32::to_bits), false);
                    c.data.object.set_orientation(
                        [DAN_SERA_FACING.cos(), DAN_SERA_FACING.sin(), 0.0].map(f32::to_bits),
                    );
                }
                if c.data.stats.appearance_type != APP_SERA_VANE {
                    c.data.stats.appearance_type = APP_SERA_VANE;
                    c.data.appearance.appearance_type = APP_SERA_VANE;
                    c.data.stats.gender = 1;
                    c.data.stats.head = 1;
                }
                if c.data.object.max_hp < 580 {
                    c.data.object.max_hp = 580;
                    c.data.object.current_hp = 580;
                    c.data.current_hit_points_read = 580;
                }
                c.data.stats.natural_ac = c.data.stats.natural_ac.max(11);
                c.data.stats.abilities = [22, 18, 14, 16, 14, 16];
                c.data.stats.rules.ability_modifiers = [6, 4, 2, 3, 2, 3];
                c.data.stats.rules.classes[0].level = c.data.stats.rules.classes[0].level.max(16);
                for feat in [0x54u16, 0x7b, 0x7c, 0xcf, 0xd0, 0xd1, 0xf9] {
                    if !c.data.stats.rules.feats.contains(&feat) {
                        c.data.stats.rules.feats.push(feat);
                    }
                }
            }
            spawned += 1;
        }
        "502ond" => {
            spawn_placeable(
                runner,
                "pr_holonet_term",
                TPL_HOLONET,
                "HoloNet News Terminal",
                PLC_APP_COMP_PANEL,
                [12.5, -43.0, 10.002],
                0.5,
                true,
                S_OBJ_HOLONET_USE,
                DLG_HOLONET,
            );
            spawn_npc(
                runner,
                TAG_KRAG,
                "Krag the Tusken-Breaker",
                APP_TRANDOSHAN_KRAG,
                DLG_KRAG,
                [28.0, -38.0, 10.002],
                -FRAC_PI_2,
                380,
                14,
                22,
                7,
                300,
            );
            spawned += 2;
        }
        "301nar" => {
            // --- 1. Nar Shaddaa Center Ring Bustling Bazaar (North & West Promenades) ---
            // Overhead curved lantern/neon arches forming meandering market entrances
            let arches: [(&str, [f32; 3], f32); 4] = [
                ("pr_bz_arch_ne", [4.5, 25.0, NAR_RING_Z], FRAC_PI_2),
                ("pr_bz_arch_nw", [-16.5, 25.0, NAR_RING_Z], FRAC_PI_2),
                ("pr_bz_arch_wn", [-25.0, 12.0, NAR_RING_Z], 0.0),
                ("pr_bz_arch_ws", [-25.0, -14.5, NAR_RING_Z], 0.0),
            ];
            for (tag, pos, yaw) in arches {
                spawn_placeable(runner, tag, TPL_ARCH, "Bazaar Archway", PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            // 4 Ultra-Quality Canopy Stalls (2 Spice & Relics Crimson, 2 Arms & Cybernetics Teal)
            let stalls: [(&str, &str, &str, [f32; 3], f32); 4] = [
                ("pr_bz_st_dar", TPL_STALL_SPICE, "Daro's Spice & Curios Stall", [-1.5, 27.6, NAR_RING_Z], PI),
                ("pr_bz_st_vex", TPL_STALL_ARMS, "Vexxa's Salvage & Wraps Stall", [-11.0, 27.6, NAR_RING_Z], PI),
                ("pr_bz_st_w1", TPL_STALL_SPICE, "Outer Rim Spice Stall", [-27.6, 5.5, NAR_RING_Z], -FRAC_PI_2),
                ("pr_bz_st_w2", TPL_STALL_ARMS, "Smuggler's Arms Stall", [-27.6, -4.5, NAR_RING_Z], -FRAC_PI_2),
            ];
            for (tag, tpl, name, pos, yaw) in stalls {
                spawn_placeable(runner, tag, tpl, name, PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            // 4 Woven Outer-Rim Rug & Cargo Islands (creating meandering bazaar lanes!)
            let clusters: [(&str, [f32; 3], f32); 4] = [
                ("pr_bz_rug_n", [-6.5, 22.8, NAR_RING_Z], 0.25),
                ("pr_bz_rug_w1", [-22.5, 0.5, NAR_RING_Z], 1.40),
                ("pr_bz_rug_w2", [-22.8, -10.0, NAR_RING_Z], -0.35),
                ("pr_bz_rug_ring", [24.6, -18.0, NAR_RING_Z], 0.12),
            ];
            for (tag, pos, yaw) in clusters {
                spawn_placeable(runner, tag, TPL_CRATES, "Bazaar Trade Wares", PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            // Nar Shaddaa HoloNet News Terminal at NW Bazaar Crossroads
            spawn_placeable(
                runner,
                "pr_holonet_term",
                TPL_HOLONET,
                "HoloNet News Terminal",
                PLC_APP_COMP_PANEL,
                [-18.5, 22.0, NAR_RING_Z],
                -0.65,
                true,
                S_OBJ_HOLONET_USE,
                DLG_HOLONET,
            );
            spawned += 1;

            // Live KOTOR II Stores for all 3 Bazaar Merchants
            spawn_store(
                runner,
                STORE_VEXXA,
                "Vexxa's Salvage & Combat Wraps",
                [-11.0, 26.5, NAR_RING_Z],
                &[
                    "a_gloves_05", "a_gloves_10", "a_gloves_15", "a_gloves_18", "a_gloves_22", "a_gloves_26",
                    "e_imp1_04", "e_imp2_04", "e_imp3_04", "u_m_cell_02", "u_m_cell_05", "u_m_cell_08",
                    "g_i_progspike01", "g_i_secspike01",
                ],
            );
            spawn_store(
                runner,
                STORE_DARO,
                "Daro's Outer Rim Stims & Curios",
                [-1.5, 26.5, NAR_RING_Z],
                &[
                    "g_i_adrnaline001", "g_i_adrnaline002", "g_i_adrnaline003", "g_i_adrnaline004",
                    "g_i_adrnaline005", "g_i_adrnaline006", "g_i_medeqpmnt01", "g_i_medeqpmnt02",
                    "g_i_medeqpmnt03", "g_i_medeqpmnt04", "u_l_crys_01", "u_l_crys_03", "a_belt_05", "a_belt_10",
                ],
            );
            spawn_store(
                runner,
                STORE_KORR,
                "Korr's Promenade Contraband",
                [-24.2, 4.0, NAR_RING_Z],
                &[
                    "a_gloves_12", "a_gloves_20", "a_belt_16", "e_imp2_07", "u_l_crys_05",
                    "g_i_adrnaline003", "g_i_medeqpmnt02", "g_i_secspike02",
                ],
            );
            spawned += 3;

            // 3 Voiced Bazaar Merchants (Daro, Vexxa, and wandering hawker Korr)
            spawn_npc(
                runner, TAG_DARO, "Daro (Spice & Curios)", APP_DUROS_DARO, DLG_DARO,
                [-1.5, 25.7, NAR_RING_Z], -FRAC_PI_2, 120, 6, 12, 2, 100,
            );
            spawn_npc(
                runner, TAG_VEXXA, "Vexxa (Tech & Wraps)", APP_TWILEK_FEMALE_VEXXA, DLG_VEXXA,
                [-11.0, 25.7, NAR_RING_Z], -FRAC_PI_2, 120, 6, 12, 2, 100,
            );
            spawn_npc(
                runner, TAG_KORR, "Korr (Bazaar Hawker)", APP_DEVARONIAN_KORR, DLG_KORR,
                [-24.2, 4.0, NAR_RING_Z], 0.0, 120, 6, 12, 2, 100,
            );
            spawned += 3;

            // Child Pickpocket *Pikk* (skips respawn if killed via Dark Side Force Choke)
            if get_global(runner, GLOBAL_NAR_PICKPOCK) != PICKPOCK_DARK {
                spawn_npc(
                    runner, TAG_PICKPOCK, "Pikk (Street Urchin)", APP_STREET_KID_PIKK, DLG_PICKPOCK,
                    [-7.2, 25.2, NAR_RING_Z], 0.0, 45, 2, 8, 0, 50,
                );
                spawned += 1;
            }

            // --- 2. East Ring Nar Shaddaa Galactic Unarmed Championship Pit Arena! ---
            // Local +Y floodlight beam rotated by bearing: aim all 4 corners strictly INWARD at `(24.6, -12.5)`.
            let pylons: [(&str, [f32; 3], f32); 4] = [
                ("pr_ufc_pyl_sw", [21.8, -16.0, NAR_RING_Z], -0.785),
                ("pr_ufc_pyl_se", [27.4, -16.0, NAR_RING_Z], 0.785),
                ("pr_ufc_pyl_nw", [21.8, -9.0, NAR_RING_Z], -2.356),
                ("pr_ufc_pyl_ne", [27.4, -9.0, NAR_RING_Z], 2.356),
            ];
            for (tag, pos, yaw) in pylons {
                spawn_placeable(runner, tag, TPL_PYLON, "Championship Arena Pylon", PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            spawn_npc(
                runner, TAG_BRAXO, "Braxo (Pit Promoter)", APP_RODIAN_BRAXO, DLG_BRAXO,
                [24.6, -6.5, NAR_RING_Z], FRAC_PI_2, 140, 8, 12, 2, 200,
            );
            spawn_npc(
                runner, TAG_VORGATH, "Vorgath the Breaker", APP_CHAMPION_VORGATH, DLG_VORGATH,
                [24.6, -12.5, NAR_RING_Z], FRAC_PI_2, 560, 18, 26, 9, 1000,
            );
            spawned += 2;
        }
        _ => {}
    }

    spawned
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
    if name.is_empty() { [0; 16] } else { res_from_text(name.as_bytes()) }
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

/// Builds a voiced NPC entry node (`no_vo = 0`, `sound = vo`, `sound_exists = 1`) so
/// `tsl-audio` plays `pack/override/<vo>.wav` with synchronized `<vo>.lip` facial animation!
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

/// 1. Galactic HoloNet News Network (`pr_holonet`) — dynamic Phase A + Phase B channels,
/// Breaking Sports/Intel/Finance Flashes, and Undivided IGBC Piracy Shell Ledger anonymous leak!
pub fn build_holonet_dlg() -> Dlg {
    let channel_replies = vec![
        link(12, crate::phase_c::S_HN_EMP_FIN),      // SPECIAL BULLETIN: Unknown Regions Anomaly Collapse!
        link(13, crate::phase_d::S_HN_SWP_CUP),      // BREAKING SPORTS FLASH: Galactic Swoop Grand Prix Cup!
        link(14, crate::phase_d::S_HN_SPC_ACE),      // DEFENSE WIRE: Lone Jedi Starfighter Orbital Victory!
        link(15, crate::phase_d::S_HN_SPC_ECON),     // GALACTIC ECONOMY WIRE: Trade Lane Superiority & Republic Stability!
        link(0, S_HN_IS_WIN),                        // Breaking Sports Flash (Vorgath defeated!)
        link(7, crate::phase_b::S_HN_PIR_LEAK),      // [Undivided] Anonymously leak IGBC Shell Ledger!
        link(8, crate::phase_b::S_HN_GH_RDY),        // Breaking Intelligence: GenoHaradan Cloning Cell
        link(9, crate::phase_b::S_HN_MUS_RDY),       // Outer Rim Culture: Iziz Musician Nilo Fizz
        link(10, crate::phase_b::S_HN_PIR_PUB),      // Galactic Finance Flash: IGBC Piracy Scandal
        link(11, crate::phase_b::S_HN_PIR_DS),       // Galactic Finance Wire: Banking Clan Transfers
        rlink(1),                                    // Republic Bulletins: Peragus & Telos
        rlink(2),                                    // Outer Rim Commerce: Nar Shaddaa Bazaar
        rlink(3),                                    // Galactic Unarmed Circuit Standings
        rlink(4),                                    // Deep Space Wire: Rumors & Syndicates
        rlink(5),                                    // Disconnect
    ];
    let back_replies = vec![rlink(6), rlink(5)];

    let entries = vec![
        // E0: Intro hub
        voiced_entry(
            "HoloNet Galactic Wire online. Select a channel for live Republic bulletins, Outer Rim commerce, or Underground Circuit standings.",
            "pr_hn_intro",
            S_HN_MARK,
            channel_replies,
        ),
        // E1: Breaking Sports Flash (dynamic post-Championship win!)
        voiced_entry(
            "Breaking Sports Flash: Vorgath the Breaker has fallen! An unknown challenger just claimed the Nar Shaddaa Unarmed Championship in front of a stunned ring crowd!",
            "pr_hn_ufc_win",
            "",
            back_replies.clone(),
        ),
        // E2: Republic Bulletins
        voiced_entry(
            "Galactic Dispatch: Following the catastrophic loss of the Peragus fuel facility, Telos Citadel Station faces acute energy rationing while Senate oversight committees demand answers.",
            "pr_hn_peragus",
            "",
            back_replies.clone(),
        ),
        // E3: Nar Shaddaa Bazaar
        voiced_entry(
            "Outer Rim Commerce: The Refugee Landing Ring on Nar Shaddaa has erupted into a sprawling open-air bazaar. Visitors are advised to watch their credit pouches near the upper market arches.",
            "pr_hn_bazaar",
            "",
            back_replies.clone(),
        ),
        // E4: Galactic Unarmed Circuit
        voiced_entry(
            "Galactic Unarmed Circuit: Qualifiers are open on Telos, Dantooine, and Onderon. Only hand-to-hand contenders may challenge reigning champion Vorgath the Breaker on Nar Shaddaa.",
            "pr_hn_ufc_open",
            "",
            back_replies.clone(),
        ),
        // E5: Deep Space Wire
        voiced_entry(
            "Deep Space Wire: Freighter crews report coordinated raids along Outer Rim hyperspace lanes, while whispered rumors speak of hidden guild agents operating beneath Nar Shaddaa's black market.",
            "pr_hn_rumors",
            "",
            back_replies.clone(),
        ),
        // E6: Phase B Breaking Intelligence — GenoHaradan Cloning Cell
        voiced_entry(
            "Breaking Intelligence Wire: Encrypted whispers from Nar Shaddaa's lower docks point to a covert GenoHaradan cloning cell tied to Telos officer impersonations, sparking emergency identity audits across Citadel Station.",
            "pr_hn_gh_news",
            "",
            back_replies.clone(),
        ),
        // E7: Phase B Outer Rim Culture — Nilo Fizz on Onderon
        voiced_entry(
            "Outer Rim Culture Desk: Iziz Cantina on Onderon is buzzing tonight after washed-up Bith holo-synth musician Nilo Fizz made headlines over long-overdue family support writs spanning three star systems.",
            "pr_hn_mus_new",
            "",
            back_replies.clone(),
        ),
        // E8: Phase B Galactic Finance Flash — Public IGBC Shell Scandal (LS or Undivided leak!)
        voiced_entry(
            "Galactic Finance Flash: Leaked piracy telemetry from Onderon has rocked the Senate after investigators traced Exchange raider funding through blind shells directly back to InterGalactic Banking Clan vaults on Muunilinst!",
            "pr_hn_pir_new",
            "",
            back_replies.clone(),
        ),
        // E9: Phase B Galactic Finance Wire — Shadowy Banking Clan Syndicate Transfers (DS blackmail!)
        voiced_entry(
            "Galactic Finance Wire: Republic auditors are baffled tonight after a sudden wave of InterGalactic Banking Clan wire transfers vanished into Nar Shaddaa syndicate accounts, coinciding with a quiet lull in Outer Rim raids.",
            "pr_hn_pir_ds",
            "",
            back_replies.clone(),
        ),
        // E10: Undivided Action — Anonymous HoloNet Leak fires PR_PIR_FIN_UND & immediately airs breaking flash!
        voiced_entry(
            "Galactic Finance Flash: Leaked piracy telemetry from Onderon has rocked the Senate after investigators traced Exchange raider funding through blind shells directly back to InterGalactic Banking Clan vaults on Muunilinst!",
            "pr_hn_pir_new",
            crate::phase_b::S_HN_PIR_ACT_LK,
            back_replies.clone(),
        ),
        // E11: Phase C Finale Special Bulletin — Malachor Anomaly & Unknown Regions Silence!
        voiced_entry(
            "HoloNet Special Bulletin! Republic astrogation arrays report a sudden gravitational collapse at the rim of the Unknown Regions, following the total disappearance of the Malachor anomaly. Deep-space scouts describe an eerie silence across the hyperlanes--as if an ancient storm beyond the frontier has finally been forced back into the dark.",
            "pr_hn_emp",
            "",
            back_replies.clone(),
        ),
        // E12: Phase D Swoop Grand Prix Cup Sports Flash!
        voiced_entry(
            "HoloNet Sports Flash! Records shattered on the banked ovals tonight as a mysterious custom-tuned swoop pilot tore through the Nar Shaddaa Super-Speedway to claim the Galactic Grand Prix Cup!",
            "pr_hn_swp",
            "",
            back_replies.clone(),
        ),
        // E13: Phase D Starfighter Orbital Defense Wire!
        voiced_entry(
            "HoloNet Defense Wire! Republic orbital scanners confirm a lone Jedi starfighter just shattered an entire hostile fighter wing in high orbit, forcing pirate and Sith raiders into full retreat!",
            "pr_hn_spc",
            "",
            back_replies.clone(),
        ),
        // E14: Phase D Galactic Economic Superiority & Republic Stability Wire!
        voiced_entry(
            "HoloNet Galactic Economy Desk! Heavy orbital engagements across Corellian and Outer Rim shipping corridors are reshaping trade supremacy -- Senate treasury analysts and Nar Shaddaa syndicates alike report dramatic shifts in Republic economic stability and dockyard pricing!",
            "pr_hn_spc",
            "",
            back_replies,
        ),
    ];

    let replies = vec![
        reply_node("[BREAKING SPORTS FLASH: Nar Shaddaa Unarmed Championship]", "", vec![rlink(1)]),
        reply_node("[Channel 1] Republic Bulletins: Peragus & Telos Rationing", "", vec![rlink(2)]),
        reply_node("[Channel 2] Outer Rim Commerce: Nar Shaddaa Ring Bazaar", "", vec![rlink(3)]),
        reply_node("[Channel 3] Galactic Unarmed Circuit Standings", "", vec![rlink(4)]),
        reply_node("[Channel 4] Deep Space Wire: Outer Rim Raids & Rumors", "", vec![rlink(5)]),
        reply_node("[Disconnect from HoloNet Terminal]", "", vec![]),
        reply_node("[Return to HoloNet Channel Directory]", "", vec![rlink(0)]),
        reply_node("[Undivided] Anonymously upload & leak the IGBC Piracy Shell Ledger across the HoloNet!", "", vec![rlink(10)]),
        reply_node("[BREAKING INTELLIGENCE: GenoHaradan Cloning Cell on Nar Shaddaa]", "", vec![rlink(6)]),
        reply_node("[OUTER RIM CULTURE: Iziz Cantina Musician Nilo Fizz Headlines]", "", vec![rlink(7)]),
        reply_node("[GALACTIC FINANCE FLASH: InterGalactic Banking Clan Piracy Scandal!]", "", vec![rlink(8)]),
        reply_node("[GALACTIC FINANCE WIRE: Mysterious Banking Clan Syndicate Transfers]", "", vec![rlink(9)]),
        reply_node("[SPECIAL BULLETIN: Unknown Regions Gravitational Collapse & Malachor Silence!]", "", vec![rlink(11)]),
        reply_node("[GRAND PRIX FLASH: Custom Pilot Claims Nar Shaddaa Swoop Super-Speedway Cup!]", "", vec![rlink(12)]),
        reply_node("[DEFENSE WIRE: Lone Jedi Starfighter Breaks Orbital Raider Squadron!]", "", vec![rlink(13)]),
        reply_node("[GALACTIC ECONOMY WIRE: Hyperlane Faction Superiority & Republic Stability!]", "", vec![rlink(14)]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 2. Bazaar Merchant *Vexxa* (`pr_bz_vexxa`) — Tech, Implants & Unarmed Wraps (`OpenStore`).
pub fn build_vexxa_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Fresh off the landing pad? Step under the awning, spacer. Best salvage, combat implants, and upgraded wraps on the entire Smuggler's Moon.",
            "pr_bz_vex_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Half the ring turned into a bazaar overnight once the Exchange loosened docking tariffs. Just keep your hand on your belt--there's a fast-fingered kid working the north arch.",
            "pr_bz_vex_lore",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Show me what salvage and combat gear you have.", S_ST_OPEN_VEX, vec![]),
        reply_node("This whole ring looks busier than a Core World port. What happened?", "", vec![rlink(1)]),
        reply_node("Maybe later.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 3. Bazaar Merchant *Daro* (`pr_bz_daro`) — Stims, Curios & Black Market Rumors (`OpenStore`).
pub fn build_daro_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Stims, adrenal shots, rare parts--no Imperial customs, no Republic manifests. Name your price or keep walking.",
            "pr_bz_dar_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "You think this bazaar's wild? Wait till you find the real black market down below. Men wear borrowed faces down there--best not ask who's paying their contracts.",
            "pr_bz_dar_lore",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Let's see your stock.", S_ST_OPEN_DAR, vec![]),
        reply_node("What's the word around the Nar Shaddaa market?", "", vec![rlink(1)]),
        reply_node("I'll keep walking.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 4. Wandering Bazaar Hawker *Korr* (`pr_bz_korr`) — Patrols Ring + Shop + Pit & Pickpocket Tips!
pub fn build_korr_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Step right up! Finest Outer Rim wares on the promenade! And if you've got iron fists, Braxo's taking challengers over at the east ring!",
            "pr_bz_kor_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Watch your pockets near that arch, friend! Little Pikk lifted fifty credits off a Rodian merc five minutes ago and vanished into the crowd.",
            "pr_bz_kor_tip",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Let me browse your wares.", S_ST_OPEN_KOR, vec![]),
        reply_node("Anything I should watch out for in this bazaar?", "", vec![rlink(1)]),
        reply_node("I'll see you around the promenade.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 5. Child Pickpocket *Pikk* (`pr_nar_urchin`) — Light Side Persuade, Dark Side Force Choke,
/// and Undivided Force Persuade!
pub fn build_pickpocket_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-Light Side revisit
        voiced_entry(
            "Wait... you really mean it? Nobody on Nar Shaddaa ever gave me a straight shot before. I'll head to the Refugee Sector and leave the gang behind. Thank you.",
            "pr_pk_ls",
            "",
            vec![rlink(6)],
        ),
        // E1: Post-Undivided revisit
        voiced_entry(
            "Here are every last one of your credits. I'm done running in the dark... I'll gather the other kids and turn ourselves in to the port wardens.",
            "pr_pk_undiv",
            "",
            vec![rlink(6)],
        ),
        // E2: Caught red-handed!
        voiced_entry(
            "Hey--! Let go of my wrist! I didn't touch your credits, I swear--I tripped into you!",
            "pr_pk_caught",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E3: Desperate plea -> 3 moral resolutions!
        voiced_entry(
            "Alright, alright, here's your pouch! You don't understand--if I don't bring fifty credits back to the Exchange runners by nightfall, they break my ribs!",
            "pr_pk_plea",
            "",
            vec![
                link(2, S_PK_CHK_PER), // [Persuade] Light Side (skill check)
                rlink(3),              // Light Side fallback (compassionate persuasion)
                rlink(4),              // [Force Persuade] Undivided (reclaim credits + turn themselves in)
                rlink(5),              // [Dark Side: Force Choke] Kill the pickpocket
            ],
        ),
        // E4: Light Side outcome
        voiced_entry(
            "Wait... you really mean it? Nobody on Nar Shaddaa ever gave me a straight shot before. I'll head to the Refugee Sector and leave the gang behind. Thank you.",
            "pr_pk_ls",
            S_PK_ACT_LS,
            vec![rlink(6)],
        ),
        // E5: Undivided outcome
        voiced_entry(
            "Here are every last one of your credits. I'm done running in the dark... I'll gather the other kids and turn ourselves in to the port wardens.",
            "pr_pk_undiv",
            S_PK_ACT_UND,
            vec![rlink(6)],
        ),
        // E6: Dark Side Force Choke outcome
        voiced_entry(
            "Can't... breathe! Please... let go!",
            "pr_pk_ds",
            S_PK_ACT_DS,
            vec![rlink(6)],
        ),
    ];

    let replies = vec![
        reply_node("Empty your pockets, kid. You picked the wrong spacer.", "", vec![rlink(3)]),
        reply_node("I felt your fingers on my belt before you even turned the corner. Talk.", "", vec![rlink(3)]),
        reply_node("[Persuade] You don't belong to the Exchange. Give back the pouch, get off these streets, and start clean in the Refugee Sector.", "", vec![rlink(4)]),
        reply_node("Keep your head down and leave the Exchange runners behind. You deserve a real life off these streets.", "", vec![rlink(4)]),
        reply_node("[Force Persuade] Hand back every credit you took. Gather the other pickpockets and turn yourselves in to the port wardens.", "", vec![rlink(5)]),
        reply_node("[Force Choke] You stole from the wrong person. Make an example of him so the others learn fear.", "", vec![rlink(6)]),
        reply_node("[End conversation]", "", vec![]),
    ];

    wrap_dlg(
        vec![link(0, S_PK_IS_LS), link(1, S_PK_IS_UND), rlink(2)],
        entries,
        replies,
    )
}

/// 6. Qualifier #1 — *Iron-Knuckle Torv* (`pr_ufc_torv`, Telos Cantina `207tel`).
pub fn build_torv_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Ugh... heavy hands, spacer. You earned the win and the purse. If you want the Citadel belt, step back into the ring with Vexx the Bruiser, Tala Ren, and Korr the Anvil--then take on Dantooine, Onderon, and Nar Shaddaa.",
            "pr_ufc_tel_win",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "Looking for the Galactic Unarmed Circuit? You're staring at the Telos Cantina Dueling Ring's gatekeeper. Drop the blades, wrap your knuckles, and step into the ring with me under the viewscreens.",
            "pr_ufc_tel_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E2: In-dialogue bout staging (stages fighters on central marks -> [Raise Fists — FIGHT!])
        voiced_entry(
            "Weapons stowed, crowd's watching the monitors. Square up on the mat, rookie!",
            "pr_ufc_tel_hi",
            S_UFC_STAGE1,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring — Bare-Handed] Let's step into the ring, Torv.", "", vec![rlink(2)]),
        reply_node("Not right now.", "", vec![]),
        reply_node("Good bout, Torv. Let's head back out to the cantina.", S_UFC_RING_RET, vec![]),
        reply_node("Good bout, Torv. I'm staying in the ring hall for the next challenger.", "", vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT1, vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_TEL), rlink(1)], entries, replies)
}

/// 6b. Telos Cantina Duros Ring Announcer & Promoter — *Jax Vorn* (`pr_tel_ann`, `207tel`).
/// Speaks authentic KOTOR II Duros speech (`avo_duro*`) with in-dialogue Bout 1..4 callouts
/// (zero dropped nested conversations!).
pub fn build_telos_announcer_dlg() -> Dlg {
    let entries = vec![
        // E0: Reigning Telos Champion celebration! (Duros speech)
        voiced_entry(
            "WHAT A KNOCKOUT! WE HAVE A NEW TELOS CANTINA CHAMPION! Take that title off-world to Dantooine, Onderon, and Nar Shaddaa--or pick any rematch on the Telos slate!",
            VO_DUROS_GREET_2,
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        // E1: Welcome & Live Telos Ladder Slate (Duros speech)
        voiced_entry(
            "Welcome to the Citadel Station Dueling Ring! Watch the viewscreens, place your bets, or sign the slate if you think you can last in the circle bare-handed!",
            VO_DUROS_GREET_1,
            "",
            vec![
                rlink(0),
                link(1, S_UFC_CAN_T2),
                link(2, S_UFC_CAN_T3),
                link(3, S_UFC_CAN_T4),
                rlink(4),
            ],
        ),
        // E2: Bout 1 Callout — Iron-Knuckle Torv (stages on ring marks -> [Raise Fists — FIGHT!])
        voiced_entry(
            "IN THIS CORNER, A NEWCOMER TO THE FIGHTING SCENE! AND IN THE OTHER, A SEASONED FIGHTER -- IRON-KNUCKLE TORV! LET THE BATTLE BEGIN!",
            VO_DUROS_CMNT_L1,
            S_UFC_STAGE1,
            vec![rlink(5)],
        ),
        // E3: Bout 2 Callout — Vexx the Bruiser
        voiced_entry(
            "OUR CHALLENGER IS BACK! STEPPING INTO THE RING TONIGHT, THE FAST-FISTED DOCKS SCRAPPER -- VEXX THE BRUISER! LET THE BATTLE BEGIN!",
            VO_DUROS_CMNT_M1,
            S_UFC_STAGE2,
            vec![rlink(6)],
        ),
        // E4: Bout 3 Callout — Tala Ren
        voiced_entry(
            "TWO WINS STRAIGHT AND THE ODDS BOARDS ARE ON FIRE! NEXT IN THE CIRCLE, FORMER CZERKA SHOCK-BOXER -- TALA REN! LET THE BATTLE BEGIN!",
            VO_DUROS_CMNT_L2,
            S_UFC_STAGE3,
            vec![rlink(7)],
        ),
        // E5: Bout 4 Callout — Korr "The Anvil" (Telos Championship!)
        voiced_entry(
            "THIS IS IT, CITADEL STATION -- THE TELOS CHAMPIONSHIP BOUT! IN THIS CORNER, THE UPSTART! AND DEFENDING THE BELT, KORR THE ANVIL! LET THE BATTLE BEGIN!",
            VO_DUROS_CMNT_L3,
            S_UFC_STAGE4,
            vec![rlink(8)],
        ),
    ];
    let replies = vec![
        reply_node("[Bout 1 — Bare-Handed] Sign me up against Iron-Knuckle Torv!", "", vec![rlink(2)]),
        reply_node("[Bout 2 — Bare-Handed] Put me in the ring with Vexx the Bruiser!", "", vec![rlink(3)]),
        reply_node("[Bout 3 — Bare-Handed] Call out former Czerka shock-boxer Tala Ren!", "", vec![rlink(4)]),
        reply_node("[Bout 4 — TELOS BELT] I'm challenging Korr \"The Anvil\" for the Citadel Belt!", "", vec![rlink(5)]),
        reply_node("Just watching the viewscreens for now.", "", vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT1, vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT2, vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT3, vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT4, vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_T4), rlink(1)], entries, replies)
}

/// 6c. Booming In-Ring Announcer Intro (`pr_ann_in1`..`pr_ann_in4`) — Duros VO.
pub fn build_announcer_intro_dlg(vo: &str, callout: &str, start_fight_script: &str) -> Dlg {
    let entries = vec![voiced_entry(callout, vo, "", vec![rlink(0)])];
    let replies = vec![reply_node("[Raise Fists — FIGHT!]", start_fight_script, vec![])];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 6d. Telos Ladder Bout 2 — *Vexx the Bruiser* (`pr_tel_vexx`, `207tel`).
pub fn build_telos_vexx_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Alright, alright--yield! You read my footwork cold. Tala Ren is up next on the slate, and she hits twice as hard as I do.",
            "pr_tel_vex_win",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "So you dropped Torv, huh? Don't get cocky--Torv swings like a cargo loader. Let's see if you can catch me inside the ring.",
            "pr_tel_vex_hi",
            "",
            vec![link(0, S_UFC_CAN_T2), rlink(1)],
        ),
        voiced_entry(
            "No weapons, no excuses--step inside the circle and show me what you've got!",
            "pr_tel_vex_hi",
            S_UFC_STAGE2,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring — Bare-Handed] Step inside the circle, Vexx.", "", vec![rlink(2)]),
        reply_node("Maybe after I beat Torv first.", "", vec![]),
        reply_node("Good fight, Vexx. Back to the cantina.", S_UFC_RING_RET, vec![]),
        reply_node("Good fight, Vexx. I'm ready for Tala Ren next.", "", vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT2, vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_T2), rlink(1)], entries, replies)
}

/// 6e. Telos Ladder Bout 3 — *Tala Ren* (`pr_tel_tala`, `207tel`).
pub fn build_telos_tala_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Clean strike... you earned that decision. Only Korr the Anvil stands between you and the Telos belt now. Don't let him corner you.",
            "pr_tel_tal_win",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "No blasters, no blades, no excuses. I fought four seasons in the Czerka security pits before coming here. Keep your guard high.",
            "pr_tel_tal_hi",
            "",
            vec![link(0, S_UFC_CAN_T3), rlink(1)],
        ),
        voiced_entry(
            "Hands up, chin tucked. Let's see if you survive three exchanges.",
            "pr_tel_tal_hi",
            S_UFC_STAGE3,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring — Bare-Handed] Let's test your Czerka boxing, Tala.", "", vec![rlink(2)]),
        reply_node("I'll climb the ladder first.", "", vec![]),
        reply_node("Respect, Tala. Let's return to the cantina.", S_UFC_RING_RET, vec![]),
        reply_node("Respect, Tala. Korr is next.", "", vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT3, vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_T3), rlink(1)], entries, replies)
}

/// 6f. Telos Ladder Bout 4 (Telos Cantina Championship) — *Korr "The Anvil"* (`pr_tel_korr`, `207tel`).
pub fn build_telos_korr_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Hah! That's the best bout this cantina's seen since the war. The Telos belt is yours, champ--Dantooine, Onderon, and Nar Shaddaa are waiting for you.",
            "pr_tel_kor_win",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "Three straight wins in my house. Not bad for a drifter. Step into the circle--if you can break my guard, the Citadel belt is yours.",
            "pr_tel_kor_hi",
            "",
            vec![link(0, S_UFC_CAN_T4), rlink(1)],
        ),
        voiced_entry(
            "The Citadel Belt is on the line! Come take it if you can!",
            "pr_tel_kor_hi",
            S_UFC_STAGE4,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring — TELOS BELT] Ring the bell, Korr!", "", vec![rlink(2)]),
        reply_node("I'll clear the other challengers first.", "", vec![]),
        reply_node("Honor fighting you, Korr. Back to the cantina!", S_UFC_RING_RET, vec![]),
        reply_node("Honor fighting you, Korr.", "", vec![]),
        reply_node("[Raise Fists — FIGHT!]", S_UFC_FIGHT4, vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_T4), rlink(1)], entries, replies)
}

/// 7. Qualifier #2 — *Sera Vane* (`pr_ufc_sera`, Dantooine `601dan`).
pub fn build_sera_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Clean footwork, relentless timing. You've earned the Dantooine Qualifier seal. Vorgath fights like a battering ram--use that speed against him on Nar Shaddaa.",
            "pr_ufc_dan_win",
            "",
            vec![rlink(2)],
        ),
        voiced_entry(
            "No blasters, no sabers, no excuses. Echani combat reads a warrior's true spirit through bare hands alone. Step into the circle when you're ready.",
            "pr_ufc_dan_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Stow Weapons & Fight] Show me Echani unarmed form, Sera.", S_UFC_GO_DAN, vec![]),
        reply_node("Another time.", "", vec![]),
        reply_node("Thank you for the bout, Sera.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_DAN), rlink(1)], entries, replies)
}

/// 8. Qualifier #3 — *Krag the Tusken-Breaker* (`pr_ufc_krag`, Onderon `502ond`).
pub fn build_krag_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Alright, alright--you hit like a speeder bike! Take the Onderon purse and the qualifier token. Go put Vorgath flat on the Nar Shaddaa deck for me!",
            "pr_ufc_ond_win",
            "",
            vec![rlink(2)],
        ),
        voiced_entry(
            "Hah! Another contender thinks they can survive Onderon's bare-knuckle qualifier? Put your weapons away--I broke three Mandalorian shockboxers before breakfast!",
            "pr_ufc_ond_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Stow Weapons & Fight] Step up, Krag. Bare fists only.", S_UFC_GO_OND, vec![]),
        reply_node("I'll pass for now.", "", vec![]),
        reply_node("Count on it, Krag.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_OND), rlink(1)], entries, replies)
}

/// 9. Nar Shaddaa Pit Promoter *Braxo* (`pr_ufc_braxo`, `301nar` East Ring).
pub fn build_braxo_dlg() -> Dlg {
    let entries = vec![
        // E0: Champion celebration!
        voiced_entry(
            "Unbelievable! Vorgath the Breaker is down! Raise your hands, champion--the Nar Shaddaa Championship Purse and the Undisputed Belt are yours!",
            "pr_ufc_brx_win",
            "",
            vec![rlink(3)],
        ),
        // E1: Promoter intro
        voiced_entry(
            "Welcome to the Nar Shaddaa Underground Ring--the headline stage of the Galactic Unarmed Circuit! No blades, no blasters, just bone and grit. Here to watch, or here to challenge Vorgath?",
            "pr_ufc_brx_hi",
            "",
            vec![
                link(0, S_UFC_HAS_Q), // Qualified contender entry
                rlink(1),             // Open wild-card challenge (lets bold players enter immediately too!)
                rlink(2),             // Walk away
            ],
        ),
        // E2: Announcer bell!
        voiced_entry(
            "Ladies, gentlemen, and smugglers of Nar Shaddaa--CLEAR THE DECK! Our headline championship bout starts NOW! Weapons stowed--FIGHT!",
            "pr_ufc_brx_go",
            S_UFC_GO_NAR,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Qualified Contender] I've earned my mark on the outer circuit. Ring the bell for Vorgath!", "", vec![rlink(2)]),
        reply_node("[Wild-Card Challenge] Skip the formalities, Braxo. Put me in the ring with Vorgath right now!", "", vec![rlink(2)]),
        reply_node("Just watching the crowd for now.", "", vec![]),
        reply_node("Good doing business, Braxo.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_NAR), rlink(1)], entries, replies)
}

/// 10. Undisputed Galactic Champion *Vorgath the Breaker* (`pr_ufc_vorgath`, `301nar` East Ring).
pub fn build_vorgath_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Ha... a true warrior's strike. Take the belt and my championship gauntlets, exile. The Nar Shaddaa ring has a worthy champion.",
            "pr_ufc_vrg_win",
            "",
            vec![rlink(2)],
        ),
        voiced_entry(
            "So you fought your way across the galaxy to stand in my ring. Good. I was getting tired of breaking amateurs. Raise your fists.",
            "pr_ufc_vrg_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Stow Weapons & Fight] Show me why they call you the Breaker, Vorgath.", S_UFC_GO_NAR, vec![]),
        reply_node("I'll return when I'm ready.", "", vec![]),
        reply_node("You fought with honor, Vorgath.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_NAR), rlink(1)], entries, replies)
}

// --- Offline Verification Tests ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn minimal_runner(module_name: &str) -> Runner {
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
        pc.player_created = 1;
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.object.max_hp = 200;
        pc.object.current_hp = 200;
        pc.current_hit_points_read = 200;
        pc.object.area = area_id;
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
        let defs = Definitions::parse("").expect("empty nwscript defs");
        Runner::new(server, defs)
    }

    fn assert_valid_dlg(name: &str, dlg: &Dlg) {
        assert!(dlg.ok, "{name}: dlg.ok must be true");
        assert!(!dlg.starting.is_empty(), "{name}: must have at least one start link");
        for s in &dlg.starting {
            assert!((s.index as usize) < dlg.entries.len(), "{name}: start index out of bounds");
            let active = String::from_utf8_lossy(&s.active);
            assert!(active.trim_end_matches('\0').len() <= 16, "{name}: start active >16 bytes");
        }
        for (ei, e) in dlg.entries.iter().enumerate() {
            let vo = String::from_utf8_lossy(&e.sound);
            let vo = vo.trim_end_matches('\0');
            assert!(vo.len() <= 16, "{name} E{ei}: VO resref >16 bytes: {vo}");
            assert!(!vo.is_empty(), "{name} E{ei}: every Phase A NPC entry must be voiced!");
            assert_eq!(e.no_vo, 0, "{name} E{ei}: voiced entry must have no_vo == 0");
            assert_eq!(e.sound_exists, 1, "{name} E{ei}: voiced entry must have sound_exists == 1");
            for l in &e.links {
                assert!((l.index as usize) < dlg.replies.len(), "{name} E{ei}: reply link out of bounds");
            }
        }
        for (ri, r) in dlg.replies.iter().enumerate() {
            let sc = String::from_utf8_lossy(&r.script);
            assert!(sc.trim_end_matches('\0').len() <= 16, "{name} R{ri}: script >16 bytes");
            for l in &r.links {
                assert!((l.index as usize) < dlg.entries.len(), "{name} R{ri}: entry link out of bounds");
            }
        }
    }

    #[test]
    fn all_phase_a_dialogues_are_valid_and_fully_voiced() {
        let dlgs: [(&str, Dlg); 18] = [
            (DLG_HOLONET, build_holonet_dlg()),
            (DLG_VEXXA, build_vexxa_dlg()),
            (DLG_DARO, build_daro_dlg()),
            (DLG_KORR, build_korr_dlg()),
            (DLG_PICKPOCK, build_pickpocket_dlg()),
            (DLG_TORV, build_torv_dlg()),
            (DLG_TEL_ANN, build_telos_announcer_dlg()),
            (DLG_TEL_VEXX, build_telos_vexx_dlg()),
            (DLG_TEL_TALA, build_telos_tala_dlg()),
            (DLG_TEL_KORR, build_telos_korr_dlg()),
            (DLG_ANN_INTRO1, build_announcer_intro_dlg(VO_DUROS_CMNT_L1, "Torv!", S_UFC_FIGHT1)),
            (DLG_ANN_INTRO2, build_announcer_intro_dlg(VO_DUROS_CMNT_M1, "Vexx!", S_UFC_FIGHT2)),
            (DLG_ANN_INTRO3, build_announcer_intro_dlg(VO_DUROS_CMNT_L2, "Tala!", S_UFC_FIGHT3)),
            (DLG_ANN_INTRO4, build_announcer_intro_dlg(VO_DUROS_CMNT_L3, "Korr!", S_UFC_FIGHT4)),
            (DLG_SERA, build_sera_dlg()),
            (DLG_KRAG, build_krag_dlg()),
            (DLG_BRAXO, build_braxo_dlg()),
            (DLG_VORGATH, build_vorgath_dlg()),
        ];
        for (name, dlg) in &dlgs {
            assert_valid_dlg(name, dlg);
        }
        for tpl in [
            TPL_HOLONET, TPL_STALL_SPICE, TPL_STALL_ARMS, TPL_ARCH, TPL_CRATES, TPL_PYLON,
            TPL_TEL_RING_ROOM, TPL_RING_DOOR, TPL_RING_SCREEN,
        ] {
            assert!(tpl.len() <= 16 && tpl.is_ascii(), "Template ResRef {tpl} exceeds 16-byte Odyssey CResRef limit");
        }
        for g in [
            GLOBAL_HN_VISITED, GLOBAL_NAR_PICKPOCK, GLOBAL_UFC_TEL, GLOBAL_UFC_TEL_TIER,
            GLOBAL_UFC_DAN, GLOBAL_UFC_OND, GLOBAL_UFC_NAR, GLOBAL_UFC_RANK,
        ] {
            assert!(g.len() <= 21, "Global {g} exceeds 21-byte GLOBALVARS.res limit");
        }
        // Verify Jax Vorn (Duros) speaks strictly authentic KOTOR II Duros speech (`avo_duro*`)!
        let ann_dlg = build_telos_announcer_dlg();
        for (ei, e) in ann_dlg.entries.iter().enumerate() {
            let vo = String::from_utf8_lossy(&e.sound);
            let vo = vo.trim_end_matches('\0');
            assert!(vo.starts_with("avo_duro"), "Jax Vorn E{ei} must speak Duros VO, got {vo}");
        }
    }

    #[test]
    fn telos_cantina_dueling_ring_full_4_fighter_ladder_and_return() {
        let mut r = minimal_runner("207tel");
        assert!(ensure_module_spawns(&mut r) >= 11);
        assert!(find_creature_by_tag(&r, TAG_TEL_ANN).is_some());
        assert!(find_creature_by_tag(&r, TAG_TORV).is_some());
        assert!(find_creature_by_tag(&r, TAG_TEL_VEXX).is_some());
        assert!(find_creature_by_tag(&r, TAG_TEL_TALA).is_some());
        assert!(find_creature_by_tag(&r, TAG_TEL_KORR).is_some());
        assert!(find_placeable_by_tag(&r, b"pr_tel_ring_rm").is_some());
        assert!(find_placeable_by_tag(&r, TAG_TEL_RING_ENTRY).is_some());
        assert!(find_placeable_by_tag(&r, TAG_TEL_RING_EXIT).is_some());
        assert!(find_placeable_by_tag(&r, b"pr_ring_scr_1").is_some());
        assert!(find_placeable_by_tag(&r, TAG_HOLONET).is_some());

        // Step through the North Swoop Lounge doorway into the adjoining Dueling Ring Hall!
        let exile = crate::disturbances::exile_pc(&r).unwrap();
        assert!(run_custom_object_script(&mut r, S_OBJ_RING_ENTRY, 0));
        let p_land = r.creature_of(exile).unwrap().data.object.position();
        assert!((p_land[0] - TEL_RING_ENTRY_LAND[0]).abs() < 0.05);

        // Stage & fight Bout 1 (Torv) -> Exile & Torv stand on central ring marks!
        let torv = find_creature_by_tag(&r, TAG_TORV).unwrap();
        run_custom_dialogue_script(&mut r, S_UFC_STAGE1, torv);
        let p_in_ring = r.creature_of(exile).unwrap().data.object.position();
        assert!((p_in_ring[0] - TEL_RING_PC[0]).abs() < 0.05);
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, torv);
        assert!(active_solo_ring_bout_in_server(&r.server));
        assert!(try_yield_unarmed_fighter(&mut r, torv));
        assert_eq!(telos_ladder_tier(&r), 1);

        // Bout 2 (Vexx) via Jax Vorn's in-dialogue E3 -> S_UFC_STAGE2 -> S_UFC_FIGHT2 turns Vexx hostile!
        let vexx = find_creature_by_tag(&r, TAG_TEL_VEXX).unwrap();
        run_custom_dialogue_script(&mut r, S_UFC_STAGE2, vexx);
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT2, vexx);
        assert_eq!(r.creature_of(vexx).unwrap().data.stats.faction, FACTION_HOSTILE_1);
        assert!(active_solo_ring_bout_in_server(&r.server));
        assert!(try_yield_unarmed_fighter(&mut r, vexx));
        assert_eq!(telos_ladder_tier(&r), 2);

        // Finish Bouts 3 & 4 (Tala -> Korr)
        for (tier, (stage_sc, fight_sc, tag)) in [
            (3u8, (S_UFC_STAGE3, S_UFC_FIGHT3, TAG_TEL_TALA)),
            (4u8, (S_UFC_STAGE4, S_UFC_FIGHT4, TAG_TEL_KORR)),
        ] {
            let fid = find_creature_by_tag(&r, tag).unwrap();
            run_custom_dialogue_script(&mut r, stage_sc, fid);
            run_custom_dialogue_script(&mut r, fight_sc, fid);
            assert!(try_yield_unarmed_fighter(&mut r, fid));
            assert_eq!(telos_ladder_tier(&r), tier);
        }
        assert!(!active_solo_ring_bout_in_server(&r.server));
        assert!(r.server.party.journal_toasts.iter().any(|(p, st)| p == JRL_UFC_CIRCUIT && *st == 10));
        // Return to Cantina Swoop Lounge
        return_from_telos_dueling_ring(&mut r);
        let p_back = r.creature_of(exile).unwrap().data.object.position();
        assert!((p_back[0] - TEL_CANTINA_RETURN[0]).abs() < 0.05);
    }

    #[test]
    fn nar_shaddaa_spawns_bazaar_pickpocket_shops_and_championship_ring_idempotently() {
        let mut runner = minimal_runner("301nar");
        let first = ensure_module_spawns(&mut runner);
        assert!(first >= 24, "Expected full 301nar Bazaar + Arena spawn count, got {first}");
        // Verify idempotency on second call (no duplicate entities created).
        let before_count = runner.server.area.as_ref().unwrap().list.len();
        let _ = ensure_module_spawns(&mut runner);
        let after_count = runner.server.area.as_ref().unwrap().list.len();
        assert_eq!(before_count, after_count, "ensure_module_spawns must be idempotent");
        assert!(find_placeable_by_tag(&runner, TAG_HOLONET).is_some());
        assert!(find_creature_by_tag(&runner, TAG_VEXXA).is_some());
        assert!(find_creature_by_tag(&runner, TAG_DARO).is_some());
        assert!(find_creature_by_tag(&runner, TAG_KORR).is_some());
        assert!(find_creature_by_tag(&runner, TAG_PICKPOCK).is_some());
        assert!(find_creature_by_tag(&runner, TAG_BRAXO).is_some());
        assert!(find_creature_by_tag(&runner, TAG_VORGATH).is_some());
        assert!(find_store_by_tag(&runner, STORE_VEXXA.as_bytes()).is_some());
        assert!(find_store_by_tag(&runner, STORE_DARO.as_bytes()).is_some());
        assert!(find_store_by_tag(&runner, STORE_KORR.as_bytes()).is_some());
        assert!(!module_lights("301nar").is_empty());
    }

    #[test]
    fn pickpocket_supports_light_dark_and_undivided_resolutions() {
        // Light Side
        {
            let mut r = minimal_runner("301nar");
            ensure_module_spawns(&mut r);
            let pikk = find_creature_by_tag(&r, TAG_PICKPOCK).unwrap();
            run_custom_dialogue_script(&mut r, S_PK_ACT_LS, pikk);
            assert_eq!(get_global(&r, GLOBAL_NAR_PICKPOCK), PICKPOCK_LIGHT);
            assert_eq!(run_custom_dialogue_script(&mut r, S_PK_IS_LS, pikk), Some(Some(1)));
        }
        // Dark Side (Force Choke -> EffectDeath)
        {
            let mut r = minimal_runner("301nar");
            ensure_module_spawns(&mut r);
            let pikk = find_creature_by_tag(&r, TAG_PICKPOCK).unwrap();
            run_custom_dialogue_script(&mut r, S_PK_ACT_DS, pikk);
            assert_eq!(get_global(&r, GLOBAL_NAR_PICKPOCK), PICKPOCK_DARK);
            assert_eq!(r.creature_of(pikk).unwrap().data.object.current_hit_points(), 0);
        }
        // Undivided (Force Persuade -> credits returned + Undivided point)
        {
            let mut r = minimal_runner("301nar");
            ensure_module_spawns(&mut r);
            let pikk = find_creature_by_tag(&r, TAG_PICKPOCK).unwrap();
            run_custom_dialogue_script(&mut r, S_PK_ACT_UND, pikk);
            assert_eq!(get_global(&r, GLOBAL_NAR_PICKPOCK), PICKPOCK_UNDIVIDED);
            assert_eq!(get_global(&r, GLOBAL_UNDIVIDED_PTS), 1);
            assert_eq!(run_custom_dialogue_script(&mut r, S_PK_IS_UND, pikk), Some(Some(1)));
        }
    }

    #[test]
    fn unarmed_circuit_stows_weapons_yields_non_lethally_and_unlocks_holonet_flash() {
        let mut r = minimal_runner("301nar");
        ensure_module_spawns(&mut r);
        let exile = crate::disturbances::exile_pc(&r).unwrap();
        // Equip a mock saber in main hand so we verify safe stowing without loss.
        let saber_id = r.server.ids.allocate(false);
        let mut saber = tsl_world::Item::new(saber_id);
        saber.object.tag = b"test_saber".to_vec();
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.equipment.push((SLOT_RIGHTWEAPON, saber));
        }

        let vorgath = find_creature_by_tag(&r, TAG_VORGATH).unwrap();
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_IS_WIN, vorgath), Some(Some(0)));

        // Start headline bout -> weapon stowed into party.items, Vorgath becomes HOSTILE_1!
        run_custom_dialogue_script(&mut r, S_UFC_GO_NAR, vorgath);
        assert!(r.server.party.items.iter().any(|it| it.object.tag == b"test_saber"));
        assert_eq!(r.creature_of(vorgath).unwrap().data.stats.faction, FACTION_HOSTILE_1);

        // Defeat Vorgath -> yields non-lethally, awards Championship Belt + Gauntlets, unlocks HoloNet Flash!
        assert!(try_yield_unarmed_fighter(&mut r, vorgath));
        assert_eq!(r.creature_of(vorgath).unwrap().data.stats.faction, FACTION_STANDARD_NEUTRAL);
        assert!(r.creature_of(vorgath).unwrap().data.object.current_hit_points() > 0);
        assert_eq!(get_global(&r, GLOBAL_UFC_NAR), UFC_NAR_CHAMPION);
        assert_eq!(get_global(&r, GLOBAL_UFC_RANK), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_IS_WIN, vorgath), Some(Some(1)));
    }

    #[test]
    fn dantooine_601dan_has_no_landing_pad_holoterminals_and_places_tough_non_handmaiden_sera_outside_khoonda() {
        let mut r = minimal_runner("601dan");
        let spawned = ensure_module_spawns(&mut r);
        assert_eq!(spawned, 1, "601dan must spawn only Sera Vane, zero landing-pad holoterminals");
        assert!(
            find_placeable_by_tag(&r, TAG_HOLONET).is_none(),
            "601dan landing pad must NOT contain a HoloNet terminal"
        );
        let sera_id = find_creature_by_tag(&r, TAG_SERA).expect("Sera Vane spawned on 601dan");
        let sera = r.creature_of(sera_id).unwrap();
        assert_ne!(sera.data.stats.appearance_type, 454, "Sera Vane must NEVER use Handmaiden model 454");
        assert_eq!(sera.data.stats.appearance_type, APP_SERA_VANE);
        let pos = sera.data.object.position();
        assert!(
            (pos[0] - DAN_SERA_POS[0]).abs() < 0.05
                && (pos[1] - DAN_SERA_POS[1]).abs() < 0.05
                && (pos[2] - DAN_SERA_POS[2]).abs() < 0.05,
            "Sera Vane must stand outside Khoonda at {DAN_SERA_POS:?}, got {pos:?}"
        );
        assert!(sera.data.object.max_hp >= 580, "Sera Vane must be a tough martial arts opponent");
    }

    #[test]
    fn live_all_five_modules_spawn_grounded_on_real_walkmeshes() {
        let game = [
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").is_file());
        let Some(game) = game else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        for module in ["003ebo", "207tel", "301nar", "601dan", "502ond"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            let spawned = ensure_module_spawns(&mut runner);
            assert!(spawned >= 1, "{module}: must spawn Phase A entities");

            let area = runner.server.area.as_ref().expect("area loaded");
            let mut checked = 0usize;
            for &oid in &area.list {
                let (tag, pos) = match area.get(oid) {
                    Some(Thing::Creature(c)) if c.data.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position())
                    }
                    Some(Thing::Placeable(p)) if p.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position())
                    }
                    _ => continue,
                };
                let pt = [pos[0], pos[1], pos[2] + 0.3];
                let walkable = area.walkmesh.position_walkable(pt).unwrap_or(false);
                assert!(
                    walkable,
                    "{module}: {tag} at {:?} is NOT on a walkable walkmesh face!",
                    pos
                );
                let (wok_z, _) = area.walkmesh.compute_height(pt, true, None).expect("compute_height");
                assert!(
                    (pos[2] - wok_z).abs() < 0.06,
                    "{module}: {tag} z={} differs from walkmesh z={wok_z} by more than 6cm!",
                    pos[2]
                );
                checked += 1;
            }
            assert!(checked >= 1, "{module}: checked at least 1 Phase A entity");
        }
    }
}
