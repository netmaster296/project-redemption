//! Project Redemption — Korriban Illusion `"You are too dangerous to be left alive."` (Purple)
//! + Brutal / Judgmental Dark Side & Sovereign Purple Dialogue Augmentation System.
//!
//! ## Purpose
//! 1. **Korriban Secret Tomb (`711kor` / `kreia_vs.dlg`) — Sovereign Conviction Line:**
//!    Injects the player reply **`"You are too dangerous to be left alive."`** into vision-Kreia's
//!    confrontation (`E015`, `E029`, `E030`), answered by Kreia dropping her pitiful mask in icy
//!    acknowledgment of cold consequence without Jedi hypocrisy or Sith hatred, then chaining
//!    cleanly into vanilla `E031` (`a_evil_kreia`) while awarding genuine **Purple (Undivided)**
//!    points (`PR_UNDIVIDED_PTS += 2` + `SUMMARY_EVENT_UNDIVIDED`, zero Light/Dark meter drift).
//! 2. **Telos Surface (`231tel` / `233tel`) — Brutal & Judgmental Dark Side / Purple Agency:**
//!    Augments `rodkill.dlg` (`231tel`), `233mrcd.dlg` (`233tel`), and `233mrcc.dlg` (`233tel`)
//!    with cold, merciless, judgmental Dark Side (Red) and disciplined executioner Purple options
//!    while strictly preserving every vanilla combat/quest trigger (`a_rodkill`, `a_mercdattack`,
//!    `a_mercattack`, `c_isfemale`).
//! 3. **Ithorian-Allied Ruthless/Judgmental Dark Side Choice Definitions (`204tel` Deferred Data):**
//!    Provides strongly-typed, zero-file-touch choice specifications for `204habat.dlg` and
//!    `204moza.dlg` (ready for post-Citadel-commit hookup) so a Dark Side Exile aiding the
//!    Ithorians out of cold contempt for Czerka's parasites or harsh judgment of Telos's weakness
//!    earns authentic Dark Side (Red) or Purple points instead of being nudged into Light Side
//!    neutrality.
//!
//! ## Clean 3-Line Integration Hooks (For Integrator — Zero Dirty Edits to `engine/sim/src/*`)
//! 1. `engine/render/src/lib.rs`:
//!    `pub mod alignment_choices;`
//! 2. `engine/sim/src/dialogue.rs` (`load_dlg`, right next to `patch_visas_meditation_dlg`):
//!    `if let Some(patched) = tsl_render::alignment_choices::patch_dialogue_if_needed(&key, &d) { return Some(patched); }`
//! 3. `engine/sim/src/dialogue.rs` (`run_custom_dialogue_script` chain, right next to `undivided`):
//!    `.or_else(|| tsl_render::alignment_choices::run_custom_dialogue_script(runner, &name, object))`
//!    (or move/re-export into `tsl-sim` if keeping `tsl-sim` strictly below `tsl-render` in the
//!    crate DAG — every function here takes only `tsl_dialogue::model::Dlg` and
//!    `tsl_sim::script::Runner`, so relocating or wiring from the runtime host is a 3-line swap!).

use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node, Res, res_from_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;

use crate::feedback::AlignmentGainKind;
use tsl_sim::disturbances::{ALIGN_DARK, ALIGN_LIGHT, SUMMARY_EVENT_UNDIVIDED, award_undivided_alignment};
use tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS;
use tsl_sim::script::Runner;

/// Persistent bitmask (`<= 21` ASCII bytes) recording landmark ruthless/conviction dialogue choices.
/// - bit 0 (`0x01`): Korriban Secret Tomb (`711kor`) — judged vision-Kreia `"You are too dangerous to be left alive."`
/// - bit 1 (`0x02`): `231tel` (`rodkill`) — passed brutal sentence on the TSF bounty killers
/// - bit 2 (`0x04`): `233tel` (`233mrcd`) — condemned the Droid Master's cowardly dependence on machines
/// - bit 3 (`0x08`): `233tel` (`233mrcc`) — condemned the Mercenary Commander as Czerka's hired vermin
/// - bit 4 (`0x10`): `204tel` (`204habat` / `204moza`) — aided Ithorians via ruthless Dark/Purple pragmatism
pub const GLOBAL_ALIGN_CHOICE_MASK: &str = "PR_ALIGN_CHOICE_M";

pub const CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS: u8 = 1 << 0;
pub const CHOICE_BIT_TELOS_RODKILL_JUDGED: u8 = 1 << 1;
pub const CHOICE_BIT_TELOS_DROID_MASTER_JUDGED: u8 = 1 << 2;
pub const CHOICE_BIT_TELOS_MERC_CMDR_JUDGED: u8 = 1 << 3;
pub const CHOICE_BIT_TELOS_ITHORIAN_PRAGMATIC: u8 = 1 << 4;

