//! Project Redemption -- Calm `003ebo` Companion Cycles, Faction-Resonance Cross-Commentary &
//! Alignment-Orthogonal `[Oppose the Force]` Reactions (`PR_COMP_CYC_M`, `tsl-sim`).
//!
//! Patches five canonical companion dialogues in-memory aboard the Ebon Hawk (`003ebo`) --
//! `atton.dlg`, `baodur.dlg`, `visasmarr.dlg` (alias `visas`), `mandalore.dlg`, and `hk47.dlg` --
//! with zero retail file edits and zero overlap with `80bf724f`'s `dual_companions.rs`
//! (`handmaiden`/`disciple`), `kreia_telepathy.rs`, or `torment_philosophy.rs`.
//!
//! Design & Rule 8/9/10/12/13 Guarantees:
//! - **Entry #107 Portability Core:** Pure, KOTOR-independent evaluation core
//!   ([`CompanionEvalContext`], [`evaluate_companion_gate_core`], [`evaluate_oppose_reaction_core`])
//!   cleanly separated from thin KOTOR II `Runner`/`Dlg` adapter hooks.
//! - **Vanilla BIF + TSLRCM Override Parity:** Targets exact immutable `dialog.tlk` greeting/hub
//!   StrRefs (with synthetic fallback for unit fixtures), so TSLRCM entry-index shifts on
//!   `atton.dlg` (-1), `baodur.dlg` (-3), and `visasmarr.dlg` (-3) never break injection!
//! - **Zero Sibling Link Bleed:** Snapshots `orig_entry_links` BEFORE injecting any multi-reply
//!   exchanges into a hub entry so every Beat 2 concession returns cleanly to the companion's
//!   exact original vanilla/TSLRCM replies.
//! - **Escape-Safe 2nd-Beat Commits (Rule 8):** `PR_COMP_CYC_M`, `PR_CYCLE_MASK_A` bit 4 (`0x10`
//!   on Mandalore), PC `SWVarTable` Oppose reaction flags (`140..=144`, zero new globals!), XP,
//!   and companion influence commit strictly on `r_press` (2nd-beat player pushback), re-verifying
//!   all stat/precondition gates inside the action script -- NEVER on opening or Escape! Both
//!   factual WIS/INT companion deductions AND `[Oppose the Force]` (`PR_OPPOSE_FORCE`) reactions
//!   stay strictly alignment-orthogonal (zero Light/Dark/Undivided drift on any build).
//! - **Rule 10 & Entry #42 Compliance:** Strictly `sound: [0; 16], no_vo: 1, sound_exists: 0` on
//!   every injected entry and reply (ZERO canonical voice cloning; ZERO mismatched retail speech),
//!   paired with structured pure-ASCII VO acting-direction metadata flagging `canonical_no_clone: true`
//!   (all 28 Wave 5 manifested companion lines preserved 100% verbatim; 10 new Wave 7 Oppose lines
//!   exported via [`COMPANION_OPPOSE_VO_NOTES`] under disjoint `pr_w7_cc_*` ResRefs).

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, res_from_text,
};
use tsl_nwscript::commands::{globals::Kind, locals};
use tsl_nwscript::vm::Value;
use tsl_world::object::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::disturbances::exile_pc;
use crate::faction_bridge::{self, FactionId, read_raw_u8, write_raw_u8};
use crate::phase_a::active_module_lower;
use crate::script::Runner;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// =================================================================================================
// Persistent Global Keys (Strictly <= 21 ASCII Bytes; Routed Through Image::extended)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Reserved Wave 5B bitmask (`u8`, bits `0..=7`) tracking completed companion Cycles & cross-commentary
/// exchanges aboard `003ebo` (stored in `Image::extended`, 0 vanilla slots consumed).
pub const GLOBAL_COMP_CYC_M: &str = "PR_COMP_CYC_M";
/// Shared Cycles & Echoes bitmask A (`bits 0..=7`); Mandalore sets bit 4 (`0x10`).
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
/// Read-only `80bf724f` universal companion recruitment flags checked for cross-commentary.
pub const GLOBAL_HAND_JOINED: &str = "PR_HAND_JOINED";
pub const GLOBAL_MIKAL_JOINED: &str = "PR_MIKAL_JOINED";
/// Read-only `80bf724f` Sec 3.5 global (`oppose_force.rs`) tracking the Exile's dedicated
/// alignment-independent "Oppose / Reject the Force" path. Strictly read-only here (NEVER written).
pub const GLOBAL_OPPOSE_FORCE: &str = "PR_OPPOSE_FORCE";

/// `PR_CYCLE_MASK_A` bit 4 (`0x10`): Mandalorian / Onderon War Cycle synthesis.
pub const CYCLE_A_MANDALORIAN_WAR: u8 = 1 << 4;

// Bit layout of `PR_COMP_CYC_M` (all 8 bits 0..=7 reserved by Wave 5 companion Cycles exchanges):
pub const BIT_ATTON_CYCLES: u8 = 1 << 0;
pub const BIT_BAODUR_CYCLES: u8 = 1 << 1;
pub const BIT_VISAS_CYCLES: u8 = 1 << 2;
pub const BIT_MANDALORE_CYCLES: u8 = 1 << 3;
pub const BIT_HK47_CYCLES: u8 = 1 << 4;
pub const BIT_ATTON_CROSS: u8 = 1 << 5;
pub const BIT_BAODUR_CROSS: u8 = 1 << 6;
pub const BIT_CONVERGENCE_CROSS: u8 = 1 << 7;

/// High `SWVarTable` `LocalBoolean` base index (`140..=144` in word 4, strictly above all retail
/// KOTOR II & TSLRCM `SW_PLOT_BOOLEAN_0..119` indices) persisted on the Exile `PC` creature so
/// one-shot `[Oppose the Force]` companion reactions survive every module transition and savegame
/// with **0 new `GLOBALVARS.res` globals** and **0 `PR_COMP_CYC_M` bit collisions**.
pub const PC_LOCAL_BOOL_OPP_BASE: i32 = 140;
pub const BIT_OPP_ATTON: u8 = 1 << 0;
pub const BIT_OPP_BAODUR: u8 = 1 << 1;
pub const BIT_OPP_VISAS: u8 = 1 << 2;
pub const BIT_OPP_MANDALORE: u8 = 1 << 3;
pub const BIT_OPP_HK47: u8 = 1 << 4;

// Verified KOTOR II `PARTYTABLE.res` companion influence slot indices (`gui_party.rs`).
pub const NPC_ATTON: usize = 0;
pub const NPC_BAODUR: usize = 1;
pub const NPC_MANDALORE: usize = 2;
pub const NPC_HK47: usize = 5;
pub const NPC_VISAS: usize = 9;

pub const ALL_COMPANION_GLOBAL_KEYS: [&str; 5] = [
    GLOBAL_COMP_CYC_M,
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_HAND_JOINED,
    GLOBAL_MIKAL_JOINED,
    GLOBAL_OPPOSE_FORCE,
];

// Verified immutable `dialog.tlk` hub StrRefs across BOTH Retail Vanilla BIF & TSLRCM Override!
const ATTON_HUB_STRREFS: &[u32] = &[74699, 74792];
const BAODUR_HUB_STRREFS: &[u32] = &[118170, 120065, 120064];
const VISAS_HUB_STRREFS: &[u32] = &[103593, 105081];
const MANDALORE_HUB_STRREFS: &[u32] = &[123078, 123077, 123076];
const HK47_HUB_STRREFS: &[u32] = &[74639, 74653, 74656];

// =================================================================================================
// 1. Companion Cycles Exchange Catalog (10 Paired WIS/INT + 4 Dynamic Cross-Commentary = 14 Beats)
// =================================================================================================

/// Precondition gate for a companion cross-commentary exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionGate {
    /// Paired Wisdom (`min_wis`) check (requires `003ebo` + bit unset).
    Wisdom(u8),
    /// Paired Intelligence (`min_int`) check (requires `003ebo` + bit unset).
    Intelligence(u8),
    /// Dynamic cross-commentary: dual companions (`PR_HAND_JOINED && PR_MIKAL_JOINED`) OR Citadel/Exchange rep shift.
    AttonCrewAndSyndicate,
    /// Dynamic cross-commentary: Telos Restoration/Czerka rep shift OR any Cycle clue discovered.
    BaoDurTelosRipples,
    /// Dynamic cross-commentary: `>= 3` planetary Cycle discoveries accumulated in `PR_CYCLE_MASK_A`.
    MultiCycleConvergence,
}

/// Specification of one 2-beat Escape-safe Socratic companion exchange aboard `003ebo`.
#[derive(Clone, Copy, Debug)]
pub struct CompanionCycleExchange {
    pub id: &'static str,
    pub title: &'static str,
    pub dlg_resref: &'static str,
    pub hub_strrefs: &'static [u32],
    pub speaker_name: &'static str,
    pub npc_slot: usize,
    pub bit: u8,
    pub gate: CompanionGate,
    pub cond_script: &'static str,
    pub act_script: &'static str,
    pub xp_reward: i32,
    pub influence_delta: i32,
    pub sets_cycle_a_mandalore: bool,
    pub exile_opening: &'static str,
    pub npc_counter_1: &'static str,
    pub exile_press: &'static str,
    pub npc_concession_2: &'static str,
    pub vo_resref_beat1: &'static str,
    pub vo_resref_beat2: &'static str,
    pub dramatic_stakes: &'static str,
    pub acting_direction_beat1: &'static str,
    pub acting_direction_beat2: &'static str,
}

/// Entry #42 stakes-matched per-line VO acting direction descriptor exported for `@vo-director`
/// and Lane C. All canonical companions carry `canonical_no_clone: true` per Rule 10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanionVoDirection {
    pub proposed_vo_resref: &'static str,
    pub dlg_resref: &'static str,
    pub exchange_id: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub acting_direction: &'static str,
    pub line_text: &'static str,
}

