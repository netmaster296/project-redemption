//! Project Redemption -- The Cycles & Clangorous Rapture of Echoes Engine + Postgame Sith
//! Emperor Socratic Confrontation (`cycles_echoes.rs`).
//!
//! Conveys the Jedi Exile's parallel narrative spine (alongside The Nameless One and The Courier,
//! reframed 100% inside lore-pure 3951 BBY Star Wars): the will of the Force, conflict, echoes,
//! and historical **Cycles** whose shocks travel past the Outer Rim into Unknown Space, where the
//! True Sith Empire has focused centuries of intent into a **clangorous rapture of echoes**.
//!
//! ## Architecture & Engine Invariants
//! 1. **5 Locked Persistent Globals (`<= 21` ASCII bytes, ALL `PR_*` inside `Image::extended`):**
//!    - `PR_CYCLE_MASK_A` (15 B): 8 Cycle/Echo discoveries across Prologue -> Midgame.
//!    - `PR_CYCLE_MASK_B` (15 B): 6 endgame/optional content verification gates (bits `0..=5`).
//!    - `PR_CYCLE_TIER` (13 B): `0..=4` philosophical synthesis tier.
//!    - `PR_EMP_UNLOCK` (13 B): `0/1` Postgame Sith Emperor Threshold unlock (strict anti-cheese).
//!    - `PR_EMP_OUTCOME` (14 B): `0=Pending, 1=RefutedTheCycle, 2=DefiedTheSilence,
//!      3=ClaimedTheEcho, 4=MarkedForTheUnknown`.
//! 2. **Live In-Memory Interactive Hooks (Zero Retail Disk Edits, Rule 10 Compliant):**
//!    - **Meditative Archive Console (`pr_cyc_arch`, `003ebo`, and post-Traya `904mal` / `907mal`):**
//!      Synthesizes discovered Cycle echoes across escalating **Wisdom (`WIS 14/16/17/18`)** and
//!      **Intelligence (`INT 14/16/17/18`)** checks, answering *"What breaks an echo that the
//!      Force itself repeats?"* and gating `PR_EMP_UNLOCK = 1` strictly behind full
//!      optional-content mastery + Force Sight + `WIS 18` + `INT 18` synthesis.
//!    - **Post-Traya `a_end_game` Hook (`904mal` / `907mal`):** Runs after `phase_c` (zero
//!      conflict with `phase_c`'s `PR_DISTURB_ALL` Void-Throne climax). When the Exile has
//!      satisfied all Cycles prerequisites without `PR_DISTURB_ALL`, intercepts `a_end_game`,
//!      credits `CYCLE_B_MALACHOR_CORE`, spawns `pr_cyc_arch` or `pr_emp_gate` grounded on Trayus
//!      Core, clears fade, and launches/defers cleanly via `pending_emperor_dlg`.
//!    - **Threshold of the Unknown Regions (`pr_emp_gate`, `904mal` / `907mal` / `003ebo`):**
//!      Spawns strictly when `PR_EMP_UNLOCK == 1`, launching the Planescape: Torment-caliber
//!      Socratic confrontation with the Sith Emperor (`pr_emp_meet`) with layered WIS & INT
//!      probes, dynamic `101PER_Revan_End` reactivity, 4 Escape-safe idempotent postgame
//!      resolutions, and clean Return-to-Ebon-Hawk (`003ebo`) / Ending-Credits (`EndGame(0)`) exits.
//!    - **Rule 10 VO Compliance:** All 10 live spoken Emperor nodes in `pr_emp_meet` bind bespoke
//!      Orpheus-3B 48 kHz WAV + binary `LIP V1.0` assets (`pack/override/pr_emp_vo_*.{wav,lip}`);
//!      all narrator revisits (`E9..=E12`) and `pr_cyc_arch` console nodes stay strictly silent
//!      (`sound = ""`, `no_vo = 1`, `sound_exists = 0`, zero mismatched retail VO).

use std::f32::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::{
    ALIGN_DARK, ALIGN_LIGHT, GLOBAL_DISTURB_106PER, GLOBAL_DISTURB_ALL, GLOBAL_DISTURB_MALACHOR,
    STATE_COMBAT_DEFEATED, award_undivided_alignment, exile_pc,
};
use crate::faction_bridge::{
    GLOBAL_RESONANCE_A, GLOBAL_TEL_COURT_RULING, GLOBAL_TEL_DISPUTE_Q1, GLOBAL_TEL_DISPUTE_Q2,
    GLOBAL_TEL_DISPUTE_Q3,
};
use crate::midgame_factions::{GLOBAL_MID_FAC_A, GLOBAL_MID_FAC_B};
use crate::phase_a::active_module_lower;
use crate::phase_c::{
    DIST_RESOLVED_COMBAT, GLOBAL_DISTURB_301NAR, GLOBAL_DISTURB_401DXN, GLOBAL_DISTURB_605DAN,
    GLOBAL_DISTURB_701KOR, GLOBAL_KREIA_DEFEATED, is_revan_dark_side,
};
use crate::polar_vision::{GLOBAL_DISTURB_261TEL, STATE_RESOLVED as POLAR_SILENCE_RESOLVED};
use crate::resonance_cascades::{
    GLOBAL_GOTO_DIR_MASK, GLOBAL_RES_EXEC_A, GLOBAL_TEL_GOLEM_FSIGHT, has_active_force_sight,
};
use crate::script::Runner;
use crate::server::Server;
use crate::telos_palindrome::{
    GLOBAL_TEL_PALINDROME, PAL_BIT_ATRIS_REDEEMED, PAL_BIT_ATRIS_SLAIN, PAL_BIT_ATRIS_UNDIV,
    PAL_BIT_MALACHOR_MIRROR, PAL_BIT_RAVAGER_OPS, PAL_BIT_SIEGE_MARSHALED, PAL_BIT_VISAS_ACK,
};
use crate::torment_philosophy::{
    BeliefCreed, ChiasmicVoNote, GLOBAL_ALIGN_CHOICE_M, GLOBAL_PHIL_EPIPH, GLOBAL_PHIL_EPIPH2,
    GLOBAL_PHIL_TIER, evaluate_forged_belief, exile_effective_intelligence,
    exile_effective_wisdom, is_opposing_force,
};

// =================================================================================================
// 1. Locked Persistent Globals (Strictly <= 21 ASCII Bytes, ALL `PR_*` -> `Image::extended`)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Bitmask (`u8`) of 8 Cycle/Echo discoveries across Prologue -> Midgame:
/// - `bit 0 (0x01)`: Peragus/Harbinger Wound Echo (`106per` / `154har`)
/// - `bit 1 (0x02)`: Telos Awakened Golem Cycle of Conflict (`232tel`)
/// - `bit 2 (0x04)`: Polar Academy Atris Archive -- Repeating Crusades (`262tel`)
/// - `bit 3 (0x08)`: Nar Shaddaa Refugee Sector -- Echo of Mass Suffering (`301..305nar`)
/// - `bit 4 (0x10)`: Dxun/Onderon -- Mandalorian War Cycle (`401..411dxn` / `501..506ond`)
/// - `bit 5 (0x20)`: Dantooine Enclave & Mikal's Historical Thesis (`605..650dan`)
/// - `bit 6 (0x40)`: Korriban Secret Tomb -- Revan's Necessary Shadow (`701..711kor`)
/// - `bit 7 (0x80)`: G0-T0/Resonance Macro-Echo Synthesis (`003ebo` / Rim)
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";

/// Bitmask (`u8`) of 6 endgame/optional content verification gates (bits `0..=5`):
/// - `bit 0 (0x01)`: Telos Surface Politics (Q1..Q3) + Land Court resolved
/// - `bit 1 (0x02)`: All Torment High-INT Philosophy tiers reached (`PR_PHIL_TIER >= 3`)
/// - `bit 2 (0x04)`: Dual Companions Brianna + Mikal recruited & Mikal insights complete
/// - `bit 3 (0x08)`: Telos Palindrome & Ravager Siege convergence complete
/// - `bit 4 (0x10)`: Malachor V Trayus Core Echo reasoned through
/// - `bit 5 (0x20)`: Sith Empire Clangorous Rapture perceived via Force Sight + WIS 18 + INT 18
pub const GLOBAL_CYCLE_MASK_B: &str = "PR_CYCLE_MASK_B";

/// Cycle synthesis mastery tier (`0..=4`):
/// - `0`: Unawakened
/// - `1`: Echoes Perceived
/// - `2`: Patterns of Conflict
/// - `3`: The Repeating Cycle
/// - `4`: The Clangorous Rapture Beyond
pub const GLOBAL_CYCLE_TIER: &str = "PR_CYCLE_TIER";

/// Postgame Sith Emperor Threshold unlock latch (`0` = Locked, `1` = Unlocked).
pub const GLOBAL_EMP_UNLOCK: &str = "PR_EMP_UNLOCK";

/// Committed Postgame Sith Emperor dialectical outcome (`0..=4`):
/// - `0`: Pending
/// - `1`: RefutedTheCycle (Undivided / Purple)
/// - `2`: DefiedTheSilence (Light Side)
/// - `3`: ClaimedTheEcho (Dark Side)
/// - `4`: MarkedForTheUnknown (High WIS 18 + INT 18 Dialectical Stalemate)
pub const GLOBAL_EMP_OUTCOME: &str = "PR_EMP_OUTCOME";

// Read-only external locked global names (owned by sibling modules; never mutated here).
const EXT_TEL_GOLEM_STATE: &str = "PR_TEL_GOLEM_STATE";
const EXT_HAND_JOINED: &str = "PR_HAND_JOINED";
const EXT_MIKAL_JOINED: &str = "PR_MIKAL_JOINED";
const EXT_MIKAL_TEACH: &str = "PR_MIKAL_TEACH";

// Retail `PARTYTABLE.res` companion indices for Brianna (Handmaiden) & Mikal (Disciple).
const NPC_HANDMAIDEN: usize = 4;
const NPC_DISCIPLE: usize = 11;

// `PR_CYCLE_MASK_A` bit constants.
pub const CYCLE_A_PERAGUS_WOUND: u8 = 1 << 0;
pub const CYCLE_A_TELOS_GOLEM: u8 = 1 << 1;
pub const CYCLE_A_ATRIS_ARCHIVE: u8 = 1 << 2;
pub const CYCLE_A_NAR_REFUGEES: u8 = 1 << 3;
pub const CYCLE_A_DXUN_ONDERON: u8 = 1 << 4;
pub const CYCLE_A_DANTOOINE_MIKAL: u8 = 1 << 5;
pub const CYCLE_A_KORRIBAN_REVAN: u8 = 1 << 6;
pub const CYCLE_A_GOTO_RESONANCE: u8 = 1 << 7;

// `PR_CYCLE_MASK_B` bit constants.
pub const CYCLE_B_TELOS_POLITICS: u8 = 1 << 0;
pub const CYCLE_B_TORMENT_PHIL: u8 = 1 << 1;
pub const CYCLE_B_DUAL_COMPANIONS: u8 = 1 << 2;
pub const CYCLE_B_PALINDROME_SIEGE: u8 = 1 << 3;
pub const CYCLE_B_MALACHOR_CORE: u8 = 1 << 4;
pub const CYCLE_B_RAPTURE_SIGHT: u8 = 1 << 5;
pub const CYCLE_B_PREREQ_MASK: u8 = 0x1F;
pub const CYCLE_B_COMPLETE_MASK: u8 = 0x3F;

// `PR_CYCLE_TIER` constants.
pub const TIER_UNAWAKENED: u8 = 0;
pub const TIER_ECHOES_PERCEIVED: u8 = 1;
pub const TIER_PATTERNS_CONFLICT: u8 = 2;
pub const TIER_REPEATING_CYCLE: u8 = 3;
pub const TIER_CLANGOROUS_RAPTURE: u8 = 4;

// `PR_EMP_OUTCOME` constants.
pub const EMP_OUTCOME_PENDING: u8 = 0;
pub const EMP_OUTCOME_REFUTED_CYCLE: u8 = 1;
pub const EMP_OUTCOME_DEFIED_SILENCE: u8 = 2;
pub const EMP_OUTCOME_CLAIMED_ECHO: u8 = 3;
pub const EMP_OUTCOME_MARKED_UNKNOWN: u8 = 4;

// Minimum clue counts & WIS/INT check thresholds.
pub const MIN_CLUES_TIER_1: u32 = 2;
pub const MIN_CLUES_TIER_2: u32 = 4;
pub const MIN_CLUES_TIER_3: u32 = 6;
pub const MIN_CLUES_TIER_4: u32 = 6;

pub const REQ_TIER1_STAT: u8 = 14;
pub const REQ_TIER2_STAT: u8 = 16;
pub const REQ_TIER3_STAT: u8 = 17;
pub const REQ_TIER4_STAT: u8 = 18;
pub const REQ_EMP_PROBE_STAT: u8 = 16;
pub const REQ_EMP_STALEMATE_STAT: u8 = 18;

// =================================================================================================
// 2. Tags, Dialogues, Journals & Scripts (Strictly <= 16 Lowercase ASCII Bytes)
// =================================================================================================

pub const TAG_CYCLES_ARCHIVE: &[u8] = b"pr_cyc_arch";
pub const TAG_EMP_THRESHOLD: &[u8] = b"pr_emp_gate";

pub const DLG_CYCLES_ARCHIVE: &str = "pr_cyc_arch";
pub const DLG_EMP_MEET: &str = "pr_emp_meet";

pub const JRL_CYCLES_ECHOES: &str = "pr_cyc_jrl";
pub const JRL_EMP_EPILOGUE: &str = "pr_emp_jrl";

// Object `OnUsed` scripts.
pub const S_OBJ_ARCH_USE: &str = "pr_cyc_use";
pub const S_OBJ_GATE_USE: &str = "pr_emp_guse";

// Meditative Archive (`pr_cyc_arch`) conditionals & actions.
const S_C_T1_WIS: &str = "pr_cy_c_t1w";
const S_C_T1_INT: &str = "pr_cy_c_t1i";
const S_C_T1_LOCK: &str = "pr_cy_c_t1l";
const S_C_T2_RDY: &str = "pr_cy_c_t2";
const S_C_T2_LOCK: &str = "pr_cy_c_t2l";
const S_C_T3_RDY: &str = "pr_cy_c_t3";
const S_C_T3_LOCK: &str = "pr_cy_c_t3l";
const S_C_T4_RDY: &str = "pr_cy_c_t4";
const S_C_T4_LOCK: &str = "pr_cy_c_t4l";
const S_C_EMP_OPEN: &str = "pr_cy_c_eop";

const S_A_SYNC: &str = "pr_cy_a_sync";
const S_A_T1_WIS: &str = "pr_cy_a_t1w";
const S_A_T1_INT: &str = "pr_cy_a_t1i";
const S_A_T2: &str = "pr_cy_a_t2";
const S_A_T3: &str = "pr_cy_a_t3";
const S_A_T4_RAPT: &str = "pr_cy_a_t4";
const S_A_OPEN_EMP: &str = "pr_cy_a_emp";

// Postgame Sith Emperor (`pr_emp_meet`) conditionals & actions.
const S_C_EM_REV_DS: &str = "pr_em_c_rvd";
const S_C_EM_WIS16: &str = "pr_em_c_w16";
const S_C_EM_INT16: &str = "pr_em_c_i16";
const S_C_EM_WI18: &str = "pr_em_c_wi18";
const S_C_EM_OPPOSE: &str = "pr_em_c_opp";
const S_C_EM_O1: &str = "pr_em_c_o1";
const S_C_EM_O2: &str = "pr_em_c_o2";
const S_C_EM_O3: &str = "pr_em_c_o3";
const S_C_EM_O4: &str = "pr_em_c_o4";
const S_C_EM_PEND: &str = "pr_em_c_pnd";
const S_C_EM_ON_MAL: &str = "pr_em_c_mal";

const S_A_EM_O1: &str = "pr_em_a_o1";
const S_A_EM_OPP: &str = "pr_em_a_opp";
const S_A_EM_O2: &str = "pr_em_a_o2";
const S_A_EM_O3: &str = "pr_em_a_o3";
const S_A_EM_O4: &str = "pr_em_a_o4";
const S_A_EM_TO_EBO: &str = "pr_em_a_ebo";
const S_A_EM_ENDGAME: &str = "pr_em_a_end";

pub const ALL_CYCLES_GLOBALS: [&str; 5] = [
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_CYCLE_MASK_B,
    GLOBAL_CYCLE_TIER,
    GLOBAL_EMP_UNLOCK,
    GLOBAL_EMP_OUTCOME,
];

pub const ALL_CYCLES_RESREFS: [&str; 43] = [
    "pr_cyc_arch",
    "pr_emp_gate",
    DLG_CYCLES_ARCHIVE,
    DLG_EMP_MEET,
    JRL_CYCLES_ECHOES,
    JRL_EMP_EPILOGUE,
    S_OBJ_ARCH_USE,
    S_OBJ_GATE_USE,
    S_C_T1_WIS,
    S_C_T1_INT,
    S_C_T1_LOCK,
    S_C_T2_RDY,
    S_C_T2_LOCK,
    S_C_T3_RDY,
    S_C_T3_LOCK,
    S_C_T4_RDY,
    S_C_T4_LOCK,
    S_C_EMP_OPEN,
    S_A_SYNC,
    S_A_T1_WIS,
    S_A_T1_INT,
    S_A_T2,
    S_A_T3,
    S_A_T4_RAPT,
    S_A_OPEN_EMP,
    S_C_EM_REV_DS,
    S_C_EM_WIS16,
    S_C_EM_INT16,
    S_C_EM_WI18,
    S_C_EM_OPPOSE,
    S_C_EM_O1,
    S_C_EM_O2,
    S_C_EM_O3,
    S_C_EM_O4,
    S_C_EM_PEND,
    S_C_EM_ON_MAL,
    S_A_EM_O1,
    S_A_EM_OPP,
    S_A_EM_O2,
    S_A_EM_O3,
    S_A_EM_O4,
    S_A_EM_TO_EBO,
    S_A_EM_ENDGAME,
];

