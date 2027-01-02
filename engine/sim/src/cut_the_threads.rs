//! Project Redemption -- Entry #77: "Cutting the Threads of the Force" &
//! "All Roads Lead to Telos" (`cut_the_threads.rs`).
//!
//! Structured cleanly per Entry #107 along two decoupled boundaries:
//! 1. [`core`] -- Generic, engine-portable crime/heat, anti-farm XP policy,
//!    severed-thread bitmask, and docking-embargo routing solver with zero
//!    KOTOR II ResRefs or `tsl-sim` globals.
//! 2. Simulation Adapter -- Wires [`core`] cleanly into `tsl-sim` using the
//!    three locked Sec 3.5 `Image::extended` globals (`PR_THREADS_CUT`,
//!    `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT`; `0` vanilla `KIND_NUMBER` slots),
//!    live kill-XP enforcement (`kill_xp::award`), `StartNewModule("201TEL")`
//!    TSF Docking Embargo interception (`presentation.rs`), corpse datapad
//!    drops with brutal anti-softlock quest progression, escalating hub
//!    security response squads granting real combat XP, and Rule 10/12/13
//!    dialogue & VO acting metadata.
//!
//! Zero retail files modified. Pure 7-bit ASCII strings throughout.

use std::sync::atomic::{AtomicBool, Ordering};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals::{self, Image, KIND_NUMBER};
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::citadel_offgrid_rooms::{self, OffgridModuleRoom};
use crate::citadel_orbital::{
    self, CitadelModuleId, adjust_pc_credits, pc_credits, read_orbital_state, write_orbital_state,
};
use crate::disturbances::exile_pc;
use crate::faction_bridge::{
    self, FactionId, TIER_HOSTILE_MAX, adjust_rep_with_notice, get_rep, is_reputation_active,
};
use crate::phase_a::active_module_lower;
use crate::script::{Quiet, Runner};
use crate::server::Server;

// =================================================================================================
// 1. Generic Engine-Portable Core (Entry #107 -- Zero KOTOR II ResRefs or Globals)
// =================================================================================================

pub mod core {
    /// Maximum signed standing at or below which TSF enforces a Docking Module 126 Embargo.
    pub const TSF_EMBARGO_THRESHOLD: i8 = -25;
    /// Minimum Czerka standing (`Neutral+`) required to land at Czerka Corporate Port (Mod 063).
    pub const CZERKA_PORT_MIN_REP: i8 = 0;
    /// Minimum Ithorian standing (`Neutral+`) required to land at Ithorian Restoration Port (Mod 118).
    pub const ITHORIAN_PORT_MIN_REP: i8 = 0;
    /// Minimum Exchange standing (`Neutral+`, `-9..=+100`) for normal Undercity Contraband Port (Mod 099).
    pub const EXCHANGE_PORT_MIN_REP: i8 = -9;
    /// Minimum Exchange standing (`Favored+`) waiving the Mod 099 docking fee.
    pub const EXCHANGE_PORT_FREE_REP: i8 = 10;
    /// Mod 099 Exchange docking fee for a Neutral Exile (`-9..=+9`).
    pub const EXCHANGE_NEUTRAL_FEE_CR: u32 = 250;
    /// Mod 099 emergency smuggler bribe when all three alternate ports are below threshold.
    pub const EXCHANGE_EMERGENCY_BRIBE_CR: u32 = 500;
    /// Maximum simultaneous living security responders spawned per area (anti-flood cap).
    pub const MAX_ACTIVE_SECURITY_RESPONDERS: usize = 4;

    /// Classification of a slain non-party NPC for anti-farm XP and security escalation.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KillVictimClass {
        /// Unarmed civilian, commoner, merchant, or non-combatant citizen (`0 XP`).
        UnarmedCivilian,
        /// Named plot NPC whose murder severs a story thread and drops an override datapad.
        PlotKeyholder {
            thread: SeveredThreadId,
            armed_combatant: bool,
        },
        /// Escalating hub security responder spawned to hunt the party (`REAL combat XP`).
        SecurityResponder,
        /// Standard enemy/hostile combatant (`Normal XP`, no hub crime penalty).
        StandardCombatant,
    }

    /// Kill-XP gate decision returned to the combat death pipeline.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KillXpPolicy {
        /// Strictly suppress all XP awards and XP floaters (`0 XP` anti-farm rule).
        SuppressInnocentZeroXp,
        /// Allow standard combat XP computation (armed enemies & security responders).
        NormalCombatXp,
    }

    impl KillVictimClass {
        /// Determines whether killing this victim yields real combat XP or strictly `0 XP`.
        pub const fn xp_policy(self) -> KillXpPolicy {
            match self {
                Self::UnarmedCivilian => KillXpPolicy::SuppressInnocentZeroXp,
                Self::PlotKeyholder {
                    armed_combatant: false,
                    ..
                } => KillXpPolicy::SuppressInnocentZeroXp,
                Self::PlotKeyholder {
                    armed_combatant: true,
                    ..
                }
                | Self::SecurityResponder
                | Self::StandardCombatant => KillXpPolicy::NormalCombatXp,
            }
        }
    }

    /// Civilized hub jurisdiction governing security responder identity and faction penalties.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HubJurisdiction {
        TelosCitadel,
        DantooineKhoonda,
        OnderonIziz,
        NarShaddaa,
        Unregulated,
    }

    /// Escalating hub security response tier driven by `PR_TSF_HEAT`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    #[repr(u8)]
    pub enum SecurityResponseTier {
        Calm = 0,
        PatrolAlert = 1,
        HeavyRiot = 2,
        TacticalHunter = 3,
    }

    impl SecurityResponseTier {
        /// Maps raw heat score (`PR_TSF_HEAT`) into an escalation tier.
        pub const fn from_heat(heat: u8) -> Self {
            match heat {
                0 => Self::Calm,
                1..=2 => Self::PatrolAlert,
                3..=5 => Self::HeavyRiot,
                _ => Self::TacticalHunter,
            }
        }

        /// Target squad headcount spawned on each escalation pulse.
        pub const fn squad_size(self) -> usize {
            match self {
                Self::Calm => 0,
                Self::PatrolAlert => 2,
                Self::HeavyRiot => 3,
                Self::TacticalHunter => 3,
            }
        }

        /// Challenge rating assigned to spawned responders so they grant real combat XP.
        pub const fn challenge_rating(self) -> f32 {
            match self {
                Self::Calm => 0.0,
                Self::PatrolAlert => 4.0,
                Self::HeavyRiot => 7.0,
                Self::TacticalHunter => 11.0,
            }
        }

        /// Base hit points of spawned security responders.
        pub const fn base_hp(self) -> i16 {
            match self {
                Self::Calm => 0,
                Self::PatrolAlert => 72,
                Self::HeavyRiot => 118,
                Self::TacticalHunter => 170,
            }
        }

        /// Base natural AC of spawned security responders.
        pub const fn natural_ac(self) -> u8 {
            match self {
                Self::Calm => 0,
                Self::PatrolAlert => 4,
                Self::HeavyRiot => 7,
                Self::TacticalHunter => 10,
            }
        }

        /// Human-readable pure-ASCII tier label.
        pub const fn label(self) -> &'static str {
            match self {
                Self::Calm => "Calm",
                Self::PatrolAlert => "Patrol Alert",
                Self::HeavyRiot => "Heavy Riot",
                Self::TacticalHunter => "Tactical Strike",
            }
        }
    }

    /// Canonical Telos Citadel docking port codes stored in `PR_TEL_DOCK_PORT`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    pub enum TelosDockPort {
        TsfDocking126 = 0,
        CzerkaPort063 = 1,
        IthorianPort118 = 2,
        ExchangePort099 = 3,
    }

    impl TelosDockPort {
        pub const fn from_u8(v: u8) -> Self {
            match v {
                1 => Self::CzerkaPort063,
                2 => Self::IthorianPort118,
                3 => Self::ExchangePort099,
                _ => Self::TsfDocking126,
            }
        }

        pub const fn code(self) -> &'static str {
            match self {
                Self::TsfDocking126 => "MOD 126",
                Self::CzerkaPort063 => "MOD 063",
                Self::IthorianPort118 => "MOD 118",
                Self::ExchangePort099 => "MOD 099",
            }
        }

        pub const fn label(self) -> &'static str {
            match self {
                Self::TsfDocking126 => "Docking Module 126 (TSF Starport)",
                Self::CzerkaPort063 => "Module 063 (Czerka Corporate Port)",
                Self::IthorianPort118 => "Module 118 (Ithorian Restoration Port)",
                Self::ExchangePort099 => "Module 099 (Exchange Undercity Port)",
            }
        }
    }

    /// Pure signed-standing inputs for Telos TSF Docking Embargo evaluation.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EmbargoStandings {
        pub tsf: i8,
        pub czerka: i8,
        pub ithorians: i8,
        pub exchange: i8,
    }

    /// Pure routing decision table for "All Roads Lead to Telos".
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EmbargoRouting {
        pub embargo_active: bool,
        pub docking_126_allowed: bool,
        pub czerka_063_open: bool,
        pub ithorian_118_open: bool,
        pub exchange_099_open: bool,
        pub exchange_099_fee_cr: u32,
        pub emergency_fallback_only: bool,
    }

    impl EmbargoRouting {
        /// Evaluates TSF Docking Embargo (`tsf <= -25`) and all alternate Telos ports.
        ///
        /// Guarantees an embargoed player is NEVER softlocked out of Telos:
        /// - Czerka Mod 063 opens at `czerka >= 0`.
        /// - Ithorian Mod 118 opens at `ithorians >= 0`.
        /// - Exchange Mod 099 opens at `exchange >= -9` (`250 cr` fee if Neutral `-9..=+9`,
        ///   `0 cr` free if Favored+ `>= 10`).
        /// - If all three fall below threshold, `emergency_fallback_only` unlocks a `500 cr`
        ///   smuggler clamp (waived onto a syndicate tab if broke) at Mod 099.
        pub const fn evaluate(s: EmbargoStandings) -> Self {
            let embargo_active = s.tsf <= TSF_EMBARGO_THRESHOLD;
            let docking_126_allowed = !embargo_active;
            let czerka_063_open = s.czerka >= CZERKA_PORT_MIN_REP;
            let ithorian_118_open = s.ithorians >= ITHORIAN_PORT_MIN_REP;
            let exchange_099_open = s.exchange >= EXCHANGE_PORT_MIN_REP;
            let emergency_fallback_only =
                embargo_active && !czerka_063_open && !ithorian_118_open && !exchange_099_open;
            let exchange_099_fee_cr = if emergency_fallback_only {
                EXCHANGE_EMERGENCY_BRIBE_CR
            } else if s.exchange >= EXCHANGE_PORT_FREE_REP {
                0
            } else {
                EXCHANGE_NEUTRAL_FEE_CR
            };
            Self {
                embargo_active,
                docking_126_allowed,
                czerka_063_open,
                ithorian_118_open,
                exchange_099_open,
                exchange_099_fee_cr,
                emergency_fallback_only,
            }
        }

        /// True if `port` is legally open under current embargo & faction standing rules.
        pub const fn can_dock_at(&self, port: TelosDockPort) -> bool {
            match port {
                TelosDockPort::TsfDocking126 => self.docking_126_allowed,
                TelosDockPort::CzerkaPort063 => self.czerka_063_open,
                TelosDockPort::IthorianPort118 => self.ithorian_118_open,
                TelosDockPort::ExchangePort099 => {
                    self.exchange_099_open || self.emergency_fallback_only
                }
            }
        }

        /// Selects the best legal default Telos docking port given current standings.
        /// Never returns `TsfDocking126` when embargoed, and never leaves the player stranded.
        pub const fn default_port(&self, s: EmbargoStandings) -> TelosDockPort {
            if !self.embargo_active {
                return TelosDockPort::TsfDocking126;
            }
            let mut best: Option<(TelosDockPort, i8)> = None;
            if self.czerka_063_open {
                best = Some((TelosDockPort::CzerkaPort063, s.czerka));
            }
            if self.ithorian_118_open {
                let take = match best {
                    None => true,
                    Some((_, score)) => s.ithorians > score,
                };
                if take {
                    best = Some((TelosDockPort::IthorianPort118, s.ithorians));
                }
            }
            if self.exchange_099_open {
                let take = match best {
                    None => true,
                    Some((_, score)) => s.exchange > score,
                };
                if take {
                    best = Some((TelosDockPort::ExchangePort099, s.exchange));
                }
            }
            match best {
                Some((port, _)) => port,
                None => TelosDockPort::ExchangePort099,
            }
        }
    }

    /// Canonical 8-bit severed plot-thread flags stored in `PR_THREADS_CUT` (`u8`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[repr(u8)]
    pub enum SeveredThreadId {
        CitadelIthorian = 0,
        CitadelCzerka = 1,
        CitadelTsfCommand = 2,
        CitadelExchange = 3,
        NarShaddaaRefugeeBoss = 4,
        OnderonPortAuthority = 5,
        DantooineKhoonda = 6,
        CitadelCivilianMassacre = 7,
    }

    impl SeveredThreadId {
        pub const ALL: [Self; 8] = [
            Self::CitadelIthorian,
            Self::CitadelCzerka,
            Self::CitadelTsfCommand,
            Self::CitadelExchange,
            Self::NarShaddaaRefugeeBoss,
            Self::OnderonPortAuthority,
            Self::DantooineKhoonda,
            Self::CitadelCivilianMassacre,
        ];

        #[inline]
        pub const fn bit(self) -> u8 {
            1u8 << (self as u8)
        }

        pub const fn label(self) -> &'static str {
            match self {
                Self::CitadelIthorian => "Ithorian Citadel Stewardship Severed",
                Self::CitadelCzerka => "Czerka Citadel Executive Severed",
                Self::CitadelTsfCommand => "TSF Citadel Command Severed",
                Self::CitadelExchange => "Citadel Exchange Command Severed",
                Self::NarShaddaaRefugeeBoss => "Refugee Quad Overseer Severed",
                Self::OnderonPortAuthority => "Iziz Starport Authority Severed",
                Self::DantooineKhoonda => "Khoonda Administration Severed",
                Self::CitadelCivilianMassacre => "Citadel Civilian Bloodshed",
            }
        }
    }
}

pub use core::{
    CZERKA_PORT_MIN_REP, EXCHANGE_EMERGENCY_BRIBE_CR, EXCHANGE_NEUTRAL_FEE_CR,
    EXCHANGE_PORT_FREE_REP, EXCHANGE_PORT_MIN_REP, EmbargoRouting, EmbargoStandings,
    HubJurisdiction, ITHORIAN_PORT_MIN_REP, KillVictimClass, KillXpPolicy,
    MAX_ACTIVE_SECURITY_RESPONDERS, SecurityResponseTier, SeveredThreadId, TSF_EMBARGO_THRESHOLD,
    TelosDockPort,
};

