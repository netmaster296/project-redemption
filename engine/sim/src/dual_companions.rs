//! Project Redemption -- Universal Dual Companion Recruitment (Handmaiden + Mikal/Disciple)
//! & Mikal's Socratic "Tactical Precognition" (`FEAT_TACTICAL_INSIGHT = 0x10f`) Teaching Arc.
//!
//! ## Core Guarantees (Zero Retail File Modifications)
//! 1. **Universal Handmaiden (Brianna, `NPC_HANDMAIDEN = 4`, `"p_handmaiden"`) Recruitment:**
//!    - Strips the retail `c_ismale` gate on `950cor/holorec.dlg` in memory so a Female Exile
//!      leaving Atris's Polar Academy (`262tel` -> `950cor` -> `003ebo`) experiences Handmaiden's
//!      full stowaway scene and `a_addhandmaid` recruitment identically to a Male Exile.
//!    - Rescues pre-existing Female saves already past Polar Academy (`262TEL_Escape_Telos >= 1`
//!      or `000_Jedi_Found >= 1`) by calling `AddAvailableNPCByTemplate(4, "p_handmaiden")`,
//!      placing her at her verified `003ebo.wok` Cargo Hold anchor (`WP_gspawn_handmaiden` in
//!      room `003ebok`), and surfacing a one-shot pure-ASCII arrival greeting.
//! 2. **Universal Mikal (Disciple, `NPC_DISCIPLE = 11`, `"p_disciple"`) Recruitment:**
//!    - Strips the retail `c_isfemale` gate on `610dan/disc_enc.dlg` in memory so a Male Exile
//!      meeting Mikal in the Dantooine Jedi Enclave Sublevel (`610dan`) recruits him organically
//!      via `a_disc_join` with his full original dialogue.
//!    - Rescues pre-existing Male saves already past the Dantooine Enclave Sublevel
//!      (`000_Disciple_Found >= 1`, `000_Disc_End_1 >= 1`, `601DAN_Winners == true`, or
//!      `650DAN_Rebuilt >= 1`) by calling `AddAvailableNPCByTemplate(11, "p_disciple")`, setting
//!      `000_Disciple_Joined = 1`, placing him at his verified `003ebo.wok` Medical Bay anchor
//!      (`WP_gspawn_disciple` in room `003ebog`, 13.22 m away from Handmaiden in a separate cabin),
//!      and surfacing a one-shot arrival greeting.
//!    - Fixes pure-vanilla `c_con_handmaidpm` in memory (when `!classic_vanilla_only`) so
//!      Handmaiden's party interjections stay active even after `000_Disciple_Joined == 1`.
//! 3. **Mikal's `Tactical Precognition` (`FEAT_TACTICAL_INSIGHT = 0x10f`) Teaching Arc:**
//!    - Parallels Brianna's Echani Battle Precognition (`WIS` to Defense) with Mikal's Republic
//!      historian discipline (`INT` to Attack Bonus), grounded in his archive research on
//!      repeating galactic Cycles and Force echoes.
//!    - Patched directly onto Mikal's `disciple.dlg` Ebon Hawk hub (`E41`, plus `E42`/`E43`/`E338`)
//!      with standalone fallback DLG `pr_mikal_teach`, gated by earned Wisdom (`>= 14`),
//!      Intelligence (`>= 14`), or Mikal Influence (`>= 60` or `<= 35`), Escape-safe (reward
//!      script runs ONLY on the explicit confirmation reply node, never on close/abort),
//!      idempotent (`PR_MIKAL_TEACH = 1`), strictly pure ASCII, and Rule 10 compliant (zero
//!      recycled mismatched retail speech).

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text, res_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::exile_pc;
use crate::phase_a::active_module_lower;
use crate::script::Runner;
use crate::server::Server;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// =================================================================================================
// 1. Locked Shared Contracts & Constants (Globals <= 21 ASCII B; ResRefs <= 16 lowercase ASCII B)
// =================================================================================================

/// Persistent `Image::extended` global (`14` B): Handmaiden recruitment state.
/// - `0`: untracked / not yet recruited
/// - `1`: recruited via universal catch-up hook (one-shot stowaway arrival greeting pending)
/// - `2`: organically recruited or catch-up arrival greeting acknowledged
pub const GLOBAL_HAND_JOINED: &str = "PR_HAND_JOINED";

/// Persistent `Image::extended` global (`15` B): Mikal (Disciple) recruitment state.
/// - `0`: untracked / not yet recruited
/// - `1`: recruited via universal catch-up hook (one-shot arrival greeting pending)
/// - `2`: organically recruited or catch-up arrival greeting acknowledged
pub const GLOBAL_MIKAL_JOINED: &str = "PR_MIKAL_JOINED";

/// Persistent `Image::extended` global (`14` B): Mikal's Tactical Precognition training state.
/// - `0`: not yet taught
/// - `1`: Exile has earned and learned `FEAT_TACTICAL_INSIGHT` (`0x10f`)
pub const GLOBAL_MIKAL_TEACH: &str = "PR_MIKAL_TEACH";

/// Locked custom feat ID (`271`, `0x10f`): "Tactical Precognition" (positive INT modifier to Attack).
pub const FEAT_TACTICAL_INSIGHT: u16 = 0x10f;

/// Vanilla KOTOR II `PARTYTABLE.res` slot indices (verified against retail `nwscript.nss`).
pub const NPC_HANDMAIDEN: i32 = 4;
pub const NPC_DISCIPLE: i32 = 11;

/// Verified retail `.utc` template ResRefs (present in both `templates.bif` and `Override`).
pub const TPL_HANDMAIDEN: &str = "p_handmaiden";
pub const TPL_DISCIPLE: &str = "p_disciple";

/// Retail `appearance.2da` fallback rows for headless synthetic tests without retail `.utc` archives.
const APP_HANDMAIDEN: u16 = 454;
const APP_DISCIPLE: u16 = 561;

/// Verified `003ebo.wok` Cargo Hold spawn anchor (`WP_gspawn_handmaiden`, room `003ebok` #9,
/// face 41, Material 10 Metal, walkable = `true`).
pub const EBO_HANDMAIDEN_POS: [f32; 3] = [34.706_295, 27.713_614, 1.755];
pub const EBO_HANDMAIDEN_FACING: [f32; 3] = [-0.195_090_09, 0.980_785_3, 0.0];

/// Verified `003ebo.wok` Medical Bay spawn anchor (`WP_gspawn_disciple`, room `003ebog` #3,
/// face 25, Material 10 Metal, walkable = `true`; 13.22 m from Handmaiden in a separate cabin).
pub const EBO_DISCIPLE_POS: [f32; 3] = [45.488_415, 35.360_22, 1.800];
pub const EBO_DISCIPLE_FACING: [f32; 3] = [0.0, 1.0, 0.0];

/// Minimum safe cabin separation between Handmaiden and Mikal on `003ebo`.
const MIN_CABIN_SEPARATION_M: f32 = 2.0;

// Retail KOTOR II campaign globals (verified against retail `globalcat.2da` & module NCS).
pub const RETAIL_ESCAPE_TELOS: &str = "262TEL_Escape_Telos";
pub const RETAIL_CNPC_FREED: &str = "262TEL_CNPC_Freed";
pub const RETAIL_EBO_BG: &str = "003EBO_BACKGROUND";
pub const RETAIL_JEDI_FOUND: &str = "000_Jedi_Found";
pub const RETAIL_HANDMAIDEN_DEAD: &str = "000_Handmaiden_Dead";
pub const RETAIL_DISCIPLE_FOUND: &str = "000_Disciple_Found";
pub const RETAIL_DISC_END_1: &str = "000_Disc_End_1";
pub const RETAIL_DISCIPLE_JOINED: &str = "000_Disciple_Joined";
pub const RETAIL_DISCIPLE_DEAD: &str = "000_Disciple_Dead";
pub const RETAIL_VROOK_STATUS: &str = "604DAN_Vrook_Status";
pub const RETAIL_KHOONDA_WINNERS: &str = "601DAN_Winners";
pub const RETAIL_ENCLAVE_REBUILT: &str = "650DAN_Rebuilt";

// Custom DLG ResRefs (<= 16 lowercase ASCII bytes).
pub const DLG_MIKAL_TEACH: &str = "pr_mikal_teach";
pub const DLG_HAND_WELCOME: &str = "pr_hand_join";
pub const DLG_MIKAL_WELCOME: &str = "pr_mikal_join";

// Custom dialogue conditionals & action scripts (all <= 16 lowercase ASCII bytes).
pub const S_MKL_CAN_TCH: &str = "pr_mkl_c_tch";
pub const S_MKL_CHK_BOTH: &str = "pr_mkl_c_both";
pub const S_MKL_CHK_INT14: &str = "pr_mkl_c_int14";
pub const S_MKL_CHK_WIS14: &str = "pr_mkl_c_wis14";
pub const S_MKL_CHK_INF60: &str = "pr_mkl_c_inf60";
pub const S_MKL_ACT_GRANT: &str = "pr_mkl_a_grnt";
pub const S_MKL_ACT_GR_WI: &str = "pr_mkl_a_grwi";

pub const S_HND_WLC_CHK: &str = "pr_hnd_c_wlc";
pub const S_HND_WLC_ACT: &str = "pr_hnd_a_wlc";
pub const S_MKL_WLC_CHK: &str = "pr_mkl_c_wlc";
pub const S_MKL_WLC_ACT: &str = "pr_mkl_a_wlc";

pub const S_OBJ_MIKAL_TEACH: &str = "pr_mkl_teach_u";

/// Earned thresholds for Mikal's Tactical Precognition lesson.
pub const MIKAL_TEACH_MIN_INT: u8 = 14;
pub const MIKAL_TEACH_MIN_WIS: u8 = 14;
pub const MIKAL_TEACH_MIN_HIGH_INF: i32 = 60;
pub const MIKAL_TEACH_MAX_LOW_INF: i32 = 35;

/// XP and Mikal Influence rewards upon completing Tactical Precognition training.
pub const MIKAL_TEACH_XP_STD: i32 = 500;
pub const MIKAL_TEACH_XP_SYNTH: i32 = 750;
pub const MIKAL_TEACH_INF_STD: i64 = 6;
pub const MIKAL_TEACH_INF_SYNTH: i64 = 8;

/// All locked extended globals owned by this module.
pub const DUAL_COMPANION_GLOBALS: [&str; 3] = [
    GLOBAL_HAND_JOINED,
    GLOBAL_MIKAL_JOINED,
    GLOBAL_MIKAL_TEACH,
];

/// All custom ResRefs/scripts owned by this module.
pub const DUAL_COMPANION_RESREFS: [&str; 17] = [
    TPL_HANDMAIDEN,
    TPL_DISCIPLE,
    DLG_MIKAL_TEACH,
    DLG_HAND_WELCOME,
    DLG_MIKAL_WELCOME,
    S_MKL_CAN_TCH,
    S_MKL_CHK_BOTH,
    S_MKL_CHK_INT14,
    S_MKL_CHK_WIS14,
    S_MKL_CHK_INF60,
    S_MKL_ACT_GRANT,
    S_MKL_ACT_GR_WI,
    S_HND_WLC_CHK,
    S_HND_WLC_ACT,
    S_MKL_WLC_CHK,
    S_MKL_WLC_ACT,
    S_OBJ_MIKAL_TEACH,
];

