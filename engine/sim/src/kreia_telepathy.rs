//! Project Redemption -- Kreia Force-Bond Telepathy & Vanilla Citadel Alliance Patch (`kreia_telepathy.rs`).
//!
//! Covers two tightly integrated Kreia narrative surfaces:
//! 1. **Vanilla Citadel Ithorian Alliance Patch (`203kreia.dlg`, `E11` `sr=80031` & `E14` `sr=80034`):**
//!    Kreia is always in the party on Citadel Station and already has her vanilla `"I do not approve
//!    of this alliance we have formed with Chodo Habat and his Ithorians."` scene (`203kreia.dlg`).
//!    Rather than firing redundant `[Through the Force Bond]` telepathy popups on Citadel (Habat,
//!    Czerka, or Exchange), this module injects the `[Intelligence 14]` realpolitik reply directly
//!    into `203kreia.dlg` (claiming the Ithorians will rely on `"me"`, not `"the Republic"`, without
//!    confronting Kreia prematurely).
//! 2. **Post-Citadel Force-Bond Telepathic Interjections (`PR_KREIA_TELE_A` bits `3..=7`):**
//!    Five crisp, Rule-12/Rule-13 chunked telepathic exchanges across Telos Surface (`231tel`),
//!    Post-Polar (`262tel`/`003ebo`), Nar Shaddaa (`301nar`/`302nar`), Dantooine (`605dan`), and
//!    Dxun/Onderon (`401dxn`/`502ond`), working both on-party and off-party via an invisible
//!    `pr_kt_conduit` placeable (`appearance = 0`).
//!
//! ## Locked Cross-Swarm Contracts
//! - **Zero Vanilla Slot Consumption (`Image::extended`):** Uses `PR_KREIA_TELE_A` (15 B) and
//!   `PR_KREIA_TELE_B` (15 B). Bit positions `3..=7` preserve exact save & `planetary_whispers.rs`
//!   coordination compatibility (`TELE_A_BIT_ATRIS = 1<<4`, `NAR = 1<<5`, `MIKAL = 1<<6`, `OND = 1<<7`).
//! - **Strictly Escape-Safe:** Opening chunks (`E0`, `E1`) have empty scripts; all outcomes run
//!   solely on player reply scripts (`pr_kt_a*`, `<= 16` lowercase ASCII).
//! - **Rule 10 / Rule 12 / Rule 13:** Pure 7-bit ASCII, `sound = [0; 16], no_vo = 1`, dry grounded
//!   Avellone Kreia voice chunked strictly to 1-2 sentences per dialogue node, with per-line
//!   acting direction in [`kreia_telepathy_vo_manifest`].

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::{
    ALIGN_DARK, ALIGN_LIGHT, NPC_BAODUR, SUMMARY_EVENT_INFLUENCE_GAINED,
    SUMMARY_EVENT_INFLUENCE_LOST, award_undivided_alignment, exile_pc,
};
use crate::faction_bridge::{is_pre_telos_locked_module, read_global_any, read_raw_u8};
use crate::party_world::NPC_KREIA;
use crate::phase_a::active_module_lower;
use crate::script::Runner;
use crate::server::Server;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// ====================================================================================================
// Locked Globals, Tags, ResRefs & Script Identifiers (<= 21 B Globals, <= 16 B Lowercase ResRefs)
// ====================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Wave 1 Kreia telepathy / alliance bitmask (`u8`, stored in `Image::extended`).
pub const GLOBAL_KREIA_TELE_A: &str = "PR_KREIA_TELE_A";
/// Wave 2 midgame/endgame telepathy bitmask (`u8`, stored in `Image::extended`).
pub const GLOBAL_KREIA_TELE_B: &str = "PR_KREIA_TELE_B";

// Preserved bit positions inside `PR_KREIA_TELE_A` for save & `planetary_whispers.rs` compatibility.
/// Bit 0 (`0x01`): Set when the Exile picks the `[Intelligence 14]` option inside vanilla `203kreia.dlg`.
pub const BIT_A0_HABAT: u8 = 1 << 0;
/// Bit 1 (`0x02`): Reserved/retired (Citadel Czerka Force-Bond popup removed per Entry #88 #1).
pub const BIT_A1_LORSO: u8 = 1 << 1;
/// Bit 2 (`0x04`): Reserved/retired (Citadel Exchange Force-Bond popup deleted per Entry #88 #3).
pub const BIT_A2_EXCHANGE: u8 = 1 << 2;
/// Bit 3 (`0x08`): Telos Surface (`231tel`/`232tel`) -- Bao-Dur & Atton hidden scars.
pub const BIT_A3_SURFACE: u8 = 1 << 3;
/// Bit 4 (`0x10`): Post-Polar (`262tel`/`003ebo`) -- Atris & Brianna's secret.
pub const BIT_A4_ATRIS: u8 = 1 << 4;
/// Bit 5 (`0x20`): Nar Shaddaa (`301nar`/`302nar`) -- Refugee Sector din.
pub const BIT_A5_NAR_SHADDAA: u8 = 1 << 5;
/// Bit 6 (`0x40`): Dantooine (`605dan`/`610dan`/`650dan`) -- Mikal's Republic dispatches.
pub const BIT_A6_MIKAL: u8 = 1 << 6;
/// Bit 7 (`0x80`): Onderon / Dxun (`502ond`/`401dxn`) -- Vaklu, Talia, and Mandalore.
pub const BIT_A7_ONDERON: u8 = 1 << 7;

/// Invisible off-camera telepathic voice conduit tag (`<= 16` lowercase ASCII bytes).
pub const TAG_KREIA_TELE_PROXY: &[u8] = b"pr_kt_conduit";
/// Utility poll script name (`<= 16` lowercase ASCII bytes) wired in `script.rs`/`dialogue.rs`.
pub const SCRIPT_KREIA_TELE_POLL: &str = "pr_kt_poll";

// Dialogue ResRefs (<= 16 lowercase ASCII bytes).
pub const DLG_KT_SURF: &str = "pr_kt_surf";
pub const DLG_KT_ATRIS: &str = "pr_kt_atris";
pub const DLG_KT_NAR: &str = "pr_kt_nar";
pub const DLG_KT_MIKAL: &str = "pr_kt_mikal";
pub const DLG_KT_OND: &str = "pr_kt_ond";

// Shared ability-check conditional & 203kreia patch scripts (<= 16 lowercase ASCII bytes).
pub const S_CHK_WIS14: &str = "pr_kt_c_w14";
pub const S_CHK_WIS15: &str = "pr_kt_c_w15";
pub const S_CHK_INT14: &str = "pr_kt_c_i14";
pub const S_CHK_INT15: &str = "pr_kt_c_i15";
pub const S_CHK_HABAT_INT14: &str = "pr_kt_c0_i14";
pub const S_ACT_HABAT_INT14: &str = "pr_kt_a0_int";

/// Retail `203kreia.dlg` StrRefs for Kreia's vanilla Habat alliance disapproval hubs (Vanilla + TSLRCM).
const STRREF_203KREIA_HABAT_AGENDA: u32 = 80_031;
const STRREF_203KREIA_TOO_VALUABLE: u32 = 80_034;

/// Entry #88 #2: Integrated INT 14 reply inside vanilla `203kreia.dlg` (claims they will rely on
/// `"me"`, NOT `"the Republic"`, with `"Senate"` updated to `"Republic"`, zero premature confrontation).
pub const HABAT_INT14_PLAYER_TEXT: &str =
    "[Intelligence 14] Think two moves ahead. If the Republic writes Telos off, the Ithorians will owe their survival to me, not the Republic.";
pub const HABAT_INT14_KREIA_REPLY: &str =
    "Hmph. A desperate steward who owes you his domes is worth more than credits. Keep that edge, and do not mistake utility for charity.";
const HABAT_INT14_VO_RESREF: &str = "pr_kt0_e2";
const HABAT_INT14_VO_DIRECTION: &str =
    "Low, dry approval; brief grunt on 'Hmph.', pragmatic teacher approving realpolitik over charity.";

/// KOTOR II `PARTYTABLE.res` slot index for Disciple / Mikal (`NPC_DISCIPLE = 11`).
pub const NPC_DISCIPLE: i32 = 11;