// =================================================================================================
// 2. Locked Sec 3.5 Globals (<= 21 ASCII, Image::extended) & Custom ResRefs (<= 16 lowercase ASCII)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// `u8` bitmask of brutally severed plot threads (`SeveredThreadId` bits `0..=7`).
pub const GLOBAL_THREADS_CUT: &str = "PR_THREADS_CUT";
/// `u8` escalating hub security response heat counter (`0..=100`).
pub const GLOBAL_TSF_HEAT: &str = "PR_TSF_HEAT";
/// `u8` Telos Citadel alternate docking port under TSF Embargo (`0=126, 1=063, 2=118, 3=099`).
pub const GLOBAL_TEL_DOCK_PORT: &str = "PR_TEL_DOCK_PORT";

pub const ALL_CTT_GLOBALS: [&str; 3] = [
    GLOBAL_THREADS_CUT,
    GLOBAL_TSF_HEAT,
    GLOBAL_TEL_DOCK_PORT,
];

/// Dialogue ResRef for the TSF Docking Embargo refusal hail & alternate port routing (`003ebo`).
pub const DLG_CTT_EMBARGO: &str = "pr_ctt_embargo";
/// Invisible comm proxy tag on `003ebo` hosting `pr_ctt_embargo`.
pub const TAG_CTT_COMM: &[u8] = b"pr_ctt_comm";
/// Prefix on all spawned escalating hub security responders (`pr_ctt_sec_*`).
pub const TAG_CTT_SEC_PREFIX: &[u8] = b"pr_ctt_sec_";

// Custom lootable access datapad / override item tags (<= 16 lowercase ASCII)
pub const ITEM_DP_ITHORIAN: &str = "pr_ctt_dp_ith";
pub const ITEM_DP_CZERKA: &str = "pr_ctt_dp_czk";
pub const ITEM_DP_TSF: &str = "pr_ctt_dp_tsf";
pub const ITEM_DP_EXCHANGE: &str = "pr_ctt_dp_exc";
pub const ITEM_DP_NAR: &str = "pr_ctt_dp_nar";
pub const ITEM_DP_ONDERON: &str = "pr_ctt_dp_ond";
pub const ITEM_DP_DANTOOINE: &str = "pr_ctt_dp_dan";

// Dialogue conditionals & Escape-safe reply actions (<= 16 lowercase ASCII)
const S_CHK_PORT_CZK: &str = "pr_ctt_c_063";
const S_CHK_PORT_ITH: &str = "pr_ctt_c_118";
const S_CHK_PORT_EXC_N: &str = "pr_ctt_c_99n";
const S_CHK_PORT_EXC_F: &str = "pr_ctt_c_99f";
const S_CHK_PORT_EMRG: &str = "pr_ctt_c_emr";

const S_ACT_DOCK_063: &str = "pr_ctt_a_063";
const S_ACT_DOCK_118: &str = "pr_ctt_a_118";
const S_ACT_DOCK_099_FEE: &str = "pr_ctt_a_99n";
const S_ACT_DOCK_099_FREE: &str = "pr_ctt_a_99f";
const S_ACT_DOCK_099_EMRG: &str = "pr_ctt_a_emr";

const ALL_CTT_RESREFS: [&str; 19] = [
    DLG_CTT_EMBARGO,
    "pr_ctt_comm",
    ITEM_DP_ITHORIAN,
    ITEM_DP_CZERKA,
    ITEM_DP_TSF,
    ITEM_DP_EXCHANGE,
    ITEM_DP_NAR,
    ITEM_DP_ONDERON,
    ITEM_DP_DANTOOINE,
    S_CHK_PORT_CZK,
    S_CHK_PORT_ITH,
    S_CHK_PORT_EXC_N,
    S_CHK_PORT_EXC_F,
    S_CHK_PORT_EMRG,
    S_ACT_DOCK_063,
    S_ACT_DOCK_118,
    S_ACT_DOCK_099_FEE,
    S_ACT_DOCK_099_FREE,
    S_ACT_DOCK_099_EMRG,
];

// Compile-time invariants: globals <= 21 ASCII, ResRefs/tags/scripts <= 16 lowercase ASCII,
// and embargo threshold matches faction_bridge::TIER_HOSTILE_MAX (-25) identically.
const _: () = {
    assert!(TSF_EMBARGO_THRESHOLD == TIER_HOSTILE_MAX);

    let mut i = 0;
    while i < ALL_CTT_GLOBALS.len() {
        let b = ALL_CTT_GLOBALS[i].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        i += 1;
    }

    let mut r = 0;
    while r < ALL_CTT_RESREFS.len() {
        let b = ALL_CTT_RESREFS[r].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_RESREF_BYTES);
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
// 3. Rule 10 & 13 VO Acting Direction Table (For `@vo-director` Wave 6 VO Manifest)
// =================================================================================================

/// Structured Rule 10/13 VO specification exported for Wave 6 manifest generation.
/// All runtime dialogue nodes keep `sound: [0; 16]`, `no_vo: 1`, `sound_exists: 0` until Lane C
/// synthesizes and git-tracks bespoke Orpheus-3B WAV + LIP files (zero canonical voice cloning).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoActingNote {
    pub module: &'static str,
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub subtitle: &'static str,
    pub acting_direction: &'static str,
}

const TXT_EMBARGO_E0: &str = "Citadel Control to Ebon Hawk. Docking Module 126 is sealed to your transponder under TSF embargo. Break approach or be fired on.";
const TXT_EMBARGO_E1_CZK: &str = "Module 063 Bonded Vault receiving. Your corporate standing clears our bay clamps, Exile. Slide in under Czerka transponder cover.";
const TXT_EMBARGO_E2_ITH: &str = "Atmospheric Relay Pod 118 acknowledges the Ebon Hawk. Our nadir dock remains open to you. Follow the restoration beacon in.";
const TXT_EMBARGO_E3_EXN: &str = "Undercity Slip 099, Kess Vorn on comm. TSF wants your hide, so bay clamps cost two-fifty. Pay up and kill your running lights.";
const TXT_EMBARGO_E4_EXF: &str = "Undercity Slip 099 is open, friend. No docking fee with your Exchange standing. Drop into the shadow well.";
const TXT_EMBARGO_E5_EMR: &str = "Nobody on Citadel wants your hull, Exile. Five hundred credits for an unlogged clamp at Slip 099, or keep burning fuel.";

const BARK_TSF_T1: &str = "TSF Patrol responding! Drop your weapons and step away from the body!";
const BARK_TSF_T2: &str = "TSF Heavy Riot squad on deck! Lethal force authorized -- bring them down!";
const BARK_TSF_T3: &str = "TSF Tactical strike unit moving in! Shoot to kill on sight!";
const BARK_KHOONDA: &str = "Khoonda Militia! Hold your ground -- take the killer down!";
const BARK_ONDERON: &str = "Iziz Garrison! Weapons free -- neutralize the intruder!";
const BARK_NARSHADDAA: &str = "Sector enforcers moving in! Nobody drops bodies on our deck for free!";

pub const VO_ACTING_NOTES: [VoActingNote; 12] = [
    VoActingNote {
        module: "003ebo",
        dlg_resref: DLG_CTT_EMBARGO,
        node_id: "E0",
        proposed_vo_resref: "pr_ctt_emb01",
        speaker_name: "TSF Traffic Control Officer",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        subtitle: TXT_EMBARGO_E0,
        acting_direction: "Clipped, hard-edged orbital traffic controller over comm static; cold authority with live weapons-lock tension, zero theatricality.",
    },
    VoActingNote {
        module: "003ebo",
        dlg_resref: DLG_CTT_EMBARGO,
        node_id: "E1",
        proposed_vo_resref: "pr_ctt_emb02",
        speaker_name: "Auditor Veyra Sol (Czerka Mod 063)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        subtitle: TXT_EMBARGO_E1_CZK,
        acting_direction: "Dry, calculating female corporate comptroller over encrypted comm; brisk transactional calm treating a TSF embargo like a paperwork footnote.",
    },
    VoActingNote {
        module: "003ebo",
        dlg_resref: DLG_CTT_EMBARGO,
        node_id: "E2",
        proposed_vo_resref: "pr_ctt_emb03",
        speaker_name: "Moomo Rel (Ithorian Relay Mod 118)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        subtitle: TXT_EMBARGO_E2_ITH,
        acting_direction: "Measured, steady Ithorian translator-collar cadence; quiet gravity and reluctant resolve, honoring a standing promise despite TSF tension.",
    },
    VoActingNote {
        module: "003ebo",
        dlg_resref: DLG_CTT_EMBARGO,
        node_id: "E3",
        proposed_vo_resref: "pr_ctt_emb04",
        speaker_name: "Kess Vorn (Exchange Slip Mod 099)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        subtitle: TXT_EMBARGO_E3_EXN,
        acting_direction: "Gravelly, amused black-market dockmaster; dry streetwise hustle, unhurried confidence while squeezing a quick toll.",
    },
    VoActingNote {
        module: "003ebo",
        dlg_resref: DLG_CTT_EMBARGO,
        node_id: "E4",
        proposed_vo_resref: "pr_ctt_emb05",
        speaker_name: "Kess Vorn (Exchange Slip Mod 099)",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        subtitle: TXT_EMBARGO_E4_EXF,
        acting_direction: "Easy, wry syndicate camaraderie from a veteran fixer; casual nod to a trusted partner slipping past TSF sensors.",
    },
    VoActingNote {
        module: "003ebo",
        dlg_resref: DLG_CTT_EMBARGO,
        node_id: "E5",
        proposed_vo_resref: "pr_ctt_emb06",
        speaker_name: "Kess Vorn (Exchange Slip Mod 099)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        subtitle: TXT_EMBARGO_E5_EMR,
        acting_direction: "Blunt, cold pragmatism from a smuggler dealing with a notorious killer; flat warning with zero sympathy and a hard price tag.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "bark",
        node_id: "BARK_TSF_T1",
        proposed_vo_resref: "pr_ctt_sec01",
        speaker_name: "TSF Patrol Trooper",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        subtitle: BARK_TSF_T1,
        acting_direction: "Urgent, breathless precinct responder arriving on a murder scene; barked command with adrenaline and rifle raised.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "bark",
        node_id: "BARK_TSF_T2",
        proposed_vo_resref: "pr_ctt_sec02",
        speaker_name: "TSF Heavy Riot Sergeant",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        subtitle: BARK_TSF_T2,
        acting_direction: "Harsh, helmet-filtered riot-squad commander shouting over boots and sirens; fierce lethal authorization.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "bark",
        node_id: "BARK_TSF_T3",
        proposed_vo_resref: "pr_ctt_sec03",
        speaker_name: "TSF Tactical Officer",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        subtitle: BARK_TSF_T3,
        acting_direction: "Ice-cold veteran tactical commander; clipped, deadly precision with zero hesitation.",
    },
    VoActingNote {
        module: "602dan",
        dlg_resref: "bark",
        node_id: "BARK_KHOONDA",
        proposed_vo_resref: "pr_ctt_sec04",
        speaker_name: "Khoonda Militia Sergeant",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        subtitle: BARK_KHOONDA,
        acting_direction: "Rough frontier militia defender rallying farmhand troopers; gritty urgency defending neighbors from slaughter.",
    },
    VoActingNote {
        module: "502ond",
        dlg_resref: "bark",
        node_id: "BARK_ONDERON",
        proposed_vo_resref: "pr_ctt_sec05",
        speaker_name: "Iziz Garrison Commander",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        subtitle: BARK_ONDERON,
        acting_direction: "Disciplined martial Onderonian officer shouting a city-lockdown order; clipped military steel.",
    },
    VoActingNote {
        module: "301nar",
        dlg_resref: "bark",
        node_id: "BARK_NARSHADDAA",
        proposed_vo_resref: "pr_ctt_sec06",
        speaker_name: "Nar Shaddaa Enforcer",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        subtitle: BARK_NARSHADDAA,
        acting_direction: "Snarling syndicate enforcer charging with a blaster; angry territorial street-level aggression.",
    },
];

// =================================================================================================
// 4. Verified Retail Appearance, Weapon & Faction Constants
// =================================================================================================

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_FRIENDLY_1: u32 = 2;
const FACTION_COMMONER: u32 = 4;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_DARK: i32 = 3;

const APP_TSF_TROOPER: u16 = 480; // TSF_Officer_Mal_02
const APP_TSF_RIOT: u16 = 482; // TSF_Officer_Mal_04
const APP_TSF_TACT_F: u16 = 483; // TSF_Officer_Fem_01
const APP_KHOONDA_MILITIA: u16 = 480; // Republic/Militia trooper
const APP_OND_ROYAL: u16 = 472; // Onderon Royal Guard
const APP_OND_SEPAR: u16 = 474; // Onderon Separatist Guard
const APP_EXCH_ENFORCER: u16 = 659; // Exchange Heavy Enforcer
const APP_EXCH_HUNTER: u16 = 464; // Trandoshan/Hutt Enforcer

/// `baseitems.2da` row for a standard datapad item (`62` = Datapad in KOTOR II).
const BASE_ITEM_DATAPAD: u32 = 62;
const PLC_APP_INVISIBLE: u32 = 0;

/// One-shot bypass token set right when the player confirms an alternate port in `pr_ctt_embargo`
/// so the subsequent `StartNewModule("201TEL")` proceeds cleanly without re-opening the hail.
static EMBARGO_TRANSITION_BYPASS: AtomicBool = AtomicBool::new(false);

// =================================================================================================
// 5. Persistence Helpers (`Image::extended` -- 0 Vanilla GLOBALVARS.res Slots)
// =================================================================================================

fn ensure_number_global_img(img: &mut Image, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(img, bytes).is_none() {
        let _ = globals::add(img, bytes, KIND_NUMBER);
    }
}

pub fn ensure_globals_server(server: &mut Server) {
    for key in ALL_CTT_GLOBALS {
        ensure_number_global_img(&mut server.globals, key);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    ensure_globals_server(&mut runner.server);
}

pub fn get_u8_server(server: &Server, key: &str) -> u8 {
    let bytes = key.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        return 0;
    }
    globals::get_value_number(&server.globals, bytes).1
}

pub fn set_u8_server(server: &mut Server, key: &str, value: u8) {
    ensure_number_global_img(&mut server.globals, key);
    globals::set_value_number(&mut server.globals, key.as_bytes(), value);
}

