//! Project Redemption -- G0-T0 Shadow Network Command Console (`003ebo`, `pr_goto_net`)
//! and Force Sight "Resonance of Events" Active Cascade Engine (`tsl-sim`).
//!
//! Structured cleanly per Entry #107 along two decoupled boundaries:
//! 1. [`core`] -- Pure, engine-portable cascade gate evaluator, Force Sight origin helper,
//!    Macro-Echo & Oppose-the-Force commit predicates, and Wave 6/7 Planetary Resonance
//!    Ripple solver (`TsfEmbargoNarShaddaa`, `TsfEmbargoOnderon`, `SeveredThreadsDantooine`,
//!    `SeveredThreadsKorriban`, `OpposeForceCascadeReflection`) with zero KOTOR II ResRefs
//!    or `tsl-sim` globals.
//! 2. Simulation Adapter -- Wires [`core`] into `tsl-sim` without modifying retail files,
//!    touching `echo_map.rs`, or allocating new `GLOBALVARS.res` slots:
//!    - **G0-T0 Shadow Network Command Console (`003ebo`, `pr_goto_net`):** Strictly locked
//!      until G0-T0 is recruited (`faction_bridge::is_goto_unlocked`), exposing 6 covert
//!      cross-planet Shadow Directives (`PR_G0T0_DIR_MASK`), Wave 5 frozen Macro-Echo beats
//!      (`E11`/`E12`), and Wave 7 Embargo, Severed-Threads, and alignment-orthogonal
//!      `[Oppose the Force]` beats (`E13..E15`, `WAVE7_RESONANCE_VO_NOTES`).
//!    - **Force Sight Active Cascade Engine (`PR_RES_EXEC_A/B`):** Consumes early Tank Golem
//!      (`PR_TEL_GOLEM_FSIGHT`) or Visas/Kreia (`PR_FORCE_SIGHT`) sight, aligns 1:1 with the
//!      12 canonical `ResonanceId` bits (`PR_RESONANCE_A` `0..=7`, `PR_RESONANCE_B` `0..=3`),
//!      and tracks Wave 6/7 planetary ripples idempotently in the 4 spare upper bits of
//!      `PR_RES_EXEC_B` (`bits 4..=7`, leaving `PR_RESONANCE_B` and `telos_palindrome`'s
//!      `& 0x0F` count 100% untouched) while reading `PR_THREADS_CUT`, `PR_TSF_HEAT`,
//!      `PR_TEL_DOCK_PORT`, and `PR_OPPOSE_FORCE` strictly read-only.
//!
//! All `GLOBALVARS.res` identifiers are compile-time verified `<= 21` ASCII bytes, all custom
//! ResRefs/tags/scripts/VO notes are compile-time verified `<= 16` lowercase ASCII bytes, and
//! all player-visible prose is strictly pure 7-bit ASCII (Rules 5, 8, 9, 10, 12 & 13).

use std::f32::consts::FRAC_PI_2;

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::vm::Value;
use tsl_world::object::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::citadel_orbital::{GLOBAL_CIT_PROSP, adjust_pc_credits, pc_credits};
use crate::disturbances::{
    EchoPolarity, GLOBAL_DISTURB_106PER, GLOBAL_FORCE_SIGHT, PLANET_CITADEL, PLANET_DANTOOINE,
    PLANET_DXUN, PLANET_KORRIBAN, PLANET_MALACHOR_V, PLANET_NAR_SHADDAA, PLANET_ONDERON,
    PLANET_PERAGUS, PLANET_TELOS, STATE_COMBAT_DEFEATED, exile_pc, has_force_sight,
};
use crate::faction_bridge::{
    self, COURT_PENDING, FactionId, FactionStanding, GLOBAL_GOTO_UNLOCKED,
    GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, GLOBAL_TEL_COURT_RULING,
    GOTO_ASCENDANT_MIN, TIER_FAVORED_MIN, TIER_HOSTILE_MAX, TIER_TRUSTED_MIN,
    UNLOCK_TIER_FAVORED_CONTENT, UNLOCK_TIER_TRUSTED_CONTENT,
};
use crate::phase_a::active_module_lower;
use crate::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_HUTT, GLOBAL_ECON_MANDO, GLOBAL_ECON_REPUBLIC,
    GLOBAL_REP_STABILITY,
};
use crate::script::Runner;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// =================================================================================================
// 0. Generic Engine-Portable Core (Entry #107 -- Zero KOTOR II ResRefs or Globals)
// =================================================================================================

pub mod core {
    /// Signed standing at or below which Citadel TSF enforces a Docking Module 126 Embargo.
    pub const TSF_EMBARGO_REP_THRESHOLD: i8 = -25;
    /// Hub security heat threshold at or above which embargo fallout reaches off-world ports.
    pub const TSF_HEAT_EMBARGO_MIN: u8 = 3;
    /// Minimum Exchange standing for friendly syndicate cover under a Citadel docking ban.
    pub const EMBARGO_EXCHANGE_COVER_MIN: i8 = 10;
    /// Minimum Hutt standing for friendly cartel cover under a Citadel docking ban.
    pub const EMBARGO_HUTT_COVER_MIN: i8 = 15;

    /// Spare upper bits of `PR_RES_EXEC_B` (`0x10..=0x80`) owned exclusively by `resonance_cascades`.
    /// Canonical `ResonanceId` 8..11 occupy `0x01..=0x08` (`& 0x0F`).
    pub const WAVE7_BIT_EMBARGO_NAR: u8 = 1 << 4;
    pub const WAVE7_BIT_EMBARGO_OND: u8 = 1 << 5;
    pub const WAVE7_BIT_THREADS_WOUND: u8 = 1 << 6;
    pub const WAVE7_BIT_OPPOSE_REFLECT: u8 = 1 << 7;

    /// Severed-thread bit positions mirrored from `cut_the_threads::core::SeveredThreadId`.
    pub const THREAD_BIT_DANTOOINE_KHOONDA: u8 = 1 << 6;
    pub const THREAD_BIT_CITADEL_MASSACRE: u8 = 1 << 7;

    /// How the player acquired Force Sight perception.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ForceSightOrigin {
        None,
        /// Awakened early during the Telos Military Sublevel Awakened Tank Golem encounter (`INT >= 16`).
        EarlyTankGolem,
        /// Learned through Visas Marr or Kreia (`PR_FORCE_SIGHT` / `SPELL_FORCE_SIGHT = 176`).
        VisasOrKreia,
        /// Both early awakening and formal Force Sight mastery recorded.
        Both,
    }

    impl ForceSightOrigin {
        pub const fn from_flags(early_awakened: bool, standard_learned: bool) -> Self {
            match (early_awakened, standard_learned) {
                (false, false) => Self::None,
                (true, false) => Self::EarlyTankGolem,
                (false, true) => Self::VisasOrKreia,
                (true, true) => Self::Both,
            }
        }

        #[inline]
        pub const fn is_active(self) -> bool {
            !matches!(self, Self::None)
        }
    }

    /// Activation state of a Resonance Cascade node or Wave 6/7 Planetary Ripple.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ResonanceStatus {
        /// Seed conditions are not yet met.
        Dormant,
        /// Seed met, but an unlock gate (Force Sight, shadow network, or cascade depth) remains pending.
        Sensed,
        /// Fully active and ready for simulation mutations & map visualization.
        Active,
    }

    /// Pure gate inputs for evaluating one canonical Resonance Cascade node.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CascadeGateInput {
        pub base_seed: bool,
        pub has_force_sight: bool,
        pub requires_network: bool,
        pub network_open: bool,
        pub network_score: i8,
        pub min_network_score: i8,
        pub other_active: usize,
        pub min_other_active: usize,
        pub already_executed: bool,
    }

    /// Pure evaluation result for one canonical Resonance Cascade node.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CascadeGateResult {
        pub status: ResonanceStatus,
        pub seed_met: bool,
        pub blocked_by_force_sight: bool,
        pub blocked_by_network: bool,
        pub executed: bool,
    }

    /// Evaluates one canonical Resonance Cascade node deterministically without engine state.
    pub const fn evaluate_cascade_gate(input: CascadeGateInput) -> CascadeGateResult {
        let seed_met =
            input.base_seed && (input.min_other_active == 0 || input.other_active >= 2);
        let cascade_ok = input.other_active >= input.min_other_active;
        let network_ok = !input.requires_network
            || (input.network_open && input.network_score >= input.min_network_score);
        let active = input.base_seed && cascade_ok && input.has_force_sight && network_ok;
        let status = if active {
            ResonanceStatus::Active
        } else if seed_met && input.has_force_sight {
            ResonanceStatus::Sensed
        } else {
            ResonanceStatus::Dormant
        };
        CascadeGateResult {
            status,
            seed_met,
            blocked_by_force_sight: seed_met && !input.has_force_sight,
            blocked_by_network: seed_met && input.requires_network && !network_ok,
            executed: input.already_executed,
        }
    }

    /// Pure predicate input for committing Macro-Echo Synthesis (`PR_CYCLE_MASK_A` bit 7).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct MacroEchoGateInput {
        pub exile_controlled: bool,
        pub has_force_sight: bool,
        pub already_synthesized: bool,
        pub effective_stat: u8,
        pub threshold: u8,
    }

    /// Returns `true` iff Macro-Echo Synthesis may be committed.
    pub const fn can_commit_macro_echo(input: MacroEchoGateInput) -> bool {
        input.exile_controlled
            && input.has_force_sight
            && !input.already_synthesized
            && input.effective_stat >= input.threshold
    }

    /// Pure predicate input for committing the alignment-orthogonal `[Oppose the Force]`
    /// cascade reflection (`PR_RES_EXEC_B` bit 7).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct OpposeReflectionGateInput {
        pub exile_controlled: bool,
        pub opposes_force: bool,
        pub already_reflected: bool,
    }

    /// Returns `true` iff the one-time alignment-orthogonal `[Oppose the Force]` reflection
    /// may be committed (strictly independent of Light, Dark, or Undivided alignment).
    pub const fn can_commit_oppose_reflection(input: OpposeReflectionGateInput) -> bool {
        input.exile_controlled && input.opposes_force && !input.already_reflected
    }

    /// The five Wave 6/7 Planetary Resonance Ripples driven by TSF Docking Embargo,
    /// Severed Threads (`PR_THREADS_CUT`), and alignment-orthogonal `PR_OPPOSE_FORCE`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    #[repr(u8)]
    pub enum Wave7RippleId {
        /// Citadel TSF Docking Embargo rippling into Nar Shaddaa Exchange/Hutt brokers.
        TsfEmbargoNarShaddaa = 0,
        /// Citadel TSF Docking Embargo rippling into Onderon Iziz customs & black-market brokers.
        TsfEmbargoOnderon = 1,
        /// Severed plot threads (`PR_THREADS_CUT`) rippling Force-wound fracture onto Dantooine.
        SeveredThreadsDantooine = 2,
        /// Severed plot threads (`PR_THREADS_CUT`) amplifying Valley tomb echoes on Korriban.
        SeveredThreadsKorriban = 3,
        /// Alignment-orthogonal `PR_OPPOSE_FORCE` refusal reading planetary cascades as leverage.
        OpposeForceCascadeReflection = 4,
    }

    impl Wave7RippleId {
        pub const fn exec_bit(self) -> u8 {
            match self {
                Self::TsfEmbargoNarShaddaa => WAVE7_BIT_EMBARGO_NAR,
                Self::TsfEmbargoOnderon => WAVE7_BIT_EMBARGO_OND,
                Self::SeveredThreadsDantooine | Self::SeveredThreadsKorriban => {
                    WAVE7_BIT_THREADS_WOUND
                }
                Self::OpposeForceCascadeReflection => WAVE7_BIT_OPPOSE_REFLECT,
            }
        }
    }

    /// How Nar Shaddaa underworld brokers respond when a Citadel TSF Docking Embargo ripples out.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum EmbargoBrokerStance {
        /// Exchange (`>= +10`) or Hutts (`>= +15`) extend cheap off-transponder salvage & cover.
        SmugglerCover,
        /// Unfriendly brokers exploit the Citadel lockout with surcharges and bounty scouts.
        SurchargeAndHunters,
    }

    impl EmbargoBrokerStance {
        pub const fn from_standings(exchange_rep: i8, hutt_rep: i8) -> Self {
            if exchange_rep >= EMBARGO_EXCHANGE_COVER_MIN || hutt_rep >= EMBARGO_HUTT_COVER_MIN {
                Self::SmugglerCover
            } else {
                Self::SurchargeAndHunters
            }
        }

        pub const fn label(self) -> &'static str {
            match self {
                Self::SmugglerCover => "Smuggler Cover",
                Self::SurchargeAndHunters => "Surcharge / Hunters",
            }
        }
    }

    /// Pure input snapshot for evaluating all 5 Wave 6/7 Planetary Resonance Ripples.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Wave7RippleInput {
        pub has_force_sight: bool,
        pub network_open: bool,
        pub tsf_rep: i8,
        pub exchange_rep: i8,
        pub hutt_rep: i8,
        pub threads_cut_mask: u8,
        pub tsf_heat: u8,
        pub telos_dock_port: u8,
        pub opposes_force: bool,
        pub exec_b_mask: u8,
        /// Player alignment (`0..=100`, strictly read-only telemetry; NEVER shifted by ripples).
        pub good_evil: u16,
    }

    /// Pure evaluated status of one Wave 6/7 Planetary Resonance Ripple.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Wave7RippleEval {
        pub id: Wave7RippleId,
        pub status: ResonanceStatus,
        pub exec_bit: u8,
        pub executed: bool,
        /// Escalation weight (`0` dormant, `1..=3` active severity).
        pub severity: u8,
        pub broker_stance: EmbargoBrokerStance,
        /// Hard alignment-orthogonality invariant: always `0` (zero LS/DS shift).
        pub alignment_delta: i8,
        /// Hard alignment-orthogonality invariant: always `0` (zero Purple center-pull).
        pub undivided_delta: u8,
    }

    /// Returns `true` when Citadel TSF Docking Embargo is genuinely active (`PR_REP_TSF <= -25`
    /// or off-grid alternate Telos docking port `PR_TEL_DOCK_PORT != 0`).
    ///
    /// Note: `PR_TSF_HEAT` is shared across all four hubs in `cut_the_threads.rs`, so hub heat
    /// alone NEVER fabricates a Citadel docking ban when `tsf_rep > -25` and `telos_dock_port == 0`;
    /// instead, `tsf_heat` scales embargo severity once an actual Citadel embargo is active.
    pub const fn is_embargo_ripple_active(tsf_rep: i8, telos_dock_port: u8) -> bool {
        tsf_rep <= TSF_EMBARGO_REP_THRESHOLD || telos_dock_port != 0
    }

    /// Counts distinct brutally severed plot threads in `PR_THREADS_CUT`.
    pub const fn severed_thread_count(threads_cut_mask: u8) -> u32 {
        threads_cut_mask.count_ones()
    }

    /// Evaluates all 5 Wave 6/7 Planetary Resonance Ripples deterministically.
    ///
    /// Guarantees:
    /// - Embargo ripples activate on Nar Shaddaa & Onderon strictly when Citadel TSF enforces a
    ///   docking ban (`tsf_rep <= -25` or alternate off-grid port `telos_dock_port != 0`), with
    ///   `tsf_heat` scaling active severity (`1..=3`) without false-firing from off-world heat.
    /// - Severed-thread Force-wound ripples activate on Dantooine & Korriban whenever
    ///   `threads_cut_mask != 0`, scaling severity (`1..=3`) with cut count & massacre/Khoonda bits.
    /// - `OpposeForceCascadeReflection` is strictly alignment-orthogonal (`alignment_delta == 0`,
    ///   `undivided_delta == 0` regardless of `good_evil` `0..=100`).
    pub const fn evaluate_wave7_ripples(input: Wave7RippleInput) -> [Wave7RippleEval; 5] {
        let embargo = is_embargo_ripple_active(input.tsf_rep, input.telos_dock_port);
        let broker_stance =
            EmbargoBrokerStance::from_standings(input.exchange_rep, input.hutt_rep);
        let embargo_sev: u8 = if !embargo {
            0
        } else if input.tsf_heat >= 5 || input.tsf_rep <= -60 {
            3
        } else if input.telos_dock_port != 0 || input.tsf_heat >= TSF_HEAT_EMBARGO_MIN {
            2
        } else {
            1
        };

        let cut_n = severed_thread_count(input.threads_cut_mask);
        let has_wound = cut_n > 0;
        let dantooine_sev: u8 = if !has_wound {
            0
        } else if (input.threads_cut_mask & THREAD_BIT_DANTOOINE_KHOONDA) != 0 || cut_n >= 3 {
            3
        } else if cut_n >= 2 {
            2
        } else {
            1
        };
        let korriban_sev: u8 = if !has_wound {
            0
        } else if (input.threads_cut_mask & THREAD_BIT_CITADEL_MASSACRE) != 0 || cut_n >= 3 {
            3
        } else if cut_n >= 2 {
            2
        } else {
            1
        };

        let oppose_reflected = (input.exec_b_mask & WAVE7_BIT_OPPOSE_REFLECT) != 0;
        let oppose_context =
            input.has_force_sight || input.network_open || embargo || has_wound;
        let oppose_status = if !input.opposes_force {
            ResonanceStatus::Dormant
        } else if oppose_reflected {
            ResonanceStatus::Active
        } else if oppose_context {
            ResonanceStatus::Sensed
        } else {
            ResonanceStatus::Dormant
        };
        let oppose_sev: u8 = match oppose_status {
            ResonanceStatus::Dormant => 0,
            ResonanceStatus::Sensed => 1,
            ResonanceStatus::Active => 3,
        };

        // Read `good_evil` strictly as non-mutating telemetry (verified 0-drift across 0..=100).
        let _ = input.good_evil;

        let b_nar = Wave7RippleId::TsfEmbargoNarShaddaa.exec_bit();
        let b_ond = Wave7RippleId::TsfEmbargoOnderon.exec_bit();
        let b_dan = Wave7RippleId::SeveredThreadsDantooine.exec_bit();
        let b_kor = Wave7RippleId::SeveredThreadsKorriban.exec_bit();
        let b_opp = Wave7RippleId::OpposeForceCascadeReflection.exec_bit();

        [
            Wave7RippleEval {
                id: Wave7RippleId::TsfEmbargoNarShaddaa,
                status: if embargo {
                    ResonanceStatus::Active
                } else {
                    ResonanceStatus::Dormant
                },
                exec_bit: b_nar,
                executed: (input.exec_b_mask & b_nar) != 0,
                severity: embargo_sev,
                broker_stance,
                alignment_delta: 0,
                undivided_delta: 0,
            },
            Wave7RippleEval {
                id: Wave7RippleId::TsfEmbargoOnderon,
                status: if embargo {
                    ResonanceStatus::Active
                } else {
                    ResonanceStatus::Dormant
                },
                exec_bit: b_ond,
                executed: (input.exec_b_mask & b_ond) != 0,
                severity: embargo_sev,
                broker_stance,
                alignment_delta: 0,
                undivided_delta: 0,
            },
            Wave7RippleEval {
                id: Wave7RippleId::SeveredThreadsDantooine,
                status: if has_wound {
                    ResonanceStatus::Active
                } else {
                    ResonanceStatus::Dormant
                },
                exec_bit: b_dan,
                executed: (input.exec_b_mask & b_dan) != 0,
                severity: dantooine_sev,
                broker_stance,
                alignment_delta: 0,
                undivided_delta: 0,
            },
            Wave7RippleEval {
                id: Wave7RippleId::SeveredThreadsKorriban,
                status: if has_wound {
                    ResonanceStatus::Active
                } else {
                    ResonanceStatus::Dormant
                },
                exec_bit: b_kor,
                executed: (input.exec_b_mask & b_kor) != 0,
                severity: korriban_sev,
                broker_stance,
                alignment_delta: 0,
                undivided_delta: 0,
            },
            Wave7RippleEval {
                id: Wave7RippleId::OpposeForceCascadeReflection,
                status: oppose_status,
                exec_bit: b_opp,
                executed: oppose_reflected,
                severity: oppose_sev,
                broker_stance,
                alignment_delta: 0,
                undivided_delta: 0,
            },
        ]
    }
}

