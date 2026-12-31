//! Project Redemption - Korriban Illusion `"You are too dangerous to be left alive."` (Purple)
//! + Brutal / Judgmental Dark Side & Sovereign Purple Dialogue Augmentation System.
//!
//! ## Scope & Cross-Swarm Ownership
//! - Lives natively in `tsl-sim` (`engine/sim/src/alignment_choices.rs`) and is live-wired in
//!   `engine/sim/src/dialogue.rs` (`load` and `run_vm`).
//! - Owns `PR_ALIGN_CHOICE_M` bits `0..=3` strictly:
//!   - bit 0 (`0x01`): `711kor/kreia_vs` - Korriban Secret Tomb Kreia Illusion (`"You are too dangerous to be left alive."` -> Purple)
//!   - bit 1 (`0x02`): `231tel/rodkill` - Telos Surface TSF Bounty Killers (Brutal Dark / Purple)
//!   - bit 2 (`0x04`): `233tel/233mrcd` - Telos Surface Droid Master (Brutal Dark / Purple)
//!   - bit 3 (`0x08`): `233tel/233mrcc` - Telos Surface Mercenary Commander (Brutal Dark / Purple)
//! - Does NOT touch `204tel` (`204habat` / `204moza` / `PR_ALIGN_CHOICE_M` bit 4), which is
//!   exclusively owned by `torment_philosophy.rs`.

use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node, Res, res_from_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;

use crate::disturbances::{
    ALIGN_DARK, ALIGN_LIGHT, SUMMARY_EVENT_UNDIVIDED, award_undivided_alignment,
};
use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
use crate::script::Runner;

/// Persistent bitmask (`<= 21` ASCII bytes) recording landmark ruthless/conviction dialogue choices.
/// - bit 0 (`0x01`): Korriban Secret Tomb (`711kor`) - judged vision-Kreia `"You are too dangerous to be left alive."`
/// - bit 1 (`0x02`): `231tel` (`rodkill`) - passed brutal sentence on the TSF bounty killers
/// - bit 2 (`0x04`): `233tel` (`233mrcd`) - condemned the Droid Master's cowardly dependence on machines
/// - bit 3 (`0x08`): `233tel` (`233mrcc`) - condemned the Mercenary Commander as Czerka's hired vermin
/// (Bit 4 / `204tel` is strictly reserved for `torment_philosophy.rs`.)
pub const GLOBAL_ALIGN_CHOICE_MASK: &str = "PR_ALIGN_CHOICE_M";

pub const CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS: u8 = 1 << 0;
pub const CHOICE_BIT_TELOS_RODKILL_JUDGED: u8 = 1 << 1;
pub const CHOICE_BIT_TELOS_DROID_MASTER_JUDGED: u8 = 1 << 2;
pub const CHOICE_BIT_TELOS_MERC_CMDR_JUDGED: u8 = 1 << 3;

// Per-scene custom dialogue action script resrefs (strictly <= 16 ASCII bytes) so every encounter
// records its exact bit in `PR_ALIGN_CHOICE_M` with zero module-name ambiguity:
// - Bit 0 (`711kor/kreia_vs`)
pub const SCRIPT_KORRIBAN_KREIA_PURPLE: &str = "pr_ac_kor_purp";
// - Bit 1 (`231tel/rodkill`)
pub const SCRIPT_RODKILL_DARK_MED: &str = "pr_ac_rk_ds_m";
pub const SCRIPT_RODKILL_DARK_SML: &str = "pr_ac_rk_ds_s";
pub const SCRIPT_RODKILL_PURPLE_SML: &str = "pr_ac_rk_purp";
// - Bit 2 (`233tel/233mrcd` - Droid Master)
pub const SCRIPT_DROID_MASTER_DARK_MED: &str = "pr_ac_dm_ds_m";
pub const SCRIPT_DROID_MASTER_PURPLE_SML: &str = "pr_ac_dm_purp";
// - Bit 3 (`233tel/233mrcc` - Mercenary Commander)
pub const SCRIPT_MERC_CMDR_DARK_MED: &str = "pr_ac_mc_ds_m";
pub const SCRIPT_MERC_CMDR_DARK_SML: &str = "pr_ac_mc_ds_s";
pub const SCRIPT_MERC_CMDR_PURPLE_SML: &str = "pr_ac_mc_purp";
// - Reusable generic ruthless/conviction scripts (`mask_bit = 0`, no cross-scene collision)
pub const SCRIPT_DARK_JUDGMENT_SML: &str = "pr_ac_dark_sml";
pub const SCRIPT_DARK_JUDGMENT_MED: &str = "pr_ac_dark_med";
pub const SCRIPT_PURPLE_CONVICTION_SML: &str = "pr_ac_purp_sml";
pub const SCRIPT_PURPLE_CONVICTION_MED: &str = "pr_ac_purp_med";

/// Exact iconic Exile reply injected into Korriban `711kor/kreia_vs.dlg`.
pub const KORRIBAN_TOO_DANGEROUS_LINE: &str = "You are too dangerous to be left alive.";

/// Authentic Chris Avellone-cadence vision-Kreia reply lines when judged with cold sovereign clarity.
pub const KORRIBAN_KREIA_REPLY_BEAT_1: &str =
    "Ah. Not hatred -- and not the Jedi's hollow talk of redemption. Only the cold measure of a threat, and the will to sever it.";
pub const KORRIBAN_KREIA_REPLY_BEAT_2: &str =
    "Look closely at that certainty, Exile. Every master you have known feared to pass such a sentence without hiding behind a code. Let us see whether you can carry it out.";

/// Point magnitudes awarded by each custom alignment choice script.
pub const KORRIBAN_KREIA_PURPLE_POINTS: u8 = 2;
pub const DARK_JUDGMENT_SMALL_POINTS: i32 = 5;
pub const DARK_JUDGMENT_MEDIUM_POINTS: i32 = 10;
pub const PURPLE_CONVICTION_SMALL_POINTS: u8 = 1;
pub const PURPLE_CONVICTION_MEDIUM_POINTS: u8 = 2;

