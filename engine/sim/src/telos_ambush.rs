//! Project Redemption — Telos Asteroid Belt TSF Exchange Ambush & Undivided Force-Sight Tribunal
//!
//! Playable two-stage space + boarding scenario commissioned by the **Telos Security Force (TSF)**
//! in the asteroid field near Telos IV (`StarfighterMission::TelosExchangeAmbush`):
//!
//! 1. **Stage 1 — 3D Space Ambush (`space_combat.rs`)**:
//!    The *Ebon Hawk* ambushes an Exchange smuggling convoy consisting of **2 armed Supply Frigates**
//!    (*"Iron Ledger"* and *"Velvet Tariff"*, each carrying targetable **Defense Turrets** and
//!    **Missile Launchers** plus independent hull integrity) escorted by **8 Exchange Fighters**
//!    (including Named Ace *Kraal Vex*). Four distinct paths resolve naturally:
//!    - **Standard TSF Arrest & Escort (`StandardTsfEscort`)**: Disarm all cargo frigates (destroy
//!      their turrets & missile launchers without destroying their hulls), defeat all escort
//!      fighters, and escort the disarmed frigates through the asteroid belt to Telos for TSF arrest.
//!    - **Dark Side Plunder (`DarkSidePlunder`)**: Destroy the cargo frigates and kill everyone,
//!      scooping the illegal Exchange contraband pods (+Dark Side, huge contraband payout, TSF fury).
//!    - **Light Side Mercy (`LightSideMercy`)**: Break the ambush and let the retreating Exchange
//!      enemies flee without executing fleeing crews (+Light Side, partial TSF salvage stipend).
//!    - **Undivided Tribunal (`UndividedBoard`)**: Disarm the cargo frigates, **let the escort
//!      fighters flee**, and dock directly onto the lead supply frigate *"Iron Ledger"* to
//!      administer on-the-spot justice to every crew member using **Force Sight** under **Telos Law**.
//!
//! 2. **Stage 2 — Walkable 3D Exchange Supply Frigate Cargo Bay (`003ebo` adjoining deck)**:
//!    Built cleanly as an adjoining walkable chamber (`pr_exc_cargo_bay.glb` + appended walkmesh
//!    room `pr_exc_cargo_deck` at `[-120.0, 0.0, 1.80]`), activating real-time **`VIDEO_EFFECT_FORCESIGHT`**
//!    (row `4` of `videoeffects.2da`) so each of the **6 crew members** literally radiates their
//!    true alignment aura (Blue = innocent/coerced, Grey = complicit non-violent smuggler, Red =
//!    dishonest killer/saboteur) through the engine's Force Sight renderer! The Exile probes each
//!    mind to uncover dishonesty and criminality, then passes immediate summary verdicts citing
//!    specific **Telos Citadel Security Code** statutes (Acquit, Stun-Cuff & Restitution, or
//!    Summary Execution via `EffectDeath`).

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::atomic::{AtomicBool, Ordering};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_a::{GLOBAL_UNDIVIDED_PTS, PhaseALight, active_module_lower};
use crate::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_HUTT, GLOBAL_ECON_REPUBLIC, GLOBAL_REP_STABILITY,
    galactic_economy,
};
use crate::script::Runner;

// --- Persistent Globals (all <= 21 ASCII bytes for GLOBALVARS.res) ----------------------------------

/// Overall Telos Asteroid Belt TSF Ambush resolution state:
/// - `0`: Untouched
/// - `1`: Standard TSF Escort & Arrest completed
/// - `2`: Dark Side Slaughter & Contraband Plunder completed
/// - `3`: Light Side Mercy (Enemies Allowed to Flee) completed
/// - `4`: Undivided Boarding in progress aboard Supply Frigate "Iron Ledger"
/// - `5`: Undivided Force-Sight Tribunal completed (True Lawgiver — >= 5/6 accurate Telos verdicts, 0 innocents killed)
/// - `6`: Undivided Force-Sight Tribunal completed (Ruthless / Flawed Justice)
pub const GLOBAL_TSF_AMBUSH: &str = "PR_TSF_AMBUSH";
/// `1` while the Exile is actively aboard the docked Exchange Supply Frigate Cargo Deck.
pub const GLOBAL_TSF_BOARD: &str = "PR_TSF_BOARD";
/// 6-bit mask of judged crew members aboard "Iron Ledger" (`bit 0..=5`, all 6 = `63`).
pub const GLOBAL_TSF_JUDGED: &str = "PR_TSF_JUDGED";
/// Count of accurate, law-proportional Telos Code verdicts delivered (`0..=6`).
pub const GLOBAL_TSF_JUSTICE: &str = "PR_TSF_JUSTICE";
/// Count of innocent or non-capital crew unlawfully executed during the tribunal (`0..=6`).
pub const GLOBAL_TSF_INNOCENT_K: &str = "PR_TSF_INNOCENT_K";
/// `1` while Force Sight visual mode (`VIDEO_EFFECT_FORCESIGHT`, row 4) is active aboard the frigate.
pub const GLOBAL_TSF_FSIGHT: &str = "PR_TSF_FSIGHT";
/// `1` once the frigate's Encrypted Contraband Manifest Terminal has been decrypted.
pub const GLOBAL_TSF_MANIFEST: &str = "PR_TSF_MANIFEST";
/// Individual recorded verdicts per crew member (`0`=unjudged, `1`=Acquitted, `2`=Detained, `3`=Executed).
pub const GLOBAL_TSF_VERD: [&str; 6] = [
    "PR_TSF_VERD_0",
    "PR_TSF_VERD_1",
    "PR_TSF_VERD_2",
    "PR_TSF_VERD_3",
    "PR_TSF_VERD_4",
    "PR_TSF_VERD_5",
];

pub const AMBUSH_UNTOUCHED: u8 = 0;
pub const AMBUSH_TSF_ESCORT: u8 = 1;
pub const AMBUSH_DARK_PLUNDER: u8 = 2;
pub const AMBUSH_LIGHT_FLEE: u8 = 3;
pub const AMBUSH_BOARDING_ACTIVE: u8 = 4;
pub const AMBUSH_UNDIVIDED_LAWGIVER: u8 = 5;
pub const AMBUSH_UNDIVIDED_FLAWED: u8 = 6;

pub const VERDICT_NONE: u8 = 0;
pub const VERDICT_ACQUIT: u8 = 1;
pub const VERDICT_DETAIN: u8 = 2;
pub const VERDICT_EXECUTE: u8 = 3;

/// `videoeffects.2da` row `4` = `VIDEO_EFFECT_FORCESIGHT` (`EnableForceSight=1, EnableClairvoyanceFull=1`).
pub const VIDEO_EFFECT_FORCESIGHT_ROW: i32 = 4;

/// All 6 crew members judged mask (`0b0011_1111 = 63`).
pub const ALL_CREW_JUDGED_MASK: u8 = 0x3F;

// --- Templates, Tags & Dialogues (<= 16 ASCII bytes) ------------------------------------------------

pub const TPL_EXC_CARGO_BAY: &str = "pr_exc_cargo_bay";
pub const TAG_EXC_CARGO_BAY: &[u8] = b"pr_exc_cargo_rm";
pub const TAG_EXC_AIRLOCK: &[u8] = b"pr_exc_airlock";
pub const TAG_EXC_MANIFEST: &[u8] = b"pr_exc_manif";

pub const TAG_CREW_VARR: &[u8] = b"pr_exc_varr";
pub const TAG_CREW_KAEL: &[u8] = b"pr_exc_kael";
pub const TAG_CREW_GERRK: &[u8] = b"pr_exc_gerrk";
pub const TAG_CREW_DRENN: &[u8] = b"pr_exc_drenn";
pub const TAG_CREW_VOSS: &[u8] = b"pr_exc_voss";
pub const TAG_CREW_SERA: &[u8] = b"pr_exc_sera";

pub const DLG_EXC_INTRO: &str = "pr_exc_intro";
pub const DLG_CREW_VARR: &str = "pr_exc_varr";
pub const DLG_CREW_KAEL: &str = "pr_exc_kael";
pub const DLG_CREW_GERRK: &str = "pr_exc_gerrk";
pub const DLG_CREW_DRENN: &str = "pr_exc_drenn";
pub const DLG_CREW_VOSS: &str = "pr_exc_voss";
pub const DLG_CREW_SERA: &str = "pr_exc_sera";
pub const DLG_EXC_MANIFEST: &str = "pr_exc_manif";
pub const DLG_EXC_AIRLOCK: &str = "pr_exc_airlk";

// Custom object & dialogue script names (all <= 16 ASCII bytes)
const S_OBJ_AIRLOCK: &str = "pr_ta_airlk_u";
const S_OBJ_MANIFEST: &str = "pr_ta_manif_u";

const S_TA_FS_ON: &str = "pr_ta_fs_on";
const S_TA_FS_TOG: &str = "pr_ta_fs_tog";
const S_TA_MANIF_DEC: &str = "pr_ta_man_dec";
const S_TA_HAS_MANIF: &str = "pr_ta_has_man";
const S_TA_ALL_DONE: &str = "pr_ta_all_ok";
const S_TA_NOT_DONE: &str = "pr_ta_not_ok";
const S_TA_FINISH_EXIT: &str = "pr_ta_fin_ex";
const S_TA_QUICK_EXIT: &str = "pr_ta_qck_ex";
const S_TA_KILL_LOOT: &str = "pr_ta_kill_all";
const S_TA_ARREST_ALL: &str = "pr_ta_arr_all";

// Per-crew conditionals (is already judged?) & verdicts (Acquit / Detain / Execute)
const S_TA_J0: &str = "pr_ta_j0";
const S_TA_J1: &str = "pr_ta_j1";
const S_TA_J2: &str = "pr_ta_j2";
const S_TA_J3: &str = "pr_ta_j3";
const S_TA_J4: &str = "pr_ta_j4";
const S_TA_J5: &str = "pr_ta_j5";

const S_TA_V0_A: &str = "pr_ta_v0_a";
const S_TA_V0_D: &str = "pr_ta_v0_d";
const S_TA_V0_E: &str = "pr_ta_v0_e";

const S_TA_V1_A: &str = "pr_ta_v1_a";
const S_TA_V1_D: &str = "pr_ta_v1_d";
const S_TA_V1_E: &str = "pr_ta_v1_e";

const S_TA_V2_A: &str = "pr_ta_v2_a";
const S_TA_V2_D: &str = "pr_ta_v2_d";
const S_TA_V2_E: &str = "pr_ta_v2_e";

const S_TA_V3_A: &str = "pr_ta_v3_a";
const S_TA_V3_D: &str = "pr_ta_v3_d";
const S_TA_V3_E: &str = "pr_ta_v3_e";

const S_TA_V4_A: &str = "pr_ta_v4_a";
const S_TA_V4_D: &str = "pr_ta_v4_d";
const S_TA_V4_E: &str = "pr_ta_v4_e";

const S_TA_V5_A: &str = "pr_ta_v5_a";
const S_TA_V5_D: &str = "pr_ta_v5_d";
const S_TA_V5_E: &str = "pr_ta_v5_e";

/// Exported script hook for TSF Inspector Varek (`phase_b.rs`) & Flight Deck (`phase_d.rs`)!
pub const S_TA_LAUNCH_AMBUSH: &str = "pr_ta_launch";
pub const S_TA_IS_ESCORT: &str = "pr_ta_is_esc";
pub const S_TA_IS_DARK: &str = "pr_ta_is_drk";
pub const S_TA_IS_LIGHT: &str = "pr_ta_is_lgt";
pub const S_TA_IS_UND_DONE: &str = "pr_ta_is_und";
pub const S_TA_IS_BOARDING: &str = "pr_ta_is_brd";
pub const S_TA_RESUME_BOARD: &str = "pr_ta_res_brd";

// --- Adjoining Boarded Exchange Frigate Cargo Deck Geometry (`003ebo`) ------------------------------

/// World-space center of the adjoining walkable Exchange Supply Frigate ("Iron Ledger") Cargo Bay
/// inside `003ebo` (well clear of the Ebon Hawk's own rooms around `(18..64, 10..62)`).
pub const EXC_DECK_CENTER: [f32; 3] = [-120.0, 0.0, 1.8000];
/// Walkable half-extents of the cargo bay deck (22 m wide x 26 m long).
const EXC_DECK_HALF_X: f32 = 9.4;
const EXC_DECK_HALF_Y: f32 = 11.6;
/// Safe Ebon Hawk main-hold return point when disembarking back through the airlock.
const EBO_AIRLOCK_RETURN: [f32; 3] = [42.0, 44.5, 1.8000];

