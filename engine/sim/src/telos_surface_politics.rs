//! Project Redemption -- Telos IV Surface Political Disputes & Land-Dispute Court Mediation
//! (`telos_surface_politics.rs`).
//!
//! Delivers the 3 dual-outcome Ithorian vs. Czerka Telos Surface sidequests (`PR_TEL_DISPUTE_Q1..3`)
//! and the climactic **Telos Land-Dispute Court Mediation (`PR_TEL_COURT_RULING`)**, speaking the
//! exact locked signed-`i8` 12-faction reputation schema via [`crate::faction_bridge`] (100%
//! synchronized with `PR_REP_APPLIED_B` so zero double-grants can occur):
//!
//! 1. **Dual-Side Field Briefings (`231tel` Restoration Zone Plateau Approach):**
//!    - **Ithorian Hydro-Surveyor Maelo** (`pr_tel_ith_lia`) and **Czerka Field Factor Drev Korin**
//!      (`pr_tel_czk_lia`) may BOTH be consulted in any order without locking either faction out.
//! 2. **Three Dual-Outcome Surface Disputes (Each Playable for Either Side -- with Light, Brutal
//!    Dark Side, Purple/Undivided, and Skill/INT-Gated Balanced Compromise Resolutions):**
//!    - **Quest 1 (`231tel`, `PR_TEL_DISPUTE_Q1`):** *Restoration Shield Aquifer Diversion*
//!      (`pr_tel_q1_con`) -> Ithorian (`+8 Ithorians, -6 Czerka`), Czerka (`+8 Czerka, -6 Ithorians`),
//!      or Metered Republic Load-Split (`+4 Ithorians, +4 Czerka, +4 Republic`).
//!    - **Quest 2 (`233tel`, `PR_TEL_DISPUTE_Q2`):** *Canyon Salvage & Eco-Zone Boundary Markers*
//!      (`pr_tel_q2_con`) -> Ithorian (`+8 Ithorians, -6 Czerka`), Czerka (`+8 Czerka, -6 Ithorians`),
//!      or Independent TSF/Republic Boundary Audit (`+5 TSF, +4 Republic, +3 Ithorians, +3 Czerka`).
//!    - **Quest 3 (`232tel`, `PR_TEL_DISPUTE_Q3`):** *Military Sublevel Reclamation Charter*
//!      (`pr_tel_q3_con`, placed inside the non-gas `232tel` Security Control chamber strictly clear
//!      of all 36 `G_T_TRAP012` vents, `DrdTank`, and `TelosShuttle` / `tr_shuttle.ncs`) ->
//!      Ithorian (`+9 Ithorians, -7 Czerka`), Czerka (`+9 Czerka, -7 Ithorians`), or Sealed
//!      Republic/TSF Custody + Shadow Telemetry (`+6 Republic, +5 TSF, +4 GotoShadowNetwork`).
//! 3. **Climactic Land-Dispute Court Mediation (`PR_TEL_COURT_RULING`, Unlocked Once Q1..Q3 Resolve):**
//!    - Convened by **Magistrate Vaelen Rusk** (`pr_tel_arbiter` in `201tel` Dock Module 126 public
//!      concourse) OR via the **Surface Arbitration Relay** (`pr_tel_crt_rel` in `231tel`).
//!    - Dynamically audits the Exile's exact 3-quest record (3-0 Ithorian, 3-0 Czerka, Split /
//!      Double-Dealing, or Audited Compromise) and forces a binding ruling:
//!      - **Exclusive Ithorian Restoration Mandate (`1`):** `+20 Ithorians, -30 Czerka` (Light,
//!        Brutal Dark Side, or Purple Undivided rationale).
//!      - **Czerka Corporate Reclamation Charter (`2`):** `+20 Czerka, -30 Ithorians` (Ruthless
//!        Dark Side or Cold Purple Realpolitik rationale).
//!      - **Razor-Edge `[Intelligence 16]` + `[Persuade 14]` Third-Way Republic/TSF Receivership (`3`):**
//!        `-10 Ithorians, -10 Czerka, +10 Republic, +10 GotoShadowNetwork` + `+2 Undivided`.
//!
//! 100% clean-room original 3951 BBY prose (pure ASCII); zero retail files modified.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::faction_bridge::{
    self, COURT_PENDING, COURT_RULING_CZERKA, COURT_RULING_ITHORIANS,
    COURT_RULING_THIRD_WAY_COMPROMISE, DISPUTE_BALANCED_COMPROMISE, DISPUTE_CZERKA,
    DISPUTE_ITHORIAN, DISPUTE_UNRESOLVED, GLOBAL_TEL_COURT_RULING, GLOBAL_TEL_DISPUTE_Q1,
    GLOBAL_TEL_DISPUTE_Q2, GLOBAL_TEL_DISPUTE_Q3,
};
use crate::script::Runner;

// ====================================================================================================
// Persistent Globals (Strictly <= 21 ASCII Bytes) & Custom ResRefs (<= 16 Lowercase ASCII Bytes)
// ====================================================================================================

/// Briefing & inspection tracking bitmask (`KIND_NUMBER`, `<= 21` bytes):
/// - `bit 0`: Ithorian Surveyor Maelo briefing heard
/// - `bit 1`: Czerka Factor Drev Korin briefing heard
/// - `bit 2`: Q1 terminal inspected
/// - `bit 3`: Q2 terminal inspected
/// - `bit 4`: Q3 terminal inspected
/// - `bit 5`: Court arbitration docket opened
pub const GLOBAL_DISP_BRIEFINGS: &str = "PR_TEL_DISP_BRF";

/// Method/alignment tone ledger (`KIND_NUMBER`, `<= 21` bytes, 2 bits each for Q1, Q2, Q3, Court):
/// `0 = none, 1 = Light, 2 = Brutal Dark Side, 3 = Purple/Undivided`.
pub const GLOBAL_DISP_METHODS: &str = "PR_TEL_DISP_METH";

/// Shared Cycles & Echoes bitmask B (`80bf724f` contract, `Image::extended`, 0 vanilla slots):
/// - `bit 0` (`0x01`): Telos Surface Politics & Land Court Resolved (`PR_TEL_DISPUTE_Q1..3 != 0`
///   and `PR_TEL_COURT_RULING != 0`), feeding `80bf724f`'s `PR_EMP_UNLOCK` verification gate.
pub const GLOBAL_CYCLE_MASK_B: &str = "PR_CYCLE_MASK_B";
pub const CYCLE_B_TELOS_POLITICS_DONE: u8 = 1 << 0;

/// Idempotent Wave 5 paired WIS/INT deduction guard (`Image::extended`, 0 vanilla slots):
/// - `bit 6` (`0x40`): Telos Surface ecological Cycle deduction (`231tel` Maelo/Korin or `232tel` Q3)
/// - `bit 7` (`0x80`): Telos Land-Dispute Court legal Cycle deduction (`201tel` Magistrate Rusk / `231tel` Relay)
/// (Bits 0..=5 are owned by `midgame_factions.rs` -- zero overlap.)
pub const GLOBAL_W5_WISINT_M: &str = "PR_W5_WISINT_M";
pub const W5_BIT_TEL_ECO_CYCLE: u8 = 1 << 6;
pub const W5_BIT_TEL_LAW_CYCLE: u8 = 1 << 7;

pub const BRF_ITHORIAN: u8 = 1 << 0;
pub const BRF_CZERKA: u8 = 1 << 1;
pub const BRF_Q1_SEEN: u8 = 1 << 2;
pub const BRF_Q2_SEEN: u8 = 1 << 3;
pub const BRF_Q3_SEEN: u8 = 1 << 4;
pub const BRF_COURT_OPEN: u8 = 1 << 5;

pub const METHOD_NONE: u8 = 0;
pub const METHOD_LIGHT: u8 = 1;
pub const METHOD_DARK: u8 = 2;
pub const METHOD_PURPLE: u8 = 3;

/// Custom Journal plot tags (`gui_journal.rs` via `phase_a::custom_journal_entry`, `<= 16` bytes).
pub const JRL_TELOS_DISPUTES: &str = "pr_tel_disp";
pub const JRL_TELOS_COURT: &str = "pr_tel_court";
/// `planetary.2da` row `9` = Telos.
const PLANET_TELOS: i32 = 9;

// --- Entity Tags & Dialogue ResRefs (All <= 16 Lowercase ASCII Bytes) -------------------------------

pub const TAG_ITH_LIAISON: &[u8] = b"pr_tel_ith_lia";
pub const TAG_CZK_LIAISON: &[u8] = b"pr_tel_czk_lia";
pub const TAG_Q1_CONSOLE: &[u8] = b"pr_tel_q1_con";
pub const TAG_Q2_CONSOLE: &[u8] = b"pr_tel_q2_con";
pub const TAG_Q3_CONSOLE: &[u8] = b"pr_tel_q3_con";
pub const TAG_COURT_ARBITER: &[u8] = b"pr_tel_arbiter";
pub const TAG_COURT_RELAY: &[u8] = b"pr_tel_crt_rel";

pub const DLG_ITH_LIAISON: &str = "pr_tp_ithlia";
pub const DLG_CZK_LIAISON: &str = "pr_tp_czklia";
pub const DLG_Q1_MANIFOLD: &str = "pr_tp_q1con";
pub const DLG_Q2_BEACON: &str = "pr_tp_q2con";
pub const DLG_Q3_CHARTER: &str = "pr_tp_q3con";
pub const DLG_LAND_COURT: &str = "pr_tp_court";

// Object OnUsed / OnDialogue scripts (<= 16 lowercase ASCII bytes)
const S_OBJ_ITH_TALK: &str = "pr_tp_ith_u";
const S_OBJ_CZK_TALK: &str = "pr_tp_czk_u";
const S_OBJ_Q1_USE: &str = "pr_tp_q1_u";
const S_OBJ_Q2_USE: &str = "pr_tp_q2_u";
const S_OBJ_Q3_USE: &str = "pr_tp_q3_u";
const S_OBJ_COURT_USE: &str = "pr_tp_crt_u";

// Dialogue conditionals (<= 16 lowercase ASCII bytes)
const S_Q1_OPEN: &str = "pr_tp_q1open";
const S_Q1_DONE: &str = "pr_tp_q1done";
const S_Q2_OPEN: &str = "pr_tp_q2open";
const S_Q2_DONE: &str = "pr_tp_q2done";
const S_Q3_OPEN: &str = "pr_tp_q3open";
const S_Q3_DONE: &str = "pr_tp_q3done";
const S_Q1_COMP_OK: &str = "pr_tp_q1cmp";
const S_Q2_AUD_OK: &str = "pr_tp_q2aud";
const S_Q3_SEC_OK: &str = "pr_tp_q3sec";

const S_COURT_WAIT: &str = "pr_tp_cwait";
const S_COURT_READY: &str = "pr_tp_crdy";
const S_COURT_DONE: &str = "pr_tp_cdone";
const S_REC_ALL_ITH: &str = "pr_tp_rith";
const S_REC_ALL_CZK: &str = "pr_tp_rczk";
const S_REC_SPLIT: &str = "pr_tp_rspl";
const S_REC_BAL: &str = "pr_tp_rbal";
const S_THIRD_WAY_OK: &str = "pr_tp_3way";
const S_THIRD_WAY_NO: &str = "pr_tp_3wno";
const S_CRT_IS_ITH: &str = "pr_tp_ci";
const S_CRT_IS_CZK: &str = "pr_tp_cc";
const S_CRT_IS_3W: &str = "pr_tp_c3";
const S_BRF_BOTH: &str = "pr_tp_both";

// Dialogue actions (<= 16 lowercase ASCII bytes)
const S_ACT_BRF_ITH: &str = "pr_tp_bith";
const S_ACT_BRF_CZK: &str = "pr_tp_bczk";

const S_ACT_Q1_ITH_LS: &str = "pr_tp_q1il";
const S_ACT_Q1_ITH_DS: &str = "pr_tp_q1id";
const S_ACT_Q1_ITH_PR: &str = "pr_tp_q1ip";
const S_ACT_Q1_CZK_DS: &str = "pr_tp_q1cd";
const S_ACT_Q1_CZK_PR: &str = "pr_tp_q1cp";
const S_ACT_Q1_BAL: &str = "pr_tp_q1bl";

const S_ACT_Q2_ITH_LS: &str = "pr_tp_q2il";
const S_ACT_Q2_ITH_DS: &str = "pr_tp_q2id";
const S_ACT_Q2_ITH_PR: &str = "pr_tp_q2ip";
const S_ACT_Q2_CZK_DS: &str = "pr_tp_q2cd";
const S_ACT_Q2_CZK_PR: &str = "pr_tp_q2cp";
const S_ACT_Q2_BAL: &str = "pr_tp_q2bl";

const S_ACT_Q3_ITH_LS: &str = "pr_tp_q3il";
const S_ACT_Q3_ITH_DS: &str = "pr_tp_q3id";
const S_ACT_Q3_ITH_PR: &str = "pr_tp_q3ip";
const S_ACT_Q3_CZK_DS: &str = "pr_tp_q3cd";
const S_ACT_Q3_CZK_PR: &str = "pr_tp_q3cp";
const S_ACT_Q3_BAL: &str = "pr_tp_q3bl";

const S_ACT_CRT_ITH_LS: &str = "pr_tp_cil";
const S_ACT_CRT_ITH_DS: &str = "pr_tp_cid";
const S_ACT_CRT_ITH_PR: &str = "pr_tp_cip";
const S_ACT_CRT_CZK_DS: &str = "pr_tp_ccd";
const S_ACT_CRT_CZK_PR: &str = "pr_tp_ccp";
const S_ACT_CRT_3WAY: &str = "pr_tp_c3w";

// Wave 5 paired WIS/INT ecological & legal Cycle conditionals and Escape-safe actions (<= 16 lowercase ASCII)
const S_W5_ECO_WIS: &str = "pr_tp_w5ecw";
const S_W5_ECO_INT: &str = "pr_tp_w5eci";
const S_W5_Q3_CYC: &str = "pr_tp_w5q3c";
const S_W5_LAW_WIS: &str = "pr_tp_w5lww";
const S_W5_LAW_INT: &str = "pr_tp_w5lwi";

const S_A_W5_ECW: &str = "pr_tp_a_w5ew";
const S_A_W5_ECI: &str = "pr_tp_a_w5ei";
const S_A_W5_KOW: &str = "pr_tp_a_w5kw";
const S_A_W5_KOI: &str = "pr_tp_a_w5ki";
const S_A_W5_Q3C: &str = "pr_tp_a_w5q3";
const S_A_W5_LWW: &str = "pr_tp_a_w5lw";
const S_A_W5_LWI: &str = "pr_tp_a_w5li";

const ALL_LOCAL_GLOBALS: [&str; 4] = [
    GLOBAL_DISP_BRIEFINGS,
    GLOBAL_DISP_METHODS,
    GLOBAL_CYCLE_MASK_B,
    GLOBAL_W5_WISINT_M,
];

const ALL_LOCAL_RESREFS: [&str; 56] = [
    JRL_TELOS_DISPUTES,
    JRL_TELOS_COURT,
    "pr_tel_ith_lia",
    "pr_tel_czk_lia",
    "pr_tel_q1_con",
    "pr_tel_q2_con",
    "pr_tel_q3_con",
    "pr_tel_arbiter",
    "pr_tel_crt_rel",
    DLG_ITH_LIAISON,
    DLG_CZK_LIAISON,
    DLG_Q1_MANIFOLD,
    DLG_Q2_BEACON,
    DLG_Q3_CHARTER,
    DLG_LAND_COURT,
    S_OBJ_ITH_TALK,
    S_OBJ_CZK_TALK,
    S_OBJ_Q1_USE,
    S_OBJ_Q2_USE,
    S_OBJ_Q3_USE,
    S_OBJ_COURT_USE,
    S_Q1_OPEN,
    S_Q1_DONE,
    S_Q2_OPEN,
    S_Q2_DONE,
    S_Q3_OPEN,
    S_Q3_DONE,
    S_Q1_COMP_OK,
    S_Q2_AUD_OK,
    S_Q3_SEC_OK,
    S_COURT_WAIT,
    S_COURT_READY,
    S_COURT_DONE,
    S_REC_ALL_ITH,
    S_REC_ALL_CZK,
    S_REC_SPLIT,
    S_REC_BAL,
    S_THIRD_WAY_OK,
    S_THIRD_WAY_NO,
    S_CRT_IS_ITH,
    S_CRT_IS_CZK,
    S_CRT_IS_3W,
    S_BRF_BOTH,
    S_ACT_BRF_ITH,
    S_ACT_BRF_CZK,
    S_ACT_Q1_ITH_LS,
    S_ACT_Q1_ITH_DS,
    S_ACT_Q1_ITH_PR,
    S_ACT_Q1_CZK_DS,
    S_ACT_Q1_CZK_PR,
    S_ACT_Q1_BAL,
    S_ACT_Q2_ITH_LS,
    S_ACT_Q2_ITH_DS,
    S_ACT_Q2_ITH_PR,
    S_ACT_Q2_CZK_DS,
    S_ACT_Q2_CZK_PR,
];

