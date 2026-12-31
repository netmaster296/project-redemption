//! Galaxy-Wide 12-Faction Reputation System & Force Sight x G0-T0 Resonance Engine
//! (**The Telos Palindrome**).
//!
//! Tracks the Exile's political, criminal, military, and covert standing across all 12 canonical
//! KOTOR II factions from the first bounties on Telos Citadel Station (`201tel`-`209tel`) through
//! the Telos Surface 3-Quest Dispute & Land Court Mediation (`231tel`-`233tel`), across Nar
//! Shaddaa, Onderon/Dxun, and Dantooine, culminating in the **Telos Palindrome** when Darth
//! Nihilus's *Ravager* strikes Citadel Station right after Atris's Polar Academy confrontation.
//!
//! ## Persistence (`GLOBALVARS.res`)
//! - All 12 reputation scores persist directly inside `tsl_nwscript::commands::globals::Image`
//!   as signed `i8` bytes (`-100..=+100`) stored in `KIND_NUMBER` slots under `<= 21`-byte ASCII
//!   keys (`PR_REP_*`), matching KOTOR II's native `GetGlobalNumber` sign-extension (`0 == Neutral`).
//! - Idempotent event ledger bitmasks (`PR_REP_APPLIED_A`, `PR_REP_APPLIED_B`, `PR_REP_APPLIED_C`)
//!   guarantee that completed retail quests, bounties, and mediation rulings NEVER double-count
//!   across save/load or repeated per-tick evaluations.
//! - Retail KOTOR II flags that mix `KIND_BOOLEAN` (e.g. `203TEL_Slusk_Dead`, `207TEL_Destroy_Luxa`,
//!   `202TEL_Samhan_Gone`, `203TEL_Batono_Lorso`) and `KIND_NUMBER` (e.g. `202TEL_Bounty_Killers`,
//!   `200TEL_Sting`, `200TEL_Smuggling`, `203TEL_Habat`, `200TEL_Fuel`) are read transparently via
//!   [`read_global_any`].
//!
//! ## Force Sight x G0-T0 Resonance Engine
//! - **Force Sight** (`PR_FORCE_SIGHT` -- unlocked early via the Awakened Tank Golem INT 16 path
//!   on Telos OR later via Visas Marr / Kreia) allows the Exile to perceive cross-planetary
//!   **Resonance Nodes** linking early decisions to midgame planetary unlocks.
//! - **G0-T0's Shadow Network** (`FactionId::GotoShadowNetwork`, locked until G0-T0 joins the
//!   party in `PARTYTABLE.res` slot `NPC_G0T0 = 3` or Nar Shaddaa completion) turns Force Sight
//!   perception into covert galactic leverage -- shifting reinforcements, orbital fuel readiness,
//!   and *Ravager* sabotage at [`RavagerSiegeConvergence`].

use tsl_nwscript::commands::globals::{
    self, Found, Image, KIND_BOOLEAN, KIND_NUMBER,
};
use tsl_sim::disturbances::{GLOBAL_FORCE_SIGHT, has_force_sight};
use tsl_sim::script::Runner;

// ====================================================================================================
// Global Variable Keys (Strictly <= 21 ASCII bytes for CSWGlobalVariableTable / GLOBALVARS.res)
// ====================================================================================================

/// Maximum safe ASCII byte length for a `GLOBALVARS.res` identifier (`ENTRY_WORD = 0x16`, minus NUL).
pub const MAX_GLOBAL_KEY_BYTES: usize = 21;

/// Vanilla KOTOR II `PARTYTABLE.res` slot index for G0-T0 (`NPC_NAMES[3] == "G0-T0"`).
pub const NPC_G0T0: usize = 3;

// --- 12 Faction Reputation Score Globals (KIND_NUMBER, signed i8 in -100..=+100) --------------------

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

// --- Idempotent Ledger & Resonance Persistence Globals (KIND_NUMBER, raw u8 bitmasks) ---------------

/// Ledger A (`u8` bitmask): Telos Citadel bounties, Samhan, Luxa/Slusk, Vogga Fuel.
pub const GLOBAL_REP_APPLIED_A: &str = "PR_REP_APPLIED_A";
/// Ledger B (`u8` bitmask): Telos Citadel Ithorian/Czerka, Telos Surface Q1..Q3, Land Court, G0-T0 unlock.
pub const GLOBAL_REP_APPLIED_B: &str = "PR_REP_APPLIED_B";
/// Ledger C (`u8` bitmask): Midgame galactic outcomes (Nar Shaddaa, Onderon, Dxun, Dantooine, G0-T0).
pub const GLOBAL_REP_APPLIED_C: &str = "PR_REP_APPLIED_C";
/// Triggered Resonance Nodes low bitmask (`ResonanceId` 0..8).
pub const GLOBAL_RESONANCE_A: &str = "PR_RESONANCE_A";
/// Triggered Resonance Nodes high bitmask (`ResonanceId` 8..12).
pub const GLOBAL_RESONANCE_B: &str = "PR_RESONANCE_B";
/// Explicit cache/override (`1` = G0-T0 Shadow Network unlocked in this campaign).
pub const GLOBAL_GOTO_UNLOCKED: &str = "PR_GOTO_UNLOCKED";
/// Early Force Sight grant from `@golem-narrative`'s Awakened Tank Golem INT 16 path (`232tel`).
pub const GLOBAL_TEL_GOLEM_FSIGHT: &str = "PR_TEL_GOLEM_FSIGHT";

// --- Telos Surface 3-Quest Ithorian vs. Czerka Dispute & Land Court Mediation Globals ---------------

/// Surface Quest 1 (`231tel` Restoration Shield Aquifer Diversion):
/// `0` = pending, `1` = Ithorian aquifer, `2` = Czerka salvage tap, `3` = metered Republic load-split.
pub const GLOBAL_TEL_DISPUTE_Q1: &str = "PR_TEL_DISPUTE_Q1";
/// Surface Quest 2 (`233tel` Canyon Salvage & Eco-Zone Boundary Markers):
/// `0` = pending, `1` = Ithorian boundary restored, `2` = Czerka claim secured, `3` = TSF/Republic audit.
pub const GLOBAL_TEL_DISPUTE_Q2: &str = "PR_TEL_DISPUTE_Q2";
/// Surface Quest 3 (`232tel` Military Sublevel Reclamation Charter):
/// `0` = pending, `1` = Ithorian reclamation telemetry, `2` = Czerka military salvage, `3` = Republic/G0-T0 seal.
pub const GLOBAL_TEL_DISPUTE_Q3: &str = "PR_TEL_DISPUTE_Q3";
/// Telos Land Court Mediation Ruling:
/// `0` = pending, `1` = Ruled for Ithorians (`+20 Ithorians / -30 Czerka`),
/// `2` = Ruled for Czerka (`+20 Czerka / -30 Ithorians`),
/// `3` = High-INT / Persuade Third-Way Compromise (`-10 Ithorians / -10 Czerka / +10 Republic / +10 G0-T0`).
pub const GLOBAL_TEL_COURT_RULING: &str = "PR_TEL_COURT_RULING";

/// Every Project Redemption global key owned by this module (verified `<= 21` ASCII bytes).
pub const ALL_MANAGED_GLOBAL_KEYS: [&str; 22] = [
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
];

// --- Ledger Bit Definitions -------------------------------------------------------------------------

const LEDGER_A_BOUNTY_KILLERS: u8 = 1 << 0;
const LEDGER_A_BATONO_TSF: u8 = 1 << 1;
const LEDGER_A_BATONO_LORSO: u8 = 1 << 2;
const LEDGER_A_SAMHAN_BUSTED: u8 = 1 << 3;
const LEDGER_A_SAMHAN_HELPED: u8 = 1 << 4;
const LEDGER_A_EXCHANGE_SIDED: u8 = 1 << 5;
const LEDGER_A_EXCHANGE_BOTH_DEAD: u8 = 1 << 6;
const LEDGER_A_FUEL_VOGGA: u8 = 1 << 7;

const LEDGER_B_CITADEL_ITHORIAN: u8 = 1 << 0;
const LEDGER_B_CITADEL_CZERKA: u8 = 1 << 1;
const LEDGER_B_SURFACE_Q1: u8 = 1 << 2;
const LEDGER_B_SURFACE_Q2: u8 = 1 << 3;
const LEDGER_B_SURFACE_Q3: u8 = 1 << 4;
const LEDGER_B_COURT_MEDIATION: u8 = 1 << 5;
const LEDGER_B_GOTO_UNLOCKED: u8 = 1 << 6;
const LEDGER_B_ATRIS_CONFRONTED: u8 = 1 << 7;

const LEDGER_C_NS_REFUGEES: u8 = 1 << 0;
const LEDGER_C_NS_SERROCO: u8 = 1 << 1;
const LEDGER_C_NS_EXCHANGE: u8 = 1 << 2;
const LEDGER_C_NS_HUTTS: u8 = 1 << 3;
const LEDGER_C_ONDERON_WAR: u8 = 1 << 4;
const LEDGER_C_DXUN_MANDOS: u8 = 1 << 5;
const LEDGER_C_DANTOOINE_KHOONDA: u8 = 1 << 6;
const LEDGER_C_GOTO_STABILIZATION: u8 = 1 << 7;

// --- Reputation Bounds & Balanced Pacing Thresholds -------------------------------------------------

pub const REP_MIN: i8 = -100;
pub const REP_MAX: i8 = 100;

/// Standing tier boundaries (standard factions).
pub const TIER_HATED_MAX: i8 = -60;
pub const TIER_HOSTILE_MAX: i8 = -25;
pub const TIER_WARY_MAX: i8 = -10;
pub const TIER_FAVORED_MIN: i8 = 10;
pub const TIER_TRUSTED_MIN: i8 = 25;
pub const TIER_REVERED_MIN: i8 = 50;

/// G0-T0 Shadow Network standing boundary once unlocked (`Active` below, `Ascendant` at/above).
pub const GOTO_ASCENDANT_MIN: i8 = 35;

/// Balanced midgame content unlock thresholds (achievable through *reasonable* faction play,
/// never requiring 100% obsessive min-maxing).
pub const UNLOCK_TIER_FAVORED_CONTENT: i8 = 15;
pub const UNLOCK_TIER_TRUSTED_CONTENT: i8 = 30;
pub const UNLOCK_TIER_REVERED_CONTENT: i8 = 50;

/// Telos Surface Dispute Quest resolution codes (`PR_TEL_DISPUTE_Q1..3`).
pub const DISPUTE_UNRESOLVED: u8 = 0;
pub const DISPUTE_ITHORIAN: u8 = 1;
pub const DISPUTE_CZERKA: u8 = 2;
pub const DISPUTE_BALANCED_COMPROMISE: u8 = 3;

/// Telos Land Court Mediation ruling codes (`PR_TEL_COURT_RULING`).
pub const COURT_PENDING: u8 = 0;
pub const COURT_RULING_ITHORIANS: u8 = 1;
pub const COURT_RULING_CZERKA: u8 = 2;
pub const COURT_RULING_THIRD_WAY_COMPROMISE: u8 = 3;

// ====================================================================================================
// Canonical 12 Factions, Standings & Theaters
// ====================================================================================================

/// Primary galactic theater associated with a faction or Resonance link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlanetTheater {
    Telos,
    NarShaddaa,
    OnderonDxun,
    Dantooine,
    GalaxyWide,
}

impl PlanetTheater {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Telos => "Telos IV",
            Self::NarShaddaa => "Nar Shaddaa",
            Self::OnderonDxun => "Onderon / Dxun",
            Self::Dantooine => "Dantooine",
            Self::GalaxyWide => "Galaxy-Wide",
        }
    }
}

/// All 12 canonical KOTOR II factions tracked by the Project Redemption reputation engine.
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
    /// Ordered list of all 12 canonical factions.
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

    pub const COUNT: usize = 12;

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

    /// Exact `<= 21`-byte `GLOBALVARS.res` key storing this faction's signed `i8` score.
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

    pub const fn home_theater(self) -> PlanetTheater {
        match self {
            Self::Tsf | Self::Ithorians | Self::Czerka => PlanetTheater::Telos,
            Self::NarShaddaaRefugees | Self::Serroco | Self::Hutts => PlanetTheater::NarShaddaa,
            Self::OnderonRoyalists | Self::OnderonSeparatists | Self::Mandalorians => {
                PlanetTheater::OnderonDxun
            }
            Self::Exchange | Self::Republic | Self::GotoShadowNetwork => PlanetTheater::GalaxyWide,
        }
    }

    /// Crisp KOTOR II-harmonized RGB UI accent for HUD toasts and Journal overview rows.
    pub const fn accent_rgb(self) -> [f32; 3] {
        match self {
            Self::Tsf => [0.36, 0.72, 0.96],                // Citadel security cyan-steel
            Self::Exchange => [0.92, 0.30, 0.28],           // Syndicate crimson
            Self::Ithorians => [0.34, 0.84, 0.56],          // Restoration emerald
            Self::Czerka => [0.88, 0.66, 0.24],             // Corporate brass-amber
            Self::Republic => [0.46, 0.78, 1.00],           // Republic cerulean
            Self::OnderonRoyalists => [0.82, 0.58, 0.92],   // Iziz royal amethyst-gold
            Self::OnderonSeparatists => [0.94, 0.44, 0.22], // Vaklu insurgent rust-orange
            Self::Mandalorians => [0.76, 0.78, 0.84],       // Beskar iron-silver
            Self::NarShaddaaRefugees => [0.64, 0.82, 0.74], // Weathered sage
            Self::Serroco => [0.84, 0.50, 0.32],            // Veteran ochre-bronze
            Self::Hutts => [0.68, 0.80, 0.26],              // Cartel chartreuse-gold
            Self::GotoShadowNetwork => [0.78, 0.40, 1.00],  // Shadow Force-Sight violet
        }
    }

    pub const fn is_shadow_network(self) -> bool {
        matches!(self, Self::GotoShadowNetwork)
    }
}

/// Qualitative standing tier derived from a faction's numeric score (and lock state for G0-T0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FactionStanding {
    Hated,
    Hostile,
    Wary,
    Neutral,
    Favored,
    Trusted,
    Revered,
    /// `GotoShadowNetwork` before G0-T0 joins the party.
    Locked,
    /// `GotoShadowNetwork` unlocked and operational (`< +35`).
    Active,
    /// `GotoShadowNetwork` operating at galaxy-shaping peak (`>= +35`).
    Ascendant,
}

impl FactionStanding {
    /// Computes standing tier from a score (`-100..=+100`), honoring G0-T0 lock gating.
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

/// Content-gating unlock milestones (deliberately balanced for natural, non-min-maxed play).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ContentUnlockTier {
    /// No positive unlock threshold cleared yet (`< +15`).
    None,
    /// Reasonable early/midgame commitment (`>= +15`): opens contacts, intel, side paths.
    FavoredContent,
    /// Strong planetary commitment (`>= +30`): opens high-tier contracts, fleet/garrison backing.
    TrustedContent,
    /// Defining faction champion (`>= +50`): opens maximum Palindrome siege assets.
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

    pub const fn next_threshold(score: i8, faction: FactionId, goto_unlocked: bool) -> Option<i8> {
        if faction.is_shadow_network() {
            if !goto_unlocked {
                return None;
            }
            return if score < GOTO_ASCENDANT_MIN {
                Some(GOTO_ASCENDANT_MIN)
            } else {
                None
            };
        }
        if score < UNLOCK_TIER_FAVORED_CONTENT {
            Some(UNLOCK_TIER_FAVORED_CONTENT)
        } else if score < UNLOCK_TIER_TRUSTED_CONTENT {
            Some(UNLOCK_TIER_TRUSTED_CONTENT)
        } else if score < UNLOCK_TIER_REVERED_CONTENT {
            Some(UNLOCK_TIER_REVERED_CONTENT)
        } else {
            None
        }
    }
}

// ====================================================================================================
// HUD Toast, Journal Overview & Snapshot Types
// ====================================================================================================

/// Single reputation-change notification ready for HUD toast stacks and feedback logs.
#[derive(Clone, Debug, PartialEq)]
pub struct FactionRepToast {
    pub faction: FactionId,
    pub delta: i8,
    pub new_score: i8,
    pub standing: FactionStanding,
    pub reason: String,
    pub summary_line: String,
    pub accent_rgb: [f32; 3],
}