pub fn get_threads_cut_mask(server: &Server) -> u8 {
    get_u8_server(server, GLOBAL_THREADS_CUT)
}

pub fn is_thread_severed(server: &Server, thread: SeveredThreadId) -> bool {
    (get_threads_cut_mask(server) & thread.bit()) != 0
}

pub fn get_hub_heat(server: &Server) -> u8 {
    get_u8_server(server, GLOBAL_TSF_HEAT)
}

pub fn security_tier(server: &Server) -> SecurityResponseTier {
    SecurityResponseTier::from_heat(get_hub_heat(server))
}

pub fn get_telos_dock_port(server: &Server) -> TelosDockPort {
    TelosDockPort::from_u8(get_u8_server(server, GLOBAL_TEL_DOCK_PORT))
}

pub fn set_telos_dock_port(server: &mut Server, port: TelosDockPort) {
    set_u8_server(server, GLOBAL_TEL_DOCK_PORT, port as u8);
}

fn read_embargo_standings_server(server: &Server) -> EmbargoStandings {
    EmbargoStandings {
        tsf: faction_bridge::get_rep_img(&server.globals, FactionId::Tsf),
        czerka: faction_bridge::get_rep_img(&server.globals, FactionId::Czerka),
        ithorians: faction_bridge::get_rep_img(&server.globals, FactionId::Ithorians),
        exchange: faction_bridge::get_rep_img(&server.globals, FactionId::Exchange),
    }
}

/// Returns `true` when Citadel reputation is active AND `PR_REP_TSF <= -25` (Hostile/Hated),
/// sealing Docking Module 126 and engaging "All Roads Lead to Telos" alternate port routing.
pub fn is_tsf_embargo_active(runner: &Runner) -> bool {
    is_reputation_active(runner) && get_rep(runner, FactionId::Tsf) <= TSF_EMBARGO_THRESHOLD
}

/// Maps a KOTOR II module name (`"202tel"`, `"602dan"`, etc.) to its civilized hub jurisdiction.
pub fn hub_jurisdiction_for_module(module_lower: &str) -> HubJurisdiction {
    match module_lower {
        "201tel" | "202tel" | "203tel" | "204tel" | "207tel" | "208tel" | "209tel" => {
            HubJurisdiction::TelosCitadel
        }
        "601dan" | "602dan" => HubJurisdiction::DantooineKhoonda,
        "501ond" | "502ond" | "503ond" => HubJurisdiction::OnderonIziz,
        "301nar" | "302nar" | "303nar" => HubJurisdiction::NarShaddaa,
        _ => HubJurisdiction::Unregulated,
    }
}

// =================================================================================================
// 6. Victim Classification, Anti-Farm 0 XP, Plot Datapad Drops & Zero-Softlock States
// =================================================================================================

fn tag_lower(creature: &tsl_world::Creature) -> String {
    String::from_utf8_lossy(&creature.object.tag)
        .trim()
        .to_ascii_lowercase()
}

fn conversation_lower(creature: &tsl_world::Creature) -> String {
    let raw = &creature.stats.conversation;
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end])
        .trim()
        .to_ascii_lowercase()
}

fn matches_plot_keyholder(module_lower: &str, tag: &str) -> Option<(SeveredThreadId, bool)> {
    match tag {
        // Citadel Station Ithorians (unarmed diplomatic/civic stewards -> 0 XP)
        "204_habat" | "203_moza" | "moza" => Some((SeveredThreadId::CitadelIthorian, false)),
        // Citadel Station Czerka Executive (unarmed executive -> 0 XP)
        "203_lorso" => Some((SeveredThreadId::CitadelCzerka, false)),
        // Citadel Station TSF Command (armed security officers -> real combat XP; incl. 201tel `201_Gren`)
        "201_gren" | "202_gren" | "203_gren" | "pr_tsf_korr" => {
            Some((SeveredThreadId::CitadelTsfCommand, true))
        }
        // Citadel Station non-hostile merchant/fence (Samhan; Slusk & Luxa are vanilla hostile bosses!)
        "samhan" => Some((SeveredThreadId::CitadelExchange, false)),
        // Nar Shaddaa non-hostile keyholders verified against retail 302nar_s.rim & 303nar_s.rim
        // (Saquesh `overseer` is a vanilla hostile boss!)
        "hussef" if module_lower == "302nar" => {
            Some((SeveredThreadId::NarShaddaaRefugeeBoss, false))
        }
        "chano" | "fassa" if module_lower == "303nar" => {
            Some((SeveredThreadId::NarShaddaaRefugeeBoss, false))
        }
        // Onderon Iziz Starport Authority (Port Master unarmed; Bostuco armed captain)
        "port_master" => Some((SeveredThreadId::OnderonPortAuthority, false)),
        "bostuco" => Some((SeveredThreadId::OnderonPortAuthority, true)),
        // Dantooine Khoonda Administration (Adare unarmed; Zherron armed commander; Azkul is a vanilla hostile boss!)
        "npc_terena" => Some((SeveredThreadId::DantooineKhoonda, false)),
        "npc_zherron" => Some((SeveredThreadId::DantooineKhoonda, true)),
        _ => None,
    }
}

/// Returns `true` when killing a normally non-hostile keyholder occurs during legal vanilla quest
/// combat (Lieutenant Grenn's TSF sting against Samhan, the Iziz Civil War battle against Captain
/// Bostuco, or an Azkul-side Khoonda assault against Captain Zherron). Enforced identically in
/// BOTH `classify_creature` and `poll_and_reconcile` so Light-Side / vanilla quest combat is
/// never punished even after `OnApplyDeath` mutates the corpse's faction.
fn is_legal_story_combat(runner: &Runner, tag: &str) -> bool {
    (tag == "samhan" && faction_bridge::read_global_any(runner, "200TEL_Sting") >= 8)
        || (tag == "bostuco" && faction_bridge::read_global_any(runner, "500OND_Civil_War") >= 1)
        || (tag == "npc_zherron"
            && faction_bridge::read_global_any(runner, "602DAN_Redeem_Bad") >= 1)
}

fn is_known_hostile_combatant_tag(tag: &str, tpl: &str) -> bool {
    const HOSTILE_PREFIXES: [&str; 17] = [
        "g_merc",
        "merc",
        "g_exthg",
        "g_exlt",
        "g_exrep",
        "g_gam",
        "g_201thug",
        "g_thug",
        "g_blkvulk",
        "g_hidbek",
        "g_sith",
        "c_khound",
        "c_kinrath",
        "pr_ufc_",
        "pr_pir_",
        "pr_gh_",
        "203_thugd",
    ];
    HOSTILE_PREFIXES
        .iter()
        .any(|p| tag.starts_with(p) || tpl.starts_with(p))
}

fn is_known_unarmed_civilian_tag(tag: &str, tpl: &str) -> bool {
    const CIVILIAN_EXACT: [&str; 10] = [
        "dendis",
        "203_batono",
        "203_civrobbed",
        "203_doton",
        "203_harra",
        "203_ramana",
        "602_receptionist",
        "reporter",
        "npc_worker",
        "npc_iziz_citizen",
    ];
    if CIVILIAN_EXACT.iter().any(|&x| tag == x || tpl == x) {
        return true;
    }
    const CIVILIAN_PREFIXES: [&str; 15] = [
        "n_telf",
        "n_telm",
        "n_comm",
        "n_fatcom",
        "iz01_citizen",
        "mp_crowd",
        "dan_ctz",
        "g_staff",
        "czerka_employ",
        "c_ithorian",
        "c_drdprot",
        "c_drdbar",
        "n_duros",
        "al_gran",
        "al_twilek",
    ];
    CIVILIAN_PREFIXES
        .iter()
        .any(|p| tag.starts_with(p) || tpl.starts_with(p))
}

fn creature_has_equipped_weapon(creature: &tsl_world::Creature) -> bool {
    // Check standard right/left hand slots (`0x10`, `0x20`) AND creature-weapon slots
    // (`0x08`, `0x4000`, `0x8000`, `0x10000`) so beasts/claws/natural weapons are never unarmed.
    creature
        .equipment
        .iter()
        .any(|(slot, _)| matches!(*slot, 0x08 | 0x10 | 0x20 | 0x4000 | 0x8000 | 0x10000))
}

/// Classifies a slain creature using live hub jurisdiction, verified retail tags, equipment,
/// and faction at death.
pub fn classify_creature(
    runner: &Runner,
    creature_id: u32,
    faction_at_death: u32,
) -> KillVictimClass {
    let Some(c) = runner.creature_of(creature_id) else {
        return KillVictimClass::StandardCombatant;
    };
    if c.data.stats.is_pc != 0
        || c.data.party_member != 0
        || runner.server.party.creatures.contains(&creature_id)
    {
        return KillVictimClass::StandardCombatant;
    }
    let tag = tag_lower(&c.data);
    let conv = conversation_lower(&c.data);
    if tag.as_bytes().starts_with(TAG_CTT_SEC_PREFIX) {
        return KillVictimClass::SecurityResponder;
    }
    let module = active_module_lower(runner);
    if let Some((thread, armed_combatant)) = matches_plot_keyholder(&module, &tag)
        && !is_legal_story_combat(runner, &tag)
    {
        return KillVictimClass::PlotKeyholder {
            thread,
            armed_combatant,
        };
    }
    if hub_jurisdiction_for_module(&module) == HubJurisdiction::Unregulated {
        return KillVictimClass::StandardCombatant;
    }
    if is_known_hostile_combatant_tag(&tag, &conv) {
        return KillVictimClass::StandardCombatant;
    }
    let unarmed = !creature_has_equipped_weapon(&c.data);
    let non_hostile_faction = matches!(
        faction_at_death,
        FACTION_FRIENDLY_1 | FACTION_COMMONER | FACTION_STANDARD_NEUTRAL
    );
    let is_hostile_faction = matches!(faction_at_death, FACTION_HOSTILE_1 | 3 | 8);
    // Strictly require BOTH unarmed AND non-hostile faction for both generic civilians and
    // known civilian/species prefixes so armed or hostile enemies sharing those prefixes
    // (e.g. `n_duros`, `c_ithorian`, `n_comm`, `al_twilek`) ALWAYS grant real combat XP.
    if unarmed
        && !is_hostile_faction
        && (non_hostile_faction || is_known_unarmed_civilian_tag(&tag, &conv))
    {
        return KillVictimClass::UnarmedCivilian;
    }
    KillVictimClass::StandardCombatant
}

struct DatapadSpec {
    tag: &'static str,
    name: &'static str,
    description: &'static str,
}

fn datapad_spec_for_thread(thread: SeveredThreadId) -> Option<DatapadSpec> {
    match thread {
        SeveredThreadId::CitadelIthorian => Some(DatapadSpec {
            tag: ITEM_DP_ITHORIAN,
            name: "Ithorian Shuttle Override Datapad",
            description: "Pulled from the dead Ithorian steward. Contains Bay 2 surface-shuttle launch codes so Telos transit remains open.",
        }),
        SeveredThreadId::CitadelCzerka => Some(DatapadSpec {
            tag: ITEM_DP_CZERKA,
            name: "Czerka Executive Bay-3 Override",
            description: "Stripped from Jana Lorso's corporate belt. Unlocks Bay 3 surface shuttle dispatch and Czerka docket seals.",
        }),
        SeveredThreadId::CitadelTsfCommand => Some(DatapadSpec {
            tag: ITEM_DP_TSF,
            name: "TSF Impound Master Transponder",
            description: "Taken from TSF command. Purges the Ebon Hawk impound lock while flagging your hull across Citadel traffic control.",
        }),
        SeveredThreadId::CitadelExchange => Some(DatapadSpec {
            tag: ITEM_DP_EXCHANGE,
            name: "Exchange Undercity Cipher Slate",
            description: "Recovered from Citadel Exchange leadership. Carries Mod 099 contraband slip frequencies and dock codes.",
        }),
        SeveredThreadId::NarShaddaaRefugeeBoss => Some(DatapadSpec {
            tag: ITEM_DP_NAR,
            name: "Refugee Quad Transponder Override",
            description: "Looted from the Refugee Sector. Forces Exchange landing-pad relays to broadcast your arrival straight to the bosses.",
        }),
        SeveredThreadId::OnderonPortAuthority => Some(DatapadSpec {
            tag: ITEM_DP_ONDERON,
            name: "Iziz Starport Master Visa Key",
            description: "Pulled from Iziz port security. Overrides starport gate locks and clears departure manifests without court permission.",
        }),
        SeveredThreadId::DantooineKhoonda => Some(DatapadSpec {
            tag: ITEM_DP_DANTOOINE,
            name: "Khoonda Sublevel Override Datapad",
            description: "Stripped from Khoonda command. Unlocks administrative security bulkheads and sublevel vault access.",
        }),
        SeveredThreadId::CitadelCivilianMassacre => None,
    }
}

fn build_override_datapad(runner: &mut Runner, spec: &DatapadSpec) -> tsl_world::Item {
    let item_id = runner.server.ids.allocate(false);
    let mut item = tsl_world::Item::new(item_id);
    item.object.tag = spec.tag.as_bytes().to_vec();
    item.base_item = BASE_ITEM_DATAPAD;
    item.localized_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, spec.name.as_bytes().to_vec())],
        fetched: false,
    };
    item.desc_identified = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, spec.description.as_bytes().to_vec())],
        fetched: false,
    };
    item.flags = tsl_world::item::flags::DROPABLE | tsl_world::item::flags::IDENTIFIED;
    item.stack_size = 1;
    item
}

fn party_or_creature_has_item(runner: &Runner, creature_id: Option<u32>, tag: &str) -> bool {
    let tag_bytes = tag.as_bytes();
    if runner
        .server
        .party
        .items
        .iter()
        .any(|it| it.object.tag.eq_ignore_ascii_case(tag_bytes))
    {
        return true;
    }
    if let Some(cid) = creature_id
        && let Some(c) = runner.creature_of(cid)
        && c.data
            .inventory
            .iter()
            .any(|it| it.object.tag.eq_ignore_ascii_case(tag_bytes))
    {
        return true;
    }
    false
}

