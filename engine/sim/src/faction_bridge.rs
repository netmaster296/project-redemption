//! Project Redemption -- Simulation-Side 12-Faction Reputation Bridge (`faction_bridge.rs`).
//!
//! Thin, schema-locked simulation adapter speaking the **exact** `GLOBALVARS.res` signed-`i8`
//! 12-faction reputation schema shared with `engine/render/src/faction_reputation.rs`:
//!
//! - **Signed `i8` Encoding (`-100..=+100`, `0x00 == 0` Neutral):** Stored directly in
//!   `GLOBALVARS.res` `KIND_NUMBER` slots (`score as u8`, read via `raw as i8`), matching
//!   KOTOR II's native `GetGlobalNumber` sign-extension. NEVER biased-100!
//! - **Locked Cross-Swarm Keys (strictly `<= 21` ASCII bytes):**
//!   `PR_REP_TSF`, `PR_REP_EXCH`, `PR_REP_ITHOR`, `PR_REP_CZERKA`, `PR_REP_REPUB`,
//!   `PR_REP_OND_ROY`, `PR_REP_OND_SEP`, `PR_REP_MAND`, `PR_REP_NS_REF`, `PR_REP_SERROCO`,
//!   `PR_REP_HUTTS`, `PR_REP_GOTO`, plus shared ledger/quest keys `PR_REP_APPLIED_A/B/C`,
//!   `PR_RESONANCE_A/B`, `PR_GOTO_UNLOCKED`, `PR_TEL_DISPUTE_Q1..3`, `PR_TEL_COURT_RULING`.
//! - **Bidirectional `phase_d.rs` Galactic Economy Sync:** Links faction reputation changes to
//!   `PR_REP_STAB`, `PR_ECON_REP`, `PR_ECON_EXC`, `PR_ECON_HUT`, `PR_ECON_MND`, and
//!   `PR_G0T0_STAB`, and converts `phase_d` stabilization milestones into idempotent faction
//!   standing bonuses (`PR_REP_ECON_SYNC`).
//! - **Sim Expansion Bridge (`PR_REP_BRG_MASK`):** Idempotently folds Project Redemption's
//!   simulation-layer quests (`PR_TSF_AMBUSH`, `PR_OND_DIP_END`, `PR_203_THGD_DS`) into the
//!   shared 12-faction ledger without touching `PR_REP_APPLIED_A/B/C` bits owned elsewhere.
//!
//! Zero retail files modified. Pure ASCII strings throughout.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals::{self, Image, KIND_BOOLEAN, KIND_NUMBER};

use crate::area::Thing;
use crate::barks::Said;
use crate::disturbances::exile_pc;
use crate::onderon_diplomat::{
    END_DARK as OND_END_DARK, END_LIGHT as OND_END_LIGHT, END_NEUTRAL as OND_END_NEUTRAL,
    GLOBAL_OND_DIP_END,
};
use crate::phase_a::{
    GLOBAL_NAR_PICKPOCK, GLOBAL_UFC_DAN, GLOBAL_UFC_NAR, GLOBAL_UFC_OND, GLOBAL_UFC_TEL,
    PICKPOCK_DARK, PICKPOCK_LIGHT, PICKPOCK_UNDIVIDED, active_module_lower,
};
use crate::phase_b::{
    GH_DARK, GH_LIGHT, GH_UNDIVIDED, GLOBAL_203_THUG_DS, GLOBAL_GH_STATE, GLOBAL_OND_MUS,
    GLOBAL_PIR_STAGE, MUS_DARK, MUS_LIGHT, MUS_UNDIVIDED, PIR_DONE_DARK, PIR_DONE_LIGHT,
    PIR_DONE_UNDIVIDED,
};
use crate::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_HUTT, GLOBAL_ECON_INIT, GLOBAL_ECON_MANDO,
    GLOBAL_ECON_REPUBLIC, GLOBAL_GOTO_STAB_TIER, GLOBAL_REP_STABILITY, GLOBAL_SPACE_MISSIONS,
    galactic_economy, is_galactic_economy_unlocked, is_goto_in_party,
};
use crate::script::Runner;
use crate::telos_ambush::{
    AMBUSH_DARK_PLUNDER, AMBUSH_LIGHT_FLEE, AMBUSH_TSF_ESCORT, AMBUSH_UNDIVIDED_FLAWED,
    AMBUSH_UNDIVIDED_LAWGIVER, GLOBAL_TSF_AMBUSH,
};

// ====================================================================================================
// Locked Cross-Swarm Global Variable Keys (Strictly <= 21 ASCII Bytes for GLOBALVARS.res)
// ====================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

// --- 12 Canonical Faction Reputation Globals (KIND_NUMBER, signed i8 in -100..=+100) ----------------

pub const GLOBAL_REP_TSF: &str = "PR_REP_TSF";
pub const GLOBAL_REP_EXCHANGE: &str = "PR_REP_EXCH";
pub const GLOBAL_REP_ITHORIANS: &str = "PR_REP_ITHOR";
pub const GLOBAL_REP_CZERKA: &str = "PR_REP_CZERKA";
pub const GLOBAL_REP_REPUBLIC: &str = "PR_REP_REPUB";
pub const GLOBAL_REP_ONDERON_ROYALISTS: &str = "PR_REP_OND_ROY";
pub const GLOBAL_REP_ONDERON_SEPARATISTS: &str = "PR_REP_OND_SEP";
pub const GLOBAL_REP_MANDALORIANS: &str = "PR_REP_MAND";
pub const GLOBAL_REP_NAR_SHADDAA_REFUGEES: &str = "PR_REP_NS_REF";
pub const GLOBAL_REP_SERROCO: &str = "PR_REP_SERROCO";
pub const GLOBAL_REP_HUTTS: &str = "PR_REP_HUTTS";
pub const GLOBAL_REP_GOTO_NETWORK: &str = "PR_REP_GOTO";

// --- Shared Cross-Swarm Ledger, Resonance & Telos Surface Dispute Globals ---------------------------

pub const GLOBAL_REP_APPLIED_A: &str = "PR_REP_APPLIED_A";
pub const GLOBAL_REP_APPLIED_B: &str = "PR_REP_APPLIED_B";
pub const GLOBAL_REP_APPLIED_C: &str = "PR_REP_APPLIED_C";
pub const GLOBAL_RESONANCE_A: &str = "PR_RESONANCE_A";
pub const GLOBAL_RESONANCE_B: &str = "PR_RESONANCE_B";
pub const GLOBAL_GOTO_UNLOCKED: &str = "PR_GOTO_UNLOCKED";

pub const GLOBAL_TEL_DISPUTE_Q1: &str = "PR_TEL_DISPUTE_Q1";
pub const GLOBAL_TEL_DISPUTE_Q2: &str = "PR_TEL_DISPUTE_Q2";
pub const GLOBAL_TEL_DISPUTE_Q3: &str = "PR_TEL_DISPUTE_Q3";
pub const GLOBAL_TEL_COURT_RULING: &str = "PR_TEL_COURT_RULING";

// --- Sim-Bridge Extension Ledger Globals (Zero Overlap with A/B/C) ----------------------------------

/// Idempotent bitmask for sim-side expansion events (`PR_TSF_AMBUSH`, `PR_OND_DIP_END`, `PR_203_THGD_DS`).
/// Exact key reserved in `COORDINATION.md` Sec 3.3 (zero overlap with `PR_REP_APPLIED_A/B/C`).
pub const GLOBAL_REP_BRG_MASK: &str = "PR_REP_BRG_MASK";
/// Idempotent bitmask for `phase_d.rs` Galactic Economy milestone -> faction standing sync.
pub const GLOBAL_REP_ECON_SYNC: &str = "PR_REP_ECON_SYNC";
/// Latch (`0` = locked pre-droid-rescue/Peragus, `1` = reputation active post-`203TEL_DroidInt_1 >= 4`).
pub const GLOBAL_REP_UNLOCKED: &str = "PR_REP_UNLOCKED";
/// One-time Citadel Faction Reputation 1-line notice flag (`0` = pending, `1` = delivered).
pub const GLOBAL_REP_INTRO_DONE: &str = "PR_REP_INTRO_DONE";
/// Extra retail Citadel Station reputation hooks (`restdroid`, B-4D4, Falt, Czerka mercs, Samhan M1-3, Batu Rem).
pub const GLOBAL_REP_CIT_EX: &str = "PR_REP_CIT_EX";
/// Custom PR quest & UFC circuit reputation hooks (`PR_PIR_STAGE`, `PR_GH_STATE`, `PR_NAR_PICKPOCK`, `PR_OND_MUS`, UFC).
pub const GLOBAL_REP_CUST_A: &str = "PR_REP_CUST_A";
/// Custom PR `phase_d.rs` 8 non-ambush Space Sorties reputation hooks (`PR_SPACE_MISSIONS` bits 0..7).
pub const GLOBAL_REP_CUST_B: &str = "PR_REP_CUST_B";

/// `statussummary_p` event codes for the White Flag (gain) & Black Flag (loss) reputation popups.
pub use crate::server::{SUMMARY_EVENT_REP_GAINED, SUMMARY_EVENT_REP_LOST};

/// Custom dialogue ResRef (`<= 16` lowercase ASCII bytes) for the pure-ASCII Faction Dossier reader.
pub const DLG_FACTION_DOSSIER: &str = "pr_fac_doss";
/// Custom dialogue ResRef (`<= 16` lowercase ASCII bytes) for the 1-line Faction Reputation notice.
pub const DLG_REP_INTRO: &str = "pr_rep_intro";
/// Crisp 1-line entry text for `pr_rep_intro` (pure ASCII, zero action recap).
pub const REP_INTRO_ENTRY_TEXT: &str =
    "[Your actions will influence your reputation with the various factions in the galaxy.]";
/// Crisp single reply text for `pr_rep_intro`.
pub const REP_INTRO_REPLY_TEXT: &str = "Continue.";
/// Invisible comm proxy tag (`<= 16` lowercase ASCII bytes) for delivering `pr_rep_intro`.
pub const TAG_REP_INTRO_PROXY: &[u8] = b"pr_rep_intro_p";
const S_FAC_GOTO_OPEN: &str = "pr_fac_g0open";
const S_FAC_GOTO_LOCK: &str = "pr_fac_g0lock";
const S_FAC_DISP_ANY: &str = "pr_fac_disp";
const S_FAC_SYNC_NOW: &str = "pr_fac_sync";

pub const ALL_BRIDGE_GLOBAL_KEYS: [&str; 29] = [
    GLOBAL_REP_TSF,
    GLOBAL_REP_EXCHANGE,
    GLOBAL_REP_ITHORIANS,
    GLOBAL_REP_CZERKA,
    GLOBAL_REP_REPUBLIC,
    GLOBAL_REP_ONDERON_ROYALISTS,
    GLOBAL_REP_ONDERON_SEPARATISTS,
    GLOBAL_REP_MANDALORIANS,
    GLOBAL_REP_NAR_SHADDAA_REFUGEES,
    GLOBAL_REP_SERROCO,
    GLOBAL_REP_HUTTS,
    GLOBAL_REP_GOTO_NETWORK,
    GLOBAL_REP_APPLIED_A,
    GLOBAL_REP_APPLIED_B,
    GLOBAL_REP_APPLIED_C,
    GLOBAL_RESONANCE_A,
    GLOBAL_RESONANCE_B,
    GLOBAL_GOTO_UNLOCKED,
    GLOBAL_TEL_DISPUTE_Q1,
    GLOBAL_TEL_DISPUTE_Q2,
    GLOBAL_TEL_DISPUTE_Q3,
    GLOBAL_TEL_COURT_RULING,
    GLOBAL_REP_BRG_MASK,
    GLOBAL_REP_ECON_SYNC,
    GLOBAL_REP_UNLOCKED,
    GLOBAL_REP_INTRO_DONE,
    GLOBAL_REP_CIT_EX,
    GLOBAL_REP_CUST_A,
    GLOBAL_REP_CUST_B,
];

const ALL_BRIDGE_RESREFS: [&str; 7] = [
    DLG_FACTION_DOSSIER,
    DLG_REP_INTRO,
    "pr_rep_intro_p",
    S_FAC_GOTO_OPEN,
    S_FAC_GOTO_LOCK,
    S_FAC_DISP_ANY,
    S_FAC_SYNC_NOW,
];