// ====================================================================================================
// Beat & Reply Outcome Data Model (Rule 13: 2-Chunk Openings, 1-2 Sentences Per Node)
// ====================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignmentShift {
    None,
    Light(i32),
    Dark(i32),
    Undivided(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TelepathyReplySpec {
    pub cond_script: &'static str,
    pub act_script: &'static str,
    pub player_text: &'static str,
    pub kreia_rebuttal: &'static str,
    pub planned_vo_resref: &'static str,
    pub planned_vo_direction: &'static str,
    pub alignment: AlignmentShift,
    pub kreia_influence: i32,
    pub xp_reward: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TelepathyBeatSpec {
    pub bit_index: u8,
    pub bit: u8,
    pub id: &'static str,
    pub dlg_resref: &'static str,
    /// Rule 13 chunked opening: two crisp 1-2 sentence beats (`E0` -> `E1`), each with its own VO slot.
    pub opening_vo_resref_1: &'static str,
    pub opening_vo_direction_1: &'static str,
    pub opening_chunk_1: &'static str,
    pub opening_vo_resref_2: &'static str,
    pub opening_vo_direction_2: &'static str,
    pub opening_chunk_2: &'static str,
    /// Six structured player responses: `[WIS, INT, Light, Dark, Undivided, Guard Mind]`.
    pub replies: [TelepathyReplySpec; 6],
}

/// Bespoke AI VO + LIP production manifest entry for Lane C (`7b4daae5` / `voice_factory.py`).
/// Rule 10 compliance: actual dialogue nodes keep `sound = [0; 16]` until these exact assets exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KreiaVoManifestEntry {
    pub beat_id: &'static str,
    pub resref: &'static str,
    pub speaker_note: &'static str,
    pub line_text: &'static str,
}

/// All 5 post-Citadel Wave 1 Force-Bond Telepathic Interjection Beats (`PR_KREIA_TELE_A` bits `3..=7`).
/// Citadel Habat/Czerka/Exchange Force-Bond popups are removed per Entry #88 #1-#3.
pub const TELEPATHY_BEATS_A: [TelepathyBeatSpec; 5] = [
    // ------------------------------------------------------------------------------------------------
    // Bit A3: 231tel / 232tel -- Telos Surface: Bao-Dur & Atton
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 3,
        bit: BIT_A3_SURFACE,
        id: "telos_surface_companion_minds",
        dlg_resref: DLG_KT_SURF,
        opening_vo_resref_1: "pr_kt3_e0a",
        opening_vo_direction_1: "Quiet, clinical scrutiny through the Force Bond; matter-of-fact assessment of Bao-Dur's wartime guilt.",
        opening_chunk_1: "Listen to the two minds behind you, Exile. Bao-Dur still calls you General because he wants absolution for Malachor that you cannot give.",
        opening_vo_resref_2: "pr_kt3_e0b",
        opening_vo_direction_2: "Dry, faintly amused curiosity noting Atton's frantic pazaak mental shield; crisp finish on 'weapons'.",
        opening_chunk_2: "And your pilot throws up stacks of pazaak hands whenever I brush his skull. Guilt and secrecy make reliable weapons if you know how to pull them.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS15,
                act_script: "pr_kt_a3_wis",
                player_text: "[Wisdom 15] I felt you push past Bao-Dur and test Atton's shields. Stay out of their heads, Kreia.",
                kreia_rebuttal: "So you caught the touch before I pulled back. Good -- but if you refuse to learn what breaks your companions, their old loyalties will get you killed.",
                planned_vo_resref: "pr_kt3_e1",
                planned_vo_direction: "Brief surprise giving way to flat, practical warning; crisp pause after 'Good'.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a3_int",
                player_text: "[Intelligence 14] A pilot who drills card games against Force-users learned that trick hunting Jedi -- or hiding from them. And Bao-Dur built Malachor's weapon.",
                kreia_rebuttal: "Sharp. You spotted the pazaak wall yourself and traced it back to the war. Keep watching both of them with that cold eye.",
                planned_vo_resref: "pr_kt3_e2",
                planned_vo_direction: "Short, dry nod of approval on 'Sharp.'; steady, unsentimental cadence.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_ls",
                player_text: "Bao-Dur and Atton are my crew, not levers for you to pry open. Leave them alone.",
                kreia_rebuttal: "Loyal to broken strangers -- how very Jedi. Remember that loyalty if a buried past turns into a blaster bolt at your back.",
                planned_vo_resref: "pr_kt3_e3",
                planned_vo_direction: "Wry, biting sarcasm on 'how very Jedi', dropping flat and cold on the final clause.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_ds",
                player_text: "A guilty engineer and a pilot hiding blood on his hands. Keep listening -- every secret they guard is leverage.",
                kreia_rebuttal: "Good. Sentiment blinds a commander; knowing what your crew fears keeps them pointed at the enemy instead of you.",
                planned_vo_resref: "pr_kt3_e4",
                planned_vo_direction: "Cool, businesslike endorsement; measured war-room pragmatism with zero theatrics.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 6,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_und",
                player_text: "Everyone who walked out of Malachor carries cracks. Knowing what they hide is caution; twisting it into a leash is your game.",
                kreia_rebuttal: "A thin line, yet you see it clearly. Keep your eyes open and their pasts will not surprise you.",
                planned_vo_resref: "pr_kt3_e5",
                planned_vo_direction: "Understated, dry respect; measured pause before 'yet you see it clearly'.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_cls",
                player_text: "Watch the Czerka mercenaries ahead, not my crew's heads.",
                kreia_rebuttal: "Mercenaries shoot from the front, Exile. Secrets cut from behind.",
                planned_vo_resref: "pr_kt3_e6",
                planned_vo_direction: "Curt, bone-dry two-beat retort; clipped final consonant.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A4: 262tel / 003ebo -- Atris & Brianna's Secret
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 4,
        bit: BIT_A4_ATRIS,
        id: "polar_atris_brianna_secret",
        dlg_resref: DLG_KT_ATRIS,
        opening_vo_resref_1: "pr_kt4_e0a",
        opening_vo_direction_1: "Cold, disgusted disdain exposing Atris's hypocrisy behind white Jedi robes; flat delivery on 'Sith holocrons'.",
        opening_chunk_1: "Think back to Atris's chamber before the ice fades. She preaches Jedi purity while hoarding Sith holocrons behind her walls and listening to them alone.",
        opening_vo_resref_2: "pr_kt4_e0b",
        opening_vo_direction_2: "Clinical, probing detachment dissecting Brianna's divided orders; subtle dry inflection on 'Jedi mother'.",
        opening_chunk_2: "And the youngest Handmaiden following you is split in half. Atris sent her to watch you, yet the girl only wants the truth about her Jedi mother.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS15,
                act_script: "pr_kt_a4_wis",
                player_text: "[Wisdom 15] You spotted Sith holocrons through ice and durasteel awfully fast, Kreia. You know what they feel like.",
                kreia_rebuttal: "Anyone who studies history learns to recognize rot. Save your questions about my past until Atris is no longer hunting you.",
                planned_vo_resref: "pr_kt4_e1",
                planned_vo_direction: "Guarded, clipped deflection; smooth composure hiding a tight defensive edge.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a4_int",
                player_text: "[Intelligence 14] A spy who already doubts her mistress isn't a threat -- she's an opening. Plain honesty will turn Brianna faster than suspicion.",
                kreia_rebuttal: "Good. A watcher kept on half-truths breaks the moment someone speaks plainly. Answer what Atris hid, and Atris loses her eyes.",
                planned_vo_resref: "pr_kt4_e2",
                planned_vo_direction: "Crisp, pleased tactical approval; brisk precision on 'Atris loses her eyes'.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_ls",
                player_text: "Brianna deserves the truth, not another cage -- and Atris needs to be stopped before those relics ruin her.",
                kreia_rebuttal: "You would still rescue the judge who threw you out. Do not let pity slow your hand when Atris drops the white robes.",
                planned_vo_resref: "pr_kt4_e3",
                planned_vo_direction: "Dry, impatient skepticism; sharp warning without raising volume.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -2,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_ds",
                player_text: "A hypocrite freezing in her vault and a servant ready to crack. When I go back, I'll take her holocrons and break her pride.",
                kreia_rebuttal: "Take her library if you can hold it. Just remember Sith holocrons lie as smoothly as Jedi Masters -- read them, do not kneel to them.",
                planned_vo_resref: "pr_kt4_e4",
                planned_vo_direction: "Cool, unsentimental caution; firm mentor edge on 'read them, do not kneel'.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_und",
                player_text: "Atris hoards the Dark in private while preaching the Light in public. Refusing to look at either cleanly is what's eating her.",
                kreia_rebuttal: "Exactly. She split herself down the middle and called the crack virtue. Keep your own eyes level, and neither her holocrons nor her Council can touch you.",
                planned_vo_resref: "pr_kt4_e5",
                planned_vo_direction: "Quiet, flinty satisfaction; crisp emphasis on 'called the crack virtue'.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_cls",
                player_text: "We're off the ice, Kreia. Save the autopsy on Atris for later.",
                kreia_rebuttal: "She is not finished with you, Exile. Ignoring what rots behind her doors will not keep it on Telos.",
                planned_vo_resref: "pr_kt4_e6",
                planned_vo_direction: "Flat, unhurried warning; quiet certainty as she pulls back.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A5: 301nar / 302nar -- Nar Shaddaa Refugee Sector
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 5,
        bit: BIT_A5_NAR_SHADDAA,
        id: "nar_shaddaa_psychic_din",
        dlg_resref: DLG_KT_NAR,
        opening_vo_resref_1: "pr_kt5_e0a",
        opening_vo_direction_1: "Low, clipped focus tuning into the crowding desperation of Nar Shaddaa's docks; zero melodrama.",
        opening_chunk_1: "Stop tuning out the noise for one second and listen to this moon. Ten thousand war refugees packed into rusted bulkheads, bargaining for ration packs and fake transit papers.",
        opening_vo_resref_2: "pr_kt5_e0b",
        opening_vo_direction_2: "Dry, biting contempt for Exchange slavers and the war-economy behind them; pointed final question.",
        opening_chunk_2: "Exchange slavers bleed them by the credit while some hidden broker runs the whole sector like a spreadsheet. Does this wreckage look familiar after the Mandalorian Wars?",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a5_wis",
                player_text: "[Wisdom 14] You shoved all that misery through the bond on purpose -- not so I'd help them, but so I'd resent the Force for letting wars grind on.",
                kreia_rebuttal: "Yes. Better you hear what the Force calls balance than hide behind Jedi hymns. Look without blinking and decide if you still want to serve it.",
                planned_vo_resref: "pr_kt5_e1",
                planned_vo_direction: "Stark, candid bitterness breaking through briefly; hard drop on 'serve it'.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a5_int",
                player_text: "[Intelligence 14] Nothing mystical is running this moon, Kreia. It's dock tariffs, debt traps, and a crime boss squeezing transit choked through Hutt space.",
                kreia_rebuttal: "Good. Drop the sermons and watch the credit flow. Squeeze the local bosses hard enough and whoever runs Nar Shaddaa has to step out of cover.",
                planned_vo_resref: "pr_kt5_e2",
                planned_vo_direction: "Brisk, practical approval; focused strategist reading Nar Shaddaa's choke points.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_ls",
                player_text: "Every person pulled out of this pit counts. I'm not walking past people starving in front of me.",
                kreia_rebuttal: "Hand a beggar five credits and watch who cuts his throat ten paces down the walkway. Help them if you must, just watch what follows.",
                planned_vo_resref: "pr_kt5_e3",
                planned_vo_direction: "Acidic, iconic Nar Shaddaa scorn cooling into a flat practical caution.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_ds",
                player_text: "A moon full of desperate marks and lazy slavers isn't a tragedy -- it's easy fuel for anyone strong enough to burn it.",
                kreia_rebuttal: "Ashes pay no credits and answer no questions, Exile. Burn what blocks your way; keep what you can still bend.",
                planned_vo_resref: "pr_kt5_e4",
                planned_vo_direction: "Cold, corrective impatience; dismissing mindless brutality as bad math.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_und",
                player_text: "Neither pocket charity nor burning the docks fixes this place. Break the broker profiting off the squeeze.",
                kreia_rebuttal: "Sensible. Keep your head clear on these walkways, and whoever sits behind the Exchange will have a hard time reading you.",
                planned_vo_resref: "pr_kt5_e5",
                planned_vo_direction: "Dry, approving restraint; crisp 'Sensible.' followed by cool tactical note.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_cls",
                player_text: "Shut that noise off, Kreia. I need my focus on the street.",
                kreia_rebuttal: "Very well. Close your ears -- the docks will shout loud enough on their own.",
                planned_vo_resref: "pr_kt5_e6",
                planned_vo_direction: "Calm, dry withdrawal with a faint edge of certainty.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A6: 605dan / 650dan -- Mikal's Hidden Republic Dispatches
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 6,
        bit: BIT_A6_MIKAL,
        id: "dantooine_mikal_republic_secret",
        dlg_resref: DLG_KT_MIKAL,
        opening_vo_resref_1: "pr_kt6_e0a",
        opening_vo_direction_1: "Suspicious, clinical appraisal of Mikal's polite exterior; pointed drop on 'Admiral Carth Onasi'.",
        opening_chunk_1: "That polite young historian in the ruins hides more than he lets on. He files encrypted reports straight to Admiral Carth Onasi tracking every surviving Jedi he finds.",
        opening_vo_resref_2: "pr_kt6_e0b",
        opening_vo_direction_2: "Grudging scholarly wariness acknowledging Mikal's archival pattern-tracking.",
        opening_chunk_2: "Still, do not write him off as an errand boy. His archive work on past Republic wars cuts uncomfortably close to what is actually coming.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a6_wis",
                player_text: "[Wisdom 14] He bothers you because he actually believes in the Republic -- and his research is getting close to what you're hiding.",
                kreia_rebuttal: "Sincere scholars are annoying because they ask straight questions in rooms built on lies. Watch what he finds, and make sure he does not hand us to Coruscant.",
                planned_vo_resref: "pr_kt6_e1",
                planned_vo_direction: "Tight, wry concession; slight pause after 'annoying', wary about Coruscant.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT15,
                act_script: "pr_kt_a6_int",
                player_text: "[Intelligence 15] A historian reporting directly to Admiral Onasi is a two-way channel into Republic intelligence -- plus his war charts map where the Sith hit next.",
                kreia_rebuttal: "Now you are thinking. Every spy carries traffic both ways -- let him file his dispatches while you shape what Onasi believes.",
                planned_vo_resref: "pr_kt6_e2",
                planned_vo_direction: "Brisk, sharp approval; crisp satisfaction turning Onasi's channel two-way.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_ls",
                player_text: "Mikal is doing honest work to keep the Republic standing. If he talks to Carth Onasi, good -- we need allies who care.",
                kreia_rebuttal: "Sweet. Just remember whose orders an Admiral follows if the Senate decides a Jedi Exile is a liability.",
                planned_vo_resref: "pr_kt6_e3",
                planned_vo_direction: "Dry, biting irony on 'Sweet.', cooling into flat political cynicism.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_ds",
                player_text: "A Republic spy wearing a scholar's coat. I'll let him send Onasi only the lies I choose to feed him.",
                kreia_rebuttal: "Well put. An honest courier who thinks he is doing his duty beats a hired agent every time.",
                planned_vo_resref: "pr_kt6_e4",
                planned_vo_direction: "Low, dry approval; understated Machiavellian satisfaction.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 6,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_und",
                player_text: "Everyone here works an angle, Kreia -- you included. All I care about is whether Mikal's records expose who's behind these attacks.",
                kreia_rebuttal: "Fair enough. Judge every ally by what they uncover instead of the badge on their collar, and Dantooine will not surprise you.",
                planned_vo_resref: "pr_kt6_e5",
                planned_vo_direction: "Flat, measured concession; brief nod to the Exile's even skepticism.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_cls",
                player_text: "I can judge Mikal's loyalties without you picking through his head.",
                kreia_rebuttal: "Then watch who he messages when he thinks the room is empty.",
                planned_vo_resref: "pr_kt6_e6",
                planned_vo_direction: "Soft, pointed parting needle; unhurried fade.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A7: 502ond / 401dxn -- Vaklu, Talia & Mandalore
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 7,
        bit: BIT_A7_ONDERON,
        id: "onderon_dxun_civil_war_cycle",
        dlg_resref: DLG_KT_OND,
        opening_vo_resref_1: "pr_kt7_e0a",
        opening_vo_direction_1: "Dry, unsentimental briefing contrasting Vaklu's Sith backing with Talia's panic over Republic collapse.",
        opening_chunk_1: "Look past the parades in Iziz. Vaklu takes Sith guns while telling himself he fights for Onderon, and Queen Talia is terrified the Republic will collapse before it can save her.",
        opening_vo_resref_2: "pr_kt7_e0b",
        opening_vo_direction_2: "Quiet, flinty realism shifting to Mandalore's jungle camp; clipped observation with zero grandiosity.",
        opening_chunk_2: "Even Mandalore sits under this canopy waiting for one more war big enough to justify surviving Malachor. Nobody here wants peace -- they want someone else to blame.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS15,
                act_script: "pr_kt_a7_wis",
                player_text: "[Wisdom 15] You look at Vaklu, Talia, and Mandalore and write them all off as puppets -- because you've already decided this war can't end cleanly.",
                kreia_rebuttal: "Look at the barricades in Iziz and tell me I am wrong. Still, if you see the whole board without fooling yourself, you might finish better than Revan did.",
                planned_vo_resref: "pr_kt7_e1",
                planned_vo_direction: "Dry challenge softening slightly on the second sentence; brief quiet weight on 'Revan'.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT15,
                act_script: "pr_kt_a7_int",
                player_text: "[Intelligence 15] If Onderon secedes, Telos loses its fuel and supply backing overnight. The Sith don't care who wears the crown -- they're cutting the Republic's lifeline.",
                kreia_rebuttal: "Precisely. Break Onderon and Citadel Station starves before a single Sith cruiser arrives. Act with that math in mind, not palace politics.",
                planned_vo_resref: "pr_kt7_e2",
                planned_vo_direction: "Crisp, pleased strategic clarity; matter-of-fact war-room delivery.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_ls",
                player_text: "Queen Talia is keeping her people out of Sith hands. Backing lawful peace isn't weakness.",
                kreia_rebuttal: "Leaning on a Senate that cannot patrol its own Rim is a thin shield. If you back her throne, make sure you cut the Sith handlers behind Vaklu first.",
                planned_vo_resref: "pr_kt7_e3",
                planned_vo_direction: "Skeptical, practical counsel; brisk focus on eliminating Vaklu's Sith backers.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -2,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_ds",
                player_text: "A scared queen and a general hungry enough to deal with Sith. Let them bleed -- whoever cuts hardest deserves Iziz.",
                kreia_rebuttal: "Fine -- just remember a general who rents Sith blades rarely stays in charge of his own palace once the fighting stops.",
                planned_vo_resref: "pr_kt7_e4",
                planned_vo_direction: "Cool, seasoned warning; flat reminder that renting Sith blades invites betrayal.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_und",
                player_text: "Vaklu trades Coruscant for Sith handlers, and Talia clings to a broke Senate. Both sides are ignoring the real war outside the gates.",
                kreia_rebuttal: "Good. Strip away both slogans and force Iziz to deal with the actual threat in orbit. That is worth your time.",
                planned_vo_resref: "pr_kt7_e5",
                planned_vo_direction: "Understated, dry respect; clean approval without warm praise.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_cls",
                player_text: "Save the commentary, Kreia. Keep quiet while we're in hostile territory.",
                kreia_rebuttal: "Quiet, then -- until the blasters in Iziz do the talking.",
                planned_vo_resref: "pr_kt7_e6",
                planned_vo_direction: "Dry, clipped fatalism; calm retreat.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
];

// Compile-time invariants: <= 21 B PR_* globals, <= 16 B lowercase ASCII resrefs, pure 7-bit ASCII.
const _: () = {
    const fn assert_ascii_str(s: &str) {
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            assert!(b[i].is_ascii());
            i += 1;
        }
    }
    const fn assert_resref(s: &str) {
        let b = s.as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
        let mut i = 0;
        while i < b.len() {
            assert!(b[i].is_ascii() && !b[i].is_ascii_uppercase());
            i += 1;
        }
    }
    const fn assert_global(s: &str) {
        let b = s.as_bytes();
        assert!(b.len() >= 3 && b.len() <= MAX_GLOBAL_KEY_BYTES);
        assert!(b[0] == b'P' && b[1] == b'R' && b[2] == b'_');
        let mut i = 0;
        while i < b.len() {
            assert!(b[i].is_ascii());
            i += 1;
        }
    }

    assert_global(GLOBAL_KREIA_TELE_A);
    assert_global(GLOBAL_KREIA_TELE_B);
    assert_resref(SCRIPT_KREIA_TELE_POLL);
    assert_resref(S_CHK_WIS14);
    assert_resref(S_CHK_WIS15);
    assert_resref(S_CHK_INT14);
    assert_resref(S_CHK_INT15);
    assert_resref(S_CHK_HABAT_INT14);
    assert_resref(S_ACT_HABAT_INT14);
    assert_resref(HABAT_INT14_VO_RESREF);
    assert_ascii_str(HABAT_INT14_PLAYER_TEXT);
    assert_ascii_str(HABAT_INT14_KREIA_REPLY);
    assert_ascii_str(HABAT_INT14_VO_DIRECTION);
    assert!(TAG_KREIA_TELE_PROXY.len() <= MAX_RESREF_BYTES);

    let mut i = 0;
    while i < TELEPATHY_BEATS_A.len() {
        let beat = &TELEPATHY_BEATS_A[i];
        assert!(beat.bit == (1u8 << beat.bit_index));
        assert!(beat.bit_index >= 3 && beat.bit_index <= 7);
        assert_ascii_str(beat.id);
        assert_resref(beat.dlg_resref);
        assert_resref(beat.opening_vo_resref_1);
        assert_ascii_str(beat.opening_vo_direction_1);
        assert_ascii_str(beat.opening_chunk_1);
        assert_resref(beat.opening_vo_resref_2);
        assert_ascii_str(beat.opening_vo_direction_2);
        assert_ascii_str(beat.opening_chunk_2);
        let mut r = 0;
        while r < beat.replies.len() {
            let rep = &beat.replies[r];
            if !rep.cond_script.is_empty() {
                assert_resref(rep.cond_script);
            }
            assert_resref(rep.act_script);
            assert_resref(rep.planned_vo_resref);
            assert_ascii_str(rep.planned_vo_direction);
            assert_ascii_str(rep.player_text);
            assert_ascii_str(rep.kreia_rebuttal);
            r += 1;
        }
        i += 1;
    }
};

