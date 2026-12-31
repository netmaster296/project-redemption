//! Project Redemption -- Planescape: Torment x KOTOR II High-INT & High-WIS Philosophical
//! Epiphany Spine (`PR_PHIL_EPIPH`, `PR_PHIL_WIS_M`, `PR_CYCLE_MASK_A/B`) & Live `204tel`
//! Brutal/Judgmental Dark Side / Sovereign Purple Wiring.
//!
//! ## Design & Cross-Swarm Boundaries (Zero Overlap with `7b4daae5` & `80bf724f`)
//! 1. **Paired High-INT (`15..17`) & High-WIS (`14..17`) Philosophical Cycles Spine:**
//!    Extensible registry of 10 High-INT (`PR_PHIL_EPIPH` / `PR_PHIL_EPIPH2`) and 8 paired
//!    High-WIS (`PR_PHIL_WIS_M`, routed through `Image::extended` with 0 vanilla slots)
//!    Planescape: Torment-style Socratic cross-examinations spanning all six major campaign hubs
//!    (`262tel`, `003ebo`, `301nar`, `605dan`/`650dan`, `401dxn`/`506ond`, and `711kor` -- targeting
//!    `malak.dlg` and `kreia_tm.dlg`, strictly leaving `711kor/kreia_vs.dlg` untouched for `7b4daae5`).
//!    Each cross-examination writes its exact corresponding `PR_CYCLE_MASK_A` bit (`0x04..=0x40`)
//!    and sets `PR_CYCLE_MASK_B` bit 1 (`0x02`) at `PR_PHIL_TIER >= 3` strictly via Escape-safe
//!    NWScript commit scripts on reply nodes (never on dialog open/close), with `sound = ""`
//!    (Rule 10 zero mismatched retail VO) and pure 7-bit ASCII 3951 BBY Star Wars canon prose.
//! 2. **Live `204tel` Brutal/Judgmental Dark Side & Sovereign Purple Wiring (`204habat`, `204moza`):**
//!    Eliminates the vanilla Telos alignment trap where a Dark Side or Undivided Exile who backs
//!    the competent Ithorian Restoration Project against Czerka's parasites gets dragged toward
//!    Light Side neutrality unless they resort to petty extortion or betray the Ithorians.
//!    Honors the locked cross-swarm `PR_ALIGN_CHOICE_M` bitmask (setting bit 4 `0x10` without
//!    disturbing bits `0..=3` owned by `7b4daae5`), awards Purple points strictly through
//!    [`crate::disturbances::award_undivided_alignment`], and preserves every vanilla quest trigger
//!    (`a_set204habat(10)`, `a_local_set(30)`, `E082`, `E092`, `E236`, and clean termination on
//!    `204moza` `E000`).
//! 3. **Locked Signed-`i8` Faction Reputation Contract:**
//!    Exposes read-only compatibility constants & reader for the locked 12 `PR_REP_*` globals
//!    (`0 = Neutral`, `-100..=+100` stored as `i8 as u8`, never biased-100).

use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node, Res, res_from_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::{
    ALIGN_DARK, SUMMARY_EVENT_UNDIVIDED, award_undivided_alignment, exile_pc,
};
use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
use crate::script::Runner;
use crate::server::Server;

// =================================================================================================
// 1. Persistent Globals (all <= 21 ASCII bytes for GLOBALVARS.res)
// =================================================================================================

/// Primary 8-bit mask of completed Planescape: Torment High-INT philosophical epiphanies (`bits 0..=7`).
pub const GLOBAL_PHIL_EPIPH: &str = "PR_PHIL_EPIPH";
/// Extension 8-bit mask for High-INT epiphanies `8..=15` (keeps the registry cleanly extensible past 8).
pub const GLOBAL_PHIL_EPIPH2: &str = "PR_PHIL_EPIPH2";
/// Paired 8-bit mask (`Image::extended`, 0 vanilla slots) for the 8 Wave 5 High-WIS (`14..17`)
/// Cycle & Echo cross-examinations across Polar, Nar Shaddaa, Dantooine, Onderon/Dxun, and Korriban.
pub const GLOBAL_PHIL_WIS_M: &str = "PR_PHIL_WIS_M";
/// Highest philosophical mastery tier reached (`0` = Unawakened, `1` = Awakened Dialectician,
/// `2` = Architect of Echoes, `3` = Unchained Witness).
pub const GLOBAL_PHIL_TIER: &str = "PR_PHIL_TIER";
/// Idempotency guard bitmask for one-time permanent tier rewards:
/// - bit 0 (`0x01`): Tier 1 (`>= 2` epiphanies) permanent `+1 INT`
/// - bit 1 (`0x02`): Tier 2 (`>= 4` epiphanies) permanent `+1 WIS`
/// - bit 2 (`0x04`): Tier 3 (`>= 6` epiphanies) permanent `+10 Max FP`
pub const GLOBAL_PHIL_BONUS: &str = "PR_PHIL_BONUS";

/// Shared `80bf724f` Exile Cycles discovery bitmask A (`Image::extended`, `bits 0..=7`).
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
/// Shared `80bf724f` Exile Cycles optional-content & endgame milestone mask B (`Image::extended`, `bits 0..=5`).
pub const GLOBAL_CYCLE_MASK_B: &str = "PR_CYCLE_MASK_B";

// Locked `PR_CYCLE_MASK_A` bit positions (`docs/EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md` Sec 5.2).
pub const CYCLE_A_BIT_POLAR_CRUSADES: u8 = 1 << 2; // 0x04 -- 262tel Atris Archive (Repeating Crusades)
pub const CYCLE_A_BIT_NAR_SUFFERING: u8 = 1 << 3; // 0x08 -- 301nar Nar Shaddaa (Echo of Mass Suffering)
pub const CYCLE_A_BIT_MAND_WAR_CYCLE: u8 = 1 << 4; // 0x10 -- 401dxn/506ond (Mandalorian War Cycle)
pub const CYCLE_A_BIT_DAN_CADENCE: u8 = 1 << 5; // 0x20 -- 605dan/650dan (Historical Collapse Cadence)
pub const CYCLE_A_BIT_KOR_REVAN_SHADOW: u8 = 1 << 6; // 0x40 -- 711kor (Revan's Necessary Shadow)

/// Locked `PR_CYCLE_MASK_B` bit 1 (`0x02`): Torment High-INT/WIS Philosophy Spine Mastered (`PR_PHIL_TIER >= 3`).
pub const CYCLE_B_BIT_TORMENT_MASTERY: u8 = 1 << 1;

/// Shared cross-swarm landmark alignment choice bitmask (locked contract with `7b4daae5`).
/// - bits `0..=3`: owned by `7b4daae5` (`kreia_vs`, `rodkill`, `233mrcd`, `233mrcc`) -- NEVER cleared here!
/// - bit 4 (`0x10`): `204tel` (`204habat` / `204moza`) ruthless Dark Side or Purple pragmatism while aiding Ithorians.
pub const GLOBAL_ALIGN_CHOICE_M: &str = "PR_ALIGN_CHOICE_M";
pub const CHOICE_BIT_TELOS_ITHORIAN_PRAGMATIC: u8 = 1 << 4;

/// Read-only companion global from `7b4daae5` (`231tel`/`232tel` Tank Golem INT epiphanies).
pub const GLOBAL_TEL_INT_EPIPH: &str = "PR_TEL_INT_EPIPH";

/// Locked cross-swarm 12-faction reputation global keys (signed `i8` stored as `u8`, `0 = Neutral`,
/// `-100..=+100`, NEVER biased-100).
pub const LOCKED_FACTION_REP_GLOBALS: [&str; 12] = [
    "PR_REP_TSF",
    "PR_REP_EXCH",
    "PR_REP_ITHOR",
    "PR_REP_CZERKA",
    "PR_REP_REPUB",
    "PR_REP_OND_ROY",
    "PR_REP_OND_SEP",
    "PR_REP_MAND",
    "PR_REP_NS_REF",
    "PR_REP_SERROCO",
    "PR_REP_HUTTS",
    "PR_REP_GOTO",
];

// Compile-time enforcement of KOTOR II's 21-byte ASCII GLOBALVARS.res limit.
const _: () = {
    assert!(GLOBAL_PHIL_EPIPH.len() <= 21);
    assert!(GLOBAL_PHIL_EPIPH2.len() <= 21);
    assert!(GLOBAL_PHIL_WIS_M.len() <= 21);
    assert!(GLOBAL_PHIL_TIER.len() <= 21);
    assert!(GLOBAL_PHIL_BONUS.len() <= 21);
    assert!(GLOBAL_CYCLE_MASK_A.len() <= 21);
    assert!(GLOBAL_CYCLE_MASK_B.len() <= 21);
    assert!(GLOBAL_ALIGN_CHOICE_M.len() <= 21);
    assert!(GLOBAL_TEL_INT_EPIPH.len() <= 21);
    let mut i = 0;
    while i < LOCKED_FACTION_REP_GLOBALS.len() {
        assert!(LOCKED_FACTION_REP_GLOBALS[i].len() <= 21);
        i += 1;
    }
};

// Tier thresholds & permanent reward guard bits.
pub const TIER_1_THRESHOLD: u8 = 2;
pub const TIER_2_THRESHOLD: u8 = 4;
pub const TIER_3_THRESHOLD: u8 = 6;
pub const BONUS_BIT_TIER1_INT: u8 = 1 << 0;
pub const BONUS_BIT_TIER2_WIS: u8 = 1 << 1;
pub const BONUS_BIT_TIER3_MAX_FP: u8 = 1 << 2;
pub const TIER_3_MAX_FP_BONUS: u16 = 10;

// Custom dialogue action scripts for `204tel` Chodo Habat / Moza (strictly <= 16 lowercase ASCII bytes).
pub const SCRIPT_ITHORIAN_RUTHLESS_DS: &str = "pr_ac_ith_ds";
pub const SCRIPT_ITHORIAN_PRAGMATIC_PURPLE: &str = "pr_ac_ith_purp";
pub const SCRIPT_HABAT_RUTHLESS_DS: &str = "pr_tp_hab_ds";
pub const SCRIPT_HABAT_PRAGMATIC_PURPLE: &str = "pr_tp_hab_purp";
pub const SCRIPT_MOZA_RUTHLESS_DS: &str = "pr_tp_moz_ds";
pub const SCRIPT_MOZA_PRAGMATIC_PURPLE: &str = "pr_tp_moz_purp";

/// Dark Side shift magnitudes for ruthless/judgmental pro-Ithorian replies.
pub const ITHORIAN_RUTHLESS_DARK_PTS: i32 = 8;
pub const MOZA_ASSAULT_DARK_PTS: i32 = 6;
/// Undivided (Purple) shift magnitudes for sovereign pro-Ithorian pragmatism.
pub const ITHORIAN_PURPLE_PTS: u8 = 1;

// KOTOR II `tsl-world` ability / effect constants (verified against `engine/world` & `engine/rules`).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
const NW_ABILITY_INT: i32 = 3;
const NW_ABILITY_WIS: i32 = 4;
const EFFECT_ABILITY_INCREASE: u16 = 36;
const EFFECT_ABILITY_DECREASE: u16 = 37;
const ITEM_PROP_ABILITY_BONUS: u16 = 0;

// =================================================================================================
// 2. Planescape: Torment x KOTOR II High-INT Philosophical Epiphany Registry
// =================================================================================================

/// The four core philosophical axes cross-examined across the KOTOR II campaign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpiphanyPillar {
    /// Dissecting whether the Force's "will" and eternal Light/Dark balance undermine sentient autonomy.
    NatureOfTheForce,
    /// Dissecting the Exile's severing at Malachor V as survival & proof of agency rather than disease.
    TheWound,
    /// Dissecting how wars, crusades, and Mandalorian/Sith/Republic cycles manufacture their own heirs.
    CycleOfConflict,
    /// Exposing Kreia's selective truth-rationing and hidden leverage behind her lessons.
    KreiasHoarding,
}

impl EpiphanyPillar {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NatureOfTheForce => "Nature of the Force",
            Self::TheWound => "The Wound",
            Self::CycleOfConflict => "Cycle of Conflict",
            Self::KreiasHoarding => "Kreia's Hoarding of Truth",
        }
    }
}

/// One extensible High-INT Planescape: Torment philosophical cross-examination hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpiphanySpec {
    /// Unique slot index `0..16` (`0..8` stored in `PR_PHIL_EPIPH`, `8..16` in `PR_PHIL_EPIPH2`).
    pub slot: u8,
    /// Short pure-ASCII identifier.
    pub id: &'static str,
    /// Pure-ASCII title surfaced in the philosophical dossier summary.
    pub title: &'static str,
    /// Target campaign module (informational / telemetry).
    pub module: &'static str,
    /// Target retail `.dlg` resref (lowercase, `<= 16` ASCII bytes).
    pub dlg_resref: &'static str,
    /// Verified target entry indices (matching both retail vanilla and TSLRCM `.dlg` files).
    pub target_entries: &'static [usize],
    /// Minimum effective Intelligence required (`0` = no Intelligence gate).
    pub min_int: u8,
    /// Minimum effective Wisdom required (`0` = no Wisdom gate).
    pub min_wis: u8,
    /// Optional `PR_CYCLE_MASK_A` bit (`0x04..=0x40`, or `0`) committed strictly when `act_script` runs.
    pub cycle_mask_a_bit: u8,
    /// Philosophical axis this cross-examination dissects.
    pub pillar: EpiphanyPillar,
    /// Custom conditional script resref (`Active`, `<= 16` lowercase ASCII bytes).
    pub cond_script: &'static str,
    /// Custom action script resref (`Script`, `<= 16` lowercase ASCII bytes).
    pub act_script: &'static str,
    /// XP awarded upon completing the cross-examination.
    pub xp_reward: i32,
    /// Genuine Undivided (Purple) points awarded via `award_undivided_alignment` (`0` = none).
    pub undivided_pts: u8,
    /// Optional Kreia influence delta (`PARTYTABLE.res` slot 6).
    pub kreia_influence: i32,
    /// Exile's opening High-INT surgical cross-examination line.
    pub exile_opening: &'static str,
    /// Speaker tag for Beat 1 (`""` = dialogue owner).
    pub npc_speaker_1: &'static str,
    /// NPC's initial defensive counter-argument.
    pub npc_counter_1: &'static str,
    /// Exile's second-beat Socratic press exposing the contradiction.
    pub exile_press: &'static str,
    /// Speaker tag for Beat 2 (`""` = dialogue owner, e.g., `"Vrook"` on `650jedi`).
    pub npc_speaker_2: &'static str,
    /// NPC's forced concession or revealing slip.
    pub npc_concession_2: &'static str,
    /// One-sentence pure-ASCII thesis recorded once unlocked.
    pub thesis_summary: &'static str,
}