// Compile-time invariants: every global key <= 21 ASCII bytes; every ResRef <= 16 lowercase ASCII bytes.
const _: () = {
    let mut i = 0;
    while i < ALL_BRIDGE_GLOBAL_KEYS.len() {
        let bytes = ALL_BRIDGE_GLOBAL_KEYS[i].as_bytes();
        assert!(bytes.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < bytes.len() {
            assert!(bytes[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < ALL_BRIDGE_RESREFS.len() {
        let bytes = ALL_BRIDGE_RESREFS[k].as_bytes();
        assert!(bytes.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < bytes.len() {
            assert!(bytes[j].is_ascii() && !bytes[j].is_ascii_uppercase());
            j += 1;
        }
        k += 1;
    }
};

// --- Shared `PR_REP_APPLIED_A/B/C` Ledger Bits (Exact Parity with `faction_reputation.rs`) ----------

const LEDGER_A_BOUNTY_KILLERS: u8 = 1 << 0;
const LEDGER_A_BATONO_TSF: u8 = 1 << 1;
const LEDGER_A_BATONO_LORSO: u8 = 1 << 2;
const LEDGER_A_SAMHAN_BUSTED: u8 = 1 << 3;
const LEDGER_A_SAMHAN_HELPED: u8 = 1 << 4;
const LEDGER_A_EXCHANGE_SIDED: u8 = 1 << 5;
const LEDGER_A_EXCHANGE_BOTH_DEAD: u8 = 1 << 6;
const LEDGER_A_FUEL_VOGGA: u8 = 1 << 7;

pub const LEDGER_B_CITADEL_ITHORIAN: u8 = 1 << 0;
pub const LEDGER_B_CITADEL_CZERKA: u8 = 1 << 1;
pub const LEDGER_B_SURFACE_Q1: u8 = 1 << 2;
pub const LEDGER_B_SURFACE_Q2: u8 = 1 << 3;
pub const LEDGER_B_SURFACE_Q3: u8 = 1 << 4;
pub const LEDGER_B_COURT_MEDIATION: u8 = 1 << 5;
pub const LEDGER_B_GOTO_UNLOCKED: u8 = 1 << 6;
pub const LEDGER_B_ATRIS_CONFRONTED: u8 = 1 << 7;

const LEDGER_C_NS_REFUGEES: u8 = 1 << 0;
const LEDGER_C_NS_SERROCO: u8 = 1 << 1;
const LEDGER_C_NS_EXCHANGE: u8 = 1 << 2;
const LEDGER_C_NS_HUTTS: u8 = 1 << 3;
const LEDGER_C_ONDERON_WAR: u8 = 1 << 4;
const LEDGER_C_DXUN_MANDOS: u8 = 1 << 5;
const LEDGER_C_DANTOOINE_KHOONDA: u8 = 1 << 6;
const LEDGER_C_GOTO_STABILIZATION: u8 = 1 << 7;

// --- Extra Retail Citadel Bits (`PR_REP_CIT_EX`) ----------------------------------------------------

const CIT_EX_RESTDROID: u8 = 1 << 0;
const CIT_EX_CZERKAMAIN: u8 = 1 << 1;
const CIT_EX_FALT: u8 = 1 << 2;
const CIT_EX_MERC_ATTACK: u8 = 1 << 3;
const CIT_EX_SMUGGLE_M1: u8 = 1 << 4;
const CIT_EX_SMUGGLE_M2: u8 = 1 << 5;
const CIT_EX_SMUGGLE_M3: u8 = 1 << 6;
const CIT_EX_BATUREM: u8 = 1 << 7;

// --- Custom PR Quest & UFC Bits (`PR_REP_CUST_A`) ---------------------------------------------------

const CUST_A_PIRACY: u8 = 1 << 0;
const CUST_A_GENOHARADAN: u8 = 1 << 1;
const CUST_A_PICKPOCKET: u8 = 1 << 2;
const CUST_A_OND_MUSICIAN: u8 = 1 << 3;
const CUST_A_UFC_TELOS: u8 = 1 << 4;
const CUST_A_UFC_DANTOOINE: u8 = 1 << 5;
const CUST_A_UFC_ONDERON: u8 = 1 << 6;
const CUST_A_UFC_NARSHADDAA: u8 = 1 << 7;

// --- Sim Extension Ledger Bits (`PR_REP_BRG_MASK`) --------------------------------------------------

const LEDGER_SIM_TSF_AMBUSH: u8 = 1 << 0;
const LEDGER_SIM_OND_CHARTER: u8 = 1 << 1;
// Bits 4..=7 mirror the 4 `PR_203_THGD_DS` bits (`203_thugd1..4` killed).
const LEDGER_SIM_THUG_SHIFT: u8 = 4;

// --- Economy Sync Ledger Bits (`PR_REP_ECON_SYNC`) --------------------------------------------------

const ECON_SYNC_STAB_65: u8 = 1 << 0;
const ECON_SYNC_STAB_85: u8 = 1 << 1;
const ECON_SYNC_GOTO_T1: u8 = 1 << 2;
const ECON_SYNC_GOTO_T2: u8 = 1 << 3;
const ECON_SYNC_GOTO_T3: u8 = 1 << 4;
const ECON_SYNC_REP_60: u8 = 1 << 5;
const ECON_SYNC_HUTT_60: u8 = 1 << 6;
const ECON_SYNC_MANDO_50: u8 = 1 << 7;

// --- Reputation Bounds, Standing Thresholds & Surface Dispute Codes ---------------------------------

pub const REP_MIN: i8 = -100;
pub const REP_MAX: i8 = 100;

pub const TIER_HATED_MAX: i8 = -60;
pub const TIER_HOSTILE_MAX: i8 = -25;
pub const TIER_WARY_MAX: i8 = -10;
pub const TIER_FAVORED_MIN: i8 = 10;
pub const TIER_TRUSTED_MIN: i8 = 25;
pub const TIER_REVERED_MIN: i8 = 50;
pub const GOTO_ASCENDANT_MIN: i8 = 35;

pub const UNLOCK_TIER_FAVORED_CONTENT: i8 = 15;
pub const UNLOCK_TIER_TRUSTED_CONTENT: i8 = 30;
pub const UNLOCK_TIER_REVERED_CONTENT: i8 = 50;

pub const DISPUTE_UNRESOLVED: u8 = 0;
pub const DISPUTE_ITHORIAN: u8 = 1;
pub const DISPUTE_CZERKA: u8 = 2;
pub const DISPUTE_BALANCED_COMPROMISE: u8 = 3;

pub const COURT_PENDING: u8 = 0;
pub const COURT_RULING_ITHORIANS: u8 = 1;
pub const COURT_RULING_CZERKA: u8 = 2;
pub const COURT_RULING_THIRD_WAY_COMPROMISE: u8 = 3;

// ====================================================================================================
// Canonical 12 Factions, Standings & Content Unlock Tiers
// ====================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum FactionId {
    Tsf = 0,
    Exchange = 1,
    Ithorians = 2,
    Czerka = 3,
    Republic = 4,
    OnderonRoyalists = 5,
    OnderonSeparatists = 6,
    Mandalorians = 7,
    NarShaddaaRefugees = 8,
    Serroco = 9,
    Hutts = 10,
    GotoShadowNetwork = 11,
}

impl FactionId {
    pub const COUNT: usize = 12;

    pub const ALL: [FactionId; 12] = [
        Self::Tsf,
        Self::Exchange,
        Self::Ithorians,
        Self::Czerka,
        Self::Republic,
        Self::OnderonRoyalists,
        Self::OnderonSeparatists,
        Self::Mandalorians,
        Self::NarShaddaaRefugees,
        Self::Serroco,
        Self::Hutts,
        Self::GotoShadowNetwork,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Tsf),
            1 => Some(Self::Exchange),
            2 => Some(Self::Ithorians),
            3 => Some(Self::Czerka),
            4 => Some(Self::Republic),
            5 => Some(Self::OnderonRoyalists),
            6 => Some(Self::OnderonSeparatists),
            7 => Some(Self::Mandalorians),
            8 => Some(Self::NarShaddaaRefugees),
            9 => Some(Self::Serroco),
            10 => Some(Self::Hutts),
            11 => Some(Self::GotoShadowNetwork),
            _ => None,
        }
    }

    pub const fn global_key(self) -> &'static str {
        match self {
            Self::Tsf => GLOBAL_REP_TSF,
            Self::Exchange => GLOBAL_REP_EXCHANGE,
            Self::Ithorians => GLOBAL_REP_ITHORIANS,
            Self::Czerka => GLOBAL_REP_CZERKA,
            Self::Republic => GLOBAL_REP_REPUBLIC,
            Self::OnderonRoyalists => GLOBAL_REP_ONDERON_ROYALISTS,
            Self::OnderonSeparatists => GLOBAL_REP_ONDERON_SEPARATISTS,
            Self::Mandalorians => GLOBAL_REP_MANDALORIANS,
            Self::NarShaddaaRefugees => GLOBAL_REP_NAR_SHADDAA_REFUGEES,
            Self::Serroco => GLOBAL_REP_SERROCO,
            Self::Hutts => GLOBAL_REP_HUTTS,
            Self::GotoShadowNetwork => GLOBAL_REP_GOTO_NETWORK,
        }
    }

    pub fn from_global_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|f| f.global_key().eq_ignore_ascii_case(key))
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Tsf => "Telos Security Force",
            Self::Exchange => "The Exchange",
            Self::Ithorians => "Ithorian Restoration Project",
            Self::Czerka => "Czerka Corporation",
            Self::Republic => "Galactic Republic",
            Self::OnderonRoyalists => "Onderon Royalists (Queen Talia)",
            Self::OnderonSeparatists => "Onderon Separatists (General Vaklu)",
            Self::Mandalorians => "Mandalorians (Clan Ordo)",
            Self::NarShaddaaRefugees => "Nar Shaddaa Refugees",
            Self::Serroco => "The Serroco",
            Self::Hutts => "The Hutts / Cartels",
            Self::GotoShadowNetwork => "G0-T0's Shadow Network",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Tsf => "TSF",
            Self::Exchange => "EXCHANGE",
            Self::Ithorians => "ITHORIANS",
            Self::Czerka => "CZERKA",
            Self::Republic => "REPUBLIC",
            Self::OnderonRoyalists => "ROYALISTS",
            Self::OnderonSeparatists => "SEPARATISTS",
            Self::Mandalorians => "MANDALORIANS",
            Self::NarShaddaaRefugees => "REFUGEES",
            Self::Serroco => "SERROCO",
            Self::Hutts => "HUTTS",
            Self::GotoShadowNetwork => "G0-T0 NETWORK",
        }
    }

    pub const fn is_shadow_network(self) -> bool {
        matches!(self, Self::GotoShadowNetwork)
    }

    /// True for factions naturally encountered starting on Telos Citadel Station (`201tel`-`209tel`).
    pub const fn is_early_telos_faction(self) -> bool {
        matches!(
            self,
            Self::Tsf | Self::Exchange | Self::Ithorians | Self::Czerka | Self::Republic
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FactionStanding {
    Hated,
    Hostile,
    Wary,
    Neutral,
    Favored,
    Trusted,
    Revered,
    Locked,
    Active,
    Ascendant,
}

impl FactionStanding {
    pub const fn from_score(faction: FactionId, score: i8, goto_unlocked: bool) -> Self {
        if faction.is_shadow_network() {
            if !goto_unlocked {
                return Self::Locked;
            }
            return if score >= GOTO_ASCENDANT_MIN {
                Self::Ascendant
            } else {
                Self::Active
            };
        }
        if score <= TIER_HATED_MAX {
            Self::Hated
        } else if score <= TIER_HOSTILE_MAX {
            Self::Hostile
        } else if score <= TIER_WARY_MAX {
            Self::Wary
        } else if score >= TIER_REVERED_MIN {
            Self::Revered
        } else if score >= TIER_TRUSTED_MIN {
            Self::Trusted
        } else if score >= TIER_FAVORED_MIN {
            Self::Favored
        } else {
            Self::Neutral
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hated => "Hated",
            Self::Hostile => "Hostile",
            Self::Wary => "Wary",
            Self::Neutral => "Neutral",
            Self::Favored => "Favored",
            Self::Trusted => "Trusted",
            Self::Revered => "Revered",
            Self::Locked => "Locked",
            Self::Active => "Active",
            Self::Ascendant => "Ascendant",
        }
    }

    pub const fn is_hostile_or_worse(self) -> bool {
        matches!(self, Self::Hostile | Self::Hated)
    }

    pub const fn is_positive(self) -> bool {
        matches!(
            self,
            Self::Favored | Self::Trusted | Self::Revered | Self::Active | Self::Ascendant
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ContentUnlockTier {
    None,
    FavoredContent,
    TrustedContent,
    ReveredContent,
}

impl ContentUnlockTier {
    pub const fn from_score(score: i8) -> Self {
        if score >= UNLOCK_TIER_REVERED_CONTENT {
            Self::ReveredContent
        } else if score >= UNLOCK_TIER_TRUSTED_CONTENT {
            Self::TrustedContent
        } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
            Self::FavoredContent
        } else {
            Self::None
        }
    }
}

/// Result record returned whenever a faction reputation score is adjusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepDelta {
    pub faction: FactionId,
    pub old_score: i8,
    pub new_score: i8,
    pub actual_delta: i8,
    pub old_standing: FactionStanding,
    pub new_standing: FactionStanding,
    pub summary_line: String,
}

impl RepDelta {
    pub fn tier_changed(&self) -> bool {
        self.old_standing != self.new_standing
    }
}

// ====================================================================================================
// Entry #107 Engine-Portable Pure Core (Zero KOTOR II ResRefs or `Runner` Types)
// ====================================================================================================

pub mod core {
    /// Clamps a signed reputation value strictly to `[-100, +100]`.
    #[inline]
    pub const fn clamp_rep_score(val: i16) -> i8 {
        if val < -100 {
            -100
        } else if val > 100 {
            100
        } else {
            val as i8
        }
    }

    /// Applies a signed reputation delta to `current`, returning `(new_score, actual_delta)`.
    #[inline]
    pub const fn apply_rep_delta(current: i8, delta: i8) -> (i8, i8) {
        let next = clamp_rep_score((current as i16) + (delta as i16));
        (next, next - current)
    }

    /// Returns `true` for pre-Telos locked module codes (`001ebo`, `*per`, `*har`).
    pub fn is_pre_telos_module_code(module_lower: &str) -> bool {
        module_lower == "001ebo"
            || module_lower.ends_with("per")
            || module_lower.ends_with("har")
    }

    /// Returns `true` for post-Citadel planetary module codes.
    pub fn is_post_citadel_module_code(module_lower: &str) -> bool {
        matches!(
            module_lower,
            "220tel" | "221tel" | "222tel" | "231tel" | "232tel" | "233tel" | "261tel" | "262tel"
        ) || module_lower.ends_with("nar")
            || module_lower.ends_with("dxn")
            || module_lower.ends_with("ond")
            || module_lower.ends_with("dan")
            || module_lower.ends_with("kor")
            || module_lower.ends_with("nih")
            || module_lower.ends_with("mal")
    }
}

// ====================================================================================================
// Low-Level Signed-i8 Persistence Helpers (`GLOBALVARS.res`)
// ====================================================================================================

/// Encodes a signed reputation score (`-100..=+100`) into its raw `GLOBALVARS.res` `KIND_NUMBER` byte.
#[inline]
pub const fn encode_rep_score(score: i8) -> u8 {
    core::clamp_rep_score(score as i16) as u8
}

/// Decodes a raw `GLOBALVARS.res` `KIND_NUMBER` byte into a clamped signed `i8` (`-100..=+100`).
#[inline]
pub const fn decode_rep_score(raw: u8) -> i8 {
    core::clamp_rep_score((raw as i8) as i16)
}

fn ensure_number_global_img(img: &mut Image, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(img, bytes).is_none() {
        let _ = globals::add(img, bytes, KIND_NUMBER);
    }
}

/// Ensures all 12 `PR_REP_*` globals and shared ledger/dispute slots exist in `img`.
/// Existing values are strictly preserved; newly created slots default to `0` (`0 == Neutral`).
pub fn ensure_globals_img(img: &mut Image) {
    for key in ALL_BRIDGE_GLOBAL_KEYS {
        ensure_number_global_img(img, key);
    }
}

/// Ensures all 12 `PR_REP_*` globals and shared ledger/dispute slots exist in `runner`.
pub fn ensure_globals(runner: &mut Runner) {
    ensure_globals_img(&mut runner.server.globals);
}

/// Reads a raw unsigned `u8` (`KIND_NUMBER`) from `img` (`0` if absent).
pub fn read_raw_u8_img(img: &Image, name: &str) -> u8 {
    let bytes = name.as_bytes();
    if globals::find(img, bytes).is_none() {
        return 0;
    }
    globals::get_value_number(img, bytes).1
}

/// Writes a raw unsigned `u8` (`KIND_NUMBER`) into `img`, creating the slot if absent.
pub fn write_raw_u8_img(img: &mut Image, name: &str, value: u8) {
    ensure_number_global_img(img, name);
    globals::set_value_number(img, name.as_bytes(), value);
}

/// Reads either `KIND_BOOLEAN` (`0`/`1`) or `KIND_NUMBER` (sign-extended `i8`) from `img`.
pub fn read_global_any_img(img: &Image, name: &str) -> i32 {
    let bytes = name.as_bytes();
    let Some(slot) = globals::find(img, bytes) else {
        return 0;
    };
    let (kind, _) = globals::kind_and_index(img, slot);
    match kind {
        KIND_BOOLEAN => globals::get_value_boolean(img, bytes).1,
        KIND_NUMBER => globals::get_value_number(img, bytes).1 as i8 as i32,
        _ => 0,
    }
}

pub fn read_raw_u8(runner: &Runner, name: &str) -> u8 {
    read_raw_u8_img(&runner.server.globals, name)
}

pub fn write_raw_u8(runner: &mut Runner, name: &str, value: u8) {
    write_raw_u8_img(&mut runner.server.globals, name, value);
}

pub fn read_global_any(runner: &Runner, name: &str) -> i32 {
    read_global_any_img(&runner.server.globals, name)
}

/// Reads a faction's signed reputation (`-100..=+100`, `0 == Neutral`) from `img`.
pub fn get_rep_img(img: &Image, faction: FactionId) -> i8 {
    decode_rep_score(read_raw_u8_img(img, faction.global_key()))
}

/// Sets a faction's signed reputation (`-100..=+100`) in `img` and returns the clamped score.
pub fn set_rep_img(img: &mut Image, faction: FactionId, score: i8) -> i8 {
    let clamped = score.clamp(REP_MIN, REP_MAX);
    write_raw_u8_img(img, faction.global_key(), encode_rep_score(clamped));
    clamped
}

/// Reads a faction's signed reputation (`-100..=+100`, `0 == Neutral`) from `runner`.
pub fn get_rep(runner: &Runner, faction: FactionId) -> i8 {
    get_rep_img(&runner.server.globals, faction)
}

/// Sets a faction's signed reputation (`-100..=+100`) in `runner` and returns the clamped score.
pub fn set_rep(runner: &mut Runner, faction: FactionId, score: i8) -> i8 {
    set_rep_img(&mut runner.server.globals, faction, score)
}

/// Returns `true` once G0-T0's Shadow Network is unlocked (G0-T0 recruited in party,
/// `PR_ECON_UNLOCKED > 0`, `PR_GOTO_UNLOCKED > 0`, `LEDGER_B_GOTO_UNLOCKED` set, or
/// `351NAR_Ebon_Released > 0`). Strictly `false` on Telos so G0-T0 never spoils the plot!
pub fn is_goto_unlocked(runner: &Runner) -> bool {
    is_goto_in_party(runner)
        || is_galactic_economy_unlocked(runner)
        || read_raw_u8(runner, GLOBAL_GOTO_UNLOCKED) != 0
        || (read_raw_u8(runner, GLOBAL_REP_APPLIED_B) & LEDGER_B_GOTO_UNLOCKED) != 0
        || read_global_any(runner, "351NAR_Ebon_Released") > 0
}

/// Returns a faction's current qualitative [`FactionStanding`], honoring G0-T0 lock gating.
pub fn get_standing(runner: &Runner, faction: FactionId) -> FactionStanding {
    FactionStanding::from_score(faction, get_rep(runner, faction), is_goto_unlocked(runner))
}

/// Returns a faction's unlocked content tier (`None`, `FavoredContent`, `TrustedContent`, `ReveredContent`).
pub fn content_unlock_tier(runner: &Runner, faction: FactionId) -> ContentUnlockTier {
    if faction.is_shadow_network() && !is_goto_unlocked(runner) {
        return ContentUnlockTier::None;
    }
    ContentUnlockTier::from_score(get_rep(runner, faction))
}

/// Returns `true` for Prologue (`001ebo`), Peragus (`101per..107per`), and Harbinger
/// (`151har..154har`), where the Galactic Faction Reputation system MUST have ZERO impact and
/// emit ZERO popups.
pub fn is_pre_telos_locked_module(module_lower: &str) -> bool {
    core::is_pre_telos_module_code(module_lower)
}

/// Returns `true` for campaign modules strictly past Citadel Station Act 1 (Telos Surface,
/// Polar Academy, Ravager Siege, Nar Shaddaa, Dxun, Onderon, Dantooine, Korriban, Ravager,
/// Malachor V), where the Citadel droid rescue has already occurred in any real playthrough.
pub fn is_post_citadel_module(module_lower: &str) -> bool {
    core::is_post_citadel_module_code(module_lower)
}

/// Returns `true` once the Exile has completed Citadel Station's Replacement Restoration Droid
/// quest (`203TEL_DroidInt_1 >= 4`, i.e. `4` delivered to Chodo Habat or `5` delivered to Jana
/// Lorso) or loaded a post-Citadel save (fallback retail milestones).
pub fn has_completed_citadel_droid_rescue(runner: &Runner) -> bool {
    read_raw_u8(runner, GLOBAL_REP_UNLOCKED) != 0
        || read_global_any(runner, "203TEL_DroidInt_1") >= 4
        || read_global_any(runner, "203TEL_Habat") >= 4
        || read_global_any(runner, "200TEL_Control") > 0
        || read_global_any(runner, "262TEL_Escape_Telos") > 0
        || read_raw_u8(runner, crate::telos_tsf_dispatch::GLOBAL_TSF_HAIL_DONE) != 0
        || read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1) != 0
        || read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2) != 0
        || read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3) != 0
        || is_goto_unlocked(runner)
        || read_global_any(runner, "351NAR_Ebon_Released") > 0
        || read_global_any(runner, "401DXN_Visited") > 0
        || read_global_any(runner, "501OND_Iziz_Visited") > 0
        || read_global_any(runner, "605DAN_Enclave_Open") > 0
}

/// Master activation gate for the Galactic Faction Reputation system:
/// - **Strictly `false`** on Prologue (`001ebo`), Peragus (`101per..107per`), and Harbinger
///   (`151har..154har`) -- ZERO reputation changes and ZERO popups ever.
/// - **Strictly `false`** on pre-Telos `003ebo` and Citadel Station (`201tel..209tel`) prior to
///   delivering the rescued Restoration Droid (`203TEL_DroidInt_1 >= 4`).
/// - **`true`** once `203TEL_DroidInt_1 >= 4` (or `PR_REP_UNLOCKED != 0` / late-save fallback /
///   post-Citadel planet module).
pub fn is_reputation_active(runner: &Runner) -> bool {
    let module = active_module_lower(runner);
    if is_pre_telos_locked_module(&module) {
        return false;
    }
    has_completed_citadel_droid_rescue(runner) || is_post_citadel_module(&module)
}

/// Checks [`is_reputation_active`] and latches `PR_REP_UNLOCKED = 1` the first time it activates.
pub fn try_unlock_reputation(runner: &mut Runner) -> bool {
    if !is_reputation_active(runner) {
        return false;
    }
    if read_raw_u8(runner, GLOBAL_REP_UNLOCKED) == 0 {
        write_raw_u8(runner, GLOBAL_REP_UNLOCKED, 1);
    }
    true
}

/// Returns `true` when `faction` should be visible in a spoiler-free player dossier:
/// - Strictly `false` while reputation is inactive (Peragus / pre-droid-rescue Citadel).
/// - `GotoShadowNetwork` is strictly hidden until `is_goto_unlocked(runner)` is `true`.
/// - Early Telos factions are visible once reputation is active on Telos or standing is non-zero.
/// - Midgame factions remain hidden until non-zero standing is earned.
pub fn is_faction_visible(runner: &Runner, faction: FactionId) -> bool {
    if !is_reputation_active(runner) {
        return false;
    }
    if faction.is_shadow_network() {
        return is_goto_unlocked(runner);
    }
    if get_rep(runner, faction) != 0 {
        return true;
    }
    if faction.is_early_telos_faction() {
        return crate::load::has_arrived_on_telos(runner);
    }
    false
}

/// Formats a pure-ASCII HUD/log reputation line (e.g. `"Reputation Gained: Ithorian Restoration Project (+20 -> Trusted)"`).
pub fn format_rep_notice(
    faction: FactionId,
    actual_delta: i8,
    new_score: i8,
    new_standing: FactionStanding,
    reason: &str,
) -> String {
    let verb = if actual_delta >= 0 {
        "Reputation Gained"
    } else {
        "Reputation Lost"
    };
    let sign = if actual_delta >= 0 { "+" } else { "" };
    if reason.is_empty() {
        format!(
            "{verb}: {} ({sign}{actual_delta}, now {new_score:+} {})",
            faction.display_name(),
            new_standing.label()
        )
    } else {
        format!(
            "{verb}: {} ({sign}{actual_delta}, now {new_score:+} {}) -- {reason}",
            faction.display_name(),
            new_standing.label()
        )
    }
}

