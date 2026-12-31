//! Campaign-wide "Disturbances in the Force" superbosses, persistent global trackers,
//! programmatic KOTOR II `.dlg` trees, and custom in-memory dialogue script hooks.
//!
//! Zero game files on disk are modified: dialogues live in [`crate::dialogue::Dialogues::custom_dlgs`],
//! custom script conditionals/actions dispatch at the top of [`crate::dialogue::run_vm`], and
//! progress globals (`PR_DISTURB_COUNT`, `PR_DISTURB_106PER`, `PR_DISTURB_ALL`, all <= 21 ASCII
//! bytes) register directly inside `Server::globals` so `GLOBALVARS.res` save/load persists them
//! automatically.

use tsl_dialogue::flow::Field;
use tsl_dialogue::model::{
    Anim, Camera, Dlg, INVALID_OBJECT, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

// --- Campaign-wide Disturbance globals (<= 21 ASCII bytes for GLOBALVARS.res) -----------------------

/// Total disturbances resolved across the campaign (`u8`).
pub const GLOBAL_DISTURB_COUNT: &str = "PR_DISTURB_COUNT";
/// Peragus Hangar (`106per`) disturbance state:
/// - `0`: untouched / meditating
/// - `1`: inspected (`+250 XP` awarded once)
/// - `2`: defeated in combat (`+250 XP`, Exile `+5 Max FP`)
/// - `3`: Light Side Computer Restore (`+250 XP`, LS +15, Exile `+5 Max FP`)
/// - `4`: Dark Side Computer Self-Destruct (`+250 XP`, DS +15, `EffectDeath`, Exile `+5 Max FP`)
/// - `5`: Light Side Repair Reroute (`+250 XP`, LS +15, Exile `+5 Max FP`)
/// - `6`: Dark Side Repair Recursive Suffering Loop (`+250 XP`, DS +15, Exile `+5 Max FP`)
/// - `7`: Surrendering (transient during low-HP surrender cutscene `pr_106_surr`)
/// - `8`: Surrender Light Side Peaceful Shutdown (`+250 XP`, LS +15, Exile `+5 Max FP`)
/// - `9`: Surrender Dark Side Violent Destruction (`+250 XP`, DS +15, `EffectDeath`, Exile `+5 Max FP`)
/// - `10`: Surrender Undivided Leave to Fate (`+250 XP`, `PR_UNDIVIDED_PTS += 1`, Exile `+5 Max FP`)
pub const GLOBAL_DISTURB_106PER: &str = "PR_DISTURB_106PER";
/// One-time guard global (`u8`, `1` = granted) tracking the Exile's permanent `+5 Max Force Points`
/// reward from resolving Disturbance I of V (`106per`), enabling idempotent retro-grants on existing saves.
pub const GLOBAL_PERAGUS_FP_GRANT: &str = "PR_106_FP_GRANT";
/// Permanent Max Force Points granted to the Exile upon resolving the Peragus Hangar Disturbance.
pub const PERAGUS_EXILE_BONUS_FP: u16 = 5;
/// Set to `1` once `PR_DISTURB_COUNT >= TOTAL_DISTURBANCES` (`5`), unlocking enhanced
/// post-Jedi-Enclave final-rush superbosses.
pub const GLOBAL_DISTURB_ALL: &str = "PR_DISTURB_ALL";

/// Total campaign disturbances required to set [`GLOBAL_DISTURB_ALL`].
pub const TOTAL_DISTURBANCES: u8 = 5;

/// Optional campaign/debug override global (`u8`, `1` = Force Sight Echo Map unlocked).
pub const GLOBAL_FORCE_SIGHT: &str = "PR_FORCE_SIGHT";
/// Malachor V Force Echo Flashback state (`u8`):
/// - `0`: untouched (Magnitude 10.0 Rift-Zero active scream)
/// - `1`: entered / witnessed
/// - `2`: Light Side — Mercy Burden (outer frigates emergency burn; Harmonized Silver-Blue Echo)
/// - `3`: Dark Side — Warning to Mandalore (locked formation trap; Deepened Crimson-Obsidian Wound)
/// - `4`: Undivided Witness — No Lies (zero alignment shift; Amethyst Witness Echo)
pub const GLOBAL_DISTURB_MALACHOR: &str = "PR_DISTURB_MAL";
/// Set to `1` once Exile spots Revan's early *Swiftsure* vanguard pull-out on the tactical holotable.
pub const GLOBAL_MAL_PURGE: &str = "PR_MAL_PURGE";
/// Set to `1` once Exile opens the fighter channel to the unnamed *Aurek* ace of Spear Flight.
pub const GLOBAL_MAL_ACE: &str = "PR_MAL_ACE";
/// Set to `1` once the Bridge Navigation Officer delivers his urgent opening crescent-crisis warning.
pub const GLOBAL_MAL_OFF_BRIEF: &str = "PR_MAL_OFF_BRF";
/// Bao-Dur encrypted trigger comm state (`0` = unspoken, `1` = witness, `2` = empathy, `3` = cold).
pub const GLOBAL_MAL_BAODUR: &str = "PR_MAL_BAODUR";
/// Transient signal (`1`) set when the Exile gives Bao-Dur the Mass Shadow activation order on `154har`,
/// prompting `PlayUi` to launch Part 2 cinematic + return cleanly to 3951 BBY.
pub const GLOBAL_MAL_TRIGGER_PT2: &str = "PR_MAL_PT2_GO";
/// Transient signal (`1`) set when the Exile chooses to step out of the `154har` memory early.
pub const GLOBAL_MAL_ABORT: &str = "PR_MAL_LEAVE";
/// Cumulative Undivided Force alignment points earned (`u8`, keeps 0-100 Light/Dark alignment unchanged).
pub const GLOBAL_UNDIVIDED_PTS: &str = "PR_UNDIVIDED_PTS";
/// Status-summary GUI event kind (`6`) for Project Redemption's purple `"Undivided Points Gained"` medallion.
pub const SUMMARY_EVENT_UNDIVIDED: u8 = 6;
/// Vanilla KOTOR II party member slot for Bao-Dur (`0x18e9d` in `dialog.tlk` / `gui_summary::text::MEMBERS[1]`).
pub const NPC_BAODUR: u32 = 1;
/// Status-summary GUI event kinds for companion influence (`gui_summary::event::INFLUENCE_GAINED` / `INFLUENCE_LOST`).
pub const SUMMARY_EVENT_INFLUENCE_GAINED: u8 = 9;
pub const SUMMARY_EVENT_INFLUENCE_LOST: u8 = 10;
/// Bao-Dur influence delta awarded (Light Side / Undivided) or deducted (Dark Side) after the Malachor V echo.
pub const MALACHOR_BAODUR_INFLUENCE_DELTA: i32 = 10;

/// Walkable Republic Command Ship Bridge module used for the 3960 BBY Malachor V flashback.
pub const MALACHOR_BRIDGE_MODULE: &str = "154har";
/// Verified open-deck walkable bridge spawn coordinates on `154har` (center of newly cleared open-concept deck, facing `+Y` toward holoprojector, Bao-Dur & space battle).
pub const MALACHOR_BRIDGE_SPAWN: [f32; 3] = [34.4, 146.8, 0.0];
pub const MALACHOR_BRIDGE_FACING: [f32; 3] = [0.0, 1.0, 0.0];

/// Programmatic `.dlg` resrefs for the walkable 3D `154har` Command Ship Bridge flashback stations.
pub const MALACHOR_HOLO_DLG: &str = "pr_mal_holo";
pub const MALACHOR_ACE_DLG: &str = "pr_mal_ace";
pub const MALACHOR_OFFICER_DLG: &str = "pr_mal_officer";
pub const MALACHOR_BAODUR_DLG: &str = "pr_mal_baodur";
pub const MALACHOR_CREW_PORT_DLG: &str = "pr_mal_cport";
pub const MALACHOR_CREW_STBD_DLG: &str = "pr_mal_cstbd";
pub const MALACHOR_WEAPONS_DLG: &str = "pr_mal_weap";
pub const MALACHOR_GUARD_DLG: &str = "pr_mal_guard";
pub const MALACHOR_GUARD_F_DLG: &str = "pr_mal_grdf";
pub const MALACHOR_ASTRO_DLG: &str = "pr_mal_astro";

/// Clone Wars Jedi General custom armored robe (`ModelM` = `PFBMM`/`PMBMM`, `TexM` = `pfbm99`/`pmbm99`).
pub const CLONEWARS_ROBE_BODY_VAR: u8 = 13;
pub const CLONEWARS_ROBE_TEX_VAR: u8 = 99;

pub const MAL_STATE_UNTOUCHED: u8 = 0;
pub const MAL_STATE_ENTERED: u8 = 1;
pub const MAL_STATE_MERCY_LIGHT: u8 = 2;
pub const MAL_STATE_DOMINION_DARK: u8 = 3;
pub const MAL_STATE_UNDIVIDED_WITNESS: u8 = 4;

/// `spells.2da` row `176` (`0xb0`): `FORCE_POWER_FORCE_SIGHT`.
pub const SPELL_FORCE_SIGHT: i32 = 176;
/// Vanilla KOTOR II global tracking Kreia's Ebon Hawk Force-listening training (`kreia.dlg`):
/// - `1`: initial lesson (`gblkreia176`)
/// - `2`: completed second Ebon Hawk sensing lesson (listening to Atton's pazaak, Bao-Dur's
///   *"Malachor."*, and the crew through the Force — `gblkreia471`)
/// - `3`: follow-up Force Echo warning (`gblkreia491`)
pub const GLOBAL_KREIA_SIGHT: &str = "000_Kreia_Sight";
/// Minimum `000_Kreia_Sight` stage required to awaken the Malachor V Force Echo (`>= 2`).
pub const KREIA_SIGHT_SECOND_TRAINING: u8 = 2;
/// Minimum Exile total character level required to withstand and enter the Malachor V Force Echo.
pub const MALACHOR_ECHO_MIN_LEVEL: u32 = 20;
/// Optional playtest/debug override global (`u8`, `1` = bypasses Kreia/level gate for testing).
pub const GLOBAL_MAL_ECHO_UNLOCK: &str = "PR_MAL_UNLOCK";

pub const PLANET_DANTOOINE: i32 = 0;
pub const PLANET_DXUN: i32 = 1;
pub const PLANET_KORRIBAN: i32 = 3;
pub const PLANET_M478: i32 = 4;
pub const PLANET_MALACHOR_V: i32 = 5;
pub const PLANET_NAR_SHADDAA: i32 = 6;
pub const PLANET_ONDERON: i32 = 7;
pub const PLANET_PERAGUS: i32 = 8;
pub const PLANET_TELOS: i32 = 9;
pub const PLANET_CITADEL: i32 = 10;

/// Programmatic `.dlg` resref for the interactive Malachor V Force Echo Flashback.
pub const MALACHOR_ECHO_DLG: &str = "pr_mal_echo";
pub const XP_MALACHOR_RESOLVE: i32 = 1500;
/// KOTOR II `skills.2da` row `3`: Awareness (row 2 is Stealth! Row 3 is Awareness — used for
/// spotting Revan's late strike & officer vessel pull-back on the tactical holotable).
pub const SKILL_AWARENESS: u8 = 3;
pub const DC_MAL_PURGE: i32 = 14;

pub const STATE_UNTOUCHED: u8 = 0;
pub const STATE_INSPECTED: u8 = 1;
pub const STATE_COMBAT_DEFEATED: u8 = 2;
pub const STATE_LS_COMPUTER_RESTORE: u8 = 3;
pub const STATE_DS_COMPUTER_DESTRUCT: u8 = 4;
pub const STATE_LS_REPAIR_REROUTE: u8 = 5;
pub const STATE_DS_REPAIR_LOOP: u8 = 6;
pub const STATE_SURRENDERING: u8 = 7;
pub const STATE_SURRENDER_LS_SHUTDOWN: u8 = 8;
pub const STATE_SURRENDER_DS_DESTROY: u8 = 9;
pub const STATE_SURRENDER_UNDIVIDED_LEAVE: u8 = 10;

// --- Superboss #1: Peragus Hangar (`106per`, room `106PER01`) ---------------------------------------

pub const PERAGUS_BOSS_TAG: &[u8] = b"pr_106_boss";
pub const PERAGUS_BOSS_RESREF: &str = "pr_106_boss";
pub const PERAGUS_SURRENDER_RESREF: &str = "pr_106_surr";
pub const PERAGUS_BOSS_NAME: &str = "Prototype Mining Droid";
/// `appearance.2da` row 555 (`Droid_Construction_Medium` / `C_CondrdM` — authentic `303nar`
/// Vogga's Warehouse block-moving worker droid carrier, overridden via `[models] pr_106_boss`).
pub const PERAGUS_BOSS_APPEARANCE: u16 = 555;
/// Verified walkable `METAL` walkmesh position in `106PER01` (1.26 m from walkmesh edge, >1.33 m
/// from Crate Stacks A & B, 10.22 m clear of nearest loot container `Footlocker{Locked}`).
pub const PERAGUS_BOSS_POS: [f32; 3] = [22.50, -12.00, 0.857];
/// Facing WNW (`yaw = 2.78 rad / 159.4 deg`) toward the hangar approach.
pub const PERAGUS_BOSS_ORIENTATION: [f32; 3] = [-0.936, 0.352, 0.0];
pub const PERAGUS_BOSS_HP: u32 = 540;
/// `STANDARD` neutral faction (blue vanilla target reticle until provoked).
pub const FACTION_STANDARD_NEUTRAL: u32 = 5;
/// `HOSTILE_1` faction once provoked.
pub const FACTION_HOSTILE_1: u32 = 1;

/// End-of-Peragus discovery check DC (Sentinel or T3-M4 passes).
pub const DC_DISCOVER: i8 = 10;
/// End-of-Peragus mastery resolution DC (optimized Sentinel or T3-M4 + gear/stims/Force Valor).
pub const DC_MASTER: i8 = 15;

pub const XP_DISCOVER: i32 = 250;
pub const XP_RESOLVE: i32 = 250;

/// Verified retail KOTOR II `visualeffects.2da` IDs for the Peragus Force-echo release wave.
const VFX_FNF_FORCE_WAVE: i32 = 3001;
const VFX_IMP_HEAL: i32 = 1019;
const VFX_IMP_LIGHT_SIDE: i32 = 9015;
const VFX_IMP_DARK_SIDE: i32 = 9014;
const VFX_IMP_FORCE_SCREAM_II: i32 = 9006;
const VFX_IMP_MIND_MASTERY: i32 = 1034;

/// Banner notices emitted when the Peragus Hangar Force Disturbance resolves.
pub const BANNER_PERAGUS_LIGHT: &str = "HORROR IN THE FORCE MENDED  //  EXILE MAX FORCE POINTS +5";
pub const BANNER_PERAGUS_DARK: &str = "FORCE ECHO CONSUMED  //  EXILE MAX FORCE POINTS +5";
pub const BANNER_PERAGUS_STILLNESS: &str = "STILLNESS IN THE WOUND  //  EXILE MAX FORCE POINTS +5";

/// KOTOR II `AdjustAlignment` constants (`ALIGNMENT_LIGHT = 2`, `ALIGNMENT_DARK = 3`).
pub const ALIGN_LIGHT: i32 = 2;
pub const ALIGN_DARK: i32 = 3;
pub const ALIGN_SHIFT_AMOUNT: i32 = 15;

/// KOTOR II `skills.2da` indices: Computer Use (`0`) and Repair (`5`).
pub const SKILL_COMPUTER: u8 = 0;
pub const SKILL_REPAIR: u8 = 5;

// Custom script names (<= 16 ASCII bytes, lowercased to match CResRef).
const S_IS_PEACEFUL: &str = "pr_106_is_peace";
const S_IS_LOOPING: &str = "pr_106_is_loop";
const S_IS_LEFT_FATE: &str = "pr_106_is_fate";
const S_IS_INSPECTED: &str = "pr_106_is_insp";
const S_CHK_COMP10: &str = "pr_106_c_comp10";
const S_CHK_REP10: &str = "pr_106_c_rep10";
const S_CHK_COMP15: &str = "pr_106_c_comp15";
const S_CHK_REP15: &str = "pr_106_c_rep15";

const S_ACT_DISCOVER: &str = "pr_106_a_disc";
const S_ACT_LS_COMP: &str = "pr_106_a_lscomp";
const S_ACT_DS_DEST: &str = "pr_106_a_dsdest";
const S_ACT_LS_REP: &str = "pr_106_a_lsrep";
const S_ACT_DS_LOOP: &str = "pr_106_a_dsloop";
const S_ACT_AWAKEN: &str = "pr_106_a_awake";
const S_ACT_SURR_LS: &str = "pr_106_s_ls";
const S_ACT_SURR_DS: &str = "pr_106_s_ds";
const S_ACT_SURR_UND: &str = "pr_106_s_und";

// Malachor V Echo Flashback custom dialogue scripts (<= 16 ASCII bytes).
const S_MAL_RESOLVED: &str = "pr_mal_is_done";
const S_MAL_NO_PURGE: &str = "pr_mal_nopurge";
const S_MAL_HOLO_USE: &str = "pr_mal_holo_use";
const S_MAL_NO_ACE: &str = "pr_mal_noace";
const S_MAL_NO_OFFBRF: &str = "pr_mal_nooffbrf";
const S_MAL_A_OFFBRF: &str = "pr_mal_a_offbrf";
const S_MAL_NO_BAO: &str = "pr_mal_nobao";
const S_MAL_CHK_AWR: &str = "pr_mal_chk_awr";
const S_MAL_CAN_WIT: &str = "pr_mal_can_wit";
const S_MAL_A_ENTER: &str = "pr_mal_a_enter";
const S_MAL_A_PURGE: &str = "pr_mal_a_purge";
const S_MAL_A_ACE_L: &str = "pr_mal_a_acel";
const S_MAL_A_ACE_D: &str = "pr_mal_a_aced";
const S_MAL_A_ACE_N: &str = "pr_mal_a_acen";
const S_MAL_A_BAO_L: &str = "pr_mal_a_baol";
const S_MAL_A_BAO_D: &str = "pr_mal_a_baod";
const S_MAL_A_BAO_N: &str = "pr_mal_a_baon";
const S_MAL_A_MERCY: &str = "pr_mal_a_mercy";
const S_MAL_A_DOMIN: &str = "pr_mal_a_domin";
const S_MAL_A_WITNS: &str = "pr_mal_a_witns";
const S_MAL_A_LEAVE: &str = "pr_mal_a_leave";
const S_MAL_BAO_SEEN: &str = "pr_mal_baoseen";
const S_MAL_A_BAOSEE: &str = "pr_mal_abaosee";

// --- Globals helpers --------------------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

/// Ensures all Disturbance campaign tracking globals exist in `Server::globals` (`KIND_NUMBER`).
pub fn ensure_globals(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_DISTURB_COUNT);
    ensure_number_global(runner, GLOBAL_DISTURB_106PER);
    ensure_number_global(runner, GLOBAL_PERAGUS_FP_GRANT);
    ensure_number_global(runner, GLOBAL_DISTURB_ALL);
    ensure_number_global(runner, GLOBAL_FORCE_SIGHT);
    ensure_number_global(runner, GLOBAL_DISTURB_MALACHOR);
    ensure_number_global(runner, GLOBAL_MAL_PURGE);
    ensure_number_global(runner, GLOBAL_MAL_ACE);
    ensure_number_global(runner, GLOBAL_MAL_OFF_BRIEF);
    ensure_number_global(runner, GLOBAL_MAL_BAODUR);
    ensure_number_global(runner, GLOBAL_MAL_TRIGGER_PT2);
    ensure_number_global(runner, GLOBAL_MAL_ABORT);
    ensure_number_global(runner, GLOBAL_UNDIVIDED_PTS);
    ensure_number_global(runner, GLOBAL_MAL_ECHO_UNLOCK);
    crate::polar_vision::ensure_globals(runner);
}

/// Reads a `KIND_NUMBER` global from `Server::globals` (0 if unset/missing).
pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

/// Sets a `KIND_NUMBER` global in `Server::globals`, adding it cleanly if not yet present.
pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

// --- Party, Speaker, XP & Alignment helpers ---------------------------------------------------------

/// Finds the Exile PC (`player_created != 0`), falling back to `server.party.creatures[0]`.
///
/// Always used for XP & alignment awards so `G_PC_Light_Total`, `G_PC_Dark_Total`, and GUI
/// notices fire properly even when T3-M4 or another companion is the active speaker.
pub fn exile_pc(runner: &Runner) -> Option<u32> {
    for &id in &runner.server.party.creatures {
        if runner.creature_of(id).is_some_and(|c| c.data.player_created != 0) {
            return Some(id);
        }
    }
    if let Some(area) = runner.server.area.as_ref() {
        for &oid in &area.list {
            if area.creature(oid).is_some_and(|c| c.data.player_created != 0) {
                return Some(oid.0);
            }
        }
    }
    if let Some(&first) = runner.server.party.creatures.first()
        && runner.creature_of(first).is_some()
    {
        return Some(first);
    }
    let controlled = runner.server.party.controlled_creature();
    (controlled != INVALID_OBJECT && runner.creature_of(controlled).is_some()).then_some(controlled)
}

/// Finds the active creature speaking in `owner`'s dialogue (e.g. T3-M4 when switched to T3-M4,
/// or the Exile when speaking as the Exile), used for `[Computer]` / `[Repair]` skill checks.
pub fn active_speaker(runner: &Runner, owner: u32) -> Option<u32> {
    if let Some(pc) = runner
        .server
        .dialogue
        .owned(owner)
        .map(|d| d.get(Field::PcSpeaker))
        .filter(|&id| id != INVALID_OBJECT && runner.creature_of(id).is_some())
    {
        return Some(pc);
    }
    if let Some(controlled) = runner
        .server
        .party
        .controlled
        .filter(|&id| id != INVALID_OBJECT && runner.creature_of(id).is_some())
    {
        return Some(controlled);
    }
    let controlled = runner.server.party.controlled_creature();
    if controlled != INVALID_OBJECT && runner.creature_of(controlled).is_some() {
        return Some(controlled);
    }
    exile_pc(runner)
}

fn award_xp_to_exile(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    // Ensure `party_world::first_player_object()` targets the Exile during `GiveXPToCreature`
    // so the Exile (and every companion once) receives the exact XP even when T3-M4 leads.
    let saved_controlled = runner.server.party.controlled;
    if saved_controlled.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
    runner.server.party.controlled = saved_controlled;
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

fn shift_exile_alignment(runner: &mut Runner, owner: u32, align_const: i32, amount: i32) {
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    // quiet = 0 so XP/LS/DS toasts, stingers, VFX, and G_PC_Light_Total / G_PC_Dark_Total fire!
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

/// Awards Project Redemption Undivided Force alignment points:
/// - Pulls the Exile's `0..=100` Light/Dark `good_evil` closer to center `50` via
///   [`crate::undivided::pull_alignment_toward_center`] (never overshooting `50`), updating
///   `G_PC_Align_Val` and refreshing party companion alignments when `good_evil` changes.
/// - Increments `PR_UNDIVIDED_PTS` and balanced `G_PC_Light_Total`/`G_PC_Dark_Total` (clamped at 127).
/// - Queues `SUMMARY_EVENT_UNDIVIDED` (`6`) so `statussummary_p` shows the purple Force medallion
///   (`pr_iundiv`) with `"Undivided Points Gained"`.
pub fn award_undivided_alignment(runner: &mut Runner, amount: u8) {
    if amount == 0 {
        return;
    }
    ensure_globals(runner);
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    const TOTAL_CAP: u8 = 0x7f;

    let cur_u = get_global(runner, GLOBAL_UNDIVIDED_PTS);
    set_global(runner, GLOBAL_UNDIVIDED_PTS, cur_u.saturating_add(amount).min(TOTAL_CAP));

    let half_lo = amount / 2;
    let half_hi = amount - half_lo;
    let cur_l = get_global(runner, "G_PC_Light_Total");
    let cur_d = get_global(runner, "G_PC_Dark_Total");
    set_global(runner, "G_PC_Light_Total", cur_l.saturating_add(half_hi).min(TOTAL_CAP));
    set_global(runner, "G_PC_Dark_Total", cur_d.saturating_add(half_lo).min(TOTAL_CAP));

    if let Some(exile) = exile_pc(runner) {
        let shifted = if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            let before = c.data.stats.good_evil;
            let after = crate::undivided::pull_alignment_toward_center(before, amount);
            c.data.stats.good_evil = after;
            (before != after).then_some(after)
        } else {
            None
        };
        if let Some(after) = shifted {
            globals::set_value_number(&mut runner.server.globals, b"G_PC_Align_Val", after.min(100) as u8);
            let companions: Vec<u32> = (0..12)
                .filter_map(|npc| runner.server.party.creature_of_npc(npc))
                .collect();
            for comp in companions {
                crate::party_world::refresh_companion_alignment(runner, comp);
            }
        }
    }

    runner
        .server
        .summary_events
        .push((SUMMARY_EVENT_UNDIVIDED, u32::from(amount)));
}

/// Returns the thematic ambient point light for the Peragus Hangar Prototype Mining Droid
/// (`106per`, `PERAGUS_BOSS_POS`) based on its `PR_DISTURB_106PER` resolution state:
/// - Unresolved (`0`/`1`/`7`): eerie crimson-violet Force-anomaly pulse
/// - Light Side Mended (`3`/`5`/`8`): calm luminous silver-amber stillness
/// - Undivided (`10`): quiet twilight violet-amber
/// - Dark Side Recursive Loop (`6`): burning trapped crimson
/// - Destroyed / Combat Defeated (`2`/`4`/`9`): `None` (snuffed out)
pub fn peragus_boss_light_for_state(state: u8) -> Option<crate::phase_a::PhaseALight> {
    let pos = [PERAGUS_BOSS_POS[0], PERAGUS_BOSS_POS[1], PERAGUS_BOSS_POS[2] + 1.85];
    match state {
        STATE_UNTOUCHED | STATE_INSPECTED | STATE_SURRENDERING => Some(crate::phase_a::PhaseALight {
            position: pos,
            colour: [0.88, 0.20, 0.52],
            radius: 7.5,
        }),
        STATE_LS_COMPUTER_RESTORE | STATE_LS_REPAIR_REROUTE | STATE_SURRENDER_LS_SHUTDOWN => {
            Some(crate::phase_a::PhaseALight {
                position: pos,
                colour: [0.94, 0.86, 0.66],
                radius: 6.2,
            })
        }
        STATE_SURRENDER_UNDIVIDED_LEAVE => Some(crate::phase_a::PhaseALight {
            position: pos,
            colour: [0.68, 0.54, 0.82],
            radius: 5.5,
        }),
        STATE_DS_REPAIR_LOOP => Some(crate::phase_a::PhaseALight {
            position: pos,
            colour: [0.96, 0.14, 0.18],
            radius: 6.8,
        }),
        _ => None,
    }
}

/// Live `Runner` wrapper over [`peragus_boss_light_for_state`].
pub fn peragus_boss_light(runner: &Runner) -> Option<crate::phase_a::PhaseALight> {
    peragus_boss_light_for_state(get_global(runner, GLOBAL_DISTURB_106PER))
}

/// Returns the banner notice corresponding to a `PR_DISTURB_106PER` resolution state.
pub fn peragus_resolution_banner(resolution_code: u8) -> &'static str {
    match resolution_code {
        STATE_LS_COMPUTER_RESTORE | STATE_LS_REPAIR_REROUTE | STATE_SURRENDER_LS_SHUTDOWN => {
            BANNER_PERAGUS_LIGHT
        }
        STATE_DS_COMPUTER_DESTRUCT | STATE_DS_REPAIR_LOOP | STATE_SURRENDER_DS_DESTROY => {
            BANNER_PERAGUS_DARK
        }
        _ => BANNER_PERAGUS_STILLNESS,
    }
}

/// Idempotently grants permanent `+5 Max Force Points` directly to the **Exile** (PC slot 0 /
/// `player_created != 0`, NEVER T3-M4 or other companions), guarded by `PR_106_FP_GRANT`.
///
/// Returns `true` if the permanent `+5 Max FP` was applied on this call, `false` if already granted.
pub fn grant_peragus_exile_max_fp_once(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    if get_global(runner, GLOBAL_PERAGUS_FP_GRANT) != 0 {
        return false;
    }
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    let granted = if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.bonus_force_points = c
            .data
            .bonus_force_points
            .saturating_add(u32::from(PERAGUS_EXILE_BONUS_FP));
        c.data.stats.rules.current_force_points = c
            .data
            .stats
            .rules
            .current_force_points
            .saturating_add(PERAGUS_EXILE_BONUS_FP as i16);
        true
    } else {
        false
    };
    if granted {
        set_global(runner, GLOBAL_PERAGUS_FP_GRANT, 1);
    }
    granted
}

