//! Project Redemption -- Phase 6: The Telos Palindrome Climax (`telos_palindrome.rs`).
//!
//! Completes the structural palindrome of Knights of the Old Republic II:
//! `Peragus -> Telos` mirrored by `Telos (Atris Return + Ravager Siege) -> Malachor V`.
//!
//! ## Three-Act Architecture (Zero Overlap with `7b4daae5`, `60e76963`, or Sibling Wave 2 Modules)
//! 1. **Act I -- `262tel` Atris Return (`atrend2.dlg`, `atrend3.dlg`):**
//!    Torment-grade High-INT (`INT >= 16..17`) surgical dismantling of Atris's self-deception,
//!    dynamically reacting to Early Force Sight (`PR_TEL_GOLEM_FSIGHT`), the Polar Plateau's
//!    White Silence (`PR_DISTURB_261TEL == 3`), and offering authentic Light Side Mercy,
//!    Brutal Judgmental Dark Side, and Sovereign Purple (`Undivided`) verdicts.
//! 2. **Act II -- Citadel Station Ravager Siege Convergence (`220tel`/`221tel`/`222tel` + `201tel`/`202tel`):**
//!    Live evaluator, tactical briefing console (`pr_pal_brief`), and reinforcement/sabotage
//!    spawner synthesizing ALL 12 signed-`i8` factions (`faction_bridge`), Telos Land Court
//!    Mediation (`PR_TEL_COURT_RULING`), Vogga fuel (`200TEL_Fuel`), Citadel Orbital Grid
//!    (`PR_CIT_TSF_OPEN`, `PR_CIT_PROSP`, `PR_CIT_VEH`), G0-T0 Shadow Directives (`PR_G0T0_DIR_MASK`),
//!    and Force Sight Resonance Cascades (`PR_RESONANCE_A/B`, `PR_RES_EXEC_A/B`).
//!    Patches `221tel/grenn.dlg`, `221tel/habat.dlg`, `221tel/221mand.dlg`, and `222tel/222mand.dlg`
//!    in-memory by verified `dialog.tlk` `strref` (100% compatible with both Vanilla and TSLRCM).
//! 3. **Act III -- `851nih`/`852nih` *Ravager* -> `904mal` Malachor V Mirror:**
//!    - Expanded Clan Ordo Mandalorian Boarding Wing (`PR_REP_MAND >= +30`) spawning breaching
//!      veterans on `851nih` with `pr_pal_mand.dlg`.
//!    - Visas Marr Early-Force-Sight (`PR_TEL_GOLEM_FSIGHT`) and Sovereign Purple (`PR_UNDIVIDED_PTS >= 2`)
//!      cross-acknowledgment in `852nih/852visas.dlg` (strictly leaving `851medit` untouched for `undivided.rs`).
//!    - G0-T0 Strategic Reckoning (`pr_pal_goto.dlg`) when G0-T0 is unlocked.
//!    - Trayus Core Final Palindrome Mirror in `904mal/904kreia.dlg` (matched by exact `strref`
//!      across both Vanilla and TSLRCM) confronting Darth Traya with the living symmetry of
//!      Peragus, Telos, Atris, and Malachor V.
//!
//! All `GLOBALVARS.res` identifiers are compile-time asserted `<= 21` ASCII bytes, all ResRefs,
//! tags, and scripts are `<= 16` lowercase ASCII bytes, all prose is pure 7-bit ASCII diegetic
//! 3951 BBY Star Wars writing, and zero retail game files on disk are modified.

use std::f32::consts::FRAC_PI_2;

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::citadel_orbital::{
    GLOBAL_CIT_PROSP, GLOBAL_CIT_TSF_OPEN, GLOBAL_CIT_V_SHD, GLOBAL_CIT_V_WPN, GLOBAL_CIT_VEH,
};
use crate::disturbances::{
    ALIGN_DARK, ALIGN_LIGHT, award_undivided_alignment, exile_pc, has_force_sight,
};
use crate::faction_bridge::{
    COURT_RULING_CZERKA, COURT_RULING_ITHORIANS, COURT_RULING_THIRD_WAY_COMPROMISE, FactionId,
    GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, GLOBAL_TEL_COURT_RULING, GOTO_ASCENDANT_MIN,
    TIER_HOSTILE_MAX, TIER_TRUSTED_MIN, UNLOCK_TIER_FAVORED_CONTENT, UNLOCK_TIER_TRUSTED_CONTENT,
    get_rep, is_goto_unlocked,
};
use crate::phase_a::{GLOBAL_UNDIVIDED_PTS, active_module_lower};
use crate::polar_vision::{GLOBAL_DISTURB_261TEL, STATE_RESOLVED as POLAR_SILENCE_RESOLVED};
use crate::script::Runner;
use crate::server::Server;
use crate::torment_philosophy::{
    BeliefCreed, CYCLE_A_BIT_POLAR_CRUSADES, ChiasmicVoNote, ForgedBeliefProfile,
    GLOBAL_ALIGN_CHOICE_M, GLOBAL_CYCLE_MASK_A, GLOBAL_CYCLE_MASK_B, GLOBAL_PHIL_TIER,
    evaluate_forged_belief, exile_effective_intelligence, exile_effective_wisdom, is_opposing_force,
    record_cycle_mask_a_bit, record_cycle_mask_b_bit,
};

// =================================================================================================
// 1. Persistent Globals (all <= 21 ASCII bytes for GLOBALVARS.res)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Master Phase 6 Telos Palindrome milestone & outcome bitmask (`KIND_NUMBER`, `u8`):
/// - `bit 0 (0x01)`: Act I Atris High-INT self-deception dismantling completed (`262tel`)
/// - `bit 1 (0x02)`: Act I Atris verdict -- Light Side Mercy (`Redeemed`)
/// - `bit 2 (0x04)`: Act I Atris verdict -- Brutal Judgmental Dark Side (`Slain`)
/// - `bit 3 (0x08)`: Act I Atris verdict -- Sovereign Purple (`UndividedJudgment`)
/// - `bit 4 (0x10)`: Act II Citadel Ravager Siege Convergence marshaled
/// - `bit 5 (0x20)`: Act III Ravager Visas Early-Force-Sight / Purple acknowledgment completed
/// - `bit 6 (0x40)`: Act III Ravager Clan Ordo Wing / G0-T0 Strategic Reckoning recorded
/// - `bit 7 (0x80)`: Act III Malachor V Trayus Core Palindrome Final Mirror delivered to Traya
pub const GLOBAL_TEL_PALINDROME: &str = "PR_TEL_PALINDROME";

/// Act II Allied Siege Reinforcement Deployment bitmask (`KIND_NUMBER`, `u8`):
/// - `bit 0 (0x01)`: TSF Precinct & Patrol Defense
/// - `bit 1 (0x02)`: Ithorian Overcharged Restoration Shields
/// - `bit 2 (0x04)`: Czerka Automated Defense Batteries & Contractors
/// - `bit 3 (0x08)`: Hutt Fuel Lifeline & Blockade-Breakers
/// - `bit 4 (0x10)`: Exchange Privateers / Black-Market Ordnance
/// - `bit 5 (0x20)`: Republic Hammerhead Vanguard & Onderon Cruiser Wing
/// - `bit 6 (0x40)`: Clan Ordo Expanded Ravager Boarding Wing (`PR_REP_MAND >= +30`)
/// - `bit 7 (0x80)`: Relocated Nar Shaddaa Refugee & Serroco Veteran Militia
pub const GLOBAL_PAL_SIEGE_A: &str = "PR_PAL_SIEGE_A";

/// Act II Orbital Grid, G0-T0 Sabotage & Hostile Nemesis Complications bitmask (`KIND_NUMBER`, `u8`):
/// - `bit 0 (0x01)`: TSF Entertainment 081 Shuttle Hangar Scramble (`PR_CIT_TSF_OPEN >= 1`)
/// - `bit 1 (0x02)`: Citadel Trade Hub Auxiliary Freighter Screen (`PR_CIT_PROSP >= 55`)
/// - `bit 2 (0x04)`: Exile Personal Orbital Craft Escort Wing (`PR_CIT_VEH >= 1`)
/// - `bit 3 (0x08)`: G0-T0 Dorsal Battery Spoof & Shadow Hand Sabotage
/// - `bit 4 (0x10)`: Complication -- Czerka Salvage Blackout (`PR_REP_CZERKA <= -25`)
/// - `bit 5 (0x20)`: Complication -- Exchange Retaliation Ambush Cell (`PR_REP_EXCH <= -25`)
/// - `bit 6 (0x40)`: Complication -- Fractured TSF / Hutt Fuel Embargo
/// - `bit 7 (0x80)`: Complication -- Collapsed Restoration Shields / Onderon Secession Drain
pub const GLOBAL_PAL_SIEGE_B: &str = "PR_PAL_SIEGE_B";

// Read-only cross-swarm globals (owned by `7b4daae5` & Wave 2 `@citadel-grid`; never clobbered here).
pub const GLOBAL_TEL_GOLEM_FSIGHT: &str = "PR_TEL_GOLEM_FSIGHT";
pub const GLOBAL_G0T0_DIR_MASK: &str = "PR_G0T0_DIR_MASK";
pub const GLOBAL_RES_EXEC_A: &str = "PR_RES_EXEC_A";
pub const GLOBAL_RES_EXEC_B: &str = "PR_RES_EXEC_B";

// Retail KOTOR II globals read for authentic siege / story continuity.
const RETAIL_TELOS_FUEL: &str = "200TEL_Fuel";
const RETAIL_ATRIS_DEAD: &str = "262TEL_Atris_Dead";

// `PR_TEL_PALINDROME` bit constants.
pub const PAL_BIT_ATRIS_DISMANTLED: u8 = 1 << 0;
pub const PAL_BIT_ATRIS_REDEEMED: u8 = 1 << 1;
pub const PAL_BIT_ATRIS_SLAIN: u8 = 1 << 2;
pub const PAL_BIT_ATRIS_UNDIV: u8 = 1 << 3;
pub const PAL_BIT_SIEGE_MARSHALED: u8 = 1 << 4;
pub const PAL_BIT_VISAS_ACK: u8 = 1 << 5;
pub const PAL_BIT_RAVAGER_OPS: u8 = 1 << 6;
pub const PAL_BIT_MALACHOR_MIRROR: u8 = 1 << 7;

// `PR_PAL_SIEGE_A` bit constants (allied forces).
pub const SIEGE_A_TSF_DEFENSE: u8 = 1 << 0;
pub const SIEGE_A_ITHOR_SHIELDS: u8 = 1 << 1;
pub const SIEGE_A_CZERKA_TURRETS: u8 = 1 << 2;
pub const SIEGE_A_HUTT_FUEL: u8 = 1 << 3;
pub const SIEGE_A_EXCH_PRIVATEERS: u8 = 1 << 4;
pub const SIEGE_A_REPUB_ONDERON: u8 = 1 << 5;
pub const SIEGE_A_CLAN_ORDO_WING: u8 = 1 << 6;
pub const SIEGE_A_REFUGEE_SERROCO: u8 = 1 << 7;

// `PR_PAL_SIEGE_B` bit constants (orbital assets + G0-T0 sabotage + hostile complications).
pub const SIEGE_B_TSF_HANGAR_SCRAM: u8 = 1 << 0;
pub const SIEGE_B_TRADE_FREIGHTERS: u8 = 1 << 1;
pub const SIEGE_B_PERSONAL_WING: u8 = 1 << 2;
pub const SIEGE_B_GOTO_SABOTAGE: u8 = 1 << 3;
pub const SIEGE_B_COMP_CZERKA_BLK: u8 = 1 << 4;
pub const SIEGE_B_COMP_EXCH_AMBUSH: u8 = 1 << 5;
pub const SIEGE_B_COMP_TSF_HUTT: u8 = 1 << 6;
pub const SIEGE_B_COMP_SHIELD_SEC: u8 = 1 << 7;

/// One-time guard bit (`bit 5`, `0x20`) on `PR_ALIGN_CHOICE_M` for `221tel/habat.dlg` siege rally
/// alignment choices (bits `0..=3` belong to `7b4daae5`, bit `4` to `204tel` in `torment_philosophy.rs`).
pub const CHOICE_BIT_221_HABAT_SIEGE: u8 = 1 << 5;

/// Shared `80bf724f` `PR_CYCLE_MASK_B` bit 3 (`0x08`): Telos Palindrome & *Ravager* Siege Convergence Complete.
pub const CYCLE_B_BIT_PALINDROME_RAVAGER: u8 = 1 << 3;
/// Shared `80bf724f` `PR_CYCLE_MASK_B` bit 4 (`0x10`): Malachor V Trayus Core Echo Reasoned Through.
pub const CYCLE_B_BIT_TRAYUS_CORE_ECHO: u8 = 1 << 4;

/// Minimum Mandalorian reputation (`PR_REP_MAND`) required to unlock the Expanded Clan Ordo
/// Boarding Wing aboard the Ravager (`851nih`).
pub const CLAN_ORDO_EXPANDED_WING_MIN_REP: i8 = 30;
/// Threshold at or below which a hostile faction deploys an active Nemesis sabotage ambush cell.
pub const NEMESIS_AMBUSH_REP_MAX: i8 = -50;
/// Minimum Citadel Trade Hub Prosperity (`PR_CIT_PROSP`) to marshal armed auxiliary freighters.
pub const PROSPERITY_FREIGHTER_SCREEN_MIN: u8 = 55;

// =================================================================================================
// 2. Tags, Dialogues & Custom Scripts (all <= 16 lowercase ASCII bytes)
// =================================================================================================

pub const TAG_SIEGE_TERM: &[u8] = b"pr_pal_term";
pub const TAG_SIEGE_COORD: &[u8] = b"pr_pal_coord";
pub const TAG_NEMESIS_SABOT: &[u8] = b"pr_pal_sabot";
pub const TAG_CLAN_ORDO_VET: &[u8] = b"pr_pal_mando";

pub const DLG_SIEGE_BRIEFING: &str = "pr_pal_brief";
pub const DLG_CLAN_ORDO_WING: &str = "pr_pal_mand";
pub const DLG_GOTO_RECKONING: &str = "pr_pal_goto";

// Object OnUsed / ScriptDialogue triggers (`<= 16` lowercase ASCII bytes).
const S_OBJ_BRIEF_USE: &str = "pr_p6_brf_u";
const S_OBJ_MAND_TALK: &str = "pr_p6_mnd_t";

// Act I (`262tel` Atris Return) dialogue scripts.
const S_C_ATRIS_INT16: &str = "pr_p6_c_atint";
const S_C_ATRIS_INT17: &str = "pr_p6_c_at17";
const S_C_ATRIS_WIS15: &str = "pr_p6_c_atw15";
const S_C_ATRIS_WIS16: &str = "pr_p6_c_atw16";
const S_C_ATRIS_FSIGHT: &str = "pr_p6_c_atfs";
const S_C_ATRIS_WSIL: &str = "pr_p6_c_atws";
const S_C_ATRIS_OPP: &str = "pr_p6_c_atopp";
const S_A_ATRIS_OPP: &str = "pr_p6_a_atopp";
const S_A_ATRIS_DISM: &str = "pr_p6_a_atdism";
const S_A_ATRIS_CYC: &str = "pr_p6_a_atcyc";
const S_A_ATRIS_LS: &str = "pr_p6_a_at_ls";
const S_A_ATRIS_DS: &str = "pr_p6_a_at_ds";
const S_A_ATRIS_PU: &str = "pr_p6_a_at_pu";

// Act II (`221tel`/`222tel` Siege Convergence) dialogue scripts.
const S_C_SIEGE_TRIUMPH: &str = "pr_p6_c_stri";
const S_C_SIEGE_NEMESIS: &str = "pr_p6_c_snem";
const S_C_SIEGE_GOTO: &str = "pr_p6_c_sg0";
const S_C_MAND_WING: &str = "pr_p6_c_mand30";
const S_A_SIEGE_SYNC: &str = "pr_p6_a_siege";
const S_A_SIEGE_COMMIT: &str = "pr_p6_a_scom";
const S_A_HABAT_PU: &str = "pr_p6_a_habpu";
const S_A_HABAT_DS: &str = "pr_p6_a_habds";
const S_A_MAND_WING: &str = "pr_p6_a_mnd30";

// Act III (`851nih`/`852nih` Ravager -> `904mal` Trayus Core) dialogue scripts.
const S_C_VISAS_FSIGHT: &str = "pr_p6_c_visfs";
const S_C_VISAS_PURPLE: &str = "pr_p6_c_vispu";
const S_A_VISAS_FSIGHT: &str = "pr_p6_a_visfs";
const S_A_VISAS_PURPLE: &str = "pr_p6_a_vispu";
const S_C_GOTO_CYCLE: &str = "pr_p6_c_g0cyc";
const S_A_GOTO_RECKON: &str = "pr_p6_a_g0rec";
const S_A_OPEN_GOTO: &str = "pr_p6_a_g0opn";
const S_C_MAL_TRIUMPH: &str = "pr_p6_c_maltri";
const S_C_MAL_INT17: &str = "pr_p6_c_malint";
const S_C_MAL_WIS17: &str = "pr_p6_c_malwis";
const S_A_MAL_TRIUMPH: &str = "pr_p6_a_maltri";
const S_A_MAL_INT17: &str = "pr_p6_a_malint";
const S_A_MAL_WIS17: &str = "pr_p6_a_malwis";

pub const ALL_PALINDROME_GLOBALS: [&str; 9] = [
    GLOBAL_TEL_PALINDROME,
    GLOBAL_PAL_SIEGE_A,
    GLOBAL_PAL_SIEGE_B,
    GLOBAL_TEL_GOLEM_FSIGHT,
    GLOBAL_G0T0_DIR_MASK,
    GLOBAL_RES_EXEC_A,
    GLOBAL_RES_EXEC_B,
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_CYCLE_MASK_B,
];

