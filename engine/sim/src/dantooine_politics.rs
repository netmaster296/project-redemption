//! Project Redemption -- Dantooine Political Arbitration & Republic Collapse Cadence
//! (`dantooine_politics.rs`).
//!
//! Delivers the **Khoonda Land-Trust vs. Salvager Syndicate & Enclave Ruin Arbitration** arc
//! across Dantooine (`601dan` Khoonda Plains and `605dan` Ruined Jedi Enclave Courtyard):
//!
//! 1. **Khoonda Plains (`601dan` -- Khoonda Courtyard, clear of Landing Pad, Sera Vane, and
//!    `midgame_factions.rs` Lt. Maris Tane):**
//!    - **Khoonda Land-Trust Factor Elara Venn** (`pr_dp_trust`, `[314.00, 108.00, 6.7830]`):
//!      defends settler farmland deeds and irrigation charters against mercenary shakedowns
//!      and predatory salvage buyouts.
//!    - **Salvager Syndicate Factor Dax Korren** (`pr_dp_salv`, `[364.31, 127.14, 6.7828]`):
//!      brokers Czerka/Exchange-backed strip-salvage charters arguing that Khoonda's agrarian
//!      settlement will collapse unless off-world capital funds hard defense immediately.
//! 2. **Ruined Jedi Enclave Courtyard (`605dan` -- clear of Daraala, Tae-Palae, Dopak, and
//!    `phase_c.rs` Disturbance #2 Rift):**
//!    - **Salvage Auditor Veyn Kell** (`pr_dp_audit`, `[172.00, 124.00, 1.4104]`): licensed
//!      syndicate/Czerka appraiser auditing salvage rights over the sealed Enclave sublevel
//!      vaults beyond `Enclave_Door`.
//!    - **Enclave Ruin Charter Terminal** (`pr_dp_enclv`, `[130.00, 166.00, 1.5000]`): Republic
//!      land-registry and archival relay console where the Exile settles the Enclave Ruin
//!      Salvage Charter (Light, Brutal Dark Side, Fierce Sovereign Purple/Undivided, or
//!      lock-safe G0-T0 Shadow Network stabilization routing) and executes the paired
//!      **`[Wisdom 15]`** and **`[Intelligence 16]`** Cycles deductions setting
//!      `PR_CYCLE_MASK_A` bit 5 (`0x20` -- Republic Collapse Cadence).
//!
//! Persistence uses ONLY `PR_DAN_POL_M` (`12` B, `Image::extended`, `0` vanilla `KIND_NUMBER`
//! slots), shared `PR_CYCLE_MASK_A` bit 5 (`0x20`), and canonical signed-`i8` faction scores via
//! [`crate::faction_bridge::adjust_rep_with_notice`]. All commit scripts are Escape-safe reply
//! actions with action-side DC re-verification and idempotent bitmask guards. All 23 original
//! spoken NPC entries carry bespoke Rule 10 Orpheus-3B WAV + binary `LIP V1.0` bindings
//! (`pr_w5_dan01..23`), while the computer console (`pr_dp_enclv`) and player replies remain
//! silent (`sound: [0; 16], sound_exists: 0, no_vo: 1`). Pure 7-bit ASCII throughout.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::disturbances::{PLANET_DANTOOINE, award_undivided_alignment, exile_pc};
use crate::faction_bridge::{self, FactionId, adjust_rep_with_notice, is_goto_unlocked};
use crate::script::Runner;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// ====================================================================================================
// Entry #107 Engine-Portable Pure Core (Zero KOTOR II ResRefs or Engine Globals)
// ====================================================================================================

pub mod core {
    /// Land-charter resolution outcome decoded purely from a generic bitmask.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DantooineLandOutcome {
        Pending,
        SettlerTrustOrMartial,
        SyndicateForeclosed,
        SovereignFrontierCharter,
        SyndicateEscrowExtorted,
    }

    /// Pure-Rust arbitration snapshot decoupled from KOTOR II `GLOBALVARS.res` storage.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DantooineCharterState {
        pub land_outcome: DantooineLandOutcome,
        pub ruin_resolved: bool,
        pub ruin_exploited: bool,
        pub cycles_wis_done: bool,
        pub cycles_int_done: bool,
        pub goto_telemetry_mirrored: bool,
    }

    impl DantooineCharterState {
        pub const fn from_mask(mask: u8) -> Self {
            let land_resolved = (mask & super::DAN_POL_LAND_RESOLVED) != 0;
            let land_code = mask & super::DAN_POL_LAND_OUTCOME_MASK;
            let land_outcome = if !land_resolved {
                DantooineLandOutcome::Pending
            } else if land_code == super::DAN_POL_LAND_EXTORTED {
                DantooineLandOutcome::SyndicateEscrowExtorted
            } else if land_code == super::DAN_POL_LAND_SYNDICATE {
                DantooineLandOutcome::SyndicateForeclosed
            } else if land_code == super::DAN_POL_LAND_UNDIVIDED {
                DantooineLandOutcome::SovereignFrontierCharter
            } else {
                DantooineLandOutcome::SettlerTrustOrMartial
            };
            Self {
                land_outcome,
                ruin_resolved: (mask & super::DAN_POL_RUIN_RESOLVED) != 0,
                ruin_exploited: (mask & super::DAN_POL_RUIN_EXPLOITED) != 0,
                cycles_wis_done: (mask & super::DAN_POL_CYCLES_WIS15) != 0,
                cycles_int_done: (mask & super::DAN_POL_CYCLES_INT16) != 0,
                goto_telemetry_mirrored: (mask & super::DAN_POL_GOTO_CHANNEL) != 0,
            }
        }

        pub const fn land_resolved(self) -> bool {
            !matches!(self.land_outcome, DantooineLandOutcome::Pending)
        }

        /// Returns `(journal_stage, complete)` for the two-part Dantooine charter arc.
        pub const fn journal_progress(self) -> Option<(i32, bool)> {
            match (self.land_resolved(), self.ruin_resolved) {
                (true, true) => Some((30, true)),
                (true, false) | (false, true) => Some((20, false)),
                (false, false) => None,
            }
        }

        pub const fn can_run_wis_audit(self, eff_wis: u8) -> bool {
            !self.cycles_wis_done && eff_wis >= super::DAN_CYCLES_WIS_DC
        }

        pub const fn can_run_int_audit(self, eff_int: u8) -> bool {
            !self.cycles_int_done && eff_int >= super::DAN_CYCLES_INT_DC
        }
    }
}

pub use core::{DantooineCharterState, DantooineLandOutcome};

// ====================================================================================================
// Persistent Globals (Strictly <= 21 ASCII Bytes, Image::extended, 0 Vanilla Slots)
// ====================================================================================================

/// Idempotent Dantooine Politics & Enclave Ruin Arbitration bitmask (`12` B, `KIND_NUMBER`):
/// - `bit 0` (`0x01`): Khoonda Land-Trust vs. Salvager Syndicate Charter resolved (`601dan`)
/// - `bits 1..=2` (`0x06`): Land-charter outcome code when `bit 0` is set:
///   - `0x00`: Khoonda Land-Trust backed (Light Side stewardship or Martial Dark Side levy)
///   - `0x02` (`DAN_POL_LAND_SYNDICATE`): Salvager Syndicate / Czerka foreclosure
///   - `0x04` (`DAN_POL_LAND_UNDIVIDED`): Fierce Sovereign Undivided/Purple Frontier Charter
///   - `0x06` (`DAN_POL_LAND_EXTORTED`): Cold Extortion (Korren's syndicate escrow seized)
/// - `bit 3` (`0x08`): Enclave Ruin & Sublevel Salvage Charter resolved (`605dan`)
/// - `bit 4` (`0x10`): Outcome sub-flag (`1` = Enclave Relics Liquidated to Czerka/Exchange; `0` = Protected/Quarantined)
/// - `bit 5` (`0x20`): `[Wisdom 15]` Dantooine Collapse Cadence intuitive perception completed
/// - `bit 6` (`0x40`): `[Intelligence 16]` Dantooine Land-Ledger & Sacking-Interval audit completed
/// - `bit 7` (`0x80`): Lock-safe G0-T0 Shadow Network Dantooine Stabilization Telemetry routed
pub const GLOBAL_DAN_POL_M: &str = "PR_DAN_POL_M";

/// Shared locked Cycles discovery bitmask A (`15` B, `KIND_NUMBER`, `Image::extended`).
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
/// Locked bit 5 (`0x20`) on `PR_CYCLE_MASK_A`: Dantooine Republic Collapse Cadence.
pub const CYCLE_A_BIT_DAN_CADENCE: u8 = 1 << 5;

pub const DAN_POL_LAND_RESOLVED: u8 = 1 << 0;
pub const DAN_POL_LAND_SYNDICATE: u8 = 1 << 1;
pub const DAN_POL_LAND_UNDIVIDED: u8 = 1 << 2;
pub const DAN_POL_LAND_OUTCOME_MASK: u8 = DAN_POL_LAND_SYNDICATE | DAN_POL_LAND_UNDIVIDED;
pub const DAN_POL_LAND_EXTORTED: u8 = DAN_POL_LAND_SYNDICATE | DAN_POL_LAND_UNDIVIDED;
pub const DAN_POL_RUIN_RESOLVED: u8 = 1 << 3;
pub const DAN_POL_RUIN_EXPLOITED: u8 = 1 << 4;
pub const DAN_POL_CYCLES_WIS15: u8 = 1 << 5;
pub const DAN_POL_CYCLES_INT16: u8 = 1 << 6;
pub const DAN_POL_GOTO_CHANNEL: u8 = 1 << 7;

/// Demanding paired Cycles attribute thresholds for Dantooine Republic Collapse Cadence.
pub const DAN_CYCLES_WIS_DC: u8 = 15;
pub const DAN_CYCLES_INT_DC: u8 = 16;

/// Custom Journal plot tag (`<= 16` lowercase ASCII bytes).
pub const JRL_DAN_POLITICS: &str = "pr_dan_pol";

// --- Entity Tags, Templates, Dialogue & Script ResRefs (All <= 16 Lowercase ASCII Bytes) ------------

pub const TAG_DAN_TRUST: &[u8] = b"pr_dp_trust";
pub const TAG_DAN_SALV: &[u8] = b"pr_dp_salv";
pub const TAG_DAN_AUDITOR: &[u8] = b"pr_dp_audit";
pub const TAG_DAN_ENCLAVE_TERM: &[u8] = b"pr_dp_enclv";
pub const TPL_DAN_ENCLAVE_TERM: &str = "plc_comppnl_b";

pub const DLG_DAN_TRUST: &str = "pr_dp_trust";
pub const DLG_DAN_SALV: &str = "pr_dp_salv";
pub const DLG_DAN_AUDITOR: &str = "pr_dp_audit";
pub const DLG_DAN_ENCLAVE: &str = "pr_dp_enclv";

const S_OBJ_TRUST: &str = "pr_dp_o_trs";
const S_OBJ_SALV: &str = "pr_dp_o_slv";
const S_OBJ_AUDITOR: &str = "pr_dp_o_aud";
const S_OBJ_ENCLAVE: &str = "pr_dp_o_enc";

// Dialogue conditionals (<= 16 lowercase ASCII bytes)
const S_LAND_OPEN: &str = "pr_dp_l_op";
const S_LAND_DONE: &str = "pr_dp_l_dn";
const S_LAND_IS_SYND: &str = "pr_dp_l_sy";
const S_LAND_IS_UND: &str = "pr_dp_l_un";
const S_LAND_IS_EXT: &str = "pr_dp_l_ex";
const S_RUIN_OPEN: &str = "pr_dp_r_op";
const S_RUIN_DONE: &str = "pr_dp_r_dn";
const S_RUIN_IS_EXP: &str = "pr_dp_r_ex";
const S_CHK_WIS15: &str = "pr_dp_w15";
const S_CHK_INT16: &str = "pr_dp_i16";
const S_CHK_GOTO: &str = "pr_dp_g0";

// Dialogue Escape-safe reply commit actions (<= 16 lowercase ASCII bytes)
const S_ACT_BRIEF_LOG: &str = "pr_dp_a_brf";
const S_ACT_LAND_LS: &str = "pr_dp_a_lls";
const S_ACT_LAND_DS_MARTIAL: &str = "pr_dp_a_lds";
const S_ACT_LAND_PURPLE: &str = "pr_dp_a_lpr";
const S_ACT_SALV_FORECLOSE: &str = "pr_dp_a_sfr";
const S_ACT_SALV_EXTORT: &str = "pr_dp_a_sex";
const S_ACT_RUIN_LS: &str = "pr_dp_a_rls";
const S_ACT_RUIN_DS: &str = "pr_dp_a_rds";
const S_ACT_RUIN_PURPLE: &str = "pr_dp_a_rpr";
const S_ACT_CYCLES_WIS15: &str = "pr_dp_a_w15";
const S_ACT_CYCLES_INT16: &str = "pr_dp_a_i16";
const S_ACT_GOTO_ROUTE: &str = "pr_dp_a_g0";

const ALL_DAN_POL_GLOBALS: [&str; 2] = [GLOBAL_DAN_POL_M, GLOBAL_CYCLE_MASK_A];