// Custom dialogue action script resrefs (strictly <= 16 ASCII bytes).
pub const SCRIPT_KORRIBAN_KREIA_PURPLE: &str = "pr_ac_kor_purp";
pub const SCRIPT_DARK_JUDGMENT_SML: &str = "pr_ac_dark_sml";
pub const SCRIPT_DARK_JUDGMENT_MED: &str = "pr_ac_dark_med";
pub const SCRIPT_PURPLE_CONVICTION_SML: &str = "pr_ac_purp_sml";
pub const SCRIPT_PURPLE_CONVICTION_MED: &str = "pr_ac_purp_med";
pub const SCRIPT_ITHORIAN_RUTHLESS_DS: &str = "pr_ac_ith_ds";
pub const SCRIPT_ITHORIAN_PRAGMATIC_PURPLE: &str = "pr_ac_ith_purp";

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
pub const ITHORIAN_RUTHLESS_DARK_POINTS: i32 = 8;
pub const PURPLE_CONVICTION_SMALL_POINTS: u8 = 1;
pub const PURPLE_CONVICTION_MEDIUM_POINTS: u8 = 2;

/// Semantic outcome descriptor for UI/telemetry inspection of an alignment dialogue script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptAlignmentSpec {
    pub script: &'static str,
    pub polarity: AlignmentGainKind,
    pub points: u8,
    pub mask_bit: u8,
    pub toast_detail: &'static str,
}