pub use core::{
    CascadeGateInput, CascadeGateResult, EmbargoBrokerStance, ForceSightOrigin,
    MacroEchoGateInput, OpposeReflectionGateInput, ResonanceStatus,
    TSF_EMBARGO_REP_THRESHOLD, TSF_HEAT_EMBARGO_MIN, WAVE7_BIT_EMBARGO_NAR,
    WAVE7_BIT_EMBARGO_OND, WAVE7_BIT_OPPOSE_REFLECT, WAVE7_BIT_THREADS_WOUND,
    Wave7RippleEval, Wave7RippleId, Wave7RippleInput,
};

// =================================================================================================
// Persistent Global Variable Keys (Strictly <= 21 ASCII Bytes for GLOBALVARS.res)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Bitmask (`u8`, bits `0..=5`) of executed G0-T0 Shadow Network covert directives.
pub const GLOBAL_GOTO_DIR_MASK: &str = "PR_G0T0_DIR_MASK";
/// Bitmask (`u8`, bits `0..=7`) of executed Force Sight Resonance cascades (aligned 1:1 with `PR_RESONANCE_A`).
pub const GLOBAL_RES_EXEC_A: &str = "PR_RES_EXEC_A";
/// Bitmask (`u8`, bits `0..=3` canonical `ResonanceId` 8..11; bits `4..=7` Wave 6/7 Planetary Ripples).
pub const GLOBAL_RES_EXEC_B: &str = "PR_RES_EXEC_B";
/// Early Force Sight grant from the Telos Military Base Awakened Tank Golem (`INT >= 16`).
pub const GLOBAL_TEL_GOLEM_FSIGHT: &str = "PR_TEL_GOLEM_FSIGHT";
/// Shared Cycles & Echoes bitmask A (`bits 0..=7`); bit 7 (`0x80`) = Macro-Echo Synthesis.
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";

/// Read-only Sec 3.5 global (`cut_the_threads.rs`): `u8` bitmask of severed plot threads.
pub const GLOBAL_THREADS_CUT: &str = "PR_THREADS_CUT";
/// Read-only Sec 3.5 global (`cut_the_threads.rs`): `u8` hub security heat counter.
pub const GLOBAL_TSF_HEAT: &str = "PR_TSF_HEAT";
/// Read-only Sec 3.5 global (`cut_the_threads.rs`): `u8` active Telos docking port (`0..=3`).
pub const GLOBAL_TEL_DOCK_PORT: &str = "PR_TEL_DOCK_PORT";
/// Read-only Sec 3.5 global (`oppose_force.rs` / `torment_philosophy.rs`): Oppose-the-Force path flag.
pub const GLOBAL_OPPOSE_FORCE: &str = "PR_OPPOSE_FORCE";

/// `PR_CYCLE_MASK_A` bit 7 (`0x80`): Macro-Echo Synthesis at `pr_goto_net` (`WIS 16` or `INT 16` + Force Sight).
/// Note: `PR_CYCLE_MASK_B` bit 5 (`0x20`, Tier 4) is owned exclusively by `cycles_echoes.rs`.
pub const CYCLE_A_MACRO_ECHO: u8 = 1 << 7;

pub const ALL_RESONANCE_GLOBAL_KEYS: [&str; 13] = [
    GLOBAL_GOTO_DIR_MASK,
    GLOBAL_RES_EXEC_A,
    GLOBAL_RES_EXEC_B,
    GLOBAL_TEL_GOLEM_FSIGHT,
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_RESONANCE_A,
    GLOBAL_RESONANCE_B,
    GLOBAL_FORCE_SIGHT,
    GLOBAL_GOTO_UNLOCKED,
    GLOBAL_CIT_PROSP,
    GLOBAL_REP_STABILITY,
    GLOBAL_ECON_REPUBLIC,
    GLOBAL_ECON_EXCHANGE,
];

/// Read-only cross-swarm keys inspected without ever creating or mutating them in `ensure_globals`.
pub const READ_ONLY_CROSS_SWARM_KEYS: [&str; 4] = [
    GLOBAL_THREADS_CUT,
    GLOBAL_TSF_HEAT,
    GLOBAL_TEL_DOCK_PORT,
    GLOBAL_OPPOSE_FORCE,
];

// =================================================================================================
// Custom ResRefs, Placeable Tags & Dialogue Scripts (Strictly <= 16 Lowercase ASCII Bytes)
// =================================================================================================

/// Placeable tag & dialogue ResRef for the G0-T0 Shadow Network Command Console on `003ebo`.
pub const TAG_GOTO_CONSOLE: &str = "pr_goto_net";
pub const DLG_GOTO_CONSOLE: &str = "pr_goto_net";
/// Placeable `OnUsed` object script opening the G0-T0 Shadow Network Command Console.
pub const S_OBJ_GOTO_NET: &str = "pr_g0n_use";

const S_DIR_AVAIL_0: &str = "pr_g0n_c0";
const S_DIR_AVAIL_1: &str = "pr_g0n_c1";
const S_DIR_AVAIL_2: &str = "pr_g0n_c2";
const S_DIR_AVAIL_3: &str = "pr_g0n_c3";
const S_DIR_AVAIL_4: &str = "pr_g0n_c4";
const S_DIR_AVAIL_5: &str = "pr_g0n_c5";

const S_DIR_EXEC_0: &str = "pr_g0n_d0";
const S_DIR_EXEC_1: &str = "pr_g0n_d1";
const S_DIR_EXEC_2: &str = "pr_g0n_d2";
const S_DIR_EXEC_3: &str = "pr_g0n_d3";
const S_DIR_EXEC_4: &str = "pr_g0n_d4";
const S_DIR_EXEC_5: &str = "pr_g0n_d5";

const S_CHK_FS_ON: &str = "pr_g0n_fs";
const S_CHK_FS_OFF: &str = "pr_g0n_nofs";
const S_CHK_ASCEND: &str = "pr_g0n_asc";
const S_ACT_SYNC_RES: &str = "pr_g0n_sync";
const S_CHK_MAC_WIS: &str = "pr_g0n_mw";
const S_CHK_MAC_INT: &str = "pr_g0n_mi";
const S_ACT_MAC_WIS: &str = "pr_g0n_amw";
const S_ACT_MAC_INT: &str = "pr_g0n_ami";
const S_CHK_OPP_REF: &str = "pr_g0n_opp";
const S_ACT_OPP_REF: &str = "pr_g0n_aopp";
const S_CHK_W7_EMB: &str = "pr_g0n_emb";
const S_CHK_W7_THR: &str = "pr_g0n_thr";

pub const ALL_RESONANCE_RESREFS: [&str; 27] = [
    TAG_GOTO_CONSOLE,
    DLG_GOTO_CONSOLE,
    S_OBJ_GOTO_NET,
    S_DIR_AVAIL_0,
    S_DIR_AVAIL_1,
    S_DIR_AVAIL_2,
    S_DIR_AVAIL_3,
    S_DIR_AVAIL_4,
    S_DIR_AVAIL_5,
    S_DIR_EXEC_0,
    S_DIR_EXEC_1,
    S_DIR_EXEC_2,
    S_DIR_EXEC_3,
    S_DIR_EXEC_4,
    S_DIR_EXEC_5,
    S_CHK_FS_ON,
    S_CHK_FS_OFF,
    S_CHK_ASCEND,
    S_ACT_SYNC_RES,
    S_CHK_MAC_WIS,
    S_CHK_MAC_INT,
    S_ACT_MAC_WIS,
    S_ACT_MAC_INT,
    S_CHK_OPP_REF,
    S_ACT_OPP_REF,
    S_CHK_W7_EMB,
    S_CHK_W7_THR,
];

/// Rule 10 / Entry #42 staged VO metadata for new Wave 7 `pr_goto_net` G0-T0 console nodes.
/// Canonical companion G0-T0 is strictly `canonical_no_clone: true` (staged silent `sound = [0; 16]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResonanceVoNote {
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub text: &'static str,
    pub acting_direction: &'static str,
}

/// Verbatim source-of-truth spoken text & acting notes for Wave 7 `pr_goto_net` `E13..E15`.
/// Consumed directly by [`build_goto_console_dlg`] so dialogue text and VO notes never drift.
pub const WAVE7_RESONANCE_VO_NOTES: [ResonanceVoNote; 3] = [
    ResonanceVoNote {
        dlg_resref: DLG_GOTO_CONSOLE,
        node_id: "E13::oppose_force_reflection",
        proposed_vo_resref: "pr_w7_res01",
        speaker_name: "G0-T0 (Shadow Network Console)",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        text: "Refreshingly blunt. Credits, fuel, and dead weight explain ninety percent of this sector without blaming an invisible energy field.",
        acting_direction: "Dry, clipped synthetic approval with crisp amusement on 'Refreshingly blunt.' and cool accountant certainty on 'invisible energy field.'",
    },
    ResonanceVoNote {
        dlg_resref: DLG_GOTO_CONSOLE,
        node_id: "E14::tsf_embargo_fallout",
        proposed_vo_resref: "pr_w7_res02",
        speaker_name: "G0-T0 (Shadow Network Console)",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        text: "Your Citadel docking ban reached Nar Shaddaa and Iziz before your ship cleared orbit. Smugglers smell leverage; customs officers smell bribes.",
        acting_direction: "Urbane, brisk operational briefing with slight exasperation on 'before your ship cleared orbit.' and razor-dry cynicism on 'smell bribes.'",
    },
    ResonanceVoNote {
        dlg_resref: DLG_GOTO_CONSOLE,
        node_id: "E15::severed_threads_fallout",
        proposed_vo_resref: "pr_w7_res03",
        speaker_name: "G0-T0 (Shadow Network Console)",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        text: "Dead intermediaries leave gaps in my ledgers and static on Dantooine and Korriban relays. Efficient in the short term, expensive in the long run.",
        acting_direction: "Cool, calculating displeasure with measured weight on 'gaps in my ledgers' and clipped pragmatic warning on 'expensive in the long run.'",
    },
];

// Compile-time invariants: globals <= 21 ASCII bytes; ResRefs/tags/scripts/VO <= 16 lowercase ASCII.
const _: () = {
    let mut i = 0;
    while i < ALL_RESONANCE_GLOBAL_KEYS.len() {
        let b = ALL_RESONANCE_GLOBAL_KEYS[i].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        i += 1;
    }

    let mut ro = 0;
    while ro < READ_ONLY_CROSS_SWARM_KEYS.len() {
        let b = READ_ONLY_CROSS_SWARM_KEYS[ro].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        ro += 1;
    }

    let mut r = 0;
    while r < ALL_RESONANCE_RESREFS.len() {
        let b = ALL_RESONANCE_RESREFS[r].as_bytes();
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

    let mut v = 0;
    while v < WAVE7_RESONANCE_VO_NOTES.len() {
        let b = WAVE7_RESONANCE_VO_NOTES[v].proposed_vo_resref.as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
        let mut k = 0;
        while k < b.len() {
            let c = b[k];
            let ok = (c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_';
            assert!(ok);
            k += 1;
        }
        assert!(WAVE7_RESONANCE_VO_NOTES[v].canonical_no_clone);
        assert!(WAVE7_RESONANCE_VO_NOTES[v].acting_direction.len() >= 40);
        v += 1;
    }
};

/// Verified walkable position in the Ebon Hawk (`003ebo`) starboard alcove beside G0-T0's station
/// (`Z = 1.8000`, clear of main-hold corridors, workbench, cockpit, and companion spawn anchors).
pub const EBO_GOTO_CONSOLE_POS: [f32; 3] = [44.80, 46.20, 1.8000];
/// KOTOR II dark computer console placeable appearance (`PLC_CompPnl_b` = `347`).
const PLC_APP_COMP_DARK: u32 = 347;

// =================================================================================================
// 1. Force Sight Unified Perception (Early Tank Golem INT >= 16 OR Visas/Kreia)
// =================================================================================================

/// Returns how the Exile awakened Force Sight.
pub fn force_sight_origin(runner: &Runner) -> ForceSightOrigin {
    let early = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_GOLEM_FSIGHT) != 0;
    let standard = has_force_sight(runner);
    ForceSightOrigin::from_flags(early, standard)
}

/// Returns `true` whenever Force Sight is active -- works seamlessly whether awakened early
/// via the `INT >= 16` Tank Golem path (`PR_TEL_GOLEM_FSIGHT`) OR learned via Visas/Kreia!
pub fn has_active_force_sight(runner: &Runner) -> bool {
    force_sight_origin(runner).is_active()
}

/// Read-only check returning `true` when `PR_OPPOSE_FORCE != 0` (alignment-orthogonal path).
pub fn is_opposing_force(runner: &Runner) -> bool {
    faction_bridge::read_raw_u8(runner, GLOBAL_OPPOSE_FORCE) != 0
}

// =================================================================================================
// 2. G0-T0 Shadow Network -- 6 Covert Cross-Planet Directives (`PR_G0T0_DIR_MASK`)
// =================================================================================================

/// Six covert cross-planetary operational directives executed from G0-T0's Shadow Network
/// Command Console (`pr_goto_net`) aboard the Ebon Hawk once G0-T0 joins the party.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ShadowDirective {
    /// Reroute Vogga's Nar Shaddaa fuel barges into Citadel Station reserve reactors.
    HuttFuelRedirect = 0,
    /// Covertly launder transit papers to deploy Refugees & Serocco veterans to Citadel Station.
    SeroccoCitadelLevy = 1,
    /// Apply falsified Core-World audit pressure to steer Czerka logistics toward Restoration.
    CzerkaBoardLeverage = 2,
    /// Launder selective Exchange shipping intelligence into TSF orbital dispatch channels.
    ExchangeTsfIntelLaundering = 3,
    /// Run unserialized ordnance and medical tenders through Dxun orbital blind spots into Onderon.
    OnderonCovertSupply = 4,
    /// Synchronize Republic customs, Hutt tankers, and Exchange escrow at Citadel Module 074.
    OrbitalTradeHubSurge = 5,
}