/// Summary row for the Journal Factions panel or Echo-Map overlay drawer.
#[derive(Clone, Debug, PartialEq)]
pub struct FactionOverviewRow {
    pub faction: FactionId,
    pub display_name: &'static str,
    pub short_label: &'static str,
    pub theater: PlanetTheater,
    pub score: i8,
    pub standing: FactionStanding,
    pub standing_label: &'static str,
    pub unlock_tier: ContentUnlockTier,
    pub locked: bool,
    pub next_unlock_threshold: Option<i8>,
    pub active_resonances: usize,
    pub accent_rgb: [f32; 3],
}

/// Named ledger events applied during a synchronization pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LedgerEvent {
    TelosEscapedCriminalsSolved,
    TelosBatonoReturnedToTsf,
    TelosBatonoGivenToLorso,
    TelosSamhanBusted,
    TelosSamhanHelped,
    TelosExchangeBackedOneSide,
    TelosExchangeKilledBothLuxaAndSlusk,
    TelosVoggaFuelSecured,
    TelosCitadelAidedIthorians,
    TelosCitadelAidedCzerka,
    TelosSurfaceDisputeQ1,
    TelosSurfaceDisputeQ2,
    TelosSurfaceDisputeQ3,
    TelosLandCourtMediation,
    GotoShadowNetworkUnlocked,
    AtrisPolarConfrontationRecorded,
    NarShaddaaRefugeesResolved,
    NarShaddaaSerrocoResolved,
    NarShaddaaExchangeMilestone,
    NarShaddaaHuttsResolved,
    OnderonCivilWarResolved,
    DxunMandaloriansResolved,
    DantooineKhoondaResolved,
    GotoGalacticStabilizationPaid,
}

/// Result returned by [`sync_from_telos_globals`] / [`sync_from_galactic_globals`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FactionSyncReport {
    pub toasts: Vec<FactionRepToast>,
    pub applied_events: Vec<LedgerEvent>,
}

/// Immutable point-in-time snapshot of all 12 factions and core campaign gates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactionSnapshot {
    pub scores: [i8; FactionId::COUNT],
    pub goto_recruited: bool,
    pub force_sight_unlocked: bool,
    pub court_ruling: u8,
    pub surface_disputes_resolved: u8,
    pub fuel_secured: bool,
    pub atris_outcome: AtrisOutcome,
    pub ledger_a: u8,
    pub ledger_b: u8,
    pub ledger_c: u8,
}

impl Default for FactionSnapshot {
    fn default() -> Self {
        Self {
            scores: [0; FactionId::COUNT],
            goto_recruited: false,
            force_sight_unlocked: false,
            court_ruling: COURT_PENDING,
            surface_disputes_resolved: 0,
            fuel_secured: false,
            atris_outcome: AtrisOutcome::Unresolved,
            ledger_a: 0,
            ledger_b: 0,
            ledger_c: 0,
        }
    }
}

impl FactionSnapshot {
    pub fn score(&self, faction: FactionId) -> i8 {
        self.scores[faction.index()]
    }

    pub fn standing(&self, faction: FactionId) -> FactionStanding {
        FactionStanding::from_score(faction, self.score(faction), self.goto_recruited)
    }

    pub fn unlock_tier(&self, faction: FactionId) -> ContentUnlockTier {
        if faction.is_shadow_network() && !self.goto_recruited {
            return ContentUnlockTier::None;
        }
        ContentUnlockTier::from_score(self.score(faction))
    }

    pub fn is_goto_network_unlocked(&self) -> bool {
        self.goto_recruited
    }

    /// Builds UI-ready overview rows for all 12 factions, incorporating active Resonance counts.
    pub fn overview_rows(&self, resonances: &[ResonanceEvaluation]) -> Vec<FactionOverviewRow> {
        FactionId::ALL
            .iter()
            .map(|&faction| {
                let score = self.score(faction);
                let locked = faction.is_shadow_network() && !self.goto_recruited;
                let standing = self.standing(faction);
                let active_resonances = resonances
                    .iter()
                    .filter(|r| {
                        r.status == ResonanceStatus::Active && r.def.involves_faction(faction)
                    })
                    .count();
                FactionOverviewRow {
                    faction,
                    display_name: faction.display_name(),
                    short_label: faction.short_label(),
                    theater: faction.home_theater(),
                    score,
                    standing,
                    standing_label: standing.label(),
                    unlock_tier: self.unlock_tier(faction),
                    locked,
                    next_unlock_threshold: ContentUnlockTier::next_threshold(
                        score,
                        faction,
                        self.goto_recruited,
                    ),
                    active_resonances,
                    accent_rgb: faction.accent_rgb(),
                }
            })
            .collect()
    }
}

/// Resolution of the Exile's confrontation with Atris at the Polar Academy (`262tel`),
/// occurring immediately before Darth Nihilus's *Ravager* strikes Telos Citadel Station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtrisOutcome {
    /// Player has not yet returned to confront Atris in the Polar Academy.
    Unresolved,
    /// Exile spared Atris and shattered the Sith holocrons' hold (`262TEL_Atris_End > 0`, alive).
    Redeemed,
    /// Exile executed Atris in the Polar Academy (`262TEL_Atris_Dead > 0` or `000_Atris_Dead > 0`).
    Slain,
    /// Exile confronted Atris with Undivided clarity (high `PR_UNDIVIDED_PTS` + Atris survived).
    UndividedJudgment,
}

// ====================================================================================================
// Low-Level GLOBALVARS.res Helpers (Exact Signed i8 + Dual-Kind Retail Global Reader)
// ====================================================================================================

fn ensure_number_global(img: &mut Image, name: &str) {
    let bytes = name.as_bytes();
    debug_assert!(
        bytes.len() <= MAX_GLOBAL_KEY_BYTES && bytes.is_ascii(),
        "global key '{name}' exceeds {MAX_GLOBAL_KEY_BYTES}-byte GLOBALVARS.res limit"
    );
    if globals::find(img, bytes).is_none() {
        let _ = globals::add(img, bytes, KIND_NUMBER);
    }
}

/// Ensures all 12 faction reputation keys, ledger bitmasks, dispute globals, and resonance masks
/// are registered as `KIND_NUMBER` entries inside `img` (`GLOBALVARS.res`).
pub fn ensure_faction_globals(img: &mut Image) {
    for key in ALL_MANAGED_GLOBAL_KEYS {
        ensure_number_global(img, key);
    }
}

/// Reads a raw `u8` from a `KIND_NUMBER` global (`0` if absent).
pub fn read_raw_u8(img: &Image, name: &str) -> u8 {
    globals::get_value_number(img, name.as_bytes()).1
}

/// Writes a raw `u8` to a `KIND_NUMBER` global, registering the slot first if missing.
pub fn write_raw_u8(img: &mut Image, name: &str, value: u8) {
    ensure_number_global(img, name);
    let _ = globals::set_value_number(img, name.as_bytes(), value);
}

