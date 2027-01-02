//! Project Redemption -- Early-Game Paired WIS/INT Socratic Check Depth & Peragus Investigation
//! (`early_wisint_checks.rs`).
//!
//! Bridges the early campaign progression gap across Peragus (`101per`, `103per`), the *Harbinger*
//! (`151har`, `152har`), and Citadel Station (`202tel`, `207tel`, `209tel`) with:
//! - 8 early-game WIS/INT checks (`12..14`), anchored by a grounded mutual-investigation exchange
//!   with Kreia in the Peragus morgue (WIS 12 OR INT 12 deduction identifying the protocol/assassin
//!   droid before meeting Atton & fighting HK-50, with live early-culprit payoff on `103per/hk50`),
//!   and Atton's Entry #98 anti-droid INT 12 reaction on `101per/101atton`.
//! - Entry #100 Peragus Maintenance Officer Voiceprint Audio-Log Splice (`"Maintenance Control --
//!   Voiceprint ID R-1-B-5"`): two-path resolution via Computer Use directly on `103per/drocon.dlg`
//!   OR by taking the recorded logs to Atton (`101per/101atton.dlg`), feeding cleanly into vanilla
//!   `voice.dlg` (`103voice002`) and `103PER_Airlock_Code = 1`.
//!
//! ## Architecture & Engine Invariants
//! 1. **Extended Globals Only (`<= 21` ASCII bytes, `PR_*` -> `Image::extended`, `0` vanilla slots):**
//!    - `PR_EARLY_WI_M` (`13` B): `u8` bitmask of all 8 completed early WIS/INT checks (`bits 0..=7`).
//!    - `PR_CYCLE_MASK_A` (`15` B): sets bit 0 (`0x01`, `CYCLE_A_PERAGUS_WOUND`) ONLY on Peragus /
//!      *Harbinger* checks (`slots 0..=3`).
//!    - `PR_PERAGUS_EX` (`13` B): `u8` bitmask for Peragus extras (`bit 0 = HK-50 early culprit
//!      payoff`, `bit 1 = PC Computer Use voiceprint splice`, `bit 2 = Atton voiceprint splice`).
//! 2. **Strict Zero Reputation & Alignment Neutrality:**
//!    - Performs **ZERO** `faction_bridge` mutations and **ZERO** Light/Dark/Undivided shifts.
//! 3. **Exile-Only Anti-Cheese & Exact Stat Mapping:**
//!    - Every conditional AND every commit action verifies `is_exile_controlled(runner)` and
//!      evaluates the Exile's own effective Wisdom (`GFF=3 / NW=4`), Intelligence (`GFF=2 / NW=3`),
//!      or Computer Use (`skills.2da` row `0`) with zero companion leader cheese.
//! 4. **Escape-Safe, StrRef-First, Rule 10/12/13 Compliant In-Memory DLG Patching:**
//!    - Resolves hubs by retail `dialog.tlk` StrRef (identical across Vanilla & TSLRCM).
//!    - Snapshots each hub's `orig_entry_links` before appending replies (zero sibling bleed).
//!    - All injected entries keep `script = [0; 16]`, `sound = [0; 16]`, `no_vo = 1`,
//!      `sound_exists = 0`, and `speaker = []` (Rule 10; Escape before final reply commits nothing).
//!    - All prose is pure 7-bit ASCII, dry grounded KOTOR II voice (Rule 12), chunked to 1-2
//!      sentences per node (Rule 13).

use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node, Res, res_from_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::exile_pc;
use crate::faction_bridge::{read_global_any, write_raw_u8};
use crate::phase_a::active_module_lower;
use crate::script::Runner;
use crate::server::Server;

// =================================================================================================
// 1. Locked Persistent Globals (Strictly <= 21 ASCII Bytes, ALL `PR_*` -> `Image::extended`)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// `u8` bitmask tracking the 8 early-game Peragus / Harbinger / Citadel WIS & INT checks (`bits 0..=7`).
/// Stored in `Image::extended` (0 vanilla `KIND_NUMBER` slots).
pub const GLOBAL_EARLY_WI_M: &str = "PR_EARLY_WI_M";

/// Shared Cycles discovery mask A (`u8` in `Image::extended`). Bit 0 (`0x01`) records the
/// Peragus / *Harbinger* Wound Echo discovery per `docs/EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md`.
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
pub const CYCLE_A_PERAGUS_WOUND: u8 = 1 << 0;

/// Peragus investigation & voiceprint splice extra flags (`u8` in `Image::extended`, 0 vanilla slots).
pub const GLOBAL_PERAGUS_EX: &str = "PR_PERAGUS_EX";
pub const BIT_PER_HK50_PAYOFF: u8 = 1 << 0;
pub const BIT_PER_VP_PC_SPLICE: u8 = 1 << 1;
pub const BIT_PER_VP_ATTON_SPLICE: u8 = 1 << 2;

pub const ALL_EARLY_WI_GLOBALS: [&str; 3] = [
    GLOBAL_EARLY_WI_M,
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_PERAGUS_EX,
];

// Bit assignments inside `PR_EARLY_WI_M`.
pub const BIT_101KREIA_WIS12: u8 = 1 << 0;
pub const BIT_101ATTON_INT12: u8 = 1 << 1;
pub const BIT_151NAVCOM_INT13: u8 = 1 << 2;
pub const BIT_152MEDCON_WIS13: u8 = 1 << 3;
pub const BIT_202GRENN_WIS13: u8 = 1 << 4;
pub const BIT_202SAMHAN_INT13: u8 = 1 << 5;
pub const BIT_207LUXA_WIS14: u8 = 1 << 6;
pub const BIT_209LORSO_INT14: u8 = 1 << 7;

// Extra custom script resrefs (<= 16 lowercase ASCII bytes) for HK-50 culprit payoff & Entry #100 splice.
pub const S_CHK_HK50_PAYOFF: &str = "pr_ew_chkp";
pub const S_ACT_HK50_PAYOFF: &str = "pr_ew_ahkp";
pub const S_CHK_VP_PC_OK: &str = "pr_vp_c_ok";
pub const S_ACT_VP_PC_OK: &str = "pr_vp_a_ok";
pub const S_CHK_VP_PC_LO: &str = "pr_vp_c_lo";
pub const S_CHK_VP_ATTON: &str = "pr_vp_c_at";
pub const S_ACT_VP_ATTON: &str = "pr_vp_a_at";
pub const S_CHK_VP_PLAY_AT: &str = "pr_vp_c_ap";
pub const S_ACT_VP_PLAY_AT: &str = "pr_vp_a_ap";
pub const S_CHK_VP_R54_HK50: &str = "pr_vp_c_hk";

const ALL_EXTRA_SCRIPTS: [&str; 10] = [
    S_CHK_HK50_PAYOFF,
    S_ACT_HK50_PAYOFF,
    S_CHK_VP_PC_OK,
    S_ACT_VP_PC_OK,
    S_CHK_VP_PC_LO,
    S_CHK_VP_ATTON,
    S_ACT_VP_ATTON,
    S_CHK_VP_PLAY_AT,
    S_ACT_VP_PLAY_AT,
    S_CHK_VP_R54_HK50,
];

/// Minimum effective Computer Use skill (`skills.2da` row `0`) to splice R-1-B-5 directly at `drocon`.
pub const VOICEPRINT_SPLICE_COMP_DC: i32 = 4;

// KOTOR II GFF CreatureStats vs. NWScript/Effect/ItemProperty ability indices (zero crossover!).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
const NW_ABILITY_INT_SUBTYPE: u16 = 3;
const NW_ABILITY_WIS_SUBTYPE: u16 = 4;
const EFFECT_ABILITY_INCREASE: u16 = 36;
const EFFECT_ABILITY_DECREASE: u16 = 37;
const ITEM_PROP_ABILITY_BONUS: u16 = 0;
/// `skills.2da` row `0` = `ComputerUse`.
const SKILL_COMPUTER_USE: u8 = 0;

// Retail `dialog.tlk` StrRefs for HK-50 Fuel Depot greeting (`103per/hk50`) & Maintenance Console (`103per/drocon`).
const STRREF_103HK50_GREETING: u32 = 76_577;
const STRREF_103DROCON_MAIN: u32 = 76_385;
const STRREF_101ATTON_HUB: u32 = 73_800;

// Compile-time enforcement of 21-byte ASCII global names and PR_* extended namespace.
const _: () = {
    let mut i = 0;
    while i < ALL_EARLY_WI_GLOBALS.len() {
        let b = ALL_EARLY_WI_GLOBALS[i].as_bytes();
        assert!(b.len() <= MAX_GLOBAL_KEY_BYTES);
        assert!(b.len() >= 4 && b[0] == b'P' && b[1] == b'R' && b[2] == b'_');
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }

    let mut s = 0;
    while s < ALL_EXTRA_SCRIPTS.len() {
        let b = ALL_EXTRA_SCRIPTS[s].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        s += 1;
    }
};

// =================================================================================================
// Tier-2 Engine-Portable Pure Core (Entry #107 / #181: Zero `tsl-*` Deps, Zero KOTOR Literals)
// =================================================================================================

/// Engine-portable attribute-check, bitmask, and multi-part sequence gating core.
pub mod core {
    /// Ability tested by an early-game check.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CheckStat {
        Wisdom,
        Intelligence,
        /// Passes when effective Wisdom OR Intelligence meets `min_score`.
        WisdomOrIntelligence,
    }

    /// Evaluates whether `wis` / `intel` satisfy `stat >= min_score`.
    #[inline]
    pub const fn stat_meets_threshold(
        stat: CheckStat,
        wis: u8,
        intel: u8,
        min_score: u8,
    ) -> bool {
        match stat {
            CheckStat::Wisdom => wis >= min_score,
            CheckStat::Intelligence => intel >= min_score,
            CheckStat::WisdomOrIntelligence => wis >= min_score || intel >= min_score,
        }
    }

    /// Returns `true` if bit `slot` (`0..8`) is set inside `mask`.
    #[inline]
    pub const fn bit_is_set(mask: u8, slot: u8) -> bool {
        slot < 8 && (mask & (1u8 << slot)) != 0
    }

    /// Returns the number of completed check bits (`0..=8`) inside `mask`.
    #[inline]
    pub const fn completed_bit_count(mask: u8) -> u8 {
        mask.count_ones() as u8
    }

    /// Computes standard d20 ability modifier `floor((score - 10) / 2)`.
    #[inline]
    pub const fn ability_modifier(score: u8) -> i32 {
        (score as i32 - 10).div_euclid(2)
    }

    /// Clamps an aggregated effective ability score into `0..=99`.
    #[inline]
    pub const fn clamp_effective_ability(total: i32) -> u8 {
        if total < 0 {
            0
        } else if total > 99 {
            99
        } else {
            total as u8
        }
    }

    /// Returns `true` when all three prerequisite fragment flags are positive.
    #[inline]
    pub const fn all_three_parts_collected(a: i32, b: i32, c: i32) -> bool {
        a >= 1 && b >= 1 && c >= 1
    }

    /// Returns `true` when a multi-part audio/sequence synthesis step is still pending.
    #[inline]
    pub const fn sequence_action_pending(
        all_parts: bool,
        unlocked: bool,
        alt_bypass: bool,
        spent: bool,
        state_mask: u8,
        done_bits: u8,
    ) -> bool {
        all_parts && !unlocked && !alt_bypass && !spent && (state_mask & done_bits) == 0
    }
}

pub use core::CheckStat;

// =================================================================================================
// 2. Early-Game WIS / INT Check Specifications (Peragus -> Harbinger -> Citadel Station)
// =================================================================================================

/// One early-game WIS/INT check injected cleanly in-memory by `dialog.tlk` StrRef.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarlyCheckSpec {
    /// Unique bit index `0..8` inside `PR_EARLY_WI_M`.
    pub slot: u8,
    /// Pure-ASCII identifier.
    pub id: &'static str,
    /// Target module resref (lowercase, verified live inside conditional & commit scripts).
    pub module: &'static str,
    /// Target retail `.dlg` resref (lowercase, `<= 16` ASCII bytes).
    pub dlg_resref: &'static str,
    /// Retail `dialog.tlk` StrRef(s) of the target hub entry(s) (identical across Vanilla & TSLRCM).
    pub target_strrefs: &'static [u32],
    /// Ability evaluated on the Exile PC.
    pub stat: CheckStat,
    /// Minimum effective Wisdom or Intelligence (`12..=14`).
    pub min_score: u8,
    /// `true` for Peragus / *Harbinger* checks that also set `PR_CYCLE_MASK_A |= 0x01`.
    pub sets_cycle_a_bit0: bool,
    /// `true` for computer consoles (`conversation_type == 1`), excluded from spoken VO manifests.
    pub is_terminal: bool,
    /// Custom conditional script (`Active`, `<= 16` lowercase ASCII bytes).
    pub cond_script: &'static str,
    /// Custom Escape-safe final-reply commit script (`Script`, `<= 16` lowercase ASCII bytes).
    pub act_script: &'static str,
    /// Modest early-game XP awarded once upon final-reply commit.
    pub xp_reward: i32,
    /// Exile's opening `[Wisdom N]` / `[Intelligence N]` / `[Wisdom / Intelligence N]` line.
    pub exile_opening: &'static str,
    /// NPC / terminal Beat-1 response (`sound = [0; 16], no_vo = 1`).
    pub npc_counter_1: &'static str,
    /// Optional middle Exile chunk (non-empty for 3-beat mutual investigation; Escape-safe `Script=""`).
    pub exile_mid: &'static str,
    /// Optional middle NPC chunk (non-empty for 3-beat mutual investigation; `sound = [0; 16], no_vo = 1`).
    pub npc_mid: &'static str,
    /// Exile's final deduction/press reply (carries `act_script` for strict Escape-safety).
    pub exile_press: &'static str,
    /// NPC / terminal final response (`sound = [0; 16], no_vo = 1`).
    pub npc_concession_2: &'static str,
}

