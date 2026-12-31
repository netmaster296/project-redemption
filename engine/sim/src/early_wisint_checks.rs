//! Project Redemption -- Early-Game Paired WIS/INT Socratic Check Depth (`early_wisint_checks.rs`).
//!
//! Bridges the early campaign progression gap across Peragus (`101per`), the *Harbinger*
//! (`151har`, `152har`), and Citadel Station (`202tel`, `207tel`, `209tel`) with 8 paired
//! demanding **WIS 12..14** and **INT 12..14** cross-examinations (4 WIS + 4 INT) that lead
//! organically into midgame (`15..16`) and endgame (`17..18`) Cycles & Philosophy checks.
//!
//! ## Architecture & Engine Invariants
//! 1. **1 Dedicated Extended Global (`<= 21` ASCII bytes, `PR_*` -> `Image::extended`, `0` vanilla slots):**
//!    - `PR_EARLY_WI_M` (`13` B): `u8` bitmask of all 8 completed early WIS/INT checks (`bits 0..=7`).
//!    - `PR_CYCLE_MASK_A` (`15` B): sets bit 0 (`0x01`, `CYCLE_A_PERAGUS_WOUND`) ONLY on Peragus /
//!      *Harbinger* Wound Echo checks (`slots 0..=3`) per `docs/EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md` Section 5.2.
//! 2. **Strict Zero Reputation & Alignment Neutrality:**
//!    - Performs **ZERO** `faction_bridge` mutations (strictly zero Peragus, *Harbinger*, or Citadel
//!      reputation impact).
//!    - Performs **ZERO** Light/Dark or Undivided/Purple alignment shifts (factual perception/audit
//!      checks never trigger `99d7f5e`'s Purple center-pull on pure LS or DS builds).
//! 3. **Exile-Only Anti-Cheese & Exact Stat Mapping:**
//!    - Every conditional (`pr_ew_c0..7`) AND every Beat-2 commit action (`pr_ew_a0..7`) verifies
//!      `is_exile_controlled(runner)` (`controlled_creature() == exile`) and evaluates the Exile's
//!      own effective Wisdom (`GFF=3 / NW=4`) or Intelligence (`GFF=2 / NW=3`) across base score,
//!      active effects (`36/37`), equipped implants (`ITEM_PROP_ABILITY_BONUS`), and live
//!      `GetAbilityScore` -- zero companion leader cheese and zero INT/WIS crossover.
//! 4. **Escape-Safe, StrRef-First, Sibling-Bleed-Free In-Memory DLG Patching:**
//!    - Resolves target hubs by retail `dialog.tlk` StrRef first (working identically across both
//!      Vanilla `*_dlg.erf` and TSLRCM `*.mod`, and leaving `203tel/203lorso` untouched).
//!    - Snapshots each hub entry's `orig_entry_links` BEFORE appending replies so Beat 2 returns to
//!      the exact invoking hub menu with zero sibling link bleed.
//!    - Every injected entry has `script = [0; 16]`, `sound = [0; 16]`, `no_vo = 1`, `sound_exists = 0`,
//!      and `speaker = []` (Rule 10 VO compliance; Escape at Beat 1 commits nothing).

use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node, Res, res_from_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::exile_pc;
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

pub const ALL_EARLY_WI_GLOBALS: [&str; 2] = [GLOBAL_EARLY_WI_M, GLOBAL_CYCLE_MASK_A];

// Bit assignments inside `PR_EARLY_WI_M`.
pub const BIT_101KREIA_WIS12: u8 = 1 << 0;
pub const BIT_101ATTON_INT12: u8 = 1 << 1;
pub const BIT_151NAVCOM_INT13: u8 = 1 << 2;
pub const BIT_152MEDCON_WIS13: u8 = 1 << 3;
pub const BIT_202GRENN_WIS13: u8 = 1 << 4;
pub const BIT_202SAMHAN_INT13: u8 = 1 << 5;
pub const BIT_207LUXA_WIS14: u8 = 1 << 6;
pub const BIT_209LORSO_INT14: u8 = 1 << 7;

// KOTOR II GFF CreatureStats vs. NWScript/Effect/ItemProperty ability indices (zero crossover!).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
const NW_ABILITY_INT_SUBTYPE: u16 = 3;
const NW_ABILITY_WIS_SUBTYPE: u16 = 4;
const EFFECT_ABILITY_INCREASE: u16 = 36;
const EFFECT_ABILITY_DECREASE: u16 = 37;
const ITEM_PROP_ABILITY_BONUS: u16 = 0;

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
};

// =================================================================================================
// 2. Early-Game WIS / INT Check Specifications (Peragus -> Harbinger -> Citadel Station)
// =================================================================================================

/// Ability tested by an early-game Socratic check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStat {
    Wisdom,
    Intelligence,
}

/// One early-game paired WIS/INT Socratic check injected cleanly in-memory by `dialog.tlk` StrRef.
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
    /// `true` for Peragus / *Harbinger* Wound Echoes that also set `PR_CYCLE_MASK_A |= 0x01`.
    pub sets_cycle_a_bit0: bool,
    /// `true` for computer consoles (`conversation_type == 1`), excluded from spoken VO manifests.
    pub is_terminal: bool,
    /// Custom conditional script (`Active`, `<= 16` lowercase ASCII bytes).
    pub cond_script: &'static str,
    /// Custom Escape-safe Beat-2 commit script (`Script`, `<= 16` lowercase ASCII bytes).
    pub act_script: &'static str,
    /// Modest early-game XP awarded once upon Beat-2 commit.
    pub xp_reward: i32,
    /// Exile's opening `[Wisdom N]` / `[Intelligence N]` Socratic inquiry.
    pub exile_opening: &'static str,
    /// NPC / terminal Beat-1 response (`sound = [0; 16], no_vo = 1`).
    pub npc_counter_1: &'static str,
    /// Exile's Beat-2 press reply (carries `act_script` for strict Escape-safety).
    pub exile_press: &'static str,
    /// NPC / terminal Beat-2 concession / readout (`sound = [0; 16], no_vo = 1`).
    pub npc_concession_2: &'static str,
}

