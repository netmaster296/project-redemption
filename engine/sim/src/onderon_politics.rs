//! Project Redemption -- Wave 5B Onderon & Dxun Politics + Mandalorian War Cycle
//! (`onderon_politics.rs`).
//!
//! Delivers the **"Iziz Merchant Guild Blockade & Dxun Arms Embargo Arbitration"** side-arc
//! across `502ond` (Iziz Merchant Quarter -- skipped cleanly whenever `502OND_Riot == 1`) and
//! `401dxn` (Dxun Mandalorian Camp gate perimeter):
//!
//! 1. **Two Original 3951 BBY Non-Canonical NPCs (Walkmesh-Verified, >= 4.0 m Clear):**
//!    - **Guild Factor Orin Sadek** (`502ond`, `pr_ond_sadek`) trapped between Queen Talia's
//!      blockade tariffs and General Vaklu's covert arms runners hijacking Merchant Guild
//!      grain barges.
//!    - **Clan Ordo Armorer Vesh Kal** (`401dxn`, `pr_dxn_vesh`) tracking twelve missing lots
//!      of Beskar-alloy breaching warheads diverted off Dxun toward Iziz.
//! 2. **Multi-Branch Arbitration Shifting All 5 Regional/Shadow Factions:**
//!    - Shifts `PR_REP_OND_ROY`, `PR_REP_OND_SEP`, `PR_REP_MAND`, `PR_REP_REPUB`, and
//!      `PR_REP_GOTO` via [`crate::faction_bridge::adjust_rep_with_notice`], offering four
//!      substantive outcomes including a **brutal/judgmental Dark Side** sovereign war-forfeit
//!      and a **fierce Undivided/Purple** armed-neutrality mutual-deterrence charter (zero
//!      cartoon villainy).
//! 3. **Paired Demanding WIS 15 & INT 16 Cycles Cross-Examination:**
//!    - Uses `speaker_effective_wis` and `speaker_effective_int` (base + active effects +
//!      equipped implants + live `GetAbilityScore`, zero INT/WIS index crossover) across
//!      2-beat Escape-safe Socratic exchanges exposing how the Mandalorian Wars -> Iziz
//!      secession fracture replays the exact same Outer Rim border Cycle, setting
//!      **`PR_CYCLE_MASK_A` bit 4 (`0x10`)** strictly via reply-only commit scripts.
//!
//! Persistence uses ONLY `PR_OND_POL_M` (12 B, `u8` bitmask in `Image::extended`, 0 vanilla
//! `KIND_NUMBER` slots consumed) plus shared `PR_CYCLE_MASK_A` bit 4 (`0x10`). Every spoken
//! entry and reply obeys Rule 10 (`sound: [0; 16]`, `no_vo: 1`, `sound_exists: 0`) and carries
//! per-line stakes-matched emotional acting direction in [`VO_ACTING_NOTES`] for Lane C
//! Orpheus-3B + `LIP V1.0` synthesis. Pure 7-bit ASCII; zero retail files modified.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::disturbances::{PLANET_DXUN, PLANET_ONDERON};
use crate::faction_bridge::{
    self, FactionId, adjust_rep_with_notice, read_global_any, read_raw_u8, write_raw_u8,
};
use crate::script::Runner;

// ====================================================================================================
// Entry #107 Engine-Portable Pure Core (Zero KOTOR II ResRefs or Engine Globals)
// ====================================================================================================

pub mod core {
    /// Resolution outcome for the Iziz Blockade & Dxun Arms Embargo decoded from a raw bitmask.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum OnderonEmbargoOutcome {
        Pending,
        LightCorridor,
        SeparatistBreak,
        DarkSeizure,
        UndividedCharter,
    }

    impl OnderonEmbargoOutcome {
        pub const fn raw_code(self) -> Option<u8> {
            match self {
                Self::Pending => None,
                Self::LightCorridor => Some(super::OUTCOME_LIGHT_CORRIDOR),
                Self::SeparatistBreak => Some(super::OUTCOME_SEPARATIST_BREAK),
                Self::DarkSeizure => Some(super::OUTCOME_DARK_SEIZURE),
                Self::UndividedCharter => Some(super::OUTCOME_UNDIVIDED_CHARTER),
            }
        }
    }

    /// Pure-Rust embargo state snapshot decoupled from KOTOR II `GLOBALVARS.res`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct OnderonEmbargoState {
        pub sadek_briefed: bool,
        pub vesh_briefed: bool,
        pub warheads_traced: bool,
        pub outcome: OnderonEmbargoOutcome,
        pub wis_cycle_done: bool,
        pub int_cycle_done: bool,
    }

    impl OnderonEmbargoState {
        pub const fn from_mask(mask: u8) -> Self {
            let outcome = if (mask & super::POL_RESOLVED) == 0 {
                OnderonEmbargoOutcome::Pending
            } else {
                match (mask & super::POL_OUTCOME_MASK) >> super::POL_OUTCOME_SHIFT {
                    super::OUTCOME_LIGHT_CORRIDOR => OnderonEmbargoOutcome::LightCorridor,
                    super::OUTCOME_SEPARATIST_BREAK => OnderonEmbargoOutcome::SeparatistBreak,
                    super::OUTCOME_DARK_SEIZURE => OnderonEmbargoOutcome::DarkSeizure,
                    _ => OnderonEmbargoOutcome::UndividedCharter,
                }
            };
            Self {
                sadek_briefed: (mask & super::POL_SADEK_BRIEFED) != 0,
                vesh_briefed: (mask & super::POL_VESH_BRIEFED) != 0,
                warheads_traced: (mask & super::POL_WARHEADS_TRACED) != 0,
                outcome,
                wis_cycle_done: (mask & super::POL_CYCLE_WIS_DONE) != 0,
                int_cycle_done: (mask & super::POL_CYCLE_INT_DONE) != 0,
            }
        }

        pub const fn is_resolved(self) -> bool {
            !matches!(self.outcome, OnderonEmbargoOutcome::Pending)
        }
    }
}

pub use core::{OnderonEmbargoOutcome, OnderonEmbargoState};

// ====================================================================================================
// Persistent Globals (Strictly <= 21 ASCII Bytes, Image::extended) & Custom ResRefs (<= 16 Lowercase)
// ====================================================================================================

/// Idempotent bitmask for the Iziz Blockade & Dxun Arms Embargo arc (`KIND_NUMBER`, 12 B,
/// `Image::extended`, 0 vanilla `KIND_NUMBER` slots consumed):
/// - `bit 0 (0x01)`: Briefed by Guild Factor Orin Sadek (`502ond`)
/// - `bit 1 (0x02)`: Briefed by Clan Ordo Armorer Vesh Kal (`401dxn`)
/// - `bit 2 (0x04)`: Diverted Beskar-alloy warheads traced to forged customs barges
/// - `bit 3 (0x08)`: Final blockade & arms-embargo arbitration resolved (idempotent lock)
/// - `bits 4..=5 (0x30)`: 2-bit outcome code (`0` = Light Corridor, `1` = Separatist Break,
///   `2` = Brutal Dark Seizure, `3` = Fierce Undivided Charter)
/// - `bit 6 (0x40)`: Paired `WIS 15` Mandalorian War Cycle cross-examination committed
/// - `bit 7 (0x80)`: Paired `INT 16` Mandalorian War Cycle cross-examination committed
pub const GLOBAL_OND_POL_M: &str = "PR_OND_POL_M";

/// Shared locked Cycles discovery bitmask (`docs/EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md` Sec 5.2).
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
/// Bit 4 (`0x10`): `401dxn..512ond` Mandalorian War Cycle discovery bit.
pub const CYCLE_A_BIT_ONDERON_DXUN: u8 = 1 << 4;

pub const POL_SADEK_BRIEFED: u8 = 1 << 0;
pub const POL_VESH_BRIEFED: u8 = 1 << 1;
pub const POL_WARHEADS_TRACED: u8 = 1 << 2;
pub const POL_RESOLVED: u8 = 1 << 3;
pub const POL_OUTCOME_SHIFT: u8 = 4;
pub const POL_OUTCOME_MASK: u8 = 0x30;
pub const POL_CYCLE_WIS_DONE: u8 = 1 << 6;
pub const POL_CYCLE_INT_DONE: u8 = 1 << 7;

pub const OUTCOME_LIGHT_CORRIDOR: u8 = 0;
pub const OUTCOME_SEPARATIST_BREAK: u8 = 1;
pub const OUTCOME_DARK_SEIZURE: u8 = 2;
pub const OUTCOME_UNDIVIDED_CHARTER: u8 = 3;

/// Custom Journal plot tag (`<= 16` lowercase ASCII bytes).
pub const JRL_OND_POL: &str = "pr_ond_pol";

// --- Entity Tags, Dialogues & Script Names (All <= 16 Lowercase ASCII Bytes) ------------------------

pub const TAG_OND_SADEK: &[u8] = b"pr_ond_sadek";
pub const TAG_DXN_VESH: &[u8] = b"pr_dxn_vesh";

pub const DLG_OND_SADEK: &str = "pr_ond_sadek";
pub const DLG_DXN_VESH: &str = "pr_dxn_vesh";

// Object dialogue scripts (<= 16 lowercase ASCII)
const S_OBJ_SADEK: &str = "pr_op_o_sad";
const S_OBJ_VESH: &str = "pr_op_o_vsh";

// Dialogue conditionals (<= 16 lowercase ASCII)
const S_DONE_LS: &str = "pr_op_d_ls";
const S_DONE_SEP: &str = "pr_op_d_sep";
const S_DONE_DS: &str = "pr_op_d_ds";
const S_DONE_UND: &str = "pr_op_d_und";
const S_TRACED: &str = "pr_op_trc";
const S_SADEK_BRF: &str = "pr_op_s_brf";
const S_VESH_BRF: &str = "pr_op_v_brf";
const S_OPEN_MAIN: &str = "pr_op_open";
const S_CAN_LNK_VSH: &str = "pr_op_lnkv";
const S_CAN_LNK_SAD: &str = "pr_op_lnks";
const S_CAN_AUDIT: &str = "pr_op_aud";
const S_C_WIS15: &str = "pr_op_wis15";
const S_C_INT16: &str = "pr_op_int16";

// Dialogue commit actions (<= 16 lowercase ASCII, strictly reply-only for Escape-safety!)
const S_ACT_SAD_BRF: &str = "pr_op_a_sbrf";
const S_ACT_VSH_BRF: &str = "pr_op_a_vbrf";
const S_ACT_LNK_SAD: &str = "pr_op_a_lnks";
const S_ACT_LNK_VSH: &str = "pr_op_a_lnkv";
const S_ACT_AUDIT: &str = "pr_op_a_aud";
const S_ACT_RES_LS: &str = "pr_op_a_ls";
const S_ACT_RES_SEP: &str = "pr_op_a_sep";
const S_ACT_RES_DS: &str = "pr_op_a_ds";
const S_ACT_RES_UND: &str = "pr_op_a_und";
const S_ACT_WIS_SAD: &str = "pr_op_a_wsad";
const S_ACT_WIS_VSH: &str = "pr_op_a_wvsh";
const S_ACT_INT_SAD: &str = "pr_op_a_isad";
const S_ACT_INT_VSH: &str = "pr_op_a_ivsh";

const ALL_OND_POL_GLOBALS: [&str; 2] = [GLOBAL_OND_POL_M, GLOBAL_CYCLE_MASK_A];

const ALL_OND_POL_RESREFS: [&str; 33] = [
    JRL_OND_POL,
    "pr_ond_sadek",
    "pr_dxn_vesh",
    DLG_OND_SADEK,
    DLG_DXN_VESH,
    S_OBJ_SADEK,
    S_OBJ_VESH,
    S_DONE_LS,
    S_DONE_SEP,
    S_DONE_DS,
    S_DONE_UND,
    S_TRACED,
    S_SADEK_BRF,
    S_VESH_BRF,
    S_OPEN_MAIN,
    S_CAN_LNK_VSH,
    S_CAN_LNK_SAD,
    S_CAN_AUDIT,
    S_C_WIS15,
    S_C_INT16,
    S_ACT_SAD_BRF,
    S_ACT_VSH_BRF,
    S_ACT_LNK_SAD,
    S_ACT_LNK_VSH,
    S_ACT_AUDIT,
    S_ACT_RES_LS,
    S_ACT_RES_SEP,
    S_ACT_RES_DS,
    S_ACT_RES_UND,
    S_ACT_WIS_SAD,
    S_ACT_WIS_VSH,
    S_ACT_INT_SAD,
    S_ACT_INT_VSH,
];

