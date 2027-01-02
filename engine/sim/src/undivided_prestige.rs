//! Project Redemption -- Section 7.4: Level 15 Undivided (Purple) Prestige Classes & Unlock.
//!
//! ## Finalized Design & Invariants (Entries #33, #40, #41, #42; Rules 3, 4, 8, 9, 10)
//! 1. **Zero Vanilla Slot Consumption (`PR_UND_PRESTIGE`, 15 B in `Image::extended`):**
//!    Encodes the Exile's chosen Undivided Level 15 Prestige specialization in a single extended
//!    global (`0` = none, `1` = **Echo Duelist** [Body], `2` = **Echo Historian** [Mind],
//!    `3` = **Echo Manipulator** [Force], `4` = Classic Jedi/Sith via Undivided; aligned 1:1 with
//!    `redeemed_playtest.rs`) consuming **0** retail `GLOBALVARS.res` slots, while synchronizing
//!    retail `000_Prestige` (`globalcat.2da` row 794) so vanilla Kreia triggers never conflict or
//!    double-fire.
//! 2. **Finalized 3 Undivided Prestige Specializations + 6 Classic Jedi/Sith Disciplines:**
//!    - **Body -> `Echo Duelist`** (`PR_UND_PRESTIGE = 1`, chassis `0x0b` Weapon Master: `10 HP / 6 FP / 1.0x BAB / Good Fort`, Juyo/Vaapad, save-gated Echo Stagger on crits + `+8 FP` on crit/parry, Prestige Mastery **`+3 INT`**, stacking with Base `+3 CHA` = `+6` total).
//!    - **Mind -> `Echo Historian`** (`PR_UND_PRESTIGE = 2`, chassis `0x0d` Watchman: `8 HP / 6 FP / 0.75x BAB / All Good Saves / 4+INT skills`, AI-safe Passive Force-Veil Defense/Save scaling, Prestige Mastery **`+3 WIS`**, `+6` total).
//!    - **Force -> `Echo Manipulator`** (`PR_UND_PRESTIGE = 3`, chassis `0x0c` Jedi Master: `6 HP / 10 FP / 0.75x BAB / Good Will`, **Polarity Cadence** `+2 DC` where Neutral/Universal powers count as BOTH Light AND Dark, plus **`Manipulate Others I-V`** passive Battle Meditation aura stacking with active Battle Meditation, Prestige Mastery **`+3 CHA`**, `+6 CHA` total).
//!    - **Classic Jedi/Sith via Undivided** (`PR_UND_PRESTIGE = 4`, any `0xb..=0x10`).
//! 3. **100% Retail Parity for Vanilla Light (`>= 75`), Dark (`<= 25`), & Non-Undivided Neutral:**
//!    - Non-Undivided neutral characters (`41..=59` with `undivided_tier == 0` and
//!      `PR_UND_PRESTIGE == 0`) remain rejected on all prestige classes (`0xb..=0x10`).
//!    - Vanilla Light (`>= 75`) and Dark (`<= 25`) characters still hit retail `c_pc_prestige`
//!      and `c_ac_align_gt(74)` completely untouched.
//! 4. **Non-Destructive In-Memory `kreia.dlg` Patch (Vanilla BIF + TSLRCM Override Compatible):**
//!    - Dynamically locates `c_pc_prestige` in `StartingList`, Kreia's unconditional conversation
//!      hub (`E86` TSLRCM Override / `E90` Vanilla BIF), and the alignment-split reply (`R692` / `R696`).
//!    - Strict Rule 8 Escape safety: ONLY the 9 final discipline commit replies run commit scripts
//!      (`pr_undp_{ed,eh,em,wm,wa,jm,ma,as,sl}`). Pressing Escape or deferring (`pr_undp_defer`)
//!      NEVER sets `PR_UND_PRESTIGE` or adds a prestige class.
//!    - Strict Rule 9 pure 7-bit ASCII brevity & Rule 10 `sound: [0; 16]`, `no_vo: 1`, `sound_exists: 0`
//!      on EVERY custom node, paired with Entry #42 stakes-matched [`VO_ACTING_NOTES`] for `@vo-director`.

use tsl_dialogue::model::{Camera, Dlg, INVALID_OBJECT, Link, LocText, Node, Res, res_from_text, res_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_rules::levelup::{
    ForcePolarity, ForceVeilState, ManipulateOthersAura, PRESTIGE_MIN_LEVEL, PolarityCadenceState,
    UndividedMasteryBonus, UndividedPrestigeArchetype, echo_duelist_stagger_dc,
    echo_historian_force_veil, manipulate_others_aura, prestige_class_allowed,
    undivided_mastery_bonus,
};
use tsl_world::ObjectId;

use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
use crate::script::Runner;
use crate::server::Server;
use crate::undivided::{exile_id, get_global, in_balance_zone, undivided_tier};

// =================================================================================================
// 0. Engine-Agnostic Portable Advancement Gate Core (Entry #181 Tier 2 Core)
// =================================================================================================

/// Pure engine-agnostic balanced-path advancement eligibility, deferral, and modifier math.
/// Zero engine crate imports, zero setting-specific literals, and 100% live-called by the host adapter.
pub mod core {
    /// Engine-agnostic snapshot evaluated before offering or committing an advanced class unlock.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct AdvancementGateContext {
        pub is_protagonist_speaker: bool,
        pub is_alive: bool,
        pub party_in_combat: bool,
        pub total_level: u8,
        pub min_level: u8,
        pub has_existing_advanced_class: bool,
        pub in_balance_band: bool,
        pub balance_tier: u8,
        pub custom_path_code: u8,
        pub quest_state: u8,
    }

    /// Determines whether the balanced advancement dialogue branch may be presented.
    /// - `allow_deferred == false`: automatic threshold trigger (`quest_state == 0`).
    /// - `allow_deferred == true`: hub / deferred resume (`quest_state != 2`).
    pub const fn can_offer_advancement(ctx: AdvancementGateContext, allow_deferred: bool) -> bool {
        if !ctx.is_protagonist_speaker
            || !ctx.is_alive
            || ctx.party_in_combat
            || ctx.total_level < ctx.min_level
            || ctx.has_existing_advanced_class
            || !ctx.in_balance_band
            || ctx.balance_tier < 1
            || ctx.custom_path_code != 0
        {
            return false;
        }
        if allow_deferred {
            ctx.quest_state != 2
        } else {
            ctx.quest_state == 0
        }
    }

    /// Final commit gate verified strictly inside the commit action (`rules_allowed` supplied by rules).
    pub const fn can_commit_advancement(ctx: AdvancementGateContext, rules_allowed: bool) -> bool {
        ctx.is_alive
            && !ctx.has_existing_advanced_class
            && ctx.balance_tier >= 1
            && rules_allowed
            && ctx.custom_path_code == 0
            && ctx.quest_state != 2
    }

    /// Computes deferred quest state (`Some(1)`) only when no custom path is active and quest is `0`.
    pub const fn defer_quest_state(custom_path_code: u8, quest_state: u8) -> Option<u8> {
        if custom_path_code == 0 && quest_state == 0 {
            Some(1)
        } else {
            None
        }
    }

    /// Fallback balance tier (`0..=2`) from accumulated balanced choices and dual-pole totals.
    pub const fn fallback_balance_tier(
        balance_pts: u8,
        pole_a_tot: u8,
        pole_b_tot: u8,
        axis_score: u16,
        in_band: bool,
    ) -> u8 {
        if balance_pts >= 3
            || (balance_pts >= 1 && pole_a_tot >= 20 && pole_b_tot >= 20 && in_band)
            || (pole_a_tot >= 35 && pole_b_tot >= 35 && axis_score >= 40 && axis_score <= 60)
        {
            2
        } else if balance_pts >= 1
            || (pole_a_tot >= 12 && pole_b_tot >= 12 && axis_score >= 35 && axis_score <= 65)
        {
            1
        } else {
            0
        }
    }

    /// Computes clamped effective attribute modifier (`(score - 10) / 2` floored) from score + item delta.
    pub const fn effective_stat_modifier(base_score: i32, item_delta: i32) -> i32 {
        let sum = base_score + item_delta;
        let clamped = if sum < 3 {
            3
        } else if sum > 99 {
            99
        } else {
            sum
        };
        (clamped - 10).div_euclid(2)
    }
}

// =================================================================================================
// 1. Locked Globals, Script Constants & Stakes-Matched VO Acting Direction Manifest
// =================================================================================================

/// Level 15 Undivided Prestige specialization (`Image::extended`, 0 vanilla slots consumed):
/// `0` = None, `1` = Echo Duelist, `2` = Echo Historian, `3` = Echo Manipulator, `4` = Classic via Undivided.
pub const GLOBAL_UND_PRESTIGE: &str = "PR_UND_PRESTIGE";
/// Retail KOTOR II prestige quest global (`globalcat.2da` row 794):
/// `0` = not started, `1` = deferred, `2` = prestige class granted.
pub const GLOBAL_RETAIL_PRESTIGE: &str = "000_Prestige";

// Custom dialogue conditionals & action scripts (strictly <= 16 lowercase ASCII bytes).
pub const SCRIPT_COND_AUTO: &str = "pr_undp_c_auto";
pub const SCRIPT_COND_HUB: &str = "pr_undp_c_hub";
pub const SCRIPT_ACT_DEFER: &str = "pr_undp_defer";

// 3 Finalized Undivided Echo Prestige commit scripts.
pub const SCRIPT_COMMIT_ECHO_DUELIST: &str = "pr_undp_ed";
pub const SCRIPT_COMMIT_ECHO_HISTORIAN: &str = "pr_undp_eh";
pub const SCRIPT_COMMIT_ECHO_MANIPULATOR: &str = "pr_undp_em";

// 6 Classic Jedi/Sith Prestige commit scripts (available to Undivided Exiles without creed lock).
pub const SCRIPT_COMMIT_WM: &str = "pr_undp_wm";
pub const SCRIPT_COMMIT_WA: &str = "pr_undp_wa";
pub const SCRIPT_COMMIT_JM: &str = "pr_undp_jm";
pub const SCRIPT_COMMIT_MA: &str = "pr_undp_ma";
pub const SCRIPT_COMMIT_AS: &str = "pr_undp_as";
pub const SCRIPT_COMMIT_SL: &str = "pr_undp_sl";

/// Commit descriptor binding a Kreia dialogue reply script to its exact `classes.2da` class ID
/// and `PR_UND_PRESTIGE` archetype code (`1..=4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrestigeDiscipline {
    pub class_id: u8,
    pub archetype: UndividedPrestigeArchetype,
    pub script: &'static str,
    pub name: &'static str,
    pub reply_text: &'static str,
}

/// The 3 finalized Undivided (Purple) Echo Prestige specializations (Section 7.4).
pub const UNDIVIDED_ECHO_DISCIPLINES: [PrestigeDiscipline; 3] = [
    PrestigeDiscipline {
        class_id: 0x0b,
        archetype: UndividedPrestigeArchetype::EchoDuelist,
        script: SCRIPT_COMMIT_ECHO_DUELIST,
        name: "Echo Duelist",
        reply_text: "[Body] I will turn every clash into a concussive shock -- claim the discipline of the Echo Duelist.",
    },
    PrestigeDiscipline {
        class_id: 0x0d,
        archetype: UndividedPrestigeArchetype::EchoHistorian,
        script: SCRIPT_COMMIT_ECHO_HISTORIAN,
        name: "Echo Historian",
        reply_text: "[Mind] I will move unseen through the Force and track every campaign fault line -- claim the discipline of the Echo Historian.",
    },
    PrestigeDiscipline {
        class_id: 0x0c,
        archetype: UndividedPrestigeArchetype::EchoManipulator,
        script: SCRIPT_COMMIT_ECHO_MANIPULATOR,
        name: "Echo Manipulator",
        reply_text: "[Force] I will combine Light, Dark, and neutral currents into one field command -- claim the discipline of the Echo Manipulator.",
    },
];