const ALL_DAN_POL_RESREFS: [&str; 37] = [
    JRL_DAN_POLITICS,
    "pr_dp_trust",
    "pr_dp_salv",
    "pr_dp_audit",
    "pr_dp_enclv",
    TPL_DAN_ENCLAVE_TERM,
    DLG_DAN_TRUST,
    DLG_DAN_SALV,
    DLG_DAN_AUDITOR,
    DLG_DAN_ENCLAVE,
    S_OBJ_TRUST,
    S_OBJ_SALV,
    S_OBJ_AUDITOR,
    S_OBJ_ENCLAVE,
    S_LAND_OPEN,
    S_LAND_DONE,
    S_LAND_IS_SYND,
    S_LAND_IS_UND,
    S_LAND_IS_EXT,
    S_RUIN_OPEN,
    S_RUIN_DONE,
    S_RUIN_IS_EXP,
    S_CHK_WIS15,
    S_CHK_INT16,
    S_CHK_GOTO,
    S_ACT_BRIEF_LOG,
    S_ACT_LAND_LS,
    S_ACT_LAND_DS_MARTIAL,
    S_ACT_LAND_PURPLE,
    S_ACT_SALV_FORECLOSE,
    S_ACT_SALV_EXTORT,
    S_ACT_RUIN_LS,
    S_ACT_RUIN_DS,
    S_ACT_RUIN_PURPLE,
    S_ACT_CYCLES_WIS15,
    S_ACT_CYCLES_INT16,
    S_ACT_GOTO_ROUTE,
];

// Compile-time invariants: every global <= 21 ASCII bytes; every ResRef/tag/script <= 16 lowercase ASCII.
const _: () = {
    let mut i = 0;
    while i < ALL_DAN_POL_GLOBALS.len() {
        let b = ALL_DAN_POL_GLOBALS[i].as_bytes();
        assert!(b.len() <= 21);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < ALL_DAN_POL_RESREFS.len() {
        let b = ALL_DAN_POL_RESREFS[k].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        k += 1;
    }
};

// ====================================================================================================
// Walkmesh-Verified Spawn Coordinates (Verified Against Live 601dan.mod & 605dan.mod .wok + .git)
// ====================================================================================================

/// `601dan` Khoonda North Courtyard Terrace (`601dana`, Material 4 Stone, 1.0 m 360-deg walkable
/// pad, `min_dist = 10.55 m` clear of all 348 creatures/placeables/doors/waypoints/triggers in
/// `601dan.mod`, 19.70 m from Lt. Maris Tane `[322.0, 116.0]`, 40.50 m from Sera Vane, clear of
/// `tr_player_front` and the Ebon Hawk landing pad).
pub const POS_601_DAN_TRUST: [f32; 3] = [330.00, 134.00, 6.7462];
pub const YAW_601_DAN_TRUST: f32 = -1.35;

/// `601dan` East Khoonda North Walkway (`601dana`, Material 4 Stone, 1.0 m 360-deg walkable pad,
/// `min_dist = 5.62 m` clear of all 348 objects/waypoints/triggers in `601dan.mod`, 41.6 m from
/// Lt. Maris Tane, 59.4 m from Sera Vane, clear of `WP_NORTH_DOOR_3` and `tr_player_front`, direct
/// walkable line to Akkere `[379.04, 133.77]` and Elara Venn `[330.00, 134.00]`).
pub const POS_601_DAN_SALV: [f32; 3] = [356.00, 140.00, 6.7852];
pub const YAW_601_DAN_SALV: f32 = -2.05;

/// `605dan` Open grass clearing north of Daraala's camp (`605danb`, Material 3 Grass, 1.5 m pad,
/// `min_dist = 9.44 m` clear of all 148 objects/waypoints/triggers in `605dan.mod`, 16.8 m clear
/// of Daraala's Salvager Camp, 54.1 m north of `phase_c.rs` Disturbance #2 Rift `[168.0, 70.0]`).
pub const POS_605_DAN_AUDITOR: [f32; 3] = [172.00, 124.00, 1.4104];
pub const YAW_605_DAN_AUDITOR: f32 = -0.95;

/// `605dan` Enclave Approach Ridge NW of Daraala's Camp (`605danb`, Material 3 Grass, 1.0 m pad,
/// `min_dist = 7.66 m` clear of all 148 objects/waypoints/triggers in `605dan.mod`, direct line
/// Clear from Daraala's camp, 11.31 m from Veyn Kell, 55.6 m clear of `tr_taep_conv`/Tae-Palae,
/// and 62.1 m clear of `phase_c.rs` Disturbance #2 Rift `[168.0, 70.0]`).
pub const POS_605_DAN_ENCLAVE_TERM: [f32; 3] = [164.00, 132.00, 1.6586];
pub const YAW_605_DAN_ENCLAVE_TERM: f32 = -0.65;

// Verified retail `appearance.2da` and 0-based `placeables.2da` row indices
const APP_ELARA_VENN: u16 = 14; // Commoner_Fem_Asian_01_A (N_CommF)
const APP_DAX_KORREN: u16 = 474; // Onderon_Commoner_Mal_03 (N_OndComM1)
const APP_VEYN_KELL: u16 = 472; // Onderon_Commoner_Mal_01 (N_OndComM1)
const PLC_APP_COMP_DARK: u32 = 347; // 0-based row 347 = CompPanel01_DarkGrey (PLC_CompPnl_b)

const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

// ====================================================================================================
// Entry #42 Rule 10 Stakes-Matched Emotional VO Production Metadata (Lane C Orpheus-3B Ready)
// ====================================================================================================

/// Structured per-line VO acting specification exported for `@vo-director` and Lane C Orpheus-3B
/// voice production. All characters in `dantooine_politics.rs` are 100% original 3951 BBY NPCs
/// (`canonical_no_clone == false`) cleared for direct bespoke WAV + LIP synthesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoActingNote {
    pub module: &'static str,
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub entry_index: usize,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub text: &'static str,
    pub acting_direction: &'static str,
}

// Verbatim NPC line constants (single source of truth shared between DLG nodes & VO_ACTING_NOTES).
const ELARA_E0_DONE_TRUST: &str = "The Land-Trust seal is cut into Khoonda's registry. Our irrigation headers stay in settler hands, and the salvage crews know where their claims stop. Whatever storms are coming out of the Core, Dantooine will meet them on its own soil.";
const ELARA_E1_DONE_SYND: &str = "Dax Korren's syndicate factors are already staking boundary markers over three irrigation basins. You handed this plain to off-world creditors who will abandon it the moment the scrap runs dry. Do not expect Khoonda to forget who signed the warrant.";
const ELARA_E2_DONE_UNDIV: &str = "Neither the Republic bureaucrats nor the syndicate brokers are pleased with your charter -- which tells me it might actually survive the season. The farms keep their soil, the salvagers pay a militia defense tithe, and nobody here pretends charity keeps mercenaries out.";
const ELARA_E3_OPEN: &str = "You have the look of someone who has seen worlds glassed before. I am Elara Venn, factor for the Khoonda Land-Trust. Between Dax Korren's salvage consortium trying to foreclose our water deeds and mercenaries testing our outer fences, Khoonda is being carved up before the next harvest even sprouts.";
const ELARA_E4_DETAILS: &str = "The Republic calls Dantooine a strategic breadbasket, then sends half a platoon and an invoice. Korren's syndicate -- backed by Czerka procurement accounts and Exchange credit brokers -- offers instant cash if we surrender title to the valley cisterns and the old Enclave ruins. Take their credits and we become tenants on our own graves. Refuse, and we hold this mud with farm rifles.";
const ELARA_E5_LS_OUTCOME: &str = "You did not ask for a cut, and you did not lecture us about patience. With your guarantee logged in Khoonda's register, the Land-Trust can hold off Korren's foreclosures and keep our grain moving to Citadel Station. Thank you.";
const ELARA_E6_DS_MARTIAL: &str = "You speak like a warlord, not a savior... and stars help me, half the settlers behind that wall will still obey you because your boots do not shake when mercenaries rattle the fence. Take the defense levy. Khoonda keeps its dirt, and we remember who holds the leash.";
const ELARA_E7_PURPLE_OUTCOME: &str = "An audited frontier charter -- soil deeds stay with Khoonda, salvage crews pay a mandatory militia defense tithe, and anyone who breaks border markers forfeits equipment to the town armory. Harsh, clean, and beholden to no distant Senate. We can live inside that bargain.";
const ELARA_E8_WIS15_REPLY: &str = "You feel it too? Every generation, just when the grass covers the scorch scars from the Mandalorian Wars or Malak's orbital fire, the credit lines tighten, the scouts vanish, and armed men drift onto the plains like carrion birds. My grandfather swore Dantooine was not unlucky -- he swore someone kept tapping the glass every time we started to mend.";
const ELARA_E9_INT16_REPLY: &str = "Wait -- pull those land-registry timestamps back up. Forty years since Exar Kun's war shattered Ossus and drove the Jedi's archives here, then the Mandalorian Wars drained the Rim, then Malak burned the Enclave five years ago -- and now the exact same credit freeze hits three months before mercenary dropships land on our ridge? That is not frontier neglect. Somebody has been timing the collapse of every Outer Rim breadbasket on a ledger.";
const ELARA_E10_DONE_EXTORT: &str = "Word reached Khoonda that you shook Dax Korren down for his syndicate escrow and broke his brokerage table yourself. The foreclosures stopped overnight, though nobody in the Land-Trust is fool enough to think you did it out of charity.";

const DAX_E0_DONE_SYND: &str = "Water rights signed, salvage permits stamped, and Czerka's credit wire already cleared the orbit relay. Say what you want about sentiment -- my crews are bolting heavy repeater emplacements onto Khoonda's east wall tonight instead of praying to the Republic Senate.";
const DAX_E1_DONE_TRUST: &str = "Elara Venn got her precious farm charter, and you got a pat on the back from people who cannot buy a single shield generator. When the next mercenary column marches up from the ruins, ask her how many blaster bolts a sheaf of wheat stops.";
const DAX_E2_DONE_UNDIV: &str = "Mandatory militia tithe, audited salvage zones, and forfeit penalties if my crews strip a meter past the boundary stakes. You drive a colder bargain than Czerka Legal -- and somehow my backers still signed because at least your rules do not shift every fiscal quarter.";
const DAX_E3_OPEN: &str = "Hold on. You do not walk like a Khoonda dirt-farmer, and you definitely do not walk like Republic brass. Dax Korren, Salvager Syndicate. If Elara Venn already fed you a speech about noble pioneers and greedy off-worlders, hear the balance sheet before you judge.";
const DAX_E4_DETAILS: &str = "Khoonda is broke. Their wells are silted, their militia carries thirty-year-old carbines, and Czerka plus the Exchange are the only outfits willing to front capital on a world Malak already scorched once. Give my consortium foreclosure title over the outer cisterns and Enclave salvage lanes, and I put hard credits in your pocket and paid guns on the perimeter.";
const DAX_E5_FORECLOSE: &str = "Finally -- someone on this backwater who can read a ledger without crying over dead Jedi. The foreclosure order is stamped, Czerka and the Exchange have their salvage corridor, and your finder's fee is already wired. Let the farmers adapt or move.";
const DAX_E6_EXTORT: &str = "Easy -- easy! You want the syndicate's working escrow instead of a partnership? Fine. Take the credit chips, take the bond keys, and tell my backers on Nar Shaddaa you broke the table yourself. Just remember who remembers a debt like this.";
const DAX_E7_DONE_EXTORT: &str = "You already cleaned out my working escrow and killed my standing with Nar Shaddaa's brokers. There is nothing left on this table to shake loose, so take your credits and walk.";

const VEYN_E0_DONE_PROTECT: &str = "The Enclave charter terminal already locked the sublevel vaults behind Khoonda's jurisdiction. My Exchange brokers pulled their relic advances, and whatever non-volatile scrap remains under audit will not pay for the heavy cutters we staged. Enjoy guarding charred stone.";
const VEYN_E1_DONE_EXPLOIT: &str = "The liquidation stamp hit the orbital relay ten minutes ago. Heavy cutters are already staging outside the sublevel doors. There is enough pre-war Jedi hardware down there to keep three Czerka foundries running through the winter.";
const VEYN_E2_OPEN: &str = "Watch your footing around the flagstone cracks. Veyn Kell, licensed salvage auditor. That console up along the northwest ridge holds the old Republic Enclave land registry -- and right now both Czerka procurement and Khoonda's Land-Trust are waiting to see who breaks its custody seal.";
const VEYN_E3_DETAILS: &str = "Everyone treats the Enclave ruins like a graveyard, which is why nobody noticed the audit logs still humming inside the ridge terminal. Whoever commits the custody charter at that console decides whether the sublevel vaults stay sealed for Khoonda, get stripped for Czerka and the Exchange, or fall under an armed frontier quarantine.";