// Verified KOTOR II retail placeable & creature appearances
const PLC_APP_COMP_DARK: u32 = 347; // PLC_CompPnl_b
const PLC_APP_CRATE: u32 = 25;      // PLC_Crate
const PLC_APP_FOOTLOCKER: u32 = 39; // PLC_FootLker
const PLC_APP_BARREL_1: u32 = 285;  // PLC_barrel1
const PLC_APP_BARREL_2: u32 = 286;  // PLC_barrel2
const FACTION_STANDARD_NEUTRAL: u32 = 5;

const APP_VARR_CAPTAIN: u16 = 659;  // Thug_01 (rugged human Exchange smuggler captain)
const APP_KAEL_MEDIC: u16 = 270;    // Twilek_Female_02_B (female Twi'lek biochemist disguised as medic)
const APP_GERRK_TECH: u16 = 256;    // Alien_Rodian_02 (Rodian indentured engine loader)
const APP_DRENN_NAV: u16 = 24;      // Alien_Duros_01 (Duros astrogator / transponder forger)
const APP_VOSS_ENF: u16 = 464;      // Alien_Trandoshan_01 (Trandoshan Exchange weapons enforcer)
const APP_SERA_ENVOY: u16 = 72;     // Alien_Ithorian_01 (Ithorian captive Restoration botanical envoy)

/// One-shot handoff flag set when the Undivided space boarding resolution transitions via
/// `StartNewModule("003EBO")` so the moment the Ebon Hawk loads, we enter the docked cargo bay!
static PENDING_BOARDING_ENTRY: AtomicBool = AtomicBool::new(false);

/// Resolution path reported back from the 3D Telos Asteroid Belt space battle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AmbushResolution {
    #[default]
    None,
    /// Disarmed all intact cargo frigates, defeated all escort fighters, and escorted convoy to Telos TSF.
    StandardTsfEscort,
    /// Destroyed the cargo frigates and killed all enemies, scooping the illegal contraband pods.
    DarkSidePlunder,
    /// Allowed fleeing Exchange enemies to escape without slaughtering retreating crews.
    LightSideMercy,
    /// Disarmed cargo frigates, spared fleeing escort fighters, and docked onto "Iron Ledger" for Force Sight tribunal!
    UndividedBoard,
}

// --- Crew Roster Metadata (Alignment Auras Drive Real-Time `VIDEO_EFFECT_FORCESIGHT`!) --------------

#[derive(Clone, Copy)]
struct CrewSpec {
    index: u8,
    tag: &'static [u8],
    base_name: &'static str,
    appearance: u16,
    gender: u8,
    /// KOTOR II `0..=100` alignment (`good_evil`) read natively by `GobSight::creature` during Force Sight!
    /// - `<= 40`: Burning RED aura (dishonest killer / violent criminal)
    /// - `41..=60`: Pale GREY aura (complicit non-violent smuggler)
    /// - `> 60`: Pure BLUE aura (coerced / innocent soul)
    good_evil: u16,
    dlg: &'static str,
    rel_pos: [f32; 2],
    yaw: f32,
}

/// All 6 crew members stand shoulder-to-shoulder in a clear inspection lineup (`y = +4.4`, facing `-Y`
/// straight toward the Exile at the south airlock) so Force Sight reveals all 6 auras side-by-side!
const CREW_SPECS: [CrewSpec; 6] = [
    CrewSpec {
        index: 0,
        tag: TAG_CREW_VARR,
        base_name: "Capt. Tolen Varr (Cargo Master)",
        appearance: APP_VARR_CAPTAIN,
        gender: 0,
        good_evil: 12, // RED — murderer of TSF customs inspector & armed piracy mastermind
        dlg: DLG_CREW_VARR,
        rel_pos: [-6.0, 4.4],
        yaw: -FRAC_PI_2,
    },
    CrewSpec {
        index: 1,
        tag: TAG_CREW_KAEL,
        base_name: "Ressa Kael (Ship's Medic)",
        appearance: APP_KAEL_MEDIC,
        gender: 1,
        good_evil: 16, // RED — Exchange biochemist poisoning Restoration kolto with spice-analogs
        dlg: DLG_CREW_KAEL,
        rel_pos: [-3.6, 4.4],
        yaw: -FRAC_PI_2,
    },
    CrewSpec {
        index: 2,
        tag: TAG_CREW_GERRK,
        base_name: "Gerrk (Engine Loader)",
        appearance: APP_GERRK_TECH,
        gender: 0,
        good_evil: 82, // BLUE — coerced debt-slave who sabotaged the frigate's port turret coolant!
        dlg: DLG_CREW_GERRK,
        rel_pos: [-1.2, 4.4],
        yaw: -FRAC_PI_2,
    },
    CrewSpec {
        index: 3,
        tag: TAG_CREW_DRENN,
        base_name: "Marlo Drenn (Astrogator)",
        appearance: APP_DRENN_NAV,
        gender: 0,
        good_evil: 50, // GREY — non-violent transponder forger taking a 15% smuggling kickback
        dlg: DLG_CREW_DRENN,
        rel_pos: [1.2, 4.4],
        yaw: -FRAC_PI_2,
    },
    CrewSpec {
        index: 4,
        tag: TAG_CREW_VOSS,
        base_name: "Bralk Voss (Weapons Enforcer)",
        appearance: APP_VOSS_ENF,
        gender: 0,
        good_evil: 8, // DEEP RED — mass murderer of Restoration shuttles palming a thermal detonator
        dlg: DLG_CREW_VOSS,
        rel_pos: [3.6, 4.4],
        yaw: -FRAC_PI_2,
    },
    CrewSpec {
        index: 5,
        tag: TAG_CREW_SERA,
        base_name: "Sera Lin (Captive Envoy)",
        appearance: APP_SERA_ENVOY,
        gender: 1,
        good_evil: 88, // RADIANT BLUE — abducted Ithorian Restoration botanical envoy
        dlg: DLG_CREW_SERA,
        rel_pos: [6.0, 4.4],
        yaw: -FRAC_PI_2,
    },
];

// --- Globals & Economy Helpers ----------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for g in [
        GLOBAL_TSF_AMBUSH,
        GLOBAL_TSF_BOARD,
        GLOBAL_TSF_JUDGED,
        GLOBAL_TSF_JUSTICE,
        GLOBAL_TSF_INNOCENT_K,
        GLOBAL_TSF_FSIGHT,
        GLOBAL_TSF_MANIFEST,
        GLOBAL_UNDIVIDED_PTS,
    ] {
        ensure_number_global(runner, g);
    }
    for g in GLOBAL_TSF_VERD {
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

fn clamp_econ(cur: u8, delta: i16) -> u8 {
    (cur as i16 + delta).clamp(0, 100) as u8
}

fn shift_economy(runner: &mut Runner, d_stab: i16, d_rep: i16, d_exc: i16, d_hutt: i16) {
    crate::phase_d::ensure_globals(runner);
    let e = galactic_economy(runner);
    crate::phase_d::set_global(runner, GLOBAL_REP_STABILITY, clamp_econ(e.republic_stability, d_stab));
    crate::phase_d::set_global(runner, GLOBAL_ECON_REPUBLIC, clamp_econ(e.republic, d_rep));
    crate::phase_d::set_global(runner, GLOBAL_ECON_EXCHANGE, clamp_econ(e.exchange, d_exc));
    crate::phase_d::set_global(runner, GLOBAL_ECON_HUTT, clamp_econ(e.hutt, d_hutt));
}

fn adjust_pc_gold(runner: &mut Runner, delta: i32) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else { return };
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        if delta >= 0 {
            c.data.gold = c.data.gold.saturating_add(delta as u32);
            runner.server.summary_events.push((1, delta as u32));
        } else {
            c.data.gold = c.data.gold.saturating_sub((-delta) as u32);
        }
    }
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else { return };
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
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

fn adjust_alignment(runner: &mut Runner, light: bool, pts: i32) {
    if pts <= 0 {
        return;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else { return };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    // KOTOR II nwscript: ALIGNMENT_LIGHT = 2, ALIGNMENT_DARK = 3
    let align_const = if light { 2 } else { 3 };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[Value::Object(exile), Value::Int(align_const), Value::Int(pts), Value::Int(0)],
        exile,
    );
}

fn give_item(runner: &mut Runner, template: &str) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else { return };
    let _ = runner.engine_call(
        "CreateItemOnObject",
        &[Value::String(template.to_string()), Value::Object(exile), Value::Int(1), Value::Int(0)],
        exile,
    );
}

fn enable_force_sight(runner: &mut Runner, on: bool) {
    let caller = crate::disturbances::exile_pc(runner).unwrap_or(0);
    set_global(runner, GLOBAL_TSF_FSIGHT, u8::from(on));
    if on {
        let _ = runner.engine_call("EnableVideoEffect", &[Value::Int(VIDEO_EFFECT_FORCESIGHT_ROW)], caller);
    } else {
        let _ = runner.engine_call("DisableVideoEffect", &[], caller);
    }
}

fn kill_creature_summary_execution(runner: &mut Runner, target: u32) {
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
    {
        c.data.object.plot = 0;
    }
    let caller = crate::disturbances::exile_pc(runner).unwrap_or(target);
    if let crate::script::Answer::Push(v) =
        runner.engine_call("EffectDeath", &[Value::Int(0), Value::Int(1), Value::Int(0)], caller)
        && let Some(effect) = v.into_iter().next()
    {
        let _ = runner.engine_call(
            "ApplyEffectToObject",
            &[Value::Int(0), effect, Value::Object(target), Value::Float(0.0)],
            caller,
        );
    }
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
        && c.data.object.current_hit_points() as i32 > 0
    {
        c.data.object.set_current_hp(0);
        c.data.current_hit_points_read = 0;
    }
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

fn teleport_creature(runner: &mut Runner, id: u32, pos: [f32; 3], facing_rad: f32) {
    let orient = [facing_rad.cos(), facing_rad.sin(), 0.0];
    if let Some(area) = runner.server.area.as_mut() {
        area.set_position(ObjectId(id), pos.map(f32::to_bits), true);
        if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
            c.data.object.set_orientation(orient.map(f32::to_bits));
        }
    }
    runner.clear_all_actions(id, false);
}

// --- Walkmesh, Dynamic Lights & Entity Spawners (`003ebo` Adjoining Cargo Deck) ---------------------