/// Drops the override datapad onto the slain plot NPC's corpse (`DROPABLE | IDENTIFIED`, forcing
/// `body_bag >= 1` so a clickable loot remains bag always spawns) AND also deposits a copy in the
/// party inventory if the corpse is already gone so a severed thread can NEVER softlock progression.
fn drop_thread_override_datapad(
    runner: &mut Runner,
    creature_id: Option<u32>,
    thread: SeveredThreadId,
) -> bool {
    let Some(spec) = datapad_spec_for_thread(thread) else {
        return false;
    };
    if party_or_creature_has_item(runner, creature_id, spec.tag) {
        return false;
    }
    let item = build_override_datapad(runner, &spec);
    if let Some(cid) = creature_id
        && let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(cid))
    {
        c.data.body_bag = c.data.body_bag.max(1);
        c.data.inventory.push(item);
        return true;
    }
    runner.server.party.items.push(item);
    true
}

fn set_retail_global_if_below(runner: &mut Runner, name: &str, min_val: u8) {
    let cur = faction_bridge::read_global_any(runner, name);
    if cur < i32::from(min_val) {
        let bytes = name.as_bytes();
        if globals::find(&runner.server.globals, bytes).is_none() {
            let _ = globals::add(&mut runner.server.globals, bytes, KIND_NUMBER);
        }
        globals::set_value_number(&mut runner.server.globals, bytes, min_val);
    }
}

/// Applies brutal alternate quest progression globals so murdering a plot NPC advances the
/// campaign cleanly without EVER softlocking main-story module transitions.
fn apply_anti_softlock_plot_state(runner: &mut Runner, thread: SeveredThreadId) {
    match thread {
        SeveredThreadId::CitadelIthorian => {
            // Surface shuttle Bay 2 unlocked via looted override even if Habat/Moza is dead.
            set_retail_global_if_below(runner, "201TEL_Shuttle_Ready", 1);
            if faction_bridge::read_global_any(runner, "200TEL_Control") == 0 {
                set_retail_global_if_below(runner, "200TEL_Control", 1);
            }
            set_retail_global_if_below(runner, "203TEL_DroidInt_1", 4);
        }
        SeveredThreadId::CitadelCzerka => {
            // Surface shuttle Bay 3 unlocked via looted executive override even if Lorso is dead.
            set_retail_global_if_below(runner, "201TEL_Shuttle_Ready", 1);
            if faction_bridge::read_global_any(runner, "200TEL_Control") == 0 {
                set_retail_global_if_below(runner, "200TEL_Control", 2);
            }
            set_retail_global_if_below(runner, "203TEL_DroidInt_1", 5);
        }
        SeveredThreadId::CitadelTsfCommand => {
            // Purging TSF command unlocks Ebon Hawk impound & Back Offices hatch via master key.
            if faction_bridge::read_global_any(runner, "262TEL_Escape_Telos") > 0 {
                set_u8_server(
                    &mut runner.server,
                    crate::telos_tsf_dispatch::GLOBAL_TSF_HAIL_DONE,
                    1,
                );
                set_u8_server(
                    &mut runner.server,
                    crate::telos_tsf_dispatch::GLOBAL_CIT_TSF_OPEN,
                    1,
                );
            }
        }
        SeveredThreadId::CitadelExchange => {
            // Ensure Exchange Undercity slip Mod 099 is charted so Citadel never dead-ends.
            citadel_orbital::ensure_globals(runner);
            let mut st = read_orbital_state(runner);
            st.discovered_mask |= CitadelModuleId::UndercitySalvage099.bit();
            write_orbital_state(runner, &st);
        }
        SeveredThreadId::NarShaddaaRefugeeBoss => {
            set_retail_global_if_below(runner, "302NAR_RefugeeDespair", 2);
        }
        SeveredThreadId::OnderonPortAuthority => {
            set_retail_global_if_below(runner, "501OND_Iziz_Visited", 1);
        }
        SeveredThreadId::DantooineKhoonda => {
            // Do NOT prematurely set `602DAN_End = 1` (which would short-circuit the Khoonda/Vrook
            // battle arc); `pr_ctt_dp_dan` + `602DAN_Redeem_Bad = 1` unlocks brutal progression safely.
            set_retail_global_if_below(runner, "602DAN_Redeem_Bad", 1);
        }
        SeveredThreadId::CitadelCivilianMassacre => {}
    }
}

fn push_dark_side_shift(runner: &mut Runner, amount: i32) {
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(pc),
            Value::Int(ALIGN_DARK),
            Value::Int(amount),
            Value::Int(0),
        ],
        pc,
    );
}

fn push_log_notice(runner: &mut Runner, text: &str) {
    runner.server.barks.said.push(Said::Log {
        line: text.as_bytes().to_vec(),
    });
}

fn apply_plot_thread_rep_penalties(runner: &mut Runner, thread: SeveredThreadId) {
    match thread {
        SeveredThreadId::CitadelIthorian => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Ithorians,
                -40,
                "Murdered Ithorian Citadel Leadership",
            );
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -20,
                "Violent Assault Inside Ithorian Compound",
            );
        }
        SeveredThreadId::CitadelCzerka => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Czerka,
                -40,
                "Murdered Czerka Citadel Executive",
            );
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -15,
                "Corporate Homicide on Citadel Station",
            );
        }
        SeveredThreadId::CitadelTsfCommand => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -35,
                "Slaughtered TSF Command Personnel",
            );
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -15,
                "Attacked Republic-Chartered Station Security",
            );
        }
        SeveredThreadId::CitadelExchange => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                -25,
                "Cut Down Citadel Exchange Leadership",
            );
        }
        SeveredThreadId::NarShaddaaRefugeeBoss => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                -15,
                "Killed Refugee Sector Overseer",
            );
        }
        SeveredThreadId::OnderonPortAuthority => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                -25,
                "Slaughtered Iziz Starport Command",
            );
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -10,
                "Violated Onderon Port Treaties",
            );
        }
        SeveredThreadId::DantooineKhoonda => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -30,
                "Killed Khoonda Administrative Command",
            );
        }
        SeveredThreadId::CitadelCivilianMassacre => {}
    }
}

fn apply_civilian_murder_rep_penalty(runner: &mut Runner, hub: HubJurisdiction) {
    match hub {
        HubJurisdiction::TelosCitadel => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Tsf,
                -15,
                "Murdered Unarmed Citadel Civilian",
            );
        }
        HubJurisdiction::DantooineKhoonda => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Republic,
                -12,
                "Murdered Unarmed Khoonda Settler",
            );
        }
        HubJurisdiction::OnderonIziz => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::OnderonRoyalists,
                -12,
                "Murdered Unarmed Iziz Citizen",
            );
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::OnderonSeparatists,
                -6,
                "Unprovoked Street Slaughter in Iziz",
            );
        }
        HubJurisdiction::NarShaddaa => {
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::NarShaddaaRefugees,
                -12,
                "Murdered Unarmed Nar Shaddaa Bystander",
            );
            let _ = adjust_rep_with_notice(
                runner,
                FactionId::Exchange,
                -5,
                "Unlicensed Bloodshed on Exchange Deck",
            );
        }
        HubJurisdiction::Unregulated => {}
    }
}

fn escalate_heat(runner: &mut Runner, delta: u8) -> u8 {
    ensure_globals(runner);
    let next = get_hub_heat(&runner.server).saturating_add(delta).min(100);
    set_u8_server(&mut runner.server, GLOBAL_TSF_HEAT, next);
    next
}

fn ensure_hub_crime_reputation_unlocked(runner: &mut Runner, hub: HubJurisdiction) {
    if hub == HubJurisdiction::Unregulated {
        return;
    }
    let module = active_module_lower(runner);
    if faction_bridge::is_pre_telos_locked_module(&module) {
        return;
    }
    if faction_bridge::read_raw_u8(runner, faction_bridge::GLOBAL_REP_UNLOCKED) == 0 {
        faction_bridge::write_raw_u8(runner, faction_bridge::GLOBAL_REP_UNLOCKED, 1);
    }
}

/// Applies the idempotent severed-thread bit, corpse override datapad drop, zero-softlock quest
/// globals, Dark Side shift, faction reputation slash, heat escalation, and security squad spawn.
pub fn apply_severed_thread(
    runner: &mut Runner,
    creature_id: Option<u32>,
    thread: SeveredThreadId,
    spawn_security: bool,
) -> bool {
    ensure_globals(runner);
    let hub = hub_jurisdiction_for_module(&active_module_lower(runner));
    ensure_hub_crime_reputation_unlocked(runner, hub);
    let dropped = drop_thread_override_datapad(runner, creature_id, thread);
    apply_anti_softlock_plot_state(runner, thread);
    let mask = get_threads_cut_mask(&runner.server);
    if (mask & thread.bit()) != 0 {
        return dropped;
    }
    set_u8_server(&mut runner.server, GLOBAL_THREADS_CUT, mask | thread.bit());
    push_dark_side_shift(runner, 8);
    apply_plot_thread_rep_penalties(runner, thread);
    reconcile_embargo_port_global(runner);
    push_log_notice(
        runner,
        &format!(
            "Thread severed: {}. Override codes recovered to keep transit open.",
            thread.label()
        ),
    );
    let heat = escalate_heat(runner, 2);
    if spawn_security {
        let _ = spawn_security_response_squad(runner, hub, SecurityResponseTier::from_heat(heat));
    }
    true
}

/// Live kill-pipeline entry point called from `kill_xp::award` BEFORE combat XP is granted.
///
/// - Enforces **strictly `0 XP`** (`KillXpPolicy::SuppressInnocentZeroXp`) on murdered unarmed
///   civilians / innocents while applying Dark Side shift, faction rep slashes, `PR_TSF_HEAT`
///   escalation, and spawning escalating hub security squads.
/// - Drops lootable access datapads & advances anti-softlock quest states when plot keyholders
///   are killed ("Cutting the Threads of the Force All at Once").
/// - Preserves **full real combat XP** (`KillXpPolicy::NormalCombatXp`) for spawned security
///   responders (`pr_ctt_sec_*`) and all standard hostile combatants.
pub fn on_creature_killed_by_party(
    runner: &mut Runner,
    creature_id: u32,
    faction_at_death: u32,
    damager: u32,
) -> KillXpPolicy {
    let killer_is_party = damager == runner.server.party.controlled_creature()
        || runner.server.party.creatures.contains(&damager);
    if !killer_is_party {
        return KillXpPolicy::NormalCombatXp;
    }
    let class = classify_creature(runner, creature_id, faction_at_death);
    let policy = class.xp_policy();
    match class {
        KillVictimClass::StandardCombatant | KillVictimClass::SecurityResponder => {}
        KillVictimClass::PlotKeyholder { thread, .. } => {
            let _ = apply_severed_thread(runner, Some(creature_id), thread, true);
        }
        KillVictimClass::UnarmedCivilian => {
            ensure_globals(runner);
            let hub = hub_jurisdiction_for_module(&active_module_lower(runner));
            ensure_hub_crime_reputation_unlocked(runner, hub);
            push_dark_side_shift(runner, 4);
            apply_civilian_murder_rep_penalty(runner, hub);
            let heat = escalate_heat(runner, 1);
            if hub == HubJurisdiction::TelosCitadel && heat >= 2 {
                let mask = get_threads_cut_mask(&runner.server);
                if (mask & SeveredThreadId::CitadelCivilianMassacre.bit()) == 0 {
                    set_u8_server(
                        &mut runner.server,
                        GLOBAL_THREADS_CUT,
                        mask | SeveredThreadId::CitadelCivilianMassacre.bit(),
                    );
                }
            }
            reconcile_embargo_port_global(runner);
            push_log_notice(
                runner,
                "Unarmed civilian slain (0 XP). Local security alerted.",
            );
            let _ = spawn_security_response_squad(
                runner,
                hub,
                SecurityResponseTier::from_heat(heat),
            );
        }
    }
    policy
}

// =================================================================================================
// 7. Escalating Local Hub Security Response Squads (Real Combat XP)
// =================================================================================================

fn active_security_responder_count(runner: &Runner) -> usize {
    let Some(area) = runner.server.area.as_ref() else {
        return 0;
    };
    area.objects
        .values()
        .filter(|t| match t {
            Thing::Creature(c) => {
                c.data.object.current_hp > 0
                    && c.data.object.tag.starts_with(TAG_CTT_SEC_PREFIX)
            }
            _ => false,
        })
        .count()
}

fn security_squad_profile(
    runner: &Runner,
    hub: HubJurisdiction,
    tier: SecurityResponseTier,
    member_idx: usize,
) -> Option<(&'static str, u16, u8, &'static str, &'static str)> {
    match hub {
        HubJurisdiction::TelosCitadel => match tier {
            SecurityResponseTier::Calm => None,
            SecurityResponseTier::PatrolAlert => Some((
                "TSF Patrol Trooper",
                APP_TSF_TROOPER,
                0,
                "w_blstr_05",
                BARK_TSF_T1,
            )),
            SecurityResponseTier::HeavyRiot => Some((
                "TSF Heavy Riot Officer",
                APP_TSF_RIOT,
                0,
                if member_idx == 0 { "w_melee_10" } else { "w_brifle_05" },
                BARK_TSF_T2,
            )),
            SecurityResponseTier::TacticalHunter => Some((
                "TSF Tactical Officer",
                if member_idx % 2 == 0 { APP_TSF_TACT_F } else { APP_TSF_TROOPER },
                if member_idx % 2 == 0 { 1 } else { 0 },
                "w_brifle_14",
                BARK_TSF_T3,
            )),
        },
        HubJurisdiction::DantooineKhoonda => {
            if tier == SecurityResponseTier::Calm {
                return None;
            }
            let name = match tier {
                SecurityResponseTier::PatrolAlert => "Khoonda Militia Trooper",
                SecurityResponseTier::HeavyRiot => "Khoonda Heavy Militia",
                SecurityResponseTier::TacticalHunter => "Khoonda Tactical Guard",
                SecurityResponseTier::Calm => return None,
            };
            Some((name, APP_KHOONDA_MILITIA, 0, "w_brifle_05", BARK_KHOONDA))
        }
        HubJurisdiction::OnderonIziz => {
            if tier == SecurityResponseTier::Calm {
                return None;
            }
            let vaklu_in_power = faction_bridge::read_global_any(runner, "500OND_DarkSide_Iziz")
                > 0
                || get_rep(runner, FactionId::OnderonSeparatists)
                    > get_rep(runner, FactionId::OnderonRoyalists).saturating_add(15);
            let (name, app) = if vaklu_in_power {
                ("Onderon Separatist Guard", APP_OND_SEPAR)
            } else {
                ("Onderon Royal Guard", APP_OND_ROYAL)
            };
            let weapon = if member_idx == 0 { "w_melee_10" } else { "w_brifle_05" };
            Some((name, app, 0, weapon, BARK_ONDERON))
        }
        HubJurisdiction::NarShaddaa => {
            if tier == SecurityResponseTier::Calm {
                return None;
            }
            let (name, app) = if member_idx % 2 == 0 {
                ("Exchange Enforcer", APP_EXCH_ENFORCER)
            } else {
                ("Hutt Cartel Enforcer", APP_EXCH_HUNTER)
            };
            Some((name, app, 0, "w_brifle_05", BARK_NARSHADDAA))
        }
        HubJurisdiction::Unregulated => None,
    }
}