/// All 6 classic Jedi/Sith prestige classes verified against retail `a_pc_jedi.nss` and `classes.2da`:
/// `0xb` Weapon Master, `0xc` Jedi Master, `0xd` Jedi Watchman,
/// `0xe` Sith Marauder, `0xf` Sith Lord, `0x10` Sith Assassin.
pub const CLASSIC_PRESTIGE_DISCIPLINES: [PrestigeDiscipline; 6] = [
    PrestigeDiscipline {
        class_id: 0x0b,
        archetype: UndividedPrestigeArchetype::ClassicViaUndivided,
        script: SCRIPT_COMMIT_WM,
        name: "Jedi Weapon Master",
        reply_text: "I will temper my will in direct combat, as a Jedi Weapon Master.",
    },
    PrestigeDiscipline {
        class_id: 0x0d,
        archetype: UndividedPrestigeArchetype::ClassicViaUndivided,
        script: SCRIPT_COMMIT_WA,
        name: "Jedi Watchman",
        reply_text: "I will walk the unseen margins and guard against hidden threats, as a Jedi Watchman.",
    },
    PrestigeDiscipline {
        class_id: 0x0c,
        archetype: UndividedPrestigeArchetype::ClassicViaUndivided,
        script: SCRIPT_COMMIT_JM,
        name: "Jedi Master",
        reply_text: "I will fathom the deeper currents of the Force, as a Jedi Master.",
    },
    PrestigeDiscipline {
        class_id: 0x0e,
        archetype: UndividedPrestigeArchetype::ClassicViaUndivided,
        script: SCRIPT_COMMIT_MA,
        name: "Sith Marauder",
        reply_text: "I will break every obstacle through relentless martial force, as a Sith Marauder.",
    },
    PrestigeDiscipline {
        class_id: 0x10,
        archetype: UndividedPrestigeArchetype::ClassicViaUndivided,
        script: SCRIPT_COMMIT_AS,
        name: "Sith Assassin",
        reply_text: "I will strike from stealth and exploit every opening, as a Sith Assassin.",
    },
    PrestigeDiscipline {
        class_id: 0x0f,
        archetype: UndividedPrestigeArchetype::ClassicViaUndivided,
        script: SCRIPT_COMMIT_SL,
        name: "Sith Lord",
        reply_text: "I will break enemy morale and command the Force itself, as a Sith Lord.",
    },
];

// Spoken Kreia line constants (shared verbatim between the in-memory DLG patcher and VO_ACTING_NOTES).
const LINE_KREIA_OPEN: &str = "Wait. Do not rush past what is taking shape within you. You have grown strong in the Force -- yet neither the blinding certainty of the Jedi nor the frantic hunger of the Sith has claimed you.";
const LINE_KREIA_PHILOSOPHY: &str = "Titles are leashes for lesser minds. Yet discipline is not a leash -- it is the shape of your will made deliberate. You have reached the threshold where ordinary training ends. An undivided mind may forge its own echo in Body, Mind, or Force -- or strip the technique from Jedi and Sith alike without kneeling to either creed.";
const LINE_KREIA_WHY_FORMS: &str = "Because a blade does not ask whether the smith served the Council or Korriban -- it asks only whether the hand that wields it is steady. Take what sharpens you, discard the dogma, and let both Orders wonder how an undivided will outgrew their war.";
const LINE_KREIA_ECHO_INFO: &str = "Three undivided paths open before one who stands at the center. The Echo Duelist turns precision and intellect into shattering blade-echoes that stagger foes and feed the Force back into the strike. The Echo Historian hides behind a living Force-veil, unseen before battle and blurred amid the storm while reading every fracture in the galaxy's cycles. And the Echo Manipulator weaves Light, Dark, and neutral currents into an unbroken cadence, bending every ally and adversary on the field to their silent will.";
const LINE_KREIA_DISCIPLINES: &str = "Choose the vessel that answers your will. Claim one of the three undivided Echo disciplines -- Duelist of Body, Historian of Mind, or Manipulator of Force -- or take up one of the six traditional Jedi or Sith crafts on your own terms.";
const LINE_KREIA_CLASSIC: &str = "So be it. Name which of the older crafts you will claim -- Weapon Master or Marauder in battle, Watchman or Assassin in shadow, or Jedi Master or Sith Lord in Force command. Once chosen, the path is yours alone.";
const LINE_KREIA_CONFIRMED_ECHO: &str = "It is done. Neither Council nor Sith Academy could have shaped what you now carry -- it belongs to your own unyielding center. Step forward now, and test your echo against the storms waiting beyond these stars.";
const LINE_KREIA_CONFIRMED_CLASSIC: &str = "It is done. Neither light nor darkness conferred this upon you -- only your own refusal to yield. Take the technique, leave their chains behind, and prove that an undivided will can endure what is coming.";
const LINE_KREIA_DEFER: &str = "Very well. Do not wait until the galaxy forces the choice upon you. Return when your mind is settled.";

/// Entry #42 stakes-matched emotional acting direction record for `@vo-director` & Lane C.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoActingNote {
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub text: &'static str,
    pub acting_direction: &'static str,
}

/// Complete stakes-matched VO acting direction manifest for Kreia's Level 15 Undivided Prestige branch.
/// Note: `canonical_no_clone = true` (canonical KOTOR II character; stays silent `sound: [0; 16]`
/// in-engine unless routed through Lane C's authorized non-cloning telepathic/narrative pipeline).
pub const VO_ACTING_NOTES: &[VoActingNote] = &[
    VoActingNote {
        node_id: "E_OPEN",
        proposed_vo_resref: "pr_w5_undp01",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        text: LINE_KREIA_OPEN,
        acting_direction: "Low, arresting opening command on 'Wait' with a measured half-beat pause; dry approval layered beneath quiet scrutiny, letting 'blinding certainty' and 'frantic hunger' land with equal clipped disdain.",
    },
    VoActingNote {
        node_id: "E_PHILOSOPHY",
        proposed_vo_resref: "pr_w5_undp02",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        text: LINE_KREIA_PHILOSOPHY,
        acting_direction: "Incisive mentor cadence -- crisp, unhurried authority; slight leaning intensity on 'shape of your will made deliberate' and genuine intellectual fascination on 'Body, Mind, or Force', zero theatrical booming.",
    },
    VoActingNote {
        node_id: "E_WHY_FORMS",
        proposed_vo_resref: "pr_w5_undp03",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        text: LINE_KREIA_WHY_FORMS,
        acting_direction: "Razor-sharp Socratic rebuttal; cool pragmatist rhythm on the smith metaphor, finishing with a subtle, dryly triumphant undertone on 'outgrew their war'.",
    },
    VoActingNote {
        node_id: "E_ECHO_INFO",
        proposed_vo_resref: "pr_w5_undp04",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        text: LINE_KREIA_ECHO_INFO,
        acting_direction: "Deliberate, weighty exposition -- treat each of the three paths with distinct vocal texture: percussive precision on Echo Duelist, hushed stillness on Echo Historian, resonant dark-silk authority on Echo Manipulator.",
    },
    VoActingNote {
        node_id: "E_DISCIPLINES",
        proposed_vo_resref: "pr_w5_undp05",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        text: LINE_KREIA_DISCIPLINES,
        acting_direction: "Firm, centered threshold prompt; clear separation of the three Echo pillars without rushing, leaving the final clause poised and expectant for the Exile's verdict.",
    },
    VoActingNote {
        node_id: "E_CLASSIC",
        proposed_vo_resref: "pr_w5_undp06",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        text: LINE_KREIA_CLASSIC,
        acting_direction: "Measured acceptance with a faint edge of cool appraisal on 'So be it'; brisk, clear enumeration of the six traditional crafts, settling sternly on 'yours alone'.",
    },
    VoActingNote {
        node_id: "E_CONFIRMED_ECHO",
        proposed_vo_resref: "pr_w5_undp07",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "climactic",
        text: LINE_KREIA_CONFIRMED_ECHO,
        acting_direction: "Quiet, grave finality like an axe settling into stone on 'It is done'; rare, deeply felt pride and foreboding gravity on 'storms waiting beyond these stars'.",
    },
    VoActingNote {
        node_id: "E_CONFIRMED_CLAS",
        proposed_vo_resref: "pr_w5_undp08",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "climactic",
        text: LINE_KREIA_CONFIRMED_CLASSIC,
        acting_direction: "Quiet, decisive finality on 'It is done'; crisp conviction on 'leave their chains behind', closing with solemn forward gravity.",
    },
    VoActingNote {
        node_id: "E_DEFER",
        proposed_vo_resref: "pr_w5_undp09",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        text: LINE_KREIA_DEFER,
        acting_direction: "Grounded, composed dismissal -- naturally restrained with a faint impatient warning on 'forces the choice upon you', zero melodrama.",
    },
];