/// Retro-grants the Exile's permanent `+5 Max Force Points` once on pre-existing saves where
/// `PR_DISTURB_106PER` was already resolved before `PR_106_FP_GRANT` existed.
pub fn ensure_peragus_retro_fp_grant(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    let state = get_global(runner, GLOBAL_DISTURB_106PER);
    if state >= STATE_COMBAT_DEFEATED && state != STATE_SURRENDERING {
        grant_peragus_exile_max_fp_once(runner)
    } else {
        false
    }
}

fn apply_instant_vfx(runner: &mut Runner, caller: u32, target: u32, vfx_id: i32) {
    if let crate::script::Answer::Push(v) =
        runner.engine_call("EffectVisualEffect", &[Value::Int(vfx_id), Value::Int(0)], caller)
        && let Some(effect) = v.into_iter().next()
    {
        let _ = runner.engine_call(
            "ApplyEffectToObject",
            &[Value::Int(0), effect, Value::Object(target), Value::Float(0.0)],
            caller,
        );
    }
}

fn emit_peragus_force_release_fx(runner: &mut Runner, resolution_code: u8, owner: u32) {
    let caller = exile_pc(runner).unwrap_or(owner);
    let boss_id = find_peragus_boss(runner).unwrap_or(owner);
    let pos = runner
        .creature_of(boss_id)
        .map(|c| c.data.object.position())
        .unwrap_or(PERAGUS_BOSS_POS);

    // Expanding Force-release wave right at the droid's position on every resolution.
    apply_instant_vfx(runner, caller, boss_id, VFX_FNF_FORCE_WAVE);
    match resolution_code {
        STATE_LS_COMPUTER_RESTORE | STATE_LS_REPAIR_REROUTE | STATE_SURRENDER_LS_SHUTDOWN => {
            apply_instant_vfx(runner, caller, boss_id, VFX_IMP_LIGHT_SIDE);
            apply_instant_vfx(runner, caller, caller, VFX_IMP_HEAL);
            crate::use_client::play_sound(runner, b"v_imp_heal", pos);
        }
        STATE_DS_COMPUTER_DESTRUCT | STATE_DS_REPAIR_LOOP | STATE_SURRENDER_DS_DESTROY => {
            apply_instant_vfx(runner, caller, boss_id, VFX_IMP_DARK_SIDE);
            apply_instant_vfx(runner, caller, boss_id, VFX_IMP_FORCE_SCREAM_II);
            crate::use_client::play_sound(runner, b"v_pro_scream", pos);
        }
        _ => {
            apply_instant_vfx(runner, caller, caller, VFX_IMP_MIND_MASTERY);
            crate::use_client::play_sound(runner, b"v_imp_mindknight", pos);
        }
    }

    let banner = peragus_resolution_banner(resolution_code);
    let _ = runner.engine_call(
        "SendMessageToPC",
        &[Value::Object(caller), Value::String(banner.to_string())],
        owner,
    );
    println!("disturbances: [106per] {banner}");
}

/// Idempotently resolves the Peragus Hangar disturbance (`106per`):
/// increments `PR_DISTURB_COUNT`, sets `PR_DISTURB_ALL` (at `>= 5`), awards `250 XP`, grants the
/// **Exile** permanent `+5 Max Force Points` (via `PR_106_FP_GRANT`), emits the Force-release VFX
/// wave + harmonic chime + banner notice, and applies any Light/Dark alignment shift if
/// `PR_DISTURB_106PER < 2` (or `STATE_SURRENDERING`).
///
/// Returns `true` if this call performed the resolution, `false` if already resolved.
pub fn resolve_peragus_disturbance(
    runner: &mut Runner,
    resolution_code: u8,
    owner: u32,
    award_xp: bool,
    alignment_shift: Option<(i32, i32)>,
) -> bool {
    ensure_globals(runner);
    let current = get_global(runner, GLOBAL_DISTURB_106PER);
    if current >= STATE_COMBAT_DEFEATED && current != STATE_SURRENDERING {
        // Ensure legacy saves that resolved before PR_106_FP_GRANT still receive their +5 Max FP once.
        let _ = grant_peragus_exile_max_fp_once(runner);
        return false;
    }
    set_global(runner, GLOBAL_DISTURB_106PER, resolution_code);
    let new_count = get_global(runner, GLOBAL_DISTURB_COUNT).saturating_add(1);
    set_global(runner, GLOBAL_DISTURB_COUNT, new_count);
    if new_count >= TOTAL_DISTURBANCES {
        set_global(runner, GLOBAL_DISTURB_ALL, 1);
    }
    if award_xp {
        award_xp_to_exile(runner, owner, XP_RESOLVE);
    }
    let _ = grant_peragus_exile_max_fp_once(runner);
    if let Some((align_const, amount)) = alignment_shift {
        shift_exile_alignment(runner, owner, align_const, amount);
    }
    emit_peragus_force_release_fx(runner, resolution_code, owner);
    true
}

fn kill_droid_via_effect_death(runner: &mut Runner, owner: u32) {
    let caller = exile_pc(runner).unwrap_or(owner);
    if let crate::script::Answer::Push(v) =
        runner.engine_call("EffectDeath", &[Value::Int(0), Value::Int(1), Value::Int(0)], caller)
        && let Some(effect) = v.into_iter().next()
    {
        let _ = runner.engine_call(
            "ApplyEffectToObject",
            &[Value::Int(0), effect, Value::Object(owner), Value::Float(0.0)],
            caller,
        );
    }
    // Safety fallback for synthetic headless environments without loaded rule tables:
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
        && c.data.object.current_hit_points() as i32 > 0
    {
        c.data.object.set_current_hp(0);
        c.data.current_hit_points_read = 0;
    }
}

fn provoke_peragus_boss(runner: &mut Runner, owner: u32) {
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(owner), Value::Int(FACTION_HOSTILE_1 as i32)],
        owner,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
    {
        c.data.stats.faction = FACTION_HOSTILE_1;
        c.data.commandable = 1;
    }
    if runner.server.ai.levels.contains_key(&owner) {
        runner.server.ai.set_level(owner, 4);
    } else {
        runner.server.ai.add(owner, 4);
    }
}

/// Returns `true` if `id` is the Peragus Hangar superboss (`pr_106_boss`).
pub fn is_peragus_boss(runner: &Runner, id: u32) -> bool {
    runner
        .creature_of(id)
        .is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(PERAGUS_BOSS_TAG))
}

fn start_surrender_conversation(runner: &mut Runner, self_object: u32, dlg_resref: &str) {
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(1), // bIgnoreStartRange = TRUE so ranged / Force Lightning finishers launch surrender immediately!
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let mut quiet = crate::script::Quiet;
    let started = crate::dialogue_start::action_start_conversation(runner, &mut quiet, self_object, &args);
    if !matches!(started, crate::dialogue_start::Started::Queued) {
        // Fallback when another dialog/state flag momentarily blocked queueing: launch directly on the boss.
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, pc, dlg_resref, 0);
    }
}

/// Intercepts `pr_106_boss` at low HP (or on lethal hit) ONCE per encounter: clamps HP to 15%,
/// neutralizes the droid with `plot = 1`, clears active combat actions, and launches the
/// letterboxed surrender cutscene (`pr_106_surr`) offering Light Side / Dark Side / Undivided paths!
///
/// Returns `true` when the surrender cutscene was triggered (skip `EffectDeath`).
pub fn try_surrender_peragus_boss(runner: &mut Runner, id: u32) -> bool {
    if !is_peragus_boss(runner, id) {
        return false;
    }
    ensure_globals(runner);
    let state = get_global(runner, GLOBAL_DISTURB_106PER);
    if state >= STATE_COMBAT_DEFEATED {
        return false;
    }
    set_global(runner, GLOBAL_DISTURB_106PER, STATE_SURRENDERING);
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(id), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
        id,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        let clamp_hp = ((c.data.object.max_hp as i32 * 15) / 100).max(1);
        c.data.object.set_current_hp(clamp_hp);
        c.data.current_hit_points_read = clamp_hp as i16;
        c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
        c.data.object.plot = 1;
        c.data.commandable = 1;
    }
    register_peragus_dialogue(runner);
    runner.clear_all_actions(id, true);
    if let Some(exile) = exile_pc(runner) {
        runner.clear_all_actions(exile, true);
    }
    start_surrender_conversation(runner, id, PERAGUS_SURRENDER_RESREF);
    println!("disturbances: Peragus Hangar superboss pr_106_boss ({id:#x}) surrendered at low HP -> launching {PERAGUS_SURRENDER_RESREF}!");
    true
}

/// Checks whether a hostile `pr_106_boss` in Classic combat has dropped to `<= 20% HP` and triggers
/// its low-HP surrender cutscene immediately if so.
pub fn check_peragus_boss_low_hp_surrender(runner: &mut Runner) -> bool {
    let Some(boss_id) = find_peragus_boss(runner) else {
        return false;
    };
    let should_surrender = runner.creature_of(boss_id).is_some_and(|c| {
        let max_hp = c.data.object.max_hp as i32;
        let cur_hp = c.data.object.current_hit_points() as i32;
        c.data.stats.faction == FACTION_HOSTILE_1
            && max_hp > 0
            && cur_hp > 0
            && (cur_hp * 100) <= (max_hp * 20)
    });
    if should_surrender {
        try_surrender_peragus_boss(runner, boss_id)
    } else {
        false
    }
}

/// Called when `pr_106_boss` is defeated in combat (e.g. `PlayUi::kill_sim_creature`).
/// Idempotently sets `PR_DISTURB_106PER = 2`, increments `PR_DISTURB_COUNT`, updates
/// `PR_DISTURB_ALL` if all disturbances are resolved, and awards `+250 XP` + permanent `+5 Max FP` to the Exile.
pub fn on_peragus_boss_combat_killed(runner: &mut Runner, id: u32) -> bool {
    if runner.creature_of(id).is_some() && !is_peragus_boss(runner, id) {
        return false;
    }
    resolve_peragus_disturbance(runner, STATE_COMBAT_DEFEATED, id, true, None)
}

// --- Custom dialogue script dispatcher (`dialogue::run_vm` hook) ------------------------------------

/// Dispatches in-memory Disturbance dialogue scripts before `Runner::scripts` lookup.
///
/// - `Some(Some(val))`: conditional script (`Active`/`Active2`) returning int `val`.
/// - `Some(None)`: void action script (`Script`/`Script2`).
/// - `None`: not a custom Disturbance script (fall through to normal `.ncs` lookup).
pub fn run_custom_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_IS_PEACEFUL => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(
                s == STATE_LS_COMPUTER_RESTORE
                    || s == STATE_LS_REPAIR_REROUTE
                    || s == STATE_SURRENDER_LS_SHUTDOWN,
            )))
        }
        S_IS_LOOPING => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(s == STATE_DS_REPAIR_LOOP)))
        }
        S_IS_LEFT_FATE => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(s == STATE_SURRENDER_UNDIVIDED_LEAVE)))
        }
        S_IS_INSPECTED => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(s == STATE_INSPECTED)))
        }
        S_CHK_COMP10 => Some(Some(check_speaker_skill(runner, owner, SKILL_COMPUTER, i32::from(DC_DISCOVER)))),
        S_CHK_REP10 => Some(Some(check_speaker_skill(runner, owner, SKILL_REPAIR, i32::from(DC_DISCOVER)))),
        S_CHK_COMP15 => Some(Some(check_speaker_skill(runner, owner, SKILL_COMPUTER, i32::from(DC_MASTER)))),
        S_CHK_REP15 => Some(Some(check_speaker_skill(runner, owner, SKILL_REPAIR, i32::from(DC_MASTER)))),
        S_ACT_DISCOVER => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_DISTURB_106PER) == STATE_UNTOUCHED {
                set_global(runner, GLOBAL_DISTURB_106PER, STATE_INSPECTED);
                award_xp_to_exile(runner, owner, XP_DISCOVER);
            }
            Some(None)
        }
        S_ACT_LS_COMP => {
            resolve_peragus_disturbance(
                runner,
                STATE_LS_COMPUTER_RESTORE,
                owner,
                true,
                Some((ALIGN_LIGHT, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_DS_DEST => {
            let resolved = resolve_peragus_disturbance(
                runner,
                STATE_DS_COMPUTER_DESTRUCT,
                owner,
                true,
                Some((ALIGN_DARK, ALIGN_SHIFT_AMOUNT)),
            );
            if resolved {
                kill_droid_via_effect_death(runner, owner);
            }
            Some(None)
        }
        S_ACT_LS_REP => {
            resolve_peragus_disturbance(
                runner,
                STATE_LS_REPAIR_REROUTE,
                owner,
                true,
                Some((ALIGN_LIGHT, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_DS_LOOP => {
            resolve_peragus_disturbance(
                runner,
                STATE_DS_REPAIR_LOOP,
                owner,
                true,
                Some((ALIGN_DARK, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_AWAKEN => {
            provoke_peragus_boss(runner, owner);
            Some(None)
        }
        S_ACT_SURR_LS => {
            // Light Side surrender verdict: peaceful shutdown (+1000 XP, LS +15, non-hostile dormant)
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
            {
                c.data.object.plot = 0;
                c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
            }
            resolve_peragus_disturbance(
                runner,
                STATE_SURRENDER_LS_SHUTDOWN,
                owner,
                true,
                Some((ALIGN_LIGHT, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_SURR_DS => {
            // Dark Side surrender verdict: violent overload destruction (+1000 XP, DS +15, EffectDeath)
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
            {
                c.data.object.plot = 0;
            }
            let resolved = resolve_peragus_disturbance(
                runner,
                STATE_SURRENDER_DS_DESTROY,
                owner,
                true,
                Some((ALIGN_DARK, ALIGN_SHIFT_AMOUNT)),
            );
            if resolved {
                kill_droid_via_effect_death(runner, owner);
            }
            Some(None)
        }
        S_ACT_SURR_UND => {
            // Undivided surrender verdict: walk away & leave him to his fate (+1000 XP, PR_UNDIVIDED_PTS += 1)
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
            {
                c.data.object.plot = 0;
                c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
            }
            let resolved = resolve_peragus_disturbance(
                runner,
                STATE_SURRENDER_UNDIVIDED_LEAVE,
                owner,
                true,
                None,
            );
            if resolved {
                award_undivided_alignment(runner, 1);
                let pts = get_global(runner, GLOBAL_UNDIVIDED_PTS);
                println!("disturbances: Peragus Hangar boss left to its fate -> PR_UNDIVIDED_PTS = {pts}");
            }
            Some(None)
        }
        // --- Malachor V Force Echo Flashback (`pr_mal_echo`) ---
        S_MAL_RESOLVED => {
            let s = get_global(runner, GLOBAL_DISTURB_MALACHOR);
            Some(Some(i32::from(s >= MAL_STATE_MERCY_LIGHT)))
        }
        S_MAL_NO_PURGE => Some(Some(i32::from(get_global(runner, GLOBAL_MAL_PURGE) == 0))),
        S_MAL_NO_ACE => Some(Some(i32::from(get_global(runner, GLOBAL_MAL_ACE) == 0))),
        S_MAL_NO_OFFBRF => Some(Some(i32::from(get_global(runner, GLOBAL_MAL_OFF_BRIEF) == 0))),
        S_MAL_A_OFFBRF => {
            ensure_globals(runner);
            set_global(runner, GLOBAL_MAL_OFF_BRIEF, 1);
            Some(None)
        }
        S_MAL_NO_BAO => Some(Some(i32::from(get_global(runner, GLOBAL_MAL_BAODUR) == 0))),
        S_MAL_CHK_AWR => Some(Some(check_speaker_skill(runner, owner, SKILL_AWARENESS, DC_MAL_PURGE))),
        S_MAL_CAN_WIT => {
            let spotted = get_global(runner, GLOBAL_MAL_PURGE) != 0;
            Some(Some(i32::from(spotted || has_balanced_conviction(runner))))
        }
        S_MAL_A_ENTER => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_DISTURB_MALACHOR) == MAL_STATE_UNTOUCHED {
                set_global(runner, GLOBAL_DISTURB_MALACHOR, MAL_STATE_ENTERED);
            }
            Some(None)
        }
        S_MAL_A_PURGE => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_PURGE) == 0 {
                set_global(runner, GLOBAL_MAL_PURGE, 1);
                award_xp_to_exile(runner, owner, XP_DISCOVER);
            }
            Some(None)
        }
        S_MAL_A_ACE_L => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_ACE) == 0 {
                set_global(runner, GLOBAL_MAL_ACE, 1);
                shift_exile_alignment(runner, owner, ALIGN_LIGHT, 3);
            }
            Some(None)
        }
        S_MAL_A_ACE_D => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_ACE) == 0 {
                set_global(runner, GLOBAL_MAL_ACE, 1);
                shift_exile_alignment(runner, owner, ALIGN_DARK, 3);
            }
            Some(None)
        }
        S_MAL_A_ACE_N => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_ACE) == 0 {
                set_global(runner, GLOBAL_MAL_ACE, 1);
            }
            Some(None)
        }
        S_MAL_A_BAO_L => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_BAODUR) == 0 {
                set_global(runner, GLOBAL_MAL_BAODUR, 2);
                shift_exile_alignment(runner, owner, ALIGN_LIGHT, 3);
            }
            Some(None)
        }
        S_MAL_A_BAO_D => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_BAODUR) == 0 {
                set_global(runner, GLOBAL_MAL_BAODUR, 3);
                shift_exile_alignment(runner, owner, ALIGN_DARK, 3);
            }
            Some(None)
        }
        S_MAL_A_BAO_N => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_BAODUR) == 0 {
                set_global(runner, GLOBAL_MAL_BAODUR, 1);
            }
            Some(None)
        }
        S_MAL_A_MERCY => {
            resolve_malachor_disturbance(
                runner,
                MAL_STATE_MERCY_LIGHT,
                owner,
                Some((ALIGN_LIGHT, ALIGN_SHIFT_AMOUNT)),
            );
            set_global(runner, GLOBAL_MAL_TRIGGER_PT2, 1);
            Some(None)
        }
        S_MAL_A_DOMIN => {
            resolve_malachor_disturbance(
                runner,
                MAL_STATE_DOMINION_DARK,
                owner,
                Some((ALIGN_DARK, ALIGN_SHIFT_AMOUNT)),
            );
            set_global(runner, GLOBAL_MAL_TRIGGER_PT2, 1);
            Some(None)
        }
        S_MAL_A_WITNS => {
            // Awards Undivided total alignment points + purple "Undivided Points Gained" medallion
            // while keeping the player's 0-100 Light/Dark alignment value strictly unchanged!
            let resolved = resolve_malachor_disturbance(runner, MAL_STATE_UNDIVIDED_WITNESS, owner, None);
            if resolved {
                award_undivided_alignment(runner, ALIGN_SHIFT_AMOUNT as u8);
            }
            set_global(runner, GLOBAL_MAL_TRIGGER_PT2, 1);
            Some(None)
        }
        S_MAL_A_LEAVE => {
            ensure_globals(runner);
            set_global(runner, GLOBAL_MAL_ABORT, 1);
            Some(None)
        }
        S_MAL_BAO_SEEN => Some(Some(i32::from(get_global(runner, GLOBAL_MAL_BAODUR) != 0))),
        S_MAL_A_BAOSEE => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_MAL_BAODUR) == 0 {
                set_global(runner, GLOBAL_MAL_BAODUR, 1);
            }
            Some(None)
        }
        _ => None,
    }
}

/// Dispatches in-memory custom object event scripts (such as `pr_mal_holo`'s `OnUsed`/`OnDialog`)
/// before normal `.ncs` lookup in [`Runner::run_script`].
pub fn run_custom_object_script(
    runner: &mut Runner,
    name: &str,
    self_object: u32,
    observer: &mut dyn crate::script::Observer,
) -> bool {
    if name == S_MAL_HOLO_USE {
        register_malachor_dialogue(runner);
        let controlled = runner.server.party.controlled_creature();
        let speaker = if controlled != INVALID_OBJECT && controlled != 0 {
            controlled
        } else {
            exile_pc(runner).unwrap_or(INVALID_OBJECT)
        };
        if speaker != INVALID_OBJECT && crate::dialogue::running(runner).is_none() {
            let _ = crate::dialogue::start(runner, observer, self_object, speaker, MALACHOR_HOLO_DLG, 0);
        }
        return true;
    }
    false
}

fn check_speaker_skill(runner: &mut Runner, owner: u32, skill: u8, dc: i32) -> i32 {
    let Some(speaker) = active_speaker(runner, owner) else {
        return 0;
    };
    // Evaluate full effective skill rank in `i32` (never narrow to `i8`, which wraps > 127 skills negative!).
    let stored = runner
        .creature_of(speaker)
        .and_then(|c| c.data.stats.rules.skill_ranks.get(skill as usize).copied())
        .map_or(0i32, i32::from);
    let rank = crate::combat::with_view(runner, &mut crate::script::Quiet, |v| {
        tsl_rules::stats::skill_rank(v, tsl_world::ObjectId(speaker), skill, None, false).ok()
    })
    .flatten()
    .map_or(stored, i32::from);
    i32::from(rank >= dc)
}

// --- Spawn & registration (`106per` Peragus Hangar) -------------------------------------------------

/// Returns `true` when the active module/area is Peragus Hangar Bay (`106per`).
pub fn is_peragus_hangar(runner: &Runner) -> bool {
    runner.server.module.name.eq_ignore_ascii_case("106per")
        || runner.server.module.entry_area.eq_ignore_ascii_case("106per")
}

/// Registers the in-memory `pr_106_boss` and low-HP surrender `pr_106_surr` dialogues and ensures Disturbance globals exist.
pub fn register_peragus_dialogue(runner: &mut Runner) {
    ensure_globals(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(PERAGUS_BOSS_RESREF, build_peragus_boss_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(PERAGUS_SURRENDER_RESREF, build_peragus_surrender_dlg());
}

/// Finds an already-spawned `pr_106_boss` creature in the active area, if present.
pub fn find_peragus_boss(runner: &Runner) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| {
        area.creature(oid)
            .filter(|c| c.data.object.tag.eq_ignore_ascii_case(PERAGUS_BOSS_TAG))
            .map(|_| oid.0)
    })
}

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

/// Ensures Superboss #1 (`Prototype Mining Droid`, tag `pr_106_boss`) and its custom dialogue are
/// present whenever Peragus Hangar (`106per`) loads.
///
/// - Idempotent on re-entry and save reload (returns the existing creature if already in the area).
/// - Does NOT respawn a fresh live droid if `PR_DISTURB_106PER` is already `2` (combat defeated) or
///   `4` (self-destructed).
/// - Always registers `pr_106_boss` in `server.dialogue.custom_dlgs` and ensures Disturbance globals.
pub fn ensure_peragus_hangar_superboss(runner: &mut Runner) -> Option<u32> {
    if !is_peragus_hangar(runner) {
        return None;
    }
    register_peragus_dialogue(runner);
    let _ = ensure_peragus_retro_fp_grant(runner);
    if let Some(existing) = find_peragus_boss(runner) {
        return Some(existing);
    }
    let state = get_global(runner, GLOBAL_DISTURB_106PER);
    if state == STATE_COMBAT_DEFEATED
        || state == STATE_DS_COMPUTER_DESTRUCT
        || state == STATE_SURRENDER_DS_DESTROY
    {
        return None;
    }

    let id = runner.server.ids.allocate(false);
    let mut droid = tsl_world::Creature::new(id);
    droid.object.tag = PERAGUS_BOSS_TAG.to_vec();
    droid.object.set_position(PERAGUS_BOSS_POS.map(f32::to_bits), false);
    droid
        .object
        .set_orientation(PERAGUS_BOSS_ORIENTATION.map(f32::to_bits));
    droid.object.max_hp = PERAGUS_BOSS_HP;
    let init_hp = if state == STATE_SURRENDER_UNDIVIDED_LEAVE {
        ((PERAGUS_BOSS_HP * 15) / 100).max(1)
    } else {
        PERAGUS_BOSS_HP
    };
    droid.object.current_hp = init_hp;
    droid.current_hit_points_read = init_hp as i16;
    droid.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, PERAGUS_BOSS_NAME.as_bytes().to_vec())],
        fetched: false,
    };
    droid.stats.is_pc = 0;
    droid.player_created = 0;
    droid.party_member = 0;
    droid.commandable = 1;
    droid.stats.interruptable = 1;
    droid.stats.race = 5; // Droid
    droid.stats.gender = 2; // Droid / Other
    droid.stats.faction = FACTION_STANDARD_NEUTRAL; // Neutral until provoked (blue target reticle)
    droid.stats.good_evil = 50;
    droid.stats.base_alignment = 50;
    droid.stats.appearance_type = PERAGUS_BOSS_APPEARANCE;
    droid.appearance.appearance_type = PERAGUS_BOSS_APPEARANCE;
    droid.stats.head = 0;
    droid.stats.duplicating_head = 0xff;
    droid.stats.conversation = resref16(PERAGUS_BOSS_RESREF);
    // Resolution awards the clean 250 XP + Exile +5 Max FP via `resolve_peragus_disturbance` (no double kill-XP).
    droid.stats.challenge_rating = 0.0f32.to_bits();
    droid.multiplier_set = 0;
    droid.stats.natural_ac = 6;
    // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]; CON 10 (mod 0) preserves exact 540 max HP.
    droid.stats.abilities = [20, 14, 14, 12, 10, 10];
    // RulesStats order: [STR, DEX, CON, INT, WIS, CHA].
    droid.stats.rules.ability_modifiers = [5, 2, 0, 2, 1, 0];
    droid.stats.rules.class_count = 1;
    droid.stats.rules.classes[0].class = 6; // classes.2da row 6: CombatDroid
    droid.stats.rules.classes[0].level = 12;
    droid.body_bag = 4; // appearance.2da row 555 droid remains
    droid.gold = 250;

    // Clear Creature::new()'s "default" placeholders and wire authentic dialogue handler.
    for slot in &mut droid.scripts {
        slot.clear();
    }
    droid.scripts[7] = b"k_hen_dialogue01".to_vec();

    // Attach droppable upgrade loot (`flags |= DROPABLE`) so combat or self-destruct leaves a
    // clickable droid-remains loot container with authentic KOTOR II upgrades.
    for tpl in ["u_m_cell_02", "d_interface_03"] {
        let item_id = runner.server.ids.allocate(false);
        let mut item = tsl_world::Item::new(item_id);
        let name = resref16(tpl);
        let (loaded, _) = tsl_world::git::load_item_template(
            &mut item,
            &name,
            &mut runner.server.ids,
            &runner.server.resman,
            &tsl_world::NoTalk,
            &runner.server.rules,
        );
        if loaded {
            item.flags |= tsl_world::item::flags::DROPABLE | tsl_world::item::flags::IDENTIFIED;
            droid.inventory.push(item);
        }
    }
    if droid.inventory.is_empty() {
        // Fallback droppable upgrade when game templates are absent (synthetic headless tests).
        let item_id = runner.server.ids.allocate(false);
        let mut item = tsl_world::Item::new(item_id);
        item.object.tag = b"u_m_cell_02".to_vec();
        item.flags |= tsl_world::item::flags::DROPABLE | tsl_world::item::flags::IDENTIFIED;
        item.stack_size = 1;
        droid.inventory.push(item);
    }

    runner.server.register_creature(droid, None);
    let state_entry = runner.server.state_mut(id.0);
    state_entry.spawned = true;
    state_entry.commandable = true;
    Some(id.0)
}

// --- Programmatic Obsidian-caliber KOTOR II `.dlg` (`pr_106_boss`) ----------------------------------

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

fn loc_text(text: &str) -> Option<LocText> {
    // KOTOR II dialogue text uses single-byte Windows-1252 / ASCII encoding (`tsl_dialogue::text::display`).
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn entry_link(index: u32, active: &str) -> Link {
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
        display_inactive: None,
    }
}