/// Returns the complete bespoke AI VO + LIP manifest (`41` Kreia lines: `1` integrated `203kreia`
/// INT 14 line + `5` post-Citadel Force-Bond beats x `2` opening chunks + `6` rebuttals) with
/// distinct per-line stakes-matched acting direction for Lane C (`7b4daae5`).
pub fn kreia_telepathy_vo_manifest() -> Vec<KreiaVoManifestEntry> {
    let mut out = Vec::with_capacity(1 + TELEPATHY_BEATS_A.len() * 8);
    out.push(KreiaVoManifestEntry {
        beat_id: "citadel_habat_alliance_203kreia",
        resref: HABAT_INT14_VO_RESREF,
        speaker_note: HABAT_INT14_VO_DIRECTION,
        line_text: HABAT_INT14_KREIA_REPLY,
    });
    for beat in &TELEPATHY_BEATS_A {
        out.push(KreiaVoManifestEntry {
            beat_id: beat.id,
            resref: beat.opening_vo_resref_1,
            speaker_note: beat.opening_vo_direction_1,
            line_text: beat.opening_chunk_1,
        });
        out.push(KreiaVoManifestEntry {
            beat_id: beat.id,
            resref: beat.opening_vo_resref_2,
            speaker_note: beat.opening_vo_direction_2,
            line_text: beat.opening_chunk_2,
        });
        for rep in &beat.replies {
            out.push(KreiaVoManifestEntry {
                beat_id: beat.id,
                resref: rep.planned_vo_resref,
                speaker_note: rep.planned_vo_direction,
                line_text: rep.kreia_rebuttal,
            });
        }
    }
    out
}