/// Reads a retail KOTOR II global transparently regardless of whether `globalcat.2da` registered
/// it as `KIND_BOOLEAN` (`0`/`1`) or `KIND_NUMBER` (sign-extended `i8 as i32`).
///
/// Returns `0` when the global does not exist yet in the save.
pub fn read_global_any(img: &Image, name: &str) -> i32 {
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

/// Convenience helper for setting a retail boolean global in tests or scripts.
pub fn set_retail_bool(img: &mut Image, name: &str, on: bool) {
    let bytes = name.as_bytes();
    match globals::lookup(img, bytes, KIND_BOOLEAN) {
        Found::Index(_) => {
            let _ = globals::set_value_boolean(img, bytes, i32::from(on));
        }
        Found::Missing => {
            let _ = globals::add(img, bytes, KIND_BOOLEAN);
            let _ = globals::set_value_boolean(img, bytes, i32::from(on));
        }
        Found::OtherKind => {
            let _ = globals::set_value_number(img, bytes, u8::from(on));
        }
    }
}

/// Reads a faction's signed reputation score (`-100..=+100`) from `GLOBALVARS.res`.
pub fn get_reputation(img: &Image, faction: FactionId) -> i8 {
    let raw = read_raw_u8(img, faction.global_key()) as i8;
    raw.clamp(REP_MIN, REP_MAX)
}

/// Sets a faction's signed reputation score directly (clamped to `-100..=+100`).
pub fn set_reputation(img: &mut Image, faction: FactionId, score: i8) {
    let clamped = score.clamp(REP_MIN, REP_MAX);
    write_raw_u8(img, faction.global_key(), clamped as u8);
}

/// Applies a signed reputation delta (`-100..=+100`), persists it into `img`, and returns a
/// [`FactionRepToast`] whenever the clamped score changed.
pub fn adjust_reputation(
    img: &mut Image,
    faction: FactionId,
    delta: i8,
    goto_unlocked: bool,
    reason: impl Into<String>,
) -> Option<FactionRepToast> {
    if delta == 0 {
        return None;
    }
    let old_score = get_reputation(img, faction);
    let new_score = (i16::from(old_score) + i16::from(delta)).clamp(i16::from(REP_MIN), i16::from(REP_MAX)) as i8;
    let actual_delta = new_score - old_score;
    if actual_delta == 0 {
        return None;
    }
    set_reputation(img, faction, new_score);
    let standing = FactionStanding::from_score(faction, new_score, goto_unlocked);
    let reason = reason.into();
    let sign = if actual_delta > 0 { "+" } else { "" };
    let score_sign = if new_score > 0 { "+" } else { "" };
    let summary_line = format!(
        "{sign}{actual_delta} {} ({}: {score_sign}{new_score}) - {reason}",
        faction.short_label(),
        standing.label()
    );
    Some(FactionRepToast {
        faction,
        delta: actual_delta,
        new_score,
        standing,
        reason,
        summary_line,
        accent_rgb: faction.accent_rgb(),
    })
}

fn push_adjust(
    img: &mut Image,
    report: &mut FactionSyncReport,
    faction: FactionId,
    delta: i8,
    goto_unlocked: bool,
    reason: &str,
) {
    if let Some(toast) = adjust_reputation(img, faction, delta, goto_unlocked, reason) {
        report.toasts.push(toast);
    }
}

/// Detects whether G0-T0 has joined the party from `globals::Image` alone (or an explicit party
/// availability hint when running inside `Runner`).
pub fn is_goto_unlocked_in_globals(img: &Image, party_npc_available: bool) -> bool {
    party_npc_available
        || read_raw_u8(img, GLOBAL_GOTO_UNLOCKED) != 0
        || (read_raw_u8(img, GLOBAL_REP_APPLIED_B) & LEDGER_B_GOTO_UNLOCKED) != 0
        || read_global_any(img, "351NAR_Ebon_Released") > 0
}

/// Detects whether G0-T0 is recruited in a live `tsl_sim::script::Runner` (`PARTYTABLE.res` slot 3
/// OR Nar Shaddaa yacht release / `PR_GOTO_UNLOCKED`).
pub fn detect_goto_recruited(runner: &Runner) -> bool {
    let in_party_table = runner
        .server
        .party
        .table
        .as_ref()
        .and_then(|t| t.npcs.get(NPC_G0T0))
        .is_some_and(|avail| avail.available);
    is_goto_unlocked_in_globals(&runner.server.globals, in_party_table)
}

/// Detects Atris Polar Academy confrontation outcome from retail globals.
pub fn detect_atris_outcome(img: &Image) -> AtrisOutcome {
    let atris_dead =
        read_global_any(img, "262TEL_Atris_Dead") > 0 || read_global_any(img, "000_Atris_Dead") > 0;
    if atris_dead {
        return AtrisOutcome::Slain;
    }
    let atris_end = read_global_any(img, "262TEL_Atris_End") > 0;
    if atris_end {
        if read_global_any(img, "PR_UNDIVIDED_PTS") >= 3 {
            AtrisOutcome::UndividedJudgment
        } else {
            AtrisOutcome::Redeemed
        }
    } else {
        AtrisOutcome::Unresolved
    }
}

/// Captures a complete read-only [`FactionSnapshot`] from `globals::Image` plus explicit live
/// flags for Force Sight and G0-T0 recruitment.
pub fn snapshot_from_globals(
    img: &Image,
    force_sight_override: Option<bool>,
    goto_party_available: bool,
) -> FactionSnapshot {
    let mut scores = [0i8; FactionId::COUNT];
    for faction in FactionId::ALL {
        scores[faction.index()] = get_reputation(img, faction);
    }
    let goto_recruited = is_goto_unlocked_in_globals(img, goto_party_available);
    let force_sight_unlocked = force_sight_override.unwrap_or_else(|| {
        read_global_any(img, GLOBAL_FORCE_SIGHT) != 0
            || read_global_any(img, GLOBAL_TEL_GOLEM_FSIGHT) != 0
    });
    let q1 = read_raw_u8(img, GLOBAL_TEL_DISPUTE_Q1);
    let q2 = read_raw_u8(img, GLOBAL_TEL_DISPUTE_Q2);
    let q3 = read_raw_u8(img, GLOBAL_TEL_DISPUTE_Q3);
    let surface_disputes_resolved =
        u8::from(q1 != 0) + u8::from(q2 != 0) + u8::from(q3 != 0);
    let fuel_secured = read_global_any(img, "200TEL_Fuel") >= 4
        || read_global_any(img, "351NAR_Fuel_Shipment") > 0
        || (read_raw_u8(img, GLOBAL_REP_APPLIED_A) & LEDGER_A_FUEL_VOGGA) != 0;

    FactionSnapshot {
        scores,
        goto_recruited,
        force_sight_unlocked,
        court_ruling: read_raw_u8(img, GLOBAL_TEL_COURT_RULING),
        surface_disputes_resolved,
        fuel_secured,
        atris_outcome: detect_atris_outcome(img),
        ledger_a: read_raw_u8(img, GLOBAL_REP_APPLIED_A),
        ledger_b: read_raw_u8(img, GLOBAL_REP_APPLIED_B),
        ledger_c: read_raw_u8(img, GLOBAL_REP_APPLIED_C),
    }
}

/// Captures a live [`FactionSnapshot`] from `tsl_sim::script::Runner`, reading both
/// `tsl_sim::disturbances::has_force_sight(runner)` (plus `PR_TEL_GOLEM_FSIGHT`) and
/// `PARTYTABLE.res` G0-T0 availability.
pub fn snapshot_from_runner(runner: &Runner) -> FactionSnapshot {
    let force_sight = has_force_sight(runner)
        || read_global_any(&runner.server.globals, GLOBAL_TEL_GOLEM_FSIGHT) != 0;
    let goto_avail = detect_goto_recruited(runner);
    snapshot_from_globals(&runner.server.globals, Some(force_sight), goto_avail)
}

// ====================================================================================================
// Live Retail KOTOR II Global Evaluator (Telos Citadel + Surface + Fuel + Galactic Midgame)
// ====================================================================================================

/// Evaluates all verified retail KOTOR II Telos Citadel, Telos Surface Dispute, Land Court
/// Mediation, and Fuel Crisis globals inside `img`, idempotently updating `PR_REP_*` and
/// `PR_REP_APPLIED_A/B` and returning only newly emitted [`FactionRepToast`] entries.
///
/// Safe to invoke on save load, area transitions, dialogue exits, or periodic sim ticks:
/// already-recorded events never award or deduct reputation a second time.
pub fn sync_from_telos_globals(img: &mut Image, goto_party_available: bool) -> FactionSyncReport {
    ensure_faction_globals(img);
    let mut report = FactionSyncReport::default();
    let mut ledger_a = read_raw_u8(img, GLOBAL_REP_APPLIED_A);
    let mut ledger_b = read_raw_u8(img, GLOBAL_REP_APPLIED_B);

    // Check G0-T0 unlock FIRST so any toasts emitted on this pass carry accurate Shadow Network standing.
    let goto_now = is_goto_unlocked_in_globals(img, goto_party_available);
    if goto_now && (ledger_b & LEDGER_B_GOTO_UNLOCKED) == 0 {
        ledger_b |= LEDGER_B_GOTO_UNLOCKED;
        write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
        write_raw_u8(img, GLOBAL_GOTO_UNLOCKED, 1);
        push_adjust(
            img,
            &mut report,
            FactionId::GotoShadowNetwork,
            10,
            true,
            "G0-T0 Shadow Network Online",
        );
        report.applied_events.push(LedgerEvent::GotoShadowNetworkUnlocked);
    }

    // 1. TSF Bounty -- Escaped Criminals (202TEL_Bounty_Killers == 6|7 OR 200TEL_Killers_Dead >= 2)
    if (ledger_a & LEDGER_A_BOUNTY_KILLERS) == 0 {
        let bounty_killers = read_global_any(img, "202TEL_Bounty_Killers");
        let killers_dead = read_global_any(img, "200TEL_Killers_Dead");
        if bounty_killers >= 6 || killers_dead >= 2 {
            ledger_a |= LEDGER_A_BOUNTY_KILLERS;
            write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
            push_adjust(
                img,
                &mut report,
                FactionId::Tsf,
                12,
                goto_now,
                "TSF Bounty: Escaped Criminals Neutralized",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Republic,
                4,
                goto_now,
                "Citadel Station Law Restored",
            );
            report.applied_events.push(LedgerEvent::TelosEscapedCriminalsSolved);
        }
    }

    // 2. Batono Missing Witness -- TSF Path vs. Jana Lorso (Czerka) Path (mutually exclusive)
    // Retail truth: `202TEL_Batono == 14` is handing Batono to Jana Lorso (Czerka), NOT TSF;
    // TSF return is `202TEL_Batono_Grenn != 0` or `202TEL_Batono` in `10..=13` (with `!203TEL_Batono_Lorso`).
    if (ledger_a & (LEDGER_A_BATONO_TSF | LEDGER_A_BATONO_LORSO)) == 0 {
        let batono_lorso = read_global_any(img, "203TEL_Batono_Lorso") != 0;
        let batono_grenn = read_global_any(img, "202TEL_Batono_Grenn") != 0;
        let batono = read_global_any(img, "202TEL_Batono");
        if batono_lorso || batono == 14 {
            ledger_a |= LEDGER_A_BATONO_LORSO;
            write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
            push_adjust(
                img,
                &mut report,
                FactionId::Czerka,
                8,
                goto_now,
                "Delivered Batono to Jana Lorso",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Tsf,
                -8,
                goto_now,
                "Undermined TSF Witness Investigation",
            );
            report.applied_events.push(LedgerEvent::TelosBatonoGivenToLorso);
        } else if batono_grenn || ((10..=13).contains(&batono) && !batono_lorso) {
            ledger_a |= LEDGER_A_BATONO_TSF;
            write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
            push_adjust(
                img,
                &mut report,
                FactionId::Tsf,
                10,
                goto_now,
                "TSF Bounty: Batono Returned Safely",
            );
            report.applied_events.push(LedgerEvent::TelosBatonoReturnedToTsf);
        }
    }

    // 3. Smuggling Ring -- Turning Samhan In (TSF Bust) vs. Helping Samhan (Exchange)
    // Retail DLG/NCS truth (`202grenn.dlg` / `samhan.dlg`):
    // - `200TEL_Sting == 8` is Grenn's fake-item handoff (sting in progress -- neither busted nor helped!).
    // - Turning Samhan in sets `202TEL_Samhan_Gone = true` and/or `200TEL_Sting` in `9..=15`.
    // - Helping Samhan (including surviving the dock raid at `200TEL_Smuggling == 11`) sets
    //   `200TEL_Smuggling` in `9..=11` or `200TEL_Sting == 20`, with `!samhan_gone` and `sting` not in `8..=15`.
    let samhan_gone = read_global_any(img, "202TEL_Samhan_Gone") != 0;
    let sting = read_global_any(img, "200TEL_Sting");
    let smuggling = read_global_any(img, "200TEL_Smuggling");

    let samhan_busted = samhan_gone || (9..=15).contains(&sting);
    let samhan_helped = !samhan_gone
        && !(8..=15).contains(&sting)
        && ((9..=11).contains(&smuggling) || sting == 20);

    if samhan_busted && (ledger_a & LEDGER_A_SAMHAN_BUSTED) == 0 {
        let was_helped = (ledger_a & LEDGER_A_SAMHAN_HELPED) != 0;
        ledger_a |= LEDGER_A_SAMHAN_BUSTED;
        write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
        // Reconcile if player provisionally finished smuggling deliveries then betrayed Samhan at the dock sting.
        let tsf_delta = if was_helped { 22 } else { 12 };
        let exch_delta = if was_helped { -29 } else { -15 };
        push_adjust(
            img,
            &mut report,
            FactionId::Tsf,
            tsf_delta,
            goto_now,
            "TSF Sting: Samhan Dobo Arrested",
        );
        push_adjust(
            img,
            &mut report,
            FactionId::Exchange,
            exch_delta,
            goto_now,
            "Betrayed Samhan's Citadel Smuggling Ring",
        );
        report.applied_events.push(LedgerEvent::TelosSamhanBusted);
    } else if samhan_helped && (ledger_a & (LEDGER_A_SAMHAN_HELPED | LEDGER_A_SAMHAN_BUSTED)) == 0 {
        ledger_a |= LEDGER_A_SAMHAN_HELPED;
        write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
        push_adjust(
            img,
            &mut report,
            FactionId::Exchange,
            14,
            goto_now,
            "Completed Samhan Dobo's Smuggling Run",
        );
        push_adjust(
            img,
            &mut report,
            FactionId::Tsf,
            -10,
            goto_now,
            "Aided Black-Market Smuggling on Citadel",
        );
        report.applied_events.push(LedgerEvent::TelosSamhanHelped);
    }

    // 4. Exchange -- Luxa & Loppak Slusk (Pick One Side -> +15 Exchange; Kill BOTH -> -25 Exchange, +6 TSF)
    // Reconciles cleanly in BOTH sequential kill orders (Slusk -> Luxa AND Luxa -> Slusk)!
    let slusk_dead = read_global_any(img, "203TEL_Slusk_Dead") != 0;
    let luxa_dead = read_global_any(img, "207TEL_Destroy_Luxa") != 0;
    let exch_choice = read_global_any(img, "203TEL_ExchangeChoice");

    if slusk_dead && luxa_dead {
        if (ledger_a & LEDGER_A_EXCHANGE_BOTH_DEAD) == 0 {
            let had_sided = (ledger_a & LEDGER_A_EXCHANGE_SIDED) != 0;
            ledger_a |= LEDGER_A_EXCHANGE_BOTH_DEAD;
            write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
            let exch_delta = if had_sided { -40 } else { -25 };
            push_adjust(
                img,
                &mut report,
                FactionId::Exchange,
                exch_delta,
                goto_now,
                "Wiped Out Both Luxa and Loppak Slusk",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Tsf,
                6,
                goto_now,
                "Decapitated Exchange Leadership on Telos",
            );
            report
                .applied_events
                .push(LedgerEvent::TelosExchangeKilledBothLuxaAndSlusk);
        }
    } else if (slusk_dead ^ luxa_dead) || exch_choice != 0 {
        if (ledger_a & (LEDGER_A_EXCHANGE_SIDED | LEDGER_A_EXCHANGE_BOTH_DEAD)) == 0 {
            ledger_a |= LEDGER_A_EXCHANGE_SIDED;
            write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
            let reason = if slusk_dead {
                "Backed Luxa's Exchange Coup on Telos"
            } else if luxa_dead {
                "Backed Loppak Slusk Against Luxa"
            } else {
                "Brokered Exchange Leadership on Telos"
            };
            push_adjust(img, &mut report, FactionId::Exchange, 15, goto_now, reason);
            report.applied_events.push(LedgerEvent::TelosExchangeBackedOneSide);
        }
    }

    // 5. Ithorians vs. Czerka (Citadel Station -- Chodo Habat / Compound Defense vs. Jana Lorso)
    // Retail truth: `203TEL_Czerka_Attack == 1` is the Czerka merc assault on the Ithorian compound
    // (Ithorian defense path in progress, NOT Czerka victory!).
    // - Ithorian Victory (`LEDGER_B:0`): `200TEL_Control == 1 || 204TEL_Mercs_Dead >= 3 || 203TEL_Czerka_Attack >= 2 || 203TEL_Habat >= 11`
    // - Czerka Victory (`LEDGER_B:1`):   `200TEL_Control == 2 || 200TEL_CzerkaM_Exch >= 23`
    if (ledger_b & (LEDGER_B_CITADEL_ITHORIAN | LEDGER_B_CITADEL_CZERKA)) == 0 {
        let control = read_global_any(img, "200TEL_Control");
        let czerka_attack = read_global_any(img, "203TEL_Czerka_Attack");
        let habat = read_global_any(img, "203TEL_Habat");
        let ithor_mercs_dead = read_global_any(img, "204TEL_Mercs_Dead");
        let czerka_m_exch = read_global_any(img, "200TEL_CzerkaM_Exch");

        let ithorian_victory =
            control == 1 || ithor_mercs_dead >= 3 || czerka_attack >= 2 || habat >= 11;
        let czerka_victory = control == 2 || czerka_m_exch >= 23;

        if control == 2 || (czerka_victory && control != 1) {
            ledger_b |= LEDGER_B_CITADEL_CZERKA;
            write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
            push_adjust(
                img,
                &mut report,
                FactionId::Czerka,
                15,
                goto_now,
                "Backed Jana Lorso's Citadel Takeover",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Ithorians,
                -15,
                goto_now,
                "Assaulted Ithorian Restoration Compound",
            );
            report.applied_events.push(LedgerEvent::TelosCitadelAidedCzerka);
        } else if ithorian_victory {
            ledger_b |= LEDGER_B_CITADEL_ITHORIAN;
            write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
            push_adjust(
                img,
                &mut report,
                FactionId::Ithorians,
                15,
                goto_now,
                "Defended Chodo Habat and the Ithorians",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Czerka,
                -10,
                goto_now,
                "Thwarted Czerka Mercenary Strike",
            );
            report.applied_events.push(LedgerEvent::TelosCitadelAidedIthorians);
        }
    }

    // 6. Telos Surface 3-Quest Ithorian vs. Czerka Dispute (`PR_TEL_DISPUTE_Q1..Q3`)
    let q1 = read_raw_u8(img, GLOBAL_TEL_DISPUTE_Q1);
    if q1 != DISPUTE_UNRESOLVED && (ledger_b & LEDGER_B_SURFACE_Q1) == 0 {
        ledger_b |= LEDGER_B_SURFACE_Q1;
        write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
        match q1 {
            DISPUTE_ITHORIAN => {
                push_adjust(img, &mut report, FactionId::Ithorians, 8, goto_now, "Surface Q1: Shield Aquifer Routed to Ithorians");
                push_adjust(img, &mut report, FactionId::Czerka, -6, goto_now, "Surface Q1: Cut Czerka Salvage Tap");
            }
            DISPUTE_CZERKA => {
                push_adjust(img, &mut report, FactionId::Czerka, 8, goto_now, "Surface Q1: Shield Tap Diverted to Czerka");
                push_adjust(img, &mut report, FactionId::Ithorians, -6, goto_now, "Surface Q1: Drained Ithorian Aquifer");
            }
            DISPUTE_BALANCED_COMPROMISE => {
                push_adjust(img, &mut report, FactionId::Ithorians, 4, goto_now, "Surface Q1: Metered Aquifer Split");
                push_adjust(img, &mut report, FactionId::Czerka, 4, goto_now, "Surface Q1: Metered Salvage Allocation");
                push_adjust(img, &mut report, FactionId::Republic, 4, goto_now, "Surface Q1: Republic Utility Compliance");
            }
            _ => {}
        }
        report.applied_events.push(LedgerEvent::TelosSurfaceDisputeQ1);
    }

    let q2 = read_raw_u8(img, GLOBAL_TEL_DISPUTE_Q2);
    if q2 != DISPUTE_UNRESOLVED && (ledger_b & LEDGER_B_SURFACE_Q2) == 0 {
        ledger_b |= LEDGER_B_SURFACE_Q2;
        write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
        match q2 {
            DISPUTE_ITHORIAN => {
                push_adjust(img, &mut report, FactionId::Ithorians, 8, goto_now, "Surface Q2: Restored Eco-Zone Markers");
                push_adjust(img, &mut report, FactionId::Czerka, -6, goto_now, "Surface Q2: Dismantled Czerka Claim Beacons");
            }
            DISPUTE_CZERKA => {
                push_adjust(img, &mut report, FactionId::Czerka, 8, goto_now, "Surface Q2: Secured Canyon Salvage Boundaries");
                push_adjust(img, &mut report, FactionId::Ithorians, -6, goto_now, "Surface Q2: Encroached on Restoration Zone");
            }
            DISPUTE_BALANCED_COMPROMISE => {
                push_adjust(img, &mut report, FactionId::Tsf, 5, goto_now, "Surface Q2: Filed Independent Boundary Audit");
                push_adjust(img, &mut report, FactionId::Republic, 4, goto_now, "Surface Q2: Enforced Restoration Treaty Lines");
                push_adjust(img, &mut report, FactionId::Ithorians, 3, goto_now, "Surface Q2: Protected Core Flora Belt");
                push_adjust(img, &mut report, FactionId::Czerka, 3, goto_now, "Surface Q2: Preserved Legal Salvage Corridor");
            }
            _ => {}
        }
        report.applied_events.push(LedgerEvent::TelosSurfaceDisputeQ2);
    }

    let q3 = read_raw_u8(img, GLOBAL_TEL_DISPUTE_Q3);
    if q3 != DISPUTE_UNRESOLVED && (ledger_b & LEDGER_B_SURFACE_Q3) == 0 {
        ledger_b |= LEDGER_B_SURFACE_Q3;
        write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
        match q3 {
            DISPUTE_ITHORIAN => {
                push_adjust(img, &mut report, FactionId::Ithorians, 9, goto_now, "Surface Q3: Military Base Charter to Ithorians");
                push_adjust(img, &mut report, FactionId::Czerka, -7, goto_now, "Surface Q3: Denied Czerka Sublevel Salvage");
            }
            DISPUTE_CZERKA => {
                push_adjust(img, &mut report, FactionId::Czerka, 9, goto_now, "Surface Q3: Military Salvage Rights to Czerka");
                push_adjust(img, &mut report, FactionId::Ithorians, -7, goto_now, "Surface Q3: Stripped Sublevel Geo-Stabilizers");
            }
            DISPUTE_BALANCED_COMPROMISE => {
                push_adjust(img, &mut report, FactionId::Republic, 6, goto_now, "Surface Q3: Sealed Republic Military Vault");
                push_adjust(img, &mut report, FactionId::Tsf, 5, goto_now, "Surface Q3: Handed Armory Logs to TSF");
                push_adjust(img, &mut report, FactionId::GotoShadowNetwork, 4, goto_now, "Surface Q3: Banked Sublevel Telemetry Leverage");
            }
            _ => {}
        }
        report.applied_events.push(LedgerEvent::TelosSurfaceDisputeQ3);
    }

    // 7. Telos Land Court Mediation (`PR_TEL_COURT_RULING`)
    // Heavy political consequences:
    // - Ruling for Ithorians (`1`): +20 Ithorians, -30 Czerka
    // - Ruling for Czerka    (`2`): +20 Czerka, -30 Ithorians
    // - High-INT/Persuade Third-Way Compromise (`3`): -10 Ithorians, -10 Czerka, +10 Republic, +10 G0-T0
    let ruling = read_raw_u8(img, GLOBAL_TEL_COURT_RULING);
    if ruling != COURT_PENDING && (ledger_b & LEDGER_B_COURT_MEDIATION) == 0 {
        ledger_b |= LEDGER_B_COURT_MEDIATION;
        write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
        match ruling {
            COURT_RULING_ITHORIANS => {
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Ithorians,
                    20,
                    goto_now,
                    "Land Court Mediation: Exclusive Restoration Mandate",
                );
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Czerka,
                    -30,
                    goto_now,
                    "Land Court Mediation: Evicted from Telos Surface",
                );
            }
            COURT_RULING_CZERKA => {
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Czerka,
                    20,
                    goto_now,
                    "Land Court Mediation: Corporate Reclamation Charter",
                );
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Ithorians,
                    -30,
                    goto_now,
                    "Land Court Mediation: Revoked Ithorian Stewardship",
                );
            }
            COURT_RULING_THIRD_WAY_COMPROMISE => {
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Ithorians,
                    -10,
                    goto_now,
                    "Land Court Compromise: Forced Surface Partition",
                );
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Czerka,
                    -10,
                    goto_now,
                    "Land Court Compromise: Capped Corporate Claims",
                );
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Republic,
                    10,
                    goto_now,
                    "Land Court Compromise: Republic Arbitration Authority",
                );
                push_adjust(
                    img,
                    &mut report,
                    FactionId::GotoShadowNetwork,
                    10,
                    goto_now,
                    "Land Court Compromise: Shadow Charter Leverage",
                );
            }
            _ => {}
        }
        report.applied_events.push(LedgerEvent::TelosLandCourtMediation);
    }

    // 8. Fuel Crisis (`200TEL_Fuel >= 4` OR `351NAR_Fuel_Shipment > 0`) -> +10 Hutts, +10 TSF, +10 Republic
    if (ledger_a & LEDGER_A_FUEL_VOGGA) == 0 {
        let fuel = read_global_any(img, "200TEL_Fuel");
        let shipment = read_global_any(img, "351NAR_Fuel_Shipment");
        if fuel >= 4 || shipment > 0 {
            ledger_a |= LEDGER_A_FUEL_VOGGA;
            write_raw_u8(img, GLOBAL_REP_APPLIED_A, ledger_a);
            push_adjust(
                img,
                &mut report,
                FactionId::Hutts,
                10,
                goto_now,
                "Brokered Vogga's Telos Fuel Contract",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Tsf,
                10,
                goto_now,
                "Citadel Station Reserve Fuel Secured",
            );
            push_adjust(
                img,
                &mut report,
                FactionId::Republic,
                10,
                goto_now,
                "Prevented Telos Orbital Fuel Collapse",
            );
            report.applied_events.push(LedgerEvent::TelosVoggaFuelSecured);
        }
    }

    // 9. Atris Polar Academy Confrontation (right before Ravager strike)
    if (ledger_b & LEDGER_B_ATRIS_CONFRONTED) == 0 {
        match detect_atris_outcome(img) {
            AtrisOutcome::Redeemed => {
                ledger_b |= LEDGER_B_ATRIS_CONFRONTED;
                write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Republic,
                    6,
                    goto_now,
                    "Atris Redeemed at the Polar Academy",
                );
                report
                    .applied_events
                    .push(LedgerEvent::AtrisPolarConfrontationRecorded);
            }
            AtrisOutcome::Slain => {
                ledger_b |= LEDGER_B_ATRIS_CONFRONTED;
                write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
                push_adjust(
                    img,
                    &mut report,
                    FactionId::GotoShadowNetwork,
                    6,
                    goto_now,
                    "Polar Academy Silenced Under Shadow Rule",
                );
                report
                    .applied_events
                    .push(LedgerEvent::AtrisPolarConfrontationRecorded);
            }
            AtrisOutcome::UndividedJudgment => {
                ledger_b |= LEDGER_B_ATRIS_CONFRONTED;
                write_raw_u8(img, GLOBAL_REP_APPLIED_B, ledger_b);
                push_adjust(
                    img,
                    &mut report,
                    FactionId::Republic,
                    4,
                    goto_now,
                    "Atris Judged Without Illusion",
                );
                push_adjust(
                    img,
                    &mut report,
                    FactionId::GotoShadowNetwork,
                    5,
                    goto_now,
                    "Undivided Clarity at the Polar Academy",
                );
                report
                    .applied_events
                    .push(LedgerEvent::AtrisPolarConfrontationRecorded);
            }
            AtrisOutcome::Unresolved => {}
        }
    }

    report
}