pub const ALL_PALINDROME_RESREFS: [&str; 32] = [
    "pr_pal_term",
    "pr_pal_coord",
    "pr_pal_sabot",
    "pr_pal_mando",
    DLG_SIEGE_BRIEFING,
    DLG_CLAN_ORDO_WING,
    DLG_GOTO_RECKONING,
    S_OBJ_BRIEF_USE,
    S_OBJ_MAND_TALK,
    S_C_ATRIS_INT16,
    S_C_ATRIS_INT17,
    S_C_ATRIS_FSIGHT,
    S_C_ATRIS_WSIL,
    S_A_ATRIS_DISM,
    S_A_ATRIS_LS,
    S_A_ATRIS_DS,
    S_A_ATRIS_PU,
    S_C_SIEGE_TRIUMPH,
    S_C_SIEGE_NEMESIS,
    S_C_SIEGE_GOTO,
    S_C_MAND_WING,
    S_A_SIEGE_SYNC,
    S_A_HABAT_PU,
    S_A_HABAT_DS,
    S_A_MAND_WING,
    S_C_VISAS_FSIGHT,
    S_C_VISAS_PURPLE,
    S_A_VISAS_FSIGHT,
    S_A_VISAS_PURPLE,
    S_A_GOTO_RECKON,
    S_A_OPEN_GOTO,
    S_C_MAL_TRIUMPH,
];

const EXTRA_PALINDROME_RESREFS: [&str; 12] = [
    S_C_MAL_INT17,
    S_A_MAL_TRIUMPH,
    S_A_MAL_INT17,
    S_C_ATRIS_WIS15,
    S_C_ATRIS_WIS16,
    S_C_ATRIS_OPP,
    S_A_ATRIS_OPP,
    S_A_ATRIS_CYC,
    S_A_SIEGE_COMMIT,
    S_C_GOTO_CYCLE,
    S_C_MAL_WIS17,
    S_A_MAL_WIS17,
];

// Compile-time enforcement of KOTOR II 21-byte global limit and 16-byte lowercase ResRef limit.
const _: () = {
    let mut i = 0;
    while i < ALL_PALINDROME_GLOBALS.len() {
        let b = ALL_PALINDROME_GLOBALS[i].as_bytes();
        assert!(b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut r = 0;
    while r < ALL_PALINDROME_RESREFS.len() {
        let b = ALL_PALINDROME_RESREFS[r].as_bytes();
        assert!(b.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !(b[j] >= b'A' && b[j] <= b'Z'));
            j += 1;
        }
        r += 1;
    }
    let mut e = 0;
    while e < EXTRA_PALINDROME_RESREFS.len() {
        let b = EXTRA_PALINDROME_RESREFS[e].as_bytes();
        assert!(b.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !(b[j] >= b'A' && b[j] <= b'Z'));
            j += 1;
        }
        e += 1;
    }
};

// Verified retail `dialog.tlk` strrefs (100% identical across both Vanilla `_dlg.erf` and TSLRCM `.mod`).
const STRREF_ATREND2_E09: u32 = 107094; // "So... one exile has arrived to save another."
const STRREF_ATREND3_E02: u32 = 107134; // "Kill me. End this."
const STRREF_ATREND3_E31: u32 = 107365; // "If you will not kill me, then what will you do?"
const STRREF_GRENN_E28: u32 = 82217;    // "The Sith numbers seem limitless, but we haven't lost all hope..."
const STRREF_HABAT_221_E04: u32 = 102709; // "Things looked so promising, and now it looks like our efforts may all be for naught."
const STRREF_221MAND_E00: u32 = 82148;  // "I must leave you for a time to gather my Mandalorian warriors..."
const STRREF_222MAND_E00: u32 = 82314;  // "Are your preparations complete?"
const STRREF_852VISAS_E00: u32 = 100953; // "This door leads to the bridge, and my former Master..."
const STRREF_904KREIA_E02: u32 = 101463; // "At last you have arrived. Is Malachor as you remember?"
const STRREF_904KREIA_E15: u32 = 101476; // "But it has always been timeless to you, this place..."

// Verified walkable `.wok` coordinates (checked against retail `221tel` & `851nih` walkmeshes).
/// `221teld` Metal deck (11.7 m clear of vanilla actors).
pub const POS_221_SIEGE_TERM: [f32; 3] = [-64.51, -35.73, 0.0000];
/// `221teld` Metal deck (9.4 m clear of vanilla actors).
pub const POS_221_SIEGE_COORD: [f32; 3] = [-65.74, -45.67, 0.0000];
/// `221teld` Metal flank corridor (7.5 m clear of vanilla actors; Nemesis sabotage cell).
pub const POS_221_NEMESIS_SABOT: [f32; 3] = [-79.48, -25.08, 0.0000];
/// `851nih04` Metal breach deck (`3.11 m` clear of `851nih` IFO player spawn `[-4.509, 74.705, 3.785]`).
pub const POS_851_CLAN_ORDO_VET: [f32; 3] = [-2.309, 72.505, 3.7836];

// Verified retail KOTOR II appearances & factions.
const PLC_APP_COMP_PANEL: u32 = 347; // PLC_CompPnl_b
const CRE_APP_TSF_OFFICER: u16 = 597; // Telos Security officer
const CRE_APP_MANDO_VET: u16 = 398;   // Mandalorian veteran
const CRE_APP_SABOTEUR: u16 = 659;    // Exchange/Mercenary saboteur
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const FACTION_HOSTILE_1: u32 = 1;

// =================================================================================================
// 3. Convergence Data Structures & Evaluation Engine
// =================================================================================================

/// Entry #91 #3 Hard Creative Hold: Trayus Core post-combat Kreia redemption dialogue MUST NOT
/// be finalized without Jack's explicit sign-off (preserving canonical Oracle Prophecy +
/// abandoning lies for truth invariants).
pub const TRAYUS_CORE_KREIA_REDEMPTION_HOLD: bool = true;

/// Entry #91 #1: Darth Nihilus (*Ravager* Bridge `B'`) Silent "Final Crucible" plan.
///
/// Locked invariants:
/// - `combat_mandatory` is ALWAYS `true` (never speech-skips Nihilus).
/// - If redeemed, Nihilus fights **HARDER** (`silent_escalation_tier = 1`) -- **wordlessly,
///   with ZERO UI prompt and ZERO spoken exposition** (`show_ui_prompt == false`,
///   `spoken_exposition == false`) to temper the Exile for the rest of the Triumvirate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NihilusCruciblePlan {
    pub combat_mandatory: bool,
    pub redeemable_crucible_active: bool,
    pub silent_escalation_tier: u8,
    pub show_ui_prompt: bool,
    pub spoken_exposition: bool,
    pub exile_creed: BeliefCreed,
}

/// Pure, KOTOR-decoupled evaluator for Nihilus's Silent Final Crucible (Entries #90, #91, #107).
pub const fn evaluate_nihilus_crucible_core(
    belief: &ForgedBeliefProfile,
    has_sight: bool,
    visas_ack: bool,
    eff_wis: u8,
    eff_int: u8,
) -> NihilusCruciblePlan {
    let redeemable = belief.creed.is_forged()
        && belief.fulcrum_reached
        && belief.conviction_strength >= 2
        && has_sight
        && visas_ack
        && (eff_wis >= 16 || eff_int >= 16);
    NihilusCruciblePlan {
        combat_mandatory: true,
        redeemable_crucible_active: redeemable,
        silent_escalation_tier: if redeemable { 1 } else { 0 },
        show_ui_prompt: false,
        spoken_exposition: false,
        exile_creed: belief.creed,
    }
}

/// Live KOTOR II adapter for Nihilus's *Ravager* Bridge Silent Final Crucible (read-only).
pub fn evaluate_nihilus_crucible(runner: &Runner) -> NihilusCruciblePlan {
    let belief = evaluate_forged_belief(runner);
    let has_sight = has_early_golem_force_sight(&runner.server) || has_force_sight(runner);
    let visas_ack = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_VISAS_ACK) != 0;
    let wis = exile_effective_wisdom(runner);
    let int = exile_effective_intelligence(runner);
    evaluate_nihilus_crucible_core(&belief, has_sight, visas_ack, wis, int)
}

/// Entry #91 #2: Darth Sion (`A'` Malachor V) eroding-will redemption plan.
///
/// Locked invariants:
/// - `combat_mandatory` is ALWAYS `true` (multi-phase combat required; preserves vanilla + TSLRCM).
/// - `dies_immediately_on_redemption` is ALWAYS `true` (Sion dies the instant his rage lets go).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SionErosionPlan {
    pub combat_mandatory: bool,
    pub dies_immediately_on_redemption: bool,
    pub preserves_vanilla_tslrcm_erosion: bool,
    pub creed_erosion_ready: bool,
    pub exile_creed: BeliefCreed,
}

/// Pure, KOTOR-decoupled evaluator for Sion's eroding-will confrontation (Entries #90, #91, #107).
pub const fn evaluate_sion_erosion_core(
    belief: &ForgedBeliefProfile,
    eff_wis: u8,
    eff_int: u8,
) -> SionErosionPlan {
    let creed_ready = belief.creed.is_forged()
        && belief.fulcrum_reached
        && belief.conviction_strength >= 2
        && (eff_wis >= 15 || eff_int >= 15);
    SionErosionPlan {
        combat_mandatory: true,
        dies_immediately_on_redemption: true,
        preserves_vanilla_tslrcm_erosion: true,
        creed_erosion_ready: creed_ready,
        exile_creed: belief.creed,
    }
}

/// Live KOTOR II adapter for Darth Sion's Malachor V eroding-will duel (read-only).
pub fn evaluate_sion_erosion(runner: &Runner) -> SionErosionPlan {
    let belief = evaluate_forged_belief(runner);
    let wis = exile_effective_wisdom(runner);
    let int = exile_effective_intelligence(runner);
    evaluate_sion_erosion_core(&belief, wis, int)
}

/// Verdict reached over Atris during Act I (`262tel` Polar Academy return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtrisVerdict {
    Unresolved,
    Redeemed,
    UndividedJudgment,
    Slain,
}

impl AtrisVerdict {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unresolved => "Unresolved",
            Self::Redeemed => "Spared in Mercy",
            Self::UndividedJudgment => "Condemned to Live With Truth",
            Self::Slain => "Executed in Judgment",
        }
    }

    pub const fn morale_shift(self) -> i32 {
        match self {
            Self::Redeemed => 15,
            Self::UndividedJudgment => 12,
            Self::Slain => -12,
            Self::Unresolved => 0,
        }
    }
}

/// Overall strategic tier for the Citadel Station Ravager Siege convergence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PalindromeTier {
    TriumphantConvergence,
    HardFoughtDefense,
    BatteredSurvival,
    Catastrophic,
}

impl PalindromeTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TriumphantConvergence => "Triumphant Convergence",
            Self::HardFoughtDefense => "Hard-Fought Defense",
            Self::BatteredSurvival => "Battered Survival",
            Self::Catastrophic => "Catastrophic Siege",
        }
    }
}

/// One allied reinforcement force or hostile sabotage complication active during the Ravager Siege.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiegeAsset {
    pub faction: Option<FactionId>,
    pub title: &'static str,
    pub impact_points: i32,
    pub detail: &'static str,
}

/// Full live evaluation of the Phase 6 Telos Palindrome across all 12 factions, Citadel Orbital
/// Grid, G0-T0 Shadow Network, Force Sight Resonances, and Atris Polar Academy verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PalindromeConvergence {
    pub atris_verdict: AtrisVerdict,
    pub atris_morale_shift: i32,
    pub citadel_defense_rating: i32,
    pub orbital_fuel_readiness: i32,
    pub orbital_grid_readiness: i32,
    pub goto_sabotage_factor: i32,
    pub active_resonance_count: u8,
    pub goto_directives_count: u8,
    pub philosophy_tier: u8,
    pub early_force_sight: bool,
    pub white_silence_resolved: bool,
    pub clan_ordo_expanded_wing: bool,
    pub nemesis_ambush_active: bool,
    pub siege_mask_a: u8,
    pub siege_mask_b: u8,
    pub total_score: i32,
    pub tier: PalindromeTier,
    /// Entry #91 #1: Live silent Nihilus Crucible plan (never surfaced as UI/spoken text!).
    pub nihilus_crucible: NihilusCruciblePlan,
    /// Entry #91 #2: Live Darth Sion eroding-will plan (mandatory combat, immediate death).
    pub sion_erosion: SionErosionPlan,
    pub allied_assets: Vec<SiegeAsset>,
    pub hostile_complications: Vec<SiegeAsset>,
}

impl PalindromeConvergence {
    /// Formats a pure-ASCII, 100% diegetic 3951 BBY tactical briefing (zero raw module/global IDs).
    pub fn tactical_briefing(&self) -> String {
        let mut out = Vec::new();
        out.push(format!(
            "CITADEL STATION DEFENSE CONVERGENCE -- {}",
            self.tier.label().to_ascii_uppercase()
        ));
        out.push(format!(
            "Overall Readiness: {}/100 | Citadel Defense: {}/100 | Fuel Reserves: {}/100 | Orbital Grid: {}/100",
            self.total_score,
            self.citadel_defense_rating,
            self.orbital_fuel_readiness,
            self.orbital_grid_readiness
        ));
        out.push(format!(
            "Atris Reckoning: {} ({:+}) | Shadow Sabotage: {}/100 | Clan Ordo Boarding Wing: {}",
            self.atris_verdict.label(),
            self.atris_morale_shift,
            self.goto_sabotage_factor,
            if self.clan_ordo_expanded_wing {
                "Expanded Vanguard Committed"
            } else {
                "Standard Breach Team"
            }
        ));
        if !self.allied_assets.is_empty() {
            out.push("Allied Forces Answering the Distress Signal:".to_string());
            for a in &self.allied_assets {
                out.push(format!("- {} ({:+}): {}", a.title, a.impact_points, a.detail));
            }
        }
        if !self.hostile_complications.is_empty() {
            out.push("Hostile Sabotage and Strategic Fractures:".to_string());
            for h in &self.hostile_complications {
                out.push(format!("- {} ({:+}): {}", h.title, h.impact_points, h.detail));
            }
        }
        out.join("\n")
    }
}

// =================================================================================================
// 4. Global Helpers & Live Convergence Evaluator
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

/// Ensures all Phase 6 Telos Palindrome globals exist inside `Server::globals` (`KIND_NUMBER`).
pub fn ensure_globals(runner: &mut Runner) {
    for g in [
        GLOBAL_TEL_PALINDROME,
        GLOBAL_PAL_SIEGE_A,
        GLOBAL_PAL_SIEGE_B,
        GLOBAL_UNDIVIDED_PTS,
    ] {
        ensure_number_global(runner, g);
    }
}