const ALL_EXTRA_RESREFS: [&str; 25] = [
    S_ACT_Q2_BAL,
    S_ACT_Q3_ITH_LS,
    S_ACT_Q3_ITH_DS,
    S_ACT_Q3_ITH_PR,
    S_ACT_Q3_CZK_DS,
    S_ACT_Q3_CZK_PR,
    S_ACT_Q3_BAL,
    S_ACT_CRT_ITH_LS,
    S_ACT_CRT_ITH_DS,
    S_ACT_CRT_ITH_PR,
    S_ACT_CRT_CZK_DS,
    S_ACT_CRT_CZK_PR,
    S_ACT_CRT_3WAY,
    S_W5_ECO_WIS,
    S_W5_ECO_INT,
    S_W5_Q3_CYC,
    S_W5_LAW_WIS,
    S_W5_LAW_INT,
    S_A_W5_ECW,
    S_A_W5_ECI,
    S_A_W5_KOW,
    S_A_W5_KOI,
    S_A_W5_Q3C,
    S_A_W5_LWW,
    S_A_W5_LWI,
];

// Compile-time invariants: every global <= 21 ASCII bytes; every ResRef/tag/script <= 16 lowercase ASCII bytes.
const _: () = {
    let mut i = 0;
    while i < ALL_LOCAL_GLOBALS.len() {
        let b = ALL_LOCAL_GLOBALS[i].as_bytes();
        assert!(b.len() <= 21);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < ALL_LOCAL_RESREFS.len() {
        let b = ALL_LOCAL_RESREFS[k].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        k += 1;
    }
    let mut m = 0;
    while m < ALL_EXTRA_RESREFS.len() {
        let b = ALL_EXTRA_RESREFS[m].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        m += 1;
    }
};

// ====================================================================================================
// Walkmesh-Verified Spawn Coordinates (Verified Against Retail `.wok` & Zero-Collision with 7b4daae5)
// ====================================================================================================

/// `231tel` Restoration Zone safe upper plateau overlook (room 0, `min_obj_dist >= 12.6 m`, clear of
/// Camp #1, Camp #2, boulders, trees, and swoop flight corridors).
pub const POS_231_ITH_LIAISON: [f32; 3] = [218.58, 267.48, 111.8774];
pub const YAW_231_ITH_LIAISON: f32 = 0.25;

pub const POS_231_CZK_LIAISON: [f32; 3] = [218.58, 257.48, 111.8121];
pub const YAW_231_CZK_LIAISON: f32 = 0.65;

/// `231tel` Shield Pylon Aquifer Manifold terminal -- positioned deeper in the lower Restoration
/// Aquifer Oasis Valley (`> 125 m` SE of the crash plateau, clear of Camp #1, Camp #2, boulders,
/// trees, and all 3 swoop flight corridors).
pub const POS_231_Q1_CONSOLE: [f32; 3] = [336.00, 214.00, 94.2621];
pub const YAW_231_Q1_CONSOLE: f32 = 2.15;

/// `231tel` Surface Orbital Arbitration Relay (room 0, `min_obj_dist = 16.40 m`, midway between liaisons).
pub const POS_231_COURT_RELAY: [f32; 3] = [218.58, 262.48, 111.6850];
pub const YAW_231_COURT_RELAY: f32 = 0.0;

/// `233tel` Contested Eco-Zone Transponder Array (room 2, `min_obj_dist = 19.44 m`, > 60 m clear of
/// Droid Master minefield, bounty killers, and Mercenary Commander camp).
pub const POS_233_Q2_CONSOLE: [f32; 3] = [455.41, 186.36, 102.3239];
pub const YAW_233_Q2_CONSOLE: f32 = 0.15;

/// `232tel` Sublevel Reclamation Charter Terminal (room 17 Security Control chamber near `Security`,
/// `min_obj_dist = 3.34 m`, strictly OUTSIDE all 8 poison gas chambers and > 15 m clear of `232tel14`
/// Shuttle Hangar, `DrdTank`, and `TelosShuttle` / `tr_shuttle.ncs`).
pub const POS_232_Q3_CONSOLE: [f32; 3] = [53.50, 127.00, 6.8753];
pub const YAW_232_Q3_CONSOLE: f32 = -1.57;

/// `201tel` Citadel Dock Module 126 public concourse (room 0, `min_obj_dist = 4.99 m`, directly
/// between Bay 2 airlock, rapid-transit `info_term`, and `urban` transition).
pub const POS_201_COURT_ARBITER: [f32; 3] = [70.00, -30.00, 13.1408];
pub const YAW_201_COURT_ARBITER: f32 = 2.55;

// Verified retail `appearance.2da` and `placeables.2da` rows
const APP_ITHORIAN: u16 = 72; // c_ithorian001
const APP_CZERKA_FACTOR: u16 = 472; // Commoner / corporate human male
const APP_MAGISTRATE: u16 = 480; // Republic/TSF formal officer appearance
const PLC_APP_COMP_PANEL: u32 = 23; // PLC_CompPnl
const PLC_APP_COMM_PANEL: u32 = 292; // PLC_commPanel
const PLC_APP_COMP_DARK: u32 = 347; // PLC_CompPnl_b

const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

/// `skills.2da` indices: `0=ComputerUse`, `3=Awareness`, `4=Persuade`.
const SKILL_COMPUTER_USE: u8 = 0;
const SKILL_AWARENESS: u8 = 3;
const SKILL_PERSUADE: u8 = 4;

/// `tsl-world` `CreatureStats::abilities[]` indices (`[Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5]`).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
/// `nwscript.nss` `ABILITY_INTELLIGENCE = 3`, `ABILITY_WISDOM = 4`, `ITEM_PROPERTY_ABILITY_BONUS = 0`.
const ITEM_PROP_ABILITY_BONUS: u16 = 0;
const NW_ABILITY_INT_SUBTYPE: u16 = 3;
const NW_ABILITY_WIS_SUBTYPE: u16 = 4;

/// Hard Third-Way Land Court Mediation gates (exact spec: `[Intelligence 16]` + `[Persuade 14]`).
pub const COURT_THIRD_WAY_INT_DC: i32 = 16;
pub const COURT_THIRD_WAY_PERSUADE_DC: i32 = 14;

// ====================================================================================================
// 3-Quest History Classification & State Helpers
// ====================================================================================================

/// Summary of how the Exile resolved the 3 Telos Surface Disputes (`PR_TEL_DISPUTE_Q1..3`), used
/// by Magistrate Vaelen Rusk and opposing counsels during Land-Dispute Court Mediation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceRecordPattern {
    /// Fewer than all 3 surface disputes have been resolved.
    Incomplete,
    /// All 3 disputes ruled for the Ithorian Restoration Project.
    AllIthorian,
    /// All 3 disputes ruled for Czerka Corporation.
    AllCzerka,
    /// Every dispute resolved via Balanced Republic/TSF audits (zero partisan rulings).
    AllBalanced,
    /// Mixed / contradictory record (sided with both Ithorians and Czerka, or blended partisan & audit).
    SplitContradictory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceDisputeStatus {
    pub q1: u8,
    pub q2: u8,
    pub q3: u8,
    pub court_ruling: u8,
    pub resolved_count: u8,
    pub pattern: SurfaceRecordPattern,
}

/// Engine-portable pure-core classifier for the 3 Telos Surface Disputes (`PR_TEL_DISPUTE_Q1..3`).
pub const fn classify_surface_record_pattern(q1: u8, q2: u8, q3: u8) -> (u8, SurfaceRecordPattern) {
    let resolved_count = (q1 != DISPUTE_UNRESOLVED) as u8
        + (q2 != DISPUTE_UNRESOLVED) as u8
        + (q3 != DISPUTE_UNRESOLVED) as u8;
    let pattern = if resolved_count < 3 {
        SurfaceRecordPattern::Incomplete
    } else if q1 == DISPUTE_ITHORIAN && q2 == DISPUTE_ITHORIAN && q3 == DISPUTE_ITHORIAN {
        SurfaceRecordPattern::AllIthorian
    } else if q1 == DISPUTE_CZERKA && q2 == DISPUTE_CZERKA && q3 == DISPUTE_CZERKA {
        SurfaceRecordPattern::AllCzerka
    } else if q1 == DISPUTE_BALANCED_COMPROMISE
        && q2 == DISPUTE_BALANCED_COMPROMISE
        && q3 == DISPUTE_BALANCED_COMPROMISE
    {
        SurfaceRecordPattern::AllBalanced
    } else {
        SurfaceRecordPattern::SplitContradictory
    };
    (resolved_count, pattern)
}

/// Engine-portable pure-core check for the razor-edge Land Court Third-Way receivership thresholds.
pub const fn passes_third_way_thresholds(eff_int: i32, eff_persuade: i32) -> bool {
    eff_int >= COURT_THIRD_WAY_INT_DC && eff_persuade >= COURT_THIRD_WAY_PERSUADE_DC
}

pub fn surface_dispute_status(runner: &Runner) -> SurfaceDisputeStatus {
    let q1 = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1);
    let q2 = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2);
    let q3 = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3);
    let court_ruling = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING);
    let (resolved_count, pattern) = classify_surface_record_pattern(q1, q2, q3);
    SurfaceDisputeStatus {
        q1,
        q2,
        q3,
        court_ruling,
        resolved_count,
        pattern,
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    for key in ALL_LOCAL_GLOBALS {
        let bytes = key.as_bytes();
        if globals::find(&runner.server.globals, bytes).is_none() {
            let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
        }
    }
}

fn active_module_lower(runner: &Runner) -> String {
    let m = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
}

fn record_method(runner: &mut Runner, slot: u8, method: u8) {
    ensure_globals(runner);
    let shift = (slot.min(3)) * 2;
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_METHODS);
    let cleared = cur & !(0x03 << shift);
    faction_bridge::write_raw_u8(
        runner,
        GLOBAL_DISP_METHODS,
        cleared | ((method & 0x03) << shift),
    );
}

pub fn read_method(runner: &Runner, slot: u8) -> u8 {
    let shift = (slot.min(3)) * 2;
    (faction_bridge::read_raw_u8(runner, GLOBAL_DISP_METHODS) >> shift) & 0x03
}

fn w5_mask(runner: &Runner) -> u8 {
    faction_bridge::read_raw_u8(runner, GLOBAL_W5_WISINT_M)
}

fn set_w5_bit(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = w5_mask(runner);
    if (cur & bit) != 0 {
        return false;
    }
    faction_bridge::write_raw_u8(runner, GLOBAL_W5_WISINT_M, cur | bit);
    true
}

/// Sets `PR_CYCLE_MASK_B` bit 0 (`0x01`) cleanly once all 3 Telos Surface Disputes AND the
/// Land-Dispute Court Mediation have concluded (feeding `80bf724f`'s `PR_EMP_UNLOCK` gate).
/// Strictly idempotent and refuses premature writes while any dispute or the Court is pending.
pub fn sync_cycle_surface_milestone(runner: &mut Runner) -> bool {
    let st = surface_dispute_status(runner);
    if st.resolved_count < 3 || st.court_ruling == COURT_PENDING {
        return false;
    }
    ensure_globals(runner);
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_B);
    if (cur & CYCLE_B_TELOS_POLITICS_DONE) != 0 {
        return false;
    }
    faction_bridge::write_raw_u8(runner, GLOBAL_CYCLE_MASK_B, cur | CYCLE_B_TELOS_POLITICS_DONE);
    true
}

fn active_speaker(runner: &Runner) -> Option<u32> {
    let controlled = runner.server.party.controlled_creature();
    if runner.creature_of(controlled).is_some() {
        Some(controlled)
    } else {
        crate::disturbances::exile_pc(runner)
    }
}

fn speaker_effective_ability(runner: &Runner, gff_idx: usize, nw_subtype: u16) -> i32 {
    const EFFECT_ABILITY_INCREASE: u16 = 36;
    const EFFECT_ABILITY_DECREASE: u16 = 37;
    let Some(s) = active_speaker(runner) else {
        return 0;
    };
    let Some(c) = runner.creature_of(s) else {
        return 0;
    };
    let nw_ability = i32::from(nw_subtype);
    let mut effect_delta = 0i32;
    let mut has_effect_bonus = false;
    for ef in &c.data.effects {
        if ef.kind == EFFECT_ABILITY_INCREASE && ef.int(0) == nw_ability {
            effect_delta += ef.int(1);
            has_effect_bonus = true;
        } else if ef.kind == EFFECT_ABILITY_DECREASE && ef.int(0) == nw_ability {
            effect_delta -= ef.int(1);
        }
    }
    let mut unhydrated_item_delta = 0i32;
    if !has_effect_bonus {
        for (_, item) in &c.data.equipment {
            for prop in &item.properties[0] {
                if prop.kind == ITEM_PROP_ABILITY_BONUS && prop.subtype == nw_subtype {
                    unhydrated_item_delta += i32::from(prop.cost_value);
                }
            }
        }
    }
    let has_races = runner
        .server
        .rules
        .rule_tables
        .as_ref()
        .is_some_and(|t| !t.races.is_empty());
    if has_races
        && let Some(crate::script::Answer::Push(vals)) = crate::creature_stats::answer(
            runner,
            s,
            "GetAbilityScore",
            &[Value::Object(s), Value::Int(nw_ability), Value::Int(0)],
        )
        && let Some(Value::Int(score)) = vals.first()
    {
        return score + unhydrated_item_delta;
    }
    i32::from(c.data.stats.abilities[gff_idx]) + effect_delta + unhydrated_item_delta
}

/// Evaluates the Exile's effective Intelligence (`abilities[2]` + equipped `ITEM_PROPERTY_ABILITY_BONUS`
/// INT gear/implants + active effects via `GetAbilityScore` when rule tables are loaded), matching
/// `telos_tank_golem_narrative.rs` and KOTOR II's `GetAbilityScore(oPC, ABILITY_INTELLIGENCE)`.
pub fn speaker_effective_int(runner: &Runner) -> i32 {
    speaker_effective_ability(runner, GFF_ABILITY_INT, NW_ABILITY_INT_SUBTYPE)
}

/// Evaluates the Exile's effective Wisdom (`abilities[3]` + equipped `ITEM_PROPERTY_ABILITY_BONUS`
/// WIS gear/implants + active effects via `GetAbilityScore` when rule tables are loaded).
pub fn speaker_effective_wis(runner: &Runner) -> i32 {
    speaker_effective_ability(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS_SUBTYPE)
}

/// Evaluates the Exile's effective skill rank (including ability modifier & item bonuses when rules
/// tables are loaded, falling back to stored rank in unit tests).
pub fn speaker_effective_skill(runner: &mut Runner, skill: u8) -> i32 {
    use tsl_world::rules::Rules as _;
    let Some(s) = active_speaker(runner) else {
        return 0;
    };
    let has_skills_2da = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(skill) < t.skills.len());
    let rank = if has_skills_2da {
        crate::bench::skill_rank(runner, s, skill)
    } else {
        crate::bench::rank(runner, s, skill)
    };
    i32::from(rank)
}