impl ShadowDirective {
    pub const ALL: [Self; 6] = [
        Self::HuttFuelRedirect,
        Self::SeroccoCitadelLevy,
        Self::CzerkaBoardLeverage,
        Self::ExchangeTsfIntelLaundering,
        Self::OnderonCovertSupply,
        Self::OrbitalTradeHubSurge,
    ];

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    pub const fn spec(self) -> &'static ShadowDirectiveSpec {
        &SHADOW_DIRECTIVES[self as usize]
    }
}

/// Static specification of a G0-T0 Shadow Network covert directive.
#[derive(Clone, Copy, Debug)]
pub struct ShadowDirectiveSpec {
    pub id: ShadowDirective,
    pub code: &'static str,
    pub title: &'static str,
    pub credit_cost: u32,
    pub prosperity_delta: u8,
    pub rep_stability_delta: u8,
    pub goto_rep_delta: i8,
    pub briefing: &'static str,
    pub execution_report: &'static str,
}

pub const SHADOW_DIRECTIVES: [ShadowDirectiveSpec; 6] = [
    ShadowDirectiveSpec {
        id: ShadowDirective::HuttFuelRedirect,
        code: "DIR-01",
        title: "Hutt Fuel Redirect",
        credit_cost: 400,
        prosperity_delta: 8,
        rep_stability_delta: 5,
        goto_rep_delta: 6,
        briefing: "Vogga's tankers sit idle in Nar Shaddaa customs while Citadel reactors ration reserves. My shell accounts can clear his tariffs straight into Telos orbit.",
        execution_report: "Done. Three Hutt bulk tankers now carry Republic priority transponders bound for Citadel Station.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::SeroccoCitadelLevy,
        code: "DIR-02",
        title: "Serocco Citadel Levy",
        credit_cost: 450,
        prosperity_delta: 4,
        rep_stability_delta: 4,
        goto_rep_delta: 6,
        briefing: "Nar Shaddaa refugees and idle Serocco veterans are wasting away while Citadel remains undermanned. Clean transit papers will move them onto Telos unseen.",
        execution_report: "Manifests cleared. Refugee crews and Serocco veterans are booked onto Citadel auxiliary defense charters.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::CzerkaBoardLeverage,
        code: "DIR-03",
        title: "Czerka Board Leverage",
        credit_cost: 500,
        prosperity_delta: 6,
        rep_stability_delta: 5,
        goto_rep_delta: 6,
        briefing: "Czerka's Telos factors fear Coruscant audits more than blasters. One selective leak and a freight waiver will put their haulers back on schedule.",
        execution_report: "Audit notices delivered. Czerka compliance rose overnight, and Republic procurement recovered its overdue tonnage.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::ExchangeTsfIntelLaundering,
        code: "DIR-04",
        title: "Exchange-to-TSF Intel Laundering",
        credit_cost: 450,
        prosperity_delta: 6,
        rep_stability_delta: 4,
        goto_rep_delta: 7,
        briefing: "Open fighting between the Exchange and TSF wastes ships the Republic cannot replace. Feeding TSF selected smuggler routes keeps both sides predictable.",
        execution_report: "Both ledgers balanced. TSF intercepts satisfy the Citadel Council, and Exchange lanes stay quiet enough to tax.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::OnderonCovertSupply,
        code: "DIR-05",
        title: "Onderon Covert Supply",
        credit_cost: 550,
        prosperity_delta: 3,
        rep_stability_delta: 5,
        goto_rep_delta: 7,
        briefing: "Onderon's deadlock bleeds Republic fleet strength while Clan Ordo scavenges Dxun. Unflagged medical and ordnance drops buy leverage over both.",
        execution_report: "Corridor open across the Japrael system. Clan Ordo took its escort cut, and Iziz commanders now owe their supplies to my blind drops.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::OrbitalTradeHubSurge,
        code: "DIR-06",
        title: "Orbital Trade Hub Surge",
        credit_cost: 650,
        prosperity_delta: 14,
        rep_stability_delta: 7,
        goto_rep_delta: 8,
        briefing: "Citadel's Outer Trade Concourse can anchor the Rim lanes if Republic rebates and cartel escrows clear through one ledger. Authorize the capital.",
        execution_report: "Clearinghouse live. Commercial tonnage around Citadel Station is climbing past pre-war projections.",
    },
];

/// Error returned when a G0-T0 Shadow Directive cannot execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectiveError {
    /// G0-T0 has not been recruited yet (`is_goto_unlocked == false`).
    GotoLocked,
    /// Directive was already executed in this campaign (`PR_G0T0_DIR_MASK`).
    AlreadyExecuted,
    /// Party lacks the operational credit fee required to execute the directive.
    InsufficientCredits { required: u32, available: u32 },
}

/// Summary returned upon successfully executing a G0-T0 Shadow Network directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectiveOutcome {
    pub directive: ShadowDirective,
    pub credits_spent: u32,
    pub new_prosperity: u8,
    pub new_rep_stability: u8,
    pub new_goto_score: i8,
    pub newly_activated_resonances: Vec<ResonanceId>,
}

/// Returns `true` if `directive` has already been executed (`PR_G0T0_DIR_MASK`).
pub fn is_directive_executed(runner: &Runner, directive: ShadowDirective) -> bool {
    (faction_bridge::read_raw_u8(runner, GLOBAL_GOTO_DIR_MASK) & directive.bit()) != 0
}

/// Returns how many of the 6 G0-T0 Shadow Network directives have been executed (`0..=6`).
pub fn executed_directives_count(runner: &Runner) -> u32 {
    (faction_bridge::read_raw_u8(runner, GLOBAL_GOTO_DIR_MASK) & 0x3F).count_ones()
}

/// Returns the effective credit cost of `directive` (discounted to `0` for `HuttFuelRedirect`
/// once Hutt standing is already `>= 15` or Vogga's fuel contract `200TEL_Fuel >= 4` is secured).
pub fn directive_effective_cost(runner: &Runner, directive: ShadowDirective) -> u32 {
    let base = directive.spec().credit_cost;
    if directive == ShadowDirective::HuttFuelRedirect
        && (faction_bridge::get_rep(runner, FactionId::Hutts) >= 15
            || faction_bridge::read_global_any(runner, "200TEL_Fuel") >= 4)
    {
        return 0;
    }
    base
}

/// Executes one of the 6 covert cross-planet G0-T0 Shadow Network directives idempotently.
/// Steers faction standings via `faction_bridge`, updates `PR_CIT_PROSP`, `PR_REP_STAB`,
/// and `phase_d` economy indices, and immediately re-evaluates Force Sight resonances!
pub fn execute_shadow_directive(
    runner: &mut Runner,
    directive: ShadowDirective,
) -> Result<DirectiveOutcome, DirectiveError> {
    ensure_globals(runner);
    if !faction_bridge::is_goto_unlocked(runner) {
        return Err(DirectiveError::GotoLocked);
    }
    if is_directive_executed(runner, directive) {
        return Err(DirectiveError::AlreadyExecuted);
    }
    let cost = directive_effective_cost(runner, directive);
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(DirectiveError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    if cost > 0 {
        let _ = adjust_pc_credits(runner, -(cost as i32));
    }

    let mask = faction_bridge::read_raw_u8(runner, GLOBAL_GOTO_DIR_MASK) | directive.bit();
    faction_bridge::write_raw_u8(runner, GLOBAL_GOTO_DIR_MASK, mask);

    let spec = directive.spec();
    match directive {
        ShadowDirective::HuttFuelRedirect => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Hutts, 8, "G0-T0: Hutt Fuel Redirect");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Tsf, 6, "G0-T0: Citadel Fuel Reserves");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Ithorians, 5, "G0-T0: Shield Grid Power");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 5, "G0-T0: Telos Fuel Security");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, -4, "G0-T0: Bypassed Toll Syndicate");
            bump_u8_clamped(runner, GLOBAL_ECON_HUTT, 5, 100);
        }
        ShadowDirective::SeroccoCitadelLevy => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Serroco, 10, "G0-T0: Serocco Citadel Levy");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, 8, "G0-T0: Covert Refugee Transit");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Tsf, 5, "G0-T0: Auxiliary Militia Charter");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, -5, "G0-T0: Emptied Refugee Slums");
        }
        ShadowDirective::CzerkaBoardLeverage => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Czerka, 9, "G0-T0: Procurement Waiver");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Ithorians, 4, "G0-T0: Forced Restoration Freight");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 6, "G0-T0: Audit Compliance");
            bump_u8_clamped(runner, GLOBAL_ECON_REPUBLIC, 4, 100);
        }
        ShadowDirective::ExchangeTsfIntelLaundering => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Tsf, 9, "G0-T0: Laundered Patrol Intel");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, 7, "G0-T0: Protected Lane Routing");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 4, "G0-T0: Pacified Telos Spine");
            bump_u8_clamped(runner, GLOBAL_ECON_EXCHANGE, 4, 100);
        }
        ShadowDirective::OnderonCovertSupply => {
            let roy = faction_bridge::get_rep(runner, FactionId::OnderonRoyalists);
            let sep = faction_bridge::get_rep(runner, FactionId::OnderonSeparatists);
            if sep > roy + 8 {
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonSeparatists, 9, "G0-T0: Blind-Drop Munitions");
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, -4, "G0-T0: Bypassed Royalist Customs");
            } else {
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, 9, "G0-T0: Iziz Medical & Fleet Supply");
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonSeparatists, -4, "G0-T0: Starved Insurgent Lanes");
            }
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Mandalorians, 8, "G0-T0: Dxun Salvage Escort Pact");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 5, "G0-T0: Japrael Sector Cohesion");
            bump_u8_clamped(runner, GLOBAL_ECON_MANDO, 5, 100);
        }
        ShadowDirective::OrbitalTradeHubSurge => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 8, "G0-T0: Citadel Clearinghouse");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Hutts, 6, "G0-T0: Outer Rim Bulk Tariffs");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, 5, "G0-T0: Underwritten Escrow");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Czerka, 5, "G0-T0: Bonded Freight Boom");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Ithorians, 5, "G0-T0: Restoration Revenue Share");
            bump_u8_clamped(runner, GLOBAL_ECON_REPUBLIC, 6, 100);
        }
    }

    let goto_delta = faction_bridge::adjust_rep_with_notice(
        runner,
        FactionId::GotoShadowNetwork,
        spec.goto_rep_delta,
        spec.title,
    );
    let new_prosperity = bump_u8_clamped(runner, GLOBAL_CIT_PROSP, spec.prosperity_delta, 100);
    let new_rep_stability =
        bump_u8_clamped(runner, GLOBAL_REP_STABILITY, spec.rep_stability_delta, 100);

    runner.server.barks.said.push(Said::Log {
        line: format!(
            "Shadow Network: {} executed (Citadel {}%, Republic {}%).",
            spec.title, new_prosperity, new_rep_stability
        )
        .into_bytes(),
    });

    let newly_activated_resonances = evaluate_and_execute_cascades(runner);

    Ok(DirectiveOutcome {
        directive,
        credits_spent: cost,
        new_prosperity,
        new_rep_stability,
        new_goto_score: goto_delta.new_score,
        newly_activated_resonances,
    })
}

// =================================================================================================
// 3. Force Sight "Resonance of Events" Active Cascade Engine (1:1 with PR_RESONANCE_A/B!)
// =================================================================================================

/// The five causal fault lines along which early Peragus/Telos choices echo into midgame worlds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CausalFaultLine {
    /// Early Exchange favors vs blood feud echoing through Nar Shaddaa & Citadel smuggling lanes.
    SyndicateFaultLine,
    /// Telos Restoration vs Czerka strip-mining, Land Court verdict, and Hutt fuel sustainability.
    EcologicalPrecedent,
    /// Peragus droids, Telos Awakened Tank Golem, G0-T0's shadow grid, and Ravager sabotage.
    MachineEcho,
    /// War refugees, Serocco Mandalorian-War veterans, and Hutt blockade runners converging on Telos.
    DisplacedTide,
    /// Onderon Diplomatic Charter (`PR_OND_DIP_END`) and TSF arms-smuggling intercepts into Iziz.
    IzizResonance,
}

impl CausalFaultLine {
    pub const ALL: [Self; 5] = [
        Self::SyndicateFaultLine,
        Self::EcologicalPrecedent,
        Self::MachineEcho,
        Self::DisplacedTide,
        Self::IzizResonance,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SyndicateFaultLine => "Syndicate Fault Line",
            Self::EcologicalPrecedent => "Ecological Precedent",
            Self::MachineEcho => "Droid & Relay Grid",
            Self::DisplacedTide => "Displaced Tide",
            Self::IzizResonance => "Iziz Resonance",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::SyndicateFaultLine => "Favors and grudges struck on Citadel Station reach Nar Shaddaa before Republic couriers do.",
            Self::EcologicalPrecedent => "Telos sets the price of fuel, salvage, and orbital defense across the Outer Rim.",
            Self::MachineEcho => "From Peragus mining droids to G0-T0's relays, machine networks keep records people forget.",
            Self::DisplacedTide => "Mandalorian War survivors stranded on Nar Shaddaa will fight for whoever pays their passage.",
            Self::IzizResonance => "Customs logs and arms intercepts over Telos decide which ships hold Onderon.",
        }
    }
}

/// Exact 1:1 mirror of `7b4daae5`'s 12 `ResonanceId` nodes (`PR_RESONANCE_A` bits `0..=7`,
/// `PR_RESONANCE_B` bits `8..=11`) and `PR_RES_EXEC_A/B`.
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
    pub const ALL: [Self; 12] = [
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

    #[inline]
    pub const fn bit_index(self) -> u8 {
        self as u8
    }

    pub const fn def(self) -> &'static ResonanceCascadeDef {
        &RESONANCE_CASCADES[self as usize]
    }
}

/// Static specification of one Force Sight Resonance Cascade node and its midgame encounter mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResonanceCascadeDef {
    pub id: ResonanceId,
    pub code: &'static str,
    pub title: &'static str,
    pub fault_line: CausalFaultLine,
    /// Galaxy Map origin planet (`tsl_sim::disturbances::PLANET_*`).
    pub origin_planet: i32,
    /// Galaxy Map target planet where the echo strikes (`tsl_sim::disturbances::PLANET_*`).
    pub target_planet: i32,
    /// Retail midgame module ResRef prefix mutated by this active cascade (e.g. `"301nar"`).
    pub target_module_hint: &'static str,
    pub requires_goto_network: bool,
    pub min_goto_score: i8,
    pub requires_court_ruling: bool,
    pub min_other_active: usize,
    pub polarity: EchoPolarity,
    /// Diegetic Force Sight perception text when sensed (before final gate unlocks).
    pub sense_vision: &'static str,
    /// Diegetic description of the unlocked midgame encounter mutation once active.
    pub mutation_effect: &'static str,
}