pub fn get_global(server: &Server, name: &str) -> u8 {
    globals::get_value_number(&server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

fn get_bool_global(server: &Server, name: &str) -> bool {
    globals::get_value_boolean(&server.globals, name.as_bytes()).1 != 0
}

fn set_palindrome_bit(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = get_global(&runner.server, GLOBAL_TEL_PALINDROME);
    if (cur & bit) != 0 {
        return false;
    }
    set_global(runner, GLOBAL_TEL_PALINDROME, cur | bit);
    true
}

/// Reads the current Act I Atris verdict from `PR_TEL_PALINDROME` (with retail `262TEL_Atris_Dead` fallback).
pub fn current_atris_verdict(server: &Server) -> AtrisVerdict {
    let mask = get_global(server, GLOBAL_TEL_PALINDROME);
    if (mask & PAL_BIT_ATRIS_UNDIV) != 0 {
        AtrisVerdict::UndividedJudgment
    } else if (mask & PAL_BIT_ATRIS_REDEEMED) != 0 {
        AtrisVerdict::Redeemed
    } else if (mask & PAL_BIT_ATRIS_SLAIN) != 0 || get_bool_global(server, RETAIL_ATRIS_DEAD) {
        AtrisVerdict::Slain
    } else {
        AtrisVerdict::Unresolved
    }
}

/// Returns `true` if the Exile deduced Force Sight early from the Awakened Tank Golem beneath Telos.
pub fn has_early_golem_force_sight(server: &Server) -> bool {
    get_global(server, GLOBAL_TEL_GOLEM_FSIGHT) != 0
}

/// Returns `true` if the Exile resolved the Polar Plateau's White Silence disturbance (`261tel`).
pub fn has_resolved_white_silence(server: &Server) -> bool {
    get_global(server, GLOBAL_DISTURB_261TEL) >= POLAR_SILENCE_RESOLVED
}

/// Evaluates the full Phase 6 Telos Palindrome convergence state cleanly from live `Runner` globals.
pub fn evaluate_palindrome_convergence(runner: &Runner) -> PalindromeConvergence {
    let server = &runner.server;
    let rep = |f: FactionId| get_rep(runner, f);

    let tsf = rep(FactionId::Tsf);
    let exch = rep(FactionId::Exchange);
    let ithor = rep(FactionId::Ithorians);
    let czerka = rep(FactionId::Czerka);
    let repub = rep(FactionId::Republic);
    let roy = rep(FactionId::OnderonRoyalists);
    let sep = rep(FactionId::OnderonSeparatists);
    let mand = rep(FactionId::Mandalorians);
    let ns_ref = rep(FactionId::NarShaddaaRefugees);
    let serroco = rep(FactionId::Serroco);
    let hutts = rep(FactionId::Hutts);
    let goto_rep = rep(FactionId::GotoShadowNetwork);

    let goto_open = is_goto_unlocked(runner);
    let goto_ascendant = goto_open && goto_rep >= GOTO_ASCENDANT_MIN;
    let court = get_global(server, GLOBAL_TEL_COURT_RULING);
    let fuel_secured = get_global(server, RETAIL_TELOS_FUEL) >= 4;

    let res_a = get_global(server, GLOBAL_RESONANCE_A) | get_global(server, GLOBAL_RES_EXEC_A);
    let res_b = (get_global(server, GLOBAL_RESONANCE_B) | get_global(server, GLOBAL_RES_EXEC_B)) & 0x0F;
    let active_resonance_count = (res_a.count_ones() + res_b.count_ones()) as u8;
    let goto_dir_mask = get_global(server, GLOBAL_G0T0_DIR_MASK);
    let goto_directives_count = if goto_open {
        goto_dir_mask.count_ones() as u8
    } else {
        0
    };

    let tsf_hangar_open = get_global(server, GLOBAL_CIT_TSF_OPEN) != 0;
    let cit_prosp = get_global(server, GLOBAL_CIT_PROSP);
    let cit_veh = get_global(server, GLOBAL_CIT_VEH);
    let cit_wpn = get_global(server, GLOBAL_CIT_V_WPN);
    let cit_shd = get_global(server, GLOBAL_CIT_V_SHD);

    let early_force_sight = has_early_golem_force_sight(server);
    let white_silence_resolved = has_resolved_white_silence(server);
    let philosophy_tier = get_global(server, GLOBAL_PHIL_TIER);
    let atris_verdict = current_atris_verdict(server);
    let atris_morale_shift = atris_verdict.morale_shift();

    let mut defense: i32 = 22;
    let mut fuel: i32 = 20;
    let mut orbital: i32 = 15;
    let mut mask_a: u8 = 0;
    let mut mask_b: u8 = 0;
    let mut allied: Vec<SiegeAsset> = Vec::new();
    let mut hostile: Vec<SiegeAsset> = Vec::new();

    // 1. Telos Security Force (TSF) & TSF Entertainment 081 Shuttle Hangar
    if tsf >= UNLOCK_TIER_TRUSTED_CONTENT {
        defense += 14;
        mask_a |= SIEGE_A_TSF_DEFENSE;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Tsf),
            title: "TSF Tactical Precinct Reserve",
            impact_points: 14,
            detail: "Discipline-hardened TSF rifle squads lock down Entertainment Module 081 and keep evacuation lanes open.",
        });
    } else if tsf >= UNLOCK_TIER_FAVORED_CONTENT {
        defense += 9;
        mask_a |= SIEGE_A_TSF_DEFENSE;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Tsf),
            title: "TSF Patrol Auxiliaries",
            impact_points: 9,
            detail: "Citadel security patrols hold the residential bulkhead approaches under Sith boarding fire.",
        });
    } else if tsf <= TIER_HOSTILE_MAX {
        defense -= 12;
        mask_b |= SIEGE_B_COMP_TSF_HUTT;
        hostile.push(SiegeAsset {
            faction: Some(FactionId::Tsf),
            title: "Fractured TSF Command",
            impact_points: -12,
            detail: "Undermanned, distrustful TSF precincts fail to coordinate docking bay choke points during the opening drop.",
        });
    }

    if tsf_hangar_open {
        orbital += 30;
        defense += 6;
        mask_a |= SIEGE_A_TSF_DEFENSE;
        mask_b |= SIEGE_B_TSF_HANGAR_SCRAM;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Tsf),
            title: "TSF Shuttle Hangar Scramble Wing",
            impact_points: 10,
            detail: "Patrol cutters launch straight from Entertainment Module 081's central hub to intercept Sith drop pods.",
        });
    }

    // 2. Ithorians vs. Czerka + Telos Surface Land-Dispute Court Mediation
    match court {
        COURT_RULING_ITHORIANS => {
            defense += 14;
            fuel += 10;
            mask_a |= SIEGE_A_ITHOR_SHIELDS;
            allied.push(SiegeAsset {
                faction: Some(FactionId::Ithorians),
                title: "Ithorian Overcharged Restoration Shields",
                impact_points: 14,
                detail: "Planetary shield pylons project upward across Telos orbit to blunt the Ravager's opening barrage.",
            });
            if czerka <= TIER_HOSTILE_MAX {
                defense -= 8;
                mask_b |= SIEGE_B_COMP_CZERKA_BLK;
                hostile.push(SiegeAsset {
                    faction: Some(FactionId::Czerka),
                    title: "Czerka Salvage Blackout",
                    impact_points: -8,
                    detail: "Dispossessed Czerka managers strip docking relays and sever auxiliary turret feeds as they flee.",
                });
            }
        }
        COURT_RULING_CZERKA => {
            defense += 10;
            mask_a |= SIEGE_A_CZERKA_TURRETS;
            allied.push(SiegeAsset {
                faction: Some(FactionId::Czerka),
                title: "Czerka Automated Defense Batteries",
                impact_points: 10,
                detail: "Corporate heavy repeaters and mercenary contractors turn Docking Module 126 into a lethal kill-box.",
            });
            if ithor <= TIER_HOSTILE_MAX {
                defense -= 10;
                fuel -= 8;
                mask_b |= SIEGE_B_COMP_SHIELD_SEC;
                hostile.push(SiegeAsset {
                    faction: Some(FactionId::Ithorians),
                    title: "Collapsed Restoration Shield Grid",
                    impact_points: -10,
                    detail: "With Ithorian stewardship broken, surface shield conduits cannot stabilize orbital deflectors.",
                });
            }
        }
        COURT_RULING_THIRD_WAY_COMPROMISE => {
            defense += 16;
            fuel += 12;
            mask_a |= SIEGE_A_ITHOR_SHIELDS | SIEGE_A_CZERKA_TURRETS;
            allied.push(SiegeAsset {
                faction: Some(FactionId::Republic),
                title: "Joint Republic-Audited Dual Defense Grid",
                impact_points: 16,
                detail: "Under TSF receivership, both Ithorian shield pylons and Czerka dock turrets fire under one command.",
            });
        }
        _ => {
            if ithor >= UNLOCK_TIER_FAVORED_CONTENT {
                defense += 8;
                mask_a |= SIEGE_A_ITHOR_SHIELDS;
                allied.push(SiegeAsset {
                    faction: Some(FactionId::Ithorians),
                    title: "Ithorian Shield and Med-Bay Engineers",
                    impact_points: 8,
                    detail: "Ithorian herd technicians keep station life-support and emergency deflectors steady.",
                });
            } else if ithor <= TIER_HOSTILE_MAX {
                defense -= 8;
                mask_b |= SIEGE_B_COMP_SHIELD_SEC;
                hostile.push(SiegeAsset {
                    faction: Some(FactionId::Ithorians),
                    title: "Abandoned Restoration Relays",
                    impact_points: -8,
                    detail: "Alienated Ithorian engineers evacuate early, leaving surface shield links uncalibrated.",
                });
            }
            if czerka >= UNLOCK_TIER_FAVORED_CONTENT {
                defense += 6;
                mask_a |= SIEGE_A_CZERKA_TURRETS;
                allied.push(SiegeAsset {
                    faction: Some(FactionId::Czerka),
                    title: "Czerka Mercenary Dock Security",
                    impact_points: 6,
                    detail: "Corporate gunhands defend commercial cargo slips against Sith boarding parties.",
                });
            } else if czerka <= TIER_HOSTILE_MAX {
                defense -= 6;
                mask_b |= SIEGE_B_COMP_CZERKA_BLK;
                hostile.push(SiegeAsset {
                    faction: Some(FactionId::Czerka),
                    title: "Czerka Dock Lockout",
                    impact_points: -6,
                    detail: "Hostile Czerka executives scramble cargo-bay transponders during the Sith approach.",
                });
            }
        }
    }

    // 3. Hutt Fuel Corridor & Blockade-Breakers (plus G0-T0 Fuel Redirect Directive bit 0)
    let hutt_fuel_directive = goto_open && (goto_dir_mask & (1 << 0)) != 0;
    if fuel_secured || hutt_fuel_directive {
        fuel += 45;
        mask_a |= SIEGE_A_HUTT_FUEL;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Hutts),
            title: "Vogga Reserve Fuel Convoys",
            impact_points: 14,
            detail: "Full Nar Shaddaa fuel reserves keep Citadel deflectors and Republic warships at combat output.",
        });
    } else {
        fuel -= 10;
        hostile.push(SiegeAsset {
            faction: Some(FactionId::Hutts),
            title: "Critical Orbital Fuel Shortage",
            impact_points: -14,
            detail: "Without secured Rim fuel convoys, Citadel's orbital deflectors brown out under sustained bombardment.",
        });
    }

    if hutts >= 20 || (res_a & (1 << 7)) != 0 {
        fuel += 20;
        defense += 6;
        mask_a |= SIEGE_A_HUTT_FUEL;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Hutts),
            title: "Cartel Blockade-Breaker Freighters",
            impact_points: 10,
            detail: "Armed Hutt bulk haulers screen docking lanes and drop emergency reactor fuel cells under fire.",
        });
    } else if hutts <= TIER_HOSTILE_MAX {
        fuel -= 12;
        mask_b |= SIEGE_B_COMP_TSF_HUTT;
        hostile.push(SiegeAsset {
            faction: Some(FactionId::Hutts),
            title: "Hutt Fuel Embargo",
            impact_points: -10,
            detail: "Hostile Hutt syndicates choke off auxiliary tibanna and reactor shipments before the Sith arrive.",
        });
    }

    // 4. Exchange Standing & Shadow Requisition
    if (res_a & (1 << 6)) != 0 || (goto_open && (goto_dir_mask & (1 << 3)) != 0) {
        defense += 12;
        mask_a |= SIEGE_A_EXCH_PRIVATEERS;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Exchange),
            title: "Shadow-Requisitioned Exchange Privateers",
            impact_points: 12,
            detail: "Syndicate gunships and proton-mine layers turn Citadel's outer approaches into a trap for Sith shuttles.",
        });
    } else if exch >= UNLOCK_TIER_FAVORED_CONTENT {
        defense += 6;
        mask_a |= SIEGE_A_EXCH_PRIVATEERS;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Exchange),
            title: "Exchange Black-Market Ordnance Cache",
            impact_points: 6,
            detail: "Underworld brokers release heavy thermal charges to protect their Citadel Station vaults.",
        });
    } else if exch <= TIER_HOSTILE_MAX {
        defense -= 12;
        mask_b |= SIEGE_B_COMP_EXCH_AMBUSH;
        hostile.push(SiegeAsset {
            faction: Some(FactionId::Exchange),
            title: "Exchange Retaliation Saboteurs",
            impact_points: -12,
            detail: "Vengeful Exchange killers exploit the Sith boarding chaos to ambush defenders and breach bulkheads.",
        });
    }

    // 5. Republic Vanguard & Onderon Royalists / Separatists
    if repub >= UNLOCK_TIER_TRUSTED_CONTENT || (res_b & (1 << 2)) != 0 {
        defense += 14;
        mask_a |= SIEGE_A_REPUB_ONDERON;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Republic),
            title: "Admiral Onasi Reinforced Hammerhead Vanguard",
            impact_points: 14,
            detail: "Coordinated Republic cruisers jump in ahead of schedule to anchor Citadel's orbital perimeter.",
        });
    } else if repub >= UNLOCK_TIER_FAVORED_CONTENT {
        defense += 7;
        mask_a |= SIEGE_A_REPUB_ONDERON;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Republic),
            title: "Republic Defense Frigate Screen",
            impact_points: 7,
            detail: "Republic corvettes shield Citadel's civilian modules during Nihilus's opening volley.",
        });
    }

    if roy >= TIER_TRUSTED_MIN {
        defense += 10;
        mask_a |= SIEGE_A_REPUB_ONDERON;
        allied.push(SiegeAsset {
            faction: Some(FactionId::OnderonRoyalists),
            title: "Queen Talia Onderon Cruiser Wing",
            impact_points: 10,
            detail: "Loyalist Iziz warships reinforce Admiral Onasi's flank against the Ravager's escort fighters.",
        });
    } else if sep >= TIER_TRUSTED_MIN {
        if goto_ascendant {
            defense += 8;
            mask_a |= SIEGE_A_REPUB_ONDERON;
            allied.push(SiegeAsset {
                faction: Some(FactionId::OnderonSeparatists),
                title: "Shadow-Redirected Vaklu Privateers",
                impact_points: 8,
                detail: "Covert stipends steer Separatist raiders into Nihilus's escort screen rather than Republic convoys.",
            });
        } else {
            defense -= 10;
            mask_b |= SIEGE_B_COMP_SHIELD_SEC;
            hostile.push(SiegeAsset {
                faction: Some(FactionId::OnderonSeparatists),
                title: "Onderon Secession Fleet Drain",
                impact_points: -10,
                detail: "Vaklu's breakaway warships tie down Republic battle groups desperately needed over Telos.",
            });
        }
    }

    // 6. Clan Ordo Mandalorians (`PR_REP_MAND >= +30` unlocks Expanded Ravager Boarding Wing!)
    let clan_ordo_expanded_wing = mand >= CLAN_ORDO_EXPANDED_WING_MIN_REP;
    if clan_ordo_expanded_wing {
        defense += 12;
        mask_a |= SIEGE_A_CLAN_ORDO_WING;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Mandalorians),
            title: "Clan Ordo Expanded Ravager Boarding Wing",
            impact_points: 12,
            detail: "Mandalore's veteran breaching clans deploy double shock teams straight onto the Ravager's hull.",
        });
    } else if mand >= 20 || (res_b & (1 << 1)) != 0 {
        defense += 7;
        mask_a |= SIEGE_A_CLAN_ORDO_WING;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Mandalorians),
            title: "Clan Ordo Assault Vanguard",
            impact_points: 7,
            detail: "Dxun Mandalorian commandos spearhead the breaching assault alongside the Exile.",
        });
    }

    // 7. Nar Shaddaa Refugees & Serroco Veterans
    if (res_a & (1 << 5)) != 0
        || ns_ref >= UNLOCK_TIER_FAVORED_CONTENT
        || serroco >= UNLOCK_TIER_FAVORED_CONTENT
    {
        defense += 8;
        mask_a |= SIEGE_A_REFUGEE_SERROCO;
        allied.push(SiegeAsset {
            faction: Some(FactionId::Serroco),
            title: "Relocated Refugee and Serroco Veteran Militia",
            impact_points: 8,
            detail: "Mandalorian-War veterans brought off Nar Shaddaa hold Citadel corridors with grim discipline.",
        });
    }

    // 8. Citadel Orbital Grid Prosperity & Personal Orbital Craft Wing
    if cit_prosp >= PROSPERITY_FREIGHTER_SCREEN_MIN {
        orbital += 28;
        defense += 6;
        mask_b |= SIEGE_B_TRADE_FREIGHTERS;
        allied.push(SiegeAsset {
            faction: None,
            title: "Citadel Trade Hub Auxiliary Freighter Screen",
            impact_points: 8,
            detail: "Prosperous Outer Trade Concourse captains form an armed flak and evacuation ring around the station.",
        });
    }
    if cit_veh >= 1 {
        let craft_bonus = 18 + i32::from(cit_wpn) * 4 + i32::from(cit_shd) * 4;
        orbital += craft_bonus;
        mask_b |= SIEGE_B_PERSONAL_WING;
        allied.push(SiegeAsset {
            faction: None,
            title: "Exile Personal Orbital Craft Telemetry Wing",
            impact_points: 6,
            detail: "The Exile's custom orbital craft relays live targeting vectors across the Citadel traffic grid.",
        });
    }

    // 9. G0-T0 Shadow Network Covert Sabotage Factor (`0` strictly while locked!)
    let goto_sabotage_factor = if !goto_open {
        0
    } else {
        let base_g0 = i32::from(goto_rep.max(0));
        let dir_bonus = i32::from(goto_directives_count) * 9;
        let res_bonus = if (res_b & (1 << 3)) != 0 { 22 } else { 0 };
        let total_sab = (12 + base_g0 + dir_bonus + res_bonus).clamp(0, 100);
        if total_sab >= 35 {
            mask_b |= SIEGE_B_GOTO_SABOTAGE;
            allied.push(SiegeAsset {
                faction: Some(FactionId::GotoShadowNetwork),
                title: "Shadow Network Dorsal Battery Spoofing",
                impact_points: 16,
                detail: "G0-T0 floods the Ravager's targeting arrays with ghost transponders, blunting its orbital fire.",
            });
        }
        total_sab
    };

    // 10. Nemesis Sabotage Ambush Check (any major Telos/Syndicate faction at <= -50 Nemesis)
    let nemesis_ambush_active = exch <= NEMESIS_AMBUSH_REP_MAX
        || czerka <= NEMESIS_AMBUSH_REP_MAX
        || tsf <= NEMESIS_AMBUSH_REP_MAX
        || hutts <= NEMESIS_AMBUSH_REP_MAX;

    let citadel_defense_rating = defense.clamp(0, 100);
    let orbital_fuel_readiness = fuel.clamp(0, 100);
    let orbital_grid_readiness = orbital.clamp(0, 100);

    // Weighted convergence score (`0..=100`):
    // 40% Citadel Defense + 20% Orbital Fuel + 15% Orbital Grid + 15% G0-T0 Sabotage + 10% Resonances/Philosophy
    let resonance_component = ((i32::from(active_resonance_count).min(8) * 10)
        + i32::from(philosophy_tier.min(3)) * 7)
        .clamp(0, 100);
    let raw_total = (citadel_defense_rating * 40
        + orbital_fuel_readiness * 20
        + orbital_grid_readiness * 15
        + goto_sabotage_factor * 15
        + resonance_component * 10)
        / 100
        + (atris_morale_shift / 2);
    let total_score = raw_total.clamp(0, 100);

    let tier = if total_score >= 76 {
        PalindromeTier::TriumphantConvergence
    } else if total_score >= 52 {
        PalindromeTier::HardFoughtDefense
    } else if total_score >= 28 {
        PalindromeTier::BatteredSurvival
    } else {
        PalindromeTier::Catastrophic
    };

    let nihilus_crucible = evaluate_nihilus_crucible(runner);
    let sion_erosion = evaluate_sion_erosion(runner);

    PalindromeConvergence {
        atris_verdict,
        atris_morale_shift,
        citadel_defense_rating,
        orbital_fuel_readiness,
        orbital_grid_readiness,
        goto_sabotage_factor,
        active_resonance_count,
        goto_directives_count,
        philosophy_tier,
        early_force_sight,
        white_silence_resolved,
        clan_ordo_expanded_wing,
        nemesis_ambush_active,
        siege_mask_a: mask_a,
        siege_mask_b: mask_b,
        total_score,
        tier,
        nihilus_crucible,
        sion_erosion,
        allied_assets: allied,
        hostile_complications: hostile,
    }
}

/// Evaluates the Phase 6 Citadel Ravager Siege Convergence and persists `PR_PAL_SIEGE_A`,
/// `PR_PAL_SIEGE_B`, and `PR_TEL_PALINDROME |= PAL_BIT_SIEGE_MARSHALED` idempotently.
pub fn sync_palindrome_siege(runner: &mut Runner) -> PalindromeConvergence {
    ensure_globals(runner);
    let conv = evaluate_palindrome_convergence(runner);
    set_global(runner, GLOBAL_PAL_SIEGE_A, conv.siege_mask_a);
    set_global(runner, GLOBAL_PAL_SIEGE_B, conv.siege_mask_b);
    let _ = set_palindrome_bit(runner, PAL_BIT_SIEGE_MARSHALED);
    conv
}