/// Complete Entry #42 Rule 10 VO direction manifest for all 23 original spoken NPC entries in
/// `dantooine_politics.rs` (0 canonical voice cloning; wired live to verified bespoke 48 kHz
/// WAV + binary `LIP V1.0` pairs in `pack/override/pr_w5_dan01..23.{wav,lip}`).
pub const VO_ACTING_NOTES: &[VoActingNote] = &[
    // Elara Venn (601dan, pr_dp_trust) -- weathered, sharp-eyed agrarian factor; never naive.
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E0",
        entry_index: 0,
        proposed_vo_resref: "pr_w5_dan01",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: ELARA_E0_DONE_TRUST,
        acting_direction: "Steady, grounded relief with frontier pragmatism. Warmth kept understated; no melodrama, firm final cadence on 'on its own soil'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E1",
        entry_index: 1,
        proposed_vo_resref: "pr_w5_dan02",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: ELARA_E1_DONE_SYND,
        acting_direction: "Tight, bitter restraint -- cold anger held behind clenched composure rather than shouting. Heavy, deliberate weight on the final warning.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E2",
        entry_index: 2,
        proposed_vo_resref: "pr_w5_dan03",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: ELARA_E2_DONE_UNDIV,
        acting_direction: "Dry, wry frontier realism -- a faint bitter chuckle on the opening clause, settling into brisk, matter-of-fact respect.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E3",
        entry_index: 3,
        proposed_vo_resref: "pr_w5_dan04",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: ELARA_E3_OPEN,
        acting_direction: "Alert, assessing tone -- tired but sharp. Slight pause after 'glassed before' to measure the Exile, then brisk urgency laying out the threat to Khoonda.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E4",
        entry_index: 4,
        proposed_vo_resref: "pr_w5_dan05",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        text: ELARA_E4_DETAILS,
        acting_direction: "Incisive, unsentimental urgency. Sharp disdain on 'half a platoon and an invoice', dropping lower and fiercer on 'tenants on our own graves'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E5",
        entry_index: 5,
        proposed_vo_resref: "pr_w5_dan06",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: ELARA_E5_LS_OUTCOME,
        acting_direction: "Genuine exhale of tension -- surprised gratitude, honest and unvarnished, keeping the final 'Thank you' quiet and sincere.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E6",
        entry_index: 6,
        proposed_vo_resref: "pr_w5_dan07",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        text: ELARA_E6_DS_MARTIAL,
        acting_direction: "Shaken, conflicted intensity -- recoiling at the Exile's ruthlessness yet forced to admit its terrifying utility. Grim, chill resignation on 'who holds the leash'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E7",
        entry_index: 7,
        proposed_vo_resref: "pr_w5_dan08",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        text: ELARA_E7_PURPLE_OUTCOME,
        acting_direction: "Focused, steel-spined respect -- crisp cadence enumerating the charter terms, landing with hard-won resolve on 'We can live inside that bargain'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E8",
        entry_index: 8,
        proposed_vo_resref: "pr_w5_dan09",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        text: ELARA_E8_WIS15_REPLY,
        acting_direction: "Voice drops to a hushed, haunted hush -- breath caught on 'You feel it too?', rising with eerie clarity as she recalls her grandfather's warning about 'tapping the glass'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E9",
        entry_index: 9,
        proposed_vo_resref: "pr_w5_dan10",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        text: ELARA_E9_INT16_REPLY,
        acting_direction: "Sudden electric realization -- quickened breath on 'Wait -- pull those land-registry timestamps back up', then stark, chilling precision as the pattern clicks into place.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_TRUST,
        node_id: "E10",
        entry_index: 10,
        proposed_vo_resref: "pr_w5_dan22",
        speaker_name: "Elara Venn",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: ELARA_E10_DONE_EXTORT,
        acting_direction: "Guarded, wary relief -- grateful the foreclosures halted, yet keeping a clear-eyed, uneasy distance on 'not fool enough to think you did it out of charity'.",
    },
    // Dax Korren (601dan, pr_dp_salv) -- slick, unsentimental syndicate broker; pragmatic, never cartoonish.
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E0",
        entry_index: 0,
        proposed_vo_resref: "pr_w5_dan11",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: DAX_E0_DONE_SYND,
        acting_direction: "Crisp, self-satisfied business cadence -- relaxed confidence, light cynical edge on 'praying to the Republic Senate'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E1",
        entry_index: 1,
        proposed_vo_resref: "pr_w5_dan12",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: DAX_E1_DONE_TRUST,
        acting_direction: "Dry, biting sarcasm -- irritated professional contempt rather than tantrum, razor-sharp finish on 'a sheaf of wheat stops'.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E2",
        entry_index: 2,
        proposed_vo_resref: "pr_w5_dan13",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: DAX_E2_DONE_UNDIV,
        acting_direction: "Grudging, amused professional respect -- clipped merchant rhythm, genuinely impressed by the predictability of the Exile's charter.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E3",
        entry_index: 3,
        proposed_vo_resref: "pr_w5_dan14",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: DAX_E3_OPEN,
        acting_direction: "Casual, street-smart pitch -- direct eye-contact warmth without sycophancy, natural conversational pacing.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E4",
        entry_index: 4,
        proposed_vo_resref: "pr_w5_dan15",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: DAX_E4_DETAILS,
        acting_direction: "Unsentimental hard-sell -- steady, factual pressure laying out Khoonda's insolvency, leaning in slightly on the final offer.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E5",
        entry_index: 5,
        proposed_vo_resref: "pr_w5_dan16",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: DAX_E5_FORECLOSE,
        acting_direction: "Cold transactional satisfaction -- brisk, decisive closure, zero gloating; treats dispossession as routine accounting.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E6",
        entry_index: 6,
        proposed_vo_resref: "pr_w5_dan17",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        text: DAX_E6_EXTORT,
        acting_direction: "Startled, hands-up spike of adrenaline on 'Easy -- easy!', tightening into rattled, resentful compliance and a low, venomous parting warning.",
    },
    VoActingNote {
        module: "601dan",
        dlg_resref: DLG_DAN_SALV,
        node_id: "E7",
        entry_index: 7,
        proposed_vo_resref: "pr_w5_dan23",
        speaker_name: "Dax Korren",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: DAX_E7_DONE_EXTORT,
        acting_direction: "Flat, cold hostility -- clipped, drained of all merchant charm, low venom on 'take your credits and walk'.",
    },
    // Veyn Kell (605dan, pr_dp_audit) -- dry, clinical corporate appraiser at the Enclave ruins.
    VoActingNote {
        module: "605dan",
        dlg_resref: DLG_DAN_AUDITOR,
        node_id: "E0",
        entry_index: 0,
        proposed_vo_resref: "pr_w5_dan18",
        speaker_name: "Veyn Kell",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: VEYN_E0_DONE_PROTECT,
        acting_direction: "Dry, clipped bureaucratic annoyance -- cool detachment, slight cynical curl on 'Enjoy guarding charred stone'.",
    },
    VoActingNote {
        module: "605dan",
        dlg_resref: DLG_DAN_AUDITOR,
        node_id: "E1",
        entry_index: 1,
        proposed_vo_resref: "pr_w5_dan19",
        speaker_name: "Veyn Kell",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: VEYN_E1_DONE_EXPLOIT,
        acting_direction: "Cool, methodical efficiency -- matter-of-fact appraiser ticking off industrial yield with zero reverence for the ruins.",
    },
    VoActingNote {
        module: "605dan",
        dlg_resref: DLG_DAN_AUDITOR,
        node_id: "E2",
        entry_index: 2,
        proposed_vo_resref: "pr_w5_dan20",
        speaker_name: "Veyn Kell",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        text: VEYN_E2_OPEN,
        acting_direction: "Measured, observant field-auditor tone -- calm conversational warning about the flagstones, gesturing professionally toward the plaza console.",
    },
    VoActingNote {
        module: "605dan",
        dlg_resref: DLG_DAN_AUDITOR,
        node_id: "E3",
        entry_index: 3,
        proposed_vo_resref: "pr_w5_dan21",
        speaker_name: "Veyn Kell",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        text: VEYN_E3_DETAILS,
        acting_direction: "Sharp analytical focus -- faint intrigue on 'the audit logs still humming inside the plaza terminal', crisp stakes-setting on the three custody outcomes.",
    },
];

// ====================================================================================================
// Global Persistence & Helper Utilities (0 Vanilla Slots via Image::extended)
// ====================================================================================================

pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    for key in ALL_DAN_POL_GLOBALS {
        let bytes = key.as_bytes();
        if globals::find(&runner.server.globals, bytes).is_none() {
            let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
        }
    }
}

pub fn read_dan_pol_mask(runner: &Runner) -> u8 {
    faction_bridge::read_raw_u8(runner, GLOBAL_DAN_POL_M)
}

fn write_dan_pol_mask(runner: &mut Runner, val: u8) {
    ensure_globals(runner);
    faction_bridge::write_raw_u8(runner, GLOBAL_DAN_POL_M, val);
}

fn set_dan_pol_bits(runner: &mut Runner, bits: u8) {
    let cur = read_dan_pol_mask(runner);
    write_dan_pol_mask(runner, cur | bits);
}

/// Records `PR_CYCLE_MASK_A` bit 5 (`0x20` -- Republic Collapse Cadence) in `Image::extended`.
pub fn record_dantooine_cadence_bit(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    if (cur & CYCLE_A_BIT_DAN_CADENCE) != 0 {
        return false;
    }
    faction_bridge::write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cur | CYCLE_A_BIT_DAN_CADENCE);
    true
}

pub fn is_dantooine_cadence_recorded(runner: &Runner) -> bool {
    (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A) & CYCLE_A_BIT_DAN_CADENCE) != 0
}

fn active_module_lower(runner: &Runner) -> String {
    let m = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
}

fn push_system_notice(runner: &mut Runner, line: &str) {
    runner.server.barks.said.push(Said::Log {
        line: line.as_bytes().to_vec(),
    });
}

fn shift_alignment(runner: &mut Runner, owner: u32, align: i32, amount: i32) {
    if amount <= 0 {
        return;
    }
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(pc),
            Value::Int(align),
            Value::Int(amount),
            Value::Int(0),
        ],
        owner,
    );
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(pc), Value::Int(xp)], owner);
    if !had_table
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
    {
        c.data.stats.experience = c.data.stats.experience.saturating_add(xp as u32);
    }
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
    let Some(pc) = exile_pc(runner) else {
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

fn set_journal_state(runner: &mut Runner, state: i32, done: bool) {
    let _ = runner.engine_call(
        "AddJournalQuestEntry",
        &[
            Value::String(JRL_DAN_POLITICS.to_string()),
            Value::Int(state),
            Value::Int(1),
        ],
        0,
    );
    let plot_exo = Some(JRL_DAN_POLITICS.as_bytes().to_vec());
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
            .find(|e| e.plot_id.eq_ignore_ascii_case(JRL_DAN_POLITICS))
        {
            if entry.state < i64::from(state) {
                entry.state = i64::from(state);
            }
        } else {
            table.journal.push(tsl_formats::save::party::JournalEntry {
                plot_id: JRL_DAN_POLITICS.to_string(),
                state: i64::from(state),
                date: 0,
                time: 0,
            });
        }
    }
}

fn sync_journal(runner: &mut Runner) {
    let state = DantooineCharterState::from_mask(read_dan_pol_mask(runner));
    if let Some((stage, done)) = state.journal_progress() {
        set_journal_state(runner, stage, done);
    }
}

/// Resolves custom Journal entries for Dantooine Political Arbitration (pure ASCII, zero raw IDs).
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if !plot_id.eq_ignore_ascii_case(JRL_DAN_POLITICS) {
        return None;
    }
    let (body, done) = match state {
        10..=19 => (
            "Outside Khoonda, Land-Trust factor Elara Venn and Salvager Syndicate broker Dax Korren \
             are locked in a charter dispute over Dantooine's water deeds and the sealed Jedi Enclave \
             ruins.",
            false,
        ),
        20..=29 => (
            "One half of Dantooine's land and salvage dispute has been settled. The remaining charter \
             between Khoonda's plains and the Enclave ruin registry still awaits your ruling.",
            false,
        ),
        30.. => (
            "You have arbitrated both Khoonda's land deeds and the Jedi Enclave salvage charter, \
             determining whether Dantooine's frontier survives by settler stewardship, syndicate \
             extraction, or sovereign local defense.",
            true,
        ),
        _ => return None,
    };
    Some(("Khoonda Land & Enclave Charter", body, done, PLANET_DANTOOINE))
}

// ====================================================================================================
// Dialogue Builder Helpers (Pure ASCII, Rule 10 Strict Empty Sound / No VO)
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

/// Rule 10 compliant spoken dialogue entry: empty `speaker` (zero `GetSpeaker` aborts),
/// setting `no_vo = 0, sound_exists = 1, wait_flags = 2` when a verified bespoke `vo` ResRef
/// is supplied, and staying strictly silent when `vo` is empty.
fn voiced_entry(text: &str, vo: &str, script: &str, links: Vec<Link>) -> Node {
    let has_vo = !vo.is_empty();
    let link_count = links.len() as u32;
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
        links,
        link_count,
        source: 0,
    }
}