/// Lookup table mapping every custom alignment choice script to its HUD icon polarity & magnitude.
pub fn script_alignment_spec(script: &str) -> Option<ScriptAlignmentSpec> {
    match script.to_ascii_lowercase().as_str() {
        SCRIPT_KORRIBAN_KREIA_PURPLE => Some(ScriptAlignmentSpec {
            script: SCRIPT_KORRIBAN_KREIA_PURPLE,
            polarity: AlignmentGainKind::Purple,
            points: KORRIBAN_KREIA_PURPLE_POINTS,
            mask_bit: CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS,
            toast_detail: "Sovereign Judgment",
        }),
        SCRIPT_DARK_JUDGMENT_SML => Some(ScriptAlignmentSpec {
            script: SCRIPT_DARK_JUDGMENT_SML,
            polarity: AlignmentGainKind::Dark,
            points: DARK_JUDGMENT_SMALL_POINTS as u8,
            mask_bit: 0,
            toast_detail: "Cold Judgment",
        }),
        SCRIPT_DARK_JUDGMENT_MED => Some(ScriptAlignmentSpec {
            script: SCRIPT_DARK_JUDGMENT_MED,
            polarity: AlignmentGainKind::Dark,
            points: DARK_JUDGMENT_MEDIUM_POINTS as u8,
            mask_bit: 0,
            toast_detail: "Ruthless Sentence",
        }),
        SCRIPT_PURPLE_CONVICTION_SML => Some(ScriptAlignmentSpec {
            script: SCRIPT_PURPLE_CONVICTION_SML,
            polarity: AlignmentGainKind::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            mask_bit: 0,
            toast_detail: "Undivided Conviction",
        }),
        SCRIPT_PURPLE_CONVICTION_MED => Some(ScriptAlignmentSpec {
            script: SCRIPT_PURPLE_CONVICTION_MED,
            polarity: AlignmentGainKind::Purple,
            points: PURPLE_CONVICTION_MEDIUM_POINTS,
            mask_bit: 0,
            toast_detail: "Sovereign Balance",
        }),
        SCRIPT_ITHORIAN_RUTHLESS_DS => Some(ScriptAlignmentSpec {
            script: SCRIPT_ITHORIAN_RUTHLESS_DS,
            polarity: AlignmentGainKind::Dark,
            points: ITHORIAN_RUTHLESS_DARK_POINTS as u8,
            mask_bit: CHOICE_BIT_TELOS_ITHORIAN_PRAGMATIC,
            toast_detail: "Ruthless Pragmatism",
        }),
        SCRIPT_ITHORIAN_PRAGMATIC_PURPLE => Some(ScriptAlignmentSpec {
            script: SCRIPT_ITHORIAN_PRAGMATIC_PURPLE,
            polarity: AlignmentGainKind::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            mask_bit: CHOICE_BIT_TELOS_ITHORIAN_PRAGMATIC,
            toast_detail: "Disciplined Resolve",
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
/// Mirrors `tsl_sim::undivided::run_custom_dialogue_script`: returns `Some(None)` when handled
/// as an action script, or `None` when `name` is unrelated so vanilla/other handlers continue.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    let spec = script_alignment_spec(name)?;
    let module = runner.server.module.name.to_ascii_lowercase();

    match spec.polarity {
        AlignmentGainKind::Purple => {
            // Exact `undivided.rs` / `disturbances.rs` mechanism:
            // - Increments `PR_UNDIVIDED_PTS` (and balanced Light/Dark totals)
            // - Keeps the Exile's 0..=100 Light/Dark meter strictly unchanged
            // - Pushes `(SUMMARY_EVENT_UNDIVIDED, points)` -> renders unique Purple icon!
            award_undivided_alignment(runner, spec.points);
        }
        AlignmentGainKind::Dark => {
            shift_alignment_live(runner, owner, ALIGN_DARK, i32::from(spec.points));
        }
        AlignmentGainKind::Light => {
            shift_alignment_live(runner, owner, ALIGN_LIGHT, i32::from(spec.points));
        }
    }

    let mut bit = spec.mask_bit;
    if bit == 0 {
        bit = match module.as_str() {
            "231tel" => CHOICE_BIT_TELOS_RODKILL_JUDGED,
            "233tel" => CHOICE_BIT_TELOS_MERC_CMDR_JUDGED,
            "204tel" => CHOICE_BIT_TELOS_ITHORIAN_PRAGMATIC,
            "711kor" => CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS,
            _ => 0,
        };
    }
    set_choice_mask_bit(runner, bit);

    println!(
        "alignment_choices: ran {} ({:?} +{}, module={}, PR_UNDIVIDED_PTS={})",
        spec.script,
        spec.polarity,
        spec.points,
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
/// Supported resrefs:
/// - `kreia_vs` (`711kor` Korriban Secret Tomb Kreia Illusion)
/// - `rodkill`  (`231tel` Telos Surface TSF Bounty Killers)
/// - `233mrcd`  (`233tel` Telos Surface Droid Master)
/// - `233mrcc`  (`233tel` Telos Surface Mercenary Commander)
///
/// Note: `204habat` / `204moza` (`204tel` Ithorian Citadel) remain strictly deferred in
/// [`ITHORIAN_DARK_PRAGMATISM_HOOKS`] until post-Citadel-drop integration; callers can opt in
/// via [`patch_ithorian_dialogue_deferred`] once `204tel` lands cleanly.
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
// 4. Korriban Secret Tomb (`711kor` / `kreia_vs.dlg`) — "You are too dangerous to be left alive."
// ---------------------------------------------------------------------------

/// Patches retail `711kor/kreia_vs.dlg` in-memory to inject the iconic sovereign judgment reply
/// **`"You are too dangerous to be left alive."`** onto vision-Kreia's climax nodes (`E015`,
/// `E029`, `E030`):
/// - Awards **Purple (Undivided) points** via `pr_ac_kor_purp` (`+2 PR_UNDIVIDED_PTS`,
///   `SUMMARY_EVENT_UNDIVIDED`, zero Light/Dark meter drift).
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
    // Idempotent guard: never inject twice if already patched.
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

    // Silent continuation replies bridging the two vision-Kreia beats cleanly into E031 (`a_evil_kreia`).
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

    // The iconic Purple-conviction player reply!
    let r_dangerous_idx = push_reply(
        &mut patched,
        reply_node(
            KORRIBAN_TOO_DANGEROUS_LINE,
            SCRIPT_KORRIBAN_KREIA_PURPLE,
            vec![rlink(e_kreia_1_idx)],
        ),
    );

    // Attach to all three climax confrontation nodes:
    // - E015: "Your 'friends' are all arrayed against me. Will you stand for this?"
    // - E029: "You of all people would judge me so? Am I not worthy of redemption?"
    // - E030: "I will be honest with you. I have fallen to the Dark Side. Does this change your decision?"
    for entry_idx in [15usize, 29, 30] {
        append_entry_reply_link(&mut patched, entry_idx, r_dangerous_idx);
    }

    patched
}

// ---------------------------------------------------------------------------
// 5. `231tel/rodkill.dlg` — Escaped TSF Bounty Killers (Brutal Dark & Purple Options)
// ---------------------------------------------------------------------------

/// Augments `231tel/rodkill.dlg` with cold, ruthless, judgmental Dark Side and disciplined
/// Purple replies on `E000` (confronting the escaped killers) and `E007` (answering Bao-Dur),
/// converging cleanly back into vanilla `E002` / `E008` so `R015` (`a_rodkill`) ALWAYS executes!
pub fn patch_telos_rodkill_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() <= 8 || patched.replies.len() <= 15 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_DARK_JUDGMENT_MED)
        && dlg_has_reply_script(&patched, SCRIPT_PURPLE_CONVICTION_SML)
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
            SCRIPT_DARK_JUDGMENT_MED,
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
            SCRIPT_PURPLE_CONVICTION_SML,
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
            SCRIPT_DARK_JUDGMENT_SML,
            vec![rlink(8)],
        ),
    );
    append_entry_reply_link(&mut patched, 7, r_e7_dark);

    patched
}

// ---------------------------------------------------------------------------
// 6. `233tel/233mrcd.dlg` — Telos Surface Droid Master (Brutal Dark & Purple Options)
// ---------------------------------------------------------------------------

