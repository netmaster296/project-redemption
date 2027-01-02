//! Project Redemption -- Korriban Czerka Salvage vs. Force-Scavenger Archive & Revan's Necessary
//! Shadow Cycles Arc (`korriban_echoes.rs`).
//!
//! Delivers a playable Korriban political & philosophical dispute across `701kor` (Valley of the
//! Dark Lords) and `702kor` (Ruined Sith Academy), wired directly into the locked signed-`i8`
//! 12-faction reputation bridge ([`crate::faction_bridge`]) and the Cycles & Echoes verification
//! ledger (`PR_CYCLE_MASK_A` bit 6 = `0x40`, Revan's Necessary Shadow):
//!
//! 1. **Valley of the Dark Lords (`701kor`) -- Rival Expeditions:**
//!    - **Chief Surveyor Bram Velor** (`pr_kor_czerka`, Czerka Special Acquisitions): hired to
//!      strip Sith Academy datavaults and pre-war hyperlane charts before the Outer Rim collapses.
//!    - **Archivist Nera Solis** (`pr_kor_scav`, Force-Sensitive Scavenger Archive): a quiet
//!      scavenger-scholar trying to preserve Korriban's historical warnings from Czerka profiteers
//!      while hearing an unnatural rhythmic echo rising out of Revan's old vaults.
//! 2. **Ruined Sith Academy (`702kor`) -- Sealed Datavault Arbitration:**
//!    - **Pre-War Academy Archive Terminal** (`pr_kor_vault`): resolves the salvage vs. archive
//!      dispute across 6 morally distinct branches -- Czerka Dark Side or Undivided Realpolitik,
//!      Archive Light Side, Brutal/Judgmental Dark Side contempt for corporate parasites, Fierce
//!      Undivided Conviction, or a `[Computer Use 12 / Intelligence 16]` Shadow Seizure routing
//!      Revan's unredacted Rim telemetry directly to G0-T0's Shadow Network.
//! 3. **Paired Demanding `WIS 16` + `INT 16` Cycles Cross-Examination (`PR_CYCLE_MASK_A |= 0x40`):**
//!    - **`[Wisdom 16]`:** Pierces the Valley's suffocating tomb illusions to feel the cold,
//!      focused intent behind Revan's Korriban crucible -- an echo answering a hungrier choir
//!      beyond Unknown Space.
//!    - **`[Intelligence 16]`:** Traces Great Hyperspace, Exar Kun, Mandalorian Wars, and Revan's
//!      selective preservation of Korriban's Academy infrastructure as a deliberate strategic
//!      inoculation against the True Sith Empire beyond the Rim.
//!
//! Persistence uses ONLY `PR_KOR_ECHO_M` (13 B) and shared `PR_CYCLE_MASK_A` (15 B) inside
//! `Image::extended` (0 vanilla `KIND_NUMBER` slots consumed). All 16 original spoken NPC entries
//! carry bespoke Rule 10 Orpheus-3B WAV + binary `LIP V1.0` bindings (`pr_ke_czk01..08`,
//! `pr_ke_scv01..08`) alongside [`VO_ACTING_NOTES`], while the Archive terminal (`pr_ke_vlt`) and
//! player replies remain silent (`sound: [0; 16]`, `sound_exists: 0`, `no_vo: 1`). Pure 7-bit
//! ASCII; zero retail files modified.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::faction_bridge::{
    self, FactionId, adjust_rep_with_notice, read_raw_u8, write_raw_u8,
};
use crate::script::Runner;

// ====================================================================================================
// Entry #107 Engine-Portable Pure Core (Zero KOTOR II ResRefs or Engine Globals)
// ====================================================================================================

pub mod core {
    /// Resolution outcome for the Korriban Academy Datavault decoded from a generic bitmask.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KorribanVaultDisposition {
        Pending,
        CzerkaAcquisitions,
        ScavengerArchive,
        ShadowSeizure,
    }

    /// Pure-Rust Korriban expedition snapshot decoupled from KOTOR II `GLOBALVARS.res`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KorribanArchiveState {
        pub czerka_briefed: bool,
        pub scavenger_briefed: bool,
        pub disposition: KorribanVaultDisposition,
        pub wis_cycle_done: bool,
        pub int_cycle_done: bool,
        pub debrief_claimed: bool,
    }

    impl KorribanArchiveState {
        pub const fn from_mask(mask: u8) -> Self {
            let disposition = if (mask & super::KOR_BIT_RES_CZERKA) != 0 {
                KorribanVaultDisposition::CzerkaAcquisitions
            } else if (mask & super::KOR_BIT_RES_ARCHIVE) != 0 {
                KorribanVaultDisposition::ScavengerArchive
            } else if (mask & super::KOR_BIT_RES_SHADOW) != 0 {
                KorribanVaultDisposition::ShadowSeizure
            } else {
                KorribanVaultDisposition::Pending
            };
            Self {
                czerka_briefed: (mask & super::KOR_BIT_CZK_BRIEF) != 0,
                scavenger_briefed: (mask & super::KOR_BIT_SCAV_BRIEF) != 0,
                disposition,
                wis_cycle_done: (mask & super::KOR_BIT_WIS_CYCLE) != 0,
                int_cycle_done: (mask & super::KOR_BIT_INT_CYCLE) != 0,
                debrief_claimed: (mask & super::KOR_BIT_DEBRIEF_CLAIMED) != 0,
            }
        }

        pub const fn vault_open(self) -> bool {
            matches!(self.disposition, KorribanVaultDisposition::Pending)
        }
    }
}

pub use core::{KorribanArchiveState, KorribanVaultDisposition};

// ====================================================================================================
// Persistent Globals (Strictly <= 21 ASCII Bytes, Image::extended Only) & ResRefs (<= 16 Lowercase)
// ====================================================================================================

/// Idempotent Korriban Salvage vs. Archive & Cycles state bitmask (`KIND_NUMBER`, `<= 21` bytes):
/// - `bit 0` (`0x01`): Spoken with Czerka Surveyor Bram Velor (`701kor`)
/// - `bit 1` (`0x02`): Spoken with Force-Scavenger Archivist Nera Solis (`701kor`)
/// - `bit 2` (`0x04`): Academy Vault transferred to Czerka Corporation
/// - `bit 3` (`0x08`): Academy Vault preserved for Scavenger Archive / Exile
/// - `bit 4` (`0x10`): Academy Vault spoofed via Shadow Seizure (`Computer Use 12 / INT 16`)
/// - `bit 5` (`0x20`): `WIS 16` Revan's Necessary Shadow echo perceived (`PR_CYCLE_MASK_A |= 0x40`)
/// - `bit 6` (`0x40`): `INT 16` Revan's Inoculation Cycle strategy deduced (`PR_CYCLE_MASK_A |= 0x40`)
/// - `bit 7` (`0x80`): Post-vault debrief closure claimed with Velor or Solis
pub const GLOBAL_KOR_ECHO_M: &str = "PR_KOR_ECHO_M";

/// Shared Cycles & Echoes bitmask A (`80bf724f` contract, `Image::extended`, 0 vanilla slots):
/// - `bit 6` (`0x40`): Korriban -- Revan's Necessary Shadow (`701kor..711kor`)
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
pub const CYCLE_A_KOR_REVAN_SHADOW: u8 = 1 << 6;

pub const KOR_BIT_CZK_BRIEF: u8 = 1 << 0;
pub const KOR_BIT_SCAV_BRIEF: u8 = 1 << 1;
pub const KOR_BIT_RES_CZERKA: u8 = 1 << 2;
pub const KOR_BIT_RES_ARCHIVE: u8 = 1 << 3;
pub const KOR_BIT_RES_SHADOW: u8 = 1 << 4;
pub const KOR_BIT_WIS_CYCLE: u8 = 1 << 5;
pub const KOR_BIT_INT_CYCLE: u8 = 1 << 6;
pub const KOR_BIT_DEBRIEF_CLAIMED: u8 = 1 << 7;
pub const KOR_BIT_RES_MASK: u8 = KOR_BIT_RES_CZERKA | KOR_BIT_RES_ARCHIVE | KOR_BIT_RES_SHADOW;

/// Custom Journal plot tag (`<= 16` lowercase ASCII bytes).
pub const JRL_KOR_ECHOES: &str = "pr_kor_echo";
/// `planetary.2da` row `3` = Korriban.
const PLANET_KORRIBAN: i32 = 3;

// Entity tags & dialogue ResRefs (<= 16 lowercase ASCII bytes)
pub const TAG_KOR_CZERKA: &[u8] = b"pr_kor_czerka";
pub const TAG_KOR_SCAV: &[u8] = b"pr_kor_scav";
pub const TAG_KOR_VAULT: &[u8] = b"pr_kor_vault";