/// All 8 early-game WIS/INT checks across Peragus (`101per`), the *Harbinger*
/// (`151har`, `152har`), and Citadel Station (`202tel`, `207tel`, `209tel`).
pub const EARLY_CHECKS: &[EarlyCheckSpec] = &[
    // Slot 0 (0x01): 101per / 101kreia (Kreia, Morgue Hub E44 VAN / E43 RCM, sr=74067) -- WIS or INT 12
    // Entry #85 #1: Two strangers waking on morgue slabs piece together the dead station clues
    // together (spoiled kolto/medbay sedatives, sealed dorms, turned mining droids, missing crew)
    // and deduce the protocol/assassin droid culprit BEFORE meeting Atton & fighting HK-50!
    EarlyCheckSpec {
        slot: 0,
        id: "peragus_kreia_culprit_deduction",
        module: "101per",
        dlg_resref: "101kreia",
        target_strrefs: &[74_067],
        stat: CheckStat::WisdomOrIntelligence,
        min_score: 12,
        sets_cycle_a_bit0: true,
        is_terminal: false,
        cond_script: "pr_ew_c0",
        act_script: "pr_ew_a0",
        xp_reward: 150,
        exile_opening: "[Wisdom / Intelligence 12] Look at how this station died. Spoiled kolto lines, sealed dorms, mining droids cutting down the crew -- none of this is an accident.",
        npc_counter_1: "No. The medbay sedatives were dosed to kill everyone except us, and the droids outside are hunting survivors. Whoever cleared these halls had full terminal access.",
        exile_mid: "That rules out an outside boarding team. One miner couldn't rewrite every droid behavior core and lock down security alone.",
        npc_mid: "Which means the killer did not break in. It was already plugged into their consoles -- something the crew trusted around maintenance and comms.",
        exile_press: "A protocol droid. Or an assassin unit in a protocol chassis -- it turned the station's own automation against the miners and security.",
        npc_concession_2: "Good. You are sharper than a morgue slab's company has any right to be. If a machine arranged this slaughter to keep you alive, it will be waiting at the exits.",
    },
    // Slot 1 (0x02): 101per / 101atton (Atton Rand, Force Cage Hub E12 VAN/RCM, sr=73800) -- INT 12
    // Entry #98: Atton's first instinct on passing INT 12 immediately blames the protocol droid
    // because Atton hates droids -- accidentally pointing straight at the real culprit!
    EarlyCheckSpec {
        slot: 1,
        id: "peragus_atton_funnel_audit",
        module: "101per",
        dlg_resref: "101atton",
        target_strrefs: &[STRREF_101ATTON_HUB],
        stat: CheckStat::Intelligence,
        min_score: 12,
        sets_cycle_a_bit0: true,
        is_terminal: false,
        cond_script: "pr_ew_c1",
        act_script: "pr_ew_a1",
        xp_reward: 125,
        exile_opening: "[Intelligence 12] Dead crew in medbay, mining droids set to kill, comms dead, and one healthy prisoner watching the only hallway out. Somebody built a funnel.",
        npc_counter_1: "Ten credits says it was that twitchy protocol droid. I hate droids -- they smile in six million languages right up until they vent your airlock.",
        exile_mid: "",
        npc_mid: "",
        exile_press: "You're joking, but it fits. A droid with console access could lock every bulkhead and turn the mining units without tripping a breach alarm.",
        npc_concession_2: "Wait -- I was trying to be cynical, not right. Great, a homicidal translator with root privileges. Let's get out of here before it translates us into scrap.",
    },
    // Slot 2 (0x04): 151har / navcom (Harbinger Navicomputer E10 & E2 VAN/RCM, sr=77780/77783) -- INT 13
    EarlyCheckSpec {
        slot: 2,
        id: "harbinger_navcom_drift_vector",
        module: "151har",
        dlg_resref: "navcom",
        target_strrefs: &[77_780, 77_783],
        stat: CheckStat::Intelligence,
        min_score: 13,
        sets_cycle_a_bit0: true,
        is_terminal: true,
        cond_script: "pr_ew_c2",
        act_script: "pr_ew_a2",
        xp_reward: 150,
        exile_opening: "[Intelligence 13] Cross-check the Harbinger's drift vector and engine shutdown logs against Peragus docking telemetry.",
        npc_counter_1: "HARBINGER NAVICOMPUTER: Course deviation began 14 hours before Peragus approach. Main thrusters were cut on a calculated ballistic arc matching the fuel drift, not battle damage.",
        exile_mid: "",
        npc_mid: "",
        exile_press: "[Intelligence 13] Pull the command override ID behind that thruster shutdown.",
        npc_concession_2: "OVERRIDE AUDIT: No bridge officer authorized the thruster cut. Helm locked to autopilot at 04:12 after an unlogged freighter undocked, holding a dead-drift vector for Peragus.",
    },
    // Slot 3 (0x08): 152har / medcon (Harbinger Medical Computer E4/E9 VAN/RCM, sr=77930/77934) -- WIS 13
    EarlyCheckSpec {
        slot: 3,
        id: "harbinger_medcon_silent_flatline",
        module: "152har",
        dlg_resref: "medcon",
        target_strrefs: &[77_930, 77_934],
        stat: CheckStat::Wisdom,
        min_score: 13,
        sets_cycle_a_bit0: true,
        is_terminal: true,
        cond_script: "pr_ew_c3",
        act_script: "pr_ew_a3",
        xp_reward: 150,
        exile_opening: "[Wisdom 13] Cross-check the kolto stasis telemetry against the crew vitals logs and blast-door seals.",
        npc_counter_1: "HARBINGER MEDICAL COMPUTER: Deck vitals flatlined outward from the morgue bay. Blast doors stayed sealed, stasis power held nominal, and zero weapon discharges logged.",
        exile_mid: "",
        npc_mid: "",
        exile_press: "[Wisdom 13] Pull the timestamps between the lone survivor's intake in kolto bay 2 and the last medic's log.",
        npc_concession_2: "AUDIT: 03:41 intake; 03:48 morgue unsealed inside; 04:00 last medic flatlined with no distress call.\n\n[Nineteen minutes to empty decks -- whatever woke there cleared the crew unseen.]",
    },
    // Slot 4 (0x10): 202tel / 202grenn (Lt. Dol Grenn, TSF Hub E0 VAN/RCM, sr=115817) -- WIS 13
    EarlyCheckSpec {
        slot: 4,
        id: "citadel_grenn_cracked_hull",
        module: "202tel",
        dlg_resref: "202grenn",
        target_strrefs: &[115_817],
        stat: CheckStat::Wisdom,
        min_score: 13,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c4",
        act_script: "pr_ew_a4",
        xp_reward: 175,
        exile_opening: "[Wisdom 13] You run this precinct like a bunker, Lieutenant, and it isn't street thugs wearing you down. Every faction upstairs is pulling TSF apart.",
        npc_counter_1: "Watch it. That's the same line dockside agitators spout before I haul them out of the cantina. TSF enforces Republic law here, short-handed or not.",
        exile_mid: "",
        npc_mid: "",
        exile_press: "Law needs backup, and your rosters are stretched across three modules with no help coming from the Core. You're holding a cracked station together on stubbornness alone.",
        npc_concession_2: "You read a room fast, I'll give you that. The Republic wants Telos looking rebuilt on holo-feeds, Czerka wants the deeds, and the Exchange wants the docks. Somebody has to keep the lid on.",
    },
    // Slot 5 (0x20): 202tel / samhan (Samhan Dobo, Shop Hub E0 VAN/RCM, sr=79349) -- INT 13
    EarlyCheckSpec {
        slot: 5,
        id: "citadel_samhan_two_ledgers",
        module: "202tel",
        dlg_resref: "samhan",
        target_strrefs: &[79_349],
        stat: CheckStat::Intelligence,
        min_score: 13,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c5",
        act_script: "pr_ew_a5",
        xp_reward: 175,
        exile_opening: "[Intelligence 13] Your stock turnover doesn't match Module 081 customs manifests, Samhan. Republic tariffs price half these parts out of honest retail.",
        npc_counter_1: "Easy now. A smart buyer appreciates good prices without sticking a hydrospanner into a merchant's books.",
        exile_mid: "",
        npc_mid: "",
        exile_press: "You're skimming off a leaky restoration pipeline. Republic supply credits bleed out of every bulkhead on Citadel before they ever hit the surface.",
        npc_concession_2: "Hah. If Core auditors had your head for numbers, half this station would be locked down by morning. Around here, folks who keep only one ledger go broke first.",
    },
    // Slot 6 (0x40): 207tel / 207luxa (Luxa, Post-Slusk Cantina Hubs E92/E54/E55/E87/E63/E64 VAN/RCM) -- WIS 14
    // Strictly skips pre-offer E0 (sr=81807) AND Czerka Test #1 E91 (sr=81805, 2 quests before Slusk pitch!).
    EarlyCheckSpec {
        slot: 6,
        id: "citadel_luxa_borrowed_smile",
        module: "207tel",
        dlg_resref: "207luxa",
        target_strrefs: &[81_806, 81_843, 81_844, 107_720, 81_846, 81_847],
        stat: CheckStat::Wisdom,
        min_score: 14,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c6",
        act_script: "pr_ew_a6",
        xp_reward: 200,
        exile_opening: "[Wisdom 14] You treat every threat like a joke, Luxa, except when the Exchange hierarchy comes up. Somebody really in charge wouldn't need an outsider to bleed her own boss.",
        npc_counter_1: "Sharp eyes under all that travel dust. Careful where you aim them -- people who read too much into Exchange business don't last long on Citadel.",
        exile_mid: "",
        npc_mid: "",
        exile_press: "That's the trap. You only climb in the Exchange by stepping over the boss above you, and the second you take the chair, the next lieutenant sharpens a blade for your back.",
        npc_concession_2: "Spare me the lecture. Nobody climbs out of the lower rings by asking nicely, and Republic law stops at the cantina door. You cut first or you end up in a recycler.",
    },
    // Slot 7 (0x80): 209tel / 203lorso (Jana Lorso, Czerka Office Hub E7 VAN/RCM, sr=80057) -- INT 14
    // Note: 203tel/203lorso has NO entry with sr=80057, so StrRef resolution leaves 203tel untouched.
    EarlyCheckSpec {
        slot: 7,
        id: "citadel_lorso_charter_margin",
        module: "209tel",
        dlg_resref: "203lorso",
        target_strrefs: &[80_057],
        stat: CheckStat::Intelligence,
        min_score: 14,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c7",
        act_script: "pr_ew_a7",
        xp_reward: 200,
        exile_opening: "[Intelligence 14] Look at Czerka's Telos charter, Lorso. Ecological recovery pays no quarterly dividend, while provisional salvage rights turn an unfinished wasteland into steady profit.",
        npc_counter_1: "Refreshing -- someone on this station who reads a balance sheet instead of repeating Ithorian speeches. Did you think the Republic funded Citadel out of charity?",
        exile_mid: "",
        npc_mid: "",
        exile_press: "The Republic can't afford to rebuild Telos alone, so it leased the surface to whoever promised speed. That pays Czerka to keep Telos permanently unfinished.",
        npc_concession_2: "Call it math. The Core is broke from two wars, and sentiment doesn't pay for orbital shields or freighters. If Czerka doesn't pull credits out of the rubble, nobody else can afford to save Telos.",
    },
];

// HK-50 Early Culprit Identification Payoff (`103per / hk50.dlg` E7, sr=76577).
const HK50_PAYOFF_EXILE_1: &str = "Drop the protocol act. You dosed the medbay, turned the mining droids, and sealed the dorms before I left the morgue.";
const HK50_PAYOFF_REPLY_1: &str = "Mocking Praise: Oh, very sharp, Master! Most organics never link the sedatives to the droid cores until a mining laser opens their chest.";
const HK50_PAYOFF_EXILE_2: &str = "You wanted me alive for a bounty, not dead. Who hired you?";
const HK50_PAYOFF_REPLY_2: &str = "Evasive Reply: Client confidentiality is sacred, Master. Though I admit you are far less compliant than the dossier promised.";