// Compile-time invariants: all globals <= 21 ASCII bytes & `PR_*` prefixed; all ResRefs <= 16 lowercase ASCII.
const _: () = {
    let mut i = 0;
    while i < ALL_CYCLES_GLOBALS.len() {
        let b = ALL_CYCLES_GLOBALS[i].as_bytes();
        assert!(b.len() >= 4 && b.len() <= MAX_GLOBAL_KEY_BYTES);
        assert!(b[0] == b'P' && b[1] == b'R' && b[2] == b'_');
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        i += 1;
    }
    let mut r = 0;
    while r < ALL_CYCLES_RESREFS.len() {
        let b = ALL_CYCLES_RESREFS[r].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
        let mut k = 0;
        while k < b.len() {
            let c = b[k];
            let ok = (c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_';
            assert!(ok);
            k += 1;
        }
        r += 1;
    }
};

// =================================================================================================
// 3. Verified Grounded Coordinates (`003ebo`, `904mal`, `907mal`)
// =================================================================================================

/// `003ebo` Ebon Hawk Galaxy Map / Meditative Archive Console (`room 10`, `face 9`, `Z = 1.8000`),
/// right beside the retail Galaxy Map (`[50.67, 74.32]`, `2.86 m` clear), `28.08 m` clear of
/// `pr_goto_net` (`[44.80, 46.20]`), and `> 45 m` clear of companion cabin anchors.
pub const POS_003EBO_ARCHIVE: [f32; 3] = [53.20, 73.00, 1.8000];
pub const BEARING_003EBO_ARCHIVE: f32 = -FRAC_PI_2;

/// `003ebo` Unknown Space Epilogue Threshold Beacon (`room 10`, `face 5`, `Z = 1.8000`; spawns
/// ONLY when `PR_EMP_UNLOCK == 1`), `5.68 m` clear of `POS_003EBO_ARCHIVE`, `6.32 m` clear of
/// `galaxymap`, and `22.53 m` clear of `pr_goto_net`.
pub const POS_003EBO_EMP_GATE: [f32; 3] = [50.50, 68.00, 1.8000];
pub const BEARING_003EBO_EMP_GATE: f32 = 0.0;

/// `904mal` / `907mal` Trayus Core Threshold of the Unknown Regions Beacon (`room 0`, `face 253`,
/// `Z = 1.9477`; spawns ONLY when `PR_EMP_UNLOCK == 1`), `>= 5.0 m` clear of retail `kreia`,
/// `8.60 m` clear of `phase_c` `pr_emp_throne` (`[0.0, 5.0]`), and `6.15 m` clear of `pr_emp_boss`.
pub const POS_904MAL_EMP_GATE: [f32; 3] = [-4.20, -2.50, 1.9477];
pub const BEARING_904MAL_EMP_GATE: f32 = FRAC_PI_2;

/// `904mal` / `907mal` Trayus Core Meditative Archive Console (`room 0`, `face 233`,
/// `Z = 1.9477`; spawns ONLY post-Traya when `can_unlock_emperor_threshold(runner)` is true so a
/// player who did NOT run `phase_c`'s `PR_DISTURB_ALL` can still synthesize Tier 4 on Malachor V),
/// `8.40 m` clear of `POS_904MAL_EMP_GATE`, `>= 5.0 m` clear of retail `kreia`, `8.60 m` clear of
/// `phase_c` `pr_emp_throne`, and `6.15 m` clear of `pr_emp_boss`.
pub const POS_904MAL_ARCHIVE: [f32; 3] = [4.20, -2.50, 1.9477];
pub const BEARING_904MAL_ARCHIVE: f32 = -FRAC_PI_2;

/// Verified retail `placeables.2da` dark computer console (`PLC_CompPnl_b` = `347`) and standard
/// panel (`PLC_CompPnl` = `23`).
const PLC_APP_COMP_DARK: u32 = 347;
const PLC_APP_COMP_LIGHT: u32 = 23;
const FACTION_STANDARD_NEUTRAL: u32 = 5;

// =================================================================================================
// 4. Domain Types & Synthesis Labels
// =================================================================================================

/// The 8 Cycle & Echo discovery clues tracked in `PR_CYCLE_MASK_A`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CycleClueSpec {
    pub bit: u8,
    pub theater: &'static str,
    pub title: &'static str,
    pub echo_note: &'static str,
}

pub const CYCLE_CLUES: [CycleClueSpec; 8] = [
    CycleClueSpec {
        bit: CYCLE_A_PERAGUS_WOUND,
        theater: "Peragus / Harbinger",
        title: "The Wound Echo",
        echo_note: "Dead stations and broken droids still carry the weight of Malachor.",
    },
    CycleClueSpec {
        bit: CYCLE_A_TELOS_GOLEM,
        theater: "Telos Military Sublevel",
        title: "The Golem's Law of Conflict",
        echo_note: "Even a damaged war-machine saw that conflict repeats until something breaks it.",
    },
    CycleClueSpec {
        bit: CYCLE_A_ATRIS_ARCHIVE,
        theater: "Telos Polar Academy",
        title: "Repeating Crusades",
        echo_note: "Atris sealed herself in ice and invited the exact Sith voices she swore to bury.",
    },
    CycleClueSpec {
        bit: CYCLE_A_NAR_REFUGEES,
        theater: "Nar Shaddaa Refugee Sector",
        title: "Mass Suffering",
        echo_note: "War's castoffs gather in one pit, feeding the next conflict before the last one cools.",
    },
    CycleClueSpec {
        bit: CYCLE_A_DXUN_ONDERON,
        theater: "Dxun / Onderon",
        title: "The Mandalorian War Cycle",
        echo_note: "From Freedon Nadd to Mandalore and Vaklu, every crusade builds the enemy that breaks it.",
    },
    CycleClueSpec {
        bit: CYCLE_A_DANTOOINE_MIKAL,
        theater: "Dantooine Enclave",
        title: "Mikal's Historical Thesis",
        echo_note: "Jedi splits and Republic fiscal collapse strike in paired waves.",
    },
    CycleClueSpec {
        bit: CYCLE_A_KORRIBAN_REVAN,
        theater: "Korriban Secret Tomb",
        title: "Revan's Necessary Shadow",
        echo_note: "Revan turned to conquest to harden the galaxy against an older threat past the Rim.",
    },
    CycleClueSpec {
        bit: CYCLE_A_GOTO_RESONANCE,
        theater: "Outer Rim / Ebon Hawk",
        title: "Macro-Echo Convergence",
        echo_note: "Every Rim crisis bends toward one unseen point beyond charted space.",
    },
];

/// Committed Postgame Sith Emperor confrontation outcome (`PR_EMP_OUTCOME`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmperorOutcome {
    Pending,
    RefutedTheCycle,
    DefiedTheSilence,
    ClaimedTheEcho,
    MarkedForTheUnknown,
}

impl EmperorOutcome {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            EMP_OUTCOME_REFUTED_CYCLE => Self::RefutedTheCycle,
            EMP_OUTCOME_DEFIED_SILENCE => Self::DefiedTheSilence,
            EMP_OUTCOME_CLAIMED_ECHO => Self::ClaimedTheEcho,
            EMP_OUTCOME_MARKED_UNKNOWN => Self::MarkedForTheUnknown,
            _ => Self::Pending,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Pending => "Unresolved Threshold",
            Self::RefutedTheCycle => "Breaker of the Repeating Echo",
            Self::DefiedTheSilence => "Torchbearer Beyond the Rim",
            Self::ClaimedTheEcho => "Sovereign of the Living Wound",
            Self::MarkedForTheUnknown => "The Unbound Variable",
        }
    }
}

/// Human-readable synthesis tier label for `PR_CYCLE_TIER`.
pub const fn cycle_tier_label(tier: u8) -> &'static str {
    match tier {
        TIER_UNAWAKENED => "Unawakened",
        TIER_ECHOES_PERCEIVED => "Echoes Perceived",
        TIER_PATTERNS_CONFLICT => "Patterns of Conflict",
        TIER_REPEATING_CYCLE => "The Repeating Cycle",
        _ => "The Clangorous Rapture Beyond",
    }
}

/// Read-only snapshot of the Exile's Cycles & Postgame Sith Emperor state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CyclesSnapshot {
    pub mask_a: u8,
    pub mask_b: u8,
    pub tier: u8,
    pub emp_unlocked: bool,
    pub outcome: EmperorOutcome,
    pub clue_count: u8,
    pub gate_count: u8,
    pub has_force_sight: bool,
    pub eff_wis: u8,
    pub eff_int: u8,
}

// =================================================================================================
// 5. Global Storage & Campaign Sync Helpers (Zero Vanilla Slot Consumption!)
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

/// Registers all 5 locked `PR_*` Cycles globals in `Image::extended` (`KIND_NUMBER`).
pub fn ensure_globals(runner: &mut Runner) {
    for key in ALL_CYCLES_GLOBALS {
        ensure_number_global(runner, key);
    }
}

pub fn get_global(server: &Server, name: &str) -> u8 {
    globals::get_value_number(&server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

fn read_global_any(server: &Server, name: &str) -> u8 {
    let n = globals::get_value_number(&server.globals, name.as_bytes()).1;
    if n != 0 {
        return n;
    }
    u8::from(globals::get_value_boolean(&server.globals, name.as_bytes()).1 != 0)
}

/// Returns `true` when BOTH Handmaiden (Brianna) AND Disciple (Mikal) are recruited AND Mikal's
/// historical/tactical teaching arc (`PR_MIKAL_TEACH >= 1`) has been completed.
pub fn is_dual_companions_complete(runner: &Runner) -> bool {
    let hand_table = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.npcs.get(NPC_HANDMAIDEN).is_some_and(|a| a.available))
        || runner.server.party.npcs.contains(&(NPC_HANDMAIDEN as i32));
    let mikal_table = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.npcs.get(NPC_DISCIPLE).is_some_and(|a| a.available))
        || runner.server.party.npcs.contains(&(NPC_DISCIPLE as i32));
    let hand_ok = hand_table || get_global(&runner.server, EXT_HAND_JOINED) > 0;
    let mikal_ok = mikal_table || get_global(&runner.server, EXT_MIKAL_JOINED) > 0;
    let teach_ok = get_global(&runner.server, EXT_MIKAL_TEACH) > 0;
    hand_ok && mikal_ok && teach_ok
}

/// Idempotently synchronizes read-only campaign progress into `PR_CYCLE_MASK_A` (bits `0..=7`)
/// and `PR_CYCLE_MASK_B` (bits `0..=4` ONLY).
///
/// **CRITICAL ANTI-CHEESE INVARIANT:**
/// - NEVER sets `CYCLE_B_RAPTURE_SIGHT` (bit 5), `PR_CYCLE_TIER`, `PR_EMP_UNLOCK`, or
///   `PR_EMP_OUTCOME` passively! Those require explicit interactive WIS & INT reasoning inside
///   `pr_cyc_arch` / `pr_emp_meet`.
pub fn sync_cycle_discoveries(runner: &mut Runner) -> CyclesSnapshot {
    ensure_globals(runner);
    let s = &runner.server;

    let mut mask_a = get_global(s, GLOBAL_CYCLE_MASK_A);
    let mut mask_b = get_global(s, GLOBAL_CYCLE_MASK_B);

    // --- Mask A: 8 Prologue -> Midgame Cycle Discoveries ---
    // Bit 0: Peragus / Harbinger Wound Echo
    if get_global(s, GLOBAL_DISTURB_106PER) >= STATE_COMBAT_DEFEATED
        || get_global(s, GLOBAL_DISTURB_MALACHOR) >= 2
    {
        mask_a |= CYCLE_A_PERAGUS_WOUND;
    }
    // Bit 1: Telos Awakened Golem Cycle of Conflict
    if get_global(s, EXT_TEL_GOLEM_STATE) >= 3 || get_global(s, GLOBAL_TEL_GOLEM_FSIGHT) >= 1 {
        mask_a |= CYCLE_A_TELOS_GOLEM;
    }
    // Bit 2: Polar Academy Atris Archive -- Repeating Crusades
    let phil_lo = get_global(s, GLOBAL_PHIL_EPIPH);
    let phil_hi = get_global(s, GLOBAL_PHIL_EPIPH2);
    let pal = get_global(s, GLOBAL_TEL_PALINDROME);
    if (phil_lo & (1 << 0)) != 0
        || get_global(s, GLOBAL_DISTURB_261TEL) >= POLAR_SILENCE_RESOLVED
        || (pal & 0x0F) != 0
    {
        mask_a |= CYCLE_A_ATRIS_ARCHIVE;
    }
    // Bit 3: Nar Shaddaa Refugee Sector -- Echo of Mass Suffering
    let mid_a = get_global(s, GLOBAL_MID_FAC_A);
    if get_global(s, GLOBAL_DISTURB_301NAR) >= DIST_RESOLVED_COMBAT
        || (phil_lo & (1 << 3)) != 0
        || (mid_a & 0x38) != 0
        || read_global_any(s, "302NAR_Refugee_Favor") >= 2
    {
        mask_a |= CYCLE_A_NAR_REFUGEES;
    }
    // Bit 4: Dxun / Onderon -- Mandalorian War Cycle
    let mid_b = get_global(s, GLOBAL_MID_FAC_B);
    if get_global(s, GLOBAL_DISTURB_401DXN) >= DIST_RESOLVED_COMBAT
        || (phil_lo & ((1 << 6) | (1 << 7))) != 0
        || (mid_b & 0x0B) != 0
        || read_global_any(s, "411DXN_Complete") > 0
        || read_global_any(s, "506OND_End") > 0
    {
        mask_a |= CYCLE_A_DXUN_ONDERON;
    }
    // Bit 5: Dantooine Enclave & Mikal's Historical Thesis -- Republic Collapse Patterns
    if get_global(s, GLOBAL_DISTURB_605DAN) >= DIST_RESOLVED_COMBAT
        || get_global(s, EXT_MIKAL_TEACH) >= 1
        || (phil_lo & ((1 << 4) | (1 << 5))) != 0
        || read_global_any(s, "650DAN_Jedi_End") > 0
        || read_global_any(s, "650DAN_Revelation") > 0
        || read_global_any(s, "650DAN_Masters_Dead") > 0
    {
        mask_a |= CYCLE_A_DANTOOINE_MIKAL;
    }
    // Bit 6: Korriban Secret Tomb -- Revan's Necessary Shadow
    if get_global(s, GLOBAL_DISTURB_701KOR) >= DIST_RESOLVED_COMBAT
        || (phil_hi & 0x03) != 0
        || (get_global(s, GLOBAL_ALIGN_CHOICE_M) & 0x01) != 0
    {
        mask_a |= CYCLE_A_KORRIBAN_REVAN;
    }
    // Bit 7: G0-T0 / Resonance Macro-Echo Synthesis
    let res_active = get_global(s, GLOBAL_RESONANCE_A) | get_global(s, GLOBAL_RES_EXEC_A);
    if get_global(s, GLOBAL_GOTO_DIR_MASK) != 0
        || res_active.count_ones() >= 3
        || get_global(s, GLOBAL_DISTURB_ALL) >= 1
    {
        mask_a |= CYCLE_A_GOTO_RESONANCE;
    }

    // --- Mask B: Optional & Endgame Verification Gates (bits 0..=4 ONLY!) ---
    // Bit 0: Telos Surface Politics (Q1 + Q2 + Q3) + Land Court resolved
    if get_global(s, GLOBAL_TEL_DISPUTE_Q1) > 0
        && get_global(s, GLOBAL_TEL_DISPUTE_Q2) > 0
        && get_global(s, GLOBAL_TEL_DISPUTE_Q3) > 0
        && get_global(s, GLOBAL_TEL_COURT_RULING) > 0
    {
        mask_b |= CYCLE_B_TELOS_POLITICS;
    }
    // Bit 1: All Torment High-INT Philosophy tiers reached (`PR_PHIL_TIER >= 3`)
    if get_global(s, GLOBAL_PHIL_TIER) >= 3 {
        mask_b |= CYCLE_B_TORMENT_PHIL;
    }
    // Bit 2: Dual Companions Brianna + Mikal bond/insights complete
    if is_dual_companions_complete(runner) {
        mask_b |= CYCLE_B_DUAL_COMPANIONS;
    }
    // Bit 3: Telos Palindrome & Ravager Siege convergence complete
    let atris_resolved = (pal & (PAL_BIT_ATRIS_REDEEMED | PAL_BIT_ATRIS_SLAIN | PAL_BIT_ATRIS_UNDIV)) != 0;
    let siege_done = (pal & PAL_BIT_SIEGE_MARSHALED) != 0;
    let ravager_done = (pal & (PAL_BIT_VISAS_ACK | PAL_BIT_RAVAGER_OPS)) != 0;
    if atris_resolved && siege_done && ravager_done {
        mask_b |= CYCLE_B_PALINDROME_SIEGE;
    }
    // Bit 4: Malachor V Trayus Core Echo reasoned through
    let tier_now = get_global(s, GLOBAL_CYCLE_TIER);
    if (pal & PAL_BIT_MALACHOR_MIRROR) != 0
        || (get_global(s, GLOBAL_KREIA_DEFEATED) >= 1 && tier_now >= TIER_REPEATING_CYCLE)
    {
        mask_b |= CYCLE_B_MALACHOR_CORE;
    }

    set_global(runner, GLOBAL_CYCLE_MASK_A, mask_a);
    set_global(runner, GLOBAL_CYCLE_MASK_B, mask_b);

    snapshot(runner)
}