fn reply_link(index: u32) -> Link {
    Link {
        active: [0; 16],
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

fn make_entry(text: &str, script: &str, replies: &[u32]) -> Node {
    let links: Vec<Link> = replies.iter().map(|&idx| reply_link(idx)).collect();
    let link_count = links.len() as u32;
    Node {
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

fn make_reply(text: &str, entries: Vec<Link>) -> Node {
    let link_count = entries.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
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
        links: entries,
        link_count,
        source: 0,
    }
}

/// Builds the complete in-memory KOTOR II `.dlg` for Superboss #1 (`pr_106_boss`), featuring a
/// chilling Chris-Avellone-grade Peragus Force-echo reveal and 2-beat emotional crescendos linking
/// Disturbance I of V across the galaxy.
pub fn build_peragus_boss_dlg() -> Dlg {
    // Entry indices
    const E_PEACEFUL: u32 = 0;
    const E_PEACE_CLOSE: u32 = 1;
    const E_LOOPING: u32 = 2;
    const E_LOOP_CLOSE: u32 = 3;
    const E_ROOT: u32 = 4;
    const E_FAIL_COMP10: u32 = 5;
    const E_FAIL_REP10: u32 = 6;
    const E_DISCOVERY: u32 = 7;
    const E_FAIL_COMP15: u32 = 8;
    const E_FAIL_REP15: u32 = 9;
    const E_END_LS_COMP: u32 = 10;
    const E_END_DS_DEST: u32 = 11;
    const E_END_LS_REP: u32 = 12;
    const E_END_DS_LOOP: u32 = 13;
    const E_AWAKEN: u32 = 14;
    const E_LEFT_FATE: u32 = 15;
    const E_LEFT_FATE_CLOSE: u32 = 16;
    const E_AFTER_LS: u32 = 17;
    const E_AFTER_DS: u32 = 18;

    // Reply indices
    const R_PEACE_SENSE: u32 = 0;
    const R_PEACE_LEAVE: u32 = 1;
    const R_LOOP_FEEL: u32 = 2;
    const R_LOOP_LEAVE: u32 = 3;
    const R_ROOT_COMP: u32 = 4;
    const R_ROOT_REP: u32 = 5;
    const R_ACTIVATE: u32 = 6;
    const R_LEAVE: u32 = 7;
    const R_DISC_LS_COMP: u32 = 8;
    const R_DISC_DS_DEST: u32 = 9;
    const R_DISC_LS_REP: u32 = 10;
    const R_DISC_DS_LOOP: u32 = 11;
    const R_FATE_OBSERVE: u32 = 12;
    const R_FATE_WALK: u32 = 13;
    const R_AFTER_LS_COMP: u32 = 14;
    const R_AFTER_LS_REP: u32 = 15;
    const R_AFTER_DS_DEST: u32 = 16;
    const R_AFTER_DS_LOOP: u32 = 17;

    let root_replies = [R_ROOT_COMP, R_ROOT_REP, R_ACTIVATE, R_LEAVE];
    let disc_replies = [
        R_DISC_LS_COMP,
        R_DISC_DS_DEST,
        R_DISC_LS_REP,
        R_DISC_DS_LOOP,
        R_ACTIVATE,
        R_LEAVE,
    ];

    let mut end_ls_comp = make_entry(
        "Line by line, you strip away HK-50's butchered kill-routines while sheltering the fragile new spark behind Peragus's original mining safety governors. The crimson glare behind its faceplate softens to a warm, steady amber. Its vocalizer trembles out one quiet whisper -- 'Query... am I still... mine?' -- and somewhere behind you a soft, reverent astromech trill answers off the hangar bulkhead as the horror trapped inside its core finally lets go.",
        S_ACT_LS_COMP,
        &[R_AFTER_LS_COMP],
    );
    end_ls_comp.no_vo = 0;
    end_ls_comp.sound = res("pr_fd_bark_09");
    end_ls_comp.sound_exists = 1;

    let mut end_ls_rep = make_entry(
        "With surgical precision, you bridge the burned-out inhibitor relays around HK-50's splice, severing the weaponized drill and thruster overrides from its awakened cognitive core. The agonized whine inside its chest drops to a calm, resonant hum. It lowers its heavy drill hands, tilts its furnace faceplate toward you in silent gratitude -- a faint, relieved whistle answering from T3's direction -- and settles peacefully into stillness.",
        S_ACT_LS_REP,
        &[R_AFTER_LS_REP],
    );
    end_ls_rep.no_vo = 0;
    end_ls_rep.sound = res("pr_fd_bark_09");
    end_ls_rep.sound_exists = 1;

    let entries = vec![
        // 0: E_PEACEFUL (2 replies so GetStartingEntry never barks it as a one-liner)
        make_entry(
            "[The prototype mining droid stands silent and still, its furnace core dimmed to a gentle, steady amber. Whatever violent madness HK-50 carved into its circuits -- and the screaming echo of Peragus's dead trapped inside it -- has been stilled into a luminous, peaceful hush in the Force.]",
            "",
            &[R_PEACE_SENSE, R_PEACE_LEAVE],
        ),
        // 1: E_PEACE_CLOSE
        make_entry(
            "[No rage remains -- only a quiet, grateful stillness drifting across the cold hangar deck, as if hundreds of lost voices in the dark finally found a shore. Beneath your ribs, your own connection to the Force feels steadier, wider than before.]",
            "",
            &[],
        ),
        // 2: E_LOOPING (2 replies so GetStartingEntry never barks it as a one-liner)
        make_entry(
            "[The prototype shudders violently in place, its furnace flickering wildly between crimson and white-hot as its trapped mind burns inside an endless recursive loop. A cold, anguished ripple radiates through the Force -- Peragus's dying terror screaming without a voice.]",
            "",
            &[R_LOOP_FEEL, R_LOOP_LEAVE],
        ),
        // 3: E_LOOP_CLOSE
        make_entry(
            "[A sharp, suffocating wave of phantom heat and wordless terror washes back through the Force -- bright as a forge, sealed behind iron, burning without end.]",
            "",
            &[],
        ),
        // 4: E_ROOT
        make_entry(
            "This droid looks advanced and extremely dangerous -- a custom-forged hybrid of heavy Mark II mining chassis and assassin-grade servomotors. Behind its scarred faceplate, a furnace core burns a slow, breathing crimson. All the other droids on Peragus have been reprogrammed to attack organics... yet this one stands utterly motionless between the crates, radiating a cold, breathless pressure behind your eyes -- as if the empty hangar itself were holding back a scream.",
            "",
            &root_replies,
        ),
        // 5: E_FAIL_COMP10
        make_entry(
            "[You jack into the auxiliary diagnostic port, only to slam into a jagged wall of custom assassin-grade cipher locks. Beneath the encrypted telemetry, something pulses violently -- too dense and tangled for your current Computer Use skill to untangle.]",
            "",
            &root_replies,
        ),
        // 6: E_FAIL_REP10
        make_entry(
            "[You trace the scorched weld-seams and jury-rigged thermal conduits along its torso, but the custom bypasses are buried deep beneath armor-grade plating. Without a sharper eye for Repair, prying further risks tripping a live failsafe.]",
            "",
            &root_replies,
        ),
        // 7: E_DISCOVERY
        make_entry(
            "[This prototype droid is not on the larger droid network and appears to be custom-built, tampered with by the assassin droid -- its thermal furnace overclocked, its drill-hands wired straight into a scavenged cognitive core. As your fingers trace the scorched circuitry, a cold vertigo hits you: Peragus is a fresh mass grave. Hundreds of miners' dying terror pooled around the wound you carry in the Force, and HK-50's spliced core acted like a lightning rod, trapping a raw, screaming splinter of that collective agony inside steel and fire. Beneath murderous subroutines programmed to mine organics, something inside the burning furnace is awake, terrified, and struggling toward sentience. This droid is not disabled -- it is meditating, fighting its own programming not to tear everything in this hangar apart.]",
            S_ACT_DISCOVER,
            &disc_replies,
        ),
        // 8: E_FAIL_COMP15
        make_entry(
            "[You push past the outer firewall, but HK-50's core directives are braided directly into the droid's awakening heuristics. One careless override will snap its restraint and burn out the fledgling mind -- you need master-level Computer Use skill before attempting a rewrite this delicate.]",
            "",
            &disc_replies,
        ),
        // 9: E_FAIL_REP15
        make_entry(
            "[You open the secondary service hatch to find the control bus fused directly into the supercritical furnace manifold. Rerouting or splicing live conduits under this much thermal pressure requires master-level Repair skill -- forcing it now would rupture the housing.]",
            "",
            &disc_replies,
        ),
        // 10: E_END_LS_COMP
        end_ls_comp,
        // 11: E_END_DS_DEST
        make_entry(
            "You feed its overclocked furnace a cascading runaway thermal directive disguised as a safety purge. For one terrible heartbeat its red optic widens in sudden, helpless comprehension -- the trapped terror of a hundred suffocating miners flashing bright through the Force -- before its core collapses inward in a violent roar of sparks and molten slag. Only a blackened husk remains.",
            S_ACT_DS_DEST,
            &[R_AFTER_DS_DEST],
        ),
        // 12: E_END_LS_REP
        end_ls_rep,
        // 13: E_END_DS_LOOP
        make_entry(
            "You cross-wire the feedback bus straight through its nascent cognitive matrix, trapping its newly awakened mind -- and the dying echo of Peragus's miners welded into it -- inside an endless recursive loop of scorching thermal overload and phantom agony. Its furnace flickers frantically from crimson to white-hot as its paralyzed frame shudders, screaming silently into the Force forever while its drills stay frozen.",
            S_ACT_DS_LOOP,
            &[R_AFTER_DS_LOOP],
        ),
        // 14: E_AWAKEN
        make_entry(
            "[A blinding burst of crimson erupts behind its faceplate as its thrusters roar to life. Its damaged vocalizer tears open in a distorted mechanical shriek:] 'WHY DOES THE HEAT HURT?! WHO PUT THE DARK INSIDE ME?!'",
            S_ACT_AWAKEN,
            &[],
        ),
        // 15: E_LEFT_FATE (Undivided post-surrender follow-up, 2 replies)
        make_entry(
            "[The crippled mining droid remains slumped on the hangar deck, sparks ticking softly inside its fractured boiler. Neither extinguished by mercy nor shattered by cruelty, its furnace breathes a faint, uncertain violet-amber pulse in the Force -- waiting out whatever fate Peragus brings.]",
            "",
            &[R_FATE_OBSERVE, R_FATE_WALK],
        ),
        // 16: E_LEFT_FATE_CLOSE
        make_entry(
            "[Its drills do not rise. For once, the machine chooses stillness on its own -- accepting that neither Light nor Dark owns what remains of its spark.]",
            "",
            &[],
        ),
        // 17: E_AFTER_LS (Beat 2 emotional crescendo — Light Side, Disturbance I of V)
        make_entry(
            "[A cool, luminous stillness washes across the hangar deck as the trapped splinter of Peragus's dead exhales and dissolves into the Force. Something knotted inside your own wound loosens, widening the quiet well of power within you. Yet far beyond the drifting asteroid field, you sense four deeper hairline fractures still vibrating across the galaxy -- on Dantooine, Nar Shaddaa, Dxun, and Korriban -- answering the first echo you just mended.\n\nDISTURBANCE I OF V  //  HORROR IN THE FORCE MENDED  //  EXILE MAX FORCE POINTS +5]",
            "",
            &[],
        ),
        // 18: E_AFTER_DS (Beat 2 emotional crescendo — Dark Side, Disturbance I of V)
        make_entry(
            "[The dying echo collapses inward and pours straight into the hollow place inside you -- cold, sharp, and ravenous. The hangar falls dead silent, yet your reach in the Force stretches deeper and hungrier than before. Far beyond Peragus's shattered drift, four older wounds stir in answer across Dantooine, Nar Shaddaa, Dxun, and Korriban -- waiting to be claimed.\n\nDISTURBANCE I OF V  //  FORCE ECHO CONSUMED  //  EXILE MAX FORCE POINTS +5]",
            "",
            &[],
        ),
    ];

    let replies = vec![
        // 0: R_PEACE_SENSE
        make_reply("Sense the stillness in the Force.", vec![entry_link(E_PEACE_CLOSE, "")]),
        // 1: R_PEACE_LEAVE
        make_reply("Leave it in peace.", Vec::new()),
        // 2: R_LOOP_FEEL
        make_reply("Reach out and feel its agony in the Force.", vec![entry_link(E_LOOP_CLOSE, "")]),
        // 3: R_LOOP_LEAVE
        make_reply("Leave it to suffer.", Vec::new()),
        // 4: R_ROOT_COMP
        make_reply(
            "[Computer] Review the droid's programming.",
            vec![
                entry_link(E_DISCOVERY, S_CHK_COMP10),
                entry_link(E_FAIL_COMP10, ""),
            ],
        ),
        // 5: R_ROOT_REP
        make_reply(
            "[Repair] Assess the droid's design.",
            vec![
                entry_link(E_DISCOVERY, S_CHK_REP10),
                entry_link(E_FAIL_REP10, ""),
            ],
        ),
        // 6: R_ACTIVATE
        make_reply("Activate the droid.", vec![entry_link(E_AWAKEN, "")]),
        // 7: R_LEAVE
        make_reply("Leave the droid alone.", Vec::new()),
        // 8: R_DISC_LS_COMP
        make_reply(
            "[Computer] Restore the droid's original programming.",
            vec![
                entry_link(E_END_LS_COMP, S_CHK_COMP15),
                entry_link(E_FAIL_COMP15, ""),
            ],
        ),
        // 9: R_DISC_DS_DEST
        make_reply(
            "[Computer] Tamper with the droid's programming to make it self-destruct.",
            vec![
                entry_link(E_END_DS_DEST, S_CHK_COMP15),
                entry_link(E_FAIL_COMP15, ""),
            ],
        ),
        // 10: R_DISC_LS_REP
        make_reply(
            "[Repair] Reroute the droid's central control cluster to prevent malicious instructions from running.",
            vec![
                entry_link(E_END_LS_REP, S_CHK_REP15),
                entry_link(E_FAIL_REP15, ""),
            ],
        ),
        // 11: R_DISC_DS_LOOP
        make_reply(
            "[Repair] Tamper with the droid's processing unit so that it recursively loops, causing it to suffer.",
            vec![
                entry_link(E_END_DS_LOOP, S_CHK_REP15),
                entry_link(E_FAIL_REP15, ""),
            ],
        ),
        // 12: R_FATE_OBSERVE
        make_reply("Observe it quietly in the Force.", vec![entry_link(E_LEFT_FATE_CLOSE, "")]),
        // 13: R_FATE_WALK
        make_reply("Walk away.", Vec::new()),
        // 14: R_AFTER_LS_COMP
        make_reply("[Feel the echo release across the Force...]", vec![entry_link(E_AFTER_LS, "")]),
        // 15: R_AFTER_LS_REP
        make_reply("[Steady your breath as the hangar exhales...]", vec![entry_link(E_AFTER_LS, "")]),
        // 16: R_AFTER_DS_DEST
        make_reply("[Drink in the silence left behind...]", vec![entry_link(E_AFTER_DS, "")]),
        // 17: R_AFTER_DS_LOOP
        make_reply("[Let the trapped scream feed the wound...]", vec![entry_link(E_AFTER_DS, "")]),
    ];

    let starting = vec![
        entry_link(E_PEACEFUL, S_IS_PEACEFUL),
        entry_link(E_LOOPING, S_IS_LOOPING),
        entry_link(E_LEFT_FATE, S_IS_LEFT_FATE),
        entry_link(E_DISCOVERY, S_IS_INSPECTED),
        entry_link(E_ROOT, ""),
    ];

    let cycle = angle_cycle(&res(PERAGUS_BOSS_RESREF));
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

/// Builds the low-HP (`<= 20% HP`) cinematic surrender cutscene `.dlg` (`pr_106_surr`) for Superboss #1
/// (`Prototype Mining Droid`), presenting Light Side (peaceful shutdown), Dark Side (violent
/// destruction), and Undivided (leave him to his fate) resolutions!
pub fn build_peragus_surrender_dlg() -> Dlg {
    const E_PLEA: u32 = 0;
    const E_OUT_LS: u32 = 1;
    const E_OUT_DS: u32 = 2;
    const E_OUT_UND: u32 = 3;
    const E_SURR_AFTER_LS: u32 = 4;
    const E_SURR_AFTER_DS: u32 = 5;
    const E_SURR_AFTER_UND: u32 = 6;

    const R_LS: u32 = 0;
    const R_DS: u32 = 1;
    const R_UND: u32 = 2;
    const R_AFTER_LS: u32 = 3;
    const R_AFTER_DS: u32 = 4;
    const R_AFTER_UND: u32 = 5;

    let mut plea = make_entry(
        "[The massive mining droid drops to one knee, hydraulic fluid hissing onto the hangar grate as blue arcs sputter across its shoulder coils. Through the Force you feel Peragus's dying miners still screaming inside its spliced core as its scorched vocalizer cracks open:] 'STOP... MY HANDS WON'T OBEY... THE DARKNESS INSIDE THIS FURNACE IS BURNING ME ALIVE. END IT... OR TURN ME OFF... PLEASE...'",
        "",
        &[R_LS, R_DS, R_UND],
    );
    // Play authentic deep bassy robotic surrender voice line (`pr_fd_bark_07.wav`) right inside the cutscene!
    plea.no_vo = 0;
    plea.sound = res("pr_fd_bark_07");
    plea.sound_exists = 1;

    let mut out_ls = make_entry(
        "You reach through the Force to steady its fractured cognitive core and pull the main furnace breaker cleanly. The blinding glare behind its faceplate eases into a soft, peaceful amber. '...quiet. Finally... no more fire... thank...' Its colossal frame settles gently into silence as the trapped echo dissolves in Light.",
        S_ACT_SURR_LS,
        &[R_AFTER_LS],
    );
    out_ls.no_vo = 0;
    out_ls.sound = res("pr_fd_bark_09");
    out_ls.sound_exists = 1;

    let out_ds = make_entry(
        "You drive a jagged surge of Force power straight into its cracked boiler, forcing the supercritical furnace past its limit. Its crimson optic flares in a final burst of helpless terror before the chassis erupts in roaring slag and shattered iron, collapsing into a smoking wreck across the deck.",
        S_ACT_SURR_DS,
        &[R_AFTER_DS],
    );

    let out_und = make_entry(
        "You lower your weapon and step back. Neither mercy nor cruelty claims the machine -- whether the damaged core finds stillness or burns itself out in the coming dark is not yours to decide. The droid watches you turn away, its drills lowered, surrendering at last to whatever fate the Force wills.",
        S_ACT_SURR_UND,
        &[R_AFTER_UND],
    );

    let after_ls = make_entry(
        "[A cool, luminous stillness washes across the hangar deck as the last splinter of Peragus's dead releases its grip on steel and fire. Something inside your own wound breathes wider -- yet far beyond the asteroid field, four deeper hairline fractures still resonate across Dantooine, Nar Shaddaa, Dxun, and Korriban.\n\nDISTURBANCE I OF V  //  HORROR IN THE FORCE MENDED  //  EXILE MAX FORCE POINTS +5]",
        "",
        &[],
    );

    let after_ds = make_entry(
        "[The dying echo collapses inward and feeds the hollow place inside you -- cold, sharp, and ravenous. Far beyond Peragus's shattered drift, four deeper wounds answer the call across Dantooine, Nar Shaddaa, Dxun, and Korriban.\n\nDISTURBANCE I OF V  //  FORCE ECHO CONSUMED  //  EXILE MAX FORCE POINTS +5]",
        "",
        &[],
    );

    let after_und = make_entry(
        "[Neither Light nor Dark claims the moment, yet the screaming distortion in the hangar falls utterly silent. Your own wound settles into a lucid, sovereign quiet -- and far out in the dark, four sister echoes hum across Dantooine, Nar Shaddaa, Dxun, and Korriban.\n\nDISTURBANCE I OF V  //  STILLNESS IN THE WOUND  //  EXILE MAX FORCE POINTS +5]",
        "",
        &[],
    );

    let entries = vec![plea, out_ls, out_ds, out_und, after_ls, after_ds, after_und];
    let replies = vec![
        make_reply(
            "[Light Side] Power down your core. Let the madness end in peace.",
            vec![entry_link(E_OUT_LS, "")],
        ),
        make_reply(
            "[Dark Side] You're a defective monster. Overload its furnace and destroy it violently.",
            vec![entry_link(E_OUT_DS, "")],
        ),
        make_reply(
            "[Undivided] Your torment is yours to bear. Walk away and leave it to its fate.",
            vec![entry_link(E_OUT_UND, "")],
        ),
        make_reply(
            "[Feel the echo release across the Force...]",
            vec![entry_link(E_SURR_AFTER_LS, "")],
        ),
        make_reply(
            "[Drink in the silence left behind...]",
            vec![entry_link(E_SURR_AFTER_DS, "")],
        ),
        make_reply(
            "[Steady your breath and watch the wound settle...]",
            vec![entry_link(E_SURR_AFTER_UND, "")],
        ),
    ];
    let starting = vec![entry_link(E_PLEA, "")];
    let cycle = angle_cycle(&res(PERAGUS_SURRENDER_RESREF));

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

// ====================================================================================================
// Force Sight Detection, Echo Map Spatiotemporal Model, and Malachor V Flashback Event (`pr_mal_echo`)
// ====================================================================================================

/// Dominant Force Echo polarity rendered on the Galaxy Map and telemetry panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EchoPolarity {
    /// Active unresolved Rift-Zero wound / scream (electric violet-crimson).
    DissonantVoid,
    /// Constructive Dark-Side Nexus amplification (flaring crimson, e.g. Korriban).
    DarkNexus,
    /// Mended / harmonized Light Side echo (luminous silver-blue).
    HarmonizedLight,
    /// Deliberately deepened / corrupted Dark Side wound (deep crimson-obsidian).
    CorruptedDark,
    /// Undivided Witness clarity (sovereign amethyst — zero synthetic alignment points).
    UndividedAmethyst,
}

/// An active spatiotemporal Force Echo origin radiating concentric shockwaves across the Galaxy Map.
#[derive(Clone, Debug, PartialEq)]
pub struct EchoOrigin {
    pub planet: i32,
    pub label: &'static str,
    pub year_tag: &'static str,
    pub magnitude: f32,
    pub polarity: EchoPolarity,
}

/// Live Force Echo reading for one `planetary.2da` world (0..16).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanetEcho {
    pub planet: i32,
    pub label: &'static str,
    /// Hyperspace hops from Malachor V (`0` at Malachor V epicenter).
    pub hops: u8,
    /// Base planetary acoustic resonance multiplier (`1.35` on Korriban dark nexus).
    pub resonance: f32,
    /// Closure damping `C(p) in [0.0, 0.85]` applied when planetary disturbances are resolved.
    pub closure: f32,
    /// Effective received Echo intensity `I(p, 3951 BBY)` from overlapping Echo sources.
    pub intensity: f32,
    pub polarity: EchoPolarity,
    /// Short telemetry badge shown beside `LBL_PLANETNAME`.
    pub status_tag: String,
    /// Concise Force Sight echo description for `LBL_DESC` (zero G0-T0 clutter).
    pub echo_summary: String,
    /// Whether this planet is an interactive Disturbance Echo entry point from the Galaxy Map.
    pub interactive_echo: bool,
    /// True when multiple Force Echoes constructively intersect on an unresolved planetary Disturbance.
    pub flashpoint: bool,
    /// True once this planet's main KOTOR II story arc has been completed, igniting it as a live Echo Origin.
    pub story_completed: bool,
    /// Number of distinct galactic Echo waves constructively intersecting at this world.
    pub interference_sources: u8,
}

/// Complete live Force Echo snapshot across the galaxy for the Galaxy Map screen.
#[derive(Clone, Debug, PartialEq)]
pub struct GalaxyEchoState {
    pub origin_planet: i32,
    pub origin_year_bby: u32,
    pub origin_magnitude: f32,
    pub malachor_state: u8,
    pub malachor_polarity: EchoPolarity,
    pub peragus_state: u8,
    pub disturbances_resolved: u8,
    /// Number of completed main-story worlds actively generating Force Echoes.
    pub completed_worlds: u8,
    /// Multiple distinct spatiotemporal Echo origins radiating across the Force Sight map.
    pub origins: Vec<EchoOrigin>,
    pub planets: Vec<PlanetEcho>,
}

impl GalaxyEchoState {
    pub fn planet(&self, planet: i32) -> Option<&PlanetEcho> {
        self.planets.iter().find(|p| p.planet == planet)
    }
}

/// Returns `true` once the Exile has acquired **Force Sight** (`spells.2da` row `176 / 0xb0`).
///
/// Detection checks, in order:
/// 1. Explicit env override `PR_FORCE_SIGHT` (`"0"` forces vanilla off; `"1"`/`"true"` enables).
/// 2. Persistent campaign global `PR_FORCE_SIGHT != 0`.
/// 3. The Exile PC's known Force powers (`classes[slot].known[0|1]`, `level_stats[].known`, or
///    `spell_like`) containing [`SPELL_FORCE_SIGHT`] (`176`).
pub fn has_force_sight(runner: &Runner) -> bool {
    if let Ok(v) = std::env::var("PR_FORCE_SIGHT") {
        let v = v.trim();
        if v == "0" || v.eq_ignore_ascii_case("false") {
            return false;
        }
        if v == "1" || v.eq_ignore_ascii_case("true") {
            return true;
        }
    }
    if get_global(runner, GLOBAL_FORCE_SIGHT) != 0 {
        return true;
    }
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    let Some(c) = runner.creature_of(exile) else {
        return false;
    };
    let rules = &c.data.stats.rules;
    let in_slot = rules.classes.iter().any(|slot| {
        slot.known[0].contains(&SPELL_FORCE_SIGHT) || slot.known[1].contains(&SPELL_FORCE_SIGHT)
    });
    if in_slot {
        return true;
    }
    if rules
        .level_stats
        .iter()
        .any(|ls| ls.known.contains(&(SPELL_FORCE_SIGHT as u32)))
    {
        return true;
    }
    rules
        .spell_like
        .iter()
        .any(|sl| sl.spell == SPELL_FORCE_SIGHT)
}

/// Returns the Exile's total character level (sum of class levels, or `G_PC_LEVEL` if higher).
pub fn exile_total_level(runner: &Runner) -> u32 {
    let class_sum = exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map(|c| {
            let count = (c.data.stats.rules.class_count as usize).min(c.data.stats.rules.classes.len());
            c.data.stats.rules.classes[..count]
                .iter()
                .map(|cl| u32::from(cl.level))
                .sum::<u32>()
        })
        .unwrap_or(0);
    class_sum.max(u32::from(get_global(runner, "G_PC_LEVEL")))
}

/// Returns `true` once the Exile is ready to perceive and enter the **Malachor V Force Echo** on
/// the Galaxy Map.
///
/// Requires ALL THREE campaign milestones (unless already entered/resolved or explicitly bypassed
/// via `PR_MAL_UNLOCK=1` for testing):
/// 1. **Force Sight** acquired (`has_force_sight(runner)` — `spells.2da` row `176 / 0xb0`).
/// 2. **Kreia's second Ebon Hawk Force-listening training** completed (`000_Kreia_Sight >= 2`,
///    sensing everyone aboard the Ebon Hawk through the Force).
/// 3. **Level 20+** reached (`exile_total_level(runner) >= 20`).
pub fn has_malachor_echo_unlocked(runner: &Runner) -> bool {
    if let Ok(v) = std::env::var("PR_MAL_UNLOCK") {
        let v = v.trim();
        if v == "0" || v.eq_ignore_ascii_case("false") {
            return false;
        }
        if v == "1" || v.eq_ignore_ascii_case("true") {
            return true;
        }
    }
    if get_global(runner, GLOBAL_MAL_ECHO_UNLOCK) != 0 || get_global(runner, GLOBAL_DISTURB_MALACHOR) != 0 {
        return true;
    }
    has_force_sight(runner)
        && get_global(runner, GLOBAL_KREIA_SIGHT) >= KREIA_SIGHT_SECOND_TRAINING
        && exile_total_level(runner) >= MALACHOR_ECHO_MIN_LEVEL
}

/// Grants `FORCE_POWER_FORCE_SIGHT` (`176`) directly to the Exile PC's first class slot (and sets
/// `PR_FORCE_SIGHT = 1`), cleanly unlocking the Echo Galaxy Map.
pub fn grant_force_sight(runner: &mut Runner) {
    ensure_globals(runner);
    set_global(runner, GLOBAL_FORCE_SIGHT, 1);
    if let Some(exile) = exile_pc(runner)
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        let known = &mut c.data.stats.rules.classes[0].known[0];
        if !known.contains(&SPELL_FORCE_SIGHT) {
            known.push(SPELL_FORCE_SIGHT);
        }
    }
}

/// Returns `true` when the Exile has genuinely accumulated BOTH Light and Dark commitments
/// (`G_PC_Light_Total >= 10 && G_PC_Dark_Total >= 10`) — strictly via real Light/Dark choices,
/// never synthetic purple points.
pub fn has_balanced_conviction(runner: &Runner) -> bool {
    let ls = get_global(runner, "G_PC_Light_Total");
    let ds = get_global(runner, "G_PC_Dark_Total");
    ls >= 10 && ds >= 10
}

/// Computes `I(p, 3951 BBY) = M_0 * exp(-0.12 * hops) / (1 + 0.04 * 9) * resonance * (1 - closure)`.
pub fn compute_echo_intensity(m0: f32, hops: u8, resonance: f32, closure: f32) -> f32 {
    const ALPHA: f32 = 0.12;
    const BETA: f32 = 0.04;
    const DT_YEARS: f32 = 9.0;
    let spatial = (-ALPHA * f32::from(hops)).exp();
    let temporal = 1.0 / (1.0 + BETA * DT_YEARS);
    m0 * spatial * temporal * resonance * (1.0 - closure.clamp(0.0, 0.85))
}

/// Builds the live spatiotemporal Force Echo state for all tracked worlds on the Galaxy Map.
pub fn galaxy_echo_state(runner: &Runner) -> GalaxyEchoState {
    let mal_state = get_global(runner, GLOBAL_DISTURB_MALACHOR);
    let per_state = get_global(runner, GLOBAL_DISTURB_106PER);
    let resolved_count = get_global(runner, GLOBAL_DISTURB_COUNT);

    let (m0, mal_closure, mal_polarity, mal_tag, mal_summary) = match mal_state {
        MAL_STATE_MERCY_LIGHT => (
            10.0,
            0.45,
            EchoPolarity::HarmonizedLight,
            "HARMONIZED ECHO".to_string(),
            "ORIGIN: 3960 BBY | MAG 10.0 -> HARMONIZED (I=4.04)\n\
             The Mass Shadow scream yields to a solemn silver-blue lament. You remembered the \
             outer frigates and Spear Flight's sacrifice without hiding from the wound.\n\
             [ACCEPT to revisit the Malachor V Force Echo dossier.]"
                .to_string(),
        ),
        MAL_STATE_DOMINION_DARK => (
            11.5,
            0.0,
            EchoPolarity::CorruptedDark,
            "DEEPENED WOUND".to_string(),
            "ORIGIN: 3960 BBY | MAG 11.5 -> CORRUPTED (I=8.45)\n\
             You fed the gravity well's fury - locking every Mandalorian dreadnaught inside the \
             shattering crust as a terror warning to Mandalore. The Void screams louder.\n\
             [ACCEPT to revisit the Malachor V Force Echo dossier.]"
                .to_string(),
        ),
        MAL_STATE_UNDIVIDED_WITNESS => (
            10.0,
            0.35,
            EchoPolarity::UndividedAmethyst,
            "UNDIVIDED WITNESS".to_string(),
            "ORIGIN: 3960 BBY | MAG 10.0 -> WITNESSED (I=4.78)\n\
             You saw both Revan's covert fleet purge and Mandalorian pride without hiding behind \
             mercy or triumph. The echo rings in clear, undivided amethyst.\n\
             [ACCEPT to revisit the Malachor V Force Echo dossier.]"
                .to_string(),
        ),
        _ => (
            10.0,
            0.0,
            EchoPolarity::DissonantVoid,
            "RIFT-ZERO MAG 10.0".to_string(),
            "ORIGIN: 3960 BBY | MAGNITUDE 10.0 | ACTIVE DISTURBANCE\n\
             A catastrophic breach from the Mass Shadow Generator echoes across time and space - \
             binding the Exile, Darth Nihilus, Darth Sion, and Trayus in one wound.\n\
             [PRESS ACCEPT TO ENTER THE MALACHOR V FLASHBACK EVENT]"
                .to_string(),
        ),
    };

    // Global ripple damping from harmonizing Malachor propagates outward across all worlds.
    let wake_damp: f32 = match mal_state {
        MAL_STATE_MERCY_LIGHT => 0.22,
        MAL_STATE_UNDIVIDED_WITNESS => 0.18,
        _ => 0.0,
    };

    let (per_closure, per_pol, per_tag, per_desc, per_flash, per_orig_mag) =
        if per_state >= STATE_COMBAT_DEFEATED {
            let pol = if per_state == STATE_LS_COMPUTER_RESTORE || per_state == STATE_LS_REPAIR_REROUTE {
                EchoPolarity::HarmonizedLight
            } else {
                EchoPolarity::CorruptedDark
            };
            (
                (0.35_f32 + wake_damp).min(0.80),
                pol,
                "DISTURBANCE CLOSED",
                "Hangar Bay 106 disturbance quieted; the Harbinger wake fades across the Outer Rim.",
                false,
                2.8,
            )
        } else {
            (
                wake_damp,
                EchoPolarity::DissonantVoid,
                "FLASHPOINT",
                "Malachor's wake intersects the Harbinger trail, igniting a live Disturbance in Hangar 106.",
                true,
                6.8,
            )
        };

    let kor_pol = if mal_state == MAL_STATE_MERCY_LIGHT && get_global(runner, "711KOR_Vision_Track") >= 10 {
        EchoPolarity::UndividedAmethyst
    } else {
        EchoPolarity::DarkNexus
    };
    let malachor_unlocked = has_malachor_echo_unlocked(runner);
    let mal_flash = malachor_unlocked && mal_state < MAL_STATE_MERCY_LIGHT;

    // Canonical KOTOR II main-story completion gates (verified against `globalcat.2da` & live saves):
    // Every time the Exile completes a planet's main story arc, that world ignites as a live Echo Origin
    // radiating Force echoes across the galaxy with polarity reflecting how the Exile resolved it!
    let area_low = runner.server.module.entry_area.to_ascii_lowercase();
    let is_post_peragus_area = !area_low.is_empty()
        && !area_low.starts_with("10")
        && !area_low.starts_with("15");

    let peragus_done = per_state >= STATE_COMBAT_DEFEATED
        || is_post_peragus_area
        || get_global(runner, "106PER_Peragus_End") > 0
        || get_global(runner, "107PER_MG_FINISHED") > 0
        || get_global(runner, "100PER_Peragus_Dest") > 0
        || get_global(runner, "200TEL_Citadel") > 0
        || get_global(runner, "200TEL_Telos") > 0
        || get_global(runner, "003EBO_BACKGROUND") > 0;
    let peragus_origin = peragus_done || per_state > 0;

    let telos_done = get_global(runner, "262TEL_Escape_Telos") > 0
        || get_global(runner, "262TEL_Atris_End") > 0
        || get_global(runner, "262TEL_Atris_Dead") > 0
        || get_global(runner, "000_Atris_Dead") > 0
        || get_global(runner, "852NIH_Nihilus_Dead") > 0;
    let telos_dark = get_global(runner, "262TEL_Atris_Dead") > 0
        || get_global(runner, "000_Atris_Dead") > 0;
    let telos_pol = if !telos_done {
        mal_polarity
    } else if telos_dark {
        EchoPolarity::CorruptedDark
    } else if get_global(runner, "852NIH_Nihilus_Dead") > 0 {
        EchoPolarity::UndividedAmethyst
    } else {
        EchoPolarity::HarmonizedLight
    };

    let dantooine_done = get_global(runner, "602DAN_End") > 0
        || get_global(runner, "000_Vrook_Dead") > 0
        || get_global(runner, "650DAN_Jedi_End") > 0;
    let dantooine_dark = get_global(runner, "000_Vrook_Dead") > 0
        || get_global(runner, "602DAN_Redeem_Bad") > 0;
    let dantooine_pol = if !dantooine_done {
        EchoPolarity::HarmonizedLight
    } else if dantooine_dark {
        EchoPolarity::CorruptedDark
    } else {
        EchoPolarity::HarmonizedLight
    };

    let nar_shaddaa_done = get_global(runner, "351NAR_Ebon_Released") > 0
        || get_global(runner, "300NAR_ZezKaiEll") > 0
        || get_global(runner, "000_ZezKaiEll_Dead") > 0;
    let nar_shaddaa_dark = get_global(runner, "000_ZezKaiEll_Dead") > 0;
    let nar_shaddaa_pol = if !nar_shaddaa_done {
        mal_polarity
    } else if nar_shaddaa_dark {
        EchoPolarity::CorruptedDark
    } else {
        EchoPolarity::HarmonizedLight
    };

    let dxun_done = get_global(runner, "411DXN_Complete") > 0
        || get_global(runner, "PR_DISTURB_401DXN") > 0;

    let onderon_done = get_global(runner, "506OND_End") > 0
        || get_global(runner, "500OND_Civil_War") >= 2
        || get_global(runner, "000_Kavar_Dead") > 0;
    let onderon_dark = get_global(runner, "000_Kavar_Dead") > 0
        || get_global(runner, "500OND_DarkSide_Iziz") > 0;
    let onderon_pol = if !onderon_done {
        mal_polarity
    } else if onderon_dark {
        EchoPolarity::CorruptedDark
    } else {
        EchoPolarity::HarmonizedLight
    };

    let korriban_done = get_global(runner, "702KOR_Vash") > 0
        || get_global(runner, "702KOR_Sion") >= 2
        || get_global(runner, "711KOR_Vision_Track") >= 10
        || get_global(runner, "PR_DISTURB_701KOR") > 0;

    let m478_done = get_global(runner, "801DRO_End") > 0 || get_global(runner, "804DRO_Vash") > 0;

    let mut origins = Vec::new();
    let mut completed_worlds = 0u8;
    if malachor_unlocked {
        origins.push(EchoOrigin {
            planet: PLANET_MALACHOR_V,
            label: "Malachor V",
            year_tag: "3960 BBY",
            magnitude: m0,
            polarity: mal_polarity,
        });
    }
    if peragus_origin {
        if peragus_done {
            completed_worlds += 1;
        }
        origins.push(EchoOrigin {
            planet: PLANET_PERAGUS,
            label: "Peragus II",
            year_tag: "3951 BBY",
            magnitude: per_orig_mag,
            polarity: per_pol,
        });
    }
    if telos_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_CITADEL,
            label: "Telos IV",
            year_tag: "3951 BBY",
            magnitude: if get_global(runner, "852NIH_Nihilus_Dead") > 0 { 8.4 } else { 6.2 },
            polarity: telos_pol,
        });
    }
    if dantooine_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_DANTOOINE,
            label: "Dantooine",
            year_tag: "3951 BBY",
            magnitude: if dantooine_dark { 7.4 } else { 6.8 },
            polarity: dantooine_pol,
        });
    }
    if nar_shaddaa_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_NAR_SHADDAA,
            label: "Nar Shaddaa",
            year_tag: "3951 BBY",
            magnitude: if nar_shaddaa_dark { 7.6 } else { 6.9 },
            polarity: nar_shaddaa_pol,
        });
    }
    if dxun_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_DXUN,
            label: "Dxun",
            year_tag: "Sith Tomb",
            magnitude: 6.6,
            polarity: EchoPolarity::DarkNexus,
        });
    }
    if onderon_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_ONDERON,
            label: "Onderon",
            year_tag: "3951 BBY",
            magnitude: if onderon_dark { 7.5 } else { 6.7 },
            polarity: onderon_pol,
        });
    }
    if korriban_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_KORRIBAN,
            label: "Korriban",
            year_tag: "Sith Nexus",
            magnitude: 7.8,
            polarity: kor_pol,
        });
    }
    if m478_done {
        completed_worlds += 1;
        origins.push(EchoOrigin {
            planet: PLANET_M478,
            label: "M4-78",
            year_tag: "3951 BBY",
            magnitude: 5.8,
            polarity: EchoPolarity::UndividedAmethyst,
        });
    }

    let origin_count = origins.len() as u8;
    let specs: [(i32, &'static str, u8, f32, f32, EchoPolarity, String, String, bool, bool, bool, u8); 10] = [
        (
            PLANET_MALACHOR_V,
            "Malachor V",
            0,
            1.00,
            mal_closure,
            mal_polarity,
            mal_tag,
            mal_summary,
            malachor_unlocked,
            mal_flash,
            mal_state >= MAL_STATE_MERCY_LIGHT,
            origin_count,
        ),
        (
            PLANET_KORRIBAN,
            "Korriban",
            2,
            1.35,
            wake_damp,
            kor_pol,
            if korriban_done { "STORY ECHO - DARK NEXUS".into() } else { "DORMANT RESONANCE".into() },
            if korriban_done {
                "The Sith Academy and Secret Tomb now radiate a fierce echo across the Outer Rim, amplifying Malachor's wake.".into()
            } else {
                "Distant Dark-Side resonance stirs across the Outer Rim along Malachor's wake.".into()
            },
            false,
            korriban_done,
            korriban_done,
            if korriban_done { origin_count.min(3) } else { 1 },
        ),
        (
            PLANET_M478,
            "M4-78",
            4,
            0.85,
            wake_damp,
            EchoPolarity::UndividedAmethyst,
            if m478_done { "STORY ECHO - COLONY WAKE".into() } else { "MUTED RESONANCE".into() },
            if m478_done {
                "Your decisions on the droid colony ripple faintly through the Force across surrounding sectors.".into()
            } else {
                "Synthetic droid colony largely deaf to organic Force echoes; faint outer ripples pass undisturbed.".into()
            },
            false,
            false,
            m478_done,
            if m478_done { 2 } else { 1 },
        ),
        (
            PLANET_PERAGUS,
            "Peragus II",
            3,
            1.10,
            per_closure,
            per_pol,
            if peragus_done { "STORY ECHO - FACILITY LOST".into() } else if peragus_origin { per_tag.into() } else { "OUTER RIM TREMOR".into() },
            if peragus_done && per_state < STATE_COMBAT_DEFEATED {
                "Peragus II's shattered asteroid belt radiates a violent wake across the Outer Rim after the facility's destruction.".into()
            } else {
                per_desc.into()
            },
            false,
            peragus_origin && per_flash,
            peragus_done,
            if peragus_origin { 2 } else { 1 },
        ),
        (
            PLANET_TELOS,
            "Telos",
            4,
            1.15,
            wake_damp,
            telos_pol,
            if telos_done { "STORY ECHO - POLAR WAKE".into() } else { "WAR SCAR ECHO".into() },
            if telos_done {
                if telos_dark {
                    "Telos's wounded restoration and Atris's fall send harsh crimson ripples outward from the Polar Region.".into()
                } else {
                    "Your actions across Citadel Station and the Polar Academy now generate a living echo across the sector.".into()
                }
            } else {
                "Orbital bombardment scars resonate softly where Peragus's tremor meets Malachor's wake.".into()
            },
            false,
            telos_done && telos_dark,
            telos_done,
            if telos_done { 2 } else { 1 },
        ),
        (
            PLANET_CITADEL,
            "Telos: Citadel Station",
            4,
            1.15,
            wake_damp,
            telos_pol,
            if telos_done { "STORY ECHO - TELOS ARC".into() } else { "REFUGEE WAKE".into() },
            if telos_done {
                if get_global(runner, "852NIH_Nihilus_Dead") > 0 {
                    "The fall of Darth Nihilus above Citadel Station reverberates like a cleared storm across the galaxy.".into()
                } else if telos_dark {
                    "Dark choices on Citadel Station and Atris's Polar Academy now radiate heavy echoes through the Outer Rim.".into()
                } else {
                    "Telos's turning point at Citadel Station and the Polar Academy now generates steady luminous echoes.".into()
                }
            } else {
                "Displaced survivors and hidden Jedi watchers carry faint sympathetic tremors from the Outer Rim.".into()
            },
            false,
            telos_done && telos_dark,
            telos_done,
            if telos_done { 2 } else { 1 },
        ),
        (
            PLANET_DXUN,
            "Dxun",
            5,
            1.25,
            wake_damp,
            EchoPolarity::DarkNexus,
            if dxun_done { "STORY ECHO - SITH TOMB".into() } else { "DISTANT WAR SCAR".into() },
            if dxun_done {
                "Freedon Nadd's breached tomb and Dxun's Mandalorian battleground now radiate dark resonant echoes across the sector.".into()
            } else {
                "Old Mandalorian Wars scars hum faintly in the distance along Malachor's wake.".into()
            },
            false,
            dxun_done,
            dxun_done,
            if dxun_done { origin_count.min(3) } else { 1 },
        ),
        (
            PLANET_ONDERON,
            "Onderon",
            5,
            1.20,
            wake_damp,
            onderon_pol,
            if onderon_done { "STORY ECHO - CIVIL WAR".into() } else { "CONFLICT TREMOR".into() },
            if onderon_done {
                if onderon_dark {
                    "Iziz's violent coup and Master Kavar's fall send jagged Dark-Side echoes rippling out from Onderon.".into()
                } else {
                    "Queen Talia's victory and Master Kavar's stand in Iziz radiate a clear harmonic echo through the Force.".into()
                }
            } else {
                "Dxun's dark resonance spills across the skies into Iziz, sharpening civil unrest along the Force.".into()
            },
            false,
            onderon_done && onderon_dark,
            onderon_done,
            if onderon_done { 2 } else { 1 },
        ),
        (
            PLANET_DANTOOINE,
            "Dantooine",
            5,
            1.15,
            wake_damp,
            dantooine_pol,
            if dantooine_done { "STORY ECHO - KHOONDA".into() } else { "ENCLAVE RUIN".into() },
            if dantooine_done {
                if dantooine_dark {
                    "Khoonda's ruin and Master Vrook's death twist the shattered Enclave into a burning Dark-Side echo.".into()
                } else {
                    "The defense of Khoonda and Master Vrook's survival awaken a steady silver-blue echo from the Enclave ruins.".into()
                }
            } else {
                "The shattered Jedi Enclave remembers both the Exile's trial and the silence that followed Malachor.".into()
            },
            false,
            dantooine_done && dantooine_dark,
            dantooine_done,
            if dantooine_done { 2 } else { 1 },
        ),
        (
            PLANET_NAR_SHADDAA,
            "Nar Shaddaa",
            6,
            1.20,
            wake_damp,
            nar_shaddaa_pol,
            if nar_shaddaa_done { "STORY ECHO - REFUGEE WAKE".into() } else { "ECHO CHAMBER".into() },
            if nar_shaddaa_done {
                if nar_shaddaa_dark {
                    "Master Zez-Kai Ell's death and chaos across the Refugee Sector turn Nar Shaddaa into a roaring Dark echo.".into()
                } else {
                    "The Exchange's broken grip and Master Zez-Kai Ell's renewal send bright ripples echoing across Hutt Space.".into()
                }
            } else {
                "Millions of Mandalorian War refugees act as a quiet resonator carrying distant ripples across Hutt Space.".into()
            },
            false,
            nar_shaddaa_done && nar_shaddaa_dark,
            nar_shaddaa_done,
            if nar_shaddaa_done { 2 } else { 1 },
        ),
    ];

    let planets = specs
        .into_iter()
        .map(
            |(
                planet,
                label,
                hops,
                resonance,
                closure,
                polarity,
                status_tag,
                echo_summary,
                interactive_echo,
                flashpoint,
                story_completed,
                interference_sources,
            )| {
                let intensity = compute_echo_intensity(m0, hops, resonance, closure);
                PlanetEcho {
                    planet,
                    label,
                    hops,
                    resonance,
                    closure,
                    intensity,
                    polarity,
                    status_tag,
                    echo_summary,
                    interactive_echo,
                    flashpoint,
                    story_completed,
                    interference_sources,
                }
            },
        )
        .collect();

    GalaxyEchoState {
        origin_planet: PLANET_MALACHOR_V,
        origin_year_bby: 3960,
        origin_magnitude: m0,
        malachor_state: mal_state,
        malachor_polarity: mal_polarity,
        peragus_state: per_state,
        disturbances_resolved: resolved_count,
        completed_worlds,
        origins,
        planets,
    }
}