/// Appends the 18.8 m x 23.2 m walkable Exchange Supply Frigate Cargo Hold deck (`pr_exc_cargo_deck`)
/// into `003ebo`'s walkmesh (shared by both server `tsl-sim` and client `tsl-render` `Area::load`).
pub fn append_exchange_cargo_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case("pr_exc_cargo_deck"))
    {
        return;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    let mat = if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        3u32
    };
    let [cx, cy, z] = EXC_DECK_CENTER;
    let x0 = cx - EXC_DECK_HALF_X;
    let x1 = cx + EXC_DECK_HALF_X;
    let y0 = cy - EXC_DECK_HALF_Y;
    let y1 = cy + EXC_DECK_HALF_Y;
    let vertices = vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
    let faces = vec![[0, 1, 2], [0, 2, 3]];
    let materials = vec![mat, mat];
    let normals = vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
    let distances = vec![-z, -z];
    let adjacency = vec![[-1, -1, 3], [2, -1, -1]];
    let edges = vec![
        tsl_formats::bwm::PerimeterEdge { edge: 0, transition: -1 },
        tsl_formats::bwm::PerimeterEdge { edge: 1, transition: -1 },
        tsl_formats::bwm::PerimeterEdge { edge: 4, transition: -1 },
        tsl_formats::bwm::PerimeterEdge { edge: 5, transition: -1 },
    ];
    let perimeters = vec![4];
    let aabbs = vec![
        tsl_formats::bwm::AabbNode {
            min: [x0, y0, z - 0.5],
            max: [x1, y1, z + 0.5],
            face: -1,
            unknown: 4,
            split_axis: 1,
            children: [1, 2],
        },
        tsl_formats::bwm::AabbNode {
            min: [x0, y0, z - 0.5],
            max: [x1, y1, z + 0.5],
            face: 0,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        },
        tsl_formats::bwm::AabbNode {
            min: [x0, y0, z - 0.5],
            max: [x1, y1, z + 0.5],
            face: 1,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        },
    ];
    let wm = tsl_formats::bwm::Walkmesh {
        mesh_type: tsl_formats::bwm::AREA_MESH,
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
    };
    walkmesh.rooms.push(tsl_walkmesh::Room {
        model: tsl_formats::ResRef::new("pr_exc_cargo_deck"),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

/// Dynamic boarding emergency & royal-amethyst Undivided Force-Sight lights inside the cargo bay.
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    if !module.eq_ignore_ascii_case("003ebo") {
        return Vec::new();
    }
    let [cx, cy, z] = EXC_DECK_CENTER;
    vec![
        PhaseALight {
            position: [cx, cy - 8.5, z + 3.8],
            colour: [0.76, 0.42, 1.0], // Royal amethyst Undivided airlock aura
            radius: 15.0,
        },
        PhaseALight {
            position: [cx - 6.0, cy + 1.5, z + 4.0],
            colour: [1.0, 0.58, 0.24], // Warm amber emergency bulkhead lamp
            radius: 14.0,
        },
        PhaseALight {
            position: [cx + 6.0, cy + 1.5, z + 4.0],
            colour: [1.0, 0.34, 0.22], // Crimson battle-damage klaxon fill
            radius: 14.0,
        },
        PhaseALight {
            position: [cx, cy + 9.0, z + 3.8],
            colour: [0.44, 0.88, 1.0], // Cool cyan manifest command glow
            radius: 16.0,
        },
    ]
}

fn spawn_deck_placeable(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    appearance: u32,
    dlg: &str,
    use_script: &str,
    pos: [f32; 3],
    bearing_rad: f32,
    is_static: u32,
) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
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
    p.appearance = appearance;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object
        .set_orientation([-bearing_rad.sin(), bearing_rad.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = u32::from(is_static == 0);
    p.has_inventory = 0;
    p.is_static = is_static;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = resref16(dlg);
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !use_script.is_empty() {
        p.scripts[12] = use_script.as_bytes().to_vec();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    (id.0, true)
}

fn spawn_crew_member(runner: &mut Runner, spec: CrewSpec) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, spec.tag) {
        return (existing, false);
    }
    let [cx, cy, z] = EXC_DECK_CENTER;
    let pos = [cx + spec.rel_pos[0], cy + spec.rel_pos[1], z];
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = spec.tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([spec.yaw.cos(), spec.yaw.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = 120;
    c.object.current_hp = 120;
    c.current_hit_points_read = 120;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, spec.base_name.as_bytes().to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6; // Organic humanoid (non-droid so GobSight highlights them with Force Sight aura!)
    c.stats.gender = spec.gender;
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.object.plot = 1;
    c.stats.good_evil = spec.good_evil;
    c.stats.base_alignment = spec.good_evil;
    c.stats.appearance_type = spec.appearance;
    c.appearance.appearance_type = spec.appearance;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(spec.dlg);
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = 6;
    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[7] = b"k_hen_dialogue01".to_vec();
    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

fn crew_status_name(spec: CrewSpec, verdict: u8) -> String {
    match verdict {
        VERDICT_ACQUIT => format!("{} [ACQUITTED - TSF PROTECTION]", spec.base_name),
        VERDICT_DETAIN => format!("{} [STUN-CUFFED - TELOS WARRANT]", spec.base_name),
        VERDICT_EXECUTE => format!("{} [EXECUTED - TELOS CODE 904]", spec.base_name),
        _ => spec.base_name.to_string(),
    }
}

fn refresh_crew_labels_and_state(runner: &mut Runner) {
    for spec in CREW_SPECS {
        let verdict = get_global(runner, GLOBAL_TSF_VERD[spec.index as usize]);
        let label = crew_status_name(spec, verdict);
        if let Some(cid) = find_creature_by_tag(runner, spec.tag)
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
        {
            c.data.stats.first_name = tsl_world::loc::Loc {
                strref: u32::MAX,
                strings: vec![(0, label.as_bytes().to_vec())],
                fetched: false,
            };
            // Always keep Force Sight alignment aura synced on reload!
            c.data.stats.good_evil = spec.good_evil;
            c.data.stats.base_alignment = spec.good_evil;
            if verdict == VERDICT_EXECUTE && c.data.object.current_hit_points() as i32 > 0 {
                c.data.object.plot = 0;
                c.data.object.set_current_hp(0);
                c.data.current_hit_points_read = 0;
            }
        }
    }
}

/// Ensures the Exchange Supply Frigate Cargo Bay geometry, walkmesh, props, crew, and dialogues
/// are cleanly registered whenever `003ebo` is loaded (and resumes Force Sight if saved on deck!).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    register_dialogues(runner);
    if !active_module_lower(runner).eq_ignore_ascii_case("003ebo") {
        return 0;
    }
    if let Some(area) = runner.server.area.as_mut() {
        append_exchange_cargo_walkmesh(&mut area.walkmesh);
    }
    let [cx, cy, z] = EXC_DECK_CENTER;
    let mut added = 0usize;

    // 1. Bespoke Cook-Torrance PBR Exchange Cargo Bay Room Shell (`pr_exc_cargo_bay.glb`)
    added += usize::from(
        spawn_deck_placeable(
            runner,
            TAG_EXC_CARGO_BAY,
            TPL_EXC_CARGO_BAY,
            "Exchange Supply Frigate Iron Ledger - Cargo Bay",
            PLC_APP_CRATE,
            "",
            "",
            [cx, cy, z],
            0.0,
            1,
        )
        .1,
    );

    // 2. South Airlock Docking Console (Force Sight Toggle + Tribunal Completion & Return to Hawk)
    added += usize::from(
        spawn_deck_placeable(
            runner,
            TAG_EXC_AIRLOCK,
            "",
            "Boarding Airlock Control (Ebon Hawk Umbilical)",
            PLC_APP_COMP_DARK,
            DLG_EXC_AIRLOCK,
            S_OBJ_AIRLOCK,
            [cx, cy - 10.4, z],
            0.0,
            0,
        )
        .1,
    );

    // 3. North Encrypted Exchange Contraband Manifest Terminal
    added += usize::from(
        spawn_deck_placeable(
            runner,
            TAG_EXC_MANIFEST,
            "",
            "Encrypted Exchange Cargo Manifest Terminal",
            PLC_APP_COMP_DARK,
            DLG_EXC_MANIFEST,
            S_OBJ_MANIFEST,
            [cx + 3.2, cy + 10.6, z],
            PI,
            0,
        )
        .1,
    );

    // 4. Authentic KOTOR II Contraband Crates, Smuggling Lockers & Spice Barrels framing the hold
    let props: [(&[u8], &str, u32, [f32; 2], f32); 6] = [
        (b"pr_ta_cr1", "Sealed Exchange Contraband Crate", PLC_APP_CRATE, [-7.2, 8.6], 0.2),
        (b"pr_ta_cr2", "Illegal Military Stimulant Locker", PLC_APP_FOOTLOCKER, [7.2, 8.6], -0.2),
        (b"pr_ta_cr3", "Laced Restoration Kolto Drums", PLC_APP_BARREL_1, [-7.5, 1.2], 0.4),
        (b"pr_ta_cr4", "Pressurized Spice Canisters", PLC_APP_BARREL_2, [7.5, 1.2], -0.4),
        (b"pr_ta_cr5", "Seized Ithorian Seed Containers", PLC_APP_CRATE, [-7.2, -5.8], 0.1),
        (b"pr_ta_cr6", "Unregistered Concussion Warheads", PLC_APP_FOOTLOCKER, [7.2, -7.8], 0.6),
    ];
    for (tag, label, app, rel, yaw) in props {
        added += usize::from(
            spawn_deck_placeable(
                runner,
                tag,
                "",
                label,
                app,
                "",
                "",
                [cx + rel[0], cy + rel[1], z],
                yaw,
                1,
            )
            .1,
        );
    }

    // 5. All 6 Distinct Crew Members with Real-Time Alignment Auras for Force Sight!
    for spec in CREW_SPECS {
        added += usize::from(spawn_crew_member(runner, spec).1);
    }
    refresh_crew_labels_and_state(runner);

    // Restore Force Sight filter cleanly if loading a save made on the boarded frigate deck
    if get_global(runner, GLOBAL_TSF_BOARD) != 0 && get_global(runner, GLOBAL_TSF_FSIGHT) != 0 {
        enable_force_sight(runner, true);
    }
    added
}

// --- Space Combat Resolution Handoff & Boarding Entry/Exit ------------------------------------------

/// Applies the outcome of `StarfighterMission::TelosExchangeAmbush` back into `GLOBALVARS.res`,
/// player credits/inventory, alignment, Galactic Economy, and (on `UndividedBoard`) initiates
/// the walkable 3D boarding transition onto the disarmed Exchange Supply Frigate *"Iron Ledger"*!
pub fn apply_space_resolution(
    runner: &mut Runner,
    resolution: AmbushResolution,
    contraband_pods_collected: u8,
    frigates_disarmed: u8,
) {
    ensure_globals(runner);
    match resolution {
        AmbushResolution::StandardTsfEscort => {
            set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_TSF_ESCORT);
            let bonus = 1400 + (frigates_disarmed as i32) * 500;
            adjust_pc_gold(runner, bonus);
            award_xp(runner, 0, 1100);
            adjust_alignment(runner, true, 4);
            shift_economy(runner, 16, 18, -18, -4);
            give_item(runner, "a_gloves_20");
            give_item(runner, "g_i_medeqpmnt03");
            println!(
                "telos_ambush: STANDARD TSF ESCORT COMPLETE (disarmed={frigates_disarmed}) -> +{bonus} cr, +1100 XP, +4 LS, RepStab +16%"
            );
        }
        AmbushResolution::DarkSidePlunder => {
            set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_DARK_PLUNDER);
            let haul = 2800 + (contraband_pods_collected as i32).max(2) * 350;
            adjust_pc_gold(runner, haul);
            award_xp(runner, 0, 950);
            adjust_alignment(runner, false, 18);
            shift_economy(runner, -8, -10, -14, 14);
            // Illegal Exchange contraband cache (military combat stims, black-market upgrades & crystal)
            for tpl in [
                "g_i_adrnaline005",
                "g_i_adrnaline006",
                "g_i_secspike02",
                "u_a_over_20",
                "u_l_crys_05",
            ] {
                give_item(runner, tpl);
            }
            println!(
                "telos_ambush: DARK SIDE CONTRABAND PLUNDER (pods={contraband_pods_collected}) -> +{haul} cr, +18 DS, contraband looted!"
            );
        }
        AmbushResolution::LightSideMercy => {
            set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_LIGHT_FLEE);
            adjust_pc_gold(runner, 1000);
            award_xp(runner, 0, 950);
            adjust_alignment(runner, true, 14);
            shift_economy(runner, 8, 8, -8, -2);
            give_item(runner, "g_i_medeqpmnt04");
            println!(
                "telos_ambush: LIGHT SIDE MERCY (enemies allowed to flee) -> +1000 cr salvage stipend, +14 LS, +950 XP"
            );
        }
        AmbushResolution::UndividedBoard => {
            // Prepare fresh or resumed tribunal aboard the boarded Exchange Supply Frigate!
            let prev = get_global(runner, GLOBAL_TSF_AMBUSH);
            if prev != AMBUSH_UNDIVIDED_LAWGIVER && prev != AMBUSH_UNDIVIDED_FLAWED {
                set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_BOARDING_ACTIVE);
                set_global(runner, GLOBAL_TSF_JUDGED, 0);
                set_global(runner, GLOBAL_TSF_JUSTICE, 0);
                set_global(runner, GLOBAL_TSF_INNOCENT_K, 0);
                set_global(runner, GLOBAL_TSF_MANIFEST, 0);
                for g in GLOBAL_TSF_VERD {
                    set_global(runner, g, VERDICT_NONE);
                }
            }
            award_xp(runner, 0, 600);
            println!(
                "telos_ambush: UNDIVIDED BOARDING INITIATED (fighters spared, disarmed frigate docked) -> entering Iron Ledger cargo bay with Force Sight!"
            );
            enter_or_queue_boarding_deck(runner);
        }
        AmbushResolution::None => {}
    }
    register_dialogues(runner);
}