pub const DLG_KOR_CZERKA: &str = "pr_ke_czk";
pub const DLG_KOR_SCAV: &str = "pr_ke_scav";
pub const DLG_KOR_VAULT: &str = "pr_ke_vlt";

// Object OnDialogue / OnUsed scripts (<= 16 lowercase ASCII bytes)
const S_OBJ_KOR_CZK: &str = "pr_ke_o_czk";
const S_OBJ_KOR_SCV: &str = "pr_ke_o_scv";
const S_OBJ_KOR_VLT: &str = "pr_ke_o_vlt";

// Dialogue conditionals (<= 16 lowercase ASCII bytes)
const S_VLT_OPEN: &str = "pr_ke_vopen";
const S_VLT_DONE: &str = "pr_ke_vdone";
const S_VLT_IS_CZK: &str = "pr_ke_vczk";
const S_VLT_IS_ARC: &str = "pr_ke_varc";
const S_VLT_IS_SHD: &str = "pr_ke_vshd";
const S_VLT_SHAD_OK: &str = "pr_ke_vshok";
const S_DEB_OPEN: &str = "pr_ke_debop";
const S_C_KOR_WIS16: &str = "pr_ke_wis16";
const S_C_KOR_INT16: &str = "pr_ke_int16";

// Dialogue Escape-safe commit actions (<= 16 lowercase ASCII bytes)
const S_A_BRF_CZK: &str = "pr_ke_a_bcz";
const S_A_BRF_SCV: &str = "pr_ke_a_bsc";
const S_A_VLT_CZK_DS: &str = "pr_ke_a_vcd";
const S_A_VLT_CZK_PR: &str = "pr_ke_a_vcp";
const S_A_VLT_ARC_LS: &str = "pr_ke_a_val";
const S_A_VLT_ARC_DS: &str = "pr_ke_a_vad";
const S_A_VLT_ARC_PR: &str = "pr_ke_a_vap";
const S_A_VLT_SHAD: &str = "pr_ke_a_vsh";
const S_A_KOR_WIS16: &str = "pr_ke_a_w16";
const S_A_KOR_INT16: &str = "pr_ke_a_i16";
const S_A_DEB_CZK: &str = "pr_ke_a_dcz";
const S_A_DEB_SCV: &str = "pr_ke_a_dsc";

const ALL_KOR_GLOBALS: [&str; 2] = [GLOBAL_KOR_ECHO_M, GLOBAL_CYCLE_MASK_A];

const ALL_KOR_RESREFS: [&str; 31] = [
    JRL_KOR_ECHOES,
    "pr_kor_czerka",
    "pr_kor_scav",
    "pr_kor_vault",
    DLG_KOR_CZERKA,
    DLG_KOR_SCAV,
    DLG_KOR_VAULT,
    S_OBJ_KOR_CZK,
    S_OBJ_KOR_SCV,
    S_OBJ_KOR_VLT,
    S_VLT_OPEN,
    S_VLT_DONE,
    S_VLT_IS_CZK,
    S_VLT_IS_ARC,
    S_VLT_IS_SHD,
    S_VLT_SHAD_OK,
    S_DEB_OPEN,
    S_C_KOR_WIS16,
    S_C_KOR_INT16,
    S_A_BRF_CZK,
    S_A_BRF_SCV,
    S_A_VLT_CZK_DS,
    S_A_VLT_CZK_PR,
    S_A_VLT_ARC_LS,
    S_A_VLT_ARC_DS,
    S_A_VLT_ARC_PR,
    S_A_VLT_SHAD,
    S_A_KOR_WIS16,
    S_A_KOR_INT16,
    S_A_DEB_CZK,
    S_A_DEB_SCV,
];

// ====================================================================================================
// Entry #42 Stakes-Matched Emotional VO Acting Direction Metadata (Lane C Orpheus-3B Voice Factory)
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

/// Complete spoken VO manifest metadata for all custom non-canonical Korriban NPCs
/// (Surveyor Bram Velor & Archivist Nera Solis). Terminal `pr_ke_vlt` is text-only.
pub const VO_ACTING_NOTES: &[VoActingNote] = &[
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E0",
        proposed_vo_resref: "pr_ke_czk01",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Tight, guarded corporate surveyor standing in dead sand; clipped cadence, uneasy glance behind him, trying to sound businesslike while the Valley wears on his nerves.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E1",
        proposed_vo_resref: "pr_ke_czk02",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Pragmatic and defensive; brisk matter-of-fact pitch about Czerka's salvage writ, sharper edge of annoyance when mentioning the scavenger scholar.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E2",
        proposed_vo_resref: "pr_ke_czk03",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Relieved and transactional; dry corporate satisfaction, grounded everyday register with zero melodrama.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E3",
        proposed_vo_resref: "pr_ke_czk04",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Bitter, stung anger; sharp exhalation and clipped resentment realizing the Academy haul is gone and Czerka's board will cut him loose.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E4",
        proposed_vo_resref: "pr_ke_czk05",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Suspicious, squinting cynicism; recognizes his telemetry looks oddly sanitized, restrained caution rather than yelling.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E5",
        proposed_vo_resref: "pr_ke_czk06",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Voice drops half an octave in genuine chill; corporate bravado cracks as he admits the Valley's silence feels watchful and hungry.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E6",
        proposed_vo_resref: "pr_ke_czk07",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Sober, shaken calculation; slow measured realization that Revan left the Academy standing as a forge rather than a tomb.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_CZERKA,
        node_id: "E7",
        proposed_vo_resref: "pr_ke_czk08",
        speaker_name: "Surveyor Bram Velor",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Crisp closing acknowledgment; packing gear and ready to leave Korriban, grounded and unsentimental.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E0",
        proposed_vo_resref: "pr_ke_scv01",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Hushed, alert female scholar-scavenger; taut breath as she studies the Exile, sensing a strange stillness where the Force should roar.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E1",
        proposed_vo_resref: "pr_ke_scv02",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Urgent, impassioned pleading restrained to a low fierce whisper; desperate to stop Czerka from auctioning Revan's Rim warnings as corporate trinkets.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E2",
        proposed_vo_resref: "pr_ke_scv03",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Quiet, aching grief and stern resolve; voice steady with disappointed conviction after learning the vault went to Czerka.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E3",
        proposed_vo_resref: "pr_ke_scv04",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Deep, grateful exhale mixed with sober awe; steady warmth without melodrama as the archival abstracts arrive clean.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E4",
        proposed_vo_resref: "pr_ke_scv05",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Wary respect and half-smile; she sees through the double-hand shadow spoof and accepts that keeping the weaponized files off the market still matters.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E5",
        proposed_vo_resref: "pr_ke_scv06",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Breathless, awestruck dread; voice trembling with sharp clarity as the Exile names the distant choir of echoes beyond the Outer Rim.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E6",
        proposed_vo_resref: "pr_ke_scv07",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Rapt, fiercely focused intellectual shock; pieces locking together aloud as she realizes Revan spared Korriban as a brutal inoculation against Unknown Space.",
    },
    VoActingNote {
        module: "701kor",
        dlg_resref: DLG_KOR_SCAV,
        node_id: "E7",
        proposed_vo_resref: "pr_ke_scv08",
        speaker_name: "Archivist Nera Solis",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Composed, quiet parting; grounded scholar's composure as she packs her cipher slates.",
    },
];