pub const RESONANCE_CASCADES: [ResonanceCascadeDef; 12] = [
    ResonanceCascadeDef {
        id: ResonanceId::TelosExchangeConduit,
        code: "RES_EXCH_CONDUIT",
        title: "Telos-Nar Shaddaa Exchange Conduit",
        fault_line: CausalFaultLine::SyndicateFaultLine,
        origin_planet: PLANET_CITADEL,
        target_planet: PLANET_NAR_SHADDAA,
        target_module_hint: "301nar",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Your transponder signature preceded you to Nar Shaddaa; an Exchange broker expects you at the docks.",
        mutation_effect: "Exchange handler on Nar Shaddaa shares Visquis intel and yacht transponder logs.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::ExchangeBloodFeud,
        code: "RES_EXCH_FEUD",
        title: "Exchange Retaliation Contract",
        fault_line: CausalFaultLine::SyndicateFaultLine,
        origin_planet: PLANET_CITADEL,
        target_planet: PLANET_NAR_SHADDAA,
        target_module_hint: "301nar",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::CorruptedDark,
        sense_vision: "Word from Citadel Station reached Hutt Space ahead of you; the Exchange is hiring at the docks.",
        mutation_effect: "Exchange hit squads deploy on Nar Shaddaa while Force Sight marks their ambush lanes.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::TsfIntelCorridor,
        code: "RES_TSF_INTEL",
        title: "Lieutenant Grenn's Fleet Ledger",
        fault_line: CausalFaultLine::IzizResonance,
        origin_planet: PLANET_CITADEL,
        target_planet: PLANET_ONDERON,
        target_module_hint: "502ond",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "TSF customs intercepts from Citadel match encrypted cargo manifests entering Onderon orbit.",
        mutation_effect: "Grenn's arms-smuggling ledger links Czerka and Vaklu shipments over Onderon.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::LandCourtShockwave,
        code: "RES_COURT_WAVE",
        title: "Telos Land Court Shockwave",
        fault_line: CausalFaultLine::EcologicalPrecedent,
        origin_planet: PLANET_TELOS,
        target_planet: PLANET_CITADEL,
        target_module_hint: "201tel",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: true,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "The Telos restoration verdict is already rerouting power and freight across Citadel's outer ring.",
        mutation_effect: "Locks Telos orbital defense upgrades and lifts Citadel Station trade prosperity.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::VoggaFuelLifeline,
        code: "RES_FUEL_LINE",
        title: "Hutt-Citadel Fuel Lifeline",
        fault_line: CausalFaultLine::EcologicalPrecedent,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "303nar",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Vogga's fuel docks and Citadel's reserve reactors now share one supply ledger.",
        mutation_effect: "Stabilizes Citadel reserve reactors and opens preferred Hutt fuel brokerage on Nar Shaddaa.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::RefugeeSerrocoAccord,
        code: "RES_REF_LEVY",
        title: "Shadow Relocation & Veteran Levy",
        fault_line: CausalFaultLine::DisplacedTide,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "302nar",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Refugees and idle Serocco fighters on Nar Shaddaa match Citadel's militia shortfall; only transit papers are missing.",
        mutation_effect: "Covert manifests move Serocco veterans and militia volunteers from Nar Shaddaa to Citadel.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::ShadowExchangeLeverage,
        code: "RES_GOTO_EXCH",
        title: "Syndicate Shadow Requisition",
        fault_line: CausalFaultLine::SyndicateFaultLine,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "303nar",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Exchange ordnance sits stockpiled across Hutt Space, waiting on a broker with leverage to redirect it.",
        mutation_effect: "Redirects Exchange proton mines and privateers to Citadel Station's outer defense lanes.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::HuttCartelBlockadeBreakers,
        code: "RES_HUTT_FLAK",
        title: "Cartel Blockade Breakers",
        fault_line: CausalFaultLine::DisplacedTide,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "303nar",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Armed Hutt freighters run the Perlemian lanes; the right escrow could turn them into escort cover.",
        mutation_effect: "Contracts armed Hutt haulers to screen Citadel Station and replenish reserve fuel.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::OnderonFleetAlignment,
        code: "RES_OND_FLEET",
        title: "Iziz Fleet Realignment",
        fault_line: CausalFaultLine::IzizResonance,
        origin_planet: PLANET_ONDERON,
        target_planet: PLANET_CITADEL,
        target_module_hint: "502ond",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Onderon's naval stand-off leaves cruisers uncommitted along Admiral Onasi's jump corridor.",
        mutation_effect: "Aligns Iziz fleet elements onto the Telos hyperspace approach.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::MandalorianVanguardPact,
        code: "RES_MAND_PACT",
        title: "Clan Ordo Vanguard Pact",
        fault_line: CausalFaultLine::MachineEcho,
        origin_planet: PLANET_DXUN,
        target_planet: PLANET_CITADEL,
        target_module_hint: "401dxn",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Clan Ordo's drop-ships on Dxun are staged and waiting for a single rallying signal.",
        mutation_effect: "Reinforces Mandalore's boarding wing with veteran breachers and Basilisk fire support.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::RepublicKhoondaBastion,
        code: "RES_REP_BAST",
        title: "Outer Rim Defense Signal",
        fault_line: CausalFaultLine::MachineEcho,
        origin_planet: PLANET_DANTOOINE,
        target_planet: PLANET_CITADEL,
        target_module_hint: "601dan",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Khoonda's survival restores a clean Republic relay across the Rim, cutting fleet response lag.",
        mutation_effect: "Links Khoonda relays to Republic Hammerhead squadrons, shortening response time over Telos.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::ShadowHandOverTelos,
        code: "RES_PALINDROME",
        title: "Shadow Hand Over Telos",
        fault_line: CausalFaultLine::MachineEcho,
        origin_planet: PLANET_PERAGUS,
        target_planet: PLANET_TELOS,
        target_module_hint: "851nih",
        requires_goto_network: true,
        min_goto_score: GOTO_ASCENDANT_MIN,
        requires_court_ruling: false,
        min_other_active: 3,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Peragus, Telos, and Rim supply lines cross at one point; reach Ascendant G0-T0 leverage (+35) with three active cascades.",
        mutation_effect: "Primes G0-T0 fuel-line transponders along the Ravager vector to cripple its dorsal batteries.",
    },
];

/// Evaluated live status of one Force Sight Resonance Cascade node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CascadeEvaluation {
    pub def: &'static ResonanceCascadeDef,
    pub status: ResonanceStatus,
    pub seed_met: bool,
    pub blocked_by_force_sight: bool,
    pub blocked_by_goto: bool,
    pub executed_in_sim: bool,
}

/// Active midgame encounter mutation record queryable by planetary modules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncounterMutation {
    pub resonance: ResonanceId,
    pub fault_line: CausalFaultLine,
    pub module_hint: &'static str,
    pub title: &'static str,
    pub effect: &'static str,
}

/// Pure-Rust Galaxy Map flashpoint descriptor exported for zero-conflict `echo_map.rs` wiring.
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceMapFlashpoint {
    /// Target planet ID matching `tsl_sim::disturbances::PLANET_*`.
    pub planet: i32,
    /// Origin planet ID matching `tsl_sim::disturbances::PLANET_*`.
    pub origin_planet: i32,
    pub resonance: ResonanceId,
    pub fault_line: CausalFaultLine,
    pub status: ResonanceStatus,
    pub polarity: EchoPolarity,
    /// Visual pulse weight (`0.0..=1.0`) for `EchoMapOverlay` rendering.
    pub intensity: f32,
    pub requires_goto: bool,
    pub label: &'static str,
    pub detail: &'static str,
    /// Present strictly on Wave 7 ripples so `echo_map.rs` renders exact fallout cards rather
    /// than reusing Wave 5 canonical `ResonanceId` headers/ripple labels (`None` on canonical &
    /// Peragus flashpoints; `Some((id, Some(stance)))` on `TsfEmbargoNarShaddaa`).
    pub wave7_ripple: Option<(Wave7RippleId, Option<EmbargoBrokerStance>)>,
}

/// Ensures all Resonance Cascade and G0-T0 Directive globals exist in `GLOBALVARS.res`.
pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    crate::citadel_orbital::ensure_globals(runner);
    for key in ALL_RESONANCE_GLOBAL_KEYS {
        let cur = faction_bridge::read_raw_u8(runner, key);
        faction_bridge::write_raw_u8(runner, key, cur);
    }
}

fn read_resonance_bit(runner: &Runner, mask_a_key: &str, mask_b_key: &str, id: ResonanceId) -> bool {
    let bit = id.bit_index();
    if bit < 8 {
        (faction_bridge::read_raw_u8(runner, mask_a_key) & (1u8 << bit)) != 0
    } else {
        (faction_bridge::read_raw_u8(runner, mask_b_key) & (1u8 << (bit - 8))) != 0
    }
}

fn set_resonance_bit(runner: &mut Runner, mask_a_key: &str, mask_b_key: &str, id: ResonanceId) -> bool {
    let bit = id.bit_index();
    if bit < 8 {
        let flag = 1u8 << bit;
        let cur = faction_bridge::read_raw_u8(runner, mask_a_key);
        if (cur & flag) != 0 {
            return false;
        }
        faction_bridge::write_raw_u8(runner, mask_a_key, cur | flag);
        true
    } else {
        let flag = 1u8 << (bit - 8);
        let cur = faction_bridge::read_raw_u8(runner, mask_b_key);
        if (cur & flag) != 0 {
            return false;
        }
        faction_bridge::write_raw_u8(runner, mask_b_key, cur | flag);
        true
    }
}

/// Returns `true` if `id` is recorded in `PR_RESONANCE_A/B`.
pub fn is_resonance_recorded(runner: &Runner, id: ResonanceId) -> bool {
    read_resonance_bit(runner, GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, id)
}

/// Returns `true` if `id` has executed its sim-side midgame encounter cascade (`PR_RES_EXEC_A/B`).
pub fn is_cascade_executed(runner: &Runner, id: ResonanceId) -> bool {
    read_resonance_bit(runner, GLOBAL_RES_EXEC_A, GLOBAL_RES_EXEC_B, id)
}

fn seed_conditions_met(runner: &Runner, id: ResonanceId) -> bool {
    let rep = |f: FactionId| faction_bridge::get_rep(runner, f);
    let court_ruling = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING);
    let fuel_secured = faction_bridge::read_global_any(runner, "200TEL_Fuel") >= 4
        || is_directive_executed(runner, ShadowDirective::HuttFuelRedirect);

    match id {
        ResonanceId::TelosExchangeConduit => rep(FactionId::Exchange) >= UNLOCK_TIER_FAVORED_CONTENT,
        ResonanceId::ExchangeBloodFeud => rep(FactionId::Exchange) <= TIER_HOSTILE_MAX,
        ResonanceId::TsfIntelCorridor => rep(FactionId::Tsf) >= TIER_TRUSTED_MIN,
        ResonanceId::LandCourtShockwave => court_ruling != COURT_PENDING,
        ResonanceId::VoggaFuelLifeline => {
            fuel_secured
                || (rep(FactionId::Hutts) >= TIER_FAVORED_MIN && rep(FactionId::Tsf) >= TIER_FAVORED_MIN)
        }
        ResonanceId::RefugeeSerrocoAccord => {
            rep(FactionId::NarShaddaaRefugees) >= UNLOCK_TIER_FAVORED_CONTENT
                || rep(FactionId::Serroco) >= UNLOCK_TIER_FAVORED_CONTENT
        }
        ResonanceId::ShadowExchangeLeverage => rep(FactionId::Exchange) >= UNLOCK_TIER_TRUSTED_CONTENT,
        ResonanceId::HuttCartelBlockadeBreakers => rep(FactionId::Hutts) >= 20,
        ResonanceId::OnderonFleetAlignment => {
            rep(FactionId::OnderonRoyalists) >= TIER_TRUSTED_MIN
                || rep(FactionId::OnderonSeparatists) >= TIER_TRUSTED_MIN
        }
        ResonanceId::MandalorianVanguardPact => rep(FactionId::Mandalorians) >= 20,
        ResonanceId::RepublicKhoondaBastion => rep(FactionId::Republic) >= UNLOCK_TIER_TRUSTED_CONTENT,
        ResonanceId::ShadowHandOverTelos => true,
    }
}

/// Evaluates all 12 Force Sight Resonance Cascades in two passes (foundational nodes first,
/// then master Palindrome cascade `ShadowHandOverTelos` using exact active count).
pub fn evaluate_cascades(runner: &Runner) -> Vec<CascadeEvaluation> {
    let fs_ok = has_active_force_sight(runner);
    let goto_open = faction_bridge::is_goto_unlocked(runner);
    let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);

    let mut out = Vec::with_capacity(RESONANCE_CASCADES.len());
    let mut foundational_active = 0usize;

    for def in &RESONANCE_CASCADES {
        if def.min_other_active > 0 {
            continue;
        }
        let eval = eval_one(runner, def, fs_ok, goto_open, goto_score, 0);
        if eval.status == ResonanceStatus::Active {
            foundational_active += 1;
        }
        out.push(eval);
    }

    for def in &RESONANCE_CASCADES {
        if def.min_other_active == 0 {
            continue;
        }
        out.push(eval_one(
            runner,
            def,
            fs_ok,
            goto_open,
            goto_score,
            foundational_active,
        ));
    }

    out.sort_by_key(|e| e.def.id);
    out
}

fn eval_one(
    runner: &Runner,
    def: &'static ResonanceCascadeDef,
    fs_ok: bool,
    goto_open: bool,
    goto_score: i8,
    other_active: usize,
) -> CascadeEvaluation {
    let gate = core::evaluate_cascade_gate(CascadeGateInput {
        base_seed: seed_conditions_met(runner, def.id),
        has_force_sight: fs_ok,
        requires_network: def.requires_goto_network,
        network_open: goto_open,
        network_score: goto_score,
        min_network_score: def.min_goto_score,
        other_active,
        min_other_active: def.min_other_active,
        already_executed: is_cascade_executed(runner, def.id),
    });

    CascadeEvaluation {
        def,
        status: gate.status,
        seed_met: gate.seed_met,
        blocked_by_force_sight: gate.blocked_by_force_sight,
        blocked_by_goto: gate.blocked_by_network,
        executed_in_sim: gate.executed,
    }
}

fn read_exile_good_evil(runner: &Runner) -> u16 {
    let Some(exile) = exile_pc(runner) else {
        return 50;
    };
    runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.objects.get(&ObjectId(exile)))
        .and_then(|t| match t {
            Thing::Creature(c) => Some(c.data.stats.good_evil),
            _ => None,
        })
        .unwrap_or(50)
}

fn read_wave7_input(runner: &Runner) -> Wave7RippleInput {
    Wave7RippleInput {
        has_force_sight: has_active_force_sight(runner),
        network_open: faction_bridge::is_goto_unlocked(runner),
        tsf_rep: faction_bridge::get_rep(runner, FactionId::Tsf),
        exchange_rep: faction_bridge::get_rep(runner, FactionId::Exchange),
        hutt_rep: faction_bridge::get_rep(runner, FactionId::Hutts),
        threads_cut_mask: faction_bridge::read_raw_u8(runner, GLOBAL_THREADS_CUT),
        tsf_heat: faction_bridge::read_raw_u8(runner, GLOBAL_TSF_HEAT),
        telos_dock_port: faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DOCK_PORT),
        opposes_force: is_opposing_force(runner),
        exec_b_mask: faction_bridge::read_raw_u8(runner, GLOBAL_RES_EXEC_B),
        good_evil: read_exile_good_evil(runner),
    }
}

/// Evaluates all 5 Wave 6/7 Planetary Resonance Ripples from live simulation state
/// (reads `PR_THREADS_CUT`, `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT`, and `PR_OPPOSE_FORCE` read-only).
pub fn evaluate_wave7_ripples(runner: &Runner) -> [Wave7RippleEval; 5] {
    core::evaluate_wave7_ripples(read_wave7_input(runner))
}

fn set_exec_b_flag(runner: &mut Runner, bit: u8) -> bool {
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_RES_EXEC_B);
    if (cur & bit) != 0 {
        return false;
    }
    faction_bridge::write_raw_u8(runner, GLOBAL_RES_EXEC_B, cur | bit);
    true
}

/// Evaluates all 12 canonical Force Sight Resonance Cascades AND all Wave 6/7 Planetary
/// Ripples, persists active bits into `PR_RESONANCE_A/B` (canonical 0..11) and
/// `PR_RES_EXEC_A/B` (canonical 0..11 + Wave 7 bits `4..=6`), applies idempotent bonuses
/// strictly once, and returns newly executed canonical [`ResonanceId`]s.
pub fn evaluate_and_execute_cascades(runner: &mut Runner) -> Vec<ResonanceId> {
    ensure_globals(runner);
    let evals = evaluate_cascades(runner);
    let mut newly_executed = Vec::new();

    for ev in &evals {
        if ev.status != ResonanceStatus::Active {
            continue;
        }
        let id = ev.def.id;
        // Mirror active bit cleanly into `PR_RESONANCE_A/B` (shared with `faction_reputation.rs`).
        let _ = set_resonance_bit(runner, GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, id);
        // Apply sim-side encounter cascade effects strictly once via `PR_RES_EXEC_A/B`.
        if set_resonance_bit(runner, GLOBAL_RES_EXEC_A, GLOBAL_RES_EXEC_B, id) {
            apply_cascade_mutation_bonus(runner, id);
            runner.server.barks.said.push(Said::Log {
                line: format!(
                    "Resonance active [{}]: {}.",
                    ev.def.fault_line.label(),
                    ev.def.title
                )
                .into_bytes(),
            });
            newly_executed.push(id);
        }
    }

    // Wave 6/7 Planetary Resonance Ripples (persisted strictly in spare PR_RES_EXEC_B bits 4..=6;
    // bit 7 Oppose-the-Force reflection stays strictly Escape-safe reply-only in `pr_goto_net`).
    let w7 = evaluate_wave7_ripples(runner);
    let cut_n = core::severed_thread_count(faction_bridge::read_raw_u8(runner, GLOBAL_THREADS_CUT));
    for rip in w7 {
        if rip.status != ResonanceStatus::Active {
            continue;
        }
        match rip.id {
            Wave7RippleId::TsfEmbargoNarShaddaa => {
                if set_exec_b_flag(runner, rip.exec_bit) {
                    let line = match rip.broker_stance {
                        EmbargoBrokerStance::SmugglerCover => {
                            "Embargo fallout (Nar Shaddaa): Exchange and Hutt brokers opened off-transponder cover."
                        }
                        EmbargoBrokerStance::SurchargeAndHunters => {
                            "Embargo fallout (Nar Shaddaa): Citadel docking ban raised broker surcharges and bounty alerts."
                        }
                    };
                    runner.server.barks.said.push(Said::Log {
                        line: line.as_bytes().to_vec(),
                    });
                }
            }
            Wave7RippleId::TsfEmbargoOnderon => {
                if set_exec_b_flag(runner, rip.exec_bit) {
                    runner.server.barks.said.push(Said::Log {
                        line: b"Embargo fallout (Onderon): Iziz starport customs logged your Citadel docking ban."
                            .to_vec(),
                    });
                }
            }
            Wave7RippleId::SeveredThreadsDantooine | Wave7RippleId::SeveredThreadsKorriban => {
                if set_exec_b_flag(runner, rip.exec_bit) {
                    runner.server.barks.said.push(Said::Log {
                        line: format!(
                            "Contact fallout (Dantooine/Korriban): {} slain keyholder(s) broke relay routing and triggered Sith telemetry alerts.",
                            cut_n
                        )
                        .into_bytes(),
                    });
                }
            }
            Wave7RippleId::OpposeForceCascadeReflection => {}
        }
    }

    newly_executed
}