/// Extensible first batch of 10 High-INT (`INT >= 15..17`) Planescape: Torment x KOTOR II
/// philosophical cross-examinations across all 6 campaign pillars (`262tel`, `003ebo`, `301nar`,
/// `605dan`/`650dan`, `401dxn`/`506ond`, `711kor`).
///
/// Zero overlap with `7b4daae5`: never patches `711kor/kreia_vs`, `rodkill`, `233mrcd`, or `233mrcc`.
pub const PHILOSOPHICAL_EPIPHANIES: &[EpiphanySpec] = &[
    // Slot 0: 262tel / atris.dlg (E049) -- Atris's Hoarded Fear & The Wound
    EpiphanySpec {
        slot: 0,
        id: "atris_mirror_of_exile",
        title: "The Mirror of Exile",
        module: "262tel",
        dlg_resref: "atris",
        target_entries: &[49],
        min_int: 16,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_POLAR_CRUSADES,
        pillar: EpiphanyPillar::TheWound,
        cond_script: "pr_ph_c0",
        act_script: "pr_ph_a0",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Intelligence 16] You keep naming Peragus as my crime because it lets you avoid the older verdict. The Council did not cast me out for fighting the Mandalorians -- they cast me out because I survived losing the Force, and you could not bear proof that the Order was not necessary.",
        npc_speaker_1: "",
        npc_counter_1: "Enough! You walked away from Malachor deaf to the very current that gives a Jedi purpose, and you call that survival? You are an absence wearing a Jedi's face -- a reminder of everything that died while you lived.",
        exile_press: "Look at this chamber, Atris. Ice, locked vaults, and silence. You did not preserve the Jedi -- you embalmed them so no living question could ever test your certainty again.",
        npc_speaker_2: "",
        npc_concession_2: "Speak no further of what lies behind these walls. You know nothing of the weight I carry to keep the dark from unmaking what remains. Answer for the ruin at your heels, Exile, and nothing else.",
        thesis_summary: "Atris feared the Exile's survival without the Force because it exposed her own devotion as a wall built against doubt.",
    },
    // Slot 1: 003ebo / kreia.dlg (E086, E087, E088) -- Kreia's Hoarding of Truth
    EpiphanySpec {
        slot: 1,
        id: "kreia_hidden_hand",
        title: "The Paradox of the Hidden Hand",
        module: "003ebo",
        dlg_resref: "kreia",
        target_entries: &[86, 87, 88],
        min_int: 15,
        min_wis: 0,
        cycle_mask_a_bit: 0,
        pillar: EpiphanyPillar::KreiasHoarding,
        cond_script: "pr_ph_c1",
        act_script: "pr_ph_a1",
        xp_reward: 300,
        undivided_pts: 0,
        kreia_influence: 6,
        exile_opening: "[Intelligence 15] You lecture me on dependence, Kreia, yet every lesson you offer withholds half the board. Explain how rationing truth to keep a student obedient differs from the Jedi Council you despise.",
        npc_speaker_1: "",
        npc_counter_1: "A sharp blade, turned toward the hand that whets it. Good. A truth handed whole to an unready mind is merely another dogma -- you would recite my conclusions as blindly as you once recited Vrook's.",
        exile_press: "Convenient. That doctrine disguises every omission as pedagogy, and ensures that whenever I disagree with you, you can call it ignorance instead of judgment.",
        npc_speaker_2: "",
        npc_concession_2: "Then stop waiting for me to hand you the missing pieces, Exile. Strip them from my answers yourself. The day you no longer need my silence to grow will be the first day you truly see.",
        thesis_summary: "Kreia rations knowledge not merely to sharpen her student, but to retain authorship over the moment of revelation.",
    },
    // Slot 2: 003ebo / kreia.dlg (E087, E088) -- The Will of the Force vs. Autonomy
    EpiphanySpec {
        slot: 2,
        id: "kreia_will_of_force",
        title: "The Ledger of the Current",
        module: "003ebo",
        dlg_resref: "kreia",
        target_entries: &[87, 88],
        min_int: 16,
        min_wis: 0,
        cycle_mask_a_bit: 0,
        pillar: EpiphanyPillar::NatureOfTheForce,
        cond_script: "pr_ph_c2",
        act_script: "pr_ph_a2",
        xp_reward: 400,
        undivided_pts: 1,
        kreia_influence: 8,
        exile_opening: "[Intelligence 16] If the Force truly has a will that balances every rise of Light with a surge of Dark, then every Sith purge and every Jedi crusade is the same engine grinding the galaxy to dust. You do not hate the Jedi or the Sith -- you hate the current itself.",
        npc_speaker_1: "",
        npc_counter_1: "Careful, Exile. Follow that thought too far and you will begin to hear the galaxy as it truly sounds -- billions of lives spent as coin to keep a cosmic ledger even.",
        exile_press: "Then tell me plainly: if a sentient mind can sever itself from the Force and still choose, as I did at Malachor, does that make me a sickness in the Force -- or the only proof that free will exists at all?",
        npc_speaker_2: "",
        npc_concession_2: "At last you ask the only question worth carrying across the stars. Hold it close, and do not speak it lightly before the Masters. To them, an unchained mind is far more terrifying than any Sith Lord.",
        thesis_summary: "If cosmic balance demands endless pendulum slaughter, then autonomous choice outside the current is the one heresy neither Order can forgive.",
    },
    // Slot 3: 301nar / kreiatch.dlg (E008, E021) -- Deconstructing Kreia's Echoes Lesson
    EpiphanySpec {
        slot: 3,
        id: "nar_architects_chain",
        title: "The Architect's Chain",
        module: "301nar",
        dlg_resref: "kreiatch",
        target_entries: &[8, 21],
        min_int: 16,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_NAR_SUFFERING,
        pillar: EpiphanyPillar::NatureOfTheForce,
        cond_script: "pr_ph_c3",
        act_script: "pr_ph_a3",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 6,
        exile_opening: "[Intelligence 16] Follow your own rule to its end, Kreia. If every act of charity weakens its receiver and every act of cruelty breeds vengeance, then striking a critical point from the shadows does not escape the echo -- it turns the manipulator into its loudest instrument.",
        npc_speaker_1: "",
        npc_counter_1: "You listen better than most who ever wore Jedi robes. Yes -- no hand strikes the web without vibrating along the strands. The difference is whether you strike blindly out of appetite, or deliberately with open eyes.",
        exile_press: "Open eyes do not erase the debt. Calling manipulation 'clarity' is just another shelter from the cost of what you set in motion.",
        npc_speaker_2: "",
        npc_concession_2: "Then carry the cost without flinching, and without asking the Force to absolve you for it. That alone separates an architect from a pawn.",
        thesis_summary: "Manipulating critical points does not place the actor above echoes; it merely forces the actor to own the ripples without moral cover.",
    },
    // Slot 4: 605dan / 605kreia.dlg (E003, E004) -- Kreia's Enclave Convergence Strategy
    EpiphanySpec {
        slot: 4,
        id: "dan_convergence_trial",
        title: "The Convergence Trial",
        module: "605dan",
        dlg_resref: "605kreia",
        target_entries: &[3, 4],
        min_int: 15,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_DAN_CADENCE,
        pillar: EpiphanyPillar::KreiasHoarding,
        cond_script: "pr_ph_c4",
        act_script: "pr_ph_a4",
        xp_reward: 350,
        undivided_pts: 0,
        kreia_influence: 4,
        exile_opening: "[Intelligence 15] Listen to your own phrasing, Kreia. You spoke of the Jedi being slain as calmly as a quartermaster counting rations. You do not want the Council rebuilt -- you want them in one room where their certainty can be put on trial.",
        npc_speaker_1: "",
        npc_counter_1: "You hear more than you pretend to hear. Good. Scattered across dying worlds, the Masters cling to separate excuses for their failure. Only gathered together can they be forced to look at what they made of you.",
        exile_press: "And whether they finally learn or shatter when that hour arrives, your thesis wins either way.",
        npc_speaker_2: "",
        npc_concession_2: "I seek only to see whether anything in their teachings deserves to survive what is coming. Come -- these ruins still have more to answer for.",
        thesis_summary: "Kreia engineered the Dantooine reunion as an ideological crucible where the Council's old axioms must either bend or break.",
    },
    // Slot 5: 650dan / 650jedi.dlg (E041, E042) -- Anatomy of the Wound Before the Masters
    EpiphanySpec {
        slot: 5,
        id: "enclave_anatomy_of_wound",
        title: "The Anatomy of the Wound",
        module: "650dan",
        dlg_resref: "650jedi",
        target_entries: &[41, 42],
        min_int: 17,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_DAN_CADENCE,
        pillar: EpiphanyPillar::TheWound,
        cond_script: "pr_ph_c5",
        act_script: "pr_ph_a5",
        xp_reward: 500,
        undivided_pts: 2,
        kreia_influence: 0,
        exile_opening: "[Intelligence 17] Stop and hear your own diagnosis. If I severed myself from the Force at Malachor to endure the death of a world, then what terrifies you is not a corruption in me -- it is proof that a living will can refuse the Force and still stand.",
        npc_speaker_1: "Zezkaiell",
        npc_counter_1: "No... you do not hear what we hear when we look at you. Every bond you forge feeds back into that silence. To us, it feels like standing at the lip of an abyss that remembers how to pull.",
        exile_press: "Then your judgment has nothing to do with shielding the galaxy from the Sith. You want to blind me a second time because my survival exposes how helpless you feel without the current guiding your hands.",
        npc_speaker_2: "Vrook",
        npc_concession_2: "Careful, Exile. You speak with the cold arrogance that ruined Revan -- mistaking an unnatural void for enlightenment. Yet even now, you refuse to weigh what follows in your wake.",
        thesis_summary: "What the Masters called a wound was an act of radical self-preservation that exposed the Jedi's terror of existing outside the Force.",
    },
    // Slot 6: 401dxn / mandalore.dlg (E128, E136) -- Mandalorian Ethos & The Forge of War
    EpiphanySpec {
        slot: 6,
        id: "dxun_forge_of_war",
        title: "The Forge That Eats Its Steel",
        module: "401dxn",
        dlg_resref: "mandalore",
        target_entries: &[128, 136],
        min_int: 16,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_MAND_WAR_CYCLE,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_ph_c6",
        act_script: "pr_ph_a6",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Intelligence 16] Think through the arithmetic of your own creed, Mandalore. A culture that measures worth only by finding a stronger enemy guarantees that sooner or later it will build the exact monster required to break it -- just as you forged Revan at Malachor.",
        npc_speaker_1: "Mand",
        npc_counter_1: "Spoken like someone who counted casualties from a command deck. Without the test of battle, peoples rot from the inside until the first raider kicks their doors in. Revan beat us because Revan understood that.",
        exile_press: "And look where that lesson left both of us: the clans scattered into mercenaries, and the Republic hollowed out by the very generals it begged to save it. War does not separate the strong from the weak -- it grinds both into ash for scavengers.",
        npc_speaker_2: "Mand",
        npc_concession_2: "Maybe you are right about what war leaves behind. Still, when the next shadow crosses the Rim, it will not care how clever your critique was. Somebody has to hold the line when it comes.",
        thesis_summary: "Martial Darwinism cannot stabilize a galaxy; every crusade invents the ruthless counter-force that eventually consumes both victor and vanquished.",
    },
    // Slot 7: 506ond / kavar.dlg (E059, E062) -- The Cycle of Conflict & Republic Self-Wounds
    EpiphanySpec {
        slot: 7,
        id: "ond_cycle_of_conflict",
        title: "The Cycle of Heirs",
        module: "506ond",
        dlg_resref: "kavar",
        target_entries: &[59, 62],
        min_int: 16,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_MAND_WAR_CYCLE,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_ph_c7",
        act_script: "pr_ph_a7",
        xp_reward: 400,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Intelligence 16] You call this new Sith threat the legacy of the Jedi Civil War, Master Kavar -- yet the Jedi Civil War was the legacy of Malachor, and Malachor was the price of the Council waiting while the Outer Rim burned. When does the Order admit it is part of the cycle it claims to heal?",
        npc_speaker_1: "",
        npc_counter_1: "That is a harsh accounting, though not an unfair one. We feared that entering the Mandalorian Wars would turn our own knights into conquerors -- and when Revan defied us, that exact fear came true.",
        exile_press: "Self-fulfilling prophecy is not wisdom, Kavar. By treating war as a contagion only outsiders catch, the Council left its best students to improvise morality in the trenches alone.",
        npc_speaker_2: "",
        npc_concession_2: "You always saw the fault lines beneath our lessons faster than the others. If we survive what gathers on Dantooine, the Order cannot simply rebuild the same walls and expect a different storm.",
        thesis_summary: "Detached orthodoxy and reckless intervention are twin halves of one recurring failure; neither breaks the Republic's cycle of self-made Sith wars.",
    },
    // Slot 8: 711kor / malak.dlg (E038) -- The Crucible of Means (ZERO overlap with kreia_vs!)
    EpiphanySpec {
        slot: 8,
        id: "kor_crucible_of_means",
        title: "The Crucible of Means",
        module: "711kor",
        dlg_resref: "malak",
        target_entries: &[38],
        min_int: 16,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_KOR_REVAN_SHADOW,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_ph_c8",
        act_script: "pr_ph_a8",
        xp_reward: 400,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Intelligence 16] Listen to yourself, Alek. Every tyrant in Republic history began with that exact sentence -- that the suffering is real, so any method used to end it becomes sacred. You did not fall after the war; you fell the moment victory replaced conscience.",
        npc_speaker_1: "",
        npc_counter_1: "Easy words from a ghost looking backward! While the Council meditated on Coruscant, worlds were turning to glass. Would you have let the Mandalorians march to the Core just to keep your robes clean?",
        exile_press: "No. I fought beside you because someone had to stop them. The lie was telling ourselves that burning Malachor would leave us intact enough to hand the galaxy back to peace.",
        npc_speaker_2: "",
        npc_concession_2: "Peace is a story told by the side that struck last. Even now, standing in this tomb, you know I am right -- mercy never ended a single war.",
        thesis_summary: "What changes a soldier into a Sith is rarely sudden malice; it is the quiet substitution of absolute victory for every limit that made the fight worth winning.",
    },
    // Slot 9: 711kor / kreia_tm.dlg (E000, E007, E008) -- Stripping Kreia's Tomb Riddles (ZERO overlap with kreia_vs!)
    EpiphanySpec {
        slot: 9,
        id: "kor_geometry_of_riddles",
        title: "The Geometry of Riddles",
        module: "711kor",
        dlg_resref: "kreia_tm",
        target_entries: &[0, 7, 8],
        min_int: 17,
        min_wis: 0,
        cycle_mask_a_bit: CYCLE_A_BIT_KOR_REVAN_SHADOW,
        pillar: EpiphanyPillar::KreiasHoarding,
        cond_script: "pr_ph_c9",
        act_script: "pr_ph_a9",
        xp_reward: 450,
        undivided_pts: 2,
        kreia_influence: 8,
        exile_opening: "[Intelligence 17] Every vision in this cave was built from my memory, yet your voice inside it always arrives just after the blow lands, claiming you prepared me for it. You do not prophesy the future, Kreia -- you harvest my reactions and call them destiny.",
        npc_speaker_1: "",
        npc_counter_1: "Then you are far less blind than the dark of this tomb hoped to leave you. Yes -- a mentor who speaks plainly gives a student nothing to wrestle against. Only pressure reveals the grain of a blade.",
        exile_press: "And only secrecy lets the smith hide what she intends to strike with that blade once it is tempered. Whatever war you are really fighting, I will not walk into it wearing your blindfold.",
        npc_speaker_2: "",
        npc_concession_2: "Good. Keep your eyes open, then, and judge every voice you hear -- mine most of all. When the final echo sounds, you will need every ounce of that cold clarity.",
        thesis_summary: "Kreia frames hindsight as foresight to test the Exile's independence; seeing through the riddles is the very condition of refusing to be her instrument.",
    },
];

