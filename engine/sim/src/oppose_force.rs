//! Project Redemption -- Alignment-Independent "Oppose the Force" Path (`oppose_force.rs`).
//!
//! Tracks an Exile who rejects the Force's will regardless of Light, Dark, or Undivided alignment
//! (`PR_OPPOSE_FORCE`, 15 B in `Image::extended`, 0 vanilla `GLOBALVARS.res` slots).
//!
//! ## Narrative Spine & Live Retail Hooks
//! 1. **Peragus Seed (`000level.dlg` R3, `sr=103583`):** Picking `"I don't want this. Not again,
//!    never again."` runs Escape-safe `pr_of_seed` to set `BIT_OF_PERAGUS_SEED` (`0x01`) while
//!    preserving vanilla's voiced Kreia response (`E2`, `gbl000level003`).
//! 2. **Peragus Morgue (`101per / 101kreia.dlg`, `sr=74067`):** Kreia registers the Exile's
//!    refusal to welcome the Force back (`BIT_OF_PERAGUS_KREIA`, `0x02`).
//! 3. **Ebon Hawk (`kreia.dlg`, `sr=118791`):** The Exile draws a line between learning a tool
//!    and serving its will, independent of Light or Dark (`BIT_OF_EBON_KREIA`, `0x04`).
//! 4. **Dantooine Rebuilt Enclave (`650dan / 650jedi.dlg`, `sr=94186`):** The Exile rejects the
//!    Council's premise that life only has meaning inside the Force (`BIT_OF_COUNCIL_DEFY`, `0x08`).
//! 5. **Trayus Core (`907mal / 904kreia.dlg`, `sr=101499`):** Final reckoning with Kreia -- rejecting
//!    the Force's will without adopting Traya's slaughter (`BIT_OF_TRAYUS_RECKON`, `0x10`).
//! 6. **Cycles & Postgame API (`BIT_OF_CYCLES_REFUSE`, `0x20`):** Public runtime state & hook
//!    surface for `kreia_telepathy`, Cycles, and Postgame Sith Emperor recognition.
//!
//! ## Engine Invariants
//! - **Zero Alignment / Reputation Side-Effects:** Never calls `AdjustAlignment`, never mutates
//!   `PR_UNDIVIDED_PTS`, and never touches `faction_bridge` standing.
//! - **Escape-Safe & Idempotent:** Every follow-up commits strictly on Beat 2 reply scripts
//!   (`pr_of_a1..4`) and verifies `is_exile_controlled(runner)` inside both conditional and commit.
//! - **Rule 5 / Rule 10 / Rule 12 / Rule 13:** Pure 7-bit ASCII, `sound = [0; 16], no_vo = 1`,
//!   dry grounded KOTOR II prose chunked to 1-2 sentences per node.

use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node, Res, res_from_text};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::disturbances::{SUMMARY_EVENT_INFLUENCE_GAINED, exile_pc};
use crate::party_world::NPC_KREIA;
use crate::phase_a::active_module_lower;
use crate::script::Runner;
use crate::server::Server;

// =================================================================================================
// 0. Engine-Agnostic Portable Milestone Bitmask Core (Entry #181 Tier 2 Core)
// =================================================================================================

/// Pure engine-agnostic stance milestone tracker.
/// Zero engine crate imports, zero setting-specific literals, and 100% live-called by the host adapter.
pub mod core {
    /// Returns `true` once any refusal milestone bit has been seeded.
    pub const fn is_active(mask: u8) -> bool {
        mask != 0
    }

    /// Returns `true` when `bit` is already set in `mask`.
    pub const fn has_milestone(mask: u8, bit: u8) -> bool {
        (mask & bit) != 0
    }

    /// Counts committed progression milestones (`0..=8`).
    pub const fn milestone_tier(mask: u8) -> u8 {
        mask.count_ones() as u8
    }

    /// Checks whether a protagonist at a valid location may trigger or commit milestone `bit`.
    pub const fn can_commit_milestone(
        is_protagonist: bool,
        location_matches: bool,
        mask: u8,
        bit: u8,
    ) -> bool {
        is_protagonist && location_matches && is_active(mask) && !has_milestone(mask, bit)
    }

    /// Idempotently sets `bit` inside `mask`, returning `Some(updated)` only when newly recorded.
    pub const fn record_milestone(mask: u8, bit: u8) -> Option<u8> {
        if bit == 0 || has_milestone(mask, bit) {
            None
        } else {
            Some(mask | bit)
        }
    }
}

// =================================================================================================
// 1. Reserved Extended Global (`<= 21` ASCII Bytes, `Image::extended`, 0 Vanilla Slots)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// `u8` bitmask tracking the alignment-independent "Oppose / Reject the Force" path.
/// Reserved in `COORDINATION.md` Section 3.5 (`15` B, `Image::extended`, 0 vanilla slots).
pub const GLOBAL_OPPOSE_FORCE: &str = "PR_OPPOSE_FORCE";