// Compile-time invariants: globals <= 21 ASCII bytes; ResRefs/scripts/VO names <= 16 lowercase ASCII.
const _: () = {
    let mut i = 0;
    while i < ALL_KOR_GLOBALS.len() {
        let b = ALL_KOR_GLOBALS[i].as_bytes();
        assert!(b.len() <= 21);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < ALL_KOR_RESREFS.len() {
        let b = ALL_KOR_RESREFS[k].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        k += 1;
    }
    let mut v = 0;
    while v < VO_ACTING_NOTES.len() {
        let b = VO_ACTING_NOTES[v].proposed_vo_resref.as_bytes();
        assert!(!b.is_empty() && b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        v += 1;
    }
};

// ====================================================================================================
// Walkmesh-Verified Spawn Coordinates (`701kor` Valley & `702kor` Ruined Sith Academy)
// ====================================================================================================

/// `701kor` Valley of the Dark Lords (`701korc` east ridge, clear of tukatas & `pr_rift_kor`):
/// Chief Surveyor Bram Velor (Czerka Special Acquisitions).
pub const POS_701_CZERKA: [f32; 3] = [62.67, 32.97, 12.232];
pub const YAW_701_CZERKA: f32 = 2.40;

/// `701kor` Valley of the Dark Lords (`701korc` Valley center, 16 m from Velor & clear of `pr_rift_kor`):
/// Force-Sensitive Archivist Nera Solis.
pub const POS_701_SCAV: [f32; 3] = [50.65, 43.49, 12.037];
pub const YAW_701_SCAV: f32 = -0.78;

/// `702kor` Ruined Sith Academy (`702kor2b` Academy Library wing, 12.4 m clear of all retail entities,
/// Sion, Vash, and entry tukatas): Pre-War Academy Archive Terminal.
pub const POS_702_VAULT: [f32; 3] = [110.11, 116.58, 3.150];
pub const YAW_702_VAULT: f32 = 1.57;

// Verified retail `appearance.2da` & `placeables.2da` rows
const APP_CZERKA_SURVEYOR: u16 = 472;
const APP_SCAV_ARCHIVIST: u16 = 270;
const PLC_APP_COMP_DARK: u32 = 347; // PLC_CompPnl_b

const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

const SKILL_COMPUTER_USE: u8 = 0;
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
const ITEM_PROP_ABILITY_BONUS: u16 = 0;
const NW_ABILITY_INT_SUBTYPE: u16 = 3;
const NW_ABILITY_WIS_SUBTYPE: u16 = 4;

// ====================================================================================================
// State, Ability, Credit, XP & Journal Helpers
// ====================================================================================================

pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    for key in ALL_KOR_GLOBALS {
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

fn kor_mask(runner: &Runner) -> u8 {
    read_raw_u8(runner, GLOBAL_KOR_ECHO_M)
}

fn set_kor_bit(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = kor_mask(runner);
    if (cur & bit) != 0 {
        return false;
    }
    write_raw_u8(runner, GLOBAL_KOR_ECHO_M, cur | bit);
    true
}

fn set_revan_shadow_cycle_bit(runner: &mut Runner) {
    ensure_globals(runner);
    let cur = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    if (cur & CYCLE_A_KOR_REVAN_SHADOW) == 0 {
        write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cur | CYCLE_A_KOR_REVAN_SHADOW);
    }
}

/// Returns the Exile PC's ObjectId strictly when the Exile is BOTH present and the currently
/// controlled party leader (prevents companions such as Kreia, T3-M4, or HK-47 from passing the
/// Exile's personal Cycles checks or triggering Exile-addressed Korriban dialogues).
fn controlled_exile(runner: &Runner) -> Option<u32> {
    let exile = crate::disturbances::exile_pc(runner)?;
    let controlled = runner.server.party.controlled_creature();
    (controlled == exile && runner.creature_of(exile).is_some()).then_some(exile)
}

fn exile_effective_ability(runner: &Runner, gff_idx: usize, nw_subtype: u16) -> i32 {
    const EFFECT_ABILITY_INCREASE: u16 = 36;
    const EFFECT_ABILITY_DECREASE: u16 = 37;
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return 0;
    };
    let Some(c) = runner.creature_of(exile) else {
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
            exile,
            "GetAbilityScore",
            &[Value::Object(exile), Value::Int(nw_ability), Value::Int(0)],
        )
        && let Some(Value::Int(score)) = vals.first()
    {
        return score + unhydrated_item_delta;
    }
    i32::from(c.data.stats.abilities[gff_idx]) + effect_delta + unhydrated_item_delta
}

pub fn exile_effective_intelligence(runner: &Runner) -> i32 {
    exile_effective_ability(runner, GFF_ABILITY_INT, NW_ABILITY_INT_SUBTYPE)
}

pub fn exile_effective_wisdom(runner: &Runner) -> i32 {
    exile_effective_ability(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS_SUBTYPE)
}

pub fn exile_effective_skill(runner: &mut Runner, skill: u8) -> i32 {
    use tsl_world::rules::Rules as _;
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return 0;
    };
    let has_skills_2da = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(skill) < t.skills.len());
    let rank = if has_skills_2da {
        crate::bench::skill_rank(runner, exile, skill)
    } else {
        crate::bench::rank(runner, exile, skill)
    };
    i32::from(rank)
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

/// Resolves custom Korriban Journal entries (`gui_journal.rs` via `phase_a::custom_journal_entry`).
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if !plot_id.eq_ignore_ascii_case(JRL_KOR_ECHOES) {
        return None;
    }
    let (body, done) = match state {
        10 => (
            "In Korriban's Valley of the Dark Lords, Czerka Surveyor Bram Velor and Force-sensitive \
             Archivist Nera Solis are contesting a sealed pre-war datavault inside the ruined Sith \
             Academy. Locate the Academy Archive Terminal and decide who inherits Revan's remaining \
             Korriban records.",
            false,
        ),
        20 => (
            "You resolved control of the ruined Sith Academy datavault. Return to Surveyor Bram \
             Velor or Archivist Nera Solis in the Valley of the Dark Lords if you wish to close \
             the expedition ledger.",
            false,
        ),
        30.. => (
            "The Korriban Academy salvage dispute is closed, and the deeper reason Revan preserved \
             these ruins -- an inoculation against a darker presence beyond the Outer Rim -- now \
             forms part of your reckoning.",
            true,
        ),
        _ => return None,
    };
    Some(("Korriban Crucible Archive", body, done, PLANET_KORRIBAN))
}

// ====================================================================================================
// Pure-ASCII Dialogue Builders (Rule 10 Bespoke Spoken VO on NPC Entries; Silent Console/Replies)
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
// 1. Chief Surveyor Bram Velor (`701kor`, Czerka Special Acquisitions)
// ====================================================================================================