/// True when the Exile clears the razor-edge `[Intelligence 16]` + `[Persuade 14]` Land Court gate.
pub fn speaker_passes_court_third_way(runner: &mut Runner) -> bool {
    passes_third_way_thresholds(
        speaker_effective_int(runner),
        speaker_effective_skill(runner, SKILL_PERSUADE),
    )
}

fn shift_alignment(runner: &mut Runner, owner: u32, align: i32, amount: i32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[Value::Object(pc), Value::Int(align), Value::Int(amount), Value::Int(0)],
        owner,
    );
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(pc), Value::Int(xp)], owner);
}

fn award_credits(runner: &mut Runner, owner: u32, credits: i32) {
    if credits <= 0 {
        return;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        table.credits = table.credits.saturating_add(i64::from(credits));
        runner.server.summary_events.push((1, credits as u32));
        return;
    }
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "GiveGoldToCreature",
        &[Value::Object(pc), Value::Int(credits)],
        owner,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
    {
        c.data.gold = c.data.gold.saturating_add(credits as u32);
    }
}

fn set_journal_state(runner: &mut Runner, plot: &str, state: i32) {
    let _ = runner.engine_call(
        "AddJournalQuestEntry",
        &[Value::String(plot.to_string()), Value::Int(state), Value::Int(1)],
        0,
    );
    let plot_exo = Some(plot.as_bytes().to_vec());
    let completed = (plot == JRL_TELOS_DISPUTES && state >= 40)
        || (plot == JRL_TELOS_COURT && state >= 30);
    if let Some(idx) = runner.server.party.journal.find(&plot_exo) {
        if runner.server.party.journal.entries[idx].state < state {
            runner.server.party.journal.entries[idx].state = state;
        }
        if completed {
            runner.server.party.journal.entries[idx].flags |= tsl_journal::flag::END;
        }
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        if let Some(entry) = table
            .journal
            .iter_mut()
            .find(|e| e.plot_id.eq_ignore_ascii_case(plot))
        {
            if entry.state < i64::from(state) {
                entry.state = i64::from(state);
            }
        } else {
            table.journal.push(tsl_formats::save::party::JournalEntry {
                plot_id: plot.to_string(),
                state: i64::from(state),
                date: 0,
                time: 0,
            });
        }
    }
}

fn sync_journal_progress(runner: &mut Runner) {
    let st = surface_dispute_status(runner);
    let brf = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS);
    if st.resolved_count >= 3 {
        set_journal_state(runner, JRL_TELOS_DISPUTES, 40);
        if st.court_ruling != COURT_PENDING {
            set_journal_state(runner, JRL_TELOS_COURT, 30);
        } else {
            set_journal_state(runner, JRL_TELOS_COURT, 10);
        }
    } else if st.resolved_count >= 1 {
        set_journal_state(runner, JRL_TELOS_DISPUTES, 20 + i32::from(st.resolved_count) * 5);
    } else if (brf & (BRF_ITHORIAN | BRF_CZERKA)) != 0 {
        set_journal_state(runner, JRL_TELOS_DISPUTES, 10);
    }
}

/// Resolves custom Journal plot text for `gui_journal.rs` via `phase_a::custom_journal_entry`.
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if plot_id.eq_ignore_ascii_case(JRL_TELOS_DISPUTES) {
        let (body, done) = match state {
            10 => (
                "Both the Ithorian Restoration Project and Czerka Corporation are contesting three \
                 surface infrastructure sites across Telos IV: the Restoration Shield Aquifer \
                 Manifold on the Restoration Zone Landing Ridge, the Canyon Eco-Zone Boundary \
                 Transponders in the Czerka Outskirts, and the Military Sublevel Reclamation \
                 Charter Terminal beneath the excavation site. You may hear both liaisons and \
                 resolve each site on your own terms.",
                false,
            ),
            25 | 30 => (
                "You have begun adjudicating the contested surface sites between the Ithorians and \
                 Czerka. Resolve all three locations -- the Shield Aquifer on the Landing Ridge, \
                 the Eco-Zone Markers in the Czerka Canyon Outskirts, and the Sublevel Charter \
                 inside the Military Sublevel -- to close the evidentiary docket for Citadel \
                 Arbitration.",
                false,
            ),
            40.. => (
                "All three Telos IV surface disputes have been resolved and entered into the \
                 Republic evidentiary ledger. Citadel Arbitration has summoned you to preside over \
                 the final Land-Dispute Court Mediation.",
                true,
            ),
            _ => return None,
        };
        return Some(("Telos Surface Land Disputes", body, done, PLANET_TELOS));
    }
    if plot_id.eq_ignore_ascii_case(JRL_TELOS_COURT) {
        let (body, done) = match state {
            10 => (
                "All three Telos Surface disputes have been entered into record. Speak with \
                 Magistrate Vaelen Rusk on Citadel Station Docking Module 126 or access the \
                 Surface Arbitration Relay on the Restoration Zone Landing Ridge to deliver a \
                 binding Land-Dispute Court verdict.",
                false,
            ),
            30.. => (
                "You delivered a binding verdict in the Telos IV Land-Dispute Court Mediation. The \
                 political and material consequences of your ruling now shape Citadel Station's \
                 standing across the galaxy.",
                true,
            ),
            _ => return None,
        };
        return Some(("Telos Land-Dispute Arbitration", body, done, PLANET_TELOS));
    }
    None
}

// ====================================================================================================
// Dialogue Builder Helpers (Pure ASCII)
// ====================================================================================================

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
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

/// Rule 10 bespoke Orpheus-3B voiced entry node (`no_vo: 0`, `sound_exists: 1`, `wait_flags: 2`).
fn entry_node_vo(text: &str, script: &str, vo: &str, replies: Vec<Link>) -> Node {
    let mut n = entry_node(text, script, replies);
    n.wait_flags = 2;
    n.no_vo = 0;
    n.sound = res(vo);
    n.sound_exists = 1;
    n
}

fn reply_node(text: &str, script: &str, entries: Vec<Link>) -> Node {
    entry_node(text, script, entries)
}

fn wrap_dlg(computer_type: u8, starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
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
        computer_type,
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

// ====================================================================================================
// Clean-Room 3951 BBY Dialogues (KOTOR II / Planescape: Torment Literary Quality, Pure ASCII)
// ====================================================================================================

/// Ithorian Hydro-Surveyor Maelo (`231tel` safe approach terrace).
pub fn build_ithorian_liaison_dlg() -> Dlg {
    let entries = vec![
        // E0: Court already settled
        entry_node(
            "The arbitration seal is already cut into Telos's charter. Whatever grass survives the \
             next decade will grow inside the borders you drew -- or wither outside them.",
            "",
            vec![link(5, S_W5_ECO_WIS), link(6, S_W5_ECO_INT), rlink(4)],
        ),
        // E1: All 3 disputes resolved, awaiting Court Mediation
        entry_node(
            "All three surface ledgers have uploaded to Citadel Station, and Czerka filed an \
             injunction within the hour. Magistrate Vaelen Rusk on Dock Module 126 -- or our \
             ridge arbitration relay -- awaits your verdict.",
            "",
            vec![link(5, S_W5_ECO_WIS), link(6, S_W5_ECO_INT), rlink(4)],
        ),
        // E2: Standard opening / briefing
        entry_node(
            "I am Maelo, hydro-surveyor for the Restoration Project. If you already spoke with \
             Czerka's factor down the ridge, do not apologize -- a scorched world has no patience \
             for polite lies.",
            S_ACT_BRF_ITH,
            vec![
                rlink(0),
                rlink(1),
                link(2, S_BRF_BOTH),
                link(5, S_W5_ECO_WIS),
                link(6, S_W5_ECO_INT),
                rlink(4),
            ],
        ),
        // E3: Detailed breakdown of Q1, Q2, Q3
        entry_node(
            "Three instruments decide whether this shelf holds or slides into slag. South along \
             the ridge sits the Shield Pylon Aquifer Manifold, where Czerka tapped our meltwater \
             basin to sluice bombardment alloy. Across the canyon are the Boundary Transponders \
             shifted forty meters into seeded root-beds overnight, and deep below their dig lies \
             the pre-war Military Sublevel Terminal holding the crustal geo-stabilizers.",
            "",
            vec![
                rlink(1),
                rlink(3),
                link(5, S_W5_ECO_WIS),
                link(6, S_W5_ECO_INT),
                rlink(4),
            ],
        ),
        // E4: Harsh / unsentimental response acknowledging dark/pragmatic motives
        entry_node(
            "Good. We do not ask you to love the soil, only to weigh the hardware. Settle all \
             three sites by your own measure; once the third ledger locks, Republic Arbitration \
             summons you to pass final title.",
            "",
            vec![rlink(4)],
        ),
        // E5: Reaction when player took both briefings
        entry_node(
            "Factor Korin quotes tidy quarterly budgets while omitting one fact: a station \
             orbiting a dead rock fails the month its fuel lanes close. Judge the pump pressures \
             and boundary logs yourself at the terminals.",
            "",
            vec![rlink(0), rlink(4)],
        ),
        // E6: Wave 5 WIS 14 concession (Ecological wound echo haunting Telos restoration)
        entry_node_vo(
            "Maelo's twin throats resonate with a low, mournful hum. 'You listen deeper than any \
             Republic auditor who has walked this ridge. Yes -- we plant roots knowing another fleet \
             could glass this coast before our children see shade. Yet if fear stops the planting, \
             the bombardment never really ended.'",
            "",
            "pr_w5_tsp01",
            vec![rlink(0), rlink(4)],
        ),
        // E7: Wave 5 INT 14 concession (Surface-orbit dependency Cycle)
        entry_node_vo(
            "Maelo inclines his broad head slowly. 'You see the whole loop in one breath: Citadel \
             Station starves without a living crust, and the crust cannot mend without orbital \
             shields. Break either half and Telos stays locked inside a repeating Cycle of ruin and \
             triage.'",
            "",
            "pr_w5_tsp02",
            vec![rlink(0), rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("Tell me exactly which three sites are in dispute.", "", vec![rlink(3)]),
        reply_node(
            "Spare me the piety. If I break Czerka's hold here, I do it on my own terms -- not for your gratitude.",
            "",
            vec![rlink(4)],
        ),
        reply_node(
            "Czerka's factor claims your timelines will bankrupt Citadel Station before a single forest matures.",
            "",
            vec![rlink(5)],
        ),
        reply_node(
            "I will inspect the sites and settle the record myself.",
            "",
            vec![rlink(4)],
        ),
        reply_node("I have heard enough for now.", "", Vec::new()),
        reply_node(
            "[Wisdom 14] Your soil monitors are calibrated for fifty-year root growth, Maelo, yet your crews pack emergency evac kits beside every shuttle pad. You are planting this coast while expecting another orbital bombardment before the canopy matures.",
            S_A_W5_ECW,
            vec![rlink(6)],
        ),
        reply_node(
            "[Intelligence 14] Check the station's life-support and shield-grid coupling: Citadel cannot sustain oxygen and food loads without a living surface, and the surface fails the hour orbital shield generators lose power. Starve either half and both fail together.",
            S_A_W5_ECI,
            vec![rlink(7)],
        ),
    ];
    wrap_dlg(
        0,
        vec![link(0, S_COURT_DONE), link(1, S_COURT_READY), rlink(2)],
        entries,
        replies,
    )
}

/// Czerka Field Factor Drev Korin (`231tel` safe approach terrace).
pub fn build_czerka_liaison_dlg() -> Dlg {
    let entries = vec![
        // E0: Court already settled
        entry_node(
            "Arbitration is closed and the board on Coruscant already has the transcript. Whether \
             you handed us the shelf or cut our throats in court, my ledgers are already moving.",
            "",
            vec![link(5, S_W5_ECO_WIS), link(6, S_W5_ECO_INT), rlink(4)],
        ),
        // E1: All 3 disputes resolved, awaiting Court
        entry_node(
            "All three field entries just hit the Citadel register, and Legal slapped an injunction \
             on the Ithorians. Head to Magistrate Rusk on Dock Module 126 -- or patch through our \
             ridge relay -- and sign who owns the surface.",
            "",
            vec![link(5, S_W5_ECO_WIS), link(6, S_W5_ECO_INT), rlink(4)],
        ),
        // E2: Standard opening / briefing
        entry_node(
            "Drev Korin, Czerka Surface Operations. Talk to the Ithorian up the slope too if you \
             want -- when the valves turn and the charters upload, only signatures count.",
            S_ACT_BRF_CZK,
            vec![
                rlink(0),
                rlink(1),
                link(2, S_BRF_BOTH),
                link(5, S_W5_ECO_WIS),
                link(6, S_W5_ECO_INT),
                rlink(4),
            ],
        ),
        // E3: Czerka's unsentimental case for Q1, Q2, Q3
        entry_node(
            "Three sites, simple math. Down this ridge sits the Shield Aquifer Manifold -- divert \
             that head-pressure to our sluice lines and we pull enough pre-war alloy to keep \
             Citadel's freight slips solvent. Across the canyon are the Boundary Transponders for \
             our salvage claim, and deep inside the Military Sublevel sits the Charter Terminal \
             holding the ordnance deeds.",
            "",
            vec![
                rlink(1),
                rlink(3),
                link(5, S_W5_ECO_WIS),
                link(6, S_W5_ECO_INT),
                rlink(4),
            ],
        ),
        // E4: Czerka accepts ruthless leverage
        entry_node(
            "First honest sentence I have heard on Telos all quarter. Take your cut from the three \
             terminals; once all three lock, the Republic magistrate has to let you arbitrate title.",
            "",
            vec![rlink(4)],
        ),
        // E5: Countering Maelo's argument
        entry_node(
            "The Ithorians want to grow a garden over fifty years while the Sith are still hunting \
             in the dark. If another fleet hits Citadel Station tomorrow, tell me which stops \
             turbolasers faster: topsoil, or Czerka heavy dock turrets funded by military salvage?",
            "",
            vec![rlink(0), rlink(4)],
        ),
        // E6: Wave 5 WIS 14 concession (Corporate crisis-extraction reflex)
        entry_node_vo(
            "Korin's smirk falters for half a beat. 'Off the record? Half our board on Coruscant \
             already wrote off the Outer Rim for the next war. They strip Telos on ninety-day \
             quarters because nobody in a Core tower believes peace lasts fifty years anymore.'",
            "",
            "pr_w5_tsp03",
            vec![rlink(0), rlink(4)],
        ),
        // E7: Wave 5 INT 14 concession (Monetizing a repeating Cycle of ruin)
        entry_node_vo(
            "Korin gives a sharp, reluctant laugh. 'Saul Karath made the scrap, Czerka sells the \
             recovery, and if the crust buckles we bill the Senate for emergency evacuations. You \
             have an auditor's eye, Exile -- wreck and salvage really are two halves of the same \
             Cycle.'",
            "",
            "pr_w5_tsp04",
            vec![rlink(0), rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("Lay out the three surface disputes from Czerka's ledger.", "", vec![rlink(3)]),
        reply_node(
            "Do not mistake my interest for loyalty. If I sign for Czerka, you will pay what I decide.",
            "",
            vec![rlink(4)],
        ),
        reply_node(
            "Surveyor Maelo says stripping the shelf turns Citadel Station into a tomb once trade lanes close.",
            "",
            vec![rlink(5)],
        ),
        reply_node(
            "I will inspect all three terminals and decide who gets what.",
            "",
            vec![rlink(4)],
        ),
        reply_node("Enough talk.", "", Vec::new()),
        reply_node(
            "[Wisdom 14] Look at your lease terms, Korin -- ninety-day salvage quotas and zero long-term maintenance bonds. You mock the Ithorians' fifty-year schedule because Czerka's board already expects the Outer Rim to burn before a single forest matures.",
            S_A_W5_KOW,
            vec![rlink(6)],
        ),
        reply_node(
            "[Intelligence 14] Audit Czerka's ledger: Saul Karath's raid made the scrap you mine, stripping the stabilizers causes fresh subsidence, and Coruscant bills the Senate again for evacuations. Your profit runs on scheduled failure.",
            S_A_W5_KOI,
            vec![rlink(7)],
        ),
    ];
    wrap_dlg(
        0,
        vec![link(0, S_COURT_DONE), link(1, S_COURT_READY), rlink(2)],
        entries,
        replies,
    )
}

/// Quest 1 (`231tel`): Restoration Shield Aquifer Diversion (`PR_TEL_DISPUTE_Q1`).
pub fn build_q1_manifold_dlg() -> Dlg {
    let entries = vec![
        // E0: Already resolved
        entry_node(
            "[SHIELD PYLON AQUIFER MANIFOLD -- LOCKED]\n\
             Pressure routing has already been committed and logged to Citadel Surface Arbitration.",
            "",
            vec![rlink(6)],
        ),
        // E1: Active console inspection
        entry_node(
            "[SHIELD PYLON AQUIFER MANIFOLD -- ACTIVE DISPUTE 1 OF 3]\n\
             Geothermal condensate feeds the shield header at 420 kPa. An Ithorian aquifer line \
             and an unpermitted Czerka sluice tap compete on the bus. Select one routing seal.",
            "",
            vec![
                rlink(0),
                rlink(1),
                rlink(2),
                rlink(3),
                rlink(4),
                link(5, S_Q1_COMP_OK),
                rlink(6),
            ],
        ),
        // E2: Confirmation output
        entry_node(
            "[MANIFOLD SEALED]\n\
             Valve actuators lock with a deep hydraulic shudder. Telemetry packet transmitted to \
             the Telos Surface Dispute Ledger.",
            "",
            vec![rlink(6)],
        ),
    ];
    let replies = vec![
        reply_node(
            "[Ithorians -- Light] Seal Czerka's tap cleanly and restore full water pressure to the Ithorian seeding basin.",
            S_ACT_Q1_ITH_LS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Ithorians -- Brutal Dark Side] Back-flush Czerka's sluice line with scalding runoff to rupture their pumps, seize their valve escrow, and leave the Ithorians in your debt.",
            S_ACT_Q1_ITH_DS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Ithorians -- Undivided Conviction] Lock the basin to the shield grid. A world stripped to slag feeds neither master nor servant.",
            S_ACT_Q1_ITH_PR,
            vec![rlink(2)],
        ),
        reply_node(
            "[Czerka -- Dark Side] Open Czerka's high-pressure bypass, bleed the Ithorian root-beds dry, and collect Factor Korin's salvage fee.",
            S_ACT_Q1_CZK_DS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Czerka -- Undivided Realpolitik] Divert surplus pressure to Czerka's refinery under a hard industrial audit -- survival demands metal before gardens.",
            S_ACT_Q1_CZK_PR,
            vec![rlink(2)],
        ),
        reply_node(
            "[Computer Use 8 / Intelligence 14 / Wisdom 14] Recalibrate the manifold for a metered Republic utility load-split, keeping both the aquifer and legal drainage within treaty limits.",
            S_ACT_Q1_BAL,
            vec![rlink(2)],
        ),
        reply_node("[Step away from the manifold]", "", Vec::new()),
    ];
    wrap_dlg(1, vec![link(0, S_Q1_DONE), link(1, S_Q1_OPEN)], entries, replies)
}

/// Quest 2 (`233tel`): Canyon Salvage & Eco-Zone Boundary Markers (`PR_TEL_DISPUTE_Q2`).
pub fn build_q2_beacon_dlg() -> Dlg {
    let entries = vec![
        // E0: Already resolved
        entry_node(
            "[ECO-ZONE BOUNDARY TRANSPONDER ARRAY -- LOCKED]\n\
             Surface survey coordinates have already been signed and uploaded to Citadel Station.",
            "",
            vec![rlink(6)],
        ),
        // E1: Active console inspection
        entry_node(
            "[ECO-ZONE BOUNDARY TRANSPONDER ARRAY -- ACTIVE DISPUTE 2 OF 3]\n\
             Orbital survey logs reveal forty meters of deliberate coordinate drift: Czerka claim \
             beacons were walked overnight across the Ithorian biosphere line to reclassify a \
             seeded ravine as open salvage ground. Select which survey authority to broadcast.",
            "",
            vec![
                rlink(0),
                rlink(1),
                rlink(2),
                rlink(3),
                rlink(4),
                link(5, S_Q2_AUD_OK),
                rlink(6),
            ],
        ),
        // E2: Confirmation output
        entry_node(
            "[TRANSPONDER GRID UPDATED]\n\
             Orbital beacons chime across the canyon ridge. Coordinates archived under Telos \
             Surface Dispute Record 2.",
            "",
            vec![rlink(6)],
        ),
    ];
    let replies = vec![
        reply_node(
            "[Ithorians -- Light] Purge Czerka's forged beacons and restore the authentic Restoration Zone boundary.",
            S_ACT_Q2_ITH_LS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Ithorians -- Brutal Dark Side] Overload Czerka's claim beacons into slag and transmit a punitive trespass warrant targeting their local crews.",
            S_ACT_Q2_ITH_DS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Ithorians -- Undivided Conviction] Reset the original survey line. A boundary only endures when crossing it carries a price.",
            S_ACT_Q2_ITH_PR,
            vec![rlink(2)],
        ),
        reply_node(
            "[Czerka -- Dark Side] Counter-sign Czerka's shifted coordinates, wipe the Ithorian survey backup, and draw the corporate hazard bonus.",
            S_ACT_Q2_CZK_DS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Czerka -- Undivided Realpolitik] Validate Czerka's salvage claim over the dead slag trench while logging strict corporate liability for overrun.",
            S_ACT_Q2_CZK_PR,
            vec![rlink(2)],
        ),
        reply_node(
            "[Awareness 8 / Persuade 8 / Intelligence 14 / Wisdom 14] File an independent TSF and Republic boundary audit locking both the core flora belt and legal salvage lane.",
            S_ACT_Q2_BAL,
            vec![rlink(2)],
        ),
        reply_node("[Disconnect from the transponder array]", "", Vec::new()),
    ];
    wrap_dlg(1, vec![link(0, S_Q2_DONE), link(1, S_Q2_OPEN)], entries, replies)
}