/// Bit 0 (`0x01`): Seeded on Peragus via `"I don't want this. Not again, never again."` (`000level`).
pub const BIT_OF_PERAGUS_SEED: u8 = 1 << 0;
/// Bit 1 (`0x02`): Peragus Morgue follow-up with Kreia (`101per / 101kreia`).
pub const BIT_OF_PERAGUS_KREIA: u8 = 1 << 1;
/// Bit 2 (`0x04`): Ebon Hawk philosophy stand with Kreia (`kreia.dlg`).
pub const BIT_OF_EBON_KREIA: u8 = 1 << 2;
/// Bit 3 (`0x08`): Dantooine Rebuilt Enclave defiance before Master Vrook (`650dan / 650jedi`).
pub const BIT_OF_COUNCIL_DEFY: u8 = 1 << 3;
/// Bit 4 (`0x10`): Malachor V Trayus Core reckoning with Kreia (`907mal / 904kreia`).
pub const BIT_OF_TRAYUS_RECKON: u8 = 1 << 4;
/// Bit 5 (`0x20`): Cycles / Postgame recognition of Force-will refusal.
pub const BIT_OF_CYCLES_REFUSE: u8 = 1 << 5;

/// Retail `dialog.tlk` StrRef for `"I don't want this. Not again, never again."` (`000level.dlg` R3).
pub const STRREF_PERAGUS_REFUSE_FORCE: u32 = 103_583;

// Custom script identifiers (strictly <= 16 lowercase ASCII bytes).
pub const S_ACT_SEED: &str = "pr_of_seed";
pub const S_CHK_PERAGUS: &str = "pr_of_c1";
pub const S_ACT_PERAGUS: &str = "pr_of_a1";
pub const S_CHK_EBON: &str = "pr_of_c2";
pub const S_ACT_EBON: &str = "pr_of_a2";
pub const S_CHK_COUNCIL: &str = "pr_of_c3";
pub const S_ACT_COUNCIL: &str = "pr_of_a3";
pub const S_CHK_TRAYUS: &str = "pr_of_c4";
pub const S_ACT_TRAYUS: &str = "pr_of_a4";
pub const S_CHK_CYCLES: &str = "pr_of_c5";
pub const S_ACT_CYCLES: &str = "pr_of_a5";

const ALL_OPPOSE_SCRIPTS: [&str; 11] = [
    S_ACT_SEED,
    S_CHK_PERAGUS,
    S_ACT_PERAGUS,
    S_CHK_EBON,
    S_ACT_EBON,
    S_CHK_COUNCIL,
    S_ACT_COUNCIL,
    S_CHK_TRAYUS,
    S_ACT_TRAYUS,
    S_CHK_CYCLES,
    S_ACT_CYCLES,
];

// =================================================================================================
// 2. Follow-Up Recognition Specifications (Peragus -> Ebon Hawk -> Council -> Trayus)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpposeFollowupSpec {
    pub id: &'static str,
    pub bit: u8,
    /// Optional module restriction (`""` = any module where `dlg_resref` opens, e.g. `kreia.dlg`).
    pub required_module: &'static str,
    pub dlg_resref: &'static str,
    pub hub_strref: u32,
    /// Require at least 2 replies on the matched hub so 1-reply cutscene echoes (like RCM `650jedi`
    /// `E252`) are never patched.
    pub require_multi_reply_hub: bool,
    /// Copy the hub entry's retail speaker tag (e.g. `"Vrook"` on `650jedi.dlg`) onto injected entries.
    pub copy_hub_speaker: bool,
    pub cond_script: &'static str,
    pub act_script: &'static str,
    pub xp_reward: i32,
    pub kreia_influence: i32,
    pub exile_opening: &'static str,
    pub npc_counter_1: &'static str,
    pub exile_press: &'static str,
    pub npc_concession_2: &'static str,
}