/// All 8 early-game WIS/INT Socratic checks across Peragus (`101per`), the *Harbinger*
/// (`151har`, `152har`), and Citadel Station (`202tel`, `207tel`, `209tel`).
pub const EARLY_CHECKS: &[EarlyCheckSpec] = &[
    // Slot 0 (0x01): 101per / 101kreia (Kreia, Morgue Hub E44 VAN / E43 RCM, sr=74067) -- WIS 12
    // Strictly morgue-safe: zero "Peragus"/"mining"/"miners" references before speaking to Atton.
    EarlyCheckSpec {
        slot: 0,
        id: "peragus_kreia_morgue_echo",
        module: "101per",
        dlg_resref: "101kreia",
        target_strrefs: &[74067],
        stat: CheckStat::Wisdom,
        min_score: 12,
        sets_cycle_a_bit0: true,
        is_terminal: false,
        cond_script: "pr_ew_c0",
        act_script: "pr_ew_a0",
        xp_reward: 125,
        exile_opening: "[Wisdom 12] The silence on this station is wrong. People died here, yet the air carries the same hollow pull I felt when the Force went silent in me. Your voice crossed the kolto tank along that fracture.",
        npc_counter_1: "Sharp perception, for one who just climbed out of a kolto tank. Yes -- this station is deafened by something older than the corpses in its halls, and it answered when I reached for you.",
        exile_press: "Then this slaughter was no ordinary accident. Someone drew me into an echo that was already waiting, and you felt it before I even woke.",
        npc_concession_2: "Perhaps. An echo does not ask permission before it calls back the stone that cast it. Remember how this stillness feels when we leave this place -- you will hear it again across the Outer Rim.",
    },
    // Slot 1 (0x02): 101per / 101atton (Atton Rand, Force Cage Hub E12 VAN/RCM, sr=73800) -- INT 12
    EarlyCheckSpec {
        slot: 1,
        id: "peragus_atton_funnel_audit",
        module: "101per",
        dlg_resref: "101atton",
        target_strrefs: &[73800],
        stat: CheckStat::Intelligence,
        min_score: 12,
        sets_cycle_a_bit0: true,
        is_terminal: false,
        cond_script: "pr_ew_c1",
        act_script: "pr_ew_a1",
        xp_reward: 125,
        exile_opening: "[Intelligence 12] Look at the sequence: dead miners in medbay, droids turned lethal, comms locked down, and one unharmed prisoner left watching the only corridor out. That is not an accident -- it is a funnel.",
        npc_counter_1: "Whoa, slow down. You think somebody staged an entire mining disaster just to herd one groggy Jedi down a hallway? That is a lot of dead miners for a welcome mat.",
        exile_press: "Not a disaster -- containment. Every locked bulkhead and hostile mining droid along this deck left only one path open, and you were sitting right across from it.",
        npc_concession_2: "Great. Just what I needed -- another war story where the civilians die first and the survivors get to figure out whose crosshairs they walked into. Watch your back out there, because whoever set this board did not leave me in that cage by accident either.",
    },
    // Slot 2 (0x04): 151har / navcom (Harbinger Navicomputer E10 & E2 VAN/RCM, sr=77780/77783) -- INT 13
    EarlyCheckSpec {
        slot: 2,
        id: "harbinger_navcom_drift_vector",
        module: "151har",
        dlg_resref: "navcom",
        target_strrefs: &[77780, 77783],
        stat: CheckStat::Intelligence,
        min_score: 13,
        sets_cycle_a_bit0: true,
        is_terminal: true,
        cond_script: "pr_ew_c2",
        act_script: "pr_ew_a2",
        xp_reward: 150,
        exile_opening: "[Intelligence 13] Cross-reference the Harbinger's drift vector, engine shutdown timestamps, and Sith intercept logs against Peragus docking telemetry.",
        npc_counter_1: "HARBINGER NAVICOMPUTER -- TELEMETRY CORRELATION: Course deviation began 14 hours before Peragus approach. Main thrusters were cut on a calculated ballistic arc matching the asteroid fuel drift, not random battle damage.",
        exile_press: "[Intelligence 13] Trace the command override signature behind that drift calculation.",
        npc_concession_2: "CORRELATION COMPLETE: No Republic bridge officer authorized the trajectory change. The vessel was piloted as a dead-drift carrier to deliver its remaining passengers directly into Peragus space -- a deliberate ambush vector mirroring Outer Rim ghost-ship tactics from the Mandalorian Wars.",
    },
    // Slot 3 (0x08): 152har / medcon (Harbinger Medical Computer E4/E9 VAN/RCM, sr=77930/77934) -- WIS 13
    EarlyCheckSpec {
        slot: 3,
        id: "harbinger_medcon_silent_flatline",
        module: "152har",
        dlg_resref: "medcon",
        target_strrefs: &[77930, 77934],
        stat: CheckStat::Wisdom,
        min_score: 13,
        sets_cycle_a_bit0: true,
        is_terminal: true,
        cond_script: "pr_ew_c3",
        act_script: "pr_ew_a3",
        xp_reward: 150,
        exile_opening: "[Wisdom 13] Compare the kolto stasis telemetry against the quiet emptiness clinging to this medbay.",
        npc_counter_1: "HARBINGER MEDICAL COMPUTER -- QUARANTINE AUDIT: Vital sign logs terminate sequentially across adjacent decks without weapons discharge or hull breach alerts. Stasis bay power remained nominal while crew telemetry dropped to zero.",
        exile_press: "[Wisdom 13] Focus on the gap between the Sith survivor's arrival and the final flatline.",
        npc_concession_2: "AUDIT COMPLETE: The gap spans nineteen minutes of total silence before the last medical officer logged off mid-sentence.\n\n[Even through cold durasteel, the stillness left in this bay carries the same hollow pull you felt on Peragus -- a wound echoing down an unbroken chain.]",
    },
    // Slot 4 (0x10): 202tel / 202grenn (Lt. Dol Grenn, TSF Hub E0 VAN/RCM, sr=115817) -- WIS 13
    EarlyCheckSpec {
        slot: 4,
        id: "citadel_grenn_cracked_hull",
        module: "202tel",
        dlg_resref: "202grenn",
        target_strrefs: &[115817],
        stat: CheckStat::Wisdom,
        min_score: 13,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c4",
        act_script: "pr_ew_a4",
        xp_reward: 175,
        exile_opening: "[Wisdom 13] You run this precinct like a bunker, Lieutenant, yet it is not street thugs wearing you down. Citadel was built to heal a burned world, and every faction upstairs is bleeding TSF dry over the ashes.",
        npc_counter_1: "Careful. That is a quick way to sound like one of the dockside agitators I spend half my shift clearing out of the cantina. TSF enforces Republic law here, short-handed or not.",
        exile_press: "Law requires backing, and your shift rosters are stretched across three modules with no reinforcements coming from the Core. You are not losing Telos to one smuggler -- you are holding a cracked hull together by sheer stubbornness.",
        npc_concession_2: "You see more than most travelers who step off a shuttle, I will give you that. The Senate wants Telos to look rebuilt on a holo-feed, Czerka wants the deeds, and the Exchange wants the docks. Somebody has to stand between them and the people actually living on these decks.",
    },
    // Slot 5 (0x20): 202tel / samhan (Samhan Dobo, Shop Hub E0 VAN/RCM, sr=79349) -- INT 13
    EarlyCheckSpec {
        slot: 5,
        id: "citadel_samhan_two_ledgers",
        module: "202tel",
        dlg_resref: "samhan",
        target_strrefs: &[79349],
        stat: CheckStat::Intelligence,
        min_score: 13,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c5",
        act_script: "pr_ew_a5",
        xp_reward: 175,
        exile_opening: "[Intelligence 13] Your turnover does not match Module 081 customs manifests, Samhan. Republic tariffs price half these parts out of honest retail -- someone on the docks is keeping two sets of ledgers.",
        npc_counter_1: "Now, now -- a shrewd customer appreciates competitive sourcing without poking a hydrospanner into a merchant's bookkeeping. Citadel Station runs on tight margins and faster favors.",
        exile_press: "It runs on Republic restoration credits leaking through every bulkhead before they ever reach the surface. You are not cheating a working economy; you are skimming the overflow from a broken subsidy pipeline.",
        npc_concession_2: "Hah! If the Senate auditors in the Core had half your head for numbers, half of Citadel Station would be out of business by morning. Just remember -- around here, the people who pretend there is only one ledger are the first ones to go broke.",
    },
    // Slot 6 (0x40): 207tel / 207luxa (Luxa, Post-Slusk Cantina Hubs E92/E54/E55/E87/E63/E64 VAN/RCM) -- WIS 14
    // Strictly skips pre-offer E0 (sr=81807) AND Czerka Test #1 E91 (sr=81805, 2 quests before Slusk pitch!).
    EarlyCheckSpec {
        slot: 6,
        id: "citadel_luxa_borrowed_smile",
        module: "207tel",
        dlg_resref: "207luxa",
        target_strrefs: &[81806, 81843, 81844, 107720, 81846, 81847],
        stat: CheckStat::Wisdom,
        min_score: 14,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c6",
        act_script: "pr_ew_a6",
        xp_reward: 200,
        exile_opening: "[Wisdom 14] You sell every threat like a parlor game, Luxa, yet your stance hardens whenever Citadel's Exchange ladder comes up. Someone truly in control would not need an outsider to bleed her own boss.",
        npc_counter_1: "My, what sharp eyes under that travel dust. Careful where you point them, darling -- on Citadel Station, people who read too much between the lines tend to misplace their breath.",
        exile_press: "That is the trap, isn't it? Inside the Exchange, you only climb by stepping over the corpse on the rung above you -- and the moment you take that seat, the rung below sharpens its knives for you.",
        npc_concession_2: "Spare me the sermon, stranger. Nobody climbs out of the lower rings by asking politely, and nobody stays alive here by pretending the Republic's rules reach past the cantina door. You either hold the blade or you learn what it tastes like.",
    },
    // Slot 7 (0x80): 209tel / 203lorso (Jana Lorso, Czerka Office Hub E7 VAN/RCM, sr=80057) -- INT 14
    // Note: 203tel/203lorso has NO entry with sr=80057, so StrRef resolution leaves 203tel untouched.
    EarlyCheckSpec {
        slot: 7,
        id: "citadel_lorso_charter_margin",
        module: "209tel",
        dlg_resref: "203lorso",
        target_strrefs: &[80057],
        stat: CheckStat::Intelligence,
        min_score: 14,
        sets_cycle_a_bit0: false,
        is_terminal: false,
        cond_script: "pr_ew_c7",
        act_script: "pr_ew_a7",
        xp_reward: 200,
        exile_opening: "[Intelligence 14] Look at Czerka's Telos charter, Lorso. Ecological recovery pays no quarterly dividend, while provisional salvage rights turn an unfinished wasteland into a perpetual profit center.",
        npc_counter_1: "How refreshing -- someone on this station who actually reads a balance sheet instead of reciting Ithorian poetry. Do you imagine the Republic funded Citadel Station out of pure charity?",
        exile_press: "The Republic cannot afford to rebuild Telos on its own, so it rented the surface to whoever promised speed. That gives Czerka every financial incentive to keep Telos permanently under construction.",
        npc_concession_2: "Call it pragmatism. The Core is bankrupt from back-to-back wars, and sentiment has never paid for an orbital shield or a freighter hull. If Czerka does not extract value from the rubble, nobody else will have the credits left to save Telos at all.",
    },
];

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
/// All 6 retail KOTOR II voiced NPCs (`Kreia`, `Atton Rand`, `Lieutenant Dol Grenn`, `Samhan Dobo`,
/// `Luxa`, `Jana Lorso`) carry `canonical_no_clone: true` (strictly forbidden from voice cloning --
/// kept `sound = [0; 16], no_vo = 1` as text-only or human-voiced replacements only). Computer
/// terminals (`151har/navcom`, `152har/medcon`) are strictly text-only and excluded here.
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
        acting_direction: "Low, dry, appraising approval in a hushed morgue; slow cadence savoring the Exile's sharp perception while withholding the deeper dread beneath Peragus.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101kreia",
        node_id: "E_KREIA_2",
        proposed_vo_resref: "pr_ew_k02",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Quiet, ominous gravitas; measured drop in pitch on the final warning so the echo across the Outer Rim lands like a cold portent rather than a lecture.",
    },
    // --- Atton Rand (`101per`, `101atton`) ---
    VoActingNote {
        module: "101per",
        dlg_resref: "101atton",
        node_id: "E_ATTON_1",
        proposed_vo_resref: "pr_ew_a01",
        speaker_name: "Atton Rand",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Quick, skeptical deflection masking genuine unease behind a crooked grin; brisk Outer Rim street cadence trying to laugh off a darker trap.",
    },
    VoActingNote {
        module: "101per",
        dlg_resref: "101atton",
        node_id: "E_ATTON_2",
        proposed_vo_resref: "pr_ew_a02",
        speaker_name: "Atton Rand",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Humor flattening into tight veteran wariness; clipped breath and grounded warning as old instincts recognize a staged kill-box around the cage.",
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
        acting_direction: "Stiff, by-the-book warning delivered through clenched exhaustion; clipped precinct authority pushing back before his guard slips.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "202grenn",
        node_id: "E_GRENN_2",
        proposed_vo_resref: "pr_ew_g02",
        speaker_name: "Lieutenant Dol Grenn",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Guarded respect softening into weathered candor; steady exhale as a tired beat officer admits the impossible political vise crushing Citadel Station.",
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
        acting_direction: "Silky, disarming shopkeeper banter with a sly sideways glance; smooth diplomatic dodge meant to keep a sharp-eyed buyer smiling.",
    },
    VoActingNote {
        module: "202tel",
        dlg_resref: "samhan",
        node_id: "E_SAMHAN_2",
        proposed_vo_resref: "pr_ew_s02",
        speaker_name: "Samhan Dobo",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Short, amused bark of genuine respect dropping into conspiratorial pragmatism; brisk trader wisdom underscored by quiet street cynicism.",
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
        acting_direction: "Velvet cantina purr threaded with sudden razor frost; languid amusement snapping into a low warning that the Exile stepped too close.",
    },
    VoActingNote {
        module: "207tel",
        dlg_resref: "207luxa",
        node_id: "E_LUXA_2",
        proposed_vo_resref: "pr_ew_x02",
        speaker_name: "Luxa",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Playful mask dropped completely into cold underworld steel; hard, unsentimental cadence laying bare the knife-edge rules of Citadel's Exchange.",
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
        acting_direction: "Crisp, manicured corporate hauteur tinged with cool amusement; sharp executive poise pleased to debate someone who speaks in credits instead of platitudes.",
    },
    VoActingNote {
        module: "209tel",
        dlg_resref: "203lorso",
        node_id: "E_LORSO_2",
        proposed_vo_resref: "pr_ew_l02",
        speaker_name: "Jana Lorso",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Unsentimental, granite-cold corporate realism; clipped, clinical certainty defending Czerka's extraction ledger against a bankrupt Republic.",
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
    slot < 8 && (get_global(server, GLOBAL_EARLY_WI_M) & (1u8 << slot)) != 0
}

