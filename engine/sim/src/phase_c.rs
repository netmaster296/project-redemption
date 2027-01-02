//! Project Redemption -- Expansion Phase C:
//!
//! 1. **Tactical Savant -- INT-to-Combat Plot Beat (`PR_INT_COMBAT`)** (`003ebo`):
//!    Interactive **Mandalorian Wars Tactical Holoprojector** (`pr_tact_holo.glb`) aboard the
//!    Ebon Hawk that unlocks
//!    `PR_INT_COMBAT = 1`, adding `+max(0, INT_mod)` to Attack Roll & Combat Damage and
//!    `+ceil(INT_mod / 2)` to Defense/AC in BOTH Classic d20 and Redeemed Action Combat, plus a
//!    live Disturbance Trail & Unknown Regions Astrogation tracker aboard the Ebon Hawk.
//!
//! 2. **#5 Disturbances in the Force -- Revan & Malak's Unknown Regions Journey**
//!    (`605dan`, `301nar`, `401dxn`, `701kor`):
//!    Four planetary **Force Disturbance Vision Rifts** (`pr_dist_rift.glb`) + voiced Echo
//!    Guardians chronicling Revan & Malak's journey beyond the Outer Rim to Dromund Kaas, the
//!    Sith Emperor's mind-flaying manipulation to break the Republic from within, and Revan's
//!    return -- **reacting dynamically to KOTOR II's canonical prologue global `101PER_Revan_End`**
//!    (`0` = Light Side Revan returns alone after stabilizing the Republic to confront the Emperor;
//!    `1` = Dark Side Revan returns to Dromund Kaas to report progress on dismantling the Republic).
//!    Closing all 5 Disturbances (`106per` + 4 planetary echoes) sets `PR_DISTURB_ALL = 1`.
//!
//! 3. **#10 Post-Kreia Endgame -- The True Sith Empire & The Sith Emperor (`904mal`)**:
//!    Lore-accurate 3951 BBY climax (Nathema, Dromund Kaas, Dark Council, Vitiate/Tenebrae as the
//!    source of the Ritual of Nathema & the Hunger that devours all life). Once all 5 Disturbances
//!    are closed (`PR_DISTURB_ALL >= 1`) and Darth Traya falls in Trayus Core (`904mal`),
//!    `a_end_game` is intercepted to open **The Nathema Obsidian Void-Throne** (`pr_emp_throne.glb`)
//!    and materialize the **Voice of the True Sith Emperor** (`pr_emp_boss`). The Exile's Wound in
//!    the Force resists the Emperor's mind-flaying domination, culminating in a multi-mode boss
//!    battle and Light Side / Dark Side / Undivided resolutions plus a HoloNet Finale Bulletin.
//!
//! Zero retail game files on disk are modified; all globals (`<= 21` ASCII bytes) persist natively
//! through `GLOBALVARS.res`.

use std::f32::consts::{FRAC_PI_2, PI};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::{
    ALIGN_DARK, ALIGN_LIGHT, GLOBAL_DISTURB_106PER, GLOBAL_DISTURB_ALL, GLOBAL_DISTURB_COUNT,
    STATE_COMBAT_DEFEATED, TOTAL_DISTURBANCES,
};
use crate::phase_a::{GLOBAL_UNDIVIDED_PTS, PhaseALight, active_module_lower};
use crate::script::Runner;

// --- Persistent Globals (all <= 21 ASCII bytes for GLOBALVARS.res) ----------------------------------

/// Tactical Savant (`1` = positive INT mod added to Attack Roll, Damage, & AC).
pub const GLOBAL_INT_COMBAT: &str = "PR_INT_COMBAT";
/// Disturbance #2: Dantooine Ruined Jedi Enclave (`605dan`, `0`=open, `2`=combat, `3`=LS, `4`=DS, `5`=Undivided).
pub const GLOBAL_DISTURB_605DAN: &str = "PR_DISTURB_605DAN";
/// Disturbance #3: Nar Shaddaa Landing Pad (`301nar`, Dromund Kaas revelation).
pub const GLOBAL_DISTURB_301NAR: &str = "PR_DISTURB_301NAR";
/// Disturbance #4: Dxun Jungle Clearing (`401dxn`, Emperor's Mind-Flay & War From Within).
pub const GLOBAL_DISTURB_401DXN: &str = "PR_DISTURB_401DXN";
/// Disturbance #5: Korriban Valley of the Dark Lords (`701kor`, Revan's Return -- LS/DS reactive).
pub const GLOBAL_DISTURB_701KOR: &str = "PR_DISTURB_701KOR";
/// Set to `1` once Darth Traya is defeated in `904mal` (unlocks Post-Kreia Emperor manifestation).
pub const GLOBAL_KREIA_DEFEATED: &str = "PR_KREIA_DEFEATED";
/// Post-Kreia True Sith Emperor climax state:
/// - `0`: dormant
/// - `1`: climactic battle active on the Trayus Core dais (`904mal`)
/// - `2`: Emperor's Voice shattered in combat (`+2000 XP`), awaiting LS/DS/Undivided resolution
/// - `3`: Light Side Resolution (`+25 LS`, `+1000 XP`)
/// - `4`: Dark Side Resolution (`+25 DS`, `+1000 XP`)
/// - `5`: Undivided Resolution (`+3 PR_UNDIVIDED_PTS`, `+1000 XP`)
pub const GLOBAL_EMPEROR_STATE: &str = "PR_EMPEROR_STATE";

/// Canonical KOTOR II prologue Revan alignment global (`0` = Light Side, `1` = Dark Side).
pub const VANILLA_REVAN_ALIGN: &str = "101PER_Revan_End";

pub const DIST_RESOLVED_COMBAT: u8 = 2;
pub const DIST_RESOLVED_LS: u8 = 3;
pub const DIST_RESOLVED_DS: u8 = 4;
pub const DIST_RESOLVED_UNDIVIDED: u8 = 5;

pub const EMP_DORMANT: u8 = 0;
pub const EMP_IN_BATTLE: u8 = 1;
pub const EMP_SHATTERED: u8 = 2;
pub const EMP_DONE_LS: u8 = 3;
pub const EMP_DONE_DS: u8 = 4;
pub const EMP_DONE_UNDIVIDED: u8 = 5;

/// Engine-portable Phase C progression, nexus-blessing, and endgame-interception core
/// (Entry #107: zero KOTOR II `Runner`/`Server`/`ObjectId` coupling).
pub mod core {
    use super::{
        ALIGN_DARK, ALIGN_LIGHT, DIST_RESOLVED_COMBAT, DIST_RESOLVED_DS, DIST_RESOLVED_LS,
        DIST_RESOLVED_UNDIVIDED, EMP_DONE_DS, EMP_DONE_LS, EMP_DONE_UNDIVIDED,
        STATE_COMBAT_DEFEATED, TOTAL_DISTURBANCES,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NarNexusBonus {
        pub extra_align_const: Option<i32>,
        pub extra_align_amount: i32,
        pub str_delta: i32,
        pub cha_delta: i32,
        pub wis_delta: i32,
        pub con_delta: i32,
        pub max_fp_delta: u16,
    }

    pub const fn nar_nexus_bonus(code: u8) -> Option<NarNexusBonus> {
        match code {
            DIST_RESOLVED_DS => Some(NarNexusBonus {
                extra_align_const: Some(ALIGN_DARK),
                extra_align_amount: 10,
                str_delta: 1,
                cha_delta: 1,
                wis_delta: 0,
                con_delta: 0,
                max_fp_delta: 20,
            }),
            DIST_RESOLVED_LS => Some(NarNexusBonus {
                extra_align_const: Some(ALIGN_LIGHT),
                extra_align_amount: 10,
                str_delta: 0,
                cha_delta: 0,
                wis_delta: 2,
                con_delta: 0,
                max_fp_delta: 20,
            }),
            DIST_RESOLVED_UNDIVIDED => Some(NarNexusBonus {
                extra_align_const: None,
                extra_align_amount: 0,
                str_delta: 0,
                cha_delta: 0,
                wis_delta: 1,
                con_delta: 1,
                max_fp_delta: 15,
            }),
            _ => None,
        }
    }

    /// Computes `(closed_count, all_closed)` across all 5 Disturbances monotonically.
    pub const fn disturbance_progress(
        peragus_state: u8,
        dan: u8,
        nar: u8,
        dxn: u8,
        kor: u8,
        prev_count: u8,
    ) -> (u8, bool) {
        let closed = (peragus_state >= STATE_COMBAT_DEFEATED) as u8
            + (dan >= DIST_RESOLVED_COMBAT) as u8
            + (nar >= DIST_RESOLVED_COMBAT) as u8
            + (dxn >= DIST_RESOLVED_COMBAT) as u8
            + (kor >= DIST_RESOLVED_COMBAT) as u8;
        let max_prev = if closed > prev_count { closed } else { prev_count };
        let count = if max_prev > TOTAL_DISTURBANCES {
            TOTAL_DISTURBANCES
        } else {
            max_prev
        };
        (count, count >= TOTAL_DISTURBANCES)
    }

    pub const fn should_intercept_endgame_core(disturb_all: u8, emperor_state: u8) -> bool {
        disturb_all >= 1 && emperor_state < EMP_DONE_LS
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EmperorOutcomeSpec {
        pub next_state: u8,
        pub xp: i32,
        pub align_const: Option<i32>,
        pub align_amount: i32,
        pub undivided_delta: u8,
    }

    pub const fn emperor_outcome_spec(target_state: u8) -> Option<EmperorOutcomeSpec> {
        match target_state {
            EMP_DONE_LS => Some(EmperorOutcomeSpec {
                next_state: EMP_DONE_LS,
                xp: 1000,
                align_const: Some(ALIGN_LIGHT),
                align_amount: 25,
                undivided_delta: 0,
            }),
            EMP_DONE_DS => Some(EmperorOutcomeSpec {
                next_state: EMP_DONE_DS,
                xp: 1000,
                align_const: Some(ALIGN_DARK),
                align_amount: 25,
                undivided_delta: 0,
            }),
            EMP_DONE_UNDIVIDED => Some(EmperorOutcomeSpec {
                next_state: EMP_DONE_UNDIVIDED,
                xp: 1000,
                align_const: None,
                align_amount: 0,
                undivided_delta: 3,
            }),
            _ => None,
        }
    }
}

// --- Templates, Tags & Dialogues (all <= 16 ASCII bytes) --------------------------------------------

pub const DLG_TACT_HOLO: &str = "pr_tact_holo";
pub const TPL_TACT_HOLO: &str = "pr_tact_holo";
pub const TAG_TACT_HOLO: &[u8] = b"pr_tact_holo";

pub const TPL_DIST_RIFT: &str = "pr_dist_rift";
pub const TAG_RIFT_DAN: &[u8] = b"pr_rift_dan";
pub const TAG_RIFT_NAR: &[u8] = b"pr_rift_nar";
pub const TAG_RIFT_DXN: &[u8] = b"pr_rift_dxn";
pub const TAG_RIFT_KOR: &[u8] = b"pr_rift_kor";

pub const DLG_RIFT_DAN: &str = "pr_rift_dan";
pub const DLG_RIFT_NAR: &str = "pr_rift_nar";
pub const DLG_RIFT_DXN: &str = "pr_rift_dxn";
pub const DLG_RIFT_KOR: &str = "pr_rift_kor";

pub const TAG_GUARD_DAN: &[u8] = b"pr_dist_dan_g";
pub const TAG_GUARD_NAR: &[u8] = b"pr_dist_nar_g";
pub const TAG_GUARD_DXN: &[u8] = b"pr_dist_dxn_g";
pub const TAG_GUARD_KOR: &[u8] = b"pr_dist_kor_g";

pub const DLG_GUARD_DAN: &str = "pr_dist_dan_g";
pub const DLG_GUARD_NAR: &str = "pr_dist_nar_g";
pub const DLG_GUARD_DXN: &str = "pr_dist_dxn_g";
pub const DLG_GUARD_KOR: &str = "pr_dist_kor_g";

pub const TPL_EMP_THRONE: &str = "pr_emp_throne";
pub const TAG_EMP_THRONE: &[u8] = b"pr_emp_throne";
pub const DLG_EMP_THRONE: &str = "pr_emp_throne";

pub const TAG_EMP_BOSS: &[u8] = b"pr_emp_boss";
pub const DLG_EMP_BOSS: &str = "pr_emp_boss";

// --- Custom Object & Dialogue Script Names (<= 16 ASCII bytes) --------------------------------------

const S_OBJ_TACT_USE: &str = "pr_tact_use";
const S_OBJ_RIFT_DAN: &str = "pr_rft_dan_u";
const S_OBJ_RIFT_NAR: &str = "pr_rft_nar_u";
const S_OBJ_RIFT_DXN: &str = "pr_rft_dxn_u";
const S_OBJ_RIFT_KOR: &str = "pr_rft_kor_u";
const S_OBJ_EMP_THR: &str = "pr_emp_thr_u";

const S_INT_IS_DONE: &str = "pr_int_is_dn";
const S_INT_CHK_12: &str = "pr_int_chk12";
const S_INT_UNLOCK: &str = "pr_int_unlk";
const S_DIST_ALL_RDY: &str = "pr_dst_allr";
const S_KREIA_DONE_C: &str = "pr_kr_done_c";
const S_GOTO_904MAL: &str = "pr_go_904mal";

const S_DAN_DONE: &str = "pr_dan_is_dn";
const S_DAN_LS: &str = "pr_dan_res_l";
const S_DAN_DS: &str = "pr_dan_res_d";
const S_DAN_UND: &str = "pr_dan_res_u";
const S_DAN_FIGHT: &str = "pr_dan_fight";

const S_NAR_DONE: &str = "pr_nar_is_dn";
const S_NAR_LS: &str = "pr_nar_res_l";
const S_NAR_DS: &str = "pr_nar_res_d";
const S_NAR_UND: &str = "pr_nar_res_u";
const S_NAR_FIGHT: &str = "pr_nar_fight";

const S_DXN_DONE: &str = "pr_dxn_is_dn";
const S_DXN_LS: &str = "pr_dxn_res_l";
const S_DXN_DS: &str = "pr_dxn_res_d";
const S_DXN_UND: &str = "pr_dxn_res_u";
const S_DXN_FIGHT: &str = "pr_dxn_fight";

const S_KOR_DONE: &str = "pr_kor_is_dn";
const S_KOR_REV_DS: &str = "pr_kor_rv_ds";
const S_KOR_LS: &str = "pr_kor_res_l";
const S_KOR_DS: &str = "pr_kor_res_d";
const S_KOR_UND: &str = "pr_kor_res_u";
const S_KOR_FIGHT: &str = "pr_kor_fight";

const S_EMP_IS_SHAT: &str = "pr_emp_shat";
const S_EMP_IS_DONE: &str = "pr_emp_done";
const S_EMP_IS_LS: &str = "pr_emp_is_ls";
const S_EMP_IS_DS: &str = "pr_emp_is_ds";
const S_EMP_REV_DS: &str = "pr_emp_rv_ds";
const S_EMP_FIGHT: &str = "pr_emp_fight";
const S_EMP_RES_LS: &str = "pr_emp_res_l";
const S_EMP_RES_DS: &str = "pr_emp_res_d";
const S_EMP_RES_UND: &str = "pr_emp_res_u";
const S_EMP_TO_EBO: &str = "pr_emp_toebo";
const S_EMP_ENDGAME: &str = "pr_emp_endgm";

/// Exported HoloNet Finale Bulletin conditional (`PR_EMPEROR_STATE >= 2`).
pub const S_HN_EMP_FIN: &str = "pr_hn_emp_ok";

// --- Verified Appearances, Factions & Walkmesh Heights ----------------------------------------------

const PLC_APP_COMP_PANEL: u32 = 23;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const FACTION_HOSTILE_1: u32 = 1;

// Vanilla KOTOR II appearance.2da rows (all verified via `redemption-cli 2da appearance`).
const APP_DARTH_MALAK: u16 = 21;       // Unique_Darth_Malak (modeltype=F)
const APP_DARTH_REVAN: u16 = 22;       // Unique_Darth_Revan (modeltype=F)
const APP_DARK_JEDI_M1: u16 = 379;     // Dark_Jedi_Master_01 (modeltype=F)
const APP_SITH_EMPEROR: u16 = 562;     // Dark_Jedi_Hi_Male_01 (imposing dark-robed Sith Master!)
const APP_SITH_ASSASSIN: u16 = 459;    // Sith_Assassin_01 (modeltype=B, head=1!)

const DAN_RIFT_Z: f32 = 1.8691;
const DAN_GUARD_Z: f32 = 1.4983;
const NAR_RIFT_Z: f32 = 9.6657;
const DXN_RIFT_Z: f32 = 42.2213;
const DXN_GUARD_Z: f32 = 42.5000;
const KOR_RIFT_Z: f32 = 1.4031;
const MAL_THRONE_Z: f32 = 1.9477;
const MAL_BOSS_Z: f32 = 2.2575;

pub fn is_phase_c_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "106per" | "003ebo" | "605dan" | "301nar" | "401dxn" | "701kor" | "904mal"
    )
}

pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    match module.to_ascii_lowercase().as_str() {
        "605dan" => vec![PhaseALight {
            position: [168.0, 70.0, DAN_RIFT_Z + 2.2],
            colour: [0.76, 0.28, 1.0],
            radius: 9.5,
        }],
        "301nar" => vec![PhaseALight {
            position: [14.0, -25.0, NAR_RIFT_Z + 2.2],
            colour: [0.76, 0.26, 1.0],
            radius: 9.5,
        }],
        "401dxn" => vec![PhaseALight {
            position: [-102.0, -133.0, DXN_RIFT_Z + 2.2],
            colour: [0.84, 0.22, 0.96],
            radius: 10.0,
        }],
        "701kor" => vec![PhaseALight {
            position: [71.2, 215.5, KOR_RIFT_Z + 2.3],
            colour: [0.92, 0.22, 0.56],
            radius: 10.5,
        }],
        "904mal" => vec![
            PhaseALight {
                position: [0.0, 5.2, MAL_THRONE_Z + 3.4],
                colour: [0.82, 0.22, 1.0],
                radius: 14.0,
            },
            PhaseALight {
                position: [0.0, 1.5, MAL_BOSS_Z + 2.4],
                colour: [1.0, 0.24, 0.34],
                radius: 11.0,
            },
        ],
        _ => Vec::new(),
    }
}

// --- Globals & Reward Helpers -----------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    crate::disturbances::ensure_globals(runner);
    for g in [
        GLOBAL_INT_COMBAT,
        GLOBAL_DISTURB_605DAN,
        GLOBAL_DISTURB_301NAR,
        GLOBAL_DISTURB_401DXN,
        GLOBAL_DISTURB_701KOR,
        GLOBAL_KREIA_DEFEATED,
        GLOBAL_EMPEROR_STATE,
        GLOBAL_UNDIVIDED_PTS,
    ] {
        ensure_number_global(runner, g);
    }
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Returns `true` once the Mandalorian Wars Tactical Savant (`PR_INT_COMBAT`) plot beat is unlocked.
pub fn is_int_combat_unlocked(runner: &Runner) -> bool {
    get_global(runner, GLOBAL_INT_COMBAT) > 0
}

/// Reads KOTOR II's canonical Revan alignment (`101PER_Revan_End`: `0` = Light Side, `1` = Dark Side).
pub fn is_revan_dark_side(runner: &Runner) -> bool {
    get_global(runner, VANILLA_REVAN_ALIGN) >= 1
}

/// Recomputes `PR_DISTURB_COUNT` (`0..=5`) across all 5 Disturbances and sets `PR_DISTURB_ALL = 1`
/// once all 5 Disturbances are closed (`106per`, `605dan`, `301nar`, `401dxn`, `701kor`).
pub fn sync_disturbance_totals(runner: &mut Runner) -> u8 {
    ensure_globals(runner);
    let (count, all_closed) = core::disturbance_progress(
        get_global(runner, GLOBAL_DISTURB_106PER),
        get_global(runner, GLOBAL_DISTURB_605DAN),
        get_global(runner, GLOBAL_DISTURB_301NAR),
        get_global(runner, GLOBAL_DISTURB_401DXN),
        get_global(runner, GLOBAL_DISTURB_701KOR),
        get_global(runner, GLOBAL_DISTURB_COUNT),
    );
    set_global(runner, GLOBAL_DISTURB_COUNT, count);
    if all_closed {
        set_global(runner, GLOBAL_DISTURB_ALL, 1);
    }
    count
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let saved = runner.server.party.controlled;
    if saved.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
    runner.server.party.controlled = saved;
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

fn shift_alignment(runner: &mut Runner, owner: u32, align_const: i32, amount: i32) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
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

fn add_undivided(runner: &mut Runner, delta: u8) {
    crate::disturbances::award_undivided_alignment(runner, delta);
}

fn grant_ability_delta(runner: &mut Runner, target: u32, nw_attr: usize, delta: i32) {
    // NWScript ABILITY_* order (STR=0, DEX=1, CON=2, INT=3, WIS=4, CHA=5)
    // maps to tsl-world `stats.abilities` order (Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5).
    const ABILITY_MAP: [usize; 6] = [0, 1, 4, 2, 3, 5];
    let Some(&slot) = ABILITY_MAP.get(nw_attr) else {
        return;
    };
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
    {
        let cur = i32::from(c.data.stats.abilities[slot]);
        let next = cur.saturating_add(delta).clamp(1, 255) as u8;
        c.data.stats.abilities[slot] = next;
        c.data.stats.rules.ability_modifiers[nw_attr] =
            (i32::from(next) - 10).div_euclid(2) as i8;
    }
}

fn grant_bonus_force_points(runner: &mut Runner, target: u32, bonus_fp: u16) {
    if bonus_fp == 0 {
        return;
    }
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
    {
        c.data.bonus_force_points = c.data.bonus_force_points.saturating_add(u32::from(bonus_fp));
        c.data.stats.rules.current_force_points = c
            .data
            .stats
            .rules
            .current_force_points
            .saturating_add(bonus_fp as i16);
    }
}

/// Applies the one-time Dxun Freedon Nadd Tomb-style Force Nexus trial blessing on Nar Shaddaa's
/// Dromund Kaas rift (`301nar`):
/// - **Bask in the Dark Side (`DIST_RESOLVED_DS`):** extra +10 Dark Side shift (+20 total),
///   `+1 STR`, `+1 CHA`, and `+20` permanent bonus Force Points.
/// - **Rise Above It (`DIST_RESOLVED_LS`):** extra +10 Light Side shift (+20 total),
///   `+2 WIS`, and `+20` permanent bonus Force Points.
/// - **Undivided (`DIST_RESOLVED_UNDIVIDED`):** `+1 WIS`, `+1 CON`, and `+15` bonus Force Points.
fn apply_nar_nexus_trial_reward(runner: &mut Runner, owner: u32, code: u8) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let Some(bonus) = core::nar_nexus_bonus(code) else {
        return;
    };
    if let Some(align_const) = bonus.extra_align_const {
        shift_alignment(runner, owner, align_const, bonus.extra_align_amount);
    }
    if bonus.str_delta != 0 {
        grant_ability_delta(runner, exile, 0, bonus.str_delta);
    }
    if bonus.con_delta != 0 {
        grant_ability_delta(runner, exile, 2, bonus.con_delta);
    }
    if bonus.wis_delta != 0 {
        grant_ability_delta(runner, exile, 4, bonus.wis_delta);
    }
    if bonus.cha_delta != 0 {
        grant_ability_delta(runner, exile, 5, bonus.cha_delta);
    }
    grant_bonus_force_points(runner, exile, bonus.max_fp_delta);
    println!(
        "phase_c: Dromund Kaas Force Nexus (code={code}): +{} STR, +{} CON, +{} WIS, +{} CHA, +{} Max FP",
        bonus.str_delta, bonus.con_delta, bonus.wis_delta, bonus.cha_delta, bonus.max_fp_delta
    );
}

fn set_creature_faction(runner: &mut Runner, id: u32, faction: u32) {
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        c.data.stats.faction = faction;
    }
}

fn pacify_guardian(runner: &mut Runner, tag: &[u8]) {
    if let Some(id) = find_creature_by_tag(runner, tag) {
        set_creature_faction(runner, id, FACTION_STANDARD_NEUTRAL);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(id)))
        {
            c.data.object.plot = 1;
        }
    }
}

fn provoke_guardian(runner: &mut Runner, tag: &[u8]) {
    if let Some(id) = find_creature_by_tag(runner, tag) {
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(id)))
        {
            c.data.object.plot = 0;
            c.data.stats.faction = FACTION_HOSTILE_1;
        }
        let _ = runner.engine_call(
            "ChangeToStandardFaction",
            &[Value::Object(id), Value::Int(FACTION_HOSTILE_1 as i32)],
            id,
        );
        runner.server.ai.set_level(id, 4);
    }
}

/// Idempotently resolves one of the 4 planetary Revan/Malak Disturbances, increments
/// `PR_DISTURB_COUNT` (setting `PR_DISTURB_ALL = 1` at 5/5), awards `+1000 XP`, and applies any
/// Light / Dark / Undivided shift.
pub fn resolve_planetary_disturbance(
    runner: &mut Runner,
    global_name: &str,
    guardian_tag: &[u8],
    code: u8,
    owner: u32,
) -> bool {
    ensure_globals(runner);
    if get_global(runner, global_name) >= DIST_RESOLVED_COMBAT {
        return false;
    }
    set_global(runner, global_name, code);
    let total = sync_disturbance_totals(runner);
    award_xp(runner, owner, 1000);
    match code {
        DIST_RESOLVED_LS => shift_alignment(runner, owner, ALIGN_LIGHT, 10),
        DIST_RESOLVED_DS => shift_alignment(runner, owner, ALIGN_DARK, 10),
        DIST_RESOLVED_UNDIVIDED => add_undivided(runner, 1),
        _ => {}
    }
    if code != DIST_RESOLVED_COMBAT {
        pacify_guardian(runner, guardian_tag);
    }
    println!(
        "phase_c: Disturbance {global_name} resolved (code={code}) -> {total}/{TOTAL_DISTURBANCES} Disturbances closed"
    );
    true
}