pub const OPPOSE_FOLLOWUPS: &[OpposeFollowupSpec] = &[
    // Bit 1: Peragus Morgue (101per / 101kreia E44 VAN / E43 RCM, sr=74067)
    OpposeFollowupSpec {
        id: "peragus_kreia_refuse_force",
        bit: BIT_OF_PERAGUS_KREIA,
        required_module: "101per",
        dlg_resref: "101kreia",
        hub_strref: 74_067,
        require_multi_reply_hub: true,
        copy_hub_speaker: false,
        cond_script: S_CHK_PERAGUS,
        act_script: S_ACT_PERAGUS,
        xp_reward: 100,
        kreia_influence: 2,
        exile_opening: "When the Force came back to me out there, I meant what I said. I don't want it.",
        npc_counter_1: "Most Jedi panic when the silence falls. You flinched when the sound returned.",
        exile_press: "I lived ten years without it. Whatever it wants from me on this rock, I want no part of it.",
        npc_concession_2: "Then hold onto that refusal. Survival comes easier once you stop mistaking a leash for a gift.",
    },
    // Bit 2: Ebon Hawk / Party Kreia Hub (kreia.dlg E90 VAN / E86 RCM, sr=118791)
    OpposeFollowupSpec {
        id: "ebon_kreia_oppose_will",
        bit: BIT_OF_EBON_KREIA,
        required_module: "",
        dlg_resref: "kreia",
        hub_strref: 118_791,
        require_multi_reply_hub: true,
        copy_hub_speaker: false,
        cond_script: S_CHK_EBON,
        act_script: S_ACT_EBON,
        xp_reward: 200,
        kreia_influence: 4,
        exile_opening: "You keep teaching me how to use the Force. What if I still want it shut off?",
        npc_counter_1: "Then you are already ahead of the Masters who exiled you. Using a tool you distrust is not hypocrisy -- it is sense.",
        exile_press: "A tool doesn't steer the hand holding it. Light or Dark, I'm not serving the Force's will.",
        npc_concession_2: "Good. Say that to the Council when we find them, and watch how quickly their calm cracks.",
    },
    // Bit 3: Dantooine Rebuilt Enclave Council Defiance (650dan / 650jedi E7, sr=94186)
    OpposeFollowupSpec {
        id: "council_vrook_defy_force",
        bit: BIT_OF_COUNCIL_DEFY,
        required_module: "650dan",
        dlg_resref: "650jedi",
        hub_strref: 94_186,
        require_multi_reply_hub: true,
        copy_hub_speaker: true,
        cond_script: S_CHK_COUNCIL,
        act_script: S_ACT_COUNCIL,
        xp_reward: 300,
        kreia_influence: 0,
        exile_opening: "I didn't come back begging for the Force. I refused it on Peragus, and I still refuse to let it run my life.",
        npc_counter_1: "You speak as though the Force were a petty master to be dismissed. Without it, a Jedi is blind -- and dangerous.",
        exile_press: "I walked out of Malachor alive without it, Vrook. The only blind ones in this room are the Masters who can't picture a choice the Force didn't write.",
        npc_concession_2: "Enough. Your arrogance only proves why this Council had to answer for what you became.",
    },
    // Bit 4: Malachor V Trayus Core Reckoning (907mal / 904kreia E158, sr=101499)
    OpposeFollowupSpec {
        id: "trayus_kreia_final_refusal",
        bit: BIT_OF_TRAYUS_RECKON,
        required_module: "907mal",
        dlg_resref: "904kreia",
        hub_strref: 101_499,
        require_multi_reply_hub: true,
        copy_hub_speaker: false,
        cond_script: S_CHK_TRAYUS,
        act_script: S_ACT_TRAYUS,
        xp_reward: 400,
        kreia_influence: 0,
        exile_opening: "Back on Peragus I told you I never wanted the Force again. I still reject its will -- just not your way of ending it.",
        npc_counter_1: "Ah. You refused it from your first breath out of the tank, yet you will not deafen the galaxy to prove the point.",
        exile_press: "Killing the Force to escape it still lets it set the terms. I'll oppose its will on my own feet, not over a pile of corpses.",
        npc_concession_2: "Then strike me down and carry that defiance past the Rim. Let us see if an unbent will survives what waits out there.",
    },
];

// =================================================================================================
// 3. Rule 10 Bespoke VO Acting Direction Notes (`OPPOSE_FORCE_VO_NOTES`)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpposeVoNote {
    pub module: &'static str,
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub acting_direction: &'static str,
    pub line_text: &'static str,
}

pub const OPPOSE_FORCE_VO_NOTES: &[OpposeVoNote] = &[
    OpposeVoNote {
        module: "101per",
        dlg_resref: "101kreia",
        node_id: "OF_PER_E1",
        proposed_vo_resref: "pr_of_k01",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Dry, clinical observation in a hushed morgue; slight pause before 'You flinched', curious rather than warm.",
        line_text: OPPOSE_FOLLOWUPS[0].npc_counter_1,
    },
    OpposeVoNote {
        module: "101per",
        dlg_resref: "101kreia",
        node_id: "OF_PER_E2",
        proposed_vo_resref: "pr_of_k02",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Flat, matter-of-fact approval with a hard edge on 'leash'; clipped ending with zero theatrics.",
        line_text: OPPOSE_FOLLOWUPS[0].npc_concession_2,
    },
    OpposeVoNote {
        module: "003ebo",
        dlg_resref: "kreia",
        node_id: "OF_EBO_E1",
        proposed_vo_resref: "pr_of_k03",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "tense",
        acting_direction: "Unhurried, sardonic disdain for the Jedi Masters shifting to crisp, practical delivery on 'it is sense'.",
        line_text: OPPOSE_FOLLOWUPS[1].npc_counter_1,
    },
    OpposeVoNote {
        module: "003ebo",
        dlg_resref: "kreia",
        node_id: "OF_EBO_E2",
        proposed_vo_resref: "pr_of_k04",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Quiet, sharp satisfaction; a thin smile in the voice anticipating the Council's discomfort.",
        line_text: OPPOSE_FOLLOWUPS[1].npc_concession_2,
    },
    OpposeVoNote {
        module: "650dan",
        dlg_resref: "650jedi",
        node_id: "OF_DAN_E1",
        proposed_vo_resref: "pr_of_v01",
        speaker_name: "Master Vrook",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Severe, clipped rebuke; irritated disbelief hardening into stern certainty on 'blind -- and dangerous'.",
        line_text: OPPOSE_FOLLOWUPS[2].npc_counter_1,
    },
    OpposeVoNote {
        module: "650dan",
        dlg_resref: "650jedi",
        node_id: "OF_DAN_E2",
        proposed_vo_resref: "pr_of_v02",
        speaker_name: "Master Vrook",
        canonical_no_clone: true,
        dramatic_stakes: "high_stakes",
        acting_direction: "Abrupt, cold cut-off on 'Enough.'; rigid, defensive authority refusing to yield the floor.",
        line_text: OPPOSE_FOLLOWUPS[2].npc_concession_2,
    },
    OpposeVoNote {
        module: "907mal",
        dlg_resref: "904kreia",
        node_id: "OF_MAL_E1",
        proposed_vo_resref: "pr_of_k05",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "climactic",
        acting_direction: "Quiet, unhurried recognition; a soft breath on 'Ah.', weighing the Exile's consistency with austere restraint.",
        line_text: OPPOSE_FOLLOWUPS[3].npc_counter_1,
    },
    OpposeVoNote {
        module: "907mal",
        dlg_resref: "904kreia",
        node_id: "OF_MAL_E2",
        proposed_vo_resref: "pr_of_k06",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "climactic",
        acting_direction: "Steely, stripped-down finality; direct challenge with zero melodrama as she readies for the duel.",
        line_text: OPPOSE_FOLLOWUPS[3].npc_concession_2,
    },
];