/// Count of completed early-game WIS/INT checks (`0..=8`).
pub fn completed_check_count(server: &Server) -> u8 {
    get_global(server, GLOBAL_EARLY_WI_M).count_ones() as u8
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

// =================================================================================================
// 5. Exile-Only Effective WIS / INT Evaluation (Zero Companion Cheese, Zero INT/WIS Crossover)
// =================================================================================================

/// Returns `true` strictly when the Exile PC is the active controlled party leader.
/// Prevents companion party leaders (Kreia, Atton, T3-M4, Bao-Dur) from passing the Exile's
/// personal WIS/INT Socratic checks.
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
    total.clamp(0, 99) as u8
}

/// Exile's live effective Intelligence (`GFF=2 / NW=3`: base + active effects + implants + `GetAbilityScore`).
pub fn exile_effective_intelligence(runner: &Runner) -> u8 {
    exile_effective_ability(runner, GFF_ABILITY_INT, NW_ABILITY_INT_SUBTYPE)
}

/// Exile's live effective Wisdom (`GFF=3 / NW=4`: base + active effects + implants + `GetAbilityScore`).
pub fn exile_effective_wisdom(runner: &Runner) -> u8 {
    exile_effective_ability(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS_SUBTYPE)
}

fn meets_stat_dc(runner: &Runner, spec: &EarlyCheckSpec) -> bool {
    match spec.stat {
        CheckStat::Wisdom => exile_effective_wisdom(runner) >= spec.min_score,
        CheckStat::Intelligence => exile_effective_intelligence(runner) >= spec.min_score,
    }
}