/// Pure-sim alignment gain polarity (mapped cleanly to `tsl_render::feedback::AlignmentGainKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlignmentChoicePolarity {
    Light,
    Dark,
    Purple,
}

/// Pure-sim alignment choice toast descriptor produced by `alignment_choices` scripts so
/// `tsl-render` (`feedback.rs` / `redeemed_hud.rs`) can render matching Blue/Red/Purple HUD toasts
/// without `tsl-sim` ever depending on `tsl-render`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlignmentChoiceToast {
    pub script: &'static str,
    pub polarity: AlignmentChoicePolarity,
    pub points: u8,
    pub mask_bit: u8,
    pub detail: &'static str,
}

/// Lookup table mapping every custom alignment choice script to its polarity, point magnitude,
/// persistent mask bit, and HUD toast subtitle.
pub fn script_alignment_toast(script: &str) -> Option<AlignmentChoiceToast> {
    match script.to_ascii_lowercase().as_str() {
        SCRIPT_KORRIBAN_KREIA_PURPLE => Some(AlignmentChoiceToast {
            script: SCRIPT_KORRIBAN_KREIA_PURPLE,
            polarity: AlignmentChoicePolarity::Purple,
            points: KORRIBAN_KREIA_PURPLE_POINTS,
            mask_bit: CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS,
            detail: "Sovereign Judgment",
        }),
        SCRIPT_RODKILL_DARK_MED => Some(AlignmentChoiceToast {
            script: SCRIPT_RODKILL_DARK_MED,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_MEDIUM_POINTS as u8,
            mask_bit: CHOICE_BIT_TELOS_RODKILL_JUDGED,
            detail: "Ruthless Sentence",
        }),
        SCRIPT_RODKILL_DARK_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_RODKILL_DARK_SML,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_SMALL_POINTS as u8,
            mask_bit: CHOICE_BIT_TELOS_RODKILL_JUDGED,
            detail: "Cold Judgment",
        }),
        SCRIPT_RODKILL_PURPLE_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_RODKILL_PURPLE_SML,
            polarity: AlignmentChoicePolarity::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            mask_bit: CHOICE_BIT_TELOS_RODKILL_JUDGED,
            detail: "Undivided Conviction",
        }),
        SCRIPT_DROID_MASTER_DARK_MED => Some(AlignmentChoiceToast {
            script: SCRIPT_DROID_MASTER_DARK_MED,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_MEDIUM_POINTS as u8,
            mask_bit: CHOICE_BIT_TELOS_DROID_MASTER_JUDGED,
            detail: "Ruthless Sentence",
        }),
        SCRIPT_DROID_MASTER_PURPLE_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_DROID_MASTER_PURPLE_SML,
            polarity: AlignmentChoicePolarity::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            mask_bit: CHOICE_BIT_TELOS_DROID_MASTER_JUDGED,
            detail: "Undivided Conviction",
        }),
        SCRIPT_MERC_CMDR_DARK_MED => Some(AlignmentChoiceToast {
            script: SCRIPT_MERC_CMDR_DARK_MED,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_MEDIUM_POINTS as u8,
            mask_bit: CHOICE_BIT_TELOS_MERC_CMDR_JUDGED,
            detail: "Ruthless Sentence",
        }),
        SCRIPT_MERC_CMDR_DARK_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_MERC_CMDR_DARK_SML,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_SMALL_POINTS as u8,
            mask_bit: CHOICE_BIT_TELOS_MERC_CMDR_JUDGED,
            detail: "Cold Judgment",
        }),
        SCRIPT_MERC_CMDR_PURPLE_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_MERC_CMDR_PURPLE_SML,
            polarity: AlignmentChoicePolarity::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            mask_bit: CHOICE_BIT_TELOS_MERC_CMDR_JUDGED,
            detail: "Undivided Conviction",
        }),
        SCRIPT_DARK_JUDGMENT_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_DARK_JUDGMENT_SML,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_SMALL_POINTS as u8,
            mask_bit: 0,
            detail: "Cold Judgment",
        }),
        SCRIPT_DARK_JUDGMENT_MED => Some(AlignmentChoiceToast {
            script: SCRIPT_DARK_JUDGMENT_MED,
            polarity: AlignmentChoicePolarity::Dark,
            points: DARK_JUDGMENT_MEDIUM_POINTS as u8,
            mask_bit: 0,
            detail: "Ruthless Sentence",
        }),
        SCRIPT_PURPLE_CONVICTION_SML => Some(AlignmentChoiceToast {
            script: SCRIPT_PURPLE_CONVICTION_SML,
            polarity: AlignmentChoicePolarity::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            mask_bit: 0,
            detail: "Undivided Conviction",
        }),
        SCRIPT_PURPLE_CONVICTION_MED => Some(AlignmentChoiceToast {
            script: SCRIPT_PURPLE_CONVICTION_MED,
            polarity: AlignmentChoicePolarity::Purple,
            points: PURPLE_CONVICTION_MEDIUM_POINTS,
            mask_bit: 0,
            detail: "Sovereign Balance",
        }),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 1. Runtime Custom Dialogue Script Dispatcher (`pr_ac_*`)
// ---------------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn get_choice_mask(runner: &Runner) -> u8 {
    globals::get_value_number(&runner.server.globals, GLOBAL_ALIGN_CHOICE_MASK.as_bytes()).1
}

fn set_choice_mask_bit(runner: &mut Runner, bit: u8) {
    if bit == 0 {
        return;
    }
    ensure_number_global(runner, GLOBAL_ALIGN_CHOICE_MASK);
    let cur = get_choice_mask(runner);
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_ALIGN_CHOICE_MASK.as_bytes(),
        cur | bit,
    );
}

fn exile_pc_id(runner: &Runner) -> Option<u32> {
    runner
        .server
        .party
        .creatures
        .first()
        .copied()
        .or(runner.server.party.controlled)
}