// Compile-time invariants: 21-byte PR_* global, <= 16 lowercase ASCII resrefs, pure 7-bit ASCII prose.
const _: () = {
    const fn assert_ascii(s: &str) {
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
            let c = b[i];
            assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
            i += 1;
        }
    }

    let g = GLOBAL_OPPOSE_FORCE.as_bytes();
    assert!(g.len() >= 4 && g.len() <= MAX_GLOBAL_KEY_BYTES);
    assert!(g[0] == b'P' && g[1] == b'R' && g[2] == b'_');
    assert_ascii(GLOBAL_OPPOSE_FORCE);

    let mut i = 0;
    while i < ALL_OPPOSE_SCRIPTS.len() {
        assert_resref(ALL_OPPOSE_SCRIPTS[i]);
        i += 1;
    }

    let mut f = 0;
    while f < OPPOSE_FOLLOWUPS.len() {
        let s = &OPPOSE_FOLLOWUPS[f];
        assert_resref(s.dlg_resref);
        assert_resref(s.cond_script);
        assert_resref(s.act_script);
        assert_ascii(s.exile_opening);
        assert_ascii(s.npc_counter_1);
        assert_ascii(s.exile_press);
        assert_ascii(s.npc_concession_2);
        f += 1;
    }

    let mut v = 0;
    while v < OPPOSE_FORCE_VO_NOTES.len() {
        let n = &OPPOSE_FORCE_VO_NOTES[v];
        assert!(n.canonical_no_clone);
        assert_resref(n.proposed_vo_resref);
        assert_ascii(n.acting_direction);
        assert_ascii(n.line_text);
        v += 1;
    }
};

// =================================================================================================
// 4. Persistent Global Accessors & Alignment-Independent Stance API
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_OPPOSE_FORCE);
}

/// Raw `PR_OPPOSE_FORCE` bitmask (`0..=0x3F`).
pub fn get_oppose_force_mask(server: &Server) -> u8 {
    globals::get_value_number(&server.globals, GLOBAL_OPPOSE_FORCE.as_bytes()).1
}

/// Returns `true` once the Exile has seeded the "Oppose the Force" path (bit 0 or higher).
pub fn is_opposing_force(server: &Server) -> bool {
    core::is_active(get_oppose_force_mask(server))
}

/// Returns `true` if a specific milestone bit inside `PR_OPPOSE_FORCE` has been recorded.
pub fn has_oppose_bit(server: &Server, bit: u8) -> bool {
    core::has_milestone(get_oppose_force_mask(server), bit)
}

/// Progression tier (`0..=6`) counting committed "Oppose the Force" stances across the campaign.
pub fn oppose_force_tier(server: &Server) -> u8 {
    core::milestone_tier(get_oppose_force_mask(server))
}

/// Concise diegetic label for logs / downstream Cycles & Postgame hooks.
pub fn oppose_force_stance_label(server: &Server) -> &'static str {
    match oppose_force_tier(server) {
        0 => "Uncommitted",
        1 => "Reluctant Return",
        2 => "Refused the Leash",
        3 => "Defiant of the Will",
        _ => "Unbent Outside the Force",
    }
}

fn mark_oppose_bit_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = get_oppose_force_mask(&runner.server);
    let Some(next) = core::record_milestone(cur, bit) else {
        return false;
    };
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_OPPOSE_FORCE.as_bytes(),
        next,
    );
    true
}

/// Records the Cycles / Postgame Sith Emperor Force-refusal milestone idempotently.
pub fn record_cycles_force_refusal(runner: &mut Runner) -> bool {
    if !is_opposing_force(&runner.server) {
        return false;
    }
    mark_oppose_bit_once(runner, BIT_OF_CYCLES_REFUSE)
}

fn is_exile_controlled(runner: &Runner) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    runner.server.party.controlled_creature() == exile
}

fn module_matches(runner: &Runner, required_module: &str) -> bool {
    if required_module.is_empty() {
        return true;
    }
    active_module_lower(runner) == required_module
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
        if delta > 0 {
            runner
                .server
                .summary_events
                .push((SUMMARY_EVENT_INFLUENCE_GAINED, NPC_KREIA as u32));
        }
        Some(prev)
    } else {
        None
    };
    if let Some(prev) = prev_raw {
        crate::party_world::record_kreia_influence_delta(runner, prev, delta);
    }
}

fn can_trigger_followup(runner: &Runner, spec: &OpposeFollowupSpec) -> bool {
    core::can_commit_milestone(
        is_exile_controlled(runner),
        module_matches(runner, spec.required_module),
        get_oppose_force_mask(&runner.server),
        spec.bit,
    )
}

// =================================================================================================
// 5. Custom Dialogue Script Dispatcher (`dialogue::run_vm` hook)
// =================================================================================================