/// Augments `233tel/233mrcd.dlg` (`E001`: `"Ah, but my droids will not fail me."`), turning a
/// passive pass-through line into a sharp player choice with brutal Dark Side condemnation and
/// disciplined Purple conviction while preserving `c_isfemale` gender routing (`E003`/`E002`)
/// and `R002` (`a_mercdattack`)!
pub fn patch_telos_droid_master_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() < 4 || patched.replies.len() < 3 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_DARK_JUDGMENT_MED) {
        return patched;
    }

    // Preserve exact retail gender-conditional links from R001 (`[(3, "c_isfemale"), (2, "")]`).
    let attack_links = if !patched.replies[1].links.is_empty() {
        patched.replies[1].links.clone()
    } else {
        vec![link(3, "c_isfemale"), rlink(2)]
    };

    // Upgrade silent R001 into an explicit player action option so players choosing the classic
    // taciturn path still see a clean choice alongside the brutal/judgmental replies.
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
            SCRIPT_DARK_JUDGMENT_MED,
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
            SCRIPT_PURPLE_CONVICTION_SML,
            vec![rlink(e_purp_resp)],
        ),
    );

    // Put the two strong alignment choices cleanly above the silent fallback on E001.
    prepend_entry_reply_link(&mut patched, 1, r_purp);
    prepend_entry_reply_link(&mut patched, 1, r_ds);

    patched
}

// ---------------------------------------------------------------------------
// 7. `233tel/233mrcc.dlg` — Telos Surface Mercenary Commander (Brutal Dark & Purple Options)
// ---------------------------------------------------------------------------

/// Augments `233tel/233mrcc.dlg` (`E005` & `E009`) with ruthless Dark Side and Purple executioner
/// replies, converging cleanly onto `E007` / `E008` (`"Attack!"`) -> `R009` (`a_mercattack`) so
/// all 13 camp mercenaries ALWAYS engage cleanly!
pub fn patch_telos_merc_commander_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() <= 9 || patched.replies.len() <= 9 {
        return patched;
    }
    if dlg_has_reply_script(&patched, SCRIPT_DARK_JUDGMENT_MED)
        && dlg_has_reply_script(&patched, SCRIPT_PURPLE_CONVICTION_SML)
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
            SCRIPT_DARK_JUDGMENT_MED,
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
            SCRIPT_PURPLE_CONVICTION_SML,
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
            SCRIPT_DARK_JUDGMENT_SML,
            vec![rlink(7)],
        ),
    );
    append_entry_reply_link(&mut patched, 9, r_e9_dark);

    patched
}

// ---------------------------------------------------------------------------
// 8. Data-Driven Ithorian-Allied Ruthless/Judgmental Dark Side & Purple Hooks (`204tel` Deferred)
// ---------------------------------------------------------------------------

/// One data-driven reply injection ready to apply to a dialogue node once its module is unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeferredReplySpec {
    pub player_line: &'static str,
    pub npc_reaction: Option<&'static str>,
    pub npc_speaker: &'static str,
    pub action_script: &'static str,
    pub polarity: AlignmentGainKind,
    pub points: u8,
    pub continue_entry_idx: u32,
    pub rationale: &'static str,
}

/// Deferred hook targeting a specific dialogue resref and entry index (never touches files on disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeferredDialogueHook {
    pub module: &'static str,
    pub dlg_resref: &'static str,
    pub target_entry_idx: usize,
    pub reply: DeferredReplySpec,
}