fn shift_alignment_live(runner: &mut Runner, owner: u32, align_const: i32, amount: i32) {
    let Some(exile) = exile_pc_id(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    // quiet = 0 so vanilla AdjustAlignment fires both good/evil shift AND Status Summary / HUD toast events!
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(align_const),
            Value::Int(amount),
            Value::Int(0),
        ],
        owner,
    );
}

/// Dispatches Project Redemption alignment-choice custom dialogue scripts (`pr_ac_*`).
///
/// Mirrors `crate::undivided::run_custom_dialogue_script`: returns `Some(None)` when handled as
/// an action script, or `None` when `name` is unrelated so vanilla/other handlers continue.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    let toast = script_alignment_toast(name)?;
    let module = runner.server.module.name.to_ascii_lowercase();

    match toast.polarity {
        AlignmentChoicePolarity::Purple => {
            // Exact `undivided.rs` / `disturbances.rs` mechanism:
            // - Increments `PR_UNDIVIDED_PTS` (and balanced Light/Dark totals)
            // - Keeps the Exile's 0..=100 Light/Dark meter strictly unchanged
            // - Pushes `(SUMMARY_EVENT_UNDIVIDED, points)` -> renders unique Purple icon!
            award_undivided_alignment(runner, toast.points);
        }
        AlignmentChoicePolarity::Dark => {
            shift_alignment_live(runner, owner, ALIGN_DARK, i32::from(toast.points));
        }
        AlignmentChoicePolarity::Light => {
            shift_alignment_live(runner, owner, ALIGN_LIGHT, i32::from(toast.points));
        }
    }

    set_choice_mask_bit(runner, toast.mask_bit);

    println!(
        "alignment_choices: ran {} ({:?} +{}, mask_bit={:#x}, module={}, PR_UNDIVIDED_PTS={})",
        toast.script,
        toast.polarity,
        toast.points,
        toast.mask_bit,
        module,
        globals::get_value_number(&runner.server.globals, GLOBAL_UNDIVIDED_PTS.as_bytes()).1
    );
    Some(None)
}

// ---------------------------------------------------------------------------
// 2. DLG Node Builders & In-Memory Non-Destructive Patch Helpers
// ---------------------------------------------------------------------------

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

fn node_text_contains(node: &Node, needle: &str) -> bool {
    node.text.as_ref().is_some_and(|lt| {
        lt.strings
            .iter()
            .any(|(_, b)| String::from_utf8_lossy(b).contains(needle))
    })
}