/// Evaluates BOTH Telos globals (`sync_from_telos_globals`) AND verified retail midgame planetary
/// globals across Nar Shaddaa, Onderon, Dxun, Dantooine, and G0-T0's galactic payouts so all 12
/// factions progress automatically across a full KOTOR II campaign.
pub fn sync_from_galactic_globals(img: &mut Image, goto_party_available: bool) -> FactionSyncReport {
    let mut report = sync_from_telos_globals(img, goto_party_available);
    let goto_now = is_goto_unlocked_in_globals(img, goto_party_available);
    let mut ledger_c = read_raw_u8(img, GLOBAL_REP_APPLIED_C);

    // Nar Shaddaa Refugees (`302NAR_Refugee_Favor` / `302NAR_RefugeeDespair`)
    if (ledger_c & LEDGER_C_NS_REFUGEES) == 0 {
        let favor = read_global_any(img, "302NAR_Refugee_Favor");
        let despair = read_global_any(img, "302NAR_RefugeeDespair");
        if favor >= 2 {
            ledger_c |= LEDGER_C_NS_REFUGEES;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::NarShaddaaRefugees, 20, goto_now, "Protected the Nar Shaddaa Refugee Sector");
            push_adjust(img, &mut report, FactionId::Exchange, -8, goto_now, "Broke Saquesh's Extortion Ring");
            report.applied_events.push(LedgerEvent::NarShaddaaRefugeesResolved);
        } else if despair >= 2 {
            ledger_c |= LEDGER_C_NS_REFUGEES;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::NarShaddaaRefugees, -20, goto_now, "Crushed the Nar Shaddaa Refugees");
            push_adjust(img, &mut report, FactionId::Exchange, 10, goto_now, "Enforced Exchange Rule in the Refugee Quad");
            report.applied_events.push(LedgerEvent::NarShaddaaRefugeesResolved);
        }
    }

    // The Serroco (`302NAR_Serroco`)
    if (ledger_c & LEDGER_C_NS_SERROCO) == 0 {
        let serroco = read_global_any(img, "302NAR_Serroco");
        if serroco >= 2 {
            ledger_c |= LEDGER_C_NS_SERROCO;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            // Retail `302NAR_Serroco`: 2 = allied/brokered, 3+ = eliminated/warred
            if serroco == 2 {
                push_adjust(img, &mut report, FactionId::Serroco, 18, goto_now, "Earned the Serroco Veterans' Respect");
            } else {
                push_adjust(img, &mut report, FactionId::Serroco, -20, goto_now, "Shattered the Serroco Warband");
                push_adjust(img, &mut report, FactionId::NarShaddaaRefugees, 8, goto_now, "Removed Serroco Threat to Refugees");
            }
            report.applied_events.push(LedgerEvent::NarShaddaaSerrocoResolved);
        }
    }

    // Nar Shaddaa Exchange Favor (`300NAR_Exchange_Favor`)
    if (ledger_c & LEDGER_C_NS_EXCHANGE) == 0 {
        let exch_favor = read_global_any(img, "300NAR_Exchange_Favor");
        if exch_favor >= 3 {
            ledger_c |= LEDGER_C_NS_EXCHANGE;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::Exchange, 16, goto_now, "Elevated Standing Across Nar Shaddaa Exchange");
            report.applied_events.push(LedgerEvent::NarShaddaaExchangeMilestone);
        } else if exch_favor <= -3 {
            ledger_c |= LEDGER_C_NS_EXCHANGE;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::Exchange, -18, goto_now, "Marked for Elimination by Nar Shaddaa Exchange");
            report.applied_events.push(LedgerEvent::NarShaddaaExchangeMilestone);
        }
    }

    // Hutts / Vogga (`000_Goto_Hutts` / `303NAR_Vogga_Asleep`)
    if (ledger_c & LEDGER_C_NS_HUTTS) == 0 {
        let goto_hutts = read_global_any(img, "000_Goto_Hutts");
        let vogga_asleep = read_global_any(img, "303NAR_Vogga_Asleep") != 0;
        if goto_hutts > 0 {
            ledger_c |= LEDGER_C_NS_HUTTS;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::Hutts, 12, goto_now, "Negotiated Hutt Cartel Transit Accord");
            push_adjust(img, &mut report, FactionId::GotoShadowNetwork, 8, goto_now, "Integrated Cartel Lanes into Shadow Network");
            report.applied_events.push(LedgerEvent::NarShaddaaHuttsResolved);
        } else if vogga_asleep {
            ledger_c |= LEDGER_C_NS_HUTTS;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::Hutts, -12, goto_now, "Raided Vogga the Hutt's Vault");
            report.applied_events.push(LedgerEvent::NarShaddaaHuttsResolved);
        }
    }

    // Onderon Civil War -- Queen Talia Royalists vs. General Vaklu Separatists
    if (ledger_c & LEDGER_C_ONDERON_WAR) == 0 {
        let civil_war = read_global_any(img, "500OND_Civil_War");
        let dark_iziz = read_global_any(img, "500OND_DarkSide_Iziz") > 0;
        if civil_war >= 2 || dark_iziz {
            ledger_c |= LEDGER_C_ONDERON_WAR;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            if dark_iziz {
                push_adjust(img, &mut report, FactionId::OnderonSeparatists, 35, goto_now, "Installed General Vaklu on Onderon's Throne");
                push_adjust(img, &mut report, FactionId::OnderonRoyalists, -40, goto_now, "Overthrew Queen Talia's Royalist Court");
                push_adjust(img, &mut report, FactionId::Republic, -15, goto_now, "Severed Onderon from the Republic");
            } else {
                push_adjust(img, &mut report, FactionId::OnderonRoyalists, 35, goto_now, "Defended Queen Talia and Iziz Palace");
                push_adjust(img, &mut report, FactionId::OnderonSeparatists, -40, goto_now, "Crushed General Vaklu's Coup");
                push_adjust(img, &mut report, FactionId::Republic, 15, goto_now, "Kept Onderon Loyal to the Republic");
            }
            report.applied_events.push(LedgerEvent::OnderonCivilWarResolved);
        }
    }

    // Dxun Mandalorians (`411DXN_Complete`)
    if (ledger_c & LEDGER_C_DXUN_MANDOS) == 0 && read_global_any(img, "411DXN_Complete") > 0 {
        ledger_c |= LEDGER_C_DXUN_MANDOS;
        write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
        push_adjust(img, &mut report, FactionId::Mandalorians, 28, goto_now, "Earned Clan Ordo's War-Oath on Dxun");
        report.applied_events.push(LedgerEvent::DxunMandaloriansResolved);
    }

    // Dantooine Khoonda (`602DAN_End`, `602DAN_Redeem_Good` vs. `602DAN_Redeem_Bad`)
    if (ledger_c & LEDGER_C_DANTOOINE_KHOONDA) == 0 && read_global_any(img, "602DAN_End") > 0 {
        ledger_c |= LEDGER_C_DANTOOINE_KHOONDA;
        write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
        if read_global_any(img, "602DAN_Redeem_Bad") > 0 {
            push_adjust(img, &mut report, FactionId::Republic, -12, goto_now, "Delivered Khoonda to Azkul's Mercenaries");
            push_adjust(img, &mut report, FactionId::Exchange, 10, goto_now, "Expanded Outer Rim Mercenary Leverage");
        } else {
            push_adjust(img, &mut report, FactionId::Republic, 18, goto_now, "Defended Khoonda and Dantooine's Militia");
        }
        report.applied_events.push(LedgerEvent::DantooineKhoondaResolved);
    }

    // G0-T0 Galactic Stabilization Directives (`000_Goto_Paid` / `_Dan` / `_Ond`)
    if (ledger_c & LEDGER_C_GOTO_STABILIZATION) == 0 && goto_now {
        let paid = read_global_any(img, "000_Goto_Paid")
            + read_global_any(img, "000_Goto_Paid_Dan")
            + read_global_any(img, "000_Goto_Paid_Ond");
        if paid >= 2 {
            ledger_c |= LEDGER_C_GOTO_STABILIZATION;
            write_raw_u8(img, GLOBAL_REP_APPLIED_C, ledger_c);
            push_adjust(img, &mut report, FactionId::GotoShadowNetwork, 18, true, "Stabilized Key Sectors for G0-T0's Network");
            report.applied_events.push(LedgerEvent::GotoGalacticStabilizationPaid);
        }
    }

    report
}

/// Live `tsl_sim::script::Runner` wrapper around [`sync_from_telos_globals`].
pub fn sync_runner_telos_globals(runner: &mut Runner) -> FactionSyncReport {
    let goto_avail = detect_goto_recruited(runner);
    sync_from_telos_globals(&mut runner.server.globals, goto_avail)
}

/// Live `tsl_sim::script::Runner` wrapper around [`sync_from_galactic_globals`].
pub fn sync_runner_galactic_globals(runner: &mut Runner) -> FactionSyncReport {
    let goto_avail = detect_goto_recruited(runner);
    sync_from_galactic_globals(&mut runner.server.globals, goto_avail)
}

// ====================================================================================================
// Force Sight x G0-T0 Resonance Engine (`ResonanceCatalog` & `evaluate_resonances`)
// ====================================================================================================

/// All 12 cross-planetary Resonance Nodes connecting early outcomes to midgame unlocks and the
/// Telos Palindrome (*Ravager* Siege).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum ResonanceId {
    TelosExchangeConduit = 0,
    ExchangeBloodFeud = 1,
    TsfIntelCorridor = 2,
    LandCourtShockwave = 3,
    VoggaFuelLifeline = 4,
    RefugeeSerrocoAccord = 5,
    ShadowExchangeLeverage = 6,
    HuttCartelBlockadeBreakers = 7,
    OnderonFleetAlignment = 8,
    MandalorianVanguardPact = 9,
    RepublicKhoondaBastion = 10,
    ShadowHandOverTelos = 11,
}

impl ResonanceId {
    pub const ALL: [ResonanceId; 12] = [
        Self::TelosExchangeConduit,
        Self::ExchangeBloodFeud,
        Self::TsfIntelCorridor,
        Self::LandCourtShockwave,
        Self::VoggaFuelLifeline,
        Self::RefugeeSerrocoAccord,
        Self::ShadowExchangeLeverage,
        Self::HuttCartelBlockadeBreakers,
        Self::OnderonFleetAlignment,
        Self::MandalorianVanguardPact,
        Self::RepublicKhoondaBastion,
        Self::ShadowHandOverTelos,
    ];

    pub const fn bit_index(self) -> u8 {
        self as u8
    }
}

/// Comparison gate against a faction's signed reputation score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactionCondition {
    AtLeast(FactionId, i8),
    AtMost(FactionId, i8),
    AnyAtLeast(&'static [(FactionId, i8)]),
}

impl FactionCondition {
    pub fn satisfied(&self, snap: &FactionSnapshot) -> bool {
        match *self {
            Self::AtLeast(f, min) => snap.score(f) >= min,
            Self::AtMost(f, max) => snap.score(f) <= max,
            Self::AnyAtLeast(opts) => opts.iter().any(|&(f, min)| snap.score(f) >= min),
        }
    }

    pub fn involves(&self, faction: FactionId) -> bool {
        match *self {
            Self::AtLeast(f, _) | Self::AtMost(f, _) => f == faction,
            Self::AnyAtLeast(opts) => opts.iter().any(|&(f, _)| f == faction),
        }
    }
}

/// Activation state of a single Force Sight x G0-T0 Resonance Node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResonanceStatus {
    /// Early seed conditions are not yet met.
    Dormant,
    /// Seed exists and **Force Sight** perceives the echo thread, but a gate (such as G0-T0's
    /// Shadow Network unlock or cascade depth) is still pending.
    Sensed,
    /// Fully resonant: midgame content is unlocked and feeds into the Telos Palindrome!
    Active,
}

/// Static catalog definition for one cross-planetary Resonance Node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResonanceNodeDef {
    pub id: ResonanceId,
    pub code: &'static str,
    pub title: &'static str,
    pub origin: PlanetTheater,
    pub target: PlanetTheater,
    pub requires_force_sight: bool,
    pub requires_goto_network: bool,
    pub min_goto_score: i8,
    pub requires_court_ruling: bool,
    pub min_other_active_resonances: usize,
    pub conditions: &'static [FactionCondition],
    pub perceive_hint: &'static str,
    pub unlocked_content: &'static str,
}

impl ResonanceNodeDef {
    pub fn involves_faction(&self, faction: FactionId) -> bool {
        if self.requires_goto_network && faction == FactionId::GotoShadowNetwork {
            return true;
        }
        self.conditions.iter().any(|c| c.involves(faction))
    }
}

/// Live evaluated status of a Resonance Node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResonanceEvaluation {
    pub def: &'static ResonanceNodeDef,
    pub status: ResonanceStatus,
    pub seed_met: bool,
    pub blocked_by_force_sight: bool,
    pub blocked_by_goto_lock: bool,
    pub active_summary: &'static str,
}

/// Canonical static catalog of all 12 Force Sight x G0-T0 Resonance Nodes.
pub struct ResonanceCatalog;

static COND_EXCH_FAVORED: [FactionCondition; 1] =
    [FactionCondition::AtLeast(FactionId::Exchange, UNLOCK_TIER_FAVORED_CONTENT)];
static COND_EXCH_HOSTILE: [FactionCondition; 1] =
    [FactionCondition::AtMost(FactionId::Exchange, TIER_HOSTILE_MAX)];