pub fn build_kor_czerka_dlg() -> Dlg {
    let entries = vec![
        // E0: Active Valley opening (vault unresolved)
        voiced_entry(
            "Easy with your hands, spacer. Bram Velor, Czerka Special Acquisitions. Nobody lands in \
             this red dust for the view -- you are either hunting dead Jedi or looking for what the \
             Sith left behind when they tore each other apart. If you are stepping inside that \
             ruined Academy, Czerka pays hard credits for the sealed datavault.",
            "pr_ke_czk01",
            "",
            vec![
                rlink(0),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E1: Briefing details (committed via R0 reply -- Escape-safe!)
        voiced_entry(
            "Simple contract. Inside the ruined Sith Academy sits a pre-war Republic and Sith \
             archive terminal that survived the civil war. My crew lost two droids trying to cross \
             the courtyard, and some half-mad scavenger named Nera Solis keeps sabotaging our \
             beacons because she thinks old war charts belong in a museum. Upload Czerka's salvage \
             key to that terminal, and Coruscant wires a finder's fee straight to your account.",
            "pr_ke_czk02",
            "",
            vec![link(2, S_C_KOR_WIS16), link(3, S_C_KOR_INT16), rlink(4)],
        ),
        // E2: Post-resolution -- Czerka received the vault
        voiced_entry(
            "Clean uplink. My pad just pulled three centuries of Sith hyperlane schematics and \
             academy supply logs before the sandstorms could fry the relay. Take your hazard bonus, \
             spacer -- Korriban finally paid someone back without eating them alive.",
            "pr_ke_czk03",
            "",
            vec![
                link(1, S_DEB_OPEN),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E3: Post-resolution -- Archive / Exile locked Czerka out
        voiced_entry(
            "Our salvage beacon burned out the second you touched that terminal. You sided with a \
             ghost-chasing scavenger -- or torched the whole vault out of sheer spite. Take your \
             principles and choke on the sand.",
            "pr_ke_czk04",
            "",
            vec![
                link(1, S_DEB_OPEN),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E4: Post-resolution -- Shadow Seizure spoofed both sides
        voiced_entry(
            "We got a clean block of outer-rim metallurgy charts, yet every tactical appendix after \
             Revan's departure reads like blank static. You scrubbed the sharp edges before handing \
             us the bone, did you not?",
            "pr_ke_czk05",
            "",
            vec![
                link(1, S_DEB_OPEN),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E5: WIS 16 Revan's Necessary Shadow concession
        voiced_entry(
            "Do not say that aloud near the tombs. Half my survey crew quit on the landing pad \
             swearing the silence here was watching them back. If Revan kept this valley standing \
             as a warning bell for something past the Rim, Czerka's board has no idea what they are \
             bidding on.",
            "pr_ke_czk06",
            "",
            vec![rlink(5), rlink(4)],
        ),
        // E6: INT 16 Revan's Inoculation Cycle concession
        voiced_entry(
            "You read the structural records better than our analysts on Coruscant. Revan smashed \
             Malak's weakest disciples yet left the supply yards, tactical vaults, and training \
             doctrine untouched -- like an officer hardening a fortress before a larger siege \
             arrives. That changes what those files are worth.",
            "pr_ke_czk07",
            "",
            vec![rlink(5), rlink(4)],
        ),
        // E7: Debrief closure confirmation
        voiced_entry(
            "The Valley ledger is logged and my shuttle is already warming thrusters. Good luck \
             walking out of Korriban with your head intact.",
            "pr_ke_czk08",
            "",
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        node(
            "Tell me exactly what Czerka wants pulled from the Sith Academy vault.",
            S_A_BRF_CZK,
            vec![rlink(1)],
        ),
        node(
            "Close the expedition ledger, Velor. Whatever leaves Korriban now is on your head.",
            S_A_DEB_CZK,
            vec![rlink(7)],
        ),
        node(
            "[Wisdom 16] Drop the routine-dig act, Velor -- your guards are watching the ridge, not the tombs. Revan left this Academy intact because a far older threat is massing beyond Unknown Space.",
            S_A_KOR_WIS16,
            vec![rlink(5)],
        ),
        node(
            "[Intelligence 16] Check the bombardment maps: Revan wiped out rival Sith cults yet left Korriban's landing pads, supply vaults, and Academy intact. He kept this staging ground standing to harden the galaxy against an empire past the Rim.",
            S_A_KOR_INT16,
            vec![rlink(6)],
        ),
        node("[Leave the surveyor]", "", Vec::new()),
        node(
            "Back to your salvage contract.",
            "",
            vec![
                link(2, S_VLT_IS_CZK),
                link(3, S_VLT_IS_ARC),
                link(4, S_VLT_IS_SHD),
                rlink(0),
            ],
        ),
    ];
    wrap_dlg(
        0,
        vec![
            link(2, S_VLT_IS_CZK),
            link(3, S_VLT_IS_ARC),
            link(4, S_VLT_IS_SHD),
            rlink(0),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 2. Archivist Nera Solis (`701kor`, Force-Sensitive Scavenger Archive)
// ====================================================================================================

pub fn build_kor_scav_dlg() -> Dlg {
    let entries = vec![
        // E0: Active Valley opening (vault unresolved)
        voiced_entry(
            "Hold still -- you do not sound like the rest of the galaxy through the Force. I am \
             Nera Solis. Do not mistake me for a Sith acolyte; I scavenge dead archives before \
             Czerka turns history into scrap auctions. Inside the ruined Academy lies a sealed \
             ledger Revan left behind, and Czerka's surveyor down the slope is itching to strip it.",
            "pr_ke_scv01",
            "",
            vec![
                rlink(0),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E1: Briefing details (committed via R0 reply -- Escape-safe!)
        voiced_entry(
            "Most scavengers only look for lightsabers and Sith amulets. I listened to the stone \
             instead. The ruined Academy's main datavault still holds Revan's frontier astrogation \
             warnings and records of why Korriban never truly died after Exar Kun or the Jedi Civil \
             War. If Czerka sells those keys to blind buyers, the Republic loses the only map to \
             what is waking past the Rim. Seal the Sith rites and send the historical records to \
             my archive relay.",
            "pr_ke_scv02",
            "",
            vec![link(2, S_C_KOR_WIS16), link(3, S_C_KOR_INT16), rlink(4)],
        ),
        // E2: Post-resolution -- Czerka got the vault
        voiced_entry(
            "Czerka's uplink cleared the valley ridge ten minutes ago. Every generation sells the \
             warning signs to buy one quiet year -- and then acts surprised when the sky turns \
             black again.",
            "pr_ke_scv03",
            "",
            vec![
                link(1, S_DEB_OPEN),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E3: Post-resolution -- Archive / Exile preserved the records
        voiced_entry(
            "The historical warnings arrived intact, and the dangerous Sith rites stayed buried \
             behind dead locks. Whatever drove you inside that Academy -- mercy, duty, or sheer \
             contempt for Czerka -- you kept the memory alive.",
            "pr_ke_scv04",
            "",
            vec![
                link(1, S_DEB_OPEN),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E4: Post-resolution -- Shadow Seizure spoofed both sides
        voiced_entry(
            "My relay received the historical abstracts, Czerka got harmless metallurgy tables, \
             and the unredacted tactical vectors vanished into a ghost channel I cannot trace. A \
             careful hand -- at least the Republic will read the warning before the dark finds us.",
            "pr_ke_scv05",
            "",
            vec![
                link(1, S_DEB_OPEN),
                link(2, S_C_KOR_WIS16),
                link(3, S_C_KOR_INT16),
                rlink(4),
            ],
        ),
        // E5: WIS 16 Revan's Necessary Shadow concession
        voiced_entry(
            "I heard that rhythm in the tombs for weeks and could not name it. You felt it in a \
             single heartbeat -- Korriban is not a graveyard, it is an answering resonance. Revan \
             left this wound awake because a far older chorus of echoes is gathering beyond Unknown \
             Space.",
            "pr_ke_scv06",
            "",
            vec![rlink(5), rlink(4)],
        ),
        // E6: INT 16 Revan's Inoculation Cycle concession
        voiced_entry(
            "Great Hyperspace, Exar Kun, the Mandalorian Wars, and then Revan sparing Korriban's \
             supply spine while purging the weakest cults -- he was not trying to destroy the \
             Republic. He was trying to inoculate it against a repeating Cycle driven from beyond \
             the Rim.",
            "pr_ke_scv07",
            "",
            vec![rlink(5), rlink(4)],
        ),
        // E7: Debrief closure confirmation
        voiced_entry(
            "My cipher copies are already bound for secure Republic historians off-world. Walk \
             carefully beyond this valley, Exile -- the echoes follow you louder than any of us.",
            "pr_ke_scv08",
            "",
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        node(
            "Explain what is sealed inside the Sith Academy vault -- and why Czerka cannot have it.",
            S_A_BRF_SCV,
            vec![rlink(1)],
        ),
        node(
            "Keep those warnings moving off-world, Nera. Korriban is finished here.",
            S_A_DEB_SCV,
            vec![rlink(7)],
        ),
        node(
            "[Wisdom 16] Look past the looted tombs, Nera -- you already know why this valley feels wrong. Revan spared Korriban as a warning post because an older enemy is gathering strength beyond Unknown Space.",
            S_A_KOR_WIS16,
            vec![rlink(5)],
        ),
        node(
            "[Intelligence 16] Cross-check the Great Hyperspace War, Exar Kun's campaigns, and Revan's intact Academy vaults. Revan preserved Korriban's logistics spine to force the Republic to harden before an external empire struck.",
            S_A_KOR_INT16,
            vec![rlink(6)],
        ),
        node("[Step back into the valley dust]", "", Vec::new()),
        node(
            "Let us return to the Academy archive.",
            "",
            vec![
                link(2, S_VLT_IS_CZK),
                link(3, S_VLT_IS_ARC),
                link(4, S_VLT_IS_SHD),
                rlink(0),
            ],
        ),
    ];
    wrap_dlg(
        0,
        vec![
            link(2, S_VLT_IS_CZK),
            link(3, S_VLT_IS_ARC),
            link(4, S_VLT_IS_SHD),
            rlink(0),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 3. Pre-War Academy Archive Terminal (`702kor`, Text-Only Computer Console)
// ====================================================================================================

pub fn build_kor_vault_dlg() -> Dlg {
    let entries = vec![
        // E0: Already resolved
        node(
            "[KORRIBAN ACADEMY ARCHIVE TERMINAL -- SEALED]\n\
             The pre-war datavault disposition has already been committed. Only cold diagnostic \
             headers remain on the slate.",
            "",
            vec![link(6, S_C_KOR_WIS16), link(7, S_C_KOR_INT16), rlink(8)],
        ),
        // E1: Active console inspection
        node(
            "[KORRIBAN ACADEMY ARCHIVE TERMINAL -- REVAN CRUCIBLE LEDGER]\n\
             Encrypted Sith Academy logistics logs sit beside two active surface uplinks: a Czerka \
             Special Acquisitions salvage beacon and a Scavenger Archive transmission cipher. \
             Deep telemetry reveals anomalous pre-war astrogation bearings extending far beyond the \
             Outer Rim. Select permanent vault disposition.",
            "",
            vec![
                rlink(0),
                rlink(1),
                rlink(2),
                rlink(3),
                rlink(4),
                link(5, S_VLT_SHAD_OK),
                link(6, S_C_KOR_WIS16),
                link(7, S_C_KOR_INT16),
                rlink(8),
            ],
        ),
        // E2: Vault resolution confirmation
        node(
            "[VAULT DISPOSITION COMMITTED]\n\
             Cryptographic seal burned into the Academy core. Surface relays in the Valley of the \
             Dark Lords have registered the transfer.",
            "",
            vec![link(6, S_C_KOR_WIS16), link(7, S_C_KOR_INT16), rlink(8)],
        ),
        // E3: WIS 16 concrete Academy log audit (Entry #138, <= 280c Rule 9)
        node(
            "[ACADEMY AUDIT -- REVAN'S DEMOLITION EXCLUSIONS]\n\
             Revan's 3958 BBY purge razed rival cult shrines across the Valley while sparing \
             the landing pad, supply cisterns, and deep-Rim astrogation relay. He left Korriban \
             operational as a forward redoubt.",
            "",
            vec![
                link(0, S_VLT_OPEN),
                link(1, S_VLT_OPEN),
                link(2, S_VLT_OPEN),
                link(3, S_VLT_OPEN),
                link(4, S_VLT_OPEN),
                link(5, S_VLT_SHAD_OK),
                link(7, S_C_KOR_INT16),
                rlink(8),
            ],
        ),
        // E4: INT 16 concrete logistics correlation (Entry #138, <= 280c Rule 9)
        node(
            "[LOGISTICS AUDIT -- REVAN'S INOCULATION STRATEGY]\n\
             Overlaying 3996 BBY Exar Kun manifests, 3960 BBY Mandalorian routes, and Revan's \
             supply ledgers isolates one pattern: each war drained Republic garrisons along the \
             same Rim vector before an exterior threat moved.",
            "",
            vec![
                link(0, S_VLT_OPEN),
                link(1, S_VLT_OPEN),
                link(2, S_VLT_OPEN),
                link(3, S_VLT_OPEN),
                link(4, S_VLT_OPEN),
                link(5, S_VLT_SHAD_OK),
                link(6, S_C_KOR_WIS16),
                rlink(8),
            ],
        ),
    ];
    let replies = vec![
        node(
            "[Czerka -- Dark Side] Upload full Sith tactical texts and tomb coordinates to Czerka's black-budget buyers and claim the corporate bounty.",
            S_A_VLT_CZK_DS,
            vec![rlink(2)],
        ),
        node(
            "[Czerka -- Undivided Realpolitik] Transmit only the pre-war hyperlane and metallurgy charts under a hard silence bond, locking the Sith rituals out of corporate hands.",
            S_A_VLT_CZK_PR,
            vec![rlink(2)],
        ),
        node(
            "[Archive -- Light Side] Seal the dark Sith rites permanently and transmit Revan's Outer Rim warnings cleanly to Nera Solis and Republic historians.",
            S_A_VLT_ARC_LS,
            vec![rlink(2)],
        ),
        node(
            "[Archive -- Brutal Dark Side] Overload Czerka's salvage beacon into molten slag -- corporate parasites do not deserve Korriban's ash -- and seize the tactical records for yourself.",
            S_A_VLT_ARC_DS,
            vec![rlink(2)],
        ),
        node(
            "[Archive -- Undivided Conviction] Lock the Sith cults' rituals behind a triple cipher while routing Revan's Rim-warning telemetry to both Nera's Archive and your own shadow ledger.",
            S_A_VLT_ARC_PR,
            vec![rlink(2)],
        ),
        node(
            "[Computer Use 12 / Intelligence 16 -- Shadow Seizure] Spoof both surface relays: feed Czerka dummy metallurgy tables, send Nera the historical abstracts, and extract Revan's Rim vectors into your Shadow Network.",
            S_A_VLT_SHAD,
            vec![rlink(2)],
        ),
        node(
            "[Wisdom 16] Pull Revan's 3958 BBY demolition exclusions beside the intact Rim astrogation relay -- trace why he left this Academy standing instead of glassing it.",
            S_A_KOR_WIS16,
            vec![rlink(3)],
        ),
        node(
            "[Intelligence 16] Correlate the Academy's preserved supply ledgers against Exar Kun and Mandalorian staging routes to verify Revan's Rim defense strategy.",
            S_A_KOR_INT16,
            vec![rlink(4)],
        ),
        node("[Disconnect from the Academy terminal]", "", Vec::new()),
    ];
    wrap_dlg(1, vec![link(0, S_VLT_DONE), link(1, S_VLT_OPEN)], entries, replies)
}

// ====================================================================================================
// Custom Object & Dialogue Script Dispatchers (100% Escape-Safe, Idempotent)
// ====================================================================================================

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_KOR_CZERKA, build_kor_czerka_dlg());
    d.register_custom_dlg(DLG_KOR_SCAV, build_kor_scav_dlg());
    d.register_custom_dlg(DLG_KOR_VAULT, build_kor_vault_dlg());
}

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_KOR_CZK => DLG_KOR_CZERKA,
        S_OBJ_KOR_SCV => DLG_KOR_SCAV,
        S_OBJ_KOR_VLT => DLG_KOR_VAULT,
        _ => return false,
    };
    register_dialogues(runner);
    let Some(speaker) = controlled_exile(runner) else {
        if runner.server.dialogue.dialogs.is_empty() {
            runner.server.dialogue.gui_state = 0;
            runner.server.dialogue.action_conversation = false;
        }
        return true;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, dlg, speaker) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, speaker, dlg, 0);
    }
    true
}

fn can_resolve_vault(runner: &Runner) -> bool {
    KorribanArchiveState::from_mask(kor_mask(runner)).vault_open()
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // --- Conditionals ---
        S_VLT_OPEN => Some(Some(i32::from(can_resolve_vault(runner)))),
        S_VLT_DONE => Some(Some(i32::from(!can_resolve_vault(runner)))),
        S_VLT_IS_CZK => Some(Some(i32::from(
            KorribanArchiveState::from_mask(kor_mask(runner)).disposition
                == KorribanVaultDisposition::CzerkaAcquisitions,
        ))),
        S_VLT_IS_ARC => Some(Some(i32::from(
            KorribanArchiveState::from_mask(kor_mask(runner)).disposition
                == KorribanVaultDisposition::ScavengerArchive,
        ))),
        S_VLT_IS_SHD => Some(Some(i32::from(
            KorribanArchiveState::from_mask(kor_mask(runner)).disposition
                == KorribanVaultDisposition::ShadowSeizure,
        ))),
        S_VLT_SHAD_OK => Some(Some(i32::from(
            controlled_exile(runner).is_some()
                && can_resolve_vault(runner)
                && (exile_effective_skill(runner, SKILL_COMPUTER_USE) >= 12
                    || exile_effective_intelligence(runner) >= 16),
        ))),
        S_DEB_OPEN => {
            let st = KorribanArchiveState::from_mask(kor_mask(runner));
            Some(Some(i32::from(!st.vault_open() && !st.debrief_claimed)))
        }
        S_C_KOR_WIS16 => Some(Some(i32::from(
            controlled_exile(runner).is_some()
                && !KorribanArchiveState::from_mask(kor_mask(runner)).wis_cycle_done
                && exile_effective_wisdom(runner) >= 16,
        ))),
        S_C_KOR_INT16 => Some(Some(i32::from(
            controlled_exile(runner).is_some()
                && !KorribanArchiveState::from_mask(kor_mask(runner)).int_cycle_done
                && exile_effective_intelligence(runner) >= 16,
        ))),

        // --- Escape-Safe Commit Actions ---
        S_A_BRF_CZK => {
            if set_kor_bit(runner, KOR_BIT_CZK_BRIEF) && can_resolve_vault(runner) {
                set_journal_state(runner, JRL_KOR_ECHOES, 10, false);
            }
            Some(None)
        }
        S_A_BRF_SCV => {
            if set_kor_bit(runner, KOR_BIT_SCAV_BRIEF) && can_resolve_vault(runner) {
                set_journal_state(runner, JRL_KOR_ECHOES, 10, false);
            }
            Some(None)
        }
        S_A_VLT_CZK_DS => {
            if can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_RES_CZERKA) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    10,
                    "Sold Korriban Academy Vault to Czerka",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    -8,
                    "Withheld Korriban Rim Warnings From Republic",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Brokered Korriban Black-Budget Salvage",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_credits(runner, owner, 650);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_KOR_ECHOES, 20, false);
            }
            Some(None)
        }
        S_A_VLT_CZK_PR => {
            if can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_RES_CZERKA) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    8,
                    "Licensed Korriban Hyperlane Charts to Czerka",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    4,
                    "Bound Korriban Salvage Under Silence Rider",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_credits(runner, owner, 350);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_KOR_ECHOES, 20, false);
            }
            Some(None)
        }
        S_A_VLT_ARC_LS => {
            if can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_RES_ARCHIVE) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Transmitted Revan's Korriban Rim Warnings",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -8,
                    "Blocked Czerka Salvage Claim on Korriban",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    4,
                    "Archived Korriban Outer Rim Bearings",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 5);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_KOR_ECHOES, 20, false);
            }
            Some(None)
        }
        S_A_VLT_ARC_DS => {
            if can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_RES_ARCHIVE) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -10,
                    "Torched Czerka Salvage Beacon in Sith Academy",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Seized Korriban Crucible Tactical Ledgers",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 6);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_KOR_ECHOES, 20, false);
            }
            Some(None)
        }
        S_A_VLT_ARC_PR => {
            if can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_RES_ARCHIVE) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    8,
                    "Shared Ciphered Korriban Rim Warnings",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -6,
                    "Denied Czerka Monopoly Over Academy Vault",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    8,
                    "Mirrored Korriban Vault Telemetry to Shadow Grid",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_KOR_ECHOES, 20, false);
            }
            Some(None)
        }
        S_A_VLT_SHAD => {
            let qualified = controlled_exile(runner).is_some()
                && (exile_effective_skill(runner, SKILL_COMPUTER_USE) >= 12
                    || exile_effective_intelligence(runner) >= 16);
            if qualified && can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_RES_SHADOW) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    6,
                    "Fed Scrubbed Metallurgy Decoys to Czerka",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Routed Korriban Warning Abstracts to Republic",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    10,
                    "Captured Unredacted Revan Rim Vectors",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_KOR_ECHOES, 20, false);
            }
            Some(None)
        }
        S_A_KOR_WIS16 => {
            if controlled_exile(runner).is_some()
                && exile_effective_wisdom(runner) >= 16
                && set_kor_bit(runner, KOR_BIT_WIS_CYCLE)
            {
                set_revan_shadow_cycle_bit(runner);
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    4,
                    "Verified Revan's Outer Rim Staging Logs on Korriban",
                );
                award_xp(runner, owner, 400);
            }
            Some(None)
        }
        S_A_KOR_INT16 => {
            if controlled_exile(runner).is_some()
                && exile_effective_intelligence(runner) >= 16
                && set_kor_bit(runner, KOR_BIT_INT_CYCLE)
            {
                set_revan_shadow_cycle_bit(runner);
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    4,
                    "Deduced Revan's Inoculation Strategy on Korriban",
                );
                award_xp(runner, owner, 400);
            }
            Some(None)
        }
        S_A_DEB_CZK => {
            if !can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_DEBRIEF_CLAIMED) {
                if (kor_mask(runner) & KOR_BIT_RES_CZERKA) != 0 {
                    award_credits(runner, owner, 250);
                }
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_KOR_ECHOES, 30, true);
            }
            Some(None)
        }
        S_A_DEB_SCV => {
            if !can_resolve_vault(runner) && set_kor_bit(runner, KOR_BIT_DEBRIEF_CLAIMED) {
                if (kor_mask(runner) & (KOR_BIT_RES_ARCHIVE | KOR_BIT_RES_SHADOW)) != 0 {
                    adjust_rep_with_notice(
                        runner,
                        FactionId::Republic,
                        4,
                        "Logged Korriban Crucible Archive Off-World",
                    );
                }
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_KOR_ECHOES, 30, true);
            }
            Some(None)
        }
        _ => None,
    }
}

