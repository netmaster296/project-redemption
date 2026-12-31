//! Project Redemption -- Kreia Force-Bond Telepathic Interjection Engine (`kreia_telepathy.rs`).
//!
//! Brings Kreia's pervasive mental presence alive across Telos, Nar Shaddaa, Dantooine, Dxun, and
//! Onderon: even when Kreia is left back aboard the *Ebon Hawk*, the Force Bond lets her cut
//! directly into the Exile's thoughts at key political and moral inflection points, probing the
//! minds of those around you to expose their dark secrets, quiet fears, and leverage points.
//!
//! ## Locked Cross-Swarm Contracts
//! - **Zero Vanilla Slot Consumption (`Image::extended`):** Uses `PR_KREIA_TELE_A` (15 B) and
//!   `PR_KREIA_TELE_B` (15 B), both `<= 21` ASCII bytes with `PR_*` prefix routed automatically
//!   into `globals::Image::extended`.
//! - **Works On-Party AND Off-Party:** Uses Kreia's actual creature when she is alive in the
//!   current area, or a clean invisible `[Kreia -- Force Bond]` conduit placeable (`pr_kt_conduit`,
//!   `appearance = 0` `PLC_Invis`, `speaker = ""` on all nodes so `GetSpeaker` NEVER aborts).
//! - **Strictly Escape-Safe:** Triggering a telepathic beat NEVER sets `PR_KREIA_TELE_A` or grants
//!   any influence, alignment, Undivided points, or XP. All outcomes live exclusively on real
//!   NWScript reply action scripts (`pr_kt_a*`, `<= 16` lowercase ASCII bytes), with per-area-visit
//!   suppression stored on `pr_kt_conduit`'s `locals[0]` so aborting with Escape never loops and
//!   never grants free rewards.
//! - **Rule 10 (Zero Mismatched Retail VO Reuse):** Every custom dialogue node leaves
//!   `sound = [0; 16]` and `no_vo = 1` until bespoke Orpheus-3B + SNAC + `LIP V1.0` pairs are
//!   synthesized from [`KREIA_TELEPATHY_VO_MANIFEST`].
//! - **Pure 7-bit ASCII prose throughout.** Zero retail files modified.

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
use crate::faction_bridge::{
    GLOBAL_REP_APPLIED_A, is_pre_telos_locked_module, read_global_any, read_raw_u8,
};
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

/// Wave 1 telepathic interjection bitmask (`u8`, 8 beats A0..A7, stored in `Image::extended`).
pub const GLOBAL_KREIA_TELE_A: &str = "PR_KREIA_TELE_A";
/// Reserved Wave 2 midgame/endgame telepathic interjection bitmask (`u8`, stored in `Image::extended`).
pub const GLOBAL_KREIA_TELE_B: &str = "PR_KREIA_TELE_B";

// Bit definitions for `PR_KREIA_TELE_A` (idempotent one-shots, set strictly on reply action!).
pub const BIT_A0_HABAT: u8 = 1 << 0;
pub const BIT_A1_LORSO: u8 = 1 << 1;
pub const BIT_A2_EXCHANGE: u8 = 1 << 2;
pub const BIT_A3_SURFACE: u8 = 1 << 3;
pub const BIT_A4_ATRIS: u8 = 1 << 4;
pub const BIT_A5_NAR_SHADDAA: u8 = 1 << 5;
pub const BIT_A6_MIKAL: u8 = 1 << 6;
pub const BIT_A7_ONDERON: u8 = 1 << 7;

/// Invisible off-camera telepathic voice conduit tag (`<= 16` lowercase ASCII bytes).
pub const TAG_KREIA_TELE_PROXY: &[u8] = b"pr_kt_conduit";
/// Optional object/utility script name (`<= 16` lowercase ASCII bytes) wired in `script.rs`/`dialogue.rs`.
pub const SCRIPT_KREIA_TELE_POLL: &str = "pr_kt_poll";

// Dialogue ResRefs (<= 16 lowercase ASCII bytes).
pub const DLG_KT_HABAT: &str = "pr_kt_habat";
pub const DLG_KT_LORSO: &str = "pr_kt_lorso";
pub const DLG_KT_EXCH: &str = "pr_kt_exch";
pub const DLG_KT_SURF: &str = "pr_kt_surf";
pub const DLG_KT_ATRIS: &str = "pr_kt_atris";
pub const DLG_KT_NAR: &str = "pr_kt_nar";
pub const DLG_KT_MIKAL: &str = "pr_kt_mikal";
pub const DLG_KT_OND: &str = "pr_kt_ond";

// Shared ability-check conditional scripts (<= 16 lowercase ASCII bytes).
pub const S_CHK_WIS14: &str = "pr_kt_c_w14";
pub const S_CHK_WIS15: &str = "pr_kt_c_w15";
pub const S_CHK_INT14: &str = "pr_kt_c_i14";
pub const S_CHK_INT15: &str = "pr_kt_c_i15";

/// KOTOR II `PARTYTABLE.res` slot index for Disciple / Mikal (`NPC_DISCIPLE = 11`).
pub const NPC_DISCIPLE: i32 = 11;

/// `PR_REP_APPLIED_A` bits 3..=6: Samhan Dobo busted/helped OR Luxa/Slusk resolved.
const EXCHANGE_RESOLVED_MASK_A: u8 = 0b0111_1000;