// Compile-time enforcement of Odyssey / Project Redemption engine invariants.
const _: () = {
    assert!(FEAT_TACTICAL_INSIGHT == 0x10f);

    let mut i = 0;
    while i < DUAL_COMPANION_GLOBALS.len() {
        let b = DUAL_COMPANION_GLOBALS[i].as_bytes();
        assert!(!b.is_empty() && b.len() <= 21);
        assert!(b.len() >= 3 && b[0] == b'P' && b[1] == b'R' && b[2] == b'_');
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        i += 1;
    }

    let mut r = 0;
    while r < DUAL_COMPANION_RESREFS.len() {
        let b = DUAL_COMPANION_RESREFS[r].as_bytes();
        assert!(!b.is_empty() && b.len() <= 16);
        let mut k = 0;
        while k < b.len() {
            let c = b[k];
            let ok = (c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_';
            assert!(ok);
            k += 1;
        }
        r += 1;
    }
};

// =================================================================================================
// 2. Extended Global Helpers (`Image::extended`, 0 vanilla KIND_NUMBER slots consumed)
// =================================================================================================

fn ensure_number_global(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for key in DUAL_COMPANION_GLOBALS {
        ensure_number_global(&mut runner.server, key);
    }
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(&mut runner.server, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

fn read_retail_number(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

fn read_retail_boolean(runner: &Runner, name: &str) -> bool {
    globals::get_value_boolean(&runner.server.globals, name.as_bytes()).1 != 0
}

fn set_retail_number(runner: &mut Runner, name: &str, value: u8) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
    globals::set_value_number(&mut runner.server.globals, bytes, value);
}

// =================================================================================================
// 3. Companion Availability, Influence & Feat State Queries
// =================================================================================================

/// Returns `true` when `npc` (`0..12`) is currently available in `PARTYTABLE.res`.
pub fn is_npc_available(runner: &Runner, npc: i32) -> bool {
    usize::try_from(npc)
        .ok()
        .and_then(|i| runner.server.party.table.as_ref()?.npcs.get(i))
        .is_some_and(|a| a.available)
}

/// Returns `true` when both Handmaiden (`4`) and Mikal (`11`) are available simultaneously.
pub fn has_both_handmaiden_and_mikal(runner: &Runner) -> bool {
    is_npc_available(runner, NPC_HANDMAIDEN) && is_npc_available(runner, NPC_DISCIPLE)
}

/// Finds a living creature in the current area by case-insensitive tag.
fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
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

/// Reads Mikal's raw `PARTYTABLE.res` influence (`0..=100`, default `50` when uninitialized).
pub fn mikal_influence(runner: &Runner) -> i32 {
    let raw = runner
        .server
        .party
        .table
        .as_ref()
        .and_then(|t| t.influence.get(NPC_DISCIPLE as usize).copied())
        .unwrap_or(50) as i32;
    if raw < 0 { 50 } else { raw.clamp(0, 100) }
}

/// Returns `true` when the Exile has earned high rapport (`>= 60`) or stark dominance (`<= 35`)
/// with Mikal.
pub fn has_mikal_influence_mastery(runner: &Runner) -> bool {
    let inf = mikal_influence(runner);
    inf >= MIKAL_TEACH_MIN_HIGH_INF || inf <= MIKAL_TEACH_MAX_LOW_INF
}

/// Returns `true` when the Exile already possesses `FEAT_TACTICAL_INSIGHT` (`0x10f`).
pub fn exile_has_tactical_precognition(runner: &Runner) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    runner
        .creature_of(exile)
        .is_some_and(|c| c.data.stats.rules.feats.contains(&FEAT_TACTICAL_INSIGHT))
}

/// Returns `true` when Mikal can currently offer his `Tactical Precognition` (`0x10f`) lesson.
///
/// Requires:
/// - Redeemed mode (`!classic_vanilla_only`)
/// - Mikal has not already taught the feat (`PR_MIKAL_TEACH == 0`) and Exile does not already have `0x10f`
/// - Mikal is recruited (`IsAvailableCreature(11)`) or physically present on the Ebon Hawk (`003ebo`)
/// - Currently aboard the Ebon Hawk (`003ebo`), paralleling Brianna's Battle Precognition training
pub fn is_mikal_teaching_available(runner: &Runner) -> bool {
    if runner.server.classic_vanilla_only {
        return false;
    }
    if get_global(runner, GLOBAL_MIKAL_TEACH) != 0 || exile_has_tactical_precognition(runner) {
        return false;
    }
    let module = active_module_lower(runner);
    if module != "003ebo" {
        return false;
    }
    is_npc_available(runner, NPC_DISCIPLE) || find_creature_by_tag(runner, b"disciple").is_some()
}

/// Grants `FEAT_TACTICAL_INSIGHT` (`0x10f`) to the Exile on `Runner`.
///
/// Calls the standard NWScript `GrantFeat(0x10f, exile)` engine path first (which validates and
/// appends through `script_routines::add_feat` when `feat.2da` defines `0x10f`), and guarantees
/// direct presence in `stats.rules.feats` when running against synthetic/unpatched `feat.2da`
/// tables so the grant is never silently dropped. Strictly idempotent.
pub fn grant_tactical_precognition(runner: &mut Runner, owner: u32) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    let had_before = exile_has_tactical_precognition(runner);
    let _ = runner.engine_call(
        "GrantFeat",
        &[
            Value::Int(i32::from(FEAT_TACTICAL_INSIGHT)),
            Value::Object(exile),
        ],
        owner,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        && !c.data.stats.rules.feats.contains(&FEAT_TACTICAL_INSIGHT)
    {
        c.data.stats.rules.feats.push(FEAT_TACTICAL_INSIGHT);
    }
    !had_before && exile_has_tactical_precognition(runner)
}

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

fn adjust_mikal_influence(runner: &mut Runner, delta: i64) {
    if delta == 0 {
        return;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        while table.influence.len() <= NPC_DISCIPLE as usize {
            table.influence.push(-1);
        }
        let slot = &mut table.influence[NPC_DISCIPLE as usize];
        let cur = if *slot < 0 { 50 } else { *slot };
        *slot = (cur + delta).clamp(0, 100);
        if delta > 0 {
            // `event::INFLUENCE_GAINED = 9` for NPC_DISCIPLE (11)
            runner.server.summary_events.push((9, NPC_DISCIPLE as u32));
        }
    }
}

fn commit_tactical_precognition(runner: &mut Runner, owner: u32, deep_synthesis: bool) {
    ensure_globals(runner);
    if get_global(runner, GLOBAL_MIKAL_TEACH) != 0 {
        return;
    }
    set_global(runner, GLOBAL_MIKAL_TEACH, 1);
    let newly_granted = grant_tactical_precognition(runner, owner);
    if newly_granted {
        let xp = if deep_synthesis {
            MIKAL_TEACH_XP_SYNTH
        } else {
            MIKAL_TEACH_XP_STD
        };
        let inf = if deep_synthesis {
            MIKAL_TEACH_INF_SYNTH
        } else {
            MIKAL_TEACH_INF_STD
        };
        award_xp(runner, owner, xp);
        adjust_mikal_influence(runner, inf);
    }
}

// =================================================================================================
// 4. Universal Recruitment Eligibility, Retail Template Loading & Safe 003ebo Spawning
// =================================================================================================

fn is_post_polar_safe_hub(module: &str) -> bool {
    matches!(
        module,
        "003ebo"
            | "201tel"
            | "202tel"
            | "203tel"
            | "207tel"
            | "301nar"
            | "401dxn"
            | "403dxn"
            | "501ond"
            | "502ond"
            | "601dan"
            | "602dan"
            | "605dan"
            | "610dan"
            | "650dan"
            | "701kor"
    )
}

fn is_dantooine_or_hawk_hub(module: &str) -> bool {
    matches!(
        module,
        "003ebo" | "601dan" | "602dan" | "605dan" | "610dan" | "650dan"
    )
}

/// Returns `true` when Handmaiden (`NPC_HANDMAIDEN = 4`) should be recruited via our universal
/// post-Polar Academy hook (covering Female Exiles leaving `262tel` -> `003ebo` and pre-existing
/// Female saves already past Polar Academy, while never firing on Peragus/Citadel/pre-Polar).
pub fn should_universal_recruit_handmaiden(runner: &Runner) -> bool {
    if runner.server.classic_vanilla_only || is_npc_available(runner, NPC_HANDMAIDEN) {
        return false;
    }
    if read_retail_number(runner, RETAIL_HANDMAIDEN_DEAD) != 0 {
        return false;
    }
    let module = active_module_lower(runner);
    if !is_post_polar_safe_hub(&module) {
        return false;
    }
    let escaped_telos = read_retail_number(runner, RETAIL_ESCAPE_TELOS) >= 1;
    let jedi_found = read_retail_number(runner, RETAIL_JEDI_FOUND) >= 1;
    let ebo_post_polar = module == "003ebo"
        && read_retail_number(runner, RETAIL_CNPC_FREED) >= 1
        && read_retail_number(runner, RETAIL_EBO_BG) >= 8;
    escaped_telos || jedi_found || ebo_post_polar
}

/// Returns `true` when Mikal (`NPC_DISCIPLE = 11`) should be recruited via our universal catch-up
/// hook (covering Male Exiles on pre-existing saves who already met Mikal in `610dan` or finished
/// Dantooine without recruiting him). Never fires before Dantooine and never interferes while
/// Mikal is still standing in `610dan` waiting for his organic `disc_enc.dlg` conversation.
pub fn should_universal_recruit_mikal(runner: &Runner) -> bool {
    if runner.server.classic_vanilla_only || is_npc_available(runner, NPC_DISCIPLE) {
        return false;
    }
    if read_retail_number(runner, RETAIL_DISCIPLE_DEAD) != 0 {
        return false;
    }
    let module = active_module_lower(runner);
    if !is_dantooine_or_hawk_hub(&module) {
        return false;
    }
    // While Mikal is still physically present inside 610dan, let organic `disc_enc.dlg` (with our
    // in-memory `c_isfemale` unlock) recruit him naturally instead of pre-empting the scene!
    if module == "610dan" && find_creature_by_tag(runner, b"disciple").is_some() {
        return false;
    }
    read_retail_number(runner, RETAIL_DISCIPLE_FOUND) >= 1
        || read_retail_number(runner, RETAIL_DISC_END_1) >= 1
        || read_retail_boolean(runner, RETAIL_KHOONDA_WINNERS)
        || read_retail_number(runner, RETAIL_ENCLAVE_REBUILT) >= 1
}

/// Ensures `PARTYTABLE.res` exists and has `12` NPC availability slots.
fn ensure_party_table(runner: &mut Runner) {
    let table = runner.server.party.table.get_or_insert_with(|| {
        tsl_formats::save::party::PartyTable {
            pc_name: String::new(),
            credits: 0,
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
            influence: Vec::new(),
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
    });
    while table.npcs.len() < crate::party::NPCS as usize {
        table
            .npcs
            .push(tsl_formats::save::party::Availability {
                available: false,
                selectable: true,
            });
    }
    while table.influence.len() < crate::party::NPCS as usize {
        table.influence.push(-1);
    }
}

fn synthetic_companion_creature(runner: &mut Runner, npc: i32) -> tsl_world::Creature {
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    if npc == NPC_HANDMAIDEN {
        c.object.tag = b"Handmaiden".to_vec();
        c.stats.conversation = res("handmaiden");
        c.stats.appearance_type = APP_HANDMAIDEN;
        c.stats.gender = 1;
        c.stats.first_name.strings = vec![(0, b"Handmaiden".to_vec())];
    } else {
        c.object.tag = b"Disciple".to_vec();
        c.stats.conversation = res("disciple");
        c.stats.appearance_type = APP_DISCIPLE;
        c.stats.gender = 0;
        c.stats.first_name.strings = vec![(0, b"Disciple".to_vec())];
    }
    c.stats.faction = 2; // PC / Friendly
    c.object.max_hp = 80;
    c.object.current_hp = 80;
    c.current_hit_points_read = 80;
    c.commandable = 1;
    c
}

/// Recruits `npc` using the real retail `AddAvailableNPCByTemplate(npc, template)` path first,
/// falling back to a clean synthetic companion template ONLY in headless tests lacking retail
/// `.utc` archives.
pub fn recruit_companion_by_template(runner: &mut Runner, npc: i32, template: &str) -> bool {
    if is_npc_available(runner, npc) {
        return false;
    }
    ensure_party_table(runner);
    let added = crate::party_world::run(runner, |w| {
        tsl_party::members::add_available_npc_by_template(w, npc, template.as_bytes())
    });
    if matches!(added, Ok(1)) || is_npc_available(runner, npc) {
        if let Some(table) = runner.server.party.table.as_mut()
            && let Some(slot) = table.npcs.get_mut(npc as usize)
        {
            slot.available = true;
            slot.selectable = true;
        }
        return true;
    }
    // Headless synthetic fallback when retail `templates.bif` / `Override/*.utc` is unavailable.
    let creature = synthetic_companion_creature(runner, npc);
    runner.server.party.npc_saved.insert(npc, (creature, None));
    if let Some(table) = runner.server.party.table.as_mut()
        && let Some(slot) = table.npcs.get_mut(npc as usize)
    {
        slot.available = true;
        slot.selectable = true;
    }
    true
}

/// Ensures an available companion is spawned aboard the Ebon Hawk (`003ebo`) at their verified
/// walkable cabin anchor if they are not already present in the area.
fn ensure_ebon_hawk_companion_spawned(
    runner: &mut Runner,
    npc: i32,
    tag: &[u8],
    pos: [f32; 3],
    facing: [f32; 3],
) -> bool {
    if find_creature_by_tag(runner, tag).is_some() {
        return false;
    }
    if runner.server.area.is_none() {
        return false;
    }
    let id = runner.spawn_available_npc(npc, pos, facing);
    if id == tsl_nwscript::commands::INVALID {
        return false;
    }
    if let Some(area) = runner.server.area.as_mut() {
        area.set_position(ObjectId(id), pos.map(f32::to_bits), true);
        if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
            c.data.object.set_orientation(facing.map(f32::to_bits));
            c.data.party_member = 0;
        }
    }
    true
}

/// Guarantees Handmaiden (`003ebok` Cargo Hold) and Disciple (`003ebog` Medical Bay) NEVER stand
/// on top of each other aboard `003ebo`.
fn enforce_ebon_hawk_cabin_separation(runner: &mut Runner) -> bool {
    let Some(hand_id) = find_creature_by_tag(runner, b"handmaiden") else {
        return false;
    };
    let Some(disc_id) = find_creature_by_tag(runner, b"disciple") else {
        return false;
    };
    let (Some(hpos), Some(dpos)) = (
        runner.creature_of(hand_id).map(|c| c.data.object.position()),
        runner.creature_of(disc_id).map(|c| c.data.object.position()),
    ) else {
        return false;
    };
    let dx = hpos[0] - dpos[0];
    let dy = hpos[1] - dpos[1];
    let dist_sq = dx * dx + dy * dy;
    if dist_sq >= MIN_CABIN_SEPARATION_M * MIN_CABIN_SEPARATION_M {
        return false;
    }
    if let Some(area) = runner.server.area.as_mut() {
        area.set_position(
            ObjectId(disc_id),
            EBO_DISCIPLE_POS.map(f32::to_bits),
            true,
        );
        if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(disc_id)) {
            c.data
                .object
                .set_orientation(EBO_DISCIPLE_FACING.map(f32::to_bits));
        }
    }
    true
}

/// Module-entry / save-load hook called from `phase_a::ensure_module_spawns` on every area load.
///
/// 100% idempotent; returns the number of newly recruited or spawned companion records.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_MIKAL_TEACH, build_mikal_teach_dlg());
    d.register_custom_dlg(DLG_HAND_WELCOME, build_handmaiden_welcome_dlg());
    d.register_custom_dlg(DLG_MIKAL_WELCOME, build_mikal_welcome_dlg());

    if runner.server.classic_vanilla_only {
        return 0;
    }

    let mut actions = 0usize;

    // 1. Handmaiden universal recruitment / latch
    if is_npc_available(runner, NPC_HANDMAIDEN) {
        if get_global(runner, GLOBAL_HAND_JOINED) == 0 {
            set_global(runner, GLOBAL_HAND_JOINED, 2);
        }
    } else if should_universal_recruit_handmaiden(runner)
        && recruit_companion_by_template(runner, NPC_HANDMAIDEN, TPL_HANDMAIDEN)
    {
        set_global(runner, GLOBAL_HAND_JOINED, 1);
        actions += 1;
    }

    // 2. Mikal (Disciple) universal recruitment / latch
    if is_npc_available(runner, NPC_DISCIPLE) {
        if get_global(runner, GLOBAL_MIKAL_JOINED) == 0 {
            set_global(runner, GLOBAL_MIKAL_JOINED, 2);
        }
        if read_retail_number(runner, RETAIL_DISCIPLE_JOINED) == 0 {
            set_retail_number(runner, RETAIL_DISCIPLE_JOINED, 1);
        }
    } else if should_universal_recruit_mikal(runner)
        && recruit_companion_by_template(runner, NPC_DISCIPLE, TPL_DISCIPLE)
    {
        set_retail_number(runner, RETAIL_DISCIPLE_JOINED, 1);
        set_global(runner, GLOBAL_MIKAL_JOINED, 1);
        actions += 1;
    }

    // 3. Ebon Hawk (`003ebo`) cabin presence & spatial separation guarantee
    let module = active_module_lower(runner);
    if module == "003ebo" {
        if is_npc_available(runner, NPC_HANDMAIDEN)
            && ensure_ebon_hawk_companion_spawned(
                runner,
                NPC_HANDMAIDEN,
                b"handmaiden",
                EBO_HANDMAIDEN_POS,
                EBO_HANDMAIDEN_FACING,
            )
        {
            actions += 1;
        }
        if is_npc_available(runner, NPC_DISCIPLE)
            && ensure_ebon_hawk_companion_spawned(
                runner,
                NPC_DISCIPLE,
                b"disciple",
                EBO_DISCIPLE_POS,
                EBO_DISCIPLE_FACING,
            )
        {
            actions += 1;
        }
        let _ = enforce_ebon_hawk_cabin_separation(runner);
    }

    actions
}