/// Strictly silent Rule 10 node for computer terminals and player replies.
fn node(text: &str, script: &str, links: Vec<Link>) -> Node {
    voiced_entry(text, "", script, links)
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
// 1. Khoonda Land-Trust Factor Elara Venn (`601dan`, `pr_dp_trust`)
// ====================================================================================================

pub fn build_trust_dlg() -> Dlg {
    let entries = vec![
        // E0: Resolved in favor of Land-Trust (Light or Martial Dark)
        voiced_entry(
            ELARA_E0_DONE_TRUST,
            "pr_w5_dan01",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E1: Resolved in favor of Salvager Syndicate (foreclosure / extortion)
        voiced_entry(
            ELARA_E1_DONE_SYND,
            "pr_w5_dan02",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E2: Resolved via Fierce Sovereign Undivided Frontier Charter
        voiced_entry(
            ELARA_E2_DONE_UNDIV,
            "pr_w5_dan03",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E3: Open greeting (Escape-safe: script == "")
        voiced_entry(
            ELARA_E3_OPEN,
            "pr_w5_dan04",
            "",
            vec![
                rlink(0),
                link(5, S_CHK_WIS15),
                link(6, S_CHK_INT16),
                rlink(7),
            ],
        ),
        // E4: Detailed breakdown & 3 charter choices (Light, Martial Dark, Sovereign Purple)
        voiced_entry(
            ELARA_E4_DETAILS,
            "pr_w5_dan05",
            "",
            vec![
                link(1, S_LAND_OPEN),
                link(2, S_LAND_OPEN),
                link(3, S_LAND_OPEN),
                link(5, S_CHK_WIS15),
                link(6, S_CHK_INT16),
                rlink(4),
            ],
        ),
        // E5: Light Side resolution reaction
        voiced_entry(
            ELARA_E5_LS_OUTCOME,
            "pr_w5_dan06",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E6: Brutal Martial Dark Side resolution reaction (pro-Khoonda dominance, zero cartoon evil)
        voiced_entry(
            ELARA_E6_DS_MARTIAL,
            "pr_w5_dan07",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E7: Fierce Sovereign Undivided/Purple Frontier Charter reaction
        voiced_entry(
            ELARA_E7_PURPLE_OUTCOME,
            "pr_w5_dan08",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E8: [Wisdom 15] Cycles deduction reaction (Republic Collapse Cadence)
        voiced_entry(
            ELARA_E8_WIS15_REPLY,
            "pr_w5_dan09",
            "",
            vec![link(0, S_LAND_OPEN), link(6, S_CHK_INT16), rlink(7)],
        ),
        // E9: [Intelligence 16] Cycles audit reaction (Republic Collapse Cadence)
        voiced_entry(
            ELARA_E9_INT16_REPLY,
            "pr_w5_dan10",
            "",
            vec![link(0, S_LAND_OPEN), link(5, S_CHK_WIS15), rlink(7)],
        ),
        // E10: Resolved via Cold Extortion on Dax Korren
        voiced_entry(
            ELARA_E10_DONE_EXTORT,
            "pr_w5_dan22",
            "",
            vec![link(5, S_CHK_WIS15), link(6, S_CHK_INT16), rlink(7)],
        ),
    ];
    let replies = vec![
        // R0: Ask for full stakes (Escape-safe journal briefing log only, zero rewards/globals)
        node(
            "Lay out the dispute between Khoonda's Land-Trust and Korren's syndicate.",
            S_ACT_BRIEF_LOG,
            vec![rlink(4)],
        ),
        // R1: Light Side commitment
        node(
            "[Light Side] Register my guarantee behind the Land-Trust. Khoonda's water deeds stay with the settlers who work this soil.",
            S_ACT_LAND_LS,
            vec![rlink(5)],
        ),
        // R2: Brutal / Judgmental Dark Side commitment (pro-Khoonda martial levy)
        node(
            "[Dark Side] The syndicate are scavengers, and your council is too soft to break them. Pay me a war levy, and I will crush Korren's claim under my own authority.",
            S_ACT_LAND_DS_MARTIAL,
            vec![rlink(6)],
        ),
        // R3: Fierce Sovereign Purple (Undivided) commitment
        node(
            "[Undivided] Neither Republic neglect nor Czerka foreclosures will hold this plain. Bind the charter: settlers keep soil title, salvagers pay a mandatory militia defense tithe.",
            S_ACT_LAND_PURPLE,
            vec![rlink(7)],
        ),
        // R4: Defer decision (Escape-safe)
        node(
            "I will hear Dax Korren's side of the ledger before I sign anything.",
            "",
            Vec::new(),
        ),
        // R5: [Wisdom 15] Cycles perception commit
        node(
            "[Wisdom 15] Look at how these families hold their ground after Ossus, the Mandalorian raids, and Malak's orbital strike. You are bracing for another siege because the Republic keeps abandoning this plain.",
            S_ACT_CYCLES_WIS15,
            vec![rlink(8)],
        ),
        // R6: [Intelligence 16] Cycles analytical audit commit
        node(
            "[Intelligence 16] Match your foreclosure notices against Republic garrison drawdowns: credit freezes, supply cuts, and mercenary charters hit Dantooine on the same interval after every war. That pattern is engineered, not bad luck.",
            S_ACT_CYCLES_INT16,
            vec![rlink(9)],
        ),
        // R7: Clean exit
        node("We are finished here.", "", Vec::new()),
    ];
    wrap_dlg(
        0,
        vec![
            link(10, S_LAND_IS_EXT),
            link(2, S_LAND_IS_UND),
            link(1, S_LAND_IS_SYND),
            link(0, S_LAND_DONE),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 2. Salvager Syndicate Factor Dax Korren (`601dan`, `pr_dp_salv`)
// ====================================================================================================

pub fn build_salv_dlg() -> Dlg {
    let entries = vec![
        // E0: Resolved via Syndicate foreclosure
        voiced_entry(DAX_E0_DONE_SYND, "pr_w5_dan11", "", vec![rlink(5)]),
        // E1: Resolved in favor of Land-Trust
        voiced_entry(DAX_E1_DONE_TRUST, "pr_w5_dan12", "", vec![rlink(5)]),
        // E2: Resolved via Fierce Sovereign Undivided Frontier Charter
        voiced_entry(DAX_E2_DONE_UNDIV, "pr_w5_dan13", "", vec![rlink(5)]),
        // E3: Open greeting (Escape-safe)
        voiced_entry(DAX_E3_OPEN, "pr_w5_dan14", "", vec![rlink(0), rlink(5)]),
        // E4: Balance-sheet pitch & choices
        voiced_entry(
            DAX_E4_DETAILS,
            "pr_w5_dan15",
            "",
            vec![
                link(1, S_LAND_OPEN),
                link(2, S_LAND_OPEN),
                link(3, S_LAND_OPEN),
                rlink(4),
            ],
        ),
        // E5: Syndicate foreclosure outcome
        voiced_entry(DAX_E5_FORECLOSE, "pr_w5_dan16", "", vec![rlink(5)]),
        // E6: Brutal extortion outcome
        voiced_entry(DAX_E6_EXTORT, "pr_w5_dan17", "", vec![rlink(5)]),
        // E7: Revisit after Cold Extortion
        voiced_entry(DAX_E7_DONE_EXTORT, "pr_w5_dan23", "", vec![rlink(5)]),
    ];
    let replies = vec![
        // R0: Hear the syndicate's pitch (Escape-safe journal briefing log only)
        node("Show me your balance sheet, Korren.", S_ACT_BRIEF_LOG, vec![rlink(4)]),
        // R1: Ruthless Dark Side foreclosure
        node(
            "[Dark Side] Sentiment will not arm Khoonda. Foreclose their water deeds, open the strip-salvage lanes to Czerka and the Exchange, and transfer my cut.",
            S_ACT_SALV_FORECLOSE,
            vec![rlink(5)],
        ),
        // R2: Cold Extortion Dark Side (shake down Korren without serving Czerka or Khoonda)
        node(
            "[Dark Side] Your backers think credits buy sovereignty on the Rim. Empty your syndicate escrow onto the table right now, or I bury your charter along with your crew.",
            S_ACT_SALV_EXTORT,
            vec![rlink(6)],
        ),
        // R3: Fierce Sovereign Purple (Undivided) charter imposed on Korren
        node(
            "[Undivided] You get audited salvage corridors -- nothing more. Khoonda keeps its soil deeds, your crews pay a mandatory militia defense tithe, and trespass forfeits your rigs.",
            S_ACT_LAND_PURPLE,
            vec![rlink(2)],
        ),
        // R4: Defer decision (Escape-safe)
        node("I will weigh both ledgers before I decide.", "", Vec::new()),
        // R5: Exit
        node("Done talking.", "", Vec::new()),
    ];
    wrap_dlg(
        0,
        vec![
            link(7, S_LAND_IS_EXT),
            link(2, S_LAND_IS_UND),
            link(0, S_LAND_IS_SYND),
            link(1, S_LAND_DONE),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 3. Salvage Auditor Veyn Kell (`605dan`, `pr_dp_audit`)
// ====================================================================================================

pub fn build_auditor_dlg() -> Dlg {
    let entries = vec![
        // E0: Enclave Ruin Charter protected / quarantined
        voiced_entry(VEYN_E0_DONE_PROTECT, "pr_w5_dan18", "", vec![rlink(2)]),
        // E1: Enclave Ruin Charter liquidated to Czerka/Exchange
        voiced_entry(VEYN_E1_DONE_EXPLOIT, "pr_w5_dan19", "", vec![rlink(2)]),
        // E2: Open greeting (Escape-safe)
        voiced_entry(VEYN_E2_OPEN, "pr_w5_dan20", "", vec![rlink(0), rlink(2)]),
        // E3: Details pointing to the Enclave Ruin Charter Terminal on the northwest ridge
        voiced_entry(VEYN_E3_DETAILS, "pr_w5_dan21", "", vec![rlink(1), rlink(2)]),
    ];
    let replies = vec![
        node(
            "What makes an old Enclave ridge terminal worth Czerka's attention?",
            S_ACT_BRIEF_LOG,
            vec![rlink(3)],
        ),
        node(
            "I will inspect the Enclave charter terminal myself.",
            "",
            Vec::new(),
        ),
        node("Keep out of my way.", "", Vec::new()),
    ];
    wrap_dlg(
        0,
        vec![
            link(1, S_RUIN_IS_EXP),
            link(0, S_RUIN_DONE),
            rlink(2),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 4. Enclave Ruin Charter Terminal (`605dan`, `pr_dp_enclv` -- Computer Interface)
// ====================================================================================================

pub fn build_enclave_term_dlg() -> Dlg {
    let entries = vec![
        // E0: Terminal overview when Enclave Charter is already settled
        node(
            "[DANTOOINE ENCLAVE REGISTRY TERMINAL -- CUSTODY SEAL COMMITTED]\n\
             The Enclave sublevel custody charter is already logged on the planetary ledger. \
             Archived land-tax rolls and war-damage timestamps remain readable.",
            "",
            vec![
                link(3, S_CHK_WIS15),
                link(4, S_CHK_INT16),
                link(5, S_CHK_GOTO),
                rlink(6),
            ],
        ),
        // E1: Active Enclave Ruin & Sublevel Salvage Arbitration terminal (Escape-safe, <= 280c Rule 9)
        node(
            "[ENCLAVE REGISTRY -- CHARTER PENDING]\n\
             Two writs await signature for the sublevel vaults: a Khoonda Protection Seal and \
             a Czerka-Exchange Strip-Salvage Permit. Forty years of land-tax rolls, Ossus \
             filings, and Malak strike logs are queued.",
            "",
            vec![
                link(0, S_RUIN_OPEN),
                link(1, S_RUIN_OPEN),
                link(2, S_RUIN_OPEN),
                link(3, S_CHK_WIS15),
                link(4, S_CHK_INT16),
                link(5, S_CHK_GOTO),
                rlink(6),
            ],
        ),
        // E2: Charter committed confirmation
        node(
            "[CHARTER COMMITTED -- PLANETARY LEDGER UPDATED]\n\
             Encryption seals cycle across the Enclave registry bus. Custody telemetry has been \
             transmitted to Khoonda Administration and off-world brokerage relays.",
            "",
            vec![
                link(3, S_CHK_WIS15),
                link(4, S_CHK_INT16),
                link(5, S_CHK_GOTO),
                rlink(6),
            ],
        ),
        // E3: [Wisdom 15] Concrete frontier-collapse archive readout (Entry #138, <= 280c Rule 9)
        node(
            "[ENCLAVE AUDIT -- COLLAPSE PATTERN]\n\
             Four survey layers sit in one vault: 3996 BBY Ossus refugee grants, 3963 BBY \
             Mandalorian levies, 3956 BBY strike logs, and current water foreclosures. Every \
             rebuild stalled once Senate relief pulled back.",
            "",
            vec![
                link(0, S_RUIN_OPEN),
                link(1, S_RUIN_OPEN),
                link(2, S_RUIN_OPEN),
                link(4, S_CHK_INT16),
                link(5, S_CHK_GOTO),
                rlink(6),
            ],
        ),
        // E4: [Intelligence 16] Concrete ledger correlation audit readout (Entry #138, <= 280c Rule 9)
        node(
            "[LEDGER AUDIT -- SUPPLY COLLAPSE VERIFIED]\n\
             Cross-indexing forty years of Dantooine tax rolls, freight surcharges, and \
             garrison drawdowns shows an 18-to-30-month lag: border funding dries up right \
             before each Rim incursion. The exposure is structural.",
            "",
            vec![
                link(0, S_RUIN_OPEN),
                link(1, S_RUIN_OPEN),
                link(2, S_RUIN_OPEN),
                link(3, S_CHK_WIS15),
                link(5, S_CHK_GOTO),
                rlink(6),
            ],
        ),
        // E5: Lock-safe G0-T0 Shadow Network stabilization telemetry confirmation
        node(
            "[ENCRYPTED BURST ACKNOWLEDGED -- SHADOW STABILIZATION CHANNEL]\n\
             Khoonda grain output, Enclave salvage audits, and frontier credit bottlenecks have \
             been mirrored to G0-T0's Republic stabilization ledger without exposing local settler \
             identities.",
            "",
            vec![
                link(0, S_RUIN_OPEN),
                link(1, S_RUIN_OPEN),
                link(2, S_RUIN_OPEN),
                link(3, S_CHK_WIS15),
                link(4, S_CHK_INT16),
                rlink(6),
            ],
        ),
    ];
    let replies = vec![
        // R0: Light Side -- Khoonda Municipal Protection Seal
        node(
            "[Light Side] Seal the Enclave sublevel vaults under Khoonda municipal custody and void every syndicate salvage permit.",
            S_ACT_RUIN_LS,
            vec![rlink(2)],
        ),
        // R1: Brutal Dark Side -- Liquidate relics to Czerka & Exchange
        node(
            "[Dark Side] Authorize Czerka and Exchange heavy cutters to strip the sublevel vaults clean, and route the brokerage commission to my account.",
            S_ACT_RUIN_DS,
            vec![rlink(2)],
        ),
        // R2: Fierce Sovereign Purple (Undivided) -- Frontier Salvage Quarantine
        node(
            "[Undivided] Impose a sovereign frontier quarantine: tithe usable medical and defense hardware to Khoonda's militia, and lock hazardous Jedi relics beyond both corporate and Council hands.",
            S_ACT_RUIN_PURPLE,
            vec![rlink(2)],
        ),
        // R3: [Wisdom 15] Cycles concrete forensic commit (Entry #138)
        node(
            "[Wisdom 15] Pull the 3996 BBY Ossus refugee filings beside Malak's strike logs and this year's foreclosures -- read why Dantooine never gets ten quiet years to rebuild.",
            S_ACT_CYCLES_WIS15,
            vec![rlink(3)],
        ),
        // R4: [Intelligence 16] Cycles analytical ledger audit commit (Entry #138)
        node(
            "[Intelligence 16] Cross-index forty years of Dantooine tax rolls, garrison drawdowns, and war-damage timestamps to test whether Republic border collapse repeats on a schedule.",
            S_ACT_CYCLES_INT16,
            vec![rlink(4)],
        ),
        // R5: G0-T0 Shadow Network telemetry route (gated by is_goto_unlocked)
        node(
            "[G0-T0 Network] Mirror Khoonda's supply and salvage telemetry into G0-T0's Republic stabilization channel.",
            S_ACT_GOTO_ROUTE,
            vec![rlink(5)],
        ),
        // R6: Log out (Escape-safe)
        node("[Log out]", "", Vec::new()),
    ];
    wrap_dlg(1, vec![link(0, S_RUIN_DONE), rlink(1)], entries, replies)
}

pub fn register_dialogues(runner: &mut Runner) {
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_DAN_TRUST, build_trust_dlg());
    d.register_custom_dlg(DLG_DAN_SALV, build_salv_dlg());
    d.register_custom_dlg(DLG_DAN_AUDITOR, build_auditor_dlg());
    d.register_custom_dlg(DLG_DAN_ENCLAVE, build_enclave_term_dlg());
}

// ====================================================================================================
// Custom Object Script & Dialogue Conditional/Action Dispatch (Escape-Safe & Idempotent)
// ====================================================================================================

fn start_custom_conversation(runner: &mut Runner, self_object: u32, dlg_name: &str) {
    register_dialogues(runner);
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, dlg_name, pc) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, pc, dlg_name, 0);
    }
}

/// Handles `ScriptDialogue` / `OnUsed` for Dantooine Politics NPCs and Enclave Charter Terminal.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        S_OBJ_TRUST => {
            start_custom_conversation(runner, self_object, DLG_DAN_TRUST);
            true
        }
        S_OBJ_SALV => {
            start_custom_conversation(runner, self_object, DLG_DAN_SALV);
            true
        }
        S_OBJ_AUDITOR => {
            start_custom_conversation(runner, self_object, DLG_DAN_AUDITOR);
            true
        }
        S_OBJ_ENCLAVE => {
            start_custom_conversation(runner, self_object, DLG_DAN_ENCLAVE);
            true
        }
        _ => false,
    }
}

/// Handles all Dantooine Politics dialogue conditionals and Escape-safe reply commit actions.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    let lower = name.to_ascii_lowercase();
    let mask = read_dan_pol_mask(runner);
    match lower.as_str() {
        // --- Conditionals ---
        S_LAND_OPEN => Some(Some(i32::from((mask & DAN_POL_LAND_RESOLVED) == 0))),
        S_LAND_DONE => Some(Some(i32::from((mask & DAN_POL_LAND_RESOLVED) != 0))),
        S_LAND_IS_SYND => Some(Some(i32::from(
            (mask & DAN_POL_LAND_RESOLVED) != 0
                && (mask & DAN_POL_LAND_OUTCOME_MASK) == DAN_POL_LAND_SYNDICATE,
        ))),
        S_LAND_IS_UND => Some(Some(i32::from(
            (mask & DAN_POL_LAND_RESOLVED) != 0
                && (mask & DAN_POL_LAND_OUTCOME_MASK) == DAN_POL_LAND_UNDIVIDED,
        ))),
        S_LAND_IS_EXT => Some(Some(i32::from(
            (mask & DAN_POL_LAND_RESOLVED) != 0
                && (mask & DAN_POL_LAND_OUTCOME_MASK) == DAN_POL_LAND_EXTORTED,
        ))),
        S_RUIN_OPEN => Some(Some(i32::from((mask & DAN_POL_RUIN_RESOLVED) == 0))),
        S_RUIN_DONE => Some(Some(i32::from((mask & DAN_POL_RUIN_RESOLVED) != 0))),
        S_RUIN_IS_EXP => Some(Some(i32::from(
            (mask & DAN_POL_RUIN_RESOLVED) != 0 && (mask & DAN_POL_RUIN_EXPLOITED) != 0,
        ))),
        S_CHK_WIS15 => Some(Some(i32::from(
            (mask & DAN_POL_CYCLES_WIS15) == 0 && exile_effective_wisdom(runner) >= DAN_CYCLES_WIS_DC,
        ))),
        S_CHK_INT16 => Some(Some(i32::from(
            (mask & DAN_POL_CYCLES_INT16) == 0
                && exile_effective_intelligence(runner) >= DAN_CYCLES_INT_DC,
        ))),
        S_CHK_GOTO => Some(Some(i32::from(
            (mask & DAN_POL_GOTO_CHANNEL) == 0 && is_goto_unlocked(runner),
        ))),

        // --- Escape-Safe Reply Commit Actions (Strictly Idempotent via PR_DAN_POL_M) ---
        S_ACT_BRIEF_LOG => {
            if (mask & (DAN_POL_LAND_RESOLVED | DAN_POL_RUIN_RESOLVED)) == 0 {
                set_journal_state(runner, 10, false);
            }
            Some(None)
        }
        S_ACT_LAND_LS => {
            if (mask & DAN_POL_LAND_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_LAND_RESOLVED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Khoonda Land-Trust deeds protected",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -6,
                    "Syndicate land foreclosure blocked",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -5,
                    "Czerka water-claim buyout rejected",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 3);
                award_xp(runner, owner, 400);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Khoonda Land-Trust Charter sealed under settler stewardship.",
                );
            }
            Some(None)
        }
        S_ACT_LAND_DS_MARTIAL => {
            if (mask & DAN_POL_LAND_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_LAND_RESOLVED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    5,
                    "Khoonda farms held under martial levy",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -8,
                    "Syndicate claims broken by force",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -6,
                    "Czerka foreclosure voided by war levy",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 4);
                award_credits(runner, owner, 400);
                award_xp(runner, owner, 400);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Khoonda Land-Trust secured under a ruthless martial defense levy.",
                );
            }
            Some(None)
        }
        S_ACT_LAND_PURPLE => {
            if (mask & DAN_POL_LAND_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_LAND_RESOLVED | DAN_POL_LAND_UNDIVIDED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Khoonda sovereign frontier charter enacted",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    4,
                    "Audited salvage corridor licensed",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -4,
                    "Syndicate extortion curbed by militia tithe",
                );
                let _ = award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Sovereign Khoonda Frontier Charter bound with mandatory militia salvage tithe.",
                );
            }
            Some(None)
        }
        S_ACT_SALV_FORECLOSE => {
            if (mask & DAN_POL_LAND_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_LAND_RESOLVED | DAN_POL_LAND_SYNDICATE);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    10,
                    "Khoonda water and salvage deeds foreclosed",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    10,
                    "Syndicate strip-salvage monopoly granted",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    -12,
                    "Khoonda settler deeds surrendered to syndicate",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 4);
                award_credits(runner, owner, 600);
                award_xp(runner, owner, 400);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Khoonda water deeds foreclosed to the Salvager Syndicate consortium.",
                );
            }
            Some(None)
        }
        S_ACT_SALV_EXTORT => {
            if (mask & DAN_POL_LAND_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_LAND_RESOLVED | DAN_POL_LAND_EXTORTED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -6,
                    "Syndicate escrow seized by force",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -4,
                    "Czerka salvage financing disrupted",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 3);
                award_credits(runner, owner, 500);
                award_xp(runner, owner, 400);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Syndicate escrow seized; Dax Korren's Dantooine table broken.",
                );
            }
            Some(None)
        }
        S_ACT_RUIN_LS => {
            if (mask & DAN_POL_RUIN_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_RUIN_RESOLVED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Enclave vaults sealed under Khoonda custody",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -6,
                    "Black-market Enclave relic auction denied",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -6,
                    "Czerka Enclave strip-mining permit voided",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 3);
                award_xp(runner, owner, 450);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Enclave sublevel vaults sealed under Khoonda municipal protection.",
                );
            }
            Some(None)
        }
        S_ACT_RUIN_DS => {
            if (mask & DAN_POL_RUIN_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_RUIN_RESOLVED | DAN_POL_RUIN_EXPLOITED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    10,
                    "Enclave sublevel relics liquidated to Czerka",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    8,
                    "Enclave salvage brokerage opened",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    -10,
                    "Jedi Enclave vaults stripped for profit",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 4);
                award_credits(runner, owner, 550);
                award_xp(runner, owner, 450);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Enclave sublevel vaults cleared for Czerka-Exchange liquidation.",
                );
            }
            Some(None)
        }
        S_ACT_RUIN_PURPLE => {
            if (mask & DAN_POL_RUIN_RESOLVED) == 0 {
                set_dan_pol_bits(runner, DAN_POL_RUIN_RESOLVED);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Enclave defense hardware tithed to Khoonda",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    4,
                    "Non-volatile Enclave scrap released under audit",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -4,
                    "Enclave relic smuggling sealed off",
                );
                let _ = award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 500);
                sync_journal(runner);
                push_system_notice(
                    runner,
                    "Enclave Ruin Quarantine enacted: militia armed, hazardous relics locked.",
                );
            }
            Some(None)
        }
        S_ACT_CYCLES_WIS15 => {
            // Action-side DC re-verification prevents direct script bypass.
            // Purely factual Cycles perception stays alignment-neutral (no center-pull on pure LS/DS).
            let state = DantooineCharterState::from_mask(mask);
            if state.can_run_wis_audit(exile_effective_wisdom(runner)) {
                set_dan_pol_bits(runner, DAN_POL_CYCLES_WIS15);
                let _ = record_dantooine_cadence_bit(runner);
                award_xp(runner, owner, 350);
                push_system_notice(
                    runner,
                    "Cycles Insight Recorded: Dantooine frontier-collapse pattern logged across four decades.",
                );
            }
            Some(None)
        }
        S_ACT_CYCLES_INT16 => {
            // Action-side DC re-verification prevents direct script bypass.
            // Purely factual Cycles audit stays alignment-neutral (no center-pull on pure LS/DS).
            let state = DantooineCharterState::from_mask(mask);
            if state.can_run_int_audit(exile_effective_intelligence(runner)) {
                set_dan_pol_bits(runner, DAN_POL_CYCLES_INT16);
                let _ = record_dantooine_cadence_bit(runner);
                award_xp(runner, owner, 400);
                push_system_notice(
                    runner,
                    "Cycles Audit Recorded: Dantooine tax-roll and garrison drawdown intervals verified.",
                );
            }
            Some(None)
        }
        S_ACT_GOTO_ROUTE => {
            // Strictly lock-safe: re-verifies is_goto_unlocked inside the commit action.
            if (mask & DAN_POL_GOTO_CHANNEL) == 0 && is_goto_unlocked(runner) {
                set_dan_pol_bits(runner, DAN_POL_GOTO_CHANNEL);
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    10,
                    "Dantooine stabilization telemetry mirrored",
                );
                let _ = adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    4,
                    "Khoonda supply bottleneck flagged for routing",
                );
                award_xp(runner, owner, 250);
                push_system_notice(
                    runner,
                    "Dantooine frontier telemetry mirrored to G0-T0's stabilization channel.",
                );
            }
            Some(None)
        }
        _ => None,
    }
}