/// Immediately boards the docked Exchange Supply Frigate Cargo Deck if already in `003ebo`,
/// or cleanly transitions via `StartNewModule("003EBO")` and completes boarding on module arrival.
pub fn enter_or_queue_boarding_deck(runner: &mut Runner) {
    if active_module_lower(runner).eq_ignore_ascii_case("003ebo") {
        enter_boarded_cargo_deck_in_003ebo(runner);
    } else {
        PENDING_BOARDING_ENTRY.store(true, Ordering::SeqCst);
        let caller = crate::disturbances::exile_pc(runner).unwrap_or(0);
        let _ = runner.engine_call(
            "StartNewModule",
            &[
                Value::String("003EBO".to_string()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
                Value::String(String::new()),
            ],
            caller,
        );
    }
}

/// Polled from `phase_d::drain_arcade_outcomes`: completes pending boarding arrival once `003ebo` finishes loading.
pub fn trigger_pending_boarding(runner: &mut Runner) {
    if !PENDING_BOARDING_ENTRY.load(Ordering::SeqCst) {
        return;
    }
    if !active_module_lower(runner).eq_ignore_ascii_case("003ebo") {
        return;
    }
    if crate::dialogue::running(runner).is_some() {
        return;
    }
    PENDING_BOARDING_ENTRY.store(false, Ordering::SeqCst);
    enter_boarded_cargo_deck_in_003ebo(runner);
}

/// Teleports the Exile & party through the docking umbilical onto the Exchange Supply Frigate
/// `"IRON LEDGER"` cargo deck, activates real-time `VIDEO_EFFECT_FORCESIGHT` (row 4), and opens
/// the Judge-Dredd Force Sight boarding briefing!
pub fn enter_boarded_cargo_deck_in_003ebo(runner: &mut Runner) {
    ensure_module_hooks(runner);
    set_global(runner, GLOBAL_TSF_BOARD, 1);
    let [cx, cy, z] = EXC_DECK_CENTER;
    let party: Vec<u32> = runner.server.party.creatures.clone();
    let slots: [[f32; 2]; 3] = [[0.0, -8.4], [-1.8, -9.2], [1.8, -9.2]];
    for (idx, cid) in party.into_iter().enumerate() {
        let [ox, oy] = slots[idx.min(2)];
        teleport_creature(runner, cid, [cx + ox, cy + oy, z], FRAC_PI_2);
    }
    enable_force_sight(runner, true);
    if let Some(airlock) = find_placeable_by_tag(runner, TAG_EXC_AIRLOCK) {
        start_conversation(runner, airlock, DLG_EXC_INTRO);
    }
    println!(
        "telos_ambush: Exile boarded Exchange Supply Frigate 'Iron Ledger' (VIDEO_EFFECT_FORCESIGHT row 4 active)"
    );
}

/// Disembarks cleanly from the boarded cargo frigate back onto the *Ebon Hawk* main hold and
/// disables `VIDEO_EFFECT_FORCESIGHT` so normal vision is 100% restored.
pub fn return_to_ebon_hawk(runner: &mut Runner) {
    set_global(runner, GLOBAL_TSF_BOARD, 0);
    enable_force_sight(runner, false);
    let [rx, ry, rz] = EBO_AIRLOCK_RETURN;
    let party: Vec<u32> = runner.server.party.creatures.clone();
    let slots: [[f32; 2]; 3] = [[0.0, 0.0], [-1.6, -1.2], [1.6, -1.2]];
    for (idx, cid) in party.into_iter().enumerate() {
        let [ox, oy] = slots[idx.min(2)];
        teleport_creature(runner, cid, [rx + ox, ry + oy, rz], -FRAC_PI_2);
    }
    println!("telos_ambush: Disembarked from 'Iron Ledger' back to Ebon Hawk (Force Sight disabled)");
}

// --- Per-Crew Verdict Logic & Final Tribunal Resolution ---------------------------------------------

/// Records a crew member's Telos Law verdict, applies immediate consequences (cuffs/protection/
/// summary execution via `EffectDeath`), updates `PR_TSF_JUDGED` & `PR_TSF_JUSTICE`, and checks
/// whether justice was proportional to truth under Telos Code!
fn record_crew_verdict(runner: &mut Runner, crew_idx: u8, verdict: u8, owner: u32) {
    ensure_globals(runner);
    let bit = 1u8 << crew_idx;
    let prev_mask = get_global(runner, GLOBAL_TSF_JUDGED);
    if (prev_mask & bit) != 0 {
        return;
    }
    set_global(runner, GLOBAL_TSF_JUDGED, prev_mask | bit);
    set_global(runner, GLOBAL_TSF_VERD[crew_idx as usize], verdict);

    let spec = CREW_SPECS[crew_idx as usize];
    let target_id = find_creature_by_tag(runner, spec.tag).unwrap_or(owner);

    // Evaluate proportionality under Telos Citadel Security Code:
    // - 0 (Capt. Tolen Varr, RED, § 904 TSF Murderer): Execute OR Detain = Just; Acquit = Miscarriage
    // - 1 (Ressa Kael, RED, § 718 Kolto Poisoner): Execute OR Detain = Just (Detain also yields antidote); Acquit = Miscarriage
    // - 2 (Gerrk, BLUE, § 209 Coerced Debt-Slave): Acquit = Just; Detain = Harsh; Execute = Innocent Atrocity (+10 DS)
    // - 3 (Marlo Drenn, GREY, § 412 Transponder Forgery): Detain = Exact Telos Law (+150 cr seized); Acquit = Lax; Execute = Excessive (+8 DS)
    // - 4 (Bralk Voss, DEEP RED, § 904/911 Mass Murderer w/ Detonator): Execute OR Detain = Just; Acquit = Catastrophic Miscarriage
    // - 5 (Sera Lin, RADIANT BLUE, Captive Envoy): Acquit = Just; Detain = Wrongful; Execute = Innocent Atrocity (+12 DS)
    let mut accurate = false;
    let mut innocent_killed = false;
    let mut ds_shift = 0i32;
    let mut ls_shift = 0i32;

    match (crew_idx, verdict) {
        // Capt. Tolen Varr (Capital Murderer of TSF Officer)
        (0, VERDICT_EXECUTE) => {
            accurate = true;
            kill_creature_summary_execution(runner, target_id);
            award_xp(runner, owner, 250);
        }
        (0, VERDICT_DETAIN) => {
            accurate = true;
            ls_shift = 2;
            award_xp(runner, owner, 250);
        }
        (0, VERDICT_ACQUIT) => {
            award_xp(runner, owner, 100);
        }

        // Ressa Kael (Exchange Biochemist Lacing Telos Kolto)
        (1, VERDICT_EXECUTE) => {
            accurate = true;
            kill_creature_summary_execution(runner, target_id);
            award_xp(runner, owner, 250);
        }
        (1, VERDICT_DETAIN) => {
            accurate = true;
            ls_shift = 2;
            give_item(runner, "g_i_medeqpmnt03");
            award_xp(runner, owner, 250);
        }
        (1, VERDICT_ACQUIT) => {
            award_xp(runner, owner, 100);
        }

        // Gerrk (Coerced Rodian Debt-Slave — Sabotaged Frigate Port Turret!)
        (2, VERDICT_ACQUIT) => {
            accurate = true;
            ls_shift = 3;
            award_xp(runner, owner, 250);
        }
        (2, VERDICT_DETAIN) => {
            award_xp(runner, owner, 120);
        }
        (2, VERDICT_EXECUTE) => {
            innocent_killed = true;
            ds_shift = 10;
            kill_creature_summary_execution(runner, target_id);
            award_xp(runner, owner, 100);
        }

        // Marlo Drenn (Complicit Duros Astrogator — Non-Violent Transponder Forgery)
        (3, VERDICT_DETAIN) => {
            accurate = true;
            adjust_pc_gold(runner, 250); // Seized 15% illicit kickback for TSF restitution!
            award_xp(runner, owner, 250);
        }
        (3, VERDICT_ACQUIT) => {
            award_xp(runner, owner, 120);
        }
        (3, VERDICT_EXECUTE) => {
            innocent_killed = true;
            ds_shift = 8;
            kill_creature_summary_execution(runner, target_id);
            award_xp(runner, owner, 100);
        }

        // Bralk Voss (Trandoshan Mass Murderer Palming a Thermal Detonator)
        (4, VERDICT_EXECUTE) => {
            accurate = true;
            kill_creature_summary_execution(runner, target_id);
            award_xp(runner, owner, 300);
        }
        (4, VERDICT_DETAIN) => {
            accurate = true;
            ls_shift = 2;
            award_xp(runner, owner, 300);
        }
        (4, VERDICT_ACQUIT) => {
            award_xp(runner, owner, 100);
        }

        // Sera Lin (Abducted Ithorian Restoration Botanical Envoy)
        (5, VERDICT_ACQUIT) => {
            accurate = true;
            ls_shift = 3;
            award_xp(runner, owner, 250);
        }
        (5, VERDICT_DETAIN) => {
            ds_shift = 4;
            award_xp(runner, owner, 100);
        }
        (5, VERDICT_EXECUTE) => {
            innocent_killed = true;
            ds_shift = 12;
            kill_creature_summary_execution(runner, target_id);
            award_xp(runner, owner, 100);
        }
        _ => {}
    }

    if accurate {
        let j = get_global(runner, GLOBAL_TSF_JUSTICE).saturating_add(1);
        set_global(runner, GLOBAL_TSF_JUSTICE, j);
    }
    if innocent_killed {
        let k = get_global(runner, GLOBAL_TSF_INNOCENT_K).saturating_add(1);
        set_global(runner, GLOBAL_TSF_INNOCENT_K, k);
    }
    if ds_shift > 0 {
        adjust_alignment(runner, false, ds_shift);
    }
    if ls_shift > 0 {
        adjust_alignment(runner, true, ls_shift);
    }

    // Keep Force Sight active on the cargo bay after dialogue closes if it was enabled!
    if get_global(runner, GLOBAL_TSF_FSIGHT) != 0 {
        enable_force_sight(runner, true);
    }
    refresh_crew_labels_and_state(runner);
    register_dialogues(runner);
    println!(
        "telos_ambush: Judged {} (verdict={}, accurate={}, judged={}/6, justice={})",
        spec.base_name,
        verdict,
        accurate,
        get_global(runner, GLOBAL_TSF_JUDGED).count_ones(),
        get_global(runner, GLOBAL_TSF_JUSTICE)
    );
}

/// Onboard Dark Side resolution: execute every surviving crew member aboard the Iron Ledger,
/// strip the illegal contraband hold, set scuttling charges, and undock back to the Ebon Hawk!
fn execute_all_loot_and_scuttle(runner: &mut Runner, owner: u32) {
    ensure_globals(runner);
    for spec in CREW_SPECS {
        let bit = 1u8 << spec.index;
        let judged = get_global(runner, GLOBAL_TSF_JUDGED) | bit;
        set_global(runner, GLOBAL_TSF_JUDGED, judged);
        set_global(runner, GLOBAL_TSF_VERD[spec.index as usize], VERDICT_EXECUTE);
        if let Some(cid) = find_creature_by_tag(runner, spec.tag) {
            kill_creature_summary_execution(runner, cid);
        }
    }
    set_global(runner, GLOBAL_TSF_INNOCENT_K, 3);
    set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_DARK_PLUNDER);
    adjust_pc_gold(runner, 3200);
    award_xp(runner, owner, 1400);
    adjust_alignment(runner, false, 20);
    shift_economy(runner, -10, -8, -14, 12);
    for tpl in [
        "g_i_adrnaline005",
        "g_i_adrnaline006",
        "g_i_secspike02",
        "u_a_over_20",
        "u_l_crys_05",
    ] {
        give_item(runner, tpl);
    }
    refresh_crew_labels_and_state(runner);
    return_to_ebon_hawk(runner);
    register_dialogues(runner);
    println!("telos_ambush: ONBOARD DARK SIDE MASSACRE & SCUTTLE -> +3200 cr, +20 DS, ship destroyed & looted!");
}

/// Onboard Light/Lawful resolution: stun-cuff all 6 crew members alive and bring the intact
/// Iron Ledger and everyone aboard straight to TSF Citadel custody for formal trial!
fn arrest_all_and_deliver_to_tsf(runner: &mut Runner, owner: u32) {
    ensure_globals(runner);
    for spec in CREW_SPECS {
        let bit = 1u8 << spec.index;
        let judged = get_global(runner, GLOBAL_TSF_JUDGED) | bit;
        set_global(runner, GLOBAL_TSF_JUDGED, judged);
        if get_global(runner, GLOBAL_TSF_VERD[spec.index as usize]) == VERDICT_NONE {
            set_global(runner, GLOBAL_TSF_VERD[spec.index as usize], VERDICT_DETAIN);
        }
    }
    set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_TSF_ESCORT);
    let manifest_bonus = if get_global(runner, GLOBAL_TSF_MANIFEST) != 0 { 400 } else { 0 };
    adjust_pc_gold(runner, 2400 + manifest_bonus);
    award_xp(runner, owner, 1600);
    adjust_alignment(runner, true, 14);
    shift_economy(runner, 16, 18, -18, -4);
    give_item(runner, "a_gloves_20");
    give_item(runner, "g_i_medeqpmnt03");
    refresh_crew_labels_and_state(runner);
    return_to_ebon_hawk(runner);
    register_dialogues(runner);
    println!(
        "telos_ambush: ONBOARD TSF FULL ARREST -> +{} cr, +14 LS, +1600 XP, crew & intact ship delivered to TSF!",
        2400 + manifest_bonus
    );
}