fn dlg_has_reply_script(dlg: &Dlg, script: &str) -> bool {
    let target = res(script);
    dlg.replies.iter().any(|r| r.script == target)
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

fn append_entry_reply_link(dlg: &mut Dlg, entry_idx: usize, reply_idx: u32) {
    if let Some(entry) = dlg.entries.get_mut(entry_idx)
        && !entry.links.iter().any(|l| l.index == reply_idx)
    {
        entry.links.push(rlink(reply_idx));
        entry.link_count = entry.links.len() as u32;
    }
}

fn prepend_entry_reply_link(dlg: &mut Dlg, entry_idx: usize, reply_idx: u32) {
    if let Some(entry) = dlg.entries.get_mut(entry_idx)
        && !entry.links.iter().any(|l| l.index == reply_idx)
    {
        entry.links.insert(0, rlink(reply_idx));
        entry.link_count = entry.links.len() as u32;
    }
}

// ---------------------------------------------------------------------------
// 3. Master Runtime Patcher Dispatch (`kreia_vs`, `rodkill`, `233mrcd`, `233mrcc`)
// ---------------------------------------------------------------------------

/// Patches supported retail dialogues in-memory without mutating any game archive or file on disk.
///
/// Live-wired from `crate::dialogue::load`:
/// - `kreia_vs` (`711kor` Korriban Secret Tomb Kreia Illusion)
/// - `rodkill`  (`231tel` Telos Surface TSF Bounty Killers)
/// - `233mrcd`  (`233tel` Telos Surface Droid Master)
/// - `233mrcc`  (`233tel` Telos Surface Mercenary Commander)
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    match resref.to_ascii_lowercase().as_str() {
        "kreia_vs" => Some(patch_korriban_kreia_illusion_dlg(vanilla)),
        "rodkill" => Some(patch_telos_rodkill_dlg(vanilla)),
        "233mrcd" => Some(patch_telos_droid_master_dlg(vanilla)),
        "233mrcc" => Some(patch_telos_merc_commander_dlg(vanilla)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 4. Korriban Secret Tomb (`711kor` / `kreia_vs.dlg`) - "You are too dangerous to be left alive."
// ---------------------------------------------------------------------------

/// Patches retail `711kor/kreia_vs.dlg` in-memory to inject the iconic sovereign judgment reply
/// **`"You are too dangerous to be left alive."`** onto vision-Kreia's climax nodes (`E015`,
/// `E029`, `E030`):
/// - Awards **Purple (Undivided) points** via `pr_ac_kor_purp` (`+2 PR_UNDIVIDED_PTS`,
///   `SUMMARY_EVENT_UNDIVIDED`, zero Light/Dark meter drift, sets bit 0 of `PR_ALIGN_CHOICE_M`).
/// - Vision-Kreia drops her pitiful facade to deliver an authentic Chris Avellone-grade response
///   recognizing cold clarity beyond Jedi hypocrisy or Sith hatred.
/// - Chains cleanly into vanilla **`E031`** (`s1 = "a_evil_kreia"`), triggering the exact
///   retail illusion battle with zero cutscene/quest breakage!
pub fn patch_korriban_kreia_illusion_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    // Retail `kreia_vs.dlg` has 35 entries (`0..35`), with E015, E029, E030, and E031 (`a_evil_kreia`).
    if patched.entries.len() <= 31 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_KORRIBAN_KREIA_PURPLE)
        || patched
            .replies
            .iter()
            .any(|r| node_text_contains(r, KORRIBAN_TOO_DANGEROUS_LINE))
    {
        return patched;
    }

    // Reserve indices for:
    //   R_DANGEROUS -> E_KREIA_1 -> R_CONT_1 -> E_KREIA_2 -> R_CONT_2 -> E031 (`a_evil_kreia`)
    let e_kreia_1_idx = patched.entries.len() as u32;
    let e_kreia_2_idx = e_kreia_1_idx + 1;
    let r_cont_1_idx = patched.replies.len() as u32;
    let r_cont_2_idx = r_cont_1_idx + 1;

    let _ = push_reply(&mut patched, reply_node("", "", vec![rlink(e_kreia_2_idx)]));
    let _ = push_reply(&mut patched, reply_node("", "", vec![rlink(31)]));

    // Vision-Kreia's speaker tag in `kreia_vs.dlg` is `""` (she is the dialogue owner).
    let _ = push_entry(
        &mut patched,
        entry_node("", KORRIBAN_KREIA_REPLY_BEAT_1, "", vec![rlink(r_cont_1_idx)]),
    );
    let _ = push_entry(
        &mut patched,
        entry_node("", KORRIBAN_KREIA_REPLY_BEAT_2, "", vec![rlink(r_cont_2_idx)]),
    );

    let r_dangerous_idx = push_reply(
        &mut patched,
        reply_node(
            KORRIBAN_TOO_DANGEROUS_LINE,
            SCRIPT_KORRIBAN_KREIA_PURPLE,
            vec![rlink(e_kreia_1_idx)],
        ),
    );

    // Attach to all three climax confrontation nodes (`E015`, `E029`, `E030`).
    for entry_idx in [15usize, 29, 30] {
        append_entry_reply_link(&mut patched, entry_idx, r_dangerous_idx);
    }

    patched
}

// ---------------------------------------------------------------------------
// 5. `231tel/rodkill.dlg` - Escaped TSF Bounty Killers (Brutal Dark & Purple Options, Bit 1)
// ---------------------------------------------------------------------------

/// Augments `231tel/rodkill.dlg` with cold, ruthless, judgmental Dark Side and disciplined
/// Purple replies on `E000` (confronting the escaped killers) and `E007` (answering Bao-Dur),
/// converging cleanly back into vanilla `E002` / `E008` so `R015` (`a_rodkill`) ALWAYS executes!
pub fn patch_telos_rodkill_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() <= 8 || patched.replies.len() <= 15 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_RODKILL_DARK_MED)
        && dlg_has_reply_script(&patched, SCRIPT_RODKILL_PURPLE_SML)
    {
        return patched;
    }

    // 1. E000 Brutal Dark Side condemnation -> killer snarls -> silent link -> E002 (preserves Bao-Dur + a_rodkill)
    let r_ds_cont = push_reply(&mut patched, reply_node("", "", vec![rlink(2)]));
    let e_ds_resp = push_entry(
        &mut patched,
        entry_node(
            "",
            "Big talk for dead meat. Goto doesn't care how many pieces we scrape you into.",
            "",
            vec![rlink(r_ds_cont)],
        ),
    );
    let r_e0_dark = push_reply(
        &mut patched,
        reply_node(
            "You crawled out of a TSF holding cell only to crawl into my path. Vermin like you don't get a second trial -- only a sentence.",
            SCRIPT_RODKILL_DARK_MED,
            vec![rlink(e_ds_resp)],
        ),
    );

    // 2. E000 Purple conviction -> killer sneers -> silent link -> E002 -> Bao-Dur -> a_rodkill
    let r_purp_cont = push_reply(&mut patched, reply_node("", "", vec![rlink(2)]));
    let e_purp_resp = push_entry(
        &mut patched,
        entry_node(
            "",
            "Save the sermon, Jedi. You're worth more to us bleeding.",
            "",
            vec![rlink(r_purp_cont)],
        ),
    );
    let r_e0_purp = push_reply(
        &mut patched,
        reply_node(
            "You chose to hunt a Jedi for Exchange scraps. Remember that choice while you can still breathe.",
            SCRIPT_RODKILL_PURPLE_SML,
            vec![rlink(e_purp_resp)],
        ),
    );

    append_entry_reply_link(&mut patched, 0, r_e0_dark);
    append_entry_reply_link(&mut patched, 0, r_e0_purp);

    // 3. E007 (Bao-Dur: "Wait, bounty? Why is there a bounty on your head?") -> Cold Dark judgment -> E008
    let r_e7_dark = push_reply(
        &mut patched,
        reply_node(
            "Because parasites think credits buy impunity. Watch closely, Bao-Dur -- I'm about to correct their arithmetic.",
            SCRIPT_RODKILL_DARK_SML,
            vec![rlink(8)],
        ),
    );
    append_entry_reply_link(&mut patched, 7, r_e7_dark);

    patched
}

// ---------------------------------------------------------------------------
// 6. `233tel/233mrcd.dlg` - Telos Surface Droid Master (Brutal Dark & Purple Options, Bit 2)
// ---------------------------------------------------------------------------