// ====================================================================================================
// Entity Spawners & Idempotent Module Hook (`601dan` & `605dan`)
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
fn spawn_political_npc(
    runner: &mut Runner,
    tag: &[u8],
    name: &str,
    appearance: u16,
    gender: u8,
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
    c.stats.gender = gender;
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
fn spawn_enclave_console(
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
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file = |n: &str, ty: tsl_formats::ResType| resman.read(n, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    true
}

/// True while the Battle of Khoonda siege on `601dan` is actively underway (`601DAN_Battle_Start > 0`
/// and `601DAN_Winners == 0`). Civilian political factors stay off the plaza during the live assault.
pub fn is_khoonda_battle_active(runner: &Runner) -> bool {
    faction_bridge::read_global_any(runner, "601DAN_Battle_Start") > 0
        && faction_bridge::read_global_any(runner, "601DAN_Winners") == 0
}

/// Ensures Dantooine Political Arbitration & Enclave Ruin Charter hooks are spawned across
/// `601dan` and `605dan`. 100% idempotent; returns count of newly spawned entities.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let module = active_module_lower(runner);
    if !matches!(module.as_str(), "601dan" | "605dan") {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0usize;
    match module.as_str() {
        "601dan" => {
            if is_khoonda_battle_active(runner) {
                return 0;
            }
            if spawn_political_npc(
                runner,
                TAG_DAN_TRUST,
                "Elara Venn (Khoonda Land-Trust)",
                APP_ELARA_VENN,
                1,
                POS_601_DAN_TRUST,
                YAW_601_DAN_TRUST,
                DLG_DAN_TRUST,
                S_OBJ_TRUST,
            ) {
                added += 1;
            }
            if spawn_political_npc(
                runner,
                TAG_DAN_SALV,
                "Dax Korren (Salvager Syndicate)",
                APP_DAX_KORREN,
                0,
                POS_601_DAN_SALV,
                YAW_601_DAN_SALV,
                DLG_DAN_SALV,
                S_OBJ_SALV,
            ) {
                added += 1;
            }
        }
        "605dan" => {
            if spawn_political_npc(
                runner,
                TAG_DAN_AUDITOR,
                "Veyn Kell (Salvage Auditor)",
                APP_VEYN_KELL,
                0,
                POS_605_DAN_AUDITOR,
                YAW_605_DAN_AUDITOR,
                DLG_DAN_AUDITOR,
                S_OBJ_AUDITOR,
            ) {
                added += 1;
            }
            if spawn_enclave_console(
                runner,
                TAG_DAN_ENCLAVE_TERM,
                TPL_DAN_ENCLAVE_TERM,
                "Enclave Ruin Charter Terminal",
                PLC_APP_COMP_DARK,
                POS_605_DAN_ENCLAVE_TERM,
                YAW_605_DAN_ENCLAVE_TERM,
                DLG_DAN_ENCLAVE,
                S_OBJ_ENCLAVE,
            ) {
                added += 1;
            }
        }
        _ => {}
    }
    added
}

// ====================================================================================================
// Unit & Live Retail Walkmesh / Dialogue Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disturbances::GLOBAL_UNDIVIDED_PTS;
    use crate::faction_bridge::{GLOBAL_GOTO_UNLOCKED, get_rep};
    use crate::script::Runner;
    use crate::server::{Server, SimArea};
    use tsl_nwscript::commands::globals;
    use tsl_world::effects::{Effect, GameEffect};

    fn minimal_runner(module: &str, int_score: u8, wis_score: u8) -> Runner {
        let mut s = Server::blank_for_test();
        s.module.name = module.to_string();
        s.module.entry_area = module.to_string();
        let area_id = s.ids.allocate(false);
        let mut area_hdr = tsl_world::Area::new(area_id);
        area_hdr.tag = module.as_bytes().to_vec();
        s.area = Some(SimArea::new(
            area_hdr,
            tsl_walkmesh::test_mesh::two_rooms(),
        ));

        let pc_id = s.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.abilities = [10, 10, int_score, wis_score, 10, 10];
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        s.register_creature(pc, None);
        s.party.creatures = vec![pc_id.0];
        s.party.controlled = Some(pc_id.0);

        Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap())
    }

    fn all_dlgs() -> [(&'static str, Dlg); 4] {
        [
            (DLG_DAN_TRUST, build_trust_dlg()),
            (DLG_DAN_SALV, build_salv_dlg()),
            (DLG_DAN_AUDITOR, build_auditor_dlg()),
            (DLG_DAN_ENCLAVE, build_enclave_term_dlg()),
        ]
    }

    fn node_text(n: &Node) -> String {
        n.text
            .as_ref()
            .and_then(|lt| lt.strings.first())
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default()
    }

    #[test]
    fn rule_8_9_10_invariants_pure_ascii_empty_sound_and_vo_manifest_parity() {
        // 1. Every DLG node across all 4 dialogues has pure 7-bit ASCII, zero '*'/'{}', zero
        //    raw internal IDs, empty speaker (zero GetSpeaker aborts), live bespoke VO bindings
        //    matching VO_ACTING_NOTES on all 23 spoken NPC entries, and strictly silent terminal
        //    / reply nodes.
        let mut known_scripts: std::collections::HashSet<&str> =
            ALL_DAN_POL_RESREFS.iter().copied().collect();
        known_scripts.insert("");
        let expected_vo_map: std::collections::HashMap<(&str, usize), &str> = VO_ACTING_NOTES
            .iter()
            .map(|n| ((n.dlg_resref, n.entry_index), n.proposed_vo_resref))
            .collect();

        for (dlg_name, dlg) in all_dlgs() {
            assert!(!dlg.starting.is_empty(), "{dlg_name}: missing starting links");
            for (ei, e) in dlg.entries.iter().enumerate() {
                assert!(e.speaker.is_empty(), "{dlg_name} E{ei}: speaker must be empty");
                if let Some(&expected_vo) = expected_vo_map.get(&(dlg_name, ei)) {
                    assert_eq!(
                        e.sound,
                        res(expected_vo),
                        "{dlg_name} E{ei}: must bind bespoke VO '{expected_vo}'"
                    );
                    assert_eq!(e.sound_exists, 1, "{dlg_name} E{ei}: sound_exists must be 1");
                    assert_eq!(e.no_vo, 0, "{dlg_name} E{ei}: no_vo must be 0");
                    assert_eq!(e.wait_flags, 2, "{dlg_name} E{ei}: wait_flags must be 2");
                } else {
                    assert_eq!(
                        e.sound, [0; 16],
                        "{dlg_name} E{ei}: terminal/silent entry must have sound == [0; 16]"
                    );
                    assert_eq!(e.sound_exists, 0, "{dlg_name} E{ei}: silent sound_exists must be 0");
                    assert_eq!(e.no_vo, 1, "{dlg_name} E{ei}: silent no_vo must be 1");
                    assert_eq!(e.wait_flags, 0, "{dlg_name} E{ei}: silent wait_flags must be 0");
                }
                assert_eq!(
                    e.script, [0; 16],
                    "{dlg_name} E{ei}: Escape-safety requires entry script == [0; 16]"
                );
                let txt = node_text(e);
                assert!(!txt.is_empty(), "{dlg_name} E{ei}: empty text");
                assert!(txt.is_ascii(), "{dlg_name} E{ei}: non-ASCII prose");
                assert!(!txt.contains('*') && !txt.contains('{') && !txt.contains('}'));
                assert!(!txt.contains("PR_") && !txt.contains("601dan") && !txt.contains("605dan"));
                assert!(
                    !txt.contains("God ")
                        && !txt.contains("Thirty years")
                        && !txt.contains("Kun's burn")
                        && !txt.contains("tell Korren's backers"),
                    "{dlg_name} E{ei}: canon/register regression"
                );
                for lk in &e.links {
                    assert!(
                        (lk.index as usize) < dlg.replies.len(),
                        "{dlg_name} E{ei}: link reply index {} OOB",
                        lk.index
                    );
                    let act_end = lk.active.iter().position(|&b| b == 0).unwrap_or(16);
                    let act = std::str::from_utf8(&lk.active[..act_end]).unwrap();
                    assert!(known_scripts.contains(act), "{dlg_name} E{ei}: unknown active '{act}'");
                }
            }
            for (ri, r) in dlg.replies.iter().enumerate() {
                assert!(r.speaker.is_empty(), "{dlg_name} R{ri}: speaker must be empty");
                assert_eq!(r.sound, [0; 16], "{dlg_name} R{ri}: Rule 10 sound must be [0; 16]");
                assert_eq!(r.sound_exists, 0, "{dlg_name} R{ri}: Rule 10 sound_exists must be 0");
                assert_eq!(r.no_vo, 1, "{dlg_name} R{ri}: Rule 10 no_vo must be 1");
                let scr_end = r.script.iter().position(|&b| b == 0).unwrap_or(16);
                let scr = std::str::from_utf8(&r.script[..scr_end]).unwrap();
                assert!(known_scripts.contains(scr), "{dlg_name} R{ri}: unknown script '{scr}'");
                let txt = node_text(r);
                assert!(!txt.is_empty(), "{dlg_name} R{ri}: empty text");
                assert!(txt.is_ascii(), "{dlg_name} R{ri}: non-ASCII prose");
                assert!(!txt.contains('*') && !txt.contains('{') && !txt.contains('}'));
                assert!(!txt.contains("PR_") && !txt.contains("601dan") && !txt.contains("605dan"));
                for lk in &r.links {
                    assert!(
                        (lk.index as usize) < dlg.entries.len(),
                        "{dlg_name} R{ri}: link entry index {} OOB",
                        lk.index
                    );
                    let act_end = lk.active.iter().position(|&b| b == 0).unwrap_or(16);
                    let act = std::str::from_utf8(&lk.active[..act_end]).unwrap();
                    assert!(known_scripts.contains(act), "{dlg_name} R{ri}: unknown active '{act}'");
                }
            }
            for (si, lk) in dlg.starting.iter().enumerate() {
                assert!((lk.index as usize) < dlg.entries.len(), "{dlg_name} S{si} OOB");
                let act_end = lk.active.iter().position(|&b| b == 0).unwrap_or(16);
                let act = std::str::from_utf8(&lk.active[..act_end]).unwrap();
                assert!(known_scripts.contains(act), "{dlg_name} S{si}: unknown active '{act}'");
            }
        }

        // 2. VO_ACTING_NOTES exact verbatim parity with every spoken NPC entry + Entry #42 schema.
        let dlgs_map: std::collections::HashMap<&str, Dlg> = all_dlgs().into_iter().collect();
        let mut seen_vo = std::collections::HashSet::new();
        assert_eq!(VO_ACTING_NOTES.len(), 23);
        for note in VO_ACTING_NOTES {
            assert!(note.proposed_vo_resref.len() <= 16);
            assert!(
                note.proposed_vo_resref
                    .bytes()
                    .all(|b| b.is_ascii() && !b.is_ascii_uppercase())
            );
            assert!(
                seen_vo.insert(note.proposed_vo_resref),
                "duplicate VO resref {}",
                note.proposed_vo_resref
            );
            assert!(!note.canonical_no_clone, "all Dantooine Politics NPCs are original non-clones");
            assert!(matches!(
                note.dramatic_stakes,
                "routine" | "tense" | "high_stakes" | "climactic"
            ));
            assert!(note.text.is_ascii() && !note.text.is_empty());
            assert!(note.acting_direction.is_ascii() && !note.acting_direction.is_empty());
            let dlg = dlgs_map.get(note.dlg_resref).expect("valid dlg_resref");
            let live_text = node_text(&dlg.entries[note.entry_index]);
            assert_eq!(
                live_text, note.text,
                "VO_ACTING_NOTES drift on {} {}",
                note.dlg_resref, note.node_id
            );

            // Verify matching on-disk 48 kHz mono PCM16 WAV + binary LIP V1.0 in pack/override/.
            let pack_override = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("pack")
                .join("override");
            let wav_path = pack_override.join(format!("{}.wav", note.proposed_vo_resref));
            let lip_path = pack_override.join(format!("{}.lip", note.proposed_vo_resref));
            let wav_bytes = std::fs::read(&wav_path)
                .unwrap_or_else(|e| panic!("missing WAV {}: {e}", wav_path.display()));
            assert!(wav_bytes.len() > 44 && &wav_bytes[0..4] == b"RIFF" && &wav_bytes[8..12] == b"WAVE");
            assert_eq!(u16::from_le_bytes([wav_bytes[20], wav_bytes[21]]), 1, "PCM16");
            assert_eq!(u16::from_le_bytes([wav_bytes[22], wav_bytes[23]]), 1, "mono");
            assert_eq!(
                u32::from_le_bytes([wav_bytes[24], wav_bytes[25], wav_bytes[26], wav_bytes[27]]),
                48_000,
                "48 kHz"
            );
            let lip_bytes = std::fs::read(&lip_path)
                .unwrap_or_else(|e| panic!("missing LIP {}: {e}", lip_path.display()));
            let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                .unwrap_or_else(|e| panic!("invalid LIP {}: {e:?}", lip_path.display()));
            assert!(lip.length > 0.5 && lip.curve(0.0).is_some(), "valid LIP curve");
        }

        // 3. Journal entries pure ASCII, planetary.2da row 0 (Dantooine), and zero leaked IDs.
        assert_eq!(PLANET_DANTOOINE, 0);
        for state in [10, 20, 30] {
            let (title, body, _done, planet) =
                custom_journal_entry(JRL_DAN_POLITICS, state).expect("journal entry");
            assert_eq!(planet, PLANET_DANTOOINE);
            assert_eq!(planet, 0);
            assert!(title.is_ascii() && body.is_ascii());
            assert!(!body.contains("PR_") && !body.contains("601dan") && !body.contains("605dan"));
        }
        assert!(custom_journal_entry("other_plot", 10).is_none());
    }

    #[test]
    fn globals_persist_in_image_extended_with_zero_vanilla_slots() {
        let mut r = minimal_runner("601dan", 16, 15);
        let vanilla_before = globals::count(&r.server.globals, globals::KIND_NUMBER);
        ensure_globals(&mut r);
        set_dan_pol_bits(&mut r, DAN_POL_LAND_RESOLVED | DAN_POL_CYCLES_WIS15);
        assert!(record_dantooine_cadence_bit(&mut r));
        assert!(!record_dantooine_cadence_bit(&mut r), "idempotent cadence bit");
        assert_eq!(
            globals::count(&r.server.globals, globals::KIND_NUMBER),
            vanilla_before,
            "PR_DAN_POL_M & PR_CYCLE_MASK_A MUST consume 0 vanilla KIND_NUMBER slots"
        );
        assert!(
            r.server
                .globals
                .extended
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(GLOBAL_DAN_POL_M.as_bytes())),
            "PR_DAN_POL_M stored in Image::extended"
        );
        assert!(
            r.server
                .globals
                .extended
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(GLOBAL_CYCLE_MASK_A.as_bytes())),
            "PR_CYCLE_MASK_A stored in Image::extended"
        );
        assert_eq!(
            read_dan_pol_mask(&r),
            DAN_POL_LAND_RESOLVED | DAN_POL_CYCLES_WIS15
        );
        assert!(is_dantooine_cadence_recorded(&r));
        assert_eq!(
            faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_A) & CYCLE_A_BIT_DAN_CADENCE,
            0x20
        );

        // Verify binary GLOBALVARS.res write_table / load roundtrip preserves both keys with 0 vanilla slots.
        let raw_bytes = tsl_world::save::globals::write_table(&r.server.globals);
        let mut restored = tsl_world::save::globals::new_table();
        let report = tsl_world::save::globals::load(&mut restored, &raw_bytes)
            .expect("GLOBALVARS.res roundtrip load");
        assert!(report.clean(), "clean GLOBALVARS.res roundtrip: {:?}", report.why());
        assert_eq!(
            globals::count(&restored, globals::KIND_NUMBER),
            0,
            "restored vanilla slots MUST stay 0"
        );
        assert_eq!(
            globals::get_value_number(&restored, GLOBAL_DAN_POL_M.as_bytes()).1,
            DAN_POL_LAND_RESOLVED | DAN_POL_CYCLES_WIS15
        );
        assert_eq!(
            globals::get_value_number(&restored, GLOBAL_CYCLE_MASK_A.as_bytes()).1,
            CYCLE_A_BIT_DAN_CADENCE
        );
    }

    #[test]
    fn live_dialogue_begin_escape_abort_and_reply_commit_e2e() {
        let mut r = minimal_runner("601dan", 16, 15);
        assert_eq!(ensure_module_hooks(&mut r), 2);
        let trust_id = find_creature_by_tag(&r, TAG_DAN_TRUST).expect("Elara Venn");
        let pc = exile_pc(&r).unwrap();
        let xp0 = r.creature_of(pc).unwrap().data.stats.experience;

        // 1. Open live conversation with Elara Venn and immediately abort (Escape-key simulation).
        assert!(run_custom_object_script(&mut r, S_OBJ_TRUST, trust_id));
        assert_eq!(
            r.server.dialogue.owned(trust_id).map(|d| d.resref.as_str()),
            Some(DLG_DAN_TRUST)
        );
        let mut quiet = crate::script::Quiet;
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        // Simulate Escape/abort closing the dialog cleanly without picking any commit reply.
        let _ = crate::dialogue::reply_dialog(
            &mut r,
            &mut quiet,
            trust_id,
            crate::dialogue::PLAYER,
            -1,
            0,
            3,
            0,
        );
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(read_dan_pol_mask(&r), 0, "Escape abort MUST leave PR_DAN_POL_M == 0");
        assert!(!is_dantooine_cadence_recorded(&r), "Escape abort MUST NOT set PR_CYCLE_MASK_A");
        assert_eq!(get_rep(&r, FactionId::Republic), 0);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0);

        // 2. Re-open Elara Venn, pick R0 (details -> E4), then pick R3 ([Undivided] -> E7).
        assert!(run_custom_object_script(&mut r, S_OBJ_TRUST, trust_id));
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        assert_ne!(
            crate::dialogue::reply(&mut r, &mut quiet, trust_id, crate::dialogue::PLAYER, 0),
            0,
            "R0 details link must succeed"
        );
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        // On E4, active replies 0=R1 (LS), 1=R2 (DS Martial), 2=R3 (Undivided Purple).
        assert_ne!(
            crate::dialogue::reply(&mut r, &mut quiet, trust_id, crate::dialogue::PLAYER, 2),
            0,
            "R3 Sovereign Undivided charter commit must succeed"
        );
        assert_eq!(
            read_dan_pol_mask(&r) & (DAN_POL_LAND_RESOLVED | DAN_POL_LAND_UNDIVIDED),
            DAN_POL_LAND_RESOLVED | DAN_POL_LAND_UNDIVIDED
        );
        assert_eq!(get_rep(&r, FactionId::Republic), 6);
        assert_eq!(get_rep(&r, FactionId::Czerka), 4);
        assert_eq!(get_rep(&r, FactionId::Exchange), -4);
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience - xp0, 450);

        // 3. On E7 (post-commit), pick live [Wisdom 15] reply (active index 0) -> sets PR_CYCLE_MASK_A |= 0x20
        //    while preserving alignment neutrality (no center-pull Undivided pts on factual Cycles checks)!
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        assert_ne!(
            crate::dialogue::reply(&mut r, &mut quiet, trust_id, crate::dialogue::PLAYER, 0),
            0,
            "R5 [Wisdom 15] Cycles reply on E7 must succeed"
        );
        assert!(is_dantooine_cadence_recorded(&r));
        assert_ne!(read_dan_pol_mask(&r) & DAN_POL_CYCLES_WIS15, 0);
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 2);
    }

    #[test]
    fn live_dialogue_escape_safety_and_wis15_int16_cycles_commit() {
        let mut r = minimal_runner("605dan", 12, 12);
        assert_eq!(ensure_module_hooks(&mut r), 2);
        assert_eq!(ensure_module_hooks(&mut r), 0, "idempotent 605dan spawn");

        let term_id = find_placeable_by_tag(&r, TAG_DAN_ENCLAVE_TERM).expect("Enclave terminal");
        assert!(run_custom_object_script(&mut r, S_OBJ_ENCLAVE, term_id));

        // 1. Escape-safety: opening Enclave Ruin Charter Terminal and walking away grants ZERO state.
        let pc = exile_pc(&r).unwrap();
        let xp0 = r.creature_of(pc).unwrap().data.stats.experience;
        assert_eq!(read_dan_pol_mask(&r), 0);
        assert!(!is_dantooine_cadence_recorded(&r));
        assert_eq!(get_rep(&r, FactionId::Republic), 0);
        assert_eq!(get_rep(&r, FactionId::Czerka), 0);
        assert_eq!(get_rep(&r, FactionId::Exchange), 0);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0);

        // 2. Low stats (INT 12, WIS 12): WIS 15 & INT 16 conditionals fail AND direct action calls are no-ops!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_WIS15, term_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_INT16, term_id), Some(Some(0)));
        let _ = run_custom_dialogue_script(&mut r, S_ACT_CYCLES_WIS15, term_id);
        let _ = run_custom_dialogue_script(&mut r, S_ACT_CYCLES_INT16, term_id);
        assert_eq!(read_dan_pol_mask(&r), 0, "action-side DC check must block low-stat bypass");
        assert!(!is_dantooine_cadence_recorded(&r));

        // 3. Zero INT/WIS crossover: raising INT to 16 (base) unlocks ONLY INT 16, NOT WIS 15!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
            c.data.stats.abilities[2] = 16; // GFF_ABILITY_INT = 2
        }
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_INT16, term_id), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_WIS15, term_id), Some(Some(0)));

        // 4. Buff-aware WIS 15 via active EFFECT_ABILITY_INCREASE (NW_ABILITY_WIS = 4): +3 -> WIS 15!
        let mut ge = GameEffect::new(1, 0);
        ge.kind = 36; // EFFECT_ABILITY_INCREASE
        ge.set_num_integers(2);
        ge.set_int(0, 4); // NW_ABILITY_WIS = 4
        ge.set_int(1, 3); // +3 -> 12 + 3 = 15
        let wis_buff = Effect::of(ge);
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
            c.data.effects.push(wis_buff);
        }
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_WIS15, term_id), Some(Some(1)));

        // 5. Commit WIS 15 & INT 16 via reply actions -> sets PR_CYCLE_MASK_A |= 0x20, +750 XP, strictly
        //    idempotent, and alignment-neutral (0 Undivided pts on factual Cycles checks)!
        let _ = run_custom_dialogue_script(&mut r, S_ACT_CYCLES_WIS15, term_id);
        assert!(is_dantooine_cadence_recorded(&r));
        assert_eq!(read_dan_pol_mask(&r) & DAN_POL_CYCLES_WIS15, DAN_POL_CYCLES_WIS15);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_WIS15, term_id), Some(Some(0)));

        let _ = run_custom_dialogue_script(&mut r, S_ACT_CYCLES_INT16, term_id);
        assert_eq!(read_dan_pol_mask(&r) & DAN_POL_CYCLES_INT16, DAN_POL_CYCLES_INT16);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_INT16, term_id), Some(Some(0)));
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0);
        let xp_after = r.creature_of(pc).unwrap().data.stats.experience;
        assert_eq!(xp_after - xp0, 750);

        // Repeat invocations MUST be no-ops.
        let _ = run_custom_dialogue_script(&mut r, S_ACT_CYCLES_WIS15, term_id);
        let _ = run_custom_dialogue_script(&mut r, S_ACT_CYCLES_INT16, term_id);
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp_after);
    }

    #[test]
    fn faction_reputation_branches_alignment_and_goto_lock_safety() {
        // Branch A: 601dan Fierce Sovereign Purple + 605dan Enclave Quarantine + lock-safe G0-T0!
        let mut r = minimal_runner("601dan", 14, 14);
        assert_eq!(ensure_module_hooks(&mut r), 2);
        assert_eq!(ensure_module_hooks(&mut r), 0);

        // G0-T0 strictly locked initially: conditional == 0 and action == no-op.
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_GOTO, 0), Some(Some(0)));
        let _ = run_custom_dialogue_script(&mut r, S_ACT_GOTO_ROUTE, 0);
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 0);
        assert_eq!(read_dan_pol_mask(&r) & DAN_POL_GOTO_CHANNEL, 0);

        // Commit Sovereign Purple Khoonda Charter.
        let _ = run_custom_dialogue_script(&mut r, S_ACT_LAND_PURPLE, 0);
        assert_eq!(get_rep(&r, FactionId::Republic), 6);
        assert_eq!(get_rep(&r, FactionId::Czerka), 4);
        assert_eq!(get_rep(&r, FactionId::Exchange), -4);
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 2);
        assert_eq!(run_custom_dialogue_script(&mut r, S_LAND_OPEN, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_LAND_IS_UND, 0), Some(Some(1)));

        // Re-attempting foreclosure after Sovereign Charter MUST be a no-op!
        let _ = run_custom_dialogue_script(&mut r, S_ACT_SALV_FORECLOSE, 0);
        assert_eq!(get_rep(&r, FactionId::Republic), 6);
        assert_eq!(get_rep(&r, FactionId::Czerka), 4);

        // Unlock G0-T0 -> channel opens and commits once.
        let _ = globals::set_value_number(&mut r.server.globals, GLOBAL_GOTO_UNLOCKED.as_bytes(), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_GOTO, 0), Some(Some(1)));
        let _ = run_custom_dialogue_script(&mut r, S_ACT_GOTO_ROUTE, 0);
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 10);
        assert_eq!(get_rep(&r, FactionId::Republic), 10);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_GOTO, 0), Some(Some(0)));

        // Branch B: Brutal Dark Side pro-Khoonda Martial Levy (zero cartoon villainy) + Enclave Liquidation.
        let mut r2 = minimal_runner("601dan", 10, 10);
        ensure_globals(&mut r2);
        let _ = run_custom_dialogue_script(&mut r2, S_ACT_LAND_DS_MARTIAL, 0);
        assert_eq!(get_rep(&r2, FactionId::Republic), 5);
        assert_eq!(get_rep(&r2, FactionId::Exchange), -8);
        assert_eq!(get_rep(&r2, FactionId::Czerka), -6);
        let _ = run_custom_dialogue_script(&mut r2, S_ACT_RUIN_DS, 0);
        assert_eq!(get_rep(&r2, FactionId::Republic), -5);
        assert_eq!(get_rep(&r2, FactionId::Czerka), 4);
        assert_eq!(get_rep(&r2, FactionId::Exchange), 0);
        assert_eq!(run_custom_dialogue_script(&mut r2, S_RUIN_IS_EXP, 0), Some(Some(1)));

        // Branch C: Cold Extortion (S_ACT_SALV_EXTORT) uses distinct 0x06 outcome code so revisits
        // NEVER contradict into Syndicate Foreclosure (E0/E1) or Sovereign Charter (E2)!
        let mut r3 = minimal_runner("601dan", 12, 12);
        assert_eq!(ensure_module_hooks(&mut r3), 2);
        let trust_id = find_creature_by_tag(&r3, TAG_DAN_TRUST).unwrap();
        let salv_id = find_creature_by_tag(&r3, TAG_DAN_SALV).unwrap();
        let _ = run_custom_dialogue_script(&mut r3, S_ACT_BRIEF_LOG, trust_id);
        let plot_exo = Some(JRL_DAN_POLITICS.as_bytes().to_vec());
        if let Some(idx) = r3.server.party.journal.find(&plot_exo) {
            assert_eq!(r3.server.party.journal.entries[idx].state, 10);
        }
        let _ = run_custom_dialogue_script(&mut r3, S_ACT_SALV_EXTORT, salv_id);
        assert_eq!(get_rep(&r3, FactionId::Exchange), -6);
        assert_eq!(get_rep(&r3, FactionId::Czerka), -4);
        assert_eq!(run_custom_dialogue_script(&mut r3, S_LAND_IS_EXT, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r3, S_LAND_IS_SYND, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r3, S_LAND_IS_UND, 0), Some(Some(0)));
        // Live re-entry on Elara opens E10 (extortion) and on Dax opens E7 (extortion)!
        let mut quiet = crate::script::Quiet;
        assert!(run_custom_object_script(&mut r3, S_OBJ_TRUST, trust_id));
        let _ = crate::dialogue::advance(&mut r3, &mut quiet, true, 60_000);
        assert_eq!(
            r3.server
                .dialogue
                .owned(trust_id)
                .unwrap()
                .shown
                .as_ref()
                .unwrap()
                .entry,
            10
        );
        let _ = crate::dialogue::reply(&mut r3, &mut quiet, trust_id, crate::dialogue::PLAYER, 2);
        let _ = crate::dialogue::advance(&mut r3, &mut quiet, true, 60_000);
        crate::dialogue::update(&mut r3, &mut quiet);
        crate::dialogue::close_finished(&mut r3, &mut quiet);
        assert!(crate::dialogue::running(&r3).is_none(), "Elara E10 exit must close dialog");
        assert_eq!(r3.server.dialogue.gui_state, 0, "Elara E10 exit must reset gui_state");
        r3.server.dialogue.notes.clear();
        assert!(run_custom_object_script(&mut r3, S_OBJ_SALV, salv_id));
        let _ = crate::dialogue::advance(&mut r3, &mut quiet, true, 60_000);
        let saw_dax_extort_e7 = r3.server.dialogue.notes.iter().any(|n| match n {
            crate::dialogue::Note::Bark { owner, entry } => *owner == salv_id && *entry == 7,
            crate::dialogue::Note::Entry { owner, entry, .. } => *owner == salv_id && *entry == 7,
            _ => false,
        });
        assert!(
            saw_dax_extort_e7,
            "Dax Korren revisit after extortion MUST deliver E7, got notes={:?}",
            r3.server.dialogue.notes
        );

        // Battle-of-Khoonda guard: skip spawning on 601dan while battle is actively underway,
        // then allow spawning cleanly once 601DAN_Winners > 0.
        let mut r4 = minimal_runner("601dan", 12, 12);
        let _ = globals::add(&mut r4.server.globals, b"601DAN_Battle_Start", globals::KIND_NUMBER);
        let _ = globals::add(&mut r4.server.globals, b"601DAN_Winners", globals::KIND_NUMBER);
        let _ = globals::set_value_number(&mut r4.server.globals, b"601DAN_Battle_Start", 1);
        let _ = globals::set_value_number(&mut r4.server.globals, b"601DAN_Winners", 0);
        assert!(is_khoonda_battle_active(&r4));
        assert_eq!(ensure_module_hooks(&mut r4), 0, "must skip spawning during Battle of Khoonda");
        assert!(find_creature_by_tag(&r4, TAG_DAN_TRUST).is_none());
        let _ = globals::set_value_number(&mut r4.server.globals, b"601DAN_Winners", 1);
        assert!(!is_khoonda_battle_active(&r4));
        assert_eq!(ensure_module_hooks(&mut r4), 2, "must spawn cleanly once battle finishes");
    }

    #[test]
    fn live_walkmesh_grounding_and_clearance_on_601dan_and_605dan() {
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

        // 1. 601dan: verify Elara Venn & Dax Korren grounded + well clear of Lt. Maris Tane & Sera Vane.
        {
            let server = Server::load_module(&game, "601dan").expect("601dan");
            let mut r = Runner::new(server, defs.clone());
            let _ = crate::phase_a::ensure_module_spawns(&mut r);
            assert_eq!(ensure_module_hooks(&mut r), 0, "601dan idempotent after phase_a");

            let area = r.server.area.as_ref().expect("area");
            let tane_pos = crate::midgame_factions::POS_601_DAN_LOGISTICS;
            for tag in [TAG_DAN_TRUST, TAG_DAN_SALV] {
                let cid = find_creature_by_tag(&r, tag).expect("spawned 601dan NPC");
                let pos = area.get(ObjectId(cid)).unwrap().object().position();
                let pt = [pos[0], pos[1], pos[2] + 0.35];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "601dan {} at {pos:?} must be walkable",
                    String::from_utf8_lossy(tag)
                );
                let (wz, _) = area
                    .walkmesh
                    .compute_height(pt, true, None)
                    .expect("compute_height");
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "601dan {} z={} vs wok_z={wz}",
                    String::from_utf8_lossy(tag),
                    pos[2]
                );
                let dist_tane = ((pos[0] - tane_pos[0]).powi(2) + (pos[1] - tane_pos[1]).powi(2)).sqrt();
                assert!(
                    dist_tane >= 8.0,
                    "601dan {} too close to Lt. Maris Tane ({dist_tane:.2} m)",
                    String::from_utf8_lossy(tag)
                );
            }
        }

        // 2. 605dan: verify Veyn Kell & Enclave Charter Terminal grounded + clear of Disturbance #2 Rift.
        {
            let server = Server::load_module(&game, "605dan").expect("605dan");
            let mut r = Runner::new(server, defs);
            let _ = crate::phase_a::ensure_module_spawns(&mut r);
            let _ = crate::phase_c::ensure_module_spawns(&mut r);
            assert_eq!(ensure_module_hooks(&mut r), 0, "605dan idempotent after phase_a");

            let area = r.server.area.as_ref().expect("area");
            let aud_id = find_creature_by_tag(&r, TAG_DAN_AUDITOR).expect("Veyn Kell");
            let term_id = find_placeable_by_tag(&r, TAG_DAN_ENCLAVE_TERM).expect("Enclave Terminal");
            match area.get(ObjectId(term_id)) {
                Some(Thing::Placeable(p)) => {
                    assert_eq!(
                        p.appearance, 347,
                        "Enclave Terminal MUST use 0-based placeables.2da row 347 (PLC_CompPnl_b), NOT 337 (PLC_holodan)"
                    );
                }
                _ => panic!("expected Enclave Terminal placeable"),
            }
            for (label, oid) in [("pr_dp_audit", aud_id), ("pr_dp_enclv", term_id)] {
                let pos = area.get(ObjectId(oid)).unwrap().object().position();
                let pt = [pos[0], pos[1], pos[2] + 0.35];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "605dan {label} at {pos:?} must be walkable"
                );
                let (wz, _) = area
                    .walkmesh
                    .compute_height(pt, true, None)
                    .expect("compute_height");
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "605dan {label} z={} vs wok_z={wz}",
                    pos[2]
                );
                let dist_rift = ((pos[0] - 168.0).powi(2) + (pos[1] - 70.0).powi(2)).sqrt();
                assert!(
                    dist_rift >= 40.0,
                    "605dan {label} too close to phase_c Rift ({dist_rift:.2} m)"
                );
                let dist_taep = ((pos[0] - 129.91).powi(2) + (pos[1] - 167.46).powi(2)).sqrt();
                assert!(
                    dist_taep >= 40.0,
                    "605dan {label} too close to Tae-Palae cutscene ({dist_taep:.2} m)"
                );
            }
        }
    }

    #[test]
    fn entry138_hardened_rule12_non_frozen_lint_core_state_and_live_vo_assets() {
        const BANNED_NON_FROZEN_SLOP: &[&str] = &[
            "archival echo",
            "hollow pull",
            "unbroken chain",
            "listen to the silence",
            "listen past",
            "memory of repeated fracture",
            "vibrate on",
            "ask permission",
            "symphony",
            "tapestry",
            "pendulum",
        ];

        let dlgs = [
            ("pr_dp_trust", build_trust_dlg(), false),
            ("pr_dp_salv", build_salv_dlg(), false),
            ("pr_dp_audit", build_auditor_dlg(), false),
            ("pr_dp_enclv", build_enclave_term_dlg(), true),
        ];
        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");

        for (name, dlg, check_entries_for_slop) in dlgs {
            for (idx, e) in dlg.entries.iter().enumerate() {
                let text = e
                    .text
                    .as_ref()
                    .and_then(|t| t.strings.first())
                    .map(|(_, b)| std::str::from_utf8(b).expect("ascii"))
                    .unwrap_or("");
                assert!(text.is_ascii(), "{name} E{idx} must be pure ASCII");
                let snd = tsl_dialogue::model::res_text(&e.sound);
                if !snd.is_empty() {
                    assert!(
                        override_dir.join(format!("{snd}.wav")).exists()
                            && override_dir.join(format!("{snd}.lip")).exists(),
                        "{name} E{idx} live VO {snd} missing .wav/.lip in pack/override"
                    );
                }
                if check_entries_for_slop {
                    let low = text.to_ascii_lowercase();
                    for banned in BANNED_NON_FROZEN_SLOP {
                        assert!(
                            !low.contains(banned),
                            "{name} E{idx} violates Entry #138 banned phrase '{banned}': {text}"
                        );
                    }
                }
            }
            for (idx, rep) in dlg.replies.iter().enumerate() {
                let text = rep
                    .text
                    .as_ref()
                    .and_then(|t| t.strings.first())
                    .map(|(_, b)| std::str::from_utf8(b).expect("ascii"))
                    .unwrap_or("");
                assert!(text.is_ascii(), "{name} R{idx} must be pure ASCII");
                assert!(
                    text.len() <= 240,
                    "{name} R{idx} exceeds Rule 13 reply ceiling ({} > 240): {text}",
                    text.len()
                );
                let low = text.to_ascii_lowercase();
                for banned in BANNED_NON_FROZEN_SLOP {
                    assert!(
                        !low.contains(banned),
                        "{name} R{idx} violates Entry #138 banned phrase '{banned}': {text}"
                    );
                }
            }
        }

        for stage in [10i64, 20, 30] {
            let (_, body, _, _) = custom_journal_entry(JRL_DAN_POLITICS, stage).expect("journal");
            assert!(body.is_ascii());
            let low = body.to_ascii_lowercase();
            for banned in BANNED_NON_FROZEN_SLOP {
                assert!(!low.contains(banned), "journal {stage} hit banned '{banned}'");
            }
        }

        // Entry #107 pure-core verification
        let init = DantooineCharterState::from_mask(0);
        assert_eq!(init.land_outcome, DantooineLandOutcome::Pending);
        assert_eq!(init.journal_progress(), None);
        assert!(init.can_run_wis_audit(15) && !init.can_run_wis_audit(14));
        assert!(init.can_run_int_audit(16) && !init.can_run_int_audit(15));
        let done = DantooineCharterState::from_mask(
            DAN_POL_LAND_RESOLVED | DAN_POL_LAND_EXTORTED | DAN_POL_RUIN_RESOLVED,
        );
        assert_eq!(done.land_outcome, DantooineLandOutcome::SyndicateEscrowExtorted);
        assert_eq!(done.journal_progress(), Some((30, true)));
    }
}