// ====================================================================================================
// Extended Global Persistence Helpers (`Image::extended`, Zero Vanilla Slot Consumption)
// ====================================================================================================

fn ensure_number_global_server(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals_server(server: &mut Server) {
    ensure_number_global_server(server, GLOBAL_KREIA_TELE_A);
    ensure_number_global_server(server, GLOBAL_KREIA_TELE_B);
}

pub fn ensure_globals(runner: &mut Runner) {
    ensure_globals_server(&mut runner.server);
}

pub fn get_tele_a(server: &Server) -> u8 {
    globals::get_value_number(&server.globals, GLOBAL_KREIA_TELE_A.as_bytes()).1
}

pub fn get_tele_b(server: &Server) -> u8 {
    globals::get_value_number(&server.globals, GLOBAL_KREIA_TELE_B.as_bytes()).1
}

pub fn is_tele_a_fired(server: &Server, bit: u8) -> bool {
    (get_tele_a(server) & bit) != 0
}

pub fn is_tele_b_fired(server: &Server, bit: u8) -> bool {
    (get_tele_b(server) & bit) != 0
}

fn mark_tele_a_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = get_tele_a(&runner.server);
    if (cur & bit) != 0 {
        return false;
    }
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_KREIA_TELE_A.as_bytes(),
        cur | bit,
    );
    true
}

/// Marks a Wave 2 midgame/endgame telepathy beat bit inside `PR_KREIA_TELE_B` idempotently.
pub fn mark_tele_b_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = get_tele_b(&runner.server);
    if (cur & bit) != 0 {
        return false;
    }
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_KREIA_TELE_B.as_bytes(),
        cur | bit,
    );
    true
}