// ====================================================================================================
// Beat & Reply Outcome Data Model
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
    /// Conditional script resref (`""` = unconditional, else e.g. `pr_kt_c_w14`).
    pub cond_script: &'static str,
    /// Action script resref run strictly when this reply is clicked (`<= 16` lowercase ASCII).
    pub act_script: &'static str,
    /// Player reply text (pure ASCII).
    pub player_text: &'static str,
    /// Kreia's tailored rebuttal to this exact reply (pure ASCII).
    pub kreia_rebuttal: &'static str,
    /// Planned bespoke Orpheus-3B VO ResRef (`<= 16` lowercase ASCII; NOT bound to `node.sound` yet!).
    pub planned_vo_resref: &'static str,
    /// Stakes-matched Entry #42 acting direction for this exact rebuttal (pure ASCII).
    pub planned_vo_direction: &'static str,
    /// Alignment or Undivided shift granted upon clicking this reply.
    pub alignment: AlignmentShift,
    /// Kreia influence delta (`NPC_KREIA = 6`, also feeds `PR_KREIA_INF_ABS`).
    pub kreia_influence: i32,
    /// XP awarded upon clicking this reply.
    pub xp_reward: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TelepathyBeatSpec {
    /// Bit index `0..8` inside `PR_KREIA_TELE_A`.
    pub bit_index: u8,
    /// Bitmask (`1 << bit_index`).
    pub bit: u8,
    /// Pure-ASCII beat identifier.
    pub id: &'static str,
    /// Custom dialogue ResRef (`<= 16` lowercase ASCII).
    pub dlg_resref: &'static str,
    /// Planned bespoke Orpheus-3B VO ResRef for the opening entry (`<= 16` lowercase ASCII).
    pub opening_vo_resref: &'static str,
    /// Stakes-matched Entry #42 acting direction for this beat's opening probe (pure ASCII).
    pub opening_vo_direction: &'static str,
    /// Kreia's telepathic opening probe (pure ASCII, prefixed dynamically on build).
    pub opening_text: &'static str,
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

/// All 8 Wave 1 Force-Bond Telepathic Interjection Beats (`PR_KREIA_TELE_A` bits `0..=7`).
pub const TELEPATHY_BEATS_A: [TelepathyBeatSpec; 8] = [
    // ------------------------------------------------------------------------------------------------
    // Bit A0: 204tel / Citadel -- Chodo Habat Alliance Disapproval
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 0,
        bit: BIT_A0_HABAT,
        id: "citadel_habat_alliance",
        dlg_resref: DLG_KT_HABAT,
        opening_vo_resref: "pr_kt0_e0",
        opening_vo_direction: "Icy, clipped contempt through the Force Bond (subtle cavernous whisper DSP) -- disapproving mentor cutting through Ithorian serenity to expose Habat's trembling panic.",
        opening_text: "You hand your strength to Chodo Habat as though gratitude were currency. Do you not hear what trembles beneath that serene Ithorian cadence? I brushed the edges of his mind while he praised you -- he is terrified that the Republic Senate has already written Telos off as a failed debt. Ally with desperate men if you must, Exile, but remember: gratitude is merely a softer leash.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a0_wis",
                player_text: "[Wisdom 14] You are not uneasy about Chodo Habat, Kreia. You are afraid of what it means if something broken can genuinely be healed without a leash.",
                kreia_rebuttal: "Careful. You listen too deeply along the bond, and hear echoes you are not yet ready to weigh. Even so... perhaps there is sharper sight in you than I expected. Watch Habat closely, and prove my doubt wrong if you can.",
                planned_vo_resref: "pr_kt0_e1",
                planned_vo_direction: "Momentarily caught off-guard -- tight warning edge softening into grudging, veiled fascination as the Exile reads Kreia's own fear along the Habat bond.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a0_int",
                player_text: "[Intelligence 14] Think two moves ahead. If Coruscant abandons Telos, the Ithorians will owe their survival -- and Citadel's restoration grid -- to me, not the Senate.",
                kreia_rebuttal: "Ah... now that is the voice of one who remembers how wars are actually won. A desperate steward who owes you his domes will open doors no credit chit can buy. Good. Hold that edge, and never mistake utility for charity.",
                planned_vo_resref: "pr_kt0_e2",
                planned_vo_direction: "Low, pleased strategic warmth -- sly master approving a veteran general's realpolitik over Habat's restoration leverage.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a0_ls",
                player_text: "If Habat is desperate, that is all the more reason to stand with people trying to mend a dead world.",
                kreia_rebuttal: "Always the shield raised for strangers who would fold the moment you turn your back. Compassion feels noble in the quiet of a conservatory -- wait until it costs you blood to see what their thanks weigh.",
                planned_vo_resref: "pr_kt0_e3",
                planned_vo_direction: "Withered, biting disdain -- dry scorn aimed at naive Jedi charity inside Habat's quiet conservatory.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a0_ds",
                player_text: "Good. A frightened alien who thinks he owes me his restoration project is far easier to bend than a confident one.",
                kreia_rebuttal: "Better. Fear bends steel faster than sermons ever will. Just see that you tighten the grip subtly -- break Habat openly, and you hand the station's trade ledgers straight to Czerka's parasites.",
                planned_vo_resref: "pr_kt0_e4",
                planned_vo_direction: "Cool, calculating endorsement tempered with a sharp tactical caution -- approving leverage while checking clumsy brutality against Habat.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a0_und",
                player_text: "I did not bind myself to Habat's faith or Czerka's greed. A living planet is leverage worth keeping upright on my own terms.",
                kreia_rebuttal: "Neither sentimental nor wasteful. If you can keep Telos breathing while remaining unowned by the men who tend it, you will have learned a lesson the Jedi Council never grasped.",
                planned_vo_resref: "pr_kt0_e5",
                planned_vo_direction: "Quiet, impressed equilibrium -- understated respect as the Exile refuses both Habat's dogma and Czerka's greed.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a0_cls",
                player_text: "Stay out of Chodo Habat's mind -- and out of mine.",
                kreia_rebuttal: "Close your doors if you wish, Exile. Truth does not vanish merely because you refuse to hear who whispers it.",
                planned_vo_resref: "pr_kt0_e6",
                planned_vo_direction: "Unbothered, frosty withdrawal -- crisp parting barb as she retreats from the Habat mental rebuke.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A1: 209tel / Citadel -- Jana Lorso & Czerka's Rot
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 1,
        bit: BIT_A1_LORSO,
        id: "citadel_lorso_czerka_rot",
        dlg_resref: DLG_KT_LORSO,
        opening_vo_resref: "pr_kt1_e0",
        opening_vo_direction: "Quiet predatory sharpness with disgusted amusement -- tasting Jana Lorso's corporate panic and coldly warning the Exile to keep their hand on the blade.",
        opening_text: "So you chose Czerka's table. Listen closely to Jana Lorso's thoughts -- they reek of petty greed and something far more useful: raw corporate terror. She is drowning in falsified surface ledgers, terrified her regional directors will audit Citadel and bury her career. Already she weighs how cheaply she can discard you once the droid is wired. If you use parasites, Exile, make certain it is your hand on the blade.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a1_wis",
                player_text: "[Wisdom 14] You recognized her terror of failure instantly because it is the same hollow hunger that drives every petty Sith who mistakes greed for strength.",
                kreia_rebuttal: "Well observed. Whether wrapped in a corporate tunic or a dark robe, small minds mistake hoarding for power. Remember that scent -- you will smell it again on far more dangerous worlds than Citadel Station.",
                planned_vo_resref: "pr_kt1_e1",
                planned_vo_direction: "Incisive, approving gravity -- quietly satisfied mentor linking Lorso's corporate hoarding to petty Sith weakness.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a1_int",
                player_text: "[Intelligence 14] An executive terrified of an audit signs reckless clearances. Lorso's panic gets me Czerka's surface shuttles and restricted manifests without firing a shot.",
                kreia_rebuttal: "Precisely. Fear makes bureaucrats sloppy, and sloppy masters leave every vault unlocked. Drain every clearance her panic buys you, then leave her to answer to her board alone.",
                planned_vo_resref: "pr_kt1_e2",
                planned_vo_direction: "Crisp, razor-edged delight -- surgical approval of bleeding Czerka's clearances dry without firing a shot.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a1_ls",
                player_text: "I only took Czerka's offer to track down the Ebon Hawk. When the time comes, I will not let Lorso bleed Telos dry.",
                kreia_rebuttal: "Half-measures, Exile. If you sup with carrion birds while pretending your hands stay clean, you inherit their filth without claiming their reach.",
                planned_vo_resref: "pr_kt1_e3",
                planned_vo_direction: "Impatient, cutting exasperation -- scolding timid half-measures when dealing with Czerka carrion birds.",
                alignment: AlignmentShift::Light(5),
                kreia_influence: -2,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a1_ds",
                player_text: "Let her think she bought me. Once I have stripped Czerka's credits and shuttles, I will crush her career in front of her own directors.",
                kreia_rebuttal: "Good. Let her smile behind her desk while you cut the floor out from beneath her chair. A parasite only deserves to live while it feeds its host.",
                planned_vo_resref: "pr_kt1_e4",
                planned_vo_direction: "Silky, venomous satisfaction -- dark relish in cutting the floor out from under Jana Lorso's desk.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 6,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a1_und",
                player_text: "Czerka and the Ithorians are pieces on a board. I owe loyalty to neither -- only to finding who is hunting me.",
                kreia_rebuttal: "Clarity, at last. Use their rivalry, refuse their creeds, and step off this station stronger than every faction scheming to own it.",
                planned_vo_resref: "pr_kt1_e5",
                planned_vo_direction: "Calm, resonant relief -- austere validation of detached clarity above Citadel's corporate and ecological factions.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a1_cls",
                player_text: "I do not need your running commentary inside my head every time I strike a bargain.",
                kreia_rebuttal: "Then learn to read the rot behind polite smiles yourself, and I shall have less reason to intrude.",
                planned_vo_resref: "pr_kt1_e6",
                planned_vo_direction: "Dry, acid composure -- coolly dismissive retort over the Exile brushing off her Czerka warning.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A2: 202tel / 207tel -- Exchange / Samhan / Luxa & Slusk Shadows
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 2,
        bit: BIT_A2_EXCHANGE,
        id: "citadel_exchange_shadows",
        dlg_resref: DLG_KT_EXCH,
        opening_vo_resref: "pr_kt2_e0",
        opening_vo_direction: "Hushed, conspiratorial tension -- dark intelligence briefing leaning close through the bond as she drops G0-T0's name like a cold weight.",
        opening_text: "Did you feel the tremor ripple through the station's Exchange minds just now? From Samhan Dobo's cramped stall to Loppak Slusk's guarded suite and Luxa's sharp little schemes, every last one of them hides the same cold dread behind their bluster. They are not afraid of the Telos Security Force. They are terrified of an unseen eye watching Citadel's credit streams from Nar Shaddaa -- a shadow named G0-T0 who never forgets a bounty.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a2_wis",
                player_text: "[Wisdom 14] You are passing their fear of Nar Shaddaa through the bond to sharpen my focus on the bounty before we even leave Telos.",
                kreia_rebuttal: "Of course I am. A hunter who knows the shape of the net before stepping onto the Smuggler's Moon rarely dies in a back alley. Remember that name when our course turns Rimward.",
                planned_vo_resref: "pr_kt2_e1",
                planned_vo_direction: "Matter-of-fact, flinty candor -- unsentimental strategist openly owning her lesson before Nar Shaddaa.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a2_int",
                player_text: "[Intelligence 14] If a distant syndicate master monitors Citadel through frightened middlemen, disrupting his local cells starves his intelligence -- or forces him to reveal himself.",
                kreia_rebuttal: "Exactly so. Pull hard enough on a web's outer threads and the spider must step into the light to repair it. You are beginning to read the galaxy as a single board.",
                planned_vo_resref: "pr_kt2_e2",
                planned_vo_direction: "Keen, quiet pride -- chessmaster watching her pupil tug the outer threads of G0-T0's syndicate web.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a2_ls",
                player_text: "Whoever watches from Nar Shaddaa, breaking the Exchange's stranglehold here protects ordinary citizens on Citadel Station.",
                kreia_rebuttal: "Another weed plucked while the root feasts untouched in Hutt space. Still, even blind blows leave bruises -- see that you survive the answer they send back.",
                planned_vo_resref: "pr_kt2_e3",
                planned_vo_direction: "Weary, sardonic realism -- faint sigh at surface-level heroics ending with a grim warning about Exchange retaliation.",
                alignment: AlignmentShift::Light(5),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a2_ds",
                player_text: "Good. Let this unseen crime lord hear my name in his lieutenants' panic. Fear travels faster than any courier.",
                kreia_rebuttal: "A loud threat draws sharp knives, yet fear well-aimed can make rivals turn on one another before you arrive. Just do not mistake noise for control.",
                planned_vo_resref: "pr_kt2_e4",
                planned_vo_direction: "Low, measured critique -- tempering the Exile's loud swagger with cool tactical restraint against syndicate knives.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a2_und",
                player_text: "An unseen puppeteer only holds power while his strings stay hidden. Now I know where the threads lead.",
                kreia_rebuttal: "Yes. Every shadow loses half its terror the moment you map the wall that casts it. Keep that name locked in your thoughts until we reach Nar Shaddaa.",
                planned_vo_resref: "pr_kt2_e5",
                planned_vo_direction: "Steady, hushed certainty -- quiet nod of respect as the Exile maps G0-T0's shadow without fear.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a2_cls",
                player_text: "Keep your mind-reading to yourself until we actually set foot on Nar Shaddaa.",
                kreia_rebuttal: "Suit yourself. Forewarning is wasted on those who prefer to meet every ambush blind.",
                planned_vo_resref: "pr_kt2_e6",
                planned_vo_direction: "Cool, clipped shrug -- dry dismissal of an Exile who chooses to walk into Hutt-space ambushes blind.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A3: 231tel / 232tel -- Telos Surface Echoes & Hidden Thoughts of Atton/Bao-Dur
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 3,
        bit: BIT_A3_SURFACE,
        id: "telos_surface_companion_minds",
        dlg_resref: DLG_KT_SURF,
        opening_vo_resref: "pr_kt3_e0",
        opening_vo_direction: "Haunting, intimate clinical whisper -- mingling melancholy regret over Bao-Dur's Malachor shrapnel with dark fascination at Atton's frantic pazaak shields.",
        opening_text: "Walk quietly across this scarred crust and listen to the two minds trailing at your heels. Bao-Dur carries Malachor like shrapnel beneath his ribs -- every time he calls you General, he begs for absolution he knows you cannot grant. And our charming pilot? Whenever I brush his skull, he throws up frantic stacks of pazaak cards to bury bloodstained memories he prays you never uncover. How easily grief and guilt can be forged into obedient weapons.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS15,
                act_script: "pr_kt_a3_wis",
                player_text: "[Wisdom 15] Stop! I felt you slip past Bao-Dur's quiet walls and press straight against Atton's shields. Leave their minds untouched, Kreia.",
                kreia_rebuttal: "So... you caught the touch before I withdrew. Impressive. Do not flatter yourself with outrage, Exile -- you draw wounded souls to you like iron filings to a magnet. If you refuse to know what fractures your companions hide, those fractures will break you both.",
                planned_vo_resref: "pr_kt3_e1",
                planned_vo_direction: "Brief, genuine surprise giving way to intense, dark warning -- caught red-handed probing Atton and Bao-Dur yet fiercely defending her lesson.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a3_int",
                player_text: "[Intelligence 14] A pilot who drills mental card games against Force-sensitives was trained to hunt Jedi -- or hide from them. And Bao-Dur built the weapon at Malachor. I do not need you to read a room.",
                kreia_rebuttal: "Excellent. You noticed the pazaak wall yourself and traced its training back to the war. Keep watching both of them with that cold eye, and neither guilt nor old allegiances will catch you off guard.",
                planned_vo_resref: "pr_kt3_e2",
                planned_vo_direction: "Sharp, admiring approval -- genuinely impressed that the Exile independently decoded Atton's pazaak discipline.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_ls",
                player_text: "Bao-Dur and Atton are companions, not levers for you to pry open. They have suffered enough without you digging through their scars.",
                kreia_rebuttal: "Tender loyalty toward broken men -- how very Jedi of you. Remember those words when a buried past turns into a knife in the dark.",
                planned_vo_resref: "pr_kt3_e3",
                planned_vo_direction: "Mocking, frosty tenderness turning ominous -- scorning blind companion trust as a knife waiting in the dark.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_ds",
                player_text: "A guilty engineer and a killer with secrets. Keep listening to them, Kreia -- every debt they hide is another chain I can pull.",
                kreia_rebuttal: "Good. Sentiment blinds a commander, while knowing every secret your followers guard turns a ragged crew into instruments that never slip your hand.",
                planned_vo_resref: "pr_kt3_e4",
                planned_vo_direction: "Cold, approving commander's cadence -- chilling validation of forging crew secrets into obedient instruments.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 6,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_und",
                player_text: "Everyone who survived Malachor carries fractures. Understanding their weight is clarity; twisting their grief into a leash is your game, not mine.",
                kreia_rebuttal: "A narrow distinction -- yet you draw it with open eyes rather than blind faith. See that your understanding stays sharper than their ghosts.",
                planned_vo_resref: "pr_kt3_e5",
                planned_vo_direction: "Pensive, grudging gravity -- sober respect for an Exile who sees companions' scars clearly without turning cruel.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a3_cls",
                player_text: "Watch the Czerka mercenaries ahead, not the private thoughts of my crew.",
                kreia_rebuttal: "Mercenaries fire from the front, Exile. Secrets strike from behind.",
                planned_vo_resref: "pr_kt3_e6",
                planned_vo_direction: "Curt, bone-dry aphorism -- two-beat glacial warning hanging in the Telos wind.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A4: 262tel / 003ebo -- Atris & Brianna's Unspoken Secret
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 4,
        bit: BIT_A4_ATRIS,
        id: "polar_atris_brianna_secret",
        dlg_resref: DLG_KT_ATRIS,
        opening_vo_resref: "pr_kt4_e0",
        opening_vo_direction: "Piercing, scalpel-cold intensity -- venomous scorn for Atris's hidden Sith holocrons contrasting with sharp clinical dissection of Brianna's divided heart.",
        opening_text: "Now that the ice of that tomb lies behind us, taste what lingered in the air of Atris's chamber. While she preaches purity in white robes, her mind coils around a hidden vault of Sith holocrons -- whispering dark relics she hoards in secret, drinking their poison while calling it vigilance. And the youngest Handmaiden who follows you? Her thoughts are split straight down the bone: sworn to spy on you for Atris, yet aching to learn the truth of her own Jedi mother.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS15,
                act_script: "pr_kt_a4_wis",
                player_text: "[Wisdom 15] You recognized the whisper of Sith holocrons behind Atris's throne far too easily, Kreia. You know that cold hunger firsthand.",
                kreia_rebuttal: "Every scholar who stares long enough into the dark learns the cadence of its voice. Do not waste your insight chasing shadows in my past when Atris's hypocrisy still waits in the snow to trap you.",
                planned_vo_resref: "pr_kt4_e1",
                planned_vo_direction: "Guarded, defensive steel beneath smooth composure -- deflecting a dangerously accurate strike at her own Sith past.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a4_int",
                player_text: "[Intelligence 14] If Atris dispatched a spy who already doubts her mistress, she handed me an asset, not a threat. Plain truth will turn Brianna faster than suspicion ever could.",
                kreia_rebuttal: "Sharp. A spy bound by half-truths shatters the moment someone stronger speaks plainly. Give the girl the answers Atris withheld, and Atris's own watcher becomes her undoing.",
                planned_vo_resref: "pr_kt4_e2",
                planned_vo_direction: "Crisp, gleeful strategic precision -- relishing the irony of turning Atris's own Handmaiden watcher with plain truth.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_ls",
                player_text: "Then Brianna deserves honesty instead of another cage of secrets -- and Atris must be stopped before those relics finish consuming her.",
                kreia_rebuttal: "You would still save the judge who cast you out, and gentle the blade sent to watch you sleep. Beware that mercy does not blind you when Atris finally drops her mask.",
                planned_vo_resref: "pr_kt4_e3",
                planned_vo_direction: "Bitter, incredulous caution -- half-mocking, half-urgent warning that mercy for Atris will invite a deadly ambush.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -2,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_ds",
                player_text: "A hypocrite rotting in ice and a servant already cracking. When I return to that academy, I will take her holocrons and break her pride alike.",
                kreia_rebuttal: "Let her drown in her own hollow virtue, then. Just remember that Sith holocrons whisper lies as sweetly as Jedi historians do -- take their knowledge without kneeling to their rot.",
                planned_vo_resref: "pr_kt4_e4",
                planned_vo_direction: "Dark, coldly pragmatic mentorship -- endorsing Atris's ruin while firmly warning against kneeling to Sith holocron lies.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_und",
                player_text: "Atris hoards the Dark in secret while worshipping the Light in public. Both halves destroy her because she refuses to look at either cleanly.",
                kreia_rebuttal: "At last, someone sees Atris as she truly is: a mirror cracked straight through the middle. Stand whole where she fractured, and neither her holocrons nor her Council will ever own you.",
                planned_vo_resref: "pr_kt4_e5",
                planned_vo_direction: "Deep, rare philosophical resonance -- quiet triumph as the Exile diagnoses Atris's split mirror with complete clarity.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a4_cls",
                player_text: "We are off the ice, Kreia. Save your post-mortems on Atris for later.",
                kreia_rebuttal: "She is not done with you, Exile -- and ignoring the rot behind her walls will not keep it from following us across the stars.",
                planned_vo_resref: "pr_kt4_e6",
                planned_vo_direction: "Low, prophetic chill -- lingering foreboding as she refuses to let Atris's threat be dismissed.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A5: 301nar / 302nar -- Nar Shaddaa Refugee Sector Psychic Din
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 5,
        bit: BIT_A5_NAR_SHADDAA,
        id: "nar_shaddaa_psychic_din",
        dlg_resref: DLG_KT_NAR,
        opening_vo_resref: "pr_kt5_e0",
        opening_vo_direction: "Expansive, oppressive gravity -- opening a floodgate of ten thousand desperate refugee voices, slow relentless cadence grinding like planetary gears.",
        opening_text: "Open your mind for one breath and hear this moon as I hear it. Ten thousand refugee minds pressed into rusted durasteel, screaming silent bargains for food, passage, or mercy -- while Exchange enforcers sell hope by the credit and an unseen puppeteer measures their suffering like ledger ink. Do you recognize the pattern? Mandalorian Wars, Jedi Civil War, endless Cycles of slaughter grinding the weak into the gears of the next cartel.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a5_wis",
                player_text: "[Wisdom 14] You pushed that chorus of despair into my thoughts on purpose -- not so I would pity them, but so I would resent the Force for letting the Cycle grind on.",
                kreia_rebuttal: "Would that more Jedi heard it clearly instead of hiding behind serene hymns. Yes, I opened the door so you could feel the weight of what the Force calls balance. Look without flinching, and decide whether such a wheel deserves to keep turning.",
                planned_vo_resref: "pr_kt5_e1",
                planned_vo_direction: "Raw, fierce conviction surfacing briefly -- unmasking her bitter hatred of the Force's cruel wheel with stark honesty.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT14,
                act_script: "pr_kt_a5_int",
                player_text: "[Intelligence 14] Cycles do not turn by mysticism, Kreia. They turn on credit flows, dock tariffs, and fear. Whoever pulls the Exchange's strings here is running a precision economic trap.",
                kreia_rebuttal: "Good. Strip away the poetry and look straight at the machinery. Starve the overseers, read the choke points, and you will flush Nar Shaddaa's hidden master out of the dark.",
                planned_vo_resref: "pr_kt5_e2",
                planned_vo_direction: "Brisk, appreciative pragmatism -- approving the Exile's cold reduction of Nar Shaddaa's misery into solvable choke points.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_ls",
                player_text: "Then every life pulled out of that crush matters. Even if the Cycle turns across centuries, I will not walk past people drowning in front of me.",
                kreia_rebuttal: "Hand a beggar five credits and watch who cuts his throat ten paces down the walkway. Still... if you insist on charity, at least watch what ripples follow your mercy.",
                planned_vo_resref: "pr_kt5_e3",
                planned_vo_direction: "Acidic, iconic Nar Shaddaa bitterness softening slightly into a stern lesson about watching mercy's unintended ripples.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_ds",
                player_text: "A moon packed with desperate minds and weak overseers is not a tragedy -- it is dry tinder waiting for someone strong enough to burn it clean.",
                kreia_rebuttal: "Fire clears brush quickly, Exile, yet ashes pay no tribute and answer no questions. Burn what blocks your path, not what could still be bent to your hand.",
                planned_vo_resref: "pr_kt5_e4",
                planned_vo_direction: "Severe, corrective disapproval of wasteful cruelty -- instructing a dark Exile to conserve leverage rather than torch assets.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_und",
                player_text: "I hear the din without drowning in it. Neither charity nor slaughter breaks the Cycle -- only breaking the hand that profits from turning it.",
                kreia_rebuttal: "Now you speak like an architect rather than a pilgrim or a butcher. Keep that stillness while we walk these docks, and the moon's puppeteer will find you impossible to read.",
                planned_vo_resref: "pr_kt5_e5",
                planned_vo_direction: "Quiet, glowing respect -- rare pride naming the Exile an architect walking steady through Nar Shaddaa's psychic storm.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a5_cls",
                player_text: "Shut that psychic noise down, Kreia. I need my focus on the streets ahead.",
                kreia_rebuttal: "Very well. Block out the chorus if you must -- the moon will shout loud enough on its own soon enough.",
                planned_vo_resref: "pr_kt5_e6",
                planned_vo_direction: "Restrained, knowing compliance -- quietly closing the mental channel with dark certainty that the docks will prove her right.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A6: 605dan / 650dan -- Mikal's Hidden Republic Report & Dantooine's Ruin
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 6,
        bit: BIT_A6_MIKAL,
        id: "dantooine_mikal_republic_secret",
        dlg_resref: DLG_KT_MIKAL,
        opening_vo_resref: "pr_kt6_e0",
        opening_vo_direction: "Cool, suspicious scrutiny with grudging scholarly intrigue -- dissecting Mikal's secret Onasi dispatches while admitting his Cycle research cuts dangerously close.",
        opening_text: "The earnest young scholar among these ruins hides more behind those polite Republic manners than he admits. I slipped past his tidy archival thoughts and found encrypted dispatches meant for Admiral Carth Onasi and Coruscant's Defense Ministry -- quiet reports tracking every surviving Jedi he encounters. Yet do not dismiss him too swiftly: his obsession with historical Cycles cuts remarkably close to the hidden currents driving this war.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS14,
                act_script: "pr_kt_a6_wis",
                player_text: "[Wisdom 14] You resent him because his devotion to the Republic is sincere, yet his research into the Cycles gets uncomfortably close to what you are hiding.",
                kreia_rebuttal: "An astute stab. Sincere scholars are dangerous precisely because they ask honest questions in rooms built on lies. Watch what patterns he uncovers -- and take care he does not deliver us straight onto a Republic leash.",
                planned_vo_resref: "pr_kt6_e1",
                planned_vo_direction: "Tight, wary acknowledgment -- admitting the Exile's stab hit home while keeping her own deeper endgame carefully veiled.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 350,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT15,
                act_script: "pr_kt_a6_int",
                player_text: "[Intelligence 15] A Republic historian reporting to Admiral Onasi is an open channel into fleet intelligence -- and his Cycle charts map where the Sith strike next. Keep him close.",
                kreia_rebuttal: "Yes! Every spy is a bridge that carries traffic in both directions. Let him file his reports while you harvest his archives and shape what Coruscant believes about the war.",
                planned_vo_resref: "pr_kt6_e2",
                planned_vo_direction: "Sudden, energized intellectual thrill -- rare flash of brisk excitement as the Exile turns Onasi's intelligence channel two-way.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_ls",
                player_text: "Mikal is trying to hold a bleeding Republic together with honest work. If he reports to Carth Onasi, good -- we need allies who still care.",
                kreia_rebuttal: "How comforting it must be to believe an Admiral's good intentions can mend a cracked galaxy. Just remember whose orders he obeys if Coruscant decides a Jedi Exile is an unacceptable risk.",
                planned_vo_resref: "pr_kt6_e3",
                planned_vo_direction: "Smooth, cynical irony -- gently puncturing Republic idealism with a chilling reminder of Coruscant's political ruthlessness.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_ds",
                player_text: "A Republic spy wearing a historian's smile. I will let him send Onasi only the truths -- or lies -- I choose to feed him.",
                kreia_rebuttal: "Well said. An unwitting courier is worth twice a hired assassin. Use his devotion to the Republic to steer Onasi's fleets wherever you require them.",
                planned_vo_resref: "pr_kt6_e4",
                planned_vo_direction: "Low, velvety Machiavellian approval -- savoring the craft of manipulating an honest courier to steer Republic fleets.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 6,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_und",
                player_text: "Every observer serves some banner, Kreia -- even you. What matters is whether Mikal's Cycles expose the pattern before it swallows Dantooine again.",
                kreia_rebuttal: "Fair enough. Measure every mind by what it reveals rather than the uniform it wears, and neither his Republic nor these dead Jedi ruins will surprise you.",
                planned_vo_resref: "pr_kt6_e5",
                planned_vo_direction: "Measured, understated concession -- quiet nod to an Exile who judges Kreia and Mikal by the same unsentimental standard.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 6,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a6_cls",
                player_text: "I can weigh Mikal's loyalties myself without you rummaging through his head.",
                kreia_rebuttal: "Then pay attention to whom he writes when he thinks no one is watching, Exile.",
                planned_vo_resref: "pr_kt6_e6",
                planned_vo_direction: "Soft, pointed parting needle -- leaving a quiet seed of suspicion about Mikal's private dispatches.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
    // ------------------------------------------------------------------------------------------------
    // Bit A7: 502ond / 401dxn -- Vaklu/Talia & Mandalore's Ghosts
    // ------------------------------------------------------------------------------------------------
    TelepathyBeatSpec {
        bit_index: 7,
        bit: BIT_A7_ONDERON,
        id: "onderon_dxun_civil_war_cycle",
        dlg_resref: DLG_KT_OND,
        opening_vo_resref: "pr_kt7_e0",
        opening_vo_direction: "Storm-heavy, tragic authority -- sweeping across Vaklu's Sith-fed ambition, Talia's secret terror, and Mandalore's aching Malachor ghosts with solemn weight.",
        opening_text: "Feel the storm coiling between this jungle moon and Onderon's throne. General Vaklu's mind burns with Sith-fed ambition -- whispering with dark emissaries while swearing to himself he fights only for Onderon's freedom. Across the palace, Queen Talia trembles in secret, terrified that clinging to a dying Republic will hollow out her world's soul. And behind Mandalore's iron mask? Old ghosts of Malachor, aching for a war grand enough to justify surviving. Civil war is merely the Cycle wearing a crown.",
        replies: [
            TelepathyReplySpec {
                cond_script: S_CHK_WIS15,
                act_script: "pr_kt_a7_wis",
                player_text: "[Wisdom 15] You look at Vaklu, Talia, and Mandalore and see only puppets of the Cycle -- because you have already decided peace is impossible while the Force still speaks.",
                kreia_rebuttal: "Look around you and tell me I am wrong. Every banner on Onderon and Dxun is woven from the ashes of the last crusade. Yet if you can see the whole board without kneeling to despair, perhaps you will carve a different ending than Revan did.",
                planned_vo_resref: "pr_kt7_e1",
                planned_vo_direction: "Weary challenge softening into fragile, unspoken hope -- longing for the Exile to succeed where Revan fell short.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: S_CHK_INT15,
                act_script: "pr_kt_a7_int",
                player_text: "[Intelligence 15] Onderon's secession would snap the Republic's frontier supply spine overnight. Whether the Sith back Vaklu out of malice or logistics, Iziz is a keystone -- not just a throne.",
                kreia_rebuttal: "Exactly right. Lose Onderon, and Telos starves while the Outer Rim fractures into warlord fiefdoms. Strike with that strategic clarity, and you decide far more than who sits in Iziz's palace.",
                planned_vo_resref: "pr_kt7_e2",
                planned_vo_direction: "Crisp, commanding approval -- veteran war-room clarity praising the Exile's grand-strategic grasp of Onderon's supply spine.",
                alignment: AlignmentShift::None,
                kreia_influence: 8,
                xp_reward: 400,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_ls",
                player_text: "Queen Talia is trying to hold her people together without surrendering them to Sith manipulators. Defending a lawful peace is not weakness.",
                kreia_rebuttal: "Peace bought by leaning on a Senate that cannot defend its own borders is a brittle reed. Still, if you mean to prop up her crown, see that you break the Sith claws reaching for her throne.",
                planned_vo_resref: "pr_kt7_e3",
                planned_vo_direction: "Skeptical, pragmatic counsel -- doubting Senate strength while firmly directing the Exile to sever the Sith claws behind Vaklu.",
                alignment: AlignmentShift::Light(6),
                kreia_influence: -2,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_ds",
                player_text: "A frightened queen and a general hungry enough to deal with Sith. Let Onderon burn through its illusions -- the side that cuts deepest deserves the crown.",
                kreia_rebuttal: "Strength tested in fire reveals what is hollow soon enough. Just remember: a general who rents Sith blades rarely remains master of his own palace once the blood dries.",
                planned_vo_resref: "pr_kt7_e4",
                planned_vo_direction: "Dark, seasoned caution -- nodding to crucible fire while warning coldly that renting Sith blades invites betrayal.",
                alignment: AlignmentShift::Dark(6),
                kreia_influence: 4,
                xp_reward: 200,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_und",
                player_text: "Vaklu trades one master for a darker one, and Talia clings to a faltering Senate. Breaking the Cycle here means forcing Onderon to face what stands behind both banners.",
                kreia_rebuttal: "Yes. Strip away both slogans -- royalist nostalgia and separatist pride -- and force the actors to face the real war closing in from the dark. That is worthy of you.",
                planned_vo_resref: "pr_kt7_e5",
                planned_vo_direction: "Resonant, deeply earned pride -- rare unguarded approval as the Exile tears away both Iziz banners to expose the true war.",
                alignment: AlignmentShift::Undivided(1),
                kreia_influence: 8,
                xp_reward: 250,
            },
            TelepathyReplySpec {
                cond_script: "",
                act_script: "pr_kt_a7_cls",
                player_text: "Enough riddles, Kreia. Keep your voice quiet while we move through hostile territory.",
                kreia_rebuttal: "Silence, then -- until the gunfire in Iziz speaks louder than I ever could.",
                planned_vo_resref: "pr_kt7_e6",
                planned_vo_direction: "Low, dry fatalism -- quiet retreat carrying the grim echo of imminent Iziz crossfire.",
                alignment: AlignmentShift::None,
                kreia_influence: -2,
                xp_reward: 100,
            },
        ],
    },
];

/// Compile-time enforcement:
/// - Global keys `<= 21` ASCII bytes with `PR_*` prefix (`Image::extended`).
/// - All ResRefs, DLGs, tags, conditional/action scripts, and planned VO ResRefs `<= 16` lowercase ASCII.
/// - Pure 7-bit ASCII across every prose string.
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
    assert!(TAG_KREIA_TELE_PROXY.len() <= MAX_RESREF_BYTES);

    let mut i = 0;
    while i < TELEPATHY_BEATS_A.len() {
        let beat = &TELEPATHY_BEATS_A[i];
        assert!(beat.bit_index == i as u8);
        assert!(beat.bit == (1u8 << beat.bit_index));
        assert_ascii_str(beat.id);
        assert_resref(beat.dlg_resref);
        assert_resref(beat.opening_vo_resref);
        assert_ascii_str(beat.opening_vo_direction);
        assert!(!beat.opening_vo_direction.is_empty());
        assert_ascii_str(beat.opening_text);
        let mut r = 0;
        while r < beat.replies.len() {
            let rep = &beat.replies[r];
            if !rep.cond_script.is_empty() {
                assert_resref(rep.cond_script);
            }
            assert_resref(rep.act_script);
            assert_resref(rep.planned_vo_resref);
            assert_ascii_str(rep.planned_vo_direction);
            assert!(!rep.planned_vo_direction.is_empty());
            assert_ascii_str(rep.player_text);
            assert_ascii_str(rep.kreia_rebuttal);
            r += 1;
        }
        i += 1;
    }
};