/// Paired Wave 5 Wisdom (`WIS 14..17`) Cycle & Echo cross-examinations (`PR_PHIL_WIS_M`, bits `0..=7`),
/// reading Force echoes, suppressed dread, and hidden deception across all five planetary hubs and
/// committing exact `PR_CYCLE_MASK_A` bits (`0x04..=0x40`) strictly via Escape-safe reply scripts.
///
/// Zero overlap with `7b4daae5` (`kreia_vs`, `rodkill`, `233mrcd`, `233mrcc`) or `80bf724f` (`cycles_echoes.rs`).
pub const WISDOM_CYCLE_EPIPHANIES: &[EpiphanySpec] = &[
    // WIS Slot 0: 262tel / atris.dlg (E049) -- Repeating Crusades (`0x04`)
    EpiphanySpec {
        slot: 0,
        id: "wis_atris_repeating_crusades",
        title: "The Echo of Repeating Crusades",
        module: "262tel",
        dlg_resref: "atris",
        target_entries: &[49],
        min_int: 0,
        min_wis: 14,
        cycle_mask_a_bit: CYCLE_A_BIT_POLAR_CRUSADES,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_pw_c0",
        act_script: "pr_pw_a0",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Wisdom 14] Stop reciting the Council's charges and listen to the tremor in your own voice, Atris. Behind the ice of this vault, I feel older voices whispering through your records -- the same dread that turned Exar Kun's war into Malachor, and Malachor into this purge.",
        npc_speaker_1: "",
        npc_counter_1: "You presume to read my mind inside this sanctum? What I guard here is the memory of every betrayal that nearly broke the Order -- so that it can never be repeated!",
        exile_press: "Yet every schism in your archive begins the same way: a Jedi convinced that fear kept locked in the dark can stay clean. You are not stopping the Cycle, Atris -- you are rehearsing its next turn.",
        npc_speaker_2: "",
        npc_concession_2: "Enough. You hear shadows where there is only vigilance. Answer my questions, Exile, and leave the vaults beneath this hall to those who did not abandon the Order.",
        thesis_summary: "Atris's hidden vault echoes the recurring pattern of Jedi schisms: fear sealed in secrecy always reproduces the fall it tries to prevent.",
    },
    // WIS Slot 1: 301nar / kreiatch.dlg (E008, E021) -- Echo of Mass Suffering (`0x08`)
    EpiphanySpec {
        slot: 1,
        id: "wis_nar_choir_of_suffering",
        title: "The Choir of Suffering",
        module: "301nar",
        dlg_resref: "kreiatch",
        target_entries: &[8, 21],
        min_int: 0,
        min_wis: 14,
        cycle_mask_a_bit: CYCLE_A_BIT_NAR_SUFFERING,
        pillar: EpiphanyPillar::TheWound,
        cond_script: "pr_pw_c1",
        act_script: "pr_pw_a1",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 6,
        exile_opening: "[Wisdom 14] Listen past the fracture point you are showing me, Kreia. Across every refugee deck on this moon, millions of small despairs are ringing together like one struck bell -- and the sound is not fading into the slums. It is carrying outward into deep space.",
        npc_speaker_1: "",
        npc_counter_1: "Ah... so you do hear the larger resonance beneath the street noise. Yes. Great wounds do not belong only to battlefields; a moon starved of hope becomes an amplifier for every predator listening along the current.",
        exile_press: "Then your lesson about ripples is only half the truth. Suffering on this scale does not merely test the strong -- it feeds a louder echo that draws the next war straight back to the Rim.",
        npc_speaker_2: "",
        npc_concession_2: "Hold on to that perception, Exile. Few Jedi ever look past the beggar's bowl to hear the chord vibrating behind the whole sector.",
        thesis_summary: "Mass despair across worlds like Nar Shaddaa acts as a Force amplifier, projecting repeating trauma outward along the galactic current.",
    },
    // WIS Slot 2: 605dan / 605kreia.dlg (E003, E004) -- Historical Collapse Cadence (`0x20`)
    EpiphanySpec {
        slot: 2,
        id: "wis_dan_cadence_of_ruin",
        title: "The Cadence Beneath the Ruins",
        module: "605dan",
        dlg_resref: "605kreia",
        target_entries: &[3, 4],
        min_int: 0,
        min_wis: 15,
        cycle_mask_a_bit: CYCLE_A_BIT_DAN_CADENCE,
        pillar: EpiphanyPillar::KreiasHoarding,
        cond_script: "pr_pw_c2",
        act_script: "pr_pw_a2",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 4,
        exile_opening: "[Wisdom 15] Your voice stayed level when you spoke of these ruins, Kreia, yet I felt your pulse tighten the moment we crossed the courtyard. You are not only angry at the Council's blindness -- you sense how cleanly this collapse follows the rhythm of the wars before it.",
        npc_speaker_1: "",
        npc_counter_1: "Careful how closely you listen to thoughts I have not offered you. These stones remember Exar Kun's shadow, Malak's bombardment, and now an empty hall. History here does not stumble -- it keeps time.",
        exile_press: "A pendulum does not swing faster on its own unless a hand outside the clock is pushing it. Tell me what you feel waiting beyond the edges of the Republic's wars.",
        npc_speaker_2: "",
        npc_concession_2: "Not here, and not while these stones still hold half-buried ghosts. Walk the Enclave first -- then ask yourself who benefits every time the Republic fractures on schedule.",
        thesis_summary: "Beneath Dantooine's repeated sackings lies an external cadence -- a rhythmic cycle of collapse pointing beyond known space.",
    },
    // WIS Slot 3: 650dan / 650jedi.dlg (E041, E042) -- Reading the Masters' Dread (`0x20`)
    EpiphanySpec {
        slot: 3,
        id: "wis_enclave_fear_beyond_rim",
        title: "The Dread Behind the Verdict",
        module: "650dan",
        dlg_resref: "650jedi",
        target_entries: &[41, 42],
        min_int: 0,
        min_wis: 16,
        cycle_mask_a_bit: CYCLE_A_BIT_DAN_CADENCE,
        pillar: EpiphanyPillar::TheWound,
        cond_script: "pr_pw_c3",
        act_script: "pr_pw_a3",
        xp_reward: 450,
        undivided_pts: 2,
        kreia_influence: 0,
        exile_opening: "[Wisdom 16] I can feel the dread passing between all three of you, and it is older than Malachor. You are not only afraid that my silence will spread -- you feel the same cold tide beyond the Outer Rim that drove Revan to turn on the Republic.",
        npc_speaker_1: "Zezkaiell",
        npc_counter_1: "Quiet... do not name shadows we cannot measure. Whatever Revan saw past the frontier, the wound standing in this room is real, and its echo grows louder with every world you touch.",
        exile_press: "Silencing me will not quiet that tide beyond the Rim. Every time the Order answers an unknown storm by sealing its ears, the next wave breaks closer to the Core.",
        npc_speaker_2: "Vrook",
        npc_concession_2: "You speak as if hearing the storm grants you the wisdom to command it. Even if a darker threat waits beyond the charts, we will not let a living void become its herald.",
        thesis_summary: "The surviving Masters sensed the older shadow beyond the Rim, yet chose denial and excision rather than confronting the repeating Cycle.",
    },
    // WIS Slot 4: 003ebo / mandalore.dlg (E128, E136) -- Canderous's Unspoken Oath (`0x10`)
    EpiphanySpec {
        slot: 4,
        id: "wis_mandalore_unspoken_oath",
        title: "The Weight Behind the Visor",
        module: "401dxn",
        dlg_resref: "mandalore",
        target_entries: &[128, 136],
        min_int: 0,
        min_wis: 15,
        cycle_mask_a_bit: CYCLE_A_BIT_MAND_WAR_CYCLE,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_pw_c4",
        act_script: "pr_pw_a4",
        xp_reward: 350,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Wisdom 15] Behind the armor and the war stories, I can feel the weight you carry for the dead of Malachor, Mandalore. Revan did not hand you that mask just to soothe Mandalorian pride -- Revan saw the next war coming from beyond the Rim and needed the clans unbroken when it arrived.",
        npc_speaker_1: "Mand",
        npc_counter_1: "You read too much through a sealed helm, Jedi. Revan knew the Republic would grow soft the moment the shooting stopped, and knew the Mandalorians would bleed away into hired thugs if nobody pulled the clans back together.",
        exile_press: "Then we are both living inside the same unfinished warning. Every war the galaxy thinks it ended only leaves the border weaker for whoever pushed the Mandalorians into the Republic in the first place.",
        npc_speaker_2: "Mand",
        npc_concession_2: "You remember who whispered to Mandalore the Ultimate before the war started... good. Then you understand why I am not letting the clans die in scattered cantinas before the real fight reaches us.",
        thesis_summary: "Canderous's oath to rebuild Clan Ordo answers an unfinished warning: an unseen hand provoked the Mandalorian Wars as part of a larger Cycle.",
    },
    // WIS Slot 5: 506ond / kavar.dlg (E059, E062) -- Onderon Border Fracture Echo (`0x10`)
    EpiphanySpec {
        slot: 5,
        id: "wis_kavar_border_fracture",
        title: "The Ghost of the Border War",
        module: "506ond",
        dlg_resref: "kavar",
        target_entries: &[59, 62],
        min_int: 0,
        min_wis: 15,
        cycle_mask_a_bit: CYCLE_A_BIT_MAND_WAR_CYCLE,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_pw_c5",
        act_script: "pr_pw_a5",
        xp_reward: 400,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Wisdom 15] I can feel how deeply this civil war weighs on you, Master Kavar -- not merely for Queen Talia, but because Onderon is replaying the Mandalorian border fracture beat for beat. The Sith did not invent Vaklu's grievance; they stepped into an old scar the Republic never healed.",
        npc_speaker_1: "",
        npc_counter_1: "You still see straight to the marrow of a conflict. Yes -- Onderon bled for the Republic during the wars, watched Core worlds recover first, and kept that bitterness buried until Sith whispers found it.",
        exile_press: "And as long as every victory leaves a resentful Rim world waiting for the next spark, the Cycle will keep handing the Sith fresh armies without them ever firing the first shot.",
        npc_speaker_2: "",
        npc_concession_2: "Then winning in Iziz is only half the burden. If we survive Dantooine, the Republic and the Jedi must learn how to mend what war breaks -- or we will fight this same battle in another uniform ten years from now.",
        thesis_summary: "Onderon's civil war proves the Cycle feeds on unhealed border grievances left behind by each previous Republic victory.",
    },
    // WIS Slot 6: 711kor / malak.dlg (E038) -- Piercing Tomb Illusions & Revan's Inoculation (`0x40`)
    EpiphanySpec {
        slot: 6,
        id: "wis_kor_revans_necessary_shadow",
        title: "Revan's Necessary Shadow",
        module: "711kor",
        dlg_resref: "malak",
        target_entries: &[38],
        min_int: 0,
        min_wis: 16,
        cycle_mask_a_bit: CYCLE_A_BIT_KOR_REVAN_SHADOW,
        pillar: EpiphanyPillar::CycleOfConflict,
        cond_script: "pr_pw_c6",
        act_script: "pr_pw_a6",
        xp_reward: 450,
        undivided_pts: 1,
        kreia_influence: 0,
        exile_opening: "[Wisdom 16] You are only an echo wearing Alek's fury, and even in this dark I can feel what drove Revan past you. Revan did not turn to conquest out of hunger -- Revan crossed the Rim, felt an older empire waiting in the dark, and tried to forge the Republic into iron before it struck.",
        npc_speaker_1: "",
        npc_counter_1: "Careful how you speak of Revan inside this tomb! You never saw what waited at the edge of the Mandalorian lines -- and you never had the stomach to pay what survival demanded!",
        exile_press: "I paid it at Malachor, and I watched Revan's cure become another turn of the exact disease. Trying to out-bleed a shadow beyond the Rim only taught the galaxy how to kneel to terror.",
        npc_speaker_2: "",
        npc_concession_2: "Believe whatever mercy lets you sleep, Exile. When the dark beyond the Outer Rim finally steps into the light, your conscience will weigh less than ash.",
        thesis_summary: "Revan's Sith War was conceived as a ruthless inoculation against an older darkness beyond the Rim, yet inadvertently amplified the Cycle.",
    },
    // WIS Slot 7: 711kor / kreia_tm.dlg (E000, E007, E008) -- Hearing the Clangorous Rapture (`0x40`)
    EpiphanySpec {
        slot: 7,
        id: "wis_kor_clangorous_rapture",
        title: "The Clangorous Rapture Beyond",
        module: "711kor",
        dlg_resref: "kreia_tm",
        target_entries: &[0, 7, 8],
        min_int: 0,
        min_wis: 17,
        cycle_mask_a_bit: CYCLE_A_BIT_KOR_REVAN_SHADOW,
        pillar: EpiphanyPillar::NatureOfTheForce,
        cond_script: "pr_pw_c7",
        act_script: "pr_pw_a7",
        xp_reward: 500,
        undivided_pts: 2,
        kreia_influence: 8,
        exile_opening: "[Wisdom 17] Drop the riddles, Kreia -- this tomb's darkness is only a keyhole. Listening past the visions, I can feel what Revan left to face in Unknown Space: centuries of deliberate Sith intent braiding every galactic war and wound into a clangorous rapture of echoes.",
        npc_speaker_1: "",
        npc_counter_1: "So... you did not merely survive the cave; you heard what rings beyond the edge of the map. Few who ever walked Korriban possessed the stillness to separate local ghosts from the choir waiting past the Rim.",
        exile_press: "Then every crusade from the Great Hyperspace War to Malachor has been feeding that choir. Whether you mean to break the Force or test me for what lies beyond, stop pretending these trials are small.",
        npc_speaker_2: "",
        npc_concession_2: "Nothing ahead of you is small, Exile. Guard that sight closely -- for the minds waiting in Unknown Space have spent centuries listening for an echo strong enough to answer them.",
        thesis_summary: "Beyond the Outer Rim, the True Sith Empire has spent centuries weaving the galaxy's repeating wars into a focused, clangorous rapture of echoes.",
    },
];