/// Applies a signed reputation delta (`-100..=+100`), persists to `GLOBALVARS.res`, pushes a
/// pure-ASCII message-log notification to `runner.server.barks.said`, queues the White/Black Flag
/// HUD popup event (`SUMMARY_EVENT_REP_GAINED` / `SUMMARY_EVENT_REP_LOST`) into
/// `runner.server.summary_events`, and nudges linked `phase_d.rs` Galactic Economy indices.
///
/// Strictly gated by [`try_unlock_reputation`]: returns a zero-delta no-op on Peragus, Harbinger,
/// and Citadel Station prior to delivering the rescued Restoration Droid (`203TEL_DroidInt_1 >= 4`).
///
/// For `GotoShadowNetwork` while locked, latent leverage still banks cleanly in `PR_REP_GOTO`
/// (matching `faction_reputation.rs`), while suppressing spoiler HUD logs & popups until unlock.
fn adjust_rep_inner(
    runner: &mut Runner,
    faction: FactionId,
    delta: i8,
    reason: &str,
    push_econ: bool,
) -> RepDelta {
    ensure_globals(runner);
    let goto_open = is_goto_unlocked(runner);
    let old_score = get_rep(runner, faction);
    let old_standing = FactionStanding::from_score(faction, old_score, goto_open);
    if !try_unlock_reputation(runner) {
        return RepDelta {
            faction,
            old_score,
            new_score: old_score,
            actual_delta: 0,
            old_standing,
            new_standing: old_standing,
            summary_line: String::new(),
        };
    }
    let (new_score, actual_delta) = core::apply_rep_delta(old_score, delta);
    if actual_delta != 0 {
        set_rep(runner, faction, new_score);
    }
    let new_standing = FactionStanding::from_score(faction, new_score, goto_open);
    let summary_line = if actual_delta != 0 {
        format_rep_notice(faction, actual_delta, new_score, new_standing, reason)
    } else {
        String::new()
    };
    if actual_delta != 0 && (!faction.is_shadow_network() || goto_open) {
        runner.server.barks.said.push(Said::Log {
            line: summary_line.as_bytes().to_vec(),
        });
        runner
            .server
            .push_reputation_summary_event(faction.index() as u8, actual_delta > 0);
    }
    if push_econ && actual_delta != 0 {
        push_faction_rep_to_phase_d_economy(runner, faction, actual_delta);
    }
    RepDelta {
        faction,
        old_score,
        new_score,
        actual_delta,
        old_standing,
        new_standing,
        summary_line,
    }
}

pub fn adjust_rep_with_notice(
    runner: &mut Runner,
    faction: FactionId,
    delta: i8,
    reason: &str,
) -> RepDelta {
    adjust_rep_inner(runner, faction, delta, reason, true)
}

/// Applies a signed reputation shift with White/Black Flag HUD popup and log notice WITHOUT
/// echoing back into `phase_d.rs` Galactic Economy (used by `phase_d` space outcomes that
/// already apply their own exact macro-economy deltas, preventing double-counting).
pub fn adjust_rep_no_econ_echo(
    runner: &mut Runner,
    faction: FactionId,
    delta: i8,
    reason: &str,
) -> RepDelta {
    adjust_rep_inner(runner, faction, delta, reason, false)
}

/// Convenience wrapper over [`adjust_rep_with_notice`] with no custom reason suffix.
pub fn adjust_rep(runner: &mut Runner, faction: FactionId, delta: i8) -> RepDelta {
    adjust_rep_with_notice(runner, faction, delta, "")
}

// ====================================================================================================
// Shared Telos Surface Dispute & Court Mediation Rep Appliers (100% Locked with PR_REP_APPLIED_B!)
// ====================================================================================================

/// Records `PR_TEL_DISPUTE_Q1` (`231tel` Restoration Shield Aquifer Diversion) and atomically
/// applies the exact locked reputation deltas + `LEDGER_B_SURFACE_Q1` guard bit so neither
/// `faction_bridge` nor `engine/render/src/faction_reputation.rs` can ever double-award.
pub fn apply_surface_dispute_q1(runner: &mut Runner, outcome: u8) -> Vec<RepDelta> {
    if !matches!(
        outcome,
        DISPUTE_ITHORIAN | DISPUTE_CZERKA | DISPUTE_BALANCED_COMPROMISE
    ) {
        return Vec::new();
    }
    ensure_globals(runner);
    write_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1, outcome);
    let ledger_b = read_raw_u8(runner, GLOBAL_REP_APPLIED_B);
    if (ledger_b & LEDGER_B_SURFACE_Q1) != 0 {
        return Vec::new();
    }
    write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b | LEDGER_B_SURFACE_Q1);
    match outcome {
        DISPUTE_ITHORIAN => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                8,
                "Surface Q1: Shield Aquifer Routed to Ithorians",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -6,
                "Surface Q1: Cut Czerka Salvage Tap",
            ),
        ],
        DISPUTE_CZERKA => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                8,
                "Surface Q1: Shield Tap Diverted to Czerka",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -6,
                "Surface Q1: Drained Ithorian Aquifer",
            ),
        ],
        DISPUTE_BALANCED_COMPROMISE => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                4,
                "Surface Q1: Metered Aquifer Split",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                4,
                "Surface Q1: Metered Salvage Allocation",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                4,
                "Surface Q1: Republic Utility Compliance",
            ),
        ],
        _ => Vec::new(),
    }
}

/// Records `PR_TEL_DISPUTE_Q2` (`233tel` Canyon Salvage & Eco-Zone Boundary Markers) and
/// atomically applies the exact locked deltas + `LEDGER_B_SURFACE_Q2` guard bit.
pub fn apply_surface_dispute_q2(runner: &mut Runner, outcome: u8) -> Vec<RepDelta> {
    if !matches!(
        outcome,
        DISPUTE_ITHORIAN | DISPUTE_CZERKA | DISPUTE_BALANCED_COMPROMISE
    ) {
        return Vec::new();
    }
    ensure_globals(runner);
    write_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2, outcome);
    let ledger_b = read_raw_u8(runner, GLOBAL_REP_APPLIED_B);
    if (ledger_b & LEDGER_B_SURFACE_Q2) != 0 {
        return Vec::new();
    }
    write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b | LEDGER_B_SURFACE_Q2);
    match outcome {
        DISPUTE_ITHORIAN => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                8,
                "Surface Q2: Restored Eco-Zone Markers",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -6,
                "Surface Q2: Dismantled Czerka Claim Beacons",
            ),
        ],
        DISPUTE_CZERKA => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                8,
                "Surface Q2: Secured Canyon Salvage Boundaries",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -6,
                "Surface Q2: Encroached on Restoration Zone",
            ),
        ],
        DISPUTE_BALANCED_COMPROMISE => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                5,
                "Surface Q2: Filed Independent Boundary Audit",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                4,
                "Surface Q2: Enforced Restoration Treaty Lines",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                3,
                "Surface Q2: Protected Core Flora Belt",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                3,
                "Surface Q2: Preserved Legal Salvage Corridor",
            ),
        ],
        _ => Vec::new(),
    }
}

/// Records `PR_TEL_DISPUTE_Q3` (`232tel` Military Sublevel Reclamation Charter) and atomically
/// applies the exact locked deltas + `LEDGER_B_SURFACE_Q3` guard bit.
pub fn apply_surface_dispute_q3(runner: &mut Runner, outcome: u8) -> Vec<RepDelta> {
    if !matches!(
        outcome,
        DISPUTE_ITHORIAN | DISPUTE_CZERKA | DISPUTE_BALANCED_COMPROMISE
    ) {
        return Vec::new();
    }
    ensure_globals(runner);
    write_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3, outcome);
    let ledger_b = read_raw_u8(runner, GLOBAL_REP_APPLIED_B);
    if (ledger_b & LEDGER_B_SURFACE_Q3) != 0 {
        return Vec::new();
    }
    write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b | LEDGER_B_SURFACE_Q3);
    match outcome {
        DISPUTE_ITHORIAN => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                9,
                "Surface Q3: Military Base Charter to Ithorians",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -7,
                "Surface Q3: Denied Czerka Sublevel Salvage",
            ),
        ],
        DISPUTE_CZERKA => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                9,
                "Surface Q3: Military Salvage Rights to Czerka",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -7,
                "Surface Q3: Stripped Sublevel Geo-Stabilizers",
            ),
        ],
        DISPUTE_BALANCED_COMPROMISE => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                6,
                "Surface Q3: Sealed Republic Military Vault",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                5,
                "Surface Q3: Handed Armory Logs to TSF",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                4,
                "Surface Q3: Banked Sublevel Telemetry Leverage",
            ),
        ],
        _ => Vec::new(),
    }
}

/// Records `PR_TEL_COURT_RULING` (Telos Land-Dispute Court Mediation) and atomically applies
/// the exact locked heavy political deltas + `LEDGER_B_COURT_MEDIATION` guard bit.
pub fn apply_court_ruling(runner: &mut Runner, ruling: u8) -> Vec<RepDelta> {
    if !matches!(
        ruling,
        COURT_RULING_ITHORIANS | COURT_RULING_CZERKA | COURT_RULING_THIRD_WAY_COMPROMISE
    ) {
        return Vec::new();
    }
    ensure_globals(runner);
    write_raw_u8(runner, GLOBAL_TEL_COURT_RULING, ruling);
    let ledger_b = read_raw_u8(runner, GLOBAL_REP_APPLIED_B);
    if (ledger_b & LEDGER_B_COURT_MEDIATION) != 0 {
        return Vec::new();
    }
    write_raw_u8(
        runner,
        GLOBAL_REP_APPLIED_B,
        ledger_b | LEDGER_B_COURT_MEDIATION,
    );
    match ruling {
        COURT_RULING_ITHORIANS => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                20,
                "Land Court Mediation: Exclusive Restoration Mandate",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -30,
                "Land Court Mediation: Evicted from Telos Surface",
            ),
        ],
        COURT_RULING_CZERKA => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                20,
                "Land Court Mediation: Corporate Reclamation Charter",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -30,
                "Land Court Mediation: Revoked Ithorian Stewardship",
            ),
        ],
        COURT_RULING_THIRD_WAY_COMPROMISE => vec![
            adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -10,
                "Land Court Compromise: Forced Surface Partition",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -10,
                "Land Court Compromise: Capped Corporate Claims",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                10,
                "Land Court Compromise: Republic Arbitration Authority",
            ),
            adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                10,
                "Land Court Compromise: Covert Charter Brokerage",
            ),
        ],
        _ => Vec::new(),
    }
}

/// Reconciles any already-set `PR_TEL_DISPUTE_Q1..3` / `PR_TEL_COURT_RULING` globals whose
/// corresponding `PR_REP_APPLIED_B` bits have not yet been applied. Strictly idempotent.
pub fn reconcile_surface_disputes_rep(runner: &mut Runner) -> Vec<RepDelta> {
    let mut out = Vec::new();
    let q1 = read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1);
    if q1 != DISPUTE_UNRESOLVED {
        out.extend(apply_surface_dispute_q1(runner, q1));
    }
    let q2 = read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2);
    if q2 != DISPUTE_UNRESOLVED {
        out.extend(apply_surface_dispute_q2(runner, q2));
    }
    let q3 = read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3);
    if q3 != DISPUTE_UNRESOLVED {
        out.extend(apply_surface_dispute_q3(runner, q3));
    }
    let court = read_raw_u8(runner, GLOBAL_TEL_COURT_RULING);
    if court != COURT_PENDING {
        out.extend(apply_court_ruling(runner, court));
    }
    out
}

// ====================================================================================================
// Bidirectional Sync with `phase_d.rs` Galactic Economy & Sim Expansion Events
// ====================================================================================================

fn clamp_econ_u8(cur: u8, delta: i16) -> u8 {
    (i16::from(cur) + delta).clamp(0, 100) as u8
}

/// Nudges `phase_d.rs` Galactic Economy metrics (`PR_REP_STAB`, `PR_ECON_REP`, `PR_ECON_EXC`,
/// `PR_ECON_HUT`, `PR_ECON_MND`) proportionally whenever a sim-side faction reputation changes.
///
/// Only writes once `phase_d::ensure_globals` has initialized the economy (`PR_ECON_INIT != 0`)
/// so early saves never prematurely flip `PR_ECON_INIT` before `phase_d` initializes baselines.
pub fn push_faction_rep_to_phase_d_economy(runner: &mut Runner, faction: FactionId, delta: i8) {
    if delta == 0 || read_raw_u8(runner, GLOBAL_ECON_INIT) == 0 {
        return;
    }
    // Conservative half-scale nudge (at least +/-1 when |delta| >= 2) so faction moves visibly
    // reinforce the galactic economy without eclipsing space-combat sorties.
    let step = i16::from(delta) / 2;
    if step == 0 {
        return;
    }
    let stab_step = (step / 2).clamp(-8, 8);
    let econ = galactic_economy(runner);
    match faction {
        FactionId::Republic => {
            crate::phase_d::set_global(
                runner,
                GLOBAL_ECON_REPUBLIC,
                clamp_econ_u8(econ.republic, step),
            );
            if stab_step != 0 {
                crate::phase_d::set_global(
                    runner,
                    GLOBAL_REP_STABILITY,
                    clamp_econ_u8(econ.republic_stability, stab_step),
                );
            }
        }
        FactionId::Tsf | FactionId::Ithorians => {
            if stab_step != 0 {
                crate::phase_d::set_global(
                    runner,
                    GLOBAL_REP_STABILITY,
                    clamp_econ_u8(econ.republic_stability, stab_step),
                );
            }
        }
        FactionId::Exchange => {
            crate::phase_d::set_global(
                runner,
                GLOBAL_ECON_EXCHANGE,
                clamp_econ_u8(econ.exchange, step),
            );
        }
        FactionId::Hutts => {
            crate::phase_d::set_global(runner, GLOBAL_ECON_HUTT, clamp_econ_u8(econ.hutt, step));
        }
        FactionId::Mandalorians => {
            crate::phase_d::set_global(
                runner,
                GLOBAL_ECON_MANDO,
                clamp_econ_u8(econ.mandalorian, step),
            );
        }
        FactionId::GotoShadowNetwork => {
            if stab_step != 0 {
                crate::phase_d::set_global(
                    runner,
                    GLOBAL_REP_STABILITY,
                    clamp_econ_u8(econ.republic_stability, stab_step),
                );
            }
        }
        FactionId::Czerka
        | FactionId::OnderonRoyalists
        | FactionId::OnderonSeparatists
        | FactionId::NarShaddaaRefugees
        | FactionId::Serroco => {}
    }
}

/// Pulls `phase_d.rs` Galactic Economy & G0-T0 Stabilization milestones (`PR_REP_STAB`,
/// `PR_ECON_REP/EXC/HUT/MND`, `PR_G0T0_STAB`) into the 12-faction reputation ledger idempotently
/// via `PR_REP_ECON_SYNC`. Also mirrors `PR_ECON_UNLOCKED` -> `PR_GOTO_UNLOCKED` once G0-T0 joins.
pub fn sync_phase_d_economy_to_factions(runner: &mut Runner) -> Vec<RepDelta> {
    ensure_globals(runner);
    let mut out = Vec::new();
    if is_goto_unlocked(runner) && read_raw_u8(runner, GLOBAL_GOTO_UNLOCKED) == 0 {
        write_raw_u8(runner, GLOBAL_GOTO_UNLOCKED, 1);
    }
    if read_raw_u8(runner, GLOBAL_ECON_INIT) == 0 {
        return out;
    }
    let econ = galactic_economy(runner);
    let goto_tier = read_raw_u8(runner, GLOBAL_GOTO_STAB_TIER);
    let mut mask = read_raw_u8(runner, GLOBAL_REP_ECON_SYNC);

    if econ.republic_stability >= 65 && (mask & ECON_SYNC_STAB_65) == 0 {
        mask |= ECON_SYNC_STAB_65;
        write_raw_u8(runner, GLOBAL_REP_ECON_SYNC, mask);
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::Republic,
            6,
            "Galactic Economy Stabilized (65%+)",
        ));
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::Tsf,
            4,
            "Telos Trade Lanes Stabilized",
        ));
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::GotoShadowNetwork,
            6,
            "G0-T0 Stabilization Threshold Met",
        ));
    }
    if econ.republic_stability >= 85 && (mask & ECON_SYNC_STAB_85) == 0 {
        mask |= ECON_SYNC_STAB_85;
        write_raw_u8(runner, GLOBAL_REP_ECON_SYNC, mask);
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::Republic,
            8,
            "Galactic Economic Revival (85%+)",
        ));
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::GotoShadowNetwork,
            8,
            "G0-T0 Sector Stabilization Tier 2",
        ));
    }
    for (tier, bit, label) in [
        (1u8, ECON_SYNC_GOTO_T1, "G0-T0 Stabilization Dividend Tier 1"),
        (2u8, ECON_SYNC_GOTO_T2, "G0-T0 Stabilization Dividend Tier 2"),
        (3u8, ECON_SYNC_GOTO_T3, "G0-T0 Stabilization Dividend Tier 3"),
    ] {
        if goto_tier >= tier && (mask & bit) == 0 {
            mask |= bit;
            write_raw_u8(runner, GLOBAL_REP_ECON_SYNC, mask);
            out.push(adjust_rep_no_econ_echo(
                runner,
                FactionId::GotoShadowNetwork,
                5,
                label,
            ));
        }
    }
    if econ.republic >= 60 && (mask & ECON_SYNC_REP_60) == 0 {
        mask |= ECON_SYNC_REP_60;
        write_raw_u8(runner, GLOBAL_REP_ECON_SYNC, mask);
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::Republic,
            5,
            "Republic Hyperlane Superiority",
        ));
    }
    if econ.hutt >= 60 && (mask & ECON_SYNC_HUTT_60) == 0 {
        mask |= ECON_SYNC_HUTT_60;
        write_raw_u8(runner, GLOBAL_REP_ECON_SYNC, mask);
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::Hutts,
            5,
            "Hutt Cartel Shipping Dominance",
        ));
    }
    if econ.mandalorian >= 50 && (mask & ECON_SYNC_MANDO_50) == 0 {
        mask |= ECON_SYNC_MANDO_50;
        write_raw_u8(runner, GLOBAL_REP_ECON_SYNC, mask);
        out.push(adjust_rep_no_econ_echo(
            runner,
            FactionId::Mandalorians,
            5,
            "Mandalorian Frontier Fleet Ascendancy",
        ));
    }
    out
}