// --- Post-Kreia True Sith Emperor Interception & Combat Defeat Hooks --------------------------------

fn should_intercept_endgame(runner: &Runner) -> bool {
    core::should_intercept_endgame_core(
        get_global(runner, GLOBAL_DISTURB_ALL),
        get_global(runner, GLOBAL_EMPEROR_STATE),
    )
}

fn apply_emperor_resolution(runner: &mut Runner, owner: u32, target_state: u8) {
    ensure_globals(runner);
    if get_global(runner, GLOBAL_EMPEROR_STATE) >= EMP_DONE_LS {
        return;
    }
    let Some(spec) = core::emperor_outcome_spec(target_state) else {
        return;
    };
    set_global(runner, GLOBAL_EMPEROR_STATE, spec.next_state);
    if let Some(align_const) = spec.align_const {
        shift_alignment(runner, owner, align_const, spec.align_amount);
    }
    if spec.undivided_delta > 0 {
        add_undivided(runner, spec.undivided_delta);
    }
    award_xp(runner, owner, spec.xp);
    pacify_guardian(runner, TAG_EMP_BOSS);
    println!("phase_c: True Sith Emperor resolved -> PR_EMPEROR_STATE = {}", spec.next_state);
}

fn trigger_post_kreia_emperor(runner: &mut Runner, _owner: u32) {
    ensure_globals(runner);
    set_global(runner, GLOBAL_KREIA_DEFEATED, 1);
    register_dialogues(runner);
    spawn_emperor_climax(runner);
    println!("phase_c: Darth Traya defeated with all 5 Disturbances closed -> True Sith Emperor manifests in Trayus Core!");
    let target = find_creature_by_tag(runner, TAG_EMP_BOSS)
        .map(|id| (id, DLG_EMP_BOSS))
        .or_else(|| find_placeable_by_tag(runner, TAG_EMP_THRONE).map(|id| (id, DLG_EMP_THRONE)));
    if let Some((who, dlg)) = target {
        if runner.server.dialogue.gui_state != 0 {
            // Kreia's ending dialogue still holds gui_state == 1; defer until it closes so
            // ActionStartConversation isn't dropped with Started::DialogState.
            runner.server.pending_emperor_dlg = Some((who, dlg.to_string()));
        } else {
            start_conversation(runner, who, dlg);
        }
    }
}

/// Fires the deferred Post-Kreia True Sith Emperor conversation once Kreia's dialogue closes.
pub fn poll_pending_emperor_dlg(runner: &mut Runner) {
    if runner.server.dialogue.gui_state != 0 {
        return;
    }
    if let Some((who, dlg)) = runner.server.pending_emperor_dlg.take() {
        // Ensure any ending fade-out left by Kreia's dialogue clears so the Void-Throne is visible.
        runner.server.cutscene.fade.alpha = 0.0;
        runner.server.cutscene.fade_until_script = false;
        runner.server.cutscene.script_fade_out = false;
        register_dialogues(runner);
        start_conversation(runner, who, &dlg);
    }
}

/// Intercepts the Emperor's defeat in BOTH Classic (`combat::died`) and Redeemed Action Combat
/// (`PlayUi::kill_sim_creature`): instead of a silent corpse, his manifested Voice fractures at
/// 1 HP (`PR_EMPEROR_STATE = 2`), neutralizes, awards `+2000 XP`, and launches the climactic
/// Light / Dark / Undivided resolution dialogue!
///
/// Also resolves the 4 planetary Disturbance Echo Guardians when defeated in combat.
/// Returns `true` when the creature's death was intercepted (yielded at 1 HP -- skip `EffectDeath`).
pub fn try_handle_boss_defeat(runner: &mut Runner, id: u32) -> bool {
    let Some(tag) = runner.creature_of(id).map(|c| c.data.object.tag.clone()) else {
        return false;
    };
    if tag.eq_ignore_ascii_case(TAG_EMP_BOSS) {
        ensure_globals(runner);
        if get_global(runner, GLOBAL_EMPEROR_STATE) < EMP_SHATTERED {
            set_global(runner, GLOBAL_EMPEROR_STATE, EMP_SHATTERED);
            award_xp(runner, id, 2000);
            println!("phase_c: Voice of the True Sith Emperor shattered -> PR_EMPEROR_STATE = 2 (+2000 XP)");
        }
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(id)))
        {
            c.data.object.current_hp = 1;
            c.data.current_hit_points_read = 1;
            c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
            c.data.object.plot = 1;
        }
        register_dialogues(runner);
        runner.clear_all_actions(id, true);
        if let Some(exile) = crate::disturbances::exile_pc(runner) {
            runner.clear_all_actions(exile, true);
        }
        start_conversation(runner, id, DLG_EMP_BOSS);
        return true;
    }

    // Planetary Disturbance Echo Guardians die normally, immediately sealing their Disturbance.
    let dist = if tag.eq_ignore_ascii_case(TAG_GUARD_DAN) {
        Some((GLOBAL_DISTURB_605DAN, TAG_GUARD_DAN))
    } else if tag.eq_ignore_ascii_case(TAG_GUARD_NAR) {
        Some((GLOBAL_DISTURB_301NAR, TAG_GUARD_NAR))
    } else if tag.eq_ignore_ascii_case(TAG_GUARD_DXN) {
        Some((GLOBAL_DISTURB_401DXN, TAG_GUARD_DXN))
    } else if tag.eq_ignore_ascii_case(TAG_GUARD_KOR) {
        Some((GLOBAL_DISTURB_701KOR, TAG_GUARD_KOR))
    } else {
        None
    };
    if let Some((gname, gtag)) = dist {
        resolve_planetary_disturbance(runner, gname, gtag, DIST_RESOLVED_COMBAT, id);
    }
    false
}

fn start_conversation(runner: &mut Runner, self_object: u32, dlg_resref: &str) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(self_object, "ActionStartConversation", &args, None);
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name == "a_end_game" && should_intercept_endgame(runner) {
        trigger_post_kreia_emperor(runner, self_object);
        return true;
    }
    let dlg = match name {
        S_OBJ_TACT_USE => DLG_TACT_HOLO,
        S_OBJ_RIFT_DAN => DLG_RIFT_DAN,
        S_OBJ_RIFT_NAR => DLG_RIFT_NAR,
        S_OBJ_RIFT_DXN => DLG_RIFT_DXN,
        S_OBJ_RIFT_KOR => DLG_RIFT_KOR,
        S_OBJ_EMP_THR => DLG_EMP_THRONE,
        _ => return false,
    };
    register_dialogues(runner);
    start_conversation(runner, self_object, dlg);
    true
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // Intercept vanilla Trayus Core `a_end_game` when all 5 Disturbances are closed!
        "a_end_game" if should_intercept_endgame(runner) => {
            trigger_post_kreia_emperor(runner, owner);
            Some(None)
        }
        // Tactical Savant (INT-to-Combat) & Ebon Hawk Disturbance Tracker
        S_INT_IS_DONE => Some(Some(i32::from(is_int_combat_unlocked(runner)))),
        S_INT_CHK_12 => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let int_score = speaker
                .and_then(|id| runner.creature_of(id))
                .map_or(10, |c| c.data.stats.abilities[2]);
            Some(Some(i32::from(int_score >= 12)))
        }
        S_INT_UNLOCK => {
            ensure_globals(runner);
            if !is_int_combat_unlocked(runner) {
                set_global(runner, GLOBAL_INT_COMBAT, 1);
                award_xp(runner, owner, 500);
                println!("phase_c: Tactical Savant (PR_INT_COMBAT=1) unlocked! (+INT mod to Attack, Damage & AC)");
            }
            Some(None)
        }
        S_DIST_ALL_RDY => {
            let _ = sync_disturbance_totals(runner);
            Some(Some(i32::from(get_global(runner, GLOBAL_DISTURB_ALL) >= 1)))
        }
        S_KREIA_DONE_C => Some(Some(i32::from(get_global(runner, GLOBAL_KREIA_DEFEATED) >= 1))),
        S_GOTO_904MAL => {
            let _ = runner.engine_call(
                "StartNewModule",
                &[
                    Value::String("904mal".to_string()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                ],
                owner,
            );
            Some(None)
        }

        // Disturbance #2: Dantooine (`605dan`)
        S_DAN_DONE => Some(Some(i32::from(
            get_global(runner, GLOBAL_DISTURB_605DAN) >= DIST_RESOLVED_COMBAT,
        ))),
        S_DAN_LS => {
            resolve_planetary_disturbance(runner, GLOBAL_DISTURB_605DAN, TAG_GUARD_DAN, DIST_RESOLVED_LS, owner);
            Some(None)
        }
        S_DAN_DS => {
            resolve_planetary_disturbance(runner, GLOBAL_DISTURB_605DAN, TAG_GUARD_DAN, DIST_RESOLVED_DS, owner);
            Some(None)
        }
        S_DAN_UND => {
            resolve_planetary_disturbance(
                runner,
                GLOBAL_DISTURB_605DAN,
                TAG_GUARD_DAN,
                DIST_RESOLVED_UNDIVIDED,
                owner,
            );
            Some(None)
        }
        S_DAN_FIGHT => {
            provoke_guardian(runner, TAG_GUARD_DAN);
            Some(None)
        }

        // Disturbance #3: Nar Shaddaa (`301nar`) -- Dromund Kaas Lore & Force Nexus Trial
        S_NAR_DONE => Some(Some(i32::from(
            get_global(runner, GLOBAL_DISTURB_301NAR) >= DIST_RESOLVED_COMBAT,
        ))),
        S_NAR_LS => {
            if resolve_planetary_disturbance(
                runner,
                GLOBAL_DISTURB_301NAR,
                TAG_GUARD_NAR,
                DIST_RESOLVED_LS,
                owner,
            ) {
                apply_nar_nexus_trial_reward(runner, owner, DIST_RESOLVED_LS);
            }
            Some(None)
        }
        S_NAR_DS => {
            if resolve_planetary_disturbance(
                runner,
                GLOBAL_DISTURB_301NAR,
                TAG_GUARD_NAR,
                DIST_RESOLVED_DS,
                owner,
            ) {
                apply_nar_nexus_trial_reward(runner, owner, DIST_RESOLVED_DS);
            }
            Some(None)
        }
        S_NAR_UND => {
            if resolve_planetary_disturbance(
                runner,
                GLOBAL_DISTURB_301NAR,
                TAG_GUARD_NAR,
                DIST_RESOLVED_UNDIVIDED,
                owner,
            ) {
                apply_nar_nexus_trial_reward(runner, owner, DIST_RESOLVED_UNDIVIDED);
            }
            Some(None)
        }
        S_NAR_FIGHT => {
            provoke_guardian(runner, TAG_GUARD_NAR);
            Some(None)
        }

        // Disturbance #4: Dxun (`401dxn`)
        S_DXN_DONE => Some(Some(i32::from(
            get_global(runner, GLOBAL_DISTURB_401DXN) >= DIST_RESOLVED_COMBAT,
        ))),
        S_DXN_LS => {
            resolve_planetary_disturbance(runner, GLOBAL_DISTURB_401DXN, TAG_GUARD_DXN, DIST_RESOLVED_LS, owner);
            Some(None)
        }
        S_DXN_DS => {
            resolve_planetary_disturbance(runner, GLOBAL_DISTURB_401DXN, TAG_GUARD_DXN, DIST_RESOLVED_DS, owner);
            Some(None)
        }
        S_DXN_UND => {
            resolve_planetary_disturbance(
                runner,
                GLOBAL_DISTURB_401DXN,
                TAG_GUARD_DXN,
                DIST_RESOLVED_UNDIVIDED,
                owner,
            );
            Some(None)
        }
        S_DXN_FIGHT => {
            provoke_guardian(runner, TAG_GUARD_DXN);
            Some(None)
        }

        // Disturbance #5: Korriban (`701kor` -- reacts dynamically to `101PER_Revan_End`!)
        S_KOR_DONE => Some(Some(i32::from(
            get_global(runner, GLOBAL_DISTURB_701KOR) >= DIST_RESOLVED_COMBAT,
        ))),
        S_KOR_REV_DS | S_EMP_REV_DS => Some(Some(i32::from(is_revan_dark_side(runner)))),
        S_KOR_LS => {
            resolve_planetary_disturbance(runner, GLOBAL_DISTURB_701KOR, TAG_GUARD_KOR, DIST_RESOLVED_LS, owner);
            Some(None)
        }
        S_KOR_DS => {
            resolve_planetary_disturbance(runner, GLOBAL_DISTURB_701KOR, TAG_GUARD_KOR, DIST_RESOLVED_DS, owner);
            Some(None)
        }
        S_KOR_UND => {
            resolve_planetary_disturbance(
                runner,
                GLOBAL_DISTURB_701KOR,
                TAG_GUARD_KOR,
                DIST_RESOLVED_UNDIVIDED,
                owner,
            );
            Some(None)
        }
        S_KOR_FIGHT => {
            provoke_guardian(runner, TAG_GUARD_KOR);
            Some(None)
        }

        // Post-Kreia True Sith Emperor (`904mal`)
        S_EMP_IS_SHAT => Some(Some(i32::from(
            get_global(runner, GLOBAL_EMPEROR_STATE) == EMP_SHATTERED,
        ))),
        S_EMP_IS_DONE => Some(Some(i32::from(
            get_global(runner, GLOBAL_EMPEROR_STATE) >= EMP_DONE_LS,
        ))),
        S_EMP_FIGHT => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_EMPEROR_STATE) < EMP_IN_BATTLE {
                set_global(runner, GLOBAL_EMPEROR_STATE, EMP_IN_BATTLE);
            }
            provoke_guardian(runner, TAG_EMP_BOSS);
            Some(None)
        }
        S_EMP_RES_LS => {
            apply_emperor_resolution(runner, owner, EMP_DONE_LS);
            Some(None)
        }
        S_EMP_RES_DS => {
            apply_emperor_resolution(runner, owner, EMP_DONE_DS);
            Some(None)
        }
        S_EMP_RES_UND => {
            apply_emperor_resolution(runner, owner, EMP_DONE_UNDIVIDED);
            Some(None)
        }
        S_EMP_TO_EBO => {
            let _ = runner.engine_call(
                "StartNewModule",
                &[
                    Value::String("003ebo".to_string()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                ],
                owner,
            );
            Some(None)
        }
        S_EMP_ENDGAME => {
            let _ = runner.engine_call("EndGame", &[Value::Int(0)], owner);
            Some(None)
        }
        S_HN_EMP_FIN => Some(Some(i32::from(
            get_global(runner, GLOBAL_EMPEROR_STATE) >= EMP_SHATTERED,
        ))),
        S_EMP_IS_LS => Some(Some(i32::from(
            get_global(runner, GLOBAL_EMPEROR_STATE) == EMP_DONE_LS,
        ))),
        S_EMP_IS_DS => Some(Some(i32::from(
            get_global(runner, GLOBAL_EMPEROR_STATE) == EMP_DONE_DS,
        ))),
        _ => None,
    }
}