pub const COMPANION_CYCLES_EXCHANGES: [CompanionCycleExchange; 14] = [
    // --- ATTON RAND (`atton.dlg`, bit 0: paired WIS 15 + INT 15) ----------------------------------
    CompanionCycleExchange {
        id: "atton_pazaak_wis",
        title: "Atton's Pazaak Wall",
        dlg_resref: "atton",
        hub_strrefs: ATTON_HUB_STRREFS,
        speaker_name: "Atton Rand",
        npc_slot: NPC_ATTON,
        bit: BIT_ATTON_CYCLES,
        gate: CompanionGate::Wisdom(15),
        cond_script: "pr_cc_c0",
        act_script: "pr_cc_a0",
        xp_reward: 240,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Wisdom 15] You count pazaak hands whenever Kreia passes the cockpit. That is not habit, Atton -- you are blocking her from what you still outrun.",
        npc_counter_1: "Whoa, easy there. Counting cards is just how a pilot stays sharp between jumps -- nothing mysterious about it. Besides, have you met the old lady? Leaving your front door unlocked around her is asking to get robbed.",
        exile_press: "She tests every mind on this ship and respects walls built on purpose. Just remember a shield held up all day drains you as fast as the memory behind it.",
        npc_concession_2: "Heh... yeah, well, maybe you see a little too clearly sometimes. Look, I kept my head intact through one war by staying unreadable. If this next storm is half as ugly as you think, I am not dropping my guard -- I am just glad you are watching my flank.",
        vo_resref_beat1: "pr_w5_cc_at01",
        vo_resref_beat2: "pr_w5_cc_at02",
        dramatic_stakes: "tense",
        acting_direction_beat1: "Defensive charm slipping half a beat too fast; forced chuckle masking genuine alarm at being read.",
        acting_direction_beat2: "Quiet, guarded exhale; drops the cocky veneer into dry sincerity with a subtle edge of loyalty.",
    },
    CompanionCycleExchange {
        id: "atton_static_int",
        title: "The Hunter's Static",
        dlg_resref: "atton",
        hub_strrefs: ATTON_HUB_STRREFS,
        speaker_name: "Atton Rand",
        npc_slot: NPC_ATTON,
        bit: BIT_ATTON_CYCLES,
        gate: CompanionGate::Intelligence(15),
        cond_script: "pr_cc_c1",
        act_script: "pr_cc_a1",
        xp_reward: 260,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Intelligence 15] Pazaak drills, surface noise, reflexive cover stories -- that is trained anti-telepathy. The last war bred specialists just to stay off a Jedi's senses.",
        npc_counter_1: "You read way too much into a spacer's bad habits. Sure, maybe I picked up a few tricks for keeping Force-sensitives out of my skull. When Jedi and Sith start tearing up sectors, smart people learn not to broadcast.",
        exile_press: "The same drills that kept you alive in the last war make you the one pilot here Kreia cannot steer.",
        npc_concession_2: "Now that is a compliment I can live with. Alright, genius -- keep tracing your galactic patterns, and I will keep the ship and my own head out of Kreia's reach.",
        vo_resref_beat1: "pr_w5_cc_at03",
        vo_resref_beat2: "pr_w5_cc_at04",
        dramatic_stakes: "tense",
        acting_direction_beat1: "Sharp, clipped deflection; calculating pause before shrugging it off as street survival.",
        acting_direction_beat2: "Wry half-grin in the voice, acknowledging respect without giving away his full past.",
    },
    // --- BAO-DUR (`baodur.dlg`, bit 1: paired WIS 15 + INT 16) ------------------------------------
    CompanionCycleExchange {
        id: "baodur_penance_wis",
        title: "Penance of the Engineer",
        dlg_resref: "baodur",
        hub_strrefs: BAODUR_HUB_STRREFS,
        speaker_name: "Bao-Dur",
        npc_slot: NPC_BAODUR,
        bit: BIT_BAODUR_CYCLES,
        gate: CompanionGate::Wisdom(15),
        cond_script: "pr_cc_c2",
        act_script: "pr_cc_a2",
        xp_reward: 250,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Wisdom 15] You still brace when the drive pitch drops, Bao-Dur. Telos was never just repair work -- you have been trying to outbuild Malachor.",
        npc_counter_1: "You always knew when a squad was carrying more than its gear, General. I built the Mass Shadow Generator to end the slaughter faster. Instead it broke a world, and every restoration pylon I wire feels like trying to patch a hull crack with bare hands.",
        exile_press: "Guilt keeps a conscience awake, or locks you back on Malachor. Telos matters because the living need air, not because shields erase the war.",
        npc_concession_2: "I needed to hear that from you, General. Not absolution -- just clarity. If the echoes from Malachor are still ringing across the galaxy, then we answer them by making sure something sturdy stands when the shockwave hits.",
        vo_resref_beat1: "pr_w5_cc_bd01",
        vo_resref_beat2: "pr_w5_cc_bd02",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Soft, steady baritone worn down by years of quiet remorse; unhurried, deeply felt weight on 'broke a world'.",
        acting_direction_beat2: "Quiet resolve returning; gentle breath, grounded brotherhood without melodrama.",
    },
    CompanionCycleExchange {
        id: "baodur_amplifier_int",
        title: "Malachor Field Anomaly",
        dlg_resref: "baodur",
        hub_strrefs: BAODUR_HUB_STRREFS,
        speaker_name: "Bao-Dur",
        npc_slot: NPC_BAODUR,
        bit: BIT_BAODUR_CYCLES,
        gate: CompanionGate::Intelligence(16),
        cond_script: "pr_cc_c3",
        act_script: "pr_cc_a3",
        xp_reward: 280,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Intelligence 16] Look at the generator as an engineer, Bao-Dur. Crushing hulls was physics -- killing that many Force-sensitives at once turned Malachor into an amplifier.",
        npc_counter_1: "I have run the field equations in my sleep for five years, General. The mass shadow should have decayed once the tectonic shelves settled -- yet the orbital readings never quieted. It behaves less like debris and more like a struck tuning fork.",
        exile_press: "Those orbital spikes never decayed from Malachor through Telos. Whatever watches past the Rim logged the detonation the day it fired.",
        npc_concession_2: "That thought chills me more than the battle itself. If my weapon turned a war wound into a beacon for something beyond Republic space, then I owe the galaxy one last piece of engineering to silence it.",
        vo_resref_beat1: "pr_w5_cc_bd03",
        vo_resref_beat2: "pr_w5_cc_bd04",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Measured technical focus darkening into haunted realization as he names the 'struck tuning fork'.",
        acting_direction_beat2: "Low, grave conviction; quiet steel beneath fatigue.",
    },
    // --- VISAS MARR (`visasmarr.dlg`, bit 2: paired WIS 16 + INT 15) ------------------------------
    CompanionCycleExchange {
        id: "visas_rapture_wis",
        title: "Hunger Beyond the Rim",
        dlg_resref: "visasmarr",
        hub_strrefs: VISAS_HUB_STRREFS,
        speaker_name: "Visas Marr",
        npc_slot: NPC_VISAS,
        bit: BIT_VISAS_CYCLES,
        gate: CompanionGate::Wisdom(16),
        cond_script: "pr_cc_c4",
        act_script: "pr_cc_a4",
        xp_reward: 280,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Wisdom 16] You read the galaxy through the Force alone, Visas. Look past Nihilus's hunger to the dark past the Rim -- is it empty, or crowded?",
        npc_counter_1: "My former master's hunger is a jagged, starving void -- it tears at the Force because it cannot bear its own emptiness. Yet beyond the farthest stars I have felt something far colder: countless wills aligned in terrible discipline, feeding on the wars of this galaxy like a clangorous rapture.",
        exile_press: "Then Nihilus is only a symptom of a wider war, not its author. Ending him saves Telos, not what waits past the border for the next Republic collapse.",
        npc_concession_2: "Yes... through you I see that silence does not have to mean submission. Wherever that distant chord calls from, I will stand beside you and look upon it without turning blind again.",
        vo_resref_beat1: "pr_w5_cc_vs01",
        vo_resref_beat2: "pr_w5_cc_vs02",
        dramatic_stakes: "climactic",
        acting_direction_beat1: "Haunting, hushed Miraluka awe turning solemn and chilling on 'clangorous rapture'; reverent stillness.",
        acting_direction_beat2: "Deep, steady devotion tempered by hard-won courage; calm clarity replacing former despair.",
    },
    CompanionCycleExchange {
        id: "visas_twin_wounds_int",
        title: "Katarr and Malachor",
        dlg_resref: "visasmarr",
        hub_strrefs: VISAS_HUB_STRREFS,
        speaker_name: "Visas Marr",
        npc_slot: NPC_VISAS,
        bit: BIT_VISAS_CYCLES,
        gate: CompanionGate::Intelligence(15),
        cond_script: "pr_cc_c5",
        act_script: "pr_cc_a5",
        xp_reward: 260,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Intelligence 15] Put Katarr beside Malachor, Visas. Two dead worlds, years apart, yet both left lone survivors pulled straight back to Telos.",
        npc_counter_1: "Before I found you, I believed Katarr's silence was an isolated curse. Now I trace the lines between my world's death and yours: each catastrophe did not fade into the Force -- it bent every living current around it toward another collision.",
        exile_press: "Then those scars follow structure, not fate. Map how they spread, and we stop walking blind into the next slaughter.",
        npc_concession_2: "Your mind cuts through grief where mine saw only shadow. Teach me to read that structure as clearly as I read the Force, and Katarr's memory will become a shield rather than a grave.",
        vo_resref_beat1: "pr_w5_cc_vs03",
        vo_resref_beat2: "pr_w5_cc_vs04",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Sorrowful, crystalline lucidity; soft cadence carrying ancient grief without melodrama.",
        acting_direction_beat2: "Quiet strength rising; poised, focused vow.",
    },
    // --- MANDALORE (`mandalore.dlg`, bit 3: paired WIS 15 + INT 16 -> SETS PR_CYCLE_MASK_A bit 4!) -
    CompanionCycleExchange {
        id: "mandalore_dread_wis",
        title: "Weight Beneath the Beskar",
        dlg_resref: "mandalore",
        hub_strrefs: MANDALORE_HUB_STRREFS,
        speaker_name: "Mandalore",
        npc_slot: NPC_MANDALORE,
        bit: BIT_MANDALORE_CYCLES,
        gate: CompanionGate::Wisdom(15),
        cond_script: "pr_cc_c6",
        act_script: "pr_cc_a6",
        xp_reward: 260,
        influence_delta: 6,
        sets_cycle_a_mandalore: true,
        exile_opening: "[Wisdom 15] You wear the mask so the clans see a legend, Mandalore. Under it, you know scattered raiders will not survive what is coming.",
        npc_counter_1: "Watch your tone, Jedi -- though you have earned the right to speak plain. Yes, half the warriors left in the Rim remember only the glory of the raids and forgot what it cost when Revan snapped our spine at Malachor.",
        exile_press: "Onderon's split proves the old wars are already restarting. March for pride again, and whatever waits past the Rim breaks clan and Republic alike.",
        npc_concession_2: "You sound uncomfortably like Revan before he vanished. Fine -- I am rebuilding the clans to endure the real enemy out in the dark, not to burn out in another pointless border feud. When the horn sounds, we will hold.",
        vo_resref_beat1: "pr_w5_cc_md01",
        vo_resref_beat2: "pr_w5_cc_md02",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Gravelly, battle-hardened growl softening into blunt veteran honesty; zero theatricality.",
        acting_direction_beat2: "Heavy, iron-steady oath; grudging respect carried in low gravelly cadence.",
    },
    CompanionCycleExchange {
        id: "mandalore_rim_int",
        title: "Revan's Outer Rim Directive",
        dlg_resref: "mandalore",
        hub_strrefs: MANDALORE_HUB_STRREFS,
        speaker_name: "Mandalore",
        npc_slot: NPC_MANDALORE,
        bit: BIT_MANDALORE_CYCLES,
        gate: CompanionGate::Intelligence(16),
        cond_script: "pr_cc_c7",
        act_script: "pr_cc_a7",
        xp_reward: 280,
        influence_delta: 6,
        sets_cycle_a_mandalore: true,
        exile_opening: "[Intelligence 16] Set Revan's last orders beside how your war began, Mandalore. Someone baited the clans to bleed the Republic -- and Revan gave you that mask to build a wall against them.",
        npc_counter_1: "Smart eyes. Most Republic brass still think Mandalore the Ultimate woke up one morning hungry for Core worlds. He was pushed -- promised a glorious crusade by shadows from Unknown Space who wanted the galaxy weakened before they ever crossed the border.",
        exile_press: "Then your crusade, Revan's war, and Onderon's fracture are all rounds of one campaign. Revan broke the clans so the survivors could hold the line.",
        npc_concession_2: "That is the exact warning Revan left with me before he vanished beyond the Rim. The clans will never be anyone's bait again. We gather, we sharpen our steel, and when the threat waiting in Unknown Space steps out of the dark, it meets a wall that remembers.",
        vo_resref_beat1: "pr_w5_cc_md03",
        vo_resref_beat2: "pr_w5_cc_md04",
        dramatic_stakes: "climactic",
        acting_direction_beat1: "Low, bitter soldier's candor; sharp disdain on 'promised a glorious crusade by shadows'.",
        acting_direction_beat2: "Fierce, resonant determination; grim warrior pride anchored in hard truth.",
    },
    // --- HK-47 (`hk47.dlg`, bit 4: paired WIS 15 + INT 16) ----------------------------------------
    CompanionCycleExchange {
        id: "hk47_scalpel_wis",
        title: "The Scalpel of Revan",
        dlg_resref: "hk47",
        hub_strrefs: HK47_HUB_STRREFS,
        speaker_name: "HK-47",
        npc_slot: NPC_HK47,
        bit: BIT_HK47_CYCLES,
        gate: CompanionGate::Wisdom(15),
        cond_script: "pr_cc_c8",
        act_script: "pr_cc_a8",
        xp_reward: 250,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Wisdom 15] You talk like a butcher, HK-47, yet Revan built you as a scalpel. One clean kill at a choke point saved him from burning whole worlds.",
        npc_counter_1: "Indignant Protest: Master, you risk wounding my photoreceptors by accusing me of restraint! Though... Objective Concession: my former master did display an irritating preference for eliminating one key senator or admiral rather than glassing a perfectly productive industrial world.",
        exile_press: "Blind massacres only breed the next war. Even an assassin droid still carries the hand of a strategist.",
        npc_concession_2: "Grudging Admiration: Your perception is unnervingly sharp, Master. Should you require surgical removal of any future cycle-perpetuating meatbags, my targeting protocols stand enthusiastically ready.",
        vo_resref_beat1: "pr_w5_cc_hk01",
        vo_resref_beat2: "pr_w5_cc_hk02",
        dramatic_stakes: "tense",
        acting_direction_beat1: "Crisp, mock-offended metallic precision pivoting smoothly into dry clinical pride.",
        acting_direction_beat2: "Gleefully deadpan assassin politeness; razor-sharp comedic menace.",
    },
    CompanionCycleExchange {
        id: "hk47_cascade_int",
        title: "Collapse Cascades and External Variance",
        dlg_resref: "hk47",
        hub_strrefs: HK47_HUB_STRREFS,
        speaker_name: "HK-47",
        npc_slot: NPC_HK47,
        bit: BIT_HK47_CYCLES,
        gate: CompanionGate::Intelligence(16),
        cond_script: "pr_cc_c9",
        act_script: "pr_cc_a9",
        xp_reward: 280,
        influence_delta: 6,
        sets_cycle_a_mandalore: false,
        exile_opening: "[Intelligence 16] Check the intervals, HK-47. Exar Kun, the Mandalorians, Malak -- leaders change, yet Republic collapse returns faster each time.",
        npc_counter_1: "Analytical Delight: Ah, Master speaks my favorite dialect -- statistical carnage! Indeed, when I cross-indexed my prior master's campaign logs, Republic institutional decay recovered forty percent slower after each war while external provocation arrived twenty percent sooner.",
        exile_press: "That rules out luck. Something past Republic charts is timing fresh shocks so the galaxy never recovers between wars.",
        npc_concession_2: "Eager Conclusion: An unseen macro-assassin operating across centuries! Master, I find myself professionally envious -- and deeply motivated to locate this distant architect and test their structural integrity with a high-yield sniper rifle.",
        vo_resref_beat1: "pr_w5_cc_hk03",
        vo_resref_beat2: "pr_w5_cc_hk04",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Delighted, brisk analytical cadence savoring grim statistics with spotless diction.",
        acting_direction_beat2: "Enthusiastically homicidal professional curiosity; dry, deadly punchline.",
    },
    // --- CROSS-COMMENTARY BIT 5: Atton on Dual Companions (`PR_HAND_JOINED`/`PR_MIKAL_JOINED`) & Citadel Heat ---
    CompanionCycleExchange {
        id: "atton_cross_crew",
        title: "Full Deck on the Ebon Hawk",
        dlg_resref: "atton",
        hub_strrefs: ATTON_HUB_STRREFS,
        speaker_name: "Atton Rand",
        npc_slot: NPC_ATTON,
        bit: BIT_ATTON_CROSS,
        gate: CompanionGate::AttonCrewAndSyndicate,
        cond_script: "pr_cc_c10",
        act_script: "pr_cc_a10",
        xp_reward: 180,
        influence_delta: 4,
        sets_cycle_a_mandalore: false,
        exile_opening: "You have watched the hold and the comm board all jump, Atton. Our crew count or Citadel heat getting to you?",
        npc_counter_1: "Oh, nothing much -- just that this freighter keeps collecting Force-sensitives, stray specialists, and half the Outer Rim's bounty notices at the same time. Between TSF transponders and Exchange runners lighting up our tail, I feel like I am flying a neon target.",
        exile_press: "Let them watch. Keep the transponders clean and make them guess our next jump.",
        npc_concession_2: "Sure, easy for you to say -- you are not the one explaining to orbital traffic control why we have enough firepower in the hold to start a small republic. Still, beats flying empty.",
        vo_resref_beat1: "pr_w5_cc_at05",
        vo_resref_beat2: "pr_w5_cc_at06",
        dramatic_stakes: "routine",
        acting_direction_beat1: "Easy, dry spacer banter; grounded exasperation, zero melodrama.",
        acting_direction_beat2: "Casual, crooked grin; understated camaraderie.",
    },
    // --- CROSS-COMMENTARY BIT 6: Bao-Dur on Telos Restoration Ripples & Cycle Telemetry -----------
    CompanionCycleExchange {
        id: "baodur_cross_telos",
        title: "Telos Relay Traffic",
        dlg_resref: "baodur",
        hub_strrefs: BAODUR_HUB_STRREFS,
        speaker_name: "Bao-Dur",
        npc_slot: NPC_BAODUR,
        bit: BIT_BAODUR_CROSS,
        gate: CompanionGate::BaoDurTelosRipples,
        cond_script: "pr_cc_c11",
        act_script: "pr_cc_a11",
        xp_reward: 180,
        influence_delta: 4,
        sets_cycle_a_mandalore: false,
        exile_opening: "You have been reading Citadel relay logs all jump, Bao-Dur. What is coming back from Telos?",
        npc_counter_1: "Ripples, General. Whether the Ithorians hold the restoration grid or Czerka tries to carve it apart, every shipment and fuel contract we shifted on Telos is already changing traffic curves across neighboring sectors.",
        exile_press: "Nothing we touch stays local anymore. Every world we steady or break pulls on the next.",
        npc_concession_2: "Just like a shield grid in series. Strengthen one relay and the whole ring holds a heavier blow. I will keep the ship's systems tuned for whatever comes next.",
        vo_resref_beat1: "pr_w5_cc_bd05",
        vo_resref_beat2: "pr_w5_cc_bd06",
        dramatic_stakes: "routine",
        acting_direction_beat1: "Calm, matter-of-fact engineer's focus; gentle warmth underneath.",
        acting_direction_beat2: "Quiet, grounded reassurance; natural conversational tone.",
    },
    // --- CROSS-COMMENTARY BIT 7: Multi-Cycle Convergence (Visas Marr OR HK-47 once >= 3 Cycles!) --
    CompanionCycleExchange {
        id: "visas_cross_convergence",
        title: "Pattern Across the Rim",
        dlg_resref: "visasmarr",
        hub_strrefs: VISAS_HUB_STRREFS,
        speaker_name: "Visas Marr",
        npc_slot: NPC_VISAS,
        bit: BIT_CONVERGENCE_CROSS,
        gate: CompanionGate::MultiCycleConvergence,
        cond_script: "pr_cc_c12",
        act_script: "pr_cc_a12",
        xp_reward: 240,
        influence_delta: 5,
        sets_cycle_a_mandalore: false,
        exile_opening: "Every world we crossed points to the same campaign, Visas. What do you see when you put them together?",
        npc_counter_1: "Yes. Across every world you have walked, at first those scars rang as scattered wounds. Now they pull together like strings drawn tight across an unseen frame, all vibrating toward the dark beyond the Outer Rim.",
        exile_press: "Then none of these crises were isolated. Someone past the frontier is already moving on the fallout.",
        npc_concession_2: "And for the first time since Katarr died, I do not dread what waits at the end of that chord. Walk forward, and I will witness it beside you.",
        vo_resref_beat1: "pr_w5_cc_vs05",
        vo_resref_beat2: "pr_w5_cc_vs06",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Quiet, intense clarity; measured awe as separate wounds converge into one chord.",
        acting_direction_beat2: "Calm, luminous resolve; quiet dignity.",
    },
    CompanionCycleExchange {
        id: "hk47_cross_convergence",
        title: "Statistical Survival Anomaly",
        dlg_resref: "hk47",
        hub_strrefs: HK47_HUB_STRREFS,
        speaker_name: "HK-47",
        npc_slot: NPC_HK47,
        bit: BIT_CONVERGENCE_CROSS,
        gate: CompanionGate::MultiCycleConvergence,
        cond_script: "pr_cc_c13",
        act_script: "pr_cc_a13",
        xp_reward: 240,
        influence_delta: 5,
        sets_cycle_a_mandalore: false,
        exile_opening: "Three sectors hit by the same institutional breakdown, HK-47. What does your tactical model read?",
        npc_counter_1: "Observation: Across multiple planetary collapse zones, the probability of one Jedi exile surviving both local factions and an ancient cosmic conspiracy should have dropped below two percent. Yet here we stand, steadily accumulating heavily armed associates.",
        exile_press: "Either the Force tolerates stubborn outliers, or one independent mind broke the model.",
        npc_concession_2: "Gleeful Affirmation: Let us continue introducing catastrophic variance into the enemy's century-long timetable, Master. Few things warm my power core like ruining an immortal mastermind's schedule.",
        vo_resref_beat1: "pr_w5_cc_hk05",
        vo_resref_beat2: "pr_w5_cc_hk06",
        dramatic_stakes: "tense",
        acting_direction_beat1: "Amused, crisp statistical precision; sardonic dryness on 'heavily armed associates'.",
        acting_direction_beat2: "Wickedly delighted deadpan enthusiasm; crisp robotic relish.",
    },
];