// Compile-time check that every epiphany script & resref respects Odyssey's 16-byte ASCII ResRef cap.
const _: () = {
    let mut i = 0;
    while i < PHILOSOPHICAL_EPIPHANIES.len() {
        let e = &PHILOSOPHICAL_EPIPHANIES[i];
        assert!(e.slot < 16);
        assert!(e.dlg_resref.len() <= 16);
        assert!(e.cond_script.len() <= 16);
        assert!(e.act_script.len() <= 16);
        i += 1;
    }
    let mut w = 0;
    while w < WISDOM_CYCLE_EPIPHANIES.len() {
        let e = &WISDOM_CYCLE_EPIPHANIES[w];
        assert!(e.slot < 8);
        assert!(e.dlg_resref.len() <= 16);
        assert!(e.cond_script.len() <= 16);
        assert!(e.act_script.len() <= 16);
        w += 1;
    }
    assert!(SCRIPT_ITHORIAN_RUTHLESS_DS.len() <= 16);
    assert!(SCRIPT_ITHORIAN_PRAGMATIC_PURPLE.len() <= 16);
    assert!(SCRIPT_HABAT_RUTHLESS_DS.len() <= 16);
    assert!(SCRIPT_HABAT_PRAGMATIC_PURPLE.len() <= 16);
    assert!(SCRIPT_MOZA_RUTHLESS_DS.len() <= 16);
    assert!(SCRIPT_MOZA_PRAGMATIC_PURPLE.len() <= 16);
};

// =================================================================================================
// 3. Persistent Global Helpers & Signed-i8 Faction Rep Compatibility
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for g in [
        GLOBAL_PHIL_EPIPH,
        GLOBAL_PHIL_EPIPH2,
        GLOBAL_PHIL_WIS_M,
        GLOBAL_PHIL_TIER,
        GLOBAL_PHIL_BONUS,
        GLOBAL_CYCLE_MASK_A,
        GLOBAL_CYCLE_MASK_B,
        GLOBAL_ALIGN_CHOICE_M,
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

/// OR-sets a locked `PR_CYCLE_MASK_A` discovery bit (`0x04..=0x40`) without touching sibling bits.
pub fn record_cycle_mask_a_bit(runner: &mut Runner, bit: u8) {
    if bit == 0 {
        return;
    }
    ensure_number_global(runner, GLOBAL_CYCLE_MASK_A);
    let cur = get_global(&runner.server, GLOBAL_CYCLE_MASK_A);
    if (cur & bit) == 0 {
        set_global(runner, GLOBAL_CYCLE_MASK_A, cur | bit);
    }
}

/// OR-sets a locked `PR_CYCLE_MASK_B` campaign verification bit without touching sibling bits.
pub fn record_cycle_mask_b_bit(runner: &mut Runner, bit: u8) {
    if bit == 0 {
        return;
    }
    ensure_number_global(runner, GLOBAL_CYCLE_MASK_B);
    let cur = get_global(&runner.server, GLOBAL_CYCLE_MASK_B);
    if (cur & bit) == 0 {
        set_global(runner, GLOBAL_CYCLE_MASK_B, cur | bit);
    }
}

/// Reads a locked cross-swarm faction reputation global (`PR_REP_*`) using the canonical signed `i8`
/// encoding (`0 = Neutral`, `-100..=+100`, NEVER biased-100).
pub fn read_signed_faction_rep(server: &Server, key: &str) -> i8 {
    (get_global(server, key) as i8).clamp(-100, 100)
}

/// Returns `true` if High-INT philosophical epiphany `slot` (`0..16`) has already been completed.
pub fn is_epiphany_unlocked(server: &Server, slot: u8) -> bool {
    if slot < 8 {
        (get_global(server, GLOBAL_PHIL_EPIPH) & (1u8 << slot)) != 0
    } else if slot < 16 {
        (get_global(server, GLOBAL_PHIL_EPIPH2) & (1u8 << (slot - 8))) != 0
    } else {
        false
    }
}

/// Returns `true` if paired High-WIS Cycle epiphany `slot` (`0..8`) has already been completed.
pub fn is_wisdom_epiphany_unlocked(server: &Server, slot: u8) -> bool {
    slot < 8 && (get_global(server, GLOBAL_PHIL_WIS_M) & (1u8 << slot)) != 0
}

/// Total number of High-INT and paired High-WIS philosophical epiphanies unlocked (`0..=24`).
pub fn unlocked_epiphany_count(server: &Server) -> u8 {
    let lo = get_global(server, GLOBAL_PHIL_EPIPH).count_ones() as u8;
    let hi = get_global(server, GLOBAL_PHIL_EPIPH2).count_ones() as u8;
    let wis = get_global(server, GLOBAL_PHIL_WIS_M).count_ones() as u8;
    lo.saturating_add(hi).saturating_add(wis)
}

/// Philosophical mastery tier title for `PR_PHIL_TIER`.
pub const fn epiphany_tier_title(tier: u8) -> &'static str {
    match tier {
        0 => "Unawakened",
        1 => "Awakened Dialectician",
        2 => "Architect of Echoes",
        _ => "Unchained Witness",
    }
}

fn mark_epiphany_unlocked(runner: &mut Runner, slot: u8) -> bool {
    ensure_globals(runner);
    if is_epiphany_unlocked(&runner.server, slot) {
        return false;
    }
    if slot < 8 {
        let cur = get_global(&runner.server, GLOBAL_PHIL_EPIPH);
        set_global(runner, GLOBAL_PHIL_EPIPH, cur | (1u8 << slot));
        true
    } else if slot < 16 {
        let cur = get_global(&runner.server, GLOBAL_PHIL_EPIPH2);
        set_global(runner, GLOBAL_PHIL_EPIPH2, cur | (1u8 << (slot - 8)));
        true
    } else {
        false
    }
}

fn mark_wisdom_epiphany_unlocked(runner: &mut Runner, slot: u8) -> bool {
    ensure_globals(runner);
    if slot >= 8 || is_wisdom_epiphany_unlocked(&runner.server, slot) {
        return false;
    }
    let cur = get_global(&runner.server, GLOBAL_PHIL_WIS_M);
    set_global(runner, GLOBAL_PHIL_WIS_M, cur | (1u8 << slot));
    true
}

// =================================================================================================
// 4. Effective Ability Evaluation (Base + Active Force/Stim Effects + Equipped Gear)
// =================================================================================================

fn effective_ability_score(runner: &Runner, creature_id: u32, gff_idx: usize, nw_ability: i32) -> u8 {
    let Some(c) = runner.creature_of(creature_id) else {
        return 10;
    };
    let base = c.data.stats.abilities.get(gff_idx).copied().unwrap_or(10);
    let mut effect_delta: i32 = 0;
    let mut has_effect_bonus = false;
    for eff in &c.data.effects {
        if eff.kind == EFFECT_ABILITY_INCREASE && eff.int(0) == nw_ability {
            effect_delta += eff.int(1);
            has_effect_bonus = true;
        } else if eff.kind == EFFECT_ABILITY_DECREASE && eff.int(0) == nw_ability {
            effect_delta -= eff.int(1);
        }
    }
    let mut item_delta: i32 = 0;
    if !has_effect_bonus {
        for (_slot, item) in &c.data.equipment {
            for prop in &item.properties[0] {
                if prop.kind == ITEM_PROP_ABILITY_BONUS && i32::from(prop.subtype) == nw_ability {
                    item_delta += i32::from(prop.cost_value);
                }
            }
        }
    }
    (i32::from(base) + effect_delta + item_delta).clamp(3, 99) as u8
}

/// Evaluates the Exile's live effective Intelligence (base + active buffs + equipped implants/gear).
pub fn exile_effective_intelligence(runner: &Runner) -> u8 {
    let Some(exile) = exile_pc(runner) else {
        return 10;
    };
    effective_ability_score(runner, exile, GFF_ABILITY_INT, NW_ABILITY_INT)
}

/// Evaluates the Exile's live effective Wisdom (base + active buffs + equipped implants/gear).
pub fn exile_effective_wisdom(runner: &Runner) -> u8 {
    let Some(exile) = exile_pc(runner) else {
        return 10;
    };
    effective_ability_score(runner, exile, GFF_ABILITY_WIS, NW_ABILITY_WIS)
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

fn shift_exile_dark_side(runner: &mut Runner, owner: u32, points: i32) {
    if points <= 0 {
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
            Value::Int(ALIGN_DARK),
            Value::Int(points),
            Value::Int(0),
        ],
        owner,
    );
}

fn adjust_kreia_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    // NPC_KREIA == 6 in PARTYTABLE.res `influence` array.
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut()
        && let Some(slot) = table.influence.get_mut(6)
    {
        let prev = *slot as i32;
        let cur = if prev < 0 { 50 } else { prev as i64 };
        *slot = (cur + i64::from(delta)).clamp(0, 100);
        if delta > 0 {
            runner.server.summary_events.push((9, 6));
        } else {
            runner.server.summary_events.push((10, 6));
        }
        Some(prev)
    } else {
        None
    };
    if let Some(prev) = prev_raw {
        crate::party_world::record_kreia_influence_delta(runner, prev, delta);
    }
}