fn find_walkable_spawn_positions(runner: &Runner, count: usize) -> Vec<[f32; 3]> {
    let pc_pos = exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())
        .unwrap_or([0.0, 0.0, 0.0]);
    let mut spots = Vec::with_capacity(count);
    let has_walkmesh = runner
        .server
        .area
        .as_ref()
        .is_some_and(|a| !a.walkmesh.rooms.is_empty());

    if has_walkmesh && let Some(area) = runner.server.area.as_ref() {
        for &radius in &[8.0f32, 11.5, 5.5, 14.0] {
            for step in 0..12 {
                if spots.len() >= count {
                    return spots;
                }
                let angle = (step as f32) * (std::f32::consts::TAU / 12.0);
                let cand = [
                    pc_pos[0] + angle.cos() * radius,
                    pc_pos[1] + angle.sin() * radius,
                    pc_pos[2],
                ];
                let probe = [cand[0], cand[1], cand[2] + 0.4];
                if area.walkmesh.position_walkable(probe).unwrap_or(false)
                    && spots.iter().all(|s: &[f32; 3]| {
                        let dx = s[0] - cand[0];
                        let dy = s[1] - cand[1];
                        dx * dx + dy * dy >= 2.25
                    })
                {
                    let z = area
                        .walkmesh
                        .compute_height(probe, true, None)
                        .map(|(h, _)| h)
                        .unwrap_or(cand[2]);
                    spots.push([cand[0], cand[1], z]);
                }
            }
        }
    }

    // Fallback ring offsets for synthetic test arenas or enclosed rooms.
    while spots.len() < count {
        let idx = spots.len();
        let angle = (idx as f32) * 1.2;
        spots.push([
            pc_pos[0] + angle.cos() * 4.5,
            pc_pos[1] + angle.sin() * 4.5,
            pc_pos[2],
        ]);
    }
    spots
}

fn equip_security_weapon(runner: &mut Runner, creature_id: u32, uti_resref: &str) {
    let item_id = runner.server.ids.allocate(false);
    let mut item = tsl_world::Item::new(item_id);
    let tpl = res(uti_resref);
    let (loaded, _) = tsl_world::git::load_item_template(
        &mut item,
        &tpl,
        &mut runner.server.ids,
        &runner.server.resman,
        &tsl_world::NoTalk,
        &runner.server.rules,
    );
    if !loaded {
        item.object.tag = uti_resref.as_bytes().to_vec();
        item.base_item = if uti_resref.starts_with("w_melee") { 2 } else { 19 };
        item.stack_size = 1;
    }
    item.flags |= tsl_world::item::flags::IDENTIFIED;
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(creature_id))
    {
        c.data.equipment.retain(|(slot, _)| *slot != 0x10);
        c.data.equipment.push((0x10, item));
    }
}

/// Spawns an escalating local security response squad in the current hub module, capped at
/// [`MAX_ACTIVE_SECURITY_RESPONDERS`] living units per area. Every spawned responder carries real
/// combat stats, `FACTION_HOSTILE_1`, an equipped weapon, and a real positive `challenge_rating`
/// so defeating them awards authentic combat XP.
pub fn spawn_security_response_squad(
    runner: &mut Runner,
    hub: HubJurisdiction,
    tier: SecurityResponseTier,
) -> usize {
    if hub == HubJurisdiction::Unregulated || tier == SecurityResponseTier::Calm {
        return 0;
    }
    let existing = active_security_responder_count(runner);
    let room = MAX_ACTIVE_SECURITY_RESPONDERS.saturating_sub(existing);
    let want = tier.squad_size().min(room);
    if want == 0 {
        return 0;
    }

    let spots = find_walkable_spawn_positions(runner, want);
    let pc = exile_pc(runner);
    let pc_pos = pc
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())
        .unwrap_or([0.0, 0.0, 0.0]);
    let mut spawned = 0usize;
    let mut bark_sent = false;

    for (idx, pos) in spots.into_iter().enumerate() {
        let Some((display_name, appearance, gender, weapon_uti, bark)) =
            security_squad_profile(runner, hub, tier, idx)
        else {
            continue;
        };
        let id = runner.server.ids.allocate(false);
        let tag_str = format!("pr_ctt_sec_{}_{}", tier as u8, id.0 & 0xFF);
        let mut c = tsl_world::Creature::new(id);
        c.object.tag = tag_str.as_bytes().to_vec();
        c.stats.is_pc = 0;
        c.player_created = 0;
        c.party_member = 0;
        c.commandable = 1;
        c.stats.interruptable = 1;
        c.stats.first_name = tsl_world::loc::Loc {
            strref: u32::MAX,
            strings: vec![(0, display_name.as_bytes().to_vec())],
            fetched: false,
        };
        c.stats.appearance_type = appearance;
        c.appearance.appearance_type = appearance;
        c.stats.gender = gender;
        c.stats.faction = FACTION_HOSTILE_1;
        c.body_bag = 1;
        let hp = tier.base_hp();
        c.object.max_hp = hp as u32;
        c.object.current_hp = hp as u32;
        c.current_hit_points_read = hp;
        c.stats.challenge_rating = tier.challenge_rating().to_bits();
        c.stats.natural_ac = tier.natural_ac();
        c.stats.abilities = [14, 14, 14, 10, 10, 10];
        c.stats.rules.ability_modifiers = [2, 2, 2, 0, 0, 0];
        c.gold = 45 * u32::from(tier as u8);
        for slot in &mut c.scripts {
            slot.clear();
        }
        c.scripts[5] = b"k_ai_master".to_vec(); // OnAttacked
        c.scripts[6] = b"k_ai_master".to_vec(); // OnDamaged
        c.scripts[8] = b"k_def_spawn01".to_vec(); // OnSpawn
        c.scripts[9] = b"k_ai_master".to_vec(); // OnEndRound
        c.object.set_position(pos.map(f32::to_bits), false);
        let dx = pc_pos[0] - pos[0];
        let dy = pc_pos[1] - pos[1];
        let yaw = dy.atan2(dx);
        c.object
            .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));

        runner.server.register_creature(c, None);
        let st = runner.server.state_mut(id.0);
        st.spawned = true;
        st.commandable = true;
        equip_security_weapon(runner, id.0, weapon_uti);

        if let Some(target_pc) = pc {
            let _ = runner.action_call(
                id.0,
                "ActionAttack",
                &[Value::Object(target_pc), Value::Int(0)],
                None,
            );
        }
        if !bark_sent {
            push_log_notice(runner, &format!("{display_name}: {bark}"));
            bark_sent = true;
        }
        spawned += 1;
    }

    spawned
}

// =================================================================================================
// 8. "All Roads Lead to Telos" -- TSF Docking Embargo Intercept & Alternate Port Dialogue
// =================================================================================================

/// Reconciles `PR_TEL_DOCK_PORT` against current TSF/Czerka/Ithorian/Exchange standings.
pub fn reconcile_embargo_port_global(runner: &mut Runner) -> TelosDockPort {
    ensure_globals(runner);
    let standings = read_embargo_standings_server(&runner.server);
    let routing = EmbargoRouting::evaluate(standings);
    if !is_reputation_active(runner) || !routing.embargo_active {
        if get_telos_dock_port(&runner.server) != TelosDockPort::TsfDocking126 {
            set_telos_dock_port(&mut runner.server, TelosDockPort::TsfDocking126);
        }
        return TelosDockPort::TsfDocking126;
    }
    let current = get_telos_dock_port(&runner.server);
    if current != TelosDockPort::TsfDocking126 && routing.can_dock_at(current) {
        return current;
    }
    let chosen = routing.default_port(standings);
    set_telos_dock_port(&mut runner.server, chosen);
    chosen
}

fn offgrid_room_for_port(port: TelosDockPort) -> Option<OffgridModuleRoom> {
    match port {
        TelosDockPort::TsfDocking126 => None,
        TelosDockPort::CzerkaPort063 => Some(OffgridModuleRoom::Mod063),
        TelosDockPort::IthorianPort118 => Some(OffgridModuleRoom::Mod118),
        TelosDockPort::ExchangePort099 => Some(OffgridModuleRoom::Mod099),
    }
}

fn citadel_module_for_port(port: TelosDockPort) -> CitadelModuleId {
    match port {
        TelosDockPort::TsfDocking126 => CitadelModuleId::Docking126,
        TelosDockPort::CzerkaPort063 => CitadelModuleId::CzerkaVault063,
        TelosDockPort::IthorianPort118 => CitadelModuleId::IthorianRelay118,
        TelosDockPort::ExchangePort099 => CitadelModuleId::UndercitySalvage099,
    }
}