/// Quest 3 (`232tel`): Military Sublevel Reclamation Charter (`PR_TEL_DISPUTE_Q3`).
pub fn build_q3_charter_dlg() -> Dlg {
    let entries = vec![
        // E0: Already resolved
        entry_node(
            "[MILITARY SUBLEVEL RECLAMATION TERMINAL -- LOCKED]\n\
             Sublevel title deeds and geo-stabilizer keys have already been assigned.",
            "",
            vec![rlink(6)],
        ),
        // E1: Active console inspection
        entry_node(
            "[MILITARY SUBLEVEL RECLAMATION TERMINAL -- ACTIVE DISPUTE 3 OF 3]\n\
             This pre-bombardment Republic registry binds two assets to a single cryptographic \
             deed: deep-crust geo-stabilizer anchors holding the coastal restoration shelf intact, \
             and sealed military ordnance vaults Czerka intends to strip. Choose who inherits the \
             sublevel charter.",
            "",
            vec![
                rlink(0),
                rlink(1),
                rlink(2),
                rlink(3),
                rlink(4),
                link(5, S_Q3_SEC_OK),
                link(7, S_W5_Q3_CYC),
                rlink(6),
            ],
        ),
        // E2: Confirmation output
        entry_node(
            "[SUBLEVEL CHARTER TRANSMITTED]\n\
             Cryptographic seal burned into the Republic military registry. Telos Surface Dispute \
             Record 3 is now closed.",
            "",
            vec![rlink(6)],
        ),
        // E3: Wave 5 WIS 14 / INT 14 Ecological Cycle archive cross-reference
        entry_node_vo(
            "[PRE-BOMBARDMENT ARCHIVE CORRELATION]\n\
             Geo-stabilizer logs predate Saul Karath's raid by forty years: the Republic built \
             this coastal shield during the Mandalorian Wars to survive orbital fire, then leased \
             its maintenance to competing contractors the moment peace returned. Crisis, extraction, \
             and fragile reconstruction repeat across the exact same bedrock.",
            "",
            "pr_w5_tsp05",
            vec![
                rlink(0),
                rlink(1),
                rlink(2),
                rlink(3),
                rlink(4),
                link(5, S_Q3_SEC_OK),
                rlink(6),
            ],
        ),
    ];
    let replies = vec![
        reply_node(
            "[Ithorians -- Light] Assign the sublevel charter and geo-stabilizer keys to Ithorian Restoration engineers.",
            S_ACT_Q3_ITH_LS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Ithorians -- Brutal Dark Side] Purge Czerka's salvage manifest, arm the vault locks against scavengers, and demand the Ithorians' reserve stipend for your decree.",
            S_ACT_Q3_ITH_DS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Ithorians -- Undivided Conviction] Grant the crustal stabilizers to the Ithorians. Weapons corrode in a decade; a collapsed shelf buries everything.",
            S_ACT_Q3_ITH_PR,
            vec![rlink(2)],
        ),
        reply_node(
            "[Czerka -- Dark Side] Transfer full military salvage rights and vault overrides to Czerka Corporation and claim their black-budget disbursement.",
            S_ACT_Q3_CZK_DS,
            vec![rlink(2)],
        ),
        reply_node(
            "[Czerka -- Undivided Realpolitik] Grant Czerka ordnance extraction rights under binding obligation to keep the bunker power grid live for orbital defense.",
            S_ACT_Q3_CZK_PR,
            vec![rlink(2)],
        ),
        reply_node(
            "[Computer Use 10 / Intelligence 15 / Wisdom 15] Seal the military vaults under Republic and TSF custody while archiving a mirrored shadow telemetry key.",
            S_ACT_Q3_BAL,
            vec![rlink(2)],
        ),
        reply_node("[Leave the charter terminal]", "", Vec::new()),
        reply_node(
            "[Wisdom 14 / Intelligence 14] Cross-reference pre-bombardment sublevel logs against Telos's restoration telemetry.",
            S_A_W5_Q3C,
            vec![rlink(3)],
        ),
    ];
    wrap_dlg(1, vec![link(0, S_Q3_DONE), link(1, S_Q3_OPEN)], entries, replies)
}

/// Climactic Telos Land-Dispute Court Mediation (`201tel` Magistrate Vaelen Rusk & `231tel` Relay).
pub fn build_land_court_dlg() -> Dlg {
    build_land_court_dlg_with_dossier(
        "[GALACTIC FACTION STANDINGS DOSSIER] Standing ledger synced with Citadel Arbitration.",
    )
}