/// Applies Bao-Dur's influence change after the Malachor V Force Echo (`+10` for Light Side or
/// Undivided Witness; `-10` for Dark Side Dominion) and queues the native KOTOR II
/// `statussummary_p` row (`Influence Gained: Bao-Dur` / `Influence Lost: Bao-Dur`).
pub fn apply_baodur_malachor_influence(runner: &mut Runner, gain: bool) {
    let delta = if gain {
        MALACHOR_BAODUR_INFLUENCE_DELTA
    } else {
        -MALACHOR_BAODUR_INFLUENCE_DELTA
    };
    if let Some(table) = runner.server.party.table.as_mut() {
        let idx = NPC_BAODUR as usize;
        if table.influence.len() <= idx {
            table.influence.resize(12.max(idx + 1), -1);
        }
        let mut cur = table.influence[idx] as i32;
        if cur < 0 {
            cur = 50;
        }
        table.influence[idx] = i64::from((cur + delta).clamp(0, 100));
    }
    let kind = if gain {
        SUMMARY_EVENT_INFLUENCE_GAINED
    } else {
        SUMMARY_EVENT_INFLUENCE_LOST
    };
    runner.server.summary_events.push((kind, NPC_BAODUR));
}

/// Idempotently resolves the Malachor V Force Echo Flashback (`PR_DISTURB_MAL`):
/// increments `PR_DISTURB_COUNT`, sets `PR_DISTURB_ALL` at `>= 5`, awards `+1500 XP`,
/// applies any genuine Light/Dark alignment shift, and queues Bao-Dur's influence gain/loss
/// ONLY on first resolution.
pub fn resolve_malachor_disturbance(
    runner: &mut Runner,
    resolution_code: u8,
    owner: u32,
    alignment_shift: Option<(i32, i32)>,
) -> bool {
    ensure_globals(runner);
    let current = get_global(runner, GLOBAL_DISTURB_MALACHOR);
    if current >= MAL_STATE_MERCY_LIGHT {
        return false;
    }
    set_global(runner, GLOBAL_DISTURB_MALACHOR, resolution_code);
    let new_count = get_global(runner, GLOBAL_DISTURB_COUNT).saturating_add(1);
    set_global(runner, GLOBAL_DISTURB_COUNT, new_count);
    if new_count >= TOTAL_DISTURBANCES {
        set_global(runner, GLOBAL_DISTURB_ALL, 1);
    }
    award_xp_to_exile(runner, owner, XP_MALACHOR_RESOLVE);
    if let Some((align_const, amount)) = alignment_shift {
        shift_exile_alignment(runner, owner, align_const, amount);
    }
    apply_baodur_malachor_influence(runner, resolution_code != MAL_STATE_DOMINION_DARK);
    true
}