// =================================================================================================
// 5. Custom Dialogue & Object Script Dispatcher (`dialogue::run_vm` & `script::Runner::run_script`)
// =================================================================================================

fn check_handmaiden_party_member_in_range(runner: &Runner) -> i32 {
    if runner.server.party.creature_of_npc(NPC_HANDMAIDEN).is_none() {
        return 0;
    }
    let Some(hand_id) = find_creature_by_tag(runner, b"handmaiden") else {
        return 0;
    };
    let Some(pc_id) = exile_pc(runner) else {
        return 1;
    };
    let (Some(hp), Some(pp)) = (
        runner.creature_of(hand_id).map(|c| c.data.object.position()),
        runner.creature_of(pc_id).map(|c| c.data.object.position()),
    ) else {
        return 1;
    };
    let dx = hp[0] - pp[0];
    let dy = hp[1] - pp[1];
    let dz = hp[2] - pp[2];
    i32::from(dx * dx + dy * dy + dz * dz <= 100.0)
}

/// Dispatches custom conditionals & actions for `dual_companions` inside `dialogue::run_vm`.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        // Pure-vanilla `scripts.bif::c_con_handmaidpm` checks `000_Disciple_Joined == 0`,
        // silencing Handmaiden whenever Mikal has joined. In Redeemed mode, mirror TSLRCM's
        // clean fix: active party membership + 10 m proximity only!
        "c_con_handmaidpm" if !runner.server.classic_vanilla_only => {
            Some(Some(check_handmaiden_party_member_in_range(runner)))
        }
        S_MKL_CAN_TCH => Some(Some(i32::from(is_mikal_teaching_available(runner)))),
        S_MKL_CHK_BOTH => {
            let ok = exile_effective_intelligence(runner) >= MIKAL_TEACH_MIN_INT
                && exile_effective_wisdom(runner) >= MIKAL_TEACH_MIN_WIS;
            Some(Some(i32::from(ok)))
        }
        S_MKL_CHK_INT14 => Some(Some(i32::from(
            exile_effective_intelligence(runner) >= MIKAL_TEACH_MIN_INT,
        ))),
        S_MKL_CHK_WIS14 => Some(Some(i32::from(
            exile_effective_wisdom(runner) >= MIKAL_TEACH_MIN_WIS,
        ))),
        S_MKL_CHK_INF60 => Some(Some(i32::from(has_mikal_influence_mastery(runner)))),
        S_MKL_ACT_GRANT => {
            commit_tactical_precognition(runner, owner, false);
            Some(None)
        }
        S_MKL_ACT_GR_WI => {
            commit_tactical_precognition(runner, owner, true);
            Some(None)
        }
        S_HND_WLC_CHK => {
            let show = !runner.server.classic_vanilla_only
                && active_module_lower(runner) == "003ebo"
                && get_global(runner, GLOBAL_HAND_JOINED) == 1;
            Some(Some(i32::from(show)))
        }
        S_HND_WLC_ACT => {
            if get_global(runner, GLOBAL_HAND_JOINED) == 1 {
                set_global(runner, GLOBAL_HAND_JOINED, 2);
            }
            Some(None)
        }
        S_MKL_WLC_CHK => {
            let show = !runner.server.classic_vanilla_only
                && active_module_lower(runner) == "003ebo"
                && get_global(runner, GLOBAL_MIKAL_JOINED) == 1;
            Some(Some(i32::from(show)))
        }
        S_MKL_WLC_ACT => {
            if get_global(runner, GLOBAL_MIKAL_JOINED) == 1 {
                set_global(runner, GLOBAL_MIKAL_JOINED, 2);
            }
            Some(None)
        }
        _ => None,
    }
}