fn grant_permanent_ability_point(runner: &mut Runner, gff_idx: usize, rules_mod_idx: usize) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    let nw_ability = rules_mod_idx as i32;
    let prev_eff = effective_ability_score(runner, exile, gff_idx, nw_ability);
    let prev_eff_mod = (i32::from(prev_eff) - 10).div_euclid(2);
    let cur_mod = runner
        .creature_of(exile)
        .map_or(0, |c| i32::from(c.data.stats.rules.ability_modifiers[rules_mod_idx]));
    // Preserve any active implant/buff modifier above the computed effective score.
    let untracked_bonus = (cur_mod - prev_eff_mod).max(0);
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        let next = c.data.stats.abilities[gff_idx].saturating_add(1).min(50);
        c.data.stats.abilities[gff_idx] = next;
    } else {
        return false;
    }
    let next_eff = effective_ability_score(runner, exile, gff_idx, nw_ability);
    let next_eff_mod = (i32::from(next_eff) - 10).div_euclid(2);
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.stats.rules.ability_modifiers[rules_mod_idx] =
            (next_eff_mod + untracked_bonus).clamp(-10, 40) as i8;
        true
    } else {
        false
    }
}

fn grant_permanent_max_fp(runner: &mut Runner, bonus_fp: u16) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.bonus_force_points = c.data.bonus_force_points.saturating_add(u32::from(bonus_fp));
        c.data.stats.rules.current_force_points = c
            .data
            .stats
            .rules
            .current_force_points
            .saturating_add(bonus_fp as i16);
        runner.server.summary_events.push((0xb, u32::from(bonus_fp)));
        true
    } else {
        false
    }
}

/// Synchronizes `PR_PHIL_TIER` and idempotently awards permanent mastery tier bonuses:
/// - Tier 1 (`>= 2` epiphanies): *Awakened Dialectician* (`+1` permanent INT once, `+250 XP`)
/// - Tier 2 (`>= 4` epiphanies): *Architect of Echoes* (`+1` permanent WIS once, `+1` Purple, `+500 XP`)
/// - Tier 3 (`>= 6` epiphanies): *Unchained Witness* (`+10` permanent Max FP once, `+2` Purple, `+750 XP`)
pub fn sync_epiphany_tiers(runner: &mut Runner, owner: u32) -> u8 {
    ensure_globals(runner);
    let count = unlocked_epiphany_count(&runner.server);
    let mut bonus_mask = get_global(&runner.server, GLOBAL_PHIL_BONUS);
    let mut tier = get_global(&runner.server, GLOBAL_PHIL_TIER);

    if count >= TIER_1_THRESHOLD {
        tier = tier.max(1);
        if (bonus_mask & BONUS_BIT_TIER1_INT) == 0 {
            let _ = grant_permanent_ability_point(runner, GFF_ABILITY_INT, NW_ABILITY_INT as usize);
            award_xp_to_exile(runner, owner, 250);
            bonus_mask |= BONUS_BIT_TIER1_INT;
            set_global(runner, GLOBAL_PHIL_BONUS, bonus_mask);
            println!("torment_philosophy: Tier 1 Awakened Dialectician reached (+1 INT, +250 XP)");
        }
    }
    if count >= TIER_2_THRESHOLD {
        tier = tier.max(2);
        if (bonus_mask & BONUS_BIT_TIER2_WIS) == 0 {
            let _ = grant_permanent_ability_point(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS as usize);
            award_undivided_alignment(runner, 1);
            award_xp_to_exile(runner, owner, 500);
            bonus_mask |= BONUS_BIT_TIER2_WIS;
            set_global(runner, GLOBAL_PHIL_BONUS, bonus_mask);
            println!("torment_philosophy: Tier 2 Architect of Echoes reached (+1 WIS, +1 Purple, +500 XP)");
        }
    }
    if count >= TIER_3_THRESHOLD {
        tier = tier.max(3);
        if (bonus_mask & BONUS_BIT_TIER3_MAX_FP) == 0 {
            let _ = grant_permanent_max_fp(runner, TIER_3_MAX_FP_BONUS);
            award_undivided_alignment(runner, 2);
            award_xp_to_exile(runner, owner, 750);
            bonus_mask |= BONUS_BIT_TIER3_MAX_FP;
            set_global(runner, GLOBAL_PHIL_BONUS, bonus_mask);
            println!("torment_philosophy: Tier 3 Unchained Witness reached (+10 Max FP, +2 Purple, +750 XP)");
        }
    }
    set_global(runner, GLOBAL_PHIL_TIER, tier);
    if tier >= 3 {
        record_cycle_mask_b_bit(runner, CYCLE_B_BIT_TORMENT_MASTERY);
    }
    tier
}

/// Builds a clean pure-ASCII summary of the Exile's unlocked philosophical epiphanies for logs/HUD.
pub fn epiphany_dossier_summary(server: &Server) -> String {
    let count = unlocked_epiphany_count(server);
    let total = PHILOSOPHICAL_EPIPHANIES.len() + WISDOM_CYCLE_EPIPHANIES.len();
    let tier = get_global(server, GLOBAL_PHIL_TIER);
    let undiv = get_global(server, GLOBAL_UNDIVIDED_PTS);
    let telos_int_bits = get_global(server, GLOBAL_TEL_INT_EPIPH) & 0x07;
    let cycle_a_bits = get_global(server, GLOBAL_CYCLE_MASK_A).count_ones();
    let mut lines = vec![format!(
        "PHILOSOPHICAL EPIPHANIES: {}/{} | TIER {} ({}) | UNDIVIDED PTS: {} | TELOS INT CLUES: {} | CYCLE ECHOES: {}",
        count,
        total,
        tier,
        epiphany_tier_title(tier),
        undiv,
        telos_int_bits.count_ones(),
        cycle_a_bits
    )];
    for spec in PHILOSOPHICAL_EPIPHANIES {
        if is_epiphany_unlocked(server, spec.slot) {
            lines.push(format!(
                "- [{}] {} ({}): {}",
                spec.pillar.label(),
                spec.title,
                spec.module,
                spec.thesis_summary
            ));
        }
    }
    for spec in WISDOM_CYCLE_EPIPHANIES {
        if is_wisdom_epiphany_unlocked(server, spec.slot) {
            lines.push(format!(
                "- [WIS/{}] {} ({}): {}",
                spec.pillar.label(),
                spec.title,
                spec.module,
                spec.thesis_summary
            ));
        }
    }
    lines.join("\n")
}

// =================================================================================================
// 5. Custom Dialogue Script Dispatcher (`dialogue::run_vm` hook)
// =================================================================================================

fn mark_ithorian_pragmatic_bit(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_ALIGN_CHOICE_M);
    let cur = get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M);
    set_global(
        runner,
        GLOBAL_ALIGN_CHOICE_M,
        cur | CHOICE_BIT_TELOS_ITHORIAN_PRAGMATIC,
    );
}

/// Dispatches High-INT & paired High-WIS philosophical epiphany conditionals/actions
/// (`pr_ph_c0..9` / `pr_ph_a0..9`, `pr_pw_c0..7` / `pr_pw_a0..7`) and live `204tel` Chodo Habat /
/// Moza brutal Dark Side & Purple scripts (`pr_ac_ith_*`, `pr_tp_*`).
///
/// Every epiphany action script runs strictly on the second-beat commit reply node (`r_press`) so
/// Escape-aborting during the opening beat never grants XP, Purple points, or `PR_CYCLE_MASK_A/B` bits.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    // 1. High-INT Philosophical Epiphany conditional & action scripts (`pr_ph_c0..9`, `pr_ph_a0..9`)
    for spec in PHILOSOPHICAL_EPIPHANIES {
        if name == spec.cond_script {
            let not_done = !is_epiphany_unlocked(&runner.server, spec.slot);
            let int_ok = spec.min_int == 0 || exile_effective_intelligence(runner) >= spec.min_int;
            let wis_ok = spec.min_wis == 0 || exile_effective_wisdom(runner) >= spec.min_wis;
            return Some(Some(i32::from(not_done && int_ok && wis_ok)));
        }
        if name == spec.act_script {
            if mark_epiphany_unlocked(runner, spec.slot) {
                record_cycle_mask_a_bit(runner, spec.cycle_mask_a_bit);
                award_xp_to_exile(runner, owner, spec.xp_reward);
                if spec.undivided_pts > 0 {
                    award_undivided_alignment(runner, spec.undivided_pts);
                }
                if spec.kreia_influence != 0 {
                    adjust_kreia_influence(runner, spec.kreia_influence);
                }
                let tier = sync_epiphany_tiers(runner, owner);
                println!(
                    "torment_philosophy: unlocked INT '{}' (slot {}, {}, +{} XP, +{} Purple, cycleA={:#04x}, tier={})",
                    spec.title,
                    spec.slot,
                    spec.module,
                    spec.xp_reward,
                    spec.undivided_pts,
                    spec.cycle_mask_a_bit,
                    tier
                );
            }
            return Some(None);
        }
    }

    // 2. Paired High-WIS Cycle & Echo conditional & action scripts (`pr_pw_c0..7`, `pr_pw_a0..7`)
    for spec in WISDOM_CYCLE_EPIPHANIES {
        if name == spec.cond_script {
            let not_done = !is_wisdom_epiphany_unlocked(&runner.server, spec.slot);
            let int_ok = spec.min_int == 0 || exile_effective_intelligence(runner) >= spec.min_int;
            let wis_ok = spec.min_wis == 0 || exile_effective_wisdom(runner) >= spec.min_wis;
            return Some(Some(i32::from(not_done && int_ok && wis_ok)));
        }
        if name == spec.act_script {
            if mark_wisdom_epiphany_unlocked(runner, spec.slot) {
                record_cycle_mask_a_bit(runner, spec.cycle_mask_a_bit);
                award_xp_to_exile(runner, owner, spec.xp_reward);
                if spec.undivided_pts > 0 {
                    award_undivided_alignment(runner, spec.undivided_pts);
                }
                if spec.kreia_influence != 0 {
                    adjust_kreia_influence(runner, spec.kreia_influence);
                }
                let tier = sync_epiphany_tiers(runner, owner);
                println!(
                    "torment_philosophy: unlocked WIS '{}' (slot {}, {}, +{} XP, +{} Purple, cycleA={:#04x}, tier={})",
                    spec.title,
                    spec.slot,
                    spec.module,
                    spec.xp_reward,
                    spec.undivided_pts,
                    spec.cycle_mask_a_bit,
                    tier
                );
            }
            return Some(None);
        }
    }

    // 2. Live `204tel` Brutal/Judgmental Dark Side & Sovereign Purple scripts (honoring PR_ALIGN_CHOICE_M bit 4)
    match name {
        SCRIPT_ITHORIAN_RUTHLESS_DS | SCRIPT_HABAT_RUTHLESS_DS => {
            shift_exile_dark_side(runner, owner, ITHORIAN_RUTHLESS_DARK_PTS);
            mark_ithorian_pragmatic_bit(runner);
            println!(
                "torment_philosophy: ran {} (Dark +{}, PR_ALIGN_CHOICE_M={:#04x})",
                name,
                ITHORIAN_RUTHLESS_DARK_PTS,
                get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M)
            );
            Some(None)
        }
        SCRIPT_MOZA_RUTHLESS_DS => {
            shift_exile_dark_side(runner, owner, MOZA_ASSAULT_DARK_PTS);
            mark_ithorian_pragmatic_bit(runner);
            println!(
                "torment_philosophy: ran {} (Dark +{}, PR_ALIGN_CHOICE_M={:#04x})",
                name,
                MOZA_ASSAULT_DARK_PTS,
                get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M)
            );
            Some(None)
        }
        SCRIPT_ITHORIAN_PRAGMATIC_PURPLE
        | SCRIPT_HABAT_PRAGMATIC_PURPLE
        | SCRIPT_MOZA_PRAGMATIC_PURPLE => {
            award_undivided_alignment(runner, ITHORIAN_PURPLE_PTS);
            mark_ithorian_pragmatic_bit(runner);
            println!(
                "torment_philosophy: ran {} (Purple +{}, PR_UNDIVIDED_PTS={}, PR_ALIGN_CHOICE_M={:#04x})",
                name,
                ITHORIAN_PURPLE_PTS,
                get_global(&runner.server, GLOBAL_UNDIVIDED_PTS),
                get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M)
            );
            Some(None)
        }
        _ => None,
    }
}

// =================================================================================================
// 6. Non-Destructive In-Memory DLG Patcher Helpers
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

fn reply_node_with_script2(
    text: &str,
    script: &str,
    script2: &str,
    params2: [i32; 5],
    links: Vec<Link>,
) -> Node {
    let mut n = reply_node(text, script, links);
    n.script2 = res(script2);
    n.params2 = params2;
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

fn append_entry_link(dlg: &mut Dlg, entry_idx: usize, link_item: Link) {
    if let Some(entry) = dlg.entries.get_mut(entry_idx)
        && !entry.links.iter().any(|l| l.index == link_item.index)
    {
        entry.links.push(link_item);
        entry.link_count = entry.links.len() as u32;
    }
}

fn prepend_entry_link(dlg: &mut Dlg, entry_idx: usize, link_item: Link) {
    if let Some(entry) = dlg.entries.get_mut(entry_idx)
        && !entry.links.iter().any(|l| l.index == link_item.index)
    {
        entry.links.insert(0, link_item);
        entry.link_count = entry.links.len() as u32;
    }
}

// =================================================================================================
// 7. Master In-Memory DLG Patcher (`dialogue::load` hook)
// =================================================================================================

/// Patches supported dialogues in-memory without touching any retail game file on disk:
/// - **High-INT Philosophical Epiphanies:** `atris`, `kreia`, `kreiatch`, `605kreia`, `650jedi`,
///   `mandalore`, `kavar`, `malak`, `kreia_tm`.
/// - **Live `204tel` Ruthless Dark Side / Purple Wiring:** `204habat`, `204moza`.
///
/// Strictly leaves `kreia_vs`, `rodkill`, `233mrcd`, `233mrcc`, and `851medit` untouched!
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    let key = resref.to_ascii_lowercase();
    let has_epiph = PHILOSOPHICAL_EPIPHANIES
        .iter()
        .chain(WISDOM_CYCLE_EPIPHANIES.iter())
        .any(|e| e.dlg_resref.eq_ignore_ascii_case(&key));
    let is_204 = matches!(key.as_str(), "204habat" | "204moza");
    if !has_epiph && !is_204 {
        return None;
    }

    let mut patched = vanilla.clone();
    if has_epiph {
        apply_epiphany_hooks_for_dlg(&key, &mut patched);
    }
    match key.as_str() {
        "204habat" => apply_204habat_ruthless_hooks(&mut patched),
        "204moza" => apply_204moza_ruthless_hooks(&mut patched),
        _ => {}
    }
    Some(patched)
}