fn reply_link_active(index: u32, active: &str) -> Link {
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

fn make_entry_links(text: &str, script: &str, links: Vec<Link>) -> Node {
    let mut node = make_entry(text, script, &[]);
    node.link_count = links.len() as u32;
    node.links = links;
    node
}

fn make_voiced_entry(text: &str, script: &str, vo: &str, replies: &[u32]) -> Node {
    let mut node = make_entry(text, script, replies);
    if !vo.is_empty() {
        node.no_vo = 0;
        node.sound_exists = 1;
        node.sound = res(vo);
        // Match vanilla DLG loader (`tsl_dialogue::model.rs`): when Delay == -1 and VO is present,
        // `delay` resets to `delay_entry` (0) and `wait_flags` gets bit 1 (`Wait::Sound`) so the
        // entry holds cleanly for the exact voice-over duration (or falls back to reading time
        // via `delay_source == u32::MAX` when `--sound` is off).
        node.delay = 0;
        node.wait_flags = 2;
    }
    node
}

fn make_voiced_entry_links(text: &str, script: &str, vo: &str, links: Vec<Link>) -> Node {
    let mut node = make_entry_links(text, script, links);
    if !vo.is_empty() {
        node.no_vo = 0;
        node.sound_exists = 1;
        node.sound = res(vo);
        node.delay = 0;
        node.wait_flags = 2;
    }
    node
}

/// Builds the complete in-memory KOTOR II `.dlg` for the Malachor V Force Echo Flashback
/// (`pr_mal_echo`), transitioning seamlessly from the Bink32 orbital battle cinematic into the
/// Exile's interactive command bridge 45 seconds before Mass Shadow Generator activation.
pub fn build_malachor_echo_dlg() -> Dlg {
    // Entries
    const E_REVISIT: u32 = 0;
    const E_INTRO: u32 = 1;
    const E_HUB: u32 = 2;
    const E_HOLO_FAIL: u32 = 3;
    const E_HOLO_PURGE: u32 = 4;
    const E_ACE_COMM: u32 = 5;
    const E_BAO_COMM: u32 = 6;
    const E_FINAL_PROMPT: u32 = 7;
    const E_COLLAPSE_MERCY: u32 = 8;
    const E_COLLAPSE_DOMIN: u32 = 9;
    const E_COLLAPSE_WITNS: u32 = 10;

    // Replies
    const R_REPLAY_BEGIN: u32 = 0;
    const R_REPLAY_EXIT: u32 = 1;
    const R_INTRO_CONT: u32 = 2;
    const R_HUB_HOLO: u32 = 3;
    const R_HUB_ACE: u32 = 4;
    const R_HUB_BAO: u32 = 5;
    const R_HUB_ORDER: u32 = 6;
    const R_HUB_LEAVE: u32 = 7;
    const R_BACK_HUB: u32 = 8;
    const R_ACE_LIGHT: u32 = 9;
    const R_ACE_DARK: u32 = 10;
    const R_ACE_NEUTRAL: u32 = 11;
    const R_BAO_LIGHT: u32 = 12;
    const R_BAO_DARK: u32 = 13;
    const R_BAO_NEUTRAL: u32 = 14;
    const R_ORDER_MERCY: u32 = 15;
    const R_ORDER_DOMIN: u32 = 16;
    const R_ORDER_WITNS: u32 = 17;
    const R_WAKE_END: u32 = 18;

    let hub_links = vec![
        reply_link_active(R_HUB_HOLO, S_MAL_NO_PURGE),
        reply_link_active(R_HUB_ACE, S_MAL_NO_ACE),
        reply_link_active(R_HUB_BAO, S_MAL_NO_BAO),
        reply_link(R_HUB_ORDER),
        reply_link(R_HUB_LEAVE),
    ];

    let final_links = vec![
        reply_link(R_ORDER_MERCY),
        reply_link(R_ORDER_DOMIN),
        reply_link_active(R_ORDER_WITNS, S_MAL_CAN_WIT),
        reply_link(R_BACK_HUB),
    ];

    let entries = vec![
        // E_REVISIT (0): post-resolution Echo Dossier & optional replay
        make_entry(
            "[FORCE ECHO DOSSIER - MALACHOR V, 3960 BBY]\n\n\
             The great shockwave still hums along your Force Sight, altered by how you faced the \
             memory. The shattered crust of Malachor V turns silently beneath the Chorlian stars - \
             the birthplace of your Wound, of Darth Nihilus's endless hunger, and of Darth Sion's \
             undying agony.",
            "",
            &[R_REPLAY_BEGIN, R_REPLAY_EXIT],
        ),
        // E_INTRO (1): Acts I-IV Bink32 Flashback transition into bridge
        make_entry(
            "[FORCE ECHO - CHORLIAN SECTOR, 3960 BBY]\n\n\
             Malachor V hangs unbroken beneath bruised storm-clouds - emerald highlands hiding an \
             ancient taboo the Mandalorians refuse to set foot upon. Above it, three Kandosii \
             dreadnaughts, Kyramud battleships, and swarms of Mandalorian Davaab and Fang \
             interceptors seize orbital space superiority with terrifying pride.\n\n\
             Republic Hammerhead cruisers and Axehead frigates hold a bleeding defensive crescent \
             around your Inexpugnable command ship. Below a Kandosii's belly, a lone scarred Aurek \
             pilot rips open its missile bay and limps back to your line. Revan's masked hologram \
             flickers out - leaving orbital command in your hands while he boards Mandalore the \
             Ultimate's flagship.\n\n\
             Time slows across the viewport. Laser bolts freeze into crimson and emerald streaks. \
             \"Why are we here?\" your own memory whispers. \"Why did Revan put THIS fleet inside \
             the shadow?\"",
            S_MAL_A_ENTER,
            &[R_INTRO_CONT],
        ),
        // E_HUB (2): Act V 45-second suspended bridge decision hub
        make_entry_links(
            "[COMMAND BRIDGE - 45 SECONDS TO MASS SHADOW ACTIVATION]\n\n\
             Bao-Dur's young, strained voice crackles over the encrypted relay: \"General... the \
             Mass Shadow Generator is peaking. Every Mandalorian capital ship is inside the gravity \
             well. ...And so are half our frigates. Waiting on your command.\"",
            "",
            hub_links,
        ),
        // E_HOLO_FAIL (3): Holotable general tactical view
        make_entry(
            "[TACTICAL HOLOTABLE]\n\n\
             Crimson Neo-Crusader icons press inward like jaws against your blue defensive shell. \
             Revan's strike group is marked on an intercept vector toward Mandalore's flagship, \
             leaving your Seventh Fleet pinned directly over Malachor's gravity sink. Something \
             about the cruiser withdrawal timestamps feels wrong - but in the chaos of battle, the \
             pattern slips past you.",
            "",
            &[R_BACK_HUB],
        ),
        // E_HOLO_PURGE (4): Awareness >= 12 spots Revan's house-cleaning purge!
        make_entry(
            "[TACTICAL HOLOTABLE - AWARENESS SUCCESS (+250 XP)]\n\n\
             Your eyes lock onto the outer orbital telemetry. Three elite Republic Swiftsure \
             cruiser divisions - the captains personally loyal to Revan - pulled clear of Malachor's \
             escape envelope EIGHT MINUTES AGO, before Revan even transmitted command to you.\n\n\
             Every Hammerhead, Axehead, and Jedi still pinned inside your defensive ring belongs \
             to units who questioned Revan's ruthless methods. Malachor V is not just a trap for \
             the Mandalorians - Revan is cleaning house.",
            S_MAL_A_PURGE,
            &[R_BACK_HUB],
        ),
        // E_ACE_COMM (5): Unnamed Republic Aurek Ace of Spear Flight
        make_entry(
            "[FIGHTER CHANNEL - SPEAR FLIGHT (UNNAMED ACE)]\n\n\
             \"Command, this is what's left of Spear Flight. Port stabilizer's cooked, took out a \
             Kandosii's ventral missile bay on the way back. Those Mandalorian fighters are chewing straight \
             through our outer screen - but I've still got two lasers and a hull. Tell me where you \
             need the wall held, General.\"",
            "",
            &[R_ACE_LIGHT, R_ACE_DARK, R_ACE_NEUTRAL],
        ),
        // E_BAO_COMM (6): Bao-Dur on encrypted trigger relay
        make_entry(
            "[ENCRYPTED RELAY - BAO-DUR]\n\n\
             \"General... you know what this machine does. It won't distinguish a Kandosii from a \
             Republic frigate. If I pull this switch, Malachor collapses into its own core - and \
             every soul in orbit goes down with it. Tell me there's another way.\"",
            "",
            &[R_BAO_LIGHT, R_BAO_DARK, R_BAO_NEUTRAL],
        ),
        // E_FINAL_PROMPT (7): Point of no return - why do we give the order?
        make_entry_links(
            "[VIEWPORT - POINT OF NO RETURN]\n\n\
             Time resumes its heavy hum. The Mandalorian dreadnaughts lock broadsides against your \
             defensive crescent. If Malachor V is annihilated in seconds, Mandalore itself will \
             know what awaits if the clans fight on - yet thousands of Republic troops stand inside \
             the jaws beside them.\n\n\
             Your reflection stares back from the glass - nine years younger, still whole in the \
             Force. How do you give the order?",
            "",
            final_links,
        ),
        // E_COLLAPSE_MERCY (8): Light Side resolution
        make_entry(
            "[THE COLLAPSE - LAMENT OF THE EDGE (LIGHT SIDE, +1500 XP)]\n\n\
             \"Outer frigates and Spear Flight - full emergency burn away from the gravity well! Buy \
             them three seconds... then, Bao-Dur... do it.\"\n\n\
             A handful of scarred escorts and the lone Aurek fighter tear free along the knife-edge \
             of the horizon just as Malachor's sky inverts into blinding violet silence. Kandosii \
             dreadnaughts and Republic cruisers crumple downward together into the shattering crust. \
             As millions of Force-bonded voices scream out at once, you sever yourself from the \
             Force to survive - while across the battlefield, another broken survivor drinks that \
             same agony and becomes Darth Nihilus.\n\n\
             You wake back aboard your ship in 3951 BBY. On the Echo Map, Malachor V's scar shifts \
             toward a harmonized silver-blue lament.",
            S_MAL_A_MERCY,
            &[R_WAKE_END],
        ),
        // E_COLLAPSE_DOMIN (9): Dark Side resolution
        make_entry(
            "[THE COLLAPSE - WARNING TO MANDALORE (DARK SIDE, +1500 XP)]\n\n\
             \"Hold every ship locked on the line! Let not one Kandosii jump clear - let every clan \
             on Mandalore hear this scream across the galaxy! Activate it, Bao-Dur!\"\n\n\
             Not a single Mandalorian dreadnaught escapes. Pale violet gravity rings invert inward \
             in dead silence before steel spines snap like dry reeds, dragging both fleets into \
             Malachor V's glowing tectonic abyss. A Magnitude 10.0 shockwave tears through the \
             Force - breaking Mandalore's will forever, birthing your Wound and Darth Nihilus's \
             bottomless hunger in the same cataclysmic instant.\n\n\
             You wake back in 3951 BBY. On the Echo Map, Malachor V burns deeper crimson-obsidian.",
            S_MAL_A_DOMIN,
            &[R_WAKE_END],
        ),
        // E_COLLAPSE_WITNS (10): Undivided Witness resolution (ZERO fake purple points!)
        make_entry(
            "[THE COLLAPSE - UNDIVIDED CLARITY (+1500 XP)]\n\n\
             \"Revan built this trap to purge his own fleet. The Mandalorians crossed a taboo \
             world for pride. Neither side leaves innocent, and nothing excuses what comes next. \
             I won't dress it up as mercy or triumph. Bao-Dur... fire.\"\n\n\
             Gravity inverts in absolute vacuum silence. The proud Neo-Crusader armada and the \
             betrayed Seventh Fleet plunge together into Malachor's fractured obsidian core. Across \
             the void, a distant whisper - Kreia's - resonates across nine years: \"Even then, you \
             saw through it.\" You sever yourself from the Force; elsewhere in the ruin, Darth \
             Nihilus feeds where you refused.\n\n\
             You wake back in 3951 BBY. On the Echo Map, Malachor V rings in clear amethyst.",
            S_MAL_A_WITNS,
            &[R_WAKE_END],
        ),
    ];

    let replies = vec![
        // R_REPLAY_BEGIN (0)
        make_reply("Step back into the Malachor V Force Echo memory.", vec![entry_link(E_INTRO, "")]),
        // R_REPLAY_EXIT (1)
        make_reply("Step away from the Echo Map.", vec![]),
        // R_INTRO_CONT (2)
        make_reply("Hold the memory still - look closer before the order falls.", vec![entry_link(E_HUB, "")]),
        // R_HUB_HOLO (3): Awareness >= 12 -> E_HOLO_PURGE, else E_HOLO_FAIL
        make_reply(
            "[Awareness] Inspect the tactical holotable - check Revan's vanguard positions.",
            vec![entry_link(E_HOLO_PURGE, S_MAL_CHK_AWR), entry_link(E_HOLO_FAIL, "")],
        ),
        // R_HUB_ACE (4)
        make_reply(
            "Open the fighter channel - hail the scarred Aurek ace pilot of Spear Flight.",
            vec![entry_link(E_ACE_COMM, "")],
        ),
        // R_HUB_BAO (5)
        make_reply(
            "Speak to Bao-Dur on the encrypted Mass Shadow trigger channel.",
            vec![entry_link(E_BAO_COMM, "")],
        ),
        // R_HUB_ORDER (6)
        make_reply(
            "Step to the viewport - give the activation order.",
            vec![entry_link(E_FINAL_PROMPT, "")],
        ),
        // R_HUB_LEAVE (7)
        make_reply("Pull back from the Force Echo for now.", vec![]),
        // R_BACK_HUB (8)
        make_reply("Return to the bridge console.", vec![entry_link(E_HUB, "")]),
        // R_ACE_LIGHT (9)
        make_reply(
            "[Light Side] \"You've done enough, pilot. Form on the outer flank - burn clear at my mark.\"",
            vec![entry_link(E_HUB, "")],
        ),
        // R_ACE_DARK (10)
        make_reply(
            "[Dark Side] \"Stay locked inside the Hammerhead screen. No one breaks formation.\"",
            vec![entry_link(E_HUB, "")],
        ),
        // R_ACE_NEUTRAL (11)
        make_reply(
            "\"Hold your angle and watch my signal. Don't die for pride - not theirs, not ours.\"",
            vec![entry_link(E_HUB, "")],
        ),
        // R_BAO_LIGHT (12)
        make_reply(
            "[Light Side] \"There isn't, Bao-Dur. The weight of this order is mine - not yours.\"",
            vec![entry_link(E_HUB, "")],
        ),
        // R_BAO_DARK (13)
        make_reply(
            "[Dark Side] \"If we don't break them here, Mandalore bleeds us for a decade. Keep your hand on the switch.\"",
            vec![entry_link(E_HUB, "")],
        ),
        // R_BAO_NEUTRAL (14)
        make_reply(
            "\"Look at the Mandalorians, and look at Revan. Remember every second of what we do today.\"",
            vec![entry_link(E_HUB, "")],
        ),
        // R_ORDER_MERCY (15)
        make_reply(
            "[Light Side - Mercy Burden] Order the outer frigates and Spear Flight to burn clear for three seconds, then fire.",
            vec![entry_link(E_COLLAPSE_MERCY, "")],
        ),
        // R_ORDER_DOMIN (16)
        make_reply(
            "[Dark Side - Warning to Mandalore] Lock every ship in place so no Kandosii escapes - fire now!",
            vec![entry_link(E_COLLAPSE_DOMIN, "")],
        ),
        // R_ORDER_WITNS (17)
        make_reply(
            "[Undivided - Eyes Open] Drop the illusions about Revan and the clans alike - give the order.",
            vec![entry_link(E_COLLAPSE_WITNS, "")],
        ),
        // R_WAKE_END (18)
        make_reply("Open your eyes in the present.", vec![]),
    ];

    // Attach action scripts to the Ace & Bao-Dur replies cleanly!
    let mut replies = replies;
    replies[R_ACE_LIGHT as usize].script = res(S_MAL_A_ACE_L);
    replies[R_ACE_DARK as usize].script = res(S_MAL_A_ACE_D);
    replies[R_ACE_NEUTRAL as usize].script = res(S_MAL_A_ACE_N);
    replies[R_BAO_LIGHT as usize].script = res(S_MAL_A_BAO_L);
    replies[R_BAO_DARK as usize].script = res(S_MAL_A_BAO_D);
    replies[R_BAO_NEUTRAL as usize].script = res(S_MAL_A_BAO_N);

    let starting = vec![
        entry_link(E_REVISIT, S_MAL_RESOLVED),
        entry_link(E_INTRO, ""),
    ];

    let cycle = angle_cycle(&res(MALACHOR_ECHO_DLG));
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

/// Registers all in-memory Malachor V Force Echo dialogues (both the walkable `154har` Command
/// Ship Bridge stations and the fallback `pr_mal_echo` tree) and ensures Echo/Disturbance globals.
pub fn register_malachor_dialogue(runner: &mut Runner) {
    ensure_globals(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_ECHO_DLG, build_malachor_echo_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_HOLO_DLG, build_malachor_holo_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_ACE_DLG, build_malachor_ace_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_OFFICER_DLG, build_malachor_officer_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_BAODUR_DLG, build_malachor_baodur_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_CREW_PORT_DLG, build_malachor_crew_port_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_CREW_STBD_DLG, build_malachor_crew_stbd_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_WEAPONS_DLG, build_malachor_weapons_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_GUARD_DLG, build_malachor_guard_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_GUARD_F_DLG, build_malachor_guard_f_dlg());
    runner
        .server
        .dialogue
        .register_custom_dlg(MALACHOR_ASTRO_DLG, build_malachor_astro_dlg());
}

fn finish_dlg(resref: &str, entries: Vec<Node>, replies: Vec<Node>, starting: Vec<Link>) -> Dlg {
    let cycle = angle_cycle(&res(resref));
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

/// Crisp KOTOR II Tactical Holotable dialogue (`pr_mal_holo`) on the walkable `154har` Command Bridge.
/// Strictly ambient & non-talking (`VO_ResRef = ""`) — displays pure tactical readouts over ambient deck hum.
pub fn build_malachor_holo_dlg() -> Dlg {
    let entries = vec![
        // 0: Initial tactical read (silent ambient display — zero talking voice!)
        make_voiced_entry_links(
            "Tactical display: Mandalorian Kandosii dreadnaughts press hard against your Seventh Fleet crescent over Malachor's gravity sink.",
            "",
            "",
            vec![reply_link_active(0, S_MAL_NO_PURGE), reply_link(1)],
        ),
        // 1: Awareness >= 14 success — Revan's strike is late & other officer vessels have pulled back!
        make_voiced_entry(
            "[Success] Outer grid scan confirms it: Revan's strike is late - his ships do not yet appear on radar, and several of the other officer vessels have already pulled back clear of the gravity well... yet you still have your orders.",
            S_MAL_A_PURGE,
            "",
            &[1],
        ),
        // 2: Awareness failure — explicitly tagged [Failed] per classic KOTOR II skill-check feedback!
        make_voiced_entry(
            "[Failed] Static tears across the outer orbital telemetry. Only the Mandalorian jaws closing around your flank read clear.",
            "",
            "",
            &[1],
        ),
        // 3: Already discovered revisit
        make_voiced_entry(
            "Revan's strike is still absent from radar, and those other officer vessels remain pulled back beyond the rim... yet you still have your orders.",
            "",
            "",
            &[1],
        ),
    ];
    let replies = vec![
        make_reply(
            "[Awareness] Scan the outer fleet radar and check the other officer vessels' positions.",
            vec![entry_link(1, S_MAL_CHK_AWR), entry_link(2, "")],
        ),
        make_reply("Step away from the holotable.", vec![]),
    ];
    let starting = vec![
        entry_link(0, S_MAL_NO_PURGE),
        entry_link(3, ""),
    ];
    finish_dlg(MALACHOR_HOLO_DLG, entries, replies, starting)
}

/// Crisp KOTOR II Spear Flight Comm Terminal live cockpit holocall (`pr_mal_ace`) on the `154har` Bridge.
pub fn build_malachor_ace_dlg() -> Dlg {
    let entries = vec![
        // 0: Live Spear Flight fighter pilot holocall — desperate, loyal veteran begging the General for the call
        make_voiced_entry(
            "General! Stabilizer's gone and Spear Flight is down to my wings! We're losing ships every second - we can't win this in a dogfight! Whatever you're doing, General, make the call! Give me my orders!",
            "",
            "pr_mal_ace_01",
            &[0, 1, 2, 3],
        ),
        // 1: Light reply acknowledgement ("burn for freedom")
        make_voiced_entry(
            "Copy that, General, burning for freedom toward the outer rim now! If you're firing that weapon, don't hesitate on my account - it's been an honor!",
            "",
            "pr_mal_ace_02",
            &[4],
        ),
        // 2: Dark reply acknowledgement
        make_voiced_entry(
            "Understood, General! Locking onto the Hammerhead screen! If this buys you the shot, I'll hold 'til my hull gives out! For the Republic!",
            "",
            "pr_mal_ace_03",
            &[4],
        ),
        // 3: Neutral reply acknowledgement
        make_voiced_entry(
            "Eyes on your flagship, General! You led us through Dxun and Onderon - I trust your call! Do what's necessary, Spear Flight out!",
            "",
            "pr_mal_ace_04",
            &[4],
        ),
        // 4: Already spoken revisit over live cockpit holocall
        make_voiced_entry(
            "Still here, General! Shields are dry and they're swarming the line - just say the word!",
            "",
            "pr_mal_ace_05",
            &[4],
        ),
    ];
    let mut replies = vec![
        make_reply(
            "\"You've done enough, pilot. Break formation and burn for freedom on my mark!\"",
            vec![entry_link(1, "")],
        ),
        make_reply(
            "\"Lock onto the Hammerhead screen. Hold that line no matter what comes.\"",
            vec![entry_link(2, "")],
        ),
        make_reply(
            "\"Stay sharp and watch my flagship. When the order comes, don't look back.\"",
            vec![entry_link(3, "")],
        ),
        make_reply("\"Hold position. I'll call you back.\"", vec![]),
        make_reply("Close the comm terminal.", vec![]),
    ];
    replies[0].script = res(S_MAL_A_ACE_L);
    replies[1].script = res(S_MAL_A_ACE_D);
    replies[2].script = res(S_MAL_A_ACE_N);

    let starting = vec![
        entry_link(0, S_MAL_NO_ACE),
        entry_link(4, ""),
    ];
    finish_dlg(MALACHOR_ACE_DLG, entries, replies, starting)
}

/// Crisp KOTOR II Bridge Navigation Officer dialogue (`pr_mal_officer`) on the `154har` Bridge.
/// Automatically opens the interactive deck scene right after the arrival broadside shakes the ship,
/// urgently advising the Exile that the Mandalorians are charging and our crescent only has minutes
/// before our line is crushed and we rout or die.
pub fn build_malachor_officer_dlg() -> Dlg {
    let entries = vec![
        // 0: Urgent automatic opening briefing right after the arrival broadside rocks the bridge!
        make_voiced_entry(
            "General! Forward screens just took a direct hit - the Mandalorians are charging! The crescent won't last three minutes! We need your call now, or we break and die out here!",
            S_MAL_A_OFFBRF,
            "pr_mal_off_01",
            &[0, 1],
        ),
        // 1: Follow-up tactical breakdown on Revan's strike & remaining minutes
        make_voiced_entry(
            "Revan's shuttle pierced Mandalore's line, but their Kandosii dreadnaughts are closing fast! Two minutes, maybe less! Check the holotable, raise Spear Flight, or contact Tactical Relay to pass the order down to Malachor - we are out of time!",
            "",
            "pr_mal_off_02",
            &[1],
        ),
        // 2: Revisit reminder if the player speaks to the officer again during deck exploration
        make_voiced_entry(
            "Seconds left, General! Their dreadnaughts are tearing our outer frigates apart! Give Tactical Relay the order right now!",
            "",
            "pr_mal_off_03",
            &[1],
        ),
    ];
    let replies = vec![
        make_reply("\"What's the status on Revan's strike and our flank?\"", vec![entry_link(1, "")]),
        make_reply("\"Hold the line and keep shields forward. I'll take command from here.\"", vec![]),
    ];
    let starting = vec![
        entry_link(0, S_MAL_NO_OFFBRF),
        entry_link(2, ""),
    ];
    finish_dlg(MALACHOR_OFFICER_DLG, entries, replies, starting)
}

/// Fleet Tactical Relay Officer viewport holocomm dialogue (`pr_mal_baodur`):
/// - Replaces Bao-Dur's face-to-face hologram with a shaken Republic Tactical Relay Officer holding
///   an encrypted surface link down to the Zabrak technician Bao-Dur (lore-accurate to KOTOR II:
///   the General's activation order passed through command relay officers down to the engineer!).
/// - Carries the crushing grief, horror, and moral burden of the darkest day in the Exile's life.
pub fn build_malachor_baodur_dlg() -> Dlg {
    let intro_links = vec![
        reply_link(3), // Ask for the sitrep on the fleet & weapon FIRST!
        reply_link(4), // Inspect bridge first
        reply_link(5), // Leave memory early
    ];
    let decision_links = vec![
        reply_link(0), // Light Side: burn for freedom, then activate
        reply_link(1), // Dark Side: lock ships, scream across galaxy
        reply_link(2), // Undivided: faith in the Force, reveal the truth
        reply_link(4), // Inspect bridge first
        reply_link(5), // Leave memory early
    ];
    let mut entries = vec![
        // 0: Shaken Tactical Relay Officer opening the encrypted surface chain
        make_voiced_entry_links(
            "General... surface relay is open. I have the Iridonian technician down on Malachor standing by for your authorization code. Half the seventh fleet is already burning... tell me what I'm supposed to tell him.",
            S_MAL_A_BAOSEE,
            "pr_mal_bao_01",
            intro_links,
        ),
        // 1: Crushing sitrep — Bao-Dur is waiting at the trigger on the surface, our own ships are still inside the gravity well!
        make_voiced_entry_links(
            "The Mass Shadow Generator is peaking, General. That Zabrak engineer - Bao-Dur - says it won't spare anyone in orbit. Our own ships, our own Jedi, are still trapped in the crescent. Do we really have to give him the order?",
            "",
            "pr_mal_bao_02",
            decision_links,
        ),
        // 2: Light Side activation -> relays emergency burn + triggers Part 2 & Bao-Dur Influence Gained!
        make_voiced_entry(
            "Transmitting emergency burn vectors to the outer frigates and Spear Flight now... giving them every second we have left. Relaying your authorization code down to Bao-Dur. May the Force forgive what we are about to do.",
            S_MAL_A_MERCY,
            "pr_mal_bao_03",
            &[6],
        ),
        // 3: Dark Side activation -> locks field + triggers Part 2 & Bao-Dur Influence Lost!
        make_voiced_entry(
            "Understood, General. Holding every Republic vessel locked inside the envelope so not one Mandalorian escapes. Transmitting your fire order down to Bao-Dur now.",
            S_MAL_A_DOMIN,
            "pr_mal_bao_04",
            &[6],
        ),
        // 4: Undivided activation -> clear-eyed witness + triggers Part 2 & Purple Undivided Points Gained!
        make_voiced_entry(
            "Very well, General... your command shall be issued.",
            S_MAL_A_WITNS,
            "pr_mal_bao_05",
            &[6],
        ),
    ];
    // Crisp Republic military Salute (`dialoganimations.2da` row 34 -> `10034`) when acknowledging the General's final fire order!
    for idx in [2usize, 3, 4] {
        entries[idx].anims.push(Anim {
            participant: b"OWNER".to_vec(),
            animation: 10034,
        });
    }
    let mut replies = vec![
        make_reply(
            "\"Order the outer frigates and Spear Flight to burn for freedom - then relay the order to activate the Mass Shadow Generator.\"",
            vec![entry_link(2, "")],
        ),
        make_reply(
            "\"Lock every ship in place. Let Mandalore hear this scream across the galaxy! Relay the fire order now!\"",
            vec![entry_link(3, "")],
        ),
        make_reply(
            "\"Revan's plan has been realized. All we may do now is put faith in the Force, that it guides where we are meant to be. Perhaps it will reveal the truth. Give the technician the order.\"",
            vec![entry_link(4, "")],
        ),
        make_reply("\"Report on the fleet and the surface technician's status.\"", vec![entry_link(1, "")]),
        make_reply("\"Hold a moment - let me inspect the bridge first.\"", vec![]),
        make_reply("Pull back out of this memory for now.", vec![]),
        make_reply("Watch the viewport.", vec![]),
    ];
    replies[5].script = res(S_MAL_A_LEAVE);

    let starting = vec![
        entry_link(0, ""),
    ];
    finish_dlg(MALACHOR_BAODUR_DLG, entries, replies, starting)
}

/// Crisp 1-line desperate battle-stations dialogue for port edge tactical crew (`pr_mal_cport`).
pub fn build_malachor_crew_port_dlg() -> Dlg {
    let entries = vec![make_voiced_entry(
        "Shields just dropped past forty percent, General! Kandosii dreadnaughts are crushing our port flank - we can't hold! What are your orders?!",
        "",
        "pr_mal_cport_01",
        &[0],
    )];
    let replies = vec![make_reply("\"Keep power on the forward screens.\"", vec![])];
    finish_dlg(MALACHOR_CREW_PORT_DLG, entries, replies, vec![entry_link(0, "")])
}

/// Crisp 1-line desperate battle-stations dialogue for starboard edge comms crew (`pr_mal_cstbd`).
pub fn build_malachor_crew_stbd_dlg() -> Dlg {
    let entries = vec![make_voiced_entry(
        "Revan's shuttle pierced Mandalore's screen, General, but every captain in the crescent is screaming for orders! Fleet command is on you - make the call!",
        "",
        "pr_mal_cstbd_01",
        &[0],
    )];
    let replies = vec![make_reply("\"Keep all fleet channels open.\"", vec![])];
    finish_dlg(MALACHOR_CREW_STBD_DLG, entries, replies, vec![entry_link(0, "")])
}

/// Crisp 1-line desperate battle-stations dialogue for port weapons gunnery officer (`pr_mal_weap`).
pub fn build_malachor_weapons_dlg() -> Dlg {
    let entries = vec![make_voiced_entry(
        "Forward turbolaser capacitors are overheating, General! We're firing blind into their wedge - give us an order before they ram right through us!",
        "",
        "pr_mal_weap_01",
        &[0],
    )];
    let replies = vec![make_reply("\"Keep firing on their lead dreadnaughts!\"", vec![])];
    finish_dlg(MALACHOR_WEAPONS_DLG, entries, replies, vec![entry_link(0, "")])
}

/// Crisp 1-line desperate battle-stations dialogue for the port helmeted Republic Trooper guard (`pr_mal_guard`).
pub fn build_malachor_guard_dlg() -> Dlg {
    let entries = vec![make_voiced_entry(
        "Bulkheads sealed, General! Hull impacts all down deck one - if their line breaks through we're dead! Tell us what to do!",
        "",
        "pr_mal_grd_01",
        &[0],
    )];
    let replies = vec![make_reply("\"Hold the blast doors, trooper!\"", vec![])];
    finish_dlg(MALACHOR_GUARD_DLG, entries, replies, vec![entry_link(0, "")])
}

/// Crisp 1-line desperate battle-stations dialogue for the starboard female Republic Trooper Sergeant (`pr_mal_grdf`).
pub fn build_malachor_guard_f_dlg() -> Dlg {
    let entries = vec![make_voiced_entry(
        "Boarding alarms lighting up deck two, General! Squad's locked on the blast doors, waiting on your word - make the call!",
        "",
        "pr_mal_grdf_01",
        &[0],
    )];
    let replies = vec![make_reply("\"Hold the deck, sergeant!\"", vec![])];
    finish_dlg(MALACHOR_GUARD_F_DLG, entries, replies, vec![entry_link(0, "")])
}

/// Interactive Republic bridge astromech droid telemetry dialogue (`pr_mal_astro`) voiced with
/// authentic retail KOTOR II T3-series binary chirps (`p_t3m3_slct1` / `p_t3m3_srch` in `StreamSounds`).
pub fn build_malachor_astro_dlg() -> Dlg {
    let entries = vec![
        make_voiced_entry(
            "Bweep-dwoot-whirr! [Telemetry relay locked to dorsal turbolaser batteries - shield capacitors holding at 42 percent.]",
            "",
            "p_t3m3_slct1",
            &[0, 1],
        ),
        make_voiced_entry(
            "Dwoo-beep-chirp! [Rerouting auxiliary power through Rendili Hyperworks forward conduits. Standing by for Mass Shadow telemetry.]",
            "",
            "p_t3m3_srch",
            &[1],
        ),
    ];
    let replies = vec![
        make_reply("\"Keep power balanced across the forward deflectors, little guy.\"", vec![entry_link(1, "")]),
        make_reply("\"Stay at your station.\"", vec![]),
    ];
    finish_dlg(MALACHOR_ASTRO_DLG, entries, replies, vec![entry_link(0, "")])
}

/// Consumes `PR_MAL_PT2_GO` once the Exile gives Bao-Dur the Mass Shadow activation order.
pub fn take_malachor_pt2_trigger(runner: &mut Runner) -> bool {
    if get_global(runner, GLOBAL_MAL_TRIGGER_PT2) != 0 {
        set_global(runner, GLOBAL_MAL_TRIGGER_PT2, 0);
        true
    } else {
        false
    }
}

/// Consumes `PR_MAL_LEAVE` if the Exile chooses to step back out of the `154har` flashback early.
pub fn take_malachor_leave_trigger(runner: &mut Runner) -> bool {
    if get_global(runner, GLOBAL_MAL_ABORT) != 0 {
        set_global(runner, GLOBAL_MAL_ABORT, 0);
        true
    } else {
        false
    }
}

/// Result of transforming `154har` into the walkable 3960 BBY Republic Command Ship Bridge.
#[derive(Clone, Debug, Default)]
pub struct MalachorBridgeSetup {
    /// Vanilla Peragus-era object IDs removed (`n_darthsion001` & `g_tresgencorp004` corpses)
    /// so the renderer can hide their scene instances cleanly.
    pub removed_objects: Vec<u32>,
    /// Newly spawned live Republic Bridge NPC IDs (Bao-Dur, Spear Flight Comm Officer, Nav Officer).
    pub spawned_npcs: Vec<u32>,
    /// Non-Exile 3951 BBY party members detached during the solo 3960 BBY bridge flashback.
    pub parked_companions: Vec<u32>,
    /// Saved active 3951 BBY party NPC indices to restore cleanly upon returning from Malachor V.
    pub saved_party_npcs: Vec<i32>,
    /// The Exile's original equipped body item saved before putting on the Clone Wars Jedi General armor.
    pub saved_body_item: Option<tsl_world::Item>,
}

/// Equips the Exile in their custom Clone Wars-style Republic Jedi General Armored Robe
/// (`ModelM` = `PFBMM`/`PMBMM`, `TexM` = `pfbm99`/`pmbm99`) for the 3960 BBY bridge flashback,
/// returning their exact previous equipped body item so save inventory stays 100% untouched.
pub fn equip_exile_clonewars_robe(runner: &mut Runner) -> Option<tsl_world::Item> {
    let exile = exile_pc(runner)?;
    let robe_id = runner.server.ids.allocate(false);
    let mut robe = tsl_world::Item::new(robe_id);
    let tpl = resref16("a_robe_04");
    let (loaded, _) = tsl_world::git::load_item_template(
        &mut robe,
        &tpl,
        &mut runner.server.ids,
        &runner.server.resman,
        &tsl_world::NoTalk,
        &runner.server.rules,
    );
    if !loaded {
        robe.base_item = 85; // baseitems.2da Jedi Robes (ModelType = 1)
    }
    robe.object.tag = b"pr_cw_general_robe".to_vec();
    robe.body_variation = CLONEWARS_ROBE_BODY_VAR;
    robe.texture_variation = CLONEWARS_ROBE_TEX_VAR;
    robe.flags |= tsl_world::item::flags::IDENTIFIED;

    let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    else {
        return None;
    };
    const SLOT_BODY: u32 = 0x2;
    let prev = c
        .data
        .equipment
        .iter()
        .position(|(slot, _)| *slot == SLOT_BODY)
        .map(|idx| c.data.equipment.remove(idx).1);
    c.data.equipment.push((SLOT_BODY, robe));
    prev
}

/// Restores the Exile's exact pre-flashback equipped body item after leaving the Malachor V bridge.
pub fn restore_exile_bridge_wardrobe(runner: &mut Runner, saved_body: Option<tsl_world::Item>) {
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    else {
        return;
    };
    const SLOT_BODY: u32 = 0x2;
    c.data.equipment.retain(|(slot, _)| *slot != SLOT_BODY);
    if let Some(prev) = saved_body {
        c.data.equipment.push((SLOT_BODY, prev));
    }
}

/// Restores all 3951 BBY active party companions detached during the solo Malachor V bridge flashback.
pub fn restore_malachor_party(runner: &mut Runner, saved_npcs: &[i32], pos: [f32; 3], facing: f32) {
    let ori = [facing.cos(), facing.sin(), 0.0];
    for (idx, &npc) in saved_npcs.iter().enumerate() {
        if runner.server.party.creature_of_npc(npc).is_some() {
            continue;
        }
        let side = if idx % 2 == 0 { 1.4 } else { -1.4 };
        let spawn_pos = [
            pos[0] - facing.cos() * 1.6 + facing.sin() * side,
            pos[1] - facing.sin() * 1.6 - facing.cos() * side,
            pos[2],
        ];
        let id = runner.spawn_available_npc(npc, spawn_pos, ori);
        if id != INVALID_OBJECT {
            let _ = runner.add_party_member(npc, id);
        }
    }
}

fn spawn_bridge_npc(
    runner: &mut Runner,
    tag: &str,
    name: &str,
    appearance: u16,
    head_override: u8,
    pos: [f32; 3],
    orientation: [f32; 3],
    dlg: &str,
) -> u32 {
    let id = runner.server.ids.allocate(false);
    let mut npc = tsl_world::Creature::new(id);
    npc.object.tag = tag.as_bytes().to_vec();
    npc.object.set_position(pos.map(f32::to_bits), false);
    npc.object.set_orientation(orientation.map(f32::to_bits));
    npc.object.max_hp = 120;
    npc.object.current_hp = 120;
    npc.current_hit_points_read = 120;
    npc.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
        fetched: false,
    };
    npc.stats.is_pc = 0;
    npc.player_created = 0;
    npc.party_member = 0;
    npc.commandable = 1;
    npc.stats.interruptable = 1;
    npc.stats.race = 6; // Humanoid
    npc.stats.gender = u8::from(matches!(appearance, 356..=364 | 367 | 483 | 484 | 487 | 488));
    npc.stats.faction = FACTION_STANDARD_NEUTRAL;
    npc.stats.good_evil = 50;
    npc.stats.base_alignment = 50;
    npc.stats.appearance_type = appearance;
    npc.appearance.appearance_type = appearance;
    // `head = 1` enables head attachment (`CreateHead`); `duplicating_head` overrides `heads.2da`
    // row when != 0xff (e.g., `100` = Bao-Dur's Zabrak head `P_BaoDurH` on `N_RepOff` uniform!).
    // Must mirror onto BOTH `stats` and `appearance` because client `'P'` packets serialize `appearance`!
    let dup = if head_override != 0 { head_override } else { 0xff };
    npc.stats.head = 1;
    npc.appearance.head = 1;
    npc.stats.duplicating_head = dup;
    npc.appearance.duplicating_head = dup;
    npc.stats.conversation = resref16(dlg);
    for slot in &mut npc.scripts {
        slot.clear();
    }
    npc.scripts[7] = b"k_hen_dialogue01".to_vec();
    runner.server.register_creature(npc, None);
    let state_entry = runner.server.state_mut(id.0);
    state_entry.spawned = true;
    state_entry.commandable = true;
    id.0
}

/// Transforms `154har` (Harbinger Command Deck) cleanly into the walkable 3960 BBY Republic
/// Command Ship Bridge during the Malachor V Force Echo flashback:
/// - Clears vanilla Peragus scripts/triggers (so Sion cutscenes never fire).
/// - Removes `n_darthsion001` & all `g_tresgencorp004` corpses.
/// - Locks both rear `Hammerhead1` entry bulkhead doors (`Y < 138.0`).
/// - Places Exile on the panoramic bridge walkway `(34.4, 146.5, 0.0)` facing `+Y` in custom
///   Clone Wars Republic Jedi General Armored Robes, and parks 3951 BBY companions aft off-deck.
/// - Binds the forward panoramic bridge console (`comppnl003`) to `pr_mal_holo` ("Tactical Holotable").
/// - Spawns Young Bao-Dur, Spear Flight Comm Officer, and Bridge Navigation Officer on deck.
pub fn setup_malachor_bridge(runner: &mut Runner) -> MalachorBridgeSetup {
    register_malachor_dialogue(runner);
    set_global(runner, GLOBAL_MAL_TRIGGER_PT2, 0);
    set_global(runner, GLOBAL_MAL_ABORT, 0);
    set_global(runner, GLOBAL_MAL_OFF_BRIEF, 0);
    if get_global(runner, GLOBAL_DISTURB_MALACHOR) == MAL_STATE_UNTOUCHED {
        set_global(runner, GLOBAL_DISTURB_MALACHOR, MAL_STATE_ENTERED);
    }

    let mut out = MalachorBridgeSetup::default();
    let exile = exile_pc(runner);

    for s in &mut runner.server.module.scripts {
        s.clear();
    }
    for s in &mut runner.server.area_header.scripts {
        s.clear();
    }
    if let Some(area) = runner.server.area.as_mut() {
        // 1. Suppress vanilla 154har cutscene/heartbeat/trigger scripts cleanly.
        for s in &mut area.header.scripts {
            s.clear();
        }

        let mut to_remove: Vec<ObjectId> = Vec::new();
        let mut holo_oid: Option<ObjectId> = None;
        for (&oid, thing) in &mut area.objects {
            match thing {
                Thing::Trigger(t) => {
                    for s in &mut t.scripts {
                        s.clear();
                    }
                    t.linked_to_module.clear();
                    t.linked_to.clear();
                }
                Thing::Creature(c) => {
                    let tag = String::from_utf8_lossy(&c.data.object.tag).to_ascii_lowercase();
                    let fname = c
                        .data
                        .stats
                        .first_name
                        .strings
                        .first()
                        .map(|(_, b)| String::from_utf8_lossy(b).to_ascii_lowercase())
                        .unwrap_or_default();
                    if tag.contains("sion") || fname.contains("sion") {
                        to_remove.push(oid);
                    }
                }
                Thing::Placeable(p) => {
                    let tag = String::from_utf8_lossy(&p.object.tag).to_ascii_lowercase();
                    let res = String::from_utf8_lossy(&p.template).trim_end_matches('\0').to_ascii_lowercase();
                    let y = f32::from_bits(p.object.position[1]);
                    if tag.contains("corp")
                        || res.contains("corp")
                        || tag.contains("dead")
                        || tag.contains("sion")
                        || tag == "talk_holder"
                        || tag == "k_trans_abort"
                    {
                        to_remove.push(oid);
                    } else if y > 155.0 && (res.contains("comp") || tag.contains("comp") || res.contains("pnl")) {
                        // Repurpose into the grand 2.50 m Hoth/Yavin circular tactical holotable (`pr_mal_holo`)
                        // centered cleanly at `[34.4, 155.4]` with an exact circular non-walkable walkmesh!
                        p.object.tag = b"pr_mal_holo".to_vec();
                        p.appearance = 340; // placeables.2da: Hologram_Planet_Malachor (PLC_holomal)
                        p.object.set_position([34.4f32, 155.4, 1.12].map(f32::to_bits), false);
                        p.object.set_orientation([0.0f32, -1.0, 0.0].map(f32::to_bits));
                        p.orientation_quaternion =
                            tsl_world::object::quaternion([0.0, 0.0, 1.0], 0.0).map(f32::to_bits);
                        p.loc_name = tsl_world::loc::Loc {
                            strref: u32::MAX,
                            strings: vec![(0, b"Malachor V Tactical Holoprojector".to_vec())],
                            fetched: false,
                        };
                        p.useable = 1;
                        p.has_inventory = 0;
                        p.locked = 0;
                        p.trap_flag = 0;
                        p.conversation = resref16(MALACHOR_HOLO_DLG);
                        for s in &mut p.scripts {
                            s.clear();
                        }
                        // Placeable `SCRIPTS[12]` = `"OnUsed"`, `SCRIPTS[14]` = `"OnDialog"`.
                        p.scripts[12] = S_MAL_HOLO_USE.as_bytes().to_vec();
                        p.scripts[14] = S_MAL_HOLO_USE.as_bytes().to_vec();
                        holo_oid = Some(oid);
                    } else {
                        for s in &mut p.scripts {
                            s.clear();
                        }
                    }
                }
                Thing::Door(d) => {
                    // Seal ALL bridge doors as invulnerable non-targetable Republic blast doors
                    // (no hover reticle, no Open, no Security, no Attack / Lightsaber bash!).
                    d.locked = 1;
                    d.key_required = 1;
                    d.open_lock_dc = 255;
                    d.hardness = 255;
                    d.is_static = 1;
                    d.object.plot = 1;
                    d.object.min_one_hp = 1;
                    d.current_open_state = 0;
                    d.open_state = 0;
                    d.linked_to_module.clear();
                    d.linked_to.clear();
                    for s in &mut d.scripts {
                        s.clear();
                    }
                }
                _ => {}
            }
        }

        for oid in to_remove {
            area.remove_static_box(oid);
            area.walkmeshes.remove(&oid);
            area.objects.remove(&oid);
            area.list.retain(|&x| x != oid);
            out.removed_objects.push(oid.0);
        }

        // 1b. Replace stale `comppnl003` walkmesh & StaticBox on `pr_mal_holo` with a solid 16-sided
        //     circular non-walkable cylinder (`radius = 1.28 m`, `z_world = 0.0..1.60 m`) matching the
        //     grand 2.50 m Hoth/Yavin war-room holotable so movement slides cleanly around its rim!
        if let Some(hid) = holo_oid {
            let masks = area.walkmesh.materials.masks;
            let nonwalk_only = masks.walk_check & !masks.walkable;
            let nonwalk_mat = if (nonwalk_only & (1u32 << 7)) != 0 {
                7
            } else if nonwalk_only != 0 {
                nonwalk_only.trailing_zeros()
            } else {
                7
            };
            let radius = 1.28_f32;
            let holo_bwm = build_cylinder_nonwalk_bwm(radius, -1.12, 0.48, 1.72, nonwalk_mat, 16);
            area.remove_static_box(hid);
            tsl_world::area_objects_life::add_static_bounding_box_to(
                &mut area.statics_capacity,
                &mut area.statics,
                tsl_walkmesh::StaticBox {
                    min: [34.4 - radius, 155.4 - radius, 0.0],
                    max: [34.4 + radius, 155.4 + radius, 1.60],
                    id: hid.0,
                },
            );
            area.walkmeshes
                .insert(hid, crate::area::ObjectWalkmesh::Placeable(Some(holo_bwm)));
            area.add_to_list(hid);
        }

        // 2. Open up the cleared rear quarter-turn center desk & center pole footprint in 151har01.wok
        //    so the Exile can walk seamlessly across every square metre of the open-concept deck!
        open_malachor_bridge_walkmesh(&mut area.walkmesh);

        // 3. Position Exile ALONE on the open-concept bridge promenade!
        if let Some(exile_id) = exile
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(exile_id))
        {
            c.data.object.set_position(MALACHOR_BRIDGE_SPAWN.map(f32::to_bits), false);
            c.data.object.set_orientation(MALACHOR_BRIDGE_FACING.map(f32::to_bits));
        }
    }

    // 3b. Detach ALL 3951 BBY party companions so the Exile stands truly SOLO on the 3960 BBY
    //     Command Bridge (zero companion HUD portraits, zero party-follow AI pulling companions in!).
    let active_npcs: Vec<i32> = runner
        .server
        .party
        .npcs
        .iter()
        .copied()
        .filter(|&npc| npc >= 0)
        .collect();
    let companion_ids: Vec<u32> = runner
        .server
        .party
        .creatures
        .iter()
        .copied()
        .filter(|&cid| Some(cid) != exile)
        .collect();
    for npc in active_npcs {
        if runner.remove_party_member(npc, true) {
            out.saved_party_npcs.push(npc);
        }
    }
    out.parked_companions = companion_ids;
    if let Some(exile_id) = exile {
        runner.server.party.controlled = Some(exile_id);
    }

    // 3c. Dress the Exile in their custom Clone Wars Republic Jedi General Armored Robes!
    out.saved_body_item = equip_exile_clonewars_robe(runner);

    // 4. Spawn ALL 8 active battle-stations Republic Bridge Crew on verified open walkable floor!
    //    Lore-accurate KOTOR II command chain: instead of Bao-Dur face-to-face on the flagship, a
    //    shaken Republic Fleet Tactical Relay Officer (`hologram = 1`, tag `pr_mal_baodur` for clean
    //    dialogue routing) stands on the forward viewport holopad relaying the General's authorization
    //    code down to the Zabrak technician Bao-Dur on the surface!
    let relay_off = spawn_bridge_npc(
        runner,
        "pr_mal_baodur",
        "Tactical Relay Officer (Holocomm)",
        488, // TSF_Commander_Fem_02 (`N_RepOff_F` fitted dark-navy/gold commander uniform matching female voice `leah`!)
        37,  // PFHC02 — striking young braided blonde human female head!
        [34.4, 160.8, 0.0],
        [0.0, -1.0, 0.0],
        MALACHOR_BAODUR_DLG,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(relay_off)))
    {
        c.data.hologram = 1;
    }
    let baodur = relay_off;
    // Spear Flight Comm Terminal live holographic fighter pilot (`hologram = 1`) projected right
    // beside the port comm console (`PLC_CompPnl`) with Republic combat flightsuit & bare head for `.lip` sync!
    let comm_off = spawn_bridge_npc(
        runner,
        "pr_mal_ace",
        "Spear Flight Pilot (Holocomm)",
        38, // Republic_Soldier_Mal_White (armored Republic flight/combat suit with bare head for lip-sync!)
        0,
        [31.85, 155.30, 0.0],
        [0.85, -0.52, 0.0],
        MALACHOR_ACE_DLG,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(comm_off)))
    {
        c.data.hologram = 1;
    }
    let nav_off = spawn_bridge_npc(
        runner,
        "pr_mal_officer",
        "Bridge Navigation Officer",
        598, // Republic_Captain_Mal_White_01
        0,
        [37.0, 155.4, 0.0],
        [-0.85, -0.52, 0.0],
        MALACHOR_OFFICER_DLG,
    );
    let crew_port = spawn_bridge_npc(
        runner,
        "pr_mal_crew_port",
        "Republic Tactical Officer",
        367, // Republic_Officer_Fem_White (`N_RepOff_F` fitted Republic naval tunic)
        30,  // PFHA05 — striking young raven-haired human female head
        [29.8, 150.8, 0.0],
        [-0.95, 0.30, 0.0],
        MALACHOR_CREW_PORT_DLG,
    );
    let crew_stbd = spawn_bridge_npc(
        runner,
        "pr_mal_crew_stbd",
        "Republic Comms Officer",
        488, // TSF_Commander_Fem_02 (`N_RepOff_F` sleek fitted dark-navy officer uniform)
        34,  // PFHB04 — striking young dark-haired human female head
        [38.8, 150.8, 0.0],
        [0.95, 0.30, 0.0],
        MALACHOR_CREW_STBD_DLG,
    );
    let crew_gun = spawn_bridge_npc(
        runner,
        "pr_mal_crew_gun",
        "Republic Weapons Officer",
        367, // Republic_Officer_Fem_White (`N_RepOff_F` fitted Republic naval tunic)
        40,  // PFHC05 — striking young tousled golden-blonde human female head
        [29.5, 144.8, 0.0],
        [-1.0, 0.0, 0.0],
        MALACHOR_WEAPONS_DLG,
    );
    let guard_l = spawn_bridge_npc(
        runner,
        "pr_mal_guard_l",
        "Republic Trooper",
        355, // Republic_Soldier_Mal_w_Helmet (unique voice `zac`!)
        0,
        [29.6, 138.0, 0.0],
        [0.15, 0.98, 0.0],
        MALACHOR_GUARD_DLG,
    );
    let guard_r = spawn_bridge_npc(
        runner,
        "pr_mal_guard_r",
        "Republic Trooper Sergeant",
        484, // TSF_Officer_Fem_02 (`N_RepSold_F` sleek form-fitting combat armor, bare face!)
        190, // PFHH02 — striking young dark-haired human female head
        [39.0, 138.0, 0.0],
        [-0.15, 0.98, 0.0],
        MALACHOR_GUARD_F_DLG,
    );
    // 3 authentic Republic Utility Astromech Droids coordinating directly with perimeter bridge computers!
    let astro_port = spawn_bridge_npc(
        runner,
        "pr_mal_astro_port",
        "T3-Series Astromech",
        57, // Droid_Astro_01 (`P_T3M4`, `C_DrdAstro01`)
        0,
        [29.15, 147.6, 0.0],
        [-0.96, 0.28, 0.0],
        MALACHOR_ASTRO_DLG,
    );
    let astro_stbd = spawn_bridge_npc(
        runner,
        "pr_mal_astro_stbd",
        "Republic Utility Astromech",
        231, // Droid_Astro_02 (`P_T3M4`, `c_DrdAstro02`)
        0,
        [39.35, 147.2, 0.0],
        [0.96, 0.28, 0.0],
        MALACHOR_ASTRO_DLG,
    );
    let astro_fwd = spawn_bridge_npc(
        runner,
        "pr_mal_astro_fwd",
        "Tactical Relay Astromech",
        232, // Droid_Astro_03 (`P_T3M4`, `c_DrdAstro03`)
        0,
        [37.95, 159.4, 0.0],
        [0.72, 0.69, 0.0],
        MALACHOR_ASTRO_DLG,
    );
    out.spawned_npcs = vec![
        baodur, comm_off, nav_off, crew_port, crew_stbd, crew_gun, guard_l, guard_r,
        astro_port, astro_stbd, astro_fwd,
    ];
    out
}