/// Idempotently syncs Project Redemption's `engine/sim` expansion milestones (`PR_TSF_AMBUSH`,
/// `PR_OND_DIP_END`, `PR_203_THGD_DS`) into the shared signed-`i8` 12-faction ledger via
/// `PR_REP_BRG_MASK` (zero overlap with `PR_REP_APPLIED_A/B/C`).
pub fn sync_sim_expansion_events(runner: &mut Runner) -> Vec<RepDelta> {
    ensure_globals(runner);
    let mut out = Vec::new();
    let mut mask = read_raw_u8(runner, GLOBAL_REP_BRG_MASK);

    // 1. Telos Asteroid Belt TSF Exchange Ambush (`telos_ambush.rs` / `PR_TSF_AMBUSH`).
    let ambush = read_raw_u8(runner, GLOBAL_TSF_AMBUSH);
    if (mask & LEDGER_SIM_TSF_AMBUSH) == 0
        && matches!(
            ambush,
            AMBUSH_TSF_ESCORT
                | AMBUSH_DARK_PLUNDER
                | AMBUSH_LIGHT_FLEE
                | AMBUSH_UNDIVIDED_LAWGIVER
                | AMBUSH_UNDIVIDED_FLAWED
        )
    {
        mask |= LEDGER_SIM_TSF_AMBUSH;
        write_raw_u8(runner, GLOBAL_REP_BRG_MASK, mask);
        match ambush {
            AMBUSH_TSF_ESCORT => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    12,
                    "Telos Ambush: Escorted Disarmed Smugglers to TSF",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Telos Ambush: Secured Asteroid Supply Lane",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -12,
                    "Telos Ambush: Seized Exchange Convoy",
                ));
            }
            AMBUSH_DARK_PLUNDER => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    -18,
                    "Telos Ambush: Destroyed Convoy & Plundered Contraband",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -15,
                    "Telos Ambush: Slaughtered Exchange Convoy Crews",
                ));
            }
            AMBUSH_LIGHT_FLEE => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    5,
                    "Telos Ambush: Broke Smuggling Convoy",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -5,
                    "Telos Ambush: Disrupted Exchange Route",
                ));
            }
            AMBUSH_UNDIVIDED_LAWGIVER => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    12,
                    "Telos Ambush: Force-Sight Lawgiver Tribunal",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    8,
                    "Telos Ambush: Upheld Citadel Security Code",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -12,
                    "Telos Ambush: Purged Exchange Smuggling Cell",
                ));
            }
            AMBUSH_UNDIVIDED_FLAWED => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    4,
                    "Telos Ambush: Summary Frigate Tribunal",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -12,
                    "Telos Ambush: Neutralized Exchange Frigate",
                ));
            }
            _ => {}
        }
    }

    // 2. Onderon Ecological Charter (`onderon_diplomat.rs` / `PR_OND_DIP_END`).
    let charter = read_raw_u8(runner, GLOBAL_OND_DIP_END);
    if (mask & LEDGER_SIM_OND_CHARTER) == 0 && charter != 0 {
        mask |= LEDGER_SIM_OND_CHARTER;
        write_raw_u8(runner, GLOBAL_REP_BRG_MASK, mask);
        match charter {
            OND_END_LIGHT => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    10,
                    "Restored Queen Talia's Ecological Charter",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Protected Telos-Onderon Senate Charter",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    -6,
                    "Exposed Czerka Tariff Forgery",
                ));
            }
            OND_END_NEUTRAL => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    5,
                    "Counter-Amended Iziz Ecological Charter",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    5,
                    "Averted Coruscant Charter Scandal",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    4,
                    "Banked Czerka-Iziz Blackmail Leverage",
                ));
            }
            OND_END_DARK => {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    10,
                    "Brokered Vaklu's Forged Charter Riders",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Czerka,
                    6,
                    "Locked Czerka Charter Exclusivity",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    -10,
                    "Compromised Queen Talia's Delegation",
                ));
            }
            _ => {}
        }
    }

    // 3. Citadel Residential 082 East Exchange door guards (`phase_b.rs` / `PR_203_THGD_DS`).
    let thugs_killed = read_raw_u8(runner, GLOBAL_203_THUG_DS) & 0x0F;
    let already_counted = (mask >> LEDGER_SIM_THUG_SHIFT) & 0x0F;
    let newly_killed = thugs_killed & !already_counted;
    if newly_killed != 0 {
        mask |= newly_killed << LEDGER_SIM_THUG_SHIFT;
        write_raw_u8(runner, GLOBAL_REP_BRG_MASK, mask);
        let count = newly_killed.count_ones() as i8;
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Exchange,
            -3 * count,
            "Killed Exchange Residential Door Guards",
        ));
    }

    out
}

/// Bug-fixed, strictly idempotent evaluator for retail KOTOR II faction reputation globals across
/// `PR_REP_CIT_EX`, `PR_REP_APPLIED_A`, `PR_REP_APPLIED_B` (bits 0, 1, 6, 7), and `PR_REP_APPLIED_C`.
///
/// Shares exact bit positions on `PR_REP_APPLIED_A/B/C` with `7b4daae5`'s `faction_reputation.rs`
/// so neither side can ever double-grant, while fixing all 3 verified retail-global bugs:
/// 1. `203TEL_Czerka_Attack == 1` is Czerka raiding `204tel` on the ITHORIAN path (never Czerka!).
/// 2. `202TEL_Batono == 14` (`203lorso.dlg:R061`) is Jana Lorso's betrayal branch (never TSF!).
/// 3. `200TEL_Smuggling == 11` (`samhan.dlg:E085`) is surviving the TSF dock raid with Samhan!
pub fn sync_retail_reputation_ledgers(runner: &mut Runner) -> Vec<RepDelta> {
    if !try_unlock_reputation(runner) {
        return Vec::new();
    }
    let mut out = Vec::new();

    // --- 1. Extra Citadel Station Retail Hooks (`PR_REP_CIT_EX`) ------------------------------------
    let mut cit_ex = read_raw_u8(runner, GLOBAL_REP_CIT_EX);
    let droid_int = read_global_any(runner, "203TEL_DroidInt_1");
    if (cit_ex & CIT_EX_RESTDROID) == 0 && (droid_int == 4 || droid_int == 5) {
        cit_ex |= CIT_EX_RESTDROID;
        write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
        if droid_int == 4 {
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                8,
                "Delivered Replacement Restoration Droid to Chodo Habat",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -6,
                "Denied Czerka the Restoration Droid",
            ));
        } else {
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                8,
                "Delivered Replacement Restoration Droid to Jana Lorso",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -8,
                "Diverted Restoration Droid to Czerka",
            ));
        }
    }
    if (cit_ex & CIT_EX_CZERKAMAIN) == 0 && read_global_any(runner, "200TEL_B4D4_T1N1") >= 1 {
        cit_ex |= CIT_EX_CZERKAMAIN;
        write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Ithorians,
            8,
            "Delivered Czerka Mainframe Proof via B-4D4",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Czerka,
            -8,
            "Breached Czerka Corporate Mainframe",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Tsf,
            4,
            "Exposed Czerka Illegal Contract Evidence",
        ));
    }
    if (cit_ex & CIT_EX_FALT) == 0 && read_global_any(runner, "200TEL_Falt_Arrest") == 5 {
        cit_ex |= CIT_EX_FALT;
        write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Czerka,
            6,
            "Turned Corrun Falt Over to Jana Lorso",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Ithorians,
            -4,
            "Cut Off Ithorian Inside Informant",
        ));
    }
    if (cit_ex & CIT_EX_MERC_ATTACK) == 0 && read_global_any(runner, "203TEL_Merc_Attack") >= 3 {
        cit_ex |= CIT_EX_MERC_ATTACK;
        write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Czerka,
            8,
            "Defended Czerka Offices from Mercenary Raid",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Ithorians,
            -4,
            "Secured Czerka Citadel Operations",
        ));
    }
    let sting_val = read_global_any(runner, "200TEL_Sting");
    let samhan_gone = read_global_any(runner, "202TEL_Samhan_Gone") != 0;
    // Only apply real Samhan smuggling thefts when NOT on Grenn's sting/bust path (`Sting 8..=15` or `Samhan_Gone`).
    if !samhan_gone && !(8..=15).contains(&sting_val) {
        if (cit_ex & CIT_EX_SMUGGLE_M1) == 0 && read_global_any(runner, "200TEL_SmugglingM1") == 3 {
            cit_ex |= CIT_EX_SMUGGLE_M1;
            write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -5,
                "Smuggled Stolen Bachaani Plant for Samhan Dobo",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                3,
                "Supplied Black-Market Contraband to Samhan Dobo",
            ));
        }
        if (cit_ex & CIT_EX_SMUGGLE_M2) == 0 && read_global_any(runner, "200TEL_SmugglingM2") == 3 {
            cit_ex |= CIT_EX_SMUGGLE_M2;
            write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -5,
                "Smuggled Ithorian Prototype Shield for Samhan Dobo",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                3,
                "Supplied Prototype Hardware to Samhan Dobo",
            ));
        }
        if (cit_ex & CIT_EX_SMUGGLE_M3) == 0 && read_global_any(runner, "200TEL_SmugglingM3") == 3 {
            cit_ex |= CIT_EX_SMUGGLE_M3;
            write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -4,
                "Diverted Citadel Medical Supplies for Samhan Dobo",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                3,
                "Supplied Stolen Medical Crate to Samhan Dobo",
            ));
        }
    }
    if (cit_ex & CIT_EX_BATUREM) == 0 && read_global_any(runner, "202TEL_BatuRem") >= 4 {
        cit_ex |= CIT_EX_BATUREM;
        write_raw_u8(runner, GLOBAL_REP_CIT_EX, cit_ex);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Tsf,
            5,
            "Delivered False Batu Rem Docking Lead to Lt. Grenn",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Exchange,
            -3,
            "Exposed Assassin Impostor Trail on Citadel Station",
        ));
    }

    // --- 2. Shared Citadel Ledger A (`PR_REP_APPLIED_A`) --------------------------------------------
    let mut ledger_a = read_raw_u8(runner, GLOBAL_REP_APPLIED_A);
    if (ledger_a & LEDGER_A_BOUNTY_KILLERS) == 0
        && (read_global_any(runner, "202TEL_Bounty_Killers") >= 6
            || read_global_any(runner, "200TEL_Killers_Dead") >= 2)
    {
        ledger_a |= LEDGER_A_BOUNTY_KILLERS;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Tsf,
            10,
            "Resolved TSF Bounty: Escaped Criminals",
        ));
    }
    let batono = read_global_any(runner, "202TEL_Batono");
    let batono_lorso = read_global_any(runner, "203TEL_Batono_Lorso") != 0;
    let batono_grenn = read_global_any(runner, "202TEL_Batono_Grenn") != 0;
    if (ledger_a & (LEDGER_A_BATONO_TSF | LEDGER_A_BATONO_LORSO)) == 0 {
        if batono_lorso || batono == 14 {
            ledger_a |= LEDGER_A_BATONO_LORSO;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                8,
                "Delivered Batono to Jana Lorso",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -8,
                "Undermined TSF Witness Protection for Batono",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -4,
                "Silenced Key Czerka Whistleblower Batono",
            ));
        } else if batono_grenn || (10..=13).contains(&batono) {
            ledger_a |= LEDGER_A_BATONO_TSF;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                10,
                "Escorted Batono Safely to TSF Custody",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                4,
                "Protected Czerka Corruption Witness",
            ));
        }
    }
    let samhan_gone = read_global_any(runner, "202TEL_Samhan_Gone") != 0;
    let smuggling = read_global_any(runner, "200TEL_Smuggling");
    if (ledger_a & (LEDGER_A_SAMHAN_BUSTED | LEDGER_A_SAMHAN_HELPED)) == 0 {
        if samhan_gone || (9..=15).contains(&sting_val) {
            ledger_a |= LEDGER_A_SAMHAN_BUSTED;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                12,
                "Dismantled Samhan Dobo's Smuggling Sting",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                -15,
                "Busted Citadel Exchange Black-Market Fence",
            ));
        } else if (9..=11).contains(&smuggling) || sting_val == 20 {
            ledger_a |= LEDGER_A_SAMHAN_HELPED;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                14,
                "Completed Samhan Dobo's Citadel Smuggling Ring",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -10,
                "Defied TSF Anti-Smuggling Interdiction",
            ));
        }
    }
    let slusk_dead = read_global_any(runner, "203TEL_Slusk_Dead") != 0;
    let luxa_dead = read_global_any(runner, "207TEL_Destroy_Luxa") != 0;
    let exch_choice = read_global_any(runner, "203TEL_ExchangeChoice");
    if slusk_dead && luxa_dead && (ledger_a & LEDGER_A_EXCHANGE_BOTH_DEAD) == 0 {
        let had_sided = (ledger_a & LEDGER_A_EXCHANGE_SIDED) != 0;
        ledger_a |= LEDGER_A_EXCHANGE_BOTH_DEAD;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
        let exch_delta = if had_sided { -40 } else { -25 };
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Exchange,
            exch_delta,
            "Eliminated Both Loppak Slusk and Luxa on Citadel Station",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Tsf,
            6,
            "Decapitated Citadel Exchange Leadership",
        ));
    } else if (ledger_a & (LEDGER_A_EXCHANGE_SIDED | LEDGER_A_EXCHANGE_BOTH_DEAD)) == 0
        && ((slusk_dead ^ luxa_dead) || exch_choice > 0)
    {
        ledger_a |= LEDGER_A_EXCHANGE_SIDED;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Exchange,
            15,
            "Brokered Exchange Leadership Succession on Citadel Station",
        ));
    }
    if (ledger_a & LEDGER_A_FUEL_VOGGA) == 0
        && (read_global_any(runner, "200TEL_Fuel") >= 4
            || read_global_any(runner, "351NAR_Fuel_Shipment") > 0)
    {
        ledger_a |= LEDGER_A_FUEL_VOGGA;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_A, ledger_a);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Hutts,
            10,
            "Opened Vogga's Sleyheron Fuel Corridor to Telos",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Tsf,
            10,
            "Secured Citadel Station Fuel Reserves",
        ));
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Republic,
            10,
            "Stabilized Telos Restoration Project Fuel Supply",
        ));
    }

    // --- 3. Shared Citadel / Polar Ledger B (`PR_REP_APPLIED_B` bits 0, 1, 6, 7) --------------------
    let mut ledger_b = read_raw_u8(runner, GLOBAL_REP_APPLIED_B);
    if (ledger_b & (LEDGER_B_CITADEL_ITHORIAN | LEDGER_B_CITADEL_CZERKA)) == 0 {
        let ctrl = read_global_any(runner, "200TEL_Control");
        let ithorian_win = ctrl == 1
            || read_global_any(runner, "204TEL_Mercs_Dead") >= 3
            || read_global_any(runner, "203TEL_Czerka_Attack") >= 2
            || read_global_any(runner, "203TEL_Habat") >= 11;
        let czerka_win = ctrl == 2 || read_global_any(runner, "200TEL_CzerkaM_Exch") >= 23;
        if ithorian_win {
            ledger_b |= LEDGER_B_CITADEL_ITHORIAN;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                15,
                "Defended Chodo Habat and Secured Ithorian Restoration Control",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -10,
                "Thwarted Czerka Takeover of Citadel Restoration",
            ));
        } else if czerka_win {
            ledger_b |= LEDGER_B_CITADEL_CZERKA;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                15,
                "Secured Czerka Corporate Control of Telos Restoration",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -15,
                "Ousted Ithorians from Citadel Station Contract",
            ));
        }
    }
    if (ledger_b & LEDGER_B_GOTO_UNLOCKED) == 0 && is_goto_unlocked(runner) {
        ledger_b |= LEDGER_B_GOTO_UNLOCKED;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b);
    }
    if (ledger_b & LEDGER_B_ATRIS_CONFRONTED) == 0
        && read_global_any(runner, "262TEL_Escape_Telos") >= 1
    {
        ledger_b |= LEDGER_B_ATRIS_CONFRONTED;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_B, ledger_b);
    }

    // --- 4. Shared Midgame Retail Ledger C (`PR_REP_APPLIED_C`) -------------------------------------
    let mut ledger_c = read_raw_u8(runner, GLOBAL_REP_APPLIED_C);
    if (ledger_c & LEDGER_C_NS_REFUGEES) == 0 {
        let favor = read_global_any(runner, "302NAR_Refugee_Favor");
        let despair = read_global_any(runner, "302NAR_RefugeeDespair");
        if favor >= 2 {
            ledger_c |= LEDGER_C_NS_REFUGEES;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::NarShaddaaRefugees,
                20,
                "Protected the Nar Shaddaa Refugee Sector",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                -8,
                "Broke Saquesh's Extortion Ring",
            ));
        } else if despair >= 2 {
            ledger_c |= LEDGER_C_NS_REFUGEES;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::NarShaddaaRefugees,
                -20,
                "Crushed the Nar Shaddaa Refugees",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                10,
                "Enforced Exchange Rule in the Refugee Quad",
            ));
        }
    }
    if (ledger_c & LEDGER_C_NS_SERROCO) == 0 {
        let serroco = read_global_any(runner, "302NAR_Serroco");
        if serroco >= 2 {
            ledger_c |= LEDGER_C_NS_SERROCO;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            if serroco == 2 {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    18,
                    "Earned the Serroco Veterans' Respect",
                ));
            } else {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    -20,
                    "Shattered the Serroco Warband",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    8,
                    "Removed Serroco Threat to Refugees",
                ));
            }
        }
    }
    if (ledger_c & LEDGER_C_NS_EXCHANGE) == 0 {
        let exch_favor = read_global_any(runner, "300NAR_Exchange_Favor");
        if exch_favor >= 3 {
            ledger_c |= LEDGER_C_NS_EXCHANGE;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                16,
                "Elevated Standing Across Nar Shaddaa Exchange",
            ));
        } else if exch_favor <= -3 {
            ledger_c |= LEDGER_C_NS_EXCHANGE;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                -18,
                "Marked for Elimination by Nar Shaddaa Exchange",
            ));
        }
    }
    if (ledger_c & LEDGER_C_NS_HUTTS) == 0 {
        let goto_hutts = read_global_any(runner, "000_Goto_Hutts");
        let vogga_asleep = read_global_any(runner, "303NAR_Vogga_Asleep") != 0;
        if goto_hutts > 0 {
            ledger_c |= LEDGER_C_NS_HUTTS;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Hutts,
                12,
                "Negotiated Hutt Cartel Transit Accord",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                8,
                "Integrated Cartel Lanes into Shadow Network",
            ));
        } else if vogga_asleep {
            ledger_c |= LEDGER_C_NS_HUTTS;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Hutts,
                -12,
                "Raided Vogga the Hutt's Vault",
            ));
        }
    }
    if (ledger_c & LEDGER_C_ONDERON_WAR) == 0 {
        let civil_war = read_global_any(runner, "500OND_Civil_War");
        let dark_iziz = read_global_any(runner, "500OND_DarkSide_Iziz") > 0;
        if civil_war >= 2 || dark_iziz {
            ledger_c |= LEDGER_C_ONDERON_WAR;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            if dark_iziz {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    35,
                    "Installed General Vaklu on Onderon's Throne",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    -40,
                    "Overthrew Queen Talia's Royalist Court",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    -15,
                    "Severed Onderon from the Republic",
                ));
            } else {
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    35,
                    "Defended Queen Talia and Iziz Palace",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    -40,
                    "Crushed General Vaklu's Coup",
                ));
                out.push(adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    15,
                    "Kept Onderon Loyal to the Republic",
                ));
            }
        }
    }
    if (ledger_c & LEDGER_C_DXUN_MANDOS) == 0 && read_global_any(runner, "411DXN_Complete") > 0 {
        ledger_c |= LEDGER_C_DXUN_MANDOS;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
        out.push(adjust_rep_with_notice(
            runner,
            FactionId::Mandalorians,
            28,
            "Earned Clan Ordo's War-Oath on Dxun",
        ));
    }
    if (ledger_c & LEDGER_C_DANTOOINE_KHOONDA) == 0 && read_global_any(runner, "602DAN_End") > 0 {
        ledger_c |= LEDGER_C_DANTOOINE_KHOONDA;
        write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
        if read_global_any(runner, "602DAN_Redeem_Bad") > 0 {
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -12,
                "Delivered Khoonda to Azkul's Mercenaries",
            ));
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                10,
                "Expanded Outer Rim Mercenary Leverage",
            ));
        } else {
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                18,
                "Defended Khoonda and Dantooine's Militia",
            ));
        }
    }
    if (ledger_c & LEDGER_C_GOTO_STABILIZATION) == 0 && is_goto_unlocked(runner) {
        let paid = read_global_any(runner, "000_Goto_Paid")
            + read_global_any(runner, "000_Goto_Paid_Dan")
            + read_global_any(runner, "000_Goto_Paid_Ond");
        if paid >= 2 {
            ledger_c |= LEDGER_C_GOTO_STABILIZATION;
            write_raw_u8(runner, GLOBAL_REP_APPLIED_C, ledger_c);
            out.push(adjust_rep_with_notice(
                runner,
                FactionId::GotoShadowNetwork,
                18,
                "Stabilized Key Sectors for G0-T0's Network",
            ));
        }
    }

    out
}