/// Registers Kreia Telepathy globals (`PR_KREIA_TELE_A/B`) on module load.
pub fn ensure_module_hooks(runner: &mut Runner) {
    ensure_globals(runner);
}

// ====================================================================================================
// Bond, Companion, Safety & Trigger Predicates
// ====================================================================================================

fn find_living_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.objects.iter().find_map(|(&oid, thing)| match thing {
        Thing::Creature(c)
            if c.data.object.tag.eq_ignore_ascii_case(tag) && c.data.object.current_hp > 0 =>
        {
            Some(oid.0)
        }
        _ => None,
    })
}

/// Returns Kreia's live creature object ID if she is physically present in the active area.
pub fn find_active_kreia(runner: &Runner) -> Option<u32> {
    if let Some(id) = runner.server.party.creature_of_npc(NPC_KREIA)
        && runner
            .creature_of(id)
            .is_some_and(|c| c.data.object.current_hp > 0)
    {
        return Some(id);
    }
    find_living_creature_by_tag(runner, b"kreia")
}

fn is_npc_available_in_party_table(runner: &Runner, npc_slot: i32) -> bool {
    let idx = match usize::try_from(npc_slot) {
        Ok(i) => i,
        Err(_) => return false,
    };
    let in_table = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.npcs.get(idx).is_some_and(|a| a.available));
    in_table
        || runner.server.party.creature_of_npc(npc_slot).is_some()
        || runner.server.party.npc_objects.contains_key(&npc_slot)
        || runner.server.party.npcs.contains(&npc_slot)
}

/// Returns `true` for modules where Kreia telepathy MUST NEVER fire (Prologue, Peragus,
/// Harbinger, Citadel Station interior where Kreia is always in party, Ravager, and Malachor V).
pub fn is_telepathy_blocked_module(module_lower: &str) -> bool {
    is_pre_telos_locked_module(module_lower)
        || matches!(
            module_lower,
            "201tel" | "202tel" | "203tel" | "204tel" | "207tel" | "208tel" | "209tel"
                | "851nih" | "852nih" | "853nih" | "950cor"
        )
        || module_lower.ends_with("mal")
}

/// Returns `true` when Kreia is Force-bonded and eligible for post-Citadel Force-Bond whispers.
pub fn is_kreia_bonded(runner: &Runner) -> bool {
    let module = active_module_lower(runner);
    if is_telepathy_blocked_module(&module) {
        return false;
    }
    if read_global_any(runner, "650DAN_Jedi_End") > 0
        || read_global_any(runner, "650DAN_Revelation") > 0
        || read_global_any(runner, "650DAN_Masters_Dead") > 0
    {
        return false;
    }
    find_active_kreia(runner).is_some()
        || is_npc_available_in_party_table(runner, NPC_KREIA)
        || read_global_any(runner, "000_Kreia_Sight") > 0
        || read_raw_u8(runner, crate::party_world::GLOBAL_KREIA_INF_ABS) > 0
}

fn has_baodur_joined(runner: &Runner) -> bool {
    find_living_creature_by_tag(runner, b"baodur").is_some()
        || is_npc_available_in_party_table(runner, NPC_BAODUR as i32)
        || read_global_any(runner, "231TEL_BaoDur") > 0
}

fn has_met_mikal(runner: &Runner) -> bool {
    is_npc_available_in_party_table(runner, NPC_DISCIPLE)
        || read_global_any(runner, "000_Disciple_Found") > 0
        || read_global_any(runner, "000_Disciple_Joined") > 0
        || read_raw_u8(runner, "PR_MIKAL_JOINED") > 0
}

fn is_beat_eligible(runner: &Runner, module: &str, beat: &TelepathyBeatSpec) -> bool {
    if is_tele_a_fired(&runner.server, beat.bit) {
        return false;
    }
    match beat.bit {
        BIT_A3_SURFACE => {
            matches!(module, "231tel" | "232tel" | "233tel") && has_baodur_joined(runner)
        }
        BIT_A4_ATRIS => {
            if !matches!(module, "262tel" | "003ebo") {
                return false;
            }
            if read_global_any(runner, "262TEL_Atris_End") > 0
                || read_global_any(runner, "262TEL_Atris_Dead") > 0
            {
                return false;
            }
            if module == "003ebo"
                && (read_global_any(runner, "003EBO_VISAS_ARRIVES") != 0
                    || read_raw_u8(runner, crate::telos_ambush::GLOBAL_TSF_BOARD) != 0)
            {
                return false;
            }
            read_global_any(runner, "262TEL_Escape_Telos") > 0
        }
        BIT_A5_NAR_SHADDAA => matches!(module, "301nar" | "302nar"),
        BIT_A6_MIKAL => {
            matches!(module, "605dan" | "610dan" | "650dan" | "601dan") && has_met_mikal(runner)
        }
        BIT_A7_ONDERON => {
            matches!(module, "502ond" | "401dxn" | "403dxn" | "501ond" | "503ond")
        }
        _ => false,
    }
}

/// Evaluates which post-Citadel Force-Bond telepathic beat (if any) is currently eligible to fire.
pub fn next_eligible_beat(runner: &Runner) -> Option<&'static TelepathyBeatSpec> {
    if !is_kreia_bonded(runner) {
        return None;
    }
    let module = active_module_lower(runner);
    let attempted_mask = session_attempted_mask(runner);
    TELEPATHY_BEATS_A
        .iter()
        .find(|beat| (attempted_mask & beat.bit) == 0 && is_beat_eligible(runner, &module, beat))
}

// ====================================================================================================
// Invisible Force-Bond Conduit Placeable & Per-Visit Escape Guard
// ====================================================================================================

fn find_telepathy_conduit(runner: &Runner) -> Option<u32> {
    runner.server.area.as_ref()?.list.iter().find_map(|&oid| {
        match runner.server.area.as_ref()?.get(oid) {
            Some(Thing::Placeable(p))
                if p.object.tag.eq_ignore_ascii_case(TAG_KREIA_TELE_PROXY) =>
            {
                Some(oid.0)
            }
            _ => None,
        }
    })
}

fn session_attempted_mask(runner: &Runner) -> u8 {
    let Some(cid) = find_telepathy_conduit(runner) else {
        return 0;
    };
    runner.server.state(cid).map_or(0, |st| st.locals[0])
}

fn mark_session_attempted(runner: &mut Runner, conduit_id: u32, bit: u8) {
    let st = runner.server.state_mut(conduit_id);
    st.locals[0] |= bit;
}

pub fn spawn_or_find_telepathy_conduit(runner: &mut Runner, dlg_resref: &str) -> u32 {
    let pc_pos = exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())
        .unwrap_or([0.0, 0.0, 0.0]);
    if let Some(existing) = find_telepathy_conduit(runner) {
        if let Some(Thing::Placeable(p)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(existing)))
        {
            p.object.set_position(pc_pos.map(f32::to_bits), false);
            p.conversation = res(dlg_resref);
        }
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_KREIA_TELE_PROXY.to_vec();
    p.template = res("plc_invisobj");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Kreia -- Force Bond".to_vec())],
        fetched: false,
    };
    p.appearance = 0; // placeables.2da row 0 = Invisible (PLC_Invis)
    p.object.set_position(pc_pos.map(f32::to_bits), false);
    p.faction = 5;
    p.object.plot = 1;
    p.useable = 0;
    p.is_static = 1;
    p.conversation = res(dlg_resref);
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

// ====================================================================================================
// Calm Exploration Poller & Dialogue Trigger
// ====================================================================================================

fn is_party_in_combat_or_threatened(runner: &Runner) -> bool {
    if crate::kill_xp::party_in_active_combat(runner) {
        return true;
    }
    let Some(pc_pos) = exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())
    else {
        return false;
    };
    const THREAT_RADIUS_SQ: f32 = 14.0 * 14.0;
    runner.server.area.as_ref().is_some_and(|a| {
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
                dx * dx + dy * dy + dz * dz <= THREAT_RADIUS_SQ
            }
            _ => false,
        })
    })
}

pub fn poll_kreia_telepathy(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    if runner.server.dialogue.gui_state != 0 || crate::dialogue::running(runner).is_some() {
        return false;
    }
    if crate::phase_a::active_solo_ring_bout_in_server(&runner.server) {
        return false;
    }
    if is_party_in_combat_or_threatened(runner) {
        return false;
    }
    let Some(beat) = next_eligible_beat(runner) else {
        return false;
    };
    trigger_telepathy_beat(runner, beat)
}