/// Returns a pure read-only snapshot of all Cycles & Emperor globals + live WIS/INT stats.
pub fn snapshot(runner: &Runner) -> CyclesSnapshot {
    let s = &runner.server;
    let mask_a = get_global(s, GLOBAL_CYCLE_MASK_A);
    let mask_b = get_global(s, GLOBAL_CYCLE_MASK_B);
    let tier = get_global(s, GLOBAL_CYCLE_TIER).min(TIER_CLANGOROUS_RAPTURE);
    let emp_unlocked = get_global(s, GLOBAL_EMP_UNLOCK) >= 1;
    let outcome = EmperorOutcome::from_u8(get_global(s, GLOBAL_EMP_OUTCOME));
    CyclesSnapshot {
        mask_a,
        mask_b,
        tier,
        emp_unlocked,
        outcome,
        clue_count: mask_a.count_ones() as u8,
        gate_count: (mask_b & CYCLE_B_COMPLETE_MASK).count_ones() as u8,
        has_force_sight: has_active_force_sight(runner),
        eff_wis: exile_effective_wisdom(runner),
        eff_int: exile_effective_intelligence(runner),
    }
}

/// Returns `true` when the Ebon Hawk Meditative Archive (`pr_cyc_arch`) should be materialized on
/// `003ebo` (strictly `false` on a blank pre-Telos `003ebo` load so early hyperspace stays vanilla).
pub fn has_cycles_archive_unlocked(runner: &Runner) -> bool {
    let s = &runner.server;
    get_global(s, GLOBAL_CYCLE_MASK_A) != 0
        || get_global(s, GLOBAL_CYCLE_MASK_B) != 0
        || get_global(s, GLOBAL_CYCLE_TIER) > 0
        || get_global(s, GLOBAL_EMP_UNLOCK) > 0
        || crate::load::has_arrived_on_telos(runner)
        || has_active_force_sight(runner)
}

/// Strict anti-cheese gate verifying EVERY requirement before the Exile can perceive the
/// Sith Empire's Clangorous Rapture (`CYCLE_B_RAPTURE_SIGHT`) and unlock `PR_EMP_UNLOCK = 1`:
/// 1. `PR_CYCLE_TIER == 3` (Tiers 1..3 reasoned through in sequence),
/// 2. At least 6 of 8 Cycle clues discovered (`PR_CYCLE_MASK_A.count_ones() >= 6`),
/// 3. ALL 5 optional/endgame milestones verified (`(PR_CYCLE_MASK_B & 0x1F) == 0x1F`),
/// 4. Active Force Sight (`PR_TEL_GOLEM_FSIGHT` OR `PR_FORCE_SIGHT` / `SPELL_FORCE_SIGHT`),
/// 5. Effective Wisdom `>= 18` AND Effective Intelligence `>= 18`.
pub fn can_unlock_emperor_threshold(runner: &Runner) -> bool {
    let snap = snapshot(runner);
    snap.tier == TIER_REPEATING_CYCLE
        && u32::from(snap.clue_count) >= MIN_CLUES_TIER_4
        && (snap.mask_b & CYCLE_B_PREREQ_MASK) == CYCLE_B_PREREQ_MASK
        && snap.has_force_sight
        && snap.eff_wis >= REQ_TIER4_STAT
        && snap.eff_int >= REQ_TIER4_STAT
}

/// Returns `true` iff `PR_EMP_UNLOCK >= 1` (Postgame Sith Emperor Threshold active).
pub fn is_emperor_threshold_unlocked(server: &Server) -> bool {
    get_global(server, GLOBAL_EMP_UNLOCK) >= 1
}

// =================================================================================================
// 6. Rewards & Journal Helpers (Always Target the Exile PC, Pure ASCII)
// =================================================================================================

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let saved = runner.server.party.controlled;
    if saved.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        owner,
    );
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

fn shift_alignment(runner: &mut Runner, owner: u32, align_const: i32, pts: i32) {
    if pts <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(align_const),
            Value::Int(pts),
            Value::Int(0),
        ],
        owner,
    );
    // Headless fallback when nwscript defs are blank in unit tests.
    if runner.scripts.defs.functions.is_empty()
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        if align_const == ALIGN_LIGHT {
            c.data.stats.good_evil = (c.data.stats.good_evil + pts as u16).min(100);
            let cur = get_global(&runner.server, "G_PC_Light_Total");
            set_global(runner, "G_PC_Light_Total", cur.saturating_add(pts as u8).min(127));
        } else if align_const == ALIGN_DARK {
            c.data.stats.good_evil = c.data.stats.good_evil.saturating_sub(pts as u16);
            let cur = get_global(&runner.server, "G_PC_Dark_Total");
            set_global(runner, "G_PC_Dark_Total", cur.saturating_add(pts as u8).min(127));
        }
    }
}

fn set_journal_state(runner: &mut Runner, plot: &str, state: i32, done: bool) {
    let _ = runner.engine_call(
        "AddJournalQuestEntry",
        &[Value::String(plot.to_string()), Value::Int(state), Value::Int(1)],
        0,
    );
    let plot_exo = Some(plot.as_bytes().to_vec());
    if let Some(idx) = runner.server.party.journal.find(&plot_exo) {
        if runner.server.party.journal.entries[idx].state < state {
            runner.server.party.journal.entries[idx].state = state;
        }
        if done {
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

/// Resolves custom Journal entries for the Cycles & Postgame Sith Emperor epilogue plots.
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if plot_id.eq_ignore_ascii_case(JRL_CYCLES_ECHOES) {
        let (body, done) = match state {
            10 => (
                "At the Ebon Hawk's archive console, you traced the first thread: war does not end \
                 when the shooting stops. The question stays sharp -- what breaks an echo the \
                 Force itself repeats?",
                false,
            ),
            20 => (
                "Four theaters now line up: Exar Kun, the Mandalorian Wars, Revan's fall, and the \
                 wreckage of the Outer Rim. Each war wrote the terms of the next.",
                false,
            ),
            30 => (
                "Six echoes across Republic space point outward past the farthest hyperlanes. \
                 Something beyond the Outer Rim is pulling every crisis toward one bearing.",
                false,
            ),
            40 => (
                "With Force Sight opened across your whole trail, you heard the True Sith Empire \
                 beyond the Rim feeding on the galaxy's repeating wars. The Threshold of the \
                 Unknown Regions now answers you.",
                false,
            ),
            50.. => (
                "You carried every echo of the Rim to the Threshold of Unknown Space and answered \
                 the Sith Emperor across the void. Whatever gathers beyond the stars, you no \
                 longer walk into it blind.",
                true,
            ),
            _ => (
                "Recurring echoes of war and loss linger across the worlds you have visited. \
                 Check the Ebon Hawk's archive console to review what connects them.",
                false,
            ),
        };
        return Some(("Echoes of the Repeating Cycle", body, done, -1));
    }
    if plot_id.eq_ignore_ascii_case(JRL_EMP_EPILOGUE) {
        let (body, done) = match state {
            10 => (
                "The Threshold of the Unknown Regions is open. Use the beacon on the Ebon Hawk or \
                 within Malachor's Trayus Core to answer the Sith Emperor across the void.",
                false,
            ),
            20 => (
                "Epilogue -- Breaker of the Repeating Echo: Across Unknown Space, you refused both \
                 the Force's cycle and the Sith Emperor's design. Your choices remain your own.",
                true,
            ),
            30 => (
                "Epilogue -- Torchbearer Beyond the Rim: You met the silence of Nathema with the \
                 bonds built across Telos, Nar Shaddaa, Onderon, and Dantooine, charting a course \
                 past the Rim to find Revan.",
                true,
            ),
            40 => (
                "Epilogue -- Sovereign of the Living Wound: You turned Malachor's survival straight \
                 back at the Emperor, marking Dromund Kaas as the next ground where only one will \
                 remains standing.",
                true,
            ),
            50.. => (
                "Epilogue -- The Unbound Variable: You proved the Emperor depends on the exact Rim \
                 wars he claims to stand above. Unable to answer without proving your point, he \
                 withdrew across the dark.",
                true,
            ),
            _ => (
                "A distant signal answers from beyond charted space.",
                false,
            ),
        };
        return Some(("Threshold of the Unknown Regions", body, done, -1));
    }
    None
}

// =================================================================================================
// 7. Spawning & Live Module Hooks (`003ebo`, `904mal`, `907mal`)
// =================================================================================================

fn resref16(s: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in out[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    out
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn snap_pos_to_walkmesh(runner: &Runner, pos: [f32; 3]) -> [f32; 3] {
    if let Some(area) = runner.server.area.as_ref()
        && let Ok((z, _)) = area.walkmesh.compute_height([pos[0], pos[1], pos[2] + 0.3], true, None)
    {
        return [pos[0], pos[1], z];
    }
    pos
}

fn spawn_cycles_placeable(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    appearance: u32,
    dlg: &str,
    use_script: &str,
    pos: [f32; 3],
    bearing_rad: f32,
) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        return (existing, false);
    }
    let snapped = snap_pos_to_walkmesh(runner, pos);
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16("plc_comppnl_b");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = appearance;
    p.object.set_position(snapped.map(f32::to_bits), false);
    p.object
        .set_orientation([-bearing_rad.sin(), bearing_rad.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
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
    p.scripts[12] = use_script.as_bytes().to_vec();

    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file = |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    (id.0, true)
}

fn spawn_archive_for_active_module(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    let (pos, bearing) = match module.as_str() {
        "003ebo" => (POS_003EBO_ARCHIVE, BEARING_003EBO_ARCHIVE),
        "904mal" | "907mal" => (POS_904MAL_ARCHIVE, BEARING_904MAL_ARCHIVE),
        _ => return 0,
    };
    let (_, spawned) = spawn_cycles_placeable(
        runner,
        TAG_CYCLES_ARCHIVE,
        "Meditative Archive Console",
        PLC_APP_COMP_DARK,
        DLG_CYCLES_ARCHIVE,
        S_OBJ_ARCH_USE,
        pos,
        bearing,
    );
    usize::from(spawned)
}

fn spawn_emp_threshold_for_active_module(runner: &mut Runner) -> usize {
    if !is_emperor_threshold_unlocked(&runner.server) {
        return 0;
    }
    let module = active_module_lower(runner);
    let (pos, bearing) = match module.as_str() {
        "003ebo" => (POS_003EBO_EMP_GATE, BEARING_003EBO_EMP_GATE),
        "904mal" | "907mal" => (POS_904MAL_EMP_GATE, BEARING_904MAL_EMP_GATE),
        _ => return 0,
    };
    let (_, spawned) = spawn_cycles_placeable(
        runner,
        TAG_EMP_THRESHOLD,
        "Threshold of the Unknown Regions",
        PLC_APP_COMP_LIGHT,
        DLG_EMP_MEET,
        S_OBJ_GATE_USE,
        pos,
        bearing,
    );
    usize::from(spawned)
}

fn launch_dialogue_direct(runner: &mut Runner, target_owner: u32, dlg_resref: &str) {
    let Some(pc) = exile_pc(runner).or(runner.server.party.controlled) else {
        return;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, target_owner, dlg_resref, pc) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, target_owner, pc, dlg_resref, 0);
    }
}

/// Refreshes BOTH `custom_dlgs["pr_cyc_arch"]` and any currently open `pr_cyc_arch` dialog's
/// `Rc<Dlg>` so looping back to review the chronicle after a mid-session tier advance ALWAYS shows
/// live tier & convergence seal counts (zero stale text!).
fn refresh_active_archive_dlg(runner: &mut Runner) {
    let snap = snapshot(runner);
    let creed = evaluate_forged_belief(runner).creed;
    let fresh = Rc::new(build_cycles_archive_dlg_with_creed(&snap, creed));
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_CYCLES_ARCHIVE, (*fresh).clone());
    for d in runner.server.dialogue.dialogs.values_mut() {
        if d.resref.eq_ignore_ascii_case(DLG_CYCLES_ARCHIVE) {
            d.dlg = Rc::clone(&fresh);
        }
    }
}

/// Registers dynamic in-memory dialogues for the Cycles Archive (`pr_cyc_arch`) and Postgame
/// Sith Emperor Confrontation (`pr_emp_meet`).
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let snap = snapshot(runner);
    let creed = evaluate_forged_belief(runner).creed;
    let archive_dlg = build_cycles_archive_dlg_with_creed(&snap, creed);
    let emp_dlg = build_emperor_meet_dlg();
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_CYCLES_ARCHIVE, archive_dlg);
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_EMP_MEET, emp_dlg);
}

/// Returns `true` when `a_end_game` on `904mal` / `907mal` should be intercepted by the Cycles
/// Postgame Engine (strictly when `PR_EMP_OUTCOME == 0` and either `PR_EMP_UNLOCK == 1` OR
/// crediting `CYCLE_B_MALACHOR_CORE` upon Traya's fall satisfies every Tier 4 prerequisite).
fn malachor_endgame_ready_after_traya(runner: &Runner) -> bool {
    if !matches!(active_module_lower(runner).as_str(), "904mal" | "907mal") {
        return false;
    }
    if get_global(&runner.server, GLOBAL_EMP_OUTCOME) != EMP_OUTCOME_PENDING {
        return false;
    }
    if is_emperor_threshold_unlocked(&runner.server) {
        return true;
    }
    let snap = snapshot(runner);
    let pal = get_global(&runner.server, GLOBAL_TEL_PALINDROME);
    let core_earned = (snap.mask_b & CYCLE_B_MALACHOR_CORE) != 0
        || (pal & PAL_BIT_MALACHOR_MIRROR) != 0
        || snap.tier >= TIER_REPEATING_CYCLE;
    let effective_mask_b = if core_earned {
        snap.mask_b | CYCLE_B_MALACHOR_CORE
    } else {
        snap.mask_b
    };
    snap.tier == TIER_REPEATING_CYCLE
        && u32::from(snap.clue_count) >= MIN_CLUES_TIER_4
        && (effective_mask_b & CYCLE_B_PREREQ_MASK) == CYCLE_B_PREREQ_MASK
        && snap.has_force_sight
        && snap.eff_wis >= REQ_TIER4_STAT
        && snap.eff_int >= REQ_TIER4_STAT
}

/// Intercepts `a_end_game` on `904mal` / `907mal` (dispatched AFTER `phase_c`, so zero conflict
/// with `phase_c`'s `PR_DISTURB_ALL` Void-Throne climax!).
///
/// - If `PR_EMP_OUTCOME != 0` or prerequisites are incomplete, returns `false` with zero side
///   effects so vanilla `a_end_game` rolls credits untouched.
/// - Otherwise credits `CYCLE_B_MALACHOR_CORE`, spawns `pr_cyc_arch` (if `PR_EMP_UNLOCK == 0`) or
///   `pr_emp_gate` (if unlocked) grounded on Trayus Core, registers custom dialogues, and either
///   defers via `runner.server.pending_emperor_dlg` (when Kreia's dialogue still holds
///   `gui_state != 0`) or clears cutscene fade and launches directly.
fn try_intercept_malachor_endgame(runner: &mut Runner) -> bool {
    if !matches!(active_module_lower(runner).as_str(), "904mal" | "907mal") {
        return false;
    }
    if get_global(&runner.server, GLOBAL_EMP_OUTCOME) != EMP_OUTCOME_PENDING {
        return false;
    }
    let _ = sync_cycle_discoveries(runner);
    if !malachor_endgame_ready_after_traya(runner) {
        return false;
    }

    // Credit Malachor V Trayus Core reckoning upon Traya's fall (NEVER passively unlocks Emperor!).
    let pal = get_global(&runner.server, GLOBAL_TEL_PALINDROME);
    let tier_now = get_global(&runner.server, GLOBAL_CYCLE_TIER);
    if (pal & PAL_BIT_MALACHOR_MIRROR) != 0 || tier_now >= TIER_REPEATING_CYCLE {
        let next_b = get_global(&runner.server, GLOBAL_CYCLE_MASK_B) | CYCLE_B_MALACHOR_CORE;
        set_global(runner, GLOBAL_CYCLE_MASK_B, next_b);
    }

    if !is_emperor_threshold_unlocked(&runner.server) && !can_unlock_emperor_threshold(runner) {
        return false;
    }

    register_dialogues(runner);
    let target = if is_emperor_threshold_unlocked(&runner.server) {
        let _ = spawn_emp_threshold_for_active_module(runner);
        find_placeable_by_tag(runner, TAG_EMP_THRESHOLD).map(|id| (id, DLG_EMP_MEET))
    } else {
        let _ = spawn_archive_for_active_module(runner);
        find_placeable_by_tag(runner, TAG_CYCLES_ARCHIVE).map(|id| (id, DLG_CYCLES_ARCHIVE))
    };

    if let Some((who, dlg)) = target {
        if runner.server.dialogue.gui_state != 0 {
            // Kreia's ending dialogue still holds gui_state == 1; defer until it closes so
            // `phase_c::poll_pending_emperor_dlg` clears cutscene fade and starts `dlg` cleanly.
            runner.server.pending_emperor_dlg = Some((who, dlg.to_string()));
        } else {
            runner.server.cutscene.fade.alpha = 0.0;
            runner.server.cutscene.fade_until_script = false;
            runner.server.cutscene.script_fade_out = false;
            launch_dialogue_direct(runner, who, dlg);
        }
    }
    true
}

/// Live module-load hook invoked from `phase_a::ensure_module_spawns`.
///
/// - Synchronizes read-only campaign Cycle discoveries into `PR_CYCLE_MASK_A` and
///   `PR_CYCLE_MASK_B` (`bits 0..=4` ONLY).
/// - On `003ebo`: spawns `pr_cyc_arch` once `has_cycles_archive_unlocked(runner)` is true (0 on
///   blank pre-Telos `003ebo`), and spawns `pr_emp_gate` ONLY if `PR_EMP_UNLOCK == 1`.
/// - On `904mal` / `907mal`: spawns `pr_emp_gate` if `PR_EMP_UNLOCK == 1`, or `pr_cyc_arch` if
///   `can_unlock_emperor_threshold(runner)` is true (0 when locked/unqualified!).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    let _ = sync_cycle_discoveries(runner);
    let module = active_module_lower(runner);
    let mut added = 0usize;

    match module.as_str() {
        "003ebo" => {
            if has_cycles_archive_unlocked(runner) {
                register_dialogues(runner);
                added += spawn_archive_for_active_module(runner);
            }
            if is_emperor_threshold_unlocked(&runner.server) {
                register_dialogues(runner);
                added += spawn_emp_threshold_for_active_module(runner);
            }
        }
        "904mal" | "907mal" => {
            if is_emperor_threshold_unlocked(&runner.server) {
                register_dialogues(runner);
                added += spawn_emp_threshold_for_active_module(runner);
            } else if can_unlock_emperor_threshold(runner) {
                register_dialogues(runner);
                added += spawn_archive_for_active_module(runner);
            }
        }
        _ => {}
    }

    let _ = PI;
    added
}