// Compile-time enforcement of KOTOR II engine length & ASCII invariants.
const fn is_valid_script_resref(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 16 {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let ch = b[i];
        let ok = (ch >= b'a' && ch <= b'z') || (ch >= b'0' && ch <= b'9') || ch == b'_';
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

const _: () = {
    assert!(GLOBAL_UND_PRESTIGE.len() <= 21);
    assert!(GLOBAL_RETAIL_PRESTIGE.len() <= 21);
    assert!(is_valid_script_resref(SCRIPT_COND_AUTO));
    assert!(is_valid_script_resref(SCRIPT_COND_HUB));
    assert!(is_valid_script_resref(SCRIPT_ACT_DEFER));
    let mut i = 0;
    while i < UNDIVIDED_ECHO_DISCIPLINES.len() {
        let d = &UNDIVIDED_ECHO_DISCIPLINES[i];
        assert!(d.class_id >= 0xb && d.class_id <= 0x10);
        assert!(is_valid_script_resref(d.script));
        i += 1;
    }
    let mut j = 0;
    while j < CLASSIC_PRESTIGE_DISCIPLINES.len() {
        let d = &CLASSIC_PRESTIGE_DISCIPLINES[j];
        assert!(d.class_id >= 0xb && d.class_id <= 0x10);
        assert!(is_valid_script_resref(d.script));
        j += 1;
    }
    let mut k = 0;
    while k < VO_ACTING_NOTES.len() {
        assert!(is_valid_script_resref(VO_ACTING_NOTES[k].proposed_vo_resref));
        k += 1;
    }
};

// =================================================================================================
// 2. Exile Eligibility, Active Archetype & Live Mechanical Query Helpers
// =================================================================================================

fn ensure_number_global(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

fn set_number_global(server: &mut Server, name: &str, value: u8) {
    ensure_number_global(server, name);
    globals::set_value_number(&mut server.globals, name.as_bytes(), value);
}

/// Computes the creature's total character level across all active class slots.
pub fn creature_total_level(c: &tsl_world::Creature) -> u8 {
    let count = usize::from(c.stats.rules.class_count).min(c.stats.rules.classes.len());
    c.stats.rules.classes[..count]
        .iter()
        .fold(0u8, |acc, slot| acc.saturating_add(slot.level))
}

/// Returns the creature's prestige class level across slots `0xb..=0x10` (`0` if none).
pub fn creature_prestige_level(c: &tsl_world::Creature) -> u8 {
    let count = usize::from(c.stats.rules.class_count).min(c.stats.rules.classes.len());
    c.stats.rules.classes[..count]
        .iter()
        .filter(|slot| (0xb..=0x10).contains(&slot.class))
        .fold(0u8, |acc, slot| acc.saturating_add(slot.level))
}

/// Returns `true` if `c` already holds any of the 6 KOTOR II prestige classes (`0xb..=0x10`).
pub fn has_prestige_class(c: &tsl_world::Creature) -> bool {
    let count = usize::from(c.stats.rules.class_count).min(c.stats.rules.classes.len());
    c.stats.rules.classes[..count]
        .iter()
        .any(|slot| (0xb..=0x10).contains(&slot.class))
}

/// Reads the Exile's active Undivided Prestige archetype from `PR_UND_PRESTIGE` (`Image::extended`).
pub fn active_undivided_prestige(server: &Server) -> Option<UndividedPrestigeArchetype> {
    UndividedPrestigeArchetype::from_global(get_global(server, GLOBAL_UND_PRESTIGE))
}

/// Computes the Exile's Undivided alignment tier (`0..=2`), safely handling the case where a
/// companion (e.g. Atton) is temporarily the active party leader (`party.creatures[0] != exile`).
fn exile_undivided_tier(server: &Server, exile: u32) -> u8 {
    let tier = undivided_tier(server, exile);
    if tier > 0 {
        return tier;
    }
    let Some(cr) = server.area.as_ref().and_then(|a| a.creature(ObjectId(exile))) else {
        return 0;
    };
    if cr.data.player_created == 0 && cr.data.stats.is_pc == 0 {
        return 0;
    }
    let und_pts = get_global(server, GLOBAL_UNDIVIDED_PTS);
    let ls_tot = get_global(server, "G_PC_Light_Total");
    let ds_tot = get_global(server, "G_PC_Dark_Total");
    let ge = cr.data.stats.good_evil;
    let balanced = in_balance_zone(ge);
    core::fallback_balance_tier(und_pts, ls_tot, ds_tot, ge, balanced)
}

/// Returns `true` when `creature_id` is the Exile AND qualifies for Project Redemption's Level 15
/// Undivided Prestige unlock inside `tsl-rules` / `gui_levelup`:
/// - `creature_id` MUST be the Exile (never a companion such as Atton or Visas, even if a
///   companion is currently leading the party).
/// - Exile's alignment (`good_evil`) sits inside the Undivided balance band (`30..=70`).
/// - Either `PR_UND_PRESTIGE != 0` OR `undivided_tier >= 1`.
pub fn is_undivided_prestige_eligible(server: &Server, creature_id: u32) -> bool {
    let Some(exile) = exile_id(server) else {
        return false;
    };
    if creature_id != exile {
        return false;
    }
    let Some(cr) = server.area.as_ref().and_then(|a| a.creature(ObjectId(exile))) else {
        return false;
    };
    if !in_balance_zone(cr.data.stats.good_evil) {
        return false;
    }
    active_undivided_prestige(server).is_some() || exile_undivided_tier(server, exile) >= 1
}

/// Returns `true` when `c` actually holds the underlying prestige class slot (`0x0b`/`0x0d`/`0x0c`)
/// required by `archetype`. Prevents premature Prestige Mastery if `PR_UND_PRESTIGE` is set without
/// the matching prestige class present on the creature.
pub fn exile_matches_archetype_slot(
    c: &tsl_world::Creature,
    archetype: UndividedPrestigeArchetype,
) -> bool {
    let Some(expected_class) = archetype.underlying_class_id() else {
        return false;
    };
    let count = usize::from(c.stats.rules.class_count).min(c.stats.rules.classes.len());
    c.stats.rules.classes[..count]
        .iter()
        .any(|slot| slot.class == expected_class)
}

/// Computes the Exile's combined Section 7.3 + 7.4 Undivided Base + Prestige Mastery stat bonuses:
/// - Strictly requires earned `>= 50` cumulative alignment shifts AND tight `40..=60` equilibrium
///   via [`crate::undivided::proximity_balance_tier`].
/// - Base CHA scales cleanly with proximity (`+1` outer `40..=42`/`58..=60`, `+2` inner
///   `43..=45`/`55..=57`, `+3` Center Mastery `46..=54`).
/// - Prestige Mastery (`+3 INT`/`+3 WIS`/`+3 CHA` for exact `+6` total) requires `CenterMastery`
///   (`46..=54`, earned `>= 50`), Tier 2 Undivided, and the matching prestige class slot
///   (`0x0b`/`0x0d`/`0x0c`) on the Exile.
pub fn exile_undivided_mastery(server: &Server) -> UndividedMasteryBonus {
    let Some(exile) = exile_id(server) else {
        return UndividedMasteryBonus::default();
    };
    let Some(cr) = server.area.as_ref().and_then(|a| a.creature(ObjectId(exile))) else {
        return UndividedMasteryBonus::default();
    };
    let prox = crate::undivided::proximity_balance_tier(server, exile);
    if prox == crate::undivided::UndividedBalanceTier::None {
        return UndividedMasteryBonus::default();
    }
    let tier = exile_undivided_tier(server, exile);
    let ls_tot = u32::from(get_global(server, "G_PC_Light_Total"));
    let ds_tot = u32::from(get_global(server, "G_PC_Dark_Total"));
    let matched_arch = active_undivided_prestige(server)
        .filter(|&arch| exile_matches_archetype_slot(&cr.data, arch));
    let mut m = undivided_mastery_bonus(
        cr.data.stats.good_evil as i16,
        tier,
        ls_tot.saturating_add(ds_tot),
        matched_arch,
    );
    m.base_cha = prox.charisma_bonus() as i8;
    if prox != crate::undivided::UndividedBalanceTier::CenterMastery {
        m.prestige_int = 0;
        m.prestige_wis = 0;
        m.prestige_cha = 0;
    }
    m
}

/// Live `RulesServer::undivided_prestige_bonus` feed (`Some((exile_id, int, wis, cha))`) granting
/// ONLY the single Section 7.4 Prestige Mastery `+3` (`EchoDuelist +3 INT`, `EchoHistorian +3 WIS`,
/// `EchoManipulator +3 CHA`) when the Exile has earned `>= 50` cumulative alignment shifts, sits in
/// tight `CenterMastery` (`46..=54`) @ Tier 2, and holds the matching class slot (`0x0b`/`0x0d`/`0x0c`).
/// Deactivates instantaneously when alignment drifts out of `46..=54` or the slot is absent, and
/// never double-counts Base `+3 CHA` (`balance_cha_bonus`).
pub fn active_exile_prestige_mastery_bonus(server: &Server) -> Option<(u32, i8, i8, i8)> {
    let exile = exile_id(server)?;
    let m = exile_undivided_mastery(server);
    if m.prestige_int == 0 && m.prestige_wis == 0 && m.prestige_cha == 0 {
        return None;
    }
    Some((exile, m.prestige_int, m.prestige_wis, m.prestige_cha))
}

/// Pure-ASCII Character Sheet `LBL_FORCEMASTERY` label unifying Section 7.3 proximity-scaled Base
/// Balance (`+1/+2/+3 CHA`) with Section 7.4 Undivided Prestige Mastery (`+3 INT`/`+3 WIS`/`+3 CHA`
/// for `+6` total at `CenterMastery`) strictly for the PC Exile, falling back cleanly to
/// [`crate::undivided::proximity_balance_mastery_label`] so the label matches CHA 1:1.
pub fn balance_and_prestige_mastery_label(
    server: &Server,
    creature_id: u32,
    good_evil: u16,
) -> Option<&'static str> {
    if exile_id(server) == Some(creature_id) {
        let m = exile_undivided_mastery(server);
        if m.prestige_int > 0 {
            return Some("ECHO DUELIST MASTERY (+3 CHA, +3 INT)");
        }
        if m.prestige_wis > 0 {
            return Some("ECHO HISTORIAN MASTERY (+3 CHA, +3 WIS)");
        }
        if m.prestige_cha > 0 {
            return Some("ECHO MANIPULATOR MASTERY (+6 CHA)");
        }
    }
    let und_tier = crate::undivided::undivided_tier(server, creature_id);
    let prox = crate::undivided::proximity_balance_tier(server, creature_id);
    crate::undivided::proximity_balance_mastery_label(prox, und_tier, good_evil)
}

/// Live query for Echo Historian's AI-safe **Passive Force-Veil** state on the Exile.
pub fn exile_force_veil(server: &Server, in_combat: bool) -> ForceVeilState {
    let Some(exile) = exile_id(server) else {
        return ForceVeilState::default();
    };
    let Some(cr) = server.area.as_ref().and_then(|a| a.creature(ObjectId(exile))) else {
        return ForceVeilState::default();
    };
    echo_historian_force_veil(
        active_undivided_prestige(server),
        creature_prestige_level(&cr.data),
        in_combat,
    )
}

/// Live query for Echo Manipulator's **`Manipulate Others I-V`** passive Battle Meditation aura.
pub fn exile_manipulate_others(server: &Server) -> ManipulateOthersAura {
    let Some(exile) = exile_id(server) else {
        return ManipulateOthersAura::default();
    };
    let Some(cr) = server.area.as_ref().and_then(|a| a.creature(ObjectId(exile))) else {
        return ManipulateOthersAura::default();
    };
    manipulate_others_aura(
        active_undivided_prestige(server),
        creature_prestige_level(&cr.data),
    )
}

const NW_ABILITY_INT: i32 = 3;
const ITEM_PROP_ABILITY_BONUS: u16 = 0;

/// Live query for Echo Duelist's save-gated Crit Echo Stagger DC (`10 + level/2 + max(0, INT_mod)`).
/// Evaluates effective INT directly via `tsl_rules::stats::ability_score` over `RulesView` (which
/// natively includes base INT, active `EFFECT_ABILITY_INCREASE`/`DECREASE`, race adjustment, and
/// Echo Duelist's `+3 INT` Mastery via `RulesServer::undivided_prestige_bonus` -- zero double-count!),
/// falling back to equipped `ITEM_PROP_ABILITY_BONUS` only when no INT increase effect is active.
/// Returns `None` when the Exile is not an Echo Duelist.
pub fn exile_echo_duelist_stagger_dc(server: &Server) -> Option<i32> {
    if active_undivided_prestige(server) != Some(UndividedPrestigeArchetype::EchoDuelist) {
        return None;
    }
    let exile = exile_id(server)?;
    let cr = server.area.as_ref()?.creature(ObjectId(exile))?;
    if !exile_matches_archetype_slot(&cr.data, UndividedPrestigeArchetype::EchoDuelist) {
        return None;
    }
    let total_level = creature_total_level(&cr.data);
    let fallback_tables;
    let tables = match server.rules.rule_tables.as_ref() {
        Some(t) => t,
        None => {
            fallback_tables = tsl_world::tables::RuleTables::load(|_| None);
            &fallback_tables
        }
    };
    let rs = tsl_world::rules_view::RulesServer {
        balance_cha_bonus: crate::undivided::active_exile_balance_cha_bonus(server),
        undivided_prestige_bonus: active_exile_prestige_mastery_bonus(server),
        ..Default::default()
    };
    let view = tsl_world::rules_view::RulesView::new(tables, vec![&cr.data], rs);
    let rules_int = i32::from(
        tsl_rules::stats::ability_score(&view, ObjectId(exile), tsl_rules::Ability::Int)
            .unwrap_or(cr.data.stats.abilities[2]),
    );
    let has_effect_bonus = cr
        .data
        .effects
        .iter()
        .any(|eff| eff.kind == 36 && eff.int(0) == NW_ABILITY_INT);
    let mut item_delta: i32 = 0;
    if !has_effect_bonus {
        for (_slot, item) in &cr.data.equipment {
            for prop in &item.properties[0] {
                if prop.kind == ITEM_PROP_ABILITY_BONUS && i32::from(prop.subtype) == NW_ABILITY_INT {
                    item_delta += i32::from(prop.cost_value);
                }
            }
        }
    }
    let int_mod = core::effective_stat_modifier(rules_int, item_delta);
    Some(echo_duelist_stagger_dc(total_level, int_mod))
}

/// Evaluates Echo Manipulator's **Polarity Cadence** (`+2 DC` alternating Light <-> Dark;
/// Neutral/Universal counts as BOTH Light AND Dark) for `server`'s Exile.
pub fn evaluate_exile_polarity_cadence(
    server: &Server,
    state: PolarityCadenceState,
    cast: ForcePolarity,
) -> (i32, PolarityCadenceState) {
    state.evaluate_cast(active_undivided_prestige(server), cast)
}

/// Checks whether Kreia's Undivided Level 15 prestige conversation branch should appear for the
/// current speaker.
/// - `allow_deferred == false` (`pr_undp_c_auto`): auto-start trigger (`000_Prestige == 0`).
/// - `allow_deferred == true` (`pr_undp_c_hub`): hub / deferred resume (`000_Prestige != 2`).
fn can_offer_undivided_prestige(runner: &Runner, allow_deferred: bool) -> bool {
    let server = &runner.server;
    let Some(exile) = exile_id(server) else {
        return false;
    };
    let speaker = crate::dialogue::player_creature(runner);
    let Some(cr) = server.area.as_ref().and_then(|a| a.creature(ObjectId(exile))) else {
        return false;
    };
    let party_in_combat = crate::combat::in_combat(runner, exile)
        || runner
            .server
            .party
            .creatures
            .iter()
            .any(|&id| crate::combat::in_combat(runner, id));
    let ctx = core::AdvancementGateContext {
        is_protagonist_speaker: speaker == INVALID_OBJECT || speaker == exile,
        is_alive: cr.data.object.current_hp > 0,
        party_in_combat,
        total_level: creature_total_level(&cr.data),
        min_level: PRESTIGE_MIN_LEVEL,
        has_existing_advanced_class: has_prestige_class(&cr.data),
        in_balance_band: in_balance_zone(cr.data.stats.good_evil),
        balance_tier: exile_undivided_tier(server, exile),
        custom_path_code: get_global(server, GLOBAL_UND_PRESTIGE),
        quest_state: get_global(server, GLOBAL_RETAIL_PRESTIGE),
    };
    core::can_offer_advancement(ctx, allow_deferred)
}

/// Escape-safe, idempotent commit helper called exclusively from the 9 discipline commit reply
/// scripts (`pr_undp_{ed,eh,em,wm,wa,jm,ma,as,sl}`).
fn commit_undivided_prestige_class(
    runner: &mut Runner,
    owner: u32,
    discipline: &PrestigeDiscipline,
) -> bool {
    let Some(exile) = exile_id(&runner.server) else {
        return false;
    };
    let (total_level, good_evil, already_prestige, alive) = match runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.creature(ObjectId(exile)))
    {
        Some(cr) => (
            creature_total_level(&cr.data),
            cr.data.stats.good_evil,
            has_prestige_class(&cr.data),
            cr.data.object.current_hp > 0,
        ),
        None => return false,
    };
    let tier = exile_undivided_tier(&runner.server, exile);
    let rules_allowed = prestige_class_allowed(discipline.class_id, total_level, good_evil as i16, true);
    let ctx = core::AdvancementGateContext {
        is_protagonist_speaker: true,
        is_alive: alive,
        party_in_combat: false,
        total_level,
        min_level: PRESTIGE_MIN_LEVEL,
        has_existing_advanced_class: already_prestige,
        in_balance_band: in_balance_zone(good_evil),
        balance_tier: tier,
        custom_path_code: get_global(&runner.server, GLOBAL_UND_PRESTIGE),
        quest_state: get_global(&runner.server, GLOBAL_RETAIL_PRESTIGE),
    };
    if !core::can_commit_advancement(ctx, rules_allowed) {
        return false;
    }

    // 1. Persist `PR_UND_PRESTIGE = 1..=4` in `Image::extended` (0 vanilla slots) and retail
    //    `000_Prestige = 2` so vanilla Kreia never re-triggers prestige selection.
    set_number_global(&mut runner.server, GLOBAL_UND_PRESTIGE, discipline.archetype.as_global());
    set_number_global(&mut runner.server, GLOBAL_RETAIL_PRESTIGE, 2);

    // 2. Grant the underlying prestige class via the exact retail NWScript routine `AddMultiClass`
    //    (`a_pc_jedi.nss`), pushing the prestige class into slot 1 at level 0 and awarding the
    //    exact XP needed for the immediate prestige level-up.
    let _ = runner.engine_call(
        "AddMultiClass",
        &[Value::Int(i32::from(discipline.class_id)), Value::Object(exile)],
        owner,
    );
    true
}

// =================================================================================================
// 3. Custom Dialogue Script Dispatcher (`dialogue::run_vm` live hook)
// =================================================================================================

/// Dispatches Undivided Prestige conditionals & Escape-safe commit scripts inside `dialogue::run_vm`.
/// Returns `Some(Some(int))` for conditionals, `Some(None)` for void action scripts, or `None` for
/// unrelated script names.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        SCRIPT_COND_AUTO => Some(Some(i32::from(can_offer_undivided_prestige(runner, false)))),
        SCRIPT_COND_HUB => Some(Some(i32::from(can_offer_undivided_prestige(runner, true)))),
        SCRIPT_ACT_DEFER => {
            // Defer cleanly without setting `PR_UND_PRESTIGE` (remains 0 until an explicit commit).
            if let Some(next_state) = core::defer_quest_state(
                get_global(&runner.server, GLOBAL_UND_PRESTIGE),
                get_global(&runner.server, GLOBAL_RETAIL_PRESTIGE),
            ) {
                set_number_global(&mut runner.server, GLOBAL_RETAIL_PRESTIGE, next_state);
            }
            Some(None)
        }
        _ => {
            for d in UNDIVIDED_ECHO_DISCIPLINES.iter().chain(CLASSIC_PRESTIGE_DISCIPLINES.iter()) {
                if name == d.script {
                    let _ = commit_undivided_prestige_class(runner, owner, d);
                    return Some(None);
                }
            }
            None
        }
    }
}