pub fn trigger_telepathy_beat(runner: &mut Runner, beat: &TelepathyBeatSpec) -> bool {
    let Some(pc) = exile_pc(runner) else {
        return false;
    };
    ensure_globals(runner);
    let active_kreia = find_active_kreia(runner);
    let kreia_present = active_kreia.is_some();
    let conduit = spawn_or_find_telepathy_conduit(runner, beat.dlg_resref);
    let speaker_owner = active_kreia.unwrap_or(conduit);

    let dlg = build_telepathy_dlg(beat, kreia_present);
    runner
        .server
        .dialogue
        .register_custom_dlg(beat.dlg_resref, dlg);
    mark_session_attempted(runner, conduit, beat.bit);

    let mut quiet = crate::script::Quiet;
    let started = crate::dialogue::start(runner, &mut quiet, speaker_owner, pc, beat.dlg_resref, 0);
    if started {
        println!(
            "kreia-telepathy: triggered {} (dlg={}, kreia_present={})",
            beat.id, beat.dlg_resref, kreia_present
        );
    }
    started
}

// ====================================================================================================
// Vanilla `203kreia.dlg` In-Memory Patcher (Entry #88 #2) & Chunked Programmatic DLG Builder
// ====================================================================================================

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

fn dlg_node_with_speaker(speaker: Vec<u8>, text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker,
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

fn dlg_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    dlg_node_with_speaker(Vec::new(), text, script, links)
}

/// Entry #88 #2: Patches retail `203kreia.dlg` in memory to integrate the `[Intelligence 14]`
/// `"me"` not `"the Republic"` reply directly into Kreia's existing vanilla Habat alliance
/// disapproval conversation (`E11` `sr=80031` & `E14` `sr=80034`), with zero premature
/// confrontation. Strictly idempotent across Vanilla & TSLRCM.
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    if !resref.eq_ignore_ascii_case("203kreia") {
        return None;
    }
    let already_patched = vanilla.replies.iter().any(|r| {
        r.text.as_ref().is_some_and(|lt| {
            lt.strings
                .iter()
                .any(|(_, b)| String::from_utf8_lossy(b).contains(HABAT_INT14_PLAYER_TEXT))
        })
    });
    if already_patched {
        return None;
    }

    let mut patched = vanilla.clone();
    let hubs: Vec<(usize, Vec<u8>)> = patched
        .entries
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let sr = e.text.as_ref().map(|lt| lt.strref)?;
            matches!(sr, STRREF_203KREIA_HABAT_AGENDA | STRREF_203KREIA_TOO_VALUABLE)
                .then(|| (idx, e.speaker.clone()))
        })
        .collect();
    if hubs.is_empty() {
        return None;
    }

    let speaker = hubs[0].1.clone();
    let e_resp_idx = patched.entries.len() as u32;
    patched.entries.push(dlg_node_with_speaker(
        speaker,
        HABAT_INT14_KREIA_REPLY,
        "",
        Vec::new(),
    ));
    patched.entry_count = patched.entries.len() as u32;

    let r_int_idx = patched.replies.len() as u32;
    patched.replies.push(dlg_node(
        HABAT_INT14_PLAYER_TEXT,
        S_ACT_HABAT_INT14,
        vec![dlg_link(e_resp_idx, "")],
    ));
    patched.reply_count = patched.replies.len() as u32;

    for (hub_idx, _) in hubs {
        if let Some(entry) = patched.entries.get_mut(hub_idx) {
            entry.links.insert(0, dlg_link(r_int_idx, S_CHK_HABAT_INT14));
            entry.link_count = entry.links.len() as u32;
        }
    }
    Some(patched)
}

/// Builds the complete Rule-13 chunked pure-ASCII `.dlg` tree for `beat`:
/// - `E0`: Chunk 1 of Kreia's opening (`script = ""`, Escape-safe!) -> `R0` (`""` auto-continue).
/// - `E1`: Chunk 2 of Kreia's opening (`script = ""`, Escape-safe!) -> `R1..R6` (6 replies).
/// - `R1..R6`: Player responses (`WIS`, `INT`, `Light`, `Dark`, `Undivided`, `Guard Mind`),
///   each committing its action script strictly on click.
/// - `E2..E7`: Kreia's 1-2 sentence tailored rebuttal, terminating cleanly.
pub fn build_telepathy_dlg(beat: &TelepathyBeatSpec, kreia_present: bool) -> Dlg {
    let prefix = if kreia_present {
        "[Through the Force Bond] "
    } else {
        "[Kreia -- Force Bond] "
    };
    let e0_text = format!("{prefix}{}", beat.opening_chunk_1);
    let e1_text = if kreia_present {
        beat.opening_chunk_2.to_string()
    } else {
        format!("[Kreia -- Force Bond] {}", beat.opening_chunk_2)
    };

    let mut entries = Vec::with_capacity(2 + beat.replies.len());
    let mut replies = Vec::with_capacity(1 + beat.replies.len());

    // E0 -> R0 (empty auto-continue) -> E1 -> R1..R6 -> E2..E7
    entries.push(dlg_node(&e0_text, "", vec![dlg_link(0, "")]));
    let mut cont_reply = dlg_node("", "", vec![dlg_link(1, "")]);
    cont_reply.text = Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, Vec::new())],
    });
    replies.push(cont_reply);

    let mut e1_links = Vec::with_capacity(beat.replies.len());
    for (idx, rep) in beat.replies.iter().enumerate() {
        e1_links.push(dlg_link((idx + 1) as u32, rep.cond_script));
    }
    entries.push(dlg_node(&e1_text, "", e1_links));

    for (idx, rep) in beat.replies.iter().enumerate() {
        let rebuttal_entry_idx = (idx + 2) as u32;
        replies.push(dlg_node(
            rep.player_text,
            rep.act_script,
            vec![dlg_link(rebuttal_entry_idx, "")],
        ));
        let rebuttal_text = if kreia_present {
            rep.kreia_rebuttal.to_string()
        } else {
            format!("[Kreia -- Force Bond] {}", rep.kreia_rebuttal)
        };
        entries.push(dlg_node(&rebuttal_text, "", Vec::new()));
    }

    let r = res(beat.dlg_resref);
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
        starting: vec![dlg_link(0, "")],
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

// ====================================================================================================
// NWScript Outcome Helpers & Dialogue/Object Script Dispatchers
// ====================================================================================================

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

fn shift_alignment(runner: &mut Runner, owner: u32, align: i32, pts: i32) {
    if pts <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    ensure_number_global_server(&mut runner.server, "G_PC_Light_Total");
    ensure_number_global_server(&mut runner.server, "G_PC_Dark_Total");
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(align),
            Value::Int(pts),
            Value::Int(0),
        ],
        owner,
    );
}

fn adjust_kreia_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 {
        return;
    }
    let idx = NPC_KREIA as usize;
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut() {
        if table.influence.len() <= idx {
            table.influence.resize(12.max(idx + 1), -1);
        }
        let prev = table.influence[idx] as i32;
        let cur = if prev < 0 { 50 } else { prev as i64 };
        table.influence[idx] = (cur + i64::from(delta)).clamp(0, 100);
        let ev = if delta > 0 {
            SUMMARY_EVENT_INFLUENCE_GAINED
        } else {
            SUMMARY_EVENT_INFLUENCE_LOST
        };
        runner.server.summary_events.push((ev, NPC_KREIA as u32));
        Some(prev)
    } else {
        None
    };
    if let Some(prev) = prev_raw {
        crate::party_world::record_kreia_influence_delta(runner, prev, delta);
    }
}

fn apply_reply_outcome(
    runner: &mut Runner,
    owner: u32,
    beat: &TelepathyBeatSpec,
    rep: &TelepathyReplySpec,
) {
    if !mark_tele_a_once(runner, beat.bit) {
        return;
    }
    match rep.alignment {
        AlignmentShift::None => {}
        AlignmentShift::Light(pts) => shift_alignment(runner, owner, ALIGN_LIGHT, pts),
        AlignmentShift::Dark(pts) => shift_alignment(runner, owner, ALIGN_DARK, pts),
        AlignmentShift::Undivided(pts) => award_undivided_alignment(runner, pts),
    }
    adjust_kreia_influence(runner, rep.kreia_influence);
    award_xp(runner, owner, rep.xp_reward);
}

fn is_exile_controlled(runner: &Runner) -> bool {
    exile_pc(runner).is_some_and(|pc| runner.server.party.controlled_creature() == pc)
}