// =================================================================================================
// 8. Custom Object & Dialogue Script Dispatchers (`script.rs` & `dialogue.rs` hooks)
// =================================================================================================

/// Dispatches placeable `OnUsed` object scripts (`pr_cyc_use` and `pr_emp_guse`) and `904mal`
/// `a_end_game` interception when Cycles prerequisites are satisfied without `phase_c`'s
/// `PR_DISTURB_ALL`.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name == "a_end_game" {
        return try_intercept_malachor_endgame(runner);
    }
    let dlg_resref = match name {
        S_OBJ_ARCH_USE => {
            let _ = sync_cycle_discoveries(runner);
            register_dialogues(runner);
            DLG_CYCLES_ARCHIVE
        }
        S_OBJ_GATE_USE => {
            if !is_emperor_threshold_unlocked(&runner.server) {
                return true;
            }
            let _ = sync_cycle_discoveries(runner);
            register_dialogues(runner);
            DLG_EMP_MEET
        }
        _ => return false,
    };

    launch_dialogue_direct(runner, self_object, dlg_resref);
    true
}

/// Dispatches all `pr_cy_*` / `pr_em_*` dialogue conditionals & Escape-safe commit actions, plus
/// post-Traya `904mal` `a_end_game` interception (dispatched after `phase_c`).
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        // --- Post-Traya `904mal` Endgame Interception (runs after `phase_c`) ---
        "a_end_game" => {
            if try_intercept_malachor_endgame(runner) {
                Some(None)
            } else {
                None
            }
        }

        // --- Read-only sync (Entry 0 safe: NEVER grants XP, tier, unlock, or outcome) ---
        S_A_SYNC => {
            let _ = sync_cycle_discoveries(runner);
            refresh_active_archive_dlg(runner);
            Some(None)
        }

        // --- Meditative Archive (`pr_cyc_arch`) Conditionals ---
        S_C_T1_WIS => {
            let s = snapshot(runner);
            let ok = s.tier == TIER_UNAWAKENED
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_1
                && s.eff_wis >= REQ_TIER1_STAT;
            Some(Some(i32::from(ok)))
        }
        S_C_T1_INT => {
            let s = snapshot(runner);
            let ok = s.tier == TIER_UNAWAKENED
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_1
                && s.eff_int >= REQ_TIER1_STAT;
            Some(Some(i32::from(ok)))
        }
        S_C_T1_LOCK => {
            let s = snapshot(runner);
            let locked = s.tier == TIER_UNAWAKENED
                && (u32::from(s.clue_count) < MIN_CLUES_TIER_1
                    || (s.eff_wis < REQ_TIER1_STAT && s.eff_int < REQ_TIER1_STAT));
            Some(Some(i32::from(locked)))
        }
        S_C_T2_RDY => {
            let s = snapshot(runner);
            let ok = s.tier == TIER_ECHOES_PERCEIVED
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_2
                && s.eff_wis >= REQ_TIER2_STAT
                && s.eff_int >= REQ_TIER2_STAT;
            Some(Some(i32::from(ok)))
        }
        S_C_T2_LOCK => {
            let s = snapshot(runner);
            let locked = s.tier == TIER_ECHOES_PERCEIVED
                && !(u32::from(s.clue_count) >= MIN_CLUES_TIER_2
                    && s.eff_wis >= REQ_TIER2_STAT
                    && s.eff_int >= REQ_TIER2_STAT);
            Some(Some(i32::from(locked)))
        }
        S_C_T3_RDY => {
            let s = snapshot(runner);
            let ok = s.tier == TIER_PATTERNS_CONFLICT
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_3
                && s.eff_wis >= REQ_TIER3_STAT
                && s.eff_int >= REQ_TIER3_STAT;
            Some(Some(i32::from(ok)))
        }
        S_C_T3_LOCK => {
            let s = snapshot(runner);
            let locked = s.tier == TIER_PATTERNS_CONFLICT
                && !(u32::from(s.clue_count) >= MIN_CLUES_TIER_3
                    && s.eff_wis >= REQ_TIER3_STAT
                    && s.eff_int >= REQ_TIER3_STAT);
            Some(Some(i32::from(locked)))
        }
        S_C_T4_RDY => Some(Some(i32::from(can_unlock_emperor_threshold(runner)))),
        S_C_T4_LOCK => {
            let s = snapshot(runner);
            let locked = s.tier == TIER_REPEATING_CYCLE && !can_unlock_emperor_threshold(runner);
            Some(Some(i32::from(locked)))
        }
        S_C_EMP_OPEN => Some(Some(i32::from(is_emperor_threshold_unlocked(&runner.server)))),

        // --- Meditative Archive (`pr_cyc_arch`) Commit Actions (Re-checked & Idempotent!) ---
        S_A_T1_WIS => {
            let s = sync_cycle_discoveries(runner);
            if s.tier == TIER_UNAWAKENED
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_1
                && s.eff_wis >= REQ_TIER1_STAT
            {
                set_global(runner, GLOBAL_CYCLE_TIER, TIER_ECHOES_PERCEIVED);
                award_xp(runner, owner, 300);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 10, false);
                refresh_active_archive_dlg(runner);
            }
            Some(None)
        }
        S_A_T1_INT => {
            let s = sync_cycle_discoveries(runner);
            if s.tier == TIER_UNAWAKENED
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_1
                && s.eff_int >= REQ_TIER1_STAT
            {
                set_global(runner, GLOBAL_CYCLE_TIER, TIER_ECHOES_PERCEIVED);
                award_xp(runner, owner, 300);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 10, false);
                refresh_active_archive_dlg(runner);
            }
            Some(None)
        }
        S_A_T2 => {
            let s = sync_cycle_discoveries(runner);
            if s.tier == TIER_ECHOES_PERCEIVED
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_2
                && s.eff_wis >= REQ_TIER2_STAT
                && s.eff_int >= REQ_TIER2_STAT
            {
                set_global(runner, GLOBAL_CYCLE_TIER, TIER_PATTERNS_CONFLICT);
                award_xp(runner, owner, 500);
                award_undivided_alignment(runner, 1);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 20, false);
                refresh_active_archive_dlg(runner);
            }
            Some(None)
        }
        S_A_T3 => {
            let s = sync_cycle_discoveries(runner);
            if s.tier == TIER_PATTERNS_CONFLICT
                && u32::from(s.clue_count) >= MIN_CLUES_TIER_3
                && s.eff_wis >= REQ_TIER3_STAT
                && s.eff_int >= REQ_TIER3_STAT
            {
                set_global(runner, GLOBAL_CYCLE_TIER, TIER_REPEATING_CYCLE);
                award_xp(runner, owner, 750);
                award_undivided_alignment(runner, 1);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 30, false);
                // Re-sync so Malachor V Trayus Core bit 4 updates immediately if Kreia already fell.
                let _ = sync_cycle_discoveries(runner);
                refresh_active_archive_dlg(runner);
            }
            Some(None)
        }
        S_A_T4_RAPT => {
            let _ = sync_cycle_discoveries(runner);
            if can_unlock_emperor_threshold(runner) {
                let next_b = get_global(&runner.server, GLOBAL_CYCLE_MASK_B) | CYCLE_B_RAPTURE_SIGHT;
                set_global(runner, GLOBAL_CYCLE_MASK_B, next_b);
                set_global(runner, GLOBAL_CYCLE_TIER, TIER_CLANGOROUS_RAPTURE);
                set_global(runner, GLOBAL_EMP_UNLOCK, 1);
                award_xp(runner, owner, 1200);
                award_undivided_alignment(runner, 2);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 40, false);
                set_journal_state(runner, JRL_EMP_EPILOGUE, 10, false);
                let _ = spawn_emp_threshold_for_active_module(runner);
                refresh_active_archive_dlg(runner);
            }
            Some(None)
        }
        S_A_OPEN_EMP => {
            if is_emperor_threshold_unlocked(&runner.server)
                && let Some(pc) = exile_pc(runner).or(runner.server.party.controlled)
            {
                let _ = spawn_emp_threshold_for_active_module(runner);
                register_dialogues(runner);
                // Close `pr_cyc_arch` cleanly before launching `pr_emp_meet` on a distinct owner
                // so `reply_dialog`'s post-reply check sees `owner.dialog == 0` and never cancels
                // the new channel.
                crate::dialogue::destroy_object(runner, owner);
                let channel_owner = find_placeable_by_tag(runner, TAG_EMP_THRESHOLD)
                    .filter(|&id| id != owner)
                    .unwrap_or(pc);
                launch_dialogue_direct(runner, channel_owner, DLG_EMP_MEET);
            }
            Some(None)
        }

        // --- Postgame Sith Emperor (`pr_emp_meet`) Conditionals ---
        S_C_EM_REV_DS => Some(Some(i32::from(is_revan_dark_side(runner)))),
        S_C_EM_WIS16 => Some(Some(i32::from(exile_effective_wisdom(runner) >= REQ_EMP_PROBE_STAT))),
        S_C_EM_INT16 => Some(Some(i32::from(exile_effective_intelligence(runner) >= REQ_EMP_PROBE_STAT))),
        S_C_EM_WI18 => Some(Some(i32::from(
            exile_effective_wisdom(runner) >= REQ_EMP_STALEMATE_STAT
                && exile_effective_intelligence(runner) >= REQ_EMP_STALEMATE_STAT,
        ))),
        S_C_EM_OPPOSE => Some(Some(i32::from(is_opposing_force(&runner.server)))),
        S_C_EM_O1 => Some(Some(i32::from(
            get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_REFUTED_CYCLE,
        ))),
        S_C_EM_O2 => Some(Some(i32::from(
            get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_DEFIED_SILENCE,
        ))),
        S_C_EM_O3 => Some(Some(i32::from(
            get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_CLAIMED_ECHO,
        ))),
        S_C_EM_O4 => Some(Some(i32::from(
            get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_MARKED_UNKNOWN,
        ))),
        S_C_EM_PEND => Some(Some(i32::from(
            is_emperor_threshold_unlocked(&runner.server)
                && get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_PENDING,
        ))),
        S_C_EM_ON_MAL => Some(Some(i32::from(matches!(
            active_module_lower(runner).as_str(),
            "904mal" | "907mal"
        )))),

        // --- Postgame Sith Emperor (`pr_emp_meet`) Commit Actions (Strictly Unlocked + One-Shot!) ---
        S_A_EM_O1 => {
            if is_emperor_threshold_unlocked(&runner.server)
                && get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_PENDING
            {
                set_global(runner, GLOBAL_EMP_OUTCOME, EMP_OUTCOME_REFUTED_CYCLE);
                award_undivided_alignment(runner, 3);
                award_xp(runner, owner, 2500);
                set_journal_state(runner, JRL_EMP_EPILOGUE, 20, true);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 50, true);
            }
            Some(None)
        }
        S_A_EM_OPP => {
            if is_emperor_threshold_unlocked(&runner.server)
                && is_opposing_force(&runner.server)
                && get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_PENDING
            {
                set_global(runner, GLOBAL_EMP_OUTCOME, EMP_OUTCOME_REFUTED_CYCLE);
                // Entry #85 / Blueprint Sec 2.1: PR_OPPOSE_FORCE is strictly alignment-orthogonal
                // (ZERO award_undivided_alignment and ZERO shift_alignment!).
                award_xp(runner, owner, 2500);
                set_journal_state(runner, JRL_EMP_EPILOGUE, 20, true);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 50, true);
            }
            Some(None)
        }
        S_A_EM_O2 => {
            if is_emperor_threshold_unlocked(&runner.server)
                && get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_PENDING
            {
                set_global(runner, GLOBAL_EMP_OUTCOME, EMP_OUTCOME_DEFIED_SILENCE);
                shift_alignment(runner, owner, ALIGN_LIGHT, 20);
                award_xp(runner, owner, 2500);
                set_journal_state(runner, JRL_EMP_EPILOGUE, 30, true);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 50, true);
            }
            Some(None)
        }
        S_A_EM_O3 => {
            if is_emperor_threshold_unlocked(&runner.server)
                && get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_PENDING
            {
                set_global(runner, GLOBAL_EMP_OUTCOME, EMP_OUTCOME_CLAIMED_ECHO);
                shift_alignment(runner, owner, ALIGN_DARK, 20);
                award_xp(runner, owner, 2500);
                set_journal_state(runner, JRL_EMP_EPILOGUE, 40, true);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 50, true);
            }
            Some(None)
        }
        S_A_EM_O4 => {
            if is_emperor_threshold_unlocked(&runner.server)
                && get_global(&runner.server, GLOBAL_EMP_OUTCOME) == EMP_OUTCOME_PENDING
                && exile_effective_wisdom(runner) >= REQ_EMP_STALEMATE_STAT
                && exile_effective_intelligence(runner) >= REQ_EMP_STALEMATE_STAT
            {
                set_global(runner, GLOBAL_EMP_OUTCOME, EMP_OUTCOME_MARKED_UNKNOWN);
                award_undivided_alignment(runner, 3);
                award_xp(runner, owner, 3000);
                set_journal_state(runner, JRL_EMP_EPILOGUE, 50, true);
                set_journal_state(runner, JRL_CYCLES_ECHOES, 50, true);
            }
            Some(None)
        }
        S_A_EM_TO_EBO => {
            if get_global(&runner.server, GLOBAL_EMP_OUTCOME) != EMP_OUTCOME_PENDING {
                let _ = runner.engine_call(
                    "StartNewModule",
                    &[
                        Value::String("003ebo".to_string()),
                        Value::String(String::new()),
                        Value::String(String::new()),
                        Value::String(String::new()),
                        Value::String(String::new()),
                        Value::String(String::new()),
                        Value::String(String::new()),
                        Value::String(String::new()),
                    ],
                    owner,
                );
            }
            Some(None)
        }
        S_A_EM_ENDGAME => {
            if get_global(&runner.server, GLOBAL_EMP_OUTCOME) != EMP_OUTCOME_PENDING {
                let _ = runner.engine_call("EndGame", &[Value::Int(0)], owner);
            }
            Some(None)
        }

        _ => None,
    }
}

// =================================================================================================
// 9. Programmatic Pure-ASCII `.dlg` Builders (`pr_cyc_arch` & `pr_emp_meet`)
// =================================================================================================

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

fn loc_ascii(text: &str) -> Option<LocText> {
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

/// Rule 10 Compliant Silent Node Constructor (`no_vo = 1, sound = [0; 16], sound_exists = 0`)
/// for archive consoles and narrator revisits (zero mismatched retail VO reuse).
fn entry_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    voiced_entry(text, "", script, links)
}

/// Rule 10 Compliant Voiced Node Constructor: binds a bespoke `<= 16`-byte lowercase ASCII
/// ResRef (`pack/override/<vo>.{wav,lip}`) with `no_vo = 0, sound_exists = 1, wait_flags = 2`.
fn voiced_entry(text: &str, vo: &str, script: &str, links: Vec<Link>) -> Node {
    let has_vo = !vo.is_empty();
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_ascii(text),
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
        links,
        link_count,
        source: 0,
    }
}

fn reply_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    entry_node(text, script, links)
}