/// Returns the complete bespoke AI VO + LIP manifest (`56` Kreia telepathic lines across all 8
/// Wave 1 beats) with distinct per-line stakes-matched Entry #42 emotional acting direction for
/// Lane C (`7b4daae5` / `expressive-game-voice-acting` Orpheus-3B pipeline).
pub fn kreia_telepathy_vo_manifest() -> Vec<KreiaVoManifestEntry> {
    let mut out = Vec::with_capacity(TELEPATHY_BEATS_A.len() * 7);
    for beat in &TELEPATHY_BEATS_A {
        out.push(KreiaVoManifestEntry {
            beat_id: beat.id,
            resref: beat.opening_vo_resref,
            speaker_note: beat.opening_vo_direction,
            line_text: beat.opening_text,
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
/// Harbinger, Visas Ravager cutscene, Coruscant flashback, Ravager, and Malachor V endgame).
pub fn is_telepathy_blocked_module(module_lower: &str) -> bool {
    is_pre_telos_locked_module(module_lower)
        || matches!(
            module_lower,
            "851nih" | "852nih" | "853nih" | "950cor"
        )
        || module_lower.ends_with("mal")
}

/// Returns `true` when Kreia is Force-bonded and still aligned with the party (works EVEN when
/// Kreia is NOT in the active party and waits back aboard the *Ebon Hawk*!).
///
/// Strictly returns `false` on `001ebo`/Peragus/Harbinger/endgame modules, after Kreia departs at
/// the rebuilt Dantooine Enclave (`650DAN_Jedi_End > 0`, `650DAN_Revelation > 0`, or
/// `650DAN_Masters_Dead > 0`), or when Kreia has not been recruited/bonded.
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
        BIT_A0_HABAT => {
            if !matches!(module, "204tel" | "203tel" | "202tel" | "201tel") {
                return false;
            }
            let droid_int = read_global_any(runner, "203TEL_DroidInt_1");
            let habat = read_global_any(runner, "203TEL_Habat");
            (droid_int == 4 || habat >= 4) && droid_int != 5
        }
        BIT_A1_LORSO => {
            if !matches!(module, "209tel" | "203tel" | "202tel" | "201tel") {
                return false;
            }
            read_global_any(runner, "203TEL_DroidInt_1") == 5
                || read_global_any(runner, "200TEL_Control") == 2
        }
        BIT_A2_EXCHANGE => {
            if !matches!(module, "202tel" | "207tel" | "208tel" | "203tel" | "201tel") {
                return false;
            }
            (read_raw_u8(runner, GLOBAL_REP_APPLIED_A) & EXCHANGE_RESOLVED_MASK_A) != 0
        }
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

/// Evaluates which Wave 1 Kreia telepathic interjection (if any) is currently eligible to fire.
pub fn next_eligible_beat(runner: &Runner) -> Option<&'static TelepathyBeatSpec> {
    if !is_kreia_bonded(runner) {
        return None;
    }
    let module = active_module_lower(runner);
    // Never interrupt Bay-2 -> 204tel/209tel auto-transition cutscene.
    if read_global_any(runner, "203TEL_DroidInt_1") == 3 {
        return None;
    }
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

/// Spawns or reuses the invisible `[Kreia -- Force Bond]` conduit placeable (`pr_kt_conduit`,
/// `appearance = 0` `PLC_Invis`, untargetable, plot-flagged) grounded at the Exile's current
/// position so telepathic interjections work cleanly even when Kreia is back on the *Ebon Hawk*.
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
    // Only block for nearby hostile creatures (<= 14 m) so distant wild beasts / locked-room
    // enemies on large outdoor maps (`231tel`, `232tel`, `401dxn`, `605dan`, `302nar`) never
    // permanently suppress calm exploration telepathy.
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

/// Polled during calm exploration (`undivided::poll_undivided_reactions`):
/// checks if any Force-Bond telepathic interjection is eligible, registers its programmatic pure-ASCII
/// `.dlg`, selects either Kreia (if in active area) or the invisible `[Kreia -- Force Bond]` conduit
/// (if off-party!), records the per-visit Escape guard without prematurely granting rewards, and
/// launches the conversation cleanly.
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

/// Immediately launches `beat` through Kreia (if present) or the invisible `[Kreia -- Force Bond]`
/// conduit placeable (if Kreia is off-party). Strictly Escape-safe: does NOT set `PR_KREIA_TELE_A`
/// or grant any rewards until the player clicks a reply.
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

    // Record per-area-visit guard on our invisible conduit so pressing Escape never causes an
    // infinite re-trigger loop, while leaving `PR_KREIA_TELE_A` unset until a reply is chosen!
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
// Programmatic Pure-ASCII DLG Builder (Zero Mismatched Retail VO; `speaker = ""` Always)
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

fn dlg_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        // Strictly empty speaker: resolves directly to conversation owner (Kreia or `pr_kt_conduit`)
        // so `GetSpeaker` NEVER aborts regardless of active party composition.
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
        // Rule 10 compliance: NEVER attach wrong-words recycled retail VO clips.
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

/// Builds the complete pure-ASCII `.dlg` tree for `beat`.
/// - `E0`: Kreia's telepathic interjection (`script = ""`, Escape-safe!).
/// - `R0..R5`: 6 distinct player responses (`WIS`, `INT`, `Light`, `Dark`, `Undivided`, `Guard Mind`),
///   each running its own NWScript action script (`pr_kt_a*`) ONLY when explicitly selected.
/// - `E1..E6`: Kreia's tailored rebuttal for each chosen reply, terminating cleanly.
pub fn build_telepathy_dlg(beat: &TelepathyBeatSpec, kreia_present: bool) -> Dlg {
    let prefix = if kreia_present {
        "[Through the Force Bond] "
    } else {
        "[Kreia -- Force Bond] "
    };
    let e0_text = format!("{prefix}{}", beat.opening_text);

    let mut e0_links = Vec::with_capacity(beat.replies.len());
    let mut entries = Vec::with_capacity(1 + beat.replies.len());
    let mut replies = Vec::with_capacity(beat.replies.len());

    for (idx, rep) in beat.replies.iter().enumerate() {
        e0_links.push(dlg_link(idx as u32, rep.cond_script));
    }
    entries.push(dlg_node(&e0_text, "", e0_links));

    for (idx, rep) in beat.replies.iter().enumerate() {
        let rebuttal_entry_idx = (idx + 1) as u32;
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
    // Strictly idempotent: clicking a reply sets the beat's persistent bit ONCE and awards its
    // exact alignment/Undivided/Kreia-influence/XP outcome ONCE.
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

/// Custom dialogue conditional & action script dispatcher wired in `dialogue::run_vm`.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_CHK_WIS14 => return Some(Some(i32::from(exile_effective_wisdom(runner) >= 14))),
        S_CHK_WIS15 => return Some(Some(i32::from(exile_effective_wisdom(runner) >= 15))),
        S_CHK_INT14 => return Some(Some(i32::from(exile_effective_intelligence(runner) >= 14))),
        S_CHK_INT15 => return Some(Some(i32::from(exile_effective_intelligence(runner) >= 15))),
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
    use crate::disturbances::SUMMARY_EVENT_UNDIVIDED;
    use crate::faction_bridge::write_raw_u8;
    use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
    use crate::script::Quiet;

    fn make_party_table(kreia_avail: bool, baodur_avail: bool, disciple_avail: bool) -> tsl_formats::save::PartyTable {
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
        // GFF ability order: [STR(0), DEX(1), INT(2), WIS(3), CHA(4), CON(5)]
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
    fn globals_live_in_image_extended_with_zero_vanilla_slot_consumption() {
        let (mut r, _) = make_runner("204tel", 15, 15, true, false, false, false);
        let vanilla_nums_before = globals::count(&r.server.globals, globals::KIND_NUMBER);
        ensure_globals(&mut r);
        let vanilla_nums_after = globals::count(&r.server.globals, globals::KIND_NUMBER);
        assert_eq!(
            vanilla_nums_before, vanilla_nums_after,
            "PR_KREIA_TELE_A/B must consume ZERO vanilla GLOBALVARS.res slots"
        );
        assert!(
            r.server
                .globals
                .extended
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(GLOBAL_KREIA_TELE_A.as_bytes())),
            "PR_KREIA_TELE_A must be stored inside Image::extended"
        );
        assert!(
            r.server
                .globals
                .extended
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(GLOBAL_KREIA_TELE_B.as_bytes())),
            "PR_KREIA_TELE_B must be stored inside Image::extended"
        );
        assert!(mark_tele_b_once(&mut r, 1 << 0));
        assert!(!mark_tele_b_once(&mut r, 1 << 0));
        assert!(is_tele_b_fired(&r.server, 1 << 0));
    }

    #[test]
    fn works_off_party_via_invisible_conduit_and_on_party_via_kreia_with_zero_mismatched_vo() {
        // Off-party case: Kreia is back on the Ebon Hawk (`kreia_avail=true, kreia_in_area=false`).
        let (mut r_off, _) = make_runner("204tel", 15, 15, true, false, false, false);
        write_raw_u8(&mut r_off, "203TEL_DroidInt_1", 4);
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
            .expect("off-party telepathy must speak via invisible pr_kt_conduit placeable");
        assert_eq!(conduit_app.0, 0, "conduit must use Invisible appearance row 0");
        assert_eq!(conduit_app.1, TAG_KREIA_TELE_PROXY);

        let dlg_off = r_off
            .server
            .dialogue
            .custom_dlgs
            .get(DLG_KT_HABAT)
            .expect("pr_kt_habat registered");
        let e0_off = std::str::from_utf8(&dlg_off.entries[0].text.as_ref().unwrap().strings[0].1).unwrap();
        assert!(e0_off.starts_with("[Kreia -- Force Bond] "));

        // On-party case: Kreia is physically present in `204tel`.
        let (mut r_on, _) = make_runner("204tel", 15, 15, true, true, false, false);
        let kreia_id = find_active_kreia(&r_on).expect("Kreia creature present");
        write_raw_u8(&mut r_on, "203TEL_DroidInt_1", 4);
        assert!(poll_kreia_telepathy(&mut r_on));
        assert_eq!(
            r_on.server.dialogue.gui_owner, kreia_id,
            "when Kreia is present in the area, she speaks directly as owner"
        );

        // Audit every beat DLG & VO manifest for pure ASCII, empty speaker, Rule 10 compliance,
        // and distinct per-line stakes-matched acting direction (zero boilerplate repetition!).
        let manifest = kreia_telepathy_vo_manifest();
        assert_eq!(manifest.len(), 56, "8 beats x (1 opening + 6 rebuttals) = 56 VO lines");
        let mut seen_resrefs = std::collections::HashSet::new();
        let mut seen_notes = std::collections::HashSet::new();
        for entry in &manifest {
            assert!(
                !entry.resref.is_empty() && entry.resref.len() <= 16 && entry.resref.is_ascii()
            );
            assert!(
                entry
                    .resref
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "VO ResRef {} must be lowercase ASCII",
                entry.resref
            );
            assert!(seen_resrefs.insert(entry.resref), "duplicate VO ResRef {}", entry.resref);
            assert!(
                !entry.speaker_note.is_empty() && entry.speaker_note.is_ascii(),
                "{}: acting note must be non-empty pure ASCII",
                entry.resref
            );
            assert!(
                seen_notes.insert(entry.speaker_note),
                "{}: repeated boilerplate acting note: {}",
                entry.resref,
                entry.speaker_note
            );
            assert!(!entry.line_text.is_empty() && entry.line_text.is_ascii());
        }
        assert_eq!(
            seen_notes.len(),
            56,
            "all 56 Kreia telepathy lines must carry distinct per-line acting direction"
        );
        for beat in &TELEPATHY_BEATS_A {
            for &present in &[false, true] {
                let dlg = build_telepathy_dlg(beat, present);
                assert!(dlg.ok);
                assert_eq!(dlg.end_conversation, [0; 16], "no blind on-close rewards");
                assert_eq!(dlg.end_abort, [0; 16], "no blind on-abort rewards");
                assert_eq!(dlg.entries[0].script, [0; 16], "E0 must not grant rewards before reply");
                for node in dlg.entries.iter().chain(dlg.replies.iter()) {
                    assert!(node.speaker.is_empty(), "speaker must stay empty so GetSpeaker never aborts");
                    assert_eq!(node.sound, [0; 16], "Rule 10: zero mismatched retail VO");
                    assert_eq!(node.no_vo, 1);
                    if let Some(loc) = &node.text {
                        for (_, bytes) in &loc.strings {
                            assert!(bytes.is_ascii(), "all Kreia telepathy text must be pure ASCII");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn escape_never_grants_rewards_and_never_loops_while_clicking_every_reply_executes_its_script() {
        // 1. Escape / abort at E0 MUST grant ZERO influence, alignment, Undivided, or XP,
        //    leave PR_KREIA_TELE_A bit 0 unset, and NOT loop on subsequent polls in the same area.
        let (mut r_esc, pc) = make_runner("204tel", 15, 15, true, false, false, false);
        write_raw_u8(&mut r_esc, "203TEL_DroidInt_1", 4);
        assert!(poll_kreia_telepathy(&mut r_esc));
        let owner = r_esc.server.dialogue.gui_owner;
        let mut quiet = Quiet;
        // Abort via ReplyDialog(..., abort = 1).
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

        assert_eq!(get_tele_a(&r_esc.server), 0, "Escape must not mark PR_KREIA_TELE_A resolved");
        assert_eq!(
            r_esc.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize],
            50,
            "Escape must not alter Kreia influence"
        );
        assert_eq!(
            r_esc.creature_of(pc).unwrap().data.stats.good_evil,
            50,
            "Escape must not shift alignment"
        );
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_UNDIVIDED_PTS), 0, "Escape must not grant Undivided");
        assert!(r_esc.server.summary_events.is_empty(), "Escape must emit zero reward events");
        assert!(
            !poll_kreia_telepathy(&mut r_esc),
            "per-visit guard must prevent infinite re-trigger loop after Escape"
        );

        // 2. Live dialogue::reply test across ALL 8 beats x ALL 6 replies = 48 branches!
        //    Clicking every reply through the real dialogue engine MUST run its exact NWScript
        //    action via `dialogue::run_vm`, set its exact bit in `PR_KREIA_TELE_A`, and apply
        //    its exact alignment / Undivided / Kreia-influence deltas idempotently!
        let beat_modules: [&str; 8] = [
            "204tel", "209tel", "202tel", "231tel", "003ebo", "302nar", "605dan", "502ond",
        ];
        for (beat_idx, beat) in TELEPATHY_BEATS_A.iter().enumerate() {
            for (reply_idx, rep) in beat.replies.iter().enumerate() {
                let (mut r, pc_id) =
                    make_runner(beat_modules[beat_idx], 16, 16, true, false, true, true);
                assert!(trigger_telepathy_beat(&mut r, beat));
                let dlg_owner = r.server.dialogue.gui_owner;
                let mut q = Quiet;

                // Click reply `reply_idx` live via `dialogue::reply`.
                let _ = crate::dialogue::reply(
                    &mut r,
                    &mut q,
                    dlg_owner,
                    crate::dialogue::PLAYER,
                    reply_idx as u32,
                );

                assert!(
                    is_tele_a_fired(&r.server, beat.bit),
                    "beat {} reply {} ({}) must set bit {}",
                    beat.id,
                    reply_idx,
                    rep.act_script,
                    beat.bit_index
                );
                let expected_inf = (50 + rep.kreia_influence).clamp(0, 100) as i64;
                assert_eq!(
                    r.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize],
                    expected_inf,
                    "beat {} reply {} must shift Kreia influence by {}",
                    beat.id,
                    reply_idx,
                    rep.kreia_influence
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

                // Re-running the same action script MUST be strictly idempotent (zero double-award!).
                let inf_before =
                    r.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize];
                let ge_before = r.creature_of(pc_id).unwrap().data.stats.good_evil;
                let und_before = read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS);
                assert_eq!(
                    crate::dialogue::run_vm(&mut r, &mut q, rep.act_script.as_bytes(), dlg_owner),
                    1
                );
                assert_eq!(
                    r.server.party.table.as_ref().unwrap().influence[NPC_KREIA as usize],
                    inf_before
                );
                assert_eq!(r.creature_of(pc_id).unwrap().data.stats.good_evil, ge_before);
                assert_eq!(read_raw_u8(&r, GLOBAL_UNDIVIDED_PTS), und_before);
            }
        }
    }

    #[test]
    fn wis_and_int_conditionals_and_all_eight_campaign_triggers_fire_accurately() {
        // 1. WIS/INT conditionals gate accurately at 14 and 15.
        let (mut r_lo, pc_lo) = make_runner("204tel", 13, 13, true, false, false, false);
        let mut q = Quiet;
        for s in [S_CHK_WIS14, S_CHK_WIS15, S_CHK_INT14, S_CHK_INT15] {
            assert_eq!(crate::dialogue::run_vm(&mut r_lo, &mut q, s.as_bytes(), pc_lo), 1);
            assert_eq!(r_lo.server.dialogue.vm_result, (3, 0), "{s} must fail at 13");
        }
        let (mut r_14, pc_14) = make_runner("204tel", 14, 14, true, false, false, false);
        assert_eq!(crate::dialogue::run_vm(&mut r_14, &mut q, S_CHK_WIS14.as_bytes(), pc_14), 1);
        assert_eq!(r_14.server.dialogue.vm_result, (3, 1));
        assert_eq!(crate::dialogue::run_vm(&mut r_14, &mut q, S_CHK_WIS15.as_bytes(), pc_14), 1);
        assert_eq!(r_14.server.dialogue.vm_result, (3, 0));
        assert_eq!(crate::dialogue::run_vm(&mut r_14, &mut q, S_CHK_INT14.as_bytes(), pc_14), 1);
        assert_eq!(r_14.server.dialogue.vm_result, (3, 1));
        assert_eq!(crate::dialogue::run_vm(&mut r_14, &mut q, S_CHK_INT15.as_bytes(), pc_14), 1);
        assert_eq!(r_14.server.dialogue.vm_result, (3, 0));

        let (mut r_15, pc_15) = make_runner("231tel", 15, 15, true, false, true, false);
        for s in [S_CHK_WIS14, S_CHK_WIS15, S_CHK_INT14, S_CHK_INT15] {
            assert_eq!(crate::dialogue::run_vm(&mut r_15, &mut q, s.as_bytes(), pc_15), 1);
            assert_eq!(r_15.server.dialogue.vm_result, (3, 1), "{s} must pass at 15");
        }

        // 2. Blocked modules & post-Enclave departure NEVER trigger telepathy.
        for blocked in ["001ebo", "101per", "106per", "151har", "851nih", "901mal"] {
            let (r, _) = make_runner(blocked, 16, 16, true, true, true, true);
            assert!(!is_kreia_bonded(&r), "{blocked} must block Kreia telepathy");
            assert!(next_eligible_beat(&r).is_none());
        }
        let (mut r_end, _) = make_runner("650dan", 16, 16, true, false, true, true);
        write_raw_u8(&mut r_end, "650DAN_Jedi_End", 1);
        assert!(!is_kreia_bonded(&r_end), "650DAN_Jedi_End must stop telepathy");
        let (mut r_rev, _) = make_runner("650dan", 16, 16, true, false, true, true);
        write_raw_u8(&mut r_rev, "650DAN_Revelation", 1);
        assert!(!is_kreia_bonded(&r_rev), "650DAN_Revelation must stop telepathy");
        let (mut r_dead, _) = make_runner("650dan", 16, 16, true, false, true, true);
        write_raw_u8(&mut r_dead, "650DAN_Masters_Dead", 1);
        assert!(!is_kreia_bonded(&r_dead), "650DAN_Masters_Dead must stop telepathy");

        // 3. Verify all 8 Wave 1 beats select accurately on their exact modules & triggers.
        // A0: Habat alliance (`203TEL_DroidInt_1 == 4` or `203TEL_Habat >= 4`).
        let (mut r0, _) = make_runner("204tel", 15, 15, true, false, false, false);
        write_raw_u8(&mut r0, "203TEL_DroidInt_1", 4);
        assert_eq!(next_eligible_beat(&r0).map(|b| b.bit), Some(BIT_A0_HABAT));

        // A1: Lorso alliance (`203TEL_DroidInt_1 == 5`).
        let (mut r1, _) = make_runner("209tel", 15, 15, true, false, false, false);
        write_raw_u8(&mut r1, "203TEL_DroidInt_1", 5);
        assert_eq!(next_eligible_beat(&r1).map(|b| b.bit), Some(BIT_A1_LORSO));

        // A2: Exchange (`PR_REP_APPLIED_A` bits 3..=6).
        let (mut r2, _) = make_runner("202tel", 15, 15, true, false, false, false);
        assert!(next_eligible_beat(&r2).is_none());
        write_raw_u8(&mut r2, GLOBAL_REP_APPLIED_A, 1 << 3);
        assert_eq!(next_eligible_beat(&r2).map(|b| b.bit), Some(BIT_A2_EXCHANGE));

        // A3: Telos Surface once Bao-Dur joins (`231tel`/`232tel`, party table or retail `231TEL_BaoDur`).
        let (r3_no, _) = make_runner("231tel", 15, 15, true, false, false, false);
        assert!(next_eligible_beat(&r3_no).is_none(), "A3 waits until Bao-Dur joins");
        let (mut r3_gbl, _) = make_runner("231tel", 15, 15, true, false, false, false);
        write_raw_u8(&mut r3_gbl, "231TEL_BaoDur", 1);
        assert_eq!(next_eligible_beat(&r3_gbl).map(|b| b.bit), Some(BIT_A3_SURFACE));
        let (r3_yes, _) = make_runner("232tel", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r3_yes).map(|b| b.bit), Some(BIT_A3_SURFACE));

        // A4: Post-Polar Academy (`262TEL_Escape_Telos > 0`) on `262tel` / `003ebo` (blocked during Visas!).
        let (mut r4, _) = make_runner("003ebo", 15, 15, true, false, true, false);
        write_raw_u8(&mut r4, "262TEL_Escape_Telos", 1);
        write_raw_u8(&mut r4, "003EBO_VISAS_ARRIVES", 1);
        assert!(next_eligible_beat(&r4).is_none(), "A4 must not interrupt Visas arrival");
        write_raw_u8(&mut r4, "003EBO_VISAS_ARRIVES", 0);
        assert_eq!(next_eligible_beat(&r4).map(|b| b.bit), Some(BIT_A4_ATRIS));

        // A5: Nar Shaddaa (`301nar`/`302nar`).
        let (r5, _) = make_runner("302nar", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r5).map(|b| b.bit), Some(BIT_A5_NAR_SHADDAA));

        // A6: Dantooine Mikal (`605dan`/`610dan`/`650dan`) -- NEVER prematurely on `605DAN_Enclave_Open`
        //     or un-talked `disciple` NPC tag; fires strictly once met/recruited!
        let (mut r6_no, _) = make_runner("605dan", 15, 15, true, false, true, false);
        write_raw_u8(&mut r6_no, "605DAN_Enclave_Open", 1);
        let disc_id = r6_no.server.ids.allocate(false);
        let mut disc = tsl_world::Creature::new(disc_id);
        disc.object.tag = b"disciple".to_vec();
        disc.object.max_hp = 80;
        disc.object.current_hp = 80;
        r6_no.server.register_creature(disc, None);
        assert!(
            next_eligible_beat(&r6_no).is_none(),
            "605DAN_Enclave_Open=1 and un-talked disciple NPC must NOT prematurely fire BIT_A6_MIKAL"
        );
        let (mut r6_found, _) = make_runner("610dan", 15, 15, true, false, true, false);
        write_raw_u8(&mut r6_found, "000_Disciple_Found", 1);
        assert_eq!(next_eligible_beat(&r6_found).map(|b| b.bit), Some(BIT_A6_MIKAL));
        let (mut r6_dual, _) = make_runner("605dan", 15, 15, true, false, true, false);
        write_raw_u8(&mut r6_dual, "PR_MIKAL_JOINED", 1);
        assert_eq!(next_eligible_beat(&r6_dual).map(|b| b.bit), Some(BIT_A6_MIKAL));
        let (r6_yes, _) = make_runner("605dan", 15, 15, true, false, true, true);
        assert_eq!(next_eligible_beat(&r6_yes).map(|b| b.bit), Some(BIT_A6_MIKAL));

        // A7: Onderon / Dxun (`502ond`/`401dxn`).
        let (r7_ond, _) = make_runner("502ond", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r7_ond).map(|b| b.bit), Some(BIT_A7_ONDERON));
        let (r7_dxn, _) = make_runner("401dxn", 15, 15, true, false, true, false);
        assert_eq!(next_eligible_beat(&r7_dxn).map(|b| b.bit), Some(BIT_A7_ONDERON));

        // 4. `script.rs` object hook (`pr_kt_poll`) executes cleanly via `Runner::run_script`.
        let (mut r_sc, pc_sc) = make_runner("301nar", 15, 15, true, false, true, false);
        assert!(matches!(
            r_sc.run_script(SCRIPT_KREIA_TELE_POLL.as_bytes(), pc_sc, &mut q),
            Some(Ok(()))
        ));
        assert!(r_sc.server.dialogue.custom_dlgs.contains_key(DLG_KT_NAR));

        // 5. Combat safety: close hostile (<= 14 m) or IN_COMBAT blocks telepathy, while distant
        //    outdoor map hostiles (e.g. Cannok at 60 m on `231tel`) do NOT suppress calm whispers.
        let (mut r_cbt, _pc_cbt) = make_runner("231tel", 15, 15, true, false, true, false);
        let far_id = r_cbt.server.ids.allocate(false);
        let mut far = tsl_world::Creature::new(far_id);
        far.object.tag = b"far_cannok".to_vec();
        far.object.max_hp = 50;
        far.object.current_hp = 50;
        far.stats.faction = 1;
        far.object.set_position([60.0f32, 0.0, 0.0].map(f32::to_bits), false);
        r_cbt.server.register_creature(far, None);
        assert!(
            !is_party_in_combat_or_threatened(&r_cbt),
            "distant 60 m outdoor hostile must not suppress calm Telos Surface telepathy"
        );

        let near_id = r_cbt.server.ids.allocate(false);
        let mut near = tsl_world::Creature::new(near_id);
        near.object.tag = b"near_merc".to_vec();
        near.object.max_hp = 50;
        near.object.current_hp = 50;
        near.stats.faction = 1;
        near.object.set_position([6.0f32, 0.0, 0.0].map(f32::to_bits), false);
        r_cbt.server.register_creature(near, None);
        assert!(
            is_party_in_combat_or_threatened(&r_cbt),
            "close 6 m hostile must block telepathy"
        );
        assert!(!poll_kreia_telepathy(&mut r_cbt));
    }
}