/// Custom dialogue conditional & action script dispatcher wired in `dialogue::run_vm`.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_CHK_WIS14 => {
            return Some(Some(i32::from(
                is_exile_controlled(runner) && exile_effective_wisdom(runner) >= 14,
            )));
        }
        S_CHK_WIS15 => {
            return Some(Some(i32::from(
                is_exile_controlled(runner) && exile_effective_wisdom(runner) >= 15,
            )));
        }
        S_CHK_INT14 => {
            return Some(Some(i32::from(
                is_exile_controlled(runner) && exile_effective_intelligence(runner) >= 14,
            )));
        }
        S_CHK_INT15 => {
            return Some(Some(i32::from(
                is_exile_controlled(runner) && exile_effective_intelligence(runner) >= 15,
            )));
        }
        S_CHK_HABAT_INT14 => {
            let ok = is_exile_controlled(runner)
                && exile_effective_intelligence(runner) >= 14
                && !is_tele_a_fired(&runner.server, BIT_A0_HABAT);
            return Some(Some(i32::from(ok)));
        }
        S_ACT_HABAT_INT14 => {
            if is_exile_controlled(runner)
                && exile_effective_intelligence(runner) >= 14
                && mark_tele_a_once(runner, BIT_A0_HABAT)
            {
                adjust_kreia_influence(runner, 8);
                award_xp(runner, owner, 350);
            }
            return Some(None);
        }
        _ => {}
    }
    for beat in &TELEPATHY_BEATS_A {
        for rep in &beat.replies {
            if name == rep.act_script {
                apply_reply_outcome(runner, owner, beat, rep);
                return Some(None);
            }
        }
    }
    None
}

/// Custom object/utility script dispatcher wired in `script::Runner::run_script` and `dialogue::run_vm`.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, _owner: u32) -> bool {
    if name == SCRIPT_KREIA_TELE_POLL {
        let _ = poll_kreia_telepathy(runner);
        return true;
    }
    false
}