fn apply_cascade_mutation_bonus(runner: &mut Runner, id: ResonanceId) {
    match id {
        ResonanceId::LandCourtShockwave | ResonanceId::VoggaFuelLifeline => {
            let _ = bump_u8_clamped(runner, GLOBAL_CIT_PROSP, 6, 100);
        }
        ResonanceId::TsfIntelCorridor | ResonanceId::RepublicKhoondaBastion => {
            let _ = bump_u8_clamped(runner, GLOBAL_REP_STABILITY, 4, 100);
        }
        ResonanceId::ShadowHandOverTelos => {
            let _ = bump_u8_clamped(runner, GLOBAL_CIT_PROSP, 8, 100);
            let _ = bump_u8_clamped(runner, GLOBAL_REP_STABILITY, 6, 100);
        }
        _ => {}
    }
}

/// Returns all currently active canonical midgame encounter mutations targeting a given module
/// ResRef (e.g. `"301nar"`, `"302nar"`, `"303nar"`, `"502ond"`, `"401dxn"`, `"601dan"`, `"201tel"`,
/// `"851nih"`).
pub fn active_mutations_for_module(runner: &Runner, module_resref: &str) -> Vec<EncounterMutation> {
    let target = module_resref.trim().to_ascii_lowercase();
    evaluate_cascades(runner)
        .into_iter()
        .filter(|e| e.status == ResonanceStatus::Active && e.def.target_module_hint == target)
        .map(|e| EncounterMutation {
            resonance: e.def.id,
            fault_line: e.def.fault_line,
            module_hint: e.def.target_module_hint,
            title: e.def.title,
            effect: e.def.mutation_effect,
        })
        .collect()
}

/// Returns active or sensed Force Sight flashpoints across all tracked Galaxy Map planets
/// for zero-conflict `echo_map.rs` wiring.
///
/// Strictly returns an empty `Vec` until Force Sight is active (via Early Tank Golem `INT >= 16`
/// OR Visas/Kreia), and hides G0-T0-gated flavor details until G0-T0 is unlocked!
pub fn resonance_map_flashpoints(runner: &Runner) -> Vec<ResonanceMapFlashpoint> {
    if !has_active_force_sight(runner) {
        return Vec::new();
    }
    let goto_open = faction_bridge::is_goto_unlocked(runner);
    let early_bonus: f32 = if matches!(
        force_sight_origin(runner),
        ForceSightOrigin::EarlyTankGolem | ForceSightOrigin::Both
    ) {
        0.08
    } else {
        0.0
    };

    let mut out = Vec::new();
    for ev in evaluate_cascades(runner) {
        if ev.status == ResonanceStatus::Dormant {
            continue;
        }
        // Prevent spoiling G0-T0's identity before recruitment on sensed-only G0-T0 nodes
        if ev.def.requires_goto_network && !goto_open && ev.status == ResonanceStatus::Sensed {
            out.push(ResonanceMapFlashpoint {
                planet: ev.def.target_planet,
                origin_planet: ev.def.origin_planet,
                resonance: ev.def.id,
                fault_line: ev.def.fault_line,
                status: ResonanceStatus::Sensed,
                polarity: EchoPolarity::DissonantVoid,
                intensity: (0.42 + early_bonus).clamp(0.0, 1.0),
                requires_goto: true,
                label: ev.def.fault_line.label(),
                detail: "Covert supply traffic clusters along this hyperlane, waiting on a broker who can move assets unseen.",
                wave7_ripple: None,
            });
            continue;
        }

        let base_int = match ev.status {
            ResonanceStatus::Active => {
                if ev.def.id == ResonanceId::ShadowHandOverTelos {
                    1.0
                } else {
                    0.82
                }
            }
            ResonanceStatus::Sensed => 0.50,
            ResonanceStatus::Dormant => 0.0,
        };
        let detail = if ev.status == ResonanceStatus::Active {
            ev.def.mutation_effect
        } else {
            ev.def.sense_vision
        };
        out.push(ResonanceMapFlashpoint {
            planet: ev.def.target_planet,
            origin_planet: ev.def.origin_planet,
            resonance: ev.def.id,
            fault_line: ev.def.fault_line,
            status: ev.status,
            polarity: ev.def.polarity,
            intensity: (base_int + early_bonus).clamp(0.0, 1.0),
            requires_goto: ev.def.requires_goto_network,
            label: ev.def.title,
            detail,
            wave7_ripple: None,
        });
    }

    // Surface active Wave 6/7 Planetary Ripples with explicit `wave7_ripple` metadata so
    // `echo_map.rs` renders accurate per-planet cards (never reusing Wave 5 labels or apex
    // `ShadowHandOverTelos`). `OpposeForceCascadeReflection` is strictly gated on committed
    // `WAVE7_BIT_OPPOSE_REFLECT` (`rip.executed`) so un-committed `PR_OPPOSE_FORCE` never hijacks
    // `PLANET_TELOS`.
    for rip in evaluate_wave7_ripples(runner) {
        if rip.status != ResonanceStatus::Active {
            continue;
        }
        let sev_boost = (rip.severity.min(3) as f32) * 0.05;
        let intensity = (0.68 + sev_boost + early_bonus).clamp(0.0, 0.96);
        match rip.id {
            Wave7RippleId::TsfEmbargoNarShaddaa => {
                let (polarity, detail) = match rip.broker_stance {
                    EmbargoBrokerStance::SmugglerCover => (
                        EchoPolarity::UndividedAmethyst,
                        "Citadel docking ban reached Hutt Space; friendly brokers opened off-transponder salvage cover.",
                    ),
                    EmbargoBrokerStance::SurchargeAndHunters => (
                        EchoPolarity::CorruptedDark,
                        "Citadel docking ban reached Hutt Space; unfriendly brokers raised surcharges and bounty alerts.",
                    ),
                };
                out.push(ResonanceMapFlashpoint {
                    planet: PLANET_NAR_SHADDAA,
                    origin_planet: PLANET_CITADEL,
                    resonance: ResonanceId::ExchangeBloodFeud,
                    fault_line: CausalFaultLine::SyndicateFaultLine,
                    status: ResonanceStatus::Active,
                    polarity,
                    intensity,
                    requires_goto: false,
                    label: "TSF Embargo: Hutt Space Fallout",
                    detail,
                    wave7_ripple: Some((
                        Wave7RippleId::TsfEmbargoNarShaddaa,
                        Some(rip.broker_stance),
                    )),
                });
            }
            Wave7RippleId::TsfEmbargoOnderon => {
                out.push(ResonanceMapFlashpoint {
                    planet: PLANET_ONDERON,
                    origin_planet: PLANET_CITADEL,
                    resonance: ResonanceId::TsfIntelCorridor,
                    fault_line: CausalFaultLine::IzizResonance,
                    status: ResonanceStatus::Active,
                    polarity: EchoPolarity::DissonantVoid,
                    intensity,
                    requires_goto: false,
                    label: "TSF Embargo: Iziz Customs Alert",
                    detail: "Iziz port authorities logged your Citadel docking ban while black-market brokers price the fallout.",
                    wave7_ripple: Some((Wave7RippleId::TsfEmbargoOnderon, None)),
                });
            }
            Wave7RippleId::SeveredThreadsDantooine => {
                out.push(ResonanceMapFlashpoint {
                    planet: PLANET_DANTOOINE,
                    origin_planet: PLANET_CITADEL,
                    resonance: ResonanceId::RepublicKhoondaBastion,
                    fault_line: CausalFaultLine::EcologicalPrecedent,
                    status: ResonanceStatus::Active,
                    polarity: EchoPolarity::DissonantVoid,
                    intensity,
                    requires_goto: false,
                    label: "Severed Contacts: Khoonda Fallout",
                    detail: "Dead keyholders broke Republic contact chains, leaving Khoonda garrison relays isolated and short on intel.",
                    wave7_ripple: Some((Wave7RippleId::SeveredThreadsDantooine, None)),
                });
            }
            Wave7RippleId::SeveredThreadsKorriban => {
                out.push(ResonanceMapFlashpoint {
                    planet: PLANET_KORRIBAN,
                    origin_planet: PLANET_CITADEL,
                    resonance: ResonanceId::ExchangeBloodFeud,
                    fault_line: CausalFaultLine::DisplacedTide,
                    status: ResonanceStatus::Active,
                    polarity: EchoPolarity::DarkNexus,
                    intensity,
                    requires_goto: false,
                    label: "Severed Contacts: Korriban Traffic",
                    detail: "Dead intermediaries left unmonitored Rim routes and Sith Academy beacons logging your hull on Korriban approaches.",
                    wave7_ripple: Some((Wave7RippleId::SeveredThreadsKorriban, None)),
                });
            }
            Wave7RippleId::OpposeForceCascadeReflection if rip.executed => {
                out.push(ResonanceMapFlashpoint {
                    planet: PLANET_TELOS,
                    origin_planet: PLANET_PERAGUS,
                    resonance: ResonanceId::LandCourtShockwave,
                    fault_line: CausalFaultLine::MachineEcho,
                    status: ResonanceStatus::Active,
                    polarity: EchoPolarity::DissonantVoid,
                    intensity: (0.62 + early_bonus).clamp(0.0, 0.92),
                    requires_goto: false,
                    label: "Oppose the Force: Material Ledger",
                    detail: "Logged every planetary link as fuel contracts, debt, and dead intermediaries -- zero credit given to the Force.",
                    wave7_ripple: Some((Wave7RippleId::OpposeForceCascadeReflection, None)),
                });
            }
            Wave7RippleId::OpposeForceCascadeReflection => {}
        }
    }

    // Add a faint Peragus->Telos anchor if Peragus disturbance resolved & no flashpoints yet
    if out.is_empty()
        && faction_bridge::read_raw_u8(runner, GLOBAL_DISTURB_106PER) >= STATE_COMBAT_DEFEATED
    {
        out.push(ResonanceMapFlashpoint {
            planet: PLANET_TELOS,
            origin_planet: PLANET_PERAGUS,
            resonance: ResonanceId::LandCourtShockwave,
            fault_line: CausalFaultLine::MachineEcho,
            status: ResonanceStatus::Sensed,
            polarity: EchoPolarity::DissonantVoid,
            intensity: 0.38,
            requires_goto: false,
            label: "Peragus-Telos Fuel Disruption",
            detail: "Peragus's destruction still disrupts Telos fuel lines. Decisions made here carry across the Rim.",
            wave7_ripple: None,
        });
    }

    // Keep ordering deterministic: highest intensity first, then ResonanceId, then planet.
    out.sort_by(|a, b| {
        b.intensity
            .total_cmp(&a.intensity)
            .then_with(|| a.resonance.cmp(&b.resonance))
            .then_with(|| a.planet.cmp(&b.planet))
    });
    let _ = PLANET_MALACHOR_V;
    out
}

/// Formats a pure-ASCII summary of the 5 Causal Fault Lines, active cascades, Wave 6/7 ripples,
/// and G0-T0 leverage.
pub fn format_resonance_ledger(runner: &Runner) -> String {
    let evals = evaluate_cascades(runner);
    let w7 = evaluate_wave7_ripples(runner);
    let fs_origin = force_sight_origin(runner);
    let goto_open = faction_bridge::is_goto_unlocked(runner);
    let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);
    let goto_standing = FactionStanding::from_score(FactionId::GotoShadowNetwork, goto_score, goto_open);

    let fs_str = match fs_origin {
        ForceSightOrigin::None => "INACTIVE (Requires Force Sight)",
        ForceSightOrigin::EarlyTankGolem => "ACTIVE (Telos Sublevel Awakening)",
        ForceSightOrigin::VisasOrKreia => "ACTIVE (Learned Force Sight)",
        ForceSightOrigin::Both => "ACTIVE (Early Awakening + Mastered Sight)",
    };

    let mut s = format!(
        "RESONANCE LEDGER\nSight: {}\nNetwork: {} ({:+}) | Directives: {}/6\n",
        fs_str,
        goto_standing.label(),
        goto_score,
        executed_directives_count(runner),
    );

    for fl in CausalFaultLine::ALL {
        let mut active_n = 0usize;
        let mut sensed_n = 0usize;
        for e in &evals {
            if e.def.fault_line == fl {
                match e.status {
                    ResonanceStatus::Active => active_n += 1,
                    ResonanceStatus::Sensed => sensed_n += 1,
                    ResonanceStatus::Dormant => {}
                }
            }
        }
        s.push_str(&format!(
            "  - {}: {} active, {} sensed\n",
            fl.label(),
            active_n,
            sensed_n
        ));
    }

    if w7[Wave7RippleId::TsfEmbargoNarShaddaa as usize].status == ResonanceStatus::Active {
        let stance = w7[Wave7RippleId::TsfEmbargoNarShaddaa as usize]
            .broker_stance
            .label();
        s.push_str(&format!(
            "Embargo Fallout: Nar Shaddaa ({}) | Onderon (Iziz Customs Alert)\n",
            stance
        ));
    }
    let cut_n = core::severed_thread_count(faction_bridge::read_raw_u8(runner, GLOBAL_THREADS_CUT));
    if cut_n > 0 {
        s.push_str(&format!(
            "Contact Fallout: {} slain keyholder(s) disrupting Dantooine & Korriban relays\n",
            cut_n
        ));
    }
    if is_opposing_force(runner) {
        let ref_state = if w7[Wave7RippleId::OpposeForceCascadeReflection as usize].executed {
            "Logged"
        } else {
            "Unlogged"
        };
        s.push_str(&format!(
            "Refusal Vector: Active (Alignment-Neutral; {})\n",
            ref_state
        ));
    }
    if (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MACRO_ECHO) != 0 {
        s.push_str("Macro-Echo Vector: CONVERGING BEYOND THE OUTER RIM\n");
    }
    s
}