/// Data-driven **Ithorian-Allied Ruthless/Judgmental Dark Side & Purple** hooks for `204tel`
/// (`204habat.dlg` & `204moza.dlg`), ready for post-Citadel-commit wiring without editing any
/// `204tel` files in this worktree.
///
/// Solves the vanilla Telos alignment trap where helping the Ithorians automatically drags a Dark
/// Side Exile into Light Side neutrality unless they act like a petty extortionist or betray them.
pub const ITHORIAN_DARK_PRAGMATISM_HOOKS: &[DeferredDialogueHook] = &[
    // 1. Chodo Habat E079 (after shedding Exchange blood; vanilla fires `a_give_quest_ls` with only polite/greedy replies)
    DeferredDialogueHook {
        module: "204tel",
        dlg_resref: "204habat",
        target_entry_idx: 79,
        reply: DeferredReplySpec {
            player_line: "Blood was spilled because passive weaklings invite predators, Chodo. Keep your pity -- I tear down Czerka and the Exchange because parasites disgust me, not for your blessing. Tell me what remains.",
            npc_reaction: Some(
                "Your anger cuts deep, Exile... yet I cannot deny that Czerka's ruthlessness answers only to strength. Listen closely, then, to what still threatens Telos.",
            ),
            npc_speaker: "",
            action_script: SCRIPT_ITHORIAN_RUTHLESS_DS,
            polarity: AlignmentGainKind::Dark,
            points: ITHORIAN_RUTHLESS_DARK_POINTS as u8,
            continue_entry_idx: 82,
            rationale: "Allows a Dark Side Exile to keep aiding the Ithorians out of cold contempt for parasites & harsh judgment of weakness, earning +8 Dark Side points instead of forced Light neutrality.",
        },
    },
    // 2. Chodo Habat E079 — Purple Sovereign Conviction alternative (disciplined realism, zero LS/DS tilt)
    DeferredDialogueHook {
        module: "204tel",
        dlg_resref: "204habat",
        target_entry_idx: 79,
        reply: DeferredReplySpec {
            player_line: "They drew weapons and paid the price. Sentiment will not restore a dead world, Chodo -- discipline will. Tell me what remains.",
            npc_reaction: Some(
                "A hard truth, spoken without malice. Perhaps Telos does need a steadier hand than ours to endure what comes next.",
            ),
            npc_speaker: "",
            action_script: SCRIPT_ITHORIAN_PRAGMATIC_PURPLE,
            polarity: AlignmentGainKind::Purple,
            points: PURPLE_CONVICTION_SMALL_POINTS,
            continue_entry_idx: 82,
            rationale: "Gives Undivided/Purple players a clear-eyed, unsentimental conviction line while advancing the Ithorian restoration arc cleanly to E082.",
        },
    },
    // 3. Chodo Habat E080 (negotiating the final Ithorian task & surface shuttle without pettiness)
    DeferredDialogueHook {
        module: "204tel",
        dlg_resref: "204habat",
        target_entry_idx: 80,
        reply: DeferredReplySpec {
            player_line: "I'm not rebuilding Telos for your herd's conscience. Czerka is incompetent rot, and a planet rebuilt under your debt owes its spine to me. Name the final task.",
            npc_reaction: Some(
                "You speak like a conqueror, yet your blade still shields our work. So be it -- hear what must be done.",
            ),
            npc_speaker: "",
            action_script: SCRIPT_ITHORIAN_RUTHLESS_DS,
            polarity: AlignmentGainKind::Dark,
            points: ITHORIAN_RUTHLESS_DARK_POINTS as u8,
            continue_entry_idx: 82,
            rationale: "Ruthless imperial pragmatism: backs the competent faction (Ithorians) for genuine Dark Side power/leverage rather than petty credit begging.",
        },
    },
    // 4. Moza E000 (condemning Ithorian passivity toward Czerka mercenaries while stepping in to crush them)
    DeferredDialogueHook {
        module: "204tel",
        dlg_resref: "204moza",
        target_entry_idx: 0,
        reply: DeferredReplySpec {
            player_line: "Your mercy toward Czerka's hired vermin is what keeps them circling your doors. Stop pleading with parasites and let someone who knows how to finish a war handle them.",
            npc_reaction: Some(
                "I... I cannot approve of hatred, Exile, yet I fear our patience has nearly cost us everything. Speak with Chodo -- he will not turn away your aid.",
            ),
            npc_speaker: "",
            action_script: SCRIPT_ITHORIAN_RUTHLESS_DS,
            polarity: AlignmentGainKind::Dark,
            points: ITHORIAN_RUTHLESS_DARK_POINTS as u8,
            // Terminate cleanly after Moza's reply (`u32::MAX` -> empty links; avoids retail E001 non-sequitur).
            continue_entry_idx: u32::MAX,
            rationale: "Judgmental Dark Side stance with Moza that condemns softness without betraying or abandoning the Ithorian alliance.",
        },
    },
];

/// Four non-cartoonish KOTOR II literary pillars guiding brutal/judgmental Dark Side & Purple options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JudgmentPillar {
    pub id: &'static str,
    pub polarity: AlignmentGainKind,
    pub ethos: &'static str,
}

pub const RUTHLESS_JUDGMENT_PILLARS: &[JudgmentPillar] = &[
    JudgmentPillar {
        id: "contempt_for_parasites",
        polarity: AlignmentGainKind::Dark,
        ethos: "Destroying corrupt opportunists (Czerka, Exchange, bounty scum) out of fierce disgust rather than altruism.",
    },
    JudgmentPillar {
        id: "harsh_judgment_of_weakness",
        polarity: AlignmentGainKind::Dark,
        ethos: "Condemning passivity and misplaced mercy when it invites predators — Kreia-adjacent severity pushed to domination.",
    },
    JudgmentPillar {
        id: "ruthless_pragmatism",
        polarity: AlignmentGainKind::Dark,
        ethos: "Backing capable allies (like the Ithorians) to secure real leverage, ships, and debts rather than burning every bridge.",
    },
    JudgmentPillar {
        id: "sovereign_conviction",
        polarity: AlignmentGainKind::Purple,
        ethos: "Cold, unsentimental assessment of threat and consequence ('You are too dangerous to be left alive') without Jedi hypocrisy or Sith rage.",
    },
];