// =================================================================================================
// 4. Non-Destructive In-Memory `kreia.dlg` Patcher (Rule 8 / 9 / 10 Compliant)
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

/// Rule 10 mandatory constructor: `sound: [0; 16]` (`""`), `no_vo: 1`, `sound_exists: 0`.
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

fn has_script_link(links: &[Link], script: &str) -> bool {
    let target = res(script);
    links.iter().any(|l| l.active == target)
}

/// Dynamically locates Kreia's main unconditional conversation hub entry across both retail
/// Vanilla BIF (`E90`) and TSLRCM Override (`E86`).
fn find_kreia_hub_entry(dlg: &Dlg) -> Option<usize> {
    if let Some(st) = dlg
        .starting
        .iter()
        .find(|l| l.active == [0; 16] && l.active2 == [0; 16])
    {
        let idx = st.index as usize;
        if idx < dlg.entries.len() {
            return Some(idx);
        }
    }
    dlg.entries.iter().position(|e| {
        e.links.iter().any(|l| {
            res_text(&l.active).eq_ignore_ascii_case("c_global_eq")
                && l.params[0] == 1
                && l.param_str.eq_ignore_ascii_case(GLOBAL_RETAIL_PRESTIGE.as_bytes())
        })
    })
}

/// Dynamically locates the retail prestige alignment-split reply (`R692` in TSLRCM / `R696` in
/// Vanilla BIF) that branches from `c_ac_align_gt(74)` (Light) to an unconditional Dark fallback.
fn find_retail_prestige_split_reply(dlg: &Dlg) -> Option<usize> {
    dlg.replies.iter().position(|r| {
        r.links.len() == 2
            && res_text(&r.links[0].active).eq_ignore_ascii_case("c_ac_align_gt")
            && r.links[0].params[0] == 74
            && r.links[1].active == [0; 16]
    })
}