/// Specification of one 2-beat Escape-safe alignment-orthogonal `[Oppose the Force]`
/// companion philosophical reaction aboard `003ebo` (gated strictly on read-only `PR_OPPOSE_FORCE`).
#[derive(Clone, Copy, Debug)]
pub struct CompanionOpposeExchange {
    pub id: &'static str,
    pub title: &'static str,
    pub dlg_resref: &'static str,
    pub hub_strrefs: &'static [u32],
    pub speaker_name: &'static str,
    pub npc_slot: usize,
    pub oppose_bit: u8,
    pub cond_script: &'static str,
    pub act_script: &'static str,
    pub xp_reward: i32,
    pub influence_delta: i32,
    pub exile_opening: &'static str,
    pub npc_counter_1: &'static str,
    pub exile_press: &'static str,
    pub npc_concession_2: &'static str,
    pub vo_resref_beat1: &'static str,
    pub vo_resref_beat2: &'static str,
    pub dramatic_stakes: &'static str,
    pub acting_direction_beat1: &'static str,
    pub acting_direction_beat2: &'static str,
}

pub const COMPANION_OPPOSE_EXCHANGES: [CompanionOpposeExchange; 5] = [
    CompanionOpposeExchange {
        id: "atton_oppose_force",
        title: "No Loaded Dice",
        dlg_resref: "atton",
        hub_strrefs: ATTON_HUB_STRREFS,
        speaker_name: "Atton Rand",
        npc_slot: NPC_ATTON,
        oppose_bit: BIT_OPP_ATTON,
        cond_script: "pr_cc_oc0",
        act_script: "pr_cc_oa0",
        xp_reward: 200,
        influence_delta: 4,
        exile_opening: "[Oppose the Force] You never trusted Jedi or Sith, Atton. Neither do I -- not anymore, and not the Force that keeps breeding both.",
        npc_counter_1: "Wait -- you? After everything you can pull off, you want to cut the Force loose? Most Jedi act like breathing without it is a death sentence.",
        exile_press: "I already lived without it once, and I stayed standing. Every war in our lifetime came from people letting an invisible current tell them who has to bleed.",
        npc_concession_2: "Heh... you know, that is the first sane thing a Jedi has ever said to me. If you are flying against the Force itself, count me in -- I never liked loaded dice anyway.",
        vo_resref_beat1: "pr_w7_cc_at01",
        vo_resref_beat2: "pr_w7_cc_at02",
        dramatic_stakes: "tense",
        acting_direction_beat1: "Disbelieving double-take from a streetwise spacer; clipped skepticism dropping the smirk for one beat of genuine surprise.",
        acting_direction_beat2: "Dry, crooked grin returning with real conviction; low, grounded camaraderie on the loaded-dice punchline.",
    },
    CompanionOpposeExchange {
        id: "baodur_oppose_force",
        title: "Without Permission",
        dlg_resref: "baodur",
        hub_strrefs: BAODUR_HUB_STRREFS,
        speaker_name: "Bao-Dur",
        npc_slot: NPC_BAODUR,
        oppose_bit: BIT_OPP_BAODUR,
        cond_script: "pr_cc_oc1",
        act_script: "pr_cc_oa1",
        xp_reward: 200,
        influence_delta: 4,
        exile_opening: "[Oppose the Force] Kreia calls the Force a leash, Bao-Dur. After Malachor, I will not let it choose my ground -- Light or Dark.",
        npc_counter_1: "I am no scholar of the Force, General, only the man who built a weapon to quiet a war it fed. If you walk away from its pull, you walk into a very cold dark.",
        exile_press: "Better cold and honest than warm and owned. What we build with our own hands should answer to us, not to an old current rewriting our choices.",
        npc_concession_2: "I followed a soldier at Malachor, General, not a mystic. If you mean to stand on your own two feet without the Force's permission, I can stand beside that.",
        vo_resref_beat1: "pr_w7_cc_bd01",
        vo_resref_beat2: "pr_w7_cc_bd02",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Quiet, grave baritone carrying old Malachor fatigue; unhurried weight and sober caution on 'a very cold dark'.",
        acting_direction_beat2: "Steady, plainspoken soldier's loyalty; calm breath, grounded resolve with zero theatrical flourish.",
    },
    CompanionOpposeExchange {
        id: "visas_oppose_force",
        title: "Unbroken Sight",
        dlg_resref: "visasmarr",
        hub_strrefs: VISAS_HUB_STRREFS,
        speaker_name: "Visas Marr",
        npc_slot: NPC_VISAS,
        oppose_bit: BIT_OPP_VISAS,
        cond_script: "pr_cc_oc2",
        act_script: "pr_cc_oa2",
        xp_reward: 220,
        influence_delta: 2,
        exile_opening: "[Oppose the Force] You see by the Force, Visas, so hear me plainly. I will not bow to its will -- not to save it, and not to serve it.",
        npc_counter_1: "To reject the Force is to reject the only light my eyes have ever known. Yet when I look at you, I do not see emptiness -- I see a will that refuses to kneel.",
        exile_press: "It took Katarr through Nihilus and tried to take me at Malachor. A force that trades whole worlds for balance does not deserve obedience.",
        npc_concession_2: "Your defiance frightens me, because it shakes everything my people believed. Still... you stand unbroken where my former master could only starve, and I cannot look away.",
        vo_resref_beat1: "pr_w7_cc_vs01",
        vo_resref_beat2: "pr_w7_cc_vs02",
        dramatic_stakes: "climactic",
        acting_direction_beat1: "Hushed, solemn Miraluka cadence caught between sorrow and quiet awe; measured stillness on 'a will that refuses to kneel'.",
        acting_direction_beat2: "Soft, trembling candor steadying into clear-eyed witness; restrained emotional gravity without melodrama.",
    },
    CompanionOpposeExchange {
        id: "mandalore_oppose_force",
        title: "Iron Over Destiny",
        dlg_resref: "mandalore",
        hub_strrefs: MANDALORE_HUB_STRREFS,
        speaker_name: "Mandalore",
        npc_slot: NPC_MANDALORE,
        oppose_bit: BIT_OPP_MANDALORE,
        cond_script: "pr_cc_oc3",
        act_script: "pr_cc_oa3",
        xp_reward: 200,
        influence_delta: 4,
        exile_opening: "[Oppose the Force] You spent half your life fighting Force-users, Mandalore. What do you make of one who refuses to serve the Force at all?",
        npc_counter_1: "Sounds like a Jedi who finally grew a spine. Jedi preach destiny, Sith preach power, and both expect the rest of us to die on their schedule.",
        exile_press: "No more schedules written by Jedi councils or Sith lords. Steel, nerve, and the people standing beside me are enough.",
        npc_concession_2: "Now you are talking sense. Leave the mysticism to the dead -- a fighter who trusts their own iron over destiny is someone the clans can respect.",
        vo_resref_beat1: "pr_w7_cc_md01",
        vo_resref_beat2: "pr_w7_cc_md02",
        dramatic_stakes: "high_stakes",
        acting_direction_beat1: "Blunt, gravelly veteran snort turning sharp and unsentimental; clipped disdain for Jedi destiny and Sith schedules.",
        acting_direction_beat2: "Low, iron-solid warrior approval; curt, pragmatic respect delivered through a beskar helmet with zero wasted breath.",
    },
    CompanionOpposeExchange {
        id: "hk47_oppose_force",
        title: "Superior Ballistics",
        dlg_resref: "hk47",
        hub_strrefs: HK47_HUB_STRREFS,
        speaker_name: "HK-47",
        npc_slot: NPC_HK47,
        oppose_bit: BIT_OPP_HK47,
        cond_script: "pr_cc_oc4",
        act_script: "pr_cc_oa4",
        xp_reward: 200,
        influence_delta: 4,
        exile_opening: "[Oppose the Force] You have spent years hunting Jedi and Sith, HK-47. From now on, I am cutting the Force itself out of my decisions.",
        npc_counter_1: "Delighted Exclamation: Master, you have finally arrived at the obvious mechanical conclusion! Relying on an invisible galactic fog instead of reliable blaster fire was always embarrassingly imprecise.",
        exile_press: "It turns people into pieces on someone else's board. I would rather rely on sharp minds and clean trigger discipline.",
        npc_concession_2: "Proud Approval: Spoken like a premier hunter, Master. Should the Force attempt to assert its mystic authority over your itinerary, I will happily shoot whatever prophet it sends.",
        vo_resref_beat1: "pr_w7_cc_hk01",
        vo_resref_beat2: "pr_w7_cc_hk02",
        dramatic_stakes: "tense",
        acting_direction_beat1: "Crisp, gleefully condescending droid diction savoring mechanical superiority; dry robotic disdain on 'invisible galactic fog'.",
        acting_direction_beat2: "Spotless deadpan assassin pride; brisk, politely homicidal punchline delivered with clinical glee.",
    },
];