// --- Entity Spawners --------------------------------------------------------------------------------

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_placeable(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    dlg: &str,
    use_script: &str,
    pos: [f32; 3],
    bearing_rad: f32,
) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        if !template.is_empty()
            && let Some(Thing::Placeable(p)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && p.template[0] == 0
        {
            p.template = resref16(template);
        }
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_COMP_PANEL;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object
        .set_orientation([-bearing_rad.sin(), bearing_rad.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = resref16(dlg);
    for slot in &mut p.scripts {
        slot.clear();
    }
    p.scripts[12] = use_script.as_bytes().to_vec();
    runner.server.module.tags.add(&p.object.tag, id.0);
    let s = &mut runner.server;
    if let Some(area) = s.area.as_mut() {
        let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
        area.place_placeable(p, &s.rules, &files);
    }
    (id.0, true)
}

#[allow(clippy::too_many_arguments)]
fn spawn_echo_creature(
    runner: &mut Runner,
    tag: &[u8],
    first_name: &str,
    appearance: u16,
    dlg: &str,
    pos: [f32; 3],
    yaw_rad: f32,
    hp: u32,
    nat_ac: u8,
    abilities: [u8; 6],
    weapon_resref: Option<&str>,
) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([yaw_rad.cos(), yaw_rad.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = hp;
    c.object.current_hp = hp;
    c.current_hit_points_read = hp as i16;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, first_name.as_bytes().to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6;
    c.stats.gender = 0;
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.object.plot = 1;
    c.stats.good_evil = 15;
    c.stats.base_alignment = 15;
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    // Critical engine invariant: modeltype=B NPCs require `stats.head != 0` to attach NORMALHEAD!
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg);
    c.stats.challenge_rating = 0.0f32.to_bits();
    c.multiplier_set = 0;
    c.stats.natural_ac = nat_ac;
    c.stats.abilities = abilities;
    c.stats.rules.ability_modifiers = [
        (((abilities[0] as i16) - 10) / 2) as i8,
        (((abilities[1] as i16) - 10) / 2) as i8,
        (((abilities[2] as i16) - 10) / 2) as i8,
        (((abilities[3] as i16) - 10) / 2) as i8,
        (((abilities[4] as i16) - 10) / 2) as i8,
        (((abilities[5] as i16) - 10) / 2) as i8,
    ];
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = 20;
    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[7] = b"k_hen_dialogue01".to_vec();

    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;

    if let Some(w_res) = weapon_resref {
        let _ = runner.engine_call(
            "CreateItemOnObject",
            &[
                Value::String(w_res.to_string()),
                Value::Object(id.0),
                Value::Int(1),
                Value::Int(0),
            ],
            id.0,
        );
        // Equip directly into right-hand slot `0x10` so all Sith Echoes & the Emperor actually
        // ignite and duel with their lightsabers instead of fighting bare-handed!
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&id))
            && let Some(item) = c.data.inventory.pop()
        {
            c.data.equipment.retain(|(slot, _)| *slot != 0x10);
            c.data.equipment.push((0x10, item));
        }
    }
    (id.0, true)
}

fn spawn_emperor_climax(runner: &mut Runner) -> usize {
    let mut added = 0;
    // Throne mesh faces -Y in glTF/Blender; bearing 0.0 aims the front seat straight South down Trayus Core!
    let (_, a) = spawn_placeable(
        runner,
        TAG_EMP_THRONE,
        TPL_EMP_THRONE,
        "The Nathema Obsidian Void-Throne",
        DLG_EMP_THRONE,
        S_OBJ_EMP_THR,
        [0.0, 5.0, MAL_THRONE_Z],
        0.0,
    );
    added += usize::from(a);

    let (_, b) = spawn_echo_creature(
        runner,
        TAG_EMP_BOSS,
        "Voice of the True Sith Emperor",
        APP_SITH_EMPEROR,
        DLG_EMP_BOSS,
        [0.0, 2.0, MAL_BOSS_Z],
        -FRAC_PI_2,
        950,
        14,
        [20, 18, 22, 18, 22, 24],
        Some("g_w_lghtsbr01"),
    );
    added += usize::from(b);
    added
}

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_TACT_HOLO, build_tactical_holo_dlg());
    d.register_custom_dlg(DLG_RIFT_DAN, build_dan_rift_dlg());
    d.register_custom_dlg(DLG_GUARD_DAN, build_dan_guard_dlg());
    d.register_custom_dlg(DLG_RIFT_NAR, build_nar_rift_dlg());
    d.register_custom_dlg(DLG_GUARD_NAR, build_nar_guard_dlg());
    d.register_custom_dlg(DLG_RIFT_DXN, build_dxn_rift_dlg());
    d.register_custom_dlg(DLG_GUARD_DXN, build_dxn_guard_dlg());
    d.register_custom_dlg(DLG_RIFT_KOR, build_kor_rift_dlg());
    d.register_custom_dlg(DLG_GUARD_KOR, build_kor_guard_dlg());
    d.register_custom_dlg(DLG_EMP_BOSS, build_emperor_boss_dlg());
    d.register_custom_dlg(DLG_EMP_THRONE, build_emperor_throne_dlg());
}

/// Removes legacy Phase C placeables matching any of `tags` or `resrefs` from the active area
/// (used on `106per` so pre-existing saves automatically drop the removed Hangar holoprojector).
fn purge_legacy_placeables(runner: &mut Runner, tags: &[&[u8]], resrefs: &[&str]) -> usize {
    let ids: Vec<ObjectId> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .copied()
                .filter(|&oid| match area.get(oid) {
                    Some(Thing::Placeable(p)) => {
                        let tpl_bytes = p.template.split(|&b| b == 0).next().unwrap_or(&[]);
                        tags.iter().any(|want| p.object.tag.eq_ignore_ascii_case(want))
                            || resrefs.iter().any(|want| tpl_bytes.eq_ignore_ascii_case(want.as_bytes()))
                    }
                    _ => false,
                })
                .collect()
        })
        .unwrap_or_default();
    let count = ids.len();
    if count == 0 {
        return 0;
    }
    if let Some(area) = runner.server.area.as_mut() {
        for oid in &ids {
            area.remove_static_box(*oid);
            area.walkmeshes.remove(oid);
            area.objects.remove(oid);
            area.list.retain(|x| x != oid);
        }
    }
    for oid in ids {
        runner.server.module.tags.remove(oid.0);
        runner.server.ai.remove(oid.0);
        runner.server.states.remove(&oid.0);
        runner.server.dialogue.objects.remove(&oid.0);
    }
    count
}

pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    let _ = crate::phase_d::discover_missions_for_module(runner, &module);
    // Retro-grant Exile's permanent +5 Max FP once on existing saves that already resolved 106per.
    let _ = crate::disturbances::ensure_peragus_retro_fp_grant(runner);
    if !is_phase_c_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0;
    match module.as_str() {
        "106per" | "003ebo" => {
            // Keep both the Peragus Hangar Bay and the Ebon Hawk interior strictly clean of custom
            // terminals: purge any Mandalorian Wars Tactical Holoprojector baked into legacy saves.
            let _ = purge_legacy_placeables(runner, &[TAG_TACT_HOLO], &[TPL_TACT_HOLO]);
        }
        "605dan" => {
            let (_, a) = spawn_placeable(
                runner,
                TAG_RIFT_DAN,
                TPL_DIST_RIFT,
                "Force Disturbance Rift: Dantooine Enclave",
                DLG_RIFT_DAN,
                S_OBJ_RIFT_DAN,
                [168.0, 70.0, DAN_RIFT_Z],
                0.75,
            );
            added += usize::from(a);
            if get_global(runner, GLOBAL_DISTURB_605DAN) < DIST_RESOLVED_COMBAT {
                let (_, b) = spawn_echo_creature(
                    runner,
                    TAG_GUARD_DAN,
                    "Vision of Malak's Ambition",
                    APP_DARTH_MALAK,
                    DLG_GUARD_DAN,
                    [170.0, 76.0, DAN_GUARD_Z],
                    -0.90,
                    460,
                    8,
                    [18, 14, 14, 16, 14, 16],
                    Some("g_w_lghtsbr01"),
                );
                added += usize::from(b);
            }
        }
        "301nar" => {
            // Relocated off the crowded public Landing Pad bridge into the secluded SE Plaza alcove!
            let (_, a) = spawn_placeable(
                runner,
                TAG_RIFT_NAR,
                TPL_DIST_RIFT,
                "Force Disturbance Rift: Dromund Kaas",
                DLG_RIFT_NAR,
                S_OBJ_RIFT_NAR,
                [14.0, -25.0, NAR_RIFT_Z],
                -FRAC_PI_2,
            );
            added += usize::from(a);
            if get_global(runner, GLOBAL_DISTURB_301NAR) < DIST_RESOLVED_COMBAT {
                let (_, b) = spawn_echo_creature(
                    runner,
                    TAG_GUARD_NAR,
                    "Dromund Imperial Shadow",
                    APP_SITH_ASSASSIN,
                    DLG_GUARD_NAR,
                    [18.0, -26.0, NAR_RIFT_Z],
                    PI,
                    520,
                    9,
                    [16, 20, 16, 16, 15, 14],
                    Some("g_w_lghtsbr01"),
                );
                added += usize::from(b);
            }
        }
        "401dxn" => {
            // Relocated 4.5 m clear of `From_506OND` so players returning from Onderon never spawn inside the Rift!
            let (_, a) = spawn_placeable(
                runner,
                TAG_RIFT_DXN,
                TPL_DIST_RIFT,
                "Force Disturbance Rift: Dxun Compulsion",
                DLG_RIFT_DXN,
                S_OBJ_RIFT_DXN,
                [-102.0, -133.0, DXN_RIFT_Z],
                -2.60,
            );
            added += usize::from(a);
            if get_global(runner, GLOBAL_DISTURB_401DXN) < DIST_RESOLVED_COMBAT {
                let (_, b) = spawn_echo_creature(
                    runner,
                    TAG_GUARD_DXN,
                    "Dominated Sith Vanguard",
                    APP_DARK_JEDI_M1,
                    DLG_GUARD_DXN,
                    [-108.0, -135.5, DXN_GUARD_Z],
                    -2.50,
                    580,
                    10,
                    [18, 16, 16, 18, 16, 16],
                    Some("g_w_lghtsbr01"),
                );
                added += usize::from(b);
            }
        }
        "701kor" => {
            let (_, a) = spawn_placeable(
                runner,
                TAG_RIFT_KOR,
                TPL_DIST_RIFT,
                "Force Disturbance Rift: Revan's Turn",
                DLG_RIFT_KOR,
                S_OBJ_RIFT_KOR,
                [71.2, 215.5, 1.4035],
                FRAC_PI_2,
            );
            added += usize::from(a);
            if get_global(runner, GLOBAL_DISTURB_701KOR) < DIST_RESOLVED_COMBAT {
                let (_, b) = spawn_echo_creature(
                    runner,
                    TAG_GUARD_KOR,
                    "Apparition of Darth Revan",
                    APP_DARTH_REVAN,
                    DLG_GUARD_KOR,
                    [69.0, 215.0, KOR_RIFT_Z],
                    1.15,
                    640,
                    11,
                    [18, 18, 20, 18, 18, 18],
                    Some("g_w_lghtsbr01"),
                );
                added += usize::from(b);
            }
        }
        "904mal" => {
            let qa_preview = std::env::var_os("PR_QA_EMPEROR").is_some();
            if get_global(runner, GLOBAL_KREIA_DEFEATED) >= 1 || qa_preview {
                added += spawn_emperor_climax(runner);
            }
        }
        _ => {}
    }
    added
}