/// Patches `kreia.dlg` in-memory to add the Level 15 Undivided (Purple) Prestige Class branch
/// exposing ALL 3 Undivided Echo disciplines (`Echo Duelist`, `Echo Historian`, `Echo Manipulator`)
/// AND all 6 classic Jedi/Sith prestige classes (`0xb..=0x10`), while preserving 100% of vanilla
/// Light (`>= 75`) and Dark (`<= 25`) paths untouched.
///
/// Strictly idempotent and leaves every other `.dlg` resref untouched (`None`).
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    if !resref.eq_ignore_ascii_case("kreia") {
        return None;
    }
    let mut dlg = vanilla.clone();
    if has_script_link(&dlg.starting, SCRIPT_COND_AUTO) {
        return Some(dlg);
    }

    // 1. Terminal entries: Confirmation (Echo & Classic) + Deferral.
    let r_confirm_close = push_reply(
        &mut dlg,
        reply_node(
            "[You have unlocked your Undivided Prestige discipline. Open the Level Up screen to claim your first rank.]",
            "",
            Vec::new(),
        ),
    );
    let e_confirmed_echo = push_entry(
        &mut dlg,
        entry_node("", LINE_KREIA_CONFIRMED_ECHO, "", vec![rlink(r_confirm_close)]),
    );
    let e_confirmed_classic = push_entry(
        &mut dlg,
        entry_node("", LINE_KREIA_CONFIRMED_CLASSIC, "", vec![rlink(r_confirm_close)]),
    );
    let e_defer = push_entry(
        &mut dlg,
        entry_node("", LINE_KREIA_DEFER, "", Vec::new()),
    );
    let r_defer_main = push_reply(
        &mut dlg,
        reply_node(
            "I need to think about this... I shall return.",
            SCRIPT_ACT_DEFER,
            vec![rlink(e_defer)],
        ),
    );

    // 2. Reserve entry indices for cross-linked Echo selection (`E_DISCIPLINES`),
    //    Echo lore breakdown (`E_ECHO_INFO`), and Classic 6-discipline selection (`E_CLASSIC`).
    let e_disciplines = push_entry(&mut dlg, entry_node("", LINE_KREIA_DISCIPLINES, "", Vec::new()));
    let e_echo_info = push_entry(&mut dlg, entry_node("", LINE_KREIA_ECHO_INFO, "", Vec::new()));
    let e_classic = push_entry(&mut dlg, entry_node("", LINE_KREIA_CLASSIC, "", Vec::new()));

    // Build replies for `E_CLASSIC` (6 Escape-safe classic commit scripts + back to Echo + defer).
    let mut classic_links = Vec::with_capacity(CLASSIC_PRESTIGE_DISCIPLINES.len() + 2);
    for d in &CLASSIC_PRESTIGE_DISCIPLINES {
        let r_commit = push_reply(
            &mut dlg,
            reply_node(d.reply_text, d.script, vec![rlink(e_confirmed_classic)]),
        );
        classic_links.push(rlink(r_commit));
    }
    let r_back_to_echo = push_reply(
        &mut dlg,
        reply_node(
            "Wait -- let me reconsider the three Undivided Echo disciplines instead.",
            "",
            vec![rlink(e_disciplines)],
        ),
    );
    classic_links.push(rlink(r_back_to_echo));
    classic_links.push(rlink(r_defer_main));
    dlg.entries[e_classic as usize].links = classic_links;
    dlg.entries[e_classic as usize].link_count = dlg.entries[e_classic as usize].links.len() as u32;

    // Build replies for `E_DISCIPLINES` (3 Undivided Echo commit scripts + lore detail + classic branch + defer).
    let mut echo_links = Vec::with_capacity(UNDIVIDED_ECHO_DISCIPLINES.len() + 3);
    for d in &UNDIVIDED_ECHO_DISCIPLINES {
        let r_commit = push_reply(
            &mut dlg,
            reply_node(d.reply_text, d.script, vec![rlink(e_confirmed_echo)]),
        );
        echo_links.push(rlink(r_commit));
    }
    let r_ask_echo_info = push_reply(
        &mut dlg,
        reply_node(
            "Tell me more about what separates the Echo Duelist, Echo Historian, and Echo Manipulator.",
            "",
            vec![rlink(e_echo_info)],
        ),
    );
    let r_view_classic = push_reply(
        &mut dlg,
        reply_node(
            "I would rather claim one of the six classic Jedi or Sith disciplines without their creed.",
            "",
            vec![rlink(e_classic)],
        ),
    );
    echo_links.push(rlink(r_ask_echo_info));
    echo_links.push(rlink(r_view_classic));
    echo_links.push(rlink(r_defer_main));
    dlg.entries[e_disciplines as usize].links = echo_links;
    dlg.entries[e_disciplines as usize].link_count =
        dlg.entries[e_disciplines as usize].links.len() as u32;

    // Build replies for `E_ECHO_INFO` -> back to `E_DISCIPLINES` or `E_CLASSIC` or defer.
    let r_info_to_choose = push_reply(
        &mut dlg,
        reply_node("I understand. Let me choose my discipline.", "", vec![rlink(e_disciplines)]),
    );
    dlg.entries[e_echo_info as usize].links = vec![
        rlink(r_info_to_choose),
        rlink(r_view_classic),
        rlink(r_defer_main),
    ];
    dlg.entries[e_echo_info as usize].link_count = 3;

    // 3. Optional Socratic question on rejecting both creeds while claiming their craft.
    let r_why_proceed = push_reply(
        &mut dlg,
        reply_node(
            "Very well. Let me weigh the Undivided Echo paths and the older crafts.",
            "",
            vec![rlink(e_disciplines)],
        ),
    );
    let e_why_forms = push_entry(
        &mut dlg,
        entry_node(
            "",
            LINE_KREIA_WHY_FORMS,
            "",
            vec![rlink(r_why_proceed), rlink(r_defer_main)],
        ),
    );

    // 4. Core Avellone-grade Undivided threshold thesis (`E_PHILOSOPHY`).
    let r_show_disciplines = push_reply(
        &mut dlg,
        reply_node(
            "Show me the disciplines open to one who kneels to neither side.",
            "",
            vec![rlink(e_disciplines)],
        ),
    );
    let r_ask_why = push_reply(
        &mut dlg,
        reply_node(
            "Why should I touch Jedi or Sith crafts at all if I reject both creeds?",
            "",
            vec![rlink(e_why_forms)],
        ),
    );
    let e_philosophy = push_entry(
        &mut dlg,
        entry_node(
            "",
            LINE_KREIA_PHILOSOPHY,
            "",
            vec![rlink(r_show_disciplines), rlink(r_ask_why), rlink(r_defer_main)],
        ),
    );

    // 5. Auto-start opening entry (`E_OPEN`, zero scripts on opening -- Escape-safe!).
    let r_open_ridge = push_reply(
        &mut dlg,
        reply_node(
            "I walk my own ridge between them, Kreia. Neither Order speaks for me.",
            "",
            vec![rlink(e_philosophy)],
        ),
    );
    let r_open_echo = push_reply(
        &mut dlg,
        reply_node(
            "You taught me to weigh every consequence before acting. Does that mean I have outgrown their titles?",
            "",
            vec![rlink(e_philosophy)],
        ),
    );
    let r_open_defer = push_reply(
        &mut dlg,
        reply_node(
            "I need time to reflect on this. We will speak again when I am ready.",
            SCRIPT_ACT_DEFER,
            vec![rlink(e_defer)],
        ),
    );
    let e_open = push_entry(
        &mut dlg,
        entry_node(
            "",
            LINE_KREIA_OPEN,
            "",
            vec![rlink(r_open_ridge), rlink(r_open_echo), rlink(r_open_defer)],
        ),
    );

    // 6. Insert auto-start into `StartingList` immediately AFTER retail `c_pc_prestige` (preserving
    //    all plot blockers AND vanilla Light >= 75 / Dark <= 25 priority!).
    let start_pos = dlg
        .starting
        .iter()
        .position(|l| res_text(&l.active).eq_ignore_ascii_case("c_pc_prestige"))
        .map(|idx| idx + 1)
        .or_else(|| {
            dlg.starting
                .iter()
                .position(|l| l.active == [0; 16] && l.active2 == [0; 16])
        })
        .unwrap_or(dlg.starting.len());
    dlg.starting.insert(start_pos, link(e_open, SCRIPT_COND_AUTO));
    dlg.starting_count = dlg.starting.len() as u32;

    // 7. Attach on-demand / deferred-resume reply onto Kreia's dynamic hub (`E86` TSLRCM / `E90` Vanilla).
    if let Some(hub_idx) = find_kreia_hub_entry(&dlg) {
        let r_hub = push_reply(
            &mut dlg,
            reply_node(
                "I walk neither Light nor Dark, yet I am ready to claim a higher discipline of the Force.",
                "",
                vec![rlink(e_disciplines)],
            ),
        );
        let hub = &mut dlg.entries[hub_idx];
        if !has_script_link(&hub.links, SCRIPT_COND_HUB) {
            let insert_at = hub
                .links
                .iter()
                .position(|l| res_text(&l.active).eq_ignore_ascii_case("c_global_eq"))
                .map_or(0, |i| i + 1);
            hub.links.insert(insert_at, link(r_hub, SCRIPT_COND_HUB));
            hub.link_count = hub.links.len() as u32;
        }
    }

    // 8. Guard retail prestige alignment-split reply (`R692` TSLRCM / `R696` Vanilla) between
    //    `c_ac_align_gt(74)` and the unconditional Dark fallback so deferred Undivided Exiles
    //    clicking retail `R508`/`R512` land on `E_DISCIPLINES` cleanly.
    if let Some(split_ri) = find_retail_prestige_split_reply(&dlg) {
        let split = &mut dlg.replies[split_ri];
        if !has_script_link(&split.links, SCRIPT_COND_HUB) {
            split.links.insert(1, link(e_disciplines, SCRIPT_COND_HUB));
            split.link_count = split.links.len() as u32;
        }
    }

    Some(dlg)
}