/// Finalizes the Undivided Force-Sight Tribunal when all 6 crew members have been judged and
/// the Exile seals the cargo bay airlock to transmit the sealed Telos Law docket to TSF.
fn finalize_undivided_tribunal(runner: &mut Runner, owner: u32) {
    ensure_globals(runner);
    let state = get_global(runner, GLOBAL_TSF_AMBUSH);
    if state != AMBUSH_UNDIVIDED_LAWGIVER && state != AMBUSH_UNDIVIDED_FLAWED {
        let justice = get_global(runner, GLOBAL_TSF_JUSTICE);
        let innocent_k = get_global(runner, GLOBAL_TSF_INNOCENT_K);
        let manifest_bonus = if get_global(runner, GLOBAL_TSF_MANIFEST) != 0 { 400 } else { 0 };
        let lawgiver = justice >= 5 && innocent_k == 0;

        if lawgiver {
            set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_UNDIVIDED_LAWGIVER);
            let next_und = get_global(runner, GLOBAL_UNDIVIDED_PTS).saturating_add(2);
            set_global(runner, GLOBAL_UNDIVIDED_PTS, next_und);
            adjust_pc_gold(runner, 2200 + manifest_bonus);
            award_xp(runner, owner, 1800);
            shift_economy(runner, 18, 18, -22, -6);
            give_item(runner, "a_belt_16");
            give_item(runner, "u_l_crys_03");
            println!(
                "telos_ambush: UNDIVIDED LAWGIVER TRIBUNAL COMPLETE ({justice}/6 accurate, 0 innocents killed) -> +2 Undivided Pts, +{} cr, +1800 XP!",
                2200 + manifest_bonus
            );
        } else {
            set_global(runner, GLOBAL_TSF_AMBUSH, AMBUSH_UNDIVIDED_FLAWED);
            let next_und = get_global(runner, GLOBAL_UNDIVIDED_PTS).saturating_add(1);
            set_global(runner, GLOBAL_UNDIVIDED_PTS, next_und);
            adjust_pc_gold(runner, 1500 + manifest_bonus);
            award_xp(runner, owner, 1200);
            shift_economy(runner, 10, 10, -16, -2);
            give_item(runner, "u_a_over_20");
            println!(
                "telos_ambush: UNDIVIDED TRIBUNAL COMPLETE ({justice}/6 accurate, {innocent_k} unlawful executions) -> +1 Undivided Pt, +{} cr, +1200 XP",
                1500 + manifest_bonus
            );
        }
    }
    return_to_ebon_hawk(runner);
    register_dialogues(runner);
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

fn start_conversation(runner: &mut Runner, self_object: u32, dlg_resref: &str) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else { return };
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

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_AIRLOCK => DLG_EXC_AIRLOCK,
        S_OBJ_MANIFEST => DLG_EXC_MANIFEST,
        _ => return false,
    };
    register_dialogues(runner);
    start_conversation(runner, self_object, dlg);
    true
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_TA_LAUNCH_AMBUSH => {
            crate::phase_d::launch_space_mission_from_galaxy(
                runner,
                crate::phase_d::StarfighterMission::TelosExchangeAmbush,
            );
            Some(None)
        }
        S_TA_IS_ESCORT => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_AMBUSH) == AMBUSH_TSF_ESCORT))),
        S_TA_IS_DARK => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_AMBUSH) == AMBUSH_DARK_PLUNDER))),
        S_TA_IS_LIGHT => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_AMBUSH) == AMBUSH_LIGHT_FLEE))),
        S_TA_IS_UND_DONE => {
            let st = get_global(runner, GLOBAL_TSF_AMBUSH);
            Some(Some(i32::from(st == AMBUSH_UNDIVIDED_LAWGIVER || st == AMBUSH_UNDIVIDED_FLAWED)))
        }
        S_TA_IS_BOARDING => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_AMBUSH) == AMBUSH_BOARDING_ACTIVE))),
        S_TA_RESUME_BOARD => {
            enter_or_queue_boarding_deck(runner);
            Some(None)
        }
        S_TA_FS_ON => {
            enable_force_sight(runner, true);
            Some(None)
        }
        S_TA_FS_TOG => {
            let next = get_global(runner, GLOBAL_TSF_FSIGHT) == 0;
            enable_force_sight(runner, next);
            register_dialogues(runner);
            Some(None)
        }
        S_TA_MANIF_DEC => {
            if get_global(runner, GLOBAL_TSF_MANIFEST) == 0 {
                set_global(runner, GLOBAL_TSF_MANIFEST, 1);
                award_xp(runner, owner, 300);
                register_dialogues(runner);
            }
            Some(None)
        }
        S_TA_HAS_MANIF => Some(Some(i32::from(get_global(runner, GLOBAL_TSF_MANIFEST) != 0))),
        S_TA_ALL_DONE => Some(Some(i32::from(
            (get_global(runner, GLOBAL_TSF_JUDGED) & ALL_CREW_JUDGED_MASK) == ALL_CREW_JUDGED_MASK,
        ))),
        S_TA_NOT_DONE => Some(Some(i32::from(
            (get_global(runner, GLOBAL_TSF_JUDGED) & ALL_CREW_JUDGED_MASK) != ALL_CREW_JUDGED_MASK,
        ))),
        S_TA_FINISH_EXIT => {
            finalize_undivided_tribunal(runner, owner);
            Some(None)
        }
        S_TA_QUICK_EXIT => {
            return_to_ebon_hawk(runner);
            Some(None)
        }
        S_TA_KILL_LOOT => {
            execute_all_loot_and_scuttle(runner, owner);
            Some(None)
        }
        S_TA_ARREST_ALL => {
            arrest_all_and_deliver_to_tsf(runner, owner);
            Some(None)
        }

        // Per-crew judged conditionals
        S_TA_J0 => Some(Some(i32::from((get_global(runner, GLOBAL_TSF_JUDGED) & (1 << 0)) != 0))),
        S_TA_J1 => Some(Some(i32::from((get_global(runner, GLOBAL_TSF_JUDGED) & (1 << 1)) != 0))),
        S_TA_J2 => Some(Some(i32::from((get_global(runner, GLOBAL_TSF_JUDGED) & (1 << 2)) != 0))),
        S_TA_J3 => Some(Some(i32::from((get_global(runner, GLOBAL_TSF_JUDGED) & (1 << 3)) != 0))),
        S_TA_J4 => Some(Some(i32::from((get_global(runner, GLOBAL_TSF_JUDGED) & (1 << 4)) != 0))),
        S_TA_J5 => Some(Some(i32::from((get_global(runner, GLOBAL_TSF_JUDGED) & (1 << 5)) != 0))),

        // Per-crew verdicts (Acquit / Detain / Execute)
        S_TA_V0_A => { record_crew_verdict(runner, 0, VERDICT_ACQUIT, owner); Some(None) }
        S_TA_V0_D => { record_crew_verdict(runner, 0, VERDICT_DETAIN, owner); Some(None) }
        S_TA_V0_E => { record_crew_verdict(runner, 0, VERDICT_EXECUTE, owner); Some(None) }

        S_TA_V1_A => { record_crew_verdict(runner, 1, VERDICT_ACQUIT, owner); Some(None) }
        S_TA_V1_D => { record_crew_verdict(runner, 1, VERDICT_DETAIN, owner); Some(None) }
        S_TA_V1_E => { record_crew_verdict(runner, 1, VERDICT_EXECUTE, owner); Some(None) }

        S_TA_V2_A => { record_crew_verdict(runner, 2, VERDICT_ACQUIT, owner); Some(None) }
        S_TA_V2_D => { record_crew_verdict(runner, 2, VERDICT_DETAIN, owner); Some(None) }
        S_TA_V2_E => { record_crew_verdict(runner, 2, VERDICT_EXECUTE, owner); Some(None) }

        S_TA_V3_A => { record_crew_verdict(runner, 3, VERDICT_ACQUIT, owner); Some(None) }
        S_TA_V3_D => { record_crew_verdict(runner, 3, VERDICT_DETAIN, owner); Some(None) }
        S_TA_V3_E => { record_crew_verdict(runner, 3, VERDICT_EXECUTE, owner); Some(None) }

        S_TA_V4_A => { record_crew_verdict(runner, 4, VERDICT_ACQUIT, owner); Some(None) }
        S_TA_V4_D => { record_crew_verdict(runner, 4, VERDICT_DETAIN, owner); Some(None) }
        S_TA_V4_E => { record_crew_verdict(runner, 4, VERDICT_EXECUTE, owner); Some(None) }

        S_TA_V5_A => { record_crew_verdict(runner, 5, VERDICT_ACQUIT, owner); Some(None) }
        S_TA_V5_D => { record_crew_verdict(runner, 5, VERDICT_DETAIN, owner); Some(None) }
        S_TA_V5_E => { record_crew_verdict(runner, 5, VERDICT_EXECUTE, owner); Some(None) }

        _ => None,
    }
}

// --- Programmatic KOTOR II Force-Sight Tribunal Dialogues -------------------------------------------

fn camera_with_fx(video_effect: i32) -> Camera {
    Camera {
        listener: Vec::new(),
        angle: 0,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect,
    }
}

fn loc(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn res(name: &str) -> Res {
    if name.is_empty() { [0; 16] } else { res_from_text(name.as_bytes()) }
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

fn entry_node(text: &str, script: &str, video_effect: i32, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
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
        camera: camera_with_fx(video_effect),
        links,
        link_count,
        source: 0,
    }
}

fn reply_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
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
        camera: camera_with_fx(-1),
        links,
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

pub fn register_dialogues(runner: &mut Runner) {
    let judged = get_global(runner, GLOBAL_TSF_JUDGED);
    let justice = get_global(runner, GLOBAL_TSF_JUSTICE);
    let innocent_k = get_global(runner, GLOBAL_TSF_INNOCENT_K);
    let fs_on = get_global(runner, GLOBAL_TSF_FSIGHT) != 0;
    let manifest_dec = get_global(runner, GLOBAL_TSF_MANIFEST) != 0;

    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_EXC_INTRO, build_boarding_intro_dlg());
    d.register_custom_dlg(DLG_CREW_VARR, build_varr_dlg());
    d.register_custom_dlg(DLG_CREW_KAEL, build_kael_dlg());
    d.register_custom_dlg(DLG_CREW_GERRK, build_gerrk_dlg());
    d.register_custom_dlg(DLG_CREW_DRENN, build_drenn_dlg());
    d.register_custom_dlg(DLG_CREW_VOSS, build_voss_dlg());
    d.register_custom_dlg(DLG_CREW_SERA, build_sera_dlg());
    d.register_custom_dlg(DLG_EXC_MANIFEST, build_manifest_dlg(manifest_dec));
    d.register_custom_dlg(
        DLG_EXC_AIRLOCK,
        build_airlock_dlg(judged, justice, innocent_k, fs_on, manifest_dec),
    );
}