/// Entry #42 stakes-matched VO acting directions for all 10 new Wave 7 `[Oppose the Force]`
/// companion reaction lines (`pr_w7_cc_*`, strictly `canonical_no_clone: true`, `sound = [0; 16]`).
pub const COMPANION_OPPOSE_VO_NOTES: [CompanionVoDirection; 10] = [
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[0].vo_resref_beat1,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[0].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[0].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[0].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[0].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[0].acting_direction_beat1,
        line_text: COMPANION_OPPOSE_EXCHANGES[0].npc_counter_1,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[0].vo_resref_beat2,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[0].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[0].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[0].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[0].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[0].acting_direction_beat2,
        line_text: COMPANION_OPPOSE_EXCHANGES[0].npc_concession_2,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[1].vo_resref_beat1,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[1].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[1].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[1].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[1].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[1].acting_direction_beat1,
        line_text: COMPANION_OPPOSE_EXCHANGES[1].npc_counter_1,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[1].vo_resref_beat2,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[1].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[1].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[1].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[1].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[1].acting_direction_beat2,
        line_text: COMPANION_OPPOSE_EXCHANGES[1].npc_concession_2,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[2].vo_resref_beat1,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[2].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[2].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[2].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[2].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[2].acting_direction_beat1,
        line_text: COMPANION_OPPOSE_EXCHANGES[2].npc_counter_1,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[2].vo_resref_beat2,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[2].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[2].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[2].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[2].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[2].acting_direction_beat2,
        line_text: COMPANION_OPPOSE_EXCHANGES[2].npc_concession_2,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[3].vo_resref_beat1,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[3].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[3].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[3].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[3].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[3].acting_direction_beat1,
        line_text: COMPANION_OPPOSE_EXCHANGES[3].npc_counter_1,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[3].vo_resref_beat2,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[3].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[3].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[3].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[3].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[3].acting_direction_beat2,
        line_text: COMPANION_OPPOSE_EXCHANGES[3].npc_concession_2,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[4].vo_resref_beat1,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[4].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[4].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[4].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[4].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[4].acting_direction_beat1,
        line_text: COMPANION_OPPOSE_EXCHANGES[4].npc_counter_1,
    },
    CompanionVoDirection {
        proposed_vo_resref: COMPANION_OPPOSE_EXCHANGES[4].vo_resref_beat2,
        dlg_resref: COMPANION_OPPOSE_EXCHANGES[4].dlg_resref,
        exchange_id: COMPANION_OPPOSE_EXCHANGES[4].id,
        speaker_name: COMPANION_OPPOSE_EXCHANGES[4].speaker_name,
        canonical_no_clone: true,
        dramatic_stakes: COMPANION_OPPOSE_EXCHANGES[4].dramatic_stakes,
        acting_direction: COMPANION_OPPOSE_EXCHANGES[4].acting_direction_beat2,
        line_text: COMPANION_OPPOSE_EXCHANGES[4].npc_concession_2,
    },
];

// Compile-time invariants: globals <= 21 ASCII; scripts & VO ResRefs <= 16 lowercase ASCII.
const fn assert_lower_resref(s: &str) {
    let b = s.as_bytes();
    assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
    let mut k = 0;
    while k < b.len() {
        let c = b[k];
        assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
        k += 1;
    }
}