// =================================================================================================
// 4. Programmatic KOTOR II `.dlg` Tree & `003ebo` Console Hook (`pr_goto_net`)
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

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn loc_ascii(text: &str) -> Option<LocText> {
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

fn entry_node(text: &str, script: &str, links: Vec<Link>) -> Node {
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

fn reply_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    entry_node(text, script, links)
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
        starting_count: starting.len() as u32,
        starting,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

/// Builds the dynamic, pure-ASCII **G0-T0 Shadow Network Command Console** (`pr_goto_net`) dialogue.
/// Pure Avellone-grade G0-T0 voice: clinical, dry, ruthlessly utilitarian, zero cliches.
pub fn build_goto_console_dlg(runner: &Runner) -> Dlg {
    let dir_count = executed_directives_count(runner);
    let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);
    let prosp = faction_bridge::read_raw_u8(runner, GLOBAL_CIT_PROSP);
    let stab = faction_bridge::read_raw_u8(runner, GLOBAL_REP_STABILITY);
    let ledger = format_resonance_ledger(runner);

    let root_text = format!(
        "G0-T0 terminal online. Citadel trade stands at {}%, Republic stability at {}%, leverage at {:+} ({}/6 directives).",
        prosp, stab, goto_score, dir_count
    );

    let entries = vec![
        // E0: Main console root
        entry_node(
            &root_text,
            S_ACT_SYNC_RES,
            vec![
                rlink(0),               // Directives menu
                link(1, S_CHK_FS_ON),   // Force Sight Resonance Ledger (when active)
                link(2, S_CHK_FS_OFF),  // Resonance note when Force Sight not yet awakened
                link(3, S_CHK_ASCEND),  // Ascendant contingency telemetry check
                link(14, S_CHK_OPP_REF), // Alignment-orthogonal [Oppose the Force] reflection
                link(15, S_CHK_W7_EMB), // TSF Embargo fallout check
                link(16, S_CHK_W7_THR), // Severed Threads fallout check
                rlink(4),               // Exit
            ],
        ),
        // E1: Directives sub-menu
        entry_node(
            "Six operations are queued in the ledger. Each moves credits, manifests, or silence where diplomacy fails.",
            "",
            vec![
                link(5, S_DIR_AVAIL_0),
                link(6, S_DIR_AVAIL_1),
                link(7, S_DIR_AVAIL_2),
                link(8, S_DIR_AVAIL_3),
                link(9, S_DIR_AVAIL_4),
                link(10, S_DIR_AVAIL_5),
                rlink(11), // Back
            ],
        ),
        // E2: Force Sight Resonance Ledger active readout
        entry_node(
            &ledger,
            S_ACT_SYNC_RES,
            vec![
                link(12, S_CHK_MAC_WIS),
                link(13, S_CHK_MAC_INT),
                link(14, S_CHK_OPP_REF),
                rlink(11),
                rlink(4),
            ],
        ),
        // E3: Force Sight inactive note
        entry_node(
            "My models flag clustering anomalies across Telos, Nar Shaddaa, and Onderon, but sensors cannot read the link. Return if your Jedi sight recovers.",
            "",
            vec![rlink(11), rlink(4)],
        ),
        // E4: Ascendant contingency briefing (`PR_REP_GOTO >= 35`)
        entry_node(
            "Leverage passed the Ascendant threshold. If Nihilus moves on Telos, my fuel-line transponders will strip his dorsal guns before you board.",
            S_ACT_SYNC_RES,
            vec![rlink(11), rlink(4)],
        ),
        // E5..E10: Execution confirmation readouts for Directives 0..5
        entry_node(SHADOW_DIRECTIVES[0].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[1].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[2].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[3].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[4].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[5].execution_report, "", vec![rlink(11), rlink(4)]),
        // E11: Macro-Echo Synthesis (WIS 16 + Force Sight -> PR_CYCLE_MASK_A bit 7; Wave 5 pr_w5_res01 VERBATIM FROZEN)
        entry_node(
            "Intriguing. You describe an outward resonance pull beyond the Outer Rim, and my long-range HoloNet relays do register an unexplained harmonic drift past Republic border buoys. Whatever your Force Sight hears, the shocks from Peragus and Telos are not fading -- they are traveling outward toward an unseen receiver.",
            "",
            vec![rlink(11), rlink(4)],
        ),
        // E12: Macro-Echo Synthesis (INT 16 + Force Sight -> PR_CYCLE_MASK_A bit 7; Wave 5 pr_w5_res02 VERBATIM FROZEN)
        entry_node(
            "Cross-correlating your vector projection against forty years of Republic trade collapses yields a troubling fit. The fault lines do not dissipate with distance; they converge on bearings beyond the Unknown Regions frontier. If an external actor is harvesting galactic instability, my stabilization projections will require revision.",
            "",
            vec![rlink(11), rlink(4)],
        ),
        // E13: Wave 7 [Oppose the Force] alignment-orthogonal reflection (pr_w7_res01, canonical_no_clone=true)
        entry_node(WAVE7_RESONANCE_VO_NOTES[0].text, "", vec![rlink(11), rlink(4)]),
        // E14: Wave 7 TSF Docking Embargo fallout report (pr_w7_res02, canonical_no_clone=true)
        entry_node(WAVE7_RESONANCE_VO_NOTES[1].text, "", vec![rlink(11), rlink(4)]),
        // E15: Wave 7 Severed Threads fallout report (pr_w7_res03, canonical_no_clone=true)
        entry_node(WAVE7_RESONANCE_VO_NOTES[2].text, "", vec![rlink(11), rlink(4)]),
    ];

    let cost_label = |d: ShadowDirective| -> String {
        let c = directive_effective_cost(runner, d);
        let hint = match d {
            ShadowDirective::HuttFuelRedirect => "Hutts/TSF/Ithorians/Republic + Fuel",
            ShadowDirective::SeroccoCitadelLevy => "Serocco/Refugees/TSF Militia",
            ShadowDirective::CzerkaBoardLeverage => "Czerka/Ithorians/Republic Audit",
            ShadowDirective::ExchangeTsfIntelLaundering => "TSF/Exchange/Republic Spine Truce",
            ShadowDirective::OnderonCovertSupply => "Onderon/Mandalorians/Republic Drop",
            ShadowDirective::OrbitalTradeHubSurge => "Citadel Trade Hub +14% Surge",
        };
        if c == 0 {
            format!("[{}] {} (0 cr - Waived) -- {}", d.spec().code, d.spec().title, hint)
        } else {
            format!("[{}] {} ({} cr) -- {}", d.spec().code, d.spec().title, c, hint)
        }
    };

    let replies = vec![
        reply_node("Open Covert Shadow Directives.", "", vec![rlink(1)]),
        reply_node("[Force Sight] Open the Rim telemetry and cascade ledger.", "", vec![rlink(2)]),
        reply_node("Query cross-planet logistics anomalies.", "", vec![rlink(3)]),
        reply_node("[Ascendant Network] Review Telos contingency transponders.", "", vec![rlink(4)]),
        reply_node("Log out.", "", vec![]),
        reply_node(&cost_label(ShadowDirective::HuttFuelRedirect), S_DIR_EXEC_0, vec![rlink(5)]),
        reply_node(&cost_label(ShadowDirective::SeroccoCitadelLevy), S_DIR_EXEC_1, vec![rlink(6)]),
        reply_node(&cost_label(ShadowDirective::CzerkaBoardLeverage), S_DIR_EXEC_2, vec![rlink(7)]),
        reply_node(&cost_label(ShadowDirective::ExchangeTsfIntelLaundering), S_DIR_EXEC_3, vec![rlink(8)]),
        reply_node(&cost_label(ShadowDirective::OnderonCovertSupply), S_DIR_EXEC_4, vec![rlink(9)]),
        reply_node(&cost_label(ShadowDirective::OrbitalTradeHubSurge), S_DIR_EXEC_5, vec![rlink(10)]),
        reply_node("Return to main terminal menu.", "", vec![rlink(0)]),
        reply_node(
            "[Wisdom 16 / Force Sight] Check the outer-buoy HoloNet lag against your fuel-diversion timestamps -- the signal drift moves outbound past Republic space, not back toward Telos.",
            S_ACT_MAC_WIS,
            vec![rlink(11)],
        ),
        reply_node(
            "[Intelligence 16 / Force Sight] Plot forty years of Republic trade-collapse intervals against your fuel and shipping diversions -- every vector converges past the Unknown Regions border.",
            S_ACT_MAC_INT,
            vec![rlink(12)],
        ),
        reply_node(
            "[Oppose the Force] Drop the Force talk. These links are fuel contracts, debt, and dead intermediaries -- not destiny.",
            S_ACT_OPP_REF,
            vec![rlink(13)],
        ),
        reply_node(
            "Check how the TSF docking ban is playing on Nar Shaddaa and Onderon.",
            "",
            vec![rlink(14)],
        ),
        reply_node(
            "Check the fallout from the contacts I cut down.",
            "",
            vec![rlink(15)],
        ),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Registers the dynamic G0-T0 Shadow Network Console dialogue (`pr_goto_net`).
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let dlg = build_goto_console_dlg(runner);
    runner.server.dialogue.register_custom_dlg(DLG_GOTO_CONSOLE, dlg);
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    for &oid in &area.list {
        if let Some(Thing::Placeable(p)) = area.get(oid)
            && p.object.tag.eq_ignore_ascii_case(tag)
        {
            return Some(oid.0);
        }
    }
    None
}

fn resref16(s: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

fn spawn_goto_console(runner: &mut Runner) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, TAG_GOTO_CONSOLE.as_bytes()) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_GOTO_CONSOLE.as_bytes().to_vec();
    p.template = resref16("plc_comppnl");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"G0-T0 Shadow Network Console".to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_COMP_DARK;
    p.object.set_position(EBO_GOTO_CONSOLE_POS.map(f32::to_bits), false);
    let bearing = FRAC_PI_2;
    p.object
        .set_orientation([-bearing.sin(), bearing.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing.to_bits();
    let angle =
        (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = 5;
    p.useable = 1;
    p.object.plot = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    for slot in &mut p.scripts {
        slot.clear();
    }
    p.scripts[12] = S_OBJ_GOTO_NET.as_bytes().to_vec();
    p.conversation = resref16(DLG_GOTO_CONSOLE);

    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file =
            |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    (id.0, true)
}

/// Ensures globals, Force Sight cascade sync, and the `003ebo` G0-T0 Shadow Network Console
/// (STRICTLY gated on `faction_bridge::is_goto_unlocked` so early `003ebo` stays 100% vanilla).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let _ = evaluate_and_execute_cascades(runner);
    let module = active_module_lower(runner);
    if module == "003ebo" && faction_bridge::is_goto_unlocked(runner) {
        register_dialogues(runner);
        let (_, spawned) = spawn_goto_console(runner);
        return usize::from(spawned);
    }
    0
}

/// Dispatches `pr_g0n_use` placeable `OnUsed` using `dialogue::begin` with `dialogue::start` fallback.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_GOTO_NET {
        return false;
    }
    if !faction_bridge::is_goto_unlocked(runner) {
        return true;
    }
    register_dialogues(runner);
    let Some(speaker) = runner
        .server
        .party
        .controlled
        .or_else(|| crate::disturbances::exile_pc(runner))
    else {
        return true;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, DLG_GOTO_CONSOLE, speaker) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, speaker, DLG_GOTO_CONSOLE, 0);
    }
    true
}

fn can_run_directive(runner: &Runner, d: ShadowDirective) -> bool {
    faction_bridge::is_goto_unlocked(runner)
        && !is_directive_executed(runner, d)
        && pc_credits(runner) >= directive_effective_cost(runner, d)
}

fn award_xp_to_exile(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        owner,
    );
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

/// Returns `true` if `PR_CYCLE_MASK_A` bit 7 (`0x80`, Macro-Echo Synthesis) can be committed.
pub fn can_synthesize_macro_echo(runner: &Runner, use_int: bool) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    let effective_stat = if use_int {
        exile_effective_intelligence(runner)
    } else {
        exile_effective_wisdom(runner)
    };
    core::can_commit_macro_echo(MacroEchoGateInput {
        exile_controlled: runner.server.party.controlled_creature() == exile,
        has_force_sight: has_active_force_sight(runner),
        already_synthesized: (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A)
            & CYCLE_A_MACRO_ECHO)
            != 0,
        effective_stat,
        threshold: 16,
    })
}

/// Returns `true` if the one-time alignment-orthogonal `[Oppose the Force]` console reflection
/// (`PR_RES_EXEC_B` bit 7 `0x80`) can be committed by the Exile.
pub fn can_commit_oppose_force_reflection(runner: &Runner) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    core::can_commit_oppose_reflection(OpposeReflectionGateInput {
        exile_controlled: runner.server.party.controlled_creature() == exile,
        opposes_force: is_opposing_force(runner),
        already_reflected: (faction_bridge::read_raw_u8(runner, GLOBAL_RES_EXEC_B)
            & WAVE7_BIT_OPPOSE_REFLECT)
            != 0,
    })
}

fn commit_macro_echo_synthesis(runner: &mut Runner, owner: u32, use_int: bool) {
    ensure_globals(runner);
    if !can_synthesize_macro_echo(runner, use_int) {
        return;
    }
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    faction_bridge::write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cur | CYCLE_A_MACRO_ECHO);
    award_xp_to_exile(runner, owner, 400);
    if use_int && faction_bridge::is_goto_unlocked(runner) {
        let _ = faction_bridge::adjust_rep_with_notice(
            runner,
            FactionId::GotoShadowNetwork,
            4,
            "Macro-Echo Vector Analysis",
        );
    }
    runner.server.barks.said.push(Said::Log {
        line: b"Rim Vector logged: Trade-collapse intervals and HoloNet relay lag converge past Republic border buoys."
            .to_vec(),
    });
}

fn commit_oppose_force_reflection(runner: &mut Runner, owner: u32) {
    ensure_globals(runner);
    if !can_commit_oppose_force_reflection(runner) {
        return;
    }
    if set_exec_b_flag(runner, WAVE7_BIT_OPPOSE_REFLECT) {
        // Strictly alignment-orthogonal: ZERO good_evil shift, ZERO PR_UNDIVIDED_PTS shift!
        award_xp_to_exile(runner, owner, 300);
        runner.server.barks.said.push(Said::Log {
            line: b"Reflection logged: You read the Rim's fallout as leverage and consequence, not the Force's will."
                .to_vec(),
        });
    }
}

/// Dispatches G0-T0 Shadow Network Console conditionals and directive action scripts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_DIR_AVAIL_0 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::HuttFuelRedirect)))),
        S_DIR_AVAIL_1 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::SeroccoCitadelLevy)))),
        S_DIR_AVAIL_2 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::CzerkaBoardLeverage)))),
        S_DIR_AVAIL_3 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::ExchangeTsfIntelLaundering)))),
        S_DIR_AVAIL_4 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::OnderonCovertSupply)))),
        S_DIR_AVAIL_5 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::OrbitalTradeHubSurge)))),
        S_CHK_FS_ON => Some(Some(i32::from(has_active_force_sight(runner)))),
        S_CHK_FS_OFF => Some(Some(i32::from(!has_active_force_sight(runner)))),
        S_CHK_ASCEND => Some(Some(i32::from(
            faction_bridge::is_goto_unlocked(runner)
                && faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork) >= GOTO_ASCENDANT_MIN,
        ))),
        S_CHK_MAC_WIS => Some(Some(i32::from(can_synthesize_macro_echo(runner, false)))),
        S_CHK_MAC_INT => Some(Some(i32::from(can_synthesize_macro_echo(runner, true)))),
        S_CHK_OPP_REF => Some(Some(i32::from(can_commit_oppose_force_reflection(runner)))),
        S_CHK_W7_EMB => {
            let w7 = evaluate_wave7_ripples(runner);
            let active = w7[Wave7RippleId::TsfEmbargoNarShaddaa as usize].status
                == ResonanceStatus::Active;
            Some(Some(i32::from(active)))
        }
        S_CHK_W7_THR => {
            let w7 = evaluate_wave7_ripples(runner);
            let active = w7[Wave7RippleId::SeveredThreadsDantooine as usize].status
                == ResonanceStatus::Active;
            Some(Some(i32::from(active)))
        }
        S_DIR_EXEC_0 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::HuttFuelRedirect);
            Some(None)
        }
        S_DIR_EXEC_1 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::SeroccoCitadelLevy);
            Some(None)
        }
        S_DIR_EXEC_2 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::CzerkaBoardLeverage);
            Some(None)
        }
        S_DIR_EXEC_3 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::ExchangeTsfIntelLaundering);
            Some(None)
        }
        S_DIR_EXEC_4 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::OnderonCovertSupply);
            Some(None)
        }
        S_DIR_EXEC_5 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::OrbitalTradeHubSurge);
            Some(None)
        }
        S_ACT_SYNC_RES => {
            let _ = evaluate_and_execute_cascades(runner);
            Some(None)
        }
        S_ACT_MAC_WIS => {
            commit_macro_echo_synthesis(runner, owner, false);
            Some(None)
        }
        S_ACT_MAC_INT => {
            commit_macro_echo_synthesis(runner, owner, true);
            Some(None)
        }
        S_ACT_OPP_REF => {
            commit_oppose_force_reflection(runner, owner);
            Some(None)
        }
        _ => None,
    }
}

fn bump_u8_clamped(runner: &mut Runner, key: &str, delta: u8, cap: u8) -> u8 {
    let cur = faction_bridge::read_raw_u8(runner, key);
    let next = cur.saturating_add(delta).min(cap);
    faction_bridge::write_raw_u8(runner, key, next);
    next
}