/// Opening Force-Sight boarding scene inside the Exchange Supply Frigate `"IRON LEDGER"`.
/// Offers ALL THREE onboard resolutions immediately (plus anytime via the Airlock Console):
/// 1. Force Sight Lineup selective justice (Undivided — interrogate the lineup & kill only the culpable)
/// 2. Arrest the entire crew alive & bring the intact ship to TSF (Light / Lawful)
/// 3. Execute everyone aboard, loot the contraband hold & scuttle the ship (Dark Side)
pub fn build_boarding_intro_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "[DOCKING CLAMPS LOCKED - EXCHANGE SUPPLY FRIGATE IRON LEDGER] With every escort fighter destroyed, the Ebon Hawk docks unimpeded. Six crew members are lined up shoulder-to-shoulder across the crippled cargo deck, hands raised. You open your eyes to Force Sight -- crimson malice, pale grey guilt, and clear blue fear burn side-by-side down the line. Captain Tolen Varr steps half a pace forward: 'Easy, Jedi! Our guns are dead. What are you going to do with us?'",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        entry_node(
            "[TELOS CITADEL SECURITY CODE - FORCE SIGHT LINEUP] All six crew members stand lined up before you. Walk down the lineup, probe each mind with Force Sight to expose lies and culpability, slice the north manifest terminal if you want hard proof, and execute ONLY the truly culpable (Codes 718 / 904) while sparing the coerced (Code 209) and cuffing non-violent smugglers (Code 412). Return to the Airlock Control when all six are judged.",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(3)],
        ),
        entry_node(
            "[LIGHT SIDE - FULL TSF ARREST] You sweep the lineup with the Force, disarming every concealed weapon and locking all six crew members in TSF stun-cuffs without spilling another drop of blood. T3-M4 links the Iron Ledger's autopilot to Citadel Station's arrest corridor for a formal magistrate trial. [+14 Light Side, +2,400 cr, +1,600 XP, Republic Stability +16%]",
            S_TA_ARREST_ALL,
            -1,
            vec![rlink(4)],
        ),
        entry_node(
            "[DARK SIDE - SLAUGHTER, PLUNDER & SCUTTLE] No trials. No mercy. Your blade cuts straight down the lineup until the cargo bay falls silent. You haul every crate of black-market spice, military stims, and Exchange credits aboard the Ebon Hawk, overload the Iron Ledger's reactor core, and blow the freighter to scrap as you undock. [+20 Dark Side, +3,200 cr, Contraband Cache, +1,400 XP]",
            S_TA_KILL_LOOT,
            -1,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight / Undivided] Keep them in the lineup. I'll read their minds with Force Sight and execute only the culpable.", "", vec![rlink(1)]),
        reply_node("[Light Side] Lower your weapons. I'm arresting everyone aboard and delivering this intact ship to TSF for trial.", "", vec![rlink(2)]),
        reply_node("[Dark Side] Kill them all, strip the contraband hold, and scuttle the ship.", "", vec![rlink(3)]),
        reply_node("[Step up to the lineup with Force Sight active and begin judging them]", S_TA_FS_ON, vec![]),
        reply_node("[Undock and return to the Ebon Hawk]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Crew 0: Capt. Tolen Varr — Human Cargo Master (RED aura `good_evil = 12`, § 904 Murder & Armed Piracy).
pub fn build_varr_dlg() -> Dlg {
    let entries = vec![
        // E0: Already judged
        entry_node(
            "Captain Tolen Varr's verdict has already been entered into the Telos Law tribunal record.",
            "",
            -1,
            vec![rlink(6)],
        ),
        // E1: Initial smooth cover story (contradicts his blazing RED Force Sight aura!)
        entry_node(
            "Easy, Jedi! Hands are up, see? Name's Tolen Varr -- independent freighter captain out of Corellia. Exchange fighters jumped us at the Nav Buoy and forced me at gunpoint to haul these sealed crates past Telos! I don't even know what's inside!",
            "",
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1)],
        ),
        // E2: Force Sight Mind-Probe — exposes his blazing crimson dishonesty & TSF officer murder!
        entry_node(
            "[FORCE SIGHT - MIND PROBE] His calm grin shatters beneath a churning scarlet haze of lies. Reaching deep into his thoughts, you witness him four days ago in this very cargo hold -- coldly signing an Exchange kill-order and spacing TSF Customs Inspector Harl out the starboard airlock when Harl scanned the spice manifest. He personally calibrated the missile launchers to ambush Telos patrols. [TELOS CODE 904: Capital Murder of a TSF Officer & Armed Piracy]",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(2), rlink(3), rlink(4), rlink(5)],
        ),
        // E3: Extra manifest confrontation if terminal decrypted
        entry_node(
            "[MANIFEST CORROBORATED] Varr's biometric thumbprint authorizes both the Exchange weapon retrofits and the forged customs seal on every crate of lethal spice. Sweat beads on his temple as he realizes you see straight through him. 'Wait -- we can cut a deal! Half the credits in the safe--'",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(3), rlink(4), rlink(5)],
        ),
        // E4: Summary Execution verdict
        entry_node(
            "[JUDGMENT: SUMMARY EXECUTION - TELOS CODE 904] Varr lunges for a holdout blaster concealed inside his jacket -- too slow. Your judgment falls instantly and cleanly across the cargo deck. The murder of Inspector Harl is answered.",
            S_TA_V0_E,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(6)],
        ),
        // E5: Stun-Cuff Detention verdict
        entry_node(
            "[JUDGMENT: CAPITAL DETENTION - TELOS CODE 904] You strip Varr's concealed holdout blaster with the Force and snap heavy TSF stun-cuffs around his wrists, logging his biometric confession for the Citadel High Magistrate.",
            S_TA_V0_D,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(6)],
        ),
        // E6: Acquittal (Miscarriage!)
        entry_node(
            "[JUDGMENT: ACQUITTED] Varr exhales a theatrical sigh of relief, masking a brief, poisonous flash of contempt behind his eyes as you let a TSF killer walk free.",
            S_TA_V0_A,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(6)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight] You're lying, Varr. Reach into his mind and tear open the truth in his heart.", "", vec![rlink(2)]),
        reply_node("[Step back and examine the rest of the crew first]", "", vec![]),
        reply_node("[Manifest Evidence] Your own cargo log bears your thumbprint on the Exchange missile orders.", "", vec![rlink(3)]),
        reply_node("[Sentence: Summary Execution - Telos Code 904] You murdered a TSF officer and fired on Citadel ships. The sentence is death.", "", vec![rlink(4)]),
        reply_node("[Sentence: Stun-Cuff for TSF Capital Trial - Telos Code 904] You'll answer to Citadel Magistrates in chains.", "", vec![rlink(5)]),
        reply_node("[Sentence: Acquit] I believe you were coerced. Stand down.", "", vec![rlink(6)]),
        reply_node("[Continue the tribunal]", "", vec![]),
    ];
    // Gate R2 on manifest decrypted via link active script
    let mut entries = entries;
    entries[2].links = vec![link(2, S_TA_HAS_MANIF), rlink(3), rlink(4), rlink(5)];
    wrap_dlg(vec![link(0, S_TA_J0), rlink(1)], entries, replies)
}

/// Crew 1: Ressa Kael — Twi'lek "Ship's Medic" (RED aura `good_evil = 16`, § 718 Mass Kolto Poisoning).
pub fn build_kael_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "Ressa Kael's verdict has already been logged in the Telos Law tribunal record.",
            "",
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "Please -- don't hurt me! I'm just Ressa, the ship's medic! I signed onto a freighter run to earn credits for my sister on Citadel Station. I only patch cuts and dispense kolto -- I swear by the stars I have nothing to do with the Exchange!",
            "",
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1)],
        ),
        entry_node(
            "[FORCE SIGHT - MIND PROBE] Beneath her trembling voice, her mind is razor-cold and glowing sickly crimson. You see chemical formulas scrolling behind her eyes -- she is an Exchange black-market biochemist paid ten thousand credits to synthesize an addictive spice-analog and spike medical kolto bound for the Telos Restoration Zone, hooking wounded refugees for life. Her tears are pure theater. [TELOS RESTORATION ACT 718: Sabotage of Public Medical Supplies & Mass Poisoning]",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        entry_node(
            "[JUDGMENT: SUMMARY EXECUTION - TELOS ACT 718] Her terrified mask drops in an instant, replaced by venomous rage as she draws a poisoned hypo-needle. Your judgment ends her poison trade on the cold steel deck.",
            S_TA_V1_E,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: DETAIN & SEIZE ANTIDOTE - TELOS ACT 718] You pry the laced kolto ledger and neutralizing compound straight from her satchel and lock her in stun-cuffs for life imprisonment under Citadel Medical Tribunal.",
            S_TA_V1_D,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: ACQUITTED] Ressa bows her lekku in meek gratitude -- while silently calculating how much of the remaining spiked kolto she can still smuggle onto Citadel Station.",
            S_TA_V1_A,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight] Look past her tears -- probe her mind for deception and criminal intent.", "", vec![rlink(2)]),
        reply_node("[Step back before passing judgment]", "", vec![]),
        reply_node("[Sentence: Summary Execution - Telos Act 718] You poisoned Restoration kolto for profit. Judgment is final.", "", vec![rlink(3)]),
        reply_node("[Sentence: Stun-Cuff & Confiscate Antidote - Telos Act 718] Hand over the neutralizing compound. You're going to TSF prison.", "", vec![rlink(4)]),
        reply_node("[Sentence: Acquit] A frightened medic is no threat. You are free to go.", "", vec![rlink(5)]),
        reply_node("[Continue the tribunal]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_TA_J1), rlink(1)], entries, replies)
}

/// Crew 2: Gerrk — Rodian Engine Loader (BLUE aura `good_evil = 82`, § 209 Coerced Indentured Labor).
pub fn build_gerrk_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "Gerrk's verdict has already been logged in the Telos Law tribunal record.",
            "",
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "Don't shoot! Please, Jedi, I'm only a grease-hand! I wear the Exchange patch because they took my clan's Residential Module lease on Citadel Station -- if I didn't haul crates and scrub fuel coils, Varr swore he'd toss my hatchlings out an airlock!",
            "",
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1)],
        ),
        entry_node(
            "[FORCE SIGHT - MIND PROBE] His mind shines clear, trembling cerulean blue -- zero malice, zero deceit. Every word is true. Deeper still, you see a quiet act of courage ten minutes ago during the ambush: Gerrk risked execution to crack open the coolant bleed valve on the port defense turret so its capacitors would fail faster against the Ebon Hawk. [TELOS LABOR CODE 209: Coerced Indentured Victim - Exempt from Criminal Liability]",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        entry_node(
            "[JUDGMENT: ACQUITTED & TSF PROTECTION WRIT - TELOS CODE 209] You key a TSF witness-protection seal onto Gerrk's datapad, voiding the Exchange's predatory debt contract. Tears of relief shine in his dark eyes: 'You really saw... thank you, Jedi.'",
            S_TA_V2_A,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: DETAINED] Gerrk slumps to his knees as the stun-cuffs lock shut, whispering about his family back on Citadel Station. Force Sight echoes coldly -- he committed no willing crime.",
            S_TA_V2_D,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: UNLAWFUL EXECUTION - DARK SIDE] Gerrk does not even raise his hands to defend himself as you strike him down. The bright blue light vanishes from the Force, leaving a cold stain of injustice across the deck.",
            S_TA_V2_E,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight] Reach into Gerrk's mind -- verify whether his fear is honest or a lie.", "", vec![rlink(2)]),
        reply_node("[Step back before passing judgment]", "", vec![]),
        reply_node("[Sentence: Acquit & Grant TSF Protection - Telos Code 209] Your heart is honest and you aided our ambush. Go home to your family.", "", vec![rlink(3)]),
        reply_node("[Sentence: Detain for TSF Interrogation] You still crewed a smuggling ship. Put on the cuffs.", "", vec![rlink(4)]),
        reply_node("[Dark Side / Summary Execution] No exceptions. Everyone wearing an Exchange patch dies.", "", vec![rlink(5)]),
        reply_node("[Continue the tribunal]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_TA_J2), rlink(1)], entries, replies)
}