/// Dispatches `PR_OPPOSE_FORCE` seed (`pr_of_seed`) and follow-up conditional/action scripts
/// (`pr_of_c1..5`, `pr_of_a1..5`). Strictly alignment-independent (zero LS/DS/Undivided shifts).
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_ACT_SEED => {
            if is_exile_controlled(runner) && mark_oppose_bit_once(runner, BIT_OF_PERAGUS_SEED) {
                award_xp_to_exile(runner, owner, 75);
                runner.server.barks.said.push(Said::Log {
                    line: b"You refused the Force's return; that defiance will stay with you."
                        .to_vec(),
                });
            }
            return Some(None);
        }
        S_CHK_CYCLES => {
            let ok = core::can_commit_milestone(
                is_exile_controlled(runner),
                true,
                get_oppose_force_mask(&runner.server),
                BIT_OF_CYCLES_REFUSE,
            );
            return Some(Some(i32::from(ok)));
        }
        S_ACT_CYCLES => {
            if is_exile_controlled(runner) && record_cycles_force_refusal(runner) {
                award_xp_to_exile(runner, owner, 250);
            }
            return Some(None);
        }
        _ => {}
    }

    for spec in OPPOSE_FOLLOWUPS {
        if name == spec.cond_script {
            return Some(Some(i32::from(can_trigger_followup(runner, spec))));
        }
        if name == spec.act_script {
            if can_trigger_followup(runner, spec) && mark_oppose_bit_once(runner, spec.bit) {
                award_xp_to_exile(runner, owner, spec.xp_reward);
                adjust_kreia_influence(runner, spec.kreia_influence);
            }
            return Some(None);
        }
    }
    None
}

// =================================================================================================
// 6. StrRef-First, Escape-Safe In-Memory DLG Patcher (`dialogue::load` hook)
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

fn entry_node(speaker: Vec<u8>, text: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker,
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
    let mut n = entry_node(Vec::new(), text, links);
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

fn insert_before_exit(dlg: &mut Dlg, entry_idx: usize, link_item: Link) {
    if let Some(entry) = dlg.entries.get_mut(entry_idx)
        && !entry.links.iter().any(|l| l.index == link_item.index)
    {
        let pos = entry.links.len().saturating_sub(1);
        entry.links.insert(pos, link_item);
        entry.link_count = entry.links.len() as u32;
    }
}

/// Patches `000level.dlg` (Peragus seed) and the 4 campaign follow-up dialogues (`101kreia`,
/// `kreia`, `650jedi`, `904kreia`) in memory by retail `dialog.tlk` StrRef. Strictly idempotent
/// and non-destructive.
pub fn patch_dialogue_if_needed(resref: &str, vanilla: &Dlg) -> Option<Dlg> {
    let key = resref.to_ascii_lowercase();

    // 1. Peragus seed (`000level.dlg`): bind `pr_of_seed` onto R3 (`sr=103583`,
    //    `"I don't want this. Not again, never again."`).
    if key == "000level" {
        let seed_res = res(S_ACT_SEED);
        let mut patched = vanilla.clone();
        let mut modified = false;
        for rep in &mut patched.replies {
            let is_target = rep
                .text
                .as_ref()
                .is_some_and(|lt| lt.strref == STRREF_PERAGUS_REFUSE_FORCE);
            if is_target && rep.script != seed_res && rep.script2 != seed_res {
                if rep.script == [0; 16] {
                    rep.script = seed_res;
                } else {
                    rep.script2 = seed_res;
                }
                modified = true;
            }
        }
        return modified.then_some(patched);
    }

    // 2. Campaign recognition follow-ups (`101kreia`, `kreia`, `650jedi`, `904kreia`).
    let matching: Vec<&OpposeFollowupSpec> = OPPOSE_FOLLOWUPS
        .iter()
        .filter(|s| s.dlg_resref == key)
        .collect();
    if matching.is_empty() {
        return None;
    }

    let mut patched = vanilla.clone();
    let mut modified = false;

    for spec in matching {
        if patched
            .replies
            .iter()
            .any(|r| node_text_contains(r, spec.exile_opening))
        {
            continue;
        }
        let hubs: Vec<(usize, Vec<u8>, Vec<Link>)> = patched
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, e)| {
                let sr = e.text.as_ref().map(|lt| lt.strref)?;
                if sr != spec.hub_strref {
                    return None;
                }
                if spec.require_multi_reply_hub && e.links.len() < 2 {
                    return None;
                }
                let spk = if spec.copy_hub_speaker {
                    e.speaker.clone()
                } else {
                    Vec::new()
                };
                Some((idx, spk, e.links.clone()))
            })
            .collect();
        if hubs.is_empty() {
            continue;
        }

        for (hub_idx, speaker, orig_links) in hubs {
            let e_concession = push_entry(
                &mut patched,
                entry_node(speaker.clone(), spec.npc_concession_2, orig_links),
            );
            let r_press = push_reply(
                &mut patched,
                reply_node(spec.exile_press, spec.act_script, vec![rlink(e_concession)]),
            );
            let e_counter = push_entry(
                &mut patched,
                entry_node(speaker, spec.npc_counter_1, vec![rlink(r_press)]),
            );
            let r_open = push_reply(
                &mut patched,
                reply_node(spec.exile_opening, "", vec![rlink(e_counter)]),
            );
            insert_before_exit(&mut patched, hub_idx, link(r_open, spec.cond_script));
            modified = true;
        }
    }

    modified.then_some(patched)
}