// ====================================================================================================
// Entity Spawners & Idempotent Module Hook (`701kor`, `702kor`)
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

/// Ensures Korriban Valley (`701kor`) and Ruined Sith Academy (`702kor`) expedition NPCs and
/// datavault terminal are spawned idempotently. Returns count of newly spawned entities.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let module = active_module_lower(runner);
    if !matches!(module.as_str(), "701kor" | "702kor") {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0usize;
    match module.as_str() {
        "701kor" => {
            if spawn_neutral_npc(
                runner,
                TAG_KOR_CZERKA,
                "Surveyor Bram Velor (Czerka)",
                APP_CZERKA_SURVEYOR,
                0,
                POS_701_CZERKA,
                YAW_701_CZERKA,
                DLG_KOR_CZERKA,
                S_OBJ_KOR_CZK,
            ) {
                added += 1;
            }
            if spawn_neutral_npc(
                runner,
                TAG_KOR_SCAV,
                "Archivist Nera Solis",
                APP_SCAV_ARCHIVIST,
                1,
                POS_701_SCAV,
                YAW_701_SCAV,
                DLG_KOR_SCAV,
                S_OBJ_KOR_SCV,
            ) {
                added += 1;
            }
        }
        "702kor" => {
            if spawn_console(
                runner,
                TAG_KOR_VAULT,
                "plc_comppnl_b",
                "Sith Academy Archive Terminal",
                PLC_APP_COMP_DARK,
                POS_702_VAULT,
                YAW_702_VAULT,
                DLG_KOR_VAULT,
                S_OBJ_KOR_VLT,
            ) {
                added += 1;
            }
        }
        _ => {}
    }
    added
}