/// Strictly idempotent reputation evaluator for custom Project Redemption quests (`PR_REP_CUST_A`:
/// IGBC Space Piracy, GenoHaradan Batu Rem Clone, Nar Shaddaa Pickpocket, Onderon Bith Musician,
/// UFC Circuit Belts) and the 8 non-ambush Space Combat sorties (`PR_REP_CUST_B`).
pub fn sync_custom_quests_rep(runner: &mut Runner) -> Vec<RepDelta> {
    if !try_unlock_reputation(runner) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cust_a = read_raw_u8(runner, GLOBAL_REP_CUST_A);

    // 1. Space Piracy / IGBC Shell Account 47 (`phase_b.rs` / `PR_PIR_STAGE`)
    if (cust_a & CUST_A_PIRACY) == 0 {
        let st = read_raw_u8(runner, GLOBAL_PIR_STAGE);
        if matches!(st, PIR_DONE_LIGHT | PIR_DONE_DARK | PIR_DONE_UNDIVIDED) {
            cust_a |= CUST_A_PIRACY;
            write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
            match st {
                PIR_DONE_LIGHT => {
                    out.push(adjust_rep_with_notice(runner, FactionId::Tsf, 10, "Delivered IGBC Shell 47 Ledger to Inspector Varek"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Republic, 8, "Triggered Senate Anti-Piracy Indictment"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Exchange, -8, "Exposed Exchange Piracy Brokers"));
                }
                PIR_DONE_DARK => {
                    out.push(adjust_rep_with_notice(runner, FactionId::Exchange, 10, "Sold IGBC Blackmail Ledger to Broker Zorla"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Tsf, -8, "Sabotaged TSF Space-Piracy Case"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Republic, -6, "Buried Republic Shipping-Lane Audit"));
                }
                PIR_DONE_UNDIVIDED => {
                    out.push(adjust_rep_with_notice(runner, FactionId::Republic, 6, "Broadcast IGBC Piracy Audit Across HoloNet"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Tsf, 5, "Forced Public IGBC Shell Account Disclosure"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Exchange, -6, "Burned Exchange Shell Accounts Publicly"));
                    out.push(adjust_rep_with_notice(runner, FactionId::GotoShadowNetwork, 6, "Leveraged Anonymous HoloNet Disclosure"));
                }
                _ => {}
            }
        }
    }

    // 2. GenoHaradan Batu Rem Clone (`phase_b.rs` / `PR_GH_STATE`)
    if (cust_a & CUST_A_GENOHARADAN) == 0 {
        let gh = read_raw_u8(runner, GLOBAL_GH_STATE);
        if matches!(gh, GH_LIGHT | GH_DARK | GH_UNDIVIDED) {
            cust_a |= CUST_A_GENOHARADAN;
            write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
            match gh {
                GH_LIGHT => {
                    out.push(adjust_rep_with_notice(runner, FactionId::Tsf, 6, "Dismantled GenoHaradan Clone Cell on Nar Shaddaa"));
                    out.push(adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, 5, "Freed Batu Rem Clone from Syndicate Docks"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Republic, 4, "Exposed Guild Impostor Program"));
                }
                GH_DARK => {
                    out.push(adjust_rep_with_notice(runner, FactionId::Exchange, 6, "Executed GenoHaradan Dock Contract"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Tsf, -5, "Erased TSF Assassin Impostor Witness"));
                    out.push(adjust_rep_with_notice(runner, FactionId::GotoShadowNetwork, 5, "Captured Silent Guild Leverage"));
                }
                GH_UNDIVIDED => {
                    out.push(adjust_rep_with_notice(runner, FactionId::Tsf, 5, "Seized GenoHaradan Clone Pod Telemetry"));
                    out.push(adjust_rep_with_notice(runner, FactionId::GotoShadowNetwork, 8, "Secured Bloodless Guild Withdrawal"));
                }
                _ => {}
            }
        }
    }

    // 3. Nar Shaddaa Bazaar Pickpocket Pikk (`phase_a.rs` / `PR_NAR_PICKPOCK`)
    if (cust_a & CUST_A_PICKPOCKET) == 0 {
        let pp = read_raw_u8(runner, GLOBAL_NAR_PICKPOCK);
        if matches!(pp, PICKPOCK_LIGHT | PICKPOCK_DARK | PICKPOCK_UNDIVIDED) {
            cust_a |= CUST_A_PICKPOCKET;
            write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
            match pp {
                PICKPOCK_LIGHT => {
                    out.push(adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, 6, "Helped Bazaar Orphan Pikk Off the Streets"));
                }
                PICKPOCK_DARK => {
                    out.push(adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, -8, "Brutalized Refugee Child Pickpocket"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Exchange, 4, "Enforced Harsh Street Tribute on Nar Shaddaa"));
                }
                PICKPOCK_UNDIVIDED => {
                    out.push(adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, 4, "Restored Bazaar Order Without Cruelty"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Republic, 3, "Upheld Lawful Restitution on Nar Shaddaa"));
                }
                _ => {}
            }
        }
    }

    // 4. Onderon Bith Musician Nilo Fizz (`phase_b.rs` / `PR_OND_MUS`)
    if (cust_a & CUST_A_OND_MUSICIAN) == 0 {
        let mus = read_raw_u8(runner, GLOBAL_OND_MUS);
        if matches!(mus, MUS_LIGHT | MUS_DARK | MUS_UNDIVIDED) {
            cust_a |= CUST_A_OND_MUSICIAN;
            write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
            match mus {
                MUS_LIGHT => {
                    out.push(adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, 3, "Helped Iziz Musician Nilo Fizz Rebuild His Family"));
                    out.push(adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, 3, "Word of Compassion Reached Displaced Families"));
                }
                MUS_DARK => {
                    out.push(adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, -4, "Exploited Destitute Iziz Cantina Performer"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Exchange, 3, "Fed Spice Trade in Iziz Cantina"));
                }
                MUS_UNDIVIDED => {
                    out.push(adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, 3, "Structured Disciplined Family Escrow in Iziz"));
                    out.push(adjust_rep_with_notice(runner, FactionId::Republic, 3, "Backed Fair Civic Restitution on Onderon"));
                }
                _ => {}
            }
        }
    }

    // 5. Galactic Unarmed Fighting Circuit Belts (`phase_a.rs` / `PR_UFC_*`)
    if (cust_a & CUST_A_UFC_TELOS) == 0 && read_raw_u8(runner, GLOBAL_UFC_TEL) >= 4 {
        cust_a |= CUST_A_UFC_TELOS;
        write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
        out.push(adjust_rep_with_notice(runner, FactionId::Exchange, 4, "Claimed Telos Cantina Ring Belt"));
        out.push(adjust_rep_with_notice(runner, FactionId::Tsf, 3, "Defeated Telos Underground Pit Champions"));
    }
    if (cust_a & CUST_A_UFC_DANTOOINE) == 0 && read_raw_u8(runner, GLOBAL_UFC_DAN) >= 1 {
        cust_a |= CUST_A_UFC_DANTOOINE;
        write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
        out.push(adjust_rep_with_notice(runner, FactionId::Republic, 4, "Bestowed Khoonda Qualifier Victory over Sera Vane"));
    }
    if (cust_a & CUST_A_UFC_ONDERON) == 0 && read_raw_u8(runner, GLOBAL_UFC_OND) >= 1 {
        cust_a |= CUST_A_UFC_ONDERON;
        write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
        out.push(adjust_rep_with_notice(runner, FactionId::Mandalorians, 4, "Defeated Iziz Qualifier Krag in Single Combat"));
    }
    if (cust_a & CUST_A_UFC_NARSHADDAA) == 0 && read_raw_u8(runner, GLOBAL_UFC_NAR) >= 2 {
        cust_a |= CUST_A_UFC_NARSHADDAA;
        write_raw_u8(runner, GLOBAL_REP_CUST_A, cust_a);
        out.push(adjust_rep_with_notice(runner, FactionId::Hutts, 6, "Crowned Galactic Unarmed Pit Champion"));
        out.push(adjust_rep_with_notice(runner, FactionId::Exchange, 6, "Dominated Nar Shaddaa East Ring Championship"));
        out.push(adjust_rep_with_notice(runner, FactionId::Mandalorians, 6, "Earned Outer Rim Warrior Renown"));
    }

    // 6. 8 Non-Ambush Space Combat Sorties (`phase_d.rs` / `PR_SPACE_MISSIONS` bits 0..7 -> `PR_REP_CUST_B`)
    let cleared = read_raw_u8(runner, GLOBAL_SPACE_MISSIONS);
    let mut cust_b = read_raw_u8(runner, GLOBAL_REP_CUST_B);
    let pending = cleared & !cust_b;
    if pending != 0 {
        for bit_idx in 0u8..8 {
            let bit = 1u8 << bit_idx;
            if (pending & bit) == 0 {
                continue;
            }
            cust_b |= bit;
            write_raw_u8(runner, GLOBAL_REP_CUST_B, cust_b);
            match bit_idx {
                0 => {
                    // PeragusDebris (post-Telos raiders)
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Tsf, 6, "Cleared Raiders in Peragus Debris Field"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 5, "Secured Telos-Peragus Hyperlane"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Exchange, -4, "Shattered Debris-Field Raider Wing"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Czerka, -4, "Disrupted Unlicensed Salvage Claims"));
                }
                1 => {
                    // NarShaddaaConvoy
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 8, "Intercepted Nar Shaddaa IGBC Contraband Convoy"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Exchange, -8, "Crippled Exchange Smuggling Convoy"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::NarShaddaaRefugees, 4, "Relieved Syndicate Supply Stranglehold"));
                }
                2 => {
                    // OnderonBlockade
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::OnderonRoyalists, 10, "Broke Vaklu's Orbital Blockade of Iziz"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 6, "Reopened Onderon Orbital Corridor"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::OnderonSeparatists, -10, "Shattered Separatist Fighter Wing"));
                }
                3 => {
                    // UnknownRegionsVanguard
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 10, "Repelled Unknown Regions Dreadnought Vanguard"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Mandalorians, 8, "Matched Clan Ordo's Frontier Scouts in Combat"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::GotoShadowNetwork, 6, "Captured Deep-Space Threat Telemetry"));
                }
                4 => {
                    // DxunMandalorianRaid
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Mandalorians, 12, "Proved Mastery in Dxun Neo-Crusader War-Games"));
                }
                5 => {
                    // NalHuttaYachtHeist
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Hutts, -12, "Raided Nal Hutta Cartel Luxury Yacht"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Exchange, 8, "Hit Rival Hutt Shipping Prestige"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 5, "Recovered Black-Market Republic Credits"));
                }
                6 => {
                    // ExchangeShadowFleet (Vision raid)
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Exchange, -12, "Struck Unflagged Exchange Fleet in Nar Shaddaa Orbit"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 8, "Weakened Outer Rim Syndicate Fleet"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::GotoShadowNetwork, 6, "Tested G0-T0's Orbital Defenses"));
                }
                7 => {
                    // RepublicConvoyEscort
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Republic, 10, "Escorted Corellian Spine Republic Heavy Convoy"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Tsf, 6, "Protected Telos-Bound Republic Freighters"));
                    out.push(adjust_rep_no_econ_echo(runner, FactionId::Exchange, -6, "Routed Corellian Spine Corsair Raiders"));
                }
                _ => {}
            }
        }
    }

    out
}

/// Runs a full, strictly idempotent simulation-side faction reconciliation pass:
/// ensures globals, enforces the strict post-droid-rescue activation gate (`is_reputation_active`),
/// reconciles retail Citadel/Midgame ledgers (`PR_REP_CIT_EX`, `PR_REP_APPLIED_A/B/C`), Telos
/// Surface disputes & Land Court ruling, custom PR quests & sorties (`PR_REP_CUST_A/B`,
/// `PR_REP_BRG_MASK`), and `phase_d` Galactic Economy milestones.
/// Returns `true` once reputation is active and TSF standing is at or below the Hostile
/// embargo threshold (`PR_REP_TSF <= -25`), sealing Docking Module 126.
pub fn is_tsf_embargo_active(runner: &Runner) -> bool {
    crate::cut_the_threads::is_tsf_embargo_active(runner)
}

pub fn poll_and_sync(runner: &mut Runner) -> Vec<RepDelta> {
    ensure_globals(runner);
    if !try_unlock_reputation(runner) {
        return Vec::new();
    }
    let _ = crate::cut_the_threads::poll_and_reconcile(runner);
    let mut out = sync_retail_reputation_ledgers(runner);
    out.extend(reconcile_surface_disputes_rep(runner));
    out.extend(sync_sim_expansion_events(runner));
    out.extend(sync_custom_quests_rep(runner));
    out.extend(sync_phase_d_economy_to_factions(runner));
    out
}

// ====================================================================================================
// Crisp 1-Line Citadel Faction Reputation Notice (`PR_REP_INTRO_DONE` / `pr_rep_intro`)
// ====================================================================================================

/// Returns `true` when Citadel Station faction politics have begun and the crisp 1-line
/// `pr_rep_intro` notice is eligible to appear without interrupting Peragus, TSF custody/house
/// arrest, or the Docking Bay 2 -> `204tel`/`209tel` auto-transition cutscene.
pub fn is_citadel_rep_intro_ready(runner: &Runner) -> bool {
    let module = active_module_lower(runner);
    if is_pre_telos_locked_module(&module) {
        return false;
    }
    if !matches!(
        module.as_str(),
        "201tel" | "202tel" | "203tel" | "204tel" | "207tel" | "208tel" | "209tel"
    ) {
        return false;
    }
    // Never interrupt Bay-2 droid rescue auto-transition (`203TEL_DroidInt_1 == 3`).
    let droid_int = read_global_any(runner, "203TEL_DroidInt_1");
    if droid_int == 3 {
        return false;
    }
    // Faction compounds and cantina/Exchange modules are physically unreachable during TSF
    // impound / apartment house arrest, so entering them proves Citadel politics are active.
    if matches!(module.as_str(), "204tel" | "207tel" | "208tel" | "209tel") {
        return true;
    }
    // On `201tel`/`202tel`/`203tel`, wait until post-custody faction leads begin (Moza, Czerka,
    // Chodo Habat, Restoration Droid quest acceptance/delivery, or late Citadel save).
    droid_int >= 1
        || read_global_any(runner, "200TEL_Moza") > 0
        || read_global_any(runner, "200TEL_Moza_Call") > 0
        || read_global_any(runner, "203TEL_Moza_Call") > 0
        || read_global_any(runner, "203TEL_Czerka_Call") > 0
        || read_global_any(runner, "203TEL_Habat") > 0
        || read_global_any(runner, "200TEL_Control") > 0
        || read_raw_u8(runner, GLOBAL_REP_UNLOCKED) != 0
}

/// Builds the crisp, pure-ASCII 1-line Faction Reputation notice (`pr_rep_intro`):
/// `"[Your actions will influence your reputation with the various factions in the galaxy.]"`
/// with a single `"Continue."` reply (zero bloat, zero recap of prior player actions).
pub fn build_reputation_intro_dlg(_runner: &Runner) -> Dlg {
    let entries = vec![dlg_node(REP_INTRO_ENTRY_TEXT, "", vec![dlg_link(0, "")])];
    let replies = vec![dlg_node(REP_INTRO_REPLY_TEXT, "", vec![])];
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
        computer_type: 1,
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
        starting_count: 1,
        starting: vec![dlg_link(0, "")],
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

fn spawn_or_find_rep_intro_proxy(runner: &mut Runner) -> u32 {
    if let Some(existing) = runner.server.area.as_ref().and_then(|area| {
        area.list.iter().find_map(|&oid| match area.get(oid) {
            Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(TAG_REP_INTRO_PROXY) => {
                Some(oid.0)
            }
            _ => None,
        })
    }) {
        return existing;
    }
    let pc_pos = exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())
        .unwrap_or([0.0, 0.0, 0.0]);
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_REP_INTRO_PROXY.to_vec();
    p.template = res("plc_invisobj");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Faction Reputation".to_vec())],
        fetched: false,
    };
    p.appearance = 0; // placeables.2da row 0 = Invisible (PLC_Invis)
    p.object.set_position(pc_pos.map(f32::to_bits), false);
    p.faction = 5;
    p.object.plot = 1;
    p.useable = 0;
    p.is_static = 1;
    p.conversation = res(DLG_REP_INTRO);
    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    id.0
}