// =================================================================================================
// Unit Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faction_bridge::COURT_RULING_ITHORIANS;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module: &str, gold: u32) -> Runner {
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

    fn unlock_goto(r: &mut Runner) {
        faction_bridge::write_raw_u8(r, GLOBAL_GOTO_UNLOCKED, 1);
    }

    #[test]
    fn globals_resrefs_and_all_prose_strictly_obey_ascii_and_length_invariants() {
        for key in ALL_RESONANCE_GLOBAL_KEYS {
            assert!(!key.is_empty() && key.len() <= 21, "global `{key}` > 21B");
            assert!(key.is_ascii());
        }
        for res in ALL_RESONANCE_RESREFS {
            assert!(!res.is_empty() && res.len() <= 16, "resref `{res}` > 16B");
            assert!(
                res.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            );
        }
        for d in &SHADOW_DIRECTIVES {
            assert!(d.title.is_ascii() && d.briefing.is_ascii() && d.execution_report.is_ascii());
            assert!(!d.briefing.contains("003ebo") && !d.briefing.contains("202tel"));
            assert!(!d.execution_report.contains("PR_"));
        }
        for c in &RESONANCE_CASCADES {
            assert!(c.title.is_ascii() && c.sense_vision.is_ascii() && c.mutation_effect.is_ascii());
            assert!(!c.sense_vision.contains("301nar") && !c.mutation_effect.contains("851nih"));
        }
        for fl in CausalFaultLine::ALL {
            assert!(fl.label().is_ascii() && fl.summary().is_ascii());
        }

        let mut r = make_runner("003ebo", 5000);
        unlock_goto(&mut r);
        let dlg = build_goto_console_dlg(&r);
        assert!(dlg.ok && dlg.stage == Stage::Done);
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.sound, [0; 16], "E{i} must obey Rule 10 empty sound");
            assert_eq!(e.sound_exists, 0);
            let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
            assert!(txt.is_ascii(), "E{i} must be pure ASCII");
            assert!(!txt.contains("003ebo") && !txt.contains("PR_"), "E{i} leaked dev ID");
        }
        for (i, rep) in dlg.replies.iter().enumerate() {
            assert_eq!(rep.sound, [0; 16], "R{i} must obey Rule 10 empty sound");
            let txt = String::from_utf8_lossy(&rep.text.as_ref().unwrap().strings[0].1);
            assert!(txt.is_ascii(), "R{i} must be pure ASCII");
        }
    }

    #[test]
    fn macro_echo_synthesis_enforces_force_sight_wis_int_and_never_writes_cycle_mask_b() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);
        unlock_goto(&mut r);

        // 1. Default INT 10 / WIS 10 + NO Force Sight -> both gates locked and raw actions no-op!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_MAC_INT, 0), Some(None));
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(faction_bridge::read_raw_u8(&r, "PR_CYCLE_MASK_B"), 0);

        // 2. Grant Force Sight + INT 16 (WIS still 12) -> INT Macro-Echo unlocks, WIS stays locked!
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        let pc_id = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            // GFF order: [STR, DEX, INT, WIS, CON, CHA]
            c.data.stats.abilities = [10, 10, 16, 12, 10, 10];
        }
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_INT, 0), Some(Some(1)));

        // Commit Macro-Echo Synthesis via INT 16 reply -> sets PR_CYCLE_MASK_A bit 7 (0x80) idempotently,
        // leaves PR_CYCLE_MASK_B strictly untouched (owned by cycles_echoes.rs Tier 4!), and stays
        // alignment-neutral (zero forced Purple center-pull on factual deductions)!
        assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_MAC_INT, 0), Some(None));
        assert_ne!(
            faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MACRO_ECHO,
            0
        );
        assert_eq!(
            faction_bridge::read_raw_u8(&r, "PR_CYCLE_MASK_B"),
            0,
            "resonance_cascades must NEVER write PR_CYCLE_MASK_B (cycles_echoes.rs owns Tier 4 0x20)"
        );
        assert_eq!(
            faction_bridge::read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS),
            0,
            "factual Macro-Echo deduction must not trigger Purple center-pull"
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_g0n_rap", 0), None);
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_g0n_arap", 0), None);

        let ledger = format_resonance_ledger(&r);
        assert!(ledger.contains("CONVERGING BEYOND THE OUTER RIM"));
        assert!(!ledger.contains("CLANGOROUS RAPTURE PERCEIVED"));
        assert!(ledger.is_ascii());
    }

    #[test]
    fn goto_console_strictly_locked_pre_recruitment_and_spawns_once_unlocked() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);

        // Before G0-T0 joins: console must NOT spawn and directives MUST fail with GotoLocked!
        assert!(!faction_bridge::is_goto_unlocked(&r));
        assert_eq!(ensure_module_hooks(&mut r), 0);
        assert!(find_placeable_by_tag(&r, TAG_GOTO_CONSOLE.as_bytes()).is_none());
        assert_eq!(
            execute_shadow_directive(&mut r, ShadowDirective::HuttFuelRedirect),
            Err(DirectiveError::GotoLocked)
        );

        // Once G0-T0 joins: console spawns cleanly and idempotently on 003ebo!
        unlock_goto(&mut r);
        assert_eq!(ensure_module_hooks(&mut r), 1);
        assert_eq!(ensure_module_hooks(&mut r), 0, "second spawn pass must be idempotent");
        let cid = find_placeable_by_tag(&r, TAG_GOTO_CONSOLE.as_bytes()).expect("pr_goto_net spawned");
        assert!(run_custom_object_script(&mut r, S_OBJ_GOTO_NET, cid));
    }

    #[test]
    fn all_six_directives_steer_all_eleven_other_factions_prosperity_and_stability_idempotently() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);
        unlock_goto(&mut r);

        let before_prosp = faction_bridge::read_raw_u8(&r, GLOBAL_CIT_PROSP);
        let before_stab = faction_bridge::read_raw_u8(&r, GLOBAL_REP_STABILITY);

        for d in ShadowDirective::ALL {
            let out = execute_shadow_directive(&mut r, d)
                .unwrap_or_else(|e| panic!("directive {d:?} failed: {e:?}"));
            assert!(is_directive_executed(&r, d));
            assert!(out.new_goto_score > 0);
            // Re-executing must fail idempotently!
            assert_eq!(
                execute_shadow_directive(&mut r, d),
                Err(DirectiveError::AlreadyExecuted)
            );
        }

        assert_eq!(executed_directives_count(&r), 6);
        assert!(faction_bridge::read_raw_u8(&r, GLOBAL_CIT_PROSP) > before_prosp + 30);
        assert!(faction_bridge::read_raw_u8(&r, GLOBAL_REP_STABILITY) > before_stab + 20);

        // Verify ALL 12 factions (G0-T0 + all 11 other factions!) were directly steered!
        for f in FactionId::ALL {
            let score = faction_bridge::get_rep(&r, f);
            assert_ne!(score, 0, "faction {f:?} must be steered by the 6 Shadow Directives");
        }
        // G0-T0 reaches Ascendant (+35) across all 6 directives (6+6+6+7+7+8 = +40)!
        assert!(faction_bridge::get_rep(&r, FactionId::GotoShadowNetwork) >= GOTO_ASCENDANT_MIN);
    }

    #[test]
    fn early_tank_golem_force_sight_and_visas_both_activate_resonances_and_map_flashpoints() {
        let mut r = make_runner("301nar", 2000);
        ensure_globals(&mut r);

        // Set early Telos Exchange favor (+20) and Land Court ruling, WITHOUT Force Sight yet.
        let _ = faction_bridge::set_rep(&mut r, FactionId::Exchange, 20);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_COURT_RULING, COURT_RULING_ITHORIANS);

        assert!(!has_active_force_sight(&r));
        assert!(resonance_map_flashpoints(&r).is_empty(), "Map flashpoints must stay hidden without Force Sight");
        assert!(evaluate_and_execute_cascades(&mut r).is_empty());

        // Awaken Early Force Sight via Telos Tank Golem (`PR_TEL_GOLEM_FSIGHT = 1`, without Visas!).
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        assert_eq!(force_sight_origin(&r), ForceSightOrigin::EarlyTankGolem);
        assert!(has_active_force_sight(&r));

        let fired = evaluate_and_execute_cascades(&mut r);
        assert!(fired.contains(&ResonanceId::TelosExchangeConduit));
        assert!(fired.contains(&ResonanceId::LandCourtShockwave));
        assert!(is_resonance_recorded(&r, ResonanceId::TelosExchangeConduit));
        assert!(is_cascade_executed(&r, ResonanceId::TelosExchangeConduit));

        // Second execution pass is strictly idempotent (zero re-fires!).
        assert!(evaluate_and_execute_cascades(&mut r).is_empty());

        // Midgame Nar Shaddaa module query surfaces active Exchange Conduit mutation!
        let nar_muts = active_mutations_for_module(&r, "301nar");
        assert!(nar_muts.iter().any(|m| m.resonance == ResonanceId::TelosExchangeConduit));

        // Pure-Rust Galaxy Map flashpoints report active Telos/Nar Shaddaa resonances cleanly!
        let fps = resonance_map_flashpoints(&r);
        assert!(fps.iter().any(|fp| fp.resonance == ResonanceId::TelosExchangeConduit && fp.planet == PLANET_NAR_SHADDAA && fp.status == ResonanceStatus::Active));
        assert!(fps.iter().any(|fp| fp.resonance == ResonanceId::LandCourtShockwave && fp.planet == PLANET_CITADEL && fp.status == ResonanceStatus::Active));
    }

    #[test]
    fn master_palindrome_cascade_requires_force_sight_ascendant_goto_and_three_active_resonances() {
        let mut r = make_runner("003ebo", 8000);
        ensure_globals(&mut r);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_FORCE_SIGHT, 1);
        unlock_goto(&mut r);

        // Seed 3 foundational resonances + push G0-T0 to Ascendant (+35) via directives!
        let _ = faction_bridge::set_rep(&mut r, FactionId::Tsf, 30);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Hutts, 25);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Mandalorians, 25);
        let _ = faction_bridge::set_rep(&mut r, FactionId::GotoShadowNetwork, 20);

        // Not Ascendant yet (+20 < +35) -> ShadowHandOverTelos is Sensed, NOT Active!
        let pre = evaluate_cascades(&r);
        let pal_pre = pre.iter().find(|e| e.def.id == ResonanceId::ShadowHandOverTelos).unwrap();
        assert_eq!(pal_pre.status, ResonanceStatus::Sensed);

        // Bring G0-T0 to Ascendant (+35) -> ShadowHandOverTelos ignites and writes PR_RESONANCE_B / PR_RES_EXEC_B bit 3!
        let _ = faction_bridge::set_rep(&mut r, FactionId::GotoShadowNetwork, 38);
        let fired = evaluate_and_execute_cascades(&mut r);
        assert!(fired.contains(&ResonanceId::ShadowHandOverTelos));
        assert!(is_resonance_recorded(&r, ResonanceId::ShadowHandOverTelos));
        assert!(is_cascade_executed(&r, ResonanceId::ShadowHandOverTelos));
        assert_ne!(faction_bridge::read_raw_u8(&r, GLOBAL_RESONANCE_B) & (1 << 3), 0);
        assert_ne!(faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B) & (1 << 3), 0);

        let rav_muts = active_mutations_for_module(&r, "851nih");
        assert_eq!(rav_muts.len(), 1);
        assert_eq!(rav_muts[0].resonance, ResonanceId::ShadowHandOverTelos);
    }

    #[test]
    fn dialogue_links_scripts_waivers_onderon_reactivity_and_spoiler_guard_work() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);

        // Pre-G0-T0 spoiler check: RefugeeSerrocoAccord seed met (+20 Serocco) + Force Sight ON,
        // G0-T0 NOT recruited -> flashpoint is Sensed, and MUST NOT leak "G0-T0" by name!
        faction_bridge::write_raw_u8(&mut r, GLOBAL_FORCE_SIGHT, 1);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Serroco, 20);
        let fps = resonance_map_flashpoints(&r);
        let ref_fp = fps
            .iter()
            .find(|fp| fp.resonance == ResonanceId::RefugeeSerrocoAccord)
            .expect("RefugeeSerrocoAccord should be sensed with Force Sight");
        assert_eq!(ref_fp.status, ResonanceStatus::Sensed);
        assert!(
            !ref_fp.detail.contains("G0-T0") && !ref_fp.label.contains("G0-T0"),
            "Pre-recruitment flashpoint must never spoil G0-T0"
        );

        // Unlock G0-T0 and validate full dialogue graph bounds & script execution!
        unlock_goto(&mut r);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Hutts, 20);
        assert_eq!(
            directive_effective_cost(&r, ShadowDirective::HuttFuelRedirect),
            0,
            "Hutt standing >= 15 must waive HuttFuelRedirect brokerage fee"
        );
        let dlg = build_goto_console_dlg(&r);
        for st in &dlg.starting {
            assert!((st.index as usize) < dlg.entries.len());
        }
        for e in &dlg.entries {
            for lk in &e.links {
                assert!((lk.index as usize) < dlg.replies.len(), "entry link out of range");
            }
        }
        for rep in &dlg.replies {
            for lk in &rep.links {
                assert!((lk.index as usize) < dlg.entries.len(), "reply link out of range");
            }
        }

        // Script conditionals & execution via run_custom_dialogue_script
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_FS_ON, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_FS_OFF, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_DIR_AVAIL_0, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_DIR_EXEC_0, 0), Some(None));
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_DIR_AVAIL_0, 0),
            Some(Some(0)),
            "Executed directive must immediately lock out of dialogue menu"
        );
        assert_eq!(pc_credits(&r), 5000, "Waived HuttFuelRedirect must spend 0 cr");

        // OnderonCovertSupply reacts to pro-Separatist alignment!
        let _ = faction_bridge::set_rep(&mut r, FactionId::OnderonSeparatists, 20);
        let _ = faction_bridge::set_rep(&mut r, FactionId::OnderonRoyalists, 0);
        let _ = execute_shadow_directive(&mut r, ShadowDirective::OnderonCovertSupply).unwrap();
        assert_eq!(faction_bridge::get_rep(&r, FactionId::OnderonSeparatists), 29);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::OnderonRoyalists), -4);
    }

    #[test]
    fn live_003ebo_goto_console_spawns_grounded_on_real_walkmesh() {
        let game = std::path::PathBuf::from(
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        );
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "003ebo").expect("load 003ebo");
        let mut r = Runner::new(server, defs);
        // Locked pre-G0-T0: spawns 0
        assert_eq!(ensure_module_hooks(&mut r), 0);
        // Unlocked once G0-T0 joins: spawns grounded on real 003ebo walkmesh & clear of doors!
        unlock_goto(&mut r);
        assert_eq!(ensure_module_hooks(&mut r), 1);
        let area = r.server.area.as_ref().unwrap();
        let pt = [
            EBO_GOTO_CONSOLE_POS[0],
            EBO_GOTO_CONSOLE_POS[1],
            EBO_GOTO_CONSOLE_POS[2] + 0.3,
        ];
        assert!(
            area.walkmesh.position_walkable(pt).unwrap_or(false),
            "pr_goto_net at {EBO_GOTO_CONSOLE_POS:?} is NOT walkable in 003ebo!"
        );
        let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
        assert!(
            (EBO_GOTO_CONSOLE_POS[2] - wz).abs() < 0.06,
            "pr_goto_net z={} vs 003ebo wok z={wz}",
            EBO_GOTO_CONSOLE_POS[2]
        );
        // Verify clear of all existing vanilla 003ebo doors/placeables/creatures (avoid overlap)
        for &oid in &area.list {
            let other_pos = match area.get(oid) {
                Some(Thing::Placeable(p)) if !p.object.tag.eq_ignore_ascii_case(TAG_GOTO_CONSOLE.as_bytes()) => {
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
            if let Some((tag, op)) = other_pos {
                let dxy = ((op[0] - EBO_GOTO_CONSOLE_POS[0]).powi(2)
                    + (op[1] - EBO_GOTO_CONSOLE_POS[1]).powi(2))
                .sqrt();
                assert!(
                    dxy >= 1.2,
                    "pr_goto_net too close ({dxy:.2} m) to vanilla 003ebo object `{tag}` at {op:?}"
                );
            }
        }
    }

    #[test]
    fn wave7_pure_core_evaluator_obeys_entry_107_without_engine_state() {
        assert_eq!(ForceSightOrigin::from_flags(false, false), ForceSightOrigin::None);
        assert!(!ForceSightOrigin::None.is_active());
        assert!(ForceSightOrigin::from_flags(true, false).is_active());
        assert_eq!(ForceSightOrigin::from_flags(true, true), ForceSightOrigin::Both);

        // Canonical cascade gate: blocked by Force Sight vs blocked by network vs Active.
        let blocked_fs = core::evaluate_cascade_gate(CascadeGateInput {
            base_seed: true,
            has_force_sight: false,
            requires_network: false,
            network_open: false,
            network_score: 0,
            min_network_score: 0,
            other_active: 0,
            min_other_active: 0,
            already_executed: false,
        });
        assert_eq!(blocked_fs.status, ResonanceStatus::Dormant);
        assert!(blocked_fs.blocked_by_force_sight && !blocked_fs.blocked_by_network);

        let sensed_net = core::evaluate_cascade_gate(CascadeGateInput {
            base_seed: true,
            has_force_sight: true,
            requires_network: true,
            network_open: false,
            network_score: 0,
            min_network_score: 0,
            other_active: 0,
            min_other_active: 0,
            already_executed: false,
        });
        assert_eq!(sensed_net.status, ResonanceStatus::Sensed);
        assert!(sensed_net.blocked_by_network);

        // Macro-Echo & Oppose-the-Force pure predicates.
        assert!(core::can_commit_macro_echo(MacroEchoGateInput {
            exile_controlled: true,
            has_force_sight: true,
            already_synthesized: false,
            effective_stat: 16,
            threshold: 16,
        }));
        assert!(!core::can_commit_macro_echo(MacroEchoGateInput {
            exile_controlled: false,
            has_force_sight: true,
            already_synthesized: false,
            effective_stat: 18,
            threshold: 16,
        }));
        assert!(core::can_commit_oppose_reflection(OpposeReflectionGateInput {
            exile_controlled: true,
            opposes_force: true,
            already_reflected: false,
        }));
        assert!(!core::can_commit_oppose_reflection(OpposeReflectionGateInput {
            exile_controlled: true,
            opposes_force: true,
            already_reflected: true,
        }));

        // Wave 7 pure ripple solver across calm vs embargo + severed threads + oppose_force.
        let calm = core::evaluate_wave7_ripples(Wave7RippleInput {
            has_force_sight: false,
            network_open: false,
            tsf_rep: 0,
            exchange_rep: 0,
            hutt_rep: 0,
            threads_cut_mask: 0,
            tsf_heat: 0,
            telos_dock_port: 0,
            opposes_force: false,
            exec_b_mask: 0,
            good_evil: 50,
        });
        assert!(calm.iter().all(|e| e.status == ResonanceStatus::Dormant));
        assert!(calm.iter().all(|e| e.alignment_delta == 0 && e.undivided_delta == 0));

        // Off-world hub heat alone (e.g. Dantooine fight with TSF +20 & port 0) must NOT fabricate
        // a Citadel TSF Docking Embargo!
        let offworld_heat = core::evaluate_wave7_ripples(Wave7RippleInput {
            has_force_sight: true,
            network_open: true,
            tsf_rep: 20,
            exchange_rep: 0,
            hutt_rep: 0,
            threads_cut_mask: 0,
            tsf_heat: 5,
            telos_dock_port: 0,
            opposes_force: false,
            exec_b_mask: 0,
            good_evil: 50,
        });
        assert_eq!(offworld_heat[Wave7RippleId::TsfEmbargoNarShaddaa as usize].status, ResonanceStatus::Dormant);
        assert_eq!(offworld_heat[Wave7RippleId::TsfEmbargoOnderon as usize].status, ResonanceStatus::Dormant);

        let storm = core::evaluate_wave7_ripples(Wave7RippleInput {
            has_force_sight: true,
            network_open: true,
            tsf_rep: -30,
            exchange_rep: 14,
            hutt_rep: 0,
            threads_cut_mask: core::THREAD_BIT_DANTOOINE_KHOONDA | core::THREAD_BIT_CITADEL_MASSACRE,
            tsf_heat: 4,
            telos_dock_port: 3,
            opposes_force: true,
            exec_b_mask: 0,
            good_evil: 95,
        });
        for e in storm {
            if e.id == Wave7RippleId::OpposeForceCascadeReflection {
                // Before WAVE7_BIT_OPPOSE_REFLECT is committed, Oppose stays Sensed (never Active!).
                assert_eq!(e.status, ResonanceStatus::Sensed);
            } else {
                assert_eq!(e.status, ResonanceStatus::Active);
            }
            assert_eq!(e.alignment_delta, 0);
            assert_eq!(e.undivided_delta, 0);
            assert_eq!(e.broker_stance, EmbargoBrokerStance::SmugglerCover);
        }
        let storm_committed = core::evaluate_wave7_ripples(Wave7RippleInput {
            has_force_sight: true,
            network_open: true,
            tsf_rep: -30,
            exchange_rep: 14,
            hutt_rep: 0,
            threads_cut_mask: core::THREAD_BIT_DANTOOINE_KHOONDA | core::THREAD_BIT_CITADEL_MASSACRE,
            tsf_heat: 4,
            telos_dock_port: 3,
            opposes_force: true,
            exec_b_mask: WAVE7_BIT_OPPOSE_REFLECT,
            good_evil: 95,
        });
        assert_eq!(
            storm_committed[Wave7RippleId::OpposeForceCascadeReflection as usize].status,
            ResonanceStatus::Active
        );
        assert_eq!(storm[Wave7RippleId::SeveredThreadsDantooine as usize].severity, 3);
        assert_eq!(storm[Wave7RippleId::SeveredThreadsKorriban as usize].severity, 3);
        assert_eq!(Wave7RippleId::TsfEmbargoNarShaddaa.exec_bit(), WAVE7_BIT_EMBARGO_NAR);
        assert_eq!(Wave7RippleId::TsfEmbargoOnderon.exec_bit(), WAVE7_BIT_EMBARGO_OND);
        assert_eq!(Wave7RippleId::SeveredThreadsDantooine.exec_bit(), WAVE7_BIT_THREADS_WOUND);
        assert_eq!(Wave7RippleId::SeveredThreadsKorriban.exec_bit(), WAVE7_BIT_THREADS_WOUND);
        assert_eq!(Wave7RippleId::OpposeForceCascadeReflection.exec_bit(), WAVE7_BIT_OPPOSE_REFLECT);
    }

    #[test]
    fn wave7_embargo_and_severed_threads_ripple_across_nar_shaddaa_onderon_dantooine_and_korriban() {
        let mut r = make_runner("003ebo", 4000);
        ensure_globals(&mut r);
        unlock_goto(&mut r);

        // Read-only cross-swarm keys must NOT be auto-created by ensure_globals!
        for ro_key in READ_ONLY_CROSS_SWARM_KEYS {
            assert_eq!(faction_bridge::read_raw_u8(&r, ro_key), 0);
            let (found, _) = tsl_nwscript::commands::globals::get_value_number(
                &r.server.globals,
                ro_key.as_bytes(),
            );
            assert_eq!(
                found,
                tsl_nwscript::commands::globals::Found::Missing,
                "ensure_globals must NEVER create read-only key `{ro_key}`"
            );
        }

        // Before embargo or severed threads: dialogue conditionals closed & zero Wave 7 ripples.
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_W7_EMB, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_W7_THR, 0), Some(Some(0)));

        // Trigger TSF Docking Embargo (`PR_REP_TSF = -30`, `PR_TEL_DOCK_PORT = 3`, unfriendly brokers)
        // + Severed Threads (`PR_THREADS_CUT = 0x81`, Citadel Ithorian + Civilian Massacre) + Force Sight.
        let _ = faction_bridge::set_rep(&mut r, FactionId::Tsf, -30);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_DOCK_PORT, 3);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_THREADS_CUT, 0x81);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_FORCE_SIGHT, 1);

        let before_logs = r.server.barks.said.len();
        let _ = evaluate_and_execute_cascades(&mut r);
        let after_first = r.server.barks.said.len();
        assert!(after_first >= before_logs + 3, "Embargo Nar/Ond + Contact fallout logs must fire once");

        // Verify PR_RES_EXEC_B bits 4..=6 set, bit 7 NOT auto-set, PR_RESONANCE_B untouched!
        let exec_b = faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B);
        assert_ne!(exec_b & WAVE7_BIT_EMBARGO_NAR, 0);
        assert_ne!(exec_b & WAVE7_BIT_EMBARGO_OND, 0);
        assert_ne!(exec_b & WAVE7_BIT_THREADS_WOUND, 0);
        assert_eq!(exec_b & WAVE7_BIT_OPPOSE_REFLECT, 0, "bit 7 must stay reply-only");
        assert_eq!(exec_b & 0x0F, 0, "canonical bits 0..=3 must stay untouched");
        assert_eq!(
            faction_bridge::read_raw_u8(&r, GLOBAL_RESONANCE_B) & 0xF0,
            0,
            "PR_RESONANCE_B upper nibble must stay 0"
        );

        // Second pass must be strictly idempotent (zero duplicate logs!).
        let _ = evaluate_and_execute_cascades(&mut r);
        assert_eq!(r.server.barks.said.len(), after_first);

        // Dialogue conditionals open for Embargo & Severed Threads!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_W7_EMB, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_W7_THR, 0), Some(Some(1)));

        // Unfriendly Exchange/Hutts: Nar Shaddaa flashpoint carries SurchargeAndHunters stance!
        let fps_unfriendly = resonance_map_flashpoints(&r);
        assert!(fps_unfriendly.iter().any(|fp| {
            fp.planet == PLANET_NAR_SHADDAA
                && fp.wave7_ripple
                    == Some((
                        Wave7RippleId::TsfEmbargoNarShaddaa,
                        Some(EmbargoBrokerStance::SurchargeAndHunters),
                    ))
        }));

        // Friendly Exchange standing flips Nar Shaddaa flashpoint to SmugglerCover!
        let _ = faction_bridge::set_rep(&mut r, FactionId::Exchange, 15);
        let fps = resonance_map_flashpoints(&r);
        assert!(fps.iter().any(|fp| {
            fp.planet == PLANET_NAR_SHADDAA
                && fp.label == "TSF Embargo: Hutt Space Fallout"
                && fp.wave7_ripple
                    == Some((
                        Wave7RippleId::TsfEmbargoNarShaddaa,
                        Some(EmbargoBrokerStance::SmugglerCover),
                    ))
        }));
        assert!(fps.iter().any(|fp| {
            fp.planet == PLANET_ONDERON
                && fp.label == "TSF Embargo: Iziz Customs Alert"
                && fp.wave7_ripple == Some((Wave7RippleId::TsfEmbargoOnderon, None))
        }));
        assert!(fps.iter().any(|fp| {
            fp.planet == PLANET_DANTOOINE
                && fp.label == "Severed Contacts: Khoonda Fallout"
                && fp.wave7_ripple == Some((Wave7RippleId::SeveredThreadsDantooine, None))
        }));
        assert!(fps.iter().any(|fp| {
            fp.planet == PLANET_KORRIBAN
                && fp.label == "Severed Contacts: Korriban Traffic"
                && fp.wave7_ripple == Some((Wave7RippleId::SeveredThreadsKorriban, None))
        }));
        // Canonical TelosExchangeConduit flashpoint has wave7_ripple == None!
        assert!(fps.iter().any(|fp| {
            fp.resonance == ResonanceId::TelosExchangeConduit && fp.wave7_ripple.is_none()
        }));
        assert!(
            !fps.iter().any(|fp| fp.resonance == ResonanceId::ShadowHandOverTelos),
            "Wave 7 ripples must never falsely trigger apex ShadowHandOverTelos"
        );

        let ledger = format_resonance_ledger(&r);
        assert!(ledger.contains("Embargo Fallout: Nar Shaddaa (Smuggler Cover) | Onderon (Iziz Customs Alert)"));
        assert!(ledger.contains("Contact Fallout: 2 slain keyholder(s) disrupting Dantooine & Korriban relays"));
    }

    #[test]
    fn wave7_oppose_force_reflection_is_alignment_orthogonal_escape_safe_and_exile_only() {
        for initial_ge in [95u16, 5u16, 50u16] {
            let mut r = make_runner("003ebo", 2000);
            ensure_globals(&mut r);
            unlock_goto(&mut r);

            let pc_id = exile_pc(&r).unwrap();
            if let Some(Thing::Creature(c)) = r
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
            {
                c.data.stats.good_evil = initial_ge;
            }

            // 1. Without PR_OPPOSE_FORCE: conditional 0 and raw action is a strict no-op.
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_OPP_REF, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_OPP_REF, 0), Some(None));
            assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B) & WAVE7_BIT_OPPOSE_REFLECT, 0);

            // 2. Activate PR_OPPOSE_FORCE + Early Force Sight -> passive sync MUST NOT commit bit 7
            //    (Escape-safe!), AND must NOT emit an Oppose flashpoint hijacking PLANET_TELOS!
            faction_bridge::write_raw_u8(&mut r, GLOBAL_OPPOSE_FORCE, 1);
            faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
            let _ = evaluate_and_execute_cascades(&mut r);
            assert_eq!(
                faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B) & WAVE7_BIT_OPPOSE_REFLECT,
                0,
                "Passive sync / Escape must never commit Oppose-the-Force reflection"
            );
            let pre_fps = resonance_map_flashpoints(&r);
            assert!(
                !pre_fps.iter().any(|fp| matches!(
                    fp.wave7_ripple,
                    Some((Wave7RippleId::OpposeForceCascadeReflection, _))
                )),
                "Un-committed PR_OPPOSE_FORCE must NEVER emit a Telos flashpoint (Entry #141 Blocker #1)"
            );

            // 3. Non-Exile companion leader cannot trigger or commit the Exile's reflection!
            r.server.party.controlled = Some(pc_id + 99);
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_OPP_REF, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_OPP_REF, 0), Some(None));
            assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B) & WAVE7_BIT_OPPOSE_REFLECT, 0);

            // 4. Restore Exile control -> conditional unlocks, reply action commits strictly once
            //    with +300 XP, ZERO good_evil shift, and ZERO PR_UNDIVIDED_PTS center-pull!
            r.server.party.controlled = Some(pc_id);
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_OPP_REF, 0), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_OPP_REF, 0), Some(None));
            assert_ne!(faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B) & WAVE7_BIT_OPPOSE_REFLECT, 0);
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_OPP_REF, 0), Some(Some(0)));

            let (ge_after, xp_after) = match r.server.area.as_ref().unwrap().objects.get(&ObjectId(pc_id)) {
                Some(Thing::Creature(c)) => (c.data.stats.good_evil, c.data.stats.experience),
                _ => panic!("exile missing"),
            };
            assert_eq!(
                ge_after, initial_ge,
                "PR_OPPOSE_FORCE reflection must preserve good_evil={initial_ge} with ZERO drift"
            );
            assert_eq!(xp_after, 300, "one-time Oppose-the-Force reflection grants 300 XP");
            assert_eq!(
                faction_bridge::read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS),
                0,
                "PR_OPPOSE_FORCE reflection must NEVER trigger Purple/Undivided center-pull"
            );
            // Repeat commit attempt grants 0 extra XP!
            assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_OPP_REF, 0), Some(None));
            let xp_repeat = match r.server.area.as_ref().unwrap().objects.get(&ObjectId(pc_id)) {
                Some(Thing::Creature(c)) => c.data.stats.experience,
                _ => panic!("exile missing"),
            };
            assert_eq!(xp_repeat, 300);

            let ledger = format_resonance_ledger(&r);
            assert!(ledger.contains("Refusal Vector: Active (Alignment-Neutral; Logged)"));
            let fps = resonance_map_flashpoints(&r);
            assert!(fps.iter().any(|fp| {
                fp.planet == PLANET_TELOS
                    && fp.label == "Oppose the Force: Material Ledger"
                    && fp.wave7_ripple == Some((Wave7RippleId::OpposeForceCascadeReflection, None))
            }));
        }
    }

    #[test]
    fn wave5_frozen_vo_lines_and_wave7_rules_9_10_12_13_invariants_hold() {
        let mut r = make_runner("003ebo", 5000);
        unlock_goto(&mut r);
        let dlg = build_goto_console_dlg(&r);

        // 1. Wave 5 VO manifest verbatim-freeze guard (#333): E11 & E12 MUST stay byte-for-byte exact!
        let e11 = String::from_utf8_lossy(&dlg.entries[11].text.as_ref().unwrap().strings[0].1);
        let e12 = String::from_utf8_lossy(&dlg.entries[12].text.as_ref().unwrap().strings[0].1);
        assert_eq!(
            e11,
            "Intriguing. You describe an outward resonance pull beyond the Outer Rim, and my long-range HoloNet relays do register an unexplained harmonic drift past Republic border buoys. Whatever your Force Sight hears, the shocks from Peragus and Telos are not fading -- they are traveling outward toward an unseen receiver."
        );
        assert_eq!(
            e12,
            "Cross-correlating your vector projection against forty years of Republic trade collapses yields a troubling fit. The fault lines do not dissipate with distance; they converge on bearings beyond the Unknown Regions frontier. If an external actor is harvesting galactic instability, my stabilization projections will require revision."
        );

        // 2. Wave 7 VO acting notes: exact parity with E13..E15, canonical_no_clone=true, >= 40 char directions.
        assert_eq!(WAVE7_RESONANCE_VO_NOTES.len(), 3);
        let mut seen = std::collections::BTreeSet::new();
        for (idx, note) in WAVE7_RESONANCE_VO_NOTES.iter().enumerate() {
            assert!(seen.insert(note.proposed_vo_resref), "duplicate VO resref");
            assert!(note.proposed_vo_resref.starts_with("pr_w7_res"));
            assert!(note.canonical_no_clone);
            assert!(note.text.is_ascii() && note.acting_direction.is_ascii());
            assert!(note.acting_direction.len() >= 40);
            let entry_txt = String::from_utf8_lossy(
                &dlg.entries[13 + idx].text.as_ref().unwrap().strings[0].1,
            );
            assert_eq!(entry_txt, note.text, "E{} must stay verbatim with WAVE7_RESONANCE_VO_NOTES[{idx}]", 13 + idx);
        }

        // 3. Entry #138 concrete terminal-evidence grounding on R12 (WIS 16) & R13 (INT 16)!
        let r12 = String::from_utf8_lossy(&dlg.replies[12].text.as_ref().unwrap().strings[0].1);
        let r13 = String::from_utf8_lossy(&dlg.replies[13].text.as_ref().unwrap().strings[0].1);
        assert!(r12.contains("HoloNet lag") && r12.contains("fuel-diversion timestamps"));
        assert!(r13.contains("trade-collapse intervals") && r13.contains("shipping diversions"));

        // 4. Hardened Rule 12 (Entry #138) & Rule 13 checks across ALL non-frozen strings!
        let banned = [
            "pale amber thread",
            "jagged crimson echo",
            "steady emerald currents",
            "iron war-oaths",
            "single cold geometry",
            "palindrome",
            "clangorous rapture",
            "symphony",
            "wound ripple",
            "cold fracture",
            "cold shear",
            "severed bloodlines",
            "blood feud echo",
            "naval echo",
            "echoing",
            "hollow pull",
            "unbroken chain",
            "plot the fault lines",
            "pull outward",
        ];
        for (i, e) in dlg.entries.iter().enumerate() {
            if i == 2 || i == 11 || i == 12 {
                continue; // E2 is dynamic ledger; E11/E12 are Wave 5 frozen verbatim
            }
            let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
            let lower = txt.to_ascii_lowercase();
            assert!(txt.len() <= 210, "E{i} exceeds Rule 13 chunk ceiling ({} chars)", txt.len());
            for b in banned {
                assert!(!lower.contains(b), "E{i} contains banned Hardened Rule 12 phrase `{b}`");
            }
        }
        for (i, rep) in dlg.replies.iter().enumerate() {
            let txt = String::from_utf8_lossy(&rep.text.as_ref().unwrap().strings[0].1);
            let lower = txt.to_ascii_lowercase();
            for b in banned {
                assert!(!lower.contains(b), "R{i} contains banned Hardened Rule 12 phrase `{b}`");
            }
        }
        for c in &RESONANCE_CASCADES {
            let combined = format!("{} {} {}", c.title, c.sense_vision, c.mutation_effect)
                .to_ascii_lowercase();
            for b in banned {
                assert!(!combined.contains(b), "cascade `{}` contains banned Hardened Rule 12 phrase `{b}`", c.code);
            }
        }
        for fl in CausalFaultLine::ALL {
            let combined = format!("{} {}", fl.label(), fl.summary()).to_ascii_lowercase();
            for b in banned {
                assert!(!combined.contains(b), "fault line `{fl:?}` contains banned Hardened Rule 12 phrase `{b}`");
            }
        }
    }
}