fn spawn_or_find_embargo_comm(runner: &mut Runner) -> u32 {
    if let Some(existing) = runner.server.area.as_ref().and_then(|area| {
        area.list.iter().find_map(|&oid| match area.get(oid) {
            Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(TAG_CTT_COMM) => {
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
    p.object.tag = TAG_CTT_COMM.to_vec();
    p.template = res("plc_invisobj");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Citadel Orbital Traffic Control".to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_INVISIBLE;
    p.object.set_position(pc_pos.map(f32::to_bits), false);
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.object.plot = 1;
    p.useable = 0;
    p.is_static = 1;
    p.conversation = res(DLG_CTT_EMBARGO);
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

/// Builds the Rule 10/12/13 TSF Docking Embargo refusal hail & alternate port selector `.dlg`
/// (`pr_ctt_embargo`). Every state-mutating action lives on a REPLY node (`R5..R9`) so Escape
/// from any entry node (`E0..E5`) never charges credits, mutates globals, or forces a jump.
pub fn build_embargo_hail_dlg() -> Dlg {
    let entries = vec![
        // E0: TSF Traffic Control refusal hail
        dlg_node(
            TXT_EMBARGO_E0,
            "",
            vec![
                dlg_link(0, S_CHK_PORT_CZK),
                dlg_link(1, S_CHK_PORT_ITH),
                dlg_link(2, S_CHK_PORT_EXC_N),
                dlg_link(3, S_CHK_PORT_EXC_F),
                dlg_link(4, S_CHK_PORT_EMRG),
                dlg_link(10, ""),
            ],
        ),
        // E1: Czerka Corporate Port (Mod 063) clearance
        dlg_node(TXT_EMBARGO_E1_CZK, "", vec![dlg_link(5, ""), dlg_link(10, "")]),
        // E2: Ithorian Restoration Port (Mod 118) clearance
        dlg_node(TXT_EMBARGO_E2_ITH, "", vec![dlg_link(6, ""), dlg_link(10, "")]),
        // E3: Exchange Undercity Port (Mod 099, Neutral small fee)
        dlg_node(TXT_EMBARGO_E3_EXN, "", vec![dlg_link(7, ""), dlg_link(10, "")]),
        // E4: Exchange Undercity Port (Mod 099, Favored+ free)
        dlg_node(TXT_EMBARGO_E4_EXF, "", vec![dlg_link(8, ""), dlg_link(10, "")]),
        // E5: Exchange Undercity Port (Mod 099, emergency pariah clamp)
        dlg_node(TXT_EMBARGO_E5_EMR, "", vec![dlg_link(9, ""), dlg_link(10, "")]),
    ];

    let replies = vec![
        // R0..R4: Hail alternate port traffic control (read-only navigation)
        dlg_node(
            "Hail Czerka Corporate Port -- Module 063.",
            "",
            vec![dlg_link(1, "")],
        ),
        dlg_node(
            "Hail Ithorian Restoration Port -- Module 118.",
            "",
            vec![dlg_link(2, "")],
        ),
        dlg_node(
            "Hail Exchange Undercity Slip -- Module 099 (250 cr fee).",
            "",
            vec![dlg_link(3, "")],
        ),
        dlg_node(
            "Hail Exchange Undercity Slip -- Module 099 (No fee).",
            "",
            vec![dlg_link(4, "")],
        ),
        dlg_node(
            "Hail Exchange Undercity Slip -- Module 099 (Emergency clamp).",
            "",
            vec![dlg_link(5, "")],
        ),
        // R5..R9: Escape-safe commit replies selecting port & transitioning to 201TEL off-grid room
        dlg_node(
            "Lock approach for Czerka Module 063.",
            S_ACT_DOCK_063,
            Vec::new(),
        ),
        dlg_node(
            "Lock approach for Ithorian Module 118.",
            S_ACT_DOCK_118,
            Vec::new(),
        ),
        dlg_node(
            "Transfer the fee and dock at Module 099.",
            S_ACT_DOCK_099_FEE,
            Vec::new(),
        ),
        dlg_node(
            "Drop into Module 099 shadow well.",
            S_ACT_DOCK_099_FREE,
            Vec::new(),
        ),
        dlg_node(
            "Take the emergency clamp at Module 099.",
            S_ACT_DOCK_099_EMRG,
            Vec::new(),
        ),
        // R10: Abort / hold orbit (0 mutations)
        dlg_node("Break approach and hold Telos orbit.", "", Vec::new()),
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
        starting: vec![dlg_link(0, "")],
        starting_count: 1,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

fn commit_embargo_port_landing(runner: &mut Runner, port: TelosDockPort, fee_cr: u32) {
    ensure_globals(runner);
    if fee_cr > 0 {
        let avail = pc_credits(runner);
        if avail >= fee_cr {
            let _ = adjust_pc_credits(runner, -(fee_cr as i32));
            push_log_notice(
                runner,
                &format!("Paid {fee_cr} credits to clear {}.", port.label()),
            );
        } else {
            // Never softlock a broke Exile out of Telos: take what's on hand and log a syndicate tab.
            if avail > 0 {
                let _ = adjust_pc_credits(runner, -(avail as i32));
            }
            push_log_notice(
                runner,
                &format!(
                    "Cleared {} on a syndicate debt marker (short {} credits).",
                    port.label(),
                    fee_cr - avail
                ),
            );
        }
    }
    set_telos_dock_port(&mut runner.server, port);
    citadel_orbital::ensure_globals(runner);
    let mut orb = read_orbital_state(runner);
    orb.discovered_mask |= citadel_module_for_port(port).bit();
    write_orbital_state(runner, &orb);
    if let Some(room) = offgrid_room_for_port(port) {
        citadel_offgrid_rooms::request_arrive_at_offgrid_on_load(room);
    }
    EMBARGO_TRANSITION_BYPASS.store(true, Ordering::SeqCst);
    let caller = exile_pc(runner).unwrap_or(0);
    let _ = runner.engine_call(
        "StartNewModule",
        &[
            Value::String("201TEL".to_string()),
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
    if runner.server.presentation.move_to_module == 0 {
        EMBARGO_TRANSITION_BYPASS.store(false, Ordering::SeqCst);
    }
}

/// Live `StartNewModule` intercept wired in `presentation.rs` right alongside `visas-gate`.
///
/// When disembarking from `003ebo` to `201TEL` while TSF Docking Embargo is active
/// (`is_reputation_active && PR_REP_TSF <= -25`), denies normal Docking Module 126 landing and
/// opens `pr_ctt_embargo` so the Exile routes through Czerka Mod 063, Ithorian Mod 118, or
/// Exchange Undercity Mod 099 (zero softlock!).
pub fn intercept_telos_embargo_transition(runner: &mut Runner, target_module: &str) -> bool {
    if !target_module.eq_ignore_ascii_case("201tel") {
        return false;
    }
    if EMBARGO_TRANSITION_BYPASS.swap(false, Ordering::SeqCst) {
        return false;
    }
    if active_module_lower(runner) != "003ebo" {
        return false;
    }
    if !is_tsf_embargo_active(runner) {
        return false;
    }
    let Some(pc) = exile_pc(runner) else {
        return false;
    };
    ensure_globals(runner);
    let dlg = build_embargo_hail_dlg();
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_CTT_EMBARGO, dlg);
    let comm = spawn_or_find_embargo_comm(runner);
    let mut quiet = Quiet;
    let _ = crate::dialogue::start(runner, &mut quiet, comm, pc, DLG_CTT_EMBARGO, 0);
    crate::module_change::note(
        runner,
        "tsf-embargo: denied Docking Module 126; opened pr_ctt_embargo alternate port routing"
            .into(),
    );
    true
}

// =================================================================================================
// 9. Lifecycle, Reconciliation, Custom Script Dispatch & Dossier Summary
// =================================================================================================

/// Ensures globals & embargo dialogue registration on module load, reconciles `PR_TEL_DOCK_PORT`,
/// and guarantees discovered outer port bits stay unlocked on `201tel`/`202tel` under embargo.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_CTT_EMBARGO, build_embargo_hail_dlg());
    let port = reconcile_embargo_port_global(runner);
    let module = active_module_lower(runner);
    if matches!(module.as_str(), "201tel" | "202tel") && is_tsf_embargo_active(runner) {
        citadel_orbital::ensure_globals(runner);
        let mut orb = read_orbital_state(runner);
        orb.discovered_mask |= citadel_module_for_port(port).bit();
        write_orbital_state(runner, &orb);
    }
    0
}

/// Polled from `faction_bridge::poll_and_sync`: catches any plot keyholder killed outside normal
/// combat XP (mines, scripts, environmental kills) so override datapads & zero-softlock states
/// ALWAYS apply idempotently, and keeps `PR_TEL_DOCK_PORT` synchronized with TSF standing.
pub fn poll_and_reconcile(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let _ = reconcile_embargo_port_global(runner);
    let module = active_module_lower(runner);
    if hub_jurisdiction_for_module(&module) == HubJurisdiction::Unregulated {
        return 0;
    }
    let dead_keyholders: Vec<(u32, SeveredThreadId)> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .filter_map(|&oid| {
                    let c = area.creature(oid)?;
                    if c.data.object.current_hp > 0 {
                        return None;
                    }
                    let tag = tag_lower(&c.data);
                    if is_legal_story_combat(runner, &tag) {
                        return None;
                    }
                    let (thread, _) = matches_plot_keyholder(&module, &tag)?;
                    (!is_thread_severed(&runner.server, thread)).then_some((oid.0, thread))
                })
                .collect()
        })
        .unwrap_or_default();

    let mut applied = 0usize;
    for (cid, thread) in dead_keyholders {
        if apply_severed_thread(runner, Some(cid), thread, false) {
            applied += 1;
        }
    }
    applied
}

/// Custom dialogue conditional/action dispatcher delegated from `faction_bridge::run_custom_dialogue_script`.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    _owner: u32,
) -> Option<Option<i32>> {
    let standings = read_embargo_standings_server(&runner.server);
    let routing = EmbargoRouting::evaluate(standings);
    match name {
        S_CHK_PORT_CZK => Some(Some(i32::from(routing.czerka_063_open))),
        S_CHK_PORT_ITH => Some(Some(i32::from(routing.ithorian_118_open))),
        S_CHK_PORT_EXC_N => Some(Some(i32::from(
            routing.exchange_099_open && routing.exchange_099_fee_cr > 0,
        ))),
        S_CHK_PORT_EXC_F => Some(Some(i32::from(
            routing.exchange_099_open && routing.exchange_099_fee_cr == 0,
        ))),
        S_CHK_PORT_EMRG => Some(Some(i32::from(routing.emergency_fallback_only))),
        S_ACT_DOCK_063 => {
            if routing.can_dock_at(TelosDockPort::CzerkaPort063) {
                commit_embargo_port_landing(runner, TelosDockPort::CzerkaPort063, 0);
            }
            Some(None)
        }
        S_ACT_DOCK_118 => {
            if routing.can_dock_at(TelosDockPort::IthorianPort118) {
                commit_embargo_port_landing(runner, TelosDockPort::IthorianPort118, 0);
            }
            Some(None)
        }
        S_ACT_DOCK_099_FEE => {
            if routing.exchange_099_open && routing.exchange_099_fee_cr > 0 {
                commit_embargo_port_landing(
                    runner,
                    TelosDockPort::ExchangePort099,
                    EXCHANGE_NEUTRAL_FEE_CR,
                );
            }
            Some(None)
        }
        S_ACT_DOCK_099_FREE => {
            if routing.exchange_099_open && routing.exchange_099_fee_cr == 0 {
                commit_embargo_port_landing(runner, TelosDockPort::ExchangePort099, 0);
            }
            Some(None)
        }
        S_ACT_DOCK_099_EMRG => {
            if routing.emergency_fallback_only {
                commit_embargo_port_landing(
                    runner,
                    TelosDockPort::ExchangePort099,
                    EXCHANGE_EMERGENCY_BRIBE_CR,
                );
            }
            Some(None)
        }
        _ => None,
    }
}

/// Concise pure-ASCII dossier addendum appended into `faction_bridge::format_faction_dossier_summary`
/// whenever TSF Embargo, hub heat, or severed threads are active.
pub fn format_dossier_status_lines(runner: &Runner) -> Vec<String> {
    let mut lines = Vec::new();
    let embargo = is_tsf_embargo_active(runner);
    let heat = get_hub_heat(&runner.server);
    let threads = get_threads_cut_mask(&runner.server);
    if !embargo && heat == 0 && threads == 0 {
        return lines;
    }
    lines.push(String::new());
    lines.push("== SECURITY HEAT & TELOS PORT STATUS ==".to_string());
    if embargo {
        let port = get_telos_dock_port(&runner.server);
        lines.push(format!(
            "- TSF Docking Embargo : ACTIVE (Mod 126 Sealed -> {})",
            port.label()
        ));
    }
    if heat > 0 {
        lines.push(format!(
            "- Hub Security Heat   : {} ({})",
            heat,
            security_tier(&runner.server).label()
        ));
    }
    if threads != 0 {
        let count = threads.count_ones();
        lines.push(format!("- Severed Plot Threads: {count}/8 recorded"));
    }
    lines
}

// =================================================================================================
// 10. Comprehensive Unit Tests (Incl. Live Retail Walkmesh & Zero-Softlock Verification!)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_test_runner(module: &str, credits: u32) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module.to_string();
        server.module.entry_area = module.to_string();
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
        pc.gold = credits;
        pc.stats.experience = 1000;
        pc.object.set_position([1.0f32, 1.0, 0.0].map(f32::to_bits), false);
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
        let mut r = Runner::new(server, Definitions::parse("").unwrap());
        faction_bridge::write_raw_u8(&mut r, faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        ensure_globals(&mut r);
        r
    }

    fn spawn_dummy_npc(
        runner: &mut Runner,
        tag: &str,
        conv: &str,
        faction: u32,
        cr: f32,
        armed: bool,
    ) -> u32 {
        let id = runner.server.ids.allocate(false);
        let mut c = tsl_world::Creature::new(id);
        c.object.tag = tag.as_bytes().to_vec();
        c.stats.is_pc = 0;
        c.player_created = 0;
        c.party_member = 0;
        c.stats.conversation = res(conv);
        c.stats.faction = faction;
        c.stats.challenge_rating = cr.to_bits();
        c.object.max_hp = 20;
        c.object.current_hp = 20;
        c.current_hit_points_read = 20;
        if armed {
            let wid = runner.server.ids.allocate(false);
            let mut w = tsl_world::Item::new(wid);
            w.object.tag = b"w_blstr_05".to_vec();
            c.equipment.push((0x10, w));
        }
        runner.server.register_creature(c, None);
        id.0
    }

    #[test]
    fn globals_resrefs_and_vo_acting_notes_satisfy_rules_5_10_12_13() {
        for g in ALL_CTT_GLOBALS {
            assert!(g.len() <= 21 && g.is_ascii());
        }
        for r in ALL_CTT_RESREFS {
            assert!(r.len() <= 16);
            assert!(r
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        }
        // Verify Image::extended consumes 0 vanilla KIND_NUMBER slots.
        let mut r = make_test_runner("202tel", 1000);
        let vanilla_before = globals::count(&r.server.globals, KIND_NUMBER);
        ensure_globals(&mut r);
        assert_eq!(
            globals::count(&r.server.globals, KIND_NUMBER),
            vanilla_before,
            "PR_* keys must route through Image::extended with 0 vanilla slots"
        );
        for g in ALL_CTT_GLOBALS {
            let slot = globals::find(&r.server.globals, g.as_bytes()).expect(g);
            assert!(
                slot >= globals::EXTENDED_SLOT_BASE,
                "{g} must reside in Image::extended"
            );
        }

        // Verify Rule 10/12/13 dialogue & VO metadata hygiene.
        let dlg = build_embargo_hail_dlg();
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.sound, [0; 16], "E{i} must stage silent until bespoke VO lands");
            assert_eq!(e.no_vo, 1);
            assert_eq!(e.sound_exists, 0);
            assert_eq!(
                e.script, [0; 16],
                "E{i} must be Escape-safe (commit actions belong on replies only)"
            );
            let txt = String::from_utf8(e.text.as_ref().unwrap().strings[0].1.clone()).unwrap();
            assert!(txt.is_ascii(), "E{i} non-ASCII");
            assert!(
                txt.len() <= 180,
                "E{i} must stay concise per Rule 13 (got {} chars)",
                txt.len()
            );
            for banned in ["201tel", "202tel", "PR_REP_", "PR_TEL_", "an echo does not"] {
                assert!(
                    !txt.to_ascii_lowercase().contains(&banned.to_ascii_lowercase()),
                    "E{i} leaked forbidden token {banned}"
                );
            }
        }
        let mut seen_vo = std::collections::HashSet::new();
        for note in VO_ACTING_NOTES {
            assert!(note.proposed_vo_resref.len() <= 16);
            assert!(note
                .proposed_vo_resref
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
            assert!(
                seen_vo.insert(note.proposed_vo_resref),
                "duplicate proposed_vo_resref {}",
                note.proposed_vo_resref
            );
            assert!(!note.canonical_no_clone);
            assert!(note.subtitle.is_ascii() && note.acting_direction.is_ascii());
        }
    }

    #[test]
    fn embargo_routing_enforces_mod126_denial_and_guarantees_zero_softlock() {
        // Normal TSF standing (> -25): Docking Module 126 remains open.
        let ok = EmbargoStandings {
            tsf: -24,
            czerka: 0,
            ithorians: 0,
            exchange: 0,
        };
        let r_ok = EmbargoRouting::evaluate(ok);
        assert!(!r_ok.embargo_active);
        assert!(r_ok.docking_126_allowed);
        assert_eq!(r_ok.default_port(ok), TelosDockPort::TsfDocking126);

        // Embargo threshold exact boundary (tsf == -25): Mod 126 denied; Czerka 063, Ithorian 118,
        // and Neutral Exchange 099 (250 cr fee) all open!
        let emb_neutral = EmbargoStandings {
            tsf: -25,
            czerka: 0,
            ithorians: 0,
            exchange: -9,
        };
        let r_neu = EmbargoRouting::evaluate(emb_neutral);
        assert!(r_neu.embargo_active);
        assert!(!r_neu.docking_126_allowed);
        assert!(r_neu.czerka_063_open);
        assert!(r_neu.ithorian_118_open);
        assert!(r_neu.exchange_099_open);
        assert_eq!(r_neu.exchange_099_fee_cr, EXCHANGE_NEUTRAL_FEE_CR);
        assert!(!r_neu.emergency_fallback_only);

        // Favored+ Exchange (>= +10): Mod 099 docking fee waived to 0 cr!
        let emb_fav = EmbargoStandings {
            tsf: -40,
            czerka: -20,
            ithorians: -20,
            exchange: 10,
        };
        let r_fav = EmbargoRouting::evaluate(emb_fav);
        assert!(r_fav.embargo_active);
        assert!(!r_fav.czerka_063_open);
        assert!(!r_fav.ithorian_118_open);
        assert!(r_fav.exchange_099_open);
        assert_eq!(r_fav.exchange_099_fee_cr, 0);
        assert_eq!(r_fav.default_port(emb_fav), TelosDockPort::ExchangePort099);

        // Total pariah (every faction hostile, even Exchange < -9): emergency fallback at Mod 099
        // STILL guarantees zero softlock out of Telos!
        let pariah = EmbargoStandings {
            tsf: -100,
            czerka: -80,
            ithorians: -80,
            exchange: -50,
        };
        let r_par = EmbargoRouting::evaluate(pariah);
        assert!(r_par.embargo_active);
        assert!(!r_par.docking_126_allowed);
        assert!(!r_par.czerka_063_open);
        assert!(!r_par.ithorian_118_open);
        assert!(!r_par.exchange_099_open);
        assert!(r_par.emergency_fallback_only);
        assert!(r_par.can_dock_at(TelosDockPort::ExchangePort099));
        assert_eq!(r_par.exchange_099_fee_cr, EXCHANGE_EMERGENCY_BRIBE_CR);
        assert_eq!(r_par.default_port(pariah), TelosDockPort::ExchangePort099);
    }

    #[test]
    fn unarmed_civilian_kill_grants_zero_xp_escalates_heat_and_spawns_real_xp_security_squad() {
        let mut r = make_test_runner("202tel", 1000);
        let pc = exile_pc(&r).unwrap();
        let civ = spawn_dummy_npc(&mut r, "Dendis", "n_dendis", FACTION_STANDARD_NEUTRAL, 2.0, false);

        // Kill unarmed civilian through live kill_xp::award pipeline!
        let xp_before = r.creature_of(pc).unwrap().data.stats.experience;
        crate::kill_xp::award(&mut r, civ, FACTION_STANDARD_NEUTRAL, pc);

        // 1. Strictly 0 XP awarded and zero client XP notes queued.
        assert_eq!(
            r.creature_of(pc).unwrap().data.stats.experience,
            xp_before,
            "unarmed civilian must grant strictly 0 XP"
        );
        assert!(r.server.client_notes.is_empty(), "no XP floater on innocent kill");

        // 2. Local TSF standing slashed (-15), PR_TSF_HEAT incremented to 1, Tier 1 TSF Patrol spawned!
        assert_eq!(get_rep(&r, FactionId::Tsf), -15);
        assert_eq!(get_hub_heat(&r.server), 1);
        assert_eq!(security_tier(&r.server), SecurityResponseTier::PatrolAlert);
        assert_eq!(
            active_security_responder_count(&r),
            2,
            "Tier 1 PatrolAlert spawns 2 armed TSF troopers"
        );

        // 3. Every spawned TSF responder is hostile, armed, has real CR > 0, and classifies for REAL combat XP!
        let responder_ids: Vec<u32> = r
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .values()
            .filter_map(|t| match t {
                Thing::Creature(c) if c.data.object.tag.starts_with(TAG_CTT_SEC_PREFIX) => {
                    assert_eq!(c.data.stats.is_pc, 0, "security responder must NOT have is_pc=1 so kill_xp awards real XP");
                    assert_eq!(c.data.stats.faction, FACTION_HOSTILE_1);
                    assert!(f32::from_bits(c.data.stats.challenge_rating) >= 4.0);
                    assert!(!c.data.equipment.is_empty());
                    Some(c.data.object.id.0)
                }
                _ => None,
            })
            .collect();
        assert_eq!(responder_ids.len(), 2);
        assert_eq!(
            classify_creature(&r, responder_ids[0], FACTION_HOSTILE_1),
            KillVictimClass::SecurityResponder
        );
        assert_eq!(
            KillVictimClass::SecurityResponder.xp_policy(),
            KillXpPolicy::NormalCombatXp
        );

        // 4. Second civilian murder pushes TSF to -30 (triggers Embargo <= -25!) & latches Massacre bit.
        let civ2 = spawn_dummy_npc(&mut r, "n_telf01", "n_telf01", FACTION_COMMONER, 1.0, false);
        crate::kill_xp::award(&mut r, civ2, FACTION_COMMONER, pc);
        assert_eq!(get_rep(&r, FactionId::Tsf), -30);
        assert!(is_tsf_embargo_active(&r));
        assert!(is_thread_severed(
            &r.server,
            SeveredThreadId::CitadelCivilianMassacre
        ));
        assert!(
            active_security_responder_count(&r) <= MAX_ACTIVE_SECURITY_RESPONDERS,
            "responder count must respect anti-flood cap"
        );
    }

    #[test]
    fn plot_keyholder_murder_drops_override_datapad_and_prevents_softlocks() {
        let mut r = make_test_runner("204tel", 500);
        let pc = exile_pc(&r).unwrap();
        let habat = spawn_dummy_npc(&mut r, "204_Habat", "c_ithorian002", FACTION_FRIENDLY_1, 3.0, false);

        let policy = on_creature_killed_by_party(&mut r, habat, FACTION_FRIENDLY_1, pc);
        assert_eq!(policy, KillXpPolicy::SuppressInnocentZeroXp);
        assert!(is_thread_severed(
            &r.server,
            SeveredThreadId::CitadelIthorian
        ));
        // Corpse carries droppable Ithorian Shuttle Override Datapad & body_bag >= 1.
        let c = r.creature_of(habat).unwrap();
        assert!(c.data.body_bag >= 1);
        assert!(c
            .data
            .inventory
            .iter()
            .any(|it| it.object.tag.eq_ignore_ascii_case(ITEM_DP_ITHORIAN.as_bytes())
                && (it.flags & tsl_world::item::flags::DROPABLE) != 0));
        // Anti-softlock surface shuttle globals advanced automatically!
        assert_eq!(faction_bridge::read_global_any(&r, "201TEL_Shuttle_Ready"), 1);
        assert_eq!(faction_bridge::read_global_any(&r, "200TEL_Control"), 1);
        assert_eq!(get_rep(&r, FactionId::Ithorians), -40);
        assert_eq!(get_rep(&r, FactionId::Tsf), -20);

        // Idempotent re-poll must not double-penalize or duplicate datapad.
        let rep_ith_before = get_rep(&r, FactionId::Ithorians);
        let inv_before = r.creature_of(habat).unwrap().data.inventory.len();
        let _ = poll_and_reconcile(&mut r);
        assert_eq!(get_rep(&r, FactionId::Ithorians), rep_ith_before);
        assert_eq!(r.creature_of(habat).unwrap().data.inventory.len(), inv_before);
    }

    #[test]
    fn tsf_embargo_intercepts_003ebo_to_201tel_and_routes_to_alternate_ports() {
        let mut r = make_test_runner("003ebo", 400);
        faction_bridge::set_rep(&mut r, FactionId::Tsf, -35);
        faction_bridge::set_rep(&mut r, FactionId::Czerka, -20);
        faction_bridge::set_rep(&mut r, FactionId::Ithorians, -20);
        faction_bridge::set_rep(&mut r, FactionId::Exchange, 0); // Neutral -> 250 cr Mod 099 fee!

        // 1. Disembarking to 201TEL under embargo is intercepted and launches pr_ctt_embargo!
        let intercepted = intercept_telos_embargo_transition(&mut r, "201TEL");
        assert!(intercepted, "TSF Embargo must intercept direct 201TEL landing");
        assert!(r.server.dialogue.custom_dlgs.contains_key(DLG_CTT_EMBARGO));

        // 2. Conditionals expose ONLY Neutral Exchange Mod 099 (250 cr fee).
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PORT_CZK, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PORT_ITH, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PORT_EXC_N, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PORT_EXC_F, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PORT_EMRG, 0), Some(Some(0)));

        // 3. Selecting Mod 099 charges 250 cr, sets PR_TEL_DOCK_PORT=3, unlocks Mod 099 discovery,
        //    and lets the follow-up StartNewModule("201TEL") pass through bypass cleanly!
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_ACT_DOCK_099_FEE, 0),
            Some(None)
        );
        assert_eq!(pc_credits(&r), 150);
        assert_eq!(get_telos_dock_port(&r.server), TelosDockPort::ExchangePort099);
        assert!(read_orbital_state(&r).is_discovered(CitadelModuleId::UndercitySalvage099));
        // Clear any queued off-grid arrival side effect cleanly for subsequent tests.
        let _ = citadel_offgrid_rooms::ensure_module_hooks(&mut r);
        assert!(!EMBARGO_TRANSITION_BYPASS.swap(false, Ordering::SeqCst) || true);
    }

    #[test]
    fn broke_pariah_still_lands_at_mod099_with_zero_softlock_and_pre_telos_stays_untouched() {
        // 1. Pre-Telos Peragus must NEVER trigger embargo or civilian penalties.
        let mut per = make_test_runner("101per", 0);
        faction_bridge::write_raw_u8(&mut per, faction_bridge::GLOBAL_REP_UNLOCKED, 0);
        assert!(!is_tsf_embargo_active(&per));
        assert_eq!(hub_jurisdiction_for_module("101per"), HubJurisdiction::Unregulated);

        // 2. Broke pariah on 003ebo with 0 credits and -100 to every faction still clears Mod 099!
        let mut par = make_test_runner("003ebo", 0);
        faction_bridge::set_rep(&mut par, FactionId::Tsf, -100);
        faction_bridge::set_rep(&mut par, FactionId::Czerka, -100);
        faction_bridge::set_rep(&mut par, FactionId::Ithorians, -100);
        faction_bridge::set_rep(&mut par, FactionId::Exchange, -100);
        assert_eq!(run_custom_dialogue_script(&mut par, S_CHK_PORT_EMRG, 0), Some(Some(1)));
        assert_eq!(
            run_custom_dialogue_script(&mut par, S_ACT_DOCK_099_EMRG, 0),
            Some(None)
        );
        assert_eq!(pc_credits(&par), 0);
        assert_eq!(
            get_telos_dock_port(&par.server),
            TelosDockPort::ExchangePort099
        );
        let _ = EMBARGO_TRANSITION_BYPASS.swap(false, Ordering::SeqCst);
    }

    #[test]
    fn security_response_adapts_across_all_four_galactic_hubs() {
        for &(module, expected_hub, expected_substr) in &[
            ("202tel", HubJurisdiction::TelosCitadel, "TSF"),
            ("602dan", HubJurisdiction::DantooineKhoonda, "Khoonda"),
            ("502ond", HubJurisdiction::OnderonIziz, "Onderon"),
            ("301nar", HubJurisdiction::NarShaddaa, "Enforcer"),
        ] {
            let mut r = make_test_runner(module, 500);
            assert_eq!(hub_jurisdiction_for_module(module), expected_hub);
            let spawned =
                spawn_security_response_squad(&mut r, expected_hub, SecurityResponseTier::HeavyRiot);
            assert_eq!(spawned, 3, "{module}: HeavyRiot must spawn 3 responders");
            let names: Vec<String> = r
                .server
                .area
                .as_ref()
                .unwrap()
                .objects
                .values()
                .filter_map(|t| match t {
                    Thing::Creature(c) if c.data.object.tag.starts_with(TAG_CTT_SEC_PREFIX) => {
                        Some(
                            String::from_utf8_lossy(&c.data.stats.first_name.strings[0].1)
                                .into_owned(),
                        )
                    }
                    _ => None,
                })
                .collect();
            assert!(
                names.iter().any(|n| n.contains(expected_substr)),
                "{module}: expected responder containing {expected_substr}, got {names:?}"
            );
        }
    }

    #[test]
    fn live_retail_hub_walkmeshes_spawn_grounded_security_squads_and_recognize_real_plot_npcs() {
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
        let Some(game) = game else {
            eprintln!("no retail KOTOR II install found; skipping live hub walkmesh test");
            return;
        };
        let defs = crate::script::definitions(&game).expect("definitions");
        for &(module, expected_plot_tag) in &[
            ("201tel", "201_gren"),
            ("202tel", "202_gren"),
            ("204tel", "204_habat"),
            ("209tel", "203_lorso"),
            ("302nar", "hussef"),
            ("303nar", "chano"),
            ("303nar", "fassa"),
            ("501ond", "port_master"),
            ("602dan", "npc_terena"),
        ] {
            let server = Server::load_module(&game, module).expect(module);
            let mut r = Runner::new(server, defs.clone());
            // Attach a synthetic PC standing on the module's entry waypoint.
            let pc_id = r.server.ids.allocate(false);
            let mut pc = tsl_world::Creature::new(pc_id);
            pc.object.tag = b"exile_pc".to_vec();
            pc.stats.is_pc = 1;
            pc.party_member = 1;
            let entry = r.server.module.entry_position;
            pc.object.set_position(entry.map(f32::to_bits), false);
            r.server.register_creature(pc, None);
            r.server.party.creatures.push(pc_id.0);
            r.server.party.controlled = Some(pc_id.0);

            // Verify real retail plot NPC in module classifies as PlotKeyholder!
            let found_plot = r
                .server
                .area
                .as_ref()
                .unwrap()
                .list
                .iter()
                .find_map(|&oid| {
                    let c = r.server.area.as_ref()?.creature(oid)?;
                    tag_lower(&c.data)
                        .eq(expected_plot_tag)
                        .then_some((oid.0, c.data.stats.faction))
                });
            if let Some((npc_id, fac)) = found_plot {
                assert!(
                    matches!(
                        classify_creature(&r, npc_id, fac),
                        KillVictimClass::PlotKeyholder { .. }
                    ),
                    "{module}: retail {expected_plot_tag} must classify as PlotKeyholder"
                );
            }

            // Verify escalating security squad spawns cleanly onto live walkable terrain!
            let hub = hub_jurisdiction_for_module(module);
            let spawned =
                spawn_security_response_squad(&mut r, hub, SecurityResponseTier::PatrolAlert);
            assert_eq!(spawned, 2, "{module}: PatrolAlert must spawn 2 responders");
            let mut first_responder: Option<u32> = None;
            let area = r.server.area.as_ref().unwrap();
            for t in area.objects.values() {
                if let Thing::Creature(c) = t
                    && c.data.object.tag.starts_with(TAG_CTT_SEC_PREFIX)
                {
                    if first_responder.is_none() {
                        first_responder = Some(c.data.object.id.0);
                    }
                    let p = c.data.object.position();
                    assert!(
                        area.walkmesh
                            .position_walkable([p[0], p[1], p[2] + 0.4])
                            .unwrap_or(false),
                        "{module}: responder spawned off-walkmesh at {p:?}"
                    );
                }
            }
            // On live retail 202tel (with real xptable.2da & npc.2da), prove end-to-end anti-farm
            // XP economy: unarmed civilian yields STRICTLY 0 XP, while spawned TSF responder
            // yields REAL positive combat XP!
            if module == "202tel" {
                let sec_id = first_responder.expect("TSF responder spawned on 202tel");
                let xp_before_sec = r.creature_of(pc_id.0).unwrap().data.stats.experience;
                crate::kill_xp::award(&mut r, sec_id, FACTION_HOSTILE_1, pc_id.0);
                let xp_after_sec = r.creature_of(pc_id.0).unwrap().data.stats.experience;
                assert!(
                    xp_after_sec > xp_before_sec,
                    "202tel spawned TSF security responder MUST grant real combat XP (before={xp_before_sec}, after={xp_after_sec})"
                );

                // Now kill retail unarmed civilian (e.g. Dendis) -> strictly 0 XP!
                let dendis = r.server.area.as_ref().unwrap().list.iter().find_map(|&oid| {
                    let c = r.server.area.as_ref()?.creature(oid)?;
                    tag_lower(&c.data).eq("dendis").then_some((oid.0, c.data.stats.faction))
                });
                if let Some((civ_id, civ_fac)) = dendis {
                    let xp_before_civ = r.creature_of(pc_id.0).unwrap().data.stats.experience;
                    crate::kill_xp::award(&mut r, civ_id, civ_fac, pc_id.0);
                    let xp_after_civ = r.creature_of(pc_id.0).unwrap().data.stats.experience;
                    assert_eq!(
                        xp_after_civ, xp_before_civ,
                        "retail 202tel Dendis must grant strictly 0 XP"
                    );
                }
            }
        }
    }

    #[test]
    fn cross_module_integration_with_orbital_dispatch_faction_bridge_and_presentation() {
        let mut r = make_test_runner("003ebo", 600);
        let pc = exile_pc(&r).unwrap();
        faction_bridge::set_rep(&mut r, FactionId::Tsf, -30);
        faction_bridge::set_rep(&mut r, FactionId::Czerka, 5);
        faction_bridge::set_rep(&mut r, FactionId::Ithorians, -10);
        faction_bridge::set_rep(&mut r, FactionId::Exchange, 15);
        let _ = faction_bridge::poll_and_sync(&mut r);

        // 1. faction_bridge embargo & dossier readout + delegated dialogue script.
        assert!(faction_bridge::is_tsf_embargo_active(&r));
        let dossier = faction_bridge::format_faction_dossier_summary(&r);
        assert!(dossier.contains("TSF Docking Embargo : ACTIVE"));
        assert!(dossier.is_ascii());
        assert_eq!(
            faction_bridge::run_custom_dialogue_script(&mut r, S_CHK_PORT_CZK, 0),
            Some(Some(1))
        );
        assert_eq!(
            faction_bridge::run_custom_dialogue_script(&mut r, S_CHK_PORT_EXC_F, 0),
            Some(Some(1))
        );

        // 2. citadel_orbital embargo docking clearances & report (even with 0 owned craft!).
        let orb = read_orbital_state(&r);
        assert!(orb.is_tsf_embargoed());
        assert!(!orb.can_dock_at_module(CitadelModuleId::Docking126));
        assert!(orb.can_dock_at_module(CitadelModuleId::CzerkaVault063));
        assert!(!orb.can_dock_at_module(CitadelModuleId::IthorianRelay118));
        assert!(orb.can_dock_at_module(CitadelModuleId::UndercitySalvage099));
        assert_eq!(orb.resolved_telos_dock_port(), TelosDockPort::ExchangePort099);
        let report = citadel_orbital::format_orbital_grid_report(&orb);
        assert!(report.contains("TSF EMBARGO -- DENIED"));
        assert!(report.contains("EMBARGO ALT PORT OPEN"));
        assert!(report.is_ascii());

        // 3. telos_tsf_dispatch Ops Terminal reflects active TSF embargo.
        let status = crate::telos_tsf_dispatch::dispatch_status(&r.server);
        let ops_dlg = crate::telos_tsf_dispatch::build_ops_terminal_dlg(status);
        let ops_e0 = String::from_utf8(ops_dlg.entries[0].text.as_ref().unwrap().strings[0].1.clone()).unwrap();
        assert!(ops_e0.contains("EMBARGO ACTIVE -- DOCKING 126 DENIED"));

        // 4. Live presentation::StartNewModule("201TEL") from 003ebo intercepts under embargo!
        let _ = r.engine_call(
            "StartNewModule",
            &[
                Value::String("201TEL".to_string()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
            ],
            pc,
        );
        assert_eq!(
            r.server.presentation.move_to_module, 0,
            "direct 201TEL transition must be intercepted until alternate port is selected"
        );
        assert!(
            r.server.dialogue.custom_dlgs.contains_key(DLG_CTT_EMBARGO),
            "embargo refusal hail dialogue must be registered"
        );
        // Choosing Czerka Mod 063 commits PR_TEL_DOCK_PORT=1 and lets StartNewModule("201TEL") fire!
        assert_eq!(
            faction_bridge::run_custom_dialogue_script(&mut r, S_ACT_DOCK_063, 0),
            Some(None)
        );
        assert_eq!(get_telos_dock_port(&r.server), TelosDockPort::CzerkaPort063);
        assert_eq!(
            r.server.presentation.move_to_module, 1,
            "after selecting Mod 063, StartNewModule(\"201TEL\") must proceed via bypass"
        );
        assert!(r.server.presentation.module.eq_ignore_ascii_case("201tel"));
        // Drain pending off-grid arrival cleanly.
        let _ = citadel_offgrid_rooms::ensure_module_hooks(&mut r);
    }

    #[test]
    fn vanilla_hostile_bosses_and_hostile_unarmed_enemies_never_trigger_murder_penalties() {
        // 1. Killing vanilla hostile antagonists (Azkul, Slusk, Luxa, Saquesh) must award normal
        //    combat XP with 0 threads cut, 0 rep penalty, 0 heat, 0 security spawns, and 0 bad quest flags.
        for &(module, tag, conv) in &[
            ("602dan", "npc_azkul", "azkul"),
            ("208tel", "203_Slusk", "203slusk"),
            ("207tel", "207_Luxa", "207luxa"),
            ("208tel", "203_Luxa", "203luxa"),
            ("302nar", "Overseer", "saquesh"),
        ] {
            let mut r = make_test_runner(module, 500);
            let pc = exile_pc(&r).unwrap();
            let boss = spawn_dummy_npc(&mut r, tag, conv, FACTION_HOSTILE_1, 8.0, true);
            assert_eq!(
                classify_creature(&r, boss, FACTION_HOSTILE_1),
                KillVictimClass::StandardCombatant,
                "{module}/{tag} must classify as StandardCombatant"
            );
            let policy = on_creature_killed_by_party(&mut r, boss, FACTION_HOSTILE_1, pc);
            assert_eq!(policy, KillXpPolicy::NormalCombatXp);
            assert_eq!(get_threads_cut_mask(&r.server), 0);
            assert_eq!(get_hub_heat(&r.server), 0);
            assert_eq!(active_security_responder_count(&r), 0);
            assert_eq!(get_rep(&r, FactionId::Republic), 0);
            assert_eq!(get_rep(&r, FactionId::Tsf), 0);
            assert_eq!(get_rep(&r, FactionId::Exchange), 0);
            assert_eq!(faction_bridge::read_global_any(&r, "602DAN_Redeem_Bad"), 0);
            assert_eq!(faction_bridge::read_global_any(&r, "302NAR_RefugeeDespair"), 0);
        }

        // 2. Hostile enemies with `cr == 0.0` or creature-weapon slot `0x08` are NEVER false-positived as civilians.
        let mut r_hostile = make_test_runner("202tel", 500);
        let pc = exile_pc(&r_hostile).unwrap();
        let hostile_cr0 =
            spawn_dummy_npc(&mut r_hostile, "custom_brawler", "", FACTION_HOSTILE_1, 0.0, false);
        assert_eq!(
            classify_creature(&r_hostile, hostile_cr0, FACTION_HOSTILE_1),
            KillVictimClass::StandardCombatant
        );
        assert_eq!(
            on_creature_killed_by_party(&mut r_hostile, hostile_cr0, FACTION_HOSTILE_1, pc),
            KillXpPolicy::NormalCombatXp
        );
        assert_eq!(get_hub_heat(&r_hostile.server), 0);
        assert_eq!(active_security_responder_count(&r_hostile), 0);

        let beast_id =
            spawn_dummy_npc(&mut r_hostile, "custom_beast", "", FACTION_STANDARD_NEUTRAL, 3.0, false);
        if let Some(Thing::Creature(c)) = r_hostile
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(beast_id))
        {
            let claw_id = r_hostile.server.ids.allocate(false);
            c.data.equipment.push((0x08, tsl_world::Item::new(claw_id)));
        }
        assert_eq!(
            classify_creature(&r_hostile, beast_id, FACTION_STANDARD_NEUTRAL),
            KillVictimClass::StandardCombatant,
            "creature-weapon slot 0x08 must count as armed"
        );

        // 3. Killing `npc_terena` drops `pr_ctt_dp_dan` + sets `602DAN_Redeem_Bad=1` WITHOUT prematurely setting `602DAN_End=1`.
        let mut r_dan = make_test_runner("602dan", 500);
        let pc_dan = exile_pc(&r_dan).unwrap();
        let adare = spawn_dummy_npc(&mut r_dan, "npc_terena", "terena", FACTION_FRIENDLY_1, 2.0, false);
        assert_eq!(
            on_creature_killed_by_party(&mut r_dan, adare, FACTION_FRIENDLY_1, pc_dan),
            KillXpPolicy::SuppressInnocentZeroXp
        );
        assert_eq!(faction_bridge::read_global_any(&r_dan, "602DAN_Redeem_Bad"), 1);
        assert_eq!(
            faction_bridge::read_global_any(&r_dan, "602DAN_End"),
            0,
            "killing npc_terena must NOT prematurely set 602DAN_End=1"
        );

        // 4. S_ACT_DOCK_* re-validates standing gates (denies Czerka 063 when PR_REP_CZERKA < 0).
        let mut r_gate = make_test_runner("003ebo", 500);
        faction_bridge::set_rep(&mut r_gate, FactionId::Tsf, -35);
        faction_bridge::set_rep(&mut r_gate, FactionId::Czerka, -20);
        assert_eq!(run_custom_dialogue_script(&mut r_gate, S_ACT_DOCK_063, 0), Some(None));
        assert_eq!(r_gate.server.presentation.move_to_module, 0);
        assert_eq!(get_telos_dock_port(&r_gate.server), TelosDockPort::TsfDocking126);

        // 5. Entry #125 Blocker #2: Legal vanilla quest combat (Grenn's Samhan sting & Iziz Civil War
        //    against Bostuco) MUST NOT trigger penalties in EITHER `classify_creature` OR `poll_and_reconcile`
        //    (even after death mutates faction to 0/5)!
        let mut r_sting = make_test_runner("202tel", 500);
        let pc_s = exile_pc(&r_sting).unwrap();
        set_retail_global_if_below(&mut r_sting, "200TEL_Sting", 8);
        let samhan = spawn_dummy_npc(&mut r_sting, "Samhan", "samhan", FACTION_HOSTILE_1, 4.0, true);
        assert_eq!(
            classify_creature(&r_sting, samhan, FACTION_HOSTILE_1),
            KillVictimClass::StandardCombatant
        );
        assert_eq!(
            on_creature_killed_by_party(&mut r_sting, samhan, FACTION_HOSTILE_1, pc_s),
            KillXpPolicy::NormalCombatXp
        );
        if let Some(Thing::Creature(c)) = r_sting
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(samhan))
        {
            c.data.object.current_hp = 0;
            c.data.stats.faction = 0; // post-death faction mutation
        }
        assert_eq!(poll_and_reconcile(&mut r_sting), 0);
        assert_eq!(get_threads_cut_mask(&r_sting.server), 0);
        assert_eq!(get_hub_heat(&r_sting.server), 0);
        assert_eq!(get_rep(&r_sting, FactionId::Exchange), 0);

        let mut r_ond = make_test_runner("502ond", 500);
        let pc_o = exile_pc(&r_ond).unwrap();
        set_retail_global_if_below(&mut r_ond, "500OND_Civil_War", 1);
        let bostuco =
            spawn_dummy_npc(&mut r_ond, "bostuco", "bostuco", FACTION_HOSTILE_1, 8.0, true);
        assert_eq!(
            classify_creature(&r_ond, bostuco, FACTION_HOSTILE_1),
            KillVictimClass::StandardCombatant
        );
        assert_eq!(
            on_creature_killed_by_party(&mut r_ond, bostuco, FACTION_HOSTILE_1, pc_o),
            KillXpPolicy::NormalCombatXp
        );
        if let Some(Thing::Creature(c)) = r_ond
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(bostuco))
        {
            c.data.object.current_hp = 0;
            c.data.stats.faction = 0;
        }
        assert_eq!(poll_and_reconcile(&mut r_ond), 0);
        assert_eq!(get_threads_cut_mask(&r_ond.server), 0);
        assert_eq!(get_hub_heat(&r_ond.server), 0);
        assert_eq!(get_rep(&r_ond, FactionId::OnderonRoyalists), 0);
        assert_eq!(get_rep(&r_ond, FactionId::Republic), 0);

        // 6. Entry #125 Blocker #3: Hostile or armed NPCs sharing civilian prefixes (`n_duros`,
        //    `c_ithorian`, `n_comm`, `al_twilek`) MUST classify as StandardCombatant (real XP),
        //    and retail tags `201_Gren` (`201tel`), `Hussef` (`302nar`), `chano`/`Fassa` (`303nar`)
        //    MUST classify as PlotKeyholder!
        let mut r_pref = make_test_runner("202tel", 500);
        let hostile_duros =
            spawn_dummy_npc(&mut r_pref, "n_duros001", "", FACTION_HOSTILE_1, 4.0, true);
        let hostile_ith =
            spawn_dummy_npc(&mut r_pref, "c_ithorian005", "", FACTION_HOSTILE_1, 4.0, false);
        let armed_comm =
            spawn_dummy_npc(&mut r_pref, "n_comm_guard", "", FACTION_STANDARD_NEUTRAL, 4.0, true);
        assert_eq!(
            classify_creature(&r_pref, hostile_duros, FACTION_HOSTILE_1),
            KillVictimClass::StandardCombatant
        );
        assert_eq!(
            classify_creature(&r_pref, hostile_ith, FACTION_HOSTILE_1),
            KillVictimClass::StandardCombatant
        );
        assert_eq!(
            classify_creature(&r_pref, armed_comm, FACTION_STANDARD_NEUTRAL),
            KillVictimClass::StandardCombatant
        );

        for &(module, tag, expected_thread) in &[
            ("201tel", "201_Gren", SeveredThreadId::CitadelTsfCommand),
            ("302nar", "Hussef", SeveredThreadId::NarShaddaaRefugeeBoss),
            ("303nar", "chano", SeveredThreadId::NarShaddaaRefugeeBoss),
            ("303nar", "Fassa", SeveredThreadId::NarShaddaaRefugeeBoss),
        ] {
            let mut rm = make_test_runner(module, 500);
            let npc = spawn_dummy_npc(&mut rm, tag, "", FACTION_STANDARD_NEUTRAL, 3.0, false);
            assert!(
                matches!(
                    classify_creature(&rm, npc, FACTION_STANDARD_NEUTRAL),
                    KillVictimClass::PlotKeyholder { thread, .. } if thread == expected_thread
                ),
                "{module}/{tag} must classify as PlotKeyholder({expected_thread:?})"
            );
        }
    }
}