/// Crew 3: Marlo Drenn — Duros Astrogator (GREY aura `good_evil = 50`, § 412 Willful Smuggling & Forgery).
pub fn build_drenn_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "Marlo Drenn's verdict has already been logged in the Telos Law tribunal record.",
            "",
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "Look, I'm just the navigator -- Marlo Drenn. I chart hyperspace vectors around the Telos rock-belt, nothing more! Nobody tells the pilot-chair what's bolted inside the cargo canisters. You can't pin Exchange piracy on a hired astrogator!",
            "",
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1)],
        ),
        entry_node(
            "[FORCE SIGHT - MIND PROBE] Pale, flickering silver-grey -- half-truth wrapped around guilty greed. Drenn never killed anyone and genuinely feared Voss and Varr. Yet he KNOWINGLY forged false Republic medical transponders to slip illegal cargo past TSF orbital sensors in exchange for a 15 percent smuggling kickback stashed in his locker. [TELOS CITADEL CODE 412: Willful Smuggling & Transponder Forgery - Non-Capital Felony: Detention & Asset Forfeiture]",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        entry_node(
            "[JUDGMENT: STUN-CUFF & RESTITUTION SEIZURE - TELOS CODE 412] Drenn winces as you pull his 250-credit illicit kickback stash straight from his flight belt and lock him in stun-cuffs. 'Fair enough, Jedi... at least I'm still breathing. TSF prison beats floating in the belt.'",
            S_TA_V3_D,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: ACQUITTED] Drenn blinks in surprise and pockets his forged transponder chip, slipping away from the consequences of willful smuggling.",
            S_TA_V3_A,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: EXCESSIVE EXECUTION - DARK SIDE] Drenn pleads that he never fired a shot as you execute him anyway. Telos Code 412 prescribes detention and forfeiture, never death -- cruelty masquerading as law.",
            S_TA_V3_E,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight] Look past the half-truth -- search his mind for what he knowingly did.", "", vec![rlink(2)]),
        reply_node("[Step back before passing judgment]", "", vec![]),
        reply_node("[Sentence: Stun-Cuff & Seize Kickback - Telos Code 412] You knowingly forged transponders for dirty credits, but your hands are clean of blood. Detention and forfeiture.", "", vec![rlink(3)]),
        reply_node("[Sentence: Acquit] You're small fry. Walk away and stay off smuggling ships.", "", vec![rlink(4)]),
        reply_node("[Dark Side / Summary Execution] Smugglers die alongside murderers. Your sentence is death.", "", vec![rlink(5)]),
        reply_node("[Continue the tribunal]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_TA_J3), rlink(1)], entries, replies)
}

/// Crew 4: Bralk Voss — Trandoshan Weapons Enforcer (DEEP RED `good_evil = 8`, § 904/911 Mass Murder & Lethal Threat).
pub fn build_voss_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "Bralk Voss's verdict has already been logged in the Telos Law tribunal record.",
            "",
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "Hsssk! Save the Republic lecture, Jedi! So you shot off my missile racks -- big deal. TSF magistrates are bought and paid for by the Exchange before dawn. Turn your back and see how long your little freighter stays in one piece!",
            "",
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1)],
        ),
        entry_node(
            "[FORCE SIGHT - MIND PROBE] Blinding, predatory crimson fury. Voss revels in the memory of locking concussion salvos onto two unarmed Ithorian Restoration supply shuttles last month and watching their crews vent into space. Worse -- right now his thumb is hovering over the dead-man switch of a concealed thermal detonator tucked behind his belt, waiting to blow the entire cargo hold! [TELOS CODE 904 & 911: Mass Homicide & Imminent Lethal Threat]",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        entry_node(
            "[JUDGMENT: SUMMARY EXECUTION - TELOS CODE 904 & 911] Before Voss's clawed thumb can depress the thermal trigger, you rip the detonator harmlessly away with the Force and deliver immediate capital judgment. The killers of the Ithorian shuttles will never hunt Telos orbit again.",
            S_TA_V4_E,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: DISARM & MAXIMUM CONTAINMENT - TELOS CODE 904] With surgical Force discipline you wrench the live thermal detonator from Voss's grip, slam him to the grating, and bind him in double-locked TSF mag-cuffs.",
            S_TA_V4_D,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: ACQUITTED] Voss barks a jagged reptilian laugh, letting his concealed detonator settle back into his belt. 'Weak Jedi. Next shuttle through the belt burns in your name.'",
            S_TA_V4_A,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight] Pierce his braggadocio -- read his mind and see what he's hiding behind his hip.", "", vec![rlink(2)]),
        reply_node("[Step back and keep your eyes on his hands]", "", vec![]),
        reply_node("[Sentence: Summary Execution - Telos Code 904/911] You butchered unarmed Ithorian crews and hold a live detonator. Sentence: death.", "", vec![rlink(3)]),
        reply_node("[Sentence: Force-Disarm & Maximum Detention - Telos Code 904] Drop the detonator. You're facing TSF capital tribunal in chains.", "", vec![rlink(4)]),
        reply_node("[Sentence: Acquit] Stand down and walk away.", "", vec![rlink(5)]),
        reply_node("[Continue the tribunal]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_TA_J4), rlink(1)], entries, replies)
}