// =================================================================================================
// 5. Runtime Spawners & Custom Dialogue Registration (`221tel`, `851nih`, `003ebo`)
// =================================================================================================

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn snap_pos_to_walkmesh(runner: &Runner, pos: [f32; 3]) -> [f32; 3] {
    if let Some(area) = runner.server.area.as_ref()
        && let Ok((z, _)) = area.walkmesh.compute_height(pos, false, None)
    {
        return [pos[0], pos[1], z];
    }
    pos
}

fn spawn_palindrome_placeable(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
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
    p.appearance = PLC_APP_COMP_PANEL;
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
    p.object.max_hp = 200;
    p.object.current_hp = 200;
    p.conversation = resref16(dlg);
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !use_script.is_empty() {
        p.scripts[12] = use_script.as_bytes().to_vec();
    }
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

fn spawn_palindrome_creature(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    appearance: u16,
    faction: u32,
    hp: i16,
    dlg: &str,
    talk_script: &str,
    pos: [f32; 3],
    yaw: f32,
) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return (existing, false);
    }
    let snapped = snap_pos_to_walkmesh(runner, pos);
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(snapped.map(f32::to_bits), false);
    c.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = hp as u32;
    c.object.current_hp = hp as u32;
    c.current_hit_points_read = hp;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6;
    c.stats.faction = faction;
    c.object.plot = u32::from(faction == FACTION_STANDARD_NEUTRAL);
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg);
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = 16;
    for slot in &mut c.scripts {
        slot.clear();
    }
    if !talk_script.is_empty() {
        c.scripts[7] = talk_script.as_bytes().to_vec();
    }
    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

/// Registers Phase 6 custom dialogues (`pr_pal_brief`, `pr_pal_mand`, `pr_pal_goto`), syncs
/// `PR_PAL_SIEGE_A/B`, and spawns module-appropriate tactical briefing / coalition / sabotage
/// assets on `221tel` (Citadel Siege Command) and `851nih` (Ravager Main Deck).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let conv = evaluate_palindrome_convergence(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_SIEGE_BRIEFING, build_siege_briefing_dlg(&conv));
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_CLAN_ORDO_WING, build_clan_ordo_wing_dlg(&conv));
    runner
        .server
        .dialogue
        .register_custom_dlg(DLG_GOTO_RECKONING, build_goto_reckoning_dlg(&conv));

    let module = active_module_lower(runner);
    let mut added = 0usize;

    let act1_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME)
        & (PAL_BIT_ATRIS_REDEEMED | PAL_BIT_ATRIS_SLAIN | PAL_BIT_ATRIS_UNDIV))
        != 0
        || get_global(&runner.server, "262TEL_Atris_End") != 0;

    if matches!(module.as_str(), "220tel" | "221tel" | "222tel")
        || (act1_done && matches!(module.as_str(), "201tel" | "202tel"))
    {
        let synced = sync_palindrome_siege(runner);
        runner
            .server
            .dialogue
            .register_custom_dlg(DLG_SIEGE_BRIEFING, build_siege_briefing_dlg(&synced));

        if module == "221tel" {
            added += usize::from(
                spawn_palindrome_placeable(
                    runner,
                    TAG_SIEGE_TERM,
                    "Citadel Siege Convergence Tactical Console",
                    DLG_SIEGE_BRIEFING,
                    S_OBJ_BRIEF_USE,
                    POS_221_SIEGE_TERM,
                    0.0,
                )
                .1,
            );
            added += usize::from(
                spawn_palindrome_creature(
                    runner,
                    TAG_SIEGE_COORD,
                    "TSF Coalition Liaison Officer",
                    CRE_APP_TSF_OFFICER,
                    FACTION_STANDARD_NEUTRAL,
                    240,
                    DLG_SIEGE_BRIEFING,
                    S_OBJ_BRIEF_USE,
                    POS_221_SIEGE_COORD,
                    FRAC_PI_2,
                )
                .1,
            );
            if synced.nemesis_ambush_active {
                added += usize::from(
                    spawn_palindrome_creature(
                        runner,
                        TAG_NEMESIS_SABOT,
                        "Syndicate Siege Saboteur",
                        CRE_APP_SABOTEUR,
                        FACTION_HOSTILE_1,
                        320,
                        "",
                        "",
                        POS_221_NEMESIS_SABOT,
                        0.0,
                    )
                    .1,
                );
            }
        }
    } else if module == "851nih" && conv.clan_ordo_expanded_wing {
        added += usize::from(
            spawn_palindrome_creature(
                runner,
                TAG_CLAN_ORDO_VET,
                "Clan Ordo Assault Vanguard",
                CRE_APP_MANDO_VET,
                FACTION_STANDARD_NEUTRAL,
                340,
                DLG_CLAN_ORDO_WING,
                S_OBJ_MAND_TALK,
                POS_851_CLAN_ORDO_VET,
                -FRAC_PI_2,
            )
            .1,
        );
    }

    added
}

/// Dispatches Phase 6 placeable `OnUsed` and creature `ScriptDialogue` object scripts.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg_resref = match name {
        S_OBJ_BRIEF_USE => {
            let conv = sync_palindrome_siege(runner);
            runner
                .server
                .dialogue
                .register_custom_dlg(DLG_SIEGE_BRIEFING, build_siege_briefing_dlg(&conv));
            DLG_SIEGE_BRIEFING
        }
        S_OBJ_MAND_TALK => {
            let conv = evaluate_palindrome_convergence(runner);
            runner
                .server
                .dialogue
                .register_custom_dlg(DLG_CLAN_ORDO_WING, build_clan_ordo_wing_dlg(&conv));
            DLG_CLAN_ORDO_WING
        }
        _ => return false,
    };

    let Some(pc) = exile_pc(runner) else {
        return true;
    };
    let mut quiet = crate::script::Quiet;
    let began = crate::dialogue::begin(runner, &mut quiet, self_object, dlg_resref, pc);
    if began == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, pc, dlg_resref, 0);
    }
    true
}

// =================================================================================================
// 6. Custom Dialogue Script Dispatcher (`dialogue::run_vm` hook)
// =================================================================================================

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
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
}

fn maybe_record_palindrome_ravager_cycle(runner: &mut Runner) -> bool {
    let pal = get_global(&runner.server, GLOBAL_TEL_PALINDROME);
    let atris_resolved =
        (pal & (PAL_BIT_ATRIS_REDEEMED | PAL_BIT_ATRIS_SLAIN | PAL_BIT_ATRIS_UNDIV)) != 0;
    let siege_done = (pal & PAL_BIT_SIEGE_MARSHALED) != 0;
    let ravager_done = (pal & (PAL_BIT_VISAS_ACK | PAL_BIT_RAVAGER_OPS)) != 0;
    if atris_resolved && siege_done && ravager_done {
        record_cycle_mask_b_bit(runner, CYCLE_B_BIT_PALINDROME_RAVAGER);
        return true;
    }
    false
}

/// Dispatches all Phase 6 Telos Palindrome conditionals and action scripts (`pr_p6_*`).
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // --- Act I: 262tel Atris Return ---
        S_C_ATRIS_INT16 => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED) == 0;
            let ok = not_done && exile_effective_intelligence(runner) >= 16;
            Some(Some(i32::from(ok)))
        }
        S_C_ATRIS_INT17 => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED) == 0;
            let ok = not_done && exile_effective_intelligence(runner) >= 17;
            Some(Some(i32::from(ok)))
        }
        S_C_ATRIS_WIS15 => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED) == 0;
            let ok = not_done && exile_effective_wisdom(runner) >= 15;
            Some(Some(i32::from(ok)))
        }
        S_C_ATRIS_WIS16 => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED) == 0;
            let ok = not_done && exile_effective_wisdom(runner) >= 16;
            Some(Some(i32::from(ok)))
        }
        S_C_ATRIS_FSIGHT => Some(Some(i32::from(has_early_golem_force_sight(&runner.server)))),
        S_C_ATRIS_WSIL => Some(Some(i32::from(has_resolved_white_silence(&runner.server)))),
        S_C_ATRIS_OPP => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED) == 0;
            Some(Some(i32::from(not_done && is_opposing_force(&runner.server))))
        }
        S_A_ATRIS_OPP => {
            if is_opposing_force(&runner.server) {
                record_cycle_mask_a_bit(runner, CYCLE_A_BIT_POLAR_CRUSADES);
                if set_palindrome_bit(runner, PAL_BIT_ATRIS_DISMANTLED) {
                    // Entry #85 / Blueprint Sec 2.1: PR_OPPOSE_FORCE is strictly alignment-orthogonal
                    // (ZERO award_undivided_alignment and ZERO shift_alignment!).
                    award_xp(runner, owner, 450);
                }
            }
            Some(None)
        }
        S_A_ATRIS_DISM | S_A_ATRIS_CYC => {
            record_cycle_mask_a_bit(runner, CYCLE_A_BIT_POLAR_CRUSADES);
            if set_palindrome_bit(runner, PAL_BIT_ATRIS_DISMANTLED) {
                award_xp(runner, owner, 450);
                award_undivided_alignment(runner, 1);
            }
            Some(None)
        }
        S_A_ATRIS_LS => {
            if set_palindrome_bit(runner, PAL_BIT_ATRIS_REDEEMED) {
                shift_alignment(runner, owner, ALIGN_LIGHT, 5);
                award_xp(runner, owner, 300);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_ATRIS_DS => {
            if set_palindrome_bit(runner, PAL_BIT_ATRIS_SLAIN) {
                shift_alignment(runner, owner, ALIGN_DARK, 8);
                award_xp(runner, owner, 300);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_ATRIS_PU => {
            if set_palindrome_bit(runner, PAL_BIT_ATRIS_UNDIV) {
                award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 400);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }

        // --- Act II: Citadel Station Ravager Siege Convergence ---
        S_C_SIEGE_TRIUMPH => {
            let conv = evaluate_palindrome_convergence(runner);
            let strong = matches!(
                conv.tier,
                PalindromeTier::TriumphantConvergence | PalindromeTier::HardFoughtDefense
            );
            Some(Some(i32::from(strong)))
        }
        S_C_SIEGE_NEMESIS => {
            let conv = evaluate_palindrome_convergence(runner);
            Some(Some(i32::from(conv.nemesis_ambush_active)))
        }
        S_C_SIEGE_GOTO => Some(Some(i32::from(is_goto_unlocked(runner)))),
        S_C_MAND_WING => {
            let ok = get_rep(runner, FactionId::Mandalorians) >= CLAN_ORDO_EXPANDED_WING_MIN_REP;
            Some(Some(i32::from(ok)))
        }
        S_A_SIEGE_SYNC => {
            let _ = sync_palindrome_siege(runner);
            Some(None)
        }
        S_A_SIEGE_COMMIT => {
            let _ = sync_palindrome_siege(runner);
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_HABAT_PU => {
            let _ = sync_palindrome_siege(runner);
            let cur = get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M);
            if (cur & CHOICE_BIT_221_HABAT_SIEGE) == 0 {
                set_global(runner, GLOBAL_ALIGN_CHOICE_M, cur | CHOICE_BIT_221_HABAT_SIEGE);
                award_undivided_alignment(runner, 1);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_HABAT_DS => {
            let _ = sync_palindrome_siege(runner);
            let cur = get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M);
            if (cur & CHOICE_BIT_221_HABAT_SIEGE) == 0 {
                set_global(runner, GLOBAL_ALIGN_CHOICE_M, cur | CHOICE_BIT_221_HABAT_SIEGE);
                shift_alignment(runner, owner, ALIGN_DARK, 5);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_MAND_WING => {
            let _ = sync_palindrome_siege(runner);
            if set_palindrome_bit(runner, PAL_BIT_RAVAGER_OPS) {
                award_xp(runner, owner, 350);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }

        // --- Act III: Ravager -> Malachor V Mirror ---
        S_C_VISAS_FSIGHT => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_VISAS_ACK) == 0;
            let ok = not_done
                && (has_early_golem_force_sight(&runner.server) || has_force_sight(runner));
            Some(Some(i32::from(ok)))
        }
        S_C_VISAS_PURPLE => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_VISAS_ACK) == 0;
            let ok = not_done && get_global(&runner.server, GLOBAL_UNDIVIDED_PTS) >= 2;
            Some(Some(i32::from(ok)))
        }
        S_A_VISAS_FSIGHT => {
            if set_palindrome_bit(runner, PAL_BIT_VISAS_ACK) {
                award_xp(runner, owner, 300);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_VISAS_PURPLE => {
            if set_palindrome_bit(runner, PAL_BIT_VISAS_ACK) {
                award_undivided_alignment(runner, 1);
                award_xp(runner, owner, 300);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_C_GOTO_CYCLE => {
            let ok = exile_effective_intelligence(runner) >= 16 || exile_effective_wisdom(runner) >= 16;
            Some(Some(i32::from(ok)))
        }
        S_A_GOTO_RECKON => {
            let _ = sync_palindrome_siege(runner);
            if set_palindrome_bit(runner, PAL_BIT_RAVAGER_OPS) {
                award_xp(runner, owner, 350);
            }
            let _ = maybe_record_palindrome_ravager_cycle(runner);
            Some(None)
        }
        S_A_OPEN_GOTO => {
            if is_goto_unlocked(runner)
                && let Some(pc) = exile_pc(runner)
            {
                let conv = sync_palindrome_siege(runner);
                runner
                    .server
                    .dialogue
                    .register_custom_dlg(DLG_GOTO_RECKONING, build_goto_reckoning_dlg(&conv));
                // Close the console's active `pr_pal_brief` dialog cleanly before opening
                // `pr_pal_goto` on a distinct owner (`pc` or `TAG_SIEGE_TERM`) so `reply_dialog`'s
                // post-reply check sees `owner.dialog == 0` and never cancels the new channel.
                crate::dialogue::destroy_object(runner, owner);
                let channel_owner = if owner != pc {
                    pc
                } else {
                    find_placeable_by_tag(runner, TAG_SIEGE_TERM).unwrap_or(owner)
                };
                let mut quiet = crate::script::Quiet;
                let began = crate::dialogue::begin(
                    runner,
                    &mut quiet,
                    channel_owner,
                    DLG_GOTO_RECKONING,
                    pc,
                );
                if began == 0 {
                    let _ = crate::dialogue::start(
                        runner,
                        &mut quiet,
                        channel_owner,
                        pc,
                        DLG_GOTO_RECKONING,
                        0,
                    );
                }
            }
            Some(None)
        }
        S_C_MAL_TRIUMPH => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_MALACHOR_MIRROR) == 0;
            let allies = get_global(&runner.server, GLOBAL_PAL_SIEGE_A).count_ones();
            Some(Some(i32::from(not_done && allies >= 3)))
        }
        S_C_MAL_INT17 => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_MALACHOR_MIRROR) == 0;
            let ok = not_done && exile_effective_intelligence(runner) >= 17;
            Some(Some(i32::from(ok)))
        }
        S_C_MAL_WIS17 => {
            let not_done = (get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_MALACHOR_MIRROR) == 0;
            let ok = not_done && exile_effective_wisdom(runner) >= 17;
            Some(Some(i32::from(ok)))
        }
        S_A_MAL_TRIUMPH => {
            record_cycle_mask_b_bit(runner, CYCLE_B_BIT_TRAYUS_CORE_ECHO);
            if set_palindrome_bit(runner, PAL_BIT_MALACHOR_MIRROR) {
                award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 500);
            }
            Some(None)
        }
        S_A_MAL_INT17 => {
            if exile_effective_intelligence(runner) >= 17 {
                record_cycle_mask_b_bit(runner, CYCLE_B_BIT_TRAYUS_CORE_ECHO);
                if set_palindrome_bit(runner, PAL_BIT_MALACHOR_MIRROR) {
                    award_undivided_alignment(runner, 2);
                    award_xp(runner, owner, 600);
                }
            }
            Some(None)
        }
        S_A_MAL_WIS17 => {
            if exile_effective_wisdom(runner) >= 17 {
                record_cycle_mask_b_bit(runner, CYCLE_B_BIT_TRAYUS_CORE_ECHO);
                if set_palindrome_bit(runner, PAL_BIT_MALACHOR_MIRROR) {
                    award_undivided_alignment(runner, 2);
                    award_xp(runner, owner, 600);
                }
            }
            Some(None)
        }
        _ => None,
    }
}

// =================================================================================================
// 7. DLG Construction & Strref-Safe In-Memory Retail Patching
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
    if s.is_empty() { [0; 16] } else { res_from_text(s.as_bytes()) }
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

fn entry_node(speaker: &str, text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: speaker.as_bytes().to_vec(),
        text: loc(text),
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
    entry_node("", text, script, links)
}

fn make_dlg(resref: &str, starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let r = res(resref);
    let cycle = angle_cycle(&r);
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

fn find_entry_by_strref_or_fallback(dlg: &Dlg, strref: u32, fallback_idx: usize) -> Option<usize> {
    if let Some(pos) = dlg
        .entries
        .iter()
        .position(|e| e.text.as_ref().is_some_and(|t| t.strref == strref))
    {
        return Some(pos);
    }
    (fallback_idx < dlg.entries.len()).then_some(fallback_idx)
}

fn prepend_entry_link(dlg: &mut Dlg, entry_idx: usize, item: Link) {
    if let Some(e) = dlg.entries.get_mut(entry_idx)
        && !e.links.iter().any(|l| l.index == item.index)
    {
        e.links.insert(0, item);
        e.link_count = e.links.len() as u32;
    }
}

fn append_entry_link(dlg: &mut Dlg, entry_idx: usize, item: Link) {
    if let Some(e) = dlg.entries.get_mut(entry_idx)
        && !e.links.iter().any(|l| l.index == item.index)
    {
        e.links.push(item);
        e.link_count = e.links.len() as u32;
    }
}

/// Injects a 1-beat or 2-beat custom exchange onto `target_idx`, copying `orig_links`
/// (snapshotted BEFORE any multi-reply injection on `target_idx`) onto the final NPC response
/// so 100% of vanilla/TSLRCM branches stay intact without leaking sibling injected replies.
#[allow(clippy::too_many_arguments)]
fn inject_preserving_exchange(
    dlg: &mut Dlg,
    target_idx: usize,
    orig_links: &[Link],
    cond_script: &str,
    act_script: &str,
    player_line: &str,
    npc_speaker: &str,
    npc_beat_1: &str,
    player_press: Option<&str>,
    npc_beat_2: Option<&str>,
    prepend: bool,
) {
    if target_idx >= dlg.entries.len() || dlg_has_reply_text(dlg, player_line) {
        return;
    }
    let preserved_links = orig_links.to_vec();
    let first_entry_idx = match (player_press, npc_beat_2) {
        (Some(press), Some(beat2)) => {
            let e2 = push_entry(dlg, entry_node(npc_speaker, beat2, "", preserved_links));
            let r_press = push_reply(dlg, reply_node(press, act_script, vec![rlink(e2)]));
            push_entry(dlg, entry_node(npc_speaker, npc_beat_1, "", vec![rlink(r_press)]))
        }
        _ => push_entry(dlg, entry_node(npc_speaker, npc_beat_1, "", preserved_links)),
    };
    let open_script = if player_press.is_some() { "" } else { act_script };
    let r_open = push_reply(dlg, reply_node(player_line, open_script, vec![rlink(first_entry_idx)]));
    let l = link(r_open, cond_script);
    if prepend {
        prepend_entry_link(dlg, target_idx, l);
    } else {
        append_entry_link(dlg, target_idx, l);
    }
}

fn inject_chaining_reply(
    dlg: &mut Dlg,
    target_idx: usize,
    cond_script: &str,
    act_script: &str,
    player_line: &str,
    npc_speaker: &str,
    npc_reaction: &str,
    continue_entry_idx: usize,
) {
    if target_idx >= dlg.entries.len()
        || continue_entry_idx >= dlg.entries.len()
        || dlg_has_reply_text(dlg, player_line)
    {
        return;
    }
    let cont_r = push_reply(dlg, reply_node("", "", vec![rlink(continue_entry_idx as u32)]));
    let npc_e = push_entry(dlg, entry_node(npc_speaker, npc_reaction, "", vec![rlink(cont_r)]));
    let r_open = push_reply(dlg, reply_node(player_line, act_script, vec![rlink(npc_e)]));
    append_entry_link(dlg, target_idx, link(r_open, cond_script));
}

// =================================================================================================
// 8. Master Phase 6 Retail DLG Patcher (`dialogue::load` hook)
// =================================================================================================

/// Patches Phase 6 retail/TSLRCM dialogues in-memory without mutating any game archive on disk:
/// - **Act I (`262tel`):** `atrend2`, `atrend3`
/// - **Act II (`221tel`/`222tel`):** `grenn`, `habat`, `221mand`, `222mand`
/// - **Act III (`852nih` -> `904mal`):** `852visas`, `904kreia`
///
/// Strictly NEVER touches `851medit`, `kreia_vs`, `rodkill`, `233mrcd`, `233mrcc`, `200_info_term`,
/// `204habat`, or `204moza`.
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    let key = resref.to_ascii_lowercase();
    match key.as_str() {
        "atrend2" => Some(patch_atrend2(vanilla)),
        "atrend3" => Some(patch_atrend3(vanilla)),
        "grenn" => Some(patch_221_grenn(vanilla)),
        "habat" => Some(patch_221_habat(vanilla)),
        "221mand" => Some(patch_221_mand(vanilla)),
        "222mand" => Some(patch_222_mand(vanilla)),
        "852visas" => Some(patch_852_visas(vanilla)),
        "904kreia" => Some(patch_904_kreia(vanilla)),
        _ => None,
    }
}

fn patch_atrend2(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e9) = find_entry_by_strref_or_fallback(&dlg, STRREF_ATREND2_E09, 9) {
        let orig_e9 = dlg.entries[e9].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e9,
            &orig_e9,
            S_C_ATRIS_OPP,
            S_A_ATRIS_OPP,
            "You still think the Force is what makes a Jedi, Atris. I walked away from it at Malachor and stood upright -- look what clinging to it did to you.",
            "Atris",
            "Blasphemy! You surrendered to emptiness and call it strength while I held the last vigil of the Order!",
            Some("Your vigil was a dark room full of Sith holocrons. You do not serve the Force, Atris -- you hide behind it."),
            Some("Enough! Draw your saber and show me what your defiance is worth!"),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e9,
            &orig_e9,
            S_C_ATRIS_WSIL,
            S_A_ATRIS_DISM,
            "I already faced what you became out on the ice, Atris. Those holocrons did not break you -- they just gave your fear a voice.",
            "Atris",
            "Lies! What you felt on the plateau was your own emptiness -- I kept the Jedi alive while the galaxy rotted!",
            Some("No. You locked everyone out so nobody could challenge your story about Malachor."),
            Some("Silence! Draw your weapon, Exile!"),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e9,
            &orig_e9,
            S_C_ATRIS_FSIGHT,
            S_A_ATRIS_DISM,
            "[Force Sight] Even a broken droid beneath Telos saw clearer than your holocrons, Atris. This whole hall burns red with what you claim to hate.",
            "Atris",
            "How dare you turn Miraluka tricks on this chamber! I studied the dark only to fight it!",
            Some("A weapon that turned inward the day you hid behind these walls. Look at yourself before you swing."),
            Some("Enough! I will not be lectured by the wound that broke our Order!"),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e9,
            &orig_e9,
            S_C_ATRIS_INT16,
            S_A_ATRIS_DISM,
            "[Intelligence 16] Look at what you built here, Atris. You did not save the Jedi -- you sealed yourself in with dead records so nothing could test your certainty.",
            "Atris",
            "You stand in the last refuge of the Order and call survival cowardice? I saved what little truth was left!",
            Some("You stole my saber, hoarded Sith relics, and judged a war you refused to fight. You feared finding out I was right."),
            Some("Stop talking! Every word out of you sounds like Kreia!"),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e9,
            &orig_e9,
            S_C_ATRIS_WIS15,
            S_A_ATRIS_CYC,
            "[Wisdom 15] Listen to what is whispering through your holocrons, Atris. Every fall since Exar Kun starts right here -- fear pretending to be purity.",
            "Atris",
            "You hear nothing! These records hold what we need to hunt the Sith down!",
            Some("No -- they hold the exact trap that makes more Sith. Hide in the dark long enough and you become what you hunt."),
            Some("Enough! Draw your blade, Exile!"),
            true,
        );
    }
    dlg
}