/// Dispatches custom object scripts for `dual_companions` inside `Runner::run_script` and `dialogue::run_vm`.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_MIKAL_TEACH {
        return false;
    }
    let Some(pc) = exile_pc(runner) else {
        return true;
    };
    let owner = find_creature_by_tag(runner, b"disciple").unwrap_or(self_object);
    let mut args = vec![
        Value::Object(pc),
        Value::String(DLG_MIKAL_TEACH.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(owner, "ActionStartConversation", &args, None);
    true
}

// =================================================================================================
// 6. Programmatic DLG Builders & In-Memory Retail DLG Patchers (100% Pure ASCII, Rule 10 Clean)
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

/// Constructs a Rule-10-compliant dialogue node (`sound = [0; 16]`, `no_vo = 1`, zero recycled VO).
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

// Shared pure-ASCII prose for Mikal's Tactical Precognition lesson.
const MIKAL_TOPIC_PROMPT: &str =
    "[Tactical Precognition] Mikal -- you study the Republic's wars as repeating cycles. Can that pattern recognition be turned into a combat discipline?";
const MIKAL_E0_TEXT: &str =
    "A sharp question. In the archives on Coruscant and Dantooine, I mapped how the Great Sith War bred the Mandalorian Wars, and how those bred the Jedi Civil War. Every conflict repeats the same structural faults -- overextension, blind flanks, hesitation after an echo of fear. I have wondered whether the same architecture holds at the scale of a single duel.";
const MIKAL_E1_TEXT: &str =
    "Exactly. Echani battle precognition feels an opponent's poise to turn blows aside. Tactical precognition is its mirror: reading the causal sequence behind an enemy's training, footing, and Force echo so your strike arrives where their guard is about to fail. Before I drill the notation with you, tell me -- what makes a cycle repeat in a fight?";
const MIKAL_E_NOTYET_TEXT: &str =
    "Do not rush it. Tactical precognition demands either a keen analytical mind, clear awareness of the Force's echoes, or enough shared battles for me to calibrate the drills to your stance. Sharpen your Intellect or Wisdom -- or travel with me longer -- and I will teach you everything I have mapped.";
const MIKAL_E_EARNED_TEXT: &str =
    "That is the heart of it. Let me mark the counter-angles and cadence intervals on the deck -- watch how each historical doctrine collapses into three predictable recovery vectors. Once your mind calculates the seam instead of chasing steel, your strikes land faster than reflex alone ever could. Ready to lock the discipline in?";
const MIKAL_E_BOTH_TEXT: &str =
    "Yes -- mind and Force reading the same current from opposite banks. That is why the Republic's wars keep echoing outward into the dark beyond the Rim: neither strategy nor the Force moves alone. Hold both in view during battle, and every recovery stance becomes a confession. Shall we run the full Tactical Precognition drill now?";
const MIKAL_E_DONE_STD_TEXT: &str =
    "Well executed. You are no longer chasing your opponent's weapon -- you are striking the gap their own cycle creates. Keep that clarity sharp; whatever waits beyond the Rim is counting on us repeating old mistakes. [Gained Feat: Tactical Precognition -- positive Intelligence modifier added to Attack Bonus.]";
const MIKAL_E_DONE_BOTH_TEXT: &str =
    "Remarkable. Even the battle-masters at Dantooine rarely fused cold analysis with Force resonance that cleanly. Carry that discipline into what comes next -- history is about to test whether any of us can break its cycle. [Gained Feat: Tactical Precognition -- positive Intelligence modifier added to Attack Bonus.]";

const MIKAL_R0_BRIANNA: &str =
    "Brianna reads a fighter's stance through instinct to deflect blows. You are talking about reading the pattern before the blade even commits.";
const MIKAL_R1_PRAGMATIC: &str =
    "History is dead parchment until it proves itself, Mikal. Show me how old campaigns help me land a strike.";
const MIKAL_R_LATER: &str = "Not right now. We can return to this later.";
const MIKAL_R_BOTH: &str =
    "[Intelligence 14 / Wisdom 14] Both memory and the Force. A fighter repeats the habits that kept them alive before, and the Force echoes that intent a heartbeat before muscle obeys. Read the habit with the mind, hear the echo in the Force, and their defense is already open.";
const MIKAL_R_INT: &str =
    "[Intelligence 14] Economy of motion and institutional habit. Every school -- Republic trooper, Mandalorian raider, Sith assassin -- drills fixed recovery chains. Once you identify the first link in their sequence, you already know where their footing leaves an exposed seam two beats later.";
const MIKAL_R_WIS: &str =
    "[Wisdom 14] Echoes. No one fights only in the present moment -- they carry every battle they survived into their stance. When you quiet your thoughts and listen to the Force around them, you feel the intent crystallize before the strike is even chosen.";
const MIKAL_R_INF: &str =
    "[Influence] Walk me through your Republic War College notations, Mikal. You have watched how I fight across these worlds -- map the openings with me directly.";
const MIKAL_R_NOTYET: &str =
    "I am still piecing those patterns together. What do I need to sharpen first?";
const MIKAL_R_NOTYET_ACK: &str = "Fair enough. I will come back when I am ready.";
const MIKAL_R_COMMIT_STD: &str =
    "Show me the full sequence. Let us drill Tactical Precognition until it is second nature.";
const MIKAL_R_COMMIT_BOTH: &str =
    "Begin the drill. Let us turn that pattern into precision.";
const MIKAL_R_DEFER: &str =
    "Hold off for now -- let me weigh what you said before we train.";
const MIKAL_R_CLOSE: &str = "Thank you, Mikal. That clarity will matter before this is over.";

/// Appends Mikal's complete Tactical Precognition subtree into `dlg`, returning the index of the
/// root reply (`MIKAL_TOPIC_PROMPT`) that can be linked from any hub entry with `S_MKL_CAN_TCH`.
fn append_mikal_teach_branch(dlg: &mut Dlg) -> u32 {
    let e_base = dlg.entries.len() as u32;
    let r_base = dlg.replies.len() as u32;

    let e0 = e_base;
    let e1 = e_base + 1;
    let e_notyet = e_base + 2;
    let e_earned = e_base + 3;
    let e_both = e_base + 4;
    let e_done_std = e_base + 5;
    let e_done_both = e_base + 6;

    let r_topic = r_base;
    let r_brianna = r_base + 1;
    let r_pragmatic = r_base + 2;
    let r_later = r_base + 3;
    let r_both = r_base + 4;
    let r_int = r_base + 5;
    let r_wis = r_base + 6;
    let r_inf = r_base + 7;
    let r_notyet = r_base + 8;
    let r_notyet_ack = r_base + 9;
    let r_commit_std = r_base + 10;
    let r_commit_both = r_base + 11;
    let r_defer = r_base + 12;
    let r_close = r_base + 13;

    dlg.entries.extend([
        entry_node(
            "",
            MIKAL_E0_TEXT,
            "",
            vec![rlink(r_brianna), rlink(r_pragmatic), rlink(r_later)],
        ),
        entry_node(
            "",
            MIKAL_E1_TEXT,
            "",
            vec![
                link(r_both, S_MKL_CHK_BOTH),
                link(r_int, S_MKL_CHK_INT14),
                link(r_wis, S_MKL_CHK_WIS14),
                link(r_inf, S_MKL_CHK_INF60),
                rlink(r_notyet),
                rlink(r_later),
            ],
        ),
        entry_node("", MIKAL_E_NOTYET_TEXT, "", vec![rlink(r_notyet_ack)]),
        entry_node(
            "",
            MIKAL_E_EARNED_TEXT,
            "",
            vec![rlink(r_commit_std), rlink(r_defer)],
        ),
        entry_node(
            "",
            MIKAL_E_BOTH_TEXT,
            "",
            vec![rlink(r_commit_both), rlink(r_defer)],
        ),
        entry_node("", MIKAL_E_DONE_STD_TEXT, "", vec![rlink(r_close)]),
        entry_node("", MIKAL_E_DONE_BOTH_TEXT, "", vec![rlink(r_close)]),
    ]);

    dlg.replies.extend([
        reply_node(MIKAL_TOPIC_PROMPT, "", vec![rlink(e0)]),
        reply_node(MIKAL_R0_BRIANNA, "", vec![rlink(e1)]),
        reply_node(MIKAL_R1_PRAGMATIC, "", vec![rlink(e1)]),
        reply_node(MIKAL_R_LATER, "", vec![]),
        reply_node(MIKAL_R_BOTH, "", vec![rlink(e_both)]),
        reply_node(MIKAL_R_INT, "", vec![rlink(e_earned)]),
        reply_node(MIKAL_R_WIS, "", vec![rlink(e_earned)]),
        reply_node(MIKAL_R_INF, "", vec![rlink(e_earned)]),
        reply_node(MIKAL_R_NOTYET, "", vec![rlink(e_notyet)]),
        reply_node(MIKAL_R_NOTYET_ACK, "", vec![]),
        // REAL commit NWScript actions live strictly on player confirmation replies (Escape-safe!)
        reply_node(MIKAL_R_COMMIT_STD, S_MKL_ACT_GRANT, vec![rlink(e_done_std)]),
        reply_node(MIKAL_R_COMMIT_BOTH, S_MKL_ACT_GR_WI, vec![rlink(e_done_both)]),
        reply_node(MIKAL_R_DEFER, "", vec![]),
        reply_node(MIKAL_R_CLOSE, "", vec![]),
    ]);

    dlg.entry_count = dlg.entries.len() as u32;
    dlg.reply_count = dlg.replies.len() as u32;
    r_topic
}

/// Planned Rule 10 VO manifest entry for Lane C's bespoke Orpheus-3B + `LIP V1.0` queue.
/// Live DLG nodes strictly keep `sound = [0; 16]` (`no_vo = 1`) as a staging placeholder (zero
/// recycled mismatched retail speech, zero canonical voice cloning).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualCompanionsVoEntry {
    pub resref: &'static str,
    pub speaker: &'static str,
    pub direction: &'static str,
    pub text: &'static str,
}

const MIKAL_ALREADY_TEXT: &str =
    "You already carry the Tactical Precognition notation I mapped. Trust the pattern in the middle of the fight.";
const HAND_WLC_E0_TEXT: &str =
    "I boarded the Ebon Hawk before you cleared Telos orbit. My sisters answer to Atris's walls, but the echoes following you demand a witness who walks beside you rather than behind ice. I will take quarters in the cargo hold -- call on me whenever you need an Echani blade.";
const HAND_WLC_E1_TEXT: &str =
    "Then we understand one another. When you have time in the cargo hold, we can spar as well -- Echani form reveals truths that words conceal.";
const MIKAL_WLC_E0_TEXT: &str =
    "I secured passage onto the Ebon Hawk after our meeting beneath the Dantooine Enclave. The Republic's archives show the same fracture lines spreading across every sector you have touched -- I want to study them from your side, not from a distant desk in Khoonda. I have set up my notes in the medical bay.";
const MIKAL_WLC_E1_TEXT: &str =
    "Thank you. Whenever we are between worlds, speak with me in the medical bay -- I have been cross-referencing Republic campaign cycles that may sharpen how you read an opponent in battle.";

/// Returns all 12 custom spoken NPC lines in `dual_companions.rs` with stakes-matched emotional
/// acting direction notes (Rule 10 manifest for Lane C).
pub fn dual_companions_vo_manifest() -> [DualCompanionsVoEntry; 12] {
    [
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_01",
            speaker: "disciple",
            direction: "Thoughtful, grounded scholarly focus warming with quiet discovery as he links Brianna's Echani art to Republic archive patterns.",
            text: MIKAL_E0_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_02",
            speaker: "disciple",
            direction: "Engaged, rising quiet urgency -- historian leaning over star-charts, lucidity edged with dread at repeating galactic Cycles.",
            text: MIKAL_E1_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_03",
            speaker: "disciple",
            direction: "Steady, encouraging, matter-of-fact patience -- zero condescension, honest assessment of what insight or trust is still missing.",
            text: MIKAL_E_NOTYET_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_04",
            speaker: "disciple",
            direction: "Crisp, earnest tactical clarity -- decisive spark of conviction as he shares his strike-window notation.",
            text: MIKAL_E_EARNED_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_05",
            speaker: "disciple",
            direction: "Hushed awe and intense intellectual breakthrough -- deeply moved that the Exile unified history and Force resonance in one insight.",
            text: MIKAL_E_BOTH_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_06",
            speaker: "disciple",
            direction: "Calm, assured satisfaction after a disciplined drill -- grounded respect, understated warmth.",
            text: MIKAL_E_DONE_STD_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_07",
            speaker: "disciple",
            direction: "Solemn, deeply felt resolve -- witness to history turning on a blade's edge, intense yet controlled without melodrama.",
            text: MIKAL_E_DONE_BOTH_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_vo_08",
            speaker: "disciple",
            direction: "Routine shipboard check-in -- naturally casual, warm matter-of-fact reminder with zero melodrama.",
            text: MIKAL_ALREADY_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_wlc_01",
            speaker: "disciple",
            direction: "Sincere, determined Republic scholar -- calm urgency explaining why he boarded the Hawk in person.",
            text: MIKAL_WLC_E0_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_mkl_wlc_02",
            speaker: "disciple",
            direction: "Routine friendly courtesy -- natural, grounded shipboard invitation to talk in the medical bay.",
            text: MIKAL_WLC_E1_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_hnd_wlc_01",
            speaker: "handmaiden",
            direction: "Poised, resolute Echani composure -- controlled intensity beneath disciplined stillness, firm oath of loyalty.",
            text: HAND_WLC_E0_TEXT,
        },
        DualCompanionsVoEntry {
            resref: "pr_hnd_wlc_02",
            speaker: "handmaiden",
            direction: "Routine Echani formality -- calm, measured martial readiness inviting sparring in the cargo hold.",
            text: HAND_WLC_E1_TEXT,
        },
    ]
}

/// Standalone fallback DLG (`pr_mikal_teach`) for Mikal's Tactical Precognition lesson.
pub fn build_mikal_teach_dlg() -> Dlg {
    let mut d = make_dlg(DLG_MIKAL_TEACH, vec![], vec![], vec![]);
    let _r_topic = append_mikal_teach_branch(&mut d);
    // Start directly at E0 (gated by S_MKL_CAN_TCH) with a fallback E_DONE notice if already taught.
    let e_already = d.entries.len() as u32;
    let r_already = d.replies.len() as u32;
    d.entries.push(entry_node(
        "",
        MIKAL_ALREADY_TEXT,
        "",
        vec![rlink(r_already)],
    ));
    d.replies.push(reply_node("I will keep it sharp.", "", vec![]));
    d.entry_count = d.entries.len() as u32;
    d.reply_count = d.replies.len() as u32;
    d.starting = vec![link(0, S_MKL_CAN_TCH), rlink(e_already)];
    d.starting_count = d.starting.len() as u32;
    d
}