// Entry #100: Peragus Maintenance Officer Voiceprint Audio-Log Splice (`drocon` + `101atton`).
// Retail `103per`/`101per` voice fragments verified directly against retail `.dlg`/`.ncs`:
//   - `103PER_Voice_Frag_1` (`hk50.dlg` R14/R15 `a_set103voice(1, 1)`): Maintenance Officer's dying
//     screams (`103mainoff026`: "...five droids... burning through the outer door...") -> "five" (5).
//   - `103PER_Voice_Frag_2` (`101per/secter.dlg` R15 `a_set103voice(2, 1)`): Security Log ->
//     "Maintenance Control", "are" (R), "one" (1), "be" (B).
//   - `103PER_Voice_Frag_3` (`103per/drocon.dlg` R58 `a_set103voice(3, 1)`): Maintenance Log 253-15
//     -> "Voiceprint ID".
//   - `Drocon` local boolean `31 == 1` (`hk50.dlg` R44..50 `a_set103voice(4, 1)`): HK-50 smooth
//     Persuade mimic (`103voice001`); `local boolean 31 == 0` routes retail `voice.dlg` to spliced
//     `103voice002`!
const VP_PC_OPEN: &str = "[Computer Use 4] Splice the Security Log, Log 253-15, and his dying scream into Voiceprint ID R-1-B-5.";
const VP_PC_STEP_1: &str = "AUDIO SPLICER: Pulling 'Maintenance Control' from the Security Log, then 'Voiceprint' and 'ID' from Maintenance Log 253-15.";
const VP_PC_CONT: &str = "[Splice the phonetic clips and pull 'five' from his dying scream]";
const VP_PC_STEP_2: &str = "PHONETIC MATCH: Splicing 'are' (R), 'one' (1), and 'be' (B) from the Security Log, plus 'five' (5) cut from his dying scream ('five droids!').";
const VP_PC_PLAY: &str = "[Play back spliced voiceprint: 'Maintenance Control -- Voiceprint ID R-1-B-5']";
const VP_PC_FALLBACK_DONE: &str = "VOICE RECOGNITION CONFIRMED: 'Maintenance Control -- Voiceprint ID R-1-B-5' accepted. Maintenance authorization active.";

const VP_LO_OPEN: &str = "[Computer Use 4] Try to splice the Maintenance Officer's recordings into Voiceprint ID R-1-B-5.";
const VP_LO_FAIL: &str = "AUDIO SPLICER ERROR: Clipping 'five' out of his 'five droids!' death scream leaves too much noise. Raise Computer Use -- or take the recordings to Atton.";

const VP_ATTON_OPEN: &str = "I recorded the Maintenance Officer's logs and his dying scream. Can you splice his voiceprint code?";
const VP_ATTON_REPLY_1: &str = "Pass it over. 'Maintenance Control' from security chewing him out, 'Voiceprint ID' from his log, 'are,' 'one,' 'be,' and... grim, pulling 'five' off him yelling 'five droids!'.";
const VP_ATTON_EXILE_2: &str = "Can you clean up the seams enough to fool the console?";
const VP_ATTON_REPLY_2: &str = "Piece of cake -- 'Maintenance Control -- Voiceprint ID R-1-B-5.' Sounds like a bad comm line, which is half the Outer Rim. Feed it to the Fuel Depot console.";

const VP_ATTON_PLAY_OPEN: &str = "[Play Atton's Spliced Voiceprint] 'Maintenance Control -- Voiceprint ID R-1-B-5.'";

// Compile-time verification of all script & DLG resrefs (<= 16 lowercase ASCII bytes).
const _: () = {
    let mut i = 0;
    while i < EARLY_CHECKS.len() {
        let spec = &EARLY_CHECKS[i];
        assert!(spec.slot as usize == i);
        assert!(spec.min_score >= 12 && spec.min_score <= 14);
        assert!(!spec.target_strrefs.is_empty());
        let names = [spec.module, spec.dlg_resref, spec.cond_script, spec.act_script];
        let mut k = 0;
        while k < names.len() {
            let b = names[k].as_bytes();
            assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
            let mut j = 0;
            while j < b.len() {
                assert!(b[j].is_ascii());
                assert!(!b[j].is_ascii_uppercase());
                j += 1;
            }
            k += 1;
        }
        i += 1;
    }
};

// =================================================================================================
// 3. Entry #42 / Rule 10 Bespoke VO Acting Direction Notes (`VO_ACTING_NOTES`)
// =================================================================================================

/// Stakes-matched voice acting direction metadata for `@vo-director` & Lane C audio production.
///
/// All retail KOTOR II voiced NPCs (`Kreia`, `Atton Rand`, `HK-50`, `Lieutenant Dol Grenn`,
/// `Samhan Dobo`, `Luxa`, `Jana Lorso`) carry `canonical_no_clone: true` (kept `sound = [0; 16],
/// no_vo = 1` as text-only or human-voiced replacements only). Computer terminals (`navcom`,
/// `medcon`, `drocon`) are strictly text-only and excluded here.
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

pub const VO_ACTING_NOTES: &[VoActingNote] = &[
    // --- Kreia (`101per`, `101kreia`) ---
    VoActingNote {
        module: "101per",
        dlg_resref: "101kreia",
        node_id: "E_KREIA_1",
        proposed_vo_resref: "pr_ew_k01",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Dry, alert, and unsentimental in a cold morgue; crisp 'No.' followed by pragmatic assessment between two wary strangers.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101kreia",
        node_id: "E_KREIA_MID",
        proposed_vo_resref: "pr_ew_k03",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Measured investigative deduction; flat, pointed cadence narrowing the culprit down to a machine trusted at the consoles.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101kreia",
        node_id: "E_KREIA_2",
        proposed_vo_resref: "pr_ew_k02",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Brief, dry approval with a faintly wry edge on 'morgue slab's company', dropping into brisk tactical warning about the exits.",
    },
    // --- HK-50 Early Culprit Payoff (`103per`, `hk50`) ---
    VoActingNote {
        module: "103per",
        dlg_resref: "hk50",
        node_id: "E_HK50_1",
        proposed_vo_resref: "pr_ew_h01",
        speaker_name: "HK-50",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Slick, condescending protocol-droid politesse slipping into gleeful assassin sarcasm on 'mining laser opens their chest'.",
    },
    VoActingNote {
        module: "103per",
        dlg_resref: "hk50",
        node_id: "E_HK50_2",
        proposed_vo_resref: "pr_ew_h02",
        speaker_name: "HK-50",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Prim, bureaucratic evasion masking amused menace; clipped precision on 'less compliant than the dossier promised'.",
    },
    // --- Atton Rand (`101per`, `101atton` -- INT 12 Entry #98 + Entry #100 Voiceprint Splice) ---
    VoActingNote {
        module: "101per",
        dlg_resref: "101atton",
        node_id: "E_ATTON_1",
        proposed_vo_resref: "pr_ew_a01",
        speaker_name: "Atton Rand",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Instant, snappy Outer Rim griping; quick cynical bark blaming the protocol droid with genuine anti-droid irritation.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101atton",
        node_id: "E_ATTON_2",
        proposed_vo_resref: "pr_ew_a02",
        speaker_name: "Atton Rand",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Half-second double-take as his joke turns real; dry dread cracking through his grin as he rushes to move out.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101atton",
        node_id: "E_ATTON_VP1",
        proposed_vo_resref: "pr_ew_a03",
        speaker_name: "Atton Rand",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        acting_direction: "Brisk, hands-on scoundrel focus tinkering with the sonic sensor; brief grim wince cutting 'five' out of the dying 'five droids!' scream.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101atton",
        node_id: "E_ATTON_VP2",
        proposed_vo_resref: "pr_ew_a04",
        speaker_name: "Atton Rand",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        acting_direction: "Cocky, casual shrug handing the sensor back; quick dry laugh about bad Outer Rim comm lines.",
    },
    // --- Lieutenant Dol Grenn (`202tel`, `202grenn`) ---
    VoActingNote {
        module: "202tel",
        dlg_resref: "202grenn",
        node_id: "E_GRENN_1",
        proposed_vo_resref: "pr_ew_g01",
        speaker_name: "Lieutenant Dol Grenn",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Stiff, tired warning from a precinct cop whose shift ran long; clipped authority holding the line.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "202grenn",
        node_id: "E_GRENN_2",
        proposed_vo_resref: "pr_ew_g02",
        speaker_name: "Lieutenant Dol Grenn",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Short exhale of grudging candor; flat, worn realism listing the three factions squeezing Citadel Station.",
    },
    // --- Samhan Dobo (`202tel`, `samhan`) ---
    VoActingNote {
        module: "202tel",
        dlg_resref: "samhan",
        node_id: "E_SAMHAN_1",
        proposed_vo_resref: "pr_ew_s01",
        speaker_name: "Samhan Dobo",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        acting_direction: "Smooth, easygoing shopkeeper deflection; relaxed dockside charm waving off questions about his books.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "samhan",
        node_id: "E_SAMHAN_2",
        proposed_vo_resref: "pr_ew_s02",
        speaker_name: "Samhan Dobo",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Brief, amused laugh dropping into blunt station cynicism; quick, practical merchant advice.",
    },
    // --- Luxa (`207tel`, `207luxa`) ---
    VoActingNote {
        module: "207tel",
        dlg_resref: "207luxa",
        node_id: "E_LUXA_1",
        proposed_vo_resref: "pr_ew_x01",
        speaker_name: "Luxa",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Cool cantina drawl hardening on 'Careful where you aim them'; understated warning without raising volume.",
    },
    VoActingNote {
        module: "207tel",
        dlg_resref: "207luxa",
        node_id: "E_LUXA_2",
        proposed_vo_resref: "pr_ew_x02",
        speaker_name: "Luxa",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Flat, unsentimental underworld pragmatism; crisp dismissal of Republic rules ending coldly on 'recycler'.",
    },
    // --- Jana Lorso (`209tel`, `203lorso`) ---
    VoActingNote {
        module: "209tel",
        dlg_resref: "203lorso",
        node_id: "E_LORSO_1",
        proposed_vo_resref: "pr_ew_l01",
        speaker_name: "Jana Lorso",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Crisp executive amusement; brisk corporate poise pleased to argue balance sheets instead of Ithorian slogans.",
    },
    VoActingNote {
        module: "209tel",
        dlg_resref: "203lorso",
        node_id: "E_LORSO_2",
        proposed_vo_resref: "pr_ew_l02",
        speaker_name: "Jana Lorso",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Cold, clipped corporate math; zero apology as she lays out the Republic's bankruptcy and Czerka's price.",
    },
];

// Compile-time check on VO_ACTING_NOTES resref length, lowercase ASCII, and canonical_no_clone.
const _: () = {
    let mut i = 0;
    while i < VO_ACTING_NOTES.len() {
        let note = &VO_ACTING_NOTES[i];
        assert!(note.canonical_no_clone);
        let b = note.proposed_vo_resref.as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            assert!(!b[j].is_ascii_uppercase());
            j += 1;
        }
        i += 1;
    }
};

// =================================================================================================
// 4. Persistent Global Accessors (`Image::extended`, 0 Vanilla Slots)
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for g in ALL_EARLY_WI_GLOBALS {
        ensure_number_global(runner, g);
    }
}

pub fn get_global(server: &Server, name: &str) -> u8 {
    globals::get_value_number(&server.globals, name.as_bytes()).1
}

fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Returns `true` if early WIS/INT check `slot` (`0..8`) has already been completed.
pub fn is_check_done(server: &Server, slot: u8) -> bool {
    core::bit_is_set(get_global(server, GLOBAL_EARLY_WI_M), slot)
}

/// Returns `true` if the Exile deduced the Peragus protocol/assassin droid culprit early (Slot 0).
pub fn has_deduced_peragus_culprit(server: &Server) -> bool {
    is_check_done(server, 0)
}

/// Count of completed early-game WIS/INT checks (`0..=8`).
pub fn completed_check_count(server: &Server) -> u8 {
    core::completed_bit_count(get_global(server, GLOBAL_EARLY_WI_M))
}

fn mark_check_done(runner: &mut Runner, spec: &EarlyCheckSpec) -> bool {
    ensure_globals(runner);
    let bit = 1u8 << spec.slot;
    let cur = get_global(&runner.server, GLOBAL_EARLY_WI_M);
    if (cur & bit) != 0 {
        return false;
    }
    set_global(runner, GLOBAL_EARLY_WI_M, cur | bit);
    if spec.sets_cycle_a_bit0 {
        let cycle_a = get_global(&runner.server, GLOBAL_CYCLE_MASK_A);
        set_global(
            runner,
            GLOBAL_CYCLE_MASK_A,
            cycle_a | CYCLE_A_PERAGUS_WOUND,
        );
    }
    true
}

fn mark_peragus_ex_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = get_global(&runner.server, GLOBAL_PERAGUS_EX);
    if (cur & bit) != 0 {
        return false;
    }
    set_global(runner, GLOBAL_PERAGUS_EX, cur | bit);
    true
}

// =================================================================================================
// 5. Exile-Only Effective WIS / INT / Computer Use Evaluation (Zero Companion Cheese)
// =================================================================================================

/// Returns `true` strictly when the Exile PC is the active controlled party leader.
pub fn is_exile_controlled(runner: &Runner) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    runner.server.party.controlled_creature() == exile
}