/// Augments `233tel/233mrcd.dlg` (`E001`: `"Ah, but my droids will not fail me."`), turning a
/// passive pass-through line into a sharp player choice with brutal Dark Side condemnation and
/// disciplined Purple conviction (explicitly setting bit 2 `1 << 2` of `PR_ALIGN_CHOICE_M`)
/// while preserving `c_isfemale` gender routing (`E003`/`E002`) and `R002` (`a_mercdattack`)!
pub fn patch_telos_droid_master_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() < 4 || patched.replies.len() < 3 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_DROID_MASTER_DARK_MED) {
        return patched;
    }

    let attack_links = if !patched.replies[1].links.is_empty() {
        patched.replies[1].links.clone()
    } else {
        vec![link(3, "c_isfemale"), rlink(2)]
    };

    if let Some(r1) = patched.replies.get_mut(1) {
        r1.text = loc("[Draw your weapon and say nothing.]");
    }

    // 1. Brutal/Judgmental Dark Side reply -> Droid Master snaps -> E003[c_isfemale]/E002 -> R002 (`a_mercdattack`)
    let r_ds_cont = push_reply(&mut patched, reply_node("", "", attack_links.clone()));
    let e_ds_resp = push_entry(
        &mut patched,
        entry_node(
            "",
            "Arrogant wretch! You will choke on that pride when my warbots tear you apart!",
            "",
            vec![rlink(r_ds_cont)],
        ),
    );
    let r_ds = push_reply(
        &mut patched,
        reply_node(
            "Hiding behind turrets and hired steel because you have no spine of your own. I'll tear your machines to slag and make you watch before I finish you.",
            SCRIPT_DROID_MASTER_DARK_MED,
            vec![rlink(e_ds_resp)],
        ),
    );

    // 2. Disciplined Purple conviction reply -> Droid Master snarls -> E003/E002 -> R002 (`a_mercdattack`)
    let r_purp_cont = push_reply(&mut patched, reply_node("", "", attack_links));
    let e_purp_resp = push_entry(
        &mut patched,
        entry_node(
            "",
            "Words mean nothing against blaster fire! Let us see your philosophy stop armored plating!",
            "",
            vec![rlink(r_purp_cont)],
        ),
    );
    let r_purp = push_reply(
        &mut patched,
        reply_node(
            "Anyone who outsources their violence to machines forfeits both mercy and respect. Send them.",
            SCRIPT_DROID_MASTER_PURPLE_SML,
            vec![rlink(e_purp_resp)],
        ),
    );

    prepend_entry_reply_link(&mut patched, 1, r_purp);
    prepend_entry_reply_link(&mut patched, 1, r_ds);

    patched
}

// ---------------------------------------------------------------------------
// 7. `233tel/233mrcc.dlg` - Telos Surface Mercenary Commander (Brutal Dark & Purple Options, Bit 3)
// ---------------------------------------------------------------------------

/// Augments `233tel/233mrcc.dlg` (`E005` & `E009`) with ruthless Dark Side and Purple executioner
/// replies (explicitly setting bit 3 `1 << 3` of `PR_ALIGN_CHOICE_M`), converging cleanly onto
/// `E007` / `E008` (`"Attack!"`) -> `R009` (`a_mercattack`) so all 13 camp mercenaries ALWAYS engage!
pub fn patch_telos_merc_commander_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() <= 9 || patched.replies.len() <= 9 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_MERC_CMDR_DARK_MED)
        && dlg_has_reply_script(&patched, SCRIPT_MERC_CMDR_PURPLE_SML)
    {
        return patched;
    }

    // 1. E005 Brutal Dark Side reply -> Commander sneers -> E008 (`"Attack!"`) -> R009 (`a_mercattack`)
    let r_ds_cont = push_reply(&mut patched, reply_node("", "", vec![rlink(8)]));
    let e_ds_resp = push_entry(
        &mut patched,
        entry_node(
            "",
            "Big mouth for someone standing in our sights. We'll see how loud you preach once you're face-down in the ash.",
            "",
            vec![rlink(r_ds_cont)],
        ),
    );
    let r_e5_dark = push_reply(
        &mut patched,
        reply_node(
            "Falt bought himself a kennel of dogs and sent them to bark at a veteran of Malachor. I'm going to slaughter every man in this camp so Czerka learns what its credits actually buy.",
            SCRIPT_MERC_CMDR_DARK_MED,
            vec![rlink(e_ds_resp)],
        ),
    );

    // 2. E005 Purple sovereign conviction reply -> Commander challenges -> E008 -> R009 (`a_mercattack`)
    let r_purp_cont = push_reply(&mut patched, reply_node("", "", vec![rlink(8)]));
    let e_purp_resp = push_entry(
        &mut patched,
        entry_node(
            "",
            "Didn't ask for a trial, Jedi. You want past this ridge, you're bleeding for it.",
            "",
            vec![rlink(r_purp_cont)],
        ),
    );
    let r_e5_purp = push_reply(
        &mut patched,
        reply_node(
            "Take Czerka's credits and you share Czerka's guilt. I won't leave armed mercenaries behind me on a world they're paid to strangle.",
            SCRIPT_MERC_CMDR_PURPLE_SML,
            vec![rlink(e_purp_resp)],
        ),
    );

    append_entry_reply_link(&mut patched, 5, r_e5_dark);
    append_entry_reply_link(&mut patched, 5, r_e5_purp);

    // 3. E009 ("Falt hired me to keep everyone out...") -> Cold Dark Side ultimatum -> E007 -> E008 -> R009
    let r_e9_dark = push_reply(
        &mut patched,
        reply_node(
            "Then Falt signed your death warrant when he handed you the contract. Kneel, or die where you stand.",
            SCRIPT_MERC_CMDR_DARK_SML,
            vec![rlink(7)],
        ),
    );
    append_entry_reply_link(&mut patched, 9, r_e9_dark);

    patched
}

// ---------------------------------------------------------------------------
// 8. Non-Cartoonish Ruthless/Judgmental Literary Pillars (Pure ASCII)
// ---------------------------------------------------------------------------

/// Four non-cartoonish KOTOR II literary pillars guiding brutal/judgmental Dark Side & Purple options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JudgmentPillar {
    pub id: &'static str,
    pub polarity: AlignmentChoicePolarity,
    pub ethos: &'static str,
}