pub fn build_land_court_dlg_with_dossier(dossier_summary: &str) -> Dlg {
    let entries = vec![
        // E0: Court already settled (reflects exact ruling)
        entry_node(
            "The Telos IV Land-Dispute Arbitration docket is closed and entered into Senate record. \
             Counsel for both parties have departed with your binding decree.",
            "",
            vec![
                link(9, S_CRT_IS_ITH),
                link(10, S_CRT_IS_CZK),
                link(11, S_CRT_IS_3W),
                link(16, S_W5_LAW_WIS),
                link(17, S_W5_LAW_INT),
                rlink(15),
                rlink(8),
            ],
        ),
        // E1: Disputes still pending (< 3 resolved)
        entry_node(
            "I am Magistrate Vaelen Rusk, Citadel Arbitration Clerk. Both Czerka and the Ithorians \
             petitioned for emergency surface title, but Republic charter law bars a verdict until \
             all three sites log field dispositions: the Shield Aquifer on the Landing Ridge, the \
             Canyon Eco-Markers in the Czerka Outskirts, and the Military Sublevel Charter.",
            "",
            vec![
                link(16, S_W5_LAW_WIS),
                link(17, S_W5_LAW_INT),
                rlink(15),
                rlink(8),
            ],
        ),
        // E2: Court Ready -- Opening Header (branches immediately to exact 3-quest history audit!)
        entry_node(
            "Citadel Arbitration is in session. All three Telos IV field dispositions are verified \
             on record, and TSF Legal has sworn you as deciding Mediator -- hear both counsels \
             before entering binding title.",
            "",
            vec![
                link(0, S_REC_ALL_ITH),
                link(1, S_REC_ALL_CZK),
                link(2, S_REC_SPLIT),
                link(3, S_REC_BAL),
            ],
        ),
        // E3: Record Audit A -- 3-0 All Ithorian
        entry_node(
            "Czerka's counsel steps forward: 'Every valve, survey beacon, and military deed went \
             straight to the Ithorians -- this is an eviction dressed in robes.' Ithorian counsel \
             answers evenly: 'Three times the hardware was weighed against short-term salvage, and \
             three times survival answered.' Magistrate Rusk nods to you: 'Enter your final ruling.'",
            "",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                rlink(12),
                link(13, S_THIRD_WAY_OK),
                link(14, S_THIRD_WAY_NO),
                link(16, S_W5_LAW_WIS),
                link(17, S_W5_LAW_INT),
            ],
        ),
        // E4: Record Audit B -- 3-0 All Czerka
        entry_node(
            "Ithorian counsel lowers his head: 'Aquifer, boundary grid, and bedrock anchors -- \
             three times you signed Telos over to strip-miners.' Czerka's counsel taps the docket: \
             'Then seal the charter and skip the sermon.' Magistrate Rusk meets your eyes: 'Your \
             decree strips one petitioner of every asset on Telos. Speak it.'",
            "",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                rlink(12),
                link(13, S_THIRD_WAY_OK),
                link(14, S_THIRD_WAY_NO),
                link(16, S_W5_LAW_WIS),
                link(17, S_W5_LAW_INT),
            ],
        ),
        // E5: Record Audit C -- Split / Contradictory (played both sides!)
        entry_node(
            "Czerka's counsel taps the audit sheet: 'You drew our credits on one ridge and cut our \
             lines on the next.' Ithorian counsel counters: 'You signed for stewardship at one \
             console and traded our perimeter at another.' Magistrate Rusk raps the desk once: 'No \
             more splitting the ledger -- name the binding title.'",
            "",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                rlink(12),
                link(13, S_THIRD_WAY_OK),
                link(14, S_THIRD_WAY_NO),
                link(16, S_W5_LAW_WIS),
                link(17, S_W5_LAW_INT),
            ],
        ),
        // E6: Record Audit D -- All 3 Balanced Republic/TSF Audits
        entry_node(
            "Neither side holds a majority -- every site sits locked under Republic utility meters \
             and TSF custody seals. Czerka's counsel calls it gridlock; the Ithorian envoy warns \
             that split authority still invites collapse. Magistrate Rusk leans in: 'You held both \
             petitioners in check so far. Deliver your final decree.'",
            "",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                rlink(12),
                link(13, S_THIRD_WAY_OK),
                link(14, S_THIRD_WAY_NO),
                link(16, S_W5_LAW_WIS),
                link(17, S_W5_LAW_INT),
            ],
        ),
        // E7: Verdict -- Exclusive Ithorian Mandate
        entry_node(
            "The arbitration seal strikes, voiding Czerka's surface leases and vesting exclusive \
             stewardship in the Ithorian Restoration Project. Czerka's counsel snaps his case shut \
             and walks out -- you have earned a regional corporate enemy while securing Ithorian \
             shield engineers for Citadel Station.",
            "",
            vec![rlink(8)],
        ),
        // E8: Verdict -- Czerka Corporate Reclamation Charter
        entry_node(
            "The arbitration seal strikes, terminating Ithorian stewardship and passing full \
             reclamation title to Czerka Corporation. The Ithorian delegation withdraws in silence \
             while Czerka immediately mobilizes salvage crews and automated dock batteries under \
             your signature.",
            "",
            vec![rlink(8)],
        ),
        // E9: Verdict -- Razor-Edge Third-Way Receivership (INT 16 + Persuade 14)
        entry_node(
            "Silence drops across the bench as you dismantle both claims: Czerka's pre-war salvage \
             deed lapsed under orbital bombardment, and the Ithorians lack the turret tonnage to \
             hold the sky alone. Magistrate Rusk logs Joint Republic and TSF Statutory Receivership, \
             binding Ithorian shield pylons and Czerka dock cranes under mutual audit while a \
             quiet compliance rider routes Exchange-tracking telemetry to off-book observers.",
            "",
            vec![rlink(8)],
        ),
        // E10: Post-ruling summary lines
        entry_node(
            "Record Summary: Exclusive Ithorian Restoration Mandate entered. Czerka Corporation has \
             branded your name hostile across their regional offices.",
            "",
            vec![rlink(8)],
        ),
        entry_node(
            "Record Summary: Czerka Corporate Reclamation Charter entered. The Ithorian Restoration \
             Project has severed diplomatic standing with you.",
            "",
            vec![rlink(8)],
        ),
        entry_node(
            "Record Summary: Joint Republic/TSF Statutory Receivership entered. Both monopolies were \
             curbed, forcing dual surface shields and orbital dock batteries under audited charter.",
            "",
            vec![rlink(8)],
        ),
        // E13: Explanation if player lacks INT 16 + Persuade 14 for Third Way
        entry_node(
            "Both counsels immediately shred the proposed partition under cross-examination -- \
             without airtight constitutional synthesis and commanding persuasion (Intelligence 16 and \
             Persuade 14), neither faction will submit to Republic receivership. You must issue a \
             decisive verdict for one petitioner, or withdraw until you can force the third way.",
            "",
            vec![rlink(4), rlink(5), rlink(6), rlink(7), rlink(12), rlink(8)],
        ),
        // E14: Live Galactic Faction Standings Dossier (`pr_fac_doss` mirror)
        entry_node(dossier_summary, "pr_fac_sync", vec![rlink(8)]),
        // E15: Wave 5 WIS 15 concession (Scarcity-fear weaponizing frontier law)
        entry_node_vo(
            "Magistrate Rusk sets his gavel down with quiet gravity. 'You see straight through the \
             statutes, Exile. Neither petitioner came here trusting the Republic to protect Telos; \
             both came trying to seize enough leverage to outlive the next storm. When fear writes \
             the charter, law merely postpones the next rupture.'",
            "",
            "pr_w5_tsp06",
            vec![link(18, S_COURT_READY), link(19, S_COURT_WAIT), rlink(8)],
        ),
        // E16: Wave 5 INT 15 concession (Repeating Republic monopoly-collapse legal Cycle)
        entry_node_vo(
            "Magistrate Rusk enters a crisp notation into the Senate court log, his jaw set. \
             'Great Hyperspace, Exar Kun, Malachor -- every frontier recovery outsourced to rival \
             monopolies fractured long before an enemy fleet arrived. Your constitutional warning is \
             now part of Telos's permanent docket.'",
            "",
            "pr_w5_tsp07",
            vec![link(18, S_COURT_READY), link(19, S_COURT_WAIT), rlink(8)],
        ),
    ];

    let replies = vec![
        // R0..R3: Record audit continuations from E2 -> E3..E6
        reply_node("[Hear Counsel Arguments on Your Record]", "", vec![rlink(3)]),
        reply_node("[Hear Counsel Arguments on Your Record]", "", vec![rlink(4)]),
        reply_node("[Hear Counsel Arguments on Your Record]", "", vec![rlink(5)]),
        reply_node("[Hear Counsel Arguments on Your Record]", "", vec![rlink(6)]),
        // R4: Ithorian Light Side
        reply_node(
            "[Rule for Ithorians -- Light] Revoke Czerka's injunction and affirm an Exclusive Restoration Mandate so Telos can heal.",
            S_ACT_CRT_ITH_LS,
            vec![rlink(7)],
        ),
        // R5: Ithorian Brutal Dark Side
        reply_node(
            "[Rule for Ithorians -- Brutal Dark Side] Crush Czerka's petition out of contempt for corporate parasites -- strip their leases and leave the Ithorians answering to my decree.",
            S_ACT_CRT_ITH_DS,
            vec![rlink(7)],
        ),
        // R6: Ithorian Purple Undivided
        reply_node(
            "[Rule for Ithorians -- Undivided Conviction] Award the Restoration Mandate. A living biosphere is strategic foundation, not sentiment; Czerka can eat the loss.",
            S_ACT_CRT_ITH_PR,
            vec![rlink(7)],
        ),
        // R7: Czerka Ruthless Dark Side
        reply_node(
            "[Rule for Czerka -- Dark Side] Terminate Ithorian stewardship, award Czerka the Reclamation Charter, and wire my brokerage share immediately.",
            S_ACT_CRT_CZK_DS,
            vec![rlink(8)],
        ),
        // R8: Exit
        reply_node("[Leave the Arbitration Chamber]", "", Vec::new()),
        // R9..R11: Post-ruling summary queries
        reply_node("[Review Your Ithorian Mandate Decree]", "", vec![rlink(10)]),
        reply_node("[Review Your Czerka Charter Decree]", "", vec![rlink(11)]),
        reply_node("[Review Your Republic Receivership Decree]", "", vec![rlink(12)]),
        // R12: Czerka Cold Purple Realpolitik
        reply_node(
            "[Rule for Czerka -- Undivided Realpolitik] Grant Czerka the Charter. Idealism will not stop the next fleet over Citadel; industrial tonnage and automated turrets might.",
            S_ACT_CRT_CZK_PR,
            vec![rlink(8)],
        ),
        // R13: Third-Way Receivership (INT 16 + Persuade 14)
        reply_node(
            "[Intelligence 16] [Persuade 14] Void BOTH monopolies. Czerka's pre-war title died in the bombardment, and Ithorian charters cannot defend an orbit alone -- place the tract under Joint Republic/TSF Statutory Receivership.",
            S_ACT_CRT_3WAY,
            vec![rlink(9)],
        ),
        // R14: Visible failed/locked hint when player lacks INT 16 + Persuade 14
        reply_node(
            "[Attempt Third-Way Partition -- Requires Intelligence 16 and Persuade 14]",
            "",
            vec![rlink(13)],
        ),
        // R15: In-world Galactic Faction Standings Dossier lookup
        reply_node(
            "[Review Galactic Faction Standings Dossier]",
            "",
            vec![rlink(14)],
        ),
        // R16: Wave 5 WIS 15 legal forensic deduction
        reply_node(
            "[Wisdom 15] Read both emergency injunctions, Magistrate. Neither petitioner trusts the Republic to hold Telos if another fleet arrives -- both are using this court to hoard salvage and shield power before the next siege starts.",
            S_A_W5_LWW,
            vec![rlink(15)],
        ),
        // R17: Wave 5 INT 15 legal historical deduction
        reply_node(
            "[Intelligence 15] Check Senate charters from the Great Hyperspace War through Malachor. Whenever Coruscant outsources frontier rebuilding to rival monopolies, local rule breaks down from infighting before an enemy fleet even arrives.",
            S_A_W5_LWI,
            vec![rlink(16)],
        ),
        // R18: Return to live Arbitration floor
        reply_node("[Return to the Arbitration Floor]", "", vec![rlink(2)]),
        // R19: Return to pending Magistrate Rusk menu
        reply_node("[Return to Magistrate Rusk]", "", vec![rlink(1)]),
    ];

    wrap_dlg(
        0,
        vec![link(0, S_COURT_DONE), link(2, S_COURT_READY), link(1, S_COURT_WAIT)],
        entries,
        replies,
    )
}

// ====================================================================================================
// Custom Object & Dialogue Script Dispatchers
// ====================================================================================================

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let _ = faction_bridge::poll_and_sync(runner);
    let dossier_summary = faction_bridge::format_faction_dossier_summary(runner);
    let dossier_dlg = faction_bridge::build_faction_dossier_dlg(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(faction_bridge::DLG_FACTION_DOSSIER, dossier_dlg);
    d.register_custom_dlg(DLG_ITH_LIAISON, build_ithorian_liaison_dlg());
    d.register_custom_dlg(DLG_CZK_LIAISON, build_czerka_liaison_dlg());
    d.register_custom_dlg(DLG_Q1_MANIFOLD, build_q1_manifold_dlg());
    d.register_custom_dlg(DLG_Q2_BEACON, build_q2_beacon_dlg());
    d.register_custom_dlg(DLG_Q3_CHARTER, build_q3_charter_dlg());
    d.register_custom_dlg(
        DLG_LAND_COURT,
        build_land_court_dlg_with_dossier(&dossier_summary),
    );
}

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_ITH_TALK => DLG_ITH_LIAISON,
        S_OBJ_CZK_TALK => DLG_CZK_LIAISON,
        S_OBJ_Q1_USE => DLG_Q1_MANIFOLD,
        S_OBJ_Q2_USE => DLG_Q2_BEACON,
        S_OBJ_Q3_USE => DLG_Q3_CHARTER,
        S_OBJ_COURT_USE => DLG_LAND_COURT,
        _ => return false,
    };
    register_dialogues(runner);
    let Some(speaker) = active_speaker(runner) else {
        return true;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, dlg, speaker) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, speaker, dlg, 0);
    }
    true
}

fn resolve_q1(runner: &mut Runner, owner: u32, outcome: u8, method: u8, credits: i32, xp: i32) {
    ensure_globals(runner);
    if faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1) != DISPUTE_UNRESOLVED {
        return;
    }
    let _ = faction_bridge::apply_surface_dispute_q1(runner, outcome);
    record_method(runner, 0, method);
    let brf = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS) | BRF_Q1_SEEN;
    faction_bridge::write_raw_u8(runner, GLOBAL_DISP_BRIEFINGS, brf);
    match method {
        METHOD_LIGHT => shift_alignment(runner, owner, ALIGN_LIGHT, 4),
        METHOD_DARK => shift_alignment(runner, owner, ALIGN_DARK, 5),
        METHOD_PURPLE => crate::disturbances::award_undivided_alignment(runner, 1),
        _ => {}
    }
    award_xp(runner, owner, xp);
    award_credits(runner, owner, credits);
    sync_journal_progress(runner);
}

fn resolve_q2(runner: &mut Runner, owner: u32, outcome: u8, method: u8, credits: i32, xp: i32) {
    ensure_globals(runner);
    if faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2) != DISPUTE_UNRESOLVED {
        return;
    }
    let _ = faction_bridge::apply_surface_dispute_q2(runner, outcome);
    record_method(runner, 1, method);
    let brf = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS) | BRF_Q2_SEEN;
    faction_bridge::write_raw_u8(runner, GLOBAL_DISP_BRIEFINGS, brf);
    match method {
        METHOD_LIGHT => shift_alignment(runner, owner, ALIGN_LIGHT, 4),
        METHOD_DARK => shift_alignment(runner, owner, ALIGN_DARK, 5),
        METHOD_PURPLE => crate::disturbances::award_undivided_alignment(runner, 1),
        _ => {}
    }
    award_xp(runner, owner, xp);
    award_credits(runner, owner, credits);
    sync_journal_progress(runner);
}

fn resolve_q3(runner: &mut Runner, owner: u32, outcome: u8, method: u8, credits: i32, xp: i32) {
    ensure_globals(runner);
    if faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3) != DISPUTE_UNRESOLVED {
        return;
    }
    let _ = faction_bridge::apply_surface_dispute_q3(runner, outcome);
    record_method(runner, 2, method);
    let brf = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS) | BRF_Q3_SEEN;
    faction_bridge::write_raw_u8(runner, GLOBAL_DISP_BRIEFINGS, brf);
    match method {
        METHOD_LIGHT => shift_alignment(runner, owner, ALIGN_LIGHT, 4),
        METHOD_DARK => shift_alignment(runner, owner, ALIGN_DARK, 5),
        METHOD_PURPLE => crate::disturbances::award_undivided_alignment(runner, 1),
        _ => {}
    }
    award_xp(runner, owner, xp);
    award_credits(runner, owner, credits);
    sync_journal_progress(runner);
}

fn resolve_court(runner: &mut Runner, owner: u32, ruling: u8, method: u8, credits: i32, xp: i32) {
    ensure_globals(runner);
    let st = surface_dispute_status(runner);
    if st.resolved_count < 3 || st.court_ruling != COURT_PENDING {
        return;
    }
    let _ = faction_bridge::apply_court_ruling(runner, ruling);
    record_method(runner, 3, method);
    let brf = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS) | BRF_COURT_OPEN;
    faction_bridge::write_raw_u8(runner, GLOBAL_DISP_BRIEFINGS, brf);
    match method {
        METHOD_LIGHT => shift_alignment(runner, owner, ALIGN_LIGHT, 6),
        METHOD_DARK => shift_alignment(runner, owner, ALIGN_DARK, 6),
        METHOD_PURPLE => crate::disturbances::award_undivided_alignment(runner, 2),
        _ => {}
    }
    award_xp(runner, owner, xp);
    award_credits(runner, owner, credits);
    let _ = sync_cycle_surface_milestone(runner);
    sync_journal_progress(runner);
}