static COND_TSF_TRUSTED: [FactionCondition; 1] =
    [FactionCondition::AtLeast(FactionId::Tsf, TIER_TRUSTED_MIN)];
static COND_VOGGA_FUEL: [FactionCondition; 2] = [
    FactionCondition::AtLeast(FactionId::Hutts, TIER_FAVORED_MIN),
    FactionCondition::AtLeast(FactionId::Tsf, TIER_FAVORED_MIN),
];
static COND_REFUGEE_OR_SERROCO: [FactionCondition; 1] = [FactionCondition::AnyAtLeast(&[
    (FactionId::NarShaddaaRefugees, UNLOCK_TIER_FAVORED_CONTENT),
    (FactionId::Serroco, UNLOCK_TIER_FAVORED_CONTENT),
])];
static COND_SHADOW_EXCHANGE: [FactionCondition; 1] =
    [FactionCondition::AtLeast(FactionId::Exchange, UNLOCK_TIER_TRUSTED_CONTENT)];
static COND_HUTT_CARTEL: [FactionCondition; 1] =
    [FactionCondition::AtLeast(FactionId::Hutts, 20)];
static COND_ONDERON_FLEET: [FactionCondition; 1] = [FactionCondition::AnyAtLeast(&[
    (FactionId::OnderonRoyalists, TIER_TRUSTED_MIN),
    (FactionId::OnderonSeparatists, TIER_TRUSTED_MIN),
])];
static COND_MANDALORIAN_PACT: [FactionCondition; 1] =
    [FactionCondition::AtLeast(FactionId::Mandalorians, 20)];
static COND_REPUBLIC_KHOONDA: [FactionCondition; 1] =
    [FactionCondition::AtLeast(FactionId::Republic, UNLOCK_TIER_TRUSTED_CONTENT)];
static COND_NONE: [FactionCondition; 0] = [];

pub static RESONANCE_NODES: [ResonanceNodeDef; 12] = [
    ResonanceNodeDef {
        id: ResonanceId::TelosExchangeConduit,
        code: "RES_EXCH_CONDUIT",
        title: "Telos-Nar Shaddaa Exchange Conduit",
        origin: PlanetTheater::Telos,
        target: PlanetTheater::NarShaddaa,
        requires_force_sight: true,
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_EXCH_FAVORED,
        perceive_hint: "Early Exchange favors on Telos vibrate toward Nar Shaddaa's Refugee Landing Pad; awaken Force Sight to trace the handler.",
        unlocked_content: "Opens the Exchange Back-Channel Handler on Nar Shaddaa: covert syndicate contracts, Visquis intelligence, and early yacht telemetry.",
    },
    ResonanceNodeDef {
        id: ResonanceId::ExchangeBloodFeud,
        code: "RES_EXCH_FEUD",
        title: "Exchange Blood Feud Echo",
        origin: PlanetTheater::Telos,
        target: PlanetTheater::NarShaddaa,
        requires_force_sight: true,
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_EXCH_HOSTILE,
        perceive_hint: "A crimson bounty tremor from Citadel Station pulses toward Hutt Space; Force Sight reveals the ambush ahead.",
        unlocked_content: "Triggers Exchange Retaliation Hunters on Nar Shaddaa and unlocks TSF/Refugee counter-ambush intel against Exchange dock bosses.",
    },
    ResonanceNodeDef {
        id: ResonanceId::TsfIntelCorridor,
        code: "RES_TSF_INTEL",
        title: "Lieutenant Grenn's Fleet Ledger",
        origin: PlanetTheater::Telos,
        target: PlanetTheater::OnderonDxun,
        requires_force_sight: true,
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_TSF_TRUSTED,
        perceive_hint: "TSF trust on Citadel Station hides shipping intercepts leading toward Onderon; Force Sight links the manifest trails.",
        unlocked_content: "Unlocks Grenn's encrypted arms-smuggling dossier tying Czerka/Vaklu shipments and upgrades Citadel Station's orbital defense grid.",
    },
    ResonanceNodeDef {
        id: ResonanceId::LandCourtShockwave,
        code: "RES_COURT_WAVE",
        title: "Telos Land Court Shockwave",
        origin: PlanetTheater::Telos,
        target: PlanetTheater::GalaxyWide,
        requires_force_sight: true,
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: true,
        min_other_active_resonances: 0,
        conditions: &COND_NONE,
        perceive_hint: "The Telos Surface Land Court verdict is reshaping planetary infrastructure; Force Sight traces its orbital consequence.",
        unlocked_content: "Locks in Telos's planetary defense architecture (Ithorian Shield Pylons, Czerka Automated Turrets, or Republic-Audited Dual Grid).",
    },
    ResonanceNodeDef {
        id: ResonanceId::VoggaFuelLifeline,
        code: "RES_FUEL_LINE",
        title: "Hutt-Citadel Fuel Lifeline",
        origin: PlanetTheater::NarShaddaa,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_VOGGA_FUEL,
        perceive_hint: "Vogga's fuel barges bind Nar Shaddaa's survival to Telos's orbital reactors.",
        unlocked_content: "Stabilizes Citadel Station's reserve reactors, giving Telos's defense grid full combat burn when the Ravager drops out of hyperspace.",
    },
    ResonanceNodeDef {
        id: ResonanceId::RefugeeSerrocoAccord,
        code: "RES_REF_LEVY",
        title: "Shadow Relocation & Veteran Levy",
        origin: PlanetTheater::NarShaddaa,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_REFUGEE_OR_SERROCO,
        perceive_hint: "Force Sight senses displaced Mandalorian-War survivors ready to stand again; G0-T0's Shadow Network is required to move them unseen.",
        unlocked_content: "G0-T0 covertly launders transit manifests to deploy Nar Shaddaa Refugees and Serroco veterans as hardened Citadel Station militia.",
    },
    ResonanceNodeDef {
        id: ResonanceId::ShadowExchangeLeverage,
        code: "RES_GOTO_EXCH",
        title: "Syndicate Shadow Requisition",
        origin: PlanetTheater::NarShaddaa,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_SHADOW_EXCHANGE,
        perceive_hint: "Deep Exchange standing echoes along smuggling lanes; once G0-T0 joins, his network can bend syndicate ordnance toward Telos.",
        unlocked_content: "G0-T0 redirects Exchange proton mines and privateer interceptors to reinforce Citadel Station's outer defense perimeter.",
    },
    ResonanceNodeDef {
        id: ResonanceId::HuttCartelBlockadeBreakers,
        code: "RES_HUTT_FLAK",
        title: "Cartel Blockade Breakers",
        origin: PlanetTheater::NarShaddaa,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_HUTT_CARTEL,
        perceive_hint: "Hutt freighter lanes pulse with untapped strategic reach; G0-T0's shadow brokerage can turn cartel greed into a blockade screen.",
        unlocked_content: "Armed Hutt cartel freighters run emergency flak screens and fuel replenishment past Sith interdictors above Telos.",
    },
    ResonanceNodeDef {
        id: ResonanceId::OnderonFleetAlignment,
        code: "RES_OND_FLEET",
        title: "Iziz Sector Naval Echo",
        origin: PlanetTheater::OnderonDxun,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_ONDERON_FLEET,
        perceive_hint: "Onderon's civil war sends shockwaves across Republic fleet readiness; G0-T0's relays can coordinate or redirect Iziz warships.",
        unlocked_content: "Queen Talia's Royalist cruisers reinforce Admiral Onasi at Telos, OR G0-T0's shadow leverage redirects Vaklu privateers onto Sith flanks.",
    },
    ResonanceNodeDef {
        id: ResonanceId::MandalorianVanguardPact,
        code: "RES_MAND_PACT",
        title: "Clan Ordo Vanguard Pact",
        origin: PlanetTheater::OnderonDxun,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_MANDALORIAN_PACT,
        perceive_hint: "Dxun's war-oath resonates with Malachor's shadow; Force Sight links Clan Ordo's assault pods to the coming battle above Telos.",
        unlocked_content: "Reinforces Mandalore's assault boarding teams on the Ravager with veteran Clan Ordo breacher squads and Basilisk fire support.",
    },
    ResonanceNodeDef {
        id: ResonanceId::RepublicKhoondaBastion,
        code: "RES_REP_BAST",
        title: "Outer Rim Defense Signal",
        origin: PlanetTheater::Dantooine,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active_resonances: 0,
        conditions: &COND_REPUBLIC_KHOONDA,
        perceive_hint: "Republic trust across Telos and Khoonda hums along the HoloNet; G0-T0's covert relays can synchronize Admiral Onasi's jump vector.",
        unlocked_content: "Cuts Admiral Carth Onasi's hyperspace response window over Telos and brings reinforced Republic Hammerhead escorts into the opening wave.",
    },
    ResonanceNodeDef {
        id: ResonanceId::ShadowHandOverTelos,
        code: "RES_PALINDROME",
        title: "Shadow Hand Over Telos (The Palindrome)",
        origin: PlanetTheater::GalaxyWide,
        target: PlanetTheater::Telos,
        requires_force_sight: true,
        requires_goto_network: true,
        min_goto_score: GOTO_ASCENDANT_MIN,
        requires_court_ruling: false,
        min_other_active_resonances: 3,
        conditions: &COND_NONE,
        perceive_hint: "Every planetary ripple converges back upon Telos; reach Ascendant G0-T0 Shadow Network standing (+35) with 3+ active resonances to pull the master lever.",
        unlocked_content: "Weaves G0-T0's covert transponders and fuel-line traps across the Ravager approach vector, sabotaging Nihilus's dorsal batteries before boarding.",
    },
];

impl ResonanceCatalog {
    pub fn all() -> &'static [ResonanceNodeDef; 12] {
        &RESONANCE_NODES
    }

    pub fn get(id: ResonanceId) -> &'static ResonanceNodeDef {
        &RESONANCE_NODES[id as usize]
    }
}

/// Evaluates all 12 Force Sight x G0-T0 Resonance Nodes against `snapshot` in two passes so
/// cascade nodes (`ShadowHandOverTelos`) accurately see how many foundational nodes are active.
pub fn evaluate_resonances(snapshot: &FactionSnapshot) -> Vec<ResonanceEvaluation> {
    let mut results: Vec<ResonanceEvaluation> = Vec::with_capacity(RESONANCE_NODES.len());

    // Pass 1: Evaluate non-cascade nodes first.
    let mut non_cascade_active = 0usize;
    for def in &RESONANCE_NODES {
        if def.min_other_active_resonances > 0 {
            continue;
        }
        let eval = evaluate_single_node(def, snapshot, 0);
        if eval.status == ResonanceStatus::Active {
            non_cascade_active += 1;
        }
        results.push(eval);
    }

    // Pass 2: Evaluate cascade nodes using exact active count from Pass 1.
    for def in &RESONANCE_NODES {
        if def.min_other_active_resonances == 0 {
            continue;
        }
        results.push(evaluate_single_node(def, snapshot, non_cascade_active));
    }

    // Preserve canonical catalog ordering (`ResonanceId` 0..12).
    results.sort_by_key(|r| r.def.id);
    results
}

fn evaluate_single_node(
    def: &'static ResonanceNodeDef,
    snapshot: &FactionSnapshot,
    other_active_count: usize,
) -> ResonanceEvaluation {
    let faction_ok = def.conditions.iter().all(|c| c.satisfied(snapshot));
    let court_ok = !def.requires_court_ruling || snapshot.court_ruling != COURT_PENDING;
    let fuel_bonus_ok = if def.id == ResonanceId::VoggaFuelLifeline {
        snapshot.fuel_secured || faction_ok
    } else {
        faction_ok
    };
    let cascade_ok = other_active_count >= def.min_other_active_resonances;
    let seed_met = fuel_bonus_ok && court_ok && (def.min_other_active_resonances == 0 || other_active_count >= 2);

    let force_sight_ok = !def.requires_force_sight || snapshot.force_sight_unlocked;
    let goto_unlocked_ok = !def.requires_goto_network || snapshot.goto_recruited;
    let goto_score_ok = !def.requires_goto_network || snapshot.score(FactionId::GotoShadowNetwork) >= def.min_goto_score;

    let all_active = fuel_bonus_ok
        && court_ok
        && cascade_ok
        && force_sight_ok
        && goto_unlocked_ok
        && goto_score_ok;

    let status = if all_active {
        ResonanceStatus::Active
    } else if seed_met && snapshot.force_sight_unlocked {
        ResonanceStatus::Sensed
    } else {
        ResonanceStatus::Dormant
    };

    let active_summary = match status {
        ResonanceStatus::Active => def.unlocked_content,
        ResonanceStatus::Sensed => def.perceive_hint,
        ResonanceStatus::Dormant => "",
    };

    ResonanceEvaluation {
        def,
        status,
        seed_met,
        blocked_by_force_sight: seed_met && !force_sight_ok,
        blocked_by_goto_lock: seed_met && !goto_unlocked_ok,
        active_summary,
    }
}

/// Evaluates resonances and persists newly activated `ResonanceId` bits into `PR_RESONANCE_A/B`,
/// returning only the resonance nodes that became active for the first time.
pub fn persist_active_resonances(
    img: &mut Image,
    resonances: &[ResonanceEvaluation],
) -> Vec<ResonanceId> {
    ensure_faction_globals(img);
    let mut mask_a = read_raw_u8(img, GLOBAL_RESONANCE_A);
    let mut mask_b = read_raw_u8(img, GLOBAL_RESONANCE_B);
    let mut newly_activated = Vec::new();

    for eval in resonances {
        if eval.status != ResonanceStatus::Active {
            continue;
        }
        let bit = eval.def.id.bit_index();
        if bit < 8 {
            let flag = 1u8 << bit;
            if (mask_a & flag) == 0 {
                mask_a |= flag;
                newly_activated.push(eval.def.id);
            }
        } else {
            let flag = 1u8 << (bit - 8);
            if (mask_b & flag) == 0 {
                mask_b |= flag;
                newly_activated.push(eval.def.id);
            }
        }
    }

    write_raw_u8(img, GLOBAL_RESONANCE_A, mask_a);
    write_raw_u8(img, GLOBAL_RESONANCE_B, mask_b);
    newly_activated
}

/// Returns whether `id` has previously been recorded in `PR_RESONANCE_A/B`.
pub fn is_resonance_persisted(img: &Image, id: ResonanceId) -> bool {
    let bit = id.bit_index();
    if bit < 8 {
        (read_raw_u8(img, GLOBAL_RESONANCE_A) & (1u8 << bit)) != 0
    } else {
        (read_raw_u8(img, GLOBAL_RESONANCE_B) & (1u8 << (bit - 8))) != 0
    }
}

// ====================================================================================================
// The Telos Palindrome -- `RavagerSiegeConvergence`
// ====================================================================================================

/// Concrete allied reinforcement or hostile complication arriving during the *Ravager* assault on
/// Telos Citadel Station.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiegeFactionAsset {
    pub faction: FactionId,
    pub label: &'static str,
    pub impact_points: i32,
    pub detail: &'static str,
}

/// Overall strategic convergence tier when Darth Nihilus's *Ravager* strikes Telos right before
/// the final crossing to Malachor V.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PalindromeOutcomeTier {
    /// Citadel Station defenses are fractured, fuel-starved, and plagued by hostile factions.
    Catastrophic,
    /// Telos survives the assault with heavy casualties and minimal orbital support.
    BatteredSurvival,
    /// Allied factions and Force Sight resonances hold the line while the Exile boards the *Ravager*.
    HardFoughtDefense,
    /// Full Palindrome convergence: G0-T0's shadow sabotage, fuel readiness, and allied wings crush the siege.
    TriumphantConvergence,
}

impl PalindromeOutcomeTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Catastrophic => "Catastrophic Siege",
            Self::BatteredSurvival => "Battered Survival",
            Self::HardFoughtDefense => "Hard-Fought Defense",
            Self::TriumphantConvergence => "Triumphant Palindrome Convergence",
        }
    }
}

/// Quantitative climax state for the **Telos Palindrome** (*Ravager* attack on Citadel Station,
/// immediately after contending with Atris and right before crossing from Telos to Malachor V).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RavagerSiegeConvergence {
    /// Citadel Station defensive integrity (`0..=100`).
    pub citadel_defense_rating: i32,
    /// Orbital reserve fuel & shield power readiness (`0..=100`).
    pub orbital_fuel_readiness: i32,
    /// G0-T0 Shadow Network covert sabotage rating against the *Ravager* (`0..=100`; `0` if locked).
    pub goto_sabotage_factor: i32,
    /// Citadel & crew morale modifier from the Polar Academy confrontation with Atris (`-25..=+25`).
    pub atris_polar_morale_shift: i32,
    /// Combined convergence score (`0..=100`) driving [`Self::palindrome_tier`].
    pub total_convergence_score: i32,
    pub active_resonances_count: usize,
    pub allied_reinforcements: Vec<SiegeFactionAsset>,
    pub hostile_complications: Vec<SiegeFactionAsset>,
    pub palindrome_tier: PalindromeOutcomeTier,
    pub briefing_summary: String,
}