// ====================================================================================================
// Unit Tests (Rule 8/9/10 + Live `701kor.wok` & `702kor.wok` Grounding)
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faction_bridge::get_rep;
    use crate::server::{Server, SimArea};
    use tsl_dialogue::model::res_text;

    fn make_runner(module: &str, int_score: u8, wis_score: u8, comp: i8) -> Runner {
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
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        pc.stats.abilities = [12, 12, int_score, wis_score, 12, 12];
        pc.stats.rules.skill_ranks = vec![comp, 0, 0, 0, 0, 0, 0, 0];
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
    fn all_dialogues_journals_and_vo_notes_are_pure_ascii_rule10_clean_and_dispatched() {
        let dlgs = [
            (DLG_KOR_CZERKA, build_kor_czerka_dlg()),
            (DLG_KOR_SCAV, build_kor_scav_dlg()),
            (DLG_KOR_VAULT, build_kor_vault_dlg()),
        ];
        let expected_vo_map: std::collections::HashMap<(&str, usize), &str> = VO_ACTING_NOTES
            .iter()
            .map(|n| {
                let idx: usize = n
                    .node_id
                    .strip_prefix('E')
                    .expect("E<idx> node_id")
                    .parse()
                    .expect("numeric node_id");
                ((n.dlg_resref, idx), n.proposed_vo_resref)
            })
            .collect();
        let raw_mod_ids = ["701kor", "702kor", "711kor", "201tel", "301nar"];
        for (name, dlg) in &dlgs {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name} invalid");
            let mut scripts = Vec::new();
            for s in &dlg.starting {
                assert!((s.index as usize) < dlg.entries.len(), "{name} starting OOB");
                let a = res_text(&s.active);
                if !a.is_empty() {
                    scripts.push(a);
                }
            }
            for (i, e) in dlg.entries.iter().enumerate() {
                if let Some(&expected_vo) = expected_vo_map.get(&(*name, i)) {
                    assert_eq!(e.sound, res(expected_vo), "{name} E{i} must bind VO '{expected_vo}'");
                    assert_eq!(e.sound_exists, 1, "{name} E{i} sound_exists must be 1");
                    assert_eq!(e.no_vo, 0, "{name} E{i} no_vo must be 0");
                    assert_eq!(e.wait_flags, 2, "{name} E{i} wait_flags must be 2");
                } else {
                    assert_eq!(e.sound, [0; 16], "{name} E{i} silent console violates Rule 10");
                    assert_eq!(e.sound_exists, 0, "{name} E{i} silent console sound_exists != 0");
                    assert_eq!(e.no_vo, 1, "{name} E{i} silent console no_vo != 1");
                    assert_eq!(e.wait_flags, 0, "{name} E{i} silent console wait_flags != 0");
                }
                assert!(res_text(&e.script).is_empty(), "{name} E{i} must stay Escape-safe (no entry script)");
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} non-ASCII");
                assert!(
                    !txt.contains('*') && !txt.contains('{') && !txt.contains('}'),
                    "{name} E{i} forbidden chars"
                );
                if *name != DLG_KOR_VAULT {
                    assert!(
                        !txt.starts_with("Velor") && !txt.starts_with("Solis") && !txt.ends_with('\''),
                        "{name} E{i} must be direct first-person spoken VO without third-person stage narration: {txt}"
                    );
                }
                let low = txt.to_ascii_lowercase();
                for m in raw_mod_ids {
                    assert!(!low.contains(m), "{name} E{i} leaked raw module id {m}");
                }
                for l in &e.links {
                    assert!((l.index as usize) < dlg.replies.len(), "{name} E{i} link OOB");
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        scripts.push(a);
                    }
                }
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                assert_eq!(r.sound, [0; 16], "{name} R{i} violates Rule 10");
                assert_eq!(r.sound_exists, 0, "{name} R{i} violates Rule 10");
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{i} non-ASCII");
                assert!(
                    !txt.contains('*') && !txt.contains('{') && !txt.contains('}'),
                    "{name} R{i} forbidden chars"
                );
                let low = txt.to_ascii_lowercase();
                for m in raw_mod_ids {
                    assert!(!low.contains(m), "{name} R{i} leaked raw module id {m}");
                }
                let sc = res_text(&r.script);
                if !sc.is_empty() {
                    scripts.push(sc);
                }
                for l in &r.links {
                    assert!((l.index as usize) < dlg.entries.len(), "{name} R{i} link OOB");
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        scripts.push(a);
                    }
                }
            }
            for sc in scripts {
                assert!(sc.len() <= 16, "{name} script {sc} > 16B");
                let mut probe = make_runner("702kor", 16, 16, 12);
                assert!(
                    run_custom_dialogue_script(&mut probe, &sc, 0).is_some(),
                    "{name} script '{sc}' NOT dispatched"
                );
            }
        }
        for st in [10, 20, 30] {
            let (title, body, done, planet) =
                crate::phase_a::custom_journal_entry(JRL_KOR_ECHOES, st).expect("journal");
            assert!(title.is_ascii() && body.is_ascii());
            assert_eq!(planet, PLANET_KORRIBAN);
            assert_eq!(done, st >= 30);
        }
        // Entry #42 VO_ACTING_NOTES completeness, uniqueness, and on-disk WAV + LIP V1.0 check!
        let pack_override = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");
        let mut seen = std::collections::HashSet::new();
        for note in VO_ACTING_NOTES {
            assert!(note.proposed_vo_resref.len() <= 16 && note.proposed_vo_resref.is_ascii());
            assert!(seen.insert(note.proposed_vo_resref), "duplicate VO resref {}", note.proposed_vo_resref);
            assert!(!note.canonical_no_clone);
            assert!(matches!(
                note.dramatic_stakes,
                "routine" | "tense" | "high_stakes" | "climactic"
            ));
            assert!(note.acting_direction.is_ascii() && note.acting_direction.len() >= 20);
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
        assert_eq!(VO_ACTING_NOTES.len(), 16);
    }

    #[test]
    fn vault_outcomes_escape_safety_wis_int_16_revan_shadow_and_extended_globals() {
        // 1. Escape-safety: opening Velor, Solis, or Academy Vault without clicking commit reply
        //    MUST leave PR_KOR_ECHO_M, PR_CYCLE_MASK_A, and all rep/Undivided untouched!
        let mut r_esc = make_runner("701kor", 16, 16, 12);
        let vanilla_before = globals::count(&r_esc.server.globals, globals::KIND_NUMBER);
        assert_eq!(ensure_module_hooks(&mut r_esc), 2);
        assert_eq!(
            globals::count(&r_esc.server.globals, globals::KIND_NUMBER),
            vanilla_before,
            "PR_* globals must consume 0 vanilla KIND_NUMBER slots"
        );
        assert!(
            globals::find(&r_esc.server.globals, GLOBAL_KOR_ECHO_M.as_bytes()).unwrap()
                >= globals::EXTENDED_SLOT_BASE
        );
        assert!(
            globals::find(&r_esc.server.globals, GLOBAL_CYCLE_MASK_A.as_bytes()).unwrap()
                >= globals::EXTENDED_SLOT_BASE
        );
        let velor = find_creature_by_tag(&r_esc, TAG_KOR_CZERKA).expect("Velor spawned");
        let solis = find_creature_by_tag(&r_esc, TAG_KOR_SCAV).expect("Solis spawned");
        assert_eq!(r_esc.creature_of(velor).unwrap().data.stats.gender, 0, "Velor must be male (0)");
        assert_eq!(r_esc.creature_of(solis).unwrap().data.stats.gender, 1, "Solis must be female (1)");
        r_esc.server.dialogue.gui_state = 1;
        r_esc.server.dialogue.action_conversation = true;
        assert!(run_custom_object_script(&mut r_esc, S_OBJ_KOR_CZK, velor));
        assert!(crate::dialogue::running(&r_esc).is_some());
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_KOR_ECHO_M), 0);
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_CYCLE_MASK_A), 0);

        // 2. Low WIS (15) & Low INT (15) MUST fail WIS 16 / INT 16 & Shadow Seizure (Comp 10, INT 15)!
        let mut r_low = make_runner("702kor", 15, 15, 10);
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_KOR_WIS16, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_C_KOR_INT16, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_VLT_SHAD_OK, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r_low, S_A_KOR_WIS16, 0);
        run_custom_dialogue_script(&mut r_low, S_A_KOR_INT16, 0);
        run_custom_dialogue_script(&mut r_low, S_A_VLT_SHAD, 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_KOR_ECHO_M), 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_CYCLE_MASK_A), 0);

        // 3. Brutal Dark Side Archive path: punishes Czerka (-10), shifts Dark, locks mutual exclusion!
        let mut r_ds = make_runner("702kor", 12, 12, 4);
        assert_eq!(ensure_module_hooks(&mut r_ds), 1);
        let vault_id = find_placeable_by_tag(&r_ds, TAG_KOR_VAULT).expect("Vault spawned");
        assert!(run_custom_object_script(&mut r_ds, S_OBJ_KOR_VLT, vault_id));
        assert!(crate::dialogue::running(&r_ds).is_some());
        run_custom_dialogue_script(&mut r_ds, S_A_VLT_ARC_DS, 0);
        assert_eq!(get_rep(&r_ds, FactionId::Czerka), -10);
        assert_eq!(get_rep(&r_ds, FactionId::GotoShadowNetwork), 6);
        // Mutual exclusion: trying to sell to Czerka afterward is strictly blocked!
        run_custom_dialogue_script(&mut r_ds, S_A_VLT_CZK_DS, 0);
        assert_eq!(get_rep(&r_ds, FactionId::Czerka), -10);

        // 4. Shadow Seizure (INT 16 / WIS 16) + BOTH WIS 16 and INT 16 Revan's Necessary Shadow checks!
        let mut r_hi = make_runner("702kor", 16, 16, 6);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_VLT_SHAD_OK, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_hi, S_A_VLT_SHAD, 0);
        assert_eq!(get_rep(&r_hi, FactionId::Czerka), 6);
        assert_eq!(get_rep(&r_hi, FactionId::Republic), 6);
        assert_eq!(get_rep(&r_hi, FactionId::GotoShadowNetwork), 10);
        assert_eq!(read_raw_u8(&r_hi, GLOBAL_CYCLE_MASK_A), 0);

        // WIS 16 commits bit 5 + PR_CYCLE_MASK_A |= 0x40 (idempotent)!
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_C_KOR_WIS16, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_hi, S_A_KOR_WIS16, 0);
        assert_eq!(read_raw_u8(&r_hi, GLOBAL_CYCLE_MASK_A), CYCLE_A_KOR_REVAN_SHADOW);
        assert_eq!(get_rep(&r_hi, FactionId::GotoShadowNetwork), 14);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_C_KOR_WIS16, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r_hi, S_A_KOR_WIS16, 0);
        assert_eq!(get_rep(&r_hi, FactionId::GotoShadowNetwork), 14);

        // INT 16 commits bit 6 + preserves 0x40 (idempotent)!
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_C_KOR_INT16, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_hi, S_A_KOR_INT16, 0);
        assert_eq!(read_raw_u8(&r_hi, GLOBAL_CYCLE_MASK_A), CYCLE_A_KOR_REVAN_SHADOW);
        assert_eq!(get_rep(&r_hi, FactionId::Republic), 10);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_C_KOR_INT16, 0), Some(Some(0)));

        // Debrief closure fires exactly once!
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_DEB_OPEN, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_hi, S_A_DEB_SCV, 0);
        assert_eq!(get_rep(&r_hi, FactionId::Republic), 14);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_DEB_OPEN, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r_hi, S_A_DEB_CZK, 0);
        assert_eq!(r_hi.server.party.table.as_ref().unwrap().credits, 500);

        // 5. Equipped +2 WIS implant lifts WIS 14 -> 16 cleanly, and Runner::run_script dispatches
        //    OnUsed `pr_ke_o_vlt` live through `script.rs`!
        let mut r_e2e = make_runner("702kor", 12, 14, 4);
        let pc_id = crate::disturbances::exile_pc(&r_e2e).unwrap();
        let mut wis_imp = tsl_world::Item::new(r_e2e.server.ids.allocate(false));
        wis_imp.properties[0].push(tsl_world::properties::ItemProperty {
            kind: ITEM_PROP_ABILITY_BONUS,
            subtype: NW_ABILITY_WIS_SUBTYPE,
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
        if let Some(Thing::Creature(c)) = r_e2e
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.equipment.push((0x200, wis_imp));
        }
        assert_eq!(exile_effective_wisdom(&r_e2e), 16);
        assert_eq!(exile_effective_intelligence(&r_e2e), 12);
        assert_eq!(run_custom_dialogue_script(&mut r_e2e, S_C_KOR_WIS16, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_e2e, S_C_KOR_INT16, 0), Some(Some(0)));
        assert_eq!(ensure_module_hooks(&mut r_e2e), 1);
        let v_id = find_placeable_by_tag(&r_e2e, TAG_KOR_VAULT).unwrap();
        let mut quiet = crate::script::Quiet;
        assert!(r_e2e.run_script(S_OBJ_KOR_VLT.as_bytes(), v_id, &mut quiet).is_some());
        assert!(crate::dialogue::running(&r_e2e).is_some());

        // 6. Anti-cheese companion leader guard (Entry #50 Blocker #5):
        //    High-WIS Kreia & high-INT/Comp T3-M4 MUST NEVER pass the Exile's personal WIS 16 /
        //    INT 16 / Shadow Seizure checks or open Exile-addressed Korriban dialogues!
        let mut r_party = make_runner("701kor", 10, 10, 4);
        let exile_id = crate::disturbances::exile_pc(&r_party).unwrap();
        let kreia_id = r_party.server.ids.allocate(false);
        let mut kreia = tsl_world::Creature::new(kreia_id);
        kreia.object.tag = b"kreia".to_vec();
        kreia.party_member = 1;
        kreia.stats.abilities = [10, 12, 18, 20, 12, 14];
        kreia.stats.rules.skill_ranks = vec![16, 0, 0, 16, 16, 0, 0, 0];
        r_party.server.register_creature(kreia, None);
        let t3_id = r_party.server.ids.allocate(false);
        let mut t3 = tsl_world::Creature::new(t3_id);
        t3.object.tag = b"t3m4".to_vec();
        t3.party_member = 1;
        t3.stats.abilities = [10, 14, 20, 10, 14, 10];
        t3.stats.rules.skill_ranks = vec![20, 0, 0, 12, 0, 0, 0, 0];
        r_party.server.register_creature(t3, None);
        r_party.server.party.creatures.push(kreia_id.0);
        r_party.server.party.creatures.push(t3_id.0);
        assert_eq!(ensure_module_hooks(&mut r_party), 2);
        let solis_id = find_creature_by_tag(&r_party, TAG_KOR_SCAV).unwrap();

        for comp_id in [kreia_id.0, t3_id.0] {
            r_party.server.party.controlled = Some(comp_id);
            assert_eq!(exile_effective_wisdom(&r_party), 10);
            assert_eq!(exile_effective_intelligence(&r_party), 10);
            assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_KOR_WIS16, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_KOR_INT16, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r_party, S_VLT_SHAD_OK, 0), Some(Some(0)));
            run_custom_dialogue_script(&mut r_party, S_A_KOR_WIS16, 0);
            run_custom_dialogue_script(&mut r_party, S_A_KOR_INT16, 0);
            run_custom_dialogue_script(&mut r_party, S_A_VLT_SHAD, 0);
            assert_eq!(read_raw_u8(&r_party, GLOBAL_KOR_ECHO_M), 0);
            assert_eq!(read_raw_u8(&r_party, GLOBAL_CYCLE_MASK_A), 0);
            r_party.server.dialogue.gui_state = 1;
            r_party.server.dialogue.action_conversation = true;
            assert!(run_custom_object_script(&mut r_party, S_OBJ_KOR_SCV, solis_id));
            assert!(
                crate::dialogue::running(&r_party).is_none(),
                "Companions must NEVER trigger Exile-addressed Archivist Solis dialogue"
            );
            assert_eq!(
                r_party.server.dialogue.gui_state, 0,
                "Refused companion talk must clear dialogue gui_state cleanly"
            );
        }

        // Even with a high-stat Exile (WIS 18, INT 18), companion leader stays blocked until Exile leads;
        // and factual WIS 16 / INT 16 Cycles deductions stay alignment-neutral (0 Undivided center-pull)!
        if let Some(Thing::Creature(c)) = r_party
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(exile_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 18;
            c.data.stats.abilities[GFF_ABILITY_INT] = 18;
            c.data.stats.good_evil = 95;
        }
        r_party.server.party.controlled = Some(kreia_id.0);
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_KOR_WIS16, 0), Some(Some(0)));
        r_party.server.party.controlled = Some(exile_id);
        assert_eq!(run_custom_dialogue_script(&mut r_party, S_C_KOR_WIS16, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_party, S_A_KOR_WIS16, 0);
        run_custom_dialogue_script(&mut r_party, S_A_KOR_INT16, 0);
        assert_eq!(read_raw_u8(&r_party, GLOBAL_CYCLE_MASK_A), CYCLE_A_KOR_REVAN_SHADOW);
        assert_eq!(read_raw_u8(&r_party, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 0);
        assert_eq!(r_party.creature_of(exile_id).unwrap().data.stats.good_evil, 95);
    }

    #[test]
    fn live_walkmesh_grounding_across_701kor_and_702kor() {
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

        let cases: &[(&str, &[(&[u8], bool)])] = &[
            ("701kor", &[(TAG_KOR_CZERKA, true), (TAG_KOR_SCAV, true)]),
            ("702kor", &[(TAG_KOR_VAULT, false)]),
        ];
        for &(module, entities) in cases {
            let server = Server::load_module(&game, module).expect(module);
            let mut r = Runner::new(server, defs.clone());
            let _ = crate::phase_a::ensure_module_spawns(&mut r);
            let _ = crate::phase_c::ensure_module_spawns(&mut r);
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
                let walkable = area.walkmesh.position_walkable(pt).unwrap_or(false);
                let height = area.walkmesh.compute_height(pt, true, None);
                let mut min_dist = f32::INFINITY;
                for &other_id in &area.list {
                    if other_id.0 == oid {
                        continue;
                    }
                    if let Some(th) = area.get(other_id) {
                        let op = th.object().position();
                        let d = ((op[0] - pos[0]).powi(2) + (op[1] - pos[1]).powi(2)).sqrt();
                        if d < min_dist {
                            min_dist = d;
                        }
                    }
                }
                assert!(
                    walkable,
                    "{module} {} at {pos:?} must be walkable",
                    String::from_utf8_lossy(tag)
                );
                let (wz, _) = height.expect("compute_height");
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "{module} {} z={} vs wok_z={wz}",
                    String::from_utf8_lossy(tag),
                    pos[2]
                );
                assert!(
                    min_dist >= 4.0,
                    "{module} {} min_obj_dist={min_dist:.2} < 4.0 m",
                    String::from_utf8_lossy(tag)
                );
            }
        }
    }

    #[test]
    fn entry138_hardened_rule12_non_frozen_lint_core_state_and_live_vo_assets() {
        const BANNED_NON_FROZEN_SLOP: &[&str] = &[
            "force echo perceived",
            "choir of echoes",
            "echoing outward",
            "cold stillness",
            "tomb whispers",
            "hums with austere",
            "reach past the scorched circuits",
            "hollow pull",
            "unbroken chain",
            "ask permission",
            "symphony",
            "tapestry",
            "pendulum",
        ];

        let dlgs = [
            ("pr_ke_czk", build_kor_czerka_dlg(), false),
            ("pr_ke_scav", build_kor_scav_dlg(), false),
            ("pr_ke_vlt", build_kor_vault_dlg(), true),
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
            let (_, body, _, _) = custom_journal_entry(JRL_KOR_ECHOES, stage).expect("journal");
            assert!(body.is_ascii());
            let low = body.to_ascii_lowercase();
            for banned in BANNED_NON_FROZEN_SLOP {
                assert!(!low.contains(banned), "journal {stage} hit banned '{banned}'");
            }
        }

        // Entry #107 pure-core verification
        let open = KorribanArchiveState::from_mask(KOR_BIT_CZK_BRIEF);
        assert!(open.vault_open());
        assert_eq!(open.disposition, KorribanVaultDisposition::Pending);
        let shadow = KorribanArchiveState::from_mask(KOR_BIT_RES_SHADOW | KOR_BIT_INT_CYCLE);
        assert!(!shadow.vault_open());
        assert_eq!(shadow.disposition, KorribanVaultDisposition::ShadowSeizure);
        assert!(shadow.int_cycle_done);
    }
}