fn exile_effective_ability(runner: &Runner, gff_idx: usize, nw_subtype: u16) -> u8 {
    let Some(exile) = exile_pc(runner) else {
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
    let total = if has_races
        && let Some(crate::script::Answer::Push(vals)) = crate::creature_stats::answer(
            runner,
            exile,
            "GetAbilityScore",
            &[Value::Object(exile), Value::Int(nw_ability), Value::Int(0)],
        )
        && let Some(Value::Int(score)) = vals.first()
    {
        score + unhydrated_item_delta
    } else {
        i32::from(c.data.stats.abilities[gff_idx]) + effect_delta + unhydrated_item_delta
    };
    core::clamp_effective_ability(total)
}

/// Exile's live effective Intelligence (`GFF=2 / NW=3`: base + active effects + implants + `GetAbilityScore`).
pub fn exile_effective_intelligence(runner: &Runner) -> u8 {
    exile_effective_ability(runner, GFF_ABILITY_INT, NW_ABILITY_INT_SUBTYPE)
}

/// Exile's live effective Wisdom (`GFF=3 / NW=4`: base + active effects + implants + `GetAbilityScore`).
pub fn exile_effective_wisdom(runner: &Runner) -> u8 {
    exile_effective_ability(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS_SUBTYPE)
}

/// Exile's live effective Computer Use skill rank (`skills.2da` row `0`).
pub fn exile_effective_computer_use(runner: &mut Runner) -> i32 {
    let Some(exile) = exile_pc(runner) else {
        return 0;
    };
    use tsl_world::rules::Rules as _;
    let has_skills = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(SKILL_COMPUTER_USE) < t.skills.len());
    let rank = if has_skills {
        crate::bench::skill_rank(runner, exile, SKILL_COMPUTER_USE)
    } else {
        crate::bench::rank(runner, exile, SKILL_COMPUTER_USE)
    };
    let int_mod = core::ability_modifier(exile_effective_intelligence(runner));
    if has_skills {
        i32::from(rank)
    } else {
        i32::from(rank) + int_mod
    }
}

fn meets_stat_dc(runner: &Runner, spec: &EarlyCheckSpec) -> bool {
    core::stat_meets_threshold(
        spec.stat,
        exile_effective_wisdom(runner),
        exile_effective_intelligence(runner),
        spec.min_score,
    )
}

fn module_matches(runner: &Runner, expected_mod: &str) -> bool {
    let active = active_module_lower(runner);
    !active.is_empty() && active == expected_mod
}

fn can_trigger_spec(runner: &Runner, spec: &EarlyCheckSpec) -> bool {
    if !is_exile_controlled(runner)
        || !module_matches(runner, spec.module)
        || is_check_done(&runner.server, spec.slot)
        || !meets_stat_dc(runner, spec)
    {
        return false;
    }
    // Slot 0 (Peragus Kreia culprit deduction): strictly BEFORE meeting or fighting HK-50
    // (suppress once either `103PER_Talk_HK50 > 0` in Fuel Depot OR `101PER_HK50_Spawned > 0`!).
    if spec.slot == 0
        && (read_global_any(runner, "101PER_HK50_Spawned") > 0
            || read_global_any(runner, "103PER_Talk_HK50") > 0)
    {
        return false;
    }
    true
}

/// Locates the `103per` Maintenance Console (`Tag = "Drocon"`) in the current area.
/// Strictly returns `None` when `"Drocon"` is not present (e.g. in `101per` while talking to Atton),
/// so we NEVER read Atton's own `LocalBoolean(31)` (set by vanilla `101atton.dlg` R87/R200-R203
/// `"Who are you?"`!) or `LocalBoolean(51)` as if it belonged to `Drocon`!
fn drocon_object_id(runner: &Runner) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    for &oid in &area.list {
        match area.get(oid) {
            Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"drocon") => {
                return Some(oid.0);
            }
            Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(b"drocon") => {
                return Some(oid.0);
            }
            _ => {}
        }
    }
    None
}

fn get_local_bool(runner: &mut Runner, obj: u32, index: i32) -> bool {
    if obj == 0 {
        return false;
    }
    matches!(
        runner.engine_call(
            "GetLocalBoolean",
            &[Value::Object(obj), Value::Int(index)],
            obj,
        ),
        crate::script::Answer::Push(vals)
            if matches!(vals.first(), Some(Value::Int(v)) if *v != 0)
    )
}

fn set_local_bool(runner: &mut Runner, obj: u32, index: i32, val: bool) {
    if obj == 0 {
        return;
    }
    let _ = runner.engine_call(
        "SetLocalBoolean",
        &[
            Value::Object(obj),
            Value::Int(index),
            Value::Int(i32::from(val)),
        ],
        obj,
    );
}

fn is_drocon_hk50_smooth(runner: &mut Runner) -> bool {
    let Some(drocon) = drocon_object_id(runner) else {
        return false;
    };
    get_local_bool(runner, drocon, 31)
}

fn is_drocon_voiceprint_spent(runner: &mut Runner) -> bool {
    let Some(drocon) = drocon_object_id(runner) else {
        return false;
    };
    get_local_bool(runner, drocon, 51)
}

/// Clears `103PER_Voice_Frag_1/2/3 = 0`, keeps `DroCon` local bool `31 = 0` so retail `voice.dlg`
/// plays spliced `103voice002` (never smooth HK-50 `103voice001`), sets `DroCon` local bool `51 = 1`
/// so vanilla `R54` can never resurface, and advances `103PER_Airlock_Code` strictly `0 -> 1`
/// (never rolling back `2 -> 1`).
fn finalize_spliced_voiceprint_playback(runner: &mut Runner, owner: u32) {
    write_raw_u8(runner, "103PER_Voice_Frag_1", 0);
    write_raw_u8(runner, "103PER_Voice_Frag_2", 0);
    write_raw_u8(runner, "103PER_Voice_Frag_3", 0);
    let target = drocon_object_id(runner)
        .or_else(|| (module_matches(runner, "103per") && owner != 0).then_some(owner));
    if let Some(drocon) = target {
        set_local_bool(runner, drocon, 31, false);
        set_local_bool(runner, drocon, 51, true);
    }
    if read_global_any(runner, "103PER_Airlock_Code") == 0 {
        write_raw_u8(runner, "103PER_Airlock_Code", 1);
    }
}

/// All three retail Maintenance Officer voice recordings are collected:
/// - `103PER_Voice_Frag_1`: dying screams ("...five droids...") from HK-50 (`"five"`)
/// - `103PER_Voice_Frag_2`: 101per Security Console (`"Maintenance Control"`, `"are"`, `"one"`, `"be"`)
/// - `103PER_Voice_Frag_3`: 103per Maintenance Log 253-15 (`"Voiceprint ID"`)
fn has_all_voiceprint_logs(runner: &Runner) -> bool {
    core::all_three_parts_collected(
        read_global_any(runner, "103PER_Voice_Frag_1"),
        read_global_any(runner, "103PER_Voice_Frag_2"),
        read_global_any(runner, "103PER_Voice_Frag_3"),
    )
}

fn voiceprint_airlock_unlocked(runner: &Runner) -> bool {
    read_global_any(runner, "103PER_Airlock_Code") >= 1
}

fn voiceprint_splice_pending(runner: &mut Runner) -> bool {
    core::sequence_action_pending(
        has_all_voiceprint_logs(runner),
        voiceprint_airlock_unlocked(runner),
        is_drocon_hk50_smooth(runner),
        is_drocon_voiceprint_spent(runner),
        get_global(&runner.server, GLOBAL_PERAGUS_EX),
        BIT_PER_VP_PC_SPLICE | BIT_PER_VP_ATTON_SPLICE,
    )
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

// =================================================================================================
// 6. Custom Dialogue Script Dispatcher (`dialogue::run_vm` hook)
// =================================================================================================

/// Dispatches early WIS/INT checks (`pr_ew_c0..7`, `pr_ew_a0..7`), HK-50 early culprit payoff
/// (`pr_ew_chkp`/`pr_ew_ahkp`), and Entry #100 Maintenance Officer Voiceprint Splice scripts
/// (`pr_vp_*`). Strictly zero faction reputation changes and zero alignment/Undivided shifts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        // --- HK-50 Early Culprit Identification Payoff (`103per/hk50`) ---
        S_CHK_HK50_PAYOFF => {
            let ok = is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && has_deduced_peragus_culprit(&runner.server)
                && (get_global(&runner.server, GLOBAL_PERAGUS_EX) & BIT_PER_HK50_PAYOFF) == 0;
            return Some(Some(i32::from(ok)));
        }
        S_ACT_HK50_PAYOFF => {
            if is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && has_deduced_peragus_culprit(&runner.server)
                && mark_peragus_ex_once(runner, BIT_PER_HK50_PAYOFF)
            {
                award_xp_to_exile(runner, owner, 100);
            }
            return Some(None);
        }

        // --- Entry #100 Voiceprint Splice: Vanilla R54 Guard (HK-50 Smooth Persuade ONLY) ---
        S_CHK_VP_R54_HK50 => {
            let ok = !voiceprint_airlock_unlocked(runner)
                && !is_drocon_voiceprint_spent(runner)
                && is_drocon_hk50_smooth(runner);
            return Some(Some(i32::from(ok)));
        }

        // --- Entry #100 Voiceprint Splice: Path 1 (PC Computer Use on `103per/drocon`) ---
        S_CHK_VP_PC_OK => {
            let ok = is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && voiceprint_splice_pending(runner)
                && exile_effective_computer_use(runner) >= VOICEPRINT_SPLICE_COMP_DC;
            return Some(Some(i32::from(ok)));
        }
        S_CHK_VP_PC_LO => {
            let ok = is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && voiceprint_splice_pending(runner)
                && exile_effective_computer_use(runner) < VOICEPRINT_SPLICE_COMP_DC;
            return Some(Some(i32::from(ok)));
        }
        S_ACT_VP_PC_OK => {
            if is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && has_all_voiceprint_logs(runner)
                && !voiceprint_airlock_unlocked(runner)
                && !is_drocon_hk50_smooth(runner)
                && exile_effective_computer_use(runner) >= VOICEPRINT_SPLICE_COMP_DC
                && mark_peragus_ex_once(runner, BIT_PER_VP_PC_SPLICE)
            {
                finalize_spliced_voiceprint_playback(runner, owner);
                award_xp_to_exile(runner, owner, 150);
            }
            return Some(None);
        }

        // --- Entry #100 Voiceprint Splice: Path 2 (Atton Fallback on `101per/101atton`) ---
        S_CHK_VP_ATTON => {
            let ok = is_exile_controlled(runner)
                && module_matches(runner, "101per")
                && voiceprint_splice_pending(runner);
            return Some(Some(i32::from(ok)));
        }
        S_ACT_VP_ATTON => {
            // Strictly does NOT write `103PER_Voice_Frag_1 = 1` (vanilla `R54` stays hidden and
            // playback on `drocon` is gated exclusively via `BIT_PER_VP_ATTON_SPLICE`).
            if is_exile_controlled(runner)
                && module_matches(runner, "101per")
                && has_all_voiceprint_logs(runner)
                && !voiceprint_airlock_unlocked(runner)
                && mark_peragus_ex_once(runner, BIT_PER_VP_ATTON_SPLICE)
            {
                award_xp_to_exile(runner, owner, 100);
            }
            return Some(None);
        }
        S_CHK_VP_PLAY_AT => {
            let ok = is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && !voiceprint_airlock_unlocked(runner)
                && !is_drocon_voiceprint_spent(runner)
                && !is_drocon_hk50_smooth(runner)
                && (get_global(&runner.server, GLOBAL_PERAGUS_EX) & BIT_PER_VP_ATTON_SPLICE) != 0;
            return Some(Some(i32::from(ok)));
        }
        S_ACT_VP_PLAY_AT => {
            if is_exile_controlled(runner)
                && module_matches(runner, "103per")
                && !voiceprint_airlock_unlocked(runner)
                && !is_drocon_voiceprint_spent(runner)
                && (get_global(&runner.server, GLOBAL_PERAGUS_EX) & BIT_PER_VP_ATTON_SPLICE) != 0
            {
                finalize_spliced_voiceprint_playback(runner, owner);
            }
            return Some(None);
        }
        _ => {}
    }

    for spec in EARLY_CHECKS {
        if name == spec.cond_script {
            return Some(Some(i32::from(can_trigger_spec(runner, spec))));
        }
        if name == spec.act_script {
            // Re-verify Exile control, module, idempotency, and DC inside commit action!
            if can_trigger_spec(runner, spec) && mark_check_done(runner, spec) {
                award_xp_to_exile(runner, owner, spec.xp_reward);
            }
            return Some(None);
        }
    }
    None
}

// =================================================================================================
// 7. Non-Destructive StrRef-First In-Memory DLG Patcher (`dialogue::load` hook)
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