// Compile-time invariants: every global <= 21 ASCII bytes; every tag/DLG/script <= 16 lowercase ASCII.
const _: () = {
    let mut i = 0;
    while i < ALL_OND_POL_GLOBALS.len() {
        let b = ALL_OND_POL_GLOBALS[i].as_bytes();
        assert!(b.len() <= 21);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < ALL_OND_POL_RESREFS.len() {
        let b = ALL_OND_POL_RESREFS[k].as_bytes();
        assert!(!b.is_empty() && b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        k += 1;
    }
};

// ====================================================================================================
// Walkmesh-Verified Spawn Coordinates (Verified Against Live 502ond.wok & 401dxn.wok)
// ====================================================================================================

/// `502ond` Iziz Merchant Quarter Central Plaza (`502ondb`, >= 4.0 m clear of all retail & custom
/// entities; ~22.1 m from Royalist Hal, ~32.9 m from Separatist Vex):
/// **Guild Factor Orin Sadek**.
pub const POS_502_SADEK: [f32; 3] = [15.84, 20.09, 9.996];
pub const YAW_502_SADEK: f32 = -1.57;

/// `401dxn` Dxun Mandalorian Camp Upper Ridge (`401dxnj`, 17.29 m clear outside `To_402`
/// transition trigger `newtransition001`, 11.41 m from `wp_transabort`, 14.89 m from
/// `From_402DXN`, > 36 m clear of all props/beasts, ~195 m from Keldar Ordo):
/// **Clan Ordo Armorer Vesh Kal**.
pub const POS_401_VESH: [f32; 3] = [-19.26, 85.64, 118.595];
pub const YAW_401_VESH: f32 = -0.70;

/// Retail `appearance.2da` rows:
/// - `473`: `Onderon_Commoner_Mal_02` (Iziz Merchant Guild Factor Orin Sadek; distinct from Hal `472` & Vex `474`)
/// - `351`: `Alien_Mandalorian_02` (Clan Ordo Armorer Vesh Kal; distinct from Keldar Ordo `352`)
const APP_OND_SADEK: u16 = 473;
const APP_DXN_VESH: u16 = 351;

const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

/// `skills.2da` indices: `0 = ComputerUse`, `3 = Awareness`.
const SKILL_COMPUTER_USE: u8 = 0;
const SKILL_AWARENESS: u8 = 3;

/// `tsl-world` GFF `CreatureStats::abilities[]` indices (`[Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5]`).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;

/// NWScript `ABILITY_*` & `ITEM_PROP_ABILITY_BONUS` subtypes (`Str=0, Dex=1, Con=2, Int=3, Wis=4, Cha=5`).
const ITEM_PROP_ABILITY_BONUS: u16 = 0;
const NW_ABILITY_INT_SUBTYPE: u16 = 3;
const NW_ABILITY_WIS_SUBTYPE: u16 = 4;

// ====================================================================================================
// Entry #42 Stakes-Matched Emotional VO Acting Direction Metadata (Rule 10)
// ====================================================================================================

/// Per-line stakes-matched emotional acting direction for Lane C bespoke Orpheus-3B + `LIP V1.0`
/// synthesis (`COORDINATION.md` Rule 10 & Entry #42).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoActingNote {
    pub module: &'static str,
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub acting_direction: &'static str,
}

/// Complete per-line VO acting direction manifest covering all 28 spoken entries across
/// **Guild Factor Orin Sadek** (`502ond`, `pr_ond_sadek`, `E0..=E13`) and
/// **Clan Ordo Armorer Vesh Kal** (`401dxn`, `pr_dxn_vesh`, `E0..=E13`).
/// Both NPCs are 100% original 3951 BBY non-canonical characters (`canonical_no_clone: false`).
pub const VO_ACTING_NOTES: &[VoActingNote] = &[
    // --- Guild Factor Orin Sadek (`502ond`, `pr_ond_sadek`, E0..=E13) ---
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E0",
        proposed_vo_resref: "pr_op_sad01",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Weary, sharp-edged merchant factor keeping his voice low under the arcade; dry realism about starving barges, tightening with genuine alarm when mentioning off-manifest heavy ordnance.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E1",
        proposed_vo_resref: "pr_op_sad02",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Grounded, relieved exhale; steady working-class gratitude without sentimentality as he confirms the relief barges cleared the Sky Ramp safely.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E2",
        proposed_vo_resref: "pr_op_sad03",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Bitter, clipped resentment held just below shouting; sour cadence of a trader forced to pay insurgent escort bribes while Royalist gates slam shut.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E3",
        proposed_vo_resref: "pr_op_sad04",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Cold, hollowed-out compliance; quiet dread and tight jaw of a beaten guild official reporting punctual tribute to a sovereign conqueror he fears crossing.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E4",
        proposed_vo_resref: "pr_op_sad05",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Sober, hard-won respect; brisk matter-of-fact merchant voice acknowledging that mutual deterrence finally got both politics and contraband off his food barges.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E5",
        proposed_vo_resref: "pr_op_sad06",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Urgent, hushed intensity; breath short as he stares at the proven warhead-smuggling match and presses the Exile for a binding decision before the Sky Ramp ignites.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E6",
        proposed_vo_resref: "pr_op_sad07",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Restless, pragmatic check-in; grounded merchant cadence tapping a customs slate, waiting on hard proof from Dxun or a cipher audit.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E7",
        proposed_vo_resref: "pr_op_sad08",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Brisk, cautious trust as he slips over the Guild customs manifests; low voice underscoring that one leaked seal gets him dumped off the battlements.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E8",
        proposed_vo_resref: "pr_op_sad09",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Shocked, blood-drained realization breaking into sharp outrage; incredulous pause when he grasps Vaklu's runners packed Mandalorian siege warheads under civilian grain.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E9",
        proposed_vo_resref: "pr_op_sad10",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Measured, decisive finality; steady exhale as he locks the verdict into the Guild dispatch channel and accepts the consequences.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E10",
        proposed_vo_resref: "pr_op_sad11",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Caught off guard, defensive facade cracking open; raw memory creeping into his voice as he admits Iziz never stopped bracing for Mandalorian orbital fire.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E11",
        proposed_vo_resref: "pr_op_sad12",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Hushed, haunted solemnity; slow weight on every syllable as he feels the scale of the repeating border echo outliving every truce in Iziz.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E12",
        proposed_vo_resref: "pr_op_sad13",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Startled analytical dawning; rapid, clipped realization as his eyes scan the tariff calendar and the decade-old collapse pattern locks into place.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: DLG_OND_SADEK,
        node_id: "E13",
        proposed_vo_resref: "pr_op_sad14",
        speaker_name: "Guild Factor Orin Sadek",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Grim, chilled lucidity; quiet bitterness recognizing that Onderon's factions are marching through a rehearsed blueprint written before any of them drew weapons.",
    },
    // --- Clan Ordo Armorer Vesh Kal (`401dxn`, `pr_dxn_vesh`, E0..=E13) ---
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E0",
        proposed_vo_resref: "pr_op_vsh01",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Raspy, unsentimental Mandalorian veteran armorer standing watch in Dxun's rain; iron discipline masking tight fury over stolen Beskar breaching warheads.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E1",
        proposed_vo_resref: "pr_op_vsh02",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Firm, earned Mandalorian respect; plain-spoken satisfaction confirming the Beskar crates are back under Clan Ordo's lock without dishonoring the dead.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E2",
        proposed_vo_resref: "pr_op_vsh03",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Icy, coiled contempt; low threatening growl behind her visor promising that Clan Ordo remembers who handed Mandalorian steel to Onderon street agitators.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E3",
        proposed_vo_resref: "pr_op_vsh04",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Hard, wary warrior appraisal; brutal honesty approving the blood-hunt on the warhead thieves while measuring the cold conqueror standing before her.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E4",
        proposed_vo_resref: "pr_op_vsh05",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Crisp, grounded approval; dry military respect that the Beskar is back under Mandalore's audit and neither Iziz faction gets to hide behind grain barges.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E5",
        proposed_vo_resref: "pr_op_vsh06",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Focused, combat-ready urgency; clipped field-commander tone waiting on the Exile's final call before Clan Ordo's retrieval squad drops on Iziz.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E6",
        proposed_vo_resref: "pr_op_vsh07",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Direct, no-nonsense check-in; grounded Mandalorian pragmatism asking whether the missing warhead serials matched anything inside Iziz's docks.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E7",
        proposed_vo_resref: "pr_op_vsh08",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Terse, businesslike briefing as she hands off the lot numbers and transponder ping window; sharp undertone warning that Beskar warheads are not toys.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E8",
        proposed_vo_resref: "pr_op_vsh09",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Blistering, tightly controlled disgust; metallic fury that cowards hid Mandalorian breaching steel under civilian food cargo to drag Dxun into their street war.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E9",
        proposed_vo_resref: "pr_op_vsh10",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Curt, decisive military acknowledgment; steel-cold composure as she transmits the retrieval or embargo directive to Clan Ordo's perimeter crews.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E10",
        proposed_vo_resref: "pr_op_vsh11",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Sudden stilling, armor creaking in a quiet pause; rough, unguarded grief breaking through a decade of stoicism as Malachor and the old Onderon trenches resurface.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E11",
        proposed_vo_resref: "pr_op_vsh12",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Low, resonant warrior gravity; haunted resolve recognizing that every repeated border war feeds the same wound echoing past the Outer Rim.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E12",
        proposed_vo_resref: "pr_op_vsh13",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Sharp, stunned tactical click; rapid veteran clarity realizing breaching charges meant for cruisers were planted specifically to force a Republic fleet deployment.",
    },
    VoActingNote {
        module: "401dxn",
        dlg_resref: DLG_DXN_VESH,
        node_id: "E13",
        proposed_vo_resref: "pr_op_vsh14",
        speaker_name: "Clan Ordo Armorer Vesh Kal",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Grim, cold-iron conviction; quiet menace aimed beyond the Rim as she recognizes the second turn of the exact wheel that broke the Mandalorian clans.",
    },
];

// ====================================================================================================
// Snapshot Summary & State Helpers
// ====================================================================================================

/// Pure-Rust snapshot of the Iziz Blockade & Dxun Arms Embargo state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnderonPoliticsSummary {
    pub sadek_briefed: bool,
    pub vesh_briefed: bool,
    pub warheads_traced: bool,
    pub resolved: bool,
    pub outcome: Option<u8>,
    pub cycle_wis_done: bool,
    pub cycle_int_done: bool,
    pub cycle_mask_bit4_set: bool,
}