/// Standalone catch-up stowaway greeting DLG (`pr_hand_join`) for Handmaiden on `003ebo`.
pub fn build_handmaiden_welcome_dlg() -> Dlg {
    let entries = vec![
        entry_node("", HAND_WLC_E0_TEXT, "", vec![rlink(0), rlink(1)]),
        entry_node("", HAND_WLC_E1_TEXT, "", vec![rlink(2)]),
    ];
    let replies = vec![
        reply_node(
            "You are welcome aboard, Brianna. We will need every steady ally we can find.",
            S_HND_WLC_ACT,
            vec![rlink(1)],
        ),
        reply_node(
            "Stay out of trouble in the cargo hold and pull your weight when the time comes.",
            S_HND_WLC_ACT,
            vec![rlink(1)],
        ),
        reply_node("I will speak with you again shortly.", "", vec![]),
    ];
    make_dlg(DLG_HAND_WELCOME, vec![rlink(0)], entries, replies)
}

/// Standalone catch-up boarding greeting DLG (`pr_mikal_join`) for Mikal on `003ebo`.
pub fn build_mikal_welcome_dlg() -> Dlg {
    let entries = vec![
        entry_node("", MIKAL_WLC_E0_TEXT, "", vec![rlink(0), rlink(1)]),
        entry_node("", MIKAL_WLC_E1_TEXT, "", vec![rlink(2)]),
    ];
    let replies = vec![
        reply_node(
            "Glad to have you aboard, Mikal. A historian's eyes will help us see what the Jedi missed.",
            S_MKL_WLC_ACT,
            vec![rlink(1)],
        ),
        reply_node(
            "Keep your Republic reports concise and stay ready for a fight.",
            S_MKL_WLC_ACT,
            vec![rlink(1)],
        ),
        reply_node("We will talk again soon.", "", vec![]),
    ];
    make_dlg(DLG_MIKAL_WELCOME, vec![rlink(0)], entries, replies)
}

fn insert_before_last_reply(entry: &mut Node, new_link: Link) {
    let pos = entry.links.len().saturating_sub(1);
    entry.links.insert(pos, new_link);
    entry.link_count = entry.links.len() as u32;
}

fn has_active_script(links: &[Link], script_name: &str) -> bool {
    links
        .iter()
        .any(|l| res_text(&l.active).eq_ignore_ascii_case(script_name))
}

/// Strips the retail `c_ismale` gate on `950cor/holorec.dlg` links targeting Handmaiden's
/// stowaway entry (`E79`) so Female Exiles recruit Handmaiden cleanly via the full retail scene.
fn patch_holorec_dlg(vanilla: &Dlg) -> Option<Dlg> {
    let mut patched = vanilla.clone();
    let mut changed = false;
    for reply in &mut patched.replies {
        if reply.links.len() < 2 {
            continue;
        }
        for l in &mut reply.links {
            if l.index == 79 && res_text(&l.active).eq_ignore_ascii_case("c_ismale") {
                l.active = [0; 16];
                changed = true;
            }
        }
    }
    changed.then_some(patched)
}

/// Strips the retail `c_isfemale` gate on `610dan/disc_enc.dlg` reply branches that have a
/// fallback link (Mikal's `E26` join offer & `E41` holocron help), allowing Male Exiles to
/// recruit Mikal organically via retail `a_disc_join`.
fn patch_disc_enc_dlg(vanilla: &Dlg) -> Option<Dlg> {
    let mut patched = vanilla.clone();
    let mut changed = false;
    for reply in &mut patched.replies {
        if reply.links.len() < 2 {
            continue;
        }
        for l in &mut reply.links {
            if res_text(&l.active).eq_ignore_ascii_case("c_isfemale") {
                l.active = [0; 16];
                changed = true;
            }
        }
    }
    changed.then_some(patched)
}

/// Patches retail `disciple.dlg` (verified identical hub indices across both Vanilla BIF and
/// TSLRCM Override: `E41` main hub + `E42`/`E43`/`E338` "I had some questions." hubs) to inject:
/// 1. Mikal's `Tactical Precognition` (`0x10f`) Socratic teaching branch (`S_MKL_CAN_TCH`).
/// 2. One-shot catch-up arrival greeting (`S_MKL_WLC_CHK`) for pre-existing Male saves.
fn patch_disciple_dlg(vanilla: &Dlg) -> Option<Dlg> {
    let hub_idx = 41usize;
    if vanilla.entries.len() <= hub_idx {
        return None;
    }
    if has_active_script(&vanilla.entries[hub_idx].links, S_MKL_CAN_TCH) {
        return Some(vanilla.clone());
    }
    let mut patched = vanilla.clone();
    let r_topic = append_mikal_teach_branch(&mut patched);

    // Also attach the one-shot catch-up arrival branch for pre-existing Male saves.
    let e_wlc = patched.entries.len() as u32;
    let r_wlc_prompt = patched.replies.len() as u32;
    let r_wlc_ok = r_wlc_prompt + 1;
    patched.entries.push(entry_node(
        "",
        "I secured passage onto the Ebon Hawk after our meeting beneath the Dantooine Enclave. The Republic's archives show the same fracture lines spreading across every sector you have touched -- I want to study them from your side. Speak with me here in the medical bay whenever you wish to go over my tactical cycle notes.",
        "",
        vec![rlink(r_wlc_ok)],
    ));
    patched.replies.push(reply_node(
        "How did you end up aboard the Ebon Hawk, Mikal?",
        "",
        vec![rlink(e_wlc)],
    ));
    patched.replies.push(reply_node(
        "Glad to have your eyes on this, Mikal.",
        S_MKL_WLC_ACT,
        vec![],
    ));
    patched.entry_count = patched.entries.len() as u32;
    patched.reply_count = patched.replies.len() as u32;

    // Attach Tactical Precognition + catch-up greeting to E41 (main hub) and E42/E43/E338 ("I had some questions.")
    insert_before_last_reply(&mut patched.entries[hub_idx], link(r_wlc_prompt, S_MKL_WLC_CHK));
    insert_before_last_reply(&mut patched.entries[hub_idx], link(r_topic, S_MKL_CAN_TCH));

    for &sub_hub in &[42usize, 43usize, 338usize] {
        if sub_hub < patched.entries.len()
            && !has_active_script(&patched.entries[sub_hub].links, S_MKL_CAN_TCH)
        {
            insert_before_last_reply(&mut patched.entries[sub_hub], link(r_topic, S_MKL_CAN_TCH));
        }
    }
    Some(patched)
}

/// Patches retail `handmaiden.dlg` (verified hub `E33` across both Vanilla BIF and TSLRCM
/// Override) with a one-shot catch-up stowaway greeting (`S_HND_WLC_CHK`) for pre-existing Female
/// saves rescued past Telos Polar Academy.
fn patch_handmaiden_dlg(vanilla: &Dlg) -> Option<Dlg> {
    let hub_idx = 33usize;
    if vanilla.entries.len() <= hub_idx {
        return None;
    }
    if has_active_script(&vanilla.entries[hub_idx].links, S_HND_WLC_CHK) {
        return Some(vanilla.clone());
    }
    let mut patched = vanilla.clone();
    let e_wlc = patched.entries.len() as u32;
    let r_wlc_prompt = patched.replies.len() as u32;
    let r_wlc_ok = r_wlc_prompt + 1;
    patched.entries.push(entry_node(
        "",
        "I stowed aboard before you broke Telos orbit. My sisters stay sealed behind Atris's ice, but the echoes trailing you cannot be judged from afar. I have taken quarters in the cargo hold -- call on me when you need an Echani warrior at your flank.",
        "",
        vec![rlink(r_wlc_ok)],
    ));
    patched.replies.push(reply_node(
        "How did you come aboard the Ebon Hawk after we left Atris's academy?",
        "",
        vec![rlink(e_wlc)],
    ));
    patched.replies.push(reply_node(
        "You are welcome aboard, Brianna. We will need your discipline.",
        S_HND_WLC_ACT,
        vec![],
    ));
    patched.entry_count = patched.entries.len() as u32;
    patched.reply_count = patched.replies.len() as u32;

    insert_before_last_reply(&mut patched.entries[hub_idx], link(r_wlc_prompt, S_HND_WLC_CHK));
    Some(patched)
}

/// Live `dialogue::load` hook: patches retail `holorec`, `disc_enc`, `disciple`, and `handmaiden`
/// dialogues strictly in memory (zero disk edits, 100% idempotent, bypassed in classic vanilla).
pub fn patch_dialogue_if_needed(
    resref_lower: &str,
    vanilla: &Dlg,
    runner: &Runner,
) -> Option<Dlg> {
    if runner.server.classic_vanilla_only {
        return None;
    }
    match resref_lower {
        "holorec" => patch_holorec_dlg(vanilla),
        "disc_enc" => patch_disc_enc_dlg(vanilla),
        "disciple" => patch_disciple_dlg(vanilla),
        "handmaiden" => patch_handmaiden_dlg(vanilla),
        _ => None,
    }
}