fn apply_epiphany_hooks_for_dlg(resref_lower: &str, dlg: &mut Dlg) {
    // Snapshot every original entry's vanilla/TSLRCM reply links BEFORE injecting ANY INT or WIS
    // epiphany so paired INT + WIS exchanges on the same entry NEVER leak sibling injected links!
    let orig_entry_links: Vec<Vec<Link>> = dlg.entries.iter().map(|e| e.links.clone()).collect();
    let orig_entry_len = orig_entry_links.len();

    for spec in PHILOSOPHICAL_EPIPHANIES
        .iter()
        .chain(WISDOM_CYCLE_EPIPHANIES.iter())
    {
        if !spec.dlg_resref.eq_ignore_ascii_case(resref_lower) {
            continue;
        }
        // Idempotent guard: never inject twice.
        if dlg_has_reply_text(dlg, spec.exile_opening) {
            continue;
        }
        // Collect all valid original target entries present in this DLG (handles Vanilla vs TSLRCM smoothly).
        let valid_targets: Vec<usize> = spec
            .target_entries
            .iter()
            .copied()
            .filter(|&idx| idx < orig_entry_len)
            .collect();
        if valid_targets.is_empty() {
            continue;
        }

        // Preserve the primary target entry's exact vanilla/TSLRCM reply links on Beat 2 (`E_CONCESSION`)
        // so after finishing the philosophical cross-examination, the player continues the scene
        // seamlessly with every vanilla reply, conditional, and plot script intact -- zero sibling bleed!
        let continuation_source_idx = if resref_lower == "kreia" && orig_entry_len > 87 {
            87
        } else {
            valid_targets[0]
        };
        let preserved_links = orig_entry_links[continuation_source_idx].clone();

        // Build Escape-safe 2-beat Socratic chain (sound = "", no_vo = 1 per Rule 10):
        //   R_OPENING [Active=cond_script, Script=""] -> E_COUNTER_1 -> R_PRESS [Script=act_script] -> E_CONCESSION_2 -> (preserved vanilla links)
        let e_concession_idx = push_entry(
            dlg,
            entry_node(
                spec.npc_speaker_2,
                spec.npc_concession_2,
                "",
                preserved_links,
            ),
        );
        let r_press_idx = push_reply(
            dlg,
            reply_node(spec.exile_press, spec.act_script, vec![rlink(e_concession_idx)]),
        );
        let e_counter_idx = push_entry(
            dlg,
            entry_node(
                spec.npc_speaker_1,
                spec.npc_counter_1,
                "",
                vec![rlink(r_press_idx)],
            ),
        );
        let r_opening_idx = push_reply(
            dlg,
            reply_node(spec.exile_opening, "", vec![rlink(e_counter_idx)]),
        );

        let gated_link = link(r_opening_idx, spec.cond_script);
        for target_idx in valid_targets {
            prepend_entry_link(dlg, target_idx, gated_link.clone());
        }
    }
}

// =================================================================================================
// 8. Live `204tel` Chodo Habat (`204habat.dlg`) & Moza (`204moza.dlg`) Brutal DS / Purple Wiring
// =================================================================================================

fn inject_204_reply(
    dlg: &mut Dlg,
    target_entry: usize,
    player_line: &str,
    npc_reaction: &str,
    script: &str,
    script2: Option<(&str, [i32; 5])>,
    continue_links: Vec<Link>,
) {
    if target_entry >= dlg.entries.len() || dlg_has_reply_text(dlg, player_line) {
        return;
    }
    let cont_reply = push_reply(dlg, reply_node("", "", continue_links));
    let npc_entry = push_entry(
        dlg,
        entry_node("", npc_reaction, "", vec![rlink(cont_reply)]),
    );
    let reply = match script2 {
        Some((s2, p2)) => reply_node_with_script2(player_line, script, s2, p2, vec![rlink(npc_entry)]),
        None => reply_node(player_line, script, vec![rlink(npc_entry)]),
    };
    let r_idx = push_reply(dlg, reply);
    append_entry_link(dlg, target_entry, rlink(r_idx));
}

/// Live in-memory augmentation for `204tel/204habat.dlg` (Chodo Habat):
/// - `E021`: Ruthless Dark Side & Purple options while claiming the shuttle/Bao-Dur lead (`-> E24/E23`).
/// - `E079`: Ruthless Dark Side (`+8 DS`) & Purple (`+1 Undivided`) replies after Exchange bloodshed (`-> E82`).
/// - `E080`: Ruthless Dark Side (`+8 DS`) pragmatism rejecting credit pettiness (`-> E82`).
/// - `E085`: Ruthless Dark Side & Purple acceptance of the Czerka mainframe heist (`script2 = a_set204habat(10)` -> `E92`).
/// - `E231`: Ruthless Dark Side & Purple post-rescue finale replacing the forced `+5 LS` vs. petty extortion trap (`-> E236`).
pub fn apply_204habat_ruthless_hooks(dlg: &mut Dlg) {
    // 1. E021 -- After breaking Czerka's hold (preserves E24/E23 continuation into Bao-Dur briefing).
    if dlg.entries.len() > 24 {
        let e21_next = vec![rlink(24), rlink(23)];
        inject_204_reply(
            dlg,
            21,
            "Czerka fell because weak managers mistook credits for strength. Do not confuse my usefulness for charity, Chodo -- you owe me a ship and a clear path to the surface.",
            "Your coldness unsettles me, Exile, yet you kept your word where others sold us out. I will honor mine -- hear where your trail leads.",
            SCRIPT_HABAT_RUTHLESS_DS,
            None,
            e21_next.clone(),
        );
        inject_204_reply(
            dlg,
            21,
            "Czerka was rotting this station from within; removing them was necessity, not virtue. Now fulfill your half of our bargain.",
            "A stark measure of the galaxy, yet an honest one. Come -- let us settle what I owe you.",
            SCRIPT_HABAT_PRAGMATIC_PURPLE,
            None,
            e21_next,
        );
    }

    // 2. E079 -- Post-Exchange confrontation (vanilla fires `a_give_quest_ls` with only polite/greedy replies).
    if dlg.entries.len() > 82 {
        inject_204_reply(
            dlg,
            79,
            "Blood was spilled because passive weaklings invite predators, Chodo. Keep your pity -- I tear down Czerka and the Exchange because parasites disgust me, not for your blessing. Tell me what remains.",
            "Your anger cuts deep, Exile... yet I cannot deny that Czerka's ruthlessness answers only to strength. Listen closely, then, to what still threatens Telos.",
            SCRIPT_ITHORIAN_RUTHLESS_DS,
            None,
            vec![rlink(82)],
        );
        inject_204_reply(
            dlg,
            79,
            "They drew weapons and paid the price. Sentiment will not restore a dead world, Chodo -- discipline will. Tell me what remains.",
            "A hard truth, spoken without malice. Perhaps Telos does need a steadier hand than ours to endure what comes next.",
            SCRIPT_ITHORIAN_PRAGMATIC_PURPLE,
            None,
            vec![rlink(82)],
        );

        // 3. E080 -- Negotiating the final Ithorian task without petty extortion.
        inject_204_reply(
            dlg,
            80,
            "I am not rebuilding Telos for your herd's conscience. Czerka is incompetent rot, and a planet rebuilt under your debt owes its spine to me. Name the final task.",
            "You speak like a conqueror, yet your blade still shields our work. So be it -- hear what must be done.",
            SCRIPT_ITHORIAN_RUTHLESS_DS,
            None,
            vec![rlink(82)],
        );
    }

    // 4. E085 -- Accepting the Czerka mainframe heist (`script2 = a_set204habat(10)` -> `E92`).
    if dlg.entries.len() > 92 {
        let habat_10 = [10, 0, 0, 0, 0];
        inject_204_reply(
            dlg,
            85,
            "I will gut Czerka's hold on this station because I despise corporate parasites hiding behind Republic law. Give me the target and stay out of the blast radius.",
            "Then take the details and move carefully -- Czerka's mainframe is their strongest shield.",
            SCRIPT_HABAT_RUTHLESS_DS,
            Some(("a_set204habat", habat_10)),
            vec![rlink(92)],
        );
        inject_204_reply(
            dlg,
            85,
            "Corrupt institutions collapse only when someone rips open the ledgers they hide behind. I will break Czerka's grip on Telos -- tell me where the records sit.",
            "Then listen well, Exile. Every day they hold those files is another day Telos suffocates.",
            SCRIPT_HABAT_PRAGMATIC_PURPLE,
            Some(("a_set204habat", habat_10)),
            vec![rlink(92)],
        );
    }

    // 5. E231 -- Post-mercenary-rescue finale (`a_chodo(4)`, vanilla forces `+5 LS` or begging for credits).
    if dlg.entries.len() > 236 {
        inject_204_reply(
            dlg,
            231,
            "Keep your credits, Chodo. Czerka sent assassins into your compound because they believed weakness had no teeth -- now they know otherwise. Remember whose hand kept your herd breathing.",
            "We will not forget it, Exile... though I pray the anger behind your strength does not consume you before your search ends.",
            SCRIPT_HABAT_RUTHLESS_DS,
            None,
            vec![rlink(236)],
        );
        inject_204_reply(
            dlg,
            231,
            "Keep your credits for Telos. Your debt is settled by restoring this world properly -- see that Czerka never gets another foothold here.",
            "You ask for endurance rather than praise. My herd will honor that charge.",
            SCRIPT_HABAT_PRAGMATIC_PURPLE,
            None,
            vec![rlink(236)],
        );
    }
}

/// Live in-memory augmentation for `204tel/204moza.dlg` (Moza):
/// - `E000`: Ruthless Dark Side condemnation of passivity toward Czerka mercenaries; terminates
///   cleanly with empty links (NEVER chains into retail `E001` blaster non-sequitur!).
/// - `E019`: Ruthless Dark Side (`+6 DS`) & Purple (`+1 Undivided`) responses when taking the
///   passkey to repel the Czerka assault (`script2 = a_local_set(30)` matching vanilla `R026`!).
pub fn apply_204moza_ruthless_hooks(dlg: &mut Dlg) {
    // 1. E000 -- General Ithorian compound conversation (clean exit: empty continuation links!).
    if !dlg.entries.is_empty() {
        inject_204_reply(
            dlg,
            0,
            "Your mercy toward Czerka's hired vermin is what keeps them circling your doors. Stop pleading with parasites and let someone who knows how to finish a war handle them.",
            "I... I cannot approve of hatred, Exile, yet I fear our patience has nearly cost us everything. Speak with Chodo -- he will not turn away your aid.",
            SCRIPT_ITHORIAN_RUTHLESS_DS,
            None,
            Vec::new(),
        );
    }

    // 2. E019 -- Active Czerka mercenary assault passkey handoff (`script2 = a_local_set(30)`).
    if dlg.entries.len() > 19 {
        let local_30 = [30, 0, 0, 0, 0];
        inject_204_reply(
            dlg,
            19,
            "Step aside, Moza. Czerka sent hired killers into your hall because they thought you were helpless -- I am going to paint the walls with them until nobody forgets the mistake.",
            "May the Force steady your hand... hurry, before they reach Chodo!",
            SCRIPT_MOZA_RUTHLESS_DS,
            Some(("a_local_set", local_30)),
            Vec::new(),
        );
        inject_204_reply(
            dlg,
            19,
            "Give me the passkey and keep your people behind cover. I will end the assault cleanly.",
            "Thank you, Exile. Please -- Chodo's chamber lies straight ahead!",
            SCRIPT_MOZA_PRAGMATIC_PURPLE,
            Some(("a_local_set", local_30)),
            Vec::new(),
        );
    }
}

/// Convenience export confirming the Purple summary wire event (`6` = `SUMMARY_EVENT_UNDIVIDED`).
pub const fn purple_summary_event_kind() -> u8 {
    SUMMARY_EVENT_UNDIVIDED
}