pub fn onderon_politics_summary(runner: &Runner) -> OnderonPoliticsSummary {
    let m = read_raw_u8(runner, GLOBAL_OND_POL_M);
    let state = OnderonEmbargoState::from_mask(m);
    let cycle_a = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    OnderonPoliticsSummary {
        sadek_briefed: state.sadek_briefed,
        vesh_briefed: state.vesh_briefed,
        warheads_traced: state.warheads_traced,
        resolved: state.is_resolved(),
        outcome: state.outcome.raw_code(),
        cycle_wis_done: state.wis_cycle_done,
        cycle_int_done: state.int_cycle_done,
        cycle_mask_bit4_set: (cycle_a & CYCLE_A_BIT_ONDERON_DXUN) != 0,
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    for key in ALL_OND_POL_GLOBALS {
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

fn pol_mask(runner: &Runner) -> u8 {
    read_raw_u8(runner, GLOBAL_OND_POL_M)
}

fn set_pol_bits(runner: &mut Runner, bits: u8) -> bool {
    ensure_globals(runner);
    let cur = pol_mask(runner);
    if (cur & bits) == bits {
        return false;
    }
    write_raw_u8(runner, GLOBAL_OND_POL_M, cur | bits);
    true
}

fn set_cycle_a_bit4(runner: &mut Runner) {
    ensure_globals(runner);
    let cur = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cur | CYCLE_A_BIT_ONDERON_DXUN);
}

fn resolved_outcome_matches(runner: &Runner, expected: u8) -> bool {
    let m = pol_mask(runner);
    (m & POL_RESOLVED) != 0 && ((m & POL_OUTCOME_MASK) >> POL_OUTCOME_SHIFT) == expected
}

/// Returns `true` when `502OND_Riot == 1` (active Iziz Merchant Quarter riot).
pub fn is_iziz_riot_active(runner: &Runner) -> bool {
    read_global_any(runner, "502OND_Riot") == 1
}

// ====================================================================================================
// Effective Exile Ability & Skill Checks (Exile-Only, Zero Companion Cheese, Zero INT/WIS Crossover!)
// ====================================================================================================

/// Returns `true` strictly when the Exile PC is the active controlled party leader.
/// Prevents companion/droid party leaders (Kreia, Bao-Dur, T3-M4) from passing the Exile's
/// personal `WIS 15`/`INT 16` Cycles checks or being addressed as `"Jedi"` by Vesh Kal.
pub fn is_exile_controlled(runner: &Runner) -> bool {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return false;
    };
    runner.server.party.controlled_creature() == exile
}

fn exile_effective_ability(runner: &Runner, gff_idx: usize, nw_subtype: u16) -> i32 {
    const EFFECT_ABILITY_INCREASE: u16 = 36;
    const EFFECT_ABILITY_DECREASE: u16 = 37;
    let Some(s) = crate::disturbances::exile_pc(runner) else {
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

/// Exile's effective Intelligence (base + active effects + equipped implants + `GetAbilityScore`).
/// Strictly reads the Exile PC -- never a companion party leader.
pub fn speaker_effective_int(runner: &Runner) -> i32 {
    exile_effective_ability(runner, GFF_ABILITY_INT, NW_ABILITY_INT_SUBTYPE)
}

/// Exile's effective Wisdom (base + active effects + equipped implants + `GetAbilityScore`).
/// Strictly reads the Exile PC -- never a companion party leader.
pub fn speaker_effective_wis(runner: &Runner) -> i32 {
    exile_effective_ability(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS_SUBTYPE)
}

/// Exile's effective skill rank (strictly the Exile PC -- never a companion party leader).
pub fn speaker_effective_skill(runner: &mut Runner, skill: u8) -> i32 {
    use tsl_world::rules::Rules as _;
    let Some(s) = crate::disturbances::exile_pc(runner) else {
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

fn can_pass_audit(runner: &mut Runner) -> bool {
    is_exile_controlled(runner)
        && (speaker_effective_int(runner) >= 14
            || speaker_effective_skill(runner, SKILL_AWARENESS) >= 12
            || speaker_effective_skill(runner, SKILL_COMPUTER_USE) >= 12)
}

// ====================================================================================================
// Rewards, Alignment & Journal Helpers
// ====================================================================================================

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

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(pc), Value::Int(xp)], owner);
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

fn set_journal_state(runner: &mut Runner, state: i32, complete: bool) {
    let _ = runner.engine_call(
        "AddJournalQuestEntry",
        &[
            Value::String(JRL_OND_POL.to_string()),
            Value::Int(state),
            Value::Int(1),
        ],
        0,
    );
    let plot_exo = Some(JRL_OND_POL.as_bytes().to_vec());
    if let Some(idx) = runner.server.party.journal.find(&plot_exo) {
        if runner.server.party.journal.entries[idx].state < state {
            runner.server.party.journal.entries[idx].state = state;
        }
        if complete {
            runner.server.party.journal.entries[idx].flags |= tsl_journal::flag::END;
        }
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        if let Some(existing) = table
            .journal
            .iter_mut()
            .find(|e| e.plot_id.eq_ignore_ascii_case(JRL_OND_POL))
        {
            if existing.state < i64::from(state) || complete {
                existing.state = i64::from(state);
            }
        } else {
            table.journal.push(tsl_formats::save::party::JournalEntry {
                plot_id: JRL_OND_POL.to_string(),
                state: i64::from(state),
                date: 0,
                time: 0,
            });
        }
    }
}

/// Custom Journal entries for `gui_journal.rs` via `phase_a::custom_journal_entry`.
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if !plot_id.eq_ignore_ascii_case(JRL_OND_POL) {
        return None;
    }
    let (body, done, planet) = match state {
        10 => (
            "Guild Factor Orin Sadek in the Iziz Merchant Quarter reports that Queen Talia's \
             blockade tariffs are starving civilian barges while General Vaklu's covert arms \
             runners are smuggling heavy off-manifest ordnance through Guild docks. Cross-check \
             the manifests with Clan Ordo on Dxun or audit the customs seals directly.",
            false,
            PLANET_ONDERON,
        ),
        20 => (
            "Clan Ordo Armorer Vesh Kal on the upper ridge approaching the Mandalorian Camp on \
             Dxun is hunting twelve missing lots of Beskar-alloy breaching warheads whose salvage \
             transponders pinged along Iziz's freight approaches. Cross-check her lot serials \
             against Merchant Guild customs logs in Iziz or slice the transponder burst.",
            false,
            PLANET_DXUN,
        ),
        30 => (
            "You traced the diverted Beskar-alloy warheads to Iziz Merchant Guild grain barges \
             carrying duplicated Royalist customs seals -- Vaklu's smugglers hid Mandalorian \
             siege ordnance inside civilian relief freight to force a bloody incident. Return to \
             Guild Factor Orin Sadek in Iziz or Armorer Vesh Kal on Dxun to arbitrate the embargo.",
            false,
            PLANET_ONDERON,
        ),
        40 => (
            "You returned the stolen Beskar-alloy warheads intact to Clan Ordo, exposed the forged \
             customs seals, and forced open an audited food-and-medicine relief corridor into Iziz \
             under Queen Talia's inspectors and Republic guarantee.",
            true,
            PLANET_ONDERON,
        ),
        50 => (
            "You buried the transponder logs and routed the diverted Beskar-alloy warheads into \
             General Vaklu's blockade-runners, breaking the Republic tariff choke on Iziz at the \
             cost of Clan Ordo's fury and Queen Talia's isolation.",
            true,
            PLANET_ONDERON,
        ),
        60 => (
            "Declaring both Iziz factions unfit to hold war-grade steel, you seized the diverted \
             shipment under martial forfeit, loosed Clan Ordo's hunters against Vaklu's smugglers, \
             and bound the Merchant Guild to punitive war-indemnity levies routed into the Outer \
             Rim shadow stabilization ledger.",
            true,
            PLANET_ONDERON,
        ),
        70.. => (
            "You forced a binding armed-neutrality charter across Onderon and Dxun: Clan Ordo \
             reclaimed every Beskar warhead under Mandalore's audit, both Talia's punitive tariffs \
             and Vaklu's gun-runners were stripped off civilian barges, and mutual deterrence now \
             holds the shipping lanes open.",
            true,
            PLANET_ONDERON,
        ),
        _ => return None,
    };
    Some(("Iziz Blockade & Dxun Arms Embargo", body, done, planet))
}

// ====================================================================================================
// Pure-ASCII Rule 10 Dialogue Builder Helpers (`sound: [0; 16]`, `no_vo: 1`, `sound_exists: 0`)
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

/// Strictly Rule 10 compliant silent node (`sound: [0; 16]`, `no_vo: 1`, `sound_exists: 0`).
/// Entries ALWAYS pass `script = ""` so Escape abort NEVER awards rewards or sets flags!
fn node(text: &str, script: &str, links: Vec<Link>) -> Node {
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
        links,
        link_count,
        source: 0,
    }
}

/// Rule 10 bespoke Orpheus-3B voiced entry node (`no_vo: 0`, `sound_exists: 1`, `wait_flags: 2`).
fn entry_node_vo(text: &str, script: &str, vo: &str, links: Vec<Link>) -> Node {
    let mut n = node(text, script, links);
    n.wait_flags = 2;
    n.no_vo = 0;
    n.sound = res(vo);
    n.sound_exists = 1;
    n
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

// ====================================================================================================
// Dialogue 1: Guild Factor Orin Sadek (`502ond` Iziz Merchant Quarter, `pr_ond_sadek`)
// ====================================================================================================

pub fn build_sadek_dlg() -> Dlg {
    let entries = vec![
        // E0: First meeting
        entry_node_vo(
            "Keep your cloak clear of the customs drones, traveler. Orin Sadek, Iziz Merchant \
             Guild factor. Queen Talia's blockade tariffs have thirty grain and med-barges rotting \
             above the Sky Ramp to pay Coruscant's levies -- and now General Vaklu's covert arms \
             runners are forging my shipping seals to smuggle heavy off-manifest ordnance right \
             through our docks. One wrong inspection and Iziz burns.",
            "",
            "pr_op_sad01",
            vec![
                link(0, S_CAN_LNK_VSH),
                rlink(1),
                link(2, S_CAN_AUDIT),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E1: Post-resolution (Light Side -- Humanitarian Corridor & Clan Restitution)
        entry_node_vo(
            "The first six grain and medical barges cleared the Sky Ramp this morning under clean \
             Royalist inspection seals, and Clan Ordo's ordnance is off our docks. For the first \
             time in months, the quarter is eating instead of sharpening vibroblades.",
            "",
            "pr_op_sad02",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E2: Post-resolution (Separatist Break -- Vaklu Runners Armed)
        entry_node_vo(
            "Vaklu's runners hauled every crate out before dawn and stuck my consortium with \
             insurgent escort fees just to keep the lifts moving. Queen Talia locked down two \
             outer gates in retaliation. You broke the blockade, all right -- right across the \
             merchant quarter's back.",
            "",
            "pr_op_sad03",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E3: Post-resolution (Brutal / Judgmental Dark Side -- Sovereign Forfeit & Iron Tribute)
        entry_node_vo(
            "The war-indemnity transfers cleared into the shadow accounts on the hour, just as \
             you ordered. Vaklu's smuggling crew vanished the moment Clan Ordo's hunters hit the \
             docks, and Queen Talia's tariff officers stopped asking questions. Nobody in Iziz \
             dares breathe out of turn now.",
            "",
            "pr_op_sad04",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E4: Post-resolution (Fierce Undivided / Purple -- Mutual Deterrence Charter)
        entry_node_vo(
            "I never thought I would see Royalist inspectors and Mandalorian auditors sign the \
             same berth manifest, yet here we are. Talia's punitive surcharges are off the food \
             barges, Vaklu's gun-runners lost their cover, and nobody wants to test what happens \
             if they break your deterrence charter.",
            "",
            "pr_op_sad05",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E5: Warheads traced -- ready for arbitration!
        entry_node_vo(
            "You have the matched seals and the Beskar warhead logs in hand. Both the Palace \
             customs office and Vaklu's quartermasters know the freight window closes tonight. \
             Tell me what settlement you are forcing on this blockade before someone lights a \
             breaching charge inside a food bay.",
            "",
            "pr_op_sad06",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E6: Already briefed Sadek, awaiting Dxun serials or audit
        entry_node_vo(
            "Any luck tracing where those off-manifest munitions came from? My manifests only \
             carry forged Royalist clearance tags. Whatever military vault lost twenty tons of \
             heavy alloy, it was not a local militia armory -- Dxun's perimeter clans or a deep \
             cipher audit might give us the match.",
            "",
            "pr_op_sad07",
            vec![
                link(0, S_CAN_LNK_VSH),
                link(2, S_CAN_AUDIT),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E7: Briefing accepted
        entry_node_vo(
            "Take the encrypted customs ledger -- every flagged barge tonnage and seal timestamp \
             from the last three cycles. Match those serials against whoever lost heavy ordnance \
             out on Dxun, or break the seal forgery right here if you have the eye for it. Just \
             keep my name off the Republic wire.",
            "",
            "pr_op_sad08",
            vec![
                link(2, S_CAN_AUDIT),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E8: Warheads traced confirmation -> arbitration menu!
        entry_node_vo(
            "By the stars... Beskar-alloy breaching warheads packed straight beneath civilian \
             grain sacks, stamped with duplicated Royalist seals! Vaklu's runners were never \
             just dodging tariffs -- they wanted a Palace inspection squad to crack one open \
             and trigger open street war. You hold every lever now. How do we end this?",
            "",
            "pr_op_sad09",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E9: Resolution confirmation
        entry_node_vo(
            "It is done. My runners are transmitting the new berth orders across the Merchant \
             Quarter right now. Half of Iziz will curse your name before sunrise, and the other \
             half will pretend they always knew which way the wind blew.",
            "",
            "pr_op_sad10",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E10: WIS 15 Beat 1 pushback (Escape-safe: zero commit yet!)
        entry_node_vo(
            "Tariffs? You think I do not hear it every time a patrol shuttle drops too low over \
             the walls? Half the older factors here watched Mandalorian basilisks crack the sky \
             above Iziz ten years ago. Every blockade, every ration slip brings that dread right \
             back into the street -- and Vaklu and the Palace both feed on it.",
            "",
            "pr_op_sad11",
            vec![rlink(9), rlink(12)],
        ),
        // E11: WIS 15 Beat 2 concession
        entry_node_vo(
            "An echo... yes. That is what it feels like in this square when night falls -- like \
             the Mandalorian Wars never left the stone, just waited for Onderon to split itself \
             open again. If something out past the Rim is listening for that sound, then we are \
             handing it a chorus.",
            "",
            "pr_op_sad12",
            vec![link(3, S_OPEN_MAIN), rlink(12)],
        ),
        // E12: INT 16 Beat 1 pushback (Escape-safe: zero commit yet!)
        entry_node_vo(
            "Wait -- hold still and let me pull the quarter-end tariff dates. Coruscant's Telos \
             restoration levy hit six months ago, Vaklu's covert arms buys spiked forty days \
             later, and the Palace clamped the Sky Ramp shut three weeks after that. That is the \
             exact sequence that bled the border sectors dry before the Mandalorian invasion.",
            "",
            "pr_op_sad13",
            vec![rlink(11), rlink(12)],
        ),
        // E13: INT 16 Beat 2 concession
        entry_node_vo(
            "A repeating Cycle... stripped of autonomy, squeezed by distant bureaucrats, armed by \
             opportunists until the frontier tears itself in half on schedule. I thought I was \
             fighting local politics, traveler. I was only balancing the books for the same old \
             war.",
            "",
            "pr_op_sad14",
            vec![link(3, S_OPEN_MAIN), rlink(12)],
        ),
    ];

    let replies = vec![
        // R0: Link Vesh Kal's Dxun serials
        node(
            "[Dxun Warhead Serials] Clan Ordo Armorer Vesh Kal is hunting twelve missing lots of Beskar-alloy breaching warheads -- compare her transponder logs against your customs seals.",
            S_ACT_LNK_SAD,
            vec![rlink(8)],
        ),
        // R1: Accept Sadek's customs manifests
        node(
            "Give me copies of your Guild customs manifests. I will find out who is hiding military ordnance behind your barges.",
            S_ACT_SAD_BRF,
            vec![rlink(7)],
        ),
        // R2: Direct INT 14 / Awareness 12 / Computer Use 12 audit
        node(
            "[Intelligence 14 / Awareness 12 / Computer Use 12] These Royalist tariff stamps duplicate to the microsecond, and the hull tonnage runs twenty tons over grain weight. Vaklu's runners hid Mandalorian breaching warheads in your relief barges.",
            S_ACT_AUDIT,
            vec![rlink(8)],
        ),
        // R3: Return to blockade business after Cycle deduction
        node(
            "Back to the blockade and those diverted warheads.",
            "",
            vec![link(5, S_TRACED), link(6, S_SADEK_BRF), rlink(0)],
        ),
        // R4: Light Side arbitration
        node(
            "[Light Side] Return the Beskar warheads intact to Clan Ordo, strip the forged seals, and bind Queen Talia's inspectors to an open food-and-medicine relief corridor.",
            S_ACT_RES_LS,
            vec![rlink(9)],
        ),
        // R5: Separatist blockade-break arbitration
        node(
            "[Separatist Embargo Break] Bury the transponder logs and pass the warheads to General Vaklu's runners -- Iziz will break the Republic's orbital choke on its own terms.",
            S_ACT_RES_SEP,
            vec![rlink(9)],
        ),
        // R6: Brutal / Judgmental Dark Side arbitration (Rule 13 crisp chunk)
        node(
            "[Dark Side] Talia starves her docks, Vaklu hides stolen warheads behind grain, and your Guild skims both sides. Seize the shipment under martial forfeit, loose Clan Ordo on the smugglers, and pay war-indemnity levies into my shadow accounts.",
            S_ACT_RES_DS,
            vec![rlink(9)],
        ),
        // R7: Fierce Undivided / Purple arbitration
        node(
            "[Undivided Conviction] Lock every warhead under Mandalore's audit and strip both Talia's punitive tariffs and Vaklu's gun-runners off civilian barges. Bind every dock seal to an enforceable mutual-deterrence charter.",
            S_ACT_RES_UND,
            vec![rlink(9)],
        ),
        // R8: WIS 15 Cycle cross-examination Beat 1 (NO script -- Escape-safe!)
        node(
            "[Wisdom 15] Watch the dockhands and palace guards across this square, Factor. This blockade is not about grain tariffs -- Iziz still carries the panic of the Mandalorian siege, and both sides are fighting that old war again.",
            "",
            vec![rlink(10)],
        ),
        // R9: WIS 15 Beat 2 commit reply (re-verifies WIS >= 15, sets PR_CYCLE_MASK_A bit 4!)
        node(
            "[Press the Cycle] The war did not end when the guns cooled, Sadek. Every border world that turns siege panic into a fresh blockade bleeds the Republic weak for whatever waits past the Outer Rim.",
            S_ACT_WIS_SAD,
            vec![rlink(11)],
        ),
        // R10: INT 16 Cycle cross-examination Beat 1 (NO script -- Escape-safe!)
        node(
            "[Intelligence 16] Check your ledger dates, Factor: Republic restoration levies starve the port, Vaklu smuggles Beskar ordnance into the pinch, and Talia seals the gates. That is the exact three-stage border collapse from ten years ago.",
            "",
            vec![rlink(12)],
        ),
        // R11: INT 16 Beat 2 commit reply (re-verifies INT >= 16, sets PR_CYCLE_MASK_A bit 4!)
        node(
            "[Press the Cycle] That is not local incompetence -- it is a repeating pattern. Strip a border port of credit and convoys, let local factions smuggle siege arms into the gap, and the same war erupts on schedule.",
            S_ACT_INT_SAD,
            vec![rlink(13)],
        ),
        // R12: Clean exit
        node("[Leave]", "", Vec::new()),
    ];

    wrap_dlg(
        vec![
            link(1, S_DONE_LS),
            link(2, S_DONE_SEP),
            link(3, S_DONE_DS),
            link(4, S_DONE_UND),
            link(5, S_TRACED),
            link(6, S_SADEK_BRF),
            rlink(0),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// Dialogue 2: Clan Ordo Armorer Vesh Kal (`401dxn` Mandalorian Camp Gate, `pr_dxn_vesh`)
// ====================================================================================================

pub fn build_vesh_dlg() -> Dlg {
    let entries = vec![
        // E0: First meeting
        entry_node_vo(
            "Step clear of the munitions rack, outsider. Vesh Kal, Clan Ordo armorer. Twelve \
             crate-lots of Beskar-alloy breaching warheads vanished off our perimeter drop three \
             rotations ago, and their salvage transponders pinged once along Iziz's orbital freight \
             lanes before cutting dead. Mandalorian siege steel does not belong in Onderon's street \
             brawl.",
            "",
            "pr_op_vsh01",
            vec![
                link(0, S_CAN_LNK_SAD),
                rlink(1),
                link(2, S_CAN_AUDIT),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E1: Post-resolution (Light Side -- Humanitarian Corridor & Clan Restitution)
        entry_node_vo(
            "All twelve lots are back under Clan Ordo's lock, seals unbroken, and Iziz's food \
             barges are running clean without Mandalorian charges strapped under the deckplates. \
             You fought that mess with honor, Jedi. The clan remembers.",
            "",
            "pr_op_vsh02",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E2: Post-resolution (Separatist Break -- Vaklu Runners Armed)
        entry_node_vo(
            "You buried our transponder codes and left Clan Ordo's breaching steel in the hands \
             of Vaklu's street agitators. When Onderon's politics bleed back onto Dxun, do not \
             expect my forge to spare a single bolt for your banner.",
            "",
            "pr_op_vsh03",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E3: Post-resolution (Brutal / Judgmental Dark Side -- Sovereign Forfeit & Iron Tribute)
        entry_node_vo(
            "Our retrieval hunters ran down Vaklu's smuggling crew before midnight and dragged \
             the warheads home under martial forfeit. Cold work -- you broke both Iziz factions \
             without firing a shot of your own. Clan Ordo respects iron, even when it cuts deep.",
            "",
            "pr_op_vsh04",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E4: Post-resolution (Fierce Undivided / Purple -- Mutual Deterrence Charter)
        entry_node_vo(
            "Every Beskar warhead is logged back under Mandalore's audit seal, and the mutual \
             deterrence charter keeps both Talia's customs hawks and Vaklu's smugglers off the \
             civilian freight lanes. Clean steel, clean lines -- that is how borders stay quiet.",
            "",
            "pr_op_vsh05",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E5: Warheads traced -- ready for arbitration!
        entry_node_vo(
            "The trace is airtight: Vaklu's runners packed our Beskar warheads inside Iziz \
             Merchant Guild grain barges using forged Royalist customs tags. My retrieval team \
             is geared and waiting on the ridge. Give the verdict before we drop on the Sky Ramp \
             ourselves.",
            "",
            "pr_op_vsh06",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E6: Already briefed Vesh Kal, awaiting Iziz customs match or audit
        entry_node_vo(
            "Have you matched our missing warhead lot serials against Iziz's dock manifests yet? \
             The Merchant Quarter factors see every ton passing the Sky Ramp -- or if you can \
             read encrypted burst drift, pull the bounce vector straight off my transponder slate.",
            "",
            "pr_op_vsh07",
            vec![
                link(0, S_CAN_LNK_SAD),
                link(2, S_CAN_AUDIT),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E7: Briefing accepted
        entry_node_vo(
            "Here are the Beskar lot serials and the final transponder ping window over Iziz. \
             Cross-reference them with a Merchant Quarter dock factor -- or crack the doppler \
             signature here if you have the skill. Bring me the name behind the theft before \
             those warheads level a city block.",
            "",
            "pr_op_vsh08",
            vec![
                link(2, S_CAN_AUDIT),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E8: Warheads traced confirmation -> arbitration menu!
        entry_node_vo(
            "Hiding Mandalorian breaching warheads under civilian grain sacks... that is coward's \
             work, meant to drag Clan Ordo and the Republic into Iziz's civil war in one blast. \
             You have both halves of the chain in your hand, Jedi. Speak your terms and I will \
             hold or loose the retrieval squad on your word.",
            "",
            "pr_op_vsh09",
            vec![
                rlink(4),
                rlink(5),
                rlink(6),
                rlink(7),
                link(8, S_C_WIS15),
                link(10, S_C_INT16),
                rlink(12),
            ],
        ),
        // E9: Resolution confirmation
        entry_node_vo(
            "The order is on the burst channel. Whether Iziz learns anything from this embargo \
             or bleeds itself dry anyway, Clan Ordo knows exactly where you stand.",
            "",
            "pr_op_vsh10",
            vec![link(8, S_C_WIS15), link(10, S_C_INT16), rlink(12)],
        ),
        // E10: WIS 15 Beat 1 pushback (Escape-safe: zero commit yet!)
        entry_node_vo(
            "Watch your tongue, Jedi -- do not lecture an armorer about old wars. I pulled \
             shattered plates off brothers in the Onderon mud and watched what was left of our \
             clans burn above Malachor. When I hear Iziz rattling weapons across the canopy, it \
             feels like the dead never finished dying.",
            "",
            "pr_op_vsh11",
            vec![rlink(9), rlink(12)],
        ),
        // E11: WIS 15 Beat 2 concession
        entry_node_vo(
            "A Cycle... warriors and merchants answering old scars with fresh blood until the \
             echo rolls right past the Outer Rim. Mandalore himself talks in quiet hours about \
             a shadow out beyond the dark. If our warheads feed that echo again, we are digging \
             our own graves twice.",
            "",
            "pr_op_vsh12",
            vec![link(3, S_OPEN_MAIN), rlink(12)],
        ),
        // E12: INT 16 Beat 1 pushback (Escape-safe: zero commit yet!)
        entry_node_vo(
            "Wait -- check the ballistic yield table on my slate. Beskar breaching warheads crack \
             cruiser bulkheads and planetary shield pylons, not street barricades. Nobody inside \
             Iziz needs twelve lots of anti-capital ordnance unless they want a Republic sector \
             fleet pinned right here over Onderon.",
            "",
            "pr_op_vsh13",
            vec![rlink(11), rlink(12)],
        ),
        // E13: INT 16 Beat 2 concession
        entry_node_vo(
            "The exact same diversion we marched into ten years ago -- bleed the Republic on a \
             border flashpoint while an older enemy watches from beyond the Rim. Different banners \
             in Iziz, same wheel turning underneath. I will pass that analysis straight to \
             Mandalore's war-table.",
            "",
            "pr_op_vsh14",
            vec![link(3, S_OPEN_MAIN), rlink(12)],
        ),
    ];

    let replies = vec![
        // R0: Link Orin Sadek's Iziz customs manifests
        node(
            "[Iziz Customs Manifests] Guild Factor Orin Sadek logged twenty tons of off-manifest cargo under duplicated Royalist seals -- match his berth codes against your missing Beskar lots.",
            S_ACT_LNK_VSH,
            vec![rlink(8)],
        ),
        // R1: Accept Vesh Kal's lot serials
        node(
            "Give me the Beskar warhead serials and transponder window. I will track them through Iziz's blockade.",
            S_ACT_VSH_BRF,
            vec![rlink(7)],
        ),
        // R2: Direct INT 14 / Awareness 12 / Computer Use 12 audit
        node(
            "[Intelligence 14 / Awareness 12 / Computer Use 12] Check the doppler bounce on your transponder log -- that burst came off an Iziz Merchant Quarter grain barge, not a gunship. Vaklu's runners hid your Beskar in relief freight.",
            S_ACT_AUDIT,
            vec![rlink(8)],
        ),
        // R3: Return to warhead business after Cycle deduction
        node(
            "Back to the missing Beskar warheads.",
            "",
            vec![link(5, S_TRACED), link(6, S_VESH_BRF), rlink(0)],
        ),
        // R4: Light Side arbitration
        node(
            "[Light Side] Recover every warhead intact for Clan Ordo, expose the forged customs seals, and guarantee Queen Talia's open relief corridor into Iziz.",
            S_ACT_RES_LS,
            vec![rlink(9)],
        ),
        // R5: Separatist blockade-break arbitration
        node(
            "[Separatist Embargo Break] Stand down your retrieval teams -- I am letting Vaklu's runners keep the warheads to shatter the Republic's orbital choke on Onderon.",
            S_ACT_RES_SEP,
            vec![rlink(9)],
        ),
        // R6: Brutal / Judgmental Dark Side arbitration (Rule 13 crisp chunk)
        node(
            "[Dark Side] Declare martial forfeit over the diverted shipment and loose Clan Ordo's hunters on Vaklu's smugglers. I will wring Iziz's merchant guild for war-indemnity tribute until this sector obeys.",
            S_ACT_RES_DS,
            vec![rlink(9)],
        ),
        // R7: Fierce Undivided / Purple arbitration
        node(
            "[Undivided Conviction] Reclaim every warhead under Mandalore's iron audit and enforce a mutual-deterrence charter -- strip BOTH Vaklu's gun-runners and Talia's strangling tariffs off civilian lanes.",
            S_ACT_RES_UND,
            vec![rlink(9)],
        ),
        // R8: WIS 15 Cycle cross-examination Beat 1 (NO script -- Escape-safe!)
        node(
            "[Wisdom 15] Your grip on that rack is not an armorer's pride, Vesh Kal. You watched the Mandalorian Wars tear through Iziz once, and you recognize the same mobilization behind Vaklu's blockade.",
            "",
            vec![rlink(10)],
        ),
        // R9: WIS 15 Beat 2 commit reply (re-verifies WIS >= 15, sets PR_CYCLE_MASK_A bit 4!)
        node(
            "[Press the Cycle] The war at Onderon and Malachor never ended -- it just changed banners. While border worlds settle old scores with stolen Beskar, something beyond the Rim keeps counting every ship the Republic loses.",
            S_ACT_WIS_VSH,
            vec![rlink(11)],
        ),
        // R10: INT 16 Cycle cross-examination Beat 1 (NO script -- Escape-safe!)
        node(
            "[Intelligence 16] Beskar breaching warheads are useless against street crowds, Armorer. They only make sense if an outside broker wants Iziz's coup to escalate fast enough to pin down a Republic sector fleet.",
            "",
            vec![rlink(12)],
        ),
        // R11: INT 16 Beat 2 commit reply (re-verifies INT >= 16, sets PR_CYCLE_MASK_A bit 4!)
        node(
            "[Press the Cycle] The clans were driven across this frontier once to bleed the Republic dry before an older enemy moved. Vaklu's rebellion is the second turn of that same wheel.",
            S_ACT_INT_VSH,
            vec![rlink(13)],
        ),
        // R12: Clean exit
        node("[Return to the jungle trail]", "", Vec::new()),
    ];

    wrap_dlg(
        vec![
            link(1, S_DONE_LS),
            link(2, S_DONE_SEP),
            link(3, S_DONE_DS),
            link(4, S_DONE_UND),
            link(5, S_TRACED),
            link(6, S_VESH_BRF),
            rlink(0),
        ],
        entries,
        replies,
    )
}

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_OND_SADEK, build_sadek_dlg());
    d.register_custom_dlg(DLG_DXN_VESH, build_vesh_dlg());
}

// ====================================================================================================
// Resolution & Cycle Commit Helpers (Strictly Idempotent & Escape-Safe)
// ====================================================================================================

fn commit_arbitration(runner: &mut Runner, owner: u32, outcome: u8) {
    ensure_globals(runner);
    let m = pol_mask(runner);
    // Require Exile leader, genuine trace, AND single-shot idempotency (zero companion / free-reward exploit).
    if !is_exile_controlled(runner) || (m & POL_WARHEADS_TRACED) == 0 || (m & POL_RESOLVED) != 0 {
        return;
    }
    let encoded = (outcome & 0x03) << POL_OUTCOME_SHIFT;
    let next = (m & !POL_OUTCOME_MASK) | POL_RESOLVED | encoded;
    write_raw_u8(runner, GLOBAL_OND_POL_M, next);

    match outcome {
        OUTCOME_LIGHT_CORRIDOR => {
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                8,
                "Iziz Blockade: Restored Audited Royalist Relief Corridor",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Mandalorians,
                8,
                "Dxun Embargo: Returned Stolen Beskar-Alloy Warheads to Clan Ordo",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                6,
                "Iziz Blockade: Protected Republic Relief Lanes",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonSeparatists,
                -8,
                "Iziz Blockade: Dismantled Vaklu's Covert Arms Smuggling",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                -4,
                "Iziz Blockade: Shut Down Shadow Freight Arbitrage",
            );
            shift_alignment(runner, owner, ALIGN_LIGHT, 6);
            award_xp(runner, owner, 550);
            award_credits(runner, owner, 400);
            set_journal_state(runner, 40, true);
        }
        OUTCOME_SEPARATIST_BREAK => {
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonSeparatists,
                10,
                "Iziz Blockade: Armed Vaklu's Blockade Runners",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                5,
                "Iziz Blockade: Profited From Divided Rim Tariffs",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                -10,
                "Iziz Blockade: Broke Queen Talia's Orbital Embargo",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Mandalorians,
                -8,
                "Dxun Embargo: Diverted Clan Ordo Beskar Warheads to Iziz",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -6,
                "Iziz Blockade: Undercut Republic Tariff Enforcement",
            );
            shift_alignment(runner, owner, ALIGN_DARK, 5);
            award_xp(runner, owner, 550);
            award_credits(runner, owner, 700);
            set_journal_state(runner, 50, true);
        }
        OUTCOME_DARK_SEIZURE => {
            adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                10,
                "Iziz Blockade: Bound Guild Levies Into Shadow Stabilization",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Mandalorians,
                6,
                "Dxun Embargo: Enforced Iron Forfeit Against Warhead Thieves",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                -8,
                "Iziz Blockade: Humiliated Crown Tariff Authority",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonSeparatists,
                -8,
                "Iziz Blockade: Purged Vaklu's Covert Smuggling Cell",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -6,
                "Iziz Blockade: Imposed Sovereign War-Indemnity Over Senate Law",
            );
            shift_alignment(runner, owner, ALIGN_DARK, 10);
            award_xp(runner, owner, 600);
            award_credits(runner, owner, 950);
            set_journal_state(runner, 60, true);
        }
        OUTCOME_UNDIVIDED_CHARTER => {
            adjust_rep_with_notice(
                runner,
                FactionId::Mandalorians,
                8,
                "Dxun Embargo: Restored Clan Ordo Munitions Under Mutual Deterrence",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                5,
                "Iziz Blockade: Preserved Civilian Order Without Tariff Strangulation",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                5,
                "Iziz Blockade: Stabilized Frontier Shipping Without Military Escalation",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                6,
                "Iziz Blockade: Underwrote Armed-Neutrality Trade Enforcement",
            );
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonSeparatists,
                -4,
                "Iziz Blockade: Stripped Smuggled Ordnance From Civilian Barges",
            );
            crate::disturbances::award_undivided_alignment(runner, 2);
            award_xp(runner, owner, 600);
            award_credits(runner, owner, 500);
            set_journal_state(runner, 70, true);
        }
        _ => {}
    }
}

fn commit_cycle_wis15(runner: &mut Runner, owner: u32, from_dxun: bool) {
    // Re-verify Exile-controlled leader AND WIS >= 15 inside commit script (zero companion cheese!).
    // Alignment-neutral factual deduction so pure LS/DS builds are never center-pulled.
    if !is_exile_controlled(runner) || speaker_effective_wis(runner) < 15 {
        return;
    }
    if set_pol_bits(runner, POL_CYCLE_WIS_DONE) {
        set_cycle_a_bit4(runner);
        if from_dxun {
            adjust_rep_with_notice(
                runner,
                FactionId::Mandalorians,
                2,
                "Dxun Cycle Insight: Linked Iziz Blockade to Mandalorian Siege Trauma",
            );
        } else {
            adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                2,
                "Iziz Cycle Insight: Exposed the Siege Trauma Behind the Blockade",
            );
        }
        award_xp(runner, owner, 250);
    }
}

fn commit_cycle_int16(runner: &mut Runner, owner: u32, from_dxun: bool) {
    // Re-verify Exile-controlled leader AND INT >= 16 inside commit script (zero companion cheese!).
    // Alignment-neutral factual deduction so pure LS/DS builds are never center-pulled.
    if !is_exile_controlled(runner) || speaker_effective_int(runner) < 16 {
        return;
    }
    if set_pol_bits(runner, POL_CYCLE_INT_DONE) {
        set_cycle_a_bit4(runner);
        if from_dxun {
            adjust_rep_with_notice(
                runner,
                FactionId::Mandalorians,
                2,
                "Dxun Cycle Deduction: Proved Border Fleet-Pinning Pattern",
            );
        } else {
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                2,
                "Iziz Cycle Deduction: Mapped the Three-Stage Outer Rim Collapse",
            );
        }
        adjust_rep_with_notice(
            runner,
            FactionId::GotoShadowNetwork,
            2,
            "Onderon-Dxun Cycle: Correlated Rim Destabilization Vectors",
        );
        award_xp(runner, owner, 275);
    }
}

// ====================================================================================================
// Custom Object & Dialogue Script Dispatchers (Wired via `phase_a.rs` & `dialogue.rs`)
// ====================================================================================================

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_SADEK => DLG_OND_SADEK,
        S_OBJ_VESH => DLG_DXN_VESH,
        _ => return false,
    };
    register_dialogues(runner);
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return true;
    };
    if !is_exile_controlled(runner) {
        if runner.server.dialogue.gui_state != 0 && crate::dialogue::running(runner).is_none() {
            crate::dialogue::set_gui_state(
                runner,
                0,
                "onderon_politics requires Exile as active leader".to_string(),
            );
        }
        runner.server.barks.said.push(Said::Log {
            line: b"Only the Exile can speak to arbitrate the Onderon-Dxun embargo.".to_vec(),
        });
        return true;
    }
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, dlg, exile) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, exile, dlg, 0);
    }
    true
}

pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        // --- Conditionals ---
        S_DONE_LS => Some(Some(i32::from(resolved_outcome_matches(
            runner,
            OUTCOME_LIGHT_CORRIDOR,
        )))),
        S_DONE_SEP => Some(Some(i32::from(resolved_outcome_matches(
            runner,
            OUTCOME_SEPARATIST_BREAK,
        )))),
        S_DONE_DS => Some(Some(i32::from(resolved_outcome_matches(
            runner,
            OUTCOME_DARK_SEIZURE,
        )))),
        S_DONE_UND => Some(Some(i32::from(resolved_outcome_matches(
            runner,
            OUTCOME_UNDIVIDED_CHARTER,
        )))),
        S_TRACED => {
            let m = pol_mask(runner);
            Some(Some(i32::from(
                (m & POL_RESOLVED) == 0 && (m & POL_WARHEADS_TRACED) != 0,
            )))
        }
        S_SADEK_BRF => {
            let m = pol_mask(runner);
            Some(Some(i32::from(
                (m & POL_RESOLVED) == 0
                    && (m & POL_WARHEADS_TRACED) == 0
                    && (m & POL_SADEK_BRIEFED) != 0,
            )))
        }
        S_VESH_BRF => {
            let m = pol_mask(runner);
            Some(Some(i32::from(
                (m & POL_RESOLVED) == 0
                    && (m & POL_WARHEADS_TRACED) == 0
                    && (m & POL_VESH_BRIEFED) != 0,
            )))
        }
        S_OPEN_MAIN => Some(Some(i32::from((pol_mask(runner) & POL_RESOLVED) == 0))),
        S_CAN_LNK_VSH => {
            let m = pol_mask(runner);
            Some(Some(i32::from(
                (m & POL_RESOLVED) == 0
                    && (m & POL_WARHEADS_TRACED) == 0
                    && (m & POL_VESH_BRIEFED) != 0,
            )))
        }
        S_CAN_LNK_SAD => {
            let m = pol_mask(runner);
            Some(Some(i32::from(
                (m & POL_RESOLVED) == 0
                    && (m & POL_WARHEADS_TRACED) == 0
                    && (m & POL_SADEK_BRIEFED) != 0,
            )))
        }
        S_CAN_AUDIT => {
            let m = pol_mask(runner);
            Some(Some(i32::from(
                (m & POL_RESOLVED) == 0
                    && (m & POL_WARHEADS_TRACED) == 0
                    && can_pass_audit(runner),
            )))
        }
        S_C_WIS15 => Some(Some(i32::from(
            is_exile_controlled(runner)
                && (pol_mask(runner) & POL_CYCLE_WIS_DONE) == 0
                && speaker_effective_wis(runner) >= 15,
        ))),
        S_C_INT16 => Some(Some(i32::from(
            is_exile_controlled(runner)
                && (pol_mask(runner) & POL_CYCLE_INT_DONE) == 0
                && speaker_effective_int(runner) >= 16,
        ))),

        // --- Reply-Only Escape-Safe Commit Actions ---
        S_ACT_SAD_BRF => {
            if set_pol_bits(runner, POL_SADEK_BRIEFED) {
                set_journal_state(runner, 10, false);
            }
            Some(None)
        }
        S_ACT_VSH_BRF => {
            if set_pol_bits(runner, POL_VESH_BRIEFED) {
                set_journal_state(runner, 20, false);
            }
            Some(None)
        }
        S_ACT_LNK_SAD => {
            let m = pol_mask(runner);
            if (m & POL_RESOLVED) == 0
                && (m & POL_VESH_BRIEFED) != 0
                && set_pol_bits(runner, POL_SADEK_BRIEFED | POL_WARHEADS_TRACED)
            {
                award_xp(runner, owner, 150);
                set_journal_state(runner, 30, false);
            }
            Some(None)
        }
        S_ACT_LNK_VSH => {
            let m = pol_mask(runner);
            if (m & POL_RESOLVED) == 0
                && (m & POL_SADEK_BRIEFED) != 0
                && set_pol_bits(runner, POL_VESH_BRIEFED | POL_WARHEADS_TRACED)
            {
                award_xp(runner, owner, 150);
                set_journal_state(runner, 30, false);
            }
            Some(None)
        }
        S_ACT_AUDIT => {
            let m = pol_mask(runner);
            if (m & POL_RESOLVED) == 0
                && (m & POL_WARHEADS_TRACED) == 0
                && can_pass_audit(runner)
                && set_pol_bits(runner, POL_WARHEADS_TRACED)
            {
                award_xp(runner, owner, 150);
                set_journal_state(runner, 30, false);
            }
            Some(None)
        }
        S_ACT_RES_LS => {
            commit_arbitration(runner, owner, OUTCOME_LIGHT_CORRIDOR);
            Some(None)
        }
        S_ACT_RES_SEP => {
            commit_arbitration(runner, owner, OUTCOME_SEPARATIST_BREAK);
            Some(None)
        }
        S_ACT_RES_DS => {
            commit_arbitration(runner, owner, OUTCOME_DARK_SEIZURE);
            Some(None)
        }
        S_ACT_RES_UND => {
            commit_arbitration(runner, owner, OUTCOME_UNDIVIDED_CHARTER);
            Some(None)
        }
        S_ACT_WIS_SAD => {
            commit_cycle_wis15(runner, owner, false);
            Some(None)
        }
        S_ACT_WIS_VSH => {
            commit_cycle_wis15(runner, owner, true);
            Some(None)
        }
        S_ACT_INT_SAD => {
            commit_cycle_int16(runner, owner, false);
            Some(None)
        }
        S_ACT_INT_VSH => {
            commit_cycle_int16(runner, owner, true);
            Some(None)
        }
        _ => None,
    }
}

// ====================================================================================================
// Entity Spawners & Idempotent Module Hook (`502ond` & `401dxn`)
// ====================================================================================================

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn remove_creature_by_tag(runner: &mut Runner, tag: &[u8]) {
    let Some(oid) = find_creature_by_tag(runner, tag).map(ObjectId) else {
        return;
    };
    runner.server.module.tags.remove(oid.0);
    runner.server.ai.remove(oid.0);
    runner.server.states.remove(&oid.0);
    runner.server.dialogue.objects.remove(&oid.0);
    if let Some(area) = runner.server.area.as_mut() {
        area.objects.remove(&oid);
        area.list.retain(|&id| id != oid);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_politics_npc(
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
    c.scripts[7] = talk_script.as_bytes().to_vec();
    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    true
}

/// Ensures **Guild Factor Orin Sadek** (`502ond` -- skipped cleanly when `502OND_Riot == 1`!)
/// and **Clan Ordo Armorer Vesh Kal** (`401dxn`) are spawned and their dialogues registered.
/// 100% idempotent across module re-entry and save loads.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let module = active_module_lower(runner);
    if !matches!(module.as_str(), "502ond" | "401dxn") {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0usize;
    match module.as_str() {
        "502ond" => {
            if is_iziz_riot_active(runner) {
                remove_creature_by_tag(runner, TAG_OND_SADEK);
                return 0;
            }
            if spawn_politics_npc(
                runner,
                TAG_OND_SADEK,
                "Orin Sadek (Guild Factor)",
                APP_OND_SADEK,
                0,
                POS_502_SADEK,
                YAW_502_SADEK,
                DLG_OND_SADEK,
                S_OBJ_SADEK,
            ) {
                added += 1;
            }
        }
        "401dxn" => {
            if spawn_politics_npc(
                runner,
                TAG_DXN_VESH,
                "Vesh Kal (Clan Ordo Armorer)",
                APP_DXN_VESH,
                1,
                POS_401_VESH,
                YAW_401_VESH,
                DLG_DXN_VESH,
                S_OBJ_VESH,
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
    use std::collections::HashSet;

    use tsl_dialogue::model::res_text;
    use tsl_nwscript::commands::globals::{self, EXTENDED_SLOT_BASE, KIND_BOOLEAN, KIND_NUMBER};
    use tsl_world::ObjectId;

    use super::*;
    use crate::faction_bridge::{
        GLOBAL_REP_UNLOCKED, get_rep, set_rep, write_raw_u8,
    };
    use crate::server::{Server, SimArea};

    fn make_runner(module: &str, int_score: u8, wis_score: u8, awr: i8, comp: i8) -> Runner {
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
        pc.object.tag = b"player".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        // GFF ability order: [Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5]
        pc.stats.abilities = [12, 12, int_score, wis_score, 12, 12];
        pc.stats.rules.skill_ranks = vec![comp, 0, 0, awr, 0, 0, 0, 0];
        server.register_creature(pc, None);
        server.party.creatures = vec![pc_id.0];
        server.party.controlled = Some(pc_id.0);
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".into(),
            credits: 1000,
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

        let mut runner = Runner::new(
            server,
            tsl_nwscript::nss::Definitions::parse("").unwrap(),
        );
        ensure_globals(&mut runner);
        // Activate post-Citadel reputation so faction_bridge deltas persist in tests.
        write_raw_u8(&mut runner, GLOBAL_REP_UNLOCKED, 1);
        runner
    }

    fn equip_ability_implant(runner: &mut Runner, nw_subtype: u16, bonus: u16) {
        let pc_id = crate::disturbances::exile_pc(runner).expect("pc");
        let item_id = runner.server.ids.allocate(false);
        let mut item = tsl_world::Item::new(item_id);
        item.properties[0].push(tsl_world::properties::ItemProperty {
            kind: ITEM_PROP_ABILITY_BONUS,
            subtype: nw_subtype,
            cost_table: 1,
            cost_value: bonus,
            param1: 0xff,
            param1_value: 0,
            chance: 100,
            uses_per_day: 0xff,
            useable: 1,
            upgrade_type: 0xff,
            prop_upgrade: 0xff,
        });
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(pc_id)))
        {
            c.data.equipment.push((0x0200, item));
        }
    }

    fn add_ability_effect(runner: &mut Runner, kind: u16, nw_subtype: i32, amount: i32) {
        let pc_id = crate::disturbances::exile_pc(runner).expect("pc");
        let mut ge = tsl_rules::game_effect::GameEffect::new(1, 1);
        ge.kind = kind;
        ge.count = 2;
        ge.ints = Some(vec![nw_subtype, amount]);
        let ef = tsl_world::effects::Effect {
            key: tsl_world::effects::new_key(),
            data: ge,
        };
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(pc_id)))
        {
            c.data.effects.push(ef);
        }
    }

    #[test]
    fn rule10_empty_sound_pure_ascii_valid_links_and_vo_manifest_parity() {
        let dlgs = [
            ("502ond", DLG_OND_SADEK, build_sadek_dlg()),
            ("401dxn", DLG_DXN_VESH, build_vesh_dlg()),
        ];
        let raw_mod_ids = ["502ond", "401dxn", "204tel", "003ebo", "PR_"];

        let mut expected_vo_keys: Vec<(&str, &str, String)> = Vec::new();

        for (module, name, dlg) in &dlgs {
            assert!(!dlg.starting.is_empty(), "{name} missing StartingList");
            let mut scripts = Vec::new();
            for l in &dlg.starting {
                assert!((l.index as usize) < dlg.entries.len(), "{name} starting link OOB");
                let a = res_text(&l.active);
                if !a.is_empty() {
                    scripts.push(a);
                }
            }
            for (i, e) in dlg.entries.iter().enumerate() {
                // Rule 10 strict check: bespoke Orpheus-3B VO (`pr_op_{sad,vsh}01..14`) wired 1:1!
                let expected_vo = format!(
                    "{}{:02}",
                    if *name == "pr_ond_sadek" { "pr_op_sad" } else { "pr_op_vsh" },
                    i + 1
                );
                assert_eq!(res_text(&e.sound), expected_vo, "{name} E{i} expected bespoke VO {expected_vo}");
                assert_eq!(e.no_vo, 0, "{name} E{i} MUST have no_vo == 0");
                assert_eq!(e.sound_exists, 1, "{name} E{i} MUST have sound_exists == 1");
                assert_eq!(e.wait_flags, 2, "{name} E{i} MUST have wait_flags == 2");
                // Rule 8 Escape-safety: entry nodes NEVER carry commit scripts!
                assert_eq!(e.script, [0; 16], "{name} E{i} MUST NOT run action scripts on entry");

                let bytes = &e.text.as_ref().expect("entry text").strings[0].1;
                let txt = std::str::from_utf8(bytes).expect("utf8");
                assert!(txt.is_ascii() && !txt.is_empty(), "{name} E{i} must be non-empty ASCII");
                assert!(
                    !txt.contains('*') && !txt.contains('{') && !txt.contains('}'),
                    "{name} E{i} contains forbidden stage markers"
                );
                for forbidden in raw_mod_ids {
                    assert!(
                        !txt.contains(forbidden)
                            && !txt.to_ascii_lowercase().contains(&forbidden.to_ascii_lowercase()),
                        "{name} E{i} leaked raw identifier {forbidden}"
                    );
                }
                for l in &e.links {
                    assert!((l.index as usize) < dlg.replies.len(), "{name} E{i} reply link OOB");
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        scripts.push(a);
                    }
                }
                expected_vo_keys.push((module, name, format!("E{i}")));
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                assert_eq!(r.sound, [0; 16], "{name} R{i} MUST have empty sound");
                assert_eq!(r.no_vo, 1, "{name} R{i} MUST have no_vo == 1");
                assert_eq!(r.sound_exists, 0, "{name} R{i} MUST have sound_exists == 0");

                let bytes = &r.text.as_ref().expect("reply text").strings[0].1;
                let txt = std::str::from_utf8(bytes).expect("utf8");
                assert!(txt.is_ascii() && !txt.is_empty(), "{name} R{i} must be non-empty ASCII");
                for forbidden in raw_mod_ids {
                    assert!(
                        !txt.contains(forbidden)
                            && !txt.to_ascii_lowercase().contains(&forbidden.to_ascii_lowercase()),
                        "{name} R{i} leaked raw identifier {forbidden}"
                    );
                }
                let sc = res_text(&r.script);
                if !sc.is_empty() {
                    scripts.push(sc);
                }
                for l in &r.links {
                    assert!((l.index as usize) < dlg.entries.len(), "{name} R{i} entry link OOB");
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        scripts.push(a);
                    }
                }
            }
            for sc in scripts {
                assert!(sc.len() <= 16, "{name} script {sc} > 16B");
                let mut probe = make_runner(module, 16, 15, 12, 12);
                assert!(
                    run_custom_dialogue_script(&mut probe, &sc, 0).is_some(),
                    "{name}: script '{sc}' NOT dispatched by run_custom_dialogue_script!"
                );
            }
        }

        // Verify 1:1 parity between all spoken entries, Entry #42 VO_ACTING_NOTES, and pack/override WAV+LIP assets.
        assert_eq!(VO_ACTING_NOTES.len(), expected_vo_keys.len());
        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");
        let valid_stakes = ["routine", "tense", "high_stakes", "climactic"];
        let mut seen_vo = HashSet::new();
        for (note, (exp_mod, exp_dlg, exp_node)) in VO_ACTING_NOTES.iter().zip(&expected_vo_keys) {
            assert_eq!(note.module, *exp_mod);
            assert_eq!(note.dlg_resref, *exp_dlg);
            assert_eq!(note.node_id, exp_node.as_str());
            assert!(!note.canonical_no_clone, "original NPCs must not be marked canonical_no_clone");
            assert!(
                !note.proposed_vo_resref.is_empty()
                    && note.proposed_vo_resref.len() <= 16
                    && note
                        .proposed_vo_resref
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "invalid proposed_vo_resref {}",
                note.proposed_vo_resref
            );
            assert!(
                seen_vo.insert(note.proposed_vo_resref),
                "duplicate proposed_vo_resref {}",
                note.proposed_vo_resref
            );
            assert!(
                valid_stakes.contains(&note.dramatic_stakes),
                "invalid dramatic_stakes {}",
                note.dramatic_stakes
            );
            assert!(
                note.acting_direction.is_ascii() && note.acting_direction.len() >= 40,
                "acting_direction too short or non-ASCII on {}",
                note.proposed_vo_resref
            );
            assert!(note.speaker_name.is_ascii() && !note.speaker_name.is_empty());

            let wav_path = override_dir.join(format!("{}.wav", note.proposed_vo_resref));
            let lip_path = override_dir.join(format!("{}.lip", note.proposed_vo_resref));
            let wav = std::fs::read(&wav_path)
                .unwrap_or_else(|e| panic!("missing {}: {e}", wav_path.display()));
            assert!(wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE");
            assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "PCM");
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "mono");
            assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 48_000, "48 kHz");
            assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "16-bit");
            let lip_bytes = std::fs::read(&lip_path)
                .unwrap_or_else(|e| panic!("missing {}: {e}", lip_path.display()));
            let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                .unwrap_or_else(|e| panic!("invalid LIP {}: {e}", note.proposed_vo_resref));
            assert!(lip.length > 0.5 && lip.keys.len() >= 4 && lip.curve(0.0).is_some());
        }

        // Verify all custom journal states are pure ASCII, use exact planetary.2da rows, and leak no raw IDs.
        for st in [10, 20, 30, 40, 50, 60, 70] {
            let (title, body, done, planet) =
                crate::phase_a::custom_journal_entry(JRL_OND_POL, st).expect("journal wired");
            assert!(title.is_ascii() && body.is_ascii());
            assert_eq!(done, st >= 40);
            let expected_planet = if st == 20 { PLANET_DXUN } else { PLANET_ONDERON };
            assert_eq!(planet, expected_planet, "journal state {st} wrong planetary.2da row");
            assert_eq!(PLANET_DXUN, 1, "Dxun must be planetary.2da row 1");
            assert_eq!(PLANET_ONDERON, 7, "Onderon must be planetary.2da row 7");
            for forbidden in raw_mod_ids {
                assert!(!body.to_ascii_lowercase().contains(&forbidden.to_ascii_lowercase()));
            }
        }
    }

    #[test]
    fn extended_global_uses_zero_vanilla_slots_even_when_tslrcm_table_is_full() {
        let mut server = Server::blank_for_test();
        for i in 0..1000 {
            let key = format!("TSLRCM_NUM_{i:04}");
            assert!(globals::add(&mut server.globals, key.as_bytes(), KIND_NUMBER).is_some());
        }
        assert_eq!(server.globals.counts(), [0, 1000, 0, 0]);

        let mut r = Runner::new(
            server,
            tsl_nwscript::nss::Definitions::parse("").unwrap(),
        );
        ensure_globals(&mut r);

        assert_eq!(
            r.server.globals.counts(),
            [0, 1000, 0, 0],
            "PR_OND_POL_M & PR_CYCLE_MASK_A MUST consume ZERO vanilla GLOBALVARS slots"
        );
        let pol_slot = globals::find(&r.server.globals, GLOBAL_OND_POL_M.as_bytes()).unwrap();
        let cyc_slot = globals::find(&r.server.globals, GLOBAL_CYCLE_MASK_A.as_bytes()).unwrap();
        assert!(pol_slot >= EXTENDED_SLOT_BASE);
        assert!(cyc_slot >= EXTENDED_SLOT_BASE);

        // Verify persistence writes/reads cleanly through Image::extended AND survives binary GFF save/load!
        write_raw_u8(&mut r, GLOBAL_OND_POL_M, POL_SADEK_BRIEFED | POL_CYCLE_WIS_DONE);
        write_raw_u8(&mut r, GLOBAL_CYCLE_MASK_A, CYCLE_A_BIT_ONDERON_DXUN);
        let gff_bytes = tsl_world::save::globals::write_table(&r.server.globals);
        let parsed_vanilla = tsl_formats::save::globals::Globals::parse(&gff_bytes)
            .expect("GLOBALVARS.res must stay 100% compatible with retail GFF parsers");
        assert_eq!(parsed_vanilla.numbers.len(), 1000);
        let mut reloaded = tsl_world::save::globals::new_table();
        for i in 0..1000 {
            let key = format!("TSLRCM_NUM_{i:04}");
            globals::add(&mut reloaded, key.as_bytes(), KIND_NUMBER).unwrap();
        }
        tsl_world::save::globals::load(&mut reloaded, &gff_bytes).expect("load GLOBALVARS.res");
        assert_eq!(reloaded.counts(), [0, 1000, 0, 0]);
        assert_eq!(
            crate::faction_bridge::read_raw_u8_img(&reloaded, GLOBAL_OND_POL_M),
            POL_SADEK_BRIEFED | POL_CYCLE_WIS_DONE
        );
        assert_eq!(
            crate::faction_bridge::read_raw_u8_img(&reloaded, GLOBAL_CYCLE_MASK_A),
            CYCLE_A_BIT_ONDERON_DXUN
        );
    }

    #[test]
    fn iziz_riot_guard_skips_and_cleans_sadek_without_affecting_dxun() {
        // 1. Fresh 502ond with 502OND_Riot == 1 (tested as both NUMBER and BOOLEAN!) skips Sadek.
        let mut r_riot = make_runner("502ond", 12, 12, 4, 4);
        globals::add(&mut r_riot.server.globals, b"502OND_Riot", KIND_BOOLEAN);
        globals::set_value_boolean(&mut r_riot.server.globals, b"502OND_Riot", 1);
        assert!(is_iziz_riot_active(&r_riot));
        assert_eq!(ensure_module_hooks(&mut r_riot), 0);
        assert!(find_creature_by_tag(&r_riot, TAG_OND_SADEK).is_none());

        // 2. Calm 502ond (502OND_Riot == 0) spawns Sadek cleanly & idempotently.
        globals::set_value_boolean(&mut r_riot.server.globals, b"502OND_Riot", 0);
        assert!(!is_iziz_riot_active(&r_riot));
        assert_eq!(ensure_module_hooks(&mut r_riot), 1);
        assert!(find_creature_by_tag(&r_riot, TAG_OND_SADEK).is_some());
        assert_eq!(ensure_module_hooks(&mut r_riot), 0);

        // 3. If riot subsequently triggers (502OND_Riot == 1), Sadek is cleanly removed.
        globals::set_value_boolean(&mut r_riot.server.globals, b"502OND_Riot", 1);
        assert_eq!(ensure_module_hooks(&mut r_riot), 0);
        assert!(find_creature_by_tag(&r_riot, TAG_OND_SADEK).is_none());

        // 4. 401dxn Vesh Kal still spawns cleanly regardless of 502OND_Riot!
        let mut r_dxn = make_runner("401dxn", 12, 12, 4, 4);
        globals::add(&mut r_dxn.server.globals, b"502OND_Riot", KIND_NUMBER);
        globals::set_value_number(&mut r_dxn.server.globals, b"502OND_Riot", 1);
        assert_eq!(ensure_module_hooks(&mut r_dxn), 1);
        assert!(find_creature_by_tag(&r_dxn, TAG_DXN_VESH).is_some());
        assert_eq!(ensure_module_hooks(&mut r_dxn), 0);
    }

    #[test]
    fn effective_wis_and_int_support_effects_implants_and_zero_crossover() {
        // High INT (16), low WIS (10) -> passes INT 16, fails WIS 15!
        let mut r_int = make_runner("502ond", 16, 10, 0, 0);
        assert_eq!(speaker_effective_int(&r_int), 16);
        assert_eq!(speaker_effective_wis(&r_int), 10);
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_C_INT16, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_C_WIS15, 0), Some(Some(0)));
        // Direct call to WIS commit script with WIS 10 MUST be a no-op!
        run_custom_dialogue_script(&mut r_int, S_ACT_WIS_SAD, 0);
        assert_eq!(read_raw_u8(&r_int, GLOBAL_OND_POL_M), 0);
        assert_eq!(read_raw_u8(&r_int, GLOBAL_CYCLE_MASK_A), 0);

        // High WIS (15), low INT (10) -> passes WIS 15, fails INT 16!
        let mut r_wis = make_runner("401dxn", 10, 15, 0, 0);
        assert_eq!(speaker_effective_wis(&r_wis), 15);
        assert_eq!(speaker_effective_int(&r_wis), 10);
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_C_WIS15, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_C_INT16, 0), Some(Some(0)));
        // Direct call to INT commit script with INT 10 MUST be a no-op!
        run_custom_dialogue_script(&mut r_wis, S_ACT_INT_VSH, 0);
        assert_eq!(read_raw_u8(&r_wis, GLOBAL_OND_POL_M), 0);
        assert_eq!(read_raw_u8(&r_wis, GLOBAL_CYCLE_MASK_A), 0);

        // Equipped WIS +2 implant lifts WIS 13 -> 15 without touching INT!
        let mut r_imp = make_runner("502ond", 14, 13, 0, 0);
        assert_eq!(run_custom_dialogue_script(&mut r_imp, S_C_WIS15, 0), Some(Some(0)));
        equip_ability_implant(&mut r_imp, NW_ABILITY_WIS_SUBTYPE, 2);
        assert_eq!(speaker_effective_wis(&r_imp), 15);
        assert_eq!(speaker_effective_int(&r_imp), 14);
        assert_eq!(run_custom_dialogue_script(&mut r_imp, S_C_WIS15, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_imp, S_C_INT16, 0), Some(Some(0)));

        // Active INT +2 effect lifts INT 14 -> 16 without touching WIS!
        add_ability_effect(&mut r_imp, 36, i32::from(NW_ABILITY_INT_SUBTYPE), 2);
        assert_eq!(speaker_effective_int(&r_imp), 16);
        assert_eq!(speaker_effective_wis(&r_imp), 15);
        assert_eq!(run_custom_dialogue_script(&mut r_imp, S_C_INT16, 0), Some(Some(1)));

        // Companion/droid party-leader anti-cheese guard: Kreia/T3-M4 MUST NEVER pass Exile's
        // WIS 15 / INT 16 Cycles checks or make Vesh Kal address a droid as "Jedi"!
        let mut r_party = make_runner("401dxn", 10, 10, 0, 0);
        assert_eq!(ensure_module_hooks(&mut r_party), 1);
        let vesh_id = find_creature_by_tag(&r_party, TAG_DXN_VESH).expect("Vesh spawned");
        let exile_id = crate::disturbances::exile_pc(&r_party).unwrap();
        let droid_id = r_party.server.ids.allocate(false);
        let mut droid = tsl_world::Creature::new(droid_id);
        droid.object.tag = b"t3m4".to_vec();
        droid.party_member = 1;
        droid.stats.abilities = [10, 14, 18, 17, 10, 10];
        r_party.server.register_creature(droid, None);
        r_party.server.party.creatures.push(droid_id.0);
        r_party.server.party.controlled = Some(droid_id.0);

        assert!(!is_exile_controlled(&r_party));
        assert_eq!(speaker_effective_int(&r_party), 10, "must read Exile INT, never T3-M4");
        assert_eq!(speaker_effective_wis(&r_party), 10, "must read Exile WIS, never T3-M4");
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_WIS15, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_INT16, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_CAN_AUDIT, 0), Some(Some(0)));
        // Direct commit attempts while companion is controlled MUST be no-ops!
        run_custom_dialogue_script(&mut r_party, S_ACT_WIS_VSH, 0);
        run_custom_dialogue_script(&mut r_party, S_ACT_INT_VSH, 0);
        run_custom_dialogue_script(&mut r_party, S_ACT_AUDIT, 0);
        assert_eq!(read_raw_u8(&r_party, GLOBAL_OND_POL_M), 0);
        assert_eq!(read_raw_u8(&r_party, GLOBAL_CYCLE_MASK_A), 0);

        // Clicking Vesh Kal while controlling T3-M4 refuses dialog cleanly & clears gui_state!
        r_party.server.dialogue.gui_state = 1;
        assert!(run_custom_object_script(&mut r_party, S_OBJ_VESH, vesh_id));
        assert_eq!(crate::dialogue::running(&r_party), None);
        assert_eq!(r_party.server.dialogue.gui_state, 0);

        // Even with Exile at INT 16 / WIS 15, non-Exile leader blocks until Exile takes lead!
        if let Some(Thing::Creature(c)) = r_party
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile_id)))
        {
            c.data.stats.abilities[GFF_ABILITY_INT] = 16;
            c.data.stats.abilities[GFF_ABILITY_WIS] = 15;
        }
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_WIS15, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_INT16, 0), Some(Some(0)));
        r_party.server.party.controlled = Some(exile_id);
        assert!(is_exile_controlled(&r_party));
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_WIS15, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_INT16, 0), Some(Some(1)));
    }

    #[test]
    fn escape_safety_live_dialogue_and_cycle_mask_a_bit4_idempotency() {
        let mut r = make_runner("502ond", 16, 15, 0, 0);
        // Pre-seed unrelated PR_CYCLE_MASK_A bits (0x04 Polar | 0x08 Nar Shaddaa) to prove bit-preservation!
        write_raw_u8(&mut r, GLOBAL_CYCLE_MASK_A, 0x0C);
        assert_eq!(ensure_module_hooks(&mut r), 1);
        let sadek_id = find_creature_by_tag(&r, TAG_OND_SADEK).expect("Sadek spawned");
        let pc_id = crate::disturbances::exile_pc(&r).unwrap();

        // 1. Live object script via Runner::run_script -> script.rs -> phase_a -> onderon_politics!
        let mut quiet = crate::script::Quiet;
        r.server.dialogue.gui_state = 1;
        r.server.dialogue.action_conversation = true;
        assert!(r.run_script(S_OBJ_SADEK.as_bytes(), sadek_id, &mut quiet).is_some());
        assert_eq!(crate::dialogue::running(&r), Some(sadek_id));

        // 2. Escape immediately after opening E0 (`reply = -1, end = 0`) -> ZERO flags, ZERO Cycle bit 4, ZERO rep!
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let cur_e0 = crate::dialogue::view(&mut r)
            .and_then(|v| v.entry.map(|e| e.0))
            .unwrap_or(0);
        crate::dialogue::reply_dialog(
            &mut r,
            &mut quiet,
            sadek_id,
            crate::dialogue::PLAYER,
            -1,
            0,
            cur_e0,
            0,
        );
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None, "Escape must close Sadek dialogue cleanly");
        assert_eq!(read_raw_u8(&r, GLOBAL_OND_POL_M), 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0x0C);

        // 3. Re-open, step into WIS 15 Beat 1 (R8 -> E10), then Escape BEFORE Beat 2 commit -> STILL ZERO!
        r.server.dialogue.gui_state = 0;
        assert!(crate::dialogue::start(&mut r, &mut quiet, sadek_id, pc_id, DLG_OND_SADEK, 0));
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let shown = crate::dialogue::view(&mut r).expect("E0 view");
        let wis_link = shown
            .replies
            .iter()
            .find(|rep| rep.2.contains("[Wisdom 15]"))
            .unwrap_or_else(|| panic!("WIS 15 reply missing; view={shown:?}"))
            .0;
        let _ = crate::dialogue::reply(
            &mut r,
            &mut quiet,
            sadek_id,
            crate::dialogue::PLAYER,
            wis_link,
        );
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let beat1 = crate::dialogue::view(&mut r).expect("E10 Beat 1 view");
        let (e10_idx, _, _, _, e10_txt) = beat1.entry.expect("E10 entry shown");
        assert!(e10_txt.contains("Mandalorian basilisks"));
        // Escape before clicking Beat 2 commit!
        crate::dialogue::reply_dialog(
            &mut r,
            &mut quiet,
            sadek_id,
            crate::dialogue::PLAYER,
            -1,
            0,
            e10_idx,
            0,
        );
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None, "Escape on Beat 1 must close cleanly");
        assert_eq!(read_raw_u8(&r, GLOBAL_OND_POL_M), 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0x0C);

        // 4. Complete WIS 15 Beat 2 commit -> sets POL_CYCLE_WIS_DONE & PR_CYCLE_MASK_A |= 0x10!
        r.server.dialogue.gui_state = 0;
        assert!(crate::dialogue::start(&mut r, &mut quiet, sadek_id, pc_id, DLG_OND_SADEK, 0));
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let shown2 = crate::dialogue::view(&mut r).expect("E0 view 2");
        let wis_link2 = shown2
            .replies
            .iter()
            .find(|rep| rep.2.contains("[Wisdom 15]"))
            .expect("WIS 15 visible")
            .0;
        let _ = crate::dialogue::reply(
            &mut r,
            &mut quiet,
            sadek_id,
            crate::dialogue::PLAYER,
            wis_link2,
        );
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let beat1_2 = crate::dialogue::view(&mut r).expect("E10 Beat 1 view 2");
        let press_link = beat1_2
            .replies
            .iter()
            .find(|rep| rep.2.contains("[Press the Cycle]"))
            .expect("Beat 2 commit visible")
            .0;
        let _ = crate::dialogue::reply(
            &mut r,
            &mut quiet,
            sadek_id,
            crate::dialogue::PLAYER,
            press_link,
        );
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);

        let sum = onderon_politics_summary(&r);
        assert!(sum.cycle_wis_done);
        assert!(!sum.cycle_int_done);
        assert!(sum.cycle_mask_bit4_set);
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0x0C | CYCLE_A_BIT_ONDERON_DXUN);
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 2);
        // Factual WIS 15 deduction must stay alignment-neutral (0 Undivided pts -> zero center-pull!).
        assert_eq!(read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_WIS15, 0), Some(Some(0)));
        assert!(r.server.dialogue.start_trace.speaker_misses.is_empty());

        // Re-invoking WIS commit script directly is 100% idempotent (zero double rep!).
        run_custom_dialogue_script(&mut r, S_ACT_WIS_SAD, sadek_id);
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 2);

        // 5. Live 401dxn Vesh Kal Runner::run_script -> INT 16 2-beat Escape + commit test!
        let mut r_dxn = make_runner("401dxn", 16, 10, 0, 0);
        assert_eq!(ensure_module_hooks(&mut r_dxn), 1);
        let vesh_id = find_creature_by_tag(&r_dxn, TAG_DXN_VESH).expect("Vesh Kal spawned");
        r_dxn.server.dialogue.gui_state = 1;
        r_dxn.server.dialogue.action_conversation = true;
        assert!(r_dxn.run_script(S_OBJ_VESH.as_bytes(), vesh_id, &mut quiet).is_some());
        assert_eq!(crate::dialogue::running(&r_dxn), Some(vesh_id));
        let _ = crate::dialogue::advance(&mut r_dxn, &mut quiet, true, 60_000);
        let v_shown = crate::dialogue::view(&mut r_dxn).expect("Vesh E0 view");
        let int_link = v_shown
            .replies
            .iter()
            .find(|rep| rep.2.contains("[Intelligence 16]"))
            .expect("INT 16 visible on Vesh Kal")
            .0;
        let _ = crate::dialogue::reply(
            &mut r_dxn,
            &mut quiet,
            vesh_id,
            crate::dialogue::PLAYER,
            int_link,
        );
        let _ = crate::dialogue::advance(&mut r_dxn, &mut quiet, true, 60_000);
        let v_beat1 = crate::dialogue::view(&mut r_dxn).expect("Vesh E12 Beat 1");
        assert!(v_beat1.entry.as_ref().unwrap().4.contains("ballistic yield"));
        // Commit Beat 2!
        let v_press = v_beat1
            .replies
            .iter()
            .find(|rep| rep.2.contains("[Press the Cycle]"))
            .expect("Vesh Beat 2 commit visible")
            .0;
        let _ = crate::dialogue::reply(
            &mut r_dxn,
            &mut quiet,
            vesh_id,
            crate::dialogue::PLAYER,
            v_press,
        );
        let _ = crate::dialogue::advance(&mut r_dxn, &mut quiet, true, 60_000);
        assert!(onderon_politics_summary(&r_dxn).cycle_int_done);
        assert!(onderon_politics_summary(&r_dxn).cycle_mask_bit4_set);
        assert_eq!(read_raw_u8(&r_dxn, GLOBAL_CYCLE_MASK_A), CYCLE_A_BIT_ONDERON_DXUN);
        assert_eq!(get_rep(&r_dxn, FactionId::Mandalorians), 2);
        assert_eq!(get_rep(&r_dxn, FactionId::GotoShadowNetwork), 2);
        // Factual INT 16 deduction must stay alignment-neutral (0 Undivided pts -> zero center-pull!).
        assert_eq!(read_raw_u8(&r_dxn, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 0);
        assert!(r_dxn.server.dialogue.start_trace.speaker_misses.is_empty());
        // Second call is idempotent!
        run_custom_dialogue_script(&mut r_dxn, S_ACT_INT_VSH, vesh_id);
        assert_eq!(get_rep(&r_dxn, FactionId::Mandalorians), 2);
    }

    #[test]
    fn all_four_arbitration_branches_shift_five_factions_and_prevent_premature_or_double_commit() {
        // 1. Premature arbitration commit before warheads are traced MUST be a no-op!
        let mut r_pre = make_runner("502ond", 10, 10, 0, 0);
        run_custom_dialogue_script(&mut r_pre, S_ACT_RES_LS, 0);
        run_custom_dialogue_script(&mut r_pre, S_ACT_RES_DS, 0);
        assert!(!onderon_politics_summary(&r_pre).resolved);
        assert_eq!(get_rep(&r_pre, FactionId::OnderonRoyalists), 0);
        assert_eq!(get_rep(&r_pre, FactionId::Mandalorians), 0);

        // Link without having briefed the opposite NPC MUST be a no-op!
        run_custom_dialogue_script(&mut r_pre, S_ACT_LNK_SAD, 0);
        assert!(!onderon_politics_summary(&r_pre).warheads_traced);
        // Cross-module flow: brief Vesh Kal on 401dxn -> link at Sadek on 502ond!
        run_custom_dialogue_script(&mut r_pre, S_ACT_VSH_BRF, 0);
        assert_eq!(run_custom_dialogue_script(&mut r_pre, S_CAN_LNK_VSH, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_pre, S_ACT_LNK_SAD, 0);
        assert!(onderon_politics_summary(&r_pre).warheads_traced);

        // Branch A: Light Side (Humanitarian Corridor & Clan Restitution)
        run_custom_dialogue_script(&mut r_pre, S_ACT_RES_LS, 0);
        assert_eq!(onderon_politics_summary(&r_pre).outcome, Some(OUTCOME_LIGHT_CORRIDOR));
        assert_eq!(get_rep(&r_pre, FactionId::OnderonRoyalists), 8);
        assert_eq!(get_rep(&r_pre, FactionId::Mandalorians), 8);
        assert_eq!(get_rep(&r_pre, FactionId::Republic), 6);
        assert_eq!(get_rep(&r_pre, FactionId::OnderonSeparatists), -8);
        assert_eq!(get_rep(&r_pre, FactionId::GotoShadowNetwork), -4);
        // Double-resolution attempt MUST be a no-op!
        run_custom_dialogue_script(&mut r_pre, S_ACT_RES_DS, 0);
        assert_eq!(onderon_politics_summary(&r_pre).outcome, Some(OUTCOME_LIGHT_CORRIDOR));
        assert_eq!(get_rep(&r_pre, FactionId::OnderonRoyalists), 8);

        // Branch B: Separatist Embargo Break (traced via INT 14 audit)
        let mut r_sep = make_runner("401dxn", 14, 10, 0, 0);
        assert_eq!(run_custom_dialogue_script(&mut r_sep, S_CAN_AUDIT, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_sep, S_ACT_AUDIT, 0);
        run_custom_dialogue_script(&mut r_sep, S_ACT_RES_SEP, 0);
        assert_eq!(onderon_politics_summary(&r_sep).outcome, Some(OUTCOME_SEPARATIST_BREAK));
        assert_eq!(get_rep(&r_sep, FactionId::OnderonSeparatists), 10);
        assert_eq!(get_rep(&r_sep, FactionId::GotoShadowNetwork), 5);
        assert_eq!(get_rep(&r_sep, FactionId::OnderonRoyalists), -10);
        assert_eq!(get_rep(&r_sep, FactionId::Mandalorians), -8);
        assert_eq!(get_rep(&r_sep, FactionId::Republic), -6);

        // Branch C: Brutal / Judgmental Dark Side (Sovereign Forfeit & Iron Tribute)
        let mut r_ds = make_runner("502ond", 12, 10, 12, 0);
        run_custom_dialogue_script(&mut r_ds, S_ACT_AUDIT, 0);
        run_custom_dialogue_script(&mut r_ds, S_ACT_RES_DS, 0);
        assert_eq!(onderon_politics_summary(&r_ds).outcome, Some(OUTCOME_DARK_SEIZURE));
        assert_eq!(get_rep(&r_ds, FactionId::GotoShadowNetwork), 10);
        assert_eq!(get_rep(&r_ds, FactionId::Mandalorians), 6);
        assert_eq!(get_rep(&r_ds, FactionId::OnderonRoyalists), -8);
        assert_eq!(get_rep(&r_ds, FactionId::OnderonSeparatists), -8);
        assert_eq!(get_rep(&r_ds, FactionId::Republic), -6);

        // Branch D: Fierce Undivided / Purple (Armed Neutrality & Mutual Deterrence)
        let mut r_und = make_runner("401dxn", 10, 10, 0, 12);
        run_custom_dialogue_script(&mut r_und, S_ACT_AUDIT, 0);
        run_custom_dialogue_script(&mut r_und, S_ACT_RES_UND, 0);
        assert_eq!(onderon_politics_summary(&r_und).outcome, Some(OUTCOME_UNDIVIDED_CHARTER));
        assert_eq!(get_rep(&r_und, FactionId::Mandalorians), 8);
        assert_eq!(get_rep(&r_und, FactionId::OnderonRoyalists), 5);
        assert_eq!(get_rep(&r_und, FactionId::Republic), 5);
        assert_eq!(get_rep(&r_und, FactionId::GotoShadowNetwork), 6);
        assert_eq!(get_rep(&r_und, FactionId::OnderonSeparatists), -4);
        assert!(read_raw_u8(&r_und, crate::phase_a::GLOBAL_UNDIVIDED_PTS) >= 2);
        assert_eq!(run_custom_dialogue_script(&mut r_und, S_DONE_UND, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_und, S_OPEN_MAIN, 0), Some(Some(0)));
    }

    #[test]
    fn live_walkmesh_grounding_and_4m_clearance_on_502ond_and_401dxn() {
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

        let cases: &[(&str, &[u8], u16, u8)] = &[
            ("502ond", TAG_OND_SADEK, APP_OND_SADEK, 0),
            ("401dxn", TAG_DXN_VESH, APP_DXN_VESH, 1),
        ];

        for &(module, tag, expected_app, expected_gender) in cases {
            let server = Server::load_module(&game, module).expect(module);
            let mut r = Runner::new(server, defs.clone());
            set_rep(&mut r, FactionId::Exchange, 0);

            // Verify appearance.2da row exists in live retail 2DA!
            let app_bytes = r
                .server
                .resman
                .read("appearance", tsl_formats::ResType(2017))
                .expect("appearance.2da read")
                .expect("appearance.2da present");
            let app_2da = tsl_formats::twoda::TwoDA::parse(&app_bytes).expect("parse appearance.2da");
            let label = app_2da
                .get(usize::from(expected_app), "label")
                .expect("appearance row exists");
            eprintln!("{module} {} appearance row {expected_app} = {label}", String::from_utf8_lossy(tag));

            // Spawn ALL Phase A/B/C/D + midgame_factions + onderon_politics entities together!
            let _ = crate::phase_a::ensure_module_spawns(&mut r);
            let _ = crate::phase_b::ensure_module_spawns(&mut r);
            let _ = crate::phase_c::ensure_module_spawns(&mut r);
            let _ = crate::phase_d::ensure_module_spawns(&mut r);

            // Second call must be 100% idempotent.
            assert_eq!(ensure_module_hooks(&mut r), 0, "{module} idempotent re-entry");

            let cid = find_creature_by_tag(&r, tag).expect("NPC spawned via phase_a");
            let spawned_cr = &r.creature_of(cid).expect("creature").data;
            assert_eq!(spawned_cr.stats.appearance_type, expected_app);
            assert_eq!(spawned_cr.stats.gender, expected_gender);

            // Verify live GetAbilityScore path with loaded retail rule_tables (zero INT/WIS crossover)!
            let pc_id = r.server.ids.allocate(false);
            let mut pc = tsl_world::Creature::new(pc_id);
            pc.stats.is_pc = 1;
            pc.player_created = 1;
            pc.party_member = 1;
            pc.stats.race = 6;
            pc.stats.abilities = [10, 10, 16, 15, 10, 10];
            r.server.register_creature(pc, None);
            r.server.party.creatures.push(pc_id.0);
            r.server.party.controlled = Some(pc_id.0);
            assert_eq!(speaker_effective_int(&r), 16, "{module} live GetAbilityScore INT");
            assert_eq!(speaker_effective_wis(&r), 15, "{module} live GetAbilityScore WIS");
            let area = r.server.area.as_ref().expect("area");
            let pos = area.get(ObjectId(cid)).unwrap().object().position();
            let pt = [pos[0], pos[1], pos[2] + 0.35];

            // 1. Center & 8-direction 0.45 m pad MUST be walkable on live retail .wok!
            assert!(
                area.walkmesh.position_walkable(pt).unwrap_or(false),
                "{module} {} at {pos:?} must be walkable on live .wok",
                String::from_utf8_lossy(tag)
            );
            for ang in 0..8 {
                let rad = (ang as f32) * std::f32::consts::FRAC_PI_4;
                let probe = [pos[0] + 0.45 * rad.cos(), pos[1] + 0.45 * rad.sin(), pos[2] + 0.35];
                assert!(
                    area.walkmesh.position_walkable(probe).unwrap_or(false),
                    "{module} {} pad probe {probe:?} must be walkable",
                    String::from_utf8_lossy(tag)
                );
            }

            // 2. Exact walkmesh surface height alignment (`|z - wz| < 0.06`).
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

            // 3. Strictly >= 4.0 m horizontal clearance from EVERY other creature, placeable & door
            //    (including retail .git AND midgame_factions Royalist Hal / Separatist Vex / Keldar Ordo!).
            for &oid in &area.list {
                if oid.0 == cid {
                    continue;
                }
                let Some(thing) = area.get(oid) else { continue };
                let (kind_lbl, other_pos, other_tag) = match thing {
                    Thing::Creature(c) => (
                        "creature",
                        c.data.object.position(),
                        String::from_utf8_lossy(&c.data.object.tag).into_owned(),
                    ),
                    Thing::Placeable(p) => (
                        "placeable",
                        p.object.position(),
                        String::from_utf8_lossy(&p.object.tag).into_owned(),
                    ),
                    Thing::Door(d) => (
                        "door",
                        d.object.position(),
                        String::from_utf8_lossy(&d.object.tag).into_owned(),
                    ),
                    Thing::Trigger(t) if t.is_transition != 0 || !t.linked_to_module.is_empty() => {
                        let poly: Vec<[f32; 2]> = t
                            .points
                            .iter()
                            .map(|p| [f32::from_bits(p[0]), f32::from_bits(p[1])])
                            .collect();
                        let trig_tag = String::from_utf8_lossy(&t.object.tag).into_owned();
                        if poly.len() >= 3 {
                            // 2D ray-casting point-in-polygon check
                            let mut inside = false;
                            let mut j = poly.len() - 1;
                            for i in 0..poly.len() {
                                let (xi, yi) = (poly[i][0], poly[i][1]);
                                let (xj, yj) = (poly[j][0], poly[j][1]);
                                if ((yi > pos[1]) != (yj > pos[1]))
                                    && (pos[0] < (xj - xi) * (pos[1] - yi) / (yj - yi) + xi)
                                {
                                    inside = !inside;
                                }
                                j = i;
                            }
                            assert!(
                                !inside,
                                "{module} {} at {pos:?} lies INSIDE transition trigger '{trig_tag}'!",
                                String::from_utf8_lossy(tag)
                            );
                            // Minimum point-to-edge distance >= 4.0 m
                            let mut min_edge_dist = f32::INFINITY;
                            for i in 0..poly.len() {
                                let a = poly[i];
                                let b = poly[(i + 1) % poly.len()];
                                let abx = b[0] - a[0];
                                let aby = b[1] - a[1];
                                let ab_len2 = abx * abx + aby * aby;
                                let t_proj = if ab_len2 > 1e-6 {
                                    (((pos[0] - a[0]) * abx + (pos[1] - a[1]) * aby) / ab_len2)
                                        .clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let cx = a[0] + t_proj * abx;
                                let cy = a[1] + t_proj * aby;
                                let d = ((pos[0] - cx).powi(2) + (pos[1] - cy).powi(2)).sqrt();
                                if d < min_edge_dist {
                                    min_edge_dist = d;
                                }
                            }
                            assert!(
                                min_edge_dist >= 4.0,
                                "{module} {} at {pos:?} is only {min_edge_dist:.2}m from transition trigger '{trig_tag}' (< 4.0m!)",
                                String::from_utf8_lossy(tag)
                            );
                        }
                        continue;
                    }
                    _ => continue,
                };
                let dx = pos[0] - other_pos[0];
                let dy = pos[1] - other_pos[1];
                let dz = (pos[2] - other_pos[2]).abs();
                let dist = (dx * dx + dy * dy).sqrt();
                if dz < 3.0 {
                    assert!(
                        dist >= 4.0,
                        "{module} {} at {pos:?} is only {dist:.2}m from {kind_lbl} '{other_tag}' at {other_pos:?} (< 4.0m!)",
                        String::from_utf8_lossy(tag)
                    );
                }
            }
        }
    }

    #[test]
    fn entry138_hardened_rule12_non_frozen_lint_core_state_and_live_vo_assets() {
        const BANNED_NON_FROZEN_SLOP: &[&str] = &[
            "wound screams",
            "listens to that echo",
            "echo keeps carrying",
            "arm the fracture",
            "listen to the anger",
            "hollow pull",
            "unbroken chain",
            "ask permission",
            "symphony",
            "tapestry",
            "pendulum",
        ];

        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");

        for (name, dlg) in [("pr_ond_sadek", build_sadek_dlg()), ("pr_dxn_vesh", build_vesh_dlg())] {
            for (idx, e) in dlg.entries.iter().enumerate() {
                let text = e
                    .text
                    .as_ref()
                    .and_then(|t| t.strings.first())
                    .map(|(_, b)| std::str::from_utf8(b).expect("ascii"))
                    .unwrap_or("");
                assert!(text.is_ascii(), "{name} E{idx} must be pure ASCII");
                let snd = tsl_dialogue::model::res_text(&e.sound);
                assert!(
                    !snd.is_empty()
                        && override_dir.join(format!("{snd}.wav")).exists()
                        && override_dir.join(format!("{snd}.lip")).exists(),
                    "{name} E{idx} live VO {snd} missing .wav/.lip in pack/override"
                );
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
                    text.len() <= 245,
                    "{name} R{idx} exceeds Rule 13 reply ceiling ({} > 245): {text}",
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

        for stage in [10i64, 20, 30, 40, 50, 60, 70] {
            let (_, body, _, _) = custom_journal_entry(JRL_OND_POL, stage).expect("journal");
            assert!(body.is_ascii());
            let low = body.to_ascii_lowercase();
            for banned in BANNED_NON_FROZEN_SLOP {
                assert!(!low.contains(banned), "journal {stage} hit banned '{banned}'");
            }
        }

        // Entry #107 pure-core verification
        let pending = OnderonEmbargoState::from_mask(POL_SADEK_BRIEFED | POL_WARHEADS_TRACED);
        assert_eq!(pending.outcome, OnderonEmbargoOutcome::Pending);
        assert!(!pending.is_resolved());
        let resolved = OnderonEmbargoState::from_mask(
            POL_RESOLVED | (OUTCOME_UNDIVIDED_CHARTER << POL_OUTCOME_SHIFT),
        );
        assert_eq!(resolved.outcome, OnderonEmbargoOutcome::UndividedCharter);
        assert_eq!(resolved.outcome.raw_code(), Some(OUTCOME_UNDIVIDED_CHARTER));
    }
}