fn wrap_dlg(resref: &str, starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let cycle = angle_cycle(&res(resref));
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

/// Formats a pure-ASCII, diegetic chronicle of discovered Cycle echoes and remaining convergence
/// milestones for the Ebon Hawk Meditative Archive Console.
pub fn format_archive_chronicle(snap: &CyclesSnapshot) -> String {
    format_archive_chronicle_with_creed(snap, BeliefCreed::Unforged)
}

/// Formats the Meditative Archive Console chronicle with the Exile's live Forged Belief creed.
pub fn format_archive_chronicle_with_creed(snap: &CyclesSnapshot, creed: BeliefCreed) -> String {
    let mut lines = Vec::new();
    let creed_suffix = if creed.is_forged() {
        format!(" | Creed: {}", creed.label())
    } else {
        String::new()
    };
    lines.push(format!(
        "MEDITATIVE ARCHIVE -- {} (Tier {}/4 | Echoes: {}/8 | Seals: {}/6{})",
        cycle_tier_label(snap.tier),
        snap.tier,
        snap.clue_count,
        snap.gate_count,
        creed_suffix
    ));
    if snap.clue_count == 0 {
        lines.push("No planetary echoes logged yet. Walk the Rim worlds and return.".to_string());
    } else {
        for clue in &CYCLE_CLUES {
            if (snap.mask_a & clue.bit) != 0 {
                lines.push(format!("- [{}] {}: {}", clue.theater, clue.title, clue.echo_note));
            }
        }
    }
    let mut pending = Vec::new();
    if (snap.mask_b & CYCLE_B_TELOS_POLITICS) == 0 {
        pending.push("Telos Surface Politics and Court");
    }
    if (snap.mask_b & CYCLE_B_TORMENT_PHIL) == 0 {
        pending.push("Unchained Witness Mastery");
    }
    if (snap.mask_b & CYCLE_B_DUAL_COMPANIONS) == 0 {
        pending.push("Brianna and Mikal Insights");
    }
    if (snap.mask_b & CYCLE_B_PALINDROME_SIEGE) == 0 {
        pending.push("Return to Telos and Ravager");
    }
    if (snap.mask_b & CYCLE_B_MALACHOR_CORE) == 0 {
        pending.push("Malachor Trayus Core");
    }
    if (snap.mask_b & CYCLE_B_RAPTURE_SIGHT) == 0 {
        pending.push("Force Sight Perception (WIS 18 + INT 18)");
    }
    if !pending.is_empty() {
        lines.push(format!("Unsealed Threads: {}.", pending.join("; ")));
    } else if snap.emp_unlocked {
        lines.push(format!(
            "Threshold of the Unknown Regions: OPEN ({}).",
            snap.outcome.title()
        ));
    }
    lines.join("\n")
}

/// Builds the Meditative Archive Console dialogue (`pr_cyc_arch`, `003ebo` & post-Traya `904mal`).
///
/// `E0` is strictly tier-agnostic and location-neutral (never bakes stale tier numbers across
/// mid-session loops), while `E1` refreshes live on every synthesis action via
/// `refresh_active_archive_dlg`. Every archive reflection is chunked per Rule 13 (1-2 sentences).
pub fn build_cycles_archive_dlg(snap: &CyclesSnapshot) -> Dlg {
    build_cycles_archive_dlg_with_creed(snap, BeliefCreed::Unforged)
}

pub fn build_cycles_archive_dlg_with_creed(snap: &CyclesSnapshot, creed: BeliefCreed) -> Dlg {
    let chronicle = format_archive_chronicle_with_creed(snap, creed);
    let root_text = "The Meditative Archive Console hums quietly. Choose how to review the echoes you have logged.";

    let entries = vec![
        // E0: Tier-agnostic main menu (S_A_SYNC refreshes campaign bits & live E1 chronicle; zero free rewards!)
        entry_node(
            root_text,
            S_A_SYNC,
            vec![
                rlink(0),               // Review Echo Chronicle (live-refreshed E1)
                link(1, S_C_T1_WIS),    // Tier 1 via WIS 14
                link(2, S_C_T1_INT),    // Tier 1 via INT 14
                link(3, S_C_T1_LOCK),   // Tier 1 locked hint
                link(4, S_C_T2_RDY),    // Tier 2 via WIS 16 + INT 16
                link(5, S_C_T2_LOCK),   // Tier 2 locked hint
                link(6, S_C_T3_RDY),    // Tier 3 via WIS 17 + INT 17
                link(7, S_C_T3_LOCK),   // Tier 3 locked hint
                link(8, S_C_T4_RDY),    // Tier 4 Threshold unlock (Force Sight + WIS 18 + INT 18 + all 5 gates)
                link(9, S_C_T4_LOCK),   // Tier 4 locked hint
                link(10, S_C_EMP_OPEN), // Threshold Open note / direct transition
                rlink(11),              // Step away
            ],
        ),
        // E1: Live-refreshed chronicle readout
        entry_node(&chronicle, "", vec![rlink(12), rlink(11)]),
        // E2: Tier 1 WIS 14 synthesis committed (Rule 13: 2 crisp sentences)
        entry_node(
            "Peragus, Telos, Malachor -- the pain does not stop when the fleets go dark. One question stays clear: what breaks an echo the Force itself repeats?",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E3: Tier 1 INT 14 synthesis committed (Rule 13: 2 crisp sentences)
        entry_node(
            "Laid side by side, every crisis in this sector is the unpaid bill of the war before it. One question remains: what breaks an echo the Force itself repeats?",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E4: Tier 1 locked feedback
        entry_node(
            "The records are still too thin to bind together. Log at least two planetary echoes and reach Wisdom or Intelligence 14 first.",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E5: Tier 2 WIS 16 + INT 16 synthesis committed (Rule 13: 2 crisp sentences)
        entry_node(
            "Exar Kun bred the Council's fear, that fear invited the Mandalorians, and the war forged Malachor. Blind Light and blind Dark keep feeding the same circle.",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E6: Tier 2 locked feedback
        entry_node(
            "The pattern is still incomplete. Trace four planetary echoes and reach both Wisdom 16 and Intelligence 16 first.",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E7: Tier 3 WIS 17 + INT 17 synthesis committed (Rule 13: 2 crisp sentences)
        entry_node(
            "Six echoes line up on the starchart, and none of them drift at random. Every shockwave bends toward one bearing beyond the Outer Rim.",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E8: Tier 3 locked feedback
        entry_node(
            "The bearing past the Rim is still blurred. Log six planetary echoes and reach both Wisdom 17 and Intelligence 17 first.",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E9: Tier 4 Beat 1 (Rule 13 chunked: 2 sentences -> R14 [Continue] -> E12)
        entry_node(
            "With Force Sight open across every world you walked, you hear what sits past the Rim. An older Sith empire has spent centuries feeding on this galaxy's repeating wars.",
            "",
            vec![rlink(14)],
        ),
        // E10: Tier 4 locked feedback
        entry_node(
            "The bearing past the Rim resists a half-finished mind. Seal all five convergence threads with Force Sight, Wisdom 18, and Intelligence 18 first.",
            "",
            vec![rlink(12), rlink(11)],
        ),
        // E11: Threshold already open reminder (also offers direct entry into pr_emp_meet!)
        entry_node(
            "The Threshold of the Unknown Regions is open beside the bridge and on Malachor's dais. Step through here or use the beacon whenever you are ready.",
            "",
            vec![link(13, S_C_EMP_OPEN), rlink(12), rlink(11)],
        ),
        // E12: Tier 4 Beat 2 (Rule 13 chunked continuation -> offers direct Emperor launch!)
        entry_node(
            "Your stillness carries back across the dark, and something ancient turns its gaze toward you. The Threshold of the Unknown Regions is open right beside you.",
            "",
            vec![link(13, S_C_EMP_OPEN), rlink(11)],
        ),
    ];

    let replies = vec![
        // R0 -> E1
        reply_node("Review logged echoes and convergence seals.", "", vec![rlink(1)]),
        // R1 -> E2 (Commit Tier 1 via WIS 14)
        reply_node(
            "[Wisdom 14] Listen beneath the noise -- trace how war trauma lingers in the Force.",
            S_A_T1_WIS,
            vec![rlink(2)],
        ),
        // R2 -> E3 (Commit Tier 1 via INT 14)
        reply_node(
            "[Intelligence 14] Cross-reference the logs -- deduce how each war creates the next.",
            S_A_T1_INT,
            vec![rlink(3)],
        ),
        // R3 -> E4 (Tier 1 locked)
        reply_node("Connect the first echoes. [Requires 2 Echoes and WIS 14 or INT 14]", "", vec![rlink(4)]),
        // R4 -> E5 (Commit Tier 2 via WIS 16 + INT 16)
        reply_node(
            "[Wisdom 16 + Intelligence 16] Map how Jedi and Sith wars keep feeding the same circle.",
            S_A_T2,
            vec![rlink(5)],
        ),
        // R5 -> E6 (Tier 2 locked)
        reply_node("Map the deeper Rim pattern. [Requires 4 Echoes, WIS 16, INT 16]", "", vec![rlink(6)]),
        // R6 -> E7 (Commit Tier 3 via WIS 17 + INT 17)
        reply_node(
            "[Wisdom 17 + Intelligence 17] Trace where every Rim shockwave points.",
            S_A_T3,
            vec![rlink(7)],
        ),
        // R7 -> E8 (Tier 3 locked)
        reply_node("Trace the pattern to its source. [Requires 6 Echoes, WIS 17, INT 17]", "", vec![rlink(8)]),
        // R8 -> E9 (Commit Tier 4 + PR_EMP_UNLOCK = 1!)
        reply_node(
            "[Force Sight + Wisdom 18 + Intelligence 18] Look past the Outer Rim toward what is listening back.",
            S_A_T4_RAPT,
            vec![rlink(9)],
        ),
        // R9 -> E10 (Tier 4 locked)
        reply_node(
            "Reach beyond the Outer Rim. [Requires All 5 Seals, Force Sight, WIS 18, INT 18]",
            "",
            vec![rlink(10)],
        ),
        // R10 -> E11 (Threshold already open)
        reply_node("Check the Threshold of the Unknown Regions bearing.", "", vec![rlink(11)]),
        // R11 -> Exit
        reply_node("Step back from the console.", "", vec![]),
        // R12 -> Return to root
        reply_node("Return to the archive overview.", "", vec![rlink(0)]),
        // R13 -> Step straight into pr_emp_meet (closes archive and launches Emperor confrontation!)
        reply_node(
            "Step into the Threshold of the Unknown Regions.",
            S_A_OPEN_EMP,
            vec![],
        ),
        // R14 -> Tier 4 Beat 1 -> Beat 2 continuation
        reply_node("[Continue]", "", vec![rlink(12)]),
    ];

    wrap_dlg(DLG_CYCLES_ARCHIVE, vec![rlink(0)], entries, replies)
}

/// Rule 10 bespoke Orpheus-3B + binary `LIP V1.0` VO manifest entry (`pack/override/pr_emp_vo_*.{wav,lip}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CyclesEchoesVoEntry {
    pub resref: &'static str,
    pub speaker: &'static str,
    pub direction: &'static str,
    pub text: &'static str,
}

const EMP_VO_01_TEXT: &str = "So the quiet wound finally learned to listen. Traya believed she could deafen the Force by breaking one world. She never understood that a single death is merely a whisper. Beyond your borders, my empire has listened for a thousand years -- and for a thousand years, we have shaped every cry from your galaxy into a single chord.";
const EMP_VO_02_TEXT: &str = "You have walked every ruin of the Rim, reconciled factions that wished each other dead, and carried a silence even the Jedi Masters feared to name. Answer me then, Exile -- standing at the edge of my domain, what breaks an echo that the Force itself repeats?";
const EMP_VO_03_TEXT: &str = "You hear clearly -- clearer than Revan did when he first knelt in my citadel. Yes. What you call a clangorous rapture of echoes is not chaos; it is resonance. We nudged the Mandalorians to test your border. We watched your Jedi fracture between cowardice and zealotry. Every crusade, every refugee pit, every hollow survivor feeds the same vast symphony of dread. By the time my armadas cross the Rim, the Republic will already have defeated itself.";
const EMP_VO_04_TEXT: &str = "A clever deduction -- worthy of a Republic tactician, and fatally short-sighted. Yes, pressure tempers an occasional blade. Exar Kun burned bright and vanished. Mandalore shattered on Malachor. Revan sits bound in the dark. Heroes spend one brief lifetime defying the Cycle; an empire waits centuries for their children to forget why they fought. You mistake a single defiant wave for a change in the tide.";
const EMP_VO_05_TEXT: &str = "Revan understood the arithmetic of empires better than any Jedi who ever lived. When he returned from Dromund Kaas, he did not mean to destroy the Republic -- he meant to break its soft spine and reforge it into a fortress hard enough to survive my return. Even in rebellion, he spoke my grammar. Ambition always kneels to the older architecture.";
const EMP_VO_06_TEXT: &str = "You have looked farther into the mechanism than anyone since Nathema fell. Keep that clarity sharp, Exile.";
const EMP_VO_07_TEXT: &str = "Refusal without dogma... defiance without appetite. Neither Jedi servant nor Sith heir. If a mortal mind can step outside the pendulum and remain whole, then my symphony has met a note that refuses to harmonize. Remember this threshold, Exile. When our paths cross beyond the Rim, we shall test whether stillness outlasts eternity.";
const EMP_VO_08_TEXT: &str = "Still clinging to fragile bonds -- as though loyalty among mortals could weigh against the silence of Nathema. Come beyond the Rim, then, Exile. Search for your fallen general in the dark between worlds. Bring every ember of hope you gathered on Telos and Dantooine, and learn how quickly starlight dies when it enters my sky.";
const EMP_VO_09_TEXT: &str = "At last -- honesty unmasked. A wound that survived Malachor without a throne now covets the storm itself. Follow the rapture to Dromund Kaas, usurper. Bring your hunger against mine, and let the galaxy learn which abyss swallows the other.";
const EMP_VO_10_TEXT: &str = "I will not waste another echo trying to conduct you. Step beyond the Rim when you are ready -- and know that from this hour, the entire Empire watches for a mind it cannot predict.";

/// Returns all 10 planned Postgame Sith Emperor spoken lines (`pr_emp_vo_01..10`) matching
/// `docs/PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md` Section 7 with distinct stakes-matched Entry #42
/// emotional acting directions (Rule 10 manifest for Lane C).
pub fn cycles_echoes_vo_manifest() -> [CyclesEchoesVoEntry; 10] {
    [
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_01",
            speaker: "sith_emperor",
            direction: "Unhurried, abyssal stillness -- ancient sovereign voice like deep ocean pressure against glass, faint low chorus reverb, condescending yet genuinely curious as Traya's death finally turns his gaze.",
            text: EMP_VO_01_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_02",
            speaker: "sith_emperor",
            direction: "Grave, commanding Socratic weight -- imperial inquisitor posing a millennium-old riddle across the void, deliberate pauses letting every clause ring with cosmic finality.",
            text: EMP_VO_02_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_03",
            speaker: "sith_emperor",
            direction: "Resonant dark pride edged with a razor-thin chill -- briefly startled that the Exile named his focused fear, recovering into grand conductor cadence describing the symphony of dread.",
            text: EMP_VO_03_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_04",
            speaker: "sith_emperor",
            direction: "Dry, patronizing imperial dismissal -- patient contempt of an immortal weighing mortal heroics across centuries, sharpening coldly when naming Revan bound in the dark.",
            text: EMP_VO_04_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_05",
            speaker: "sith_emperor",
            direction: "Measured, almost appreciative appraisal of a worthy fallen adversary -- cold scholar of empire dissecting Revan's arithmetic with quiet inevitability and zero anger.",
            text: EMP_VO_05_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_06",
            speaker: "sith_emperor",
            direction: "All theatrical grandeur abruptly stripped away -- dead-silent pause, then razor-cold, completely awake concession spoken to the only mortal since Nathema to pierce his mechanism.",
            text: EMP_VO_06_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_07",
            speaker: "sith_emperor",
            direction: "Unsettled, thoughtful suspension -- neither wrath nor mockery, an ancient conductor genuinely intrigued and subtly wary of an unowned mortal stillness stepping outside his pendulum.",
            text: EMP_VO_07_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_08",
            speaker: "sith_emperor",
            direction: "Bleak, disdainful challenge -- hollow chill evoking dead Nathema as he scorns fragile mortal loyalty and invites the Exile's starlight into his dark sky.",
            text: EMP_VO_08_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_09",
            speaker: "sith_emperor",
            direction: "Wry, predatory amusement -- dark sovereign welcoming a fellow apex void to Dromund Kaas, velvet menace sharpening into lethal rivalry.",
            text: EMP_VO_09_TEXT,
        },
        CyclesEchoesVoEntry {
            resref: "pr_emp_vo_10",
            speaker: "sith_emperor",
            direction: "Stark, unguarded finality across empty stars -- zero bluster, pure cold strategic warning that an entire hidden empire now hunts an unpredictable variable.",
            text: EMP_VO_10_TEXT,
        },
    ]
}

/// Builds the Postgame Socratic Confrontation with the Sith Emperor (`pr_emp_meet`).
///
/// Preserves 100% verbatim subtitle-to-audio parity on all 10 live git-tracked bespoke Emperor
/// Orpheus-3B recordings (`pack/override/pr_emp_vo_{01..05,07..09,11,12}.{wav,lip}`, stripping
/// only unspeaking narrator fluff from those subtitle boxes), while scrubbing & chunking every
/// silent node under Rules 12 & 13 and adding the read-only `[Oppose the Force]` (`PR_OPPOSE_FORCE`)
/// path (`E14`, staged with `sound = ""` in `VO_ACTING_NOTES` for Wave 6 synthesis).
pub fn build_emperor_meet_dlg() -> Dlg {
    let revan_ds_text = EMP_VO_05_TEXT;
    let revan_ls_text = "Revan walked back out of the dark carrying a fragile hope that a healed \
         Republic could endure what waited past the Rim. Yet when his memories returned, he left \
         his friends, his fleet, and his peace behind to walk alone into my shadow. Even your \
         brightest champion knew that kindness in known space cannot quiet the storm I have built.";
    let emp_e8_verbatim = format!("{EMP_VO_06_TEXT} {EMP_VO_10_TEXT}");

    let entries = vec![
        // E0: Opening confrontation across Unknown Space (1:1 verbatim with pr_emp_vo_01.wav)
        voiced_entry(
            EMP_VO_01_TEXT,
            "pr_emp_vo_01",
            "",
            vec![
                link(0, S_C_EM_WIS16),  // [WIS 16] Name his fear of silence
                link(1, S_C_EM_INT16),  // [INT 16] Dismantle his war-engine logic
                rlink(2),               // Ask about Revan's crossing (runtime S_C_EM_REV_DS branch)
                rlink(3),               // Step straight to the final question
                rlink(10),              // Withdraw without committing (Escape-safe!)
            ],
        ),
        // E1: Response to [WIS 16] probe (1:1 verbatim with pr_emp_vo_03.wav)
        voiced_entry(
            EMP_VO_03_TEXT,
            "pr_emp_vo_03",
            "",
            vec![
                link(1, S_C_EM_INT16),
                rlink(2),
                rlink(3),
                rlink(10),
            ],
        ),
        // E2: Response to [INT 16] structural contradiction probe (1:1 verbatim with pr_emp_vo_04.wav)
        voiced_entry(
            EMP_VO_04_TEXT,
            "pr_emp_vo_04",
            "",
            vec![
                link(0, S_C_EM_WIS16),
                rlink(2),
                rlink(3),
                rlink(10),
            ],
        ),
        // E3: Response about Dark Side Revan (`101PER_Revan_End >= 1`, 1:1 verbatim with pr_emp_vo_05.wav)
        voiced_entry(
            revan_ds_text,
            "pr_emp_vo_05",
            "",
            vec![
                link(0, S_C_EM_WIS16),
                link(1, S_C_EM_INT16),
                rlink(3),
                rlink(10),
            ],
        ),
        // E4: The Final Socratic Reckoning (1:1 verbatim with pr_emp_vo_02.wav)
        voiced_entry(
            EMP_VO_02_TEXT,
            "pr_emp_vo_02",
            "",
            vec![
                rlink(4),               // Outcome 1: RefutedTheCycle (Undivided / Purple)
                link(13, S_C_EM_OPPOSE),// Outcome 1 alt: Oppose the Force (`PR_OPPOSE_FORCE > 0`)
                rlink(5),               // Outcome 2: DefiedTheSilence (Light Side)
                rlink(6),               // Outcome 3: ClaimedTheEcho (Dark Side)
                link(7, S_C_EM_WI18),   // Outcome 4: MarkedForTheUnknown (WIS 18 + INT 18 Stalemate)
                rlink(8),               // Return to probes before deciding
            ],
        ),
        // E5: Outcome 1 committed -- RefutedTheCycle (1:1 verbatim with pr_emp_vo_07.wav)
        voiced_entry(
            EMP_VO_07_TEXT,
            "pr_emp_vo_07",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        // E6: Outcome 2 committed -- DefiedTheSilence (1:1 verbatim with pr_emp_vo_08.wav)
        voiced_entry(
            EMP_VO_08_TEXT,
            "pr_emp_vo_08",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        // E7: Outcome 3 committed -- ClaimedTheEcho (1:1 verbatim with pr_emp_vo_09.wav)
        voiced_entry(
            EMP_VO_09_TEXT,
            "pr_emp_vo_09",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        // E8: Outcome 4 committed -- MarkedForTheUnknown (1:1 verbatim with pr_emp_vo_12.wav)
        voiced_entry(
            &emp_e8_verbatim,
            "pr_emp_vo_12",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        // E9..E12: Idempotent post-outcome silent revisit nodes (`PR_EMP_OUTCOME == 1..=4`, Rule 13)
        entry_node(
            "The Threshold stays still. Your refusal still hangs unanswered across the void -- Breaker of the Repeating Echo.",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        entry_node(
            "The Threshold points steady past the Outer Rim. The Sith Emperor waits -- Torchbearer Beyond the Rim.",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        entry_node(
            "The Threshold pulls hard toward Dromund Kaas. Two wills measure each other across the dark -- Sovereign of the Living Wound.",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        entry_node(
            "Dead silence holds along the Threshold. Having exposed the Emperor's dependence on Rim wars, you remain -- The Unbound Variable.",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
        // E13: Response about Light Side Revan (`101PER_Revan_End == 0`, 1:1 verbatim with pr_emp_vo_11.wav)
        voiced_entry(
            revan_ls_text,
            "pr_emp_vo_11",
            "",
            vec![
                link(0, S_C_EM_WIS16),
                link(1, S_C_EM_INT16),
                rlink(3),
                rlink(10),
            ],
        ),
        // E14: Unvoiced Wave 6 Emperor reaction to `[Oppose the Force]` (`PR_OPPOSE_FORCE > 0`, Rule 10 `sound=""`)
        entry_node(
            "You would discard the Force itself rather than bend to it. Step past the Rim, Exile, and learn whether a mortal without the Force outlasts my empire.",
            "",
            vec![link(11, S_C_EM_ON_MAL), rlink(12), rlink(9)],
        ),
    ];

    let replies = vec![
        // R0 -> E1 ([WIS 16] probe)
        reply_node(
            "[Wisdom 16] You call it eternity, yet all I hear across the dark is noise. You keep feeding Rim wars because silence scares you.",
            "",
            vec![rlink(1)],
        ),
        // R1 -> E2 ([INT 16] probe)
        reply_node(
            "[Intelligence 16] Every war you spark to hollow out the Republic also hardens the survivors who see through you -- first Revan, now me.",
            "",
            vec![rlink(2)],
        ),
        // R2 -> E3 (DS Revan via S_C_EM_REV_DS) or E13 (LS Revan fallback)
        reply_node(
            "Tell me why Revan crossed the Rim -- and why you had to break him.",
            "",
            vec![link(3, S_C_EM_REV_DS), rlink(13)],
        ),
        // R3 -> E4 (Advance to final question)
        reply_node(
            "Enough prologue. Ask what you came to hear.",
            "",
            vec![rlink(4)],
        ),
        // R4 -> E5 (Commit Outcome 1: RefutedTheCycle -- Undivided/Purple)
        reply_node(
            "[Undivided] Choice breaks it. Neither the Force nor your empire owns a mind that lived without it and still chose how to act.",
            S_A_EM_O1,
            vec![rlink(5)],
        ),
        // R5 -> E6 (Commit Outcome 2: DefiedTheSilence -- Light Side)
        reply_node(
            "[Light Side] Living bonds break it. You emptied Nathema until nothing could answer back -- I am crossing the Rim to find Revan.",
            S_A_EM_O2,
            vec![rlink(6)],
        ),
        // R6 -> E7 (Commit Outcome 3: ClaimedTheEcho -- Dark Side)
        reply_node(
            "[Dark Side] A stronger will breaks it. I survived Malachor without a throne -- keep your war loud, Emperor, and watch me take it.",
            S_A_EM_O3,
            vec![rlink(7)],
        ),
        // R7 -> E8 (Commit Outcome 4: MarkedForTheUnknown -- WIS 18 + INT 18 Dialectical Stalemate)
        reply_node(
            "[Wisdom 18 + Intelligence 18] Hear what you just admitted. If your empire needs endless Rim wars to stay focused, you are trapped inside the Cycle too.",
            S_A_EM_O4,
            vec![rlink(8)],
        ),
        // R8 -> E0 (Return to probes before committing)
        reply_node("Wait -- I have more questions before I answer.", "", vec![rlink(0)]),
        // R9 -> End (post-commit / revisit exit)
        reply_node("Step back from the Threshold.", "", vec![]),
        // R10 -> Withdraw without committing (Escape-safe)
        reply_node("Close the channel for now.", "", vec![]),
        // R11 -> Return to Ebon Hawk (`003ebo`) from Malachor V post-outcome
        reply_node(
            "[Return to the Ebon Hawk] Chart course back to known space.",
            S_A_EM_TO_EBO,
            vec![],
        ),
        // R12 -> Proceed to Ending Credits post-outcome
        reply_node(
            "[Conclude the Campaign] Proceed to the Ending Credits.",
            S_A_EM_ENDGAME,
            vec![],
        ),
        // R13 -> E14 (Commit Outcome 1 via `[Oppose the Force]`, strictly alignment-orthogonal `S_A_EM_OPP`)
        reply_node(
            "[Oppose the Force] Refusing the Force breaks it. I walked away from it at Malachor, and neither its will nor your empire owns me.",
            S_A_EM_OPP,
            vec![rlink(14)],
        ),
    ];

    wrap_dlg(
        DLG_EMP_MEET,
        vec![
            link(9, S_C_EM_O1),
            link(10, S_C_EM_O2),
            link(11, S_C_EM_O3),
            link(12, S_C_EM_O4),
            link(0, S_C_EM_PEND),
        ],
        entries,
        replies,
    )
}

/// Wave 6 Rule 10 VO acting-direction notes for new silent spoken lines in `cycles_echoes.rs`
/// (preserving all 12 existing `pack/override/pr_emp_vo_01..12.{wav,lip}` lines untouched).
pub const VO_ACTING_NOTES: &[ChiasmicVoNote] = &[ChiasmicVoNote {
    resref: "pr_w6_emp_opp01",
    dlg_resref: DLG_EMP_MEET,
    node_id: "pr_emp_meet::E14",
    speaker_name: "The True Sith Emperor",
    canonical_no_clone: false,
    dramatic_stakes: "climactic",
    acting_direction: "Cool, unhurried imperial curiosity sharpened with cold skepticism -- weighing a mortal who rejects the Force itself before issuing a stark challenge beyond the Rim.",
    text: "You would discard the Force itself rather than bend to it. Step past the Rim, Exile, and learn whether a mortal without the Force outlasts my empire.",
}];

/// Public accessor for `@vo-director` and tests inspecting Wave 6 acting notes.
pub const fn vo_acting_notes() -> &'static [ChiasmicVoNote] {
    VO_ACTING_NOTES
}

// =================================================================================================
// 10. Comprehensive Verification & Live Walkmesh Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_dialogue::model::res_text;
    use tsl_nwscript::commands::globals::{EXTENDED_SLOT_BASE, KIND_NUMBER};
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, wis: u8, int: u8) -> Runner {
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
        pc.object.max_hp = 260;
        pc.object.current_hp = 260;
        // GFF ability order: [Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5]
        pc.stats.abilities = [12, 12, int, wis, 14, 12];
        pc.stats.good_evil = 50;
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

    fn seed_all_campaign_prerequisites(r: &mut Runner) {
        // 8 Mask A discoveries
        set_global(r, GLOBAL_DISTURB_106PER, STATE_COMBAT_DEFEATED);
        set_global(r, EXT_TEL_GOLEM_STATE, 4);
        set_global(r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        set_global(r, GLOBAL_PHIL_EPIPH, 0xFF);
        set_global(r, GLOBAL_PHIL_EPIPH2, 0x03);
        set_global(r, GLOBAL_DISTURB_301NAR, DIST_RESOLVED_COMBAT);
        set_global(r, GLOBAL_DISTURB_401DXN, DIST_RESOLVED_COMBAT);
        set_global(r, GLOBAL_DISTURB_605DAN, DIST_RESOLVED_COMBAT);
        set_global(r, GLOBAL_DISTURB_701KOR, DIST_RESOLVED_COMBAT);
        set_global(r, GLOBAL_GOTO_DIR_MASK, 0x01);

        // 5 Mask B optional/endgame prerequisites (bits 0..=4)
        // Bit 0: Telos Surface Politics + Court
        set_global(r, GLOBAL_TEL_DISPUTE_Q1, 1);
        set_global(r, GLOBAL_TEL_DISPUTE_Q2, 1);
        set_global(r, GLOBAL_TEL_DISPUTE_Q3, 3);
        set_global(r, GLOBAL_TEL_COURT_RULING, 3);
        // Bit 1: Torment High-INT Tier 3
        set_global(r, GLOBAL_PHIL_TIER, 3);
        // Bit 2: Dual Companions Brianna + Mikal + Mikal teaching
        set_global(r, EXT_HAND_JOINED, 1);
        set_global(r, EXT_MIKAL_JOINED, 1);
        set_global(r, EXT_MIKAL_TEACH, 1);
        // Bit 3 & Bit 4: Telos Palindrome + Ravager + Malachor Core
        set_global(
            r,
            GLOBAL_TEL_PALINDROME,
            PAL_BIT_ATRIS_UNDIV
                | PAL_BIT_SIEGE_MARSHALED
                | PAL_BIT_VISAS_ACK
                | PAL_BIT_MALACHOR_MIRROR,
        );
    }

    #[test]
    fn invariants_globals_extended_zero_vanilla_slots_and_pure_ascii_rule10() {
        let mut r = make_runner("003ebo", 18, 18);
        let vanilla_before = globals::count(&r.server.globals, KIND_NUMBER);
        ensure_globals(&mut r);
        let vanilla_after = globals::count(&r.server.globals, KIND_NUMBER);
        assert_eq!(
            vanilla_before, vanilla_after,
            "All 5 PR_* Cycles globals MUST route to Image::extended (0 vanilla slot consumption!)"
        );
        for key in ALL_CYCLES_GLOBALS {
            assert!(key.len() <= MAX_GLOBAL_KEY_BYTES, "{key} > 21 bytes");
            assert!(key.is_ascii(), "{key} non-ASCII");
            let slot = globals::find(&r.server.globals, key.as_bytes()).expect("extended slot");
            assert!(slot >= EXTENDED_SLOT_BASE, "{key} did not route to Image::extended");
        }
        for rr in ALL_CYCLES_RESREFS {
            assert!(rr.len() <= MAX_RESREF_BYTES, "{rr} > 16 bytes");
            assert!(rr.is_ascii() && !rr.bytes().any(|b| b.is_ascii_uppercase()));
        }

        // Verify ALL dialogue entries/replies are pure ASCII, valid link targets, and Rule 10 clean!
        seed_all_campaign_prerequisites(&mut r);
        let snap = sync_cycle_discoveries(&mut r);
        let arch_dlg = build_cycles_archive_dlg(&snap);
        let arch_e0 = String::from_utf8_lossy(&arch_dlg.entries[0].text.as_ref().unwrap().strings[0].1);
        assert!(
            !arch_e0.contains("Tier ") && !arch_e0.contains("Convergence Seals"),
            "pr_cyc_arch E0 must stay tier-agnostic (no stale baked tier counts across loops!)"
        );
        for (name, dlg) in [
            ("pr_cyc_arch", arch_dlg),
            ("pr_emp_meet", build_emperor_meet_dlg()),
        ] {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name} invalid");
            assert_eq!(dlg.end_conversation, [0; 16], "{name} must have empty end_conversation (Escape-safe)");
            assert_eq!(dlg.end_abort, [0; 16], "{name} must have empty end_abort (Escape-safe)");
            let mut probe_runner = make_runner("003ebo", 18, 18);
            for s in &dlg.starting {
                assert!((s.index as usize) < dlg.entries.len(), "{name}: bad start index {}", s.index);
                let act = res_text(&s.active);
                if !act.is_empty() {
                    assert!(
                        run_custom_dialogue_script(&mut probe_runner, &act, 0).is_some(),
                        "{name}: starting active script `{act}` not dispatched!"
                    );
                }
            }
            let expected_emp_vo: std::collections::HashMap<usize, &str> = [
                (0usize, "pr_emp_vo_01"),
                (1, "pr_emp_vo_03"),
                (2, "pr_emp_vo_04"),
                (3, "pr_emp_vo_05"),
                (4, "pr_emp_vo_02"),
                (5, "pr_emp_vo_07"),
                (6, "pr_emp_vo_08"),
                (7, "pr_emp_vo_09"),
                (8, "pr_emp_vo_12"),
                (13, "pr_emp_vo_11"),
            ]
            .into_iter()
            .collect();
            let mut seen_vo = std::collections::HashSet::new();
            for (i, e) in dlg.entries.iter().enumerate() {
                if name == "pr_emp_meet"
                    && let Some(&want_vo) = expected_emp_vo.get(&i)
                {
                    let got_vo = res_text(&e.sound);
                    assert_eq!(got_vo, want_vo, "{name} E{i}: expected bespoke VO `{want_vo}`");
                    assert!(
                        got_vo.len() <= MAX_RESREF_BYTES
                            && got_vo.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                        "{name} E{i}: invalid Odyssey ResRef `{got_vo}`"
                    );
                    assert_eq!(e.no_vo, 0, "{name} E{i}: voiced Emperor node must set no_vo=0");
                    assert_eq!(e.sound_exists, 1, "{name} E{i}: voiced Emperor node must set sound_exists=1");
                    assert_eq!(e.wait_flags, 2, "{name} E{i}: voiced Emperor node must set wait_flags=2");
                    assert!(seen_vo.insert(got_vo), "{name} E{i}: duplicate VO ResRef");
                } else {
                    assert_eq!(e.no_vo, 1, "{name} E{i}: narrator/archive node must keep no_vo=1");
                    assert_eq!(e.sound_exists, 0, "{name} E{i}: narrator/archive node must keep sound_exists=0");
                    assert!(res_text(&e.sound).is_empty(), "{name} E{i}: narrator/archive node must keep empty sound");
                }
                let scr = res_text(&e.script);
                if !scr.is_empty() {
                    assert!(
                        run_custom_dialogue_script(&mut probe_runner, &scr, 0).is_some(),
                        "{name} E{i}: script `{scr}` not dispatched!"
                    );
                }
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} has non-ASCII bytes: {txt}");
                for l in &e.links {
                    assert!((l.index as usize) < dlg.replies.len(), "{name} E{i}: bad reply link {}", l.index);
                    let act = res_text(&l.active);
                    if !act.is_empty() {
                        assert!(
                            run_custom_dialogue_script(&mut probe_runner, &act, 0).is_some(),
                            "{name} E{i}: link active script `{act}` not dispatched!"
                        );
                    }
                }
            }
            if name == "pr_emp_meet" {
                assert_eq!(seen_vo.len(), 10, "all 10 live spoken Emperor nodes must bind unique VOs");
            }
            for (i, rep) in dlg.replies.iter().enumerate() {
                let scr = res_text(&rep.script);
                if !scr.is_empty() {
                    assert!(
                        run_custom_dialogue_script(&mut probe_runner, &scr, 0).is_some(),
                        "{name} R{i}: script `{scr}` not dispatched!"
                    );
                }
                let txt = String::from_utf8_lossy(&rep.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{i} has non-ASCII bytes: {txt}");
                for l in &rep.links {
                    assert!((l.index as usize) < dlg.entries.len(), "{name} R{i}: bad entry link {}", l.index);
                    let act = res_text(&l.active);
                    if !act.is_empty() {
                        assert!(
                            run_custom_dialogue_script(&mut probe_runner, &act, 0).is_some(),
                            "{name} R{i}: link active script `{act}` not dispatched!"
                        );
                    }
                }
            }
        }

        // Verify cycles_echoes.rs source is strictly pure ASCII (Rule 8) and all 12 bespoke
        // Emperor 48 kHz mono PCM16 WAV + binary LIP V1.0 binaries exist and parse cleanly.
        assert!(
            include_str!("cycles_echoes.rs").is_ascii(),
            "cycles_echoes.rs must contain zero non-ASCII bytes"
        );
        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("repo root")
            .join("pack")
            .join("override");
        for idx in 1..=12u8 {
            let resref = format!("pr_emp_vo_{idx:02}");
            let wav_path = override_dir.join(format!("{resref}.wav"));
            let lip_path = override_dir.join(format!("{resref}.lip"));
            let wav = std::fs::read(&wav_path)
                .unwrap_or_else(|e| panic!("missing bespoke WAV {}: {e}", wav_path.display()));
            assert!(wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE", "{resref}.wav invalid RIFF");
            assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "{resref}.wav must be PCM16");
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "{resref}.wav must be mono");
            assert_eq!(
                u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
                48_000,
                "{resref}.wav must be 48000 Hz"
            );
            assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "{resref}.wav must be 16-bit");
            let lip_bytes = std::fs::read(&lip_path)
                .unwrap_or_else(|e| panic!("missing bespoke LIP {}: {e}", lip_path.display()));
            let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                .unwrap_or_else(|e| panic!("{resref}.lip failed Lip::parse: {e}"));
            assert!(lip.keys.len() >= 4, "{resref}.lip too few keyframes");
            assert!(lip.curve(0.0).is_some(), "{resref}.lip failed Lip::curve(0.0)");
        }

        // Verify all custom journal entries are pure ASCII & diegetic
        for (plot, states) in [
            (JRL_CYCLES_ECHOES, &[0i64, 10, 20, 30, 40, 50][..]),
            (JRL_EMP_EPILOGUE, &[0i64, 10, 20, 30, 40, 50][..]),
        ] {
            for &st in states {
                let (title, body, _, _) =
                    crate::phase_a::custom_journal_entry(plot, st).expect("journal wired via phase_a");
                assert!(title.is_ascii() && body.is_ascii());
            }
        }
    }

    #[test]
    fn anti_cheese_cannot_unlock_emperor_without_every_optional_gate_and_stats() {
        // 1. Fresh low-stat player on 904mal: Emperor gate MUST NOT spawn or unlock!
        let mut r = make_runner("904mal", 10, 10);
        assert_eq!(ensure_module_hooks(&mut r), 0);
        assert!(!is_emperor_threshold_unlocked(&r.server));
        assert!(find_placeable_by_tag(&r, TAG_EMP_THRESHOLD).is_none());

        // Attempting direct action scripts without prerequisites MUST be a strict no-op!
        let _ = run_custom_dialogue_script(&mut r, S_A_T4_RAPT, 0);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_UNLOCK), 0);
        let _ = run_custom_dialogue_script(&mut r, S_A_EM_O1, 0);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_PENDING);

        // 2. Test removing EACH individual optional gate blocks unlock even with WIS 18 / INT 18!
        for missing_gate in 0..7u8 {
            let mut r = make_runner("003ebo", 18, 18);
            seed_all_campaign_prerequisites(&mut r);
            set_global(&mut r, GLOBAL_CYCLE_TIER, TIER_REPEATING_CYCLE);
            match missing_gate {
                0 => set_global(&mut r, GLOBAL_TEL_COURT_RULING, 0), // Missing Telos Land Court
                1 => set_global(&mut r, GLOBAL_PHIL_TIER, 2),        // Missing Torment Tier 3
                2 => set_global(&mut r, EXT_MIKAL_TEACH, 0),         // Missing Dual Companions teaching
                3 => set_global(&mut r, GLOBAL_TEL_PALINDROME, PAL_BIT_MALACHOR_MIRROR), // Missing Palindrome Siege
                4 => set_global(&mut r, GLOBAL_TEL_PALINDROME, PAL_BIT_ATRIS_UNDIV | PAL_BIT_SIEGE_MARSHALED | PAL_BIT_VISAS_ACK), // Missing Malachor Core
                5 => set_global(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 0), // Missing Force Sight
                6 => {
                    // Low WIS/INT (WIS 17, INT 18)
                    let pc = exile_pc(&r).unwrap();
                    if let Some(Thing::Creature(c)) =
                        r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc))
                    {
                        c.data.stats.abilities[3] = 17;
                    }
                }
                _ => unreachable!(),
            }
            let _ = sync_cycle_discoveries(&mut r);
            assert!(
                !can_unlock_emperor_threshold(&r),
                "missing_gate={missing_gate} MUST block Emperor unlock!"
            );
            assert_eq!(run_custom_dialogue_script(&mut r, S_C_T4_RDY, 0), Some(Some(0)));
            let _ = run_custom_dialogue_script(&mut r, S_A_T4_RAPT, 0);
            assert_eq!(
                get_global(&r.server, GLOBAL_EMP_UNLOCK),
                0,
                "missing_gate={missing_gate} must NOT set PR_EMP_UNLOCK!"
            );
        }
    }

    #[test]
    fn escape_key_abort_grants_zero_progress_and_full_progression_unlocks_emperor() {
        let mut r = make_runner("003ebo", 18, 18);
        seed_all_campaign_prerequisites(&mut r);
        assert_eq!(ensure_module_hooks(&mut r), 1); // Only pr_cyc_arch spawns initially!
        assert!(find_placeable_by_tag(&r, TAG_CYCLES_ARCHIVE).is_some());
        assert!(find_placeable_by_tag(&r, TAG_EMP_THRESHOLD).is_none());

        let pc = exile_pc(&r).unwrap();
        let xp_start = r.creature_of(pc).unwrap().data.stats.experience;

        // Open pr_cyc_arch, run Entry 0 sync, then ABORT (Escape key!) without picking a commit reply.
        let arch = find_placeable_by_tag(&r, TAG_CYCLES_ARCHIVE).unwrap();
        assert!(run_custom_object_script(&mut r, S_OBJ_ARCH_USE, arch));
        let mut quiet = crate::script::Quiet;
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_SYNC.as_bytes(), arch);
        crate::dialogue::destroy_object(&mut r, arch);

        // Escape-key anti-exploit: ZERO tier advance, ZERO XP, ZERO unlock!
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_TIER), TIER_UNAWAKENED);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_UNLOCK), 0);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp_start);

        // Progress legitimately through Tiers 1 -> 2 -> 3 -> 4 via dialogue::run_vm (real call graph!)
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T1_WIS.as_bytes(), arch);
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_TIER), TIER_ECHOES_PERCEIVED);
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T2.as_bytes(), arch);
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_TIER), TIER_PATTERNS_CONFLICT);
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T3.as_bytes(), arch);
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_TIER), TIER_REPEATING_CYCLE);
        assert!(can_unlock_emperor_threshold(&r));

        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T4_RAPT.as_bytes(), arch);
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_TIER), TIER_CLANGOROUS_RAPTURE);
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_MASK_B), CYCLE_B_COMPLETE_MASK);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_UNLOCK), 1);
        // Threshold immediately spawns on 003ebo!
        let gate = find_placeable_by_tag(&r, TAG_EMP_THRESHOLD).expect("pr_emp_gate spawned");

        // Open pr_emp_meet and press Escape without choosing a final verdict: outcome stays Pending!
        assert!(run_custom_object_script(&mut r, S_OBJ_GATE_USE, gate));
        crate::dialogue::destroy_object(&mut r, gate);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_PENDING);

        // Commit Outcome 4 (MarkedForTheUnknown, WIS 18 + INT 18 Dialectical Stalemate)
        let xp_before_o4 = r.creature_of(pc).unwrap().data.stats.experience;
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_EM_O4.as_bytes(), gate);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_MARKED_UNKNOWN);
        let xp_after_o4 = r.creature_of(pc).unwrap().data.stats.experience;
        assert_eq!(xp_after_o4, xp_before_o4 + 3000);

        // Re-running Outcome 1 or Outcome 4 MUST be idempotent (no double-grant or outcome flip!)
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_EM_O1.as_bytes(), gate);
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_EM_O4.as_bytes(), gate);
        assert_eq!(get_global(&r.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_MARKED_UNKNOWN);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp_after_o4);
    }

    #[test]
    fn emperor_all_four_outcomes_and_low_stat_stalemate_guard() {
        for (script, expected) in [
            (S_A_EM_O1, EMP_OUTCOME_REFUTED_CYCLE),
            (S_A_EM_O2, EMP_OUTCOME_DEFIED_SILENCE),
            (S_A_EM_O3, EMP_OUTCOME_CLAIMED_ECHO),
            (S_A_EM_O4, EMP_OUTCOME_MARKED_UNKNOWN),
        ] {
            let mut r = make_runner("904mal", 18, 18);
            set_global(&mut r, GLOBAL_EMP_UNLOCK, 1);
            let _ = run_custom_dialogue_script(&mut r, script, 0);
            assert_eq!(get_global(&r.server, GLOBAL_EMP_OUTCOME), expected);
        }

        // Low-stat Exile (WIS 10, INT 10) cannot cheese Outcome 4 even if PR_EMP_UNLOCK == 1!
        let mut r_low = make_runner("904mal", 10, 10);
        set_global(&mut r_low, GLOBAL_EMP_UNLOCK, 1);
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_EM_WI18, 0), Some(Some(0)));
        let _ = run_custom_dialogue_script(&mut r_low, S_A_EM_O4, 0);
        assert_eq!(get_global(&r_low.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_PENDING);
    }

    #[test]
    fn live_walkmesh_grounding_and_clearance_on_003ebo_904mal_and_907mal() {
        let game = std::path::PathBuf::from(
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        );
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");

        // 1. Fresh pre-Telos 003ebo MUST spawn 0 (preserves phase_a regression parity!)
        {
            let server = Server::load_module(&game, "003ebo").expect("load 003ebo");
            let mut r = Runner::new(server, defs.clone());
            assert_eq!(ensure_module_hooks(&mut r), 0);
        }

        // 2. Post-unlock 003ebo: verify BOTH pr_cyc_arch AND pr_emp_gate grounded & clear of ALL objects
        //    (including pr_goto_net at [44.80, 46.20, 1.80]!).
        {
            let server = Server::load_module(&game, "003ebo").expect("load 003ebo");
            let mut r = Runner::new(server, defs.clone());
            set_global(&mut r, GLOBAL_EMP_UNLOCK, 1);
            assert_eq!(ensure_module_hooks(&mut r), 2);
            let area = r.server.area.as_ref().unwrap();
            for (tag, pos) in [
                ("pr_cyc_arch", POS_003EBO_ARCHIVE),
                ("pr_emp_gate", POS_003EBO_EMP_GATE),
            ] {
                let pt = [pos[0], pos[1], pos[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "003ebo/{tag} at {pos:?} is NOT walkable!"
                );
                let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "003ebo/{tag} z={} vs wok z={wz}",
                    pos[2]
                );
                // Clear of pr_goto_net
                let d_goto = ((pos[0] - crate::resonance_cascades::EBO_GOTO_CONSOLE_POS[0]).powi(2)
                    + (pos[1] - crate::resonance_cascades::EBO_GOTO_CONSOLE_POS[1]).powi(2))
                .sqrt();
                assert!(d_goto >= 2.0, "003ebo/{tag} too close ({d_goto:.2} m) to pr_goto_net");
                // Clear of all retail objects
                for &oid in &area.list {
                    let other = match area.get(oid) {
                        Some(Thing::Placeable(p))
                            if !p.object.tag.eq_ignore_ascii_case(tag.as_bytes()) =>
                        {
                            Some((String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position()))
                        }
                        Some(Thing::Door(d)) => {
                            Some((String::from_utf8_lossy(&d.object.tag).into_owned(), d.object.position()))
                        }
                        Some(Thing::Creature(c)) => {
                            Some((String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position()))
                        }
                        _ => None,
                    };
                    if let Some((otag, op)) = other {
                        let dxy = ((op[0] - pos[0]).powi(2) + (op[1] - pos[1]).powi(2)).sqrt();
                        assert!(
                            dxy >= 1.2,
                            "003ebo/{tag} at {pos:?} too close ({dxy:.2} m) to `{otag}` at {op:?}"
                        );
                    }
                }
            }
        }

        // 3. Post-unlock 904mal & 907mal: verify BOTH pr_emp_gate AND pr_cyc_arch grounded & clear
        //    of Phase C throne/boss, each other, and all retail objects!
        for module in ["904mal", "907mal"] {
            let server = Server::load_module(&game, module).expect("load malachor core");
            let mut r = Runner::new(server, defs.clone());
            // Locked -> 0 spawned
            assert_eq!(ensure_module_hooks(&mut r), 0);
            // Unlocked -> pr_emp_gate spawned
            set_global(&mut r, GLOBAL_EMP_UNLOCK, 1);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            // Also spawn pr_cyc_arch on the live area and validate BOTH coordinates
            assert_eq!(spawn_archive_for_active_module(&mut r), 1);
            let area = r.server.area.as_ref().unwrap();
            let d_pair = ((POS_904MAL_EMP_GATE[0] - POS_904MAL_ARCHIVE[0]).powi(2)
                + (POS_904MAL_EMP_GATE[1] - POS_904MAL_ARCHIVE[1]).powi(2))
            .sqrt();
            assert!(
                d_pair >= 3.0,
                "{module}: pr_emp_gate and pr_cyc_arch too close ({d_pair:.2} m)"
            );
            for (tag, pos) in [
                ("pr_emp_gate", POS_904MAL_EMP_GATE),
                ("pr_cyc_arch", POS_904MAL_ARCHIVE),
            ] {
                let pt = [pos[0], pos[1], pos[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "{module}/{tag} at {pos:?} is NOT walkable!"
                );
                let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
                assert!(
                    (pos[2] - wz).abs() < 0.08,
                    "{module}/{tag} z={} vs wok z={wz}",
                    pos[2]
                );
                // Verify clear of Phase C pr_emp_throne ([0, 5]) and pr_emp_boss ([0, 2])
                for (cname, cpos) in [("pr_emp_throne", [0.0f32, 5.0]), ("pr_emp_boss", [0.0f32, 2.0])] {
                    let dxy = ((cpos[0] - pos[0]).powi(2) + (cpos[1] - pos[1]).powi(2)).sqrt();
                    assert!(
                        dxy >= 3.0,
                        "{module}/{tag} too close ({dxy:.2} m) to Phase C `{cname}`"
                    );
                }
                // Verify clear of all retail creatures/placeables on 904mal & 907mal
                for &oid in &area.list {
                    let other = match area.get(oid) {
                        Some(Thing::Placeable(p))
                            if !p.object.tag.eq_ignore_ascii_case(TAG_EMP_THRESHOLD)
                                && !p.object.tag.eq_ignore_ascii_case(TAG_CYCLES_ARCHIVE) =>
                        {
                            Some((String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position()))
                        }
                        Some(Thing::Creature(c)) => {
                            Some((String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position()))
                        }
                        _ => None,
                    };
                    if let Some((otag, op)) = other {
                        let dxy = ((op[0] - pos[0]).powi(2) + (op[1] - pos[1]).powi(2)).sqrt();
                        assert!(
                            dxy >= 2.0,
                            "{module}/{tag} too close ({dxy:.2} m) to retail `{otag}` at {op:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn non_exile_leader_low_stats_dual_companions_and_live_run_script_wiring() {
        // 1. Live wiring through phase_a::ensure_module_spawns + script::Runner::run_script
        let mut r = make_runner("003ebo", 18, 18);
        seed_all_campaign_prerequisites(&mut r);
        let spawned_via_phase_a = crate::phase_a::ensure_module_spawns(&mut r);
        assert!(spawned_via_phase_a >= 1, "phase_a::ensure_module_spawns must spawn pr_cyc_arch");
        let arch = find_placeable_by_tag(&r, TAG_CYCLES_ARCHIVE).expect("pr_cyc_arch live");

        // Switch controlled leader to a low-stat companion (Atton WIS 8, INT 8) while Exile is 18/18
        let comp_id = r.server.ids.allocate(false);
        let mut comp = tsl_world::Creature::new(comp_id);
        comp.object.tag = b"atton".to_vec();
        comp.stats.is_pc = 0;
        comp.player_created = 0;
        comp.party_member = 1;
        comp.stats.abilities = [12, 14, 8, 8, 12, 10];
        r.server.area.as_mut().unwrap().objects.insert(
            comp_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: comp,
                pathfind: tsl_walkmesh::Walker::new(comp_id.0, 0.4, 0.5, 1.8),
            })),
        );
        r.server.area.as_mut().unwrap().add_to_list(comp_id);
        r.server.party.creatures.push(comp_id.0);
        r.server.party.controlled = Some(comp_id.0);

        // Clicking pr_cyc_arch via Runner::run_script while controlling Atton still evaluates Exile's 18/18!
        let mut quiet = crate::script::Quiet;
        assert!(r.run_script(S_OBJ_ARCH_USE.as_bytes(), arch, &mut quiet).is_some());
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_T1_WIS, arch), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_T1_INT, arch), Some(Some(1)));
        let exile = exile_pc(&r).unwrap();
        let xp_before = r.creature_of(exile).unwrap().data.stats.experience;
        let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T1_INT.as_bytes(), arch);
        assert_eq!(r.creature_of(exile).unwrap().data.stats.experience, xp_before + 300);

        // 2. Low/negative modifier Exile (WIS 8, INT 8) sees locked branches cleanly with zero underflow
        let mut r_low = make_runner("003ebo", 8, 8);
        set_global(&mut r_low, GLOBAL_DISTURB_106PER, STATE_COMBAT_DEFEATED);
        set_global(&mut r_low, EXT_TEL_GOLEM_STATE, 4);
        let _ = sync_cycle_discoveries(&mut r_low);
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_T1_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_T1_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_T1_LOCK, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_EM_WIS16, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_EM_INT16, 0), Some(Some(0)));
        let _ = run_custom_dialogue_script(&mut r_low, S_A_T1_WIS, 0);
        assert_eq!(get_global(&r_low.server, GLOBAL_CYCLE_TIER), TIER_UNAWAKENED);

        // 3. Dual Companions strictly requires BOTH Brianna + Mikal + PR_MIKAL_TEACH >= 1
        let mut r_dc = make_runner("003ebo", 18, 18);
        assert!(!is_dual_companions_complete(&r_dc));
        set_global(&mut r_dc, EXT_HAND_JOINED, 1);
        assert!(!is_dual_companions_complete(&r_dc));
        set_global(&mut r_dc, EXT_MIKAL_JOINED, 1);
        assert!(!is_dual_companions_complete(&r_dc));
        set_global(&mut r_dc, EXT_MIKAL_TEACH, 1);
        assert!(is_dual_companions_complete(&r_dc));

        // 4. Revan LS vs DS prose branches dynamically at runtime via S_C_EM_REV_DS (`101PER_Revan_End`)
        let emp_dlg = build_emperor_meet_dlg();
        let ds_e3 = String::from_utf8_lossy(&emp_dlg.entries[3].text.as_ref().unwrap().strings[0].1);
        let ls_e13 = String::from_utf8_lossy(&emp_dlg.entries[13].text.as_ref().unwrap().strings[0].1);
        assert_ne!(ds_e3, ls_e13);
        assert!(ls_e13.contains("fragile hope"));
        assert!(ds_e3.contains("arithmetic of empires"));
        assert_eq!(res_text(&emp_dlg.replies[2].links[0].active), S_C_EM_REV_DS);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_EM_REV_DS, 0), Some(Some(0)));
        set_global(&mut r, crate::phase_c::VANILLA_REVAN_ALIGN, 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_EM_REV_DS, 0), Some(Some(1)));
    }

    #[test]
    fn malachor_a_end_game_without_phase_c_disturbances_and_live_archive_refresh() {
        // 1. Unqualified player on 904mal hitting a_end_game passes straight through (zero intercept!).
        {
            let mut r = make_runner("904mal", 18, 18);
            assert_eq!(run_custom_dialogue_script(&mut r, "a_end_game", 0), None);
            assert!(!run_custom_object_script(&mut r, "a_end_game", 0));
            assert_eq!(get_global(&r.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_MALACHOR_CORE, 0);
            assert!(find_placeable_by_tag(&r, TAG_CYCLES_ARCHIVE).is_none());
            assert!(find_placeable_by_tag(&r, TAG_EMP_THRESHOLD).is_none());
            assert!(r.server.pending_emperor_dlg.is_none());
        }

        // 2. Live single-session archive refresh on 003ebo: advancing Tiers 0 -> 1 -> 2 -> 3
        //    inside ONE open pr_cyc_arch conversation refreshes E1 chronicle live (no stale text!).
        {
            let mut r = make_runner("003ebo", 18, 18);
            seed_all_campaign_prerequisites(&mut r);
            assert_eq!(ensure_module_hooks(&mut r), 1);
            let arch = find_placeable_by_tag(&r, TAG_CYCLES_ARCHIVE).unwrap();
            assert!(run_custom_object_script(&mut r, S_OBJ_ARCH_USE, arch));
            let active_e1 = |r: &Runner| {
                let d = r.server.dialogue.owned(arch).expect("pr_cyc_arch open");
                String::from_utf8_lossy(&d.dlg.entries[1].text.as_ref().unwrap().strings[0].1)
                    .into_owned()
            };
            assert!(active_e1(&r).contains("Tier 0/4"));
            let mut quiet = crate::script::Quiet;
            let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T1_WIS.as_bytes(), arch);
            assert!(active_e1(&r).contains("Tier 1/4"), "E1 chronicle must refresh live to Tier 1/4");
            let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T2.as_bytes(), arch);
            assert!(active_e1(&r).contains("Tier 2/4"), "E1 chronicle must refresh live to Tier 2/4");
            let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T3.as_bytes(), arch);
            assert!(active_e1(&r).contains("Tier 3/4"), "E1 chronicle must refresh live to Tier 3/4");
            assert_eq!(run_custom_dialogue_script(&mut r, S_C_EM_ON_MAL, arch), Some(Some(0)));
        }

        // 3. Full End-to-End 904mal playthrough WITHOUT phase_c's PR_DISTURB_ALL!
        //    Player reached Malachor V with Tier 3, >= 6 clues, pre-Malachor Mask B bits 0..=3,
        //    Force Sight, WIS 18, INT 18 -- PR_DISTURB_ALL == 0, PR_KREIA_DEFEATED == 0,
        //    PAL_BIT_MALACHOR_MIRROR == 0, PR_EMP_UNLOCK == 0!
        {
            let mut r = make_runner("904mal", 18, 18);
            // Seed 6+ Mask A clues (WITHOUT PR_DISTURB_ALL!)
            set_global(&mut r, GLOBAL_DISTURB_106PER, STATE_COMBAT_DEFEATED);
            set_global(&mut r, EXT_TEL_GOLEM_STATE, 4);
            set_global(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
            set_global(&mut r, GLOBAL_PHIL_EPIPH, 0xFF);
            set_global(&mut r, GLOBAL_PHIL_EPIPH2, 0x03);
            set_global(&mut r, GLOBAL_GOTO_DIR_MASK, 0x01);
            // Seed pre-Malachor Mask B bits 0..=3 ONLY (NO PAL_BIT_MALACHOR_MIRROR!)
            set_global(&mut r, GLOBAL_TEL_DISPUTE_Q1, 1);
            set_global(&mut r, GLOBAL_TEL_DISPUTE_Q2, 1);
            set_global(&mut r, GLOBAL_TEL_DISPUTE_Q3, 3);
            set_global(&mut r, GLOBAL_TEL_COURT_RULING, 3);
            set_global(&mut r, GLOBAL_PHIL_TIER, 3);
            set_global(&mut r, EXT_HAND_JOINED, 1);
            set_global(&mut r, EXT_MIKAL_JOINED, 1);
            set_global(&mut r, EXT_MIKAL_TEACH, 1);
            set_global(
                &mut r,
                GLOBAL_TEL_PALINDROME,
                PAL_BIT_ATRIS_UNDIV | PAL_BIT_SIEGE_MARSHALED | PAL_BIT_VISAS_ACK,
            );
            set_global(&mut r, GLOBAL_CYCLE_TIER, TIER_REPEATING_CYCLE);

            assert_eq!(get_global(&r.server, GLOBAL_DISTURB_ALL), 0);
            assert_eq!(get_global(&r.server, GLOBAL_KREIA_DEFEATED), 0);
            assert_eq!(get_global(&r.server, GLOBAL_EMP_UNLOCK), 0);
            // Pre-Traya module load spawns 0 (no premature unlock!)
            assert_eq!(ensure_module_hooks(&mut r), 0);

            // Traya falls inside 904kreia.dlg (gui_state == 1) and calls a_end_game:
            // phase_c declines (PR_DISTURB_ALL == 0) -> cycles_echoes intercepts cleanly!
            r.server.dialogue.gui_state = 1;
            r.server.cutscene.fade.alpha = 1.0;
            r.server.cutscene.fade_until_script = true;
            assert_eq!(run_custom_dialogue_script(&mut r, "a_end_game", 0), Some(None));
            assert_ne!(get_global(&r.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_MALACHOR_CORE, 0);
            assert_eq!(
                get_global(&r.server, GLOBAL_EMP_UNLOCK),
                0,
                "a_end_game MUST NOT passively unlock PR_EMP_UNLOCK without interactive Tier 4 commit!"
            );
            let arch = find_placeable_by_tag(&r, TAG_CYCLES_ARCHIVE)
                .expect("pr_cyc_arch must spawn grounded on 904mal");
            assert_eq!(
                r.server.pending_emperor_dlg,
                Some((arch, DLG_CYCLES_ARCHIVE.to_string()))
            );
            assert!(r.server.dialogue.custom_dlgs.contains_key(DLG_CYCLES_ARCHIVE));
            assert!(r.server.dialogue.custom_dlgs.contains_key(DLG_EMP_MEET));

            // Once Kreia's dialog closes (gui_state = 0), poll_pending_emperor_dlg drains & clears fade!
            r.server.dialogue.gui_state = 0;
            crate::phase_c::poll_pending_emperor_dlg(&mut r);
            assert!(r.server.pending_emperor_dlg.is_none());
            assert_eq!(r.server.cutscene.fade.alpha, 0.0);
            assert!(!r.server.cutscene.fade_until_script);

            // Open pr_cyc_arch on 904mal, commit Tier 4 -> PR_EMP_UNLOCK = 1 + pr_emp_gate spawns!
            assert!(run_custom_object_script(&mut r, S_OBJ_ARCH_USE, arch));
            let mut quiet = crate::script::Quiet;
            let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_T4_RAPT.as_bytes(), arch);
            assert_eq!(get_global(&r.server, GLOBAL_EMP_UNLOCK), 1);
            assert_eq!(get_global(&r.server, GLOBAL_CYCLE_TIER), TIER_CLANGOROUS_RAPTURE);
            assert_eq!(get_global(&r.server, GLOBAL_CYCLE_MASK_B), CYCLE_B_COMPLETE_MASK);
            let gate = find_placeable_by_tag(&r, TAG_EMP_THRESHOLD)
                .expect("pr_emp_gate must spawn on 904mal upon Tier 4 commit");

            // Click R13 (`S_A_OPEN_EMP`): closes pr_cyc_arch and transitions LIVE into pr_emp_meet!
            let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_OPEN_EMP.as_bytes(), arch);
            let active_owner = crate::dialogue::running(&r).expect("pr_emp_meet must be live!");
            let active_dlg = r.server.dialogue.owned(active_owner).expect("active pr_emp_meet");
            assert_eq!(active_dlg.resref, DLG_EMP_MEET);
            assert_eq!(active_owner, gate);
            assert_eq!(r.server.dialogue.gui_state, 1);
            assert_eq!(run_custom_dialogue_script(&mut r, S_C_EM_ON_MAL, gate), Some(Some(1)));

            // Commit Outcome 4 (MarkedForTheUnknown) -> PR_EMP_OUTCOME = 4
            let _ = crate::dialogue::run_vm(&mut r, &mut quiet, S_A_EM_O4.as_bytes(), gate);
            assert_eq!(get_global(&r.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_MARKED_UNKNOWN);

            // Post-outcome exit scripts (Return to Ebon Hawk & Proceed to Ending Credits) run cleanly
            assert_eq!(run_custom_dialogue_script(&mut r, S_A_EM_TO_EBO, gate), Some(None));
            assert_eq!(run_custom_dialogue_script(&mut r, S_A_EM_ENDGAME, gate), Some(None));

            // Once PR_EMP_OUTCOME != 0, a_end_game passes straight through (no infinite intercept loop!)
            assert_eq!(run_custom_dialogue_script(&mut r, "a_end_game", 0), None);
            assert!(!run_custom_object_script(&mut r, "a_end_game", 0));
        }

        // 4. Direct gui_state == 0 a_end_game interception when PR_EMP_UNLOCK == 1 launches pr_emp_meet!
        {
            let mut r = make_runner("904mal", 18, 18);
            set_global(&mut r, GLOBAL_EMP_UNLOCK, 1);
            r.server.cutscene.fade.alpha = 1.0;
            r.server.cutscene.script_fade_out = true;
            assert!(run_custom_object_script(&mut r, "a_end_game", 0));
            assert_eq!(r.server.cutscene.fade.alpha, 0.0);
            assert!(!r.server.cutscene.script_fade_out);
            let active_owner = crate::dialogue::running(&r).expect("pr_emp_meet launched directly");
            let active_dlg = r.server.dialogue.owned(active_owner).expect("active pr_emp_meet");
            assert_eq!(active_dlg.resref, DLG_EMP_MEET);
        }
    }

    #[test]
    fn cycles_echoes_vo_manifest_obeys_rule10_and_distinct_acting_direction_invariants() {
        let manifest = cycles_echoes_vo_manifest();
        assert_eq!(manifest.len(), 10, "Sec 7 manifest must cover pr_emp_vo_01..10");

        let mut seen_resrefs = std::collections::HashSet::new();
        let mut seen_directions = std::collections::HashSet::new();
        for (idx, entry) in manifest.iter().enumerate() {
            let expected = format!("pr_emp_vo_{:02}", idx + 1);
            assert_eq!(entry.resref, expected);
            assert!(
                !entry.resref.is_empty() && entry.resref.len() <= MAX_RESREF_BYTES,
                "VO ResRef {} exceeds 16 bytes",
                entry.resref
            );
            assert!(
                entry
                    .resref
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "VO ResRef {} must be lowercase ASCII",
                entry.resref
            );
            assert!(seen_resrefs.insert(entry.resref), "duplicate VO ResRef {}", entry.resref);
            assert!(!entry.speaker.is_empty() && entry.speaker.is_ascii());
            assert!(
                !entry.direction.is_empty() && entry.direction.is_ascii(),
                "{}: acting direction must be non-empty pure ASCII",
                entry.resref
            );
            assert!(
                seen_directions.insert(entry.direction),
                "{}: duplicate boilerplate acting direction",
                entry.resref
            );
            assert!(
                !entry.text.is_empty() && entry.text.is_ascii(),
                "{}: spoken text must be non-empty pure ASCII",
                entry.resref
            );
        }
        assert_eq!(seen_directions.len(), 10, "all 10 pr_emp_vo lines must have distinct acting directions");
    }

    #[test]
    fn cycles_chiasmic_belief_oppose_force_and_rules_12_13_invariants() {
        // 1. Read-only PR_OPPOSE_FORCE gate in pr_emp_meet (`S_C_EM_OPPOSE`) + alignment-orthogonal `S_A_EM_OPP`
        let mut r = make_runner("003ebo", 18, 18);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_EM_OPPOSE, 0), Some(Some(0)));
        set_global(&mut r, crate::torment_philosophy::GLOBAL_OPPOSE_FORCE, 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_EM_OPPOSE, 0), Some(Some(1)));
        let snap = snapshot(&r);
        let chron = format_archive_chronicle_with_creed(&snap, evaluate_forged_belief(&r).creed);
        assert!(chron.contains("Creed: Refusal of the Force"), "chronicle must surface forged creed");

        // Regression (Entry #85 / Blueprint Sec 2.1): `[Oppose the Force]` MUST NEVER center-pull
        // pure Light (`good_evil == 95`) or pure Dark (`good_evil == 5`) or mutate `PR_UNDIVIDED_PTS`!
        for start_align in [95u16, 5u16] {
            let mut r_orth = make_runner("003ebo", 18, 18);
            let pc_id = r_orth.server.party.controlled.unwrap();
            if let Some(Thing::Creature(c)) =
                r_orth.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_id))
            {
                c.data.stats.good_evil = start_align;
            }
            set_global(&mut r_orth, GLOBAL_EMP_UNLOCK, 1);
            // Without PR_OPPOSE_FORCE, S_A_EM_OPP MUST be a strict no-op.
            assert_eq!(run_custom_dialogue_script(&mut r_orth, S_A_EM_OPP, pc_id), Some(None));
            assert_eq!(get_global(&r_orth.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_PENDING);

            set_global(&mut r_orth, crate::torment_philosophy::GLOBAL_OPPOSE_FORCE, 1);
            assert_eq!(run_custom_dialogue_script(&mut r_orth, S_A_EM_OPP, pc_id), Some(None));
            assert_eq!(get_global(&r_orth.server, GLOBAL_EMP_OUTCOME), EMP_OUTCOME_REFUTED_CYCLE);
            assert_eq!(
                r_orth.creature_of(pc_id).unwrap().data.stats.good_evil,
                start_align,
                "S_A_EM_OPP must NOT pull good_evil={start_align} toward center"
            );
            assert_eq!(
                get_global(&r_orth.server, crate::phase_a::GLOBAL_UNDIVIDED_PTS),
                0,
                "S_A_EM_OPP must NOT mutate PR_UNDIVIDED_PTS"
            );
        }
        let emp_check = build_emperor_meet_dlg();
        assert_eq!(emp_check.replies[13].script, res(S_A_EM_OPP));

        // 2. Rule 12 (Anti-AI-Slop) & Rule 13 (1-2 sentence chunking) on ALL silent archive & Emperor nodes!
        let banned_slop = [
            "palindrome",
            "chiasmus",
            "pendulum",
            "symphony",
            "dreadful harmony",
            "struck hull",
            "clangorous rapture",
            "tapestry",
        ];
        let check_silent = |label: &str, text: &str| {
            let lower = text.to_ascii_lowercase();
            for bad in banned_slop {
                assert!(!lower.contains(bad), "Rule 12 slop `{bad}` in {label}: {text}");
            }
            assert!(!text.contains("\n\n"), "Rule 13 multi-paragraph wall in {label}: {text}");
            assert!(
                text.len() <= 230,
                "Rule 13 chunk len ({}) > 230 in {label}: {text}",
                text.len()
            );
            let sentences = text
                .replace("...", ".")
                .split(['.', '!', '?'])
                .filter(|s| !s.trim().is_empty())
                .count();
            assert!(sentences <= 2, "Rule 13 > 2 sentences ({sentences}) in {label}: {text}");
        };

        let arch = build_cycles_archive_dlg_with_creed(&snap, BeliefCreed::OpposeTheForce);
        for (i, e) in arch.entries.iter().enumerate() {
            if i == 1 {
                continue; // E1 is the structured bulleted chronicle readout
            }
            let s = std::str::from_utf8(&e.text.as_ref().unwrap().strings[0].1).unwrap();
            check_silent(&format!("pr_cyc_arch.E{i}"), s);
        }
        for (i, rp) in arch.replies.iter().enumerate() {
            let s = std::str::from_utf8(&rp.text.as_ref().unwrap().strings[0].1).unwrap();
            check_silent(&format!("pr_cyc_arch.R{i}"), s);
        }
        let emp = build_emperor_meet_dlg();
        for (i, e) in emp.entries.iter().enumerate() {
            if e.sound == [0; 16] {
                let s = std::str::from_utf8(&e.text.as_ref().unwrap().strings[0].1).unwrap();
                check_silent(&format!("pr_emp_meet.silentE{i}"), s);
            }
        }
        for (i, rp) in emp.replies.iter().enumerate() {
            let s = std::str::from_utf8(&rp.text.as_ref().unwrap().strings[0].1).unwrap();
            check_silent(&format!("pr_emp_meet.R{i}"), s);
        }

        // 3. Wave 6 VO acting notes verified pure ASCII & non-canonical Emperor safe!
        assert!(!vo_acting_notes().is_empty());
        for note in vo_acting_notes() {
            assert!(note.resref.len() <= MAX_RESREF_BYTES && note.resref.is_ascii());
            assert!(!note.canonical_no_clone);
            assert!(note.acting_direction.len() >= 40 && note.acting_direction.is_ascii());
            assert!(note.text.is_ascii());
        }
    }
}