/// Pure in-memory applier for deferred hooks (e.g. [`ITHORIAN_DARK_PRAGMATISM_HOOKS`]) once
/// post-Citadel-commit integration activates `204habat` / `204moza`.
pub fn apply_deferred_hooks(resref: &str, vanilla: &Dlg, hooks: &[DeferredDialogueHook]) -> Dlg {
    let mut patched = vanilla.clone();
    let low = resref.to_ascii_lowercase();
    for hook in hooks {
        if !hook.dlg_resref.eq_ignore_ascii_case(&low) {
            continue;
        }
        if hook.target_entry_idx >= patched.entries.len() {
            continue;
        }
        if patched
            .replies
            .iter()
            .any(|r| node_text_contains(r, hook.reply.player_line))
        {
            continue;
        }
        let next_links = if (hook.reply.continue_entry_idx as usize) < patched.entries.len() {
            vec![rlink(hook.reply.continue_entry_idx)]
        } else {
            Vec::new()
        };
        let reply_links = if let Some(npc_text) = hook.reply.npc_reaction {
            let cont_reply = push_reply(&mut patched, reply_node("", "", next_links));
            let npc_entry = push_entry(
                &mut patched,
                entry_node(hook.reply.npc_speaker, npc_text, "", vec![rlink(cont_reply)]),
            );
            vec![rlink(npc_entry)]
        } else {
            next_links
        };
        let r_idx = push_reply(
            &mut patched,
            reply_node(hook.reply.player_line, hook.reply.action_script, reply_links),
        );
        append_entry_reply_link(&mut patched, hook.target_entry_idx, r_idx);
    }
    patched
}