/// Computes the complete [`RavagerSiegeConvergence`] from the Exile's 12-faction standings,
/// Force Sight x G0-T0 resonances, orbital fuel status, and Atris Polar Academy resolution.
pub fn evaluate_ravager_convergence(
    snapshot: &FactionSnapshot,
    resonances: &[ResonanceEvaluation],
) -> RavagerSiegeConvergence {
    let is_active = |id: ResonanceId| -> bool {
        resonances
            .iter()
            .any(|r| r.def.id == id && r.status == ResonanceStatus::Active)
    };
    let active_resonances_count = resonances
        .iter()
        .filter(|r| r.status == ResonanceStatus::Active)
        .count();

    let mut allied = Vec::new();
    let mut hostile = Vec::new();

    // Base Citadel Station survival baseline before player choices.
    let mut defense: i32 = 25;
    let mut fuel: i32 = 20;

    // 1. TSF standing -> Citadel internal security & dock defense wings.
    let tsf = snapshot.score(FactionId::Tsf);
    if tsf >= UNLOCK_TIER_TRUSTED_CONTENT {
        defense += 18;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Tsf,
            label: "TSF Heavy Security Battalions",
            impact_points: 18,
            detail: "Lieutenant Grenn deploys veteran TSF breach squads and fortified bulkhead turrets across Citadel Station.",
        });
    } else if tsf >= UNLOCK_TIER_FAVORED_CONTENT {
        defense += 10;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Tsf,
            label: "TSF Patrol Reserve",
            impact_points: 10,
            detail: "TSF officers hold the residential modules and keep civilian evacuation shuttles clear.",
        });
    } else if tsf <= TIER_HOSTILE_MAX {
        defense -= 12;
        hostile.push(SiegeFactionAsset {
            faction: FactionId::Tsf,
            label: "Fractured TSF Command",
            impact_points: -12,
            detail: "Demoralized, undermanned TSF precincts struggle to coordinate dock defenses under Sith boarding fire.",
        });
    }

    // 2. Ithorians vs. Czerka + Telos Surface Land Court Mediation.
    let ithor = snapshot.score(FactionId::Ithorians);
    let czerka = snapshot.score(FactionId::Czerka);
    match snapshot.court_ruling {
        COURT_RULING_ITHORIANS => {
            defense += 14;
            fuel += 10;
            allied.push(SiegeFactionAsset {
                faction: FactionId::Ithorians,
                label: "Ithorian Surface Shield Pylon Array",
                impact_points: 14,
                detail: "Full-power planetary restoration shields project upward to absorb Ravager orbital shockwaves.",
            });
            if czerka <= -30 {
                defense -= 8;
                hostile.push(SiegeFactionAsset {
                    faction: FactionId::Czerka,
                    label: "Czerka Salvage Blackout",
                    impact_points: -8,
                    detail: "Evicted Czerka executives strip docking cranes and withhold auxiliary power relays during the siege.",
                });
            }
        }
        COURT_RULING_CZERKA => {
            defense += 10;
            allied.push(SiegeFactionAsset {
                faction: FactionId::Czerka,
                label: "Czerka Automated Turret Network",
                impact_points: 10,
                detail: "Czerka activates lethal corporate defense batteries across the docks (at heavy civilian cost).",
            });
            if ithor <= -30 {
                defense -= 10;
                fuel -= 8;
                hostile.push(SiegeFactionAsset {
                    faction: FactionId::Ithorians,
                    label: "Collapsed Restoration Shield Grid",
                    impact_points: -10,
                    detail: "With Ithorian stewardship revoked, surface restoration shields fail to stabilize orbital power.",
                });
            }
        }
        COURT_RULING_THIRD_WAY_COMPROMISE => {
            defense += 16;
            fuel += 12;
            allied.push(SiegeFactionAsset {
                faction: FactionId::Republic,
                label: "Joint Republic-Audited Dual Defense Grid",
                impact_points: 16,
                detail: "Neither Ithorians nor Czerka got a monopoly, but both surface shield pylons and dock turrets fire together.",
            });
        }
        _ => {
            if ithor >= UNLOCK_TIER_FAVORED_CONTENT {
                defense += 8;
                allied.push(SiegeFactionAsset {
                    faction: FactionId::Ithorians,
                    label: "Ithorian Med-Bay & Shield Engineers",
                    impact_points: 8,
                    detail: "Ithorian technicians stabilize Citadel life-support and emergency shields.",
                });
            }
            if czerka >= UNLOCK_TIER_FAVORED_CONTENT {
                defense += 6;
                allied.push(SiegeFactionAsset {
                    faction: FactionId::Czerka,
                    label: "Czerka Mercenary Dock Security",
                    impact_points: 6,
                    detail: "Czerka security contractors hold Hangar Bay docking clamps against Sith dropships.",
                });
            }
        }
    }

    // 3. Fuel Crisis & Hutt Cartel Corridor.
    let hutts = snapshot.score(FactionId::Hutts);
    if snapshot.fuel_secured {
        fuel += 45;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Hutts,
            label: "Vogga's Reserve Fuel Convoys",
            impact_points: 14,
            detail: "Full orbital fuel reserves keep Citadel Station's deflectors and Republic corvettes at combat burn.",
        });
    } else {
        fuel -= 10;
        hostile.push(SiegeFactionAsset {
            faction: FactionId::Hutts,
            label: "Critical Orbital Fuel Shortage",
            impact_points: -14,
            detail: "Without Vogga's fuel pipeline, Citadel Station's shields brown out minutes into the Ravager's opening salvo.",
        });
    }
    if is_active(ResonanceId::HuttCartelBlockadeBreakers) || hutts >= 20 {
        fuel += 20;
        defense += 6;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Hutts,
            label: "Cartel Blockade-Breaker Freighters",
            impact_points: 10,
            detail: "Armed Hutt haulers screen Citadel docking lanes and drop emergency fuel pods under fire.",
        });
    } else if hutts <= TIER_HOSTILE_MAX {
        fuel -= 10;
        hostile.push(SiegeFactionAsset {
            faction: FactionId::Hutts,
            label: "Hutt Price Gouging & Embargo",
            impact_points: -8,
            detail: "Hostile Cartels choke auxiliary fuel shipments right before Nihilus arrives.",
        });
    }

    // 4. Exchange Standing & Shadow Requisition.
    let exch = snapshot.score(FactionId::Exchange);
    if is_active(ResonanceId::ShadowExchangeLeverage) {
        defense += 14;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Exchange,
            label: "Shadow-Requisitioned Exchange Privateers",
            impact_points: 14,
            detail: "G0-T0 turns Exchange proton mines and syndicate gunships against Sith boarding shuttles.",
        });
    } else if exch >= UNLOCK_TIER_FAVORED_CONTENT {
        defense += 6;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Exchange,
            label: "Exchange Black-Market Munitions Cache",
            impact_points: 6,
            detail: "Syndicate contacts supply heavy thermal ordnance to protect their Citadel Station investments.",
        });
    } else if exch <= TIER_HOSTILE_MAX {
        defense -= 12;
        hostile.push(SiegeFactionAsset {
            faction: FactionId::Exchange,
            label: "Exchange Retaliation Saboteurs",
            impact_points: -12,
            detail: "Vengeful Exchange cells exploit the Sith assault to ambush Exile allies and sabotage dock doors.",
        });
    }

    // 5. Republic & Onderon Royalists vs. Separatists.
    let repub = snapshot.score(FactionId::Republic);
    if repub >= UNLOCK_TIER_TRUSTED_CONTENT || is_active(ResonanceId::RepublicKhoondaBastion) {
        defense += 16;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Republic,
            label: "Admiral Onasi's Reinforced Hammerhead Vanguard",
            impact_points: 16,
            detail: "Coordinated Republic cruisers lock broadsides around Citadel Station ahead of schedule.",
        });
    } else if repub >= UNLOCK_TIER_FAVORED_CONTENT {
        defense += 8;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Republic,
            label: "Republic Defense Frigate Escort",
            impact_points: 8,
            detail: "Republic patrols screen Citadel's civilian spire during the opening barrage.",
        });
    }

    let roy = snapshot.score(FactionId::OnderonRoyalists);
    let sep = snapshot.score(FactionId::OnderonSeparatists);
    if roy >= TIER_TRUSTED_MIN {
        defense += 12;
        allied.push(SiegeFactionAsset {
            faction: FactionId::OnderonRoyalists,
            label: "Queen Talia's Onderon Cruiser Wing",
            impact_points: 12,
            detail: "Loyalist Iziz warships jump in beside Admiral Onasi to blunt the Ravager's escort screen.",
        });
    } else if sep >= TIER_TRUSTED_MIN {
        if snapshot.goto_recruited && snapshot.score(FactionId::GotoShadowNetwork) >= GOTO_ASCENDANT_MIN {
            defense += 8;
            allied.push(SiegeFactionAsset {
                faction: FactionId::OnderonSeparatists,
                label: "Shadow-Redirected Vaklu Privateers",
                impact_points: 8,
                detail: "G0-T0's Ascendant network bribes Separatist raiders to harry Nihilus's flanks instead of Republic convoys.",
            });
        } else {
            defense -= 10;
            hostile.push(SiegeFactionAsset {
                faction: FactionId::OnderonSeparatists,
                label: "Onderon Secession Fleet Drain",
                impact_points: -10,
                detail: "Vaklu's breakaway starships tie down Republic reserves that would otherwise have shielded Telos.",
            });
        }
    }

    // 6. Mandalorians (Clan Ordo) & Nar Shaddaa Refugees / Serroco.
    if snapshot.score(FactionId::Mandalorians) >= 20 || is_active(ResonanceId::MandalorianVanguardPact) {
        defense += 12;
        allied.push(SiegeFactionAsset {
            faction: FactionId::Mandalorians,
            label: "Clan Ordo Ravager Boarding Wing",
            impact_points: 12,
            detail: "Mandalore's veteran breaching squads tear straight into the Ravager's hull beside the Exile.",
        });
    }
    if is_active(ResonanceId::RefugeeSerrocoAccord) {
        defense += 10;
        allied.push(SiegeFactionAsset {
            faction: FactionId::NarShaddaaRefugees,
            label: "Relocated Refugee & Serroco Veteran Militia",
            impact_points: 10,
            detail: "Displaced Mandalorian-War veterans brought from Nar Shaddaa hold Citadel corridors with grim discipline.",
        });
    }

    // 7. G0-T0 Shadow Network Covert Sabotage Factor (`0..=100`; strictly `0` while locked!).
    let goto_sabotage_factor = if !snapshot.goto_recruited {
        0
    } else {
        let goto_score = i32::from(snapshot.score(FactionId::GotoShadowNetwork).max(0));
        let shadow_resonances = resonances
            .iter()
            .filter(|r| r.status == ResonanceStatus::Active && r.def.requires_goto_network)
            .count() as i32;
        let palindrome_bonus = if is_active(ResonanceId::ShadowHandOverTelos) {
            25
        } else {
            0
        };
        if palindrome_bonus > 0 {
            allied.push(SiegeFactionAsset {
                faction: FactionId::GotoShadowNetwork,
                label: "Shadow Hand Transponder & Battery Sabotage",
                impact_points: 20,
                detail: "G0-T0's covert spoof beacons cripple the Ravager's dorsal batteries during the final approach.",
            });
        }
        (15 + goto_score + shadow_resonances * 8 + palindrome_bonus).clamp(0, 100)
    };

    // 8. Atris Polar Academy Morale Shift (`-25..=+25`) right before the Ravager arrives.
    let atris_polar_morale_shift = match snapshot.atris_outcome {
        AtrisOutcome::Redeemed => 15,
        AtrisOutcome::UndividedJudgment => 12,
        AtrisOutcome::Slain => -12,
        AtrisOutcome::Unresolved => 0,
    };

    // 9. TSF Intel Corridor bonus.
    if is_active(ResonanceId::TsfIntelCorridor) {
        defense += 6;
    }

    let citadel_defense_rating = defense.clamp(0, 100);
    let orbital_fuel_readiness = fuel.clamp(0, 100);

    // Weighted convergence score (`0..=100`) combining Citadel defense, fuel readiness, G0-T0
    // sabotage, Force Sight resonances, and Atris Polar morale.
    let raw_total = (citadel_defense_rating * 45
        + orbital_fuel_readiness * 25
        + goto_sabotage_factor * 20
        + ((active_resonances_count as i32).min(10) * 10) * 10)
        / 100
        + (atris_polar_morale_shift / 2);
    let total_convergence_score = raw_total.clamp(0, 100);

    let palindrome_tier = if total_convergence_score >= 78 {
        PalindromeOutcomeTier::TriumphantConvergence
    } else if total_convergence_score >= 54 {
        PalindromeOutcomeTier::HardFoughtDefense
    } else if total_convergence_score >= 30 {
        PalindromeOutcomeTier::BatteredSurvival
    } else {
        PalindromeOutcomeTier::Catastrophic
    };

    let briefing_summary = format!(
        "TELOS PALINDROME [{tier}] | Defense {citadel_defense_rating}/100 | Fuel {orbital_fuel_readiness}/100 | \
         G0-T0 Sabotage {goto_sabotage_factor}/100 | Atris Morale {atris_polar_morale_shift:+} | \
         Resonances {active_resonances_count}/12 | Allies: {ally_cnt}, Complications: {hostile_cnt}",
        tier = palindrome_tier.label(),
        ally_cnt = allied.len(),
        hostile_cnt = hostile.len(),
    );

    RavagerSiegeConvergence {
        citadel_defense_rating,
        orbital_fuel_readiness,
        goto_sabotage_factor,
        atris_polar_morale_shift,
        total_convergence_score,
        active_resonances_count,
        allied_reinforcements: allied,
        hostile_complications: hostile,
        palindrome_tier,
        briefing_summary,
    }
}

/// Live `Runner` convenience wrapper computing Resonances + Telos Palindrome convergence in one call.
pub fn evaluate_runner_palindrome(
    runner: &Runner,
) -> (FactionSnapshot, Vec<ResonanceEvaluation>, RavagerSiegeConvergence) {
    let snap = snapshot_from_runner(runner);
    let resonances = evaluate_resonances(&snap);
    let convergence = evaluate_ravager_convergence(&snap, &resonances);
    (snap, resonances, convergence)
}