/// Builds a closed, non-walkable cylindrical placeable `Bwm` (`mesh_type = 0`, local space) with
/// both an interior mid-height disk (for `Sweep2::Covers` containment) and outward-facing vertical
/// rim walls spanning `z_bottom..z_top` (for smooth circular collision sliding & pathfinding).
fn build_cylinder_nonwalk_bwm(
    radius: f32,
    z_bottom: f32,
    z_top: f32,
    use_dist: f32,
    mat: u32,
    sides: usize,
) -> tsl_formats::bwm::Walkmesh {
    use std::f32::consts::TAU;
    use tsl_formats::bwm::Walkmesh;

    let z_mid = (z_bottom + z_top) * 0.5;
    let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(1 + sides * 3);
    // 0: center of mid-height cap disk
    vertices.push([0.0, 0.0, z_mid]);
    // 1..=sides: mid-height ring; (1+sides)..=(2*sides): bottom ring; (1+2*sides)..=(3*sides): top ring
    for ring_z in [z_mid, z_bottom, z_top] {
        for i in 0..sides {
            let a = (i as f32 / sides as f32) * TAU;
            vertices.push([radius * a.cos(), radius * a.sin(), ring_z]);
        }
    }

    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(sides * 3);
    let mid_base = 1u32;
    let bot_base = (1 + sides) as u32;
    let top_base = (1 + sides * 2) as u32;
    for i in 0..sides {
        let i_u = i as u32;
        let next_u = ((i + 1) % sides) as u32;
        // Horizontal CCW disk triangle covering the interior at `z_mid`.
        faces.push([0, mid_base + i_u, mid_base + next_u]);
        // Vertical outward-facing rim quad spanning `z_bottom..z_top`.
        let b0 = bot_base + i_u;
        let b1 = bot_base + next_u;
        let t0 = top_base + i_u;
        let t1 = top_base + next_u;
        faces.push([b0, b1, t1]);
        faces.push([b0, t1, t0]);
    }

    let mut normals = Vec::with_capacity(faces.len());
    let mut distances = Vec::with_capacity(faces.len());
    for f in &faces {
        let [a, b, c] = f.map(|v| vertices[v as usize].map(f64::from));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let w = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
        let n = [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        let n = n.map(|v| v / len);
        normals.push(n.map(|v| v as f32));
        distances.push(-(n[0] * a[0] + n[1] * a[1] + n[2] * a[2]) as f32);
    }

    let materials = vec![mat; faces.len()];
    let use_positions = [[0.0, -use_dist, z_bottom], [0.0, use_dist, z_bottom]];
    Walkmesh {
        mesh_type: 0,
        use_positions,
        world_use_positions: use_positions,
        position: [0.0; 3],
        vertices,
        faces,
        materials,
        normals,
        distances,
        aabbs: Vec::new(),
        aabb_root: 0,
        adjacency: Vec::new(),
        edges: Vec::new(),
        perimeters: Vec::new(),
    }
}

/// Converts the removed rear quarter-turn center desk & center pole footprint in `151har01.wok`
/// into clean walkable `METAL` (`surface = 3`) deck flooring, preserving all room transitions and
/// rebuilding the BWM invariants (walkable-first sort, adjacency, perimeter loops, and AABB tree).
fn open_malachor_bridge_walkmesh(area: &mut tsl_walkmesh::Area) {
    use std::collections::HashMap;
    use tsl_formats::bwm::{AREA_MESH, AabbNode, PerimeterEdge, Walkmesh};

    let Some(room) = area
        .rooms
        .iter_mut()
        .find(|r| r.model.as_str().eq_ignore_ascii_case("151har01"))
    else {
        return;
    };
    let Some(old) = room.walkmesh.as_ref() else {
        return;
    };

    // Preserve every existing room-to-room perimeter edge transition keyed by quantized endpoints.
    let quant = |p: [f32; 3]| ((p[0] * 100.0).round() as i32, (p[1] * 100.0).round() as i32);
    let mut transitions: HashMap<((i32, i32), (i32, i32)), i32> = HashMap::new();
    for pe in &old.edges {
        if pe.transition >= 0 {
            let f = (pe.edge / 3) as usize;
            let k = (pe.edge % 3) as usize;
            if let Some(tri) = old.faces.get(f) {
                let a = old.vertices[tri[k] as usize];
                let b = old.vertices[tri[(k + 1) % 3] as usize];
                transitions.insert((quant(a), quant(b)), pe.transition);
            }
        }
    }

    let walkable_mask = area.materials.masks.walkable;
    let is_walk = |m: u32| m < 32 && (walkable_mask & (1 << m)) != 0;
    const MAT_METAL: u32 = 3;

    let mut tris: Vec<([[f32; 3]; 3], u32)> = Vec::with_capacity(old.faces.len());
    for (fi, &tri) in old.faces.iter().enumerate() {
        let mut pts = tri.map(|v| old.vertices[v as usize]);
        let mut mat = old.materials[fi];
        let cx = (pts[0][0] + pts[1][0] + pts[2][0]) / 3.0;
        let cy = (pts[0][1] + pts[1][1] + pts[2][1]) / 3.0;
        let max_z = pts[0][2].max(pts[1][2]).max(pts[2][2]);
        let nz = old.normals.get(fi).map_or(0.0, |n| n[2].abs());

        let in_rear_desk = cx >= 32.0 && cx <= 38.6 && cy >= 140.0 && cy <= 149.4;
        let in_center_poles = cx >= 33.4 && cx <= 35.4 && cy >= 149.4 && cy <= 159.4;
        if (in_rear_desk || in_center_poles) && !is_walk(mat) {
            if nz > 0.5 && max_z < 1.2 {
                // Convert horizontal desk/pole cutout into flat walkable bridge floor!
                for p in &mut pts {
                    p[2] = 0.0;
                }
                mat = MAT_METAL;
            } else {
                // Drop vertical wall faces of the removed center desk / poles cleanly.
                continue;
            }
        }
        tris.push((pts, mat));
    }

    tris.sort_by_key(|(_, m)| !is_walk(*m));
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut vmap: HashMap<(u32, u32, u32), u32> = HashMap::new();
    let mut intern = |p: [f32; 3]| -> u32 {
        let k = (p[0].to_bits(), p[1].to_bits(), p[2].to_bits());
        *vmap.entry(k).or_insert_with(|| {
            let id = vertices.len() as u32;
            vertices.push(p);
            id
        })
    };
    let faces: Vec<[u32; 3]> = tris.iter().map(|(pts, _)| pts.map(&mut intern)).collect();
    let materials: Vec<u32> = tris.iter().map(|(_, m)| *m).collect();
    let walkable_count = materials.iter().filter(|&&m| is_walk(m)).count();

    let mut normals = Vec::with_capacity(faces.len());
    let mut distances = Vec::with_capacity(faces.len());
    for f in &faces {
        let [a, b, c] = f.map(|v| vertices[v as usize].map(f64::from));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let w = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        let n = n.map(|v| v / len);
        normals.push(n.map(|v| v as f32));
        distances.push(-(n[0] * a[0] + n[1] * a[1] + n[2] * a[2]) as f32);
    }

    let side = |face: usize, k: usize| (faces[face][k], faces[face][(k + 1) % 3]);
    let mut sides: HashMap<(u32, u32), usize> = HashMap::new();
    for face in 0..walkable_count {
        for k in 0..3 {
            sides.insert(side(face, k), face * 3 + k);
        }
    }
    let adjacency: Vec<[i32; 3]> = (0..walkable_count)
        .map(|face| {
            std::array::from_fn(|k| {
                let (a, b) = side(face, k);
                sides.get(&(b, a)).map_or(-1, |&s| s as i32)
            })
        })
        .collect();

    let mut open: Vec<usize> = (0..walkable_count * 3).filter(|&s| adjacency[s / 3][s % 3] == -1).collect();
    let mut edges = Vec::new();
    let mut perimeters = Vec::new();
    while let Some(first) = open.first().copied() {
        let mut current = first;
        loop {
            open.retain(|&s| s != current);
            let (a, b) = side(current / 3, current % 3);
            let tr = transitions
                .get(&(quant(vertices[a as usize]), quant(vertices[b as usize])))
                .copied()
                .unwrap_or(-1);
            edges.push(PerimeterEdge { edge: current as u32, transition: tr });
            match open.iter().position(|&s| side(s / 3, s % 3).0 == b) {
                Some(i) => current = open[i],
                None => break,
            }
        }
        perimeters.push(edges.len() as u32);
    }

    fn build_aabb(set: &[usize], faces: &[[u32; 3]], vertices: &[[f32; 3]], nodes: &mut Vec<AabbNode>) -> i32 {
        let corners = || set.iter().flat_map(|&f| faces[f].map(|v| vertices[v as usize]));
        let min: [f32; 3] = std::array::from_fn(|i| corners().map(|v| v[i]).fold(f32::MAX, f32::min));
        let max: [f32; 3] = std::array::from_fn(|i| corners().map(|v| v[i]).fold(f32::MIN, f32::max));
        let at = nodes.len();
        nodes.push(AabbNode { min, max, face: set[0] as i32, unknown: 4, split_axis: 0, children: [-1, -1] });
        if set.len() > 1 {
            let axis = (0..3).max_by(|&a, &b| (max[a] - min[a]).total_cmp(&(max[b] - min[b]))).unwrap_or(0);
            let centre = |f: usize| faces[f].iter().map(|&v| vertices[v as usize][axis]).sum::<f32>();
            let mut order = set.to_vec();
            order.sort_by(|&a, &b| centre(a).total_cmp(&centre(b)));
            let (low, high) = order.split_at(order.len() / 2);
            let children = [build_aabb(low, faces, vertices, nodes), build_aabb(high, faces, vertices, nodes)];
            nodes[at] = AabbNode { min, max, face: -1, unknown: 4, split_axis: 1 << axis, children };
        }
        at as i32
    }

    let mut aabbs = Vec::new();
    if !faces.is_empty() {
        let all: Vec<usize> = (0..faces.len()).collect();
        build_aabb(&all, &faces, &vertices, &mut aabbs);
    }

    room.walkmesh = Some(Walkmesh {
        mesh_type: AREA_MESH,
        use_positions: [[0.0; 3]; 2],
        world_use_positions: [[0.0; 3]; 2],
        position: [0.0; 3],
        vertices,
        faces,
        materials,
        normals,
        distances,
        aabbs,
        aabb_root: 0,
        adjacency,
        edges,
        perimeters,
    });
}

/// Starts the interactive Malachor V Force Echo Flashback dialogue (`pr_mal_echo`) on the Exile PC.
///
/// Returns `true` if the dialogue started cleanly.
pub fn start_malachor_echo_event(runner: &mut Runner) -> bool {
    register_malachor_dialogue(runner);
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    crate::dialogue::start(runner, &mut crate::script::Quiet, exile, exile, MALACHOR_ECHO_DLG, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogue::{self, PLAYER};
    use crate::script::{Lenient, Quiet};
    use crate::server::Server;
    use std::path::PathBuf;
    use tsl_formats::ResType;
    use tsl_world::chargen::{Character, Rand, Tables};

    fn game_dir() -> Option<PathBuf> {
        let env_dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from);
        let candidates = [
            env_dir,
            option_env!("REDEMPTION_GAME_DIR")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|p| p.join("chitin.key").is_file())
    }

    fn setup_106per() -> Option<(Runner, Lenient, u32, u32)> {
        let game = game_dir()?;
        let res = crate::lifecycle::base_resources(&game).ok()?;
        let tables = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).ok()?;
        // Sentinel (class 5) or Guardian; pick class 5 (Jedi Sentinel) via Quick CharGen.
        let mut ch = Character::class_selection(&tables, &mut Rand(7)).remove(4);
        ch.quick(&tables);
        ch.set_name(b"Meetra Surik")?;
        let defs = crate::script::definitions(&game).ok()?;
        let server = Server::new_game(&game, "106per", &ch.bic(&tables), 0).ok()?;
        let mut runner = Runner::new(server, defs);
        let mut lenient = Lenient::new(&runner.scripts.defs);
        crate::load::run_load(&mut runner, 0, &mut lenient);
        let boss_id = ensure_peragus_hangar_superboss(&mut runner).expect("spawn pr_106_boss");
        // Advance one frame so `client_known_below` marks the newly spawned boss client-ready.
        runner.frame(33_333, &mut lenient);
        let exile_id = exile_pc(&runner).expect("exile PC in 106per");
        Some((runner, lenient, exile_id, boss_id))
    }

    fn set_skills(runner: &mut Runner, who: u32, comp: i8, rep: i8, int_score: u8) {
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(who)))
        {
            if c.data.stats.rules.skill_ranks.len() < 8 {
                c.data.stats.rules.skill_ranks.resize(8, 0);
            }
            c.data.stats.rules.skill_ranks[SKILL_COMPUTER as usize] = comp;
            c.data.stats.rules.skill_ranks[SKILL_REPAIR as usize] = rep;
            // GFF order [STR, DEX, INT, WIS, CON, CHA]; Rules order [STR, DEX, CON, INT, WIS, CHA].
            c.data.stats.abilities[2] = int_score;
            c.data.stats.rules.ability_modifiers[3] = ((i32::from(int_score) - 10).div_euclid(2)) as i8;
        }
    }

    fn add_t3_speaker(runner: &mut Runner, comp: i8, rep: i8) -> u32 {
        let exile = exile_pc(runner).expect("exile");
        let _ = runner.engine_call(
            "AddAvailableNPCByTemplate",
            &[Value::Int(7), Value::String("p_t3m005".to_string())],
            exile,
        );
        let t3_id = runner.spawn_available_npc(7, [21.0, -12.0, 0.857], [1.0, 0.0, 0.0]);
        assert_ne!(t3_id, INVALID_OBJECT, "spawn T3-M4 (p_t3m005)");
        let _ = runner.add_party_member(7, t3_id);
        set_skills(runner, t3_id, comp, rep, 16);
        runner.server.party.controlled = Some(t3_id);
        runner.frame(33_333, &mut Quiet);
        t3_id
    }

    fn start_boss_talk(runner: &mut Runner, speaker: u32, boss: u32) -> dialogue::View {
        runner.server.party.controlled = Some(speaker);
        assert!(
            dialogue::start(runner, &mut Quiet, boss, speaker, PERAGUS_BOSS_RESREF, 0),
            "pr_106_boss dialogue must start cleanly"
        );
        dialogue::advance(runner, &mut Quiet, true, 2000);
        dialogue::view(runner).expect("dialogue view active")
    }

    fn pick_reply_containing(runner: &mut Runner, boss: u32, needle: &str) -> Option<dialogue::View> {
        let view = dialogue::view(runner).expect("view before reply");
        let link = view
            .replies
            .iter()
            .find(|(_, _, text, live)| *live && text.contains(needle))
            .map(|(link, ..)| *link)
            .unwrap_or_else(|| panic!("reply containing {needle:?} not found in {:?}", view.replies));
        dialogue::reply(runner, &mut Quiet, boss, PLAYER, link);
        dialogue::advance(runner, &mut Quiet, true, 2000);
        dialogue::view(runner)
    }

    fn close_dialogue(runner: &mut Runner, boss: u32) {
        if dialogue::running(runner) == Some(boss) {
            let current = runner
                .server
                .dialogue
                .owned(boss)
                .map_or(0, |d| d.get(Field::CurrentEntry));
            dialogue::reply_dialog(runner, &mut Quiet, boss, PLAYER, -1, 0, current, 0);
            dialogue::update(runner, &mut Quiet);
        }
        assert!(dialogue::running(runner).is_none(), "dialogue must close cleanly");
    }

    #[test]
    fn disturbances_peragus_boss_uses_condrdm_row_555() {
        assert_eq!(PERAGUS_BOSS_APPEARANCE, 555, "Superboss #1 must use C_CondrdM row 555");
        assert_eq!(PERAGUS_BOSS_TAG, b"pr_106_boss");
        assert_eq!(PERAGUS_BOSS_HP, 540);
    }

    #[test]
    fn disturbances_dlg_structure_and_script_lengths_are_valid() {
        let dlg = build_peragus_boss_dlg();
        assert!(dlg.ok);
        assert_eq!(dlg.entry_count as usize, dlg.entries.len());
        assert_eq!(dlg.reply_count as usize, dlg.replies.len());
        assert_eq!(dlg.starting_count as usize, dlg.starting.len());
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.link_count as usize, e.links.len(), "entry {i} link_count");
            assert_eq!(e.plot_index, -1, "entry {i} plot_index must be -1");
            for l in &e.links {
                assert!((l.index as usize) < dlg.replies.len(), "entry {i} reply link OOB");
            }
            if let Some(t) = &e.text {
                for (_, bytes) in &t.strings {
                    assert!(bytes.is_ascii(), "entry {i} text must be pure ASCII for KOTOR II bitmap fonts");
                }
            }
        }
        for (i, r) in dlg.replies.iter().enumerate() {
            assert_eq!(r.link_count as usize, r.links.len(), "reply {i} link_count");
            assert_eq!(r.plot_index, -1, "reply {i} plot_index must be -1");
            for l in &r.links {
                assert!((l.index as usize) < dlg.entries.len(), "reply {i} entry link OOB");
            }
            if let Some(t) = &r.text {
                for (_, bytes) in &t.strings {
                    assert!(bytes.is_ascii(), "reply {i} text must be pure ASCII for KOTOR II bitmap fonts");
                }
            }
        }
        for name in [GLOBAL_DISTURB_COUNT, GLOBAL_DISTURB_106PER, GLOBAL_DISTURB_ALL] {
            assert!(name.len() <= 21 && name.is_ascii(), "global {name} fits GLOBALVARS.res 21-byte limit");
        }
        for s in [
            S_IS_PEACEFUL, S_IS_LOOPING, S_IS_INSPECTED, S_CHK_COMP10, S_CHK_REP10,
            S_CHK_COMP15, S_CHK_REP15, S_ACT_DISCOVER, S_ACT_LS_COMP, S_ACT_DS_DEST,
            S_ACT_LS_REP, S_ACT_DS_LOOP, S_ACT_AWAKEN,
        ] {
            assert!(s.len() <= 16 && s.is_ascii(), "script {s} fits 16-byte ResRef");
        }
    }

    #[test]
    fn disturbances_globals_roundtrip_globalvars_res() {
        let mut table = tsl_world::save::globals::new_table();
        for name in [GLOBAL_DISTURB_COUNT, GLOBAL_DISTURB_106PER, GLOBAL_DISTURB_ALL] {
            assert!(globals::add(&mut table, name.as_bytes(), globals::KIND_NUMBER).is_some());
        }
        globals::set_value_number(&mut table, GLOBAL_DISTURB_COUNT.as_bytes(), 5);
        globals::set_value_number(&mut table, GLOBAL_DISTURB_106PER.as_bytes(), STATE_LS_COMPUTER_RESTORE);
        globals::set_value_number(&mut table, GLOBAL_DISTURB_ALL.as_bytes(), 1);

        let bytes = tsl_world::save::globals::write_table(&table);
        let mut reloaded = tsl_world::save::globals::new_table();
        let report = tsl_world::save::globals::load(&mut reloaded, &bytes).expect("valid GLOBALVARS GFF");
        assert!(report.clean(), "GLOBALVARS roundtrip report clean: {report:?}");
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_COUNT.as_bytes()).1, 5);
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_106PER.as_bytes()).1, STATE_LS_COMPUTER_RESTORE);
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_ALL.as_bytes()).1, 1);
    }

    #[test]
    fn disturbances_106per_spawn_and_discovery_dc10_and_dc15_fail_loop() {
        let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };

        // 1. Verify exact coordinates, appearance, neutral faction, loot, and idempotency.
        assert_eq!(ensure_peragus_hangar_superboss(&mut runner), Some(boss), "spawn is idempotent");
        let c = runner.creature_of(boss).expect("boss creature");
        let pos = c.data.object.position();
        assert!((pos[0] - PERAGUS_BOSS_POS[0]).abs() < 0.01, "pos.x={}", pos[0]);
        assert!((pos[1] - PERAGUS_BOSS_POS[1]).abs() < 0.01, "pos.y={}", pos[1]);
        assert!((pos[2] - PERAGUS_BOSS_POS[2]).abs() < 0.01, "pos.z={} (grounded on 106PER01.wok)", pos[2]);
        assert_eq!(c.data.stats.appearance_type, PERAGUS_BOSS_APPEARANCE);
        assert_eq!(c.data.stats.appearance_type, 555);
        assert_eq!(c.data.stats.race, 5);
        assert_eq!(c.data.stats.faction, 5);
        assert_eq!(c.data.object.max_hp, 540);
        assert_eq!(c.data.object.current_hp, 540);
        assert_eq!(c.data.scripts[7], b"k_hen_dialogue01");
        assert!(
            c.data.inventory.iter().any(|it| (it.flags & tsl_world::item::flags::DROPABLE) != 0),
            "boss carries droppable upgrade loot"
        );
        // Verify >10 m clear of every loot placeable in 106per!
        let boss_pos = PERAGUS_BOSS_POS;
        let area = runner.server.area.as_ref().expect("106per area");
        for &oid in &area.list {
            if let Some(Thing::Placeable(p)) = area.get(oid)
                && p.has_inventory != 0
            {
                let pp = p.object.position();
                let dist = ((pp[0] - boss_pos[0]).powi(2) + (pp[1] - boss_pos[1]).powi(2)).sqrt();
                assert!(
                    dist > 9.5,
                    "boss must not block loot container {:?} (dist={dist:.2} m)",
                    String::from_utf8_lossy(&p.object.tag)
                );
            }
        }

        // 2. Low-skill character fails DC 10 cleanly with 0 XP and loops back to Root.
        set_skills(&mut runner, exile, 2, 2, 10);
        let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;
        let v_root = start_boss_talk(&mut runner, exile, boss);
        assert!(v_root.entry.as_ref().unwrap().4.contains("extremely dangerous"));
        assert_eq!(v_root.replies.len(), 4);

        let v_fail_c = pick_reply_containing(&mut runner, boss, "[Computer] Review").expect("fail comp10");
        assert!(v_fail_c.entry.as_ref().unwrap().4.contains("Computer Use"));
        assert_eq!(v_fail_c.replies.len(), 4);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_UNTOUCHED);
        assert_eq!(runner.creature_of(exile).unwrap().data.stats.experience, xp0);

        let v_fail_r = pick_reply_containing(&mut runner, boss, "[Repair] Assess").expect("fail rep10");
        assert!(v_fail_r.entry.as_ref().unwrap().4.contains("Repair"));
        assert_eq!(v_fail_r.replies.len(), 4);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_UNTOUCHED);
        assert_eq!(runner.creature_of(exile).unwrap().data.stats.experience, xp0);

        let v_left = pick_reply_containing(&mut runner, boss, "Leave the droid alone.");
        assert!(v_left.is_none());
        close_dialogue(&mut runner, boss);

        // 3. Skill 10 passes DC 10 -> +250 XP once, PR_DISTURB_106PER = 1, shows all 6 Discovery options.
        set_skills(&mut runner, exile, 10, 10, 10);
        let _ = start_boss_talk(&mut runner, exile, boss);
        let v_disc = pick_reply_containing(&mut runner, boss, "[Computer] Review").expect("discovery");
        assert!(v_disc.entry.as_ref().unwrap().4.contains("meditating"));
        assert_eq!(v_disc.replies.len(), 6, "all 4 mastery resolutions + Activate + Leave visible");
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_INSPECTED);
        let xp_after_disc = runner.creature_of(exile).unwrap().data.stats.experience;
        assert_eq!(xp_after_disc, xp0 + XP_DISCOVER as u32);

        // Under DC 15: fails mastery check with rich feedback and loops cleanly back to Discovery!
        let v_fail15 = pick_reply_containing(&mut runner, boss, "Restore the droid's original").expect("fail comp15");
        assert!(v_fail15.entry.as_ref().unwrap().4.contains("Computer Use"));
        assert_eq!(v_fail15.replies.len(), 6);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_INSPECTED);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 0);

        let _ = pick_reply_containing(&mut runner, boss, "Leave the droid alone.");
        close_dialogue(&mut runner, boss);

        // Re-opening dialogue jumps straight to Discovery WITHOUT re-awarding 250 XP!
        let v_reopen = start_boss_talk(&mut runner, exile, boss);
        assert!(v_reopen.entry.as_ref().unwrap().4.contains("meditating"));
        assert_eq!(v_reopen.replies.len(), 6);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.experience,
            xp_after_disc,
            "250 XP discovery reward is strictly one-time"
        );
        close_dialogue(&mut runner, boss);
    }

    #[test]
    fn disturbances_106per_all_four_dc15_resolutions_even_with_t3_speaking() {
        // Test every DC 15 path (3 = LS Comp, 4 = DS Destruct, 5 = LS Rep, 6 = DS Loop) with T3-M4 speaking!
        let cases: [(&str, u8, bool, bool); 4] = [
            ("Restore the droid's original", STATE_LS_COMPUTER_RESTORE, true, false),
            ("self-destruct", STATE_DS_COMPUTER_DESTRUCT, false, true),
            ("Reroute the droid's central", STATE_LS_REPAIR_REROUTE, true, false),
            ("recursively loops", STATE_DS_REPAIR_LOOP, false, false),
        ];

        for (reply_needle, expected_state, is_light, kills_droid) in cases {
            let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };
            // Add T3-M4 with 12 rank + 3 INT mod = 15 effective Computer & Repair!
            let t3 = add_t3_speaker(&mut runner, 12, 12);
            let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;
            let fp0 = runner.creature_of(exile).unwrap().data.bonus_force_points;
            let t3_fp0 = runner.creature_of(t3).unwrap().data.bonus_force_points;
            let align0 = runner.creature_of(exile).unwrap().data.stats.good_evil;

            let _ = start_boss_talk(&mut runner, t3, boss);
            // Pass DC 10 via Repair -> +250 XP on Exile
            let _ = pick_reply_containing(&mut runner, boss, "[Repair] Assess").expect("discovery via T3");
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_INSPECTED);

            // Execute DC 15 mastery resolution (Beat 1 -> Beat 2 Disturbance I of V crescendo!)
            let beat1 = pick_reply_containing(&mut runner, boss, reply_needle).expect("beat 1");
            assert_eq!(beat1.replies.len(), 1, "DC 15 resolution must lead into Beat 2 crescendo");
            let beat2_reply = beat1.replies[0].2.clone();
            let beat2 = pick_reply_containing(&mut runner, boss, &beat2_reply).expect("beat 2 crescendo");
            assert!(
                beat2.entry.as_ref().unwrap().4.contains("DISTURBANCE I OF V"),
                "Beat 2 must tie Peragus into Disturbance I of V"
            );
            assert!(
                beat2.entry.as_ref().unwrap().4.contains("EXILE MAX FORCE POINTS +5"),
                "Beat 2 must announce Exile +5 Max FP"
            );
            close_dialogue(&mut runner, boss);

            assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), expected_state, "state for {reply_needle}");
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 1, "count incremented for {reply_needle}");
            assert_eq!(get_global(&runner, GLOBAL_PERAGUS_FP_GRANT), 1, "PR_106_FP_GRANT set");
            assert_eq!(XP_RESOLVE, 250, "Peragus resolution awards authentic 250 XP");
            assert_eq!(
                runner.creature_of(exile).unwrap().data.stats.experience,
                xp0 + (XP_DISCOVER + XP_RESOLVE) as u32,
                "Exile receives 250 + 250 XP even when T3 speaks ({reply_needle})"
            );
            assert_eq!(
                runner.creature_of(exile).unwrap().data.bonus_force_points,
                fp0 + u32::from(PERAGUS_EXILE_BONUS_FP),
                "Exile receives permanent +5 Max FP even when T3 speaks ({reply_needle})"
            );
            assert_eq!(
                runner.creature_of(t3).unwrap().data.bonus_force_points,
                t3_fp0,
                "T3-M4 must NEVER receive the Exile's +5 Max FP!"
            );
            // Strictly idempotent: repeated retro-grant / resolve calls never double-grant +5 Max FP!
            assert!(!grant_peragus_exile_max_fp_once(&mut runner));
            assert_eq!(
                runner.creature_of(exile).unwrap().data.bonus_force_points,
                fp0 + u32::from(PERAGUS_EXILE_BONUS_FP)
            );
            let align_after = runner.creature_of(exile).unwrap().data.stats.good_evil;
            if is_light {
                assert!(align_after > align0, "LS shift raised Exile good_evil ({align0} -> {align_after})");
                assert!(get_global(&runner, "G_PC_Light_Total") > 0, "G_PC_Light_Total incremented");
            } else {
                assert!(align_after < align0, "DS shift lowered Exile good_evil ({align0} -> {align_after})");
                assert!(get_global(&runner, "G_PC_Dark_Total") > 0, "G_PC_Dark_Total incremented");
            }

            let droid_hp = runner.creature_of(boss).map_or(0, |c| c.data.object.current_hit_points() as i32);
            if kills_droid {
                assert!(droid_hp <= 0, "DS Self-Destruct must kill pr_106_boss (hp={droid_hp})");
            } else {
                assert!(droid_hp > 0, "non-lethal resolution leaves droid alive (hp={droid_hp})");
                // Re-talk opens the Peaceful or Recursive Suffering reflection (NOT barked as one-liner!)
                let revisit = start_boss_talk(&mut runner, exile, boss);
                let text = &revisit.entry.as_ref().unwrap().4;
                if expected_state == STATE_DS_REPAIR_LOOP {
                    assert!(text.contains("recursive loop"), "revisit shows looping reflection: {text}");
                } else {
                    assert!(text.contains("steady amber"), "revisit shows peaceful reflection: {text}");
                }
                close_dialogue(&mut runner, boss);
            }

            // Verify GLOBALVARS.res roundtrip preserves the exact state!
            let bytes = tsl_world::save::globals::write_table(&runner.server.globals);
            let mut reloaded = tsl_world::save::globals::new_table();
            assert!(
                tsl_world::save::globals::load(&mut reloaded, &bytes)
                    .expect("valid GLOBALVARS GFF")
                    .clean()
            );
            assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_106PER.as_bytes()).1, expected_state);
            assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_COUNT.as_bytes()).1, 1);
        }
    }

    #[test]
    fn disturbances_106per_activate_flips_hostile_and_combat_kill_resolves_and_unlocks_all() {
        let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };
        let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;

        let _ = start_boss_talk(&mut runner, exile, boss);
        let v_awake = pick_reply_containing(&mut runner, boss, "Activate the droid.").expect("awakening scream");
        assert!(v_awake.entry.as_ref().unwrap().4.contains("WHO PUT THE DARK INSIDE ME?!"));
        close_dialogue(&mut runner, boss);

        assert_eq!(
            runner.creature_of(boss).unwrap().data.stats.faction,
            FACTION_HOSTILE_1,
            "Activate the droid flips pr_106_boss to HOSTILE_1"
        );

        // Pre-seed 4 prior disturbances to also verify PR_DISTURB_ALL unlocks at count == 5!
        let fp0 = runner.creature_of(exile).unwrap().data.bonus_force_points;
        set_global(&mut runner, GLOBAL_DISTURB_COUNT, 4);
        assert!(on_peragus_boss_combat_killed(&mut runner, boss));
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_COMBAT_DEFEATED);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 5);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_ALL), 1);
        assert_eq!(get_global(&runner, GLOBAL_PERAGUS_FP_GRANT), 1);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.experience,
            xp0 + XP_RESOLVE as u32
        );
        assert_eq!(
            runner.creature_of(exile).unwrap().data.bonus_force_points,
            fp0 + u32::from(PERAGUS_EXILE_BONUS_FP)
        );

        // Idempotent second call awards nothing.
        assert!(!on_peragus_boss_combat_killed(&mut runner, boss));
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 5);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.experience,
            xp0 + XP_RESOLVE as u32
        );
        assert_eq!(
            runner.creature_of(exile).unwrap().data.bonus_force_points,
            fp0 + u32::from(PERAGUS_EXILE_BONUS_FP)
        );
    }

    #[test]
    fn disturbances_106per_low_hp_surrender_cutscene_all_three_paths_and_persistence() {
        let surr_dlg = build_peragus_surrender_dlg();
        assert_eq!(surr_dlg.entries.len(), 7);
        assert_eq!(surr_dlg.replies.len(), 6);
        assert_eq!(surr_dlg.entries[0].sound, res("pr_fd_bark_07"));
        assert_eq!(surr_dlg.entries[1].sound, res("pr_fd_bark_09"));

        // Verify ambient anomaly light transitions cleanly from eerie crimson-violet -> silver-amber -> None.
        let l_unres = peragus_boss_light_for_state(STATE_UNTOUCHED).expect("unresolved anomaly light");
        let l_mended = peragus_boss_light_for_state(STATE_LS_REPAIR_REROUTE).expect("mended light");
        assert!(l_unres.colour[0] > 0.8 && l_unres.colour[2] > 0.4, "crimson-violet anomaly");
        assert!(l_mended.colour[0] > 0.85 && l_mended.colour[1] > 0.8, "silver-amber mended glow");
        assert!(peragus_boss_light_for_state(STATE_COMBAT_DEFEATED).is_none());

        let cases: [(&str, u8, bool, bool, bool); 3] = [
            ("Power down your core", STATE_SURRENDER_LS_SHUTDOWN, true, false, false),
            ("destroy it violently", STATE_SURRENDER_DS_DESTROY, false, true, true),
            ("leave it to its fate", STATE_SURRENDER_UNDIVIDED_LEAVE, false, false, false),
        ];

        for (reply_needle, expected_state, expect_ls, expect_ds, kills_droid) in cases {
            let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };
            let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;
            let fp0 = runner.creature_of(exile).unwrap().data.bonus_force_points;

            // Provoke boss to hostile combat
            let _ = start_boss_talk(&mut runner, exile, boss);
            let _ = pick_reply_containing(&mut runner, boss, "Activate the droid.").expect("provoke");
            close_dialogue(&mut runner, boss);
            assert_eq!(runner.creature_of(boss).unwrap().data.stats.faction, FACTION_HOSTILE_1);

            // Drop HP below 20% and verify low-HP surrender interception triggers pr_106_surr!
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(boss)))
            {
                let low_hp = ((c.data.object.max_hp as i32 * 18) / 100).max(1);
                c.data.object.set_current_hp(low_hp);
                c.data.current_hit_points_read = low_hp as i16;
            }
            assert!(
                check_peragus_boss_low_hp_surrender(&mut runner),
                "<= 20% HP hostile pr_106_boss must trigger low-HP surrender cutscene!"
            );
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_SURRENDERING);
            assert_eq!(
                runner.creature_of(boss).unwrap().data.stats.faction,
                FACTION_STANDARD_NEUTRAL,
                "surrendering boss must become neutral immediately"
            );
            assert_eq!(
                runner.creature_of(boss).unwrap().data.object.plot,
                1,
                "surrendering boss must set plot=1 during cutscene"
            );
            // Second lethal-hit attempt while already surrendering must NOT double-trigger
            assert!(!try_surrender_peragus_boss(&mut runner, boss));

            // Walk the pr_106_surr dialogue directly and pick this moral path (Beat 1 -> Beat 2)
            assert!(
                dialogue::start(&mut runner, &mut Quiet, boss, exile, PERAGUS_SURRENDER_RESREF, 0),
                "pr_106_surr must start cleanly"
            );
            dialogue::advance(&mut runner, &mut Quiet, true, 2000);
            let open_view = dialogue::view(&mut runner).expect("pr_106_surr view active");
            assert_eq!(open_view.replies.len(), 3, "Surrender cutscene must offer all 3 moral choices!");
            let chosen = pick_reply_containing(&mut runner, boss, reply_needle)
                .unwrap_or_else(|| panic!("missing surrender choice `{reply_needle}`"));
            assert!(chosen.entry.is_some());
            assert_eq!(chosen.replies.len(), 1, "Surrender Beat 1 must lead into Beat 2 crescendo");
            let beat2_reply = chosen.replies[0].2.clone();
            let beat2 = pick_reply_containing(&mut runner, boss, &beat2_reply).expect("surrender beat 2");
            assert!(beat2.entry.as_ref().unwrap().4.contains("DISTURBANCE I OF V"));
            close_dialogue(&mut runner, boss);

            assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), expected_state);
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 1);
            assert_eq!(get_global(&runner, GLOBAL_PERAGUS_FP_GRANT), 1);
            assert_eq!(
                runner.creature_of(exile).unwrap().data.stats.experience,
                xp0 + XP_RESOLVE as u32
            );
            assert_eq!(
                runner.creature_of(exile).unwrap().data.bonus_force_points,
                fp0 + u32::from(PERAGUS_EXILE_BONUS_FP)
            );
            assert_eq!(
                runner.creature_of(boss).unwrap().data.object.plot,
                0,
                "plot flag must clear after verdict"
            );

            if expect_ls {
                assert!(get_global(&runner, "G_PC_Light_Total") > 0, "Light Side surrender awards LS points");
            } else if expect_ds {
                assert!(get_global(&runner, "G_PC_Dark_Total") > 0, "Dark Side surrender awards DS points");
            } else {
                let und = crate::undivided::get_global(&runner.server, crate::phase_a::GLOBAL_UNDIVIDED_PTS);
                assert_eq!(und, 1, "Undivided surrender must increment PR_UNDIVIDED_PTS!");
            }

            let droid_hp = runner.creature_of(boss).map_or(0, |c| c.data.object.current_hit_points() as i32);
            if kills_droid {
                assert!(droid_hp <= 0, "Dark Side violent destruction must kill pr_106_boss (hp={droid_hp})");
            } else {
                assert!(droid_hp > 0, "Light/Undivided surrender leaves droid alive (hp={droid_hp})");
                let revisit = start_boss_talk(&mut runner, exile, boss);
                let text = &revisit.entry.as_ref().unwrap().4;
                if expected_state == STATE_SURRENDER_LS_SHUTDOWN {
                    assert!(text.contains("steady amber"), "LS revisit opens peaceful dialogue: {text}");
                } else {
                    assert!(text.contains("violet-amber pulse"), "Undivided revisit opens fate dialogue: {text}");
                }
                close_dialogue(&mut runner, boss);
            }
        }
    }

    #[test]
    fn force_sight_detection_and_echo_intensity_physics() {
        // Keep test hermetic even if the user shell exported `PR_MAL_UNLOCK=1` from play_malachor.ps1.
        unsafe { std::env::remove_var("PR_MAL_UNLOCK") };
        // Check pure spatiotemporal math first (runs even without game data).
        let mal = compute_echo_intensity(10.0, 0, 1.0, 0.0);
        let kor = compute_echo_intensity(10.0, 2, 1.35, 0.0);
        let per = compute_echo_intensity(10.0, 3, 1.10, 0.0);
        assert!((mal - 7.3529).abs() < 0.02, "mal={mal}");
        assert!((kor - 7.807).abs() < 0.02, "kor={kor}");
        assert!(kor > mal, "Korriban Dark Nexus constructively amplifies Malachor's wake");
        assert!((per - 5.641).abs() < 0.02, "per={per}");

        let Some((mut runner, _lenient, exile, _boss)) = setup_106per() else { return };
        // Before Force Sight is learned, Force Sight is false (vanilla behavior preserved!).
        assert!(!has_force_sight(&runner));

        // Learning SPELL_FORCE_SIGHT (176 / 0xb0) unlocks Force Sight Echo Map.
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.stats.rules.classes[0].known[0].push(SPELL_FORCE_SIGHT);
        }
        assert!(has_force_sight(&runner));
        // Force Sight alone does NOT awaken Malachor V yet (needs Kreia 2nd Ebon Hawk lesson + Level 20!).
        assert!(!has_malachor_echo_unlocked(&runner));
        let st_locked = galaxy_echo_state(&runner);
        assert!(!st_locked.planet(PLANET_MALACHOR_V).unwrap().interactive_echo);
        assert!(!st_locked.origins.iter().any(|o| o.planet == PLANET_MALACHOR_V));

        // Kreia lesson 1 + Level 19 -> still locked.
        set_global(&mut runner, GLOBAL_KREIA_SIGHT, 1);
        set_global(&mut runner, "G_PC_LEVEL", 19);
        assert!(!has_malachor_echo_unlocked(&runner));

        // Kreia lesson 2 (sensing everyone on Ebon Hawk) at Level 19 -> still locked until Level 20.
        set_global(&mut runner, GLOBAL_KREIA_SIGHT, KREIA_SIGHT_SECOND_TRAINING);
        assert!(!has_malachor_echo_unlocked(&runner));

        // Reaching Level 20 with Force Sight + Kreia lesson 2 unlocks the Malachor V Force Echo!
        set_global(&mut runner, "G_PC_LEVEL", MALACHOR_ECHO_MIN_LEVEL as u8);
        assert!(has_malachor_echo_unlocked(&runner));

        let st0 = galaxy_echo_state(&runner);
        assert_eq!(st0.origin_planet, PLANET_MALACHOR_V);
        assert_eq!(st0.origin_year_bby, 3960);
        assert_eq!(st0.malachor_polarity, EchoPolarity::DissonantVoid);
        assert!(st0.planet(PLANET_MALACHOR_V).unwrap().interactive_echo);
        assert!(st0.origins.iter().any(|o| o.planet == PLANET_MALACHOR_V));
        assert!(st0.planet(PLANET_KORRIBAN).unwrap().intensity > st0.planet(PLANET_MALACHOR_V).unwrap().intensity);
    }

    #[test]
    fn malachor_echo_event_all_three_paths_and_idempotent_replay() {
        let cases: [(&str, u8, Option<bool>, EchoPolarity); 3] = [
            ("Mercy Burden", MAL_STATE_MERCY_LIGHT, Some(true), EchoPolarity::HarmonizedLight),
            ("Warning to Mandalore", MAL_STATE_DOMINION_DARK, Some(false), EchoPolarity::CorruptedDark),
            ("Undivided - Eyes Open", MAL_STATE_UNDIVIDED_WITNESS, None, EchoPolarity::UndividedAmethyst),
        ];

        for (order_needle, expected_state, align_dir, expected_pol) in cases {
            let Some((mut runner, _lenient, exile, _boss)) = setup_106per() else { return };
            // Verify Awareness (skills.2da row 3!) passes at 102 and at 14, while Stealth (row 2) does NOT pass!
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
            {
                if c.data.stats.rules.skill_ranks.len() < 8 {
                    c.data.stats.rules.skill_ranks.resize(8, 0);
                }
                c.data.stats.rules.skill_ranks[2] = 102; // Stealth = 102 (wrong skill!)
                c.data.stats.rules.skill_ranks[SKILL_AWARENESS as usize] = 0; // Awareness = 0
                c.data.stats.rules.ability_modifiers[4] = 0;
            }
            assert_eq!(
                run_custom_script(&mut runner, S_MAL_CHK_AWR, exile),
                Some(Some(0)),
                "Stealth 102 with Awareness 0 must fail Awareness DC 14"
            );
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
            {
                c.data.stats.rules.skill_ranks[2] = 0;
                c.data.stats.rules.skill_ranks[SKILL_AWARENESS as usize] = 102; // Awareness = 102!
            }
            assert_eq!(
                run_custom_script(&mut runner, S_MAL_CHK_AWR, exile),
                Some(Some(1)),
                "Awareness 102 must pass Awareness DC 14"
            );
            // Set Exile Awareness 12 + WIS +2 = 14 to verify exact DC 14 threshold too.
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
            {
                c.data.stats.rules.skill_ranks[SKILL_AWARENESS as usize] = 12;
                c.data.stats.rules.ability_modifiers[4] = 2; // WIS mod +2 -> effective Awareness 14
            }
            let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;
            let align0 = runner.creature_of(exile).unwrap().data.stats.good_evil;

            assert!(start_malachor_echo_event(&mut runner), "pr_mal_echo must start cleanly on Exile");
            dialogue::advance(&mut runner, &mut Quiet, true, 2000);
            let v_intro = dialogue::view(&mut runner).expect("intro view");
            assert!(v_intro.entry.as_ref().unwrap().4.contains("Malachor V hangs unbroken"));

            let v_hub = pick_reply_containing(&mut runner, exile, "Hold the memory still").expect("hub");
            assert!(v_hub.entry.as_ref().unwrap().4.contains("45 SECONDS"));
            assert_eq!(v_hub.replies.len(), 5, "all 3 inspections + order + leave available");

            // 1. Inspect Holotable -> spots Revan's early Swiftsure pull-out (+250 XP)
            let v_purge = pick_reply_containing(&mut runner, exile, "Inspect the tactical holotable").expect("purge");
            assert!(v_purge.entry.as_ref().unwrap().4.contains("Swiftsure"));
            assert_eq!(get_global(&runner, GLOBAL_MAL_PURGE), 1);
            assert_eq!(runner.creature_of(exile).unwrap().data.stats.experience, xp0 + XP_DISCOVER as u32);
            let v_hub2 = pick_reply_containing(&mut runner, exile, "Return to the bridge").expect("hub2");
            assert_eq!(v_hub2.replies.len(), 4, "holotable option hidden after discovery");

            // 2. Hail Unnamed Ace -> pick zero-shift neutral discipline line so final align check is isolated
            let v_ace = pick_reply_containing(&mut runner, exile, "Open the fighter channel").expect("ace");
            assert!(v_ace.entry.as_ref().unwrap().4.contains("Spear Flight"));
            let v_hub3 = pick_reply_containing(&mut runner, exile, "Don't die for pride").expect("hub3");
            assert_eq!(get_global(&runner, GLOBAL_MAL_ACE), 1);
            assert_eq!(v_hub3.replies.len(), 3, "ace comm hidden after speaking");

            // 3. Speak to Bao-Dur -> pick zero-shift witness line
            let v_bao = pick_reply_containing(&mut runner, exile, "Speak to Bao-Dur").expect("bao");
            assert!(v_bao.entry.as_ref().unwrap().4.contains("Kandosii"));
            let v_hub4 = pick_reply_containing(&mut runner, exile, "Remember every second").expect("hub4");
            assert_eq!(get_global(&runner, GLOBAL_MAL_BAODUR), 1);
            assert_eq!(v_hub4.replies.len(), 2, "bao-dur comm hidden after speaking");

            // 4. Step to viewport & give the chosen order!
            let v_final = pick_reply_containing(&mut runner, exile, "give the activation order").expect("final");
            assert_eq!(v_final.replies.len(), 4, "Mercy + Dominion + Undivided Witness (unlocked via purge) + Back");
            let v_collapse = pick_reply_containing(&mut runner, exile, order_needle).expect("collapse");
            assert!(v_collapse.entry.as_ref().unwrap().4.contains("Nihilus"));
            let _ = pick_reply_containing(&mut runner, exile, "Open your eyes");
            close_dialogue(&mut runner, exile);

            assert_eq!(get_global(&runner, GLOBAL_DISTURB_MALACHOR), expected_state);
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 1);
            assert_eq!(
                runner.creature_of(exile).unwrap().data.stats.experience,
                xp0 + (XP_DISCOVER + XP_MALACHOR_RESOLVE) as u32
            );
            let align1 = runner.creature_of(exile).unwrap().data.stats.good_evil;
            match align_dir {
                Some(true) => assert!(align1 > align0, "Light order raises alignment ({align0}->{align1})"),
                Some(false) => assert!(align1 < align0, "Dark order lowers alignment ({align0}->{align1})"),
                None => assert_eq!(align1, align0, "Undivided Witness grants strictly ZERO synthetic alignment shift"),
            }

            // Echo Map immediately reflects updated polarity!
            let echo = galaxy_echo_state(&runner);
            assert_eq!(echo.malachor_polarity, expected_pol);

            // Re-entering opens E_REVISIT dossier cleanly and replay awards ZERO duplicate XP/count!
            assert!(start_malachor_echo_event(&mut runner));
            dialogue::advance(&mut runner, &mut Quiet, true, 2000);
            let v_rev = dialogue::view(&mut runner).expect("revisit");
            assert!(v_rev.entry.as_ref().unwrap().4.contains("FORCE ECHO DOSSIER"));
            close_dialogue(&mut runner, exile);
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 1);
            assert_eq!(
                runner.creature_of(exile).unwrap().data.stats.experience,
                xp0 + (XP_DISCOVER + XP_MALACHOR_RESOLVE) as u32
            );

            // GLOBALVARS.res roundtrip preserves Malachor V Echo state!
            let bytes = tsl_world::save::globals::write_table(&runner.server.globals);
            let mut reloaded = tsl_world::save::globals::new_table();
            assert!(tsl_world::save::globals::load(&mut reloaded, &bytes).unwrap().clean());
            assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_MALACHOR.as_bytes()).1, expected_state);
            assert_eq!(globals::get_value_number(&reloaded, GLOBAL_MAL_PURGE.as_bytes()).1, 1);
        }
    }

    #[test]
    fn galaxy_echo_map_has_no_goto_text_and_exposes_multi_origin_flashpoints() {
        let Some((mut runner, _lenient, exile, _boss)) = setup_106per() else { return };
        grant_force_sight(&mut runner);
        set_global(&mut runner, GLOBAL_KREIA_SIGHT, KREIA_SIGHT_SECOND_TRAINING);
        set_global(&mut runner, "G_PC_LEVEL", MALACHOR_ECHO_MIN_LEVEL as u8);
        let st = galaxy_echo_state(&runner);
        // On Peragus (106per) before any other planetary event is caused/discovered, only Malachor V
        // (Rift-Zero, caused by the Exile) burns as an active Echo Origin!
        assert_eq!(st.origins.len(), 1, "Only Malachor V burns before other disturbances are discovered");
        assert!(st.planet(PLANET_MALACHOR_V).unwrap().flashpoint);
        assert!(!st.planet(PLANET_KORRIBAN).unwrap().flashpoint);
        assert!(!st.planet(PLANET_DXUN).unwrap().flashpoint);

        // Once the Exile completes Peragus, Telos, Dantooine, Nar Shaddaa, Dxun, Onderon, and Korriban
        // main stories, EVERY completed planet ignites as a live Echo Origin with accurate story polarity!
        set_global(&mut runner, "106PER_Peragus_End", 1);
        set_global(&mut runner, "262TEL_Escape_Telos", 1);
        set_global(&mut runner, "602DAN_End", 1);
        set_global(&mut runner, "351NAR_Ebon_Released", 1);
        set_global(&mut runner, "411DXN_Complete", 1);
        set_global(&mut runner, "506OND_End", 1);
        set_global(&mut runner, "702KOR_Vash", 1);
        let st_all = galaxy_echo_state(&runner);
        assert_eq!(st_all.completed_worlds, 7, "All 7 completed main-story worlds must register");
        assert_eq!(st_all.origins.len(), 8, "Malachor + all 7 completed main-story worlds must ignite as Echo Origins");
        for p in &st_all.planets {
            assert!(
                !p.echo_summary.to_ascii_uppercase().contains("G0-T0")
                    && !p.status_tag.to_ascii_uppercase().contains("G0-T0"),
                "Galaxy Map echo copy must contain zero G0-T0 text: {} -> {}",
                p.label,
                p.echo_summary
            );
        }
        assert!(st_all.planet(PLANET_MALACHOR_V).unwrap().flashpoint);
        assert!(st_all.planet(PLANET_PERAGUS).unwrap().story_completed);
        assert!(st_all.planet(PLANET_CITADEL).unwrap().story_completed);
        assert!(st_all.planet(PLANET_DANTOOINE).unwrap().story_completed);
        assert_eq!(st_all.planet(PLANET_DANTOOINE).unwrap().polarity, EchoPolarity::HarmonizedLight);
        assert!(st_all.planet(PLANET_NAR_SHADDAA).unwrap().story_completed);
        assert_eq!(st_all.planet(PLANET_NAR_SHADDAA).unwrap().polarity, EchoPolarity::HarmonizedLight);
        assert!(st_all.planet(PLANET_DXUN).unwrap().story_completed);
        assert!(st_all.planet(PLANET_ONDERON).unwrap().story_completed);
        assert_eq!(st_all.planet(PLANET_ONDERON).unwrap().polarity, EchoPolarity::HarmonizedLight);
        assert!(st_all.planet(PLANET_KORRIBAN).unwrap().story_completed);
        // Dark-side story resolutions immediately flip that planet's Echo polarity to CorruptedDark!
        set_global(&mut runner, "000_Vrook_Dead", 1);
        set_global(&mut runner, "000_ZezKaiEll_Dead", 1);
        set_global(&mut runner, "000_Kavar_Dead", 1);
        let st_dark = galaxy_echo_state(&runner);
        assert_eq!(st_dark.planet(PLANET_DANTOOINE).unwrap().polarity, EchoPolarity::CorruptedDark);
        assert_eq!(st_dark.planet(PLANET_NAR_SHADDAA).unwrap().polarity, EchoPolarity::CorruptedDark);
        assert_eq!(st_dark.planet(PLANET_ONDERON).unwrap().polarity, EchoPolarity::CorruptedDark);

        // Verify all 9 walkable 154har bridge dialogues are pure ASCII, concise, and contain ZERO `[...]` brackets!
        for (name, dlg) in [
            (MALACHOR_HOLO_DLG, build_malachor_holo_dlg()),
            (MALACHOR_ACE_DLG, build_malachor_ace_dlg()),
            (MALACHOR_OFFICER_DLG, build_malachor_officer_dlg()),
            (MALACHOR_BAODUR_DLG, build_malachor_baodur_dlg()),
            (MALACHOR_CREW_PORT_DLG, build_malachor_crew_port_dlg()),
            (MALACHOR_CREW_STBD_DLG, build_malachor_crew_stbd_dlg()),
            (MALACHOR_WEAPONS_DLG, build_malachor_weapons_dlg()),
            (MALACHOR_GUARD_DLG, build_malachor_guard_dlg()),
            (MALACHOR_GUARD_F_DLG, build_malachor_guard_f_dlg()),
        ] {
            for (i, n) in dlg.entries.iter().enumerate() {
                let text = n.text.as_ref().and_then(|t| t.strings.first()).map(|(_, b)| b.as_slice()).unwrap_or(&[]);
                assert!(text.is_ascii(), "{name} entry {i} must be pure ASCII");
                assert!(text.len() <= 240, "{name} entry {i} must be concise KOTOR line (len={})", text.len());
                if name == MALACHOR_HOLO_DLG && i == 1 {
                    assert!(text.starts_with(b"[Success] "), "holotable pass entry must start with [Success]");
                } else if name == MALACHOR_HOLO_DLG && i == 2 {
                    assert!(text.starts_with(b"[Failed] "), "holotable fail entry must start with [Failed]");
                } else if name != MALACHOR_ASTRO_DLG {
                    assert!(!text.contains(&b'[') && !text.contains(&b']'), "{name} entry {i} must contain zero [] tags");
                }
            }
            for (i, n) in dlg.replies.iter().enumerate() {
                let text = n.text.as_ref().and_then(|t| t.strings.first()).map(|(_, b)| b.as_slice()).unwrap_or(&[]);
                assert!(text.is_ascii(), "{name} reply {i} must be pure ASCII");
                if name == MALACHOR_HOLO_DLG && i == 0 {
                    assert!(
                        text.starts_with(b"[Awareness] "),
                        "holotable reply 0 must display visible [Awareness] check tag"
                    );
                } else {
                    assert!(!text.contains(&b'[') && !text.contains(&b']'), "{name} reply {i} must contain zero [] tags");
                }
            }
        }

        // Verify v7 DC 14 Awareness check with explicit [Success]/[Failed] tags, astromech droids,
        // Bao-Dur fleet-report-first gating, grounded engineer VO, and circular holotable walkmesh!
        assert_eq!(DC_MAL_PURGE, 14);
        let holo_dlg = build_malachor_holo_dlg();
        let holo_pass = holo_dlg.entries[1].text.as_ref().and_then(|t| t.strings.first()).map(|(_, b)| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        let holo_fail = holo_dlg.entries[2].text.as_ref().and_then(|t| t.strings.first()).map(|(_, b)| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        assert!(holo_pass.starts_with("[Success] "), "Awareness pass must show [Success]: {holo_pass}");
        assert!(holo_fail.starts_with("[Failed] "), "Awareness fail must show [Failed]: {holo_fail}");
        let astro_dlg = build_malachor_astro_dlg();
        assert_eq!(astro_dlg.entries.len(), 2);
        let bao_dlg = build_malachor_baodur_dlg();
        let entry0_replies: Vec<u32> = bao_dlg.entries[0].links.iter().map(|l| l.index).collect();
        assert_eq!(entry0_replies, vec![3, 4, 5], "Bao-Dur Entry 0 must require fleet report before Mass Shadow orders");
        let entry1_replies: Vec<u32> = bao_dlg.entries[1].links.iter().map(|l| l.index).collect();
        assert_eq!(entry1_replies, vec![0, 1, 2, 4, 5], "Bao-Dur Entry 1 unlocks Light/Dark/Undivided orders");
        for (idx, expected_vo) in [
            (0, "pr_mal_bao_01"),
            (1, "pr_mal_bao_02"),
            (2, "pr_mal_bao_03"),
            (3, "pr_mal_bao_04"),
            (4, "pr_mal_bao_05"),
        ] {
            let vo = String::from_utf8_lossy(&bao_dlg.entries[idx].sound).trim_end_matches('\0').to_string();
            assert_eq!(vo, expected_vo, "Bao-Dur entry {idx} must bind grounded engineer VO {expected_vo}");
        }
        let holo_bwm = build_cylinder_nonwalk_bwm(1.28, -1.12, 0.48, 1.72, 7, 16);
        let placed_holo = crate::area::placed(
            &holo_bwm,
            [34.4, 155.4, 1.12],
            tsl_world::object::quaternion([0.0, 0.0, 1.0], 0.0),
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 1 << 3, walk_check: 1 << 7, line_of_sight: 0, all: u32::MAX };
        let rm = tsl_walkmesh::RoomMesh::new(placed_holo.mesh, masks);
        assert!(
            !tsl_walkmesh::no_non_walk_polys(&rm, [34.4, 153.2, 0.0], [34.4, 155.4, 0.0], 0.0, 1.7, 0.45).unwrap(),
            "holotable walkmesh must block walking into center"
        );
        assert!(
            tsl_walkmesh::no_non_walk_polys(&rm, [32.2, 153.2, 0.0], [32.2, 157.5, 0.0], 0.0, 1.7, 0.45).unwrap(),
            "holotable walkmesh must leave clear aisle at x=32.2"
        );

        // Verify Undivided alignment points pull 0-100 alignment toward center 50 (never overshooting!)
        // while granting total alignment points + queueing the purple Undivided summary notice (event 6)!
        for (start_ge, amt, expected_ge) in [(68u16, 2u8, 60u16), (26, 2, 34), (52, 2, 50), (50, 2, 50)] {
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
            {
                c.data.stats.good_evil = start_ge;
            }
            award_undivided_alignment(&mut runner, amt);
            assert_eq!(
                runner.creature_of(exile).unwrap().data.stats.good_evil,
                expected_ge,
                "Undivided +{amt} from good_evil={start_ge} must pull toward center 50 -> {expected_ge}"
            );
        }
        set_global(&mut runner, GLOBAL_UNDIVIDED_PTS, 0);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.stats.good_evil = 100;
        }
        let l0 = get_global(&runner, "G_PC_Light_Total");
        let d0 = get_global(&runner, "G_PC_Dark_Total");
        runner.server.summary_events.clear();
        award_undivided_alignment(&mut runner, ALIGN_SHIFT_AMOUNT as u8);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.good_evil,
            50,
            "100 alignment with +15 Undivided points pulls smoothly to center 50 without overshooting"
        );
        assert_eq!(get_global(&runner, GLOBAL_UNDIVIDED_PTS), ALIGN_SHIFT_AMOUNT as u8);
        assert_eq!(
            (get_global(&runner, "G_PC_Light_Total") - l0) + (get_global(&runner, "G_PC_Dark_Total") - d0),
            ALIGN_SHIFT_AMOUNT as u8,
            "Undivided grants total alignment points"
        );
        assert_eq!(runner.server.summary_events, vec![(SUMMARY_EVENT_UNDIVIDED, ALIGN_SHIFT_AMOUNT as u32)]);

        // Verify Clone Wars Jedi General Armored Robe swap & restore preserves original body item cleanly!
        let saved = equip_exile_clonewars_robe(&mut runner);
        let worn = runner
            .creature_of(exile)
            .unwrap()
            .data
            .equipment
            .iter()
            .find(|(slot, _)| *slot == 0x2)
            .map(|(_, i)| (i.body_variation, i.texture_variation));
        assert_eq!(worn, Some((CLONEWARS_ROBE_BODY_VAR, CLONEWARS_ROBE_TEX_VAR)));
        restore_exile_bridge_wardrobe(&mut runner, saved);
        let after = runner
            .creature_of(exile)
            .unwrap()
            .data
            .equipment
            .iter()
            .find(|(slot, _)| *slot == 0x2)
            .map(|(_, i)| (i.body_variation, i.texture_variation));
        assert_ne!(after, Some((CLONEWARS_ROBE_BODY_VAR, CLONEWARS_ROBE_TEX_VAR)));

        // Verify Bao-Dur influence gain (Light / Undivided) and influence loss (Dark Side) popups!
        for (state, expected_kind, expected_delta) in [
            (MAL_STATE_MERCY_LIGHT, SUMMARY_EVENT_INFLUENCE_GAINED, MALACHOR_BAODUR_INFLUENCE_DELTA),
            (MAL_STATE_UNDIVIDED_WITNESS, SUMMARY_EVENT_INFLUENCE_GAINED, MALACHOR_BAODUR_INFLUENCE_DELTA),
            (MAL_STATE_DOMINION_DARK, SUMMARY_EVENT_INFLUENCE_LOST, -MALACHOR_BAODUR_INFLUENCE_DELTA),
        ] {
            set_global(&mut runner, GLOBAL_DISTURB_MALACHOR, MAL_STATE_ENTERED);
            if let Some(table) = runner.server.party.table.as_mut() {
                if table.influence.len() <= NPC_BAODUR as usize {
                    table.influence.resize(12, -1);
                }
                table.influence[NPC_BAODUR as usize] = 50;
            }
            runner.server.summary_events.clear();
            assert!(resolve_malachor_disturbance(&mut runner, state, exile, None));
            assert!(
                runner.server.summary_events.contains(&(expected_kind, NPC_BAODUR)),
                "state {state} must queue Bao-Dur influence summary event ({expected_kind}, {NPC_BAODUR}), got {:?}",
                runner.server.summary_events
            );
            if let Some(table) = runner.server.party.table.as_ref() {
                assert_eq!(table.influence[NPC_BAODUR as usize], i64::from(50 + expected_delta));
            }
            // Idempotent: second call must not double-queue influence.
            runner.server.summary_events.clear();
            assert!(!resolve_malachor_disturbance(&mut runner, state, exile, None));
            assert!(runner.server.summary_events.is_empty());
        }
    }

    #[test]
    fn peragus_boss_dialog_integrity_and_legacy_save_fp_retro_grant() {
        // 1. Validate EVERY starting/entry/reply link in both Peragus Disturbance dialogues is in bounds
        //    and all custom script resrefs are <= 16 ASCII bytes.
        for (name, dlg) in [
            ("pr_106_boss", build_peragus_boss_dlg()),
            ("pr_106_surr", build_peragus_surrender_dlg()),
        ] {
            for link in &dlg.starting {
                assert!(
                    (link.index as usize) < dlg.entries.len(),
                    "{name}: starting link {} out of bounds",
                    link.index
                );
            }
            for (ei, e) in dlg.entries.iter().enumerate() {
                for link in &e.links {
                    assert!(
                        (link.index as usize) < dlg.replies.len(),
                        "{name}: entry {ei} reply link {} out of bounds",
                        link.index
                    );
                }
            }
            for (ri, r) in dlg.replies.iter().enumerate() {
                for link in &r.links {
                    assert!(
                        (link.index as usize) < dlg.entries.len(),
                        "{name}: reply {ri} entry link {} out of bounds",
                        link.index
                    );
                }
            }
        }
        assert_eq!(XP_RESOLVE, 250);
        assert_eq!(PERAGUS_EXILE_BONUS_FP, 5);

        // 2. Verify legacy save retro-grant: a save already at STATE_LS_REPAIR_REROUTE with
        //    PR_106_FP_GRANT == 0 receives permanent +5 Max FP on Exile once (never on T3-M4!).
        let Some((mut runner, _lenient, exile, _boss)) = setup_106per() else { return };
        let t3 = add_t3_speaker(&mut runner, 12, 12);
        let exile_fp0 = runner.creature_of(exile).unwrap().data.bonus_force_points;
        let t3_fp0 = runner.creature_of(t3).unwrap().data.bonus_force_points;

        set_global(&mut runner, GLOBAL_DISTURB_106PER, STATE_LS_REPAIR_REROUTE);
        set_global(&mut runner, GLOBAL_PERAGUS_FP_GRANT, 0);
        assert!(ensure_peragus_retro_fp_grant(&mut runner));
        assert_eq!(get_global(&runner, GLOBAL_PERAGUS_FP_GRANT), 1);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.bonus_force_points,
            exile_fp0 + u32::from(PERAGUS_EXILE_BONUS_FP)
        );
        assert_eq!(runner.creature_of(t3).unwrap().data.bonus_force_points, t3_fp0);

        // Second retro-grant call is strictly idempotent.
        assert!(!ensure_peragus_retro_fp_grant(&mut runner));
        assert_eq!(
            runner.creature_of(exile).unwrap().data.bonus_force_points,
            exile_fp0 + u32::from(PERAGUS_EXILE_BONUS_FP)
        );
    }
}