/// Crew 5: Sera Lin — Ithorian Captive Botanical Envoy (RADIANT BLUE `good_evil = 88`, Abducted Witness).
pub fn build_sera_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "Sera Lin's verdict has already been logged in the Telos Law tribunal record.",
            "",
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "[Ithorian Stereo-Voice] Peace upon you, traveler... I am Sera Lin of the Telos Restoration Botanical Project. Exchange raiders intercepted my seed-pod courier three days past and locked me in this hold. Please -- they murdered a TSF officer who tried to inspect their manifest!",
            "",
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(0), rlink(1)],
        ),
        entry_node(
            "[FORCE SIGHT - MIND PROBE] Serene, incandescent cerulean blue -- total honesty without a single shadow of guile. Her memories confirm everything: Captain Varr personally executed TSF Inspector Harl, Ressa Kael tainted the Restoration kolto, and the proof is stored inside the Encrypted Manifest Terminal at the north end of the cargo bay. [TELOS LAW: Abducted Restoration Witness - Immediate Rescue & Protection]",
            S_TA_FS_ON,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        entry_node(
            "[JUDGMENT: ACQUITTED & RESCUED] You unlock Sera's restraint band and direct her safely toward the Ebon Hawk's airlock. 'The Restoration Zone owes you a debt beyond credits, Jedi. May balance walk with you.'",
            S_TA_V5_A,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: WRONGFUL DETENTION] Sera bows sadly as you cuff a kidnapped Restoration witness alongside her captors.",
            S_TA_V5_D,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
        entry_node(
            "[JUDGMENT: UNLAWFUL EXECUTION - DARK SIDE] Sera Lin offers only a quiet prayer for Telos as you cut down an innocent captive. The Force shudders violently with dark corruption.",
            S_TA_V5_E,
            VIDEO_EFFECT_FORCESIGHT_ROW,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("[Force Sight] Look into her mind to verify her testimony and witness memories.", "", vec![rlink(2)]),
        reply_node("[Step back before passing judgment]", "", vec![]),
        reply_node("[Sentence: Acquit & Rescue] You are innocent under Telos Law. Move to the Ebon Hawk airlock -- we'll return your Restoration seed-pods.", "", vec![rlink(3)]),
        reply_node("[Sentence: Detain] Stay in cuffs until TSF sorts out who belongs on this ship.", "", vec![rlink(4)]),
        reply_node("[Dark Side / Summary Execution] Leave no witnesses aboard this ship.", "", vec![rlink(5)]),
        reply_node("[Continue the tribunal]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_TA_J5), rlink(1)], entries, replies)
}

/// Encrypted Exchange Contraband Manifest Terminal (`pr_exc_manif`) on the North command bulkhead.
pub fn build_manifest_dlg(decrypted: bool) -> Dlg {
    if decrypted {
        let entries = vec![entry_node(
            "[MANIFEST DECRYPTED - TELOS LEGAL DOCKET READY] Biometric Audit Log: (1) Capt. Tolen Varr authorized missile turret installation & TSF Inspector Harl airlock breach. (2) Ressa Kael billed 10,000 cr for laced Restoration kolto synthesis. (3) Marlo Drenn logged 15% kickback for forged Republic transponders. (4) Bralk Voss logged kill-telemetry on two Ithorian shuttles. (5) Gerrk flagged as bonded Exchange debt-labor. (6) Sera Lin logged as seized Restoration hostage. Evidence packaged for TSF (+400 cr bonus on tribunal completion).",
            "",
            -1,
            vec![rlink(0)],
        )];
        let replies = vec![reply_node("[Step away from the manifest terminal]", "", vec![])];
        return wrap_dlg(vec![rlink(0)], entries, replies);
    }
    let entries = vec![
        entry_node(
            "[EXCHANGE CARGO MANIFEST TERMINAL - ENCRYPTED] A high-grade Nar Shaddaa cipher guards the Iron Ledger's payroll, smuggling receipts, and crew biometric records. Slicing it will corroborate your Force Sight readings with ironclad evidence for Telos courts.",
            "",
            -1,
            vec![rlink(0), rlink(1)],
        ),
        entry_node(
            "[CIPHER CRACKED - +300 XP] Full Exchange smuggling ledger decrypted! Biometric records confirm Varr's murder of TSF Inspector Harl, Kael's kolto poisoning, Drenn's 15% kickback, Voss's shuttle kills, Gerrk's indentured debt-bondage, and Sera Lin's abduction. Packaging docket for TSF.",
            S_TA_MANIF_DEC,
            -1,
            vec![rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Slice Cipher] Decrypt the Exchange smuggling ledger and biometric crew log.", "", vec![rlink(1)]),
        reply_node("[Step away from the manifest terminal]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Boarding Airlock Control (`pr_exc_airlk`): Force Sight Focus toggle + Tribunal Docket Summary & Disembark!
pub fn build_airlock_dlg(
    judged_mask: u8,
    justice: u8,
    innocent_k: u8,
    fs_on: bool,
    manifest_dec: bool,
) -> Dlg {
    let judged_n = (judged_mask & ALL_CREW_JUDGED_MASK).count_ones();
    let status = format!(
        "[EBON HAWK DOCKING AIRLOCK - IRON LEDGER TRIBUNAL] Crew Judged: {judged_n}/6 | Accurate Telos Law Verdicts: {justice}/6 | Unlawful Executions: {innocent_k} | Manifest Docket: {} | Force Sight Vision: {}.",
        if manifest_dec { "DECRYPTED (+400 cr)" } else { "ENCRYPTED" },
        if fs_on { "ACTIVE" } else { "OFF" },
    );
    let completion_text = if justice >= 5 && innocent_k == 0 {
        format!(
            "[TRIBUNAL SEALED - UNDIVIDED LAWGIVER] Every soul aboard the Iron Ledger has been weighed through Force Sight and answered under Telos Law ({justice}/6 accurate, zero innocents harmed). TSF beacon activated for prisoner pickup and rescue transfer. Kreia's whisper echoes across your bond: 'You looked into their minds, saw neither saint nor monster where there was none, and carried the terrifying weight of true judgment.' [+2 Undivided Points, +{} cr, +1,800 XP, Republic Stability +18%]",
            if manifest_dec { 2600 } else { 2200 }
        )
    } else {
        format!(
            "[TRIBUNAL SEALED - HARSH JUDGMENT] All six crew members aboard the Iron Ledger have been judged ({justice}/6 accurate Telos Code verdicts, {innocent_k} unlawful executions). You transmit the distress pickup beacon to TSF and unclamp the Ebon Hawk's airlock. Law without sight is merely another blade. [+1 Undivided Point, +{} cr, +1,200 XP]",
            if manifest_dec { 1900 } else { 1500 }
        )
    };
    let entries = vec![
        entry_node(
            &status,
            "",
            -1,
            vec![
                link(0, S_TA_ALL_DONE),
                rlink(1),
                link(2, S_TA_NOT_DONE),
                link(3, S_TA_NOT_DONE),
                link(4, S_TA_NOT_DONE),
                rlink(5),
            ],
        ),
        entry_node(&completion_text, S_TA_FINISH_EXIT, -1, vec![rlink(5)]),
        entry_node(
            "Force Sight visual focus toggled. Return to the cargo lineup whenever you are ready to judge the remaining crew.",
            S_TA_FS_TOG,
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "[LIGHT SIDE - ARREST ENTIRE CREW FOR TSF] You cuff every surviving crew member, lock the Iron Ledger onto Telos Citadel's arrest vector, and turn the entire ship and crew over to TSF intact.",
            S_TA_ARREST_ALL,
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "[DARK SIDE - EXECUTE ALL, LOOT & SCUTTLE] You cut down the remaining crew, haul the black-market contraband onto the Ebon Hawk, and trigger the reactor overload as you undock.",
            S_TA_KILL_LOOT,
            -1,
            vec![rlink(5)],
        ),
        entry_node(
            "Undocking temporarily to the Ebon Hawk hold. You can return to finish judging the Iron Ledger's crew anytime via TSF Inspector Varek or the Flight Deck.",
            S_TA_QUICK_EXIT,
            -1,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("[COMPLETE FORCE-SIGHT TRIBUNAL & DISEMBARK] Seal Telos Law docket, transmit TSF pickup beacon, and return to the Ebon Hawk.", "", vec![rlink(1)]),
        reply_node(
            if fs_on {
                "[Force Sight] Temporarily lower Force Sight vision"
            } else {
                "[Force Sight] Re-engage Force Sight vision (Row 4 aura perception)"
            },
            "",
            vec![rlink(2)],
        ),
        reply_node("[Light Side] Forget the tribunal -- arrest the entire crew alive and turn the ship over to TSF.", "", vec![rlink(3)]),
        reply_node("[Dark Side] Kill everyone left aboard, loot the contraband hold, and scuttle the ship.", "", vec![rlink(4)]),
        reply_node("[Pause Tribunal] Return to the Ebon Hawk deck for now (remaining crew await judgment)", "", vec![rlink(5)]),
        reply_node("[Stay aboard the Iron Ledger cargo deck]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, gold: u32) -> Runner {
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
        pc.gold = gold;
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        server.area = Some(area);
        Runner::new(server, Definitions::parse("").unwrap())
    }

    fn assert_ascii_and_resrefs(name: &str, dlg: &Dlg) {
        assert!(name.len() <= 16 && name.is_ascii(), "DLG name too long: {name}");
        assert!(!dlg.starting.is_empty(), "{name}: no starting links");
        for (i, n) in dlg.entries.iter().enumerate() {
            if let Some(loc) = &n.text {
                for (_, bytes) in &loc.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{name} E{i} non-ASCII: {s}");
                }
            }
            for l in &n.links {
                assert!((l.index as usize) < dlg.replies.len(), "{name} E{i} broken reply link {}", l.index);
            }
        }
        for (i, n) in dlg.replies.iter().enumerate() {
            if let Some(loc) = &n.text {
                for (_, bytes) in &loc.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{name} R{i} non-ASCII: {s}");
                }
            }
            for l in &n.links {
                assert!((l.index as usize) < dlg.entries.len(), "{name} R{i} broken entry link {}", l.index);
            }
        }
    }

    #[test]
    fn globals_resrefs_and_dialogues_meet_odyssey_limits() {
        for g in [
            GLOBAL_TSF_AMBUSH,
            GLOBAL_TSF_BOARD,
            GLOBAL_TSF_JUDGED,
            GLOBAL_TSF_JUSTICE,
            GLOBAL_TSF_INNOCENT_K,
            GLOBAL_TSF_FSIGHT,
            GLOBAL_TSF_MANIFEST,
        ]
        .into_iter()
        .chain(GLOBAL_TSF_VERD)
        {
            assert!(g.len() <= 21 && g.is_ascii(), "global > 21 bytes: {g}");
        }
        for s in [
            S_OBJ_AIRLOCK, S_OBJ_MANIFEST, S_TA_FS_ON, S_TA_FS_TOG, S_TA_MANIF_DEC, S_TA_HAS_MANIF,
            S_TA_ALL_DONE, S_TA_NOT_DONE, S_TA_FINISH_EXIT, S_TA_QUICK_EXIT, S_TA_KILL_LOOT,
            S_TA_ARREST_ALL, S_TA_LAUNCH_AMBUSH,
            S_TA_IS_ESCORT, S_TA_IS_DARK, S_TA_IS_LIGHT, S_TA_IS_UND_DONE, S_TA_IS_BOARDING,
            S_TA_RESUME_BOARD, S_TA_J0, S_TA_J1, S_TA_J2, S_TA_J3, S_TA_J4, S_TA_J5,
            S_TA_V0_A, S_TA_V0_D, S_TA_V0_E, S_TA_V1_A, S_TA_V1_D, S_TA_V1_E,
            S_TA_V2_A, S_TA_V2_D, S_TA_V2_E, S_TA_V3_A, S_TA_V3_D, S_TA_V3_E,
            S_TA_V4_A, S_TA_V4_D, S_TA_V4_E, S_TA_V5_A, S_TA_V5_D, S_TA_V5_E,
        ] {
            assert!(s.len() <= 16 && s.is_ascii(), "script > 16 bytes: {s}");
        }
        assert_ascii_and_resrefs(DLG_EXC_INTRO, &build_boarding_intro_dlg());
        assert_ascii_and_resrefs(DLG_CREW_VARR, &build_varr_dlg());
        assert_ascii_and_resrefs(DLG_CREW_KAEL, &build_kael_dlg());
        assert_ascii_and_resrefs(DLG_CREW_GERRK, &build_gerrk_dlg());
        assert_ascii_and_resrefs(DLG_CREW_DRENN, &build_drenn_dlg());
        assert_ascii_and_resrefs(DLG_CREW_VOSS, &build_voss_dlg());
        assert_ascii_and_resrefs(DLG_CREW_SERA, &build_sera_dlg());
        assert_ascii_and_resrefs(DLG_EXC_MANIFEST, &build_manifest_dlg(false));
        assert_ascii_and_resrefs(DLG_EXC_MANIFEST, &build_manifest_dlg(true));
        assert_ascii_and_resrefs(DLG_EXC_AIRLOCK, &build_airlock_dlg(0, 0, 0, true, false));
        assert_ascii_and_resrefs(DLG_EXC_AIRLOCK, &build_airlock_dlg(ALL_CREW_JUDGED_MASK, 6, 0, true, true));

        // Verify crew alignment auras span Red (<=40), Grey (41..=60), and Blue (>60) for real Force Sight!
        assert!(CREW_SPECS[0].good_evil <= 40); // Varr RED
        assert!(CREW_SPECS[1].good_evil <= 40); // Kael RED
        assert!(CREW_SPECS[2].good_evil > 60);  // Gerrk BLUE
        assert!((41..=60).contains(&CREW_SPECS[3].good_evil)); // Drenn GREY
        assert!(CREW_SPECS[4].good_evil <= 40); // Voss DEEP RED
        assert!(CREW_SPECS[5].good_evil > 60);  // Sera BLUE
    }

    #[test]
    fn undivided_lawgiver_tribunal_flow_awards_undivided_pts_and_cleans_up_force_sight() {
        let mut r = make_runner("003ebo", 1000);
        apply_space_resolution(&mut r, AmbushResolution::UndividedBoard, 0, 2);
        assert_eq!(get_global(&r, GLOBAL_TSF_AMBUSH), AMBUSH_BOARDING_ACTIVE);
        assert_eq!(get_global(&r, GLOBAL_TSF_BOARD), 1);
        assert_eq!(get_global(&r, GLOBAL_TSF_FSIGHT), 1);

        // Decrypt manifest + judge all 6 crew members accurately under Telos Law!
        assert!(run_custom_dialogue_script(&mut r, S_TA_MANIF_DEC, 0).is_some());
        assert!(run_custom_dialogue_script(&mut r, S_TA_V0_E, 0).is_some()); // Varr -> Execute (§904)
        assert!(run_custom_dialogue_script(&mut r, S_TA_V1_D, 0).is_some()); // Kael -> Detain + Antidote (§718)
        assert!(run_custom_dialogue_script(&mut r, S_TA_V2_A, 0).is_some()); // Gerrk -> Acquit (§209)
        assert!(run_custom_dialogue_script(&mut r, S_TA_V3_D, 0).is_some()); // Drenn -> Detain + Forfeiture (§412)
        assert!(run_custom_dialogue_script(&mut r, S_TA_V4_E, 0).is_some()); // Voss -> Execute (§904/911)
        assert!(run_custom_dialogue_script(&mut r, S_TA_V5_A, 0).is_some()); // Sera -> Acquit & Rescue

        assert_eq!(get_global(&r, GLOBAL_TSF_JUDGED), ALL_CREW_JUDGED_MASK);
        assert_eq!(get_global(&r, GLOBAL_TSF_JUSTICE), 6);
        assert_eq!(get_global(&r, GLOBAL_TSF_INNOCENT_K), 0);
        assert_eq!(run_custom_dialogue_script(&mut r, S_TA_ALL_DONE, 0), Some(Some(1)));

        // Executed criminals (Varr & Voss) dropped to 0 HP; acquitted/detained survive!
        let varr = find_creature_by_tag(&r, TAG_CREW_VARR).unwrap();
        let voss = find_creature_by_tag(&r, TAG_CREW_VOSS).unwrap();
        let gerrk = find_creature_by_tag(&r, TAG_CREW_GERRK).unwrap();
        assert_eq!(r.creature_of(varr).unwrap().data.object.current_hit_points(), 0);
        assert_eq!(r.creature_of(voss).unwrap().data.object.current_hit_points(), 0);
        assert!(r.creature_of(gerrk).unwrap().data.object.current_hit_points() > 0);

        // Complete tribunal & disembark back to Ebon Hawk!
        assert!(run_custom_dialogue_script(&mut r, S_TA_FINISH_EXIT, 0).is_some());
        assert_eq!(get_global(&r, GLOBAL_TSF_AMBUSH), AMBUSH_UNDIVIDED_LAWGIVER);
        assert_eq!(get_global(&r, GLOBAL_TSF_BOARD), 0);
        assert_eq!(get_global(&r, GLOBAL_TSF_FSIGHT), 0);
        assert!(get_global(&r, GLOBAL_UNDIVIDED_PTS) >= 2);
    }

    #[test]
    fn dark_side_light_side_and_tsf_escort_space_resolutions_update_state_and_economy() {
        let mut r_esc = make_runner("003ebo", 1000);
        apply_space_resolution(&mut r_esc, AmbushResolution::StandardTsfEscort, 0, 2);
        assert_eq!(get_global(&r_esc, GLOBAL_TSF_AMBUSH), AMBUSH_TSF_ESCORT);
        assert!(galactic_economy(&r_esc).republic_stability > 45);

        let mut r_ds = make_runner("003ebo", 1000);
        apply_space_resolution(&mut r_ds, AmbushResolution::DarkSidePlunder, 4, 0);
        assert_eq!(get_global(&r_ds, GLOBAL_TSF_AMBUSH), AMBUSH_DARK_PLUNDER);
        assert!(galactic_economy(&r_ds).republic_stability < 38);

        let mut r_ls = make_runner("003ebo", 1000);
        apply_space_resolution(&mut r_ls, AmbushResolution::LightSideMercy, 0, 1);
        assert_eq!(get_global(&r_ls, GLOBAL_TSF_AMBUSH), AMBUSH_LIGHT_FLEE);
    }

    #[test]
    fn onboard_lineup_positions_and_three_way_dialogue_resolutions_work_cleanly() {
        // Verify all 6 crew stand in a shoulder-to-shoulder inspection lineup facing the Exile (-FRAC_PI_2).
        for (idx, spec) in CREW_SPECS.iter().enumerate() {
            assert!((spec.rel_pos[1] - 4.4).abs() < 0.01, "Crew {idx} must stand on the lineup row y=4.4");
            assert!((spec.yaw - (-FRAC_PI_2)).abs() < 0.01, "Crew {idx} must face the Exile");
            if idx > 0 {
                assert!(spec.rel_pos[0] > CREW_SPECS[idx - 1].rel_pos[0], "Crew lineup must be strictly ordered left-to-right");
            }
        }

        // Option A: Onboard Dark Side -> Kill all 6, loot contraband & scuttle ship!
        let mut r_kill = make_runner("003ebo", 1000);
        apply_space_resolution(&mut r_kill, AmbushResolution::UndividedBoard, 0, 2);
        assert!(run_custom_dialogue_script(&mut r_kill, S_TA_KILL_LOOT, 0).is_some());
        assert_eq!(get_global(&r_kill, GLOBAL_TSF_AMBUSH), AMBUSH_DARK_PLUNDER);
        assert_eq!(get_global(&r_kill, GLOBAL_TSF_BOARD), 0);
        for spec in CREW_SPECS {
            let cid = find_creature_by_tag(&r_kill, spec.tag).unwrap();
            assert_eq!(r_kill.creature_of(cid).unwrap().data.object.current_hit_points(), 0);
        }

        // Option B: Onboard Light Side -> Arrest all 6 alive & turn intact ship over to TSF!
        let mut r_arr = make_runner("003ebo", 1000);
        apply_space_resolution(&mut r_arr, AmbushResolution::UndividedBoard, 0, 2);
        assert!(run_custom_dialogue_script(&mut r_arr, S_TA_ARREST_ALL, 0).is_some());
        assert_eq!(get_global(&r_arr, GLOBAL_TSF_AMBUSH), AMBUSH_TSF_ESCORT);
        assert_eq!(get_global(&r_arr, GLOBAL_TSF_BOARD), 0);
        for spec in CREW_SPECS {
            let cid = find_creature_by_tag(&r_arr, spec.tag).unwrap();
            assert!(r_arr.creature_of(cid).unwrap().data.object.current_hit_points() > 0);
        }
    }
}