// ====================================================================================================
// Comprehensive Unit Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn set_num(img: &mut Image, name: &str, value: i8) {
        write_raw_u8(img, name, value as u8);
    }

    #[test]
    fn all_12_factions_and_global_keys_fit_21_byte_limit() {
        assert_eq!(FactionId::ALL.len(), 12);
        let mut seen_keys = std::collections::HashSet::new();
        for (idx, &faction) in FactionId::ALL.iter().enumerate() {
            assert_eq!(faction.index(), idx);
            assert_eq!(FactionId::from_index(idx), Some(faction));
            let key = faction.global_key();
            assert!(key.is_ascii(), "key '{key}' must be ASCII");
            assert!(
                key.len() <= MAX_GLOBAL_KEY_BYTES,
                "key '{key}' ({} bytes) exceeds {MAX_GLOBAL_KEY_BYTES}",
                key.len()
            );
            assert!(seen_keys.insert(key), "duplicate faction key '{key}'");
            assert!(!faction.display_name().is_empty());
            assert!(!faction.short_label().is_empty());
        }
        assert_eq!(FactionId::from_index(12), None);

        for &key in &ALL_MANAGED_GLOBAL_KEYS {
            assert!(key.is_ascii());
            assert!(
                key.len() <= MAX_GLOBAL_KEY_BYTES,
                "managed key '{key}' ({} bytes) exceeds {MAX_GLOBAL_KEY_BYTES}",
                key.len()
            );
        }

        // Verify all 12 factions round-trip negative, zero, and positive scores inside Image.
        let mut img = Image::default();
        ensure_faction_globals(&mut img);
        for (i, &faction) in FactionId::ALL.iter().enumerate() {
            let score = ((i as i16) * 15 - 75) as i8; // spans -75 .. +90
            set_reputation(&mut img, faction, score);
            assert_eq!(get_reputation(&img, faction), score);
        }
        // Clamping beyond -100..+100 never wraps i8.
        set_reputation(&mut img, FactionId::Tsf, 120);
        assert_eq!(get_reputation(&img, FactionId::Tsf), REP_MAX);
        set_reputation(&mut img, FactionId::Exchange, -120);
        assert_eq!(get_reputation(&img, FactionId::Exchange), REP_MIN);
    }

    #[test]
    fn standing_tiers_and_balanced_unlock_pacing() {
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -60, false), FactionStanding::Hated);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -59, false), FactionStanding::Hostile);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -25, false), FactionStanding::Hostile);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -24, false), FactionStanding::Wary);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -10, false), FactionStanding::Wary);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, -9, false), FactionStanding::Neutral);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 0, false), FactionStanding::Neutral);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 9, false), FactionStanding::Neutral);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 10, false), FactionStanding::Favored);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 25, false), FactionStanding::Trusted);
        assert_eq!(FactionStanding::from_score(FactionId::Tsf, 50, false), FactionStanding::Revered);

        // G0-T0 Shadow Network standing tiers: Locked -> Active -> Ascendant.
        assert_eq!(
            FactionStanding::from_score(FactionId::GotoShadowNetwork, 50, false),
            FactionStanding::Locked
        );
        assert_eq!(
            FactionStanding::from_score(FactionId::GotoShadowNetwork, 10, true),
            FactionStanding::Active
        );
        assert_eq!(
            FactionStanding::from_score(FactionId::GotoShadowNetwork, 35, true),
            FactionStanding::Ascendant
        );

        // Balanced pacing: reasonable Exchange work on Telos (Help Samhan +14, Back Luxa +15 = +29)
        // clears Favored (+15) easily and reaches Trusted (+25) without obsessive min-maxing!
        assert_eq!(ContentUnlockTier::from_score(14), ContentUnlockTier::None);
        assert_eq!(ContentUnlockTier::from_score(15), ContentUnlockTier::FavoredContent);
        assert_eq!(ContentUnlockTier::from_score(30), ContentUnlockTier::TrustedContent);
        assert_eq!(ContentUnlockTier::from_score(50), ContentUnlockTier::ReveredContent);
    }

    #[test]
    fn telos_bounties_samhan_and_reload_idempotency() {
        let mut img = Image::default();

        // Solve Escaped Criminals (202TEL_Bounty_Killers == 6) + Batono for TSF + Turn Samhan In (retail Boolean!)
        set_num(&mut img, "202TEL_Bounty_Killers", 6);
        set_num(&mut img, "202TEL_Batono", 13);
        set_retail_bool(&mut img, "202TEL_Samhan_Gone", true);
        set_num(&mut img, "200TEL_Sting", 11);
        set_num(&mut img, "200TEL_Smuggling", 20); // Retail 202grenn bust sentinel must NOT trigger Samhan-help!

        let rep1 = sync_from_telos_globals(&mut img, false);
        assert_eq!(get_reputation(&img, FactionId::Tsf), 12 + 10 + 12); // +34 (Trusted!)
        assert_eq!(get_reputation(&img, FactionId::Republic), 4);
        assert_eq!(get_reputation(&img, FactionId::Exchange), -15);
        assert_eq!(rep1.applied_events.len(), 3);
        assert!(!rep1.toasts.is_empty());
        assert!(rep1.toasts[0].summary_line.contains("TSF"));

        // Simulate save/load by cloning raw GLOBALVARS.res bytes and running sync repeatedly!
        let mut reloaded = img.clone();
        for _ in 0..5 {
            let rep_dup = sync_from_telos_globals(&mut reloaded, false);
            assert!(
                rep_dup.toasts.is_empty(),
                "reload sync must emit zero duplicate toasts"
            );
            assert!(rep_dup.applied_events.is_empty());
        }
        assert_eq!(get_reputation(&reloaded, FactionId::Tsf), 34);
        assert_eq!(get_reputation(&reloaded, FactionId::Exchange), -15);
    }

    #[test]
    fn telos_samhan_help_and_batono_lorso_alternate_paths() {
        let mut img = Image::default();

        // Turn Batono over to Jana Lorso (retail Boolean) + Help Samhan complete smuggling (200TEL_Sting = 20)
        set_retail_bool(&mut img, "203TEL_Batono_Lorso", true);
        set_num(&mut img, "200TEL_Smuggling", 9);
        set_num(&mut img, "200TEL_Sting", 20);

        let rep = sync_from_telos_globals(&mut img, false);
        assert_eq!(get_reputation(&img, FactionId::Czerka), 8);
        assert_eq!(get_reputation(&img, FactionId::Exchange), 14);
        assert_eq!(get_reputation(&img, FactionId::Tsf), -18); // -8 (Lorso) - 10 (Samhan)
        assert!(rep.applied_events.contains(&LedgerEvent::TelosBatonoGivenToLorso));
        assert!(rep.applied_events.contains(&LedgerEvent::TelosSamhanHelped));

        // Re-sync is 100% idempotent.
        assert!(sync_from_telos_globals(&mut img, false).toasts.is_empty());
    }

    #[test]
    fn telos_exchange_luxa_and_slusk_single_side_vs_both_dead_reconciliation() {
        // Case A: Pick one side (Slusk dead, Luxa alive) -> +15 Exchange.
        let mut img_one = Image::default();
        set_retail_bool(&mut img_one, "203TEL_Slusk_Dead", true);
        let r1 = sync_from_telos_globals(&mut img_one, false);
        assert_eq!(get_reputation(&img_one, FactionId::Exchange), 15);
        assert_eq!(get_reputation(&img_one, FactionId::Tsf), 0);
        assert!(r1.applied_events.contains(&LedgerEvent::TelosExchangeBackedOneSide));

        // Now 15 seconds later in the same room, the player ALSO kills Luxa -> reconciles cleanly to EXACT -25 Exchange, +6 TSF!
        set_retail_bool(&mut img_one, "207TEL_Destroy_Luxa", true);
        let r2 = sync_from_telos_globals(&mut img_one, false);
        assert_eq!(get_reputation(&img_one, FactionId::Exchange), -25);
        assert_eq!(get_reputation(&img_one, FactionId::Tsf), 6);
        assert!(r2
            .applied_events
            .contains(&LedgerEvent::TelosExchangeKilledBothLuxaAndSlusk));
        assert!(sync_from_telos_globals(&mut img_one, false).toasts.is_empty());

        // Case B: Both already dead on save load -> identical exact -25 Exchange, +6 TSF!
        let mut img_both = Image::default();
        set_retail_bool(&mut img_both, "203TEL_Slusk_Dead", true);
        set_retail_bool(&mut img_both, "207TEL_Destroy_Luxa", true);
        let rb = sync_from_telos_globals(&mut img_both, false);
        assert_eq!(get_reputation(&img_both, FactionId::Exchange), -25);
        assert_eq!(get_reputation(&img_both, FactionId::Tsf), 6);
        assert_eq!(rb.applied_events, vec![LedgerEvent::TelosExchangeKilledBothLuxaAndSlusk]);

        // Case C: Back Slusk (Luxa dead, Slusk alive) -> +15 Exchange, THEN kill Slusk sequentially -> exact -25 Exchange, +6 TSF!
        let mut img_slusk = Image::default();
        set_retail_bool(&mut img_slusk, "207TEL_Destroy_Luxa", true);
        let rs1 = sync_from_telos_globals(&mut img_slusk, false);
        assert_eq!(get_reputation(&img_slusk, FactionId::Exchange), 15);
        assert_eq!(get_reputation(&img_slusk, FactionId::Tsf), 0);
        assert!(rs1.applied_events.contains(&LedgerEvent::TelosExchangeBackedOneSide));

        set_retail_bool(&mut img_slusk, "203TEL_Slusk_Dead", true);
        let rs2 = sync_from_telos_globals(&mut img_slusk, false);
        assert_eq!(get_reputation(&img_slusk, FactionId::Exchange), -25);
        assert_eq!(get_reputation(&img_slusk, FactionId::Tsf), 6);
        assert!(rs2
            .applied_events
            .contains(&LedgerEvent::TelosExchangeKilledBothLuxaAndSlusk));
        assert!(sync_from_telos_globals(&mut img_slusk, false).toasts.is_empty());
    }

    #[test]
    fn telos_ithorians_czerka_surface_dispute_and_court_mediation_paths() {
        // Path 1: Citadel Ithorian defense + 3 Ithorian Surface Quests + Ruling for Ithorians
        let mut img_ith = Image::default();
        set_num(&mut img_ith, "204TEL_Mercs_Dead", 4);
        write_raw_u8(&mut img_ith, GLOBAL_TEL_DISPUTE_Q1, DISPUTE_ITHORIAN);
        write_raw_u8(&mut img_ith, GLOBAL_TEL_DISPUTE_Q2, DISPUTE_ITHORIAN);
        write_raw_u8(&mut img_ith, GLOBAL_TEL_DISPUTE_Q3, DISPUTE_ITHORIAN);
        write_raw_u8(&mut img_ith, GLOBAL_TEL_COURT_RULING, COURT_RULING_ITHORIANS);

        let _ = sync_from_telos_globals(&mut img_ith, false);
        // Ithorians: +15 (Citadel) + 8 + 8 + 9 (Q1-Q3) + 20 (Court) = +60 (Revered!)
        // Czerka:    -10 (Citadel) - 6 - 6 - 7 (Q1-Q3) - 30 (Court) = -59 (Hostile!)
        assert_eq!(get_reputation(&img_ith, FactionId::Ithorians), 60);
        assert_eq!(get_reputation(&img_ith, FactionId::Czerka), -59);
        assert!(sync_from_telos_globals(&mut img_ith, false).toasts.is_empty());

        // Path 2: Citadel Czerka victory (`200TEL_Control == 2`) + Ruling for Czerka (heavy -30 Ithorian penalty!)
        let mut img_cz = Image::default();
        set_num(&mut img_cz, "200TEL_Control", 2);
        write_raw_u8(&mut img_cz, GLOBAL_TEL_COURT_RULING, COURT_RULING_CZERKA);
        let _ = sync_from_telos_globals(&mut img_cz, false);
        assert_eq!(get_reputation(&img_cz, FactionId::Czerka), 35); // +15 + 20
        assert_eq!(get_reputation(&img_cz, FactionId::Ithorians), -45); // -15 - 30

        // Path 3: High-INT / Persuade Third-Way Compromise!
        let mut img_mid = Image::default();
        set_num(&mut img_mid, "203TEL_Habat", 11);
        write_raw_u8(&mut img_mid, GLOBAL_TEL_DISPUTE_Q1, DISPUTE_BALANCED_COMPROMISE);
        write_raw_u8(&mut img_mid, GLOBAL_TEL_DISPUTE_Q2, DISPUTE_BALANCED_COMPROMISE);
        write_raw_u8(&mut img_mid, GLOBAL_TEL_DISPUTE_Q3, DISPUTE_BALANCED_COMPROMISE);
        write_raw_u8(&mut img_mid, GLOBAL_TEL_COURT_RULING, COURT_RULING_THIRD_WAY_COMPROMISE);
        let _ = sync_from_telos_globals(&mut img_mid, false);

        // Court Compromise hits -10 Ithorians, -10 Czerka, +10 Republic, +10 G0-T0 (banked while locked!)
        assert_eq!(get_reputation(&img_mid, FactionId::Ithorians), 15 + 4 + 3 - 10); // +12
        assert_eq!(get_reputation(&img_mid, FactionId::Czerka), -10 + 4 + 3 - 10); // -13
        assert_eq!(get_reputation(&img_mid, FactionId::Republic), 4 + 4 + 6 + 10); // +24
        assert_eq!(get_reputation(&img_mid, FactionId::GotoShadowNetwork), 4 + 10); // +14 banked!

        // Before G0-T0 joins party, Shadow Network MUST remain Locked!
        let snap_locked = snapshot_from_globals(&img_mid, Some(true), false);
        assert_eq!(
            snap_locked.standing(FactionId::GotoShadowNetwork),
            FactionStanding::Locked
        );
        assert!(!snap_locked.is_goto_network_unlocked());

        // Once G0-T0 joins party, Shadow Network unlocks AND adds +10 operational footing on top of banked leverage!
        let unlock_rep = sync_from_telos_globals(&mut img_mid, true);
        assert!(unlock_rep
            .applied_events
            .contains(&LedgerEvent::GotoShadowNetworkUnlocked));
        assert_eq!(get_reputation(&img_mid, FactionId::GotoShadowNetwork), 24);
        let snap_active = snapshot_from_globals(&img_mid, Some(true), true);
        assert_eq!(
            snap_active.standing(FactionId::GotoShadowNetwork),
            FactionStanding::Active
        );
    }

    #[test]
    fn fuel_crisis_and_goto_gating_of_force_sight_resonances() {
        let mut img = Image::default();
        // Help Samhan (+14) + Back Luxa (+15) -> +29 Exchange; Vogga Fuel -> +10 Hutts, +10 TSF, +10 Republic;
        // Nar Shaddaa Refugees protected (+20 Refugees).
        set_num(&mut img, "200TEL_Sting", 20);
        set_retail_bool(&mut img, "203TEL_Slusk_Dead", true);
        set_num(&mut img, "200TEL_Fuel", 4);
        set_num(&mut img, "302NAR_Refugee_Favor", 2);
        let _ = sync_from_galactic_globals(&mut img, false);

        assert_eq!(get_reputation(&img, FactionId::Hutts), 10);
        assert_eq!(get_reputation(&img, FactionId::Tsf), 0); // -10 Samhan + 10 Fuel
        assert_eq!(get_reputation(&img, FactionId::Republic), 10);
        assert_eq!(get_reputation(&img, FactionId::NarShaddaaRefugees), 20);
        assert_eq!(get_reputation(&img, FactionId::Exchange), 14 + 15 - 8); // +21

        // 1. Without Force Sight: even seeded nodes remain Dormant (blocked_by_force_sight == true).
        let snap_no_sight = snapshot_from_globals(&img, Some(false), false);
        let res_no_sight = evaluate_resonances(&snap_no_sight);
        let conduit_no = res_no_sight
            .iter()
            .find(|r| r.def.id == ResonanceId::TelosExchangeConduit)
            .unwrap();
        assert_eq!(conduit_no.status, ResonanceStatus::Dormant);
        assert!(conduit_no.blocked_by_force_sight);

        // 2. With Force Sight (e.g. Awakened Tank Golem INT 16 path!) BEFORE G0-T0 joins:
        //    - TelosExchangeConduit activates immediately (no G0-T0 required!).
        //    - RefugeeSerrocoAccord is SENSED (Force Sight sees it, blocked_by_goto_lock == true!).
        write_raw_u8(&mut img, GLOBAL_FORCE_SIGHT, 1);
        let snap_sight_no_goto = snapshot_from_globals(&img, None, false);
        let res_sight = evaluate_resonances(&snap_sight_no_goto);
        let conduit_yes = res_sight
            .iter()
            .find(|r| r.def.id == ResonanceId::TelosExchangeConduit)
            .unwrap();
        assert_eq!(conduit_yes.status, ResonanceStatus::Active);

        let ref_sensed = res_sight
            .iter()
            .find(|r| r.def.id == ResonanceId::RefugeeSerrocoAccord)
            .unwrap();
        assert_eq!(ref_sensed.status, ResonanceStatus::Sensed);
        assert!(ref_sensed.blocked_by_goto_lock);

        // 3. Recruit G0-T0 -> RefugeeSerrocoAccord flips Active AND persists idempotently in PR_RESONANCE_A/B!
        let _ = sync_from_galactic_globals(&mut img, true);
        let snap_with_goto = snapshot_from_globals(&img, None, true);
        let res_with_goto = evaluate_resonances(&snap_with_goto);
        let ref_active = res_with_goto
            .iter()
            .find(|r| r.def.id == ResonanceId::RefugeeSerrocoAccord)
            .unwrap();
        assert_eq!(ref_active.status, ResonanceStatus::Active);

        let first_persist = persist_active_resonances(&mut img, &res_with_goto);
        assert!(first_persist.contains(&ResonanceId::TelosExchangeConduit));
        assert!(first_persist.contains(&ResonanceId::RefugeeSerrocoAccord));
        assert!(is_resonance_persisted(&img, ResonanceId::RefugeeSerrocoAccord));
        // Second persist is strictly idempotent.
        assert!(persist_active_resonances(&mut img, &res_with_goto).is_empty());
    }

    #[test]
    fn telos_palindrome_ravager_convergence_scales_from_catastrophic_to_triumphant() {
        // Scenario 1: Catastrophic -- no fuel, hostile Exchange & TSF, Vaklu secession, Atris slain, G0-T0 locked.
        let mut img_bad = Image::default();
        set_reputation(&mut img_bad, FactionId::Tsf, -35);
        set_reputation(&mut img_bad, FactionId::Exchange, -40);
        set_reputation(&mut img_bad, FactionId::Ithorians, -45);
        set_reputation(&mut img_bad, FactionId::Czerka, -10);
        set_reputation(&mut img_bad, FactionId::Hutts, -30);
        set_reputation(&mut img_bad, FactionId::OnderonSeparatists, 35);
        set_num(&mut img_bad, "262TEL_Atris_Dead", 1);
        write_raw_u8(&mut img_bad, GLOBAL_TEL_COURT_RULING, COURT_RULING_CZERKA);

        let snap_bad = snapshot_from_globals(&img_bad, Some(false), false);
        let res_bad = evaluate_resonances(&snap_bad);
        let conv_bad = evaluate_ravager_convergence(&snap_bad, &res_bad);
        assert_eq!(conv_bad.goto_sabotage_factor, 0);
        assert_eq!(conv_bad.atris_polar_morale_shift, -12);
        assert_eq!(conv_bad.palindrome_tier, PalindromeOutcomeTier::Catastrophic);
        assert!(conv_bad.hostile_complications.len() >= 4);

        // Scenario 2: Triumphant Palindrome Convergence -- Force Sight + Ascendant G0-T0 + allied galaxy + Atris redeemed!
        let mut img_good = Image::default();
        write_raw_u8(&mut img_good, GLOBAL_FORCE_SIGHT, 1);
        set_num(&mut img_good, "202TEL_Bounty_Killers", 7);
        set_num(&mut img_good, "202TEL_Batono", 13);
        set_num(&mut img_good, "200TEL_Fuel", 5);
        set_num(&mut img_good, "204TEL_Mercs_Dead", 4);
        write_raw_u8(&mut img_good, GLOBAL_TEL_DISPUTE_Q1, DISPUTE_BALANCED_COMPROMISE);
        write_raw_u8(&mut img_good, GLOBAL_TEL_DISPUTE_Q2, DISPUTE_BALANCED_COMPROMISE);
        write_raw_u8(&mut img_good, GLOBAL_TEL_DISPUTE_Q3, DISPUTE_BALANCED_COMPROMISE);
        write_raw_u8(&mut img_good, GLOBAL_TEL_COURT_RULING, COURT_RULING_THIRD_WAY_COMPROMISE);
        set_num(&mut img_good, "302NAR_Refugee_Favor", 2);
        set_num(&mut img_good, "000_Goto_Hutts", 1);
        set_num(&mut img_good, "500OND_Civil_War", 2);
        set_num(&mut img_good, "411DXN_Complete", 1);
        set_num(&mut img_good, "602DAN_End", 1);
        set_num(&mut img_good, "000_Goto_Paid", 2);
        set_num(&mut img_good, "262TEL_Atris_End", 1);

        let _ = sync_from_galactic_globals(&mut img_good, true);
        let snap_good = snapshot_from_globals(&img_good, None, true);
        assert_eq!(
            snap_good.standing(FactionId::GotoShadowNetwork),
            FactionStanding::Ascendant
        );
        let res_good = evaluate_resonances(&snap_good);
        let shadow_hand = res_good
            .iter()
            .find(|r| r.def.id == ResonanceId::ShadowHandOverTelos)
            .unwrap();
        assert_eq!(
            shadow_hand.status,
            ResonanceStatus::Active,
            "Ascendant G0-T0 + 3+ active resonances must unlock ShadowHandOverTelos"
        );

        let conv_good = evaluate_ravager_convergence(&snap_good, &res_good);
        assert_eq!(
            conv_good.palindrome_tier,
            PalindromeOutcomeTier::TriumphantConvergence
        );
        assert!(conv_good.goto_sabotage_factor >= 70);
        assert!(conv_good.orbital_fuel_readiness >= 80);
        assert!(conv_good.citadel_defense_rating >= 85);
        assert_eq!(conv_good.atris_polar_morale_shift, 15);
        assert!(conv_good.hostile_complications.is_empty());
        assert!(conv_good.allied_reinforcements.len() >= 6);
        assert!(conv_good.briefing_summary.contains("Triumphant Palindrome Convergence"));

        // Verify UI overview snapshot covers all 12 factions cleanly.
        let rows = snap_good.overview_rows(&res_good);
        assert_eq!(rows.len(), 12);
        assert!(!rows[FactionId::GotoShadowNetwork.index()].locked);
        assert!(rows[FactionId::GotoShadowNetwork.index()].active_resonances >= 4);
    }

    #[test]
    fn early_golem_force_sight_double_cross_samhan_and_vaklu_ascendant_redirect() {
        // 1. Verify early Force Sight via Awakened Tank Golem INT 16 (`PR_TEL_GOLEM_FSIGHT = 1`)
        //    plus `200TEL_Killers_Dead >= 2` alternate bounty trigger AND Samhan double-cross reconciliation!
        let mut img = Image::default();
        set_num(&mut img, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        set_num(&mut img, "200TEL_Killers_Dead", 2);
        // Step A: Help Samhan provisionally (`200TEL_Smuggling = 9`).
        set_num(&mut img, "200TEL_Smuggling", 9);
        let r1 = sync_from_telos_globals(&mut img, false);
        assert!(r1.applied_events.contains(&LedgerEvent::TelosEscapedCriminalsSolved));
        assert!(r1.applied_events.contains(&LedgerEvent::TelosSamhanHelped));
        assert_eq!(get_reputation(&img, FactionId::Tsf), 12 - 10); // +2
        assert_eq!(get_reputation(&img, FactionId::Exchange), 14);

        // Step B: Betray Samhan into Grenn's trap (`202TEL_Samhan_Gone = true`) -> reconciles to exact
        //         +12 (Criminals) + 12 (Bust) = +24 TSF, -15 Exchange!
        set_retail_bool(&mut img, "202TEL_Samhan_Gone", true);
        let r2 = sync_from_telos_globals(&mut img, false);
        assert!(r2.applied_events.contains(&LedgerEvent::TelosSamhanBusted));
        assert_eq!(get_reputation(&img, FactionId::Tsf), 24);
        assert_eq!(get_reputation(&img, FactionId::Exchange), -15);

        // Step C: Kill both Luxa & Slusk -> Exchange drops to -40 (Hostile) -> ExchangeBloodFeud active
        //         immediately because PR_TEL_GOLEM_FSIGHT unlocked Force Sight early on Telos!
        set_retail_bool(&mut img, "203TEL_Slusk_Dead", true);
        set_retail_bool(&mut img, "207TEL_Destroy_Luxa", true);
        let _ = sync_from_telos_globals(&mut img, false);
        assert_eq!(get_reputation(&img, FactionId::Exchange), -40);
        assert_eq!(get_reputation(&img, FactionId::Tsf), 30);

        let snap = snapshot_from_globals(&img, None, false);
        assert!(snap.force_sight_unlocked, "PR_TEL_GOLEM_FSIGHT must unlock Force Sight");
        let resonances = evaluate_resonances(&snap);
        let feud = resonances
            .iter()
            .find(|r| r.def.id == ResonanceId::ExchangeBloodFeud)
            .unwrap();
        assert_eq!(feud.status, ResonanceStatus::Active);

        // 2. Verify Onderon Separatists (Vaklu) + Undivided Atris + Ascendant G0-T0 privateer redirection
        //    AND pure ASCII UI copy across every Resonance Node and Siege Asset!
        set_num(&mut img, "500OND_DarkSide_Iziz", 1);
        set_num(&mut img, "262TEL_Atris_End", 1);
        set_num(&mut img, "PR_UNDIVIDED_PTS", 3);
        set_num(&mut img, "351NAR_Ebon_Released", 1); // Unlocks G0-T0 via Nar Shaddaa retail global!
        let _ = sync_from_galactic_globals(&mut img, false);
        set_reputation(&mut img, FactionId::GotoShadowNetwork, 40);

        let snap_vaklu = snapshot_from_globals(&img, None, false);
        assert!(snap_vaklu.goto_recruited);
        assert_eq!(snap_vaklu.atris_outcome, AtrisOutcome::UndividedJudgment);
        let res_vaklu = evaluate_resonances(&snap_vaklu);
        let conv_vaklu = evaluate_ravager_convergence(&snap_vaklu, &res_vaklu);
        assert_eq!(conv_vaklu.atris_polar_morale_shift, 12);
        assert!(
            conv_vaklu
                .allied_reinforcements
                .iter()
                .any(|a| a.faction == FactionId::OnderonSeparatists),
            "Ascendant G0-T0 must redirect Vaklu privateers onto Sith flanks"
        );
        assert!(conv_vaklu.briefing_summary.is_ascii());
        for def in ResonanceCatalog::all() {
            assert!(def.title.is_ascii());
            assert!(def.perceive_hint.is_ascii());
            assert!(def.unlocked_content.is_ascii());
        }
        for asset in conv_vaklu
            .allied_reinforcements
            .iter()
            .chain(conv_vaklu.hostile_complications.iter())
        {
            assert!(asset.label.is_ascii());
            assert!(asset.detail.is_ascii());
        }
    }

    #[test]
    fn retail_telos_sentinel_fixes_czerka_attack_batono14_smuggling11_sting8_and_luxa_to_slusk() {
        // Bug 1: `203TEL_Czerka_Attack == 1` is Ithorian defense in progress, NOT Czerka victory!
        let mut img_ca = Image::default();
        set_num(&mut img_ca, "203TEL_Czerka_Attack", 1);
        let r_ca1 = sync_from_telos_globals(&mut img_ca, false);
        assert!(
            r_ca1.applied_events.is_empty(),
            "203TEL_Czerka_Attack == 1 must NOT award Czerka or premature Ithorian victory"
        );
        assert_eq!(get_reputation(&img_ca, FactionId::Czerka), 0);
        assert_eq!(get_reputation(&img_ca, FactionId::Ithorians), 0);

        // Completing defense (`203TEL_Czerka_Attack == 2`) awards Ithorian Victory (+15 Ithorians, -10 Czerka).
        set_num(&mut img_ca, "203TEL_Czerka_Attack", 2);
        let r_ca2 = sync_from_telos_globals(&mut img_ca, false);
        assert!(r_ca2.applied_events.contains(&LedgerEvent::TelosCitadelAidedIthorians));
        assert_eq!(get_reputation(&img_ca, FactionId::Ithorians), 15);
        assert_eq!(get_reputation(&img_ca, FactionId::Czerka), -10);

        // Czerka Victory via `200TEL_CzerkaM_Exch >= 23` (+15 Czerka, -15 Ithorians).
        let mut img_czm = Image::default();
        set_num(&mut img_czm, "200TEL_CzerkaM_Exch", 23);
        let r_czm = sync_from_telos_globals(&mut img_czm, false);
        assert!(r_czm.applied_events.contains(&LedgerEvent::TelosCitadelAidedCzerka));
        assert_eq!(get_reputation(&img_czm, FactionId::Czerka), 15);
        assert_eq!(get_reputation(&img_czm, FactionId::Ithorians), -15);

        // Ithorian Victory via `200TEL_Control == 1` (+15 Ithorians, -10 Czerka).
        let mut img_ctrl = Image::default();
        set_num(&mut img_ctrl, "200TEL_Control", 1);
        let r_ctrl = sync_from_telos_globals(&mut img_ctrl, false);
        assert!(r_ctrl.applied_events.contains(&LedgerEvent::TelosCitadelAidedIthorians));
        assert_eq!(get_reputation(&img_ctrl, FactionId::Ithorians), 15);
        assert_eq!(get_reputation(&img_ctrl, FactionId::Czerka), -10);

        // Bug 2: `202TEL_Batono == 14` is Czerka/Lorso betrayal (+8 Czerka, -8 TSF), NOT TSF!
        let mut img_b14 = Image::default();
        set_num(&mut img_b14, "202TEL_Batono", 14);
        let r_b14 = sync_from_telos_globals(&mut img_b14, false);
        assert!(r_b14.applied_events.contains(&LedgerEvent::TelosBatonoGivenToLorso));
        assert_eq!(get_reputation(&img_b14, FactionId::Czerka), 8);
        assert_eq!(get_reputation(&img_b14, FactionId::Tsf), -8);

        // `202TEL_Batono_Grenn = true` triggers TSF return (+10 TSF).
        let mut img_bg = Image::default();
        set_retail_bool(&mut img_bg, "202TEL_Batono_Grenn", true);
        let r_bg = sync_from_telos_globals(&mut img_bg, false);
        assert!(r_bg.applied_events.contains(&LedgerEvent::TelosBatonoReturnedToTsf));
        assert_eq!(get_reputation(&img_bg, FactionId::Tsf), 10);

        // Bug 3: `200TEL_Smuggling == 11` (helping Samhan survive the dock raid) -> +14 Exchange, -10 TSF!
        let mut img_sm11 = Image::default();
        set_num(&mut img_sm11, "200TEL_Smuggling", 11);
        let r_sm11 = sync_from_telos_globals(&mut img_sm11, false);
        assert!(r_sm11.applied_events.contains(&LedgerEvent::TelosSamhanHelped));
        assert_eq!(get_reputation(&img_sm11, FactionId::Exchange), 14);
        assert_eq!(get_reputation(&img_sm11, FactionId::Tsf), -10);

        // Bug 4a: `200TEL_Sting == 8` is Grenn's fake-item handoff -> MUST NOT trigger bust OR help!
        let mut img_st8 = Image::default();
        set_num(&mut img_st8, "200TEL_Sting", 8);
        set_num(&mut img_st8, "200TEL_Smuggling", 11);
        let r_st8 = sync_from_telos_globals(&mut img_st8, false);
        assert!(
            r_st8.applied_events.is_empty(),
            "200TEL_Sting == 8 must NOT prematurely bust or help Samhan"
        );
        assert_eq!(get_reputation(&img_st8, FactionId::Tsf), 0);
        assert_eq!(get_reputation(&img_st8, FactionId::Exchange), 0);

        // Advancing `200TEL_Sting` to `9` (sting sprung!) triggers `LEDGER_A_SAMHAN_BUSTED` (+12 TSF, -15 Exchange).
        set_num(&mut img_st8, "200TEL_Sting", 9);
        let r_st9 = sync_from_telos_globals(&mut img_st8, false);
        assert!(r_st9.applied_events.contains(&LedgerEvent::TelosSamhanBusted));
        assert_eq!(get_reputation(&img_st8, FactionId::Tsf), 12);
        assert_eq!(get_reputation(&img_st8, FactionId::Exchange), -15);

        // Bug 4b: Sequential Luxa -> Slusk elimination reconciles +15 -> -25 Exchange (-40 delta) + +6 TSF!
        let mut img_seq = Image::default();
        set_num(&mut img_seq, "203TEL_ExchangeChoice", 2); // backed Slusk
        set_retail_bool(&mut img_seq, "207TEL_Destroy_Luxa", true);
        let _ = sync_from_telos_globals(&mut img_seq, false);
        assert_eq!(get_reputation(&img_seq, FactionId::Exchange), 15);
        assert_eq!(get_reputation(&img_seq, FactionId::Tsf), 0);

        // Now eliminate Slusk too -> exact -25 Exchange, +6 TSF (never left stuck at +15!).
        set_retail_bool(&mut img_seq, "203TEL_Slusk_Dead", true);
        let r_both = sync_from_telos_globals(&mut img_seq, false);
        assert!(r_both
            .applied_events
            .contains(&LedgerEvent::TelosExchangeKilledBothLuxaAndSlusk));
        assert_eq!(get_reputation(&img_seq, FactionId::Exchange), -25);
        assert_eq!(get_reputation(&img_seq, FactionId::Tsf), 6);
        assert_eq!(
            r_both
                .toasts
                .iter()
                .find(|t| t.faction == FactionId::Exchange)
                .unwrap()
                .delta,
            -40
        );

        // Emergency freeze check: exact 22 managed global keys (zero new KIND_NUMBER globals added).
        assert_eq!(ALL_MANAGED_GLOBAL_KEYS.len(), 22);
    }
}