// =================================================================================================
// 9. Unit & Retail Verification Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_world::effects::{Effect, GameEffect};

    fn blank_dlg(resref: &str, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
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
            starting_count: 1,
            starting: vec![rlink(0)],
            starting_allocated: true,
            stunts: Vec::new(),
            stunt_count: 0,
            angle_cycle: cycle,
            second_cycle: cycle,
        }
    }

    fn synthetic_dlg(resref: &str, entry_count: usize, reply_count: usize) -> Dlg {
        let mut entries: Vec<Node> = (0..entry_count)
            .map(|i| entry_node("", &format!("E{i}"), "", vec![rlink(0)]))
            .collect();
        let replies: Vec<Node> = (0..reply_count)
            .map(|i| reply_node(&format!("R{i}"), "", vec![]))
            .collect();
        if let Some(e0) = entries.first_mut() {
            e0.links = vec![rlink(0)];
            e0.link_count = 1;
        }
        blank_dlg(resref, entries, replies)
    }

    fn test_runner_with_exile(module: &str, base_int: u8, base_wis: u8, good_evil: u16) -> (Runner, u32) {
        let mut s = Server::blank_for_test();
        s.module.name = module.to_string();
        s.module.entry_area = module.to_string();
        let pc_id = ObjectId(0x8000_0000);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = good_evil;
        pc.stats.abilities = [10, 10, base_int, base_wis, 10, 10];
        pc.stats.rules.current_force_points = 40;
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

    #[test]
    fn globals_resrefs_and_prose_obey_strict_engine_and_ascii_invariants() {
        assert_eq!(purple_summary_event_kind(), 6);

        // All GLOBALVARS.res names <= 21 ASCII bytes.
        for g in [
            GLOBAL_PHIL_EPIPH,
            GLOBAL_PHIL_EPIPH2,
            GLOBAL_PHIL_WIS_M,
            GLOBAL_PHIL_TIER,
            GLOBAL_PHIL_BONUS,
            GLOBAL_CYCLE_MASK_A,
            GLOBAL_CYCLE_MASK_B,
            GLOBAL_ALIGN_CHOICE_M,
            GLOBAL_TEL_INT_EPIPH,
        ]
        .into_iter()
        .chain(LOCKED_FACTION_REP_GLOBALS)
        {
            assert!(g.len() <= 21 && g.is_ascii(), "global {g} violates 21-byte ASCII cap");
        }

        // All 10 INT + 8 WIS epiphany hooks have unique slots, <= 16 lowercase ASCII script/dlg names,
        // pure 7-bit ASCII prose, zero Markdown '*', and zero raw '{...}' stage tags.
        let mut seen_int_slots = 0u16;
        let mut seen_wis_slots = 0u8;
        let check_prose = |label: &str, text: &str| {
            assert!(text.is_ascii(), "{label} has non-ASCII bytes: {text}");
            assert!(!text.contains('*'), "{label} has Markdown '*': {text}");
            assert!(!text.contains('{') && !text.contains('}'), "{label} has raw stage braces: {text}");
            assert!(!text.trim().is_empty(), "{label} must not be empty");
        };

        assert_eq!(PHILOSOPHICAL_EPIPHANIES.len(), 10);
        for spec in PHILOSOPHICAL_EPIPHANIES {
            assert_eq!(seen_int_slots & (1 << spec.slot), 0, "duplicate INT slot {}", spec.slot);
            seen_int_slots |= 1 << spec.slot;
            for r in [spec.dlg_resref, spec.cond_script, spec.act_script] {
                assert!(
                    r.len() <= 16 && r.is_ascii() && r == r.to_ascii_lowercase(),
                    "bad resref {r}"
                );
            }
            assert!(spec.min_int >= 15 && spec.min_int <= 18);
            assert!(spec.exile_opening.starts_with("[Intelligence "));
            check_prose(&format!("{}.opening", spec.id), spec.exile_opening);
            check_prose(&format!("{}.counter1", spec.id), spec.npc_counter_1);
            check_prose(&format!("{}.press", spec.id), spec.exile_press);
            check_prose(&format!("{}.concession2", spec.id), spec.npc_concession_2);
            check_prose(&format!("{}.thesis", spec.id), spec.thesis_summary);
        }

        assert_eq!(WISDOM_CYCLE_EPIPHANIES.len(), 8);
        let mut combined_cycle_a = 0u8;
        for spec in WISDOM_CYCLE_EPIPHANIES {
            assert_eq!(seen_wis_slots & (1 << spec.slot), 0, "duplicate WIS slot {}", spec.slot);
            seen_wis_slots |= 1 << spec.slot;
            for r in [spec.dlg_resref, spec.cond_script, spec.act_script] {
                assert!(
                    r.len() <= 16 && r.is_ascii() && r == r.to_ascii_lowercase(),
                    "bad WIS resref {r}"
                );
            }
            assert!(spec.min_wis >= 14 && spec.min_wis <= 17);
            assert!(spec.cycle_mask_a_bit != 0, "{} must write a PR_CYCLE_MASK_A bit", spec.id);
            combined_cycle_a |= spec.cycle_mask_a_bit;
            assert!(spec.exile_opening.starts_with("[Wisdom "));
            check_prose(&format!("{}.opening", spec.id), spec.exile_opening);
            check_prose(&format!("{}.counter1", spec.id), spec.npc_counter_1);
            check_prose(&format!("{}.press", spec.id), spec.exile_press);
            check_prose(&format!("{}.concession2", spec.id), spec.npc_concession_2);
            check_prose(&format!("{}.thesis", spec.id), spec.thesis_summary);
        }
        assert_eq!(
            combined_cycle_a,
            CYCLE_A_BIT_POLAR_CRUSADES
                | CYCLE_A_BIT_NAR_SUFFERING
                | CYCLE_A_BIT_MAND_WAR_CYCLE
                | CYCLE_A_BIT_DAN_CADENCE
                | CYCLE_A_BIT_KOR_REVAN_SHADOW,
            "WIS ladder must cover all 5 planetary PR_CYCLE_MASK_A bits (0x04..=0x40)"
        );

        // Verify every injected 204habat & 204moza reply/reaction is pure 7-bit ASCII, no '*', no '{}'.
        for (name, ec, rc) in [("204habat", 241, 268), ("204moza", 33, 35)] {
            let patched = patch_dialogue_if_needed(name, &synthetic_dlg(name, ec, rc)).unwrap();
            for (i, n) in patched.entries.iter().enumerate() {
                if let Some(lt) = &n.text {
                    for (_, b) in &lt.strings {
                        let s = std::str::from_utf8(b).unwrap();
                        check_prose(&format!("{name}.E{i}"), s);
                    }
                }
            }
            for (i, n) in patched.replies.iter().enumerate() {
                if let Some(lt) = &n.text {
                    for (_, b) in &lt.strings {
                        let s = std::str::from_utf8(b).unwrap();
                        if !s.is_empty() {
                            check_prose(&format!("{name}.R{i}"), s);
                        }
                    }
                }
            }
        }

        // Zero overlap with 7b4daae5-owned DLGs!
        for forbidden in ["kreia_vs", "rodkill", "233mrcd", "233mrcc", "851medit"] {
            let dummy = synthetic_dlg(forbidden, 40, 60);
            assert!(
                patch_dialogue_if_needed(forbidden, &dummy).is_none(),
                "torment_philosophy must NEVER patch 7b4daae5/undivided DLG `{forbidden}`"
            );
        }
    }

    #[test]
    fn high_int_gate_respects_base_score_active_buffs_and_one_time_completion() {
        let (mut runner, pc_id) = test_runner_with_exile("262tel", 14, 12, 50);

        // Slot 0 (atris, INT 16): fails at INT 14
        assert_eq!(exile_effective_intelligence(&runner), 14);
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ph_c0", pc_id), Some(Some(0)));

        // Adding Force Valor / stim EFFECT_ABILITY_INCREASE (+2 INT) raises effective INT to 16 -> passes!
        let mut ge = GameEffect::new(1, 0);
        ge.kind = EFFECT_ABILITY_INCREASE;
        ge.set_num_integers(2);
        ge.set_int(0, NW_ABILITY_INT);
        ge.set_int(1, 2);
        let eff = Effect::of(ge);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.effects.push(eff);
        }
        assert_eq!(exile_effective_intelligence(&runner), 16);
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ph_c0", pc_id), Some(Some(1)));

        // Firing action script unlocks slot 0, awards +350 XP and +1 Purple without shifting 0..100 alignment!
        runner.server.summary_events.clear();
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ph_a0", pc_id), Some(None));
        assert!(is_epiphany_unlocked(&runner.server, 0));
        assert_eq!(unlocked_epiphany_count(&runner.server), 1);
        assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 1);
        assert_eq!(
            runner.server.summary_events,
            vec![(2, 350), (SUMMARY_EVENT_UNDIVIDED, 1)],
            "must emit both XP (event 2) and Purple Undivided (event 6) summary notices"
        );
        let pc = runner.creature_of(pc_id).unwrap();
        assert_eq!(pc.data.stats.experience, 350);
        assert_eq!(pc.data.stats.good_evil, 50, "Purple epiphany must keep Light/Dark meter at 50");

        // Conditional now returns 0 (one-time per epiphany) and re-running action is strictly idempotent.
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ph_c0", pc_id), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_ph_a0", pc_id), Some(None));
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.experience, 350);
    }

    #[test]
    fn epiphany_mastery_tiers_award_permanent_bonuses_once_across_both_masks() {
        let (mut runner, pc_id) = test_runner_with_exile("003ebo", 18, 14, 50);

        // Simulate an active +2 INT buff / implant modifier already reflected in ability_modifiers
        // (base 18 -> +4, plus +2 buff -> +6) and verify Tier 1 +1 INT preserves the bonus!
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.rules.ability_modifiers[NW_ABILITY_INT as usize] = 6;
            c.data.stats.rules.ability_modifiers[NW_ABILITY_WIS as usize] = 4; // base 14 (+2) + +2 buff
        }

        // Unlock 2 epiphanies (slots 0 & 1) -> Tier 1 (+1 INT -> 19, preserving +2 active buff -> mod 6)
        run_custom_dialogue_script(&mut runner, "pr_ph_a0", pc_id);
        run_custom_dialogue_script(&mut runner, "pr_ph_a1", pc_id);
        assert_eq!(get_global(&runner.server, GLOBAL_PHIL_TIER), 1);
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.abilities[GFF_ABILITY_INT], 19);
        assert_eq!(
            runner.creature_of(pc_id).unwrap().data.stats.rules.ability_modifiers[NW_ABILITY_INT as usize],
            6,
            "Tier 1 permanent +1 INT must preserve active INT implant/buff modifier"
        );

        // Unlock 2 more (slots 2 & 3) -> Tier 2 (+1 WIS -> 15, preserving +2 active buff -> mod 4)
        run_custom_dialogue_script(&mut runner, "pr_ph_a2", pc_id);
        run_custom_dialogue_script(&mut runner, "pr_ph_a3", pc_id);
        assert_eq!(get_global(&runner.server, GLOBAL_PHIL_TIER), 2);
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.abilities[GFF_ABILITY_WIS], 15);
        assert_eq!(
            runner.creature_of(pc_id).unwrap().data.stats.rules.ability_modifiers[NW_ABILITY_WIS as usize],
            4,
            "Tier 2 permanent +1 WIS must preserve active WIS implant/buff modifier"
        );

        // Unlock 2 more including slot 8 & 9 in PR_PHIL_EPIPH2 -> Tier 3 (+10 Max FP + PR_CYCLE_MASK_B bit 1!)
        run_custom_dialogue_script(&mut runner, "pr_ph_a8", pc_id);
        run_custom_dialogue_script(&mut runner, "pr_ph_a9", pc_id);
        assert_eq!(unlocked_epiphany_count(&runner.server), 6);
        assert_eq!(get_global(&runner.server, GLOBAL_PHIL_TIER), 3);
        assert_eq!(get_global(&runner.server, GLOBAL_PHIL_EPIPH2), 0b0000_0011);
        assert_eq!(
            get_global(&runner.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_TORMENT_MASTERY,
            CYCLE_B_BIT_TORMENT_MASTERY,
            "Tier 3 mastery must set PR_CYCLE_MASK_B bit 1 (0x02)"
        );
        assert_eq!(runner.creature_of(pc_id).unwrap().data.bonus_force_points, u32::from(TIER_3_MAX_FP_BONUS));

        // Re-syncing tiers must NEVER double-award INT, WIS, or Max FP.
        let int_before = runner.creature_of(pc_id).unwrap().data.stats.abilities[GFF_ABILITY_INT];
        let wis_before = runner.creature_of(pc_id).unwrap().data.stats.abilities[GFF_ABILITY_WIS];
        let fp_before = runner.creature_of(pc_id).unwrap().data.bonus_force_points;
        assert_eq!(sync_epiphany_tiers(&mut runner, pc_id), 3);
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.abilities[GFF_ABILITY_INT], int_before);
        assert_eq!(runner.creature_of(pc_id).unwrap().data.stats.abilities[GFF_ABILITY_WIS], wis_before);
        assert_eq!(runner.creature_of(pc_id).unwrap().data.bonus_force_points, fp_before);

        // Dossier summary is pure ASCII and lists unlocked titles.
        let dossier = epiphany_dossier_summary(&runner.server);
        assert!(dossier.is_ascii());
        assert!(dossier.contains("TIER 3 (Unchained Witness)"));
        assert!(dossier.contains("The Mirror of Exile"));
        assert!(dossier.contains("The Geometry of Riddles"));
    }

    #[test]
    fn all_ten_epiphanies_patch_idempotently_and_preserve_vanilla_links() {
        let dlgs = [
            ("atris", 190, 315),
            ("kreia", 630, 736),
            ("kreiatch", 28, 22),
            ("605kreia", 11, 10),
            ("650jedi", 277, 268),
            ("mandalore", 229, 229),
            ("kavar", 126, 146),
            ("malak", 42, 58),
            ("kreia_tm", 11, 15),
        ];
        for (resref, ec, rc) in dlgs {
            let base = synthetic_dlg(resref, ec, rc);
            let patched = patch_dialogue_if_needed(resref, &base).expect("must patch");
            let patched_twice = patch_dialogue_if_needed(resref, &patched).expect("must stay idempotent");
            assert_eq!(patched.entries.len(), patched_twice.entries.len(), "{resref} entry idempotency");
            assert_eq!(patched.replies.len(), patched_twice.replies.len(), "{resref} reply idempotency");

            for spec in PHILOSOPHICAL_EPIPHANIES
                .iter()
                .chain(WISDOM_CYCLE_EPIPHANIES.iter())
                .filter(|s| s.dlg_resref == resref)
            {
                let r_open_idx = patched
                    .replies
                    .iter()
                    .position(|r| node_text_contains(r, spec.exile_opening))
                    .unwrap_or_else(|| panic!("{resref} missing opening reply for {}", spec.id));
                // Rule 8 Escape safety: opening reply MUST have empty script (commit lives strictly on r_press)!
                assert_eq!(
                    patched.replies[r_open_idx].script, [0; 16],
                    "{resref} {} opening reply must stay Escape-safe (empty script)",
                    spec.id
                );
                for &ti in spec.target_entries {
                    let link = patched.entries[ti]
                        .links
                        .iter()
                        .find(|l| l.index == r_open_idx as u32)
                        .unwrap_or_else(|| panic!("{resref} E{ti} missing gated link for {}", spec.id));
                    assert_eq!(link.active, res(spec.cond_script));
                }
                // Trace Beat 1 -> Press (act_script) -> Beat 2 (preserves ONLY original vanilla links, zero sibling bleed)
                let e1 = patched.replies[r_open_idx].links[0].index as usize;
                let r_press = patched.entries[e1].links[0].index as usize;
                assert_eq!(patched.replies[r_press].script, res(spec.act_script));
                let e2 = patched.replies[r_press].links[0].index as usize;
                // Rule 10 VO audit: every injected custom node MUST have sound == "" and sound_exists == 0!
                for node in [
                    &patched.replies[r_open_idx],
                    &patched.entries[e1],
                    &patched.replies[r_press],
                    &patched.entries[e2],
                ] {
                    assert_eq!(node.sound, [0; 16], "{resref} {} Rule 10 sound must be empty", spec.id);
                    assert_eq!(node.sound_exists, 0, "{resref} {} Rule 10 sound_exists must be 0", spec.id);
                }
                assert!(!patched.entries[e2].links.is_empty(), "{resref} Beat 2 must preserve vanilla links");
                for l in &patched.entries[e2].links {
                    assert!(
                        (l.index as usize) < rc,
                        "{resref} {} Beat 2 leaked sibling injected reply {}",
                        spec.id,
                        l.index
                    );
                }
            }
        }
    }

    #[test]
    fn paired_wisdom_cycle_ladder_gates_on_wis_and_writes_cycle_masks_via_commit_scripts() {
        let (mut runner, pc_id) = test_runner_with_exile("262tel", 10, 13, 50);

        // WIS 13 fails WIS 14 gate (`pr_pw_c0` atris); adding +2 WIS buff passes (`effective WIS = 15`)!
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_pw_c0", pc_id), Some(Some(0)));
        let mut ge = GameEffect::new(2, 0);
        ge.kind = EFFECT_ABILITY_INCREASE;
        ge.set_num_integers(2);
        ge.set_int(0, NW_ABILITY_WIS);
        ge.set_int(1, 2);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.effects.push(Effect::of(ge));
        }
        assert_eq!(exile_effective_wisdom(&runner), 15);
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_pw_c0", pc_id), Some(Some(1)));
        // Before commit script runs (simulating Escape during opening beat): ZERO cycle bits set!
        assert_eq!(get_global(&runner.server, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(get_global(&runner.server, GLOBAL_CYCLE_MASK_B), 0);

        // Commit 6 WIS epiphanies covering all 5 planetary PR_CYCLE_MASK_A bits (0x04..=0x40) -> Tier 3 + PR_CYCLE_MASK_B bit 1!
        for (act, expected_bit) in [
            ("pr_pw_a0", CYCLE_A_BIT_POLAR_CRUSADES),
            ("pr_pw_a1", CYCLE_A_BIT_NAR_SUFFERING),
            ("pr_pw_a2", CYCLE_A_BIT_DAN_CADENCE),
            ("pr_pw_a4", CYCLE_A_BIT_MAND_WAR_CYCLE),
            ("pr_pw_a6", CYCLE_A_BIT_KOR_REVAN_SHADOW),
            ("pr_pw_a7", CYCLE_A_BIT_KOR_REVAN_SHADOW),
        ] {
            assert_eq!(run_custom_dialogue_script(&mut runner, act, pc_id), Some(None));
            assert_ne!(
                get_global(&runner.server, GLOBAL_CYCLE_MASK_A) & expected_bit,
                0,
                "{act} must set PR_CYCLE_MASK_A bit {expected_bit:#04x}"
            );
        }
        assert_eq!(
            get_global(&runner.server, GLOBAL_CYCLE_MASK_A),
            0x04 | 0x08 | 0x10 | 0x20 | 0x40
        );
        assert_eq!(get_global(&runner.server, GLOBAL_PHIL_TIER), 3);
        assert_eq!(
            get_global(&runner.server, GLOBAL_CYCLE_MASK_B) & CYCLE_B_BIT_TORMENT_MASTERY,
            CYCLE_B_BIT_TORMENT_MASTERY
        );
        // Conditional now blocks re-firing and dossier lists WIS titles cleanly in ASCII.
        assert_eq!(run_custom_dialogue_script(&mut runner, "pr_pw_c0", pc_id), Some(Some(0)));
        let dossier = epiphany_dossier_summary(&runner.server);
        assert!(dossier.is_ascii());
        assert!(dossier.contains("The Echo of Repeating Crusades"));
        assert!(dossier.contains("The Clangorous Rapture Beyond"));
    }

    #[test]
    fn telos_204habat_and_204moza_wire_brutal_ds_and_purple_preserving_scripts_and_choice_mask() {
        // 1. 204habat: E021, E079, E080, E085 (a_set204habat(10)), E231 (-> E236)
        let habat_base = synthetic_dlg("204habat", 241, 268);
        let habat = patch_dialogue_if_needed("204habat", &habat_base).expect("204habat must patch");
        let habat_twice = patch_dialogue_if_needed("204habat", &habat).expect("idempotent");
        assert_eq!(habat.entries.len(), habat_twice.entries.len());
        assert_eq!(habat.replies.len(), habat_twice.replies.len());

        // Check E085 injects both DS and Purple replies carrying `script2 = a_set204habat(10)` -> E092!
        let e85_injected: Vec<&Node> = habat.entries[85]
            .links
            .iter()
            .skip(1)
            .map(|l| &habat.replies[l.index as usize])
            .collect();
        assert_eq!(e85_injected.len(), 2);
        for r in e85_injected {
            assert_eq!(r.script2, res("a_set204habat"));
            assert_eq!(r.params2[0], 10);
            let npc_e = &habat.entries[r.links[0].index as usize];
            let cont_r = &habat.replies[npc_e.links[0].index as usize];
            assert_eq!(cont_r.links[0].index, 92);
        }

        // Check E231 post-rescue finale injects both DS and Purple replies -> E236!
        assert_eq!(habat.entries[231].links.len(), 3, "E231 keeps vanilla + 2 ruthless/purple options");

        // 2. 204moza: E000 terminates cleanly (empty links!), E019 preserves `script2 = a_local_set(30)`!
        let moza_base = synthetic_dlg("204moza", 33, 35);
        let moza = patch_dialogue_if_needed("204moza", &moza_base).expect("204moza must patch");
        let e0_r_idx = moza.entries[0].links[1].index as usize;
        let e0_npc = &moza.entries[moza.replies[e0_r_idx].links[0].index as usize];
        let e0_end = &moza.replies[e0_npc.links[0].index as usize];
        assert!(e0_end.links.is_empty(), "204moza E000 custom reaction MUST end cleanly (never E001!)");

        let e19_injected: Vec<&Node> = moza.entries[19]
            .links
            .iter()
            .skip(1)
            .map(|l| &moza.replies[l.index as usize])
            .collect();
        assert_eq!(e19_injected.len(), 2);
        for r in e19_injected {
            assert_eq!(r.script2, res("a_local_set"));
            assert_eq!(r.params2[0], 30);
        }

        // 3. Running `pr_ac_ith_ds` and `pr_ac_ith_purp` preserves bits 0..=3 of PR_ALIGN_CHOICE_M and sets bit 4!
        let (mut runner, pc_id) = test_runner_with_exile("204tel", 12, 12, 50);
        set_global(&mut runner, GLOBAL_ALIGN_CHOICE_M, 0b0000_0101); // simulate 7b4daae5 bits 0 & 2 already set
        runner.server.summary_events.clear();

        assert_eq!(run_custom_dialogue_script(&mut runner, SCRIPT_ITHORIAN_RUTHLESS_DS, pc_id), Some(None));
        assert!(
            runner.creature_of(pc_id).unwrap().data.stats.good_evil < 50,
            "ruthless pro-Ithorian DS option must shift alignment darker"
        );
        assert_eq!(
            get_global(&runner.server, GLOBAL_ALIGN_CHOICE_M),
            0b0001_0101,
            "must set bit 4 without clobbering 7b4daae5 bits 0..=3"
        );

        let ge_before_purple = runner.creature_of(pc_id).unwrap().data.stats.good_evil;
        runner.server.summary_events.clear();
        assert_eq!(
            run_custom_dialogue_script(&mut runner, SCRIPT_ITHORIAN_PRAGMATIC_PURPLE, pc_id),
            Some(None)
        );
        assert_eq!(
            runner.creature_of(pc_id).unwrap().data.stats.good_evil,
            crate::undivided::pull_alignment_toward_center(ge_before_purple, ITHORIAN_PURPLE_PTS),
            "Purple +1 must pull alignment closer to center 50 without overshooting"
        );
        assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 1);
        assert_eq!(runner.server.summary_events, vec![(SUMMARY_EVENT_UNDIVIDED, 1)]);

        // 4. Signed-i8 faction rep reader honors locked `#9` contract (0 = Neutral, -100..=+100).
        set_global(&mut runner, "PR_REP_ITHOR", (25i8) as u8);
        set_global(&mut runner, "PR_REP_CZERKA", (-30i8) as u8);
        assert_eq!(read_signed_faction_rep(&runner.server, "PR_REP_ITHOR"), 25);
        assert_eq!(read_signed_faction_rep(&runner.server, "PR_REP_CZERKA"), -30);
        assert_eq!(read_signed_faction_rep(&runner.server, "PR_REP_TSF"), 0);
    }

    #[test]
    fn real_retail_dialogues_patch_cleanly_across_all_campaign_modules() {
        // Auto-skips cleanly on CI machines without a local Steam KOTOR II install.
        let candidates = [
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        ];
        let Some(game_dir) = candidates.iter().map(std::path::Path::new).find(|p| p.join("chitin.key").is_file()) else {
            return;
        };

        let cases: &[(&str, &str)] = &[
            ("204tel", "204habat"),
            ("204tel", "204moza"),
            ("262tel", "atris"),
            ("301nar", "kreiatch"),
            ("605dan", "605kreia"),
            ("650dan", "650jedi"),
            ("506ond", "kavar"),
            ("711kor", "malak"),
            ("711kor", "kreia_tm"),
            ("003ebo", "kreia"),
            ("003ebo", "mandalore"),
        ];

        for &(module, dlg_resref) in cases {
            for use_mod in [true, false] {
                let mut rm = tsl_resman::ResMan::new(game_dir);
                rm.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
                let archive = if use_mod {
                    let mod_path = game_dir.join("Modules").join(format!("{module}.mod"));
                    if mod_path.is_file() {
                        rm.add(&format!("MODULES:{module}"), tsl_resman::Kind::Encapsulated, 2)
                            .expect("mod");
                        format!("MODULES:{module}")
                    } else {
                        continue;
                    }
                } else {
                    let dlg_erf = game_dir.join("Modules").join(format!("{module}_dlg.erf"));
                    if dlg_erf.is_file() {
                        rm.add(&format!("MODULES:{module}_dlg"), tsl_resman::Kind::Encapsulated, 2)
                            .expect("erf");
                        format!("MODULES:{module}_dlg")
                    } else if module == "003ebo" {
                        "HD0:CHITIN".to_string()
                    } else {
                        continue;
                    }
                };
                if use_mod {
                    let _ = rm.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
                }
                let bytes = rm
                    .read(dlg_resref, crate::dialogue::DLG)
                    .expect("read")
                    .unwrap_or_else(|| panic!("retail DLG `{dlg_resref}` missing in `{archive}`"));
                let file = tsl_world::gff::File::new(&bytes).expect("gff");
                let mut no_voice = tsl_dialogue::NoAlienVoice;
                let vanilla = Dlg::load(&file, &res(dlg_resref), true, &mut no_voice);
                assert!(vanilla.ok, "retail {archive}/{dlg_resref} failed to load");

                let patched = patch_dialogue_if_needed(dlg_resref, &vanilla)
                    .unwrap_or_else(|| panic!("{archive}/{dlg_resref} did not patch"));
                assert!(
                    patched.replies.len() > vanilla.replies.len(),
                    "{archive}/{dlg_resref} injected zero replies"
                );
                // Verify idempotency, Rule 10 empty VO on newly injected nodes, and in-bounds links!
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
                            "{archive}/{dlg_resref} E{ei} reply link {} out of bounds ({})",
                            l.index,
                            patched.replies.len()
                        );
                    }
                }
                for (ri, r) in patched.replies.iter().enumerate() {
                    for l in &r.links {
                        assert!(
                            (l.index as usize) < patched.entries.len(),
                            "{archive}/{dlg_resref} R{ri} entry link {} out of bounds ({})",
                            l.index,
                            patched.entries.len()
                        );
                    }
                }
            }
        }
    }
}