fn loc(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn res(s: &str) -> Res {
    if s.is_empty() {
        [0; 16]
    } else {
        res_from_text(s.as_bytes())
    }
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

/// Constructs an injected dialogue entry strictly obeying Rule 10 (`sound = [0; 16], no_vo = 1,
/// sound_exists = 0`), empty speaker (dialogue owner speaks cleanly), and empty entry script
/// (Escape-safe).
fn entry_node(text: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc(text),
        script: [0; 16],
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
    let mut n = entry_node(text, links);
    n.script = res(script);
    n
}

fn push_entry(dlg: &mut Dlg, node: Node) -> u32 {
    let idx = dlg.entries.len() as u32;
    dlg.entries.push(node);
    dlg.entry_count = dlg.entries.len() as u32;
    idx
}

fn push_reply(dlg: &mut Dlg, node: Node) -> u32 {
    let idx = dlg.replies.len() as u32;
    dlg.replies.push(node);
    dlg.reply_count = dlg.replies.len() as u32;
    idx
}

fn node_text_contains(node: &Node, needle: &str) -> bool {
    node.text.as_ref().is_some_and(|lt| {
        lt.strings
            .iter()
            .any(|(_, b)| String::from_utf8_lossy(b).contains(needle))
    })
}

fn dlg_has_reply_text(dlg: &Dlg, needle: &str) -> bool {
    dlg.replies.iter().any(|r| node_text_contains(r, needle))
}

fn link_signature(links: &[Link]) -> Vec<(u32, Res, Res, u8, u8)> {
    links
        .iter()
        .map(|l| (l.index, l.active, l.active2, l.not, l.not2))
        .collect()
}

fn insert_before_exit(dlg: &mut Dlg, entry_idx: usize, link_item: Link) {
    if let Some(entry) = dlg.entries.get_mut(entry_idx)
        && !entry.links.iter().any(|l| l.index == link_item.index)
    {
        let pos = entry.links.len().saturating_sub(1);
        entry.links.insert(pos, link_item);
        entry.link_count = entry.links.len() as u32;
    }
}

/// Finds the vanilla `drocon.dlg` handoff entry whose reply fires `a_drocondlg_fire` (launching
/// `voice.dlg` with retail `103voice002` spliced playback and returning to `VOICE RECOGNITION CONFIRMED`).
fn find_drocon_voice_handoff_entry(dlg: &Dlg) -> Option<u32> {
    let fire = res("a_drocondlg_fire");
    dlg.entries.iter().enumerate().find_map(|(ei, e)| {
        let links_to_fire = e.links.iter().any(|lk| {
            dlg.replies
                .get(lk.index as usize)
                .is_some_and(|r| r.script == fire)
        });
        links_to_fire.then_some(ei as u32)
    })
}

fn patch_hk50_culprit_payoff(dlg: &mut Dlg) -> bool {
    if dlg_has_reply_text(dlg, HK50_PAYOFF_EXILE_1) {
        return false;
    }
    let hubs: Vec<(usize, Vec<Link>)> = dlg
        .entries
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let sr = e.text.as_ref().map(|lt| lt.strref)?;
            (sr == STRREF_103HK50_GREETING).then(|| (idx, e.links.clone()))
        })
        .collect();
    if hubs.is_empty() {
        return false;
    }
    for (hub_idx, orig_links) in hubs {
        let e2 = push_entry(dlg, entry_node(HK50_PAYOFF_REPLY_2, orig_links));
        let r2 = push_reply(
            dlg,
            reply_node(HK50_PAYOFF_EXILE_2, S_ACT_HK50_PAYOFF, vec![rlink(e2)]),
        );
        let e1 = push_entry(dlg, entry_node(HK50_PAYOFF_REPLY_1, vec![rlink(r2)]));
        let r1 = push_reply(dlg, reply_node(HK50_PAYOFF_EXILE_1, "", vec![rlink(e1)]));
        insert_before_exit(dlg, hub_idx, link(r1, S_CHK_HK50_PAYOFF));
    }
    true
}

fn patch_drocon_voiceprint_splice(dlg: &mut Dlg) -> bool {
    if dlg_has_reply_text(dlg, VP_PC_OPEN) {
        return false;
    }
    let hubs: Vec<(usize, Vec<Link>)> = dlg
        .entries
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let sr = e.text.as_ref().map(|lt| lt.strref)?;
            (sr == STRREF_103DROCON_MAIN).then(|| (idx, e.links.clone()))
        })
        .collect();
    if hubs.is_empty() {
        return false;
    }
    let voice_handoff = find_drocon_voice_handoff_entry(dlg);
    let chk_sensor = res("c_chksensor");
    let chk_hk50_r54 = res(S_CHK_VP_R54_HK50);
    for (hub_idx, orig_links) in hubs {
        // Gate vanilla R54 (`c_chksensor(1,1,1)`) strictly to the HK-50 smooth Persuade path
        // (`DroCon` local bool 31 == 1, local bool 51 == 0, `103PER_Airlock_Code == 0`) so it
        // never duplicates the 3-recording splice or Atton playback, never triggers Obsidian's
        // `a_set103voice(4,0)` smooth-voice overwrite on spliced clips, and never rolls back `2->1`.
        if let Some(hub_entry) = dlg.entries.get_mut(hub_idx) {
            for lk in &mut hub_entry.links {
                if lk.active == chk_sensor
                    && lk.params[0] == 1
                    && lk.params[1] == 1
                    && lk.params[2] == 1
                {
                    lk.active2 = chk_hk50_r54;
                    lk.not2 = 0;
                    lk.logic = 0;
                }
            }
        }
        let final_entry = match voice_handoff {
            Some(e_idx) => e_idx,
            None => push_entry(dlg, entry_node(VP_PC_FALLBACK_DONE, orig_links.clone())),
        };
        // Path 1A: Computer Use >= 4 sequential 7-clip splice -> plays retail voice.dlg (103voice002)!
        let r_play = push_reply(
            dlg,
            reply_node(VP_PC_PLAY, S_ACT_VP_PC_OK, vec![rlink(final_entry)]),
        );
        let e_step2 = push_entry(dlg, entry_node(VP_PC_STEP_2, vec![rlink(r_play)]));
        let r_cont = push_reply(dlg, reply_node(VP_PC_CONT, "", vec![rlink(e_step2)]));
        let e_step1 = push_entry(dlg, entry_node(VP_PC_STEP_1, vec![rlink(r_cont)]));
        let r_ok = push_reply(dlg, reply_node(VP_PC_OPEN, "", vec![rlink(e_step1)]));

        // Path 1B: Computer Use < 4 diagnostic guiding player to Atton fallback!
        let e_lo = push_entry(dlg, entry_node(VP_LO_FAIL, orig_links));
        let r_lo = push_reply(dlg, reply_node(VP_LO_OPEN, "", vec![rlink(e_lo)]));

        // Path 2B: Play back Atton's spliced voiceprint cleanly!
        let r_ap = push_reply(
            dlg,
            reply_node(VP_ATTON_PLAY_OPEN, S_ACT_VP_PLAY_AT, vec![rlink(final_entry)]),
        );

        insert_before_exit(dlg, hub_idx, link(r_ok, S_CHK_VP_PC_OK));
        insert_before_exit(dlg, hub_idx, link(r_lo, S_CHK_VP_PC_LO));
        insert_before_exit(dlg, hub_idx, link(r_ap, S_CHK_VP_PLAY_AT));
    }
    true
}

fn patch_atton_voiceprint_splice(dlg: &mut Dlg) -> bool {
    if dlg_has_reply_text(dlg, VP_ATTON_OPEN) {
        return false;
    }
    let hubs: Vec<(usize, Vec<Link>)> = dlg
        .entries
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let sr = e.text.as_ref().map(|lt| lt.strref)?;
            (sr == STRREF_101ATTON_HUB).then(|| (idx, e.links.clone()))
        })
        .collect();
    if hubs.is_empty() {
        return false;
    }
    for (hub_idx, orig_links) in hubs {
        let e2 = push_entry(dlg, entry_node(VP_ATTON_REPLY_2, orig_links));
        let r2 = push_reply(
            dlg,
            reply_node(VP_ATTON_EXILE_2, S_ACT_VP_ATTON, vec![rlink(e2)]),
        );
        let e1 = push_entry(dlg, entry_node(VP_ATTON_REPLY_1, vec![rlink(r2)]));
        let r1 = push_reply(dlg, reply_node(VP_ATTON_OPEN, "", vec![rlink(e1)]));
        insert_before_exit(dlg, hub_idx, link(r1, S_CHK_VP_ATTON));
    }
    true
}

/// Patches the 8 early-game target `.dlg` files PLUS `103per/hk50` (early culprit payoff) and
/// `103per/drocon` + `101per/101atton` (Entry #100 voiceprint splice) in memory by retail
/// `dialog.tlk` StrRef without touching any retail disk file.
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    let key = resref.to_ascii_lowercase();
    let matching_specs: Vec<&EarlyCheckSpec> = EARLY_CHECKS
        .iter()
        .filter(|s| s.dlg_resref == key)
        .collect();
    let is_extra_target = matches!(key.as_str(), "hk50" | "drocon" | "101atton");
    if matching_specs.is_empty() && !is_extra_target {
        return None;
    }

    let mut patched = vanilla.clone();
    let mut modified = false;

    for spec in matching_specs {
        if dlg_has_reply_text(&patched, spec.exile_opening) {
            continue;
        }
        let matched_hubs: Vec<(usize, Vec<Link>)> = patched
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, e)| {
                let sr = e.text.as_ref().map(|lt| lt.strref)?;
                spec.target_strrefs
                    .contains(&sr)
                    .then(|| (idx, e.links.clone()))
            })
            .collect();
        if matched_hubs.is_empty() {
            continue;
        }

        let mut groups: Vec<(Vec<usize>, Vec<Link>)> = Vec::new();
        for (hub_idx, orig_links) in matched_hubs {
            let sig = link_signature(&orig_links);
            if let Some(group) = groups
                .iter_mut()
                .find(|(_, g_links)| link_signature(g_links) == sig)
            {
                group.0.push(hub_idx);
            } else {
                groups.push((vec![hub_idx], orig_links));
            }
        }

        for (hub_indices, orig_links) in groups {
            let e_concession_idx = push_entry(
                &mut patched,
                entry_node(spec.npc_concession_2, orig_links),
            );
            let r_press_idx = push_reply(
                &mut patched,
                reply_node(spec.exile_press, spec.act_script, vec![rlink(e_concession_idx)]),
            );
            let e_counter_idx = if !spec.exile_mid.is_empty() && !spec.npc_mid.is_empty() {
                let e_mid_idx = push_entry(
                    &mut patched,
                    entry_node(spec.npc_mid, vec![rlink(r_press_idx)]),
                );
                let r_mid_idx = push_reply(
                    &mut patched,
                    reply_node(spec.exile_mid, "", vec![rlink(e_mid_idx)]),
                );
                push_entry(
                    &mut patched,
                    entry_node(spec.npc_counter_1, vec![rlink(r_mid_idx)]),
                )
            } else {
                push_entry(
                    &mut patched,
                    entry_node(spec.npc_counter_1, vec![rlink(r_press_idx)]),
                )
            };
            let r_open_idx = push_reply(
                &mut patched,
                reply_node(spec.exile_opening, "", vec![rlink(e_counter_idx)]),
            );

            for hub_idx in hub_indices {
                insert_before_exit(&mut patched, hub_idx, link(r_open_idx, spec.cond_script));
            }
            modified = true;
        }
    }

    if key == "hk50" && patch_hk50_culprit_payoff(&mut patched) {
        modified = true;
    }
    if key == "drocon" && patch_drocon_voiceprint_splice(&mut patched) {
        modified = true;
    }
    if key == "101atton" && patch_atton_voiceprint_splice(&mut patched) {
        modified = true;
    }

    modified.then_some(patched)
}