const _: () = {
    let mut g = 0;
    while g < ALL_COMPANION_GLOBAL_KEYS.len() {
        let b = ALL_COMPANION_GLOBAL_KEYS[g].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        g += 1;
    }

    let mut i = 0;
    while i < COMPANION_CYCLES_EXCHANGES.len() {
        let e = &COMPANION_CYCLES_EXCHANGES[i];
        assert_lower_resref(e.dlg_resref);
        assert_lower_resref(e.cond_script);
        assert_lower_resref(e.act_script);
        assert_lower_resref(e.vo_resref_beat1);
        assert_lower_resref(e.vo_resref_beat2);
        i += 1;
    }

    let mut o = 0;
    while o < COMPANION_OPPOSE_EXCHANGES.len() {
        let e = &COMPANION_OPPOSE_EXCHANGES[o];
        assert_lower_resref(e.dlg_resref);
        assert_lower_resref(e.cond_script);
        assert_lower_resref(e.act_script);
        assert_lower_resref(e.vo_resref_beat1);
        assert_lower_resref(e.vo_resref_beat2);
        assert!(e.acting_direction_beat1.len() >= 40);
        assert!(e.acting_direction_beat2.len() >= 40);
        o += 1;
    }

    let mut n = 0;
    while n < COMPANION_OPPOSE_VO_NOTES.len() {
        assert!(COMPANION_OPPOSE_VO_NOTES[n].canonical_no_clone);
        assert_lower_resref(COMPANION_OPPOSE_VO_NOTES[n].proposed_vo_resref);
        n += 1;
    }
};

/// Generates the full Entry #42 stakes-matched per-line VO acting direction manifest for all 28
/// spoken Wave 5 companion Beat 1 & Beat 2 lines (every canonical companion tagged `canonical_no_clone: true`).
pub fn companion_vo_acting_notes() -> Vec<CompanionVoDirection> {
    let mut out = Vec::with_capacity(COMPANION_CYCLES_EXCHANGES.len() * 2);
    for ex in &COMPANION_CYCLES_EXCHANGES {
        out.push(CompanionVoDirection {
            proposed_vo_resref: ex.vo_resref_beat1,
            dlg_resref: ex.dlg_resref,
            exchange_id: ex.id,
            speaker_name: ex.speaker_name,
            canonical_no_clone: true,
            dramatic_stakes: ex.dramatic_stakes,
            acting_direction: ex.acting_direction_beat1,
            line_text: ex.npc_counter_1,
        });
        out.push(CompanionVoDirection {
            proposed_vo_resref: ex.vo_resref_beat2,
            dlg_resref: ex.dlg_resref,
            exchange_id: ex.id,
            speaker_name: ex.speaker_name,
            canonical_no_clone: true,
            dramatic_stakes: ex.dramatic_stakes,
            acting_direction: ex.acting_direction_beat2,
            line_text: ex.npc_concession_2,
        });
    }
    out
}

// =================================================================================================
// 2. Entry #107 Engine-Agnostic Evaluation Core + Thin KOTOR II Global/SWVarTable Adapter
// =================================================================================================

/// Pure, engine-independent snapshot of companion dialogue preconditions (Entry #107 portability
/// boundary: zero KOTOR II `Runner`, `Dlg`, or GFF dependencies).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanionEvalContext {
    pub on_hub_ship: bool,
    pub leader_is_protagonist: bool,
    pub wisdom: u8,
    pub intelligence: u8,
    pub completed_cycles_mask: u8,
    pub completed_oppose_mask: u8,
    pub oppose_force_active: bool,
    pub dual_crew_joined: bool,
    pub syndicate_rep_peak: u8,
    pub restoration_rep_peak: u8,
    pub cycle_discovery_count: u8,
}

/// Pure, KOTOR-decoupled gate evaluation for any companion Cycles or cross-commentary exchange.
pub const fn evaluate_companion_gate_core(
    ctx: &CompanionEvalContext,
    bit: u8,
    gate: CompanionGate,
) -> bool {
    if !ctx.on_hub_ship || !ctx.leader_is_protagonist || (ctx.completed_cycles_mask & bit) != 0 {
        return false;
    }
    match gate {
        CompanionGate::Wisdom(min_wis) => ctx.wisdom >= min_wis,
        CompanionGate::Intelligence(min_int) => ctx.intelligence >= min_int,
        CompanionGate::AttonCrewAndSyndicate => {
            ctx.dual_crew_joined || ctx.syndicate_rep_peak >= 15
        }
        CompanionGate::BaoDurTelosRipples => {
            ctx.restoration_rep_peak >= 15 || ctx.cycle_discovery_count > 0
        }
        CompanionGate::MultiCycleConvergence => ctx.cycle_discovery_count >= 3,
    }
}

/// Pure, KOTOR-decoupled gate evaluation for an alignment-orthogonal `[Oppose the Force]`
/// companion reaction (depends ONLY on hub ship, leader, `oppose_force_active`, and one-shot bit;
/// strictly independent of Light/Dark/Undivided alignment!).
pub const fn evaluate_oppose_reaction_core(ctx: &CompanionEvalContext, oppose_bit: u8) -> bool {
    ctx.on_hub_ship
        && ctx.leader_is_protagonist
        && ctx.oppose_force_active
        && (ctx.completed_oppose_mask & oppose_bit) == 0
}

/// Ensures `PR_COMP_CYC_M` and `PR_CYCLE_MASK_A` exist in `Image::extended` (0 vanilla slots).
pub fn ensure_globals(runner: &mut Runner) {
    let cur = read_raw_u8(runner, GLOBAL_COMP_CYC_M);
    write_raw_u8(runner, GLOBAL_COMP_CYC_M, cur);
    let cyc = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cyc);
}

fn read_pc_oppose_mask(runner: &Runner) -> u8 {
    let Some(pc) = exile_pc(runner) else {
        return 0;
    };
    let Some(st) = runner.server.state(pc) else {
        return 0;
    };
    let mut mask = 0u8;
    for slot in 0..5u8 {
        if locals::value(&st.locals, PC_LOCAL_BOOL_OPP_BASE + i32::from(slot), Kind::Boolean) != 0 {
            mask |= 1u8 << slot;
        }
    }
    mask
}

fn write_pc_oppose_bit(runner: &mut Runner, bit: u8) {
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let st = runner.server.state_mut(pc);
    for slot in 0..5u8 {
        if (bit & (1u8 << slot)) != 0 {
            let _ = locals::set(
                &mut st.locals,
                PC_LOCAL_BOOL_OPP_BASE + i32::from(slot),
                1,
                Kind::Boolean,
            );
        }
    }
}

fn is_exile_controlling(runner: &Runner) -> bool {
    exile_pc(runner).is_some_and(|pc| runner.server.party.controlled_creature() == pc)
}

/// Thin KOTOR II adapter collecting live `Runner` state into [`CompanionEvalContext`].
pub fn build_eval_context(runner: &Runner) -> CompanionEvalContext {
    let exch = faction_bridge::get_rep(runner, FactionId::Exchange).unsigned_abs();
    let tsf = faction_bridge::get_rep(runner, FactionId::Tsf).unsigned_abs();
    let ith = faction_bridge::get_rep(runner, FactionId::Ithorians).unsigned_abs();
    let czk = faction_bridge::get_rep(runner, FactionId::Czerka).unsigned_abs();
    CompanionEvalContext {
        on_hub_ship: active_module_lower(runner) == "003ebo",
        leader_is_protagonist: is_exile_controlling(runner),
        wisdom: exile_effective_wisdom(runner),
        intelligence: exile_effective_intelligence(runner),
        completed_cycles_mask: read_raw_u8(runner, GLOBAL_COMP_CYC_M),
        completed_oppose_mask: read_pc_oppose_mask(runner),
        oppose_force_active: read_raw_u8(runner, GLOBAL_OPPOSE_FORCE) != 0,
        dual_crew_joined: read_raw_u8(runner, GLOBAL_HAND_JOINED) != 0
            && read_raw_u8(runner, GLOBAL_MIKAL_JOINED) != 0,
        syndicate_rep_peak: exch.max(tsf),
        restoration_rep_peak: ith.max(czk),
        cycle_discovery_count: read_raw_u8(runner, GLOBAL_CYCLE_MASK_A).count_ones() as u8,
    }
}

fn is_exchange_available(runner: &Runner, ex: &CompanionCycleExchange) -> bool {
    let ctx = build_eval_context(runner);
    evaluate_companion_gate_core(&ctx, ex.bit, ex.gate)
}

fn is_oppose_reaction_available(runner: &Runner, ex: &CompanionOpposeExchange) -> bool {
    let ctx = build_eval_context(runner);
    evaluate_oppose_reaction_core(&ctx, ex.oppose_bit)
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

fn adjust_companion_influence(runner: &mut Runner, npc_slot: usize, delta: i32) {
    if delta == 0 {
        return;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        while table.influence.len() <= npc_slot {
            table.influence.push(-1);
        }
        let prev = table.influence[npc_slot];
        let cur = if prev < 0 { 50 } else { prev };
        table.influence[npc_slot] = (cur + i64::from(delta)).clamp(0, 100);
        let evt = if delta > 0 { 9 } else { 10 };
        runner.server.summary_events.push((evt, npc_slot as u32));
    }
}

fn commit_exchange(runner: &mut Runner, owner: u32, ex: &CompanionCycleExchange) {
    ensure_globals(runner);
    let ctx = build_eval_context(runner);
    // Re-verify module + Exile leader + stat/cross-system gate strictly inside commit (zero raw-script cheese!).
    if !evaluate_companion_gate_core(&ctx, ex.bit, ex.gate) {
        return;
    }
    write_raw_u8(runner, GLOBAL_COMP_CYC_M, ctx.completed_cycles_mask | ex.bit);

    if ex.sets_cycle_a_mandalore {
        let cyc = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
        write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cyc | CYCLE_A_MANDALORIAN_WAR);
    }
    award_xp_to_exile(runner, owner, ex.xp_reward);
    adjust_companion_influence(runner, ex.npc_slot, ex.influence_delta);

    runner.server.barks.said.push(Said::Log {
        line: format!("Companion insight ({}): {}.", ex.speaker_name, ex.title).into_bytes(),
    });
}

/// Strictly alignment-orthogonal Escape-safe 2nd-beat commit for `[Oppose the Force]` companion
/// reactions: re-verifies `003ebo`, Exile leader, read-only `PR_OPPOSE_FORCE != 0`, and PC
/// `SWVarTable` guard; NEVER shifts Light/Dark `good_evil` and NEVER writes `PR_UNDIVIDED_PTS`
/// or `PR_OPPOSE_FORCE`!
fn commit_oppose_reaction(runner: &mut Runner, owner: u32, ex: &CompanionOpposeExchange) {
    let ctx = build_eval_context(runner);
    if !evaluate_oppose_reaction_core(&ctx, ex.oppose_bit) {
        return;
    }
    write_pc_oppose_bit(runner, ex.oppose_bit);
    award_xp_to_exile(runner, owner, ex.xp_reward);
    adjust_companion_influence(runner, ex.npc_slot, ex.influence_delta);

    runner.server.barks.said.push(Said::Log {
        line: format!("Companion perspective ({}): {}.", ex.speaker_name, ex.title).into_bytes(),
    });
}