// ====================================================================================================
// Unit Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use crate::disturbances::SUMMARY_EVENT_UNDIVIDED;
    use crate::faction_bridge::write_raw_u8;
    use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
    use crate::script::Quiet;

    const KOTOR_MODULES_DIR: &str =
        r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II\Modules";

    fn make_party_table(
        kreia_avail: bool,
        baodur_avail: bool,
        disciple_avail: bool,
    ) -> tsl_formats::save::PartyTable {
        let mut npcs = vec![
            tsl_formats::save::party::Availability {
                available: false,
                selectable: true,
            };
            12
        ];
        npcs[NPC_KREIA as usize].available = kreia_avail;
        npcs[NPC_BAODUR as usize].available = baodur_avail;
        npcs[NPC_DISCIPLE as usize].available = disciple_avail;
        tsl_formats::save::PartyTable {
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
            npcs,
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
        }
    }

    fn make_runner(
        module: &str,
        wis: u8,
        intel: u8,
        kreia_avail: bool,
        kreia_in_area: bool,
        baodur_avail: bool,
        disciple_avail: bool,
    ) -> (Runner, u32) {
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
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        pc.stats.abilities = [12, 12, intel, wis, 12, 12];
        s.register_creature(pc, None);
        s.party.creatures = vec![pc_id.0];
        s.party.npcs = vec![-1];
        s.party.controlled = Some(pc_id.0);

        if kreia_in_area {
            let k_id = s.ids.allocate(false);
            let mut k = tsl_world::Creature::new(k_id);
            k.object.tag = b"kreia".to_vec();
            k.object.max_hp = 120;
            k.object.current_hp = 120;
            k.party_member = 1;
            s.register_creature(k, None);
            s.party.creatures.push(k_id.0);
            s.party.npcs.push(NPC_KREIA);
        }

        s.party.table = Some(make_party_table(kreia_avail, baodur_avail, disciple_avail));
        (
            Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap()),
            pc_id.0,
        )
    }

    #[test]
    fn citadel_force_bond_popups_removed_and_vanilla_203kreia_int14_patched_cleanly() {
        // 1. Citadel Station modules MUST NEVER fire `[Through the Force Bond]` popups
        //    (Habat, Czerka, AND Exchange tremor conversation are all removed per Entry #88 #1-#3!).
        for cit_mod in ["201tel", "202tel", "203tel", "204tel", "207tel", "208tel", "209tel"] {
            let (mut r, _) = make_runner(cit_mod, 16, 16, true, true, false, false);
            write_raw_u8(&mut r, "203TEL_DroidInt_1", 4);
            write_raw_u8(&mut r, "203TEL_Habat", 4);
            write_raw_u8(&mut r, "200TEL_Control", 2);
            write_raw_u8(&mut r, crate::faction_bridge::GLOBAL_REP_APPLIED_A, 0xFF);
            assert!(
                !is_kreia_bonded(&r) && next_eligible_beat(&r).is_none() && !poll_kreia_telepathy(&mut r),
                "{cit_mod} must never fire Force-Bond telepathy popup"
            );
        }

        // 2. Verify live Vanilla & TSLRCM `203kreia.dlg` integrates the INT 14 "me" not "the Republic"
        //    option directly into E11 (sr=80031) & E14 (sr=80034) with zero Senate wording & zero confrontation!
        assert!(HABAT_INT14_PLAYER_TEXT.contains("to me, not the Republic"));
        assert!(!HABAT_INT14_PLAYER_TEXT.contains("Senate"));

        let mods = Path::new(KOTOR_MODULES_DIR);
        if mods.exists() {
            for (label, file) in [("Vanilla", "203tel_dlg.erf"), ("TSLRCM", "203tel.mod")] {
                let path = mods.join(file);
                if !path.exists() {
                    continue;
                }
                let bytes = std::fs::read(&path).unwrap();
                let erf = tsl_formats::erf::Erf::parse(bytes).unwrap();
                let entry = erf.find("203kreia", tsl_formats::ResType(2029)).unwrap();
                let raw = erf.read(entry).unwrap();
                let gff = tsl_world::gff::File::new(raw).unwrap();
                let mut nv = tsl_dialogue::NoAlienVoice;
                let base = Dlg::load(&gff, &res("203kreia"), true, &mut nv);
                assert!(base.ok);

                let patched = patch_dialogue_if_needed("203kreia", &base)
                    .unwrap_or_else(|| panic!("[{label}] failed to patch 203kreia"));
                assert!(patch_dialogue_if_needed("203kreia", &patched).is_none());

                let mut matched = 0usize;
                for (i, e) in base.entries.iter().enumerate() {
                    let sr = e.text.as_ref().map(|lt| lt.strref).unwrap_or(u32::MAX);
                    if matches!(sr, STRREF_203KREIA_HABAT_AGENDA | STRREF_203KREIA_TOO_VALUABLE) {
                        matched += 1;
                        assert!(
                            patched.entries[i]
                                .links
                                .iter()
                                .any(|l| l.active == res(S_CHK_HABAT_INT14))
                        );
                    }
                }
                assert_eq!(matched, 2, "[{label}] must patch both E11 and E14 of 203kreia");
            }
        }

        // 3. Verify `pr_kt_c0_i14` & `pr_kt_a0_int` enforce Exile-only leader guard + INT 14,
        //    stay alignment-neutral, and are strictly idempotent!
        let (mut r_lo, pc_lo) = make_runner("203tel", 16, 13, true, true, false, false);
        assert_eq!(run_custom_dialogue_script(&mut r_lo, S_CHK_HABAT_INT14, pc_lo), Some(Some(0)));
        let (mut r_hi, pc_hi) = make_runner("203tel", 10, 14, true, true, false, false);
        // Companion leader MUST be blocked from seeing or committing Habat INT 14!
        let kreia_id = find_active_kreia(&r_hi).expect("Kreia present");
        r_hi.server.party.controlled = Some(kreia_id);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_CHK_HABAT_INT14, pc_hi), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_ACT_HABAT_INT14, pc_hi), Some(None));
        assert!(!is_tele_a_fired(&r_hi.server, BIT_A0_HABAT));
        assert_eq!(r_hi.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize], 50);

        r_hi.server.party.controlled = Some(pc_hi);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_CHK_HABAT_INT14, pc_hi), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_ACT_HABAT_INT14, pc_hi), Some(None));
        assert!(is_tele_a_fired(&r_hi.server, BIT_A0_HABAT));
        assert_eq!(r_hi.creature_of(pc_hi).unwrap().data.stats.good_evil, 50);
        assert_eq!(r_hi.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize], 58);
        assert_eq!(run_custom_dialogue_script(&mut r_hi, S_CHK_HABAT_INT14, pc_hi), Some(Some(0)));
    }

    #[test]
    fn globals_live_in_image_extended_with_zero_vanilla_slot_consumption() {
        let (mut r, _) = make_runner("231tel", 15, 15, true, false, true, false);
        let vanilla_nums_before = globals::count(&r.server.globals, globals::KIND_NUMBER);
        ensure_globals(&mut r);
        let vanilla_nums_after = globals::count(&r.server.globals, globals::KIND_NUMBER);
        assert_eq!(vanilla_nums_before, vanilla_nums_after);
        assert!(mark_tele_b_once(&mut r, 1 << 0));
        assert!(!mark_tele_b_once(&mut r, 1 << 0));
        assert!(is_tele_b_fired(&r.server, 1 << 0));
    }

    #[test]
    fn works_off_party_and_on_party_chunked_rule10_rule12_rule13_clean() {
        // Off-party case on Telos Surface (`231tel`) with Bao-Dur joined!
        let (mut r_off, _) = make_runner("231tel", 15, 15, true, false, true, false);
        assert!(is_kreia_bonded(&r_off));
        assert!(find_active_kreia(&r_off).is_none());
        assert!(poll_kreia_telepathy(&mut r_off));
        let owner = r_off.server.dialogue.gui_owner;
        let conduit_app = r_off
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .get(&ObjectId(owner))
            .and_then(|t| match t {
                Thing::Placeable(p) => Some((p.appearance, p.object.tag.clone())),
                _ => None,
            })
            .expect("off-party telepathy must speak via invisible pr_kt_conduit");
        assert_eq!(conduit_app.0, 0);
        assert_eq!(conduit_app.1, TAG_KREIA_TELE_PROXY);

        // On-party case on Telos Surface!
        let (mut r_on, _) = make_runner("231tel", 15, 15, true, true, true, false);
        let kreia_id = find_active_kreia(&r_on).expect("Kreia creature present");
        assert!(poll_kreia_telepathy(&mut r_on));
        assert_eq!(r_on.server.dialogue.gui_owner, kreia_id);

        // Audit VO manifest (1 + 5 * 8 = 41 unique lines) & Rule 10/12/13 constraints!
        let manifest = kreia_telepathy_vo_manifest();
        assert_eq!(manifest.len(), 41);
        let mut seen_resrefs = std::collections::HashSet::new();
        let mut seen_notes = std::collections::HashSet::new();
        for entry in &manifest {
            assert!(!entry.resref.is_empty() && entry.resref.len() <= 16 && entry.resref.is_ascii());
            assert!(seen_resrefs.insert(entry.resref), "duplicate VO ResRef {}", entry.resref);
            assert!(seen_notes.insert(entry.speaker_note), "repeated acting note {}", entry.resref);
            assert!(entry.line_text.len() <= 210, "Rule 13 chunk cap on {}", entry.resref);
            assert!(!entry.line_text.contains("tremor ripple"), "Exchange tremor deleted");
        }

        for beat in &TELEPATHY_BEATS_A {
            for &present in &[false, true] {
                let dlg = build_telepathy_dlg(beat, present);
                assert!(dlg.ok);
                assert_eq!(dlg.entries.len(), 8, "2 opening chunks + 6 rebuttals");
                assert_eq!(dlg.replies.len(), 7, "1 auto-continue + 6 player replies");
                assert_eq!(dlg.entries[0].script, [0; 16]);
                assert_eq!(dlg.entries[1].script, [0; 16]);
                for node in dlg.entries.iter().chain(dlg.replies.iter()) {
                    assert!(node.speaker.is_empty());
                    assert_eq!(node.sound, [0; 16]);
                    assert_eq!(node.no_vo, 1);
                }
            }
        }
    }

    #[test]
    fn escape_never_grants_rewards_and_clicking_all_5_post_citadel_beats_commits_cleanly() {
        // 1. Escape on E0 commits NOTHING and does not re-trigger in the same visit!
        let (mut r_esc, pc) = make_runner("231tel", 15, 15, true, false, true, false);
        assert!(poll_kreia_telepathy(&mut r_esc));
        let owner = r_esc.server.dialogue.gui_owner;
        let mut quiet = Quiet;
        let _ = crate::dialogue::reply_dialog(
            &mut r_esc,
            &mut quiet,
            owner,
            crate::dialogue::PLAYER,
            0,
            1,
            0,
            0,
        );
        r_esc.server.dialogue.gui_state = 0;
        r_esc.server.dialogue.gui_owner = 0;
        assert_eq!(get_tele_a(&r_esc.server), 0);
        assert_eq!(r_esc.creature_of(pc).unwrap().data.stats.good_evil, 50);
        assert!(!poll_kreia_telepathy(&mut r_esc));

        // 2. Live dialogue stepping across all 5 post-Citadel beats x all 6 replies!
        let beat_modules: [&str; 5] = ["231tel", "003ebo", "302nar", "605dan", "502ond"];
        for (beat_idx, beat) in TELEPATHY_BEATS_A.iter().enumerate() {
            for (reply_idx, rep) in beat.replies.iter().enumerate() {
                let (mut r, pc_id) =
                    make_runner(beat_modules[beat_idx], 16, 16, true, false, true, true);
                assert!(trigger_telepathy_beat(&mut r, beat));
                let dlg_owner = r.server.dialogue.gui_owner;
                let mut q = Quiet;

                // Step past E0 -> R0 (auto-continue) -> E1, then pick reply `reply_idx`!
                let _ = crate::dialogue::advance(&mut r, &mut q, true, 60_000);
                let _ = crate::dialogue::reply(&mut r, &mut q, dlg_owner, crate::dialogue::PLAYER, 0);
                let _ = crate::dialogue::advance(&mut r, &mut q, true, 60_000);
                let _ = crate::dialogue::reply(
                    &mut r,
                    &mut q,
                    dlg_owner,
                    crate::dialogue::PLAYER,
                    reply_idx as u32,
                );

                assert!(is_tele_a_fired(&r.server, beat.bit));
                let expected_inf = (50 + rep.kreia_influence).clamp(0, 100) as i64;
                assert_eq!(
                    r.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize],
                    expected_inf
                );
                match rep.alignment {
                    AlignmentShift::None => {
                        assert_eq!(r.creature_of(pc_id).unwrap().data.stats.good_evil, 50);
                    }
                    AlignmentShift::Light(pts) => {
                        assert_eq!(
                            r.creature_of(pc_id).unwrap().data.stats.good_evil,
                            50 + pts as u16
                        );
                    }
                    AlignmentShift::Dark(pts) => {
                        assert_eq!(
                            r.creature_of(pc_id).unwrap().data.stats.good_evil,
                            50 - pts as u16
                        );
                    }
                    AlignmentShift::Undivided(pts) => {
                        assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), pts);
                        assert!(
                            r.server
                                .summary_events
                                .contains(&(SUMMARY_EVENT_UNDIVIDED, u32::from(pts)))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn campaign_triggers_and_combat_safety_work_across_post_citadel_hubs() {
        let mut q = Quiet;
        for blocked in ["001ebo", "101per", "106per", "151har", "202tel", "204tel", "209tel", "851nih", "901mal"] {
            let (r, _) = make_runner(blocked, 16, 16, true, true, true, true);
            assert!(!is_kreia_bonded(&r), "{blocked} must block telepathy");
        }
        let (mut r_end, _) = make_runner("650dan", 16, 16, true, false, true, true);
        write_raw_u8(&mut r_end, "650DAN_Jedi_End", 1);
        assert!(!is_kreia_bonded(&r_end));

        let (r3, _) = make_runner("232tel", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r3).map(|b| b.bit), Some(BIT_A3_SURFACE));

        let (mut r4, _) = make_runner("003ebo", 15, 15, true, false, true, false);
        write_raw_u8(&mut r4, "262TEL_Escape_Telos", 1);
        assert_eq!(next_eligible_beat(&r4).map(|b| b.bit), Some(BIT_A4_ATRIS));

        let (r5, _) = make_runner("302nar", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r5).map(|b| b.bit), Some(BIT_A5_NAR_SHADDAA));

        let (r6, _) = make_runner("605dan", 15, 15, true, false, true, true);
        assert_eq!(next_eligible_beat(&r6).map(|b| b.bit), Some(BIT_A6_MIKAL));

        let (r7, _) = make_runner("502ond", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r7).map(|b| b.bit), Some(BIT_A7_ONDERON));

        let (mut r_sc, pc_sc) = make_runner("301nar", 15, 15, true, false, true, false);
        assert!(matches!(
            r_sc.run_script(SCRIPT_KREIA_TELE_POLL.as_bytes(), pc_sc, &mut q),
            Some(Ok(()))
        ));
        assert!(r_sc.server.dialogue.custom_dlgs.contains_key(DLG_KT_NAR));
    }
}