// =================================================================================================
// 8. Comprehensive Unit & Live Retail (Vanilla + TSLRCM) Regression Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::Path;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_nwscript::commands::globals::{self, EXTENDED_SLOT_BASE, KIND_NUMBER};

    use crate::faction_bridge::{FactionId, get_rep};
    use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
    use crate::server::SimArea;

    const KOTOR_MODULES_DIR: &str =
        r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II\Modules";

    struct NoVoice;
    impl tsl_dialogue::AlienVoice for NoVoice {
        fn emotion_label(&mut self, _: i32) -> Option<Vec<u8>> {
            None
        }
        fn voice(&mut self, _: i32, _: &[u8]) -> Option<Vec<u8>> {
            None
        }
    }

    fn build_test_runner(
        module: &str,
        exile_int: u8,
        exile_wis: u8,
        good_evil: u16,
    ) -> (Runner, u32, u32, u32) {
        let mut s = Server::blank_for_test();
        s.module.name = module.to_string();
        s.module.entry_area = module.to_string();
        let area_id = s.ids.allocate(false);
        s.area = Some(SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        ));

        let pc_id = s.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"player".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = good_evil;
        pc.stats.base_alignment = good_evil;
        pc.stats.abilities = [10, 10, exile_int, exile_wis, 10, 10];
        pc.stats.rules.skill_ranks = vec![0; 8];
        s.register_creature(pc, None);

        // High-stat companion (INT 18, WIS 18) to prove Exile-only anti-cheese!
        let comp_id = s.ids.allocate(false);
        let mut comp = tsl_world::Creature::new(comp_id);
        comp.object.tag = b"t3m4".to_vec();
        comp.stats.is_pc = 0;
        comp.player_created = 0;
        comp.party_member = 1;
        comp.stats.abilities = [10, 10, 18, 18, 10, 10];
        s.register_creature(comp, None);

        let npc_id = s.ids.allocate(false);
        let mut npc = tsl_world::Creature::new(npc_id);
        npc.object.tag = b"test_npc".to_vec();
        npc.stats.is_pc = 0;
        npc.stats.interruptable = 1;
        s.register_creature(npc, None);

        s.party.creatures = vec![pc_id.0, comp_id.0];
        s.party.controlled = Some(pc_id.0);
        let runner = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());
        (runner, pc_id.0, comp_id.0, npc_id.0)
    }

    fn load_dlg_from_erf(erf_path: &Path, resref: &str) -> Dlg {
        let bytes = std::fs::read(erf_path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", erf_path.display()));
        let erf = tsl_formats::erf::Erf::parse(bytes)
            .unwrap_or_else(|e| panic!("failed parsing ERF {}: {e:?}", erf_path.display()));
        let entry = erf
            .find(resref, tsl_formats::ResType(2029))
            .unwrap_or_else(|| panic!("DLG `{resref}` not found in {}", erf_path.display()));
        let raw = erf
            .read(entry)
            .unwrap_or_else(|e| panic!("failed reading `{resref}` from {}: {e:?}", erf_path.display()));
        let gff = tsl_world::gff::File::new(raw)
            .unwrap_or_else(|| panic!("invalid GFF for `{resref}` in {}", erf_path.display()));
        let mut no_voice = NoVoice;
        let dlg = Dlg::load(
            &gff,
            &res_from_text(resref.as_bytes()),
            true,
            &mut no_voice,
        );
        assert!(dlg.ok, "Dlg::load failed for `{resref}` in {}", erf_path.display());
        dlg
    }

    fn synthetic_dlg_with_strref(resref: &str, hub_strref: u32) -> Dlg {
        let r = res(resref);
        let cycle = angle_cycle(&r);
        let mut hub = entry_node("Hub greeting", vec![rlink(0), rlink(1)]);
        hub.text = Some(LocText {
            strref: hub_strref,
            strings: vec![(0, b"Hub greeting".to_vec())],
        });
        let replies = vec![
            reply_node("Ask question.", "", vec![]),
            reply_node("Leave.", "", vec![]),
        ];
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
            entry_count: 1,
            entries: vec![hub],
            entries_allocated: true,
            reply_count: replies.len() as u32,
            replies,
            replies_allocated: true,
            starting_count: 1,
            starting: vec![rlink(0)],
            starting_allocated: true,
            stunts: Vec::new(),
            stunt_count: 0,
            angle_cycle: cycle,
            second_cycle: cycle,
        }
    }

    #[test]
    fn specs_ascii_rule10_rule12_rule13_vo_notes_and_override_namespace_clean() {
        assert_eq!(EARLY_CHECKS.len(), 8);
        let mut seen_scripts = HashSet::new();
        for spec in EARLY_CHECKS {
            assert!(seen_scripts.insert(spec.cond_script));
            assert!(seen_scripts.insert(spec.act_script));
            let expected_prefix = match spec.stat {
                CheckStat::Wisdom => format!("[Wisdom {}]", spec.min_score),
                CheckStat::Intelligence => format!("[Intelligence {}]", spec.min_score),
                CheckStat::WisdomOrIntelligence => {
                    format!("[Wisdom / Intelligence {}]", spec.min_score)
                }
            };
            assert!(
                spec.exile_opening.starts_with(&expected_prefix),
                "{} opening must start with {}",
                spec.id,
                expected_prefix
            );
            assert!(
                spec.exile_opening.len() <= 190,
                "{} opening exceeds 190-char Rule 13 cap ({} chars)",
                spec.id,
                spec.exile_opening.len()
            );

            // Entry #85 #1: Peragus Kreia check must NEVER contain purged AI-slop aphorisms and
            // must deduce the protocol/assassin droid culprit before Atton/HK-50!
            if spec.dlg_resref == "101kreia" {
                assert!(
                    spec.exile_press.to_ascii_lowercase().contains("protocol droid"),
                    "101kreia check must deduce the protocol/assassin droid culprit"
                );
            }
            // Entry #98: Atton's FIRST reaction on INT 12 must immediately blame the protocol droid!
            if spec.dlg_resref == "101atton" {
                let c1 = spec.npc_counter_1.to_ascii_lowercase();
                assert!(
                    c1.contains("protocol droid") && c1.contains("hate droids"),
                    "Entry #98: Atton's first instinct must blame the protocol droid because he hates droids"
                );
            }

            // Entry #57 Major #2: 152har/medcon keeps inner sensation isolated in \n\n[...].
            if spec.dlg_resref == "medcon" {
                assert!(
                    spec.npc_concession_2.contains("\n\n[") && spec.npc_concession_2.ends_with(']'),
                    "152har/medcon must isolate inner sensation in \\n\\n[...]"
                );
            }

            for (label, text) in [
                ("opening", spec.exile_opening),
                ("counter1", spec.npc_counter_1),
                ("exile_mid", spec.exile_mid),
                ("npc_mid", spec.npc_mid),
                ("press", spec.exile_press),
                ("concession2", spec.npc_concession_2),
            ] {
                if text.is_empty() && matches!(label, "exile_mid" | "npc_mid") {
                    continue;
                }
                assert!(text.is_ascii(), "{}.{label} must be pure 7-bit ASCII", spec.id);
                assert!(!text.trim().is_empty(), "{}.{label} empty", spec.id);
                assert!(!text.contains('*'), "{}.{label} contains Markdown '*'", spec.id);
                assert!(
                    !text.contains('{') && !text.contains('}'),
                    "{}.{label} contains raw stage braces",
                    spec.id
                );
                let lower = text.to_ascii_lowercase();
                // Rule 12: zero purged AI-slop idioms!
                assert!(!lower.contains("does not ask permission"), "Rule 12 violation: {text}");
                assert!(!lower.contains("remember how this stillness"), "Rule 12 violation: {text}");
                assert!(!lower.contains("hollow pull"), "Rule 12 violation: {text}");
                assert!(!lower.contains("g0-t0") && !lower.contains("goto"), "no G0-T0 spoilers");
                assert!(!lower.contains("severed myself"), "no Act III Dantooine spoiler");
                assert!(!lower.contains("pr_"), "no raw PR_* identifiers in prose");
                for mod_id in ["101per", "151har", "152har", "202tel", "207tel", "209tel"] {
                    assert!(!lower.contains(mod_id), "no raw module id {mod_id} in prose");
                }
            }
        }

        // Verify VO_ACTING_NOTES: all 17 spoken NPC lines, canonical_no_clone=true, unique resrefs.
        assert_eq!(VO_ACTING_NOTES.len(), 17);
        let mut seen_vo = HashSet::new();
        for note in VO_ACTING_NOTES {
            assert!(note.canonical_no_clone, "retail KOTOR II NPC must set canonical_no_clone=true");
            assert!(seen_vo.insert(note.proposed_vo_resref), "duplicate VO resref");
            assert!(note.proposed_vo_resref.starts_with("pr_ew_"));
            assert!(matches!(
                note.dramatic_stakes,
                "routine" | "tense" | "high_stakes" | "climactic"
            ));
            assert!(
                note.acting_direction.is_ascii() && note.acting_direction.len() >= 40,
                "acting direction too short or non-ASCII on {}",
                note.node_id
            );
        }
    }

    #[test]
    fn extended_globals_consume_zero_vanilla_slots_and_roundtrip() {
        let mut server = Server::blank_for_test();
        for i in 0..1000u32 {
            let key = format!("TSLRCM_NUM_{i:04}");
            assert!(globals::add(&mut server.globals, key.as_bytes(), KIND_NUMBER).is_some());
        }
        assert_eq!(server.globals.counts(), [0, 1000, 0, 0]);

        let mut r = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        ensure_globals(&mut r);

        assert_eq!(
            r.server.globals.counts(),
            [0, 1000, 0, 0],
            "PR_EARLY_WI_M / PR_CYCLE_MASK_A / PR_PERAGUS_EX MUST consume ZERO vanilla slots"
        );
        for key in ALL_EARLY_WI_GLOBALS {
            let slot = globals::find(&r.server.globals, key.as_bytes()).unwrap();
            assert!(slot >= EXTENDED_SLOT_BASE);
        }

        set_global(&mut r, GLOBAL_EARLY_WI_M, 0b1010_0101);
        set_global(&mut r, GLOBAL_CYCLE_MASK_A, CYCLE_A_PERAGUS_WOUND);
        set_global(&mut r, GLOBAL_PERAGUS_EX, BIT_PER_HK50_PAYOFF | BIT_PER_VP_PC_SPLICE);

        let gff_bytes = tsl_world::save::globals::write_table(&r.server.globals);
        let parsed_vanilla = tsl_formats::save::globals::Globals::parse(&gff_bytes)
            .expect("GLOBALVARS.res must stay 100% compatible with retail GFF parsers");
        assert_eq!(parsed_vanilla.numbers.len(), 1000);

        let mut reloaded = tsl_world::save::globals::new_table();
        for i in 0..1000u32 {
            let key = format!("TSLRCM_NUM_{i:04}");
            globals::add(&mut reloaded, key.as_bytes(), KIND_NUMBER).unwrap();
        }
        tsl_world::save::globals::load(&mut reloaded, &gff_bytes).expect("load GLOBALVARS.res");
        assert_eq!(
            globals::get_value_number(&reloaded, GLOBAL_PERAGUS_EX.as_bytes()).1,
            BIT_PER_HK50_PAYOFF | BIT_PER_VP_PC_SPLICE
        );
    }

    #[test]
    fn live_vanilla_and_tslrcm_dlgs_patch_idempotently_including_hk50_and_drocon_voiceprint() {
        let modules_dir = Path::new(KOTOR_MODULES_DIR);
        assert!(
            modules_dir.exists(),
            "retail KOTOR II Modules dir required at {KOTOR_MODULES_DIR}"
        );

        for spec in EARLY_CHECKS {
            let van_path = modules_dir.join(format!("{}_dlg.erf", spec.module));
            let rcm_path = modules_dir.join(format!("{}.mod", spec.module));
            assert!(van_path.exists(), "missing Vanilla ERF {}", van_path.display());
            assert!(rcm_path.exists(), "missing TSLRCM MOD {}", rcm_path.display());

            for (label, path) in [("Vanilla", &van_path), ("TSLRCM", &rcm_path)] {
                let base = load_dlg_from_erf(path, spec.dlg_resref);
                let base_entries = base.entries.len();
                let patched = patch_dialogue_if_needed(spec.dlg_resref, &base).unwrap_or_else(|| {
                    panic!("[{label}] failed to patch {}/{}", spec.module, spec.dlg_resref)
                });
                assert!(
                    patch_dialogue_if_needed(spec.dlg_resref, &patched).is_none(),
                    "[{label}] {}/{} re-patch must be a clean no-op",
                    spec.module,
                    spec.dlg_resref
                );

                for e in &patched.entries[base_entries..] {
                    assert_eq!(e.sound, [0; 16], "[{label}] {} non-empty sound", spec.id);
                    assert_eq!(e.no_vo, 1);
                    assert_eq!(e.sound_exists, 0);
                    assert_eq!(e.script, [0; 16]);
                    assert!(e.speaker.is_empty());
                }

                let mut matched_count = 0usize;
                for (hub_idx, orig_entry) in base.entries.iter().enumerate() {
                    let sr = orig_entry.text.as_ref().map(|lt| lt.strref).unwrap_or(u32::MAX);
                    if !spec.target_strrefs.contains(&sr) {
                        continue;
                    }
                    matched_count += 1;
                    let new_entry = &patched.entries[hub_idx];
                    let injected_link = new_entry
                        .links
                        .iter()
                        .find(|l| l.active == res(spec.cond_script))
                        .unwrap_or_else(|| {
                            panic!("[{label}] {} missing cond link on E{hub_idx}", spec.id)
                        });
                    let r_open = &patched.replies[injected_link.index as usize];
                    assert_eq!(r_open.script, [0; 16], "R_OPEN must be Escape-safe");
                    assert!(node_text_contains(r_open, spec.exile_opening));
                    let e1 = &patched.entries[r_open.links[0].index as usize];
                    assert!(node_text_contains(e1, spec.npc_counter_1));

                    let r_press = if !spec.exile_mid.is_empty() {
                        let r_mid = &patched.replies[e1.links[0].index as usize];
                        assert_eq!(r_mid.script, [0; 16], "R_MID must be Escape-safe");
                        assert!(node_text_contains(r_mid, spec.exile_mid));
                        let e_mid = &patched.entries[r_mid.links[0].index as usize];
                        assert!(node_text_contains(e_mid, spec.npc_mid));
                        &patched.replies[e_mid.links[0].index as usize]
                    } else {
                        &patched.replies[e1.links[0].index as usize]
                    };
                    assert_eq!(r_press.script, res(spec.act_script));
                    let e_concession = &patched.entries[r_press.links[0].index as usize];
                    assert!(node_text_contains(e_concession, spec.npc_concession_2));
                    assert_eq!(
                        link_signature(&e_concession.links),
                        link_signature(&orig_entry.links),
                        "[{label}] {} final beat must return to exact original hub links",
                        spec.id
                    );
                }
                assert_eq!(matched_count, spec.target_strrefs.len());

                if spec.dlg_resref == "207luxa" {
                    for forbidden_sr in [81_807u32, 81_805u32] {
                        let e_idx = base
                            .entries
                            .iter()
                            .position(|e| e.text.as_ref().is_some_and(|lt| lt.strref == forbidden_sr))
                            .unwrap();
                        assert_eq!(
                            patched.entries[e_idx].links.len(),
                            base.entries[e_idx].links.len()
                        );
                    }
                }
            }
        }

        // Verify live Vanilla & TSLRCM `103per/hk50.dlg` (early culprit payoff) and `103per/drocon.dlg`
        // (Entry #100 voiceprint splice feeding cleanly into retail `a_drocondlg_fire` -> `voice.dlg`!)
        for (label, path) in [
            ("Vanilla", modules_dir.join("103per_dlg.erf")),
            ("TSLRCM", modules_dir.join("103per.mod")),
        ] {
            let hk_base = load_dlg_from_erf(&path, "hk50");
            let hk_patched = patch_dialogue_if_needed("hk50", &hk_base)
                .unwrap_or_else(|| panic!("[{label}] failed to patch 103per/hk50"));
            assert!(patch_dialogue_if_needed("hk50", &hk_patched).is_none());
            assert!(dlg_has_reply_text(&hk_patched, HK50_PAYOFF_EXILE_1));

            let dc_base = load_dlg_from_erf(&path, "drocon");
            let handoff_e = find_drocon_voice_handoff_entry(&dc_base)
                .unwrap_or_else(|| panic!("[{label}] 103per/drocon missing a_drocondlg_fire handoff"));
            let dc_patched = patch_dialogue_if_needed("drocon", &dc_base)
                .unwrap_or_else(|| panic!("[{label}] failed to patch 103per/drocon"));
            assert!(patch_dialogue_if_needed("drocon", &dc_patched).is_none());
            let r_play = dc_patched
                .replies
                .iter()
                .find(|r| node_text_contains(r, VP_PC_PLAY))
                .expect("voiceprint playback reply injected");
            assert_eq!(r_play.script, res(S_ACT_VP_PC_OK));
            assert_eq!(
                r_play.links[0].index, handoff_e,
                "[{label}] spliced voiceprint playback must route directly to retail voice.dlg handoff"
            );
            // Verify vanilla R54 link (`c_chksensor(1,1,1)`) is gated cleanly via `S_CHK_VP_R54_HK50`.
            let dc_hub = dc_patched
                .entries
                .iter()
                .find(|e| e.text.as_ref().is_some_and(|lt| lt.strref == STRREF_103DROCON_MAIN))
                .expect("103per/drocon main hub");
            let r54_link = dc_hub
                .links
                .iter()
                .find(|l| l.active == res("c_chksensor") && l.params[0] == 1 && l.params[1] == 1 && l.params[2] == 1)
                .expect("vanilla R54 link preserved");
            assert_eq!(r54_link.active2, res(S_CHK_VP_R54_HK50));
            assert_eq!(r54_link.not2, 0);
            assert_eq!(r54_link.logic, 0);
        }

        // Verify `101per/hk50.dlg` (lacks sr=76577) and `203tel/203lorso.dlg` stay untouched!
        let hk101 = load_dlg_from_erf(&modules_dir.join("101per_dlg.erf"), "hk50");
        assert!(patch_dialogue_if_needed("hk50", &hk101).is_none());
        for path in [
            modules_dir.join("203tel_dlg.erf"),
            modules_dir.join("203tel.mod"),
        ] {
            let comm_dlg = load_dlg_from_erf(&path, "203lorso");
            assert!(patch_dialogue_if_needed("203lorso", &comm_dlg).is_none());
        }
    }

    #[test]
    fn peragus_culprit_deduction_allows_wis_or_int_12_and_pays_off_at_hk50() {
        // 1. WIS 12 + INT 10 passes Slot 0 before HK-50 spawns!
        let (mut r_wis, pc_w, _, npc_w) = build_test_runner("101per", 10, 12, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_wis, "pr_ew_c0", npc_w), Some(Some(1)));

        // 2. INT 12 + WIS 10 ALSO passes Slot 0 before HK-50 spawns!
        let (mut r_int, pc_i, comp_i, npc_i) = build_test_runner("101per", 12, 10, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_int, "pr_ew_c0", npc_i), Some(Some(1)));
        // Companion leader still blocked!
        r_int.server.party.controlled = Some(comp_i);
        assert_eq!(run_custom_dialogue_script(&mut r_int, "pr_ew_c0", npc_i), Some(Some(0)));
        r_int.server.party.controlled = Some(pc_i);

        // Once HK-50 has already been met in 103per (`103PER_Talk_HK50 = 1`) OR ambushed in 101per
        // (`101PER_HK50_Spawned = 1`), Slot 0 closes cleanly (both cond & commit)!
        write_raw_u8(&mut r_int, "103PER_Talk_HK50", 1);
        assert_eq!(run_custom_dialogue_script(&mut r_int, "pr_ew_c0", npc_i), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_int, "pr_ew_a0", npc_i), Some(None));
        assert!(!has_deduced_peragus_culprit(&r_int.server));
        write_raw_u8(&mut r_int, "103PER_Talk_HK50", 0);

        write_raw_u8(&mut r_int, "101PER_HK50_Spawned", 1);
        assert_eq!(run_custom_dialogue_script(&mut r_int, "pr_ew_c0", npc_i), Some(Some(0)));
        write_raw_u8(&mut r_int, "101PER_HK50_Spawned", 0);

        // Commit Slot 0 -> +150 XP, sets BIT_101KREIA_WIS12 + PR_CYCLE_MASK_A bit 0!
        assert_eq!(run_custom_dialogue_script(&mut r_int, "pr_ew_a0", npc_i), Some(None));
        assert!(has_deduced_peragus_culprit(&r_int.server));
        assert_eq!(r_int.creature_of(pc_i).unwrap().data.stats.experience, 150);

        // Early culprit payoff unlocks on `103per/hk50` and awards +100 XP one-shot!
        r_int.server.module.name = "103per".into();
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_HK50_PAYOFF, npc_i), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_ACT_HK50_PAYOFF, npc_i), Some(None));
        assert_eq!(r_int.creature_of(pc_i).unwrap().data.stats.experience, 250);
        // Strictly idempotent!
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_HK50_PAYOFF, npc_i), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_ACT_HK50_PAYOFF, npc_i), Some(None));
        assert_eq!(r_int.creature_of(pc_i).unwrap().data.stats.experience, 250);
        let _ = pc_w;
    }

    #[test]
    fn entry100_voiceprint_splice_computer_use_and_atton_fallback_paths() {
        // Verify Entry #100 / Jack #249 prose explicitly calls out splicing "five" from the
        // Maintenance Officer's dying scream ("five droids!") on BOTH drocon and Atton paths!
        assert!(VP_PC_STEP_2.contains("'five'") && VP_PC_STEP_2.contains("five droids!"));
        assert!(VP_LO_FAIL.contains("five droids!"));
        assert!(VP_ATTON_REPLY_1.contains("'five'") && VP_ATTON_REPLY_1.contains("five droids!"));

        // Path 1: High Computer Use (rank 4) splices directly on `103per/drocon` once ALL THREE
        // retail logs (`Frag_1` dying scream "five droids!" + `Frag_2` Security Log + `Frag_3`
        // Log 253-15) are recorded and HK-50 smooth mimic (`local_bool[31]`) is NOT set!
        let (mut r_pc, pc_id, _, drocon_id) = build_test_runner("103per", 12, 10, 50);
        if let Some(Thing::Creature(c)) = r_pc.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(drocon_id)) {
            c.data.object.tag = b"Drocon".to_vec();
        }
        if let Some(Thing::Creature(c)) = r_pc.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_id)) {
            c.data.stats.rules.skill_ranks[usize::from(SKILL_COMPUTER_USE)] = 4;
        }
        // Locked until ALL THREE recordings (`Frag_1` + `Frag_2` + `Frag_3`) are recorded!
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_OK, drocon_id), Some(Some(0)));
        write_raw_u8(&mut r_pc, "103PER_Voice_Frag_2", 1);
        write_raw_u8(&mut r_pc, "103PER_Voice_Frag_3", 1);
        assert_eq!(
            run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_OK, drocon_id),
            Some(Some(0)),
            "must require Frag_1 ('five droids!' dying scream) before splicing"
        );
        write_raw_u8(&mut r_pc, "103PER_Voice_Frag_1", 1);
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_OK, drocon_id), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_LO, drocon_id), Some(Some(0)));
        assert_eq!(
            run_custom_dialogue_script(&mut r_pc, S_CHK_VP_R54_HK50, drocon_id),
            Some(Some(0)),
            "vanilla R54 MUST stay hidden on spliced path (zero duplicate replies!)"
        );

        // If player tricked HK-50 (`Drocon` local bool 31 = 1), R54 opens and custom splice hides!
        set_local_bool(&mut r_pc, drocon_id, 31, true);
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_R54_HK50, drocon_id), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_OK, drocon_id), Some(Some(0)));
        set_local_bool(&mut r_pc, drocon_id, 31, false);

        // Commit PC splice -> clears Frag_1/2/3 = 0, keeps local bool 31 = 0 (voice.dlg plays
        // spliced `103voice002`!), sets local bool 51 = 1, sets Airlock_Code = 1, +150 XP one-shot!
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_ACT_VP_PC_OK, drocon_id), Some(None));
        assert_eq!(read_global_any(&r_pc, "103PER_Voice_Frag_1"), 0);
        assert_eq!(read_global_any(&r_pc, "103PER_Voice_Frag_2"), 0);
        assert_eq!(read_global_any(&r_pc, "103PER_Voice_Frag_3"), 0);
        assert!(!get_local_bool(&mut r_pc, drocon_id, 31), "local bool 31 MUST stay 0 -> 103voice002");
        assert!(get_local_bool(&mut r_pc, drocon_id, 51), "local bool 51 MUST be 1 -> R54 retired");
        assert_eq!(read_global_any(&r_pc, "103PER_Airlock_Code"), 1);
        assert_eq!(r_pc.creature_of(pc_id).unwrap().data.stats.experience, 150);
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_OK, drocon_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_R54_HK50, drocon_id), Some(Some(0)));

        // Post-unlock airlock open (`a_setaircode2` -> `103PER_Airlock_Code = 2`):
        // Re-evaluating or even force-calling splice scripts MUST NEVER roll `2 -> 1`!
        write_raw_u8(&mut r_pc, "103PER_Airlock_Code", 2);
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_R54_HK50, drocon_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_CHK_VP_PC_OK, drocon_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_pc, S_ACT_VP_PC_OK, drocon_id), Some(None));
        assert_eq!(read_global_any(&r_pc, "103PER_Airlock_Code"), 2);

        // Path 2: Low Computer Use (rank 0, INT 10) fails Computer Use check on `103per/drocon`
        // -> takes all 3 recordings to Atton on `101per/101atton` -> Atton splices (+100 XP,
        //    sets BIT_PER_VP_ATTON_SPLICE without forging Frag_1!) -> returns to `103per/drocon`
        //    (vanilla R54 STILL hidden!) -> plays Atton's splice -> clears Frag_1/2/3 = 0,
        //    keeps local bool 31 = 0 (`103voice002`!), sets local bool 51 = 1, Airlock_Code = 1!
        let (mut r_lo, _, _, drocon_lo) = build_test_runner("103per", 10, 10, 50);
        if let Some(Thing::Creature(c)) = r_lo.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(drocon_lo)) {
            c.data.object.tag = b"Drocon".to_vec();
        }
        write_raw_u8(&mut r_lo, "103PER_Voice_Frag_1", 1);
        write_raw_u8(&mut r_lo, "103PER_Voice_Frag_2", 1);
        write_raw_u8(&mut r_lo, "103PER_Voice_Frag_3", 1);
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_PC_OK, drocon_lo), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_PC_LO, drocon_lo), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_R54_HK50, drocon_lo), Some(Some(0)));

        // Switch to `101per` where `"Drocon"` is NOT in the area and Atton (`owner`) has
        // `LocalBoolean(31) = true` AND `LocalBoolean(51) = true` (matching retail `101atton.dlg`
        // R87/R200-R203 `"Who are you?"`!). `S_CHK_VP_ATTON` MUST still return `1`!
        let (mut r_101, pc_101, _, atton_id) = build_test_runner("101per", 10, 10, 50);
        if let Some(Thing::Creature(c)) = r_101.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton_id)) {
            c.data.object.tag = b"atton".to_vec();
        }
        assert_eq!(drocon_object_id(&r_101), None, "101per must NOT resolve Drocon");
        set_local_bool(&mut r_101, atton_id, 31, true);
        set_local_bool(&mut r_101, atton_id, 51, true);
        write_raw_u8(&mut r_101, "103PER_Voice_Frag_1", 1);
        write_raw_u8(&mut r_101, "103PER_Voice_Frag_2", 1);
        write_raw_u8(&mut r_101, "103PER_Voice_Frag_3", 1);
        assert_eq!(
            run_custom_dialogue_script(&mut r_101, S_CHK_VP_ATTON, atton_id),
            Some(Some(1)),
            "Atton's own LocalBoolean(31)/(51) in 101per MUST NEVER block S_CHK_VP_ATTON!"
        );
        assert_eq!(run_custom_dialogue_script(&mut r_101, S_ACT_VP_ATTON, atton_id), Some(None));
        assert_eq!(read_global_any(&r_101, "103PER_Airlock_Code"), 0);
        assert_eq!(r_101.creature_of(pc_101).unwrap().data.stats.experience, 100);
        assert_eq!(run_custom_dialogue_script(&mut r_101, S_CHK_VP_ATTON, atton_id), Some(Some(0)));
        // Mirror Atton's splice bit back into `103per` runner (simulating module transition `101per` -> `103per`)!
        set_global(&mut r_lo, GLOBAL_PERAGUS_EX, BIT_PER_VP_ATTON_SPLICE);

        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_R54_HK50, drocon_lo), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_PLAY_AT, drocon_lo), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_ACT_VP_PLAY_AT, drocon_lo), Some(None));
        assert_eq!(read_global_any(&r_lo, "103PER_Voice_Frag_1"), 0);
        assert_eq!(read_global_any(&r_lo, "103PER_Voice_Frag_2"), 0);
        assert_eq!(read_global_any(&r_lo, "103PER_Voice_Frag_3"), 0);
        assert!(!get_local_bool(&mut r_lo, drocon_lo, 31), "Atton path MUST play spliced 103voice002");
        assert!(get_local_bool(&mut r_lo, drocon_lo, 51), "Atton path MUST set local bool 51 = 1");
        assert_eq!(read_global_any(&r_lo, "103PER_Airlock_Code"), 1);
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_PLAY_AT, drocon_lo), Some(Some(0)));

        // Post-unlock airlock open (`103PER_Airlock_Code = 2`) MUST NEVER roll back `2 -> 1`!
        write_raw_u8(&mut r_lo, "103PER_Airlock_Code", 2);
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_VP_PLAY_AT, drocon_lo), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_ACT_VP_PLAY_AT, drocon_lo), Some(None));
        assert_eq!(read_global_any(&r_lo, "103PER_Airlock_Code"), 2);
    }

    #[test]
    fn live_escape_safety_zero_rep_and_zero_alignment_center_pull_across_all_8_checks() {
        for start_align in [95u16, 5u16] {
            let (mut runner, pc_id, _, npc_id) = build_test_runner("101per", 14, 14, start_align);
            let mut quiet = crate::script::Quiet;
            let mut expected_xp = 0u32;

            for spec in EARLY_CHECKS {
                runner.server.module.name = spec.module.to_string();
                runner.server.module.entry_area = spec.module.to_string();

                let base = synthetic_dlg_with_strref(spec.dlg_resref, spec.target_strrefs[0]);
                let patched = patch_dialogue_if_needed(spec.dlg_resref, &base).unwrap();
                runner
                    .server
                    .dialogue
                    .custom_dlgs
                    .insert(spec.dlg_resref.to_string(), patched);

                // 1. Escape-abort at Beat 1 commits NOTHING!
                runner.server.dialogue.gui_state = 0;
                assert!(crate::dialogue::start(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    pc_id,
                    spec.dlg_resref,
                    0,
                ));
                let _ = crate::dialogue::advance(&mut runner, &mut quiet, true, 60_000);
                let hub_view = crate::dialogue::view(&mut runner).expect("hub view");
                let r_open_link = hub_view
                    .replies
                    .iter()
                    .find(|rep| rep.2.contains(spec.exile_opening))
                    .unwrap_or_else(|| panic!("{} opening reply not offered", spec.id))
                    .0;
                let _ = crate::dialogue::reply(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    crate::dialogue::PLAYER,
                    r_open_link,
                );
                let _ = crate::dialogue::advance(&mut runner, &mut quiet, true, 60_000);

                let beat1 = crate::dialogue::view(&mut runner).expect("Beat 1 view");
                let (e1_idx, _, _, _, e1_txt) = beat1.entry.expect("E_COUNTER entry shown");
                assert!(e1_txt.contains(spec.npc_counter_1));
                crate::dialogue::reply_dialog(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    crate::dialogue::PLAYER,
                    -1,
                    0,
                    e1_idx,
                    0,
                );
                crate::dialogue::update(&mut runner, &mut quiet);
                assert_eq!(crate::dialogue::running(&runner), None);
                assert!(!is_check_done(&runner.server, spec.slot), "{} committed on Escape!", spec.id);
                assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.experience, expected_xp);

                // 2. Complete full exchange through final reply -> commits cleanly!
                runner.server.dialogue.gui_state = 0;
                assert!(crate::dialogue::start(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    pc_id,
                    spec.dlg_resref,
                    0,
                ));
                let _ = crate::dialogue::advance(&mut runner, &mut quiet, true, 60_000);
                let r_open_link2 = crate::dialogue::view(&mut runner)
                    .expect("hub view 2")
                    .replies
                    .iter()
                    .find(|rep| rep.2.contains(spec.exile_opening))
                    .unwrap()
                    .0;
                let _ = crate::dialogue::reply(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    crate::dialogue::PLAYER,
                    r_open_link2,
                );
                let _ = crate::dialogue::advance(&mut runner, &mut quiet, true, 60_000);

                if !spec.exile_mid.is_empty() {
                    let mid_view = crate::dialogue::view(&mut runner).expect("mid view");
                    let r_mid_link = mid_view
                        .replies
                        .iter()
                        .find(|rep| rep.2.contains(spec.exile_mid))
                        .unwrap()
                        .0;
                    let _ = crate::dialogue::reply(
                        &mut runner,
                        &mut quiet,
                        npc_id,
                        crate::dialogue::PLAYER,
                        r_mid_link,
                    );
                    let _ = crate::dialogue::advance(&mut runner, &mut quiet, true, 60_000);
                }

                let press_view = crate::dialogue::view(&mut runner).expect("press view");
                let r_press_link = press_view
                    .replies
                    .iter()
                    .find(|rep| rep.2.contains(spec.exile_press))
                    .unwrap_or_else(|| panic!("{} press reply missing", spec.id))
                    .0;
                let _ = crate::dialogue::reply(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    crate::dialogue::PLAYER,
                    r_press_link,
                );
                let _ = crate::dialogue::advance(&mut runner, &mut quiet, true, 60_000);

                let beat_last = crate::dialogue::view(&mut runner).expect("final view");
                let (e2_idx, _, _, _, e2_txt) = beat_last.entry.expect("E_CONCESSION entry shown");
                assert!(e2_txt.contains(spec.npc_concession_2));
                crate::dialogue::reply_dialog(
                    &mut runner,
                    &mut quiet,
                    npc_id,
                    crate::dialogue::PLAYER,
                    -1,
                    0,
                    e2_idx,
                    0,
                );
                crate::dialogue::update(&mut runner, &mut quiet);

                expected_xp += spec.xp_reward as u32;
                assert!(is_check_done(&runner.server, spec.slot), "{} bit not set", spec.id);
                assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.experience, expected_xp);
                if spec.sets_cycle_a_bit0 {
                    assert_ne!(
                        get_global(&runner.server, GLOBAL_CYCLE_MASK_A) & CYCLE_A_PERAGUS_WOUND,
                        0
                    );
                }
                assert_eq!(
                    run_custom_dialogue_script(&mut runner, spec.cond_script, npc_id),
                    Some(Some(0))
                );
                assert_eq!(
                    run_custom_dialogue_script(&mut runner, spec.act_script, npc_id),
                    Some(None)
                );
                assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.experience, expected_xp);
            }

            assert_eq!(completed_check_count(&runner.server), 8);
            assert_eq!(get_global(&runner.server, GLOBAL_EARLY_WI_M), 0xFF);
            assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.good_evil, start_align);
            assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 0);
            for fac in FactionId::ALL {
                assert_eq!(get_rep(&runner, fac), 0);
            }
        }
    }

    #[test]
    fn entry138_rule12_13_and_entry107_tier2_core_invariants() {
        // 1. Entry #107 / #181 Tier-2 pure core math works cleanly without engine state.
        assert!(core::stat_meets_threshold(CheckStat::Wisdom, 13, 8, 13));
        assert!(!core::stat_meets_threshold(CheckStat::Wisdom, 12, 18, 13));
        assert!(core::stat_meets_threshold(CheckStat::Intelligence, 8, 14, 14));
        assert!(core::stat_meets_threshold(CheckStat::WisdomOrIntelligence, 10, 12, 12));
        assert!(core::stat_meets_threshold(CheckStat::WisdomOrIntelligence, 12, 10, 12));
        assert!(!core::stat_meets_threshold(CheckStat::WisdomOrIntelligence, 11, 11, 12));
        assert!(core::bit_is_set(0b0000_0100, 2));
        assert!(!core::bit_is_set(0b0000_0100, 8));
        assert_eq!(core::completed_bit_count(0b1101_0010), 4);
        assert_eq!(core::ability_modifier(10), 0);
        assert_eq!(core::ability_modifier(14), 2);
        assert_eq!(core::ability_modifier(9), -1);
        assert_eq!(core::clamp_effective_ability(-5), 0);
        assert_eq!(core::clamp_effective_ability(14), 14);
        assert_eq!(core::clamp_effective_ability(150), 99);
        assert!(core::all_three_parts_collected(1, 1, 1));
        assert!(!core::all_three_parts_collected(0, 1, 1));
        assert!(core::sequence_action_pending(true, false, false, false, 0, 0b110));
        assert!(!core::sequence_action_pending(true, true, false, false, 0, 0b110));
        assert!(!core::sequence_action_pending(true, false, true, false, 0, 0b110));
        assert!(!core::sequence_action_pending(true, false, false, false, 0b010, 0b110));

        // 2. Entry #138 Rule 12 banned-slop & strict Rule 13 <= 190c cap across ALL non-frozen strings
        //    (preserving all 12 frozen Wave 5 canonical NPC entries byte-for-byte verbatim!).
        let banned = [
            "echo",
            "wound",
            "cold fracture",
            "cold shear",
            "hollow pull",
            "unbroken chain",
            "beyond the veil",
            "does not ask permission",
            "stillness",
            "resonance",
        ];
        for spec in EARLY_CHECKS {
            let mut non_frozen: Vec<(&str, &str)> = vec![
                ("exile_opening", spec.exile_opening),
                ("exile_press", spec.exile_press),
            ];
            if !spec.exile_mid.is_empty() {
                non_frozen.push(("exile_mid", spec.exile_mid));
            }
            if !spec.npc_mid.is_empty() {
                non_frozen.push(("npc_mid", spec.npc_mid));
            }
            if spec.is_terminal {
                non_frozen.push(("npc_counter_1", spec.npc_counter_1));
                non_frozen.push(("npc_concession_2", spec.npc_concession_2));
            }
            for (label, txt) in non_frozen {
                assert!(txt.is_ascii(), "{}.{label} non-ASCII", spec.id);
                assert!(
                    txt.len() <= 190,
                    "{}.{label} exceeds Rule 13 <=190c cap ({} chars): {txt}",
                    spec.id,
                    txt.len()
                );
                let low = txt.to_ascii_lowercase();
                for b in banned {
                    assert!(!low.contains(b), "{}.{label} contains banned `{b}`: {txt}", spec.id);
                }
            }
        }
        for (label, txt) in [
            ("HK50_PAYOFF_EXILE_1", HK50_PAYOFF_EXILE_1),
            ("HK50_PAYOFF_REPLY_1", HK50_PAYOFF_REPLY_1),
            ("HK50_PAYOFF_EXILE_2", HK50_PAYOFF_EXILE_2),
            ("HK50_PAYOFF_REPLY_2", HK50_PAYOFF_REPLY_2),
            ("VP_PC_OPEN", VP_PC_OPEN),
            ("VP_PC_STEP_1", VP_PC_STEP_1),
            ("VP_PC_CONT", VP_PC_CONT),
            ("VP_PC_STEP_2", VP_PC_STEP_2),
            ("VP_PC_PLAY", VP_PC_PLAY),
            ("VP_PC_FALLBACK_DONE", VP_PC_FALLBACK_DONE),
            ("VP_LO_OPEN", VP_LO_OPEN),
            ("VP_LO_FAIL", VP_LO_FAIL),
            ("VP_ATTON_OPEN", VP_ATTON_OPEN),
            ("VP_ATTON_REPLY_1", VP_ATTON_REPLY_1),
            ("VP_ATTON_EXILE_2", VP_ATTON_EXILE_2),
            ("VP_ATTON_REPLY_2", VP_ATTON_REPLY_2),
            ("VP_ATTON_PLAY_OPEN", VP_ATTON_PLAY_OPEN),
        ] {
            assert!(txt.is_ascii(), "{label} non-ASCII");
            assert!(
                txt.len() <= 190,
                "{label} exceeds Rule 13 <=190c cap ({} chars): {txt}",
                txt.len()
            );
            let low = txt.to_ascii_lowercase();
            for b in banned {
                assert!(!low.contains(b), "{label} contains banned `{b}`: {txt}");
            }
        }
    }
}