/// Polled during calm exploration (non-combat, no active dialogue): fires the one-time crisp
/// 1-line Faction Reputation notice (`pr_rep_intro`, `PR_REP_INTRO_DONE = 1`) as soon as Citadel
/// Station politics begin (post-custody faction leads / entering `204tel` or `209tel` / late
/// Citadel saves), while staying 100% silent on Peragus, TSF holding/house arrest, and the Bay-2
/// droid rescue auto-transition.
///
/// On loaded late-campaign saves past Citadel Station, silently marks `PR_REP_INTRO_DONE = 1`
/// without interrupting midgame exploration.
pub fn poll_reputation_intro(runner: &mut Runner) -> bool {
    if runner.server.dialogue.gui_state != 0 || crate::dialogue::running(runner).is_some() {
        return false;
    }
    if read_raw_u8(runner, GLOBAL_REP_INTRO_DONE) != 0 {
        return false;
    }
    let module = active_module_lower(runner);
    if is_pre_telos_locked_module(&module) {
        return false;
    }
    if is_post_citadel_module(&module) || read_global_any(runner, "262TEL_Escape_Telos") > 0 {
        write_raw_u8(runner, GLOBAL_REP_INTRO_DONE, 1);
        return false;
    }
    if !is_citadel_rep_intro_ready(runner) {
        return false;
    }
    if crate::phase_a::active_solo_ring_bout_in_server(&runner.server) {
        return false;
    }
    let Some(pc) = exile_pc(runner) else {
        return false;
    };
    if crate::kill_xp::party_in_active_combat(runner) {
        return false;
    }
    let pc_pos = runner
        .creature_of(pc)
        .map(|c| c.data.object.position())
        .unwrap_or([0.0, 0.0, 0.0]);
    let nearby_hostile = runner.server.area.as_ref().is_some_and(|a| {
        a.objects.values().any(|t| match t {
            Thing::Creature(c) => {
                if c.data.object.current_hp == 0
                    || c.data.stats.faction != 1
                    || c.data.party_member != 0
                {
                    return false;
                }
                let p = c.data.object.position();
                let dx = p[0] - pc_pos[0];
                let dy = p[1] - pc_pos[1];
                let dz = p[2] - pc_pos[2];
                dx * dx + dy * dy + dz * dz <= 14.0 * 14.0
            }
            _ => false,
        })
    });
    if nearby_hostile {
        return false;
    }
    write_raw_u8(runner, GLOBAL_REP_INTRO_DONE, 1);
    let dlg = build_reputation_intro_dlg(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_REP_INTRO, dlg);
    let proxy = spawn_or_find_rep_intro_proxy(runner);
    let mut quiet = crate::script::Quiet;
    let _ = crate::dialogue::start(runner, &mut quiet, proxy, pc, DLG_REP_INTRO, 0);
    runner.server.barks.said.push(Said::Log {
        line: b"Your actions will influence your reputation with the various factions in the galaxy."
            .to_vec(),
    });
    true
}

// ====================================================================================================
// Pure-ASCII Faction Dossier Summary & Dialogue Helper
// ====================================================================================================

fn dispute_label(code: u8) -> &'static str {
    match code {
        DISPUTE_ITHORIAN => "Ithorian Restoration",
        DISPUTE_CZERKA => "Czerka Corporation",
        DISPUTE_BALANCED_COMPROMISE => "Republic/TSF Audit",
        _ => "Unresolved",
    }
}

fn court_label(code: u8) -> &'static str {
    match code {
        COURT_RULING_ITHORIANS => "Exclusive Ithorian Mandate",
        COURT_RULING_CZERKA => "Czerka Reclamation Charter",
        COURT_RULING_THIRD_WAY_COMPROMISE => "Republic/TSF Joint Receivership",
        _ => "Pending",
    }
}

/// Builds a pure-ASCII, spoiler-free Faction Standings Dossier string suitable for logs, UI panels,
/// or tactical consoles. Strictly hides `GotoShadowNetwork` until G0-T0 unlocks.
pub fn format_faction_dossier_summary(runner: &Runner) -> String {
    let goto_open = is_goto_unlocked(runner);
    let mut lines = Vec::new();
    lines.push("== GALACTIC FACTION STANDINGS ==".to_string());
    let mut shown = 0usize;
    for faction in FactionId::ALL {
        if !is_faction_visible(runner, faction) {
            continue;
        }
        let score = get_rep(runner, faction);
        let standing = FactionStanding::from_score(faction, score, goto_open);
        lines.push(format!(
            "- {:36} {:+4} [{}]",
            faction.display_name(),
            score,
            standing.label()
        ));
        shown += 1;
    }
    if shown == 0 {
        lines.push("- No planetary faction standings recorded yet.".to_string());
    }

    let q1 = read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1);
    let q2 = read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2);
    let q3 = read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3);
    let court = read_raw_u8(runner, GLOBAL_TEL_COURT_RULING);
    if q1 != 0 || q2 != 0 || q3 != 0 || court != 0 {
        lines.push(String::new());
        lines.push("== TELOS SURFACE DISPUTE RECORD ==".to_string());
        lines.push(format!("- Shield Aquifer (Landing Ridge)   : {}", dispute_label(q1)));
        lines.push(format!("- Canyon Markers (Czerka Outskirts): {}", dispute_label(q2)));
        lines.push(format!("- Base Charter   (Military Sublevel): {}", dispute_label(q3)));
        lines.push(format!("- Land Court Mediation              : {}", court_label(court)));
    }

    if goto_open && read_raw_u8(runner, GLOBAL_ECON_INIT) != 0 {
        let econ = galactic_economy(runner);
        lines.push(String::new());
        lines.push(format!(
            "== GALACTIC STABILITY: {}% ({}) ==",
            econ.republic_stability,
            econ.stability_label()
        ));
    }
    lines.extend(crate::cut_the_threads::format_dossier_status_lines(runner));
    lines.join("\n")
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

fn dlg_link(index: u32, active: &str) -> Link {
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

fn dlg_node(text: &str, script: &str, links: Vec<Link>) -> Node {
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

/// Builds a snapshot pure-ASCII KOTOR II `.dlg` presenting the player's current discovered
/// faction standings and Telos dispute ledger without spoiling unencountered midgame factions.
pub fn build_faction_dossier_dlg(runner: &Runner) -> Dlg {
    let summary = format_faction_dossier_summary(runner);
    let goto_note = if is_goto_unlocked(runner) {
        let score = get_rep(runner, FactionId::GotoShadowNetwork);
        let tier = get_standing(runner, FactionId::GotoShadowNetwork).label();
        format!(
            "[COVERT LEDGER] G0-T0's Shadow Network: {score:+} ({tier}). \
             Active freight and intel relays span Telos, Nar Shaddaa, Onderon, and Dantooine."
        )
    } else {
        "[COVERT LEDGER] No off-ledger relay traffic linked to this terminal.".to_string()
    };
    let entries = vec![
        dlg_node(
            &summary,
            S_FAC_SYNC_NOW,
            vec![
                dlg_link(0, S_FAC_GOTO_OPEN),
                dlg_link(1, S_FAC_GOTO_LOCK),
                dlg_link(2, ""),
            ],
        ),
        dlg_node(&goto_note, "", vec![dlg_link(2, "")]),
    ];
    let replies = vec![
        dlg_node(
            "[Review G0-T0's Shadow Network Ledger]",
            "",
            vec![dlg_link(1, "")],
        ),
        dlg_node("[Close Dossier]", "", Vec::new()),
        dlg_node("[Exit Faction Dossier]", "", Vec::new()),
    ];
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
        computer_type: 1,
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
        starting: vec![dlg_link(0, "")],
        starting_count: 1,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

/// Custom dialogue conditional/action dispatcher wired in `dialogue::run_vm`.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, _owner: u32) -> Option<Option<i32>> {
    match name {
        S_FAC_GOTO_OPEN => Some(Some(i32::from(is_goto_unlocked(runner)))),
        S_FAC_GOTO_LOCK => Some(Some(i32::from(!is_goto_unlocked(runner)))),
        S_FAC_DISP_ANY => Some(Some(i32::from(
            read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1) != 0
                || read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2) != 0
                || read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3) != 0
                || read_raw_u8(runner, GLOBAL_TEL_COURT_RULING) != 0,
        ))),
        S_FAC_SYNC_NOW => {
            let _ = poll_and_sync(runner);
            Some(None)
        }
        _ => crate::cut_the_threads::run_custom_dialogue_script(runner, name, _owner),
    }
}