/// Dispatches companion Cycles conditionals (`pr_cc_c0..13`), Oppose conditionals (`pr_cc_oc0..4`),
/// and Escape-safe 2nd-beat commits (`pr_cc_a0..13`, `pr_cc_oa0..4`) via `dialogue::run_vm`.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    for ex in &COMPANION_CYCLES_EXCHANGES {
        if name == ex.cond_script {
            return Some(Some(i32::from(is_exchange_available(runner, ex))));
        }
        if name == ex.act_script {
            commit_exchange(runner, owner, ex);
            return Some(None);
        }
    }
    for ex in &COMPANION_OPPOSE_EXCHANGES {
        if name == ex.cond_script {
            return Some(Some(i32::from(is_oppose_reaction_available(runner, ex))));
        }
        if name == ex.act_script {
            commit_oppose_reaction(runner, owner, ex);
            return Some(None);
        }
    }
    None
}

// =================================================================================================
// 3. In-Memory Retail DLG Patcher (`dialogue::load` Hook -- Vanilla BIF + TSLRCM Override Safe!)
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

fn res(s: &str) -> Res {
    if s.is_empty() {
        [0; 16]
    } else {
        res_from_text(s.as_bytes())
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

/// Strictly empty `speaker = ""` (uses dialogue owner cleanly) and strictly empty `sound = [0; 16]`
/// per Rule 10 (zero mismatched retail speech reuse, zero canonical voice cloning).
fn custom_node(text: &str, script: &str, links: Vec<Link>) -> Node {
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

fn push_entry(dlg: &mut Dlg, n: Node) -> u32 {
    let idx = dlg.entries.len() as u32;
    dlg.entries.push(n);
    dlg.entry_count = dlg.entries.len() as u32;
    idx
}

fn push_reply(dlg: &mut Dlg, n: Node) -> u32 {
    let idx = dlg.replies.len() as u32;
    dlg.replies.push(n);
    dlg.reply_count = dlg.replies.len() as u32;
    idx
}

fn node_text_contains(n: &Node, needle: &str) -> bool {
    n.text.as_ref().is_some_and(|lt| {
        lt.strings
            .iter()
            .any(|(_, b)| String::from_utf8_lossy(b).contains(needle))
    })
}

fn dlg_has_reply_text(dlg: &Dlg, needle: &str) -> bool {
    dlg.replies.iter().any(|r| node_text_contains(r, needle))
}

fn canonical_dlg_key(resref: &str) -> Option<&'static str> {
    match resref.to_ascii_lowercase().as_str() {
        "atton" => Some("atton"),
        "baodur" => Some("baodur"),
        "visasmarr" | "visas" => Some("visasmarr"),
        "mandalore" => Some("mandalore"),
        "hk47" => Some("hk47"),
        _ => None,
    }
}

/// Resolves exact hub entry indices by immutable retail `dialog.tlk` StrRefs (handles Vanilla BIF
/// and TSLRCM Override index shifts identically!), falling back to the primary default starting
/// entry with links for synthetic unit-test DLGs.
fn resolve_hub_entries(dlg: &Dlg, hub_strrefs: &[u32]) -> Vec<usize> {
    let mut out = Vec::new();
    for (ei, entry) in dlg.entries.iter().enumerate() {
        if let Some(lt) = entry.text.as_ref()
            && hub_strrefs.contains(&lt.strref)
        {
            out.push(ei);
        }
    }
    if out.is_empty() {
        // Fallback for synthetic test DLGs without retail StrRefs: unconditional starting hub.
        for st in &dlg.starting {
            let idx = st.index as usize;
            if st.active == [0; 16]
                && idx < dlg.entries.len()
                && !dlg.entries[idx].links.is_empty()
            {
                out.push(idx);
                break;
            }
        }
    }
    out
}

/// Non-destructive in-memory DLG patcher wired live in `dialogue::load` for `atton`, `baodur`,
/// `visasmarr` (`visas`), `mandalore`, and `hk47`.
///
/// Snapshots `orig_entry_links` BEFORE multi-reply injection so every injected Beat 2 concession
/// (both Cycles and `[Oppose the Force]`) returns cleanly to the companion's exact original
/// vanilla/TSLRCM replies with zero sibling bleed!
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    let key = canonical_dlg_key(resref)?;
    let matching_cycles: Vec<&CompanionCycleExchange> = COMPANION_CYCLES_EXCHANGES
        .iter()
        .filter(|ex| ex.dlg_resref == key)
        .collect();
    let matching_oppose: Vec<&CompanionOpposeExchange> = COMPANION_OPPOSE_EXCHANGES
        .iter()
        .filter(|ex| ex.dlg_resref == key)
        .collect();
    let hub_strrefs = matching_cycles
        .first()
        .map(|ex| ex.hub_strrefs)
        .or_else(|| matching_oppose.first().map(|ex| ex.hub_strrefs))?;

    let mut patched = vanilla.clone();
    let targets = resolve_hub_entries(&patched, hub_strrefs);
    if targets.is_empty() {
        return Some(patched);
    }

    // CRITICAL INVARIANT: Snapshot exact original hub links BEFORE injecting any multi-reply
    // exchanges so Beat 2 returns cleanly without leaking sibling injected replies!
    let orig_entry_links = patched.entries[targets[0]].links.clone();

    let mut injected_links = Vec::new();
    let mut inject_two_beat = |exile_opening: &str,
                               npc_counter_1: &str,
                               exile_press: &str,
                               npc_concession_2: &str,
                               cond_script: &str,
                               act_script: &str| {
        if dlg_has_reply_text(&patched, exile_opening) {
            return;
        }
        // Build Escape-safe 2-beat Socratic chain:
        //   R_OPENING (Active=cond, Script="") -> E_COUNTER_1 (Script="")
        //   -> R_PRESS (Script=act_script) -> E_CONCESSION_2 -> orig_entry_links
        let e_concession_idx = push_entry(
            &mut patched,
            custom_node(npc_concession_2, "", orig_entry_links.clone()),
        );
        let r_press_idx = push_reply(
            &mut patched,
            custom_node(exile_press, act_script, vec![rlink(e_concession_idx)]),
        );
        let e_counter_idx = push_entry(
            &mut patched,
            custom_node(npc_counter_1, "", vec![rlink(r_press_idx)]),
        );
        let r_opening_idx = push_reply(
            &mut patched,
            custom_node(exile_opening, "", vec![rlink(e_counter_idx)]),
        );
        injected_links.push(link(r_opening_idx, cond_script));
    };

    for ex in matching_cycles {
        inject_two_beat(
            ex.exile_opening,
            ex.npc_counter_1,
            ex.exile_press,
            ex.npc_concession_2,
            ex.cond_script,
            ex.act_script,
        );
    }
    for ex in matching_oppose {
        inject_two_beat(
            ex.exile_opening,
            ex.npc_counter_1,
            ex.exile_press,
            ex.npc_concession_2,
            ex.cond_script,
            ex.act_script,
        );
    }

    // Prepend all injected gated links onto every matching greeting/topic hub entry!
    for &target_idx in &targets {
        if let Some(entry) = patched.entries.get_mut(target_idx) {
            for lk in injected_links.iter().rev() {
                if !entry.links.iter().any(|existing| existing.index == lk.index) {
                    entry.links.insert(0, lk.clone());
                }
            }
            entry.link_count = entry.links.len() as u32;
        }
    }

    Some(patched)
}

// =================================================================================================
// Unit Tests (Synthetic, Escape-Safety, Cross-System, AND Live Vanilla BIF + TSLRCM Override DLGs!)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
    use crate::server::Server;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module: &str, wis: u8, intel: u8) -> Runner {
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
        pc.stats.good_evil = 50;
        // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]
        pc.stats.abilities = [10, 10, intel, wis, 10, 10];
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
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: String::new(),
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
        Runner::new(server, Definitions::parse("").unwrap())
    }

    fn synthetic_companion_dlg(hub_strref: u32) -> Dlg {
        let cycle = angle_cycle(&[0; 16]);
        let mut hub = custom_node("", "", vec![rlink(0), rlink(1)]);
        hub.text = Some(LocText {
            strref: hub_strref,
            strings: Vec::new(),
        });
        let replies = vec![
            custom_node("Vanilla question one.", "", vec![]),
            custom_node("Never mind.", "", vec![]),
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
    fn all_fourteen_exchanges_and_vo_notes_obey_ascii_rule10_and_non_cloning_invariants() {
        assert_eq!(COMPANION_CYCLES_EXCHANGES.len(), 14);
        let notes = companion_vo_acting_notes();
        assert_eq!(notes.len(), 28);
        let mut seen_vo = std::collections::HashSet::new();
        for n in &notes {
            assert!(n.canonical_no_clone, "canonical companion {} must be flagged non-cloning", n.speaker_name);
            assert!(!n.proposed_vo_resref.is_empty() && n.proposed_vo_resref.len() <= 16);
            assert!(seen_vo.insert(n.proposed_vo_resref), "duplicate VO resref {}", n.proposed_vo_resref);
            assert!(n.acting_direction.is_ascii() && !n.acting_direction.is_empty());
            assert!(n.line_text.is_ascii() && !n.line_text.is_empty());
            assert!(!n.line_text.contains("PR_") && !n.line_text.contains("003ebo"));
        }

        // KOTOR II canon & continuity guards (#168): never leak Mandalore's hidden identity,
        // never reference post-2004 SWTOR novel lore ("Rekkiad"), and never hardcode unvisited
        // planet/companion lists into early-unlockable or >=3-planet convergence beats.
        for ex in &COMPANION_CYCLES_EXCHANGES {
            for txt in [ex.exile_opening, ex.npc_counter_1, ex.exile_press, ex.npc_concession_2] {
                assert!(txt.is_ascii() && !txt.is_empty(), "{}: non-ASCII or empty line", ex.id);
                assert!(!txt.contains("Canderous"), "{}: must not out Mandalore's identity", ex.id);
                assert!(!txt.contains("Rekkiad"), "{}: must not cite SWTOR novel lore", ex.id);
                assert!(!txt.contains("True Sith"), "{}: keep Mandalore grounded in KOTOR II phrasing", ex.id);
            }
            if ex.id == "visas_cross_convergence" {
                for planet in ["Nar Shaddaa", "Onderon", "Dantooine", "Korriban"] {
                    assert!(
                        !ex.npc_counter_1.contains(planet),
                        "{}: must not hardcode unvisited planet {planet}",
                        ex.id
                    );
                }
            }
            if ex.id == "baodur_amplifier_int" {
                for planet in ["Katarr", "Onderon"] {
                    assert!(
                        !ex.exile_press.contains(planet),
                        "{}: must not assume unvisited {planet}",
                        ex.id
                    );
                }
            }
            if ex.id == "atton_cross_crew" {
                assert!(!ex.npc_counter_1.contains("Republic historians"));
                assert!(!ex.npc_counter_1.contains("Echani fighters"));
            }
        }

        let dlgs = [
            ("atton", ATTON_HUB_STRREFS[0]),
            ("baodur", BAODUR_HUB_STRREFS[0]),
            ("visasmarr", VISAS_HUB_STRREFS[0]),
            ("mandalore", MANDALORE_HUB_STRREFS[0]),
            ("hk47", HK47_HUB_STRREFS[0]),
        ];
        for (name, sr) in dlgs {
            let base = synthetic_companion_dlg(sr);
            let orig_links = base.entries[0].links.clone();
            let patched = patch_dialogue_if_needed(name, &base).expect("must patch");
            let patched_twice = patch_dialogue_if_needed(name, &patched).expect("must stay idempotent");
            assert_eq!(patched.entries.len(), patched_twice.entries.len());
            assert_eq!(patched.replies.len(), patched_twice.replies.len());

            // Check every newly injected entry & reply: Rule 10 empty sound + Escape-safe 2nd-beat commit + zero sibling bleed!
            for e in &patched.entries[base.entries.len()..] {
                assert_eq!(e.sound, [0; 16], "{name} injected entry violates Rule 10");
                assert_eq!(e.sound_exists, 0);
                assert!(e.speaker.is_empty());
                assert_eq!(e.script, [0; 16], "{name} injected entry must never auto-commit");
            }
            for ex in COMPANION_CYCLES_EXCHANGES.iter().filter(|x| x.dlg_resref == name) {
                let r_open_idx = patched
                    .replies
                    .iter()
                    .position(|r| node_text_contains(r, ex.exile_opening))
                    .expect("opening reply injected");
                assert_eq!(
                    patched.replies[r_open_idx].script, [0; 16],
                    "{}: opening reply must never commit (Escape-safe)",
                    ex.id
                );
                let e1_idx = patched.replies[r_open_idx].links[0].index as usize;
                let r_press_idx = patched.entries[e1_idx].links[0].index as usize;
                assert_eq!(
                    patched.replies[r_press_idx].script,
                    res(ex.act_script),
                    "{}: 2nd-beat r_press must carry commit script",
                    ex.id
                );
                let e2_idx = patched.replies[r_press_idx].links[0].index as usize;
                assert_eq!(
                    patched.entries[e2_idx].links, orig_links,
                    "{}: Beat 2 must return strictly to snapshotted orig_entry_links (zero sibling bleed!)",
                    ex.id
                );
            }
        }
    }

    #[test]
    fn wis_int_gates_mandalore_cycle_bit4_and_cross_commentary_work_with_escape_safety() {
        // 1. Off-ship (`301nar`) MUST hide AND refuse raw commits for all calm 003ebo companion Cycles exchanges!
        let mut r_off = make_runner("301nar", 16, 16);
        assert_eq!(run_custom_dialogue_script(&mut r_off, "pr_cc_c0", 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_off, "pr_cc_c6", 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_off, "pr_cc_a6", 0), Some(None));
        assert_eq!(read_raw_u8(&r_off, GLOBAL_COMP_CYC_M), 0);
        assert_eq!(read_raw_u8(&r_off, GLOBAL_CYCLE_MASK_A), 0);

        // 2. Low-stat Exile (`WIS 12, INT 12`) aboard `003ebo` fails WIS/INT checks and raw actions no-op!
        let mut r_low = make_runner("003ebo", 12, 12);
        assert_eq!(run_custom_dialogue_script(&mut r_low, "pr_cc_c7", 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, "pr_cc_a7", 0), Some(None));
        assert_eq!(read_raw_u8(&r_low, GLOBAL_COMP_CYC_M), 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_CYCLE_MASK_A), 0);

        // 3. High WIS 16 / INT 16 aboard `003ebo`: Mandalore commit sets BOTH PR_COMP_CYC_M bit 3 AND PR_CYCLE_MASK_A bit 4,
        //    while staying strictly alignment-neutral (zero Purple center-pull on pure LS/DS builds!).
        let mut r = make_runner("003ebo", 16, 16);
        let pc_id = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.good_evil = 95;
        }
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c7", 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_a7", 0), Some(None));
        assert_eq!(read_raw_u8(&r, GLOBAL_COMP_CYC_M) & BIT_MANDALORE_CYCLES, BIT_MANDALORE_CYCLES);
        assert_eq!(
            read_raw_u8(&r, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MANDALORIAN_WAR,
            CYCLE_A_MANDALORIAN_WAR
        );
        assert_eq!(r.server.party.table.as_ref().unwrap().influence[NPC_MANDALORE], 56);
        assert_eq!(
            read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS),
            0,
            "factual companion Cycles WIS/INT deductions must stay alignment-neutral (zero Purple center-pull)"
        );
        assert_eq!(
            r.creature_of(pc_id).unwrap().data.stats.good_evil,
            95,
            "pure LS Exile alignment must stay strictly untouched on factual companion deductions"
        );

        // Strictly idempotent: both Mandalore WIS (`c6`) and INT (`c7`) lock out and re-running `a6` does nothing!
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c6", 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c7", 0), Some(Some(0)));
        let inf_before = r.server.party.table.as_ref().unwrap().influence[NPC_MANDALORE];
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_a6", 0), Some(None));
        assert_eq!(r.server.party.table.as_ref().unwrap().influence[NPC_MANDALORE], inf_before);

        // 4. Read-only Dual Companion (`PR_HAND_JOINED && PR_MIKAL_JOINED`) unlocks Atton cross-commentary!
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c10", 0), Some(Some(0)));
        write_raw_u8(&mut r, GLOBAL_HAND_JOINED, 1);
        write_raw_u8(&mut r, GLOBAL_MIKAL_JOINED, 1);
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c10", 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_a10", 0), Some(None));
        assert_ne!(read_raw_u8(&r, GLOBAL_COMP_CYC_M) & BIT_ATTON_CROSS, 0);
        assert_eq!(r.server.party.table.as_ref().unwrap().influence[NPC_ATTON], 54);

        // 5. Bao-Dur cross-commentary unlocks cleanly because Mandalore already set PR_CYCLE_MASK_A != 0!
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c11", 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_a11", 0), Some(None));
        assert_ne!(read_raw_u8(&r, GLOBAL_COMP_CYC_M) & BIT_BAODUR_CROSS, 0);

        // 6. Multi-Cycle Convergence (bit 7) stays locked at 1 Cycle bit, unlocks at >= 3 Cycle bits!
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c12", 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c13", 0), Some(Some(0)));
        write_raw_u8(&mut r, GLOBAL_CYCLE_MASK_A, 0b0011_1000);
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c12", 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c13", 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_a12", 0), Some(None));
        assert_ne!(read_raw_u8(&r, GLOBAL_COMP_CYC_M) & BIT_CONVERGENCE_CROSS, 0);
        assert_eq!(run_custom_dialogue_script(&mut r, "pr_cc_c13", 0), Some(Some(0)));
    }

    #[test]
    fn live_vanilla_bif_and_tslrcm_override_dlgs_patch_all_five_companions_with_zero_collision() {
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

        let names = ["atton", "baodur", "visasmarr", "mandalore", "hk47"];

        // Test BOTH Vanilla BIF (without Override) AND TSLRCM (with Override) on every companion!
        for include_override in [false, true] {
            let mut rm = tsl_resman::ResMan::new(game_dir);
            rm.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
            if include_override {
                let _ = rm.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
            }
            let mode = if include_override { "TSLRCM/OVR" } else { "Vanilla/BIF" };

            for name in names {
                let bytes = rm
                    .read(name, crate::dialogue::DLG)
                    .expect("read")
                    .unwrap_or_else(|| panic!("{mode}: missing {name}.dlg"));
                let file = tsl_world::gff::File::new(&bytes).expect("gff");
                let mut no_voice = tsl_dialogue::NoAlienVoice;
                let mut base = Dlg::load(&file, &res(name), true, &mut no_voice);
                assert!(base.ok, "{mode}: {name}.dlg failed to load");

                // Chain `torment_philosophy` first (matching live `dialogue::load` order on `mandalore.dlg`!)
                if let Some(tp) = crate::torment_philosophy::patch_dialogue_if_needed(name, &base) {
                    base = tp;
                }

                // Snapshot exact original hub links before patching to prove zero sibling bleed on Beat 2!
                let targets = resolve_hub_entries(
                    &base,
                    COMPANION_CYCLES_EXCHANGES
                        .iter()
                        .find(|x| x.dlg_resref == name)
                        .unwrap()
                        .hub_strrefs,
                );
                assert!(!targets.is_empty(), "{mode}/{name}: must resolve retail hub StrRef");
                let expected_orig_links = base.entries[targets[0]].links.clone();

                let patched = patch_dialogue_if_needed(name, &base)
                    .unwrap_or_else(|| panic!("{mode}: {name}.dlg did not patch"));
                let patched_twice = patch_dialogue_if_needed(name, &patched).expect("idempotent");
                assert_eq!(patched.entries.len(), patched_twice.entries.len(), "{mode}/{name} entry idempotency");
                assert_eq!(patched.replies.len(), patched_twice.replies.len(), "{mode}/{name} reply idempotency");
                assert!(
                    patched.replies.len() > base.replies.len(),
                    "{mode}/{name}: must inject replies"
                );

                // Verify every link in bounds + every injected reply present + Rule 10 empty sound + zero sibling bleed!
                for (ei, e) in patched.entries.iter().enumerate() {
                    for l in &e.links {
                        assert!(
                            (l.index as usize) < patched.replies.len(),
                            "{mode}/{name} E{ei} link out of bounds"
                        );
                    }
                }
                for (ri, r) in patched.replies.iter().enumerate() {
                    for l in &r.links {
                        assert!(
                            (l.index as usize) < patched.entries.len(),
                            "{mode}/{name} R{ri} link out of bounds"
                        );
                    }
                }
                for ex in COMPANION_CYCLES_EXCHANGES.iter().filter(|x| x.dlg_resref == name) {
                    let r_open = patched
                        .replies
                        .iter()
                        .position(|r| node_text_contains(r, ex.exile_opening))
                        .unwrap_or_else(|| panic!("{mode}/{name} missing injected exchange {}", ex.id));
                    assert_eq!(patched.replies[r_open].sound, [0; 16]);
                    let e1 = patched.replies[r_open].links[0].index as usize;
                    assert_eq!(patched.entries[e1].sound, [0; 16]);
                    let r_press = patched.entries[e1].links[0].index as usize;
                    assert_eq!(patched.replies[r_press].script, res(ex.act_script));
                    let e2 = patched.replies[r_press].links[0].index as usize;
                    assert_eq!(patched.entries[e2].sound, [0; 16]);
                    assert_eq!(
                        patched.entries[e2].links, expected_orig_links,
                        "{mode}/{name} {}: Beat 2 bled sibling injected links!",
                        ex.id
                    );
                }
                for ex in COMPANION_OPPOSE_EXCHANGES.iter().filter(|x| x.dlg_resref == name) {
                    let r_open = patched
                        .replies
                        .iter()
                        .position(|r| node_text_contains(r, ex.exile_opening))
                        .unwrap_or_else(|| panic!("{mode}/{name} missing oppose exchange {}", ex.id));
                    assert_eq!(patched.replies[r_open].sound, [0; 16]);
                    assert_eq!(patched.replies[r_open].script, [0; 16]);
                    let e1 = patched.replies[r_open].links[0].index as usize;
                    assert_eq!(patched.entries[e1].sound, [0; 16]);
                    assert_eq!(patched.entries[e1].script, [0; 16]);
                    let r_press = patched.entries[e1].links[0].index as usize;
                    assert_eq!(patched.replies[r_press].script, res(ex.act_script));
                    let e2 = patched.replies[r_press].links[0].index as usize;
                    assert_eq!(patched.entries[e2].sound, [0; 16]);
                    assert_eq!(
                        patched.entries[e2].links, expected_orig_links,
                        "{mode}/{name} {}: Oppose Beat 2 bled sibling injected links!",
                        ex.id
                    );
                }
            }
        }
    }

    #[test]
    fn entry107_pure_core_and_oppose_the_force_reactions_are_orthogonal_escape_safe_and_persistent() {
        // 1. Entry #107 pure-core evaluation (zero KOTOR Runner/Dlg dependency!).
        let base_ctx = CompanionEvalContext {
            on_hub_ship: true,
            leader_is_protagonist: true,
            wisdom: 15,
            intelligence: 16,
            completed_cycles_mask: 0,
            completed_oppose_mask: 0,
            oppose_force_active: false,
            dual_crew_joined: false,
            syndicate_rep_peak: 0,
            restoration_rep_peak: 0,
            cycle_discovery_count: 0,
        };
        assert!(evaluate_companion_gate_core(&base_ctx, BIT_ATTON_CYCLES, CompanionGate::Wisdom(15)));
        assert!(!evaluate_companion_gate_core(&base_ctx, BIT_VISAS_CYCLES, CompanionGate::Wisdom(16)));
        assert!(!evaluate_oppose_reaction_core(&base_ctx, BIT_OPP_ATTON));

        let opp_ctx = CompanionEvalContext {
            oppose_force_active: true,
            completed_cycles_mask: 0xFF, // Even with all 8 PR_COMP_CYC_M bits full, Oppose stays open!
            ..base_ctx
        };
        assert!(evaluate_oppose_reaction_core(&opp_ctx, BIT_OPP_ATTON));
        assert!(evaluate_oppose_reaction_core(&opp_ctx, BIT_OPP_HK47));
        assert!(!evaluate_oppose_reaction_core(
            &CompanionEvalContext { on_hub_ship: false, ..opp_ctx },
            BIT_OPP_ATTON
        ));
        assert!(!evaluate_oppose_reaction_core(
            &CompanionEvalContext { completed_oppose_mask: BIT_OPP_ATTON, ..opp_ctx },
            BIT_OPP_ATTON
        ));

        // 2. Unflagged PR_OPPOSE_FORCE == 0 AND off-ship ('301nar') refuse both conditionals & raw commits!
        let mut r_unflagged = make_runner("003ebo", 12, 12);
        for ex in &COMPANION_OPPOSE_EXCHANGES {
            assert_eq!(run_custom_dialogue_script(&mut r_unflagged, ex.cond_script, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r_unflagged, ex.act_script, 0), Some(None));
        }
        assert_eq!(read_pc_oppose_mask(&r_unflagged), 0);

        let mut r_offship = make_runner("301nar", 12, 12);
        write_raw_u8(&mut r_offship, GLOBAL_OPPOSE_FORCE, 1);
        for ex in &COMPANION_OPPOSE_EXCHANGES {
            assert_eq!(run_custom_dialogue_script(&mut r_offship, ex.cond_script, 0), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r_offship, ex.act_script, 0), Some(None));
        }
        assert_eq!(read_pc_oppose_mask(&r_offship), 0);

        // 3. Strict Alignment-Orthogonality across Pure Light (95), Pure Dark (5), and Undivided (50):
        //    ALL 5 companion `[Oppose the Force]` commits MUST leave `good_evil`, `PR_UNDIVIDED_PTS`,
        //    `PR_COMP_CYC_M`, and read-only `PR_OPPOSE_FORCE` 100% untouched, while persisting in PC
        //    `SWVarTable` (`140..=144`) with 0 new `GLOBALVARS.res` slots!
        for start_align in [95u16, 5u16, 50u16] {
            let mut r = make_runner("003ebo", 10, 10);
            let pc_id = exile_pc(&r).unwrap();
            if let Some(Thing::Creature(c)) = r
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
            {
                c.data.stats.good_evil = start_align;
            }
            write_raw_u8(&mut r, GLOBAL_OPPOSE_FORCE, 2);
            write_raw_u8(&mut r, GLOBAL_COMP_CYC_M, 0xFF);
            let counts_before = r.server.globals.counts();
            let ext_before = r.server.globals.extended.len();

            for ex in &COMPANION_OPPOSE_EXCHANGES {
                assert_eq!(
                    run_custom_dialogue_script(&mut r, ex.cond_script, 0),
                    Some(Some(1)),
                    "align={start_align}: {} must unlock when PR_OPPOSE_FORCE != 0",
                    ex.id
                );
                let inf_before = r.server.party.table.as_ref().unwrap().influence[ex.npc_slot];
                assert_eq!(run_custom_dialogue_script(&mut r, ex.act_script, 0), Some(None));
                // Idempotent lock-out + exact influence delta!
                assert_eq!(run_custom_dialogue_script(&mut r, ex.cond_script, 0), Some(Some(0)));
                assert_eq!(
                    r.server.party.table.as_ref().unwrap().influence[ex.npc_slot],
                    inf_before + i64::from(ex.influence_delta)
                );
                // Re-running raw action is strictly idempotent.
                assert_eq!(run_custom_dialogue_script(&mut r, ex.act_script, 0), Some(None));
                assert_eq!(
                    r.server.party.table.as_ref().unwrap().influence[ex.npc_slot],
                    inf_before + i64::from(ex.influence_delta)
                );
            }
            assert_eq!(read_pc_oppose_mask(&r), 0b0001_1111, "all 5 Oppose bits persisted on PC locals");
            assert_eq!(
                r.creature_of(pc_id).unwrap().data.stats.good_evil,
                start_align,
                "align={start_align}: Oppose the Force companion reactions MUST cause ZERO Light/Dark/Purple drift"
            );
            assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), 0, "ZERO PR_UNDIVIDED_PTS mutation");
            assert_eq!(read_raw_u8(&r, GLOBAL_COMP_CYC_M), 0xFF, "PR_COMP_CYC_M stays strictly untouched");
            assert_eq!(read_raw_u8(&r, GLOBAL_OPPOSE_FORCE), 2, "PR_OPPOSE_FORCE stays strictly read-only");
            assert_eq!(r.server.globals.counts(), counts_before, "0 vanilla global slots consumed");
            assert_eq!(r.server.globals.extended.len(), ext_before, "0 new extended globals created");

            // 4. Verify PC `SWVarTable` binary GFF save/reload preserves all 5 Oppose bits!
            let locals_img = r.server.state(pc_id).unwrap().locals;
            let mut out = tsl_world::save::gff::Out::new(u32::MAX);
            tsl_world::script_vars::save_var_table(&mut out, &locals_img);
            let gff_bytes = tsl_world::save::gff::write_gff(b"UTC ", &out);
            let gff_file = tsl_world::gff::File::new(&gff_bytes).expect("gff");
            let mut reloaded = [0u8; tsl_world::script_vars::LOCALS_SIZE];
            assert!(tsl_world::script_vars::load_var_table(&mut reloaded, &gff_file, 0));
            for slot in 0..5 {
                assert_ne!(
                    locals::value(&reloaded, PC_LOCAL_BOOL_OPP_BASE + slot, Kind::Boolean),
                    0,
                    "SWVarTable round-trip lost Oppose local bool slot {slot}"
                );
            }
        }
    }

    #[test]
    fn wave7_oppose_vo_notes_and_rules_12_13_prose_lint_pass_zero_collisions() {
        assert_eq!(COMPANION_OPPOSE_EXCHANGES.len(), 5);
        assert_eq!(COMPANION_OPPOSE_VO_NOTES.len(), 10);

        let wave5_resrefs: std::collections::HashSet<&str> = companion_vo_acting_notes()
            .into_iter()
            .map(|n| n.proposed_vo_resref)
            .collect();
        let mut seen_w7 = std::collections::HashSet::new();

        for note in &COMPANION_OPPOSE_VO_NOTES {
            assert!(note.canonical_no_clone, "canonical companion {} must set canonical_no_clone=true", note.speaker_name);
            assert!(note.proposed_vo_resref.starts_with("pr_w7_cc_"));
            assert!(note.proposed_vo_resref.len() <= MAX_RESREF_BYTES);
            assert!(seen_w7.insert(note.proposed_vo_resref), "duplicate {}", note.proposed_vo_resref);
            assert!(!wave5_resrefs.contains(note.proposed_vo_resref), "collides with Wave 5 {}", note.proposed_vo_resref);
            assert!(matches!(note.dramatic_stakes, "routine" | "tense" | "high_stakes" | "climactic"));
            assert!(note.acting_direction.is_ascii() && note.acting_direction.len() >= 40);
            assert!(note.line_text.is_ascii() && !note.line_text.trim().is_empty());
            assert!(!note.line_text.contains("PR_") && !note.line_text.contains("003ebo"));
        }

        // Verify zero collisions with live pack/override/*.wav!
        let ov_dir = std::path::Path::new(r"C:\Users\Jack\project-redemption\pack\override");
        if ov_dir.exists() {
            for ent in std::fs::read_dir(ov_dir).unwrap() {
                if let Some(stem) = ent.unwrap().path().file_stem().and_then(|s| s.to_str()) {
                    assert!(
                        !seen_w7.contains(stem.to_ascii_lowercase().as_str()),
                        "Wave 7 Oppose resref collides with pack/override/{stem}"
                    );
                }
            }
        }

        // Hardened Rule 12 (Entry #138) & Rule 13 mechanical lint across ALL non-frozen Exile lines,
        // titles, and ALL 5 Wave 7 Oppose exchanges: pure 7-bit ASCII, concise 1-2 sentence chunks
        // (<= 215 chars, zero `\n\n`), zero banned purple prose or lazy "echo"/"wound" filler,
        // zero canon leaks (`Canderous`, `Rekkiad`, `True Sith`).
        let banned = [
            "palindrome",
            "chiasmus",
            "symphony",
            "pendulum",
            "choir",
            "clangorous",
            "rapture",
            "cosmic ledger",
            "tapestry",
            "crescendo",
            "echo",
            "hollow pull",
            "unbroken chain",
            "wound",
            "cold fracture",
            "cold shear",
            "harmonic",
        ];
        let check_line = |label: &str, text: &str| {
            assert!(text.is_ascii() && !text.is_empty(), "{label}: non-ASCII or empty");
            assert!(text.len() <= 215, "{label}: exceeds Rule 13 1-2 sentence budget ({} > 215): {text}", text.len());
            assert!(!text.contains("\n\n"), "{label}: multi-paragraph wall forbidden by Rule 13");
            assert!(!text.contains("Canderous") && !text.contains("Rekkiad") && !text.contains("True Sith"));
            let low = text.to_ascii_lowercase();
            for bad in banned {
                assert!(!low.contains(bad), "{label}: Rule 12 banned purple word `{bad}` in: {text}");
            }
        };
        for ex in &COMPANION_CYCLES_EXCHANGES {
            check_line(ex.id, ex.title);
            check_line(ex.id, ex.exile_opening);
            check_line(ex.id, ex.exile_press);
        }
        for ex in &COMPANION_OPPOSE_EXCHANGES {
            check_line(ex.id, ex.title);
            check_line(ex.id, ex.exile_opening);
            check_line(ex.id, ex.npc_counter_1);
            check_line(ex.id, ex.exile_press);
            check_line(ex.id, ex.npc_concession_2);
        }
    }
}