fn patch_atrend3(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e2) = find_entry_by_strref_or_fallback(&dlg, STRREF_ATREND3_E02, 2) {
        // Sovereign Purple conviction verdict (sparing Atris without sentimentality -> chains into E31).
        if let Some(e31) = find_entry_by_strref_or_fallback(&dlg, STRREF_ATREND3_E31, 31) {
            inject_chaining_reply(
                &mut dlg,
                e2,
                "",
                S_A_ATRIS_PU,
                "Death is too easy, Atris. Stay alive in this empty hall with nothing left to hide behind.",
                "",
                "You would leave me here among these broken holocrons with no excuses left? That is colder than any blade.",
                e31,
            );
        }
        // Light Side compassionate accountability -> chains cleanly into E03.
        if dlg.entries.len() > 3 {
            inject_chaining_reply(
                &mut dlg,
                e2,
                "",
                S_A_ATRIS_LS,
                "I will not make you a martyr, Atris. Drop the pride and answer to the people still alive out there.",
                "",
                "After everything I did to you... you still talk of mending what I broke?",
                3,
            );
        }
        // Brutal judgmental Dark Side sentence -> chains cleanly into E04 (vanilla execution branch).
        if dlg.entries.len() > 4 {
            inject_chaining_reply(
                &mut dlg,
                e2,
                "",
                S_A_ATRIS_DS,
                "You fed the Jedi to the Sith while hiding behind stolen relics. Hypocrites do not get exile, Atris -- they get finished.",
                "",
                "Then strike, Exile, and finish what Malachor started.",
                4,
            );
        }
    }
    if let Some(e31) = find_entry_by_strref_or_fallback(&dlg, STRREF_ATREND3_E31, 31) {
        let orig_e31 = dlg.entries[e31].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e31,
            &orig_e31,
            S_C_ATRIS_INT17,
            S_A_ATRIS_DISM,
            "[Intelligence 17] You cast me out to stay clean, Atris. Now you are sitting in the same cold silence I walked away from at Malachor.",
            "",
            "I told myself someone had to stay untouched by the war. Every holocron only whispered that the Council was too weak to live.",
            Some("The Council fell because it mistook certainty for armor. Remember that while Telos burns overhead."),
            Some("Go, then. Find Kreia before Nihilus swallows what is left above us."),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e31,
            &orig_e31,
            S_C_ATRIS_WIS16,
            S_A_ATRIS_CYC,
            "[Wisdom 16] Feel how quiet this hall is now that the holocrons stopped talking. Jedi keep repeating the same fall until someone refuses to pass the fear on.",
            "",
            "All these years I thought I was the last wall against the Sith. I only built another room for their voices.",
            Some("Then let it stop in this room. Telos is burning overhead, and we are out of time."),
            Some("Go, Exile. Stop Nihilus, and end whatever Kreia is planning."),
            true,
        );
    }
    dlg
}

fn patch_221_grenn(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e28) = find_entry_by_strref_or_fallback(&dlg, STRREF_GRENN_E28, 28) {
        let orig_e28 = dlg.entries[e28].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e28,
            &orig_e28,
            S_C_SIEGE_TRIUMPH,
            S_A_SIEGE_COMMIT,
            "Give me the count, Lieutenant. Who actually answered our distress signal?",
            "",
            "More than I dared hope. TSF cutters are up from Entertainment 081, fuel is holding, and every ally you pulled together is hitting their flank.",
            Some("Keep the docks open and hold the residential bulkheads. I am going after their flagship."),
            Some("Understood. Citadel is still standing because of the coalition you built before they dropped out of hyperspace."),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e28,
            &orig_e28,
            S_C_SIEGE_NEMESIS,
            S_A_SIEGE_COMMIT,
            "What about trouble inside the station? Half the syndicates on this ring hold grudges.",
            "",
            "Right on cue -- hostile saboteurs are cutting relays and ambushing our rear squads in the flank corridors. Watch your back before you push for the docks.",
            None,
            None,
            false,
        );
    }
    dlg
}

fn patch_221_habat(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    // Chain both alignment rally replies cleanly into E05 (matching vanilla R004 -> E05) so they
    // NEVER loop back onto E04 or bleed into each other!
    if let Some(e4) = find_entry_by_strref_or_fallback(&dlg, STRREF_HABAT_221_E04, 4)
        && dlg.entries.len() > 5
    {
        inject_chaining_reply(
            &mut dlg,
            e4,
            "",
            S_A_HABAT_PU,
            "Grief will not hold the shields, Chodo. Push every spare kilowatt from the surface pylons up to the station until I end that warship.",
            "",
            "Your resolve steadies us. My technicians are routing every surface conduit we can spare to Citadel's deflectors.",
            5,
        );
        inject_chaining_reply(
            &mut dlg,
            e4,
            "",
            S_A_HABAT_DS,
            "Save the mourning, Chodo. I did not break Czerka just to watch Nihilus swallow what I kept standing.",
            "",
            "Cold words, yet you still stand between Telos and ruin. We will hold the relays as long as we breathe.",
            5,
        );
    }
    dlg
}

fn patch_221_mand(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e0) = find_entry_by_strref_or_fallback(&dlg, STRREF_221MAND_E00, 0) {
        let orig_e0 = dlg.entries[e0].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e0,
            &orig_e0,
            S_C_MAND_WING,
            S_A_MAND_WING,
            "The clans trust you now, Mandalore. Bring double breaching teams -- I want those Sith decks cleared fast.",
            "",
            "Every veteran from Dxun is already strapping on charges. When we hit the Ravager's hull, they will feel it.",
            None,
            None,
            true,
        );
    }
    dlg
}

fn patch_222_mand(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e0) = find_entry_by_strref_or_fallback(&dlg, STRREF_222MAND_E00, 0) {
        let orig_e0 = dlg.entries[e0].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e0,
            &orig_e0,
            S_C_MAND_WING,
            S_A_MAND_WING,
            "Confirm Clan Ordo's extra breaching squads before we launch.",
            "",
            "Double teams are locked in the dropships and ready to hit the main deck beside us. Say the word and we fly.",
            None,
            None,
            false,
        );
    }
    dlg
}

fn patch_852_visas(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e0) = find_entry_by_strref_or_fallback(&dlg, STRREF_852VISAS_E00, 0) {
        let orig_e0 = dlg.entries[e0].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e0,
            &orig_e0,
            S_C_VISAS_FSIGHT,
            S_A_VISAS_FSIGHT,
            "[Force Sight] I learned to see through the Force back under Telos, Visas. Look at Nihilus without bowing and without running.",
            "VisasMarr",
            "Then you already see how hollow he really is. Stand beside me, and we end Katarr's ghost.",
            None,
            None,
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e0,
            &orig_e0,
            S_C_VISAS_PURPLE,
            S_A_VISAS_PURPLE,
            "Stay steady, Visas. Neither panic nor hatred starves a wound -- only clear sight.",
            "VisasMarr",
            "You do not flinch even at his bridge door. For the first time since Katarr, neither do I.",
            None,
            None,
            true,
        );
    }
    dlg
}

/// Pre-combat arrival/mirror exchanges on `904mal/904kreia.dlg` (`E02`, `E15` ONLY).
///
/// **Entry #91 #3 HARD CREATIVE HOLD:** Strictly does NOT touch post-combat Trayus Core Kreia
/// redemption or Oracle Prophecy branches (held open pending Jack's explicit sign-off).
fn patch_904_kreia(vanilla: &Dlg) -> Dlg {
    let mut dlg = vanilla.clone();
    if let Some(e2) = find_entry_by_strref_or_fallback(&dlg, STRREF_904KREIA_E02, 2) {
        let orig_e2 = dlg.entries[e2].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e2,
            &orig_e2,
            S_C_MAL_TRIUMPH,
            S_A_MAL_TRIUMPH,
            "Peragus died alone, Kreia, yet when Nihilus hit Telos, Citadel Station held. Not because the Force willed it -- because people chose to hold the line.",
            "",
            "Telos held where Peragus burned, propped up by smugglers' fuel and fragile truces. How long before those hands turn on each other again?",
            Some("Long enough to make their own choices without a Sith Lord or a mentor pulling the wire."),
            Some("Then step forward and defend that conviction here."),
            true,
        );
    }
    if let Some(e15) = find_entry_by_strref_or_fallback(&dlg, STRREF_904KREIA_E15, 15) {
        let orig_e15 = dlg.entries[e15].links.clone();
        inject_preserving_exchange(
            &mut dlg,
            e15,
            &orig_e15,
            S_C_MAL_INT17,
            S_A_MAL_INT17,
            "[Intelligence 17] Peragus, Telos, Atris, and now this core. You say you hate the Force for choosing for us, yet you built a war to strip it away without asking anyone.",
            "",
            "At last you look at the whole board without flinching. Does a surgeon ask a fever for permission before cutting?",
            Some("People are not a disease, Kreia. You did not end the Force's tyranny -- you tried to replace it with your own."),
            Some("Good -- you struck straight at the root. Now prove your will can survive a blade."),
            true,
        );
        inject_preserving_exchange(
            &mut dlg,
            e15,
            &orig_e15,
            S_C_MAL_WIS17,
            S_A_MAL_WIS17,
            "[Wisdom 17] Listen past this core, Kreia -- past Malachor and the Rim. Every war since Exar Kun rings outward, and something in Unknown Space is feeding on it.",
            "",
            "You hear it even over Malachor's roar. Beyond our charts, the True Sith listen to every wound this galaxy repeats.",
            Some("Then deafening the Force here would just leave a quiet tomb. Whatever waits past the Rim will meet someone who sees the pattern and refuses it."),
            Some("If you mean to cross into that dark after this room, prove your will can outlast Malachor first. Raise your blade."),
            true,
        );
    }
    // Entry #91 #3 HARD CREATIVE HOLD: guard post-combat Trayus Core Kreia redemption branches.
    if TRAYUS_CORE_KREIA_REDEMPTION_HOLD {
        return dlg;
    }
    dlg
}

// =================================================================================================
// 9. Programmatic Custom Dialogues (`pr_pal_brief`, `pr_pal_mand`, `pr_pal_goto`)
// =================================================================================================