// ====================================================================================================
// Unit Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase_d::GLOBAL_ECON_UNLOCKED;
    use crate::script::Runner;
    use crate::server::Server;

    fn bare_runner(module: &str) -> Runner {
        let mut s = Server::blank_for_test();
        s.module.name = module.to_string();
        s.module.entry_area = module.to_string();
        Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap())
    }

    #[test]
    fn signed_i8_encoding_matches_7b4daae5_and_never_uses_bias_100() {
        let mut r = bare_runner("202tel");
        ensure_globals(&mut r);

        // Fresh neutral must be raw 0x00 -> signed 0 (NEVER 100!).
        for f in FactionId::ALL {
            assert_eq!(read_raw_u8(&r, f.global_key()), 0x00);
            assert_eq!(get_rep(&r, f), 0);
        }

        // Exact signed byte verification across negative, zero, and positive scores.
        for &(score, expected_raw) in &[
            (-100i8, 0x9Cu8),
            (-30i8, 0xE2u8),
            (-1i8, 0xFFu8),
            (0i8, 0x00u8),
            (1i8, 0x01u8),
            (20i8, 0x14u8),
            (100i8, 0x64u8),
        ] {
            set_rep(&mut r, FactionId::Ithorians, score);
            assert_eq!(read_raw_u8(&r, GLOBAL_REP_ITHORIANS), expected_raw);
            assert_eq!(get_rep(&r, FactionId::Ithorians), score);
            assert_eq!(read_global_any(&r, GLOBAL_REP_ITHORIANS), i32::from(score));
        }

        // Clamping beyond [-100, +100].
        assert_eq!(set_rep(&mut r, FactionId::Czerka, -125), -100);
        assert_eq!(set_rep(&mut r, FactionId::Czerka, 125), 100);
        let d = adjust_rep(&mut r, FactionId::Czerka, 40);
        assert_eq!(d.new_score, 100);
        assert_eq!(d.actual_delta, 0);
    }

    #[test]
    fn standing_tier_boundaries_and_goto_lock_gating_match_spec() {
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -100, false), FactionStanding::Hated);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -60, false), FactionStanding::Hated);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -59, false), FactionStanding::Hostile);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -25, false), FactionStanding::Hostile);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -24, false), FactionStanding::Wary);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -10, false), FactionStanding::Wary);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -9, false), FactionStanding::Neutral);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 0, false), FactionStanding::Neutral);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 9, false), FactionStanding::Neutral);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 10, false), FactionStanding::Favored);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 24, false), FactionStanding::Favored);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 25, false), FactionStanding::Trusted);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 49, false), FactionStanding::Trusted);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 50, false), FactionStanding::Revered);

        // G0-T0 Shadow Network remains Locked until G0-T0 joins/unlocks, even with banked score.
        let mut r = bare_runner("231tel");
        adjust_rep_with_notice(&mut r, FactionId::GotoShadowNetwork, 40, "Latent Leverage");
        assert!(!is_goto_unlocked(&r));
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 40);
        assert_eq!(get_standing(&r, FactionId::GotoShadowNetwork), FactionStanding::Locked);
        assert_eq!(content_unlock_tier(&r, FactionId::GotoShadowNetwork), ContentUnlockTier::None);
        assert!(
            r.server.barks.said.is_empty(),
            "locked G0-T0 leverage must NOT emit spoiler HUD logs on Telos"
        );
        assert!(!is_faction_visible(&r, FactionId::GotoShadowNetwork));
        assert!(!format_faction_dossier_summary(&r).contains("G0-T0"));

        // Unlocking G0-T0 via PR_ECON_UNLOCKED surfaces banked Ascendant standing immediately!
        write_raw_u8(&mut r, GLOBAL_ECON_UNLOCKED, 1);
        assert!(is_goto_unlocked(&r));
        assert_eq!(get_standing(&r, FactionId::GotoShadowNetwork), FactionStanding::Ascendant);
        assert_eq!(
            content_unlock_tier(&r, FactionId::GotoShadowNetwork),
            ContentUnlockTier::TrustedContent
        );
        assert!(is_faction_visible(&r, FactionId::GotoShadowNetwork));
        assert!(format_faction_dossier_summary(&r).contains("G0-T0's Shadow Network"));
    }

    #[test]
    fn surface_disputes_and_court_ruling_set_exact_ledger_b_bits_and_are_idempotent() {
        let mut r = bare_runner("231tel");
        // Simulate Citadel Ithorian defense (+15 Ithorians, -10 Czerka) already recorded.
        set_rep(&mut r, FactionId::Ithorians, 15);
        set_rep(&mut r, FactionId::Czerka, -10);

        let d1 = apply_surface_dispute_q1(&mut r, DISPUTE_ITHORIAN);
        let d2 = apply_surface_dispute_q2(&mut r, DISPUTE_ITHORIAN);
        let d3 = apply_surface_dispute_q3(&mut r, DISPUTE_ITHORIAN);
        let dc = apply_court_ruling(&mut r, COURT_RULING_ITHORIANS);
        assert!(!d1.is_empty() && !d2.is_empty() && !d3.is_empty() && !dc.is_empty());

        // Exact math matching 7b4daae5:
        // Ithorians: 15 + 8 + 8 + 9 + 20 = +60 (Revered)
        // Czerka:   -10 - 6 - 6 - 7 - 30 = -59 (Hostile)
        assert_eq!(get_rep(&r, FactionId::Ithorians), 60);
        assert_eq!(get_rep(&r, FactionId::Czerka), -59);

        let ledger_b = read_raw_u8(&r, GLOBAL_REP_APPLIED_B);
        let expected_bits = LEDGER_B_SURFACE_Q1
            | LEDGER_B_SURFACE_Q2
            | LEDGER_B_SURFACE_Q3
            | LEDGER_B_COURT_MEDIATION;
        assert_eq!(ledger_b & expected_bits, expected_bits);

        // Re-applying and re-polling MUST be 100% idempotent (zero double-grants!).
        assert!(apply_surface_dispute_q1(&mut r, DISPUTE_ITHORIAN).is_empty());
        assert!(apply_surface_dispute_q2(&mut r, DISPUTE_ITHORIAN).is_empty());
        assert!(apply_surface_dispute_q3(&mut r, DISPUTE_ITHORIAN).is_empty());
        assert!(apply_court_ruling(&mut r, COURT_RULING_ITHORIANS).is_empty());
        assert!(reconcile_surface_disputes_rep(&mut r).is_empty());
        assert_eq!(get_rep(&r, FactionId::Ithorians), 60);
        assert_eq!(get_rep(&r, FactionId::Czerka), -59);
    }

    #[test]
    fn third_way_compromise_deltas_match_7b4daae5_exactly() {
        let mut r = bare_runner("202tel");
        set_rep(&mut r, FactionId::Ithorians, 15);
        set_rep(&mut r, FactionId::Czerka, -10);
        apply_surface_dispute_q1(&mut r, DISPUTE_BALANCED_COMPROMISE);
        apply_surface_dispute_q2(&mut r, DISPUTE_BALANCED_COMPROMISE);
        apply_surface_dispute_q3(&mut r, DISPUTE_BALANCED_COMPROMISE);
        apply_court_ruling(&mut r, COURT_RULING_THIRD_WAY_COMPROMISE);

        // Ithorians: 15 + 4 + 3 - 10 = +12
        // Czerka:   -10 + 4 + 3 - 10 = -13
        // Republic:   0 + 4 + 4 + 6 + 10 = +24
        // TSF:        0 + 5 + 5 = +10
        // G0-T0:      0 + 4 + 10 = +14 (banked while locked)
        assert_eq!(get_rep(&r, FactionId::Ithorians), 12);
        assert_eq!(get_rep(&r, FactionId::Czerka), -13);
        assert_eq!(get_rep(&r, FactionId::Republic), 24);
        assert_eq!(get_rep(&r, FactionId::Tsf), 10);
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 14);
    }

    #[test]
    fn bidirectional_phase_d_economy_and_sim_expansion_sync_are_idempotent() {
        let mut r = bare_runner("003ebo");
        crate::phase_d::ensure_globals(&mut r);
        write_raw_u8(&mut r, GLOBAL_ECON_UNLOCKED, 1);

        // Push faction rep -> phase_d economy.
        let before_rep = galactic_economy(&r).republic;
        let before_stab = galactic_economy(&r).republic_stability;
        adjust_rep(&mut r, FactionId::Republic, 20);
        let after = galactic_economy(&r);
        assert!(after.republic > before_rep);
        assert!(after.republic_stability > before_stab);

        // Pull phase_d economy milestones -> faction rep (idempotent!).
        crate::phase_d::set_global(&mut r, GLOBAL_REP_STABILITY, 88);
        crate::phase_d::set_global(&mut r, GLOBAL_GOTO_STAB_TIER, 2);
        crate::phase_d::set_global(&mut r, GLOBAL_ECON_MANDO, 55);
        let first = sync_phase_d_economy_to_factions(&mut r);
        assert!(!first.is_empty());
        assert_eq!(get_rep(&r, FactionId::Mandalorians), 5);
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 6 + 8 + 5 + 5);
        assert!(sync_phase_d_economy_to_factions(&mut r).is_empty());

        // Sim expansion events: PR_TSF_AMBUSH + PR_OND_DIP_END + PR_203_THGD_DS.
        write_raw_u8(&mut r, GLOBAL_TSF_AMBUSH, AMBUSH_UNDIVIDED_LAWGIVER);
        write_raw_u8(&mut r, GLOBAL_OND_DIP_END, OND_END_LIGHT);
        write_raw_u8(&mut r, GLOBAL_203_THUG_DS, 0b0011); // 2 guards killed -> -6 Exchange
        let sim_first = sync_sim_expansion_events(&mut r);
        assert!(!sim_first.is_empty());
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 10);
        assert_eq!(get_rep(&r, FactionId::Exchange), -12 - 6);
        assert!(sync_sim_expansion_events(&mut r).is_empty());

        // Killing a 3rd guard (`bit 2`) adds ONLY -3 more Exchange!
        write_raw_u8(&mut r, GLOBAL_203_THUG_DS, 0b0111);
        let sim_second = sync_sim_expansion_events(&mut r);
        assert_eq!(sim_second.len(), 1);
        assert_eq!(get_rep(&r, FactionId::Exchange), -12 - 9);
        assert!(sync_sim_expansion_events(&mut r).is_empty());
    }

    #[test]
    fn dossier_dialogue_and_summary_are_pure_ascii() {
        let mut r = bare_runner("202tel");
        apply_surface_dispute_q1(&mut r, DISPUTE_ITHORIAN);
        let summary = format_faction_dossier_summary(&r);
        assert!(summary.is_ascii());
        assert!(summary.contains("Ithorian Restoration Project"));
        assert!(summary.contains("Shield Aquifer (Landing Ridge)"));
        for raw_mod in ["201tel", "231tel", "232tel", "233tel"] {
            assert!(!summary.to_ascii_lowercase().contains(raw_mod));
        }
        let dlg = build_faction_dossier_dlg(&r);
        assert!(dlg.ok);
        for node in dlg.entries.iter().chain(dlg.replies.iter()) {
            if let Some(loc) = &node.text {
                for (_, bytes) in &loc.strings {
                    assert!(bytes.is_ascii(), "dossier dialogue must be pure ASCII");
                }
            }
        }
    }

    #[test]
    fn cross_module_swarm_03cec081_smoke_coexists_with_zero_global_collisions() {
        use std::collections::HashSet;
        use tsl_world::ObjectId;

        let mut server = Server::blank_for_test();
        server.module.name = "003ebo".to_string();
        server.module.entry_area = "003ebo".to_string();
        let area_id = server.ids.allocate(false);
        server.area = Some(crate::server::SimArea::new(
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
        pc.stats.abilities = [12, 12, 16, 14, 12, 12]; // GFF INT=16, WIS=14
        pc.stats.rules.skill_ranks = vec![10, 0, 0, 10, 14, 0, 0, 0]; // Comp=10, Awr=10, Pers=14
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
        let mut r = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let mut quiet = crate::script::Quiet;

        // Seed post-Polar retail flags + 7b4daae5 bits 0..=3 on PR_ALIGN_CHOICE_M.
        write_raw_u8(&mut r, crate::telos_tsf_dispatch::RETAIL_ESCAPE_TELOS, 1);
        write_raw_u8(&mut r, crate::telos_tsf_dispatch::RETAIL_TEL_CONTROL, 1);
        write_raw_u8(&mut r, crate::torment_philosophy::GLOBAL_ALIGN_CHOICE_M, 0x0F);

        // 1. Unified module init registers globals for citadel_orbital, faction_bridge,
        //    telos_tsf_dispatch, telos_surface_politics, and torment_philosophy cleanly.
        let _ = crate::phase_a::ensure_module_spawns(&mut r);
        let orb0 = crate::citadel_orbital::read_orbital_state(&r);
        assert_eq!(orb0.prosperity, crate::citadel_orbital::BASELINE_PROSPERITY);
        assert!(!orb0.tsf_hangar_unlocked);

        // 2. Calm hub poll (`undivided::poll_undivided_reactions`) fires post-Polar TSF hail
        //    even when the Exile is not Undivided, then `dialogue::run_vm` resolves it cleanly.
        assert!(crate::undivided::poll_undivided_reactions(&mut r));
        assert!(r.server.dialogue.custom_dlgs.contains_key(crate::telos_tsf_dispatch::DLG_TSF_HAIL));
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_td_c_int15", pc_id.0), 1);
        assert_eq!(r.server.dialogue.vm_result, (3, 1));
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_td_a_hint", pc_id.0), 1);
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_td_a_hwrm", pc_id.0), 1);
        assert_eq!(read_raw_u8(&r, crate::telos_tsf_dispatch::GLOBAL_TSF_HAIL_DONE), 1);
        assert_eq!(read_raw_u8(&r, crate::telos_tsf_dispatch::GLOBAL_CIT_TSF_OPEN), 1);
        assert!(crate::telos_tsf_dispatch::is_tsf_hangar_unlocked(&r.server));
        assert!(crate::citadel_orbital::read_orbital_state(&r).tsf_hangar_unlocked);
        assert_eq!(get_rep(&r, FactionId::Tsf), 5);
        assert_eq!(crate::citadel_orbital::get_rep_i8(&r, GLOBAL_REP_TSF), 5);
        // End the active hail conversation (47cab3e's `ActionStartConversation` starts it live).
        r.server.dialogue.gui_state = 0;
        r.server.dialogue.gui_owner = 0;
        assert!(!crate::undivided::poll_undivided_reactions(&mut r));

        // Mid-module calm-hub tick syncs `faction_bridge::poll_and_sync` without waiting for reload!
        write_raw_u8(&mut r, GLOBAL_OND_DIP_END, OND_END_LIGHT);
        assert!(!crate::undivided::poll_undivided_reactions(&mut r));
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 10);

        // 3. `202tel` TSF Back Offices module init, lights, and `script.rs` object dispatch.
        r.server.module.name = "202tel".to_string();
        r.server.module.entry_area = "202tel".to_string();
        assert!(crate::phase_a::ensure_module_spawns(&mut r) >= 7);
        assert_eq!(crate::phase_a::ensure_module_spawns(&mut r), 0);
        assert!(!crate::phase_a::module_lights("202tel").is_empty());
        let portal_id = r
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .iter()
            .find_map(|(&ObjectId(id), t)| match t {
                crate::area::Thing::Placeable(p)
                    if p.object.tag.eq_ignore_ascii_case(crate::telos_tsf_dispatch::TAG_TSF_PORTAL) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .expect("202tel TSF portal spawned via phase_a::ensure_module_spawns");
        assert!(matches!(r.run_script(b"pr_td_port_u", portal_id, &mut quiet), Some(Ok(()))));

        // Cross-module signed-i8 Exchange reputation check between citadel_orbital & faction_bridge.
        assert_eq!(crate::citadel_orbital::adjust_rep_i8(&mut r, GLOBAL_REP_EXCHANGE, -12), -12);
        assert_eq!(get_rep(&r, FactionId::Exchange), -12);
        assert_eq!(read_raw_u8(&r, GLOBAL_REP_EXCHANGE), (-12i8) as u8);

        // 4. `telos_surface_politics` (PR_TEL_DISPUTE_Q1..3 + PR_TEL_COURT_RULING) via `dialogue::run_vm`.
        for sc in [b"pr_tp_q1bl".as_slice(), b"pr_tp_q2bl", b"pr_tp_q3bl"] {
            assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, sc, pc_id.0), 1);
        }
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_tp_3way", pc_id.0), 1);
        assert_eq!(r.server.dialogue.vm_result, (3, 1));
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_tp_c3w", pc_id.0), 1);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_DISPUTE_Q1), DISPUTE_BALANCED_COMPROMISE);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_DISPUTE_Q2), DISPUTE_BALANCED_COMPROMISE);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_DISPUTE_Q3), DISPUTE_BALANCED_COMPROMISE);
        assert_eq!(read_raw_u8(&r, GLOBAL_TEL_COURT_RULING), COURT_RULING_THIRD_WAY_COMPROMISE);
        assert_eq!(get_rep(&r, FactionId::Ithorians), 12); // +15 from 200TEL_Control=1 + -3 from Third-Way Court
        assert_eq!(get_rep(&r, FactionId::Czerka), -19); // -10 from 200TEL_Control=1 + -6 from OND_END_LIGHT + -3 from Third-Way Court
        assert_eq!(get_rep(&r, FactionId::Republic), 30); // +6 from OND_END_LIGHT + +24 from surface/court
        assert_eq!(get_rep(&r, FactionId::Tsf), 15);
        assert_eq!(get_rep(&r, FactionId::GotoShadowNetwork), 14);

        // 5. `torment_philosophy` (PR_PHIL_EPIPH + 204tel bit 4) via `dialogue::run_vm`.
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_ph_c0", pc_id.0), 1);
        assert_eq!(r.server.dialogue.vm_result, (3, 1));
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_ph_a0", pc_id.0), 1);
        assert_eq!(
            crate::dialogue::run_vm(
                &mut r,
                &mut quiet,
                crate::torment_philosophy::SCRIPT_HABAT_RUTHLESS_DS.as_bytes(),
                pc_id.0,
            ),
            1
        );
        assert_eq!(read_raw_u8(&r, crate::torment_philosophy::GLOBAL_PHIL_EPIPH) & 1, 1);
        assert_eq!(
            read_raw_u8(&r, crate::torment_philosophy::GLOBAL_ALIGN_CHOICE_M),
            0x1F,
            "204tel bit 4 must coexist cleanly with 7b4daae5 bits 0..=3"
        );

        // 6. Wave 2 unified runtime integration on the SAME Runner:
        //    (a) `citadel_hangar_shop`: purchase TS-40, trigger kiosk launch, drain via
        //        `citadel_orbital::take_any_pending_orbital_launch()`, then settle a completed
        //        orbital TSF patrol cleanly through `phase_d::ArcadeOutcome::Citadel`.
        let _ = crate::citadel_orbital::adjust_pc_credits(&mut r, 5000);
        assert!(crate::citadel_orbital::purchase_vehicle(
            &mut r,
            crate::citadel_orbital::OrbitalVehicleId::CzerkaTs40,
        )
        .is_ok());
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_y_ak_lnc", pc_id.0), 1);
        let shop_launch = crate::citadel_orbital::take_any_pending_orbital_launch()
            .expect("kiosk personal-craft launch must drain via take_any_pending_orbital_launch");
        assert_eq!(
            shop_launch.kind,
            crate::citadel_orbital::CitadelMissionKind::FreeRoamDiscovery
        );
        crate::phase_d::push_arcade_outcome(crate::phase_d::ArcadeOutcome::Citadel(
            crate::citadel_orbital::CitadelMissionResult {
                kind: crate::citadel_orbital::CitadelMissionKind::TsfInterdictionPatrol,
                succeeded: true,
                docked_module: Some(crate::citadel_orbital::CitadelModuleId::OuterTrade074),
                discovered_mask: crate::citadel_orbital::CitadelModuleId::OuterTrade074.bit(),
                runners_disabled: 2,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        ));
        crate::phase_d::drain_arcade_outcomes(&mut r);
        assert_eq!(read_raw_u8(&r, crate::citadel_orbital::GLOBAL_CIT_TSF_OPS), 1);
        assert_eq!(
            r.server.presentation.move_to_module, 0,
            "docking at Module 074 while in 202tel teleports directly into the Yard without StartNewModule"
        );
        let yard_pos = r.creature_of(pc_id.0).unwrap().data.object.position();
        assert!(
            (yard_pos[0] - crate::citadel_hangar_shop::YARD_ENTRY_POS[0]).abs() < 0.05
                && (yard_pos[1] - crate::citadel_hangar_shop::YARD_ENTRY_POS[1]).abs() < 0.05,
            "docking at OuterTrade074 must place Exile at YARD_ENTRY_POS, got {yard_pos:?}"
        );
        // Docking back at Entertainment081 from Module 074 returns Exile cleanly to 202tel concourse!
        crate::phase_d::push_arcade_outcome(crate::phase_d::ArcadeOutcome::Citadel(
            crate::citadel_orbital::CitadelMissionResult {
                kind: crate::citadel_orbital::CitadelMissionKind::FreeRoamDiscovery,
                succeeded: true,
                docked_module: Some(crate::citadel_orbital::CitadelModuleId::Entertainment081),
                discovered_mask: crate::citadel_orbital::CitadelModuleId::TsfCheckpost132.bit(),
                runners_disabled: 0,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        ));
        crate::phase_d::drain_arcade_outcomes(&mut r);
        let ret_pos = r.creature_of(pc_id.0).unwrap().data.object.position();
        assert!(
            (ret_pos[0] - crate::citadel_hangar_shop::PORT_202_RETURN[0]).abs() < 0.05
                && (ret_pos[1] - crate::citadel_hangar_shop::PORT_202_RETURN[1]).abs() < 0.05,
            "docking back at Entertainment081 from Yard must return Exile to PORT_202_RETURN, got {ret_pos:?}"
        );
        assert_eq!(r.server.presentation.move_to_module, 0);

        //    (b) `midgame_factions`: `phase_a::custom_journal_entry` & `phase_b::on_creature_defeated`
        assert!(crate::phase_a::custom_journal_entry(crate::midgame_factions::JRL_MID_NAR, 10).is_some());
        crate::phase_b::on_creature_defeated(&mut r, 0xFFFF_FF00);
        crate::midgame_factions::ensure_globals(&mut r);

        //    (c) `resonance_cascades`: Force Sight + G0-T0 unlocked -> directives & map flashpoints
        write_raw_u8(&mut r, GLOBAL_GOTO_UNLOCKED, 1);
        write_raw_u8(&mut r, crate::resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT, 1);
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_g0n_sync", pc_id.0), 1);
        assert!(!crate::resonance_cascades::resonance_map_flashpoints(&r).is_empty());

        //    (d) `telos_palindrome`: Act II siege sync + `221tel/habat` bit 5 (`0x20`) on PR_ALIGN_CHOICE_M
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_p6_a_siege", pc_id.0), 1);
        assert_eq!(crate::dialogue::run_vm(&mut r, &mut quiet, b"pr_p6_a_habpu", pc_id.0), 1);
        assert_eq!(
            read_raw_u8(&r, crate::torment_philosophy::GLOBAL_ALIGN_CHOICE_M),
            0x3F,
            "221tel bit 5 must coexist cleanly with 7b4daae5 bits 0..=3 and 204tel bit 4"
        );
        assert_ne!(
            read_raw_u8(&r, crate::telos_palindrome::GLOBAL_TEL_PALINDROME)
                & crate::telos_palindrome::PAL_BIT_SIEGE_MARSHALED,
            0
        );

        // 7. Verify zero state corruption and distinct GLOBALVARS.res number slots across all Wave 1+2 modules.
        assert_eq!(read_raw_u8(&r, crate::telos_tsf_dispatch::GLOBAL_TSF_HAIL_DONE), 1);
        assert_eq!(read_raw_u8(&r, crate::telos_tsf_dispatch::GLOBAL_CIT_TSF_OPEN), 1);
        let orb_end = crate::citadel_orbital::read_orbital_state(&r);
        assert!(orb_end.tsf_hangar_unlocked);
        assert!(orb_end.owns_any_personal_vehicle());
        assert!(orb_end.prosperity >= crate::citadel_orbital::BASELINE_PROSPERITY);

        let all_keys = [
            crate::telos_tsf_dispatch::GLOBAL_TSF_HAIL_DONE,
            crate::telos_tsf_dispatch::GLOBAL_CIT_TSF_OPEN,
            crate::telos_tsf_dispatch::GLOBAL_TSF_PATROL_Q,
            crate::telos_tsf_dispatch::GLOBAL_TSF_DISPATCH_F,
            crate::citadel_orbital::GLOBAL_CIT_INIT,
            crate::citadel_orbital::GLOBAL_CIT_MODS,
            crate::citadel_orbital::GLOBAL_CIT_VEH,
            crate::citadel_orbital::GLOBAL_CIT_VEH_OWN,
            crate::citadel_orbital::GLOBAL_CIT_V_ENG,
            crate::citadel_orbital::GLOBAL_CIT_V_WPN,
            crate::citadel_orbital::GLOBAL_CIT_V_SHD,
            crate::citadel_orbital::GLOBAL_CIT_V_ECM,
            crate::citadel_orbital::GLOBAL_CIT_PROSP,
            crate::citadel_orbital::GLOBAL_CIT_TSF_OPS,
            crate::citadel_hangar_shop::GLOBAL_CIT_SHOP_F,
            GLOBAL_REP_TSF,
            GLOBAL_REP_EXCHANGE,
            GLOBAL_REP_ITHORIANS,
            GLOBAL_REP_CZERKA,
            GLOBAL_REP_REPUBLIC,
            GLOBAL_REP_ONDERON_ROYALISTS,
            GLOBAL_REP_ONDERON_SEPARATISTS,
            GLOBAL_REP_MANDALORIANS,
            GLOBAL_REP_NAR_SHADDAA_REFUGEES,
            GLOBAL_REP_SERROCO,
            GLOBAL_REP_HUTTS,
            GLOBAL_REP_GOTO_NETWORK,
            GLOBAL_TEL_DISPUTE_Q1,
            GLOBAL_TEL_DISPUTE_Q2,
            GLOBAL_TEL_DISPUTE_Q3,
            GLOBAL_TEL_COURT_RULING,
            GLOBAL_REP_BRG_MASK,
            GLOBAL_REP_ECON_SYNC,
            GLOBAL_REP_UNLOCKED,
            GLOBAL_REP_INTRO_DONE,
            GLOBAL_REP_CIT_EX,
            GLOBAL_REP_CUST_A,
            GLOBAL_REP_CUST_B,
            crate::torment_philosophy::GLOBAL_PHIL_EPIPH,
            crate::torment_philosophy::GLOBAL_PHIL_EPIPH2,
            crate::torment_philosophy::GLOBAL_PHIL_TIER,
            crate::torment_philosophy::GLOBAL_PHIL_BONUS,
            crate::torment_philosophy::GLOBAL_ALIGN_CHOICE_M,
            crate::midgame_factions::GLOBAL_MID_FAC_A,
            crate::midgame_factions::GLOBAL_MID_FAC_B,
            crate::resonance_cascades::GLOBAL_GOTO_DIR_MASK,
            crate::resonance_cascades::GLOBAL_RES_EXEC_A,
            crate::resonance_cascades::GLOBAL_RES_EXEC_B,
            crate::resonance_cascades::GLOBAL_TEL_GOLEM_FSIGHT,
            crate::telos_palindrome::GLOBAL_TEL_PALINDROME,
            crate::telos_palindrome::GLOBAL_PAL_SIEGE_A,
            crate::telos_palindrome::GLOBAL_PAL_SIEGE_B,
        ];
        let mut used_slots = HashSet::new();
        for key in all_keys {
            assert!(key.is_ascii() && key.len() <= 21, "invalid global key: {key}");
            let slot = globals::find(&r.server.globals, key.as_bytes())
                .unwrap_or_else(|| panic!("global {key} missing from GLOBALVARS table"));
            assert!(
                used_slots.insert(slot),
                "global {key} collided on GLOBALVARS table slot {slot}"
            );
        }
    }

    #[test]
    fn strict_peragus_and_pre_droid_rescue_gate_blocks_all_rep_and_popups_then_unlocks_cleanly() {
        // 1. Peragus, Harbinger, Prologue, pre-Telos Ebon Hawk, and pre-droid Citadel MUST be 100% no-ops!
        for locked_mod in ["001ebo", "101per", "106per", "151har", "003ebo", "201tel", "202tel", "204tel"] {
            let mut r = bare_runner(locked_mod);
            if locked_mod.ends_with("tel") {
                // Even during Bay-2 rescue (3), before delivery to Habat (4) / Lorso (5), stay locked!
                write_raw_u8(&mut r, "203TEL_DroidInt_1", 3);
            }
            assert!(!is_reputation_active(&r), "{locked_mod} must keep reputation strictly inactive");
            let d = adjust_rep_with_notice(&mut r, FactionId::Ithorians, 15, "Blocked pre-unlock");
            assert_eq!(d.actual_delta, 0);
            assert_eq!(get_rep(&r, FactionId::Ithorians), 0);
            assert_eq!(crate::citadel_orbital::adjust_rep_i8(&mut r, GLOBAL_REP_TSF, 10), 0);
            assert_eq!(crate::telos_tsf_dispatch::signed_rep_add(&mut r, GLOBAL_REP_EXCHANGE, -10), 0);
            write_raw_u8(&mut r, "202TEL_Bounty_Killers", 7);
            assert!(poll_and_sync(&mut r).is_empty());
            assert!(r.server.summary_events.is_empty(), "{locked_mod} must emit ZERO flag popups");
            assert!(r.server.barks.said.is_empty(), "{locked_mod} must emit ZERO rep log notices");
            assert!(!is_faction_visible(&r, FactionId::Tsf));
        }

        // Even with PR_REP_UNLOCKED=1, Peragus/Harbinger/001ebo remain hard-blocked!
        let mut per = bare_runner("106per");
        write_raw_u8(&mut per, GLOBAL_REP_UNLOCKED, 1);
        assert!(!is_reputation_active(&per));
        assert_eq!(adjust_rep(&mut per, FactionId::Republic, 10).actual_delta, 0);
        assert!(per.server.summary_events.is_empty());

        // 2. Delivering the droid to Chodo Habat (`203TEL_DroidInt_1 = 4`) on `204tel` unlocks cleanly,
        //    emits the first White/Black Flag popups, AND triggers `pr_rep_intro` strictly ONCE!
        let mut s = Server::blank_for_test();
        s.module.name = "204tel".to_string();
        s.module.entry_area = "204tel".to_string();
        let area_id = s.ids.allocate(false);
        s.area = Some(crate::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        ));
        let pc_id = s.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        s.register_creature(pc, None);
        s.party.creatures = vec![pc_id.0];
        let mut r = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());

        write_raw_u8(&mut r, "203TEL_DroidInt_1", 4);
        assert!(is_reputation_active(&r));
        assert!(crate::undivided::poll_undivided_reactions(&mut r));
        assert_eq!(read_raw_u8(&r, GLOBAL_REP_UNLOCKED), 1);
        assert_eq!(read_raw_u8(&r, GLOBAL_REP_INTRO_DONE), 1);
        assert_eq!(get_rep(&r, FactionId::Ithorians), 8);
        assert_eq!(get_rep(&r, FactionId::Czerka), -6);
        assert!(r.server.summary_events.contains(&(SUMMARY_EVENT_REP_GAINED, FactionId::Ithorians.index() as u32)));
        assert!(r.server.summary_events.contains(&(SUMMARY_EVENT_REP_LOST, FactionId::Czerka.index() as u32)));

        // Intro proxy must be genuinely invisible (placeables.2da row 0 = PLC_Invis, NEVER Shelf_Metal_04!).
        let proxy_app = r
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .values()
            .find_map(|t| match t {
                Thing::Placeable(p) if p.object.tag.eq_ignore_ascii_case(TAG_REP_INTRO_PROXY) => {
                    Some(p.appearance)
                }
                _ => None,
            })
            .expect("pr_rep_intro_p comm proxy spawned");
        assert_eq!(proxy_app, 0, "pr_rep_intro_p must use Invisible appearance row 0");

        // Intro dialogue must be crisp 1-line pure ASCII and never re-trigger after closing!
        let intro = r.server.dialogue.custom_dlgs.get(DLG_REP_INTRO).expect("pr_rep_intro registered");
        assert_eq!(intro.entries.len(), 1);
        assert_eq!(intro.replies.len(), 1);
        assert_eq!(
            intro.entries[0].text.as_ref().unwrap().strings[0].1,
            REP_INTRO_ENTRY_TEXT.as_bytes()
        );
        assert_eq!(
            intro.replies[0].text.as_ref().unwrap().strings[0].1,
            REP_INTRO_REPLY_TEXT.as_bytes()
        );
        for node in intro.entries.iter().chain(intro.replies.iter()) {
            assert_eq!(node.sound, [0; 16], "pr_rep_intro must not attach mismatched retail VO");
            if let Some(loc) = &node.text {
                for (_, bytes) in &loc.strings {
                    assert!(bytes.is_ascii(), "pr_rep_intro must be pure ASCII");
                }
            }
        }
        r.server.dialogue.gui_state = 0;
        r.server.dialogue.gui_owner = 0;
        assert!(!poll_reputation_intro(&mut r));

        // 3. Delivering the droid to Jana Lorso (`203TEL_DroidInt_1 = 5`) awards Czerka +8 / Ithorians -8.
        let mut r_cz = bare_runner("209tel");
        write_raw_u8(&mut r_cz, "203TEL_DroidInt_1", 5);
        let _ = poll_and_sync(&mut r_cz);
        assert_eq!(get_rep(&r_cz, FactionId::Czerka), 8);
        assert_eq!(get_rep(&r_cz, FactionId::Ithorians), -8);
        assert!(r_cz.server.summary_events.contains(&(SUMMARY_EVENT_REP_GAINED, FactionId::Czerka.index() as u32)));
        assert!(r_cz.server.summary_events.contains(&(SUMMARY_EVENT_REP_LOST, FactionId::Ithorians.index() as u32)));
    }

    #[test]
    fn rep_intro_is_crisp_one_liner_and_fires_early_on_citadel_politics_never_peragus_or_custody() {
        fn runner_with_pc(module: &str) -> (Runner, u32) {
            let mut s = Server::blank_for_test();
            s.module.name = module.to_string();
            s.module.entry_area = module.to_string();
            let area_id = s.ids.allocate(false);
            s.area = Some(crate::server::SimArea::new(
                tsl_world::Area::new(area_id),
                tsl_walkmesh::test_mesh::two_rooms(),
            ));
            let pc_id = s.ids.allocate(false);
            let mut pc = tsl_world::Creature::new(pc_id);
            pc.stats.is_pc = 1;
            pc.player_created = 1;
            pc.party_member = 1;
            s.register_creature(pc, None);
            s.party.creatures = vec![pc_id.0];
            s.party.controlled = Some(pc_id.0);
            (
                Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap()),
                pc_id.0,
            )
        }

        // 1. Peragus, Harbinger, Prologue, and pre-Telos Ebon Hawk MUST stay 100% immune.
        for blocked in ["001ebo", "101per", "106per", "151har", "003ebo"] {
            let (mut r, _) = runner_with_pc(blocked);
            write_raw_u8(&mut r, "200TEL_Moza", 1);
            assert!(!is_citadel_rep_intro_ready(&r), "{blocked} must never ready pr_rep_intro");
            assert!(!poll_reputation_intro(&mut r), "{blocked} must never fire pr_rep_intro");
            assert_eq!(read_raw_u8(&r, GLOBAL_REP_INTRO_DONE), 0);
        }

        // 2. TSF impound (`201tel`), holding cell (`202tel`), and house arrest (`203tel`) with
        //    no faction lead globals yet MUST stay silent.
        for custody in ["201tel", "202tel", "203tel"] {
            let (mut r, _) = runner_with_pc(custody);
            assert!(!is_citadel_rep_intro_ready(&r), "{custody} pre-custody must stay silent");
            assert!(!poll_reputation_intro(&mut r));
        }

        // 3. Bay-2 -> 204tel/209tel auto-transition (`203TEL_DroidInt_1 == 3`) MUST NOT be interrupted!
        for bay_mod in ["201tel", "204tel", "209tel"] {
            let (mut r, _) = runner_with_pc(bay_mod);
            write_raw_u8(&mut r, "203TEL_DroidInt_1", 3);
            assert!(!is_citadel_rep_intro_ready(&r), "DroidInt_1==3 must hold during transition");
            assert!(!poll_reputation_intro(&mut r));
        }

        // 4. Fires early right as Citadel politics begin (Moza call, Czerka call, accepting Habat/Lorso
        //    quest `DroidInt_1 == 1/2`, or stepping into `204tel`/`209tel` post-custody!).
        let early_cases: &[(&str, Option<(&str, u8)>)] = &[
            ("203tel", Some(("200TEL_Moza", 1))),
            ("203tel", Some(("203TEL_Moza_Call", 1))),
            ("203tel", Some(("203TEL_Czerka_Call", 1))),
            ("202tel", Some(("203TEL_DroidInt_1", 1))),
            ("201tel", Some(("203TEL_DroidInt_1", 2))),
            ("204tel", None),
            ("209tel", None),
        ];
        for &(module, flag) in early_cases {
            let (mut r, _pc) = runner_with_pc(module);
            if let Some((k, v)) = flag {
                write_raw_u8(&mut r, k, v);
            }
            assert!(is_citadel_rep_intro_ready(&r), "{module} ({flag:?}) must trigger early intro");
            assert!(poll_reputation_intro(&mut r));
            assert_eq!(read_raw_u8(&r, GLOBAL_REP_INTRO_DONE), 1);

            let dlg = r.server.dialogue.custom_dlgs.get(DLG_REP_INTRO).expect("pr_rep_intro");
            assert_eq!(dlg.entries.len(), 1, "must be a crisp 1-entry notice");
            assert_eq!(dlg.replies.len(), 1, "must have a single Continue. reply");
            let entry_txt = std::str::from_utf8(&dlg.entries[0].text.as_ref().unwrap().strings[0].1).unwrap();
            let reply_txt = std::str::from_utf8(&dlg.replies[0].text.as_ref().unwrap().strings[0].1).unwrap();
            assert_eq!(entry_txt, REP_INTRO_ENTRY_TEXT);
            assert_eq!(reply_txt, REP_INTRO_REPLY_TEXT);
            assert!(!entry_txt.contains("Chodo Habat") && !entry_txt.contains("Jana Lorso"));
            assert!(!entry_txt.contains("Restoration Droid") && !entry_txt.contains("BRIEFING"));

            // Clicking `Continue.` ends the dialogue cleanly without hanging gui_state.
            let owner = r.server.dialogue.gui_owner;
            let mut quiet = crate::script::Quiet;
            let _ = crate::dialogue::reply(&mut r, &mut quiet, owner, crate::dialogue::PLAYER, 0);
            r.server.dialogue.gui_state = 0;
            r.server.dialogue.gui_owner = 0;
            assert!(!poll_reputation_intro(&mut r), "must never re-trigger once shown");
        }

        // 5. Post-Citadel late-campaign saves silently mark PR_REP_INTRO_DONE = 1 without popping up.
        let (mut late, _) = runner_with_pc("301nar");
        assert!(!poll_reputation_intro(&mut late));
        assert_eq!(read_raw_u8(&late, GLOBAL_REP_INTRO_DONE), 1);

        // 6. Pre-Wave-5 late-campaign saves returning to Citadel Station (`202tel` / `204tel` with
        //    `262TEL_Escape_Telos = 1`) MUST silently latch `PR_REP_INTRO_DONE = 1` without popping!
        for ret_mod in ["202tel", "204tel"] {
            let (mut ret, _) = runner_with_pc(ret_mod);
            write_raw_u8(&mut ret, "262TEL_Escape_Telos", 1);
            write_raw_u8(&mut ret, "203TEL_DroidInt_1", 4);
            assert!(
                !poll_reputation_intro(&mut ret),
                "{ret_mod} with 262TEL_Escape_Telos=1 must not belatedly pop pr_rep_intro"
            );
            assert_eq!(
                read_raw_u8(&ret, GLOBAL_REP_INTRO_DONE),
                1,
                "{ret_mod} with 262TEL_Escape_Telos=1 must silently latch PR_REP_INTRO_DONE = 1"
            );
            assert_eq!(ret.server.dialogue.gui_state, 0);
        }
    }

    #[test]
    fn retail_bug_fixes_and_custom_quest_hooks_are_accurate_and_idempotent() {
        // Bug Fix #1: `203TEL_Czerka_Attack == 1` is Czerka raiding 204tel on ITHORIAN path (NOT Czerka victory!).
        let mut r = bare_runner("204tel");
        write_raw_u8(&mut r, GLOBAL_REP_UNLOCKED, 1);
        write_raw_u8(&mut r, "203TEL_Czerka_Attack", 1);
        let _ = poll_and_sync(&mut r);
        assert_eq!(get_rep(&r, FactionId::Czerka), 0, "Czerka_Attack==1 must NEVER falsely award Czerka!");
        assert_eq!(read_raw_u8(&r, GLOBAL_REP_APPLIED_B) & LEDGER_B_CITADEL_CZERKA, 0);
        // Completing the defense (`204TEL_Mercs_Dead == 3`) awards Ithorian Victory cleanly!
        write_raw_u8(&mut r, "204TEL_Mercs_Dead", 3);
        let _ = poll_and_sync(&mut r);
        assert_eq!(get_rep(&r, FactionId::Ithorians), 15);
        assert_eq!(get_rep(&r, FactionId::Czerka), -10);
        assert_ne!(read_raw_u8(&r, GLOBAL_REP_APPLIED_B) & LEDGER_B_CITADEL_ITHORIAN, 0);

        // Bug Fix #2: `202TEL_Batono == 14` is Jana Lorso's betrayal branch (NEVER TSF!).
        let mut r_bat = bare_runner("209tel");
        write_raw_u8(&mut r_bat, GLOBAL_REP_UNLOCKED, 1);
        write_raw_u8(&mut r_bat, "202TEL_Batono", 14);
        let _ = poll_and_sync(&mut r_bat);
        assert_eq!(get_rep(&r_bat, FactionId::Czerka), 8);
        assert_eq!(get_rep(&r_bat, FactionId::Tsf), -8);
        assert_eq!(get_rep(&r_bat, FactionId::Ithorians), -4);
        assert_ne!(read_raw_u8(&r_bat, GLOBAL_REP_APPLIED_A) & LEDGER_A_BATONO_LORSO, 0);
        assert_eq!(read_raw_u8(&r_bat, GLOBAL_REP_APPLIED_A) & LEDGER_A_BATONO_TSF, 0);

        // Bug Fix #3: Samhan `200TEL_Sting == 8` (fake sting items handed over by Grenn) must NOT
        // prematurely trigger `LEDGER_A_SAMHAN_BUSTED` OR `M1..M3` theft penalties until `9..=15`!
        let mut r_sting = bare_runner("202tel");
        write_raw_u8(&mut r_sting, GLOBAL_REP_UNLOCKED, 1);
        write_raw_u8(&mut r_sting, "200TEL_Sting", 8);
        write_raw_u8(&mut r_sting, "200TEL_SmugglingM1", 3);
        assert!(poll_and_sync(&mut r_sting).is_empty(), "Sting==8 must not prematurely fire bust or M1 theft");
        assert_eq!(read_raw_u8(&r_sting, GLOBAL_REP_APPLIED_A) & LEDGER_A_SAMHAN_BUSTED, 0);
        write_raw_u8(&mut r_sting, "200TEL_Sting", 9);
        let _ = poll_and_sync(&mut r_sting);
        assert_eq!(get_rep(&r_sting, FactionId::Tsf), 12);
        assert_eq!(get_rep(&r_sting, FactionId::Exchange), -15);
        assert_ne!(read_raw_u8(&r_sting, GLOBAL_REP_APPLIED_A) & LEDGER_A_SAMHAN_BUSTED, 0);

        // Bug Fix #3b: Samhan `200TEL_Smuggling == 11` (raid survival) + M1 theft when NOT on Sting==8.
        let mut r_sam = bare_runner("202tel");
        write_raw_u8(&mut r_sam, GLOBAL_REP_UNLOCKED, 1);
        write_raw_u8(&mut r_sam, "200TEL_SmugglingM1", 3);
        write_raw_u8(&mut r_sam, "200TEL_Smuggling", 11);
        let _ = poll_and_sync(&mut r_sam);
        assert_eq!(get_rep(&r_sam, FactionId::Exchange), 17); // +3 M1 + +14 Samhan helped
        assert_eq!(get_rep(&r_sam, FactionId::Ithorians), -5); // -5 M1
        assert_eq!(get_rep(&r_sam, FactionId::Tsf), -10);
        assert_ne!(read_raw_u8(&r_sam, GLOBAL_REP_APPLIED_A) & LEDGER_A_SAMHAN_HELPED, 0);

        // Bug Fix #4: Sequential Luxa -> Slusk kill in `208tel` reconciles +15 -> -25 Exchange & +6 TSF!
        let mut r_ex = bare_runner("208tel");
        write_raw_u8(&mut r_ex, GLOBAL_REP_UNLOCKED, 1);
        write_raw_u8(&mut r_ex, "207TEL_Destroy_Luxa", 1);
        let _ = poll_and_sync(&mut r_ex);
        assert_eq!(get_rep(&r_ex, FactionId::Exchange), 15);
        assert_ne!(read_raw_u8(&r_ex, GLOBAL_REP_APPLIED_A) & LEDGER_A_EXCHANGE_SIDED, 0);
        write_raw_u8(&mut r_ex, "203TEL_Slusk_Dead", 1);
        let _ = poll_and_sync(&mut r_ex);
        assert_eq!(get_rep(&r_ex, FactionId::Exchange), -25);
        assert_eq!(get_rep(&r_ex, FactionId::Tsf), 6);
        assert_ne!(read_raw_u8(&r_ex, GLOBAL_REP_APPLIED_A) & LEDGER_A_EXCHANGE_BOTH_DEAD, 0);
        assert!(poll_and_sync(&mut r_ex).is_empty(), "both-dead reconciliation must be idempotent");

        // Custom PR quests (`PR_REP_CUST_A/B`) apply idempotently once on post-Citadel modules!
        let mut r_cust = bare_runner("301nar");
        write_raw_u8(&mut r_cust, GLOBAL_PIR_STAGE, PIR_DONE_LIGHT);
        write_raw_u8(&mut r_cust, GLOBAL_NAR_PICKPOCK, PICKPOCK_LIGHT);
        write_raw_u8(&mut r_cust, GLOBAL_SPACE_MISSIONS, 1 << 4); // DxunMandalorianRaid
        let first = poll_and_sync(&mut r_cust);
        assert!(!first.is_empty());
        assert_eq!(get_rep(&r_cust, FactionId::Tsf), 10);
        assert_eq!(get_rep(&r_cust, FactionId::Republic), 8);
        assert_eq!(get_rep(&r_cust, FactionId::Exchange), -8);
        assert_eq!(get_rep(&r_cust, FactionId::NarShaddaaRefugees), 6);
        assert_eq!(get_rep(&r_cust, FactionId::Mandalorians), 12);
        assert!(poll_and_sync(&mut r_cust).is_empty(), "custom quest sync must be strictly idempotent");
    }

    #[test]
    fn entry138_rule12_rule9_and_entry107_core_invariants() {
        // 1. Entry #107 pure core helpers work without Runner/Server state.
        assert_eq!(core::clamp_rep_score(140), 100);
        assert_eq!(core::clamp_rep_score(-150), -100);
        assert_eq!(core::apply_rep_delta(92, 20), (100, 8));
        assert_eq!(core::apply_rep_delta(-95, -20), (-100, -5));
        assert!(core::is_pre_telos_module_code("105per"));
        assert!(core::is_pre_telos_module_code("152har"));
        assert!(!core::is_pre_telos_module_code("202tel"));
        assert!(core::is_post_citadel_module_code("301nar"));
        assert!(core::is_post_citadel_module_code("262tel"));
        assert!(!core::is_post_citadel_module_code("201tel"));

        // 2. Entry #138 Hardened Rule 12 & Rule 9 brevity check on dossier, notices & intro dlg.
        let banned = [
            "echo",
            "wound",
            "cold fracture",
            "cold shear",
            "hollow pull",
            "unbroken chain",
            "encrypted shadow ledger",
            "shadow stabilization apex",
            "exchange shadow fleet",
        ];
        let mut r = bare_runner("202tel");
        write_raw_u8(&mut r, GLOBAL_REP_UNLOCKED, 1);
        write_raw_u8(&mut r, GLOBAL_GOTO_UNLOCKED, 1);
        let _ = set_rep(&mut r, FactionId::Tsf, 20);
        let _ = set_rep(&mut r, FactionId::GotoShadowNetwork, 15);

        let intro = build_reputation_intro_dlg(&r);
        let intro_txt = String::from_utf8_lossy(&intro.entries[0].text.as_ref().unwrap().strings[0].1);
        assert!(intro_txt.len() <= 120 && intro_txt.is_ascii());

        let doss = build_faction_dossier_dlg(&r);
        for (i, e) in doss.entries.iter().enumerate() {
            let t = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
            assert!(t.is_ascii(), "dossier E{i} non-ASCII");
            let low = t.to_ascii_lowercase();
            for b in banned {
                assert!(!low.contains(b), "dossier E{i} contains Entry #138 banned phrase `{b}`");
            }
        }
        let notice = format_rep_notice(
            FactionId::Tsf,
            6,
            26,
            FactionStanding::Trusted,
            "Land Court Compromise: Covert Charter Brokerage",
        );
        assert!(notice.is_ascii() && notice.len() <= 160);
    }
}