// Concrete forensic Rule 9 reputation notices for Wave 5 WIS/INT deductions (Entry #138 clean).
const NOTICE_W5_ECW: &str = "Flagged Ithorian Evac-Plan Fear on Telos";
const NOTICE_W5_ECI: &str = "Audited Telos Surface-Orbit Power Coupling";
const NOTICE_W5_KOW: &str = "Audited Czerka's 90-Day Salvage Quotas";
const NOTICE_W5_KOI: &str = "Exposed Czerka's Bombardment-Salvage Accounting";
const NOTICE_W5_Q3C: &str = "Correlated Telos Sublevel Restoration Logs";
const NOTICE_W5_LWW: &str = "Exposed Pre-Siege Hoarding in Telos Court";
const NOTICE_W5_LWI: &str = "Entered Frontier Monopoly-Failure Precedent";

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // --- Conditionals ---
        S_Q1_OPEN => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1) == DISPUTE_UNRESOLVED,
        ))),
        S_Q1_DONE => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1) != DISPUTE_UNRESOLVED,
        ))),
        S_Q2_OPEN => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2) == DISPUTE_UNRESOLVED,
        ))),
        S_Q2_DONE => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2) != DISPUTE_UNRESOLVED,
        ))),
        S_Q3_OPEN => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3) == DISPUTE_UNRESOLVED,
        ))),
        S_Q3_DONE => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3) != DISPUTE_UNRESOLVED,
        ))),
        S_Q1_COMP_OK => Some(Some(i32::from(
            speaker_effective_skill(runner, SKILL_COMPUTER_USE) >= 8
                || speaker_effective_int(runner) >= 14
                || speaker_effective_wis(runner) >= 14,
        ))),
        S_Q2_AUD_OK => Some(Some(i32::from(
            speaker_effective_skill(runner, SKILL_AWARENESS) >= 8
                || speaker_effective_skill(runner, SKILL_PERSUADE) >= 8
                || speaker_effective_int(runner) >= 14
                || speaker_effective_wis(runner) >= 14,
        ))),
        S_Q3_SEC_OK => Some(Some(i32::from(
            speaker_effective_skill(runner, SKILL_COMPUTER_USE) >= 10
                || speaker_effective_int(runner) >= 15
                || speaker_effective_wis(runner) >= 15,
        ))),
        S_COURT_WAIT => {
            let st = surface_dispute_status(runner);
            Some(Some(i32::from(st.resolved_count < 3 && st.court_ruling == COURT_PENDING)))
        }
        S_COURT_READY => {
            let st = surface_dispute_status(runner);
            Some(Some(i32::from(st.resolved_count >= 3 && st.court_ruling == COURT_PENDING)))
        }
        S_COURT_DONE => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING) != COURT_PENDING,
        ))),
        S_REC_ALL_ITH => Some(Some(i32::from(
            surface_dispute_status(runner).pattern == SurfaceRecordPattern::AllIthorian,
        ))),
        S_REC_ALL_CZK => Some(Some(i32::from(
            surface_dispute_status(runner).pattern == SurfaceRecordPattern::AllCzerka,
        ))),
        S_REC_SPLIT => Some(Some(i32::from(
            surface_dispute_status(runner).pattern == SurfaceRecordPattern::SplitContradictory,
        ))),
        S_REC_BAL => Some(Some(i32::from(
            surface_dispute_status(runner).pattern == SurfaceRecordPattern::AllBalanced,
        ))),
        S_THIRD_WAY_OK => Some(Some(i32::from(speaker_passes_court_third_way(runner)))),
        S_THIRD_WAY_NO => Some(Some(i32::from(!speaker_passes_court_third_way(runner)))),
        S_CRT_IS_ITH => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING) == COURT_RULING_ITHORIANS,
        ))),
        S_CRT_IS_CZK => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING) == COURT_RULING_CZERKA,
        ))),
        S_CRT_IS_3W => Some(Some(i32::from(
            faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING)
                == COURT_RULING_THIRD_WAY_COMPROMISE,
        ))),
        S_BRF_BOTH => {
            let b = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS);
            Some(Some(i32::from((b & (BRF_ITHORIAN | BRF_CZERKA)) == (BRF_ITHORIAN | BRF_CZERKA))))
        }

        // --- Actions ---
        S_ACT_BRF_ITH => {
            ensure_globals(runner);
            let b = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS) | BRF_ITHORIAN;
            faction_bridge::write_raw_u8(runner, GLOBAL_DISP_BRIEFINGS, b);
            sync_journal_progress(runner);
            Some(None)
        }
        S_ACT_BRF_CZK => {
            ensure_globals(runner);
            let b = faction_bridge::read_raw_u8(runner, GLOBAL_DISP_BRIEFINGS) | BRF_CZERKA;
            faction_bridge::write_raw_u8(runner, GLOBAL_DISP_BRIEFINGS, b);
            sync_journal_progress(runner);
            Some(None)
        }

        // Q1 Actions
        S_ACT_Q1_ITH_LS => {
            resolve_q1(runner, owner, DISPUTE_ITHORIAN, METHOD_LIGHT, 0, 300);
            Some(None)
        }
        S_ACT_Q1_ITH_DS => {
            resolve_q1(runner, owner, DISPUTE_ITHORIAN, METHOD_DARK, 150, 300);
            Some(None)
        }
        S_ACT_Q1_ITH_PR => {
            resolve_q1(runner, owner, DISPUTE_ITHORIAN, METHOD_PURPLE, 0, 300);
            Some(None)
        }
        S_ACT_Q1_CZK_DS => {
            resolve_q1(runner, owner, DISPUTE_CZERKA, METHOD_DARK, 400, 300);
            Some(None)
        }
        S_ACT_Q1_CZK_PR => {
            resolve_q1(runner, owner, DISPUTE_CZERKA, METHOD_PURPLE, 250, 300);
            Some(None)
        }
        S_ACT_Q1_BAL => {
            resolve_q1(runner, owner, DISPUTE_BALANCED_COMPROMISE, METHOD_PURPLE, 0, 350);
            Some(None)
        }

        // Q2 Actions
        S_ACT_Q2_ITH_LS => {
            resolve_q2(runner, owner, DISPUTE_ITHORIAN, METHOD_LIGHT, 0, 300);
            Some(None)
        }
        S_ACT_Q2_ITH_DS => {
            resolve_q2(runner, owner, DISPUTE_ITHORIAN, METHOD_DARK, 0, 300);
            Some(None)
        }
        S_ACT_Q2_ITH_PR => {
            resolve_q2(runner, owner, DISPUTE_ITHORIAN, METHOD_PURPLE, 0, 300);
            Some(None)
        }
        S_ACT_Q2_CZK_DS => {
            resolve_q2(runner, owner, DISPUTE_CZERKA, METHOD_DARK, 450, 300);
            Some(None)
        }
        S_ACT_Q2_CZK_PR => {
            resolve_q2(runner, owner, DISPUTE_CZERKA, METHOD_PURPLE, 250, 300);
            Some(None)
        }
        S_ACT_Q2_BAL => {
            resolve_q2(runner, owner, DISPUTE_BALANCED_COMPROMISE, METHOD_PURPLE, 0, 350);
            Some(None)
        }

        // Q3 Actions
        S_ACT_Q3_ITH_LS => {
            resolve_q3(runner, owner, DISPUTE_ITHORIAN, METHOD_LIGHT, 0, 350);
            Some(None)
        }
        S_ACT_Q3_ITH_DS => {
            resolve_q3(runner, owner, DISPUTE_ITHORIAN, METHOD_DARK, 300, 350);
            Some(None)
        }
        S_ACT_Q3_ITH_PR => {
            resolve_q3(runner, owner, DISPUTE_ITHORIAN, METHOD_PURPLE, 0, 350);
            Some(None)
        }
        S_ACT_Q3_CZK_DS => {
            resolve_q3(runner, owner, DISPUTE_CZERKA, METHOD_DARK, 550, 350);
            Some(None)
        }
        S_ACT_Q3_CZK_PR => {
            resolve_q3(runner, owner, DISPUTE_CZERKA, METHOD_PURPLE, 300, 350);
            Some(None)
        }
        S_ACT_Q3_BAL => {
            resolve_q3(runner, owner, DISPUTE_BALANCED_COMPROMISE, METHOD_PURPLE, 0, 400);
            Some(None)
        }

        // Land Court Mediation Actions
        S_ACT_CRT_ITH_LS => {
            resolve_court(runner, owner, COURT_RULING_ITHORIANS, METHOD_LIGHT, 0, 750);
            Some(None)
        }
        S_ACT_CRT_ITH_DS => {
            resolve_court(runner, owner, COURT_RULING_ITHORIANS, METHOD_DARK, 0, 750);
            Some(None)
        }
        S_ACT_CRT_ITH_PR => {
            resolve_court(runner, owner, COURT_RULING_ITHORIANS, METHOD_PURPLE, 0, 750);
            Some(None)
        }
        S_ACT_CRT_CZK_DS => {
            resolve_court(runner, owner, COURT_RULING_CZERKA, METHOD_DARK, 800, 750);
            Some(None)
        }
        S_ACT_CRT_CZK_PR => {
            resolve_court(runner, owner, COURT_RULING_CZERKA, METHOD_PURPLE, 400, 750);
            Some(None)
        }
        S_ACT_CRT_3WAY => {
            resolve_court(
                runner,
                owner,
                COURT_RULING_THIRD_WAY_COMPROMISE,
                METHOD_PURPLE,
                0,
                1000,
            );
            Some(None)
        }
        "pr_fac_sync" => faction_bridge::run_custom_dialogue_script(runner, name, owner),

        // --- Wave 5 Paired WIS/INT Ecological & Legal Cycle Conditionals ---
        S_W5_ECO_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_TEL_ECO_CYCLE) == 0 && speaker_effective_wis(runner) >= 14,
        ))),
        S_W5_ECO_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_TEL_ECO_CYCLE) == 0 && speaker_effective_int(runner) >= 14,
        ))),
        S_W5_Q3_CYC => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_TEL_ECO_CYCLE) == 0
                && (speaker_effective_wis(runner) >= 14 || speaker_effective_int(runner) >= 14),
        ))),
        S_W5_LAW_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_TEL_LAW_CYCLE) == 0 && speaker_effective_wis(runner) >= 15,
        ))),
        S_W5_LAW_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_TEL_LAW_CYCLE) == 0 && speaker_effective_int(runner) >= 15,
        ))),

        // --- Wave 5 Escape-Safe Ecological & Legal Deduction Commit Actions ---
        S_A_W5_ECW => {
            if speaker_effective_wis(runner) >= 14 && set_w5_bit(runner, W5_BIT_TEL_ECO_CYCLE) {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Ithorians,
                    3,
                    NOTICE_W5_ECW,
                );
                award_xp(runner, owner, 250);
            }
            Some(None)
        }
        S_A_W5_ECI => {
            if speaker_effective_int(runner) >= 14 && set_w5_bit(runner, W5_BIT_TEL_ECO_CYCLE) {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Ithorians,
                    3,
                    NOTICE_W5_ECI,
                );
                award_xp(runner, owner, 250);
            }
            Some(None)
        }
        S_A_W5_KOW => {
            if speaker_effective_wis(runner) >= 14 && set_w5_bit(runner, W5_BIT_TEL_ECO_CYCLE) {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Czerka,
                    3,
                    NOTICE_W5_KOW,
                );
                award_xp(runner, owner, 250);
            }
            Some(None)
        }
        S_A_W5_KOI => {
            if speaker_effective_int(runner) >= 14 && set_w5_bit(runner, W5_BIT_TEL_ECO_CYCLE) {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Czerka,
                    3,
                    NOTICE_W5_KOI,
                );
                award_xp(runner, owner, 250);
            }
            Some(None)
        }
        S_A_W5_Q3C => {
            if (speaker_effective_wis(runner) >= 14 || speaker_effective_int(runner) >= 14)
                && set_w5_bit(runner, W5_BIT_TEL_ECO_CYCLE)
            {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Republic,
                    3,
                    NOTICE_W5_Q3C,
                );
                award_xp(runner, owner, 250);
            }
            Some(None)
        }
        S_A_W5_LWW => {
            if speaker_effective_wis(runner) >= 15 && set_w5_bit(runner, W5_BIT_TEL_LAW_CYCLE) {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Republic,
                    4,
                    NOTICE_W5_LWW,
                );
                award_xp(runner, owner, 300);
            }
            Some(None)
        }
        S_A_W5_LWI => {
            if speaker_effective_int(runner) >= 15 && set_w5_bit(runner, W5_BIT_TEL_LAW_CYCLE) {
                faction_bridge::adjust_rep_with_notice(
                    runner,
                    faction_bridge::FactionId::Republic,
                    4,
                    NOTICE_W5_LWI,
                );
                award_xp(runner, owner, 300);
            }
            Some(None)
        }
        _ => None,
    }
}

// ====================================================================================================
// Entity Spawners & Idempotent Module Hook
// ====================================================================================================

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_neutral_npc(
    runner: &mut Runner,
    tag: &[u8],
    name: &str,
    appearance: u16,
    pos: [f32; 3],
    yaw: f32,
    dlg: &str,
    talk_script: &str,
) -> bool {
    if find_creature_by_tag(runner, tag).is_some() {
        return false;
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.plot = 1;
    c.object.max_hp = 200;
    c.object.current_hp = 200;
    c.current_hit_points_read = 200;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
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
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.appearance.appearance_type = appearance;
    c.stats.appearance_type = appearance;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg);
    c.multiplier_set = 0;
    for slot in &mut c.scripts {
        slot.clear();
    }
    // Creature script slot 7 = ScriptDialogue
    c.scripts[7] = talk_script.as_bytes().to_vec();

    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    true
}