/// Builds the live Citadel Station Siege Convergence Tactical Briefing (`pr_pal_brief`).
/// Chunked per Rule 13 (crisp 1-2 sentence feeds per channel, zero wall-of-text dumps).
pub fn build_siege_briefing_dlg(conv: &PalindromeConvergence) -> Dlg {
    let summary = format!(
        "Citadel Defense Convergence: {} ({}/100). Defense {}/100, Fuel {}/100, Orbital Grid {}/100.",
        conv.tier.label(),
        conv.total_score,
        conv.citadel_defense_rating,
        conv.orbital_fuel_readiness,
        conv.orbital_grid_readiness,
    );
    let ally_detail = if conv.allied_assets.is_empty() {
        "No outside coalition wings answered the distress call. Local defenders are holding alone.".to_string()
    } else {
        let names: Vec<&str> = conv.allied_assets.iter().take(4).map(|a| a.title).collect();
        format!(
            "Allied forces answering ({}): {}.",
            conv.allied_assets.len(),
            names.join(", ")
        )
    };
    let comp_detail = if conv.hostile_complications.is_empty() {
        "No syndicate sabotage cells or corporate blackouts on the perimeter.".to_string()
    } else {
        let names: Vec<&str> = conv
            .hostile_complications
            .iter()
            .take(3)
            .map(|h| h.title)
            .collect();
        format!(
            "Active fractures ({}): {}.",
            conv.hostile_complications.len(),
            names.join(", ")
        )
    };
    let goto_detail = format!(
        "Shadow Network telemetry shows {}% Ravager dorsal degradation from {} directives and {} fault lines.",
        conv.goto_sabotage_factor, conv.goto_directives_count, conv.active_resonance_count
    );

    let entries = vec![
        entry_node(
            "",
            &summary,
            S_A_SIEGE_SYNC,
            vec![
                rlink(0),
                rlink(1),
                link(2, S_C_SIEGE_GOTO),
                link(4, S_C_SIEGE_GOTO),
                rlink(3),
            ],
        ),
        entry_node(
            "",
            &ally_detail,
            "",
            vec![rlink(1), link(2, S_C_SIEGE_GOTO), link(4, S_C_SIEGE_GOTO), rlink(3)],
        ),
        entry_node(
            "",
            &comp_detail,
            "",
            vec![rlink(0), link(2, S_C_SIEGE_GOTO), link(4, S_C_SIEGE_GOTO), rlink(3)],
        ),
        entry_node(
            "",
            &goto_detail,
            "",
            vec![rlink(0), rlink(1), link(4, S_C_SIEGE_GOTO), rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("[Review Allied Reinforcements]", S_A_SIEGE_COMMIT, vec![rlink(1)]),
        reply_node("[Review Hostile Sabotage and Complications]", S_A_SIEGE_COMMIT, vec![rlink(2)]),
        reply_node("[Decrypt G0-T0 Shadow Network Sabotage Telemetry]", S_A_GOTO_RECKON, vec![rlink(3)]),
        reply_node("[Close Tactical Convergence Console]", "", vec![]),
        reply_node("[Open G0-T0 Strategic Channel]", S_A_OPEN_GOTO, vec![]),
    ];
    make_dlg(DLG_SIEGE_BRIEFING, vec![rlink(0)], entries, replies)
}

/// Builds the Expanded Clan Ordo Boarding Wing dialogue aboard the Ravager (`pr_pal_mand`).
pub fn build_clan_ordo_wing_dlg(conv: &PalindromeConvergence) -> Dlg {
    let opener = if conv.clan_ordo_expanded_wing {
        "Clan Ordo Vanguard reporting, General. Mandalore sent double breaching squads -- our flanks hold the breach while you push for the bridge."
    } else {
        "Breach point secured. Push for the proton charge sites while we pin the Sith troopers."
    };
    // Escape-safe commit: `S_A_MAND_WING` runs strictly on player command replies, never on E0 open!
    let entries = vec![
        entry_node("", opener, "", vec![rlink(0), rlink(1)]),
        entry_node(
            "",
            "Understood. No Sith trooper passes this bulkhead while Clan Ordo stands.",
            "",
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("Hold the breach and cover the proton teams until Nihilus drops.", S_A_MAND_WING, vec![rlink(1)]),
        reply_node("Stay sharp. We clear this deck fast.", S_A_MAND_WING, vec![rlink(1)]),
    ];
    make_dlg(DLG_CLAN_ORDO_WING, vec![rlink(0)], entries, replies)
}

/// Builds G0-T0's cold strategic reckoning over Citadel Station (`pr_pal_goto`).
pub fn build_goto_reckoning_dlg(conv: &PalindromeConvergence) -> Dlg {
    let opening = format!(
        "[G0-T0] You arrived after destroying Peragus and crippling Rim fuel lines. Today Citadel faces Nihilus at {}/100 defense, {}/100 fuel, and {}% battery interference.",
        conv.citadel_defense_rating, conv.orbital_fuel_readiness, conv.goto_sabotage_factor
    );
    let verdict_reply = match conv.tier {
        PalindromeTier::TriumphantConvergence => {
            "[G0-T0] Statistically improbable, yet optimal. Force perception mapped the cracks and covert logistics kept the station standing."
        }
        PalindromeTier::HardFoughtDefense => {
            "[G0-T0] Acceptable margins. Citadel will bleed, yet it survives if you kill Nihilus before auxiliary shields drop."
        }
        PalindromeTier::BatteredSurvival => {
            "[G0-T0] Marginal solvency. Too many factions remain hostile -- close the breach before the station folds."
        }
        PalindromeTier::Catastrophic => {
            "[G0-T0] Catastrophic insolvency. Every bridge burned across the Rim just arrived on one invoice -- destroy the Ravager immediately."
        }
    };
    let cycle_reply = "[G0-T0] Unwelcome deduction, Jedi, yet my models confirm an outside disturbance past the Rim. Kill Nihilus here, and if you survive Malachor, expect an older problem.";
    // Escape-safe commit: `S_A_GOTO_RECKON` runs strictly on player replies, never blindly on E0 open!
    let entries = vec![
        entry_node("", &opening, "", vec![rlink(0), link(2, S_C_GOTO_CYCLE), rlink(1)]),
        entry_node("", verdict_reply, "", vec![]),
        entry_node("", cycle_reply, "", vec![]),
    ];
    let replies = vec![
        reply_node("Peragus was a warning. Telos proves survival takes more than speeches.", S_A_GOTO_RECKON, vec![rlink(1)]),
        reply_node("Keep spoofing their batteries, G0-T0. I will handle Nihilus.", S_A_GOTO_RECKON, vec![rlink(1)]),
        reply_node("[Wisdom 16 / Intelligence 16] Admit it, G0-T0 -- the repeating collapses from the Mandalorian Wars to Telos come from outside Republic space.", S_A_GOTO_RECKON, vec![rlink(2)]),
    ];
    make_dlg(DLG_GOTO_RECKONING, vec![rlink(0)], entries, replies)
}

/// Wave 6 Rule 10 VO acting-direction notes for `telos_palindrome.rs` (`canonical_no_clone: true`
/// on every retail character; `canonical_no_clone: false` on custom Clan Ordo Assault Vanguard).
pub const VO_ACTING_NOTES: &[ChiasmicVoNote] = &[
    ChiasmicVoNote {
        resref: "pr_w6_pal_mnd01",
        dlg_resref: DLG_CLAN_ORDO_WING,
        node_id: "pr_pal_mand::E0_expanded",
        speaker_name: "Clan Ordo Assault Vanguard",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Terse battle-hardened Mandalorian shock-trooper over helmet comms amidst hull breach gunfire -- crisp discipline and iron resolve.",
        text: "Clan Ordo Vanguard reporting, General. Mandalore sent double breaching squads -- our flanks hold the breach while you push for the bridge.",
    },
    ChiasmicVoNote {
        resref: "pr_w6_pal_mnd02",
        dlg_resref: DLG_CLAN_ORDO_WING,
        node_id: "pr_pal_mand::E0_standard",
        speaker_name: "Clan Ordo Assault Vanguard",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Clipped, urgent combat comm check-in -- keeping it short while pinning down Sith troopers at the Ravager breach.",
        text: "Breach point secured. Push for the proton charge sites while we pin the Sith troopers.",
    },
    ChiasmicVoNote {
        resref: "pr_w6_pal_mnd03",
        dlg_resref: DLG_CLAN_ORDO_WING,
        node_id: "pr_pal_mand::E1",
        speaker_name: "Clan Ordo Assault Vanguard",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Grim, resolute veteran sign-off -- low growl of pride and steel, ready to die holding the corridor.",
        text: "Understood. No Sith trooper passes this bulkhead while Clan Ordo stands.",
    },
    ChiasmicVoNote {
        resref: "pr_w6_pal_atr01",
        dlg_resref: "atrend2",
        node_id: "atrend2::E09_oppose_counter",
        speaker_name: "Atris",
        canonical_no_clone: true,
        dramatic_stakes: "climactic",
        acting_direction: "Sharp, furious outrage breaking through Atris's icy composure as the Exile's refusal of the Force hits a raw nerve.",
        text: "Blasphemy! You surrendered to emptiness and call it strength while I held the last vigil of the Order!",
    },
    ChiasmicVoNote {
        resref: "pr_w6_pal_vis01",
        dlg_resref: "852visas",
        node_id: "852visas::E00_purple",
        speaker_name: "Visas Marr",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Quiet, breathless steadiness outside Darth Nihilus's bridge -- stripped of fear for the first time since Katarr.",
        text: "You do not flinch even at his bridge door. For the first time since Katarr, neither do I.",
    },
];

/// Public accessor for `@vo-director` and tests inspecting Rule 10 Wave 6 acting notes.
pub const fn vo_acting_notes() -> &'static [ChiasmicVoNote] {
    VO_ACTING_NOTES
}

// =================================================================================================
// 10. Comprehensive Unit, Retail-DLG, Walkmesh & 3-Archetype Simulation Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disturbances::SUMMARY_EVENT_UNDIVIDED;
    use crate::faction_bridge::{
        GLOBAL_GOTO_UNLOCKED, set_rep,
    };

    fn test_runner(module: &str, base_int: u8, good_evil: u16) -> (Runner, u32) {
        let mut s = Server::blank_for_test();
        s.module.name = module.to_string();
        s.module.entry_area = module.to_string();
        let pc_id = ObjectId(0x8000_0000);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = good_evil;
        pc.stats.abilities = [10, 10, base_int, 14, 10, 10];
        let masks = tsl_walkmesh::MaterialMasks {
            walkable: 0,
            walk_check: 0,
            line_of_sight: 0,
            all: 0,
        };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.4, 1.8),
            })),
        );
        s.area = Some(area);
        s.party.creatures.push(pc_id.0);
        s.party.controlled = Some(pc_id.0);
        let runner = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());
        (runner, pc_id.0)
    }

    fn synthetic_dlg(resref: &str, entry_count: usize, reply_count: usize) -> Dlg {
        let entries: Vec<Node> = (0..entry_count)
            .map(|i| entry_node("", &format!("E{i}"), "", vec![rlink(0)]))
            .collect();
        let replies: Vec<Node> = (0..reply_count)
            .map(|i| reply_node(&format!("R{i}"), "", vec![]))
            .collect();
        make_dlg(resref, vec![rlink(0)], entries, replies)
    }

    #[test]
    fn globals_resrefs_and_prose_obey_all_engine_and_diegetic_invariants() {
        for g in ALL_PALINDROME_GLOBALS {
            assert!(g.len() <= MAX_GLOBAL_KEY_BYTES && g.is_ascii(), "bad global: {g}");
        }
        for r in ALL_PALINDROME_RESREFS.into_iter().chain(EXTRA_PALINDROME_RESREFS) {
            assert!(
                r.len() <= MAX_RESREF_BYTES && r.is_ascii() && r == r.to_ascii_lowercase(),
                "bad resref: {r}"
            );
        }

        // Strictly zero overlap with forbidden DLGs owned by undivided.rs / 7b4daae5 / Wave 2 peers.
        for forbidden in ["851medit", "kreia_vs", "rodkill", "233mrcd", "233mrcc", "200_info_term", "204habat", "204moza"] {
            let dummy = synthetic_dlg(forbidden, 40, 40);
            assert!(
                patch_dialogue_if_needed(forbidden, &dummy).is_none(),
                "telos_palindrome must NEVER touch `{forbidden}`"
            );
        }

        // Audit every generated & patched dialogue line for pure 7-bit ASCII, zero '*', zero '{}',
        // and zero leaked raw engine module or global IDs!
        let leaks = ["201tel", "202tel", "221tel", "222tel", "262tel", "851nih", "852nih", "904mal", "PR_"];
        let check_text = |where_at: &str, text: &str| {
            assert!(text.is_ascii(), "{where_at} non-ASCII: {text}");
            assert!(!text.contains('*'), "{where_at} markdown '*': {text}");
            assert!(!text.contains('{') && !text.contains('}'), "{where_at} raw braces: {text}");
            for leak in leaks {
                assert!(!text.contains(leak), "{where_at} leaked dev token `{leak}`: {text}");
            }
        };

        let (runner, _) = test_runner("221tel", 17, 50);
        let conv = evaluate_palindrome_convergence(&runner);
        check_text("tactical_briefing", &conv.tactical_briefing());

        // Rule 10 VO audit on every programmatic & patched node: sound == "" and sound_exists == 0!
        for (label, dlg) in [
            ("pr_pal_brief", build_siege_briefing_dlg(&conv)),
            ("pr_pal_mand", build_clan_ordo_wing_dlg(&conv)),
            ("pr_pal_goto", build_goto_reckoning_dlg(&conv)),
            ("atrend2", patch_dialogue_if_needed("atrend2", &synthetic_dlg("atrend2", 22, 24)).unwrap()),
            ("atrend3", patch_dialogue_if_needed("atrend3", &synthetic_dlg("atrend3", 40, 40)).unwrap()),
            ("grenn", patch_dialogue_if_needed("grenn", &synthetic_dlg("grenn", 40, 40)).unwrap()),
            ("habat", patch_dialogue_if_needed("habat", &synthetic_dlg("habat", 11, 11)).unwrap()),
            ("221mand", patch_dialogue_if_needed("221mand", &synthetic_dlg("221mand", 5, 6)).unwrap()),
            ("222mand", patch_dialogue_if_needed("222mand", &synthetic_dlg("222mand", 10, 12)).unwrap()),
            ("852visas", patch_dialogue_if_needed("852visas", &synthetic_dlg("852visas", 4, 6)).unwrap()),
            ("904kreia", patch_dialogue_if_needed("904kreia", &synthetic_dlg("904kreia", 60, 60)).unwrap()),
        ] {
            for (i, e) in dlg.entries.iter().enumerate() {
                assert_eq!(e.sound, [0; 16], "{label}.E{i} Rule 10 sound must be empty");
                assert_eq!(e.sound_exists, 0, "{label}.E{i} Rule 10 sound_exists must be 0");
                if let Some(lt) = &e.text {
                    for (_, b) in &lt.strings {
                        check_text(&format!("{label}.E{i}"), std::str::from_utf8(b).unwrap());
                    }
                }
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                assert_eq!(r.sound, [0; 16], "{label}.R{i} Rule 10 sound must be empty");
                assert_eq!(r.sound_exists, 0, "{label}.R{i} Rule 10 sound_exists must be 0");
                if let Some(lt) = &r.text {
                    for (_, b) in &lt.strings {
                        check_text(&format!("{label}.R{i}"), std::str::from_utf8(b).unwrap());
                    }
                }
            }
        }
    }

    #[test]
    fn act1_atris_return_reacts_to_high_int_early_sight_white_silence_and_verdicts() {
        let (mut runner, pc_id) = test_runner("262tel", 17, 50);

        // Before setting flags: Early Sight & White Silence gates fail; INT 16 & 17 pass.
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_FSIGHT, pc_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_WSIL, pc_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_INT16, pc_id), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_INT17, pc_id), Some(Some(1)));

        // Enable Early Force Sight (`PR_TEL_GOLEM_FSIGHT=1`) & White Silence (`PR_DISTURB_261TEL=3`).
        set_global(&mut runner, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        set_global(&mut runner, GLOBAL_DISTURB_261TEL, POLAR_SILENCE_RESOLVED);
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_FSIGHT, pc_id), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_WSIL, pc_id), Some(Some(1)));

        // Dismantle Atris -> awards +450 XP & +1 Purple once, flips bit 0, then closes INT gate.
        runner.server.summary_events.clear();
        assert_eq!(run_custom_dialogue_script(&mut runner, S_A_ATRIS_DISM, pc_id), Some(None));
        assert_eq!(get_global(&runner.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED, PAL_BIT_ATRIS_DISMANTLED);
        assert_eq!(run_custom_dialogue_script(&mut runner, S_C_ATRIS_INT16, pc_id), Some(Some(0)));
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.experience, 450);
        assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 1);

        // Sovereign Purple verdict -> awards +2 Purple (total 3), +400 XP, keeps good_evil=50!
        assert_eq!(run_custom_dialogue_script(&mut runner, S_A_ATRIS_PU, pc_id), Some(None));
        assert_eq!(current_atris_verdict(&runner.server), AtrisVerdict::UndividedJudgment);
        assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 3);
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.good_evil, 50);
        assert!(runner.server.summary_events.contains(&(SUMMARY_EVENT_UNDIVIDED, 2)));

        // Brutal Dark Side verdict on a fresh runner shifts alignment darker & sets Slain.
        let (mut r_ds, pc_ds) = test_runner("262tel", 12, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_ds, S_A_ATRIS_DS, pc_ds), Some(None));
        assert_eq!(current_atris_verdict(&r_ds.server), AtrisVerdict::Slain);
        assert!(r_ds.creature_of(pc_ds).unwrap().data.stats.good_evil < 50);

        // Light Side verdict on a fresh runner shifts alignment lighter & sets Redeemed.
        let (mut r_ls, pc_ls) = test_runner("262tel", 12, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_ls, S_A_ATRIS_LS, pc_ls), Some(None));
        assert_eq!(current_atris_verdict(&r_ls.server), AtrisVerdict::Redeemed);
        assert!(r_ls.creature_of(pc_ls).unwrap().data.stats.good_evil > 50);
    }

    #[test]
    fn three_archetype_palindrome_end_to_end_simulation_matrix() {
        // --- Archetype 1: Sovereign Triumphant Coalition (High-INT Purple + Full Grid + Ascendant G0-T0 + Clan Ordo) ---
        let (mut r1, pc1) = test_runner("221tel", 17, 50);
        set_rep(&mut r1, FactionId::Tsf, 45);
        set_rep(&mut r1, FactionId::Ithorians, 35);
        set_rep(&mut r1, FactionId::Czerka, 15);
        set_rep(&mut r1, FactionId::Republic, 45);
        set_rep(&mut r1, FactionId::OnderonRoyalists, 40);
        set_rep(&mut r1, FactionId::Mandalorians, 42);
        set_rep(&mut r1, FactionId::NarShaddaaRefugees, 30);
        set_rep(&mut r1, FactionId::Serroco, 25);
        set_rep(&mut r1, FactionId::Hutts, 30);
        set_rep(&mut r1, FactionId::Exchange, 20);
        set_rep(&mut r1, FactionId::GotoShadowNetwork, 45);
        set_global(&mut r1, GLOBAL_GOTO_UNLOCKED, 1);
        set_global(&mut r1, GLOBAL_TEL_COURT_RULING, COURT_RULING_THIRD_WAY_COMPROMISE);
        set_global(&mut r1, RETAIL_TELOS_FUEL, 4);
        set_global(&mut r1, GLOBAL_CIT_TSF_OPEN, 1);
        set_global(&mut r1, GLOBAL_CIT_PROSP, 72);
        set_global(&mut r1, GLOBAL_CIT_VEH, 2);
        set_global(&mut r1, GLOBAL_CIT_V_WPN, 3);
        set_global(&mut r1, GLOBAL_CIT_V_SHD, 3);
        set_global(&mut r1, GLOBAL_G0T0_DIR_MASK, 0b0011_1111);
        set_global(&mut r1, GLOBAL_RESONANCE_A, 0b1111_0101);
        set_global(&mut r1, GLOBAL_RESONANCE_B, 0b0000_1111);
        set_global(&mut r1, GLOBAL_PHIL_TIER, 3);
        set_global(&mut r1, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        set_global(&mut r1, GLOBAL_DISTURB_261TEL, POLAR_SILENCE_RESOLVED);
        let _ = run_custom_dialogue_script(&mut r1, S_A_ATRIS_PU, pc1);

        let c1 = sync_palindrome_siege(&mut r1);
        assert_eq!(c1.tier, PalindromeTier::TriumphantConvergence, "score={}", c1.total_score);
        assert!(c1.total_score >= 80);
        assert!(c1.clan_ordo_expanded_wing);
        assert!(!c1.nemesis_ambush_active);
        assert!(c1.goto_sabotage_factor >= 70);
        assert_ne!(c1.siege_mask_a & SIEGE_A_CLAN_ORDO_WING, 0);
        assert_ne!(c1.siege_mask_b & SIEGE_B_TSF_HANGAR_SCRAM, 0);
        assert_ne!(c1.siege_mask_b & SIEGE_B_GOTO_SABOTAGE, 0);
        assert_eq!(get_global(&r1.server, GLOBAL_PAL_SIEGE_A), c1.siege_mask_a);
        assert_eq!(get_global(&r1.server, GLOBAL_PAL_SIEGE_B), c1.siege_mask_b);

        // Act III: Visas Early-Sight / Purple + Malachor Final Mirror & Cycles Bridge unlock cleanly!
        // Verify strict WIS 17 gate on S_C_MAL_WIS17 & S_A_MAL_WIS17 (WIS 8 must NOT bypass even at
        // PR_PHIL_TIER == 3 + full PR_CYCLE_MASK_A!).
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_VISAS_FSIGHT, pc1), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_VISAS_PURPLE, pc1), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r1, S_A_VISAS_PURPLE, pc1), Some(None));
        assert_ne!(
            get_global(&r1.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_PALINDROME_RAVAGER,
            0,
            "Ravager Act III convergence commit (atris && siege && ravager) must set PR_CYCLE_MASK_B bit 3 (0x08)"
        );
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_MAL_TRIUMPH, pc1), Some(Some(1)));
        // Strict INT 17 check on S_C_MAL_INT17 & S_A_MAL_INT17 (INT 8 must NOT bypass even at PR_PHIL_TIER == 3!).
        if let Some(Thing::Creature(c)) = r1.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc1)) {
            c.data.stats.abilities[2] = 8; // INT 8 must strictly fail [Intelligence 17]!
        }
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_MAL_INT17, pc1), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r1, S_A_MAL_INT17, pc1), Some(None));
        assert_eq!(get_global(&r1.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_MALACHOR_MIRROR, 0);
        assert_eq!(get_global(&r1.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_TRAYUS_CORE_ECHO, 0);
        if let Some(Thing::Creature(c)) = r1.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc1)) {
            c.data.stats.abilities[2] = 18; // Restore INT 18 -> passes [Intelligence 17]!
        }
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_MAL_INT17, pc1), Some(Some(1)));
        if let Some(Thing::Creature(c)) = r1.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc1)) {
            c.data.stats.abilities[3] = 8; // WIS 8 must strictly fail [Wisdom 17]!
        }
        set_global(&mut r1, GLOBAL_CYCLE_MASK_A, 0xFF);
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_MAL_WIS17, pc1), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r1, S_A_MAL_WIS17, pc1), Some(None));
        assert_eq!(get_global(&r1.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_MALACHOR_MIRROR, 0);
        assert_eq!(get_global(&r1.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_TRAYUS_CORE_ECHO, 0);

        if let Some(Thing::Creature(c)) = r1.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc1)) {
            c.data.stats.abilities[3] = 17; // WIS 17 passes cleanly!
        }
        assert_eq!(run_custom_dialogue_script(&mut r1, S_C_MAL_WIS17, pc1), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r1, S_A_MAL_WIS17, pc1), Some(None));
        assert_ne!(get_global(&r1.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_MALACHOR_MIRROR, 0);
        assert_ne!(
            get_global(&r1.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_TRAYUS_CORE_ECHO,
            0,
            "Trayus Core Cycles/Clangorous Rapture commit must set PR_CYCLE_MASK_B bit 4 (0x10)"
        );

        // --- Archetype 2: Ruthless Pragmatic Dark Side (Czerka Court, Slain Atris, G0-T0 Locked) ---
        let (mut r2, pc2) = test_runner("221tel", 12, 15);
        set_rep(&mut r2, FactionId::Czerka, 40);
        set_rep(&mut r2, FactionId::Ithorians, -35);
        set_rep(&mut r2, FactionId::Exchange, 25);
        set_rep(&mut r2, FactionId::Hutts, 22);
        set_rep(&mut r2, FactionId::Mandalorians, 32);
        set_rep(&mut r2, FactionId::Tsf, 10);
        set_global(&mut r2, GLOBAL_TEL_COURT_RULING, COURT_RULING_CZERKA);
        set_global(&mut r2, RETAIL_TELOS_FUEL, 4);
        set_global(&mut r2, GLOBAL_CIT_VEH, 1);
        let _ = run_custom_dialogue_script(&mut r2, S_A_ATRIS_DS, pc2);

        let c2 = sync_palindrome_siege(&mut r2);
        assert_eq!(c2.atris_verdict, AtrisVerdict::Slain);
        assert_eq!(c2.atris_morale_shift, -12);
        assert_eq!(c2.goto_sabotage_factor, 0, "G0-T0 sabotage MUST stay 0 while G0-T0 is locked!");
        assert!(c2.clan_ordo_expanded_wing);
        assert_ne!(c2.siege_mask_a & SIEGE_A_CZERKA_TURRETS, 0);
        assert_ne!(c2.siege_mask_b & SIEGE_B_COMP_SHIELD_SEC, 0);
        assert!(
            matches!(c2.tier, PalindromeTier::HardFoughtDefense | PalindromeTier::BatteredSurvival),
            "ruthless partial coalition got {:?} (score={})",
            c2.tier,
            c2.total_score
        );

        // --- Archetype 3: Catastrophic Nemesis Collapse (Burned Bridges, No Fuel, Nemesis Saboteurs) ---
        let (mut r3, pc3) = test_runner("221tel", 10, 5);
        set_rep(&mut r3, FactionId::Tsf, -65);
        set_rep(&mut r3, FactionId::Exchange, -70);
        set_rep(&mut r3, FactionId::Ithorians, -55);
        set_rep(&mut r3, FactionId::Czerka, -60);
        set_rep(&mut r3, FactionId::Hutts, -60);
        set_rep(&mut r3, FactionId::OnderonSeparatists, 35);
        let _ = run_custom_dialogue_script(&mut r3, S_A_ATRIS_DS, pc3);

        let c3 = sync_palindrome_siege(&mut r3);
        assert_eq!(c3.tier, PalindromeTier::Catastrophic, "score={}", c3.total_score);
        assert!(c3.nemesis_ambush_active);
        assert_ne!(c3.siege_mask_b & SIEGE_B_COMP_EXCH_AMBUSH, 0);
        assert_ne!(c3.siege_mask_b & SIEGE_B_COMP_CZERKA_BLK, 0);
        assert_ne!(c3.siege_mask_b & SIEGE_B_COMP_TSF_HUTT, 0);
        assert_eq!(run_custom_dialogue_script(&mut r3, S_C_SIEGE_NEMESIS, pc3), Some(Some(1)));

        // Spawning in 221tel under Catastrophic Nemesis spawns console + liaison + hostile saboteur!
        let spawned = ensure_module_hooks(&mut r3);
        assert_eq!(spawned, 3);
        assert!(find_placeable_by_tag(&r3, TAG_SIEGE_TERM).is_some());
        assert!(find_creature_by_tag(&r3, TAG_SIEGE_COORD).is_some());
        assert!(find_creature_by_tag(&r3, TAG_NEMESIS_SABOT).is_some());
        assert_eq!(ensure_module_hooks(&mut r3), 0, "spawning must be strictly idempotent");

        // Pre-siege 201tel/202tel after Act I Atris resolution also syncs PR_PAL_SIEGE_A/B cleanly
        // and G0-T0 reckoning dialogue builds cleanly across every convergence tier.
        let (mut r_pre, pc_pre) = test_runner("202tel", 16, 50);
        set_global(&mut r_pre, GLOBAL_CIT_TSF_OPEN, 1);
        set_global(&mut r_pre, GLOBAL_RES_EXEC_A, 0b0000_0101);
        set_global(&mut r_pre, GLOBAL_RES_EXEC_B, 0b0000_0010);
        let _ = run_custom_dialogue_script(&mut r_pre, S_A_ATRIS_PU, pc_pre);
        let _ = ensure_module_hooks(&mut r_pre);
        assert_ne!(get_global(&r_pre.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_SIEGE_MARSHALED, 0);
        assert_ne!(get_global(&r_pre.server, GLOBAL_PAL_SIEGE_B) & SIEGE_B_TSF_HANGAR_SCRAM, 0);
        assert!(build_goto_reckoning_dlg(&c1).ok && build_goto_reckoning_dlg(&c2).ok && build_goto_reckoning_dlg(&c3).ok);
    }

    #[test]
    fn act2_and_act3_spawners_ground_on_real_retail_walkmeshes_and_open_dialogues() {
        let candidates = [
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        ];
        let Some(game_dir) = candidates
            .iter()
            .map(std::path::Path::new)
            .find(|p| p.join("chitin.key").is_file())
        else {
            return;
        };

        let load_real_walkmesh = |module: &str| -> tsl_walkmesh::Area {
            let mut rm = tsl_resman::ResMan::new(game_dir);
            rm.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
            let mod_path = game_dir.join("Modules").join(format!("{module}.mod"));
            if mod_path.is_file() {
                rm.add(&format!("MODULES:{module}"), tsl_resman::Kind::Encapsulated, 2)
                    .expect("mod");
            }
            let rim_path = game_dir.join("Modules").join(format!("{module}.rim"));
            if rim_path.is_file() {
                rm.add(&format!("MODULES:{module}"), tsl_resman::Kind::Image, 0)
                    .expect("rim");
            }
            let lyt_bytes = rm
                .read(module, tsl_formats::ResType::from_extension("lyt").unwrap())
                .expect("lyt read")
                .expect("lyt present");
            let lyt = tsl_formats::lyt::Layout::parse(&lyt_bytes).expect("lyt parse");
            let sm_bytes = rm
                .read("surfacemat", tsl_formats::ResType::from_extension("2da").unwrap())
                .expect("2da")
                .expect("surfacemat");
            let sm = tsl_formats::twoda::TwoDA::parse(&sm_bytes).expect("twoda");
            let mats = tsl_walkmesh::SurfaceMaterials::from_2da(&sm);
            let wok_rt = tsl_formats::ResType::from_extension("wok").unwrap();
            tsl_walkmesh::Area::new(&lyt, mats, |room| {
                Ok(rm
                    .read(room.as_str(), wok_rt)
                    .ok()
                    .flatten()
                    .and_then(|b| tsl_formats::bwm::Walkmesh::parse(&b).ok()))
            })
            .expect("walkmesh")
        };

        // 1. Verify `221tel` Siege Command spawns (Console + Liaison + Nemesis Saboteur) on real `.wok`
        let (mut r221, _) = test_runner("221tel", 16, 50);
        r221.server.area.as_mut().unwrap().walkmesh = load_real_walkmesh("221tel");
        set_rep(&mut r221, FactionId::Exchange, -60);
        assert_eq!(ensure_module_hooks(&mut r221), 3);

        for (label, pos) in [
            ("POS_221_SIEGE_TERM", POS_221_SIEGE_TERM),
            ("POS_221_SIEGE_COORD", POS_221_SIEGE_COORD),
            ("POS_221_NEMESIS_SABOT", POS_221_NEMESIS_SABOT),
        ] {
            let wm = &r221.server.area.as_ref().unwrap().walkmesh;
            assert_eq!(wm.position_walkable(pos), Ok(true), "{label} must be walkable on retail 221tel.wok");
            let (wz, _) = wm.compute_height(pos, false, None).expect("wok height");
            assert!((pos[2] - wz).abs() < 0.06, "{label} z mismatch: {} vs {wz}", pos[2]);
        }

        // Verify clicking the tactical console opens `pr_pal_brief` cleanly, and verify
        // placeable completeness (`template`, `made`, `place_placeable`).
        let term_id = find_placeable_by_tag(&r221, TAG_SIEGE_TERM).unwrap();
        assert!(
            r221.server
                .made
                .contains(&(tsl_nwscript::commands::kind::PLACEABLE, term_id)),
            "spawn_palindrome_placeable must register in server.made"
        );
        if let Some(Thing::Placeable(p)) = r221.server.area.as_ref().unwrap().get(ObjectId(term_id)) {
            assert_eq!(p.template, resref16("plc_comppnl_b"));
        } else {
            panic!("TAG_SIEGE_TERM must be a Placeable");
        }
        assert!(run_custom_object_script(&mut r221, S_OBJ_BRIEF_USE, term_id));
        assert!(r221.server.dialogue.owned(term_id).is_some());

        // 2. Verify `851nih` Clan Ordo Assault Vanguard spawns cleanly on real `851nih.wok` when PR_REP_MAND >= +30
        //    AND stays well clear (>= 2.5 m) of the `851nih` IFO player spawn point [-4.509, 74.705]!
        let dx = POS_851_CLAN_ORDO_VET[0] - (-4.509);
        let dy = POS_851_CLAN_ORDO_VET[1] - 74.705;
        assert!(
            (dx * dx + dy * dy).sqrt() >= 2.5,
            "POS_851_CLAN_ORDO_VET must stay clear of 851nih player IFO spawn"
        );
        let (mut r851, _) = test_runner("851nih", 16, 50);
        r851.server.area.as_mut().unwrap().walkmesh = load_real_walkmesh("851nih");
        set_rep(&mut r851, FactionId::Mandalorians, 35);
        assert_eq!(ensure_module_hooks(&mut r851), 1);
        let wm851 = &r851.server.area.as_ref().unwrap().walkmesh;
        assert_eq!(
            wm851.position_walkable(POS_851_CLAN_ORDO_VET),
            Ok(true),
            "POS_851_CLAN_ORDO_VET must be walkable on 851nih.wok"
        );
        let (wz851, _) = wm851.compute_height(POS_851_CLAN_ORDO_VET, false, None).expect("851nih wok height");
        assert!((POS_851_CLAN_ORDO_VET[2] - wz851).abs() < 0.06, "851nih z mismatch: {wz851}");

        // 3. Regression test for #57 defect 1: 221tel/habat.dlg chains cleanly into E05 (zero link bleed!)
        //    AND S_A_HABAT_PU / S_A_HABAT_DS are strictly one-time via CHOICE_BIT_221_HABAT_SIEGE.
        let hab = patch_dialogue_if_needed("habat", &synthetic_dlg("habat", 11, 11)).unwrap();
        let injected_hab_replies: Vec<&Node> = hab.entries[4]
            .links
            .iter()
            .skip(1)
            .map(|l| &hab.replies[l.index as usize])
            .collect();
        assert_eq!(injected_hab_replies.len(), 2);
        for r in injected_hab_replies {
            let npc_e = &hab.entries[r.links[0].index as usize];
            let cont_r = &hab.replies[npc_e.links[0].index as usize];
            assert_eq!(cont_r.links[0].index, 5, "habat siege rally must chain into E05, never loop E04");
        }
        // Also verify multi-reply snapshot isolation on atrend2 E09 (no sibling injected link bleed!)
        let atr2_base = synthetic_dlg("atrend2", 22, 24);
        let orig_r_count = atr2_base.replies.len() as u32;
        let atr2 = patch_dialogue_if_needed("atrend2", &atr2_base).unwrap();
        for l in &atr2.entries[9].links {
            if l.index >= orig_r_count {
                let r_open = &atr2.replies[l.index as usize];
                let e1 = &atr2.entries[r_open.links[0].index as usize];
                let r_press = &atr2.replies[e1.links[0].index as usize];
                let e2 = &atr2.entries[r_press.links[0].index as usize];
                for final_l in &e2.links {
                    assert!(final_l.index < orig_r_count, "injected exchange must NOT leak sibling injected reply {}", final_l.index);
                }
            }
        }
        // Verify S_A_HABAT_PU / S_A_HABAT_DS one-time guard prevents alignment farming and preserves bits 0..=4!
        let (mut r_hab, pc_hab) = test_runner("221tel", 14, 50);
        set_global(&mut r_hab, GLOBAL_ALIGN_CHOICE_M, 0b0001_0001);
        assert_eq!(run_custom_dialogue_script(&mut r_hab, S_A_HABAT_PU, pc_hab), Some(None));
        assert_eq!(get_global(&r_hab.server, GLOBAL_UNDIVIDED_PTS), 1);
        assert_eq!(get_global(&r_hab.server, GLOBAL_ALIGN_CHOICE_M), 0b0011_0001);
        // Re-firing S_A_HABAT_PU or S_A_HABAT_DS must NOT farm extra Purple or Dark Side points!
        assert_eq!(run_custom_dialogue_script(&mut r_hab, S_A_HABAT_PU, pc_hab), Some(None));
        assert_eq!(run_custom_dialogue_script(&mut r_hab, S_A_HABAT_DS, pc_hab), Some(None));
        assert_eq!(get_global(&r_hab.server, GLOBAL_UNDIVIDED_PTS), 1);
        assert_eq!(r_hab.creature_of(pc_hab).unwrap().data.stats.good_evil, 50);

        let mand_id = find_creature_by_tag(&r851, TAG_CLAN_ORDO_VET).unwrap();
        assert!(run_custom_object_script(&mut r851, S_OBJ_MAND_TALK, mand_id));
        assert!(r851.server.dialogue.owned(mand_id).is_some());
    }

    #[test]
    fn siege_console_opens_live_goto_strategic_channel_when_unlocked() {
        let (mut r, pc) = test_runner("221tel", 16, 50);
        // 1. Pre-unlock: G0-T0 channel conditional MUST be hidden (`0`)!
        ensure_module_hooks(&mut r);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_SIEGE_GOTO, pc), Some(Some(0)));

        // 2. Unlock G0-T0 via canonical global -> conditional turns `1` and clicking R4 on
        //    `pr_pal_term` transitions cleanly from `pr_pal_brief` into live `pr_pal_goto`!
        set_global(&mut r, "351NAR_Ebon_Released", 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_C_SIEGE_GOTO, pc), Some(Some(1)));

        let term_id = find_placeable_by_tag(&r, TAG_SIEGE_TERM).expect("221tel pr_pal_term");
        assert!(run_custom_object_script(&mut r, S_OBJ_BRIEF_USE, term_id));
        assert_eq!(
            r.server.dialogue.owned(term_id).map(|d| d.resref.as_str()),
            Some(DLG_SIEGE_BRIEFING)
        );
        // Advance to replies on E0 of `pr_pal_brief`, then pick link index 3 -> R4 `[Open G0-T0 Strategic Channel]`
        let mut quiet = crate::script::Quiet;
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let picked = crate::dialogue::reply(&mut r, &mut quiet, term_id, crate::dialogue::PLAYER, 3);
        assert_ne!(picked, 0, "R4 Open G0-T0 Strategic Channel reply must succeed");

        // Verify `pr_pal_goto` is now the live running dialogue with gui_state == 1, AND verify
        // Rule 8 Escape safety: opening `pr_pal_goto` alone does NOT blindly grant PAL_BIT_RAVAGER_OPS
        // or PR_CYCLE_MASK_B bit 3 until the player commits a reply!
        let active_owner = crate::dialogue::running(&r).expect("pr_pal_goto must be running");
        let active_dlg = r.server.dialogue.owned(active_owner).expect("active dialog");
        assert_eq!(active_dlg.resref, DLG_GOTO_RECKONING);
        assert_eq!(r.server.dialogue.gui_state, 1);
        assert_eq!(get_global(&r.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_RAVAGER_OPS, 0);
        assert_eq!(get_global(&r.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_PALINDROME_RAVAGER, 0);

        // Complete `pr_pal_goto` through R2 ([Wisdom 16 / Intelligence 16] at link idx 1) -> E2 -> [Continue] (-1)
        // Because Atris (`PAL_BIT_ATRIS_*`) has NOT been resolved yet, PR_CYCLE_MASK_B bit 3 (`0x08`)
        // MUST stay 0 on pre-Ravager 221tel until all three gates (`atris && siege && ravager`) hold!
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let _ = crate::dialogue::reply(&mut r, &mut quiet, active_owner, crate::dialogue::PLAYER, 1);
        assert_ne!(get_global(&r.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_RAVAGER_OPS, 0);
        assert_eq!(
            get_global(&r.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_PALINDROME_RAVAGER,
            0,
            "221tel G0-T0 commit without Atris resolved MUST NOT prematurely set PR_CYCLE_MASK_B bit 3 (0x08)"
        );
        // Also verify pre-Ravager siege commits (`S_A_SIEGE_COMMIT` / `S_A_HABAT_PU`) with Atris resolved
        // but NO Ravager bit (`PAL_BIT_VISAS_ACK | PAL_BIT_RAVAGER_OPS`) STILL keep `0x08 == 0`!
        let (mut r_pre, pc_pre) = test_runner("221tel", 16, 50);
        let _ = run_custom_dialogue_script(&mut r_pre, S_A_ATRIS_PU, pc_pre);
        let _ = run_custom_dialogue_script(&mut r_pre, S_A_SIEGE_COMMIT, pc_pre);
        let _ = run_custom_dialogue_script(&mut r_pre, S_A_HABAT_PU, pc_pre);
        assert_eq!(
            get_global(&r_pre.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_PALINDROME_RAVAGER,
            0,
            "pre-Ravager 221tel siege commits MUST NOT set PR_CYCLE_MASK_B bit 3 (0x08) before Ravager"
        );
        // Once Ravager ops/Visas completes (`atris && siege && ravager`), bit 3 flips cleanly!
        let _ = run_custom_dialogue_script(&mut r_pre, S_A_MAND_WING, pc_pre);
        assert_eq!(
            get_global(&r_pre.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_PALINDROME_RAVAGER,
            CYCLE_B_BIT_PALINDROME_RAVAGER
        );
        let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let _ = crate::dialogue::reply_dialog(
            &mut r,
            &mut quiet,
            active_owner,
            crate::dialogue::PLAYER,
            -1,
            0,
            2,
            0,
        );
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None);
        assert_eq!(r.server.dialogue.gui_state, 0);
    }

    #[test]
    fn wave5_cycles_bridge_sets_atris_polar_bit_and_trayus_clangorous_rapture_escape_safely() {
        // 1. Act I Atris Return paired WIS 15/16 sets PR_CYCLE_MASK_A bit 2 (0x04) on commit only!
        let (mut r_atr, pc_atr) = test_runner("262tel", 12, 50);
        if let Some(Thing::Creature(c)) = r_atr
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_atr))
        {
            c.data.stats.abilities[3] = 16; // WIS 16
        }
        assert_eq!(run_custom_dialogue_script(&mut r_atr, S_C_ATRIS_WIS15, pc_atr), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_atr, S_C_ATRIS_WIS16, pc_atr), Some(Some(1)));
        assert_eq!(get_global(&r_atr.server, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(run_custom_dialogue_script(&mut r_atr, S_A_ATRIS_CYC, pc_atr), Some(None));
        assert_eq!(
            get_global(&r_atr.server, GLOBAL_CYCLE_MASK_A) & CYCLE_A_BIT_POLAR_CRUSADES,
            CYCLE_A_BIT_POLAR_CRUSADES
        );
        assert_eq!(run_custom_dialogue_script(&mut r_atr, S_C_ATRIS_WIS15, pc_atr), Some(Some(0)));

        // 2. Act III Trayus Core (`904kreia.dlg`): opening reply has empty script (Escape-safe),
        //    commit reply (`S_A_MAL_WIS17`) sets PAL_BIT_MALACHOR_MIRROR + PR_CYCLE_MASK_B bit 4 (0x10)!
        let k_base = synthetic_dlg("904kreia", 60, 60);
        let orig_r = k_base.replies.len();
        let k_patched = patch_dialogue_if_needed("904kreia", &k_base).unwrap();
        let wis_r_open = k_patched
            .replies
            .iter()
            .position(|r| {
                r.text.as_ref().is_some_and(|lt| {
                    lt.strings
                        .iter()
                        .any(|(_, b)| String::from_utf8_lossy(b).contains("Unknown Space is feeding on it"))
                })
            })
            .expect("904kreia must inject Wisdom 17 Unknown Space exchange");
        assert_eq!(k_patched.replies[wis_r_open].script, [0; 16], "opening reply must be Escape-safe");
        let e1 = k_patched.replies[wis_r_open].links[0].index as usize;
        let r_press = k_patched.entries[e1].links[0].index as usize;
        assert_eq!(k_patched.replies[r_press].script, res(S_A_MAL_WIS17));
        let e2 = k_patched.replies[r_press].links[0].index as usize;
        for l in &k_patched.entries[e2].links {
            assert!((l.index as usize) < orig_r, "904kreia WIS Beat 2 must not leak sibling replies");
        }
    }

    #[test]
    fn triumvirate_redemption_contracts_oppose_force_and_rules_12_13_hold() {
        // 1. Entry #91 #3 HARD CREATIVE HOLD asserted explicitly
        assert!(TRAYUS_CORE_KREIA_REDEMPTION_HOLD);

        // 2. Entry #91 #1: Nihilus Silent Final Crucible (mandatory combat, fights HARDER wordlessly,
        //    STRICTLY zero UI prompt and zero spoken exposition!)
        let (mut r_nih, pc_nih) = test_runner("852nih", 17, 50);
        if let Some(Thing::Creature(c)) = r_nih.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_nih)) {
            c.data.stats.abilities[3] = 16; // WIS 16
        }
        let pre = evaluate_nihilus_crucible(&r_nih);
        assert!(pre.combat_mandatory);
        assert!(!pre.redeemable_crucible_active);
        assert_eq!(pre.silent_escalation_tier, 0);
        assert!(!pre.show_ui_prompt && !pre.spoken_exposition);

        set_global(&mut r_nih, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        set_global(&mut r_nih, GLOBAL_PHIL_TIER, 2);
        set_global(&mut r_nih, GLOBAL_UNDIVIDED_PTS, 3);
        set_global(&mut r_nih, GLOBAL_TEL_PALINDROME, PAL_BIT_VISAS_ACK);
        set_global(&mut r_nih, "650DAN_Jedi_End", 1);
        let crucible = evaluate_nihilus_crucible(&r_nih);
        assert!(crucible.combat_mandatory, "Entry #90: boss combat MUST remain mandatory");
        assert!(crucible.redeemable_crucible_active);
        assert_eq!(crucible.silent_escalation_tier, 1, "Entry #91 #1: redeemed Nihilus fights HARDER");
        assert!(!crucible.show_ui_prompt, "Entry #91 #1: ZERO UI prompt for Nihilus crucible");
        assert!(!crucible.spoken_exposition, "Entry #91 #1: ZERO spoken exposition for Nihilus crucible");

        // 3. Entry #91 #2: Sion eroding-will redemption (mandatory combat, dies immediately on redemption)
        let sion = evaluate_sion_erosion(&r_nih);
        assert!(sion.combat_mandatory);
        assert!(sion.dies_immediately_on_redemption);
        assert!(sion.preserves_vanilla_tslrcm_erosion);
        assert!(sion.creed_erosion_ready);

        // 4. Read-only `PR_OPPOSE_FORCE` gate + strictly alignment-orthogonal `S_A_ATRIS_OPP` on Act I Atris Return
        for start_align in [95u16, 5u16] {
            let (mut r_opp, pc_opp) = test_runner("262tel", 10, start_align);
            assert_eq!(run_custom_dialogue_script(&mut r_opp, S_C_ATRIS_OPP, pc_opp), Some(Some(0)));
            // Without PR_OPPOSE_FORCE, S_A_ATRIS_OPP MUST be a strict no-op.
            assert_eq!(run_custom_dialogue_script(&mut r_opp, S_A_ATRIS_OPP, pc_opp), Some(None));
            assert_eq!(get_global(&r_opp.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED, 0);

            set_global(&mut r_opp, crate::torment_philosophy::GLOBAL_OPPOSE_FORCE, 1);
            assert_eq!(run_custom_dialogue_script(&mut r_opp, S_C_ATRIS_OPP, pc_opp), Some(Some(1)));
            assert_eq!(evaluate_forged_belief(&r_opp).creed, BeliefCreed::OpposeTheForce);
            assert_eq!(run_custom_dialogue_script(&mut r_opp, S_A_ATRIS_OPP, pc_opp), Some(None));
            assert_ne!(get_global(&r_opp.server, GLOBAL_TEL_PALINDROME) & PAL_BIT_ATRIS_DISMANTLED, 0);
            assert_ne!(get_global(&r_opp.server, GLOBAL_CYCLE_MASK_A) & CYCLE_A_BIT_POLAR_CRUSADES, 0);
            assert_eq!(
                r_opp.creature_of(pc_opp).unwrap().data.stats.good_evil,
                start_align,
                "S_A_ATRIS_OPP must NOT pull good_evil={start_align} toward center"
            );
            assert_eq!(
                get_global(&r_opp.server, GLOBAL_UNDIVIDED_PTS),
                0,
                "S_A_ATRIS_OPP must NOT mutate PR_UNDIVIDED_PTS"
            );
        }
        // Confirm `atrend2` E09 wires `S_C_ATRIS_OPP` strictly to alignment-orthogonal `S_A_ATRIS_OPP`.
        let at2_patched = patch_dialogue_if_needed("atrend2", &synthetic_dlg("atrend2", 12, 8)).unwrap();
        let opp_link = at2_patched.entries[9]
            .links
            .iter()
            .find(|l| l.active == res(S_C_ATRIS_OPP))
            .expect("atrend2 E09 must expose S_C_ATRIS_OPP");
        let r_opp_open = opp_link.index as usize;
        let e_opp_mid = at2_patched.replies[r_opp_open].links[0].index as usize;
        let r_opp_press = at2_patched.entries[e_opp_mid].links[0].index as usize;
        assert_eq!(
            at2_patched.replies[r_opp_press].script,
            res(S_A_ATRIS_OPP),
            "atrend2 E09 [Oppose the Force] commit MUST use S_A_ATRIS_OPP, never S_A_ATRIS_DISM"
        );

        // 5. Rule 12 (Anti-AI-Slop + NEVER announce the chiasmus/palindrome!) & Rule 13 (1-2 sentences)
        let banned_slop = [
            "palindrome",
            "chiasmus",
            "clangorous rapture",
            "symphony",
            "pendulum",
            "choir",
            "embalmed",
            "monument to ruin",
            "ivory vault",
            "quiet violet current",
            "shadow of annihilation",
        ];
        let conv = evaluate_palindrome_convergence(&r_nih);
        assert_eq!(conv.nihilus_crucible, crucible);
        assert_eq!(conv.sion_erosion, sion);
        assert!(
            !conv.tactical_briefing().to_ascii_lowercase().contains("crucible"),
            "Entry #91 #1: Nihilus Silent Crucible must NEVER surface in tactical briefing or UI"
        );
        let check_rule_12_13 = |label: &str, text: &str| {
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
            assert!(
                sentences <= 2,
                "Rule 13 > 2 sentences ({sentences}) in {label}: {text}"
            );
        };
        for (label, dlg) in [
            ("pr_pal_brief", build_siege_briefing_dlg(&conv)),
            ("pr_pal_mand", build_clan_ordo_wing_dlg(&conv)),
            ("pr_pal_goto", build_goto_reckoning_dlg(&conv)),
        ] {
            for (i, e) in dlg.entries.iter().enumerate() {
                let s = std::str::from_utf8(&e.text.as_ref().unwrap().strings[0].1).unwrap();
                check_rule_12_13(&format!("{label}.E{i}"), s);
            }
            for (i, rp) in dlg.replies.iter().enumerate() {
                let s = std::str::from_utf8(&rp.text.as_ref().unwrap().strings[0].1).unwrap();
                if !s.is_empty() {
                    check_rule_12_13(&format!("{label}.R{i}"), s);
                }
            }
        }
        for (name, ec, rc) in [
            ("atrend2", 22, 24),
            ("atrend3", 40, 40),
            ("grenn", 40, 40),
            ("habat", 11, 11),
            ("221mand", 5, 6),
            ("222mand", 10, 12),
            ("852visas", 4, 6),
            ("904kreia", 60, 60),
        ] {
            let patched = patch_dialogue_if_needed(name, &synthetic_dlg(name, ec, rc)).unwrap();
            for (i, e) in patched.entries.iter().skip(ec).enumerate() {
                let s = std::str::from_utf8(&e.text.as_ref().unwrap().strings[0].1).unwrap();
                check_rule_12_13(&format!("{name}.injE{i}"), s);
            }
            for (i, rp) in patched.replies.iter().skip(rc).enumerate() {
                let s = std::str::from_utf8(&rp.text.as_ref().unwrap().strings[0].1).unwrap();
                if !s.is_empty() {
                    check_rule_12_13(&format!("{name}.injR{i}"), s);
                }
            }
        }

        // 6. Rule 10 Wave 6 VO acting notes verified pure ASCII & anti-cloning compliant!
        assert!(!vo_acting_notes().is_empty());
        for note in vo_acting_notes() {
            assert!(note.resref.len() <= 16 && note.resref.is_ascii());
            assert!(note.acting_direction.len() >= 40 && note.acting_direction.is_ascii());
            assert!(note.text.is_ascii());
        }
    }

    #[test]
    fn real_retail_and_vanilla_phase6_dialogues_patch_cleanly_in_bounds() {
        let candidates = [
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        ];
        let Some(game_dir) = candidates
            .iter()
            .map(std::path::Path::new)
            .find(|p| p.join("chitin.key").is_file())
        else {
            return;
        };

        let cases: &[(&str, &str)] = &[
            ("262tel", "atrend2"),
            ("262tel", "atrend3"),
            ("221tel", "grenn"),
            ("221tel", "habat"),
            ("221tel", "221mand"),
            ("222tel", "222mand"),
            ("852nih", "852visas"),
            ("904mal", "904kreia"),
        ];

        // Test BOTH TSLRCM `.mod` AND Vanilla `_dlg.erf` for every single Phase 6 dialogue!
        for &(module, dlg_resref) in cases {
            for use_mod in [true, false] {
                let mut rm = tsl_resman::ResMan::new(game_dir);
                rm.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
                let archive = if use_mod {
                    let p = game_dir.join("Modules").join(format!("{module}.mod"));
                    if !p.is_file() {
                        continue;
                    }
                    format!("MODULES:{module}")
                } else {
                    let p = game_dir.join("Modules").join(format!("{module}_dlg.erf"));
                    if !p.is_file() {
                        continue;
                    }
                    format!("MODULES:{module}_dlg")
                };
                rm.add(&archive, tsl_resman::Kind::Encapsulated, 2).expect("archive");
                let bytes = rm
                    .read(dlg_resref, crate::dialogue::DLG)
                    .expect("read")
                    .unwrap_or_else(|| panic!("missing {archive}/{dlg_resref}"));
                let file = tsl_world::gff::File::new(&bytes).expect("gff");
                let mut no_voice = tsl_dialogue::NoAlienVoice;
                let vanilla = Dlg::load(&file, &res(dlg_resref), true, &mut no_voice);
                assert!(vanilla.ok, "{archive}/{dlg_resref} failed to load");

                let patched = patch_dialogue_if_needed(dlg_resref, &vanilla)
                    .unwrap_or_else(|| panic!("{archive}/{dlg_resref} failed to patch"));
                assert!(
                    patched.replies.len() > vanilla.replies.len(),
                    "{archive}/{dlg_resref} injected zero replies"
                );
                let patched_twice = patch_dialogue_if_needed(dlg_resref, &patched).unwrap();
                assert_eq!(patched.entries.len(), patched_twice.entries.len(), "{archive}/{dlg_resref} entry idempotency");
                assert_eq!(patched.replies.len(), patched_twice.replies.len(), "{archive}/{dlg_resref} reply idempotency");
                for e in patched.entries.iter().skip(vanilla.entries.len()) {
                    assert_eq!(e.sound, [0; 16], "{archive}/{dlg_resref} injected entry violated Rule 10 sound");
                    assert_eq!(e.sound_exists, 0);
                }
                for r in patched.replies.iter().skip(vanilla.replies.len()) {
                    assert_eq!(r.sound, [0; 16], "{archive}/{dlg_resref} injected reply violated Rule 10 sound");
                    assert_eq!(r.sound_exists, 0);
                }

                for (ei, e) in patched.entries.iter().enumerate() {
                    for l in &e.links {
                        assert!(
                            (l.index as usize) < patched.replies.len(),
                            "{archive}/{dlg_resref} E{ei} reply link {} out of bounds",
                            l.index
                        );
                    }
                }
                for (ri, r) in patched.replies.iter().enumerate() {
                    for l in &r.links {
                        assert!(
                            (l.index as usize) < patched.entries.len(),
                            "{archive}/{dlg_resref} R{ri} entry link {} out of bounds",
                            l.index
                        );
                    }
                }
            }
        }
    }
}