pub const RUTHLESS_JUDGMENT_PILLARS: &[JudgmentPillar] = &[
    JudgmentPillar {
        id: "contempt_for_parasites",
        polarity: AlignmentChoicePolarity::Dark,
        ethos: "Destroying corrupt opportunists (Czerka, Exchange, bounty scum) out of fierce disgust rather than altruism.",
    },
    JudgmentPillar {
        id: "harsh_judgment_of_weakness",
        polarity: AlignmentChoicePolarity::Dark,
        ethos: "Condemning passivity and misplaced mercy when it invites predators -- Kreia-adjacent severity pushed to domination.",
    },
    JudgmentPillar {
        id: "ruthless_pragmatism",
        polarity: AlignmentChoicePolarity::Dark,
        ethos: "Backing capable allies to secure real leverage, ships, and debts rather than burning every bridge.",
    },
    JudgmentPillar {
        id: "sovereign_conviction",
        polarity: AlignmentChoicePolarity::Purple,
        ethos: "Cold, unsentimental assessment of threat and consequence ('You are too dangerous to be left alive') without Jedi hypocrisy or Sith rage.",
    },
];

/// Convenience helper confirming the exact Purple `summary_events` wire contract used by this module.
pub const fn purple_summary_event_kind() -> u8 {
    SUMMARY_EVENT_UNDIVIDED
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::Thing;
    use crate::server::Server;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_world::ObjectId;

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

    fn synthetic_korriban_kreia_vs() -> Dlg {
        let mut entries: Vec<Node> = (0..35).map(|i| entry_node("", &format!("E{i}"), "", vec![])).collect();
        let mut replies: Vec<Node> = (0..57).map(|i| reply_node(&format!("R{i}"), "", vec![])).collect();
        entries[15] = entry_node("", "Your \"friends\" are all arrayed against me. Will you stand for this?", "", vec![rlink(46), rlink(42), rlink(28), rlink(27)]);
        entries[29] = entry_node("", "You of all people would judge me so? Am I not worthy of redemption?", "", vec![rlink(45), rlink(44), rlink(43)]);
        entries[30] = entry_node("", "I will be honest with you. I have fallen to the Dark Side. Does this change your decision?", "", vec![rlink(51), rlink(50), rlink(48), rlink(47)]);
        entries[31] = entry_node("", "{Kreia attacks player and other NPCs attack Kreia}", "a_evil_kreia", vec![rlink(49)]);
        replies[49] = reply_node("", "", vec![]);
        blank_dlg("kreia_vs", entries, replies)
    }

    fn synthetic_rodkill() -> Dlg {
        let mut entries: Vec<Node> = (0..12).map(|i| entry_node("", &format!("E{i}"), "", vec![])).collect();
        let mut replies: Vec<Node> = (0..16).map(|i| reply_node(&format!("R{i}"), "", vec![])).collect();
        entries[0] = entry_node("", "What luck! We did not expect to see you again.", "", vec![rlink(6), rlink(2), rlink(0)]);
        entries[7] = entry_node("BaoDur", "Wait, bounty? Why is there a bounty on your head?", "", vec![rlink(11), rlink(10), rlink(9)]);
        entries[11] = entry_node("", "That was the plan, anyways.", "", vec![rlink(15)]);
        replies[15] = reply_node("", "a_rodkill", vec![]);
        blank_dlg("rodkill", entries, replies)
    }

    fn synthetic_233mrcd() -> Dlg {
        let entries = vec![
            entry_node("", "The human is here! My turrets did not work!", "", vec![rlink(0)]),
            entry_node("", "Ah, but my droids will not fail me.", "", vec![rlink(1)]),
            entry_node("", "Destroy him, my warbots!", "", vec![rlink(2)]),
            entry_node("", "Destroy her, my warbots!", "", vec![rlink(2)]),
        ];
        let replies = vec![
            reply_node("", "", vec![rlink(1)]),
            reply_node("", "", vec![link(3, "c_isfemale"), rlink(2)]),
            reply_node("", "a_mercdattack", vec![]),
        ];
        blank_dlg("233mrcd", entries, replies)
    }

    fn synthetic_233mrcc() -> Dlg {
        let mut entries: Vec<Node> = (0..11).map(|i| entry_node("", &format!("E{i}"), "", vec![])).collect();
        let mut replies: Vec<Node> = (0..13).map(|i| reply_node(&format!("R{i}"), "", vec![])).collect();
        entries[5] = entry_node("", "Corrun Falt did say you were dangerous...", "", vec![rlink(10), rlink(7), rlink(6), rlink(5)]);
        entries[7] = entry_node("", "We'll see.", "", vec![rlink(8)]);
        entries[8] = entry_node("", "Attack!", "", vec![rlink(9)]);
        entries[9] = entry_node("", "Falt hired me to keep everyone out of the Restoration Zone...", "", vec![rlink(12), rlink(11), rlink(5)]);
        replies[9] = reply_node("", "a_mercattack", vec![]);
        blank_dlg("233mrcc", entries, replies)
    }

    fn test_runner_with_exile(module: &str, start_ge: u16) -> (Runner, u32) {
        let mut s = Server::blank_for_test();
        s.module.name = module.to_string();
        s.module.entry_area = module.to_string();
        let pc_id = ObjectId(0x8000_0000);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = start_ge;
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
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
    fn korriban_kreia_illusion_injects_too_dangerous_line_and_chains_to_a_evil_kreia() {
        let vanilla = synthetic_korriban_kreia_vs();
        let patched = patch_dialogue_if_needed("kreia_vs", &vanilla).expect("kreia_vs must patch");

        let r_idx = patched
            .replies
            .iter()
            .position(|r| node_text_contains(r, KORRIBAN_TOO_DANGEROUS_LINE))
            .expect("exact 'You are too dangerous to be left alive.' reply must exist");
        let reply = &patched.replies[r_idx];
        assert_eq!(reply.script, res(SCRIPT_KORRIBAN_KREIA_PURPLE));

        for ei in [15usize, 29, 30] {
            assert!(
                patched.entries[ei].links.iter().any(|l| l.index == r_idx as u32),
                "E{ei} must link to the 'too dangerous' reply"
            );
            assert_eq!(
                patched.entries[ei].links.len(),
                vanilla.entries[ei].links.len() + 1,
                "E{ei} must keep every vanilla reply"
            );
        }

        let e1 = reply.links[0].index as usize;
        assert!(node_text_contains(&patched.entries[e1], "cold measure of a threat"));
        let r1 = patched.entries[e1].links[0].index as usize;
        let e2 = patched.replies[r1].links[0].index as usize;
        assert!(node_text_contains(&patched.entries[e2], "hiding behind a code"));
        let r2 = patched.entries[e2].links[0].index as usize;
        let final_entry = patched.replies[r2].links[0].index as usize;
        assert_eq!(final_entry, 31, "must chain cleanly to vanilla E031");
        assert_eq!(patched.entries[31].script, res("a_evil_kreia"));

        let patched_twice = patch_korriban_kreia_illusion_dlg(&patched);
        assert_eq!(patched_twice.replies.len(), patched.replies.len());
        assert_eq!(patched_twice.entries.len(), patched.entries.len());
    }

    #[test]
    fn korriban_too_dangerous_script_awards_purple_points_and_queues_purple_summary_event() {
        let (mut runner, pc_id) = test_runner_with_exile("711kor", 50);
        runner.server.summary_events.clear();

        let handled = run_custom_dialogue_script(&mut runner, SCRIPT_KORRIBAN_KREIA_PURPLE, pc_id);
        assert_eq!(handled, Some(None));

        let und = globals::get_value_number(&runner.server.globals, GLOBAL_UNDIVIDED_PTS.as_bytes()).1;
        assert_eq!(und, KORRIBAN_KREIA_PURPLE_POINTS);
        assert_eq!(
            runner.server.summary_events,
            vec![(SUMMARY_EVENT_UNDIVIDED, u32::from(KORRIBAN_KREIA_PURPLE_POINTS))]
        );
        let ge = runner.server.area.as_ref().unwrap().creature(ObjectId(pc_id)).unwrap().data.stats.good_evil;
        assert_eq!(ge, 50, "Purple conviction choice must not drift Light/Dark alignment meter");
        assert!(crate::undivided::undivided_tier(&runner.server, pc_id) >= 1);
        assert_eq!(get_choice_mask(&runner), CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS);
    }

    #[test]
    fn telos_231_and_233_dialogues_inject_brutal_dark_and_purple_options_preserving_attack_scripts() {
        let rk = patch_dialogue_if_needed("rodkill", &synthetic_rodkill()).unwrap();
        assert_eq!(rk.replies[15].script, res("a_rodkill"), "R015 a_rodkill must remain intact");
        assert!(rk.entries[0].links.iter().any(|l| rk.replies[l.index as usize].script == res(SCRIPT_RODKILL_DARK_MED)));
        assert!(rk.entries[0].links.iter().any(|l| rk.replies[l.index as usize].script == res(SCRIPT_RODKILL_PURPLE_SML)));
        assert!(rk.entries[7].links.iter().any(|l| rk.replies[l.index as usize].script == res(SCRIPT_RODKILL_DARK_SML)));

        let md = patch_dialogue_if_needed("233mrcd", &synthetic_233mrcd()).unwrap();
        assert_eq!(md.replies[2].script, res("a_mercdattack"), "R002 a_mercdattack must remain intact");
        let ds_r = md.entries[1]
            .links
            .iter()
            .find(|l| md.replies[l.index as usize].script == res(SCRIPT_DROID_MASTER_DARK_MED))
            .expect("Droid Master E001 must offer brutal Dark Side option");
        assert!(
            md.entries[1]
                .links
                .iter()
                .any(|l| md.replies[l.index as usize].script == res(SCRIPT_DROID_MASTER_PURPLE_SML)),
            "Droid Master E001 must offer Purple conviction option"
        );
        let ds_entry = md.replies[ds_r.index as usize].links[0].index as usize;
        let ds_cont = md.entries[ds_entry].links[0].index as usize;
        assert_eq!(md.replies[ds_cont].links[0].active, res("c_isfemale"), "gender routing preserved");
        assert_eq!(md.replies[ds_cont].links[1].index, 2, "male attack entry preserved");

        let mc = patch_dialogue_if_needed("233mrcc", &synthetic_233mrcc()).unwrap();
        assert_eq!(mc.replies[9].script, res("a_mercattack"), "R009 a_mercattack must remain intact");
        assert!(mc.entries[5].links.iter().any(|l| mc.replies[l.index as usize].script == res(SCRIPT_MERC_CMDR_DARK_MED)));
        assert!(mc.entries[5].links.iter().any(|l| mc.replies[l.index as usize].script == res(SCRIPT_MERC_CMDR_PURPLE_SML)));
        assert!(mc.entries[9].links.iter().any(|l| mc.replies[l.index as usize].script == res(SCRIPT_MERC_CMDR_DARK_SML)));

        // Strictly does NOT patch 204tel dialogues (owned exclusively by torment_philosophy.rs)
        assert!(patch_dialogue_if_needed("204habat", &synthetic_rodkill()).is_none());
        assert!(patch_dialogue_if_needed("204moza", &synthetic_rodkill()).is_none());
    }

    #[test]
    fn all_four_choice_mask_bits_set_independently_including_233mrcd_bit2_and_233mrcc_bit3() {
        // Bit 0: Korriban Kreia Illusion (`711kor`)
        {
            let (mut r, pc) = test_runner_with_exile("711kor", 50);
            assert_eq!(run_custom_dialogue_script(&mut r, SCRIPT_KORRIBAN_KREIA_PURPLE, pc), Some(None));
            assert_eq!(get_choice_mask(&r), 1 << 0);
        }
        // Bit 1: 231tel `rodkill`
        for s in [SCRIPT_RODKILL_DARK_MED, SCRIPT_RODKILL_DARK_SML, SCRIPT_RODKILL_PURPLE_SML] {
            let (mut r, pc) = test_runner_with_exile("231tel", 50);
            assert_eq!(run_custom_dialogue_script(&mut r, s, pc), Some(None));
            assert_eq!(get_choice_mask(&r), 1 << 1, "script {s} must set ONLY bit 1");
        }
        // Bit 2: 233tel `233mrcd` (Droid Master) - MUST set bit 2, NEVER bit 3!
        for s in [SCRIPT_DROID_MASTER_DARK_MED, SCRIPT_DROID_MASTER_PURPLE_SML] {
            let (mut r, pc) = test_runner_with_exile("233tel", 50);
            assert_eq!(run_custom_dialogue_script(&mut r, s, pc), Some(None));
            assert_eq!(get_choice_mask(&r), 1 << 2, "script {s} in 233tel must set ONLY bit 2");
        }
        // Bit 3: 233tel `233mrcc` (Mercenary Commander) - MUST set bit 3, NEVER bit 2!
        for s in [SCRIPT_MERC_CMDR_DARK_MED, SCRIPT_MERC_CMDR_DARK_SML, SCRIPT_MERC_CMDR_PURPLE_SML] {
            let (mut r, pc) = test_runner_with_exile("233tel", 50);
            assert_eq!(run_custom_dialogue_script(&mut r, s, pc), Some(None));
            assert_eq!(get_choice_mask(&r), 1 << 3, "script {s} in 233tel must set ONLY bit 3");
        }
        // Cumulative run across all 4 scenes sets bits 0..=3 (`0x0F`) and leaves bit 4 (204tel) untouched!
        {
            let (mut r, pc) = test_runner_with_exile("233tel", 50);
            let _ = run_custom_dialogue_script(&mut r, SCRIPT_KORRIBAN_KREIA_PURPLE, pc);
            let _ = run_custom_dialogue_script(&mut r, SCRIPT_RODKILL_DARK_MED, pc);
            let _ = run_custom_dialogue_script(&mut r, SCRIPT_DROID_MASTER_DARK_MED, pc);
            let _ = run_custom_dialogue_script(&mut r, SCRIPT_MERC_CMDR_PURPLE_SML, pc);
            assert_eq!(get_choice_mask(&r), 0b0000_1111);
        }
        // Removed 204tel collision scripts must NOT be handled here
        {
            let (mut r, pc) = test_runner_with_exile("204tel", 50);
            assert_eq!(run_custom_dialogue_script(&mut r, "pr_ac_ith_ds", pc), None);
            assert_eq!(run_custom_dialogue_script(&mut r, "pr_ac_ith_purp", pc), None);
        }
    }

    #[test]
    fn dialogue_run_vm_dispatches_alignment_choices_live() {
        let (mut runner, pc_id) = test_runner_with_exile("711kor", 50);
        runner.server.summary_events.clear();
        let mut quiet = crate::script::Quiet;
        let ran = crate::dialogue::run_vm(&mut runner, &mut quiet, SCRIPT_KORRIBAN_KREIA_PURPLE.as_bytes(), pc_id);
        assert_eq!(ran, 1, "dialogue::run_vm must dispatch pr_ac_kor_purp live");
        assert_eq!(
            globals::get_value_number(&runner.server.globals, GLOBAL_UNDIVIDED_PTS.as_bytes()).1,
            KORRIBAN_KREIA_PURPLE_POINTS
        );
        assert_eq!(get_choice_mask(&runner), CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS);
    }

    #[test]
    fn source_file_and_all_injected_prose_are_100_percent_pure_ascii() {
        // Compile-time source scan guarantees zero non-ASCII bytes anywhere in alignment_choices.rs!
        assert!(
            include_str!("alignment_choices.rs").is_ascii(),
            "alignment_choices.rs must contain 0 non-ASCII bytes"
        );
        assert!(GLOBAL_ALIGN_CHOICE_MASK.len() <= 21);
        assert_eq!(purple_summary_event_kind(), 6);

        let all_scripts = [
            SCRIPT_KORRIBAN_KREIA_PURPLE,
            SCRIPT_RODKILL_DARK_MED,
            SCRIPT_RODKILL_DARK_SML,
            SCRIPT_RODKILL_PURPLE_SML,
            SCRIPT_DROID_MASTER_DARK_MED,
            SCRIPT_DROID_MASTER_PURPLE_SML,
            SCRIPT_MERC_CMDR_DARK_MED,
            SCRIPT_MERC_CMDR_DARK_SML,
            SCRIPT_MERC_CMDR_PURPLE_SML,
            SCRIPT_DARK_JUDGMENT_SML,
            SCRIPT_DARK_JUDGMENT_MED,
            SCRIPT_PURPLE_CONVICTION_SML,
            SCRIPT_PURPLE_CONVICTION_MED,
        ];
        for s in all_scripts {
            assert!(s.len() <= 16 && s.is_ascii(), "script {s} exceeds 16-byte ASCII ResRef limit");
            assert!(script_alignment_toast(s).is_some());
        }

        for (name, dlg) in [
            ("kreia_vs", patch_korriban_kreia_illusion_dlg(&synthetic_korriban_kreia_vs())),
            ("rodkill", patch_telos_rodkill_dlg(&synthetic_rodkill())),
            ("233mrcd", patch_telos_droid_master_dlg(&synthetic_233mrcd())),
            ("233mrcc", patch_telos_merc_commander_dlg(&synthetic_233mrcc())),
        ] {
            for (i, n) in dlg.entries.iter().enumerate() {
                if let Some(lt) = &n.text {
                    for (_, bytes) in &lt.strings {
                        let s = std::str::from_utf8(bytes).expect("valid utf8");
                        assert!(s.is_ascii() && !s.contains('*'), "{name} E{i} invalid: {s}");
                    }
                }
            }
            for (i, n) in dlg.replies.iter().enumerate() {
                if let Some(lt) = &n.text {
                    for (_, bytes) in &lt.strings {
                        let s = std::str::from_utf8(bytes).expect("valid utf8");
                        assert!(s.is_ascii() && !s.contains('*'), "{name} R{i} invalid: {s}");
                    }
                }
            }
        }
    }
}