// =================================================================================================
// 5. Unit & Live Retail `kreia.dlg` Verification Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::Thing;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_nwscript::commands::globals::Table;
    use tsl_rules::levelup::{LevelUpMessage, combined_battle_meditation_bonus};

    fn make_runner(level: u8, good_evil: u16, und_pts: u8) -> (Runner, u32, u32) {
        let mut s = Server::blank_for_test();
        s.module.name = "003ebo".to_string();
        s.module.entry_area = "003ebo".to_string();
        s.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".into(),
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

        let pc_id = ObjectId(0x8000_0001);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.object.current_hp = 120;
        pc.object.max_hp = 120;
        pc.stats.good_evil = good_evil;
        pc.stats.abilities = [12, 12, 16, 14, 12, 14]; // STR 12, DEX 12, INT 16 (+3), WIS 14 (+2), CON 12, CHA 14 (+2)
        pc.stats.rules.ability_modifiers = [1, 1, 1, 3, 2, 2]; // Rules order: [STR, DEX, CON, INT, WIS, CHA]
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 4; // Jedi Consular
        pc.stats.rules.classes[0].level = level;
        pc.stats.rules.level_stats = vec![
            tsl_world::stats::LevelStats {
                skill_points: 0,
                ability: 6,
                hit_die: 6,
                class: 4,
                force: 10,
                known: Vec::new(),
                removed: Vec::new(),
                skill_changes: [0; 8],
                feats: Vec::new(),
            };
            level as usize
        ];
        pc.stats.experience = 105_000;

        let kreia_id = ObjectId(0x8000_0002);
        let mut kreia = tsl_world::Creature::new(kreia_id);
        kreia.object.tag = b"kreia".to_vec();
        kreia.object.current_hp = 100;
        kreia.object.max_hp = 100;
        kreia.party_member = 1;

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
        area.list.push(pc_id);
        area.list.push(kreia_id);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.4, 1.8),
            })),
        );
        area.objects.insert(
            kreia_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: kreia,
                pathfind: tsl_walkmesh::Walker::new(kreia_id.0, 0.4, 0.4, 1.8),
            })),
        );
        s.area = Some(area);
        s.party.creatures.push(pc_id.0);
        s.party.creatures.push(kreia_id.0);
        s.party.controlled = Some(pc_id.0);

        if und_pts > 0 {
            set_number_global(&mut s, GLOBAL_UNDIVIDED_PTS, und_pts);
        }

        let runner = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());
        (runner, pc_id.0, kreia_id.0)
    }

    fn synthetic_kreia_dlg() -> Dlg {
        let r = res("kreia");
        let cycle = angle_cycle(&r);
        let mut entries = vec![
            entry_node("", "Vanilla prestige start", "", vec![]),
            entry_node("", "Yes? Have you come with questions?", "", vec![rlink(0)]),
            entry_node("", "Light prestige path", "", vec![]),
            entry_node("", "Dark prestige path", "", vec![]),
        ];
        let mut defer_link = link(1, "c_global_eq");
        defer_link.params[0] = 1;
        defer_link.param_str = GLOBAL_RETAIL_PRESTIGE.as_bytes().to_vec();
        entries[1].links.insert(0, defer_link);
        entries[1].link_count = entries[1].links.len() as u32;

        let mut split_light = link(2, "c_ac_align_gt");
        split_light.params[0] = 74;
        let split_dark = rlink(3);

        let replies = vec![
            reply_node("Never mind.", "", vec![]),
            reply_node(
                "I am ready to learn the higher mysteries of the Force.",
                "",
                vec![split_light, split_dark],
            ),
        ];

        let mut start_prestige = link(0, "c_pc_prestige");
        start_prestige.params[0] = 15;
        let start_hub = rlink(1);
        let starting = vec![start_prestige, start_hub];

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

    fn verify_patched_custom_nodes_strict(vanilla: &Dlg, patched: &Dlg, label: &str) {
        assert!(patched.entries.len() > vanilla.entries.len(), "{label}: must inject custom entries");
        assert!(patched.replies.len() > vanilla.replies.len(), "{label}: must inject custom replies");
        assert!(has_script_link(&patched.starting, SCRIPT_COND_AUTO), "{label}: missing auto-start");

        // Verify all 9 spoken Kreia entries match VO_ACTING_NOTES verbatim and obey Rule 9/10.
        let mut custom_entry_texts = Vec::new();
        for (ei, e) in patched.entries.iter().enumerate().skip(vanilla.entries.len()) {
            assert_eq!(e.sound, [0; 16], "{label} E{ei}: Rule 10 VIOLATION non-empty sound!");
            assert_eq!(e.no_vo, 1, "{label} E{ei}: Rule 10 requires no_vo == 1");
            assert_eq!(e.sound_exists, 0, "{label} E{ei}: Rule 10 requires sound_exists == 0");
            assert_eq!(e.script, [0; 16], "{label} E{ei}: Rule 8 forbids commit scripts on entries");
            if let Some(lt) = &e.text {
                for (_, bytes) in &lt.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{label} E{ei}: non-ASCII byte found: {s}");
                    assert!(!s.contains('*'), "{label} E{ei}: Markdown '*' forbidden: {s}");
                    assert!(!s.contains('{') && !s.contains('}'), "{label} E{ei}: stage braces forbidden: {s}");
                    custom_entry_texts.push(s.to_string());
                }
            }
        }
        assert_eq!(custom_entry_texts.len(), VO_ACTING_NOTES.len());
        for note in VO_ACTING_NOTES {
            assert!(note.text.is_ascii() && note.acting_direction.is_ascii());
            assert!(!note.acting_direction.trim().is_empty());
            assert!(note.canonical_no_clone, "Kreia must be marked canonical_no_clone = true");
            assert!(
                custom_entry_texts.iter().any(|t| t == note.text),
                "{label}: VO_ACTING_NOTES {} text mismatch",
                note.node_id
            );
        }

        let mut commit_scripts_found = Vec::new();
        for (ri, r) in patched.replies.iter().enumerate().skip(vanilla.replies.len()) {
            assert_eq!(r.sound, [0; 16], "{label} R{ri}: Rule 10 VIOLATION non-empty sound!");
            assert_eq!(r.no_vo, 1, "{label} R{ri}: Rule 10 requires no_vo == 1");
            let sc = res_text(&r.script);
            if !sc.is_empty() {
                assert!(is_valid_script_resref(&sc), "{label} R{ri}: invalid script resref {sc}");
                if UNDIVIDED_ECHO_DISCIPLINES
                    .iter()
                    .chain(CLASSIC_PRESTIGE_DISCIPLINES.iter())
                    .any(|d| d.script == sc)
                {
                    commit_scripts_found.push(sc);
                }
            }
            if let Some(lt) = &r.text {
                for (_, bytes) in &lt.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{label} R{ri}: non-ASCII byte found: {s}");
                    assert!(!s.contains('*'), "{label} R{ri}: Markdown '*' forbidden: {s}");
                    assert!(!s.contains('{') && !s.contains('}'), "{label} R{ri}: stage braces forbidden: {s}");
                }
            }
        }
        assert_eq!(
            commit_scripts_found.len(),
            9,
            "{label}: expected all 9 discipline commit scripts (3 Undivided Echo + 6 Classic)"
        );

        for (si, st) in patched.starting.iter().enumerate() {
            assert!((st.index as usize) < patched.entries.len(), "{label} Start[{si}] OOB");
        }
        for (ei, e) in patched.entries.iter().enumerate() {
            for l in &e.links {
                assert!((l.index as usize) < patched.replies.len(), "{label} E{ei} OOB");
            }
        }
        for (ri, r) in patched.replies.iter().enumerate() {
            for l in &r.links {
                assert!((l.index as usize) < patched.entries.len(), "{label} R{ri} OOB");
            }
        }
    }

    #[test]
    fn three_undivided_archetypes_encode_cleanly_in_pr_und_prestige_and_drive_live_helpers() {
        // 1. Echo Duelist (`PR_UND_PRESTIGE = 1`, chassis `0x0b`, Mastery `+3 INT` + Base `+3 CHA` = `+6`).
        let (mut r_ed, pc_ed, kreia_ed) = make_runner(15, 50, 3); // Tier 2 Undivided
        set_number_global(&mut r_ed.server, "G_PC_Light_Total", 15);
        set_number_global(&mut r_ed.server, "G_PC_Dark_Total", 15);
        let vanilla_before = r_ed.server.globals.dword(globals::COUNTS + 4);
        assert_eq!(run_custom_dialogue_script(&mut r_ed, SCRIPT_COMMIT_ECHO_DUELIST, kreia_ed), Some(None));
        assert_eq!(get_global(&r_ed.server, GLOBAL_UND_PRESTIGE), 1);
        assert_eq!(active_undivided_prestige(&r_ed.server), Some(UndividedPrestigeArchetype::EchoDuelist));
        assert!(r_ed.server.globals.ext_find(GLOBAL_UND_PRESTIGE.as_bytes()).is_some());
        assert_eq!(r_ed.server.globals.dword(globals::COUNTS + 4), vanilla_before + 1); // only 000_Prestige
        let rules = &r_ed.creature_of(pc_ed).unwrap().data.stats.rules;
        assert_eq!((rules.class_count, rules.classes[1].class, rules.classes[1].level), (2, 0x0b, 0));
        let mastery = exile_undivided_mastery(&r_ed.server);
        assert_eq!((mastery.total_cha(), mastery.total_int(), mastery.total_wis()), (3, 3, 0));
        assert_eq!(mastery.total_stat_points(), 6);
        assert_eq!(active_exile_prestige_mastery_bonus(&r_ed.server), Some((pc_ed, 3, 0, 0)));
        assert_eq!(
            balance_and_prestige_mastery_label(&r_ed.server, pc_ed, 50),
            Some("ECHO DUELIST MASTERY (+3 CHA, +3 INT)")
        );
        // Level 15, base INT 16 + Echo Duelist Mastery (+3 INT via RulesView ability_score, ZERO double-count) = 19 (+4 mod) -> DC = 21.
        assert_eq!(exile_echo_duelist_stagger_dc(&r_ed.server), Some(21));

        // Active INT buff (Force Valor +4 INT -> eff INT 23, +6 mod -> DC 23) & debuff (-2 INT -> 21, +5 mod -> DC 22).
        let mut inc = tsl_world::effects::GameEffect::new(1, 0);
        inc.kind = 36;
        inc.set_num_integers(2);
        inc.set_int(0, NW_ABILITY_INT);
        inc.set_int(1, 4);
        if let Some(Thing::Creature(c)) = r_ed.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_ed)) {
            c.data.effects.push(tsl_world::effects::Effect::of(inc));
        }
        assert_eq!(exile_echo_duelist_stagger_dc(&r_ed.server), Some(23));
        let mut dec = tsl_world::effects::GameEffect::new(2, 0);
        dec.kind = 37;
        dec.set_num_integers(2);
        dec.set_int(0, NW_ABILITY_INT);
        dec.set_int(1, 2);
        if let Some(Thing::Creature(c)) = r_ed.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_ed)) {
            c.data.effects.push(tsl_world::effects::Effect::of(dec));
        }
        assert_eq!(exile_echo_duelist_stagger_dc(&r_ed.server), Some(22));

        // Leaving tight 40..=60 (e.g. align 38, 62, 70) deactivates Base + Prestige Mastery instantaneously!
        for out_ge in [38u16, 62, 70] {
            if let Some(Thing::Creature(c)) = r_ed.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_ed)) {
                c.data.stats.good_evil = out_ge;
            }
            assert_eq!(exile_undivided_mastery(&r_ed.server), UndividedMasteryBonus::default());
            assert_eq!(active_exile_prestige_mastery_bonus(&r_ed.server), None);
            assert_eq!(balance_and_prestige_mastery_label(&r_ed.server, pc_ed, out_ge), None);
        }
        assert_eq!(exile_echo_duelist_stagger_dc(&r_ed.server), Some(21), "eff INT 16+2=18 (+4 mod) without +3 Mastery -> DC 21");

        // Inner tight band (44): honest Base +2 CHA only (0 Prestige) & truthful (+2 CHA) label!
        if let Some(Thing::Creature(c)) = r_ed.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_ed)) {
            c.data.stats.good_evil = 44;
        }
        let m44 = exile_undivided_mastery(&r_ed.server);
        assert_eq!((m44.total_cha(), m44.total_int(), m44.total_wis()), (2, 0, 0));
        assert_eq!(active_exile_prestige_mastery_bonus(&r_ed.server), None);
        assert_eq!(
            balance_and_prestige_mastery_label(&r_ed.server, pc_ed, 44),
            Some("UNDIVIDED EQUILIBRIUM (+2 CHA)")
        );

        // Outer tight band (41): honest Base +1 CHA only & truthful (+1 CHA) label!
        if let Some(Thing::Creature(c)) = r_ed.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_ed)) {
            c.data.stats.good_evil = 41;
        }
        let m41 = exile_undivided_mastery(&r_ed.server);
        assert_eq!((m41.total_cha(), m41.total_int(), m41.total_wis()), (1, 0, 0));
        assert_eq!(
            balance_and_prestige_mastery_label(&r_ed.server, pc_ed, 41),
            Some("UNDIVIDED BALANCE (+1 CHA)")
        );

        // Unearned cumulative shift total (< 50, e.g. PR_UNDIVIDED_PTS = 3 => 24 < 50 at align 50):
        // strictly 0 Base CHA, 0 Prestige Mastery, and None label (zero free early buffs!).
        if let Some(Thing::Creature(c)) = r_ed.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_ed)) {
            c.data.stats.good_evil = 50;
        }
        set_number_global(&mut r_ed.server, "G_PC_Light_Total", 0);
        set_number_global(&mut r_ed.server, "G_PC_Dark_Total", 0);
        assert_eq!(exile_undivided_mastery(&r_ed.server), UndividedMasteryBonus::default());
        assert_eq!(active_exile_prestige_mastery_bonus(&r_ed.server), None);
        assert_eq!(balance_and_prestige_mastery_label(&r_ed.server, pc_ed, 50), None);
        set_number_global(&mut r_ed.server, "G_PC_Light_Total", 15);
        set_number_global(&mut r_ed.server, "G_PC_Dark_Total", 15);

        // Non-prestige Exile at 44 also emits exact "UNDIVIDED EQUILIBRIUM (+2 CHA)"!
        let (mut r_noslot, pc_noslot, _) = make_runner(15, 44, 3);
        set_number_global(&mut r_noslot.server, "G_PC_Light_Total", 15);
        set_number_global(&mut r_noslot.server, "G_PC_Dark_Total", 15);
        assert_eq!(
            balance_and_prestige_mastery_label(&r_noslot.server, pc_noslot, 44),
            Some("UNDIVIDED EQUILIBRIUM (+2 CHA)")
        );

        // Major #2 class-slot guard: setting PR_UND_PRESTIGE = 1 without class slot 0x0b yields 0 Prestige Mastery!
        if let Some(Thing::Creature(c)) = r_noslot.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_noslot)) {
            c.data.stats.good_evil = 50;
        }
        set_number_global(&mut r_noslot.server, GLOBAL_UND_PRESTIGE, UndividedPrestigeArchetype::EchoDuelist.as_global());
        assert_eq!(exile_undivided_mastery(&r_noslot.server).total_int(), 0);
        assert_eq!(exile_undivided_mastery(&r_noslot.server).total_cha(), 3);
        assert_eq!(active_exile_prestige_mastery_bonus(&r_noslot.server), None);
        assert_eq!(exile_echo_duelist_stagger_dc(&r_noslot.server), None);
        assert_eq!(
            balance_and_prestige_mastery_label(&r_noslot.server, pc_noslot, 50),
            Some("UNDIVIDED MASTERY (+3 CHA)")
        );

        // 2. Echo Historian (`PR_UND_PRESTIGE = 2`, chassis `0x0d`, Mastery `+3 WIS`, AI-safe Force-Veil).
        let (mut r_eh, pc_eh, kreia_eh) = make_runner(15, 50, 3);
        set_number_global(&mut r_eh.server, "G_PC_Light_Total", 15);
        set_number_global(&mut r_eh.server, "G_PC_Dark_Total", 15);
        assert_eq!(run_custom_dialogue_script(&mut r_eh, SCRIPT_COMMIT_ECHO_HISTORIAN, kreia_eh), Some(None));
        assert_eq!(get_global(&r_eh.server, GLOBAL_UND_PRESTIGE), 2);
        assert_eq!(active_undivided_prestige(&r_eh.server), Some(UndividedPrestigeArchetype::EchoHistorian));
        if let Some(Thing::Creature(c)) = r_eh.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_eh)) {
            assert_eq!(c.data.stats.rules.classes[1].class, 0x0d);
            c.data.stats.rules.classes[1].level = 5;
        }
        let mastery_eh = exile_undivided_mastery(&r_eh.server);
        assert_eq!((mastery_eh.total_cha(), mastery_eh.total_int(), mastery_eh.total_wis()), (3, 0, 3));
        assert_eq!(active_exile_prestige_mastery_bonus(&r_eh.server), Some((pc_eh, 0, 3, 0)));
        assert_eq!(
            balance_and_prestige_mastery_label(&r_eh.server, pc_eh, 50),
            Some("ECHO HISTORIAN MASTERY (+3 CHA, +3 WIS)")
        );
        let veil_ooc = exile_force_veil(&r_eh.server, false);
        assert!(veil_ooc.passive_stealth_active && !veil_ooc.combat_blur_active);
        assert_eq!((veil_ooc.defense_bonus, veil_ooc.save_bonus), (2, 1));
        let veil_in_combat = exile_force_veil(&r_eh.server, true);
        assert!(!veil_in_combat.passive_stealth_active && veil_in_combat.combat_blur_active);
        assert_eq!(exile_echo_duelist_stagger_dc(&r_eh.server), None);

        // 3. Echo Manipulator (`PR_UND_PRESTIGE = 3`, chassis `0x0c`, Mastery `+3 CHA` -> `+6 CHA` total,
        //    Polarity Cadence Neutral=Both, Manipulate Others I-V stacking w/ Battle Meditation).
        let (mut r_em, pc_em, kreia_em) = make_runner(15, 50, 3);
        set_number_global(&mut r_em.server, "G_PC_Light_Total", 15);
        set_number_global(&mut r_em.server, "G_PC_Dark_Total", 15);
        assert_eq!(run_custom_dialogue_script(&mut r_em, SCRIPT_COMMIT_ECHO_MANIPULATOR, kreia_em), Some(None));
        assert_eq!(get_global(&r_em.server, GLOBAL_UND_PRESTIGE), 3);
        assert_eq!(active_undivided_prestige(&r_em.server), Some(UndividedPrestigeArchetype::EchoManipulator));
        if let Some(Thing::Creature(c)) = r_em.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_em)) {
            assert_eq!(c.data.stats.rules.classes[1].class, 0x0c);
            c.data.stats.rules.classes[1].level = 9;
        }
        let mastery_em = exile_undivided_mastery(&r_em.server);
        assert_eq!((mastery_em.total_cha(), mastery_em.total_int(), mastery_em.total_wis()), (6, 0, 0));
        assert_eq!(active_exile_prestige_mastery_bonus(&r_em.server), Some((pc_em, 0, 0, 3)));
        assert_eq!(
            balance_and_prestige_mastery_label(&r_em.server, pc_em, 50),
            Some("ECHO MANIPULATOR MASTERY (+6 CHA)")
        );
        let (dc1, st1) = evaluate_exile_polarity_cadence(&r_em.server, PolarityCadenceState::Empty, ForcePolarity::Light);
        let (dc2, st2) = evaluate_exile_polarity_cadence(&r_em.server, st1, ForcePolarity::NeutralUniversal);
        let (dc3, _) = evaluate_exile_polarity_cadence(&r_em.server, st2, ForcePolarity::Light);
        assert_eq!((dc1, dc2, dc3), (0, 2, 2), "Neutral must both consume and prime Polarity Cadence");
        let aura = exile_manipulate_others(&r_em.server);
        assert_eq!(aura.tier, 3);
        assert!(aura.stacks_with_battle_meditation);
        assert_eq!(combined_battle_meditation_bonus(4, aura), 7);

        // 4. Live Classic d20 RulesView parity: `ability_score` & `ability_modifier` flow through
        //    `RulesServer::{balance_cha_bonus, undivided_prestige_bonus}` with ZERO double-count!
        let tables = tsl_world::tables::RuleTables::load(|_| None);
        for (runner_ref, pc_id, want_int, want_wis, want_cha) in [
            (&r_ed, pc_ed, 21u8, 14u8, 17u8), // INT 16+2(fx)+3(prestige)=21, WIS 14, CHA 14+3(base)=17
            (&r_eh, pc_eh, 16u8, 17u8, 17u8), // INT 16, WIS 14+3(prestige)=17, CHA 14+3(base)=17
            (&r_em, pc_em, 16u8, 14u8, 20u8), // INT 16, WIS 14, CHA 14+3(base)+3(prestige)=20
        ] {
            let cr = runner_ref.creature_of(pc_id).unwrap();
            let view = tsl_world::rules_view::RulesView::new(
                &tables,
                vec![&cr.data],
                crate::creature_stats::rules_server(runner_ref),
            );
            assert_eq!(
                tsl_rules::stats::ability_score(&view, ObjectId(pc_id), tsl_rules::Ability::Int),
                Ok(want_int)
            );
            assert_eq!(
                tsl_rules::stats::ability_score(&view, ObjectId(pc_id), tsl_rules::Ability::Wis),
                Ok(want_wis)
            );
            assert_eq!(
                tsl_rules::stats::ability_score(&view, ObjectId(pc_id), tsl_rules::Ability::Cha),
                Ok(want_cha)
            );
            assert_eq!(
                tsl_rules::CreatureStats::ability_modifier(&view, ObjectId(pc_id), tsl_rules::Ability::Wis),
                ((i32::from(want_wis) - 10).div_euclid(2)) as i8
            );
            assert_eq!(
                tsl_rules::CreatureStats::ability_modifier(&view, ObjectId(pc_id), tsl_rules::Ability::Cha),
                ((i32::from(want_cha) - 10).div_euclid(2)) as i8
            );
        }
    }

    #[test]
    fn eligibility_conditionals_escape_safety_and_classic_commit_invariants() {
        // 1. Vanilla non-Undivided neutral Exile (level 15, align 50, und_pts 0): rejected!
        let (mut r_van, pc_van, kreia_van) = make_runner(15, 50, 0);
        assert!(!is_undivided_prestige_eligible(&r_van.server, pc_van));
        assert_eq!(run_custom_dialogue_script(&mut r_van, SCRIPT_COND_AUTO, kreia_van), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_van, SCRIPT_COND_HUB, kreia_van), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_van, SCRIPT_COMMIT_ECHO_DUELIST, kreia_van), Some(None));
        assert_eq!(run_custom_dialogue_script(&mut r_van, SCRIPT_COMMIT_WA, kreia_van), Some(None));
        assert_eq!(get_global(&r_van.server, GLOBAL_UND_PRESTIGE), 0);
        assert_eq!(r_van.creature_of(pc_van).unwrap().data.stats.rules.class_count, 1);

        // 2. Undivided Level 14 Exile: strictly refused below Level 15!
        let (mut r_low, _pc_low, kreia_low) = make_runner(14, 50, 1);
        assert_eq!(run_custom_dialogue_script(&mut r_low, SCRIPT_COND_AUTO, kreia_low), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, SCRIPT_COMMIT_ECHO_HISTORIAN, kreia_low), Some(None));
        assert_eq!(get_global(&r_low.server, GLOBAL_UND_PRESTIGE), 0);

        // 3. Undivided Level 15 Exile: non-Exile party leader guard, defer safety, Classic commit (`1`), idempotency.
        let (mut r, pc, kreia) = make_runner(15, 50, 1);
        assert!(is_undivided_prestige_eligible(&r.server, pc));
        assert!(!is_undivided_prestige_eligible(&r.server, kreia));
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia), Some(Some(1)));

        r.server.party.creatures.swap(0, 1);
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_HUB, kreia), Some(Some(0)));
        assert!(is_undivided_prestige_eligible(&r.server, pc));
        r.server.party.creatures.swap(0, 1);

        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_ACT_DEFER, kreia), Some(None));
        assert_eq!(get_global(&r.server, GLOBAL_UND_PRESTIGE), 0);
        assert_eq!(get_global(&r.server, GLOBAL_RETAIL_PRESTIGE), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_HUB, kreia), Some(Some(1)));

        let vanilla_nums_before = r.server.globals.dword(globals::COUNTS + 4);
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COMMIT_AS, kreia), Some(None));
        assert_eq!(get_global(&r.server, GLOBAL_UND_PRESTIGE), 4);
        assert_eq!(get_global(&r.server, GLOBAL_RETAIL_PRESTIGE), 2);
        assert!(r.server.globals.ext_find(GLOBAL_UND_PRESTIGE.as_bytes()).is_some());
        assert_eq!(r.server.globals.dword(globals::COUNTS + 4), vanilla_nums_before);
        let exile_rules = &r.creature_of(pc).unwrap().data.stats.rules;
        assert_eq!((exile_rules.class_count, exile_rules.classes[1].class, exile_rules.classes[1].level), (2, 0x10, 0));

        // Idempotency: re-firing another commit script NEVER overwrites the chosen class or global!
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COMMIT_ECHO_MANIPULATOR, kreia), Some(None));
        assert_eq!(get_global(&r.server, GLOBAL_UND_PRESTIGE), 4);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.rules.classes[1].class, 0x10);
    }

    #[test]
    fn out_of_combat_hostile_in_area_does_not_block_kreia_but_in_combat_party_does() {
        let (mut r, pc, kreia) = make_runner(15, 50, 1);

        // Place an uncleared hostile creature elsewhere on the map (e.g., outdoor hub 601dan/401dxn/701kor),
        // NOT engaged in active combat with the party: Kreia MUST still offer Undivided Prestige!
        let hostile_id = ObjectId(0x8000_0099);
        let mut hostile = tsl_world::Creature::new(hostile_id);
        hostile.object.tag = b"distant_kath".to_vec();
        hostile.object.current_hp = 60;
        hostile.object.max_hp = 60;
        hostile.stats.faction = 1;
        hostile.party_member = 0;
        if let Some(area) = r.server.area.as_mut() {
            area.list.push(hostile_id);
            area.objects.insert(
                hostile_id,
                Thing::Creature(Box::new(crate::area::Creature {
                    data: hostile,
                    pathfind: tsl_walkmesh::Walker::new(hostile_id.0, 0.4, 0.4, 1.8),
                })),
            );
        }
        assert_eq!(
            run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia),
            Some(Some(1)),
            "distant out-of-combat hostile creature must NOT block Kreia on outdoor hubs"
        );
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_HUB, kreia), Some(Some(1)));

        // Engage Exile in active engine combat (`IN_COMBAT = 1`): Kreia MUST refuse!
        crate::combat::set_field(&mut r, pc, tsl_combat::creature_field::IN_COMBAT, 1);
        assert_eq!(
            run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia),
            Some(Some(0)),
            "in-combat Exile must block Kreia prestige branch"
        );
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_HUB, kreia), Some(Some(0)));

        // Clear Exile combat, put party companion Kreia in combat: still blocks!
        crate::combat::set_field(&mut r, pc, tsl_combat::creature_field::IN_COMBAT, 0);
        crate::combat::set_field(&mut r, kreia, tsl_combat::creature_field::IN_COMBAT, 1);
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia), Some(Some(0)));

        // Once combat ends cleanly, Kreia offers prestige again even with distant hostiles on map!
        crate::combat::set_field(&mut r, kreia, tsl_combat::creature_field::IN_COMBAT, 0);
        assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_COND_AUTO, kreia), Some(Some(1)));
    }

    #[test]
    fn escape_abort_before_commit_never_sets_pr_und_prestige_and_both_echo_and_classic_paths_work() {
        let (mut r, pc, kreia) = make_runner(15, 50, 1);
        r.server.dialogue.register_script_hook(|_runner, name, _obj| {
            (name == "c_pc_prestige").then_some(Some(0))
        });
        let patched = patch_dialogue_if_needed("kreia", &synthetic_kreia_dlg()).unwrap();
        r.server.dialogue.register_custom_dlg("kreia", patched);

        // Open -> E_OPEN -> E_PHILOSOPHY -> E_DISCIPLINES -> E_ECHO_INFO -> back -> Escape!
        let mut quiet = crate::script::Quiet;
        assert!(crate::dialogue::talk(&mut r, &mut quiet, pc, kreia, "kreia", true));
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r, &mut quiet, kreia, crate::dialogue::PLAYER, 0), 0);
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r, &mut quiet, kreia, crate::dialogue::PLAYER, 0), 0);
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        let disc = crate::dialogue::view(&mut r).expect("disciplines shown");
        let disc_entry = disc.entry.as_ref().expect("disc entry");
        let disc_entry_idx = disc_entry.0;
        assert_eq!(disc.replies.len(), 6, "3 Undivided Echo + info + 6-classic submenu + defer");

        // Escape before commit MUST leave PR_UND_PRESTIGE == 0, 000_Prestige == 0, class_count == 1.
        crate::dialogue::reply_dialog(&mut r, &mut quiet, kreia, crate::dialogue::PLAYER, -1, 0, disc_entry_idx, 0);
        crate::dialogue::update(&mut r, &mut quiet);
        assert!(crate::dialogue::running(&r).is_none());
        assert_eq!(get_global(&r.server, GLOBAL_UND_PRESTIGE), 0);
        assert_eq!(get_global(&r.server, GLOBAL_RETAIL_PRESTIGE), 0);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.rules.class_count, 1);

        // Re-open -> E_OPEN -> E_PHILOSOPHY -> E_DISCIPLINES -> Reply 2 (Echo Manipulator)!
        assert!(crate::dialogue::talk(&mut r, &mut quiet, pc, kreia, "kreia", true));
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r, &mut quiet, kreia, crate::dialogue::PLAYER, 0), 0);
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r, &mut quiet, kreia, crate::dialogue::PLAYER, 0), 0);
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r, &mut quiet, kreia, crate::dialogue::PLAYER, 2), 0);
        crate::dialogue::advance(&mut r, &mut quiet, true, 5_000);
        assert_eq!(get_global(&r.server, GLOBAL_UND_PRESTIGE), 3);
        assert_eq!(get_global(&r.server, GLOBAL_RETAIL_PRESTIGE), 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.rules.class_count, 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.rules.classes[1].class, 0x0c);

        // Also test navigating into E_CLASSIC submenu and committing classic Jedi Watchman (0x0d) on fresh runner.
        let (mut r2, pc2, kreia2) = make_runner(15, 50, 1);
        r2.server.dialogue.register_script_hook(|_runner, name, _obj| {
            (name == "c_pc_prestige").then_some(Some(0))
        });
        let patched2 = patch_dialogue_if_needed("kreia", &synthetic_kreia_dlg()).unwrap();
        r2.server.dialogue.register_custom_dlg("kreia", patched2);
        assert!(crate::dialogue::talk(&mut r2, &mut quiet, pc2, kreia2, "kreia", true));
        crate::dialogue::advance(&mut r2, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r2, &mut quiet, kreia2, crate::dialogue::PLAYER, 0), 0);
        crate::dialogue::advance(&mut r2, &mut quiet, true, 5_000);
        assert_ne!(crate::dialogue::reply(&mut r2, &mut quiet, kreia2, crate::dialogue::PLAYER, 0), 0);
        crate::dialogue::advance(&mut r2, &mut quiet, true, 5_000);
        // Reply 4 on E_DISCIPLINES enters E_CLASSIC (6 classic + back + defer = 8 replies).
        assert_ne!(crate::dialogue::reply(&mut r2, &mut quiet, kreia2, crate::dialogue::PLAYER, 4), 0);
        crate::dialogue::advance(&mut r2, &mut quiet, true, 5_000);
        let classic_view = crate::dialogue::view(&mut r2).expect("classic submenu shown");
        assert_eq!(classic_view.replies.len(), 8);
        // Reply 1 on E_CLASSIC commits Jedi Watchman (0x0d, PR_UND_PRESTIGE = 4).
        assert_ne!(crate::dialogue::reply(&mut r2, &mut quiet, kreia2, crate::dialogue::PLAYER, 1), 0);
        crate::dialogue::advance(&mut r2, &mut quiet, true, 5_000);
        assert_eq!(get_global(&r2.server, GLOBAL_UND_PRESTIGE), 4);
        assert_eq!(r2.creature_of(pc2).unwrap().data.stats.rules.classes[1].class, 0x0d);
    }

    #[test]
    fn synthetic_patch_is_idempotent_and_preserves_vanilla_paths() {
        let base = synthetic_kreia_dlg();
        assert!(patch_dialogue_if_needed("atris", &base).is_none());

        let patched = patch_dialogue_if_needed("kreia", &base).expect("kreia must patch");
        verify_patched_custom_nodes_strict(&base, &patched, "synthetic_kreia");

        let patched_twice = patch_dialogue_if_needed("kreia", &patched).expect("idempotent");
        assert_eq!(patched.entries.len(), patched_twice.entries.len());
        assert_eq!(patched.replies.len(), patched_twice.replies.len());
        assert_eq!(patched.starting.len(), patched_twice.starting.len());

        assert_eq!(res_text(&patched.starting[0].active), "c_pc_prestige");
        assert_eq!(res_text(&patched.starting[1].active), SCRIPT_COND_AUTO);
        assert_eq!(patched.starting[2].active, [0; 16]);
        assert_eq!(res_text(&patched.replies[1].links[0].active), "c_ac_align_gt");
        assert_eq!(res_text(&patched.replies[1].links[1].active), SCRIPT_COND_HUB);
        assert_eq!(patched.replies[1].links[2].active, [0; 16]);
    }

    #[test]
    fn real_retail_kreia_dlg_patches_cleanly_on_both_bif_and_override_and_sim_levelup_validates() {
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

        let mut variants: Vec<(&str, Vec<u8>)> = Vec::new();
        {
            let mut rm_bif = tsl_resman::ResMan::new(game_dir);
            rm_bif.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
            if let Some(bytes) = rm_bif.read("kreia", crate::dialogue::DLG).expect("read bif") {
                variants.push(("retail_bif_kreia", bytes));
            }
        }
        let ov_path = game_dir.join("Override").join("kreia.dlg");
        if ov_path.is_file() {
            variants.push(("retail_override_kreia", std::fs::read(&ov_path).expect("read override")));
        }
        assert!(!variants.is_empty(), "expected at least one retail kreia.dlg");

        for (label, bytes) in variants {
            let file = tsl_world::gff::File::new(&bytes).expect("gff");
            let mut no_voice = tsl_dialogue::NoAlienVoice;
            let vanilla = Dlg::load(&file, &res("kreia"), true, &mut no_voice);
            assert!(vanilla.ok, "{label} failed to load");

            let patched = patch_dialogue_if_needed("kreia", &vanilla).expect("patch");
            verify_patched_custom_nodes_strict(&vanilla, &patched, label);
            let twice = patch_dialogue_if_needed("kreia", &patched).expect("idempotent");
            assert_eq!(patched.entries.len(), twice.entries.len(), "{label} entry idempotency");
            assert_eq!(patched.replies.len(), twice.replies.len(), "{label} reply idempotency");
            assert_eq!(patched.starting.len(), twice.starting.len(), "{label} starting idempotency");

            let after_torment = crate::torment_philosophy::patch_dialogue_if_needed("kreia", &vanilla)
                .unwrap_or_else(|| vanilla.clone());
            let composed = patch_dialogue_if_needed("kreia", &after_torment).expect("composed");
            verify_patched_custom_nodes_strict(&after_torment, &composed, &format!("{label}_composed"));
        }

        let load_tables = || {
            let mut rm = tsl_resman::ResMan::new(game_dir);
            rm.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
            let _ = rm.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
            tsl_world::tables::RuleTables::load(|name| {
                rm.read(&name.to_ascii_lowercase(), tsl_formats::ResType(2017))
                    .ok()
                    .flatten()
            })
        };

        let (mut r_van, pc_van, _) = make_runner(15, 50, 0);
        let tables_van = load_tables();
        assert!(tables_van.level_rules.is_some(), "retail level_rules required");
        let xp16 = tables_van.experience[15];
        r_van.server.rules.rule_tables = Some(tables_van);
        crate::levelup::grant_experience(&mut r_van, pc_van, xp16);
        let msg = LevelUpMessage {
            class: 0x0d,
            ability: Some(4),
            skills: Vec::new(),
            skill_points: 0,
            feats: Vec::new(),
            known: Vec::new(),
            removed: Vec::new(),
        };
        let rep_van = crate::levelup::message(&mut r_van, pc_van, &msg).expect("view").expect("ok");
        assert!(!rep_van.levelled, "vanilla neutral level 15 must reject prestige class 0x0d");
        assert_eq!(r_van.creature_of(pc_van).unwrap().data.stats.rules.class_count, 1);

        let (mut r_und, pc_und, _) = make_runner(15, 50, 1);
        r_und.server.rules.rule_tables = Some(load_tables());
        crate::levelup::grant_experience(&mut r_und, pc_und, xp16);
        let rep_und = crate::levelup::message(&mut r_und, pc_und, &msg).expect("view").expect("ok");
        assert!(rep_und.levelled, "Undivided level 15 Exile must unlock prestige class 0x0d");
        assert_eq!(r_und.creature_of(pc_und).unwrap().data.stats.rules.class_count, 2);
        assert_eq!(r_und.creature_of(pc_und).unwrap().data.stats.rules.classes[1].class, 0x0d);
        assert_eq!(r_und.creature_of(pc_und).unwrap().data.stats.rules.classes[1].level, 1);
    }

    #[test]
    fn core_logic_hardened_rule12_13_and_w5_vo_freeze_invariants() {
        // 1. Portable Tier-2 core invariants (Entry #181)
        let ok_ctx = core::AdvancementGateContext {
            is_protagonist_speaker: true,
            is_alive: true,
            party_in_combat: false,
            total_level: 15,
            min_level: 15,
            has_existing_advanced_class: false,
            in_balance_band: true,
            balance_tier: 1,
            custom_path_code: 0,
            quest_state: 0,
        };
        assert!(core::can_offer_advancement(ok_ctx, false));
        assert!(core::can_offer_advancement(ok_ctx, true));
        assert!(core::can_commit_advancement(ok_ctx, true));
        assert!(!core::can_commit_advancement(ok_ctx, false));
        let deferred = core::AdvancementGateContext { quest_state: 1, ..ok_ctx };
        assert!(!core::can_offer_advancement(deferred, false));
        assert!(core::can_offer_advancement(deferred, true));
        assert_eq!(core::defer_quest_state(0, 0), Some(1));
        assert_eq!(core::defer_quest_state(0, 1), None);
        assert_eq!(core::defer_quest_state(1, 0), None);
        assert_eq!(core::fallback_balance_tier(3, 0, 0, 50, true), 2);
        assert_eq!(core::fallback_balance_tier(1, 0, 0, 50, true), 1);
        assert_eq!(core::fallback_balance_tier(0, 5, 5, 50, true), 0);
        assert_eq!(core::effective_stat_modifier(16, 2), 4);
        assert_eq!(core::effective_stat_modifier(2, -1), -4);

        // 2. Entry #138 hardened Rule 12 + Rule 13 (<= 190 chars, <= 2 sentences) on ALL non-frozen replies!
        let base = synthetic_kreia_dlg();
        let patched = patch_dialogue_if_needed("kreia", &base).expect("kreia patch");
        let banned_non_class_slop = [
            "wound",
            "fractur",
            "hollow",
            "cadence",
            "pendulum",
            "ghost",
            "whisper",
            "shadow",
            "rhythm",
            "shattering",
            "veil",
            "tapestry",
            "symphony",
            "choir",
            "embalmed",
            "palindrome",
            "chiasmus",
        ];
        for (i, r) in patched.replies.iter().skip(base.replies.len()).enumerate() {
            let text = std::str::from_utf8(&r.text.as_ref().unwrap().strings[0].1).unwrap();
            assert!(text.is_ascii(), "Rule 5 ASCII on injR{i}");
            assert!(!text.contains("\n\n"), "Rule 13 wall on injR{i}");
            assert!(
                text.len() <= 190,
                "Rule 13 reply length ({}) > 190 on injR{i}: {text}",
                text.len()
            );
            let sentences = text
                .replace("...", ".")
                .split(['.', '!', '?'])
                .filter(|s| !s.trim_matches(|c: char| c.is_whitespace() || c == ']').is_empty())
                .count();
            assert!(sentences <= 2, "Rule 13 sentences ({sentences}) > 2 on injR{i}: {text}");
            let lower = text.to_ascii_lowercase();
            for bad in banned_non_class_slop {
                assert!(
                    !lower.contains(bad),
                    "Entry #138 Rule 12 slop `{bad}` in injR{i}: {text}"
                );
            }
            // Strip locked Section 7.4 class/path names ("echo duelist", "echo historian",
            // "echo manipulator", "undivided echo") and assert zero stray "echo" slop remains!
            let stripped = lower
                .replace("echo duelist", "")
                .replace("echo historian", "")
                .replace("echo manipulator", "")
                .replace("undivided echo", "");
            assert!(
                !stripped.contains("echo"),
                "Entry #138 stray `echo` slop outside class name in injR{i}: {text}"
            );
        }

        // 3. Wave 5 VO manifest freeze parity (9/9 Kreia lines untouched byte-for-byte)
        assert_eq!(VO_ACTING_NOTES.len(), 9);
        assert_eq!(VO_ACTING_NOTES[0].text, LINE_KREIA_OPEN);
        assert_eq!(VO_ACTING_NOTES[8].text, LINE_KREIA_DEFER);
    }
}