#[allow(clippy::too_many_arguments)]
fn spawn_console(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    name: &str,
    appearance: u32,
    pos: [f32; 3],
    yaw: f32,
    dlg: &str,
    use_script: &str,
) -> bool {
    if find_placeable_by_tag(runner, tag).is_some() {
        return false;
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
    p.object
        .set_orientation([-yaw.sin(), yaw.cos(), 0.0].map(f32::to_bits));
    p.bearing = yaw.to_bits();
    let angle =
        (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = resref16(dlg);
    for slot in &mut p.scripts {
        slot.clear();
    }
    // Placeable script slot 12 = OnUsed
    p.scripts[12] = use_script.as_bytes().to_vec();
    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file = |n: &str, ty: tsl_formats::ResType| resman.read(n, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    true
}

/// Ensures Telos Surface Dispute & Land-Dispute Court Mediation dialogues, entities, and
/// simulation-side faction reconciliation are active across `231tel`, `233tel`, `232tel`, and `201tel`.
///
/// 100% idempotent on fresh module loads and saved games; returns count of newly spawned entities.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    let _ = faction_bridge::poll_and_sync(runner);
    ensure_globals(runner);
    let _ = sync_cycle_surface_milestone(runner);
    sync_journal_progress(runner);

    let module = active_module_lower(runner);
    if !matches!(module.as_str(), "231tel" | "233tel" | "232tel" | "201tel") {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0usize;
    match module.as_str() {
        "231tel" => {
            if spawn_neutral_npc(
                runner,
                TAG_ITH_LIAISON,
                "Hydro-Surveyor Maelo (Ithorian)",
                APP_ITHORIAN,
                POS_231_ITH_LIAISON,
                YAW_231_ITH_LIAISON,
                DLG_ITH_LIAISON,
                S_OBJ_ITH_TALK,
            ) {
                added += 1;
            }
            if spawn_neutral_npc(
                runner,
                TAG_CZK_LIAISON,
                "Factor Drev Korin (Czerka)",
                APP_CZERKA_FACTOR,
                POS_231_CZK_LIAISON,
                YAW_231_CZK_LIAISON,
                DLG_CZK_LIAISON,
                S_OBJ_CZK_TALK,
            ) {
                added += 1;
            }
            if spawn_console(
                runner,
                TAG_Q1_CONSOLE,
                "plc_comppnl",
                "Shield Pylon Aquifer Manifold",
                PLC_APP_COMP_PANEL,
                POS_231_Q1_CONSOLE,
                YAW_231_Q1_CONSOLE,
                DLG_Q1_MANIFOLD,
                S_OBJ_Q1_USE,
            ) {
                added += 1;
            }
            if spawn_console(
                runner,
                TAG_COURT_RELAY,
                "plc_commpanel",
                "Citadel Arbitration Relay",
                PLC_APP_COMM_PANEL,
                POS_231_COURT_RELAY,
                YAW_231_COURT_RELAY,
                DLG_LAND_COURT,
                S_OBJ_COURT_USE,
            ) {
                added += 1;
            }
        }
        "233tel" => {
            if spawn_console(
                runner,
                TAG_Q2_CONSOLE,
                "plc_commpanel",
                "Eco-Zone Boundary Transponders",
                PLC_APP_COMM_PANEL,
                POS_233_Q2_CONSOLE,
                YAW_233_Q2_CONSOLE,
                DLG_Q2_BEACON,
                S_OBJ_Q2_USE,
            ) {
                added += 1;
            }
        }
        "232tel" => {
            if spawn_console(
                runner,
                TAG_Q3_CONSOLE,
                "plc_comppnl_b",
                "Sublevel Reclamation Charter",
                PLC_APP_COMP_DARK,
                POS_232_Q3_CONSOLE,
                YAW_232_Q3_CONSOLE,
                DLG_Q3_CHARTER,
                S_OBJ_Q3_USE,
            ) {
                added += 1;
            }
        }
        "201tel" => {
            if spawn_neutral_npc(
                runner,
                TAG_COURT_ARBITER,
                "Magistrate Vaelen Rusk",
                APP_MAGISTRATE,
                POS_201_COURT_ARBITER,
                YAW_201_COURT_ARBITER,
                DLG_LAND_COURT,
                S_OBJ_COURT_USE,
            ) {
                added += 1;
            }
        }
        _ => {}
    }
    added
}

// ====================================================================================================
// Unit Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faction_bridge::{
        FactionId, GLOBAL_REP_APPLIED_B, LEDGER_B_COURT_MEDIATION, LEDGER_B_SURFACE_Q1,
        LEDGER_B_SURFACE_Q2, LEDGER_B_SURFACE_Q3, get_rep, read_raw_u8, set_rep,
    };
    use crate::script::Runner;
    use crate::server::{Server, SimArea};

    fn make_exile_runner(
        module: &str,
        int_score: u8,
        comp: i8,
        awr: i8,
        pers: i8,
        start_align: u16,
    ) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module.to_string();
        server.module.entry_area = module.to_string();
        let area_id = server.ids.allocate(false);
        server.area = Some(SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        ));
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = start_align;
        pc.stats.base_alignment = start_align;
        pc.stats.abilities = [12, 12, int_score, 12, 12, 12];
        pc.stats.rules.skill_ranks = vec![comp, 0, 0, awr, pers, 0, 0, 0];
        server.register_creature(pc, None);
        server.party.creatures = vec![pc_id.0];
        server.party.controlled = Some(pc_id.0);
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".into(),
            credits: 500,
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
            npcs: Vec::new(),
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
        Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap())
    }

    #[test]
    fn all_dialogues_and_journal_entries_are_strictly_pure_ascii_and_link_valid() {
        let dlgs = [
            (DLG_ITH_LIAISON, build_ithorian_liaison_dlg()),
            (DLG_CZK_LIAISON, build_czerka_liaison_dlg()),
            (DLG_Q1_MANIFOLD, build_q1_manifold_dlg()),
            (DLG_Q2_BEACON, build_q2_beacon_dlg()),
            (DLG_Q3_CHARTER, build_q3_charter_dlg()),
            (DLG_LAND_COURT, build_land_court_dlg()),
        ];
        for (name, dlg) in dlgs {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name} invalid");
            for (i, s) in dlg.starting.iter().enumerate() {
                assert!(
                    (s.index as usize) < dlg.entries.len(),
                    "{name} starting[{i}] OOB"
                );
            }
            let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("pack")
                .join("override");
            for (i, e) in dlg.entries.iter().enumerate() {
                let expected_vo: Option<&str> = match (name, i) {
                    ("pr_tp_ithlia", 6) => Some("pr_w5_tsp01"),
                    ("pr_tp_ithlia", 7) => Some("pr_w5_tsp02"),
                    ("pr_tp_czklia", 6) => Some("pr_w5_tsp03"),
                    ("pr_tp_czklia", 7) => Some("pr_w5_tsp04"),
                    ("pr_tp_q3con", 3) => Some("pr_w5_tsp05"),
                    ("pr_tp_court", 15) => Some("pr_w5_tsp06"),
                    ("pr_tp_court", 16) => Some("pr_w5_tsp07"),
                    _ => None,
                };
                if let Some(vo) = expected_vo {
                    assert_eq!(tsl_dialogue::model::res_text(&e.sound), vo, "{name} E{i} expected bespoke VO {vo}");
                    assert_eq!(e.no_vo, 0, "{name} E{i} no_vo must be 0");
                    assert_eq!(e.sound_exists, 1, "{name} E{i} sound_exists must be 1");
                    assert_eq!(e.wait_flags, 2, "{name} E{i} wait_flags must be 2");
                    let wav = std::fs::read(override_dir.join(format!("{vo}.wav")))
                        .unwrap_or_else(|err| panic!("{name} E{i}: missing {vo}.wav: {err}"));
                    assert!(wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE");
                    assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "{vo}: PCM");
                    assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "{vo}: mono");
                    assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 48_000, "{vo}: 48 kHz");
                    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "{vo}: 16-bit");
                    let lip_bytes = std::fs::read(override_dir.join(format!("{vo}.lip")))
                        .unwrap_or_else(|err| panic!("{name} E{i}: missing {vo}.lip: {err}"));
                    let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                        .unwrap_or_else(|err| panic!("{name} E{i}: bad {vo}.lip: {err}"));
                    assert!(lip.length > 0.5 && lip.keys.len() >= 4 && lip.curve(0.0).is_some());
                } else {
                    assert_eq!(e.sound, [0; 16], "{name} E{i} violates Rule 10 (non-empty sound)");
                    assert_eq!(e.sound_exists, 0, "{name} E{i} violates Rule 10 (sound_exists != 0)");
                }
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} non-ASCII: {txt}");
                for l in &e.links {
                    assert!(
                        (l.index as usize) < dlg.replies.len(),
                        "{name} E{i} reply link {} OOB",
                        l.index
                    );
                }
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                assert_eq!(r.sound, [0; 16], "{name} R{i} violates Rule 10 (non-empty sound)");
                assert_eq!(r.sound_exists, 0, "{name} R{i} violates Rule 10 (sound_exists != 0)");
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{i} non-ASCII: {txt}");
                for l in &r.links {
                    assert!(
                        (l.index as usize) < dlg.entries.len(),
                        "{name} R{i} entry link {} OOB",
                        l.index
                    );
                }
            }
        }
        for (plot, st) in [
            (JRL_TELOS_DISPUTES, 10),
            (JRL_TELOS_DISPUTES, 25),
            (JRL_TELOS_DISPUTES, 40),
            (JRL_TELOS_COURT, 10),
            (JRL_TELOS_COURT, 30),
        ] {
            let (title, body, _, _) = custom_journal_entry(plot, st).expect("journal entry");
            assert!(title.is_ascii() && body.is_ascii());
        }
    }

    #[test]
    fn dual_briefings_and_brutal_dark_side_pro_ithorian_path_keep_exile_dark_side() {
        // Dark Side Exile leaving Peragus/Citadel (good_evil = 25) backs Ithorians via brutal DS choices!
        let mut r = make_exile_runner("231tel", 12, 4, 4, 4, 25);
        set_rep(&mut r, FactionId::Ithorians, 15);
        set_rep(&mut r, FactionId::Czerka, -10);

        // Both briefings can be taken cleanly in any order!
        run_custom_dialogue_script(&mut r, S_ACT_BRF_ITH, 0);
        run_custom_dialogue_script(&mut r, S_ACT_BRF_CZK, 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_BRF_BOTH, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_COURT_WAIT, 0), Some(Some(1)));

        // Resolve all 3 quests for Ithorians using Brutal Dark Side options!
        run_custom_dialogue_script(&mut r, S_ACT_Q1_ITH_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q2_ITH_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q3_ITH_DS, 0);

        let st = surface_dispute_status(&r);
        assert_eq!(st.resolved_count, 3);
        assert_eq!(st.pattern, SurfaceRecordPattern::AllIthorian);
        assert_eq!(run_custom_dialogue_script(&mut r, S_COURT_READY, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_REC_ALL_ITH, 0), Some(Some(1)));

        // Deliver brutal Dark Side Ithorian Court Ruling!
        run_custom_dialogue_script(&mut r, S_ACT_CRT_ITH_DS, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_COURT_RULING), COURT_RULING_ITHORIANS);
        assert_eq!(get_rep(&r, FactionId::Ithorians), 60); // +15 + 8 + 8 + 9 + 20
        assert_eq!(get_rep(&r, FactionId::Czerka), -59); // -10 - 6 - 6 - 7 - 30
        assert_eq!(read_method(&r, 0), METHOD_DARK);
        assert_eq!(read_method(&r, 3), METHOD_DARK);

        let pc = crate::disturbances::exile_pc(&r).unwrap();
        let final_align = r.creature_of(pc).unwrap().data.stats.good_evil;
        assert!(
            final_align < 25,
            "Brutal DS pro-Ithorian Exile must exit DEEPER Dark Side, got good_evil={final_align}"
        );

        // Verify exact PR_REP_APPLIED_B ledger bits are all set (zero double-award with 7b4daae5!).
        let lb = read_raw_u8(&r, GLOBAL_REP_APPLIED_B);
        let mask = LEDGER_B_SURFACE_Q1
            | LEDGER_B_SURFACE_Q2
            | LEDGER_B_SURFACE_Q3
            | LEDGER_B_COURT_MEDIATION;
        assert_eq!(lb & mask, mask);
    }

    #[test]
    fn split_record_detection_czerka_ruling_and_heavy_ithorian_penalty() {
        let mut r = make_exile_runner("231tel", 12, 4, 4, 4, 50);
        // Play both sides: Q1 Ithorian (Purple), Q2 Czerka (Dark), Q3 Czerka (Purple).
        run_custom_dialogue_script(&mut r, S_ACT_Q1_ITH_PR, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q2_CZK_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q3_CZK_PR, 0);

        assert_eq!(
            surface_dispute_status(&r).pattern,
            SurfaceRecordPattern::SplitContradictory
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_REC_SPLIT, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_THIRD_WAY_OK, 0), Some(Some(0)));

        // Rule for Czerka (Purple Realpolitik) -> +20 Czerka, -30 Ithorians + +2 Undivided!
        let und_before = faction_bridge::read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS);
        run_custom_dialogue_script(&mut r, S_ACT_CRT_CZK_PR, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_COURT_RULING), COURT_RULING_CZERKA);
        // Ithorians: +8 - 6 - 7 - 30 = -35 (Hostile!)
        // Czerka:    -6 + 8 + 9 + 20 = +31 (Trusted!)
        assert_eq!(get_rep(&r, FactionId::Ithorians), -35);
        assert_eq!(get_rep(&r, FactionId::Czerka), 31);
        let und_after = faction_bridge::read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS);
        assert_eq!(und_after, und_before + 2);
    }

    #[test]
    fn razor_edge_third_way_court_receivership_requires_int_16_and_persuade_14() {
        // 1. INT 15 + Persuade 14 fails; INT 16 + Persuade 13 fails; INT 16 + Persuade 14 passes!
        let mut r_low_int = make_exile_runner("201tel", 15, 10, 10, 14, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_low_int, S_THIRD_WAY_OK, 0), Some(Some(0)));

        let mut r_low_pers = make_exile_runner("201tel", 16, 10, 10, 13, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_low_pers, S_THIRD_WAY_OK, 0), Some(Some(0)));

        // 2. INT 14 + equipped +2 INT implant + Persuade 14 passes!
        let mut r = make_exile_runner("201tel", 14, 10, 10, 14, 50);
        let pc_id = crate::disturbances::exile_pc(&r).unwrap();
        let mut implant = tsl_world::Item::new(r.server.ids.allocate(false));
        implant.properties[0].push(tsl_world::properties::ItemProperty {
            kind: ITEM_PROP_ABILITY_BONUS,
            subtype: NW_ABILITY_INT_SUBTYPE,
            cost_table: 1,
            cost_value: 2,
            param1: 0xff,
            param1_value: 0,
            chance: 100,
            uses_per_day: 0xff,
            useable: 1,
            upgrade_type: 0xff,
            prop_upgrade: 0xff,
        });
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.equipment.push((0x200, implant));
        }
        assert_eq!(speaker_effective_int(&r), 16);
        assert_eq!(run_custom_dialogue_script(&mut r, S_THIRD_WAY_OK, 0), Some(Some(1)));

        // Complete all 3 balanced audits, then invoke Third-Way Court Receivership!
        run_custom_dialogue_script(&mut r, S_ACT_Q1_BAL, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q2_BAL, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q3_BAL, 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_REC_BAL, 0), Some(Some(1)));

        let align_before = r.creature_of(pc_id).unwrap().data.stats.good_evil;
        run_custom_dialogue_script(&mut r, S_ACT_CRT_3WAY, 0);
        assert_eq!(
            read_raw_u8(&r, GLOBAL_TEL_COURT_RULING),
            COURT_RULING_THIRD_WAY_COMPROMISE
        );
        // Zero Light/Dark drift, +5 total Undivided (1+1+1+2), exact 7b4daae5 rep math!
        assert_eq!(r.creature_of(pc_id).unwrap().data.stats.good_evil, align_before);
        assert_eq!(
            faction_bridge::read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS),
            5
        );
        assert_eq!(get_rep(&r, FactionId::Ithorians), 4 + 3 - 10); // -3
        assert_eq!(get_rep(&r, FactionId::Czerka), 4 + 3 - 10); // -3
        assert_eq!(get_rep(&r, FactionId::Republic), 4 + 4 + 6 + 10); // +24
        assert_eq!(get_rep(&r, FactionId::Tsf), 5 + 5); // +10
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 4 + 10); // +14 banked!
    }

    #[test]
    fn every_dialogue_script_reference_is_dispatched_and_premature_court_is_blocked() {
        use tsl_dialogue::model::res_text;

        // 1. Verify EVERY active/script reference across all 6 surface-politics DLGs is dispatched!
        let dlgs = [
            build_ithorian_liaison_dlg(),
            build_czerka_liaison_dlg(),
            build_q1_manifold_dlg(),
            build_q2_beacon_dlg(),
            build_q3_charter_dlg(),
            build_land_court_dlg(),
        ];
        for dlg in &dlgs {
            let mut script_names = Vec::new();
            for s in &dlg.starting {
                let n = res_text(&s.active);
                if !n.is_empty() {
                    script_names.push(n);
                }
            }
            for node in dlg.entries.iter().chain(dlg.replies.iter()) {
                let n = res_text(&node.script);
                if !n.is_empty() {
                    script_names.push(n);
                }
                for l in &node.links {
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        script_names.push(a);
                    }
                }
            }
            for name in script_names {
                assert!(name.len() <= 16, "script {name} > 16 bytes");
                let mut probe = make_exile_runner("231tel", 16, 10, 10, 14, 50);
                assert!(
                    run_custom_dialogue_script(&mut probe, &name, 0).is_some(),
                    "dialogue script '{name}' was NOT dispatched by run_custom_dialogue_script!"
                );
            }
        }

        // 2. Out-of-order All-Czerka path (Q3 -> Q1 -> Q2), premature court guard, and idempotency!
        let mut r = make_exile_runner("232tel", 12, 4, 4, 4, 50);
        run_custom_dialogue_script(&mut r, S_ACT_Q3_CZK_DS, 0);
        assert_eq!(surface_dispute_status(&r).resolved_count, 1);

        // Premature court ruling before all 3 resolve MUST be rejected cleanly!
        run_custom_dialogue_script(&mut r, S_ACT_CRT_CZK_DS, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_COURT_RULING), COURT_PENDING);

        run_custom_dialogue_script(&mut r, S_ACT_Q1_CZK_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q2_CZK_DS, 0);
        assert_eq!(surface_dispute_status(&r).pattern, SurfaceRecordPattern::AllCzerka);
        assert_eq!(run_custom_dialogue_script(&mut r, S_REC_ALL_CZK, 0), Some(Some(1)));

        // Resolve court for Czerka, then verify repeated calls do NOT double-award rep or credits!
        run_custom_dialogue_script(&mut r, S_ACT_CRT_CZK_DS, 0);
        let czk_rep = get_rep(&r, FactionId::Czerka);
        let ith_rep = get_rep(&r, FactionId::Ithorians);
        let credits_once = r.server.party.table.as_ref().unwrap().credits;
        assert_eq!(czk_rep, 9 + 8 + 8 + 20); // +45 (Trusted!)
        assert_eq!(ith_rep, -7 - 6 - 6 - 30); // -49 (Hostile!)

        run_custom_dialogue_script(&mut r, S_ACT_Q1_CZK_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q2_CZK_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q3_CZK_DS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_CRT_CZK_DS, 0);
        assert_eq!(get_rep(&r, FactionId::Czerka), czk_rep);
        assert_eq!(get_rep(&r, FactionId::Ithorians), ith_rep);
        assert_eq!(r.server.party.table.as_ref().unwrap().credits, credits_once);

        // 3. Verify phase_a::custom_journal_entry forwards both custom plots cleanly!
        assert!(crate::phase_a::custom_journal_entry(JRL_TELOS_DISPUTES, 40).is_some_and(|(_, _, done, _)| done));
        assert!(crate::phase_a::custom_journal_entry(JRL_TELOS_COURT, 30).is_some_and(|(_, _, done, _)| done));

        // 4. Verify all 6 custom object scripts dispatch & start live dialogues cleanly
        //    under BOTH creature `Event::Dialogue` (`gui_state = 1`, `action_conversation = true`)
        //    AND placeable `OnUsed` (`gui_state = 0`)!
        let mut r_dlg = make_exile_runner("231tel", 12, 4, 4, 4, 50);
        assert_eq!(ensure_module_hooks(&mut r_dlg), 4);
        let maelo_id = find_creature_by_tag(&r_dlg, TAG_ITH_LIAISON).expect("Maelo spawned");

        // Simulate `AIActionDialogObject` raising gui_state=1 & action_conversation=true on creature talk.
        r_dlg.server.dialogue.gui_state = 1;
        r_dlg.server.dialogue.action_conversation = true;
        assert!(run_custom_object_script(&mut r_dlg, S_OBJ_ITH_TALK, maelo_id));
        assert!(
            crate::dialogue::running(&r_dlg).is_some(),
            "creature ScriptDialogue MUST start live conversation even when gui_state=1 & action_conversation=true"
        );

        // Test placeable OnUsed (`gui_state = 0`) on a fresh runner.
        let mut r_plc = make_exile_runner("231tel", 12, 4, 4, 4, 50);
        assert_eq!(ensure_module_hooks(&mut r_plc), 4);
        let q1_id = find_placeable_by_tag(&r_plc, TAG_Q1_CONSOLE).expect("Q1 console spawned");
        assert!(run_custom_object_script(&mut r_plc, S_OBJ_Q1_USE, q1_id));
        assert!(
            crate::dialogue::running(&r_plc).is_some(),
            "placeable OnUsed MUST start live conversation cleanly"
        );

        // 5. Verify award_credits fallback credits the Exile PC (NOT the NPC/console owner) when party.table is None!
        r_dlg.server.party.table = None;
        let pc_id = crate::disturbances::exile_pc(&r_dlg).unwrap();
        let pc_gold_before = r_dlg.creature_of(pc_id).unwrap().data.gold;
        let npc_gold_before = r_dlg.creature_of(maelo_id).unwrap().data.gold;
        award_credits(&mut r_dlg, maelo_id, 250);
        assert_eq!(r_dlg.creature_of(pc_id).unwrap().data.gold, pc_gold_before + 250);
        assert_eq!(r_dlg.creature_of(maelo_id).unwrap().data.gold, npc_gold_before);

        // 6. Verify ZERO raw engine module IDs leak into player-facing dialogue or journal prose!
        for dlg in &dlgs {
            for node in dlg.entries.iter().chain(dlg.replies.iter()) {
                let txt = String::from_utf8_lossy(&node.text.as_ref().unwrap().strings[0].1).to_ascii_lowercase();
                for raw_mod in ["201tel", "231tel", "232tel", "233tel"] {
                    assert!(!txt.contains(raw_mod), "raw module id {raw_mod} leaked into dialogue: {txt}");
                }
            }
        }
        for (plot, st) in [
            (JRL_TELOS_DISPUTES, 10),
            (JRL_TELOS_DISPUTES, 25),
            (JRL_TELOS_DISPUTES, 40),
            (JRL_TELOS_COURT, 10),
            (JRL_TELOS_COURT, 30),
        ] {
            let (_, body, _, _) = custom_journal_entry(plot, st).unwrap();
            let low = body.to_ascii_lowercase();
            for raw_mod in ["201tel", "231tel", "232tel", "233tel"] {
                assert!(!low.contains(raw_mod), "raw module id {raw_mod} leaked into journal {plot}/{st}");
            }
        }
    }

    #[test]
    fn wave5_paired_wis_int_telos_cycles_and_cycle_mask_b_bit0_gating() {
        // 1. Low WIS (13) & Low INT (13) MUST fail ecological & legal Cycle checks and balanced WIS gates!
        let mut r_low = make_exile_runner("231tel", 13, 0, 0, 0, 50);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r_low)
            && let Some(Thing::Creature(c)) = r_low
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 13;
        }
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_Q1_COMP_OK, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_Q2_AUD_OK, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_Q3_SEC_OK, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_ECO_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_ECO_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_LAW_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_LAW_INT, 0), Some(Some(0)));
        // Direct invocation of commit scripts without meeting stats MUST be a strict no-op!
        run_custom_dialogue_script(&mut r_low, S_A_W5_ECW, 0);
        run_custom_dialogue_script(&mut r_low, S_A_W5_LWW, 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_W5_WISINT_M), 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_CYCLE_MASK_B), 0);

        // 2. Escape-safety: opening Maelo or Magistrate Rusk without clicking a commit reply
        //    MUST leave PR_W5_WISINT_M and PR_CYCLE_MASK_B untouched!
        let mut r_esc = make_exile_runner("201tel", 16, 4, 4, 14, 50);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r_esc)
            && let Some(Thing::Creature(c)) = r_esc
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 16;
        }
        assert_eq!(ensure_module_hooks(&mut r_esc), 1);
        let rusk_id = find_creature_by_tag(&r_esc, TAG_COURT_ARBITER).expect("Magistrate Rusk");
        assert!(run_custom_object_script(&mut r_esc, S_OBJ_COURT_USE, rusk_id));
        assert!(crate::dialogue::running(&r_esc).is_some());
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_W5_WISINT_M), 0);
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_CYCLE_MASK_B), 0);

        // 3. High-WIS Consular (WIS 15, INT 10, skills 0) unlocks balanced Q1/Q2/Q3 audits + WIS ecological/legal Cycles!
        let mut r = make_exile_runner("231tel", 10, 0, 0, 0, 50);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r)
            && let Some(Thing::Creature(c)) = r
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 15;
        }
        assert_eq!(run_custom_dialogue_script(&mut r, S_Q1_COMP_OK, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_Q2_AUD_OK, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_Q3_SEC_OK, 0), Some(Some(1)));

        // Preserve midgame bits 0..5 in PR_W5_WISINT_M and existing bit 1 in PR_CYCLE_MASK_B,
        // and verify ensure_globals consumes 0 vanilla KIND_NUMBER slots (Image::extended only)!
        let vanilla_nums_before = globals::count(&r.server.globals, globals::KIND_NUMBER);
        ensure_globals(&mut r);
        assert_eq!(
            globals::count(&r.server.globals, globals::KIND_NUMBER),
            vanilla_nums_before,
            "PR_* globals must consume 0 vanilla KIND_NUMBER slots"
        );
        faction_bridge::write_raw_u8(&mut r, GLOBAL_W5_WISINT_M, 0x3F);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_CYCLE_MASK_B, 0x02);

        // Commit Ecological Cycle (WIS 14 on Maelo) -> sets bit 6 cleanly, idempotent!
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_ECO_WIS, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_A_W5_ECW, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_W5_WISINT_M), 0x3F | W5_BIT_TEL_ECO_CYCLE);
        assert_eq!(get_rep(&r, FactionId::Ithorians), 3);
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_ECO_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_Q3_CYC, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_A_W5_KOW, 0);
        assert_eq!(get_rep(&r, FactionId::Czerka), 0);

        // Commit Legal Cycle (WIS 15 in Court) -> sets bit 7 cleanly, idempotent, 0 Undivided center-pull!
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_LAW_WIS, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_A_W5_LWW, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_W5_WISINT_M), 0xFF);
        assert_eq!(get_rep(&r, FactionId::Republic), 4);
        assert_eq!(read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_LAW_WIS, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_A_W5_LWW, 0);
        assert_eq!(get_rep(&r, FactionId::Republic), 4);

        // 4. PR_CYCLE_MASK_B bit 0 MUST stay 0 while Q1..Q3 resolve and Court is still pending!
        run_custom_dialogue_script(&mut r, S_ACT_Q1_ITH_LS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q2_ITH_LS, 0);
        run_custom_dialogue_script(&mut r, S_ACT_Q3_ITH_LS, 0);
        assert!(!sync_cycle_surface_milestone(&mut r));
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_B), 0x02);

        // The exact instant Land Court concludes, PR_CYCLE_MASK_B bit 0 commits cleanly (preserving bit 1)!
        run_custom_dialogue_script(&mut r, S_ACT_CRT_ITH_LS, 0);
        assert_eq!(
            read_raw_u8(&r, GLOBAL_CYCLE_MASK_B),
            0x02 | CYCLE_B_TELOS_POLITICS_DONE
        );
        assert!(!sync_cycle_surface_milestone(&mut r));

        // 5. Retroactive pre-Wave-5 save upgrade: existing save with Q1..Q3 + Court complete
        //    receives PR_CYCLE_MASK_B |= 0x01 cleanly on ensure_module_hooks!
        let mut r_retro = make_exile_runner("201tel", 12, 4, 4, 4, 50);
        ensure_globals(&mut r_retro);
        faction_bridge::write_raw_u8(&mut r_retro, GLOBAL_TEL_DISPUTE_Q1, DISPUTE_CZERKA);
        faction_bridge::write_raw_u8(&mut r_retro, GLOBAL_TEL_DISPUTE_Q2, DISPUTE_CZERKA);
        faction_bridge::write_raw_u8(&mut r_retro, GLOBAL_TEL_DISPUTE_Q3, DISPUTE_CZERKA);
        faction_bridge::write_raw_u8(&mut r_retro, GLOBAL_TEL_COURT_RULING, COURT_RULING_CZERKA);
        assert_eq!(read_raw_u8(&r_retro, GLOBAL_CYCLE_MASK_B), 0);
        let _ = ensure_module_hooks(&mut r_retro);
        assert_eq!(
            read_raw_u8(&r_retro, GLOBAL_CYCLE_MASK_B),
            CYCLE_B_TELOS_POLITICS_DONE
        );

        // 6. Both PR_CYCLE_MASK_B and PR_W5_WISINT_M MUST reside in Image::extended!
        assert!(
            globals::find(&r.server.globals, GLOBAL_CYCLE_MASK_B.as_bytes()).unwrap()
                >= globals::EXTENDED_SLOT_BASE
        );
        assert!(
            globals::find(&r.server.globals, GLOBAL_W5_WISINT_M.as_bytes()).unwrap()
                >= globals::EXTENDED_SLOT_BASE
        );
    }

    #[test]
    fn rule12_non_frozen_prose_pure_core_and_rule10_frozen_vo_parity() {
        // 1. Entry #107 pure-core helpers behave deterministically with zero Runner/KOTOR coupling.
        assert_eq!(
            classify_surface_record_pattern(DISPUTE_ITHORIAN, DISPUTE_UNRESOLVED, DISPUTE_ITHORIAN),
            (2, SurfaceRecordPattern::Incomplete)
        );
        assert_eq!(
            classify_surface_record_pattern(DISPUTE_ITHORIAN, DISPUTE_ITHORIAN, DISPUTE_ITHORIAN),
            (3, SurfaceRecordPattern::AllIthorian)
        );
        assert_eq!(
            classify_surface_record_pattern(DISPUTE_CZERKA, DISPUTE_CZERKA, DISPUTE_CZERKA),
            (3, SurfaceRecordPattern::AllCzerka)
        );
        assert_eq!(
            classify_surface_record_pattern(
                DISPUTE_BALANCED_COMPROMISE,
                DISPUTE_BALANCED_COMPROMISE,
                DISPUTE_BALANCED_COMPROMISE
            ),
            (3, SurfaceRecordPattern::AllBalanced)
        );
        assert_eq!(
            classify_surface_record_pattern(
                DISPUTE_ITHORIAN,
                DISPUTE_CZERKA,
                DISPUTE_BALANCED_COMPROMISE
            ),
            (3, SurfaceRecordPattern::SplitContradictory)
        );
        assert!(!passes_third_way_thresholds(15, 14));
        assert!(!passes_third_way_thresholds(16, 13));
        assert!(passes_third_way_thresholds(16, 14));

        // 2. Entry #138 Hardened Rule 12 banned-slop mechanical lint across ALL non-frozen entries,
        //    ALL player replies, ALL custom journal entries, and ALL Wave 5 Rule 9 notices.
        const BANNED_SUBSTRINGS: [&str; 21] = [
            "echo",
            "wound",
            "fractur",
            "hollow",
            "unbroken",
            "pendulum",
            "cadence",
            "haunt",
            "ghost",
            "repeating cycle",
            "cycle of",
            "imperial cycle",
            "wound cycle",
            "salvage cycle",
            "surface-orbit cycle",
            "colonial cycle",
            "liturgy",
            "shadow hands",
            "jaw tight",
            "jaw lock",
            "eyes narrow",
        ];
        let dlgs = [
            (DLG_ITH_LIAISON, build_ithorian_liaison_dlg()),
            (DLG_CZK_LIAISON, build_czerka_liaison_dlg()),
            (DLG_Q1_MANIFOLD, build_q1_manifold_dlg()),
            (DLG_Q2_BEACON, build_q2_beacon_dlg()),
            (DLG_Q3_CHARTER, build_q3_charter_dlg()),
            (DLG_LAND_COURT, build_land_court_dlg()),
        ];

        // 3. Rule 10 frozen-VO byte-for-byte parity check against wave5_laneb_vo_manifest.json.
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tools")
            .join("assets")
            .join("wave5_laneb_vo_manifest.json");
        let manifest = std::fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest_path.display()));
        let mut frozen_checked = 0usize;

        for (name, dlg) in &dlgs {
            for (i, e) in dlg.entries.iter().enumerate() {
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                let vo = tsl_dialogue::model::res_text(&e.sound);
                if !vo.is_empty() {
                    let needle = format!(
                        "\"text\": \"{}\"",
                        txt.replace('"', "\\\"").replace('\n', "\\n")
                    );
                    assert!(
                        manifest.contains(&format!("\"proposed_vo_resref\": \"{vo}\""))
                            && manifest.contains(&needle),
                        "Rule 10 violation: frozen VO {name} E{i} ({vo}) drifted from wave5_laneb_vo_manifest.json!"
                    );
                    frozen_checked += 1;
                    continue;
                }
                let low = txt.to_ascii_lowercase();
                for ban in BANNED_SUBSTRINGS {
                    assert!(
                        !low.contains(ban),
                        "Rule 12 violation in non-frozen {name} E{i}: banned '{ban}' in: {txt}"
                    );
                }
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                let low = txt.to_ascii_lowercase();
                for ban in BANNED_SUBSTRINGS {
                    assert!(
                        !low.contains(ban),
                        "Rule 12 violation in {name} R{i}: banned '{ban}' in: {txt}"
                    );
                }
            }
        }
        assert_eq!(frozen_checked, 7, "expected all 7 frozen pr_w5_tsp01..07 lines verified");

        for notice in [
            NOTICE_W5_ECW,
            NOTICE_W5_ECI,
            NOTICE_W5_KOW,
            NOTICE_W5_KOI,
            NOTICE_W5_Q3C,
            NOTICE_W5_LWW,
            NOTICE_W5_LWI,
        ] {
            assert!(notice.is_ascii(), "Rule 5 non-ASCII notice: {notice}");
            let low = notice.to_ascii_lowercase();
            for ban in BANNED_SUBSTRINGS {
                assert!(
                    !low.contains(ban),
                    "Rule 12 violation in Rule 9 notice '{notice}': banned '{ban}'"
                );
            }
        }
        for (plot, st) in [
            (JRL_TELOS_DISPUTES, 10),
            (JRL_TELOS_DISPUTES, 25),
            (JRL_TELOS_DISPUTES, 40),
            (JRL_TELOS_COURT, 10),
            (JRL_TELOS_COURT, 30),
        ] {
            let (title, body, _, _) = custom_journal_entry(plot, st).unwrap();
            let low = format!("{title} {body}").to_ascii_lowercase();
            for ban in BANNED_SUBSTRINGS {
                assert!(
                    !low.contains(ban),
                    "Rule 12 violation in journal {plot}/{st}: banned '{ban}'"
                );
            }
        }
    }

    #[test]
    fn real_walkmesh_grounding_across_231tel_233tel_232tel_and_201tel() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");

        let cases: &[(&str, usize, &[(&[u8], bool)])] = &[
            (
                "231tel",
                4,
                &[
                    (TAG_ITH_LIAISON, true),
                    (TAG_CZK_LIAISON, true),
                    (TAG_Q1_CONSOLE, false),
                    (TAG_COURT_RELAY, false),
                ],
            ),
            ("233tel", 1, &[(TAG_Q2_CONSOLE, false)]),
            ("232tel", 1, &[(TAG_Q3_CONSOLE, false)]),
            ("201tel", 1, &[(TAG_COURT_ARBITER, true)]),
        ];

        for &(module, expected_spawned, entities) in cases {
            let server = Server::load_module(&game, module).expect(module);
            let mut r = Runner::new(server, defs.clone());
            assert_eq!(ensure_module_hooks(&mut r), expected_spawned, "{module} first spawn");
            assert_eq!(ensure_module_hooks(&mut r), 0, "{module} idempotent re-entry");

            let area = r.server.area.as_ref().expect("area");
            for &(tag, is_creature) in entities {
                let oid = if is_creature {
                    find_creature_by_tag(&r, tag).expect("spawned creature")
                } else {
                    find_placeable_by_tag(&r, tag).expect("spawned placeable")
                };
                let pos = area.get(ObjectId(oid)).unwrap().object().position();
                let pt = [pos[0], pos[1], pos[2] + 0.35];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "{module} {} at {pos:?} must be walkable",
                    String::from_utf8_lossy(tag)
                );
                let (wz, _) = area
                    .walkmesh
                    .compute_height(pt, true, None)
                    .expect("compute_height");
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "{module} {} z={} vs wok_z={wz}",
                    String::from_utf8_lossy(tag),
                    pos[2]
                );
            }
        }
    }
}