/// Convenience helper confirming the exact Purple `summary_events` wire contract used by this module.
pub const fn purple_summary_event_kind() -> u8 {
    SUMMARY_EVENT_UNDIVIDED
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_sim::area::Thing;
    use tsl_sim::server::Server;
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
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(tsl_sim::area::Creature {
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

        // Locate the injected player reply
        let r_idx = patched
            .replies
            .iter()
            .position(|r| node_text_contains(r, KORRIBAN_TOO_DANGEROUS_LINE))
            .expect("exact 'You are too dangerous to be left alive.' reply must exist");
        let reply = &patched.replies[r_idx];
        assert_eq!(reply.script, res(SCRIPT_KORRIBAN_KREIA_PURPLE));

        // Must be linked from E015, E029, AND E030 while keeping all vanilla replies intact
        for ei in [15usize, 29, 30] {
            assert!(
                patched.entries[ei].links.iter().any(|l| l.index == r_idx as u32),
                "E{ei} must link to the 'too dangerous' reply"
            );
            assert!(
                patched.entries[ei].links.len() == vanilla.entries[ei].links.len() + 1,
                "E{ei} must keep every vanilla reply"
            );
        }

        // Trace the full chain: R_DANGEROUS -> E_KREIA_1 -> R_CONT_1 -> E_KREIA_2 -> R_CONT_2 -> E031 (`a_evil_kreia`)
        let e1 = reply.links[0].index as usize;
        assert!(node_text_contains(&patched.entries[e1], "cold measure of a threat"));
        let r1 = patched.entries[e1].links[0].index as usize;
        let e2 = patched.replies[r1].links[0].index as usize;
        assert!(node_text_contains(&patched.entries[e2], "hiding behind a code"));
        let r2 = patched.entries[e2].links[0].index as usize;
        let final_entry = patched.replies[r2].links[0].index as usize;
        assert_eq!(final_entry, 31, "must chain cleanly to vanilla E031");
        assert_eq!(patched.entries[31].script, res("a_evil_kreia"));

        // Must be strictly idempotent if called twice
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

        // Must award Purple (Undivided) points (+2) and queue SUMMARY_EVENT_UNDIVIDED (6)
        let und = globals::get_value_number(&runner.server.globals, GLOBAL_UNDIVIDED_PTS.as_bytes()).1;
        assert_eq!(und, KORRIBAN_KREIA_PURPLE_POINTS);
        assert_eq!(
            runner.server.summary_events,
            vec![(SUMMARY_EVENT_UNDIVIDED, u32::from(KORRIBAN_KREIA_PURPLE_POINTS))]
        );
        // Must NOT shift the 0..=100 Light/Dark meter!
        let ge = runner.server.area.as_ref().unwrap().creature(ObjectId(pc_id)).unwrap().data.stats.good_evil;
        assert_eq!(ge, 50, "Purple conviction choice must not drift Light/Dark alignment meter");
        // Must activate Undivided Tier 1+ immediately
        assert!(tsl_sim::undivided::undivided_tier(&runner.server, pc_id) >= 1);
        // Must set the persistent Korriban judgment bit
        assert_ne!(get_choice_mask(&runner) & CHOICE_BIT_KORRIBAN_KREIA_DANGEROUS, 0);
    }

    #[test]
    fn telos_231_and_233_dialogues_inject_brutal_dark_and_purple_options_preserving_attack_scripts() {
        // 1. 231tel/rodkill.dlg
        let rk = patch_dialogue_if_needed("rodkill", &synthetic_rodkill()).unwrap();
        assert_eq!(rk.replies[15].script, res("a_rodkill"), "R015 a_rodkill must remain intact");
        assert!(rk.entries[0].links.iter().any(|l| rk.replies[l.index as usize].script == res(SCRIPT_DARK_JUDGMENT_MED)));
        assert!(rk.entries[0].links.iter().any(|l| rk.replies[l.index as usize].script == res(SCRIPT_PURPLE_CONVICTION_SML)));
        assert!(rk.entries[7].links.iter().any(|l| rk.replies[l.index as usize].script == res(SCRIPT_DARK_JUDGMENT_SML)));

        // 2. 233tel/233mrcd.dlg
        let md = patch_dialogue_if_needed("233mrcd", &synthetic_233mrcd()).unwrap();
        assert_eq!(md.replies[2].script, res("a_mercdattack"), "R002 a_mercdattack must remain intact");
        let ds_r = md.entries[1]
            .links
            .iter()
            .find(|l| md.replies[l.index as usize].script == res(SCRIPT_DARK_JUDGMENT_MED))
            .expect("Droid Master E001 must offer brutal Dark Side option");
        let ds_entry = md.replies[ds_r.index as usize].links[0].index as usize;
        let ds_cont = md.entries[ds_entry].links[0].index as usize;
        assert_eq!(md.replies[ds_cont].links[0].active, res("c_isfemale"), "gender routing preserved");
        assert_eq!(md.replies[ds_cont].links[1].index, 2, "male attack entry preserved");

        // 3. 233tel/233mrcc.dlg
        let mc = patch_dialogue_if_needed("233mrcc", &synthetic_233mrcc()).unwrap();
        assert_eq!(mc.replies[9].script, res("a_mercattack"), "R009 a_mercattack must remain intact");
        assert!(mc.entries[5].links.iter().any(|l| mc.replies[l.index as usize].script == res(SCRIPT_DARK_JUDGMENT_MED)));
        assert!(mc.entries[5].links.iter().any(|l| mc.replies[l.index as usize].script == res(SCRIPT_PURPLE_CONVICTION_SML)));
        assert!(mc.entries[9].links.iter().any(|l| mc.replies[l.index as usize].script == res(SCRIPT_DARK_JUDGMENT_SML)));
    }

    #[test]
    fn dark_judgment_script_shifts_alignment_dark_and_emits_red_summary_event() {
        let (mut runner, pc_id) = test_runner_with_exile("233tel", 50);
        runner.server.summary_events.clear();

        let handled = run_custom_dialogue_script(&mut runner, SCRIPT_DARK_JUDGMENT_MED, pc_id);
        assert_eq!(handled, Some(None));

        let ge = runner.server.area.as_ref().unwrap().creature(ObjectId(pc_id)).unwrap().data.stats.good_evil;
        assert!(ge < 50, "Dark judgment must move alignment darker (got {ge})");
        assert!(
            runner.server.summary_events.iter().any(|&(k, _)| k == 4 || k == 5),
            "Dark judgment must emit alignment summary event: {:?}",
            runner.server.summary_events
        );
    }

    #[test]
    fn deferred_ithorian_hooks_apply_cleanly_in_memory_without_touching_204tel_files() {
        assert!(ITHORIAN_DARK_PRAGMATISM_HOOKS.len() >= 4);
        assert!(ITHORIAN_DARK_PRAGMATISM_HOOKS.iter().any(|h| h.dlg_resref == "204habat" && h.reply.polarity == AlignmentGainKind::Dark));
        assert!(ITHORIAN_DARK_PRAGMATISM_HOOKS.iter().any(|h| h.dlg_resref == "204habat" && h.reply.polarity == AlignmentGainKind::Purple));
        assert!(ITHORIAN_DARK_PRAGMATISM_HOOKS.iter().any(|h| h.dlg_resref == "204moza" && h.reply.polarity == AlignmentGainKind::Dark));

        // Simulate applying deferred hooks to a synthetic 204habat DLG
        let entries: Vec<Node> = (0..90).map(|i| entry_node("", &format!("H{i}"), "", vec![])).collect();
        let replies: Vec<Node> = (0..95).map(|i| reply_node(&format!("HR{i}"), "", vec![])).collect();
        let habat = blank_dlg("204habat", entries, replies);
        let patched = apply_deferred_hooks("204habat", &habat, ITHORIAN_DARK_PRAGMATISM_HOOKS);
        assert!(patched.entries[79].links.len() == 2, "E079 gains 1 ruthless DS + 1 Purple reply");
        assert!(patched.entries[80].links.len() == 1, "E080 gains 1 ruthless DS pragmatism reply");

        // Simulate applying deferred hooks to 204moza and verify Moza's reaction terminates cleanly (not E001!)
        let moza_entries: Vec<Node> = (0..33).map(|i| entry_node("", &format!("M{i}"), "", vec![])).collect();
        let moza_replies: Vec<Node> = (0..35).map(|i| reply_node(&format!("MR{i}"), "", vec![])).collect();
        let moza = blank_dlg("204moza", moza_entries, moza_replies);
        let patched_moza = apply_deferred_hooks("204moza", &moza, ITHORIAN_DARK_PRAGMATISM_HOOKS);
        assert_eq!(patched_moza.entries[0].links.len(), 1);
        let moza_reply_idx = patched_moza.entries[0].links[0].index as usize;
        let moza_npc_entry_idx = patched_moza.replies[moza_reply_idx].links[0].index as usize;
        let moza_end_reply_idx = patched_moza.entries[moza_npc_entry_idx].links[0].index as usize;
        assert!(
            patched_moza.replies[moza_end_reply_idx].links.is_empty(),
            "204moza ruthless judgment reaction must terminate cleanly without jumping into E001"
        );

        // All custom script names stay strictly <= 16 ASCII bytes for Odyssey ResRef compatibility
        for h in ITHORIAN_DARK_PRAGMATISM_HOOKS {
            assert!(h.reply.action_script.len() <= 16);
            assert!(script_alignment_spec(h.reply.action_script).is_some());
        }
    }

    #[test]
    fn all_injected_dialogue_prose_is_pure_ascii_bitmap_font_safe_and_routes_to_expected_icons() {
        assert!(GLOBAL_ALIGN_CHOICE_MASK.len() <= 21);
        assert!(GLOBAL_ALIGN_CHOICE_MASK.is_ascii());
        assert_eq!(purple_summary_event_kind(), 6);

        let all_scripts = [
            SCRIPT_KORRIBAN_KREIA_PURPLE,
            SCRIPT_DARK_JUDGMENT_SML,
            SCRIPT_DARK_JUDGMENT_MED,
            SCRIPT_PURPLE_CONVICTION_SML,
            SCRIPT_PURPLE_CONVICTION_MED,
            SCRIPT_ITHORIAN_RUTHLESS_DS,
            SCRIPT_ITHORIAN_PRAGMATIC_PURPLE,
        ];
        for s in all_scripts {
            assert!(s.len() <= 16 && s.is_ascii(), "script {s} violates 16-byte ASCII ResRef limit");
            assert!(script_alignment_spec(s).is_some());
        }

        let check_ascii_no_md = |label: &str, text: &str| {
            assert!(text.is_ascii(), "{label} contains non-ASCII char: {text}");
            assert!(!text.contains('*'), "{label} contains Markdown asterisk: {text}");
            assert!(!text.trim().is_empty(), "{label} must not be empty");
        };

        check_ascii_no_md("KORRIBAN_TOO_DANGEROUS_LINE", KORRIBAN_TOO_DANGEROUS_LINE);
        check_ascii_no_md("KORRIBAN_KREIA_REPLY_BEAT_1", KORRIBAN_KREIA_REPLY_BEAT_1);
        check_ascii_no_md("KORRIBAN_KREIA_REPLY_BEAT_2", KORRIBAN_KREIA_REPLY_BEAT_2);
        for (i, h) in ITHORIAN_DARK_PRAGMATISM_HOOKS.iter().enumerate() {
            check_ascii_no_md(&format!("ithorian[{i}].player"), h.reply.player_line);
            if let Some(npc) = h.reply.npc_reaction {
                check_ascii_no_md(&format!("ithorian[{i}].npc"), npc);
            }
        }

        // Check every patched DLG's injected entries & replies for pure ASCII + zero Markdown '*'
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

        // End-to-end icon routing check: Korriban Purple script -> summary_events -> Purple PNG icon!
        let (mut runner, pc_id) = test_runner_with_exile("711kor", 50);
        runner.server.summary_events.clear();
        assert_eq!(run_custom_dialogue_script(&mut runner, SCRIPT_KORRIBAN_KREIA_PURPLE, pc_id), Some(None));
        let (k, v) = runner.server.summary_events[0];
        let (align_kind, pts) = AlignmentGainKind::from_summary_event(k, v).expect("must decode Purple event");
        assert_eq!(align_kind, AlignmentGainKind::Purple);
        assert_eq!(pts, KORRIBAN_KREIA_PURPLE_POINTS);
        assert_eq!(align_kind.icon_png_file(), "pr_align_purple.png");

        // End-to-end icon routing check: Dark Judgment script -> summary_events -> Red PNG icon!
        let (mut runner_ds, pc_ds) = test_runner_with_exile("231tel", 50);
        runner_ds.server.summary_events.clear();
        assert_eq!(run_custom_dialogue_script(&mut runner_ds, SCRIPT_DARK_JUDGMENT_MED, pc_ds), Some(None));
        let decoded_ds = runner_ds
            .server
            .summary_events
            .iter()
            .find_map(|&(ek, ev)| AlignmentGainKind::from_summary_event(ek, ev))
            .expect("must decode Dark event");
        assert_eq!(decoded_ds.0, AlignmentGainKind::Dark);
        assert_eq!(decoded_ds.0.icon_png_file(), "pr_align_dark.png");
    }
}