// =================================================================================================
// 7. Comprehensive Unit & Live Retail Verification Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Quiet, Runner};
    use crate::server::Server;
    use tsl_nwscript::commands::globals::{EXTENDED_SLOT_BASE, KIND_NUMBER};

    fn bare_runner(module: &str, gender: u8, int_score: u8, wis_score: u8) -> Runner {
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
        pc.object.area = area_id;
        pc.object.tag = b"exile".to_vec();
        pc.object.set_position(EBO_DISCIPLE_POS.map(f32::to_bits), false);
        pc.player_created = 1;
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.stats.gender = gender;
        // GFF ability order verified in torment_philosophy.rs: [STR, DEX, INT, WIS, CON, CHA]
        pc.stats.abilities = [10, 10, int_score, wis_score, 10, 10];
        pc.object.max_hp = 120;
        pc.object.current_hp = 120;
        pc.current_hit_points_read = 120;
        let walker = tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: walker,
            })),
        );
        area.add_to_list(pc_id);
        server.area = Some(area);
        server.party.creatures.push(pc_id.0);
        server.party.npcs.push(-1);
        server.party.controlled = Some(pc_id.0);
        let mut r = Runner::new(
            server,
            tsl_nwscript::nss::Definitions::parse("").unwrap(),
        );
        r.server.dialogue.client_known_below = u32::MAX;
        ensure_party_table(&mut r);
        ensure_globals(&mut r);
        r
    }

    fn step_dlg(r: &mut Runner, q: &mut Quiet, owner: u32) {
        r.server.dialogue.client_known_below = u32::MAX;
        crate::dialogue::skip(r, owner);
        crate::dialogue::update(r, q);
    }

    fn steam_install_dir() -> Option<std::path::PathBuf> {
        for root in [
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            r"C:\Program Files\Steam\steamapps\common\Knights of the Old Republic II",
            r"D:\Steam\steamapps\common\Knights of the Old Republic II",
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        ] {
            let p = std::path::PathBuf::from(root);
            if p.join("chitin.key").is_file() {
                return Some(p);
            }
        }
        None
    }

    fn assert_dlg_invariants(label: &str, dlg: &Dlg, check_rule10_all: bool) {
        assert!(dlg.ok, "{label}: dlg.ok must be true");
        if check_rule10_all {
            assert_eq!(dlg.end_conversation, [0; 16], "{label}: no blind on-close script");
            assert_eq!(dlg.end_abort, [0; 16], "{label}: no blind on-abort script");
        }
        for (ei, e) in dlg.entries.iter().enumerate() {
            if check_rule10_all {
                assert_eq!(e.sound, [0; 16], "{label} E{ei}: Rule 10 forbids recycled VO");
                assert_eq!(e.no_vo, 1, "{label} E{ei}: custom node must set no_vo = 1");
                if let Some(ref t) = e.text {
                    for (_, bytes) in &t.strings {
                        assert!(
                            bytes.iter().all(|&b| b < 0x80),
                            "{label} E{ei}: non-ASCII byte in prose"
                        );
                    }
                }
            }
            for l in &e.links {
                assert!(
                    (l.index as usize) < dlg.replies.len(),
                    "{label} E{ei} reply link {} out of bounds ({})",
                    l.index,
                    dlg.replies.len()
                );
            }
        }
        for (ri, r) in dlg.replies.iter().enumerate() {
            if check_rule10_all {
                assert_eq!(r.sound, [0; 16], "{label} R{ri}: Rule 10 forbids recycled VO");
                if let Some(ref t) = r.text {
                    for (_, bytes) in &t.strings {
                        assert!(
                            bytes.iter().all(|&b| b < 0x80),
                            "{label} R{ri}: non-ASCII byte in prose"
                        );
                    }
                }
            }
            for l in &r.links {
                assert!(
                    (l.index as usize) < dlg.entries.len(),
                    "{label} R{ri} entry link {} out of bounds ({})",
                    l.index,
                    dlg.entries.len()
                );
            }
        }
    }

    #[test]
    fn globals_route_to_extended_store_with_zero_vanilla_slots_and_strict_ascii_invariants() {
        let r = bare_runner("003ebo", 1, 14, 14);
        assert_eq!(
            r.server.globals.counts(),
            [0, 0, 0, 0],
            "PR_* dual-companion globals MUST consume 0 vanilla slots"
        );
        for key in DUAL_COMPANION_GLOBALS {
            assert!(key.len() <= 21, "{key} exceeds 21 bytes");
            let slot = globals::find(&r.server.globals, key.as_bytes()).expect("registered");
            assert!(
                slot >= EXTENDED_SLOT_BASE,
                "{key} must live in Image::extended"
            );
        }
        assert_eq!(
            r.server.globals.extended_count(KIND_NUMBER),
            DUAL_COMPANION_GLOBALS.len()
        );
        assert_dlg_invariants("pr_mikal_teach", &build_mikal_teach_dlg(), true);
        assert_dlg_invariants("pr_hand_join", &build_handmaiden_welcome_dlg(), true);
        assert_dlg_invariants("pr_mikal_join", &build_mikal_welcome_dlg(), true);

        let manifest = dual_companions_vo_manifest();
        assert_eq!(manifest.len(), 12);
        let mut seen = std::collections::HashSet::new();
        for entry in manifest {
            assert!(
                !entry.resref.is_empty() && entry.resref.len() <= 16,
                "VO ResRef {} exceeds 16 bytes",
                entry.resref
            );
            assert!(
                entry.resref.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "VO ResRef {} must be lowercase ASCII",
                entry.resref
            );
            assert!(seen.insert(entry.resref), "duplicate VO ResRef {}", entry.resref);
            assert!(!entry.direction.is_empty() && entry.direction.is_ascii());
            assert!(!entry.text.is_empty() && entry.text.is_ascii());
        }
    }

    #[test]
    fn female_exile_recruits_handmaiden_only_after_polar_academy_and_male_path_stays_clean() {
        // 1. Pre-Telos Female Exile on Peragus / early Ebon Hawk: must NOT prematurely recruit Handmaiden.
        for pre_mod in ["101per", "201tel", "003ebo"] {
            let mut r = bare_runner(pre_mod, 1, 12, 12);
            assert_eq!(ensure_module_hooks(&mut r), 0, "{pre_mod}: no premature Handmaiden");
            assert!(!is_npc_available(&r, NPC_HANDMAIDEN));
            assert_eq!(get_global(&r, GLOBAL_HAND_JOINED), 0);
        }

        // 2. Post-Polar Female Exile (`262TEL_Escape_Telos = 1`) aboard `003ebo`: recruits & spawns in Cargo Hold!
        let mut r = bare_runner("003ebo", 1, 12, 12);
        set_retail_number(&mut r, RETAIL_ESCAPE_TELOS, 1);
        let added = ensure_module_hooks(&mut r);
        assert!(added >= 1, "post-Polar Female Exile must recruit Handmaiden");
        assert!(is_npc_available(&r, NPC_HANDMAIDEN));
        assert_eq!(get_global(&r, GLOBAL_HAND_JOINED), 1);
        let hand_id = find_creature_by_tag(&r, b"handmaiden").expect("Handmaiden spawned on 003ebo");
        let hpos = r.creature_of(hand_id).unwrap().data.object.position();
        assert!((hpos[0] - EBO_HANDMAIDEN_POS[0]).abs() < 0.01);
        assert!((hpos[1] - EBO_HANDMAIDEN_POS[1]).abs() < 0.01);
        // Second call is strictly idempotent.
        assert_eq!(ensure_module_hooks(&mut r), 0);

        // 3. Male Exile who already recruited Handmaiden organically: silently latches 2, never duplicates.
        let mut rm = bare_runner("003ebo", 0, 12, 12);
        assert!(recruit_companion_by_template(&mut rm, NPC_HANDMAIDEN, TPL_HANDMAIDEN));
        let _ = ensure_module_hooks(&mut rm);
        assert_eq!(get_global(&rm, GLOBAL_HAND_JOINED), 2);
        assert_eq!(ensure_module_hooks(&mut rm), 0);
    }

    #[test]
    fn male_exile_recruits_mikal_past_610dan_and_cabins_never_overlap_on_003ebo() {
        // 1. Male Exile on 003ebo BEFORE Dantooine: must NOT prematurely recruit Mikal.
        //    Also visiting Crystal Cave (`604DAN_Vrook_Status = 1`) before `610dan` MUST NOT
        //    prematurely recruit Mikal!
        let mut r = bare_runner("003ebo", 0, 12, 12);
        set_retail_number(&mut r, RETAIL_ESCAPE_TELOS, 1);
        set_retail_number(&mut r, RETAIL_VROOK_STATUS, 1);
        let _ = ensure_module_hooks(&mut r);
        assert!(is_npc_available(&r, NPC_HANDMAIDEN));
        assert!(
            !is_npc_available(&r, NPC_DISCIPLE),
            "604DAN_Vrook_Status alone must NOT prematurely recruit Mikal before 610dan"
        );

        // 1b. Pure-vanilla pre-existing Male save (`000_Disc_End_1 = 1` from vanilla 610DAN_dlg.erf)
        //     and Boolean `601DAN_Winners = true` (globalcat.2da row 938 Boolean) both trigger catch-up!
        {
            let mut r_van = bare_runner("003ebo", 0, 12, 12);
            set_retail_number(&mut r_van, RETAIL_DISC_END_1, 1);
            assert!(should_universal_recruit_mikal(&r_van));
            assert!(ensure_module_hooks(&mut r_van) >= 1);
            assert!(is_npc_available(&r_van, NPC_DISCIPLE));

            let mut r_bool = bare_runner("003ebo", 0, 12, 12);
            let _ = globals::add(
                &mut r_bool.server.globals,
                RETAIL_KHOONDA_WINNERS.as_bytes(),
                globals::KIND_BOOLEAN,
            );
            globals::set_value_boolean(
                &mut r_bool.server.globals,
                RETAIL_KHOONDA_WINNERS.as_bytes(),
                1,
            );
            assert!(
                should_universal_recruit_mikal(&r_bool),
                "Boolean global 601DAN_Winners=true must trigger Mikal catch-up"
            );
        }

        // 2. Existing Male save who already met Mikal in 610dan (`000_Disciple_Found = 1`):
        //    entering 003ebo recruits Mikal into Medical Bay while Handmaiden stays in Cargo Hold!
        set_retail_number(&mut r, RETAIL_DISCIPLE_FOUND, 1);
        let added = ensure_module_hooks(&mut r);
        assert!(added >= 1, "post-610dan Male save must recruit Mikal");
        assert!(has_both_handmaiden_and_mikal(&r));
        assert_eq!(read_retail_number(&r, RETAIL_DISCIPLE_JOINED), 1);
        assert_eq!(get_global(&r, GLOBAL_MIKAL_JOINED), 1);

        let hand_id = find_creature_by_tag(&r, b"handmaiden").expect("Handmaiden in Cargo Hold");
        let disc_id = find_creature_by_tag(&r, b"disciple").expect("Mikal in Medical Bay");
        let hp = r.creature_of(hand_id).unwrap().data.object.position();
        let dp = r.creature_of(disc_id).unwrap().data.object.position();
        let dist = ((hp[0] - dp[0]).powi(2) + (hp[1] - dp[1]).powi(2)).sqrt();
        assert!(
            dist > 13.0,
            "Handmaiden and Mikal must spawn >13 m apart in separate cabins, got {dist:.2} m"
        );

        // 3. Anti-overlap guard: if a freak save places Disciple on top of Handmaiden, re-entering
        //    003ebo cleanly separates him back to Medical Bay!
        r.server
            .area
            .as_mut()
            .unwrap()
            .set_position(ObjectId(disc_id), hp.map(f32::to_bits), true);
        let _ = ensure_module_hooks(&mut r);
        let dp_fixed = r.creature_of(disc_id).unwrap().data.object.position();
        let dist_fixed = ((hp[0] - dp_fixed[0]).powi(2) + (hp[1] - dp_fixed[1]).powi(2)).sqrt();
        assert!(dist_fixed > 13.0, "anti-overlap guard must restore separation");

        // 4. `c_con_handmaidpm` stays TRUE even after `000_Disciple_Joined == 1`!
        r.server.party.creatures.push(hand_id);
        r.server.party.npcs.push(NPC_HANDMAIDEN);
        let pc_pos = r.creature_of(exile_pc(&r).unwrap()).unwrap().data.object.position();
        r.server
            .area
            .as_mut()
            .unwrap()
            .set_position(ObjectId(hand_id), pc_pos.map(f32::to_bits), true);
        assert_eq!(
            run_custom_dialogue_script(&mut r, "c_con_handmaidpm", hand_id),
            Some(Some(1)),
            "Handmaiden party check must pass even when 000_Disciple_Joined == 1"
        );
    }

    #[test]
    fn mikal_tactical_precognition_enforces_earned_gates_escape_safety_and_idempotent_0x10f_grant() {
        // A. Low-stat (INT 10, WIS 10), default-Influence (50) Exile CANNOT claim 0x10f!
        let mut r_low = bare_runner("003ebo", 0, 10, 10);
        assert!(recruit_companion_by_template(&mut r_low, NPC_DISCIPLE, TPL_DISCIPLE));
        let _ = ensure_module_hooks(&mut r_low);
        let m_low = find_creature_by_tag(&r_low, b"disciple").unwrap();
        let pc_low = exile_pc(&r_low).unwrap();
        assert!(is_mikal_teaching_available(&r_low));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_MKL_CHK_INT14, m_low), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_MKL_CHK_WIS14, m_low), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_MKL_CHK_INF60, m_low), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_MKL_CHK_BOTH, m_low), Some(Some(0)));

        let mut q = Quiet;
        assert!(crate::dialogue::start(&mut r_low, &mut q, m_low, pc_low, DLG_MIKAL_TEACH, 0));
        step_dlg(&mut r_low, &mut q, m_low);
        let v0 = crate::dialogue::view(&mut r_low).expect("E0 shown");
        assert_eq!(v0.entry.as_ref().unwrap().0, 0);
        let link0 = v0.replies.iter().find(|r| r.3).expect("live R0").0;
        crate::dialogue::reply(&mut r_low, &mut q, m_low, crate::dialogue::PLAYER, link0);
        step_dlg(&mut r_low, &mut q, m_low);
        let v1 = crate::dialogue::view(&mut r_low).expect("E1 shown");
        let live1: Vec<_> = v1.replies.iter().filter(|r| r.3).collect();
        // Only R_NOTYET and R_LATER should be live (2 active links, NOT INT/WIS/INF/BOTH)!
        assert_eq!(
            live1.len(),
            2,
            "low-stat default-influence Exile must ONLY see Not-Yet and Exit replies, got {live1:?}"
        );
        // Picking R_NOTYET -> E_NOTYET -> ACK grants NOTHING.
        let link_notyet = live1[0].0;
        crate::dialogue::reply(&mut r_low, &mut q, m_low, crate::dialogue::PLAYER, link_notyet);
        step_dlg(&mut r_low, &mut q, m_low);
        let v_ny = crate::dialogue::view(&mut r_low).expect("E_NOTYET shown");
        let link_ack = v_ny.replies.iter().find(|r| r.3).unwrap().0;
        crate::dialogue::reply(&mut r_low, &mut q, m_low, crate::dialogue::PLAYER, link_ack);
        assert_eq!(get_global(&r_low, GLOBAL_MIKAL_TEACH), 0);
        assert!(!exile_has_tactical_precognition(&r_low));

        // B. High-INT (16) + High-WIS (15) Exile ESCAPE / DEFER ANTI-EXPLOIT TEST:
        let mut r_esc = bare_runner("003ebo", 1, 16, 15);
        assert!(recruit_companion_by_template(&mut r_esc, NPC_DISCIPLE, TPL_DISCIPLE));
        let _ = ensure_module_hooks(&mut r_esc);
        let m_esc = find_creature_by_tag(&r_esc, b"disciple").unwrap();
        let pc_esc = exile_pc(&r_esc).unwrap();
        assert!(crate::dialogue::start(&mut r_esc, &mut q, m_esc, pc_esc, DLG_MIKAL_TEACH, 0));
        step_dlg(&mut r_esc, &mut q, m_esc);
        // E0 -> R0 -> E1 -> R_BOTH (first live reply!) -> E_BOTH -> R_DEFER (second live reply!)
        let v = crate::dialogue::view(&mut r_esc).unwrap();
        crate::dialogue::reply(&mut r_esc, &mut q, m_esc, crate::dialogue::PLAYER, v.replies[0].0);
        step_dlg(&mut r_esc, &mut q, m_esc);
        let v = crate::dialogue::view(&mut r_esc).unwrap();
        let r_both_link = v.replies.iter().find(|r| r.3).unwrap().0;
        crate::dialogue::reply(&mut r_esc, &mut q, m_esc, crate::dialogue::PLAYER, r_both_link);
        step_dlg(&mut r_esc, &mut q, m_esc);
        let v_both = crate::dialogue::view(&mut r_esc).expect("E_BOTH shown");
        assert_eq!(v_both.entry.as_ref().unwrap().0, 4);
        let live_both: Vec<_> = v_both.replies.iter().filter(|r| r.3).collect();
        assert_eq!(live_both.len(), 2);
        // Before clicking commit, feat MUST NOT be granted yet!
        assert_eq!(get_global(&r_esc, GLOBAL_MIKAL_TEACH), 0);
        assert!(!exile_has_tactical_precognition(&r_esc));
        // Click R_DEFER (second live reply) -> ends cleanly with ZERO reward!
        let defer_link = live_both[1].0;
        crate::dialogue::reply(&mut r_esc, &mut q, m_esc, crate::dialogue::PLAYER, defer_link);
        step_dlg(&mut r_esc, &mut q, m_esc);
        assert_eq!(get_global(&r_esc, GLOBAL_MIKAL_TEACH), 0);
        assert!(!exile_has_tactical_precognition(&r_esc));

        // C. Re-open and COMMIT on R_COMMIT_BOTH (first live reply on E_BOTH) -> grants 0x10f + PR_MIKAL_TEACH = 1!
        assert!(crate::dialogue::start(&mut r_esc, &mut q, m_esc, pc_esc, DLG_MIKAL_TEACH, 0));
        step_dlg(&mut r_esc, &mut q, m_esc);
        let v = crate::dialogue::view(&mut r_esc).unwrap();
        crate::dialogue::reply(&mut r_esc, &mut q, m_esc, crate::dialogue::PLAYER, v.replies[0].0);
        step_dlg(&mut r_esc, &mut q, m_esc);
        let v = crate::dialogue::view(&mut r_esc).unwrap();
        let r_both_link = v.replies.iter().find(|r| r.3).unwrap().0;
        crate::dialogue::reply(&mut r_esc, &mut q, m_esc, crate::dialogue::PLAYER, r_both_link);
        step_dlg(&mut r_esc, &mut q, m_esc);
        let v = crate::dialogue::view(&mut r_esc).unwrap();
        let commit_link = v.replies.iter().find(|r| r.3).unwrap().0;
        crate::dialogue::reply(&mut r_esc, &mut q, m_esc, crate::dialogue::PLAYER, commit_link);
        assert_eq!(get_global(&r_esc, GLOBAL_MIKAL_TEACH), 1);
        assert!(
            exile_has_tactical_precognition(&r_esc),
            "Exile MUST have FEAT_TACTICAL_INSIGHT (0x10f) on Runner!"
        );
        assert!(!is_mikal_teaching_available(&r_esc));
        assert!(mikal_influence(&r_esc) >= 58);

        // D. Double-grant / idempotency proof: invoking commit scripts again adds ZERO duplicate feats or influence!
        let inf_after = mikal_influence(&r_esc);
        let _ = run_custom_dialogue_script(&mut r_esc, S_MKL_ACT_GRANT, m_esc);
        let _ = run_custom_dialogue_script(&mut r_esc, S_MKL_ACT_GR_WI, m_esc);
        let feat_count = r_esc
            .creature_of(pc_esc)
            .unwrap()
            .data
            .stats
            .rules
            .feats
            .iter()
            .filter(|&&f| f == FEAT_TACTICAL_INSIGHT)
            .count();
        assert_eq!(feat_count, 1, "0x10f must appear exactly once");
        assert_eq!(mikal_influence(&r_esc), inf_after, "no double influence grant");

        // E. Influence-only path (INT 10, WIS 10, Influence 65): earns 0x10f via Influence branch!
        let mut r_inf = bare_runner("003ebo", 0, 10, 10);
        assert!(recruit_companion_by_template(&mut r_inf, NPC_DISCIPLE, TPL_DISCIPLE));
        r_inf.server.party.table.as_mut().unwrap().influence[NPC_DISCIPLE as usize] = 65;
        let _ = ensure_module_hooks(&mut r_inf);
        let m_inf = find_creature_by_tag(&r_inf, b"disciple").unwrap();
        let pc_inf = exile_pc(&r_inf).unwrap();
        assert!(crate::dialogue::start(&mut r_inf, &mut q, m_inf, pc_inf, DLG_MIKAL_TEACH, 0));
        step_dlg(&mut r_inf, &mut q, m_inf);
        let v = crate::dialogue::view(&mut r_inf).unwrap();
        crate::dialogue::reply(&mut r_inf, &mut q, m_inf, crate::dialogue::PLAYER, v.replies[0].0);
        step_dlg(&mut r_inf, &mut q, m_inf);
        let v = crate::dialogue::view(&mut r_inf).unwrap();
        let inf_link = v.replies.iter().find(|r| r.3).unwrap().0;
        crate::dialogue::reply(&mut r_inf, &mut q, m_inf, crate::dialogue::PLAYER, inf_link);
        step_dlg(&mut r_inf, &mut q, m_inf);
        let v = crate::dialogue::view(&mut r_inf).unwrap();
        let commit_link = v.replies.iter().find(|r| r.3).unwrap().0;
        crate::dialogue::reply(&mut r_inf, &mut q, m_inf, crate::dialogue::PLAYER, commit_link);
        assert_eq!(get_global(&r_inf, GLOBAL_MIKAL_TEACH), 1);
        assert!(exile_has_tactical_precognition(&r_inf));

        // F. Non-Exile party leader guard: even if Atton is controlled when commit runs,
        //    0x10f MUST be granted to the Exile PC and NEVER to Atton!
        let mut r_lead = bare_runner("003ebo", 0, 15, 10);
        let exile_id = exile_pc(&r_lead).unwrap();
        let lead_area = r_lead.server.area.as_ref().unwrap().header.id;
        let atton_id = r_lead.server.ids.allocate(false);
        let mut atton = tsl_world::Creature::new(atton_id);
        atton.object.area = lead_area;
        atton.object.tag = b"atton".to_vec();
        atton.party_member = 1;
        atton.object.max_hp = 80;
        atton.object.current_hp = 80;
        r_lead.server.register_creature(atton, None);
        r_lead.server.party.creatures.push(atton_id.0);
        r_lead.server.party.npcs.push(0);
        r_lead.server.party.controlled = Some(atton_id.0);
        assert_eq!(run_custom_dialogue_script(&mut r_lead, S_MKL_ACT_GRANT, atton_id.0), Some(None));
        assert!(exile_has_tactical_precognition(&r_lead));
        assert!(
            r_lead
                .creature_of(exile_id)
                .unwrap()
                .data
                .stats
                .rules
                .feats
                .contains(&FEAT_TACTICAL_INSIGHT)
        );
        assert!(
            !r_lead
                .creature_of(atton_id.0)
                .unwrap()
                .data
                .stats
                .rules
                .feats
                .contains(&FEAT_TACTICAL_INSIGHT),
            "Atton must NOT steal Exile's Tactical Precognition feat"
        );
    }

    #[test]
    fn retail_dlgs_templates_and_003ebo_walkmesh_grounding_verify_cleanly() {
        let Some(game) = steam_install_dir() else {
            return;
        };
        let install = tsl_formats::install::Install::open(&game).expect("install");
        let mut no_voice = tsl_dialogue::NoAlienVoice;
        let r_ref = bare_runner("003ebo", 1, 14, 14);

        // 1. Verify vanilla 950COR_dlg.erf::holorec.dlg strips c_ismale on E79 idempotently!
        let mut rm_950 = tsl_resman::ResMan::new(&game);
        rm_950.add("MODULES:950COR_dlg", tsl_resman::Kind::Encapsulated, 2).expect("950COR_dlg");
        let bytes = rm_950
            .read("holorec", crate::dialogue::DLG)
            .expect("read holorec")
            .expect("holorec in 950COR_dlg.erf");
        let file = tsl_world::gff::File::new(&bytes).unwrap();
        let holo = Dlg::load(&file, &res("holorec"), true, &mut no_voice);
        let holo_p = patch_dialogue_if_needed("holorec", &holo, &r_ref)
            .expect("vanilla holorec.dlg must patch c_ismale on E79");
        assert_dlg_invariants("950COR/holorec", &holo_p, false);
        for &ri in &[79usize, 96, 97, 98, 99] {
            let link79 = holo_p.replies[ri].links.iter().find(|l| l.index == 79).expect("E79 link");
            assert!(
                res_text(&link79.active).is_empty(),
                "holorec R{ri} -> E79 must no longer require c_ismale"
            );
        }
        assert!(patch_dialogue_if_needed("holorec", &holo_p, &r_ref).is_none());

        // 2. Verify vanilla 610DAN_dlg.erf::disc_enc.dlg strips c_isfemale idempotently!
        let mut rm_610 = tsl_resman::ResMan::new(&game);
        rm_610.add("MODULES:610DAN_dlg", tsl_resman::Kind::Encapsulated, 2).expect("610DAN_dlg");
        let bytes = rm_610
            .read("disc_enc", crate::dialogue::DLG)
            .expect("read disc_enc")
            .expect("disc_enc in 610DAN_dlg.erf");
        let file = tsl_world::gff::File::new(&bytes).unwrap();
        let disc_enc = Dlg::load(&file, &res("disc_enc"), true, &mut no_voice);
        let disc_enc_p = patch_dialogue_if_needed("disc_enc", &disc_enc, &r_ref)
            .expect("vanilla disc_enc.dlg must patch c_isfemale");
        assert_dlg_invariants("610DAN/disc_enc", &disc_enc_p, false);
        for reply in &disc_enc_p.replies {
            if reply.links.len() >= 2 {
                for l in &reply.links {
                    assert!(
                        !res_text(&l.active).eq_ignore_ascii_case("c_isfemale"),
                        "disc_enc multi-link reply still has c_isfemale"
                    );
                }
            }
        }
        assert!(patch_dialogue_if_needed("disc_enc", &disc_enc_p, &r_ref).is_none());

        // 3. Verify BOTH BIF and Override disciple.dlg & handmaiden.dlg patch cleanly & idempotently!
        for dlg_name in ["disciple", "handmaiden"] {
            let bif_bytes = install
                .bif_resource(dlg_name, crate::dialogue::DLG)
                .expect("bif read")
                .expect("bif dlg present");
            let file = tsl_world::gff::File::new(&bif_bytes).unwrap();
            let van = Dlg::load(&file, &res(dlg_name), true, &mut no_voice);
            let p1 = patch_dialogue_if_needed(dlg_name, &van, &r_ref).expect("patched BIF");
            let p2 = patch_dialogue_if_needed(dlg_name, &p1, &r_ref).expect("idempotent BIF");
            assert_eq!(p1.entries.len(), p2.entries.len());
            assert_eq!(p1.replies.len(), p2.replies.len());
            assert_dlg_invariants(&format!("BIF/{dlg_name}"), &p1, false);

            let ov_path = game.join("Override").join(format!("{dlg_name}.dlg"));
            if ov_path.is_file() {
                let ov_bytes = std::fs::read(&ov_path).unwrap();
                let ofile = tsl_world::gff::File::new(&ov_bytes).unwrap();
                let ov = Dlg::load(&ofile, &res(dlg_name), true, &mut no_voice);
                let op1 = patch_dialogue_if_needed(dlg_name, &ov, &r_ref).expect("patched OV");
                let op2 = patch_dialogue_if_needed(dlg_name, &op1, &r_ref).expect("idempotent OV");
                assert_eq!(op1.entries.len(), op2.entries.len());
                assert_eq!(op1.replies.len(), op2.replies.len());
                assert_dlg_invariants(&format!("Override/{dlg_name}"), &op1, false);
            }
        }

        // 4. Verify retail p_handmaiden.utc & p_disciple.utc exist in templates.bif!
        for tpl in [TPL_HANDMAIDEN, TPL_DISCIPLE] {
            let bytes = install
                .bif_resource(tpl, tsl_formats::ResType(2027))
                .expect("bif utc read")
                .unwrap_or_else(|| panic!("retail {tpl}.utc missing from chitin.key"));
            assert!(!bytes.is_empty(), "{tpl}.utc empty");
        }

        // 5. Live 003ebo.wok grounding verification + real retail template recruitment!
        let s = Server::load_module(&game, "003ebo").expect("load 003ebo");
        let wm = &s.area.as_ref().expect("003ebo area").walkmesh;
        assert!(
            wm.position_walkable(EBO_HANDMAIDEN_POS).unwrap_or(false),
            "Handmaiden Cargo Hold anchor must be walkable on 003ebo.wok"
        );
        assert!(
            wm.position_walkable(EBO_DISCIPLE_POS).unwrap_or(false),
            "Mikal Medical Bay anchor must be walkable on 003ebo.wok"
        );
        let (hz, hroom) = wm
            .compute_height(EBO_HANDMAIDEN_POS, true, None)
            .expect("Handmaiden height");
        let (dz, droom) = wm
            .compute_height(EBO_DISCIPLE_POS, true, None)
            .expect("Mikal height");
        assert!((hz - EBO_HANDMAIDEN_POS[2]).abs() < 0.1, "Handmaiden Z={hz}");
        assert!((dz - EBO_DISCIPLE_POS[2]).abs() < 0.1, "Mikal Z={dz}");
        assert_ne!(
            hroom, droom,
            "Handmaiden (Cargo Hold) and Mikal (Medical Bay) must occupy distinct 003ebo rooms"
        );

        // Verify live AddAvailableNPCByTemplate loads BOTH real retail .utc templates on 003ebo!
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let mut live_r = Runner::new(s, defs);
        set_retail_number(&mut live_r, RETAIL_ESCAPE_TELOS, 1);
        set_retail_number(&mut live_r, RETAIL_DISCIPLE_FOUND, 1);
        let _ = crate::phase_a::ensure_module_spawns(&mut live_r);
        assert!(
            has_both_handmaiden_and_mikal(&live_r),
            "live 003ebo ensure_module_spawns must recruit BOTH Handmaiden and Mikal from retail .utc!"
        );
        assert!(find_creature_by_tag(&live_r, b"handmaiden").is_some());
        assert!(find_creature_by_tag(&live_r, b"disciple").is_some());
    }

    #[test]
    fn cross_module_mikal_tactical_precognition_int_crit_and_extended_globals_e2e() {
        use tsl_rules::combat::{critical_threat, melee_attack_bonus, ranged_attack_bonus};
        use tsl_world::rules_view::RulesView;

        // 1. High-INT Exile (INT 18 -> +4 modifier) aboard 003ebo with live RuleTables.
        let mut r = bare_runner("003ebo", 1, 18, 12);
        let tables = tsl_world::tables::RuleTables::load(|_| None);
        r.server.rules.rule_tables = Some(tables);

        // Register ALL three Wave 5 PR_* global families (dual_companions + cycles_echoes + kreia_telepathy)
        // on a fresh Runner and prove 0 vanilla KIND_NUMBER slots are consumed.
        let _ = ensure_module_hooks(&mut r);
        let _ = crate::cycles_echoes::ensure_module_hooks(&mut r);
        crate::kreia_telepathy::ensure_module_hooks(&mut r);

        assert_eq!(
            r.server.globals.counts()[KIND_NUMBER as usize],
            0,
            "PR_MIKAL_TEACH + PR_CYCLE_* + PR_KREIA_TELE_* must consume 0 vanilla KIND_NUMBER slots"
        );
        for key in [
            GLOBAL_HAND_JOINED,
            GLOBAL_MIKAL_JOINED,
            GLOBAL_MIKAL_TEACH,
            crate::cycles_echoes::GLOBAL_CYCLE_MASK_A,
            crate::cycles_echoes::GLOBAL_CYCLE_MASK_B,
            crate::cycles_echoes::GLOBAL_CYCLE_TIER,
            crate::cycles_echoes::GLOBAL_EMP_UNLOCK,
            crate::cycles_echoes::GLOBAL_EMP_OUTCOME,
            crate::kreia_telepathy::GLOBAL_KREIA_TELE_A,
            crate::kreia_telepathy::GLOBAL_KREIA_TELE_B,
        ] {
            let slot = globals::find(&r.server.globals, key.as_bytes())
                .unwrap_or_else(|| panic!("{key} must be registered in Image::extended"));
            assert!(
                slot >= EXTENDED_SLOT_BASE,
                "{key} resolved to vanilla slot {slot} instead of Image::extended"
            );
        }

        // Now recruit Mikal and spawn him in Medical Bay on 003ebo for live teaching dialogue.
        assert!(recruit_companion_by_template(&mut r, NPC_DISCIPLE, TPL_DISCIPLE));
        let _ = ensure_module_hooks(&mut r);

        let pc_id = exile_pc(&r).expect("Exile PC");
        let pc_oid = ObjectId(pc_id);
        let mikal_id = find_creature_by_tag(&r, b"disciple").expect("Mikal on 003ebo");

        // Helper to evaluate live tsl-rules combat formulas over Runner's current state.
        let eval_combat = |runner: &Runner| -> (i32, i32, i32, i32, i32) {
            let tables = runner.server.rules.rule_tables.as_ref().expect("rule_tables");
            let creatures: Vec<&tsl_world::Creature> = runner
                .server
                .area
                .as_ref()
                .expect("area")
                .objects
                .values()
                .filter_map(|t| match t {
                    Thing::Creature(c) => Some(&c.data),
                    _ => None,
                })
                .collect();
            let view = RulesView::new(tables, creatures, crate::creature_stats::rules_server(runner));
            let melee_with_base = melee_attack_bonus(&view, pc_oid, false, true, true, false).unwrap();
            let melee_no_base = melee_attack_bonus(&view, pc_oid, false, false, true, false).unwrap();
            let ranged_with_base = ranged_attack_bonus(&view, pc_oid, false, true).unwrap();
            let ranged_no_base = ranged_attack_bonus(&view, pc_oid, false, false).unwrap();
            let crit = critical_threat(&view, pc_oid, false).unwrap();
            (melee_with_base, melee_no_base, ranged_with_base, ranged_no_base, crit)
        };

        // 2. Vanilla INT 10 baseline: unarmed threat is 20 (range 1), melee/ranged AB = 0.
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&pc_oid) {
            c.data.stats.rules.ability_modifiers = [0, 0, 0, 0, 1, 0]; // INT mod = 0
        }
        assert_eq!(eval_combat(&r), (0, 0, 0, 0, 20));

        // 3. Raise Exile to INT 18 (+4 modifier) BEFORE Mikal's lesson:
        //    +2 Critical Threat bonus applies immediately (20 -> 18), while AB stays 0 without 0x10f.
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&pc_oid) {
            c.data.stats.rules.ability_modifiers = [0, 0, 0, 4, 1, 0]; // INT mod = +4
        }
        assert_eq!(eval_combat(&r), (0, 0, 0, 0, 18));

        // 4. Complete Mikal's real pr_mikal_teach conversation to earn FEAT_TACTICAL_INSIGHT (0x10f)!
        let mut q = Quiet;
        assert!(crate::dialogue::start(&mut r, &mut q, mikal_id, pc_id, DLG_MIKAL_TEACH, 0));
        step_dlg(&mut r, &mut q, mikal_id);
        let v = crate::dialogue::view(&mut r).expect("intro view");
        crate::dialogue::reply(&mut r, &mut q, mikal_id, crate::dialogue::PLAYER, v.replies[0].0);
        step_dlg(&mut r, &mut q, mikal_id);
        let v = crate::dialogue::view(&mut r).expect("branch view");
        let int_link = v.replies.iter().find(|rep| rep.3).expect("live INT reply").0;
        crate::dialogue::reply(&mut r, &mut q, mikal_id, crate::dialogue::PLAYER, int_link);
        step_dlg(&mut r, &mut q, mikal_id);
        let v = crate::dialogue::view(&mut r).expect("commit view");
        let commit_link = v.replies.iter().find(|rep| rep.3).expect("live commit reply").0;
        crate::dialogue::reply(&mut r, &mut q, mikal_id, crate::dialogue::PLAYER, commit_link);

        assert_eq!(get_global(&r, GLOBAL_MIKAL_TEACH), 1);
        assert!(exile_has_tactical_precognition(&r));

        // 5. End-to-end live RulesView check AFTER Mikal grants 0x10f:
        //    BOTH melee_attack_bonus AND ranged_attack_bonus gain +4 (with_base=true only),
        //    AND critical_threat simultaneously reflects +2 Critical Threat bonus (20 -> 18)!
        let (melee_ab, melee_nb, ranged_ab, ranged_nb, crit_after) = eval_combat(&r);
        assert_eq!(melee_ab, 4, "melee_attack_bonus must gain +4 from Mikal 0x10f at INT 18");
        assert_eq!(melee_nb, 0, "melee_attack_bonus(with_base=false) must not double-count 0x10f");
        assert_eq!(ranged_ab, 4, "ranged_attack_bonus must gain +4 from Mikal 0x10f at INT 18");
        assert_eq!(ranged_nb, 0, "ranged_attack_bonus(with_base=false) must not double-count 0x10f");
        assert_eq!(crit_after, 18, "critical_threat must simultaneously reflect +2 bonus at INT 18");

        // 6. Verify Undivided Balance Mastery (+3 CHA) coexists cleanly with 0x10f + INT crit!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&pc_oid) {
            c.data.stats.good_evil = 50;
        }
        // Earned tight proximity Undivided Mastery requires >= 50 cumulative shifts (15 + 15 + 24 = 54).
        crate::undivided::set_global(&mut r.server, "G_PC_Light_Total", 15);
        crate::undivided::set_global(&mut r.server, "G_PC_Dark_Total", 15);
        crate::disturbances::award_undivided_alignment(&mut r, 3);
        assert_eq!(
            crate::creature_stats::rules_server(&r).balance_cha_bonus,
            Some((pc_id, 3)),
            "Undivided Balance Mastery (+3 CHA) must activate cleanly alongside Mikal 0x10f"
        );
        assert_eq!(eval_combat(&r), (4, 0, 4, 0, 18));
    }
}