// =================================================================================================
// 7. Unit & Live Retail Regression Tests (Vanilla + TSLRCM, All 3 Alignments, Escape-Safe)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::Path;
    use tsl_dialogue::model::{Stage, angle_cycle};
    use tsl_nwscript::commands::globals::{EXTENDED_SLOT_BASE, KIND_NUMBER};

    use crate::faction_bridge::{FactionId, get_rep};
    use crate::phase_a::GLOBAL_UNDIVIDED_PTS;
    use crate::server::SimArea;

    const KOTOR_DIR: &str =
        r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II";

    struct NoVoice;
    impl tsl_dialogue::AlienVoice for NoVoice {
        fn emotion_label(&mut self, _: i32) -> Option<Vec<u8>> {
            None
        }
        fn voice(&mut self, _: i32, _: &[u8]) -> Option<Vec<u8>> {
            None
        }
    }

    fn build_runner(module: &str, good_evil: u16) -> (Runner, u32, u32, u32) {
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
        s.register_creature(pc, None);

        let comp_id = s.ids.allocate(false);
        let mut comp = tsl_world::Creature::new(comp_id);
        comp.object.tag = b"atton".to_vec();
        comp.party_member = 1;
        s.register_creature(comp, None);

        let npc_id = s.ids.allocate(false);
        let mut npc = tsl_world::Creature::new(npc_id);
        npc.object.tag = b"kreia".to_vec();
        npc.stats.interruptable = 1;
        s.register_creature(npc, None);

        s.party.creatures = vec![pc_id.0, comp_id.0];
        s.party.controlled = Some(pc_id.0);
        let runner = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());
        (runner, pc_id.0, comp_id.0, npc_id.0)
    }

    fn load_dlg_from_erf(path: &Path, resref: &str) -> Dlg {
        let bytes = std::fs::read(path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
        let erf = tsl_formats::erf::Erf::parse(bytes)
            .unwrap_or_else(|e| panic!("failed parsing ERF {}: {e:?}", path.display()));
        let entry = erf
            .find(resref, tsl_formats::ResType(2029))
            .unwrap_or_else(|| panic!("DLG `{resref}` missing in {}", path.display()));
        let raw = erf.read(entry).unwrap();
        let gff = tsl_world::gff::File::new(raw).unwrap();
        let mut nv = NoVoice;
        let dlg = Dlg::load(&gff, &res(resref), true, &mut nv);
        assert!(dlg.ok);
        dlg
    }

    fn load_dlg_from_file(path: &Path, resref: &str) -> Dlg {
        let raw = std::fs::read(path).unwrap();
        let gff = tsl_world::gff::File::new(&raw).unwrap();
        let mut nv = NoVoice;
        let dlg = Dlg::load(&gff, &res(resref), true, &mut nv);
        assert!(dlg.ok);
        dlg
    }

    fn synthetic_level_dlg() -> Dlg {
        let r = res("000level");
        let cycle = angle_cycle(&r);
        let mut r3 = reply_node("I don't want this. Not again, never again.", "", vec![rlink(1)]);
        r3.text = Some(LocText {
            strref: STRREF_PERAGUS_REFUSE_FORCE,
            strings: vec![(0, b"I don't want this. Not again, never again.".to_vec())],
        });
        let r4 = reply_node("It has been almost a decade - I had forgotten.", "", vec![rlink(1)]);
        let e0 = entry_node(Vec::new(), "It is the Force you feel.", vec![rlink(0), rlink(1)]);
        let e1 = entry_node(Vec::new(), "Do not turn away from it.", vec![]);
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
            entry_count: 2,
            entries: vec![e0, e1],
            entries_allocated: true,
            reply_count: 2,
            replies: vec![r3, r4],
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
    fn extended_global_consumes_zero_vanilla_slots_and_roundtrips() {
        let mut s = Server::blank_for_test();
        for i in 0..1000u32 {
            let k = format!("TSLRCM_NUM_{i:04}");
            assert!(globals::add(&mut s.globals, k.as_bytes(), KIND_NUMBER).is_some());
        }
        let mut r = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());
        ensure_globals(&mut r);
        assert_eq!(r.server.globals.counts(), [0, 1000, 0, 0]);
        let slot = globals::find(&r.server.globals, GLOBAL_OPPOSE_FORCE.as_bytes()).unwrap();
        assert!(slot >= EXTENDED_SLOT_BASE);
        assert!(mark_oppose_bit_once(&mut r, BIT_OF_PERAGUS_SEED | BIT_OF_COUNCIL_DEFY));

        let bytes = tsl_world::save::globals::write_table(&r.server.globals);
        let mut reloaded = tsl_world::save::globals::new_table();
        for i in 0..1000u32 {
            let k = format!("TSLRCM_NUM_{i:04}");
            globals::add(&mut reloaded, k.as_bytes(), KIND_NUMBER).unwrap();
        }
        tsl_world::save::globals::load(&mut reloaded, &bytes).expect("reload GLOBALVARS.res");
        assert_eq!(
            globals::get_value_number(&reloaded, GLOBAL_OPPOSE_FORCE.as_bytes()).1,
            BIT_OF_PERAGUS_SEED | BIT_OF_COUNCIL_DEFY
        );
    }

    #[test]
    fn alignment_independent_across_light_dark_and_undivided_plus_escape_safe() {
        // Pure Light (95), Pure Dark (5), and Pure Undivided (50) Exiles can ALL walk the full
        // Oppose-the-Force path with ZERO alignment drift and ZERO faction reputation side-effects!
        for start_align in [95u16, 5u16, 50u16] {
            let (mut r, pc_id, comp_id, npc_id) = build_runner("101per", start_align);
            let mut quiet = crate::script::Quiet;

            // Before seeding on Peragus, follow-ups stay hidden!
            assert!(!is_opposing_force(&r.server));
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PERAGUS, npc_id), Some(Some(0)));

            // Live 000level.dlg test: Escape on E0 commits NOTHING!
            let lvl = patch_dialogue_if_needed("000level", &synthetic_level_dlg()).unwrap();
            r.server.dialogue.custom_dlgs.insert("000level".into(), lvl);
            assert!(crate::dialogue::start(&mut r, &mut quiet, npc_id, pc_id, "000level", 0));
            let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
            crate::dialogue::reply_dialog(&mut r, &mut quiet, npc_id, crate::dialogue::PLAYER, -1, 0, 0, 0);
            crate::dialogue::update(&mut r, &mut quiet);
            assert!(!is_opposing_force(&r.server), "Escape on 000level must not seed PR_OPPOSE_FORCE");

            // Now pick R0 ("I don't want this. Not again, never again.") live via dialogue::reply!
            r.server.dialogue.gui_state = 0;
            assert!(crate::dialogue::start(&mut r, &mut quiet, npc_id, pc_id, "000level", 0));
            let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
            let _ = crate::dialogue::reply(&mut r, &mut quiet, npc_id, crate::dialogue::PLAYER, 0);
            let _ = crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
            assert!(has_oppose_bit(&r.server, BIT_OF_PERAGUS_SEED));
            assert_eq!(oppose_force_tier(&r.server), 1);
            assert_eq!(r.creature_of(pc_id).unwrap().data.stats.experience, 75);

            // Companion controlled leader cannot trigger or commit follow-ups!
            r.server.party.controlled = Some(comp_id);
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_PERAGUS, npc_id), Some(Some(0)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_PERAGUS, npc_id), Some(None));
            assert!(!has_oppose_bit(&r.server, BIT_OF_PERAGUS_KREIA));
            r.server.party.controlled = Some(pc_id);

            // Walk all 4 follow-up stages + Cycles stage!
            let mut expected_xp = 75u32;
            for spec in OPPOSE_FOLLOWUPS {
                let mod_name = if spec.required_module.is_empty() {
                    "003ebo"
                } else {
                    spec.required_module
                };
                r.server.module.name = mod_name.to_string();
                r.server.module.entry_area = mod_name.to_string();
                assert_eq!(run_custom_dialogue_script(&mut r, spec.cond_script, npc_id), Some(Some(1)));
                assert_eq!(run_custom_dialogue_script(&mut r, spec.act_script, npc_id), Some(None));
                expected_xp += spec.xp_reward as u32;
                assert!(has_oppose_bit(&r.server, spec.bit));
                // Idempotent second call awards 0 extra XP!
                assert_eq!(run_custom_dialogue_script(&mut r, spec.act_script, npc_id), Some(None));
                assert_eq!(r.creature_of(pc_id).unwrap().data.stats.experience, expected_xp);
                assert_eq!(run_custom_dialogue_script(&mut r, spec.cond_script, npc_id), Some(Some(0)));
            }
            assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_CYCLES, npc_id), Some(Some(1)));
            assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_CYCLES, npc_id), Some(None));
            assert!(has_oppose_bit(&r.server, BIT_OF_CYCLES_REFUSE));
            assert_eq!(oppose_force_tier(&r.server), 6);
            assert_eq!(oppose_force_stance_label(&r.server), "Unbent Outside the Force");

            // ZERO alignment drift & ZERO reputation drift for LS, DS, and Undivided!
            assert_eq!(r.creature_of(pc_id).unwrap().data.stats.good_evil, start_align);
            assert_eq!(
                globals::get_value_number(&r.server.globals, GLOBAL_UNDIVIDED_PTS.as_bytes()).1,
                0
            );
            for fac in FactionId::ALL {
                assert_eq!(get_rep(&r, fac), 0);
            }
        }
    }

    #[test]
    fn live_retail_vanilla_and_tslrcm_dlgs_patch_cleanly_with_rule10_and_rule13() {
        // Verify VO acting notes uniqueness & Rule 10/12/13 hygiene.
        let mut seen_vo = HashSet::new();
        for note in OPPOSE_FORCE_VO_NOTES {
            assert!(note.canonical_no_clone);
            assert!(seen_vo.insert(note.proposed_vo_resref));
            assert!(note.acting_direction.len() >= 40 && note.acting_direction.is_ascii());
            assert!(note.line_text.len() <= 180, "Rule 13 chunk check: {}", note.node_id);
        }

        let game = Path::new(KOTOR_DIR);
        if !game.join("chitin.key").exists() {
            return;
        }

        // 1. Live retail `000level.dlg` via `Server::load_module("101per")` -> `dialogue::load`!
        let defs = crate::script::definitions(game).expect("nwscript defs");
        let server = Server::load_module(game, "101per").expect("load 101per");
        let runner = Runner::new(server, defs);
        let live_lvl = crate::dialogue::load(&runner, "000level").expect("load 000level.dlg");
        let r3 = live_lvl
            .replies
            .iter()
            .find(|r| r.text.as_ref().is_some_and(|lt| lt.strref == STRREF_PERAGUS_REFUSE_FORCE))
            .expect("R3 sr=103583 present in retail 000level.dlg");
        assert_eq!(r3.script, res(S_ACT_SEED), "000level R3 must bind pr_of_seed live via dialogue::load");
        assert!(patch_dialogue_if_needed("000level", &live_lvl).is_none(), "000level re-patch idempotent");

        // 2. Live retail Vanilla + TSLRCM follow-up DLGs!
        let mods = game.join("Modules");
        let targets = [
            ("101kreia", mods.join("101per_dlg.erf"), false),
            ("101kreia", mods.join("101per.mod"), false),
            ("650jedi", mods.join("650dan_dlg.erf"), false),
            ("650jedi", mods.join("650dan.mod"), false),
            ("904kreia", mods.join("907MAL_dlg.erf"), false),
            ("904kreia", mods.join("907mal.mod"), false),
            ("kreia", game.join("Override").join("kreia.dlg"), true),
        ];
        for (resref, path, is_loose) in targets {
            if !path.exists() {
                continue;
            }
            let base = if is_loose {
                load_dlg_from_file(&path, resref)
            } else {
                load_dlg_from_erf(&path, resref)
            };
            let base_entries = base.entries.len();
            let patched = patch_dialogue_if_needed(resref, &base)
                .unwrap_or_else(|| panic!("failed patching {resref} from {}", path.display()));
            assert!(
                patch_dialogue_if_needed(resref, &patched).is_none(),
                "re-patching {resref} from {} must be idempotent",
                path.display()
            );
            for e in &patched.entries[base_entries..] {
                assert_eq!(e.sound, [0; 16], "Rule 10 sound empty on {resref}");
                assert_eq!(e.no_vo, 1);
                assert_eq!(e.sound_exists, 0);
                assert_eq!(e.script, [0; 16], "Escape-safe entry script on {resref}");
            }
            if resref == "650jedi" {
                // Verify ONLY multi-reply E7 was patched (never 1-reply RCM E252), and Vrook speaker copied!
                assert_eq!(patched.entries.len(), base_entries + 2);
                assert_eq!(patched.entries[base_entries].speaker, b"Vrook");
            }
        }
    }

    #[test]
    fn core_logic_and_hardened_rule12_13_invariants() {
        // 1. Portable Tier-2 core invariants (Entry #181)
        assert!(!core::is_active(0));
        assert!(core::is_active(0x01));
        assert!(!core::has_milestone(0x01, 0x02));
        assert!(core::has_milestone(0x03, 0x02));
        assert_eq!(core::milestone_tier(0b0010_1101), 4);
        assert!(core::can_commit_milestone(true, true, 0x01, 0x02));
        assert!(!core::can_commit_milestone(false, true, 0x01, 0x02));
        assert!(!core::can_commit_milestone(true, false, 0x01, 0x02));
        assert!(!core::can_commit_milestone(true, true, 0x00, 0x02));
        assert!(!core::can_commit_milestone(true, true, 0x03, 0x02));
        assert_eq!(core::record_milestone(0x01, 0x02), Some(0x03));
        assert_eq!(core::record_milestone(0x03, 0x02), None);
        assert_eq!(core::record_milestone(0x01, 0x00), None);

        // 2. Entry #138 hardened Rule 12 + Rule 13 (<= 190 chars, <= 2 sentences) across ALL lines
        let banned_slop = [
            "echo",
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
        let check_line = |label: &str, text: &str| {
            assert!(text.is_ascii(), "Rule 5 ASCII failed on {label}");
            assert!(!text.contains("\n\n"), "Rule 13 wall on {label}");
            assert!(
                text.len() <= 190,
                "Rule 13 chunk length ({}) > 190 on {label}: {text}",
                text.len()
            );
            let sentences = text
                .replace("...", ".")
                .split(['.', '!', '?'])
                .filter(|s| !s.trim().is_empty())
                .count();
            assert!(sentences <= 2, "Rule 13 sentences ({sentences}) > 2 on {label}: {text}");
            let lower = text.to_ascii_lowercase();
            for bad in banned_slop {
                assert!(
                    !lower.contains(bad),
                    "Entry #138 Rule 12 slop `{bad}` in {label}: {text}"
                );
            }
        };

        for spec in OPPOSE_FOLLOWUPS {
            check_line(&format!("{}.opening", spec.id), spec.exile_opening);
            check_line(&format!("{}.counter1", spec.id), spec.npc_counter_1);
            check_line(&format!("{}.press", spec.id), spec.exile_press);
            check_line(&format!("{}.concession2", spec.id), spec.npc_concession_2);
        }
        for note in OPPOSE_FORCE_VO_NOTES {
            check_line(&format!("vo.{}.line", note.node_id), note.line_text);
            let lower_dir = note.acting_direction.to_ascii_lowercase();
            for bad in banned_slop {
                assert!(
                    !lower_dir.contains(bad),
                    "Entry #138 Rule 12 slop `{bad}` in VO direction {}: {}",
                    note.node_id,
                    note.acting_direction
                );
            }
        }
        // Entry #91 Trayus Core Kreia HOLD intact check
        assert_eq!(OPPOSE_FOLLOWUPS[3].id, "trayus_kreia_final_refusal");
        assert_eq!(OPPOSE_FOLLOWUPS[3].required_module, "907mal");
        assert_eq!(OPPOSE_FOLLOWUPS[3].dlg_resref, "904kreia");
    }
}