fn module_matches(runner: &Runner, expected_mod: &str) -> bool {
    let active = active_module_lower(runner);
    !active.is_empty() && active == expected_mod
}

fn can_trigger_spec(runner: &Runner, spec: &EarlyCheckSpec) -> bool {
    is_exile_controlled(runner)
        && module_matches(runner, spec.module)
        && !is_check_done(&runner.server, spec.slot)
        && meets_stat_dc(runner, spec)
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

/// Dispatches early WIS/INT conditional scripts (`pr_ew_c0..7`) and Escape-safe Beat-2 commit
/// action scripts (`pr_ew_a0..7`).
///
/// Strictly zero faction reputation changes and zero alignment/Undivided shifts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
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

/// Patches the 8 early-game target `.dlg` files in-memory by retail `dialog.tlk` StrRef without
/// touching any retail disk file.
///
/// - Snapshots every matched hub's original reply links BEFORE appending any injected reply so
///   Beat 2 returns to the exact invoking hub menu with zero sibling link bleed.
/// - Strictly idempotent: calling twice yields identical entry/reply counts and links.
/// - Leaves `203tel/203lorso` and all non-target dialogues completely untouched (`None`).
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    let key = resref.to_ascii_lowercase();
    let matching_specs: Vec<&EarlyCheckSpec> = EARLY_CHECKS
        .iter()
        .filter(|s| s.dlg_resref == key)
        .collect();
    if matching_specs.is_empty() {
        return None;
    }

    let mut patched = vanilla.clone();
    let mut modified = false;

    for spec in matching_specs {
        // Idempotent guard: never inject twice.
        if dlg_has_reply_text(&patched, spec.exile_opening) {
            continue;
        }

        // Resolve hub entries strictly by retail StrRef (works identically across Vanilla & TSLRCM,
        // and naturally skips 203tel/203lorso which lacks sr=80057).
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

        // Group hubs that share identical original reply links (e.g., 152har/medcon E4 & E9) so
        // they share one injected chain, while hubs with distinct menus (e.g., 151har/navcom E10 & E2
        // or 207luxa post-Slusk E92/E54/E55/E87/E63/E64) each get their own Beat-2 continuation back
        // to that hub's exact original links!
        let mut groups: Vec<(Vec<usize>, Vec<Link>)> = Vec::new();
        for (hub_idx, orig_links) in matched_hubs {
            let sig = link_signature(&orig_links);
            if let Some(group) = groups.iter_mut().find(|(_, g_links)| link_signature(g_links) == sig) {
                group.0.push(hub_idx);
            } else {
                groups.push((vec![hub_idx], orig_links));
            }
        }

        for (hub_indices, orig_links) in groups {
            // Escape-safe 2-beat chain:
            //   R_OPEN [Active=cond_script, Script=""]
            //     -> E_COUNTER [Script="", sound="", no_vo=1]
            //       -> R_PRESS [Script=act_script]
            //         -> E_CONCESSION [Script="", sound="", no_vo=1]
            //           -> orig_links (snapshot of invoking hub's vanilla/TSLRCM replies!)
            let e_concession_idx = push_entry(
                &mut patched,
                entry_node(spec.npc_concession_2, orig_links),
            );
            let r_press_idx = push_reply(
                &mut patched,
                reply_node(spec.exile_press, spec.act_script, vec![rlink(e_concession_idx)]),
            );
            let e_counter_idx = push_entry(
                &mut patched,
                entry_node(spec.npc_counter_1, vec![rlink(r_press_idx)]),
            );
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

        // Separate NPC speaker owner for live E2E dialogue tests.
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
    fn specs_ascii_rule10_vo_notes_and_override_namespace_clean() {
        assert_eq!(EARLY_CHECKS.len(), 8);
        let wis_cnt = EARLY_CHECKS
            .iter()
            .filter(|s| s.stat == CheckStat::Wisdom)
            .count();
        let int_cnt = EARLY_CHECKS
            .iter()
            .filter(|s| s.stat == CheckStat::Intelligence)
            .count();
        assert_eq!(wis_cnt, 4, "must have 4 WIS checks");
        assert_eq!(int_cnt, 4, "must have 4 INT checks");

        let mut seen_scripts = HashSet::new();
        for spec in EARLY_CHECKS {
            assert!(seen_scripts.insert(spec.cond_script));
            assert!(seen_scripts.insert(spec.act_script));
            let expected_prefix = match spec.stat {
                CheckStat::Wisdom => format!("[Wisdom {}]", spec.min_score),
                CheckStat::Intelligence => format!("[Intelligence {}]", spec.min_score),
            };
            assert!(
                spec.exile_opening.starts_with(&expected_prefix),
                "{} opening must start with {}",
                spec.id,
                expected_prefix
            );
            assert!(
                spec.exile_opening.len() <= 220,
                "{} opening exceeds 220-char Rule 9 cap ({} chars)",
                spec.id,
                spec.exile_opening.len()
            );

            // Entry #57 Major #1: 101kreia E43/E44 must stay morgue-safe (no "Peragus"/"mining"/"miners").
            if spec.dlg_resref == "101kreia" {
                for line in [
                    spec.exile_opening,
                    spec.npc_counter_1,
                    spec.exile_press,
                    spec.npc_concession_2,
                ] {
                    let low = line.to_ascii_lowercase();
                    assert!(
                        !low.contains("peragus") && !low.contains("miner") && !low.contains("mining"),
                        "101kreia morgue check must not mention Peragus/miners before Atton: {line}"
                    );
                }
            }

            // Entry #57 Major #2: 152har/medcon must isolate Force perception in \n\n[...].
            if spec.dlg_resref == "medcon" {
                assert!(
                    spec.npc_concession_2.contains("\n\n[") && spec.npc_concession_2.ends_with(']'),
                    "152har/medcon must isolate inner Force sensation in \\n\\n[...]"
                );
            }

            for (label, text) in [
                ("opening", spec.exile_opening),
                ("counter1", spec.npc_counter_1),
                ("press", spec.exile_press),
                ("concession2", spec.npc_concession_2),
            ] {
                assert!(text.is_ascii(), "{}.{label} must be pure 7-bit ASCII", spec.id);
                assert!(!text.trim().is_empty(), "{}.{label} empty", spec.id);
                assert!(!text.contains('*'), "{}.{label} contains Markdown '*'", spec.id);
                assert!(
                    !text.contains('{') && !text.contains('}'),
                    "{}.{label} contains raw stage braces",
                    spec.id
                );
                let lower = text.to_ascii_lowercase();
                assert!(!lower.contains("g0-t0") && !lower.contains("goto"), "no G0-T0 spoilers");
                assert!(!lower.contains("severed myself"), "no Act III Dantooine self-severing spoiler on Peragus");
                assert!(!lower.contains("stripped of logs"), "no unvisited freighter log claim on 101per");
                assert!(!lower.contains("sedative"), "no ungated medbay sedative claim on 101atton E12");
                assert!(!lower.contains("pr_"), "no raw PR_* identifiers in prose");
                for mod_id in ["101per", "151har", "152har", "202tel", "207tel", "209tel"] {
                    assert!(!lower.contains(mod_id), "no raw module id {mod_id} in prose");
                }
            }
        }

        // Verify VO_ACTING_NOTES: 2 notes per non-terminal spoken NPC = 12 total, all canonical_no_clone=true,
        // unique pr_ew_* resrefs <= 16 lowercase ASCII, >= 40 char stakes-matched directions,
        // zero terminals included, and zero collisions with pack/override/*.wav.
        let spoken_dlgs: HashSet<&str> = EARLY_CHECKS
            .iter()
            .filter(|s| !s.is_terminal)
            .map(|s| s.dlg_resref)
            .collect();
        assert_eq!(spoken_dlgs.len(), 6);
        assert_eq!(VO_ACTING_NOTES.len(), 12);

        let mut seen_vo = HashSet::new();
        for note in VO_ACTING_NOTES {
            assert!(spoken_dlgs.contains(note.dlg_resref), "terminal or unknown dlg in VO notes");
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

        let override_dir = Path::new(r"C:\Users\Jack\project-redemption\pack\override");
        if override_dir.exists() {
            for entry in std::fs::read_dir(override_dir).unwrap() {
                let path = entry.unwrap().path();
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let lower = stem.to_ascii_lowercase();
                    assert!(
                        !seen_vo.contains(lower.as_str()),
                        "VO resref collision with pack/override/{stem}"
                    );
                }
            }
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
            "PR_EARLY_WI_M & PR_CYCLE_MASK_A MUST consume ZERO vanilla GLOBALVARS slots"
        );
        let wi_slot = globals::find(&r.server.globals, GLOBAL_EARLY_WI_M.as_bytes()).unwrap();
        let cyc_slot = globals::find(&r.server.globals, GLOBAL_CYCLE_MASK_A.as_bytes()).unwrap();
        assert!(wi_slot >= EXTENDED_SLOT_BASE);
        assert!(cyc_slot >= EXTENDED_SLOT_BASE);

        set_global(&mut r, GLOBAL_EARLY_WI_M, 0b1010_0101);
        set_global(&mut r, GLOBAL_CYCLE_MASK_A, CYCLE_A_PERAGUS_WOUND);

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
        assert_eq!(reloaded.counts(), [0, 1000, 0, 0]);
        assert_eq!(
            globals::get_value_number(&reloaded, GLOBAL_EARLY_WI_M.as_bytes()).1,
            0b1010_0101
        );
        assert_eq!(
            globals::get_value_number(&reloaded, GLOBAL_CYCLE_MASK_A.as_bytes()).1,
            CYCLE_A_PERAGUS_WOUND
        );
    }

    #[test]
    fn live_vanilla_and_tslrcm_dlgs_patch_idempotently_with_zero_sibling_bleed() {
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
                let base_replies = base.replies.len();

                let patched = patch_dialogue_if_needed(spec.dlg_resref, &base).unwrap_or_else(|| {
                    panic!("[{label}] failed to patch {}/{}", spec.module, spec.dlg_resref)
                });
                // Idempotent re-patch must return None (no duplicate nodes or links).
                assert!(
                    patch_dialogue_if_needed(spec.dlg_resref, &patched).is_none(),
                    "[{label}] {}/{} re-patch must be a clean no-op",
                    spec.module,
                    spec.dlg_resref
                );

                // Every injected entry MUST obey Rule 10 (empty sound, no_vo=1, sound_exists=0,
                // empty script, empty speaker).
                for e in &patched.entries[base_entries..] {
                    assert_eq!(e.sound, [0; 16], "[{label}] {} injected entry non-empty sound", spec.id);
                    assert_eq!(e.no_vo, 1, "[{label}] {} injected entry no_vo != 1", spec.id);
                    assert_eq!(e.sound_exists, 0, "[{label}] {} injected entry sound_exists != 0", spec.id);
                    assert_eq!(e.script, [0; 16], "[{label}] {} injected entry must have empty script", spec.id);
                    assert!(e.speaker.is_empty(), "[{label}] {} injected entry speaker must be empty", spec.id);
                }

                // Every matched hub entry must have exactly one new conditional link pointing to
                // R_OPEN -> E_COUNTER -> R_PRESS (with act_script) -> E_CONCESSION -> exact snapshot
                // of that hub's original links (zero sibling bleed!).
                let mut matched_count = 0usize;
                for (hub_idx, orig_entry) in base.entries.iter().enumerate() {
                    let sr = orig_entry.text.as_ref().map(|lt| lt.strref).unwrap_or(u32::MAX);
                    if !spec.target_strrefs.contains(&sr) {
                        continue;
                    }
                    matched_count += 1;
                    let new_entry = &patched.entries[hub_idx];
                    assert_eq!(
                        new_entry.links.len(),
                        orig_entry.links.len() + 1,
                        "[{label}] {} hub E{hub_idx} link count",
                        spec.id
                    );
                    let injected_link = new_entry
                        .links
                        .iter()
                        .find(|l| l.active == res(spec.cond_script))
                        .unwrap_or_else(|| {
                            panic!("[{label}] {} missing cond link on E{hub_idx}", spec.id)
                        });
                    let r_open = &patched.replies[injected_link.index as usize];
                    assert!(injected_link.index as usize >= base_replies);
                    assert_eq!(r_open.script, [0; 16], "R_OPEN must be Escape-safe (empty script)");
                    assert!(node_text_contains(r_open, spec.exile_opening));

                    let e_counter = &patched.entries[r_open.links[0].index as usize];
                    assert!(node_text_contains(e_counter, spec.npc_counter_1));

                    let r_press = &patched.replies[e_counter.links[0].index as usize];
                    assert_eq!(r_press.script, res(spec.act_script));
                    assert!(node_text_contains(r_press, spec.exile_press));

                    let e_concession = &patched.entries[r_press.links[0].index as usize];
                    assert!(node_text_contains(e_concession, spec.npc_concession_2));
                    assert_eq!(
                        link_signature(&e_concession.links),
                        link_signature(&orig_entry.links),
                        "[{label}] {} Beat 2 must return to exact original hub links (zero sibling bleed)",
                        spec.id
                    );
                }
                assert_eq!(
                    matched_count,
                    spec.target_strrefs.len(),
                    "[{label}] {} must match every target StrRef (incl. navcom E10+E2 and 207luxa post-Slusk E92/E54/E55/E87/E63/E64)",
                    spec.id
                );

                // Entry #57 Blocker: verify BOTH pre-offer 207luxa E0 (sr=81807) AND pre-Slusk
                // Czerka Test #1 E91 (sr=81805) stay 100% untouched in Vanilla + TSLRCM!
                if spec.dlg_resref == "207luxa" {
                    for forbidden_sr in [81807u32, 81805u32] {
                        let e_idx = base
                            .entries
                            .iter()
                            .position(|e| e.text.as_ref().is_some_and(|lt| lt.strref == forbidden_sr))
                            .unwrap_or_else(|| {
                                panic!("207luxa forbidden pre-Slusk sr={forbidden_sr} exists")
                            });
                        assert_eq!(
                            patched.entries[e_idx].links.len(),
                            base.entries[e_idx].links.len(),
                            "[{label}] 207luxa pre-Slusk E{e_idx} (sr={forbidden_sr}) must stay untouched"
                        );
                    }
                }
            }
        }

        // Verify 203tel/203lorso (comm call, no sr=80057) is NEVER patched on Vanilla or TSLRCM!
        for path in [
            modules_dir.join("203tel_dlg.erf"),
            modules_dir.join("203tel.mod"),
        ] {
            let comm_dlg = load_dlg_from_erf(&path, "203lorso");
            assert!(
                patch_dialogue_if_needed("203lorso", &comm_dlg).is_none(),
                "203tel/203lorso must remain completely untouched ({})",
                path.display()
            );
        }
    }

    #[test]
    fn exile_only_anti_cheese_stat_sources_and_zero_int_wis_crossover() {
        // Low-stat Exile (INT 11, WIS 11) + High-stat companion (INT 18, WIS 18).
        let (mut runner, pc_id, comp_id, _) = build_test_runner("101per", 11, 11, 50);
        assert!(is_exile_controlled(&runner));
        assert_eq!(exile_effective_wisdom(&runner), 11);
        assert_eq!(exile_effective_intelligence(&runner), 11);

        // Both Peragus checks (WIS 12 Kreia, INT 12 Atton) fail at 11.
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c0", pc_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c1", pc_id), Some(Some(0)));

        // Switching controlled leader to INT 18 / WIS 18 companion MUST still fail BOTH cond & commit!
        runner.server.party.controlled = Some(comp_id);
        assert!(!is_exile_controlled(&runner));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c0", comp_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c1", comp_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_a0", comp_id), Some(None));
        assert_eq!(get_global(&runner.server, GLOBAL_EARLY_WI_M), 0);

        // Switch back to Exile and equip an unhydrated +2 WIS implant -> WIS=13, INT stays 11 (zero crossover!).
        runner.server.party.controlled = Some(pc_id);
        let item_id = runner.server.ids.allocate(false);
        let mut implant = tsl_world::Item::new(item_id);
        implant.properties[0].push(tsl_world::properties::ItemProperty {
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
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.equipment.push((0x0200, implant));
        }
        assert_eq!(exile_effective_wisdom(&runner), 13);
        assert_eq!(exile_effective_intelligence(&runner), 11, "WIS implant must NEVER boost INT");
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c0", pc_id), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c1", pc_id), Some(Some(0)));

        // Add active +2 INT Force/stim effect -> INT=13, WIS stays 13 (zero crossover!).
        let mut ge = tsl_rules::game_effect::GameEffect::new(1, 1);
        ge.kind = EFFECT_ABILITY_INCREASE;
        ge.count = 2;
        ge.ints = Some(vec![i32::from(NW_ABILITY_INT_SUBTYPE), 2]);
        let ef = tsl_world::effects::Effect {
            key: tsl_world::effects::new_key(),
            data: ge,
        };
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.effects.push(ef);
        }
        assert_eq!(exile_effective_intelligence(&runner), 13);
        assert_eq!(exile_effective_wisdom(&runner), 13, "INT buff must NEVER boost WIS");
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c1", pc_id), Some(Some(1)));

        // Even with Exile INT/WIS 13, if companion is swapped in at Beat 2 commit, commit MUST refuse!
        runner.server.party.controlled = Some(comp_id);
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_a0", comp_id), Some(None));
        assert_eq!(get_global(&runner.server, GLOBAL_EARLY_WI_M), 0);

        // Wrong module gate (101per checks refuse on 202tel!).
        runner.server.party.controlled = Some(pc_id);
        runner.server.module.name = "202tel".to_string();
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_c0", pc_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ew_a0", pc_id), Some(None));
        assert_eq!(get_global(&runner.server, GLOBAL_EARLY_WI_M), 0);

        // Live retail rule_tables GetAbilityScore check (101per): INT 14, WIS 12 -> zero crossover!
        let game = Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
        );
        if game.join("chitin.key").exists() {
            let defs = crate::script::definitions(game).expect("nwscript defs");
            let server = Server::load_module(game, "101per").expect("101per");
            let mut r_live = Runner::new(server, defs);
            let live_pc = r_live.server.ids.allocate(false);
            let mut pc = tsl_world::Creature::new(live_pc);
            pc.stats.is_pc = 1;
            pc.player_created = 1;
            pc.party_member = 1;
            pc.stats.race = 6;
            pc.stats.abilities = [10, 10, 14, 12, 10, 10];
            r_live.server.register_creature(pc, None);
            r_live.server.party.creatures.push(live_pc.0);
            r_live.server.party.controlled = Some(live_pc.0);
            assert_eq!(exile_effective_intelligence(&r_live), 14);
            assert_eq!(exile_effective_wisdom(&r_live), 12);
        }
    }

    #[test]
    fn live_escape_safety_zero_rep_and_zero_alignment_center_pull_across_all_8_checks() {
        // Test pure Light Side (good_evil=95) AND pure Dark Side (good_evil=5) builds to guarantee
        // ZERO reputation impact across all 12 factions AND ZERO alignment/Undivided drift!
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

                // 1. Escape-abort at Beat 1 (after opening R_OPEN -> E_COUNTER) commits NOTHING!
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

                // Now at E_COUNTER (Beat 1): simulate Escape abort (`reply = -1, end = 0`).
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
                assert_eq!(crate::dialogue::running(&runner), None, "Escape must close cleanly");
                assert!(!is_check_done(&runner.server, spec.slot), "{} committed on Escape!", spec.id);
                assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.experience, expected_xp);

                // 2. Complete Beat 2 (R_OPEN -> E_COUNTER -> R_PRESS -> E_CONCESSION): commits cleanly!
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

                let beat1_2 = crate::dialogue::view(&mut runner).expect("Beat 1 view 2");
                let r_press_link = beat1_2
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

                // Verify Beat-2 concession is shown and close cleanly.
                let beat2 = crate::dialogue::view(&mut runner).expect("Beat 2 view");
                let (e2_idx, _, _, _, e2_txt) = beat2.entry.expect("E_CONCESSION entry shown");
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
                        0,
                        "{} must set PR_CYCLE_MASK_A bit 0",
                        spec.id
                    );
                }

                // Conditional is now 0 and re-running commit script is strictly idempotent.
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
            assert_eq!(
                runner.creature_of(pc_id).unwrap().data.stats.good_evil,
                start_align,
                "early factual WIS/INT checks must NEVER shift LS/DS alignment"
            );
            assert_eq!(
                get_global(&runner.server, GLOBAL_UNDIVIDED_PTS),
                0,
                "early factual WIS/INT checks must NEVER add Purple Undivided points"
            );
            for fac in FactionId::ALL {
                assert_eq!(
                    get_rep(&runner, fac),
                    0,
                    "early WIS/INT checks must have ZERO reputation impact on {fac:?}"
                );
            }
        }

        // Verify Citadel Station checks alone do NOT set PR_CYCLE_MASK_A bit 0!
        let (mut cit_runner, pc_id, _, npc_id) = build_test_runner("202tel", 14, 14, 50);
        for spec in EARLY_CHECKS.iter().filter(|s| !s.sets_cycle_a_bit0) {
            cit_runner.server.module.name = spec.module.to_string();
            run_custom_dialogue_script(&mut cit_runner, spec.act_script, npc_id);
        }
        assert_eq!(get_global(&cit_runner.server, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(get_global(&cit_runner.server, GLOBAL_EARLY_WI_M), 0xF0);
        assert_eq!(cit_runner.creature_of(pc_id).unwrap().data.stats.good_evil, 50);
    }
}