// --- Voiced `.dlg` Builders -------------------------------------------------------------------------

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

fn voiced_entry(text: &str, vo_resref: &str, action_script: &str, replies: Vec<Link>) -> Node {
    let has_vo = !vo_resref.is_empty();
    let link_count = replies.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res(action_script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: if has_vo { 2 } else { 0 },
        delay: 0,
        delay_source: 0,
        no_vo: u32::from(!has_vo),
        sound: res(vo_resref),
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: u8::from(has_vo),
        alien_race: 0,
        emotion: 4,
        facial_anim: 0,
        anims: Vec::new(),
        camera: default_camera(),
        links: replies,
        link_count,
        source: 0,
    }
}

fn reply_node(text: &str, action_script: &str, entries: Vec<Link>) -> Node {
    let link_count = entries.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res(action_script),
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

fn wrap_dlg(starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let cycle = angle_cycle(&[0; 16]);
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

/// 1. Mandalorian Wars Tactical Holoprojector (`pr_tact_holo`) -- Tactical Savant INT-to-Combat
///    + Unknown Regions Disturbance Trail Astrogation Monitor!
pub fn build_tactical_holo_dlg() -> Dlg {
    let entries = vec![
        // E0: Already unlocked + optional Unknown Regions Rift tracker (synced 1:1 with `pr_int_done.wav`)
        voiced_entry(
            "Tactical Savant protocol active. The lessons of the Mandalorian Wars endure in your stance, General... and somewhere beyond the Outer Rim, Revan's greater board still waits.",
            "pr_int_done",
            "",
            vec![link(4, S_DIST_ALL_RDY), link(5, S_KREIA_DONE_C), rlink(3)],
        ),
        // E1: Initial discovery (synced 1:1 with `pr_int_intro.wav`)
        voiced_entry(
            "Mandalorian Wars tactical archive online. General... your command telemetry from Malachor Five and Onderon remains unsealed. Every duel you survived was won three moves before the blades ever crossed.",
            "pr_int_intro",
            "",
            vec![rlink(0), link(4, S_DIST_ALL_RDY), rlink(3)],
        ),
        // E2: Memory echo from Malachor V (synced 1:1 with `pr_int_mem.wav`)
        voiced_entry(
            "Study the battle-grid, General. Strength shatters a shield and speed wins a race... but intellect reads the flaw in an opponent's stance before they shift their weight. Remember how Revan taught you to read the whole board.",
            "pr_int_mem",
            "",
            vec![link(1, S_INT_CHK_12), rlink(2), rlink(3)],
        ),
        // E3: INT 12+ Savant breakthrough -> unlocks PR_INT_COMBAT = 1 (synced 1:1 with `pr_int_pass.wav`)
        voiced_entry(
            "Tactical Precognition synchronized. Your mind and blade are one again, General. From this moment on, your Intelligence sharpens every attack roll, amplifies strike precision, and bolsters your defense.",
            "pr_int_pass",
            S_INT_UNLOCK,
            vec![rlink(3)],
        ),
        // E4: Universal meditative reconstruction -> also unlocks PR_INT_COMBAT = 1 (synced 1:1 with `pr_int_drill.wav`)
        voiced_entry(
            "Discipline remembers the patterns of war. Channel your battlefield insight through your stance--your Intelligence now guides your strikes, weapon precision, and defensive reads in every engagement.",
            "pr_int_drill",
            S_INT_UNLOCK,
            vec![rlink(3)],
        ),
        // E5: All 5 Disturbances closed -> Unknown Regions Astrogation Report
        voiced_entry(
            "Tactical Savant protocol active. All five Unknown Regions Force Disturbances have been charted and sealed--the vector past the Outer Rim converges on Trayus Core at Malachor V.",
            "pr_pc_vo_hol05",
            "",
            vec![link(5, S_KREIA_DONE_C), rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("[Unseal the Malachor V tactical command log]", "", vec![rlink(2)]),
        reply_node(
            "[Intelligence 12+] Read the Malachor V engagement logs and bind tactical geometry to your stance.",
            "",
            vec![rlink(3)],
        ),
        reply_node(
            "[Meditation] Reconstruct Revan's combat drills and apply tactical reads to your stance.",
            "",
            vec![rlink(4)],
        ),
        reply_node("[Step away from the Tactical Holoprojector]", "", vec![]),
        reply_node("[Astrogation] Review Completed Unknown Regions Disturbance Trail (5/5 Sealed)", "", vec![rlink(5)]),
        reply_node("[Unknown Regions Rift] Return to Malachor V Trayus Core (Confront the True Sith Emperor)", S_GOTO_904MAL, vec![]),
    ];
    wrap_dlg(vec![link(0, S_INT_IS_DONE), rlink(1)], entries, replies)
}

/// 2. Dantooine Force Disturbance Rift (`pr_rift_dan`, `605dan`) -- Departure Beyond the Outer Rim.
pub fn build_dan_rift_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "The Dantooine echo settles into silence. One piece of Revan's coordinates beyond the Outer Rim now burns clear in your memory.",
            "pr_d_dan_res",
            "",
            vec![rlink(4)],
        ),
        voiced_entry(
            "Even through the ashes of the Enclave, the echo burns. After Malachor, Revan and Malak stood on this ground, followed the Star Map beyond the Outer Rim, and swore to unmask the shadow that drove the Mandalorians to war.",
            "pr_d_dan_int",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        voiced_entry(
            "The Dantooine echo settles into silence. One piece of Revan's coordinates beyond the Outer Rim now burns clear in your memory.",
            "pr_d_dan_res",
            S_DAN_LS,
            vec![rlink(4)],
        ),
        voiced_entry(
            "The Dantooine echo settles into silence. One piece of Revan's coordinates beyond the Outer Rim now burns clear in your memory.",
            "pr_d_dan_res",
            S_DAN_DS,
            vec![rlink(4)],
        ),
        voiced_entry(
            "The Dantooine echo settles into silence. One piece of Revan's coordinates beyond the Outer Rim now burns clear in your memory.",
            "pr_d_dan_res",
            S_DAN_UND,
            vec![rlink(4)],
        ),
        voiced_entry(
            "You walk the same ruin we crossed, General. Beyond known space waited a power older than the Jedi Council--and you lack the strength to carry its weight. Draw your blade!",
            "pr_d_dan_mlk",
            S_DAN_FIGHT,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Light Side] Soothe the Enclave scar and preserve Revan's coordinates without anger.", "", vec![rlink(2)]),
        reply_node("[Dark Side] Pull the Star Map heading from the Enclave ruin and claim Revan's trail.", "", vec![rlink(3)]),
        reply_node("[Undivided] Witness Revan and Malak's departure with clear, unclouded eyes.", "", vec![rlink(4)]),
        reply_node("[Challenge] Face the Vision of Malak's Ambition in combat!", "", vec![rlink(5)]),
        reply_node("[Step back from the Force Disturbance Rift]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_DAN_DONE), rlink(1)], entries, replies)
}

pub fn build_dan_guard_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "The Dantooine echo settles into silence. One piece of Revan's coordinates beyond the Outer Rim now burns clear in your memory.",
            "pr_d_dan_res",
            "",
            vec![rlink(1)],
        ),
        voiced_entry(
            "You walk the same ruin we crossed, General. Beyond known space waited a power older than the Jedi Council--and you lack the strength to carry its weight. Draw your blade!",
            "pr_d_dan_mlk",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Ignite weapon] Then let's test the weight of that shadow right here!", S_DAN_FIGHT, vec![]),
        reply_node("[Withdraw for now]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_DAN_DONE), rlink(1)], entries, replies)
}

/// 3. Nar Shaddaa Force Disturbance Rift (`pr_rift_nar`, `301nar`) -- Dromund Kaas Lore &
///    Dxun Freedon Nadd Tomb-style Force Nexus Trial.
pub fn build_nar_rift_dlg() -> Dlg {
    let entries = vec![
        // E0: already resolved
        voiced_entry(
            "The veil has lifted from the Smuggler's Moon. The coordinates to Dromund Kaas--storm-shrouded seat of the True Sith Empire beyond the Outer Rim--remain etched in your memory.",
            "pr_d_nar_res",
            "",
            vec![rlink(4)],
        ),
        // E1: opening vision
        voiced_entry(
            "Beyond the dead hyperlanes, we did not find scattered exiles. Beneath endless lightning on Dromund Kaas stood the True Sith Empire--a hidden civilization rebuilt in silence since the Great Hyperspace War, waiting for the Republic to rot.",
            "pr_d_nar_int",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        // E2: Dromund Kaas history (Great Hyperspace War exodus, Naga Sadow, Kaas City, Dark Temple)
        voiced_entry(
            "When Naga Sadow's armada shattered at Korriban and the Republic purged the old Sith worlds, a remnant of Purebloods and Sith Lords fled beyond the Outer Rim on a twenty-year blind exodus. They settled the forgotten jungle world of Dromund Kaas, where dark sorcery tore the atmosphere into a perpetual tempest of Force lightning. For a thousand years they raised Kaas City and the Dark Temple from storm-drenched stone, forging an imperial war machine in absolute secrecy.",
            "pr_pc_vo_nar02",
            "",
            vec![rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        // E3: The Emperor's Web (Nathema, Dark Council, Mandalorian Wars, Revan & Malak)
        voiced_entry(
            "At the heart of Dromund Kaas sits an immortal Sith Emperor who has reigned since the ashes of Nathema, ruling through a Dark Council of twelve Lords. He did not strike the Republic head-on; his whispers bent the Mandalorians into invading the Outer Rim as a probe of Jedi strength, and that same dark current drew Revan and Malak past Malachor V straight into his citadel. Every ruin since the Mandalorian Wars has been the prelude to his return.",
            "pr_pc_vo_nar03",
            "",
            vec![rlink(0), rlink(2), rlink(3), rlink(4)],
        ),
        // E4: Dxun Freedon Nadd Tomb-style Force Nexus Trial (Bask in the Dark Side vs Rise Above It)
        voiced_entry(
            "As the echo deepens, the rift swells into a living dark side nexus--the same suffocating storm-pressure that crowns the Dark Temple on Dromund Kaas and haunted the tomb of Freedon Nadd on Dxun. Raw Sith power surges against your senses, offering to drown every doubt in lightning and fury if you only surrender and bask in it... or you can stand unbowed in the tempest and rise above its corruption.",
            "pr_pc_vo_nar04",
            "",
            vec![rlink(5), rlink(6), rlink(7), rlink(3), rlink(4)],
        ),
        // E5: Dark Side resolution -- Bask in the Dark Side
        voiced_entry(
            "You open yourself fully to the storm-tainted nexus and bask in the dark side. Violet static courses through your veins as the legacy of Dromund Kaas floods your spirit--sharpening your ferocity (+1 STR, +1 CHA) and swelling your command of the Force (+20 Max FP). The veil lifts from the Smuggler's Moon, and the hidden capital of the True Sith burns in your mind like a throne waiting to be seized.",
            "pr_pc_vo_nar05",
            S_NAR_DS,
            vec![rlink(4)],
        ),
        // E6: Light Side resolution -- Rise Above It
        voiced_entry(
            "You stand unmoved as the dark tempest breaks harmlessly against your resolve, rising above the nexus rather than yielding to its hunger. Refusing the Emperor's siren call leaves your mind crystalline and unclouded (+2 WIS, +20 Max FP). The veil lifts from the Smuggler's Moon, revealing Dromund Kaas not as a temptation, but as a coming darkness the Republic must be warned against.",
            "pr_pc_vo_nar06",
            S_NAR_LS,
            vec![rlink(4)],
        ),
        // E7: Undivided resolution
        voiced_entry(
            "You breathe through the lightning without craving its fire or fearing its shadow, meeting the nexus in Malachor's stillness (+1 WIS, +1 CON, +15 Max FP). The echo settles into quiet clarity, fixing the dead hyperlanes to Dromund Kaas in memory while leaving your will entirely your own.",
            "pr_pc_vo_nar07",
            S_NAR_UND,
            vec![rlink(4)],
        ),
        // E8: Challenge the Imperial Shadow
        voiced_entry(
            "The Dark Council has watched the Outer Rim bleed for a thousand years. No Jedi remnant leaves Nar Shaddaa with the coordinates to Dromund Kaas!",
            "pr_d_nar_shd",
            S_NAR_FIGHT,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        // R0
        reply_node(
            "[Lore: Dromund Kaas] Tell me more of this hidden world--how did the True Sith survive the Great Hyperspace War?",
            "",
            vec![rlink(2)],
        ),
        // R1
        reply_node(
            "[Lore: The Emperor's Web] What power rules beneath those storms--and how does it touch the Mandalorian Wars?",
            "",
            vec![rlink(3)],
        ),
        // R2
        reply_node(
            "[Force Nexus Trial] Step into the Dromund Kaas Force nexus pouring through the rift.",
            "",
            vec![rlink(4)],
        ),
        // R3
        reply_node(
            "[Challenge] Confront the Dromund Imperial Shadow in battle!",
            "",
            vec![rlink(8)],
        ),
        // R4
        reply_node("[Step back from the Force Disturbance Rift]", "", vec![]),
        // R5
        reply_node(
            "[Dark Side] Bask in the dark side nexus--drink in Dromund Kaas's storm and claim its raw power!",
            "",
            vec![rlink(5)],
        ),
        // R6
        reply_node(
            "[Light Side] Rise above the dark side nexus--reject the Emperor's storm and anchor yourself in the Light.",
            "",
            vec![rlink(6)],
        ),
        // R7
        reply_node(
            "[Undivided] Neither kneel to the storm nor flee it--record the coordinates to Dromund Kaas in silence.",
            "",
            vec![rlink(7)],
        ),
    ];
    wrap_dlg(vec![link(0, S_NAR_DONE), rlink(1)], entries, replies)
}

pub fn build_nar_guard_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "The veil lifts from the Smuggler's Moon. The hidden capital of Dromund Kaas takes shape in the uncharted dark.",
            "pr_d_nar_res",
            "",
            vec![rlink(1)],
        ),
        voiced_entry(
            "The Dark Council has watched the Outer Rim bleed for a thousand years. No Jedi remnant leaves Nar Shaddaa with the coordinates to Dromund Kaas!",
            "pr_d_nar_shd",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Attack] Tell the Dark Council I'm coming for their Emperor!", S_NAR_FIGHT, vec![]),
        reply_node("[Step back]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_NAR_DONE), rlink(1)], entries, replies)
}

/// 4. Dxun Force Disturbance Rift (`pr_rift_dxn`, `401dxn`) -- Emperor's Mind-Flay & War From Within.
pub fn build_dxn_rift_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "The psychic chain snaps over the jungles of Dxun. You understand now why Revan struck at the Republic--and why his shadow never truly faded.",
            "pr_d_dxn_res",
            "",
            vec![rlink(4)],
        ),
        voiced_entry(
            "We entered the Emperor's citadel as conquerors, and left in chains. His mind-flaying domination broke our will--twisting our crusade into a weapon sent back to tear the Republic apart from within, softening the galaxy for his return.",
            "pr_d_dxn_int",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        voiced_entry(
            "The psychic chain snaps over the jungles of Dxun. You understand now why Revan struck at the Republic--and why his shadow never truly faded.",
            "pr_d_dxn_res",
            S_DXN_LS,
            vec![rlink(4)],
        ),
        voiced_entry(
            "The psychic chain snaps over the jungles of Dxun. You understand now why Revan struck at the Republic--and why his shadow never truly faded.",
            "pr_d_dxn_res",
            S_DXN_DS,
            vec![rlink(4)],
        ),
        voiced_entry(
            "The psychic chain snaps over the jungles of Dxun. You understand now why Revan struck at the Republic--and why his shadow never truly faded.",
            "pr_d_dxn_res",
            S_DXN_UND,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Every mind bends before the throne of Nathema! Feel the leash that broke Revan and Malak!",
            "pr_d_dxn_van",
            S_DXN_FIGHT,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Light Side] Break the Emperor's psychic compulsion and steady the minds he twisted.", "", vec![rlink(2)]),
        reply_node("[Dark Side] Crush the psychic leash under your own iron will--no Emperor commands you.", "", vec![rlink(3)]),
        reply_node("[Undivided] Hold Malachor's quiet discipline until the Emperor's compulsion breaks.", "", vec![rlink(4)]),
        reply_node("[Challenge] Break the Dominated Sith Vanguard by force of arms!", "", vec![rlink(5)]),
        reply_node("[Step back from the Force Disturbance Rift]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_DXN_DONE), rlink(1)], entries, replies)
}

pub fn build_dxn_guard_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "The psychic chain snaps over the jungles of Dxun. You understand now why Revan struck at the Republic--and why his shadow never truly faded.",
            "pr_d_dxn_res",
            "",
            vec![rlink(1)],
        ),
        voiced_entry(
            "Every mind bends before the throne of Nathema! Feel the leash that broke Revan and Malak!",
            "pr_d_dxn_van",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Attack] My mind belongs to no throne!", S_DXN_FIGHT, vec![]),
        reply_node("[Step back]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_DXN_DONE), rlink(1)], entries, replies)
}

/// 5. Korriban Force Disturbance Rift (`pr_rift_kor`, `701kor`) -- Revan's Final Turn!
///    Branches dynamically on KOTOR II's canonical prologue choice (`101PER_Revan_End`):
///    - `0` (Light Side Revan): Stabilized the Republic and walked back alone to face the Emperor.
///    - `1` (Dark Side Revan): Returned to Dromund Kaas to report progress to the Sith Empire.
pub fn build_kor_rift_dlg() -> Dlg {
    let entries = vec![
        // E0: Already resolved
        voiced_entry(
            "The Valley of the Dark Lords grows still. The trail beyond known space is complete. When Darth Traya falls at Malachor V, the Rift to the Emperor's throne will answer your call.",
            "pr_d_kor_res",
            "",
            vec![rlink(4)],
        ),
        // E1: DARK SIDE REVAN branch (`101PER_Revan_End == 1`)
        voiced_entry(
            "With the Republic fractured from within and the core worlds drowning in fear, Revan turned his flagship back toward Dromund Kaas--returning to the Sith Empire to report his progress and measure himself against the immortal Emperor.",
            "pr_d_kor_ds",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        // E2: LIGHT SIDE REVAN branch (`101PER_Revan_End == 0`)
        voiced_entry(
            "When the Star Forge fell and the Republic stood steady once more, Revan remembered the storm beyond the Rim. Leaving behind all who mattered most, Revan walked back into the Unknown Regions alone--to face down the Sith Emperor before the war could begin anew.",
            "pr_d_kor_ls",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        // E3..E5: LS / DS / Undivided seal
        voiced_entry(
            "The Valley of the Dark Lords grows still. The trail beyond known space is complete. When Darth Traya falls at Malachor V, the Rift to the Emperor's throne will answer your call.",
            "pr_d_kor_res",
            S_KOR_LS,
            vec![rlink(4)],
        ),
        voiced_entry(
            "The Valley of the Dark Lords grows still. The trail beyond known space is complete. When Darth Traya falls at Malachor V, the Rift to the Emperor's throne will answer your call.",
            "pr_d_kor_res",
            S_KOR_DS,
            vec![rlink(4)],
        ),
        voiced_entry(
            "The Valley of the Dark Lords grows still. The trail beyond known space is complete. When Darth Traya falls at Malachor V, the Rift to the Emperor's throne will answer your call.",
            "pr_d_kor_res",
            S_KOR_UND,
            vec![rlink(4)],
        ),
        // E6: Combat challenge vs Echo of Darth Revan
        voiced_entry(
            "You followed every scar I left across the stars, General. Show me whether the Wound of Malachor can survive what waits beyond the veil!",
            "pr_d_kor_rev",
            S_KOR_FIGHT,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Light Side] Honor the sacrifice at the edge of the galaxy and vow to stand against the Emperor.", "", vec![rlink(3)]),
        reply_node("[Dark Side] Accept Revan's trail as a challenge--the True Sith throne belongs to the strongest.", "", vec![rlink(4)]),
        reply_node("[Undivided] Carry the whole record of Revan's march past the Rim without idolizing Light or Dark.", "", vec![rlink(5)]),
        reply_node("[Challenge] Duel the Apparition of Darth Revan in the Valley of the Dark Lords!", "", vec![rlink(6)]),
        reply_node("[Step back from the Force Disturbance Rift]", "", vec![]),
    ];
    wrap_dlg(
        vec![link(0, S_KOR_DONE), link(1, S_KOR_REV_DS), rlink(2)],
        entries,
        replies,
    )
}

pub fn build_kor_guard_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "The Valley of the Dark Lords grows still. The trail beyond known space is complete. When Darth Traya falls at Malachor V, the Rift to the Emperor's throne will answer your call.",
            "pr_d_kor_res",
            "",
            vec![rlink(1)],
        ),
        voiced_entry(
            "You followed every scar I left across the stars, General. Show me whether the Wound of Malachor can survive what waits beyond the veil!",
            "pr_d_kor_rev",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Duel] Draw your blade, Revan. Let Malachor answer!", S_KOR_FIGHT, vec![]),
        reply_node("[Step back]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_KOR_DONE), rlink(1)], entries, replies)
}

/// 6. Post-Kreia Endgame -- Voice of the True Sith Emperor (`pr_emp_boss`, `904mal` Trayus Core)!
pub fn build_emperor_boss_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-resolution revisit
        voiced_entry(
            "Neither servant of the Light nor slave to my Hunger. You seal the wound in absolute stillness, beyond my sight. For the first time in ten centuries, a mortal steps beyond my foresight.",
            "pr_emp_und",
            "",
            vec![rlink(6)],
        ),
        // E1: Post-combat Shattered Voice -> Final Light / Dark / Undivided Choice!
        voiced_entry(
            "This vessel fractures... yet my empire endures across the uncharted dark. Choose, Wound of Malachor--what will you do with the silence you carry?",
            "pr_emp_def",
            "",
            vec![rlink(3), rlink(4), rlink(5)],
        ),
        // E2: Opening confrontation after Kreia falls
        voiced_entry(
            "Traya's little lesson ends in ash, and still the Wound walks onward. You have traced Revan's footprints all the way to the threshold of Dromund Kaas. Look upon the architecture of eternity.",
            "pr_emp_intro",
            "",
            vec![rlink(0)],
        ),
        // E3: Dynamic reaction to DARK SIDE Revan (`101PER_Revan_End == 1`)
        voiced_entry(
            "Your fallen general returned to Dromund Kaas bearing the wreckage of the Republic like tribute, imagining he had outgrown his master. Ambition is useful--until it forgets whose hand forged the blade.",
            "pr_emp_rev_d",
            "",
            vec![rlink(1)],
        ),
        // E4: Dynamic reaction to LIGHT SIDE Revan (`101PER_Revan_End == 0`)
        voiced_entry(
            "Your redeemed hero returned alone after patching your fragile Republic together, believing sheer will could unseat a god. Even defiant, Revan sits bound in my fortress--an echo waiting for its mirror.",
            "pr_emp_rev_l",
            "",
            vec![rlink(1)],
        ),
        // E5: Lore-accurate Nathema Ritual & Origin of the Hunger!
        voiced_entry(
            "You met Nihilus and shuddered at his hollow mask. He was an accident--a starving beggar drinking drops from a sea I emptied a thousand years ago. On Nathema, I devoured eight thousand Sith Lords and an entire living world. The Hunger that consumes all life was born of my ritual.",
            "pr_emp_hung",
            "",
            vec![rlink(2)],
        ),
        // E6: Mind-Flay Unleashed -- AND RESISTED by the Exile's Wound!
        voiced_entry(
            "Now kneel, Exile, as Revan and Malak knelt! Surrender your mind to-- Impossible! My voice strikes nothing! You are empty... a silent wound where the Force cannot even anchor my chains!",
            "pr_emp_flay",
            "",
            vec![rlink(7)],
        ),
        // E7: Emperor enters climactic battle!
        voiced_entry(
            "If your mind will not break, then your flesh will burn in the void of Nathema! Witness the true dark side!",
            "pr_emp_duel",
            S_EMP_FIGHT,
            vec![rlink(6)],
        ),
        // E8: Light Side Final Resolution
        voiced_entry(
            "Light poured into an empty vessel. You burn out my tether to Malachor instead of claiming it. Follow Revan into the dark if you dare--Dromund Kaas will be waiting.",
            "pr_emp_ls",
            S_EMP_RES_LS,
            vec![rlink(6)],
        ),
        // E9: Dark Side Final Resolution
        voiced_entry(
            "You turn my own ritual back upon my voice! You drink the Hunger without bowing to its author... Come to Dromund Kaas then, usurper. Let the galaxy see which void devours the other!",
            "pr_emp_ds",
            S_EMP_RES_DS,
            vec![rlink(6)],
        ),
        // E10: Undivided Final Resolution
        voiced_entry(
            "Neither servant of the Light nor slave to my Hunger. You seal the wound in absolute stillness, beyond my sight. For the first time in ten centuries, a mortal steps beyond my foresight.",
            "pr_emp_und",
            S_EMP_RES_UND,
            vec![rlink(6)],
        ),
        // E11: Post-resolution Light Side revisit
        voiced_entry(
            "Light poured into an empty vessel. You burn out my tether to Malachor instead of claiming it. Follow Revan into the dark if you dare--Dromund Kaas will be waiting.",
            "pr_emp_ls",
            "",
            vec![rlink(6)],
        ),
        // E12: Post-resolution Dark Side revisit
        voiced_entry(
            "You turn my own ritual back upon my voice! You drink the Hunger without bowing to its author... Come to Dromund Kaas then, usurper. Let the galaxy see which void devours the other!",
            "pr_emp_ds",
            "",
            vec![rlink(6)],
        ),
    ];
    let replies = vec![
        // R0 -> branches to DS Revan (E3) or LS Revan (E4)
        reply_node("What did you do to Revan and Malak beyond the Outer Rim?", "", vec![link(3, S_EMP_REV_DS), rlink(4)]),
        // R1 -> Nathema & Hunger revelation (E5)
        reply_node("The Hunger on Malachor... Nihilus... that came from you.", "", vec![rlink(5)]),
        // R2 -> Mind-Flay confrontation (E6)
        reply_node("Try your mind-flaying chains on me, Emperor. See what answers back.", "", vec![rlink(6)]),
        // R3 -> Light Side Resolution (E8)
        reply_node("[Light Side] Burn out the Nathema tether with living bonds and chart course to stand beside Revan.", "", vec![rlink(8)]),
        // R4 -> Dark Side Resolution (E9)
        reply_node("[Dark Side] Turn the Nathema ritual back on its author and seize his manifested power.", "", vec![rlink(9)]),
        // R5 -> Undivided Resolution (E10)
        reply_node("[Undivided] Cut the Nathema tether cold--neither Jedi servant nor slave to your Hunger.", "", vec![rlink(10)]),
        // R6 -> End / Fight / Step to Throne
        reply_node("[End]", "", vec![]),
        // R7 -> Ignite blade -> E7
        reply_node("Your domination ends here. Draw your blade!", "", vec![rlink(7)]),
    ];
    wrap_dlg(
        vec![
            link(11, S_EMP_IS_LS),
            link(12, S_EMP_IS_DS),
            link(0, S_EMP_IS_DONE),
            link(1, S_EMP_IS_SHAT),
            rlink(2),
        ],
        entries,
        replies,
    )
}

/// 7. The Nathema Obsidian Void-Throne (`pr_emp_throne`, `904mal`) -- Post-Climax Ebon Hawk Return or Credits!
pub fn build_emperor_throne_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "[Nathema obsidian runes sit cold above the Trayus abyss. The transit tether to Dromund Kaas is quiet.]",
            "",
            "",
            vec![link(0, S_EMP_IS_DONE), link(1, S_EMP_IS_DONE), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("[Board the Ebon Hawk] Return to known space (listen to the HoloNet Finale Bulletin & keep exploring)", S_EMP_TO_EBO, vec![]),
        reply_node("[Conclude the Campaign] Roll the Ending Credits", S_EMP_ENDGAME, vec![]),
        reply_node("[Step back from the Nathema Void-Throne]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

// --- Unit & Real-Walkmesh Integration Tests ---------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_dialogue::model::res_text;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, int_score: u8) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module_name.to_string();
        server.module.entry_area = module_name.to_string();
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
        pc.object.max_hp = 220;
        pc.object.current_hp = 220;
        pc.stats.abilities = [12, 14, int_score, 12, 14, 14];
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
        Runner::new(server, Definitions::parse("").unwrap())
    }

    #[test]
    fn all_phase_c_dialogues_are_voiced_ascii_and_resref_safe() {
        let dlgs = [
            ("pr_tact_holo", build_tactical_holo_dlg()),
            ("pr_rift_dan", build_dan_rift_dlg()),
            ("pr_dist_dan_g", build_dan_guard_dlg()),
            ("pr_rift_nar", build_nar_rift_dlg()),
            ("pr_dist_nar_g", build_nar_guard_dlg()),
            ("pr_rift_dxn", build_dxn_rift_dlg()),
            ("pr_dist_dxn_g", build_dxn_guard_dlg()),
            ("pr_rift_kor", build_kor_rift_dlg()),
            ("pr_dist_kor_g", build_kor_guard_dlg()),
            ("pr_emp_boss", build_emperor_boss_dlg()),
            ("pr_emp_throne", build_emperor_throne_dlg()),
        ];
        for (name, dlg) in dlgs {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name} invalid");
            for (i, e) in dlg.entries.iter().enumerate() {
                let vo = res_text(&e.sound);
                if name != "pr_emp_throne" {
                    assert_eq!(e.no_vo, 0, "{name} E{i} must be voiced");
                    assert!(!vo.is_empty() && vo.len() <= 16, "{name} E{i} bad vo {vo}");
                } else {
                    assert!(vo.len() <= 16, "{name} E{i} bad vo {vo}");
                }
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} non-ASCII: {txt}");
            }
        }
        for g in [
            GLOBAL_INT_COMBAT,
            GLOBAL_DISTURB_605DAN,
            GLOBAL_DISTURB_301NAR,
            GLOBAL_DISTURB_401DXN,
            GLOBAL_DISTURB_701KOR,
            GLOBAL_KREIA_DEFEATED,
            GLOBAL_EMPEROR_STATE,
        ] {
            assert!(g.len() <= 21, "global {g} exceeds 21-byte GLOBALVARS limit");
        }
    }

    #[test]
    fn tactical_holo_dialogue_is_voiced_and_unlocks_int_combat() {
        let mut r = make_runner("003ebo", 16);
        assert_eq!(ensure_module_spawns(&mut r), 0);
        assert!(!is_int_combat_unlocked(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_INT_CHK_12, 0), Some(Some(1)));
        let _ = run_custom_dialogue_script(&mut r, S_INT_UNLOCK, 0);
        assert!(is_int_combat_unlocked(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_INT_IS_DONE, 0), Some(Some(1)));
    }

    #[test]
    fn disturbances_revan_branching_and_post_kreia_emperor_arc() {
        let mut r = make_runner("904mal", 16);
        ensure_globals(&mut r);

        // Vanilla Light Side Revan (`101PER_Revan_End == 0`)
        assert!(!is_revan_dark_side(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_KOR_REV_DS, 0), Some(Some(0)));

        // Vanilla Dark Side Revan (`101PER_Revan_End == 1`)
        set_global(&mut r, VANILLA_REVAN_ALIGN, 1);
        assert!(is_revan_dark_side(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_EMP_REV_DS, 0), Some(Some(1)));

        // Resolve all 5 Disturbances (106per + 4 planetary echoes)
        set_global(&mut r, GLOBAL_DISTURB_106PER, STATE_COMBAT_DEFEATED);
        let _ = run_custom_dialogue_script(&mut r, S_DAN_LS, 0);
        let _ = run_custom_dialogue_script(&mut r, S_NAR_UND, 0);
        let _ = run_custom_dialogue_script(&mut r, S_DXN_DS, 0);
        assert_eq!(get_global(&r, GLOBAL_DISTURB_ALL), 0);
        let _ = run_custom_dialogue_script(&mut r, S_KOR_LS, 0);
        assert_eq!(get_global(&r, GLOBAL_DISTURB_COUNT), 5);
        assert_eq!(get_global(&r, GLOBAL_DISTURB_ALL), 1);

        // Defeating Kreia intercepts `a_end_game`, sets PR_KREIA_DEFEATED, and manifests the Emperor!
        assert!(run_custom_dialogue_script(&mut r, "a_end_game", 0).is_some());
        assert_eq!(get_global(&r, GLOBAL_KREIA_DEFEATED), 1);
        let boss_id = find_creature_by_tag(&r, TAG_EMP_BOSS).expect("Emperor manifested");
        assert!(find_placeable_by_tag(&r, TAG_EMP_THRONE).is_some());

        // Start Emperor duel -> shatter his Voice -> resolve Undivided -> unlock HoloNet Finale!
        let _ = run_custom_dialogue_script(&mut r, S_EMP_FIGHT, boss_id);
        assert_eq!(get_global(&r, GLOBAL_EMPEROR_STATE), EMP_IN_BATTLE);
        assert!(try_handle_boss_defeat(&mut r, boss_id));
        assert_eq!(get_global(&r, GLOBAL_EMPEROR_STATE), EMP_SHATTERED);
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_EMP_FIN, 0), Some(Some(1)));

        let _ = run_custom_dialogue_script(&mut r, S_EMP_RES_UND, boss_id);
        assert_eq!(get_global(&r, GLOBAL_EMPEROR_STATE), EMP_DONE_UNDIVIDED);
        assert!(get_global(&r, GLOBAL_UNDIVIDED_PTS) >= 4);
        // Once Emperor is resolved, `a_end_game` passes back to vanilla EndGame!
        assert!(run_custom_dialogue_script(&mut r, "a_end_game", 0).is_none());
    }

    #[test]
    fn peragus_hangar_and_ebon_hawk_omit_and_purge_legacy_tactical_holoprojector() {
        let has_holo = |r: &Runner| {
            r.server.area.as_ref().unwrap().list.iter().any(|&oid| {
                matches!(
                    r.server.area.as_ref().unwrap().get(oid),
                    Some(Thing::Placeable(p))
                        if p.object.tag.eq_ignore_ascii_case(TAG_TACT_HOLO)
                            || p.template
                                .split(|&b| b == 0)
                                .next()
                                .unwrap_or(&[])
                                .eq_ignore_ascii_case(TPL_TACT_HOLO.as_bytes())
                )
            })
        };
        for (module, legacy_pos) in [
            ("106per", [15.5, -11.5, 0.8569]),
            ("003ebo", [44.2, 43.2, 1.8000]),
        ] {
            let mut r = make_runner(module, 14);
            assert!(module_lights(module).is_empty(), "{module} must emit no holoprojector light");
            assert_eq!(ensure_module_spawns(&mut r), 0);
            assert!(!has_holo(&r), "{module} must not spawn pr_tact_holo");

            // Legacy save containing baked TAG_TACT_HOLO / TPL_TACT_HOLO is purged cleanly on load.
            let (_, spawned_legacy) = spawn_placeable(
                &mut r,
                TAG_TACT_HOLO,
                TPL_TACT_HOLO,
                "Mandalorian Wars Tactical Holoprojector",
                DLG_TACT_HOLO,
                S_OBJ_TACT_USE,
                legacy_pos,
                0.45,
            );
            assert!(spawned_legacy);
            assert!(has_holo(&r));
            assert_eq!(ensure_module_spawns(&mut r), 0);
            assert!(!has_holo(&r), "legacy pr_tact_holo in {module} must be purged on load");
        }
    }

    #[test]
    fn live_phase_c_entities_spawn_grounded_across_all_seven_modules() {
        let game = std::path::PathBuf::from(
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        );
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        for module in ["106per", "003ebo", "605dan", "301nar", "401dxn", "701kor", "904mal"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            if module == "904mal" {
                set_global(&mut runner, GLOBAL_KREIA_DEFEATED, 1);
            }
            let spawned = ensure_module_spawns(&mut runner);
            if matches!(module, "106per" | "003ebo") {
                assert_eq!(spawned, 0, "{module} must not spawn pr_tact_holo");
                assert!(module_lights(module).is_empty());
                continue;
            }
            assert!(spawned >= 1, "{module}: expected Phase C entities to spawn");
            let area = runner.server.area.as_ref().unwrap();
            let mut checked = 0usize;
            for &oid in &area.list {
                let (tag, pos) = match area.get(oid) {
                    Some(Thing::Placeable(p)) if p.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position())
                    }
                    Some(Thing::Creature(c)) if c.data.object.tag.starts_with(b"pr_") => {
                        assert_ne!(c.data.stats.head, 0, "{module}: Phase C creature missing head=1!");
                        (String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position())
                    }
                    _ => continue,
                };
                let pt = [pos[0], pos[1], pos[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "{module}/{tag} at {pos:?} is NOT walkable!"
                );
                let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "{module}/{tag}: z={} vs wok={wz}",
                    pos[2]
                );
                checked += 1;
            }
            assert!(checked >= 1, "{module}: no pr_* entities checked");
        }
    }

    #[test]
    fn nar_rift_dromund_kaas_lore_and_force_nexus_trial() {
        let dlg = build_nar_rift_dlg();
        let all_entry_text: String = dlg
            .entries
            .iter()
            .map(|e| String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1).into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let all_reply_text: String = dlg
            .replies
            .iter()
            .map(|r| String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1).into_owned())
            .collect::<Vec<_>>()
            .join("\n");

        // Rich 3951 BBY Dromund Kaas lore coverage
        for needle in [
            "Dromund Kaas",
            "Naga Sadow",
            "Great Hyperspace War",
            "Kaas City",
            "Dark Temple",
            "Nathema",
            "Mandalorian",
            "Revan and Malak",
            "Freedon Nadd",
        ] {
            assert!(
                all_entry_text.contains(needle),
                "Nar Shaddaa rift dialogue missing expected Dromund Kaas lore: {needle}"
            );
        }
        // Dxun-style Force Nexus choices: bask in the dark side OR rise above it
        assert!(all_reply_text.contains("Bask in the dark side"));
        assert!(all_reply_text.contains("Rise above the dark side"));

        // Verify Bask in the Dark Side awards DS resolution + permanent STR/CHA/FP empowerment (once only).
        let mut r_ds = make_runner("301nar", 14);
        ensure_globals(&mut r_ds);
        let exile_ds = crate::disturbances::exile_pc(&r_ds).unwrap();
        let pre_str = r_ds.creature_of(exile_ds).unwrap().data.stats.abilities[0];
        let pre_cha = r_ds.creature_of(exile_ds).unwrap().data.stats.abilities[5];
        let pre_fp = r_ds.creature_of(exile_ds).unwrap().data.bonus_force_points;
        let _ = run_custom_dialogue_script(&mut r_ds, S_NAR_DS, 0);
        assert_eq!(get_global(&r_ds, GLOBAL_DISTURB_301NAR), DIST_RESOLVED_DS);
        let c_ds = r_ds.creature_of(exile_ds).unwrap();
        assert_eq!(c_ds.data.stats.abilities[0], pre_str + 1);
        assert_eq!(c_ds.data.stats.abilities[5], pre_cha + 1);
        assert_eq!(c_ds.data.bonus_force_points, pre_fp + 20);
        // Idempotent on repeat trigger
        let _ = run_custom_dialogue_script(&mut r_ds, S_NAR_DS, 0);
        assert_eq!(r_ds.creature_of(exile_ds).unwrap().data.bonus_force_points, pre_fp + 20);

        // Verify Rise Above It awards LS resolution + permanent WIS/FP empowerment.
        let mut r_ls = make_runner("301nar", 14);
        ensure_globals(&mut r_ls);
        let exile_ls = crate::disturbances::exile_pc(&r_ls).unwrap();
        let pre_wis = r_ls.creature_of(exile_ls).unwrap().data.stats.abilities[3];
        let pre_fp_ls = r_ls.creature_of(exile_ls).unwrap().data.bonus_force_points;
        let _ = run_custom_dialogue_script(&mut r_ls, S_NAR_LS, 0);
        assert_eq!(get_global(&r_ls, GLOBAL_DISTURB_301NAR), DIST_RESOLVED_LS);
        let c_ls = r_ls.creature_of(exile_ls).unwrap();
        assert_eq!(c_ls.data.stats.abilities[3], pre_wis + 2);
        assert_eq!(c_ls.data.bonus_force_points, pre_fp_ls + 20);
    }

    #[test]
    fn phase_c_rule10_bespoke_vo_assets_and_mappings_are_valid() {
        let holo = build_tactical_holo_dlg();
        let nar = build_nar_rift_dlg();

        let expected: [(&str, &Node, &str); 7] = [
            ("pr_tact_holo::E5", &holo.entries[5], "pr_pc_vo_hol05"),
            ("pr_rift_nar::E2", &nar.entries[2], "pr_pc_vo_nar02"),
            ("pr_rift_nar::E3", &nar.entries[3], "pr_pc_vo_nar03"),
            ("pr_rift_nar::E4", &nar.entries[4], "pr_pc_vo_nar04"),
            ("pr_rift_nar::E5", &nar.entries[5], "pr_pc_vo_nar05"),
            ("pr_rift_nar::E6", &nar.entries[6], "pr_pc_vo_nar06"),
            ("pr_rift_nar::E7", &nar.entries[7], "pr_pc_vo_nar07"),
        ];

        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");

        let mut seen = std::collections::HashSet::new();
        for (label, node, resref) in expected {
            assert!(resref.len() <= 16 && resref.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
            assert!(seen.insert(resref), "duplicate bespoke resref {resref}");
            assert_eq!(res_text(&node.sound), resref, "{label}: expected bespoke VO {resref}");
            assert_eq!(node.no_vo, 0, "{label}: no_vo must be 0");
            assert_eq!(node.sound_exists, 1, "{label}: sound_exists must be 1");
            assert_eq!(node.wait_flags, 2, "{label}: wait_flags must be 2");

            let wav_path = override_dir.join(format!("{resref}.wav"));
            let lip_path = override_dir.join(format!("{resref}.lip"));
            let wav = std::fs::read(&wav_path)
                .unwrap_or_else(|e| panic!("{label}: missing {}: {e}", wav_path.display()));
            assert!(wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE", "{label}: invalid WAV header");
            assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "{label}: must be PCM");
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "{label}: must be mono");
            assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 48_000, "{label}: must be 48 kHz");
            assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "{label}: must be 16-bit PCM");

            let lip_bytes = std::fs::read(&lip_path)
                .unwrap_or_else(|e| panic!("{label}: missing {}: {e}", lip_path.display()));
            let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                .unwrap_or_else(|e| panic!("{label}: invalid LIP V1.0: {e}"));
            assert!(lip.length > 0.5 && lip.keys.len() >= 4, "{label}: degenerate LIP");
            assert!(lip.curve(0.0).is_some(), "{label}: Lip::curve(0.0) failed");
        }
    }

    #[test]
    fn phase_c_core_and_entry138_rule13_lints_pass_with_frozen_vo_intact() {
        // 1. Entry #107 pure-core verification (zero Runner/Server dependency)
        let ds_b = core::nar_nexus_bonus(DIST_RESOLVED_DS).expect("DS nexus bonus");
        assert_eq!((ds_b.str_delta, ds_b.cha_delta, ds_b.max_fp_delta), (1, 1, 20));
        let ls_b = core::nar_nexus_bonus(DIST_RESOLVED_LS).expect("LS nexus bonus");
        assert_eq!((ls_b.wis_delta, ls_b.max_fp_delta), (2, 20));
        let un_b = core::nar_nexus_bonus(DIST_RESOLVED_UNDIVIDED).expect("Undivided nexus bonus");
        assert_eq!((un_b.wis_delta, un_b.con_delta, un_b.max_fp_delta), (1, 1, 15));
        assert!(core::nar_nexus_bonus(DIST_RESOLVED_COMBAT).is_none());

        assert_eq!(core::disturbance_progress(2, 2, 3, 4, 0, 0), (4, false));
        assert_eq!(core::disturbance_progress(2, 2, 3, 4, 5, 0), (5, true));
        assert_eq!(core::disturbance_progress(0, 0, 0, 0, 0, 3), (3, false));
        assert!(core::should_intercept_endgame_core(1, EMP_DORMANT));
        assert!(core::should_intercept_endgame_core(1, EMP_SHATTERED));
        assert!(!core::should_intercept_endgame_core(0, EMP_DORMANT));
        assert!(!core::should_intercept_endgame_core(1, EMP_DONE_LS));
        assert_eq!(core::emperor_outcome_spec(EMP_DONE_LS).unwrap().align_amount, 25);
        assert_eq!(core::emperor_outcome_spec(EMP_DONE_UNDIVIDED).unwrap().undivided_delta, 3);
        assert!(core::emperor_outcome_spec(EMP_DORMANT).is_none());

        // 2. Entry #138 Hardened Rule 12 + Rule 13 lints on ALL 48 non-frozen replies, unvoiced
        //    pr_emp_throne::E0, and spawned display names + 55/55 frozen live WAV parity!
        let banned = [
            "echo",
            "wound",
            "hollow pull",
            "unbroken chain",
            "cold fracture",
            "cold shear",
            "symphony",
            "pendulum",
            "palindrome",
            "chiasm",
            "tapestry",
            "whisper",
            "harmonic",
            "resonance",
            "crucible",
            "rapture",
            "stillness",
            "beyond the veil",
            "asks permission",
            "ghosts do not",
        ];
        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");
        let dlgs = [
            ("pr_tact_holo", build_tactical_holo_dlg()),
            ("pr_rift_dan", build_dan_rift_dlg()),
            ("pr_dist_dan_g", build_dan_guard_dlg()),
            ("pr_rift_nar", build_nar_rift_dlg()),
            ("pr_dist_nar_g", build_nar_guard_dlg()),
            ("pr_rift_dxn", build_dxn_rift_dlg()),
            ("pr_dist_dxn_g", build_dxn_guard_dlg()),
            ("pr_rift_kor", build_kor_rift_dlg()),
            ("pr_dist_kor_g", build_kor_guard_dlg()),
            ("pr_emp_boss", build_emperor_boss_dlg()),
            ("pr_emp_throne", build_emperor_throne_dlg()),
        ];
        let mut total_voiced = 0usize;
        let mut tracked_bespoke_vo = 0usize;
        let mut total_unvoiced = 0usize;
        let mut total_replies = 0usize;
        for (name, dlg) in dlgs {
            for (ei, e) in dlg.entries.iter().enumerate() {
                let vo = res_text(&e.sound);
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                if vo.is_empty() {
                    total_unvoiced += 1;
                    assert_eq!(e.no_vo, 1, "{name} E{ei}: unvoiced must have no_vo=1");
                    assert_eq!(e.sound_exists, 0, "{name} E{ei}: unvoiced must have sound_exists=0");
                    assert!(txt.is_ascii() && !txt.contains("\n\n") && txt.len() <= 160);
                    let low = txt.to_ascii_lowercase();
                    for pat in banned {
                        assert!(!low.contains(pat), "{name} E{ei} hit Entry #138 banned `{pat}`: {txt}");
                    }
                } else {
                    total_voiced += 1;
                    assert!(
                        vo.len() <= 16
                            && vo.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                        "{name} E{ei}: invalid frozen VO resref `{vo}`"
                    );
                    assert_eq!(e.no_vo, 0, "{name} E{ei}: frozen voiced entry must have no_vo=0");
                    assert_eq!(e.sound_exists, 1, "{name} E{ei}: frozen voiced entry must have sound_exists=1");
                    assert_eq!(e.wait_flags, 2, "{name} E{ei}: frozen voiced entry must have wait_flags=2");
                    if vo.starts_with("pr_pc_vo_") {
                        tracked_bespoke_vo += 1;
                        assert!(
                            override_dir.join(format!("{vo}.wav")).is_file()
                                && override_dir.join(format!("{vo}.lip")).is_file(),
                            "{name} E{ei}: tracked bespoke VO missing in pack/override: {vo}"
                        );
                    }
                }
            }
            for (ri, r) in dlg.replies.iter().enumerate() {
                total_replies += 1;
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{ri}: non-ASCII");
                assert!(!txt.contains("\n\n"), "{name} R{ri}: paragraph wall");
                assert!(txt.len() <= 160, "{name} R{ri} exceeds 160c ({}): {txt}", txt.len());
                let low = txt.to_ascii_lowercase();
                for pat in banned {
                    assert!(!low.contains(pat), "{name} R{ri} hit Entry #138 banned `{pat}`: {txt}");
                }
            }
        }
        assert_eq!(total_voiced, 55);
        assert_eq!(tracked_bespoke_vo, 7);
        assert_eq!(total_unvoiced, 1);
        assert_eq!(total_replies, 48);

        // Verify spawned Phase C entity display names obey Entry #138 (zero lazy "echo"/"wound")
        for module in ["605dan", "301nar", "401dxn", "701kor", "904mal"] {
            let mut r = make_runner(module, 14);
            if module == "904mal" {
                set_global(&mut r, GLOBAL_KREIA_DEFEATED, 1);
            }
            ensure_module_spawns(&mut r);
            let area = r.server.area.as_ref().unwrap();
            for &oid in &area.list {
                let name_opt = match area.get(oid) {
                    Some(Thing::Placeable(p)) if p.object.tag.starts_with(b"pr_") => {
                        p.loc_name.strings.first().map(|s| String::from_utf8_lossy(&s.1).into_owned())
                    }
                    Some(Thing::Creature(c)) if c.data.object.tag.starts_with(b"pr_") => {
                        c.data.stats.first_name.strings.first().map(|s| String::from_utf8_lossy(&s.1).into_owned())
                    }
                    _ => None,
                };
                if let Some(dname) = name_opt {
                    assert!(dname.is_ascii(), "{module}: non-ASCII name `{dname}`");
                    let low = dname.to_ascii_lowercase();
                    for pat in banned {
                        assert!(!low.contains(pat), "{module} entity `{dname}` hit banned `{pat}`");
                    }
                }
            }
        }
    }
}
