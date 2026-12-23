//! Project Redemption — Expansion Phase D Simulation Layer:
//!
//! 1. **#9 Galactic NASCAR-Style Swoop Racing Circuit & Part Customization Garage (`PR_SWOOP_*`)**
//!    (`202tel`, `601dan`, `502ond`, `301nar`):
//!    Interactive Swoop Pit Kiosks (`pr_swoop_kiosk.glb`), Display Custom Swoop Racers
//!    (`pr_swoop_racer.glb`), and voiced Pit Chief *Rixx "Redline" Vorn*. Players can buy 3 Swoop
//!    Chassis tiers, upgrade 4 mechanical part slots (Engines, Ion Thrusters, Gyro Stabilizers,
//!    Repulsor Vanes) plus 4 visual racing liveries, and launch straight into our native 60 FPS
//!    `wgpu` 3D banked NASCAR oval races with drafting, boost/heat management, and real credit/XP
//!    payouts persisted to `GLOBALVARS.res`.
//!
//! 2. **#12 Native 3D Jedi Starfighter-Style Space Combat (`PR_SPACE_*`)** (`003ebo`):
//!    Interactive **Aegis-9 Tactical Starfighter Flight Deck Console** (`pr_flight_deck.glb`) aboard
//!    the Ebon Hawk offering 4 playable 3D arcade space-combat sorties linked directly to the
//!    campaign (Peragus Debris Skirmish, Nar Shaddaa IGBC Convoy Raid, Onderon Orbital Blockade,
//!    and Unknown Regions True Sith Dreadnought Vanguard).
//!
//! Zero retail game files on disk are modified; all globals (`<= 21` ASCII bytes) persist natively
//! through `GLOBALVARS.res`.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Mutex;

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_a::{PhaseALight, active_module_lower};
use crate::script::Runner;

// --- Persistent Globals (all <= 21 ASCII bytes for GLOBALVARS.res) ----------------------------------

/// Active Swoop Bike Chassis (`0` = Mobquet Flare-S, `1` = Aratech 74-Z, `2` = Corellian Zephyr-G).
pub const GLOBAL_SWOOP_BIKE: &str = "PR_SWOOP_BIKE";
/// Swoop Engine Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_ENG: &str = "PR_SWOOP_ENG";
/// Swoop Ion Thruster Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_THR: &str = "PR_SWOOP_THR";
/// Swoop Gyro Stabilizer Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_GYRO: &str = "PR_SWOOP_GYRO";
/// Swoop Repulsor Vanes Upgrade Tier (`0..=3`).
pub const GLOBAL_SWOOP_VANE: &str = "PR_SWOOP_VANE";
/// Swoop Paint Livery (`0`=Crimson GP, `1`=Republic Cyan-Gold, `2`=Sith Obsidian-Violet, `3`=Corellian Emerald).
pub const GLOBAL_SWOOP_PAINT: &str = "PR_SWOOP_PAINT";
/// Bitmask of won planetary NASCAR tracks (`bit0`=Telos, `bit1`=Dantooine, `bit2`=Onderon, `bit3`=Nar Shaddaa).
pub const GLOBAL_SWOOP_WINS: &str = "PR_SWOOP_WINS";
/// `1` once the Nar Shaddaa Neon Super-Speedway Grand Prix Cup is won!
pub const GLOBAL_SWOOP_CUP: &str = "PR_SWOOP_CUP";

/// Bitmask of cleared Jedi Starfighter space sorties (`bit0..=bit3`).
pub const GLOBAL_SPACE_MISSIONS: &str = "PR_SPACE_MISSIONS";
/// Ace Pilot Rank (`0..=4`, total distinct sorties cleared).
pub const GLOBAL_SPACE_RANK: &str = "PR_SPACE_RANK";

// --- Templates, Tags & Dialogues (<= 16 ASCII bytes) ------------------------------------------------

pub const TPL_SWOOP_KIOSK: &str = "pr_swoop_kiosk";
pub const TPL_SWOOP_RACER: &str = "pr_swoop_racer";
pub const TPL_FLIGHT_DECK: &str = "pr_flight_deck";

pub const TAG_SWOOP_KIOSK: &[u8] = b"pr_swoop_kiosk";
pub const TAG_SWOOP_RACER: &[u8] = b"pr_swoop_racer";
pub const TAG_SWOOP_RIXX: &[u8] = b"pr_swp_rixx";
pub const TAG_FLIGHT_DECK: &[u8] = b"pr_flight_deck";

pub const DLG_SWOOP_GARAGE: &str = "pr_swp_garage";
pub const DLG_FLIGHT_DECK: &str = "pr_flight_deck";

// --- Custom Object & Dialogue Script Names (<= 16 ASCII bytes) --------------------------------------

const S_OBJ_SWOOP_USE: &str = "pr_swp_use";
const S_OBJ_FLIGHT_USE: &str = "pr_flt_use";

const S_SWP_IS_CHMP: &str = "pr_swp_ischmp";
const S_SWP_CAN_B1: &str = "pr_swp_cb1";
const S_SWP_CAN_B2: &str = "pr_swp_cb2";
const S_SWP_BUY_B1: &str = "pr_swp_bb1";
const S_SWP_BUY_B2: &str = "pr_swp_bb2";
const S_SWP_UP_ENG: &str = "pr_swp_ueng";
const S_SWP_UP_THR: &str = "pr_swp_uthr";
const S_SWP_UP_GYR: &str = "pr_swp_ugyr";
const S_SWP_UP_VAN: &str = "pr_swp_uvan";
const S_SWP_PNT_0: &str = "pr_swp_pnt0";
const S_SWP_PNT_1: &str = "pr_swp_pnt1";
const S_SWP_PNT_2: &str = "pr_swp_pnt2";
const S_SWP_PNT_3: &str = "pr_swp_pnt3";
const S_SWP_GO_TEL: &str = "pr_swp_gotel";
const S_SWP_GO_DAN: &str = "pr_swp_godan";
const S_SWP_GO_OND: &str = "pr_swp_goond";
const S_SWP_GO_NAR: &str = "pr_swp_gonar";

const S_SPC_GO_PER: &str = "pr_spc_goper";
const S_SPC_GO_NAR: &str = "pr_spc_gonar";
const S_SPC_GO_OND: &str = "pr_spc_goond";
const S_SPC_GO_UNK: &str = "pr_spc_gounk";

/// Exported HoloNet Breaking Bulletins for Phase D!
pub const S_HN_SWP_CUP: &str = "pr_hn_swp_ok";
pub const S_HN_SPC_ACE: &str = "pr_hn_spc_ok";

// --- Track, Bike & Mission Specs Shared With `tsl-render::phase_d_arcade` ---------------------------

/// Planetary NASCAR-style banked oval swoop circuits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwoopTrack {
    TelosOrbital,
    DantooineTriOval,
    OnderonColiseum,
    NarShaddaaGrandPrix,
}

impl SwoopTrack {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "telos" | "202tel" | "orbital" => Some(Self::TelosOrbital),
            "dantooine" | "601dan" | "khoonda" => Some(Self::DantooineTriOval),
            "onderon" | "502ond" | "iziz" => Some(Self::OnderonColiseum),
            "narshaddaa" | "nar" | "301nar" | "grandprix" | "gp" => Some(Self::NarShaddaaGrandPrix),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::TelosOrbital => "TELOS ORBITAL OVAL",
            Self::DantooineTriOval => "DANTOOINE KHOONDA TRI-OVAL",
            Self::OnderonColiseum => "ONDERON IZIZ COLISEUM SPEEDWAY",
            Self::NarShaddaaGrandPrix => "NAR SHADDAA NEON SUPER-SPEEDWAY GP",
        }
    }

    pub fn laps(self) -> u32 {
        match self {
            Self::TelosOrbital => 3,
            Self::DantooineTriOval => 3,
            Self::OnderonColiseum => 4,
            Self::NarShaddaaGrandPrix => 5,
        }
    }

    pub fn bit(self) -> u8 {
        match self {
            Self::TelosOrbital => 1 << 0,
            Self::DantooineTriOval => 1 << 1,
            Self::OnderonColiseum => 1 << 2,
            Self::NarShaddaaGrandPrix => 1 << 3,
        }
    }

    pub fn prize_credits(self) -> u32 {
        match self {
            Self::TelosOrbital => 750,
            Self::DantooineTriOval => 1100,
            Self::OnderonColiseum => 1600,
            Self::NarShaddaaGrandPrix => 3500,
        }
    }
}

/// Player's live customized swoop bike build snapshot (read directly from `GLOBALVARS.res`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwoopBuild {
    pub chassis: u8,     // 0..=2
    pub engine: u8,      // 0..=3
    pub thruster: u8,    // 0..=3
    pub gyro: u8,        // 0..=3
    pub vanes: u8,       // 0..=3
    pub paint: u8,       // 0..=3
}

impl Default for SwoopBuild {
    fn default() -> Self {
        Self {
            chassis: 0,
            engine: 0,
            thruster: 0,
            gyro: 0,
            vanes: 0,
            paint: 0,
        }
    }
}

impl SwoopBuild {
    pub fn chassis_name(self) -> &'static str {
        match self.chassis {
            1 => "ARATECH 74-Z INTERCEPTOR",
            2 => "CORELLIAN ZEPHYR-G GP",
            _ => "MOBQUET FLARE-S STOCK",
        }
    }

    /// Top cruising speed in km/h (scales meaningfully with Chassis + Engine tier).
    pub fn top_speed_kmh(self) -> f32 {
        410.0 + (self.chassis as f32) * 38.0 + (self.engine as f32) * 26.0
    }

    /// Afterburner boost surge multiplier.
    pub fn boost_bonus_kmh(self) -> f32 {
        125.0 + (self.thruster as f32) * 22.0 + (self.chassis as f32) * 12.0
    }

    /// Lateral cornering grip & bank recovery speed.
    pub fn steering_responsiveness(self) -> f32 {
        1.0 + (self.gyro as f32) * 0.14 + (self.chassis as f32) * 0.08
    }

    /// Slipstream drafting pull bonus when tucked behind an AI rival.
    pub fn draft_bonus_pct(self) -> f32 {
        0.16 + (self.vanes as f32) * 0.035
    }

    /// Primary RGB livery color for the 3D swoop bike cowling.
    pub fn livery_rgb(self) -> [f32; 3] {
        match self.paint {
            1 => [0.16, 0.72, 0.96], // Republic Cyan-Gold
            2 => [0.58, 0.18, 0.88], // Obsidian Sith Violet
            3 => [0.14, 0.82, 0.46], // Corellian Emerald-Chrome
            _ => [0.90, 0.16, 0.14], // Crimson Grand Prix
        }
    }
}

/// Playable 3D Jedi Starfighter-style space-combat missions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarfighterMission {
    PeragusDebris,
    NarShaddaaConvoy,
    OnderonBlockade,
    UnknownRegionsVanguard,
}

impl StarfighterMission {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "peragus" | "106per" | "debris" => Some(Self::PeragusDebris),
            "narshaddaa" | "nar" | "convoy" | "igbc" => Some(Self::NarShaddaaConvoy),
            "onderon" | "blockade" | "iziz" => Some(Self::OnderonBlockade),
            "unknown" | "dromund" | "emperor" | "vanguard" => Some(Self::UnknownRegionsVanguard),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::PeragusDebris => "PERAGUS DEBRIS SKIRMISH",
            Self::NarShaddaaConvoy => "NAR SHADDAA IGBC CONVOY RAID",
            Self::OnderonBlockade => "ONDERON ORBITAL BLOCKADE",
            Self::UnknownRegionsVanguard => "UNKNOWN REGIONS DREADNOUGHT VANGUARD",
        }
    }

    pub fn enemy_count(self) -> usize {
        match self {
            Self::PeragusDebris => 8,
            Self::NarShaddaaConvoy => 12,
            Self::OnderonBlockade => 14,
            Self::UnknownRegionsVanguard => 18,
        }
    }

    pub fn bit(self) -> u8 {
        match self {
            Self::PeragusDebris => 1 << 0,
            Self::NarShaddaaConvoy => 1 << 1,
            Self::OnderonBlockade => 1 << 2,
            Self::UnknownRegionsVanguard => 1 << 3,
        }
    }

    pub fn reward_credits(self) -> u32 {
        match self {
            Self::PeragusDebris => 600,
            Self::NarShaddaaConvoy => 1250,
            Self::OnderonBlockade => 1800,
            Self::UnknownRegionsVanguard => 3000,
        }
    }
}

/// Request queued by an in-world Phase D dialogue for `tsl-render` to enter live 3D arcade play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcadeLaunch {
    Swoop {
        track: SwoopTrack,
        build: SwoopBuild,
    },
    Starfighter {
        mission: StarfighterMission,
    },
}

/// Completed 3D arcade result sent back from `tsl-render` so `PlaySim::frame` persists payouts.
#[derive(Clone, Copy, Debug)]
pub enum ArcadeOutcome {
    Swoop {
        track: SwoopTrack,
        place: u8,
        best_lap_s: f32,
    },
    Starfighter {
        mission: StarfighterMission,
        won: bool,
        score: u32,
    },
}

static PENDING_LAUNCH: Mutex<Option<ArcadeLaunch>> = Mutex::new(None);
static PENDING_OUTCOME: Mutex<Option<ArcadeOutcome>> = Mutex::new(None);

pub fn queue_arcade_launch(req: ArcadeLaunch) {
    if let Ok(mut guard) = PENDING_LAUNCH.lock() {
        *guard = Some(req);
    }
}

pub fn take_pending_arcade_launch() -> Option<ArcadeLaunch> {
    PENDING_LAUNCH.lock().ok().and_then(|mut g| g.take())
}

pub fn push_arcade_outcome(outcome: ArcadeOutcome) {
    if let Ok(mut guard) = PENDING_OUTCOME.lock() {
        *guard = Some(outcome);
    }
}

pub fn drain_arcade_outcomes(runner: &mut Runner) {
    if let Some(outcome) = PENDING_OUTCOME.lock().ok().and_then(|mut g| g.take()) {
        match outcome {
            ArcadeOutcome::Swoop { track, place, best_lap_s } => {
                record_swoop_result(runner, track, place, best_lap_s);
            }
            ArcadeOutcome::Starfighter { mission, won, score } => {
                record_starfighter_result(runner, mission, won, score);
            }
        }
    }
}

// --- Verified Appearances, Factions & Walkmesh Heights ----------------------------------------------

const PLC_APP_COMP_PANEL: u32 = 23;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const APP_RIXX_VORN: u16 = 48; // Verified KOTOR II alien/spacer humanoid appearance (`head = 1`)

const EBO_DECK_Z: f32 = 1.8000;
const TEL_PIT_Z: f32 = 10.1968;
const DAN_KIOSK_Z: f32 = 8.0904;
const DAN_BIKE_Z: f32 = 7.9646;
const DAN_RIXX_Z: f32 = 8.0781;
const OND_PIT_Z: f32 = 10.0015;
const NAR_PIT_Z: f32 = 9.6655;

pub fn is_phase_d_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "003ebo" | "202tel" | "601dan" | "502ond" | "301nar"
    )
}

pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    match module.to_ascii_lowercase().as_str() {
        "003ebo" => vec![PhaseALight {
            position: [45.0, 46.6, EBO_DECK_Z + 1.9],
            colour: [0.20, 0.84, 1.0],
            radius: 6.5,
        }],
        "202tel" => vec![PhaseALight {
            position: [18.0, -39.4, TEL_PIT_Z + 2.4],
            colour: [1.0, 0.62, 0.18],
            radius: 9.0,
        }],
        "601dan" => vec![PhaseALight {
            position: [325.5, 195.0, DAN_KIOSK_Z + 2.5],
            colour: [1.0, 0.68, 0.22],
            radius: 10.0,
        }],
        "502ond" => vec![PhaseALight {
            position: [17.5, -42.0, OND_PIT_Z + 2.4],
            colour: [1.0, 0.58, 0.20],
            radius: 9.5,
        }],
        "301nar" => vec![PhaseALight {
            position: [-61.2, 26.0, NAR_PIT_Z + 2.5],
            colour: [1.0, 0.42, 0.16],
            radius: 10.5,
        }],
        _ => Vec::new(),
    }
}

// --- Globals, Economy & Payouts ---------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for g in [
        GLOBAL_SWOOP_BIKE,
        GLOBAL_SWOOP_ENG,
        GLOBAL_SWOOP_THR,
        GLOBAL_SWOOP_GYRO,
        GLOBAL_SWOOP_VANE,
        GLOBAL_SWOOP_PAINT,
        GLOBAL_SWOOP_WINS,
        GLOBAL_SWOOP_CUP,
        GLOBAL_SPACE_MISSIONS,
        GLOBAL_SPACE_RANK,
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

pub fn current_swoop_build(runner: &Runner) -> SwoopBuild {
    SwoopBuild {
        chassis: get_global(runner, GLOBAL_SWOOP_BIKE).min(2),
        engine: get_global(runner, GLOBAL_SWOOP_ENG).min(3),
        thruster: get_global(runner, GLOBAL_SWOOP_THR).min(3),
        gyro: get_global(runner, GLOBAL_SWOOP_GYRO).min(3),
        vanes: get_global(runner, GLOBAL_SWOOP_VANE).min(3),
        paint: get_global(runner, GLOBAL_SWOOP_PAINT).min(3),
    }
}

fn pc_gold(runner: &Runner) -> u32 {
    crate::disturbances::exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map_or(0, |c| c.data.gold)
}

fn adjust_pc_gold(runner: &mut Runner, delta: i32) -> bool {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return false;
    };
    let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    else {
        return false;
    };
    if delta < 0 {
        let cost = (-delta) as u32;
        if c.data.gold < cost {
            return false;
        }
        c.data.gold -= cost;
    } else {
        c.data.gold = c.data.gold.saturating_add(delta as u32);
    }
    true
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

/// Persists a completed 3D NASCAR Swoop Race result back into `GLOBALVARS.res`, awarding credits & XP!
pub fn record_swoop_result(runner: &mut Runner, track: SwoopTrack, place: u8, best_lap_s: f32) {
    ensure_globals(runner);
    let payout = match place {
        1 => track.prize_credits(),
        2 => track.prize_credits() / 2,
        3 => track.prize_credits() / 4,
        _ => 100,
    };
    let xp = match place {
        1 => 750,
        2 => 400,
        _ => 200,
    };
    let _ = adjust_pc_gold(runner, payout as i32);
    award_xp(runner, 0, xp);
    if place == 1 {
        let mask = get_global(runner, GLOBAL_SWOOP_WINS) | track.bit();
        set_global(runner, GLOBAL_SWOOP_WINS, mask);
        if track == SwoopTrack::NarShaddaaGrandPrix {
            set_global(runner, GLOBAL_SWOOP_CUP, 1);
        }
    }
    println!(
        "phase_d: Swoop Race finished ({}, place #{place}, best lap {best_lap_s:.2}s) -> +{payout} cr, +{xp} XP",
        track.display_name()
    );
}

/// Persists a completed 3D Jedi Starfighter Space Combat sortie back into `GLOBALVARS.res`!
pub fn record_starfighter_result(runner: &mut Runner, mission: StarfighterMission, won: bool, score: u32) {
    ensure_globals(runner);
    if won {
        let mask = get_global(runner, GLOBAL_SPACE_MISSIONS) | mission.bit();
        set_global(runner, GLOBAL_SPACE_MISSIONS, mask);
        let rank = mask.count_ones() as u8;
        set_global(runner, GLOBAL_SPACE_RANK, rank);
        let credits = mission.reward_credits();
        let _ = adjust_pc_gold(runner, credits as i32);
        award_xp(runner, 0, 900);
        println!(
            "phase_d: Starfighter Sortie CLEARED ({}, score={score}) -> +{credits} cr, +900 XP, Ace Rank {rank}/4",
            mission.display_name()
        );
    } else {
        award_xp(runner, 0, 150);
        println!(
            "phase_d: Starfighter Sortie aborted/retreated ({}, score={score}) -> +150 XP flight telemetry",
            mission.display_name()
        );
    }
}

fn upgrade_part(runner: &mut Runner, global: &str, base_cost: i32) {
    ensure_globals(runner);
    let tier = get_global(runner, global);
    if tier >= 3 {
        return;
    }
    let cost = base_cost * (tier as i32 + 1);
    if adjust_pc_gold(runner, -cost) {
        set_global(runner, global, tier + 1);
        println!("phase_d: Upgraded {global} -> Tier {} (-{cost} cr)", tier + 1);
    }
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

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

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_SWOOP_USE => DLG_SWOOP_GARAGE,
        S_OBJ_FLIGHT_USE => DLG_FLIGHT_DECK,
        _ => return false,
    };
    register_dialogues(runner);
    start_conversation(runner, self_object, dlg);
    true
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, _owner: u32) -> Option<Option<i32>> {
    match name {
        S_SWP_IS_CHMP => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_CUP) >= 1))),
        S_SWP_CAN_B1 => Some(Some(i32::from(
            get_global(runner, GLOBAL_SWOOP_BIKE) < 1 && pc_gold(runner) >= 1200,
        ))),
        S_SWP_CAN_B2 => Some(Some(i32::from(
            get_global(runner, GLOBAL_SWOOP_BIKE) < 2 && pc_gold(runner) >= 3000,
        ))),
        S_SWP_BUY_B1 => {
            if get_global(runner, GLOBAL_SWOOP_BIKE) < 1 && adjust_pc_gold(runner, -1200) {
                set_global(runner, GLOBAL_SWOOP_BIKE, 1);
            }
            Some(None)
        }
        S_SWP_BUY_B2 => {
            if get_global(runner, GLOBAL_SWOOP_BIKE) < 2 && adjust_pc_gold(runner, -3000) {
                set_global(runner, GLOBAL_SWOOP_BIKE, 2);
            }
            Some(None)
        }
        S_SWP_UP_ENG => {
            upgrade_part(runner, GLOBAL_SWOOP_ENG, 450);
            Some(None)
        }
        S_SWP_UP_THR => {
            upgrade_part(runner, GLOBAL_SWOOP_THR, 400);
            Some(None)
        }
        S_SWP_UP_GYR => {
            upgrade_part(runner, GLOBAL_SWOOP_GYRO, 350);
            Some(None)
        }
        S_SWP_UP_VAN => {
            upgrade_part(runner, GLOBAL_SWOOP_VANE, 350);
            Some(None)
        }
        S_SWP_PNT_0 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 0);
            Some(None)
        }
        S_SWP_PNT_1 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 1);
            Some(None)
        }
        S_SWP_PNT_2 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 2);
            Some(None)
        }
        S_SWP_PNT_3 => {
            set_global(runner, GLOBAL_SWOOP_PAINT, 3);
            Some(None)
        }
        S_SWP_GO_TEL => {
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::TelosOrbital,
                build: current_swoop_build(runner),
            });
            Some(None)
        }
        S_SWP_GO_DAN => {
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::DantooineTriOval,
                build: current_swoop_build(runner),
            });
            Some(None)
        }
        S_SWP_GO_OND => {
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::OnderonColiseum,
                build: current_swoop_build(runner),
            });
            Some(None)
        }
        S_SWP_GO_NAR => {
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::NarShaddaaGrandPrix,
                build: current_swoop_build(runner),
            });
            Some(None)
        }
        S_SPC_GO_PER => {
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::PeragusDebris,
            });
            Some(None)
        }
        S_SPC_GO_NAR => {
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::NarShaddaaConvoy,
            });
            Some(None)
        }
        S_SPC_GO_OND => {
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::OnderonBlockade,
            });
            Some(None)
        }
        S_SPC_GO_UNK => {
            queue_arcade_launch(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::UnknownRegionsVanguard,
            });
            Some(None)
        }
        S_HN_SWP_CUP => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_CUP) >= 1))),
        S_HN_SPC_ACE => Some(Some(i32::from(get_global(runner, GLOBAL_SPACE_RANK) >= 1))),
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
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    (id.0, true)
}

fn spawn_rixx(runner: &mut Runner, pos: [f32; 3], yaw: f32) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, TAG_SWOOP_RIXX) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = TAG_SWOOP_RIXX.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = 180;
    c.object.current_hp = 180;
    c.current_hit_points_read = 180;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Rixx 'Redline' Vorn".to_vec())],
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
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.stats.appearance_type = APP_RIXX_VORN;
    c.appearance.appearance_type = APP_RIXX_VORN;
    c.stats.head = 1; // Critical modeltype=B head-attachment invariant!
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(DLG_SWOOP_GARAGE);
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = 8;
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

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_SWOOP_GARAGE, build_swoop_garage_dlg());
    d.register_custom_dlg(DLG_FLIGHT_DECK, build_flight_deck_dlg());
}

pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    if !is_phase_d_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0;
    match module.as_str() {
        "003ebo" => {
            // Spaced 3.5 m clear of Tactical Holo & bulkhead archway; sticks face SW into open lounge!
            let (_, a) = spawn_placeable(
                runner,
                TAG_FLIGHT_DECK,
                TPL_FLIGHT_DECK,
                "Aegis-9 Starfighter Flight Deck Console",
                DLG_FLIGHT_DECK,
                S_OBJ_FLIGHT_USE,
                [45.0, 46.6, EBO_DECK_Z],
                0.65,
            );
            added += usize::from(a);
        }
        "202tel" => {
            // Tucked cleanly along the south windows of the Entertainment Promenade (`Z = 10.1968`):
            // Kiosk faces North (`PI`) directly into the walkway; Racer parks parallel (`FRAC_PI_2`) so 2+ m stays open!
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_KIOSK,
                TPL_SWOOP_KIOSK,
                "Galactic Swoop Grand Prix Pit Terminal",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [17.6, -39.5, TEL_PIT_Z],
                PI,
            ).1);
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_RACER,
                TPL_SWOOP_RACER,
                "Custom Grand Prix Swoop Racer",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [21.2, -39.5, TEL_PIT_Z],
                FRAC_PI_2,
            ).1);
            added += usize::from(spawn_rixx(runner, [15.2, -39.3, TEL_PIT_Z], FRAC_PI_2).1);
        }
        "601dan" => {
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_KIOSK,
                TPL_SWOOP_KIOSK,
                "Dantooine Tri-Oval Swoop Terminal",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [325.5, 196.5, DAN_KIOSK_Z],
                -1.1,
            ).1);
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_RACER,
                TPL_SWOOP_RACER,
                "Custom Grand Prix Swoop Racer",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [326.0, 192.0, DAN_BIKE_Z],
                2.1,
            ).1);
            added += usize::from(spawn_rixx(runner, [321.0, 195.0, DAN_RIXX_Z], 0.0).1);
        }
        "502ond" => {
            // Bearing -0.80 faces local -Y front directly NW/W toward Rixx & the Iziz plaza entrance!
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_KIOSK,
                TPL_SWOOP_KIOSK,
                "Iziz Coliseum Swoop Speedway Terminal",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [18.0, -44.0, OND_PIT_Z],
                -0.80,
            ).1);
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_RACER,
                TPL_SWOOP_RACER,
                "Custom Grand Prix Swoop Racer",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [18.0, -40.0, OND_PIT_Z],
                -2.2,
            ).1);
            added += usize::from(spawn_rixx(runner, [15.5, -42.0, OND_PIT_Z], 0.1).1);
        }
        "301nar" => {
            // Relocated off the narrow Landing Pad bridge into the wide Promenade Approach Plaza!
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_KIOSK,
                TPL_SWOOP_KIOSK,
                "Nar Shaddaa Swoop Circuit Terminal",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [-64.0, 26.0, NAR_PIT_Z],
                0.85,
            ).1);
            added += usize::from(spawn_placeable(
                runner,
                TAG_SWOOP_RACER,
                TPL_SWOOP_RACER,
                "Custom Grand Prix Swoop Racer",
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [-58.5, 26.0, NAR_PIT_Z],
                -2.0,
            ).1);
            added += usize::from(spawn_rixx(runner, [-61.2, 25.5, NAR_PIT_Z], -FRAC_PI_2).1);
        }
        _ => {}
    }
    let _ = PI;
    added
}

// --- Voiced Programmatic KOTOR II `.dlg` Builders ---------------------------------------------------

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

fn voiced_entry(text: &str, vo: &str, script: &str, replies: Vec<Link>) -> Node {
    let has_vo = !vo.is_empty();
    let link_count = replies.len() as u32;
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
        wait_flags: if has_vo { 2 } else { 0 },
        delay: 0,
        delay_source: 0,
        no_vo: u32::from(!has_vo),
        sound: res(vo),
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

fn reply_node(text: &str, script: &str, entries: Vec<Link>) -> Node {
    let link_count = entries.len() as u32;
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

/// 1. Galactic Swoop NASCAR Pit Garage & Race Dispatcher (`pr_swp_garage`).
pub fn build_swoop_garage_dlg() -> Dlg {
    let entries = vec![
        // E0: Champion greeting
        voiced_entry(
            "Unbelievable! You just swept the Nar Shaddaa Neon Super-Speedway Grand Prix! You're the undisputed Galactic Swoop Champion!",
            "pr_swp_chmp",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(14)],
        ),
        // E1: Standard Pit Chief greeting
        voiced_entry(
            "Easy on the repulsors, spacer! Rixx Vorn, chief tuner for the Galactic Swoop Grand Prix. Banked ovals, wheel-to-wheel drafting, and zero speed limiters--you ready to buy a chassis or hit the grid?",
            "pr_swp_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(14)],
        ),
        // E2: Race Track Selector (launches 60 FPS 3D banked NASCAR speedway!)
        voiced_entry(
            "Engines hot, booster coils charged! Remember--tuck behind a rival to catch their slipstream draft, watch your engine heat gauge, and don't scrape the outer rail! Hit the grid!",
            "pr_swp_go",
            "",
            vec![rlink(3), rlink(4), rlink(5), rlink(6), rlink(13)],
        ),
        // E3: Swoop Garage — Chassis & Mechanical Part Upgrades!
        voiced_entry(
            "Pull up the tuning bay! Swap out your ion thrusters, gyros, repulsor vanes, or fresh racing livery. Every bolt you upgrade shows right up on the telemetry when you hit turn one!",
            "pr_swp_gar",
            "",
            vec![
                link(7, S_SWP_CAN_B1),
                link(8, S_SWP_CAN_B2),
                rlink(9),
                rlink(10),
                rlink(11),
                rlink(12),
                rlink(13),
            ],
        ),
        // E4: Paint Livery Selector
        voiced_entry(
            "Pull up the tuning bay! Swap out your ion thrusters, gyros, repulsor vanes, or fresh racing livery. Every bolt you upgrade shows right up on the telemetry when you hit turn one!",
            "pr_swp_gar",
            "",
            vec![rlink(15), rlink(16), rlink(17), rlink(18), rlink(13)],
        ),
        // E5: Purchase / Upgrade confirmation
        voiced_entry(
            "She's a beauty, alright! Keys are yours, fresh off the lift. Take her out on the oval and let the drafting slipstream sing!",
            "pr_swp_buy",
            "",
            vec![rlink(0), rlink(1), rlink(14)],
        ),
    ];

    let replies = vec![
        reply_node("[Hit the Grid] Choose a Banked NASCAR Swoop Circuit & Race!", "", vec![rlink(2)]),
        reply_node("[Swoop Garage] Buy Bike Chassis & Upgrade Engines / Thrusters / Gyros / Vanes", "", vec![rlink(3)]),
        reply_node("[Paint Shop] Select 3D Racing Livery Paint Scheme (Free)", "", vec![rlink(4)]),
        reply_node("[RACE] Telos Orbital Oval (3 Laps | 750 cr Prize)", S_SWP_GO_TEL, vec![]),
        reply_node("[RACE] Dantooine Khoonda Tri-Oval (3 Laps | 1,100 cr Prize)", S_SWP_GO_DAN, vec![]),
        reply_node("[RACE] Onderon Iziz Coliseum Speedway (4 Laps | 1,600 cr Prize)", S_SWP_GO_OND, vec![]),
        reply_node("[GRAND PRIX] Nar Shaddaa Neon Super-Speedway (5 Laps | 3,500 cr + Cup!)", S_SWP_GO_NAR, vec![]),
        reply_node("[Buy Chassis - 1,200 cr] Aratech 74-Z Interceptor (+38 km/h top speed & tighter grip)", S_SWP_BUY_B1, vec![rlink(5)]),
        reply_node("[Buy Chassis - 3,000 cr] Corellian Zephyr-G Grand Prix (+76 km/h & elite boost)", S_SWP_BUY_B2, vec![rlink(5)]),
        reply_node("[Upgrade Engine] Next Tier (+26 km/h top speed | 450-1,350 cr)", S_SWP_UP_ENG, vec![rlink(5)]),
        reply_node("[Upgrade Ion Thrusters] Next Tier (+22 km/h boost & cooler redline | 400-1,200 cr)", S_SWP_UP_THR, vec![rlink(5)]),
        reply_node("[Upgrade Gyro Stabilizers] Next Tier (+14% banked steering grip | 350-1,050 cr)", S_SWP_UP_GYR, vec![rlink(5)]),
        reply_node("[Upgrade Repulsor Vanes] Next Tier (+3.5% slipstream draft pull | 350-1,050 cr)", S_SWP_UP_VAN, vec![rlink(5)]),
        reply_node("[Back to Pit Hub]", "", vec![rlink(1)]),
        reply_node("[Step away from the Swoop Pit]", "", vec![]),
        reply_node("[Livery] Crimson Grand Prix Red", S_SWP_PNT_0, vec![rlink(5)]),
        reply_node("[Livery] Republic Cyan & Gold", S_SWP_PNT_1, vec![rlink(5)]),
        reply_node("[Livery] Obsidian Sith Violet", S_SWP_PNT_2, vec![rlink(5)]),
        reply_node("[Livery] Corellian Emerald & Chrome", S_SWP_PNT_3, vec![rlink(5)]),
    ];

    wrap_dlg(vec![link(0, S_SWP_IS_CHMP), rlink(1)], entries, replies)
}

/// 2. Ebon Hawk Aegis-9 Starfighter Tactical Flight Deck (`pr_flight_deck`).
pub fn build_flight_deck_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Aegis-Nine tactical flight deck online, General. Starfighter launch cradle armed, deflector shields at one hundred percent, and Force focus sensors calibrated. Select your sortie vector.",
            "pr_spc_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(4)],
        ),
        voiced_entry(
            "Vector locked: Peragus Debris Field. Hostile Sith interceptors are sweeping the asteroid belt. Engage twin lasers, test your Force Reflex focus, and clear the sector.",
            "pr_spc_per",
            S_SPC_GO_PER,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Vector locked: Nar Shaddaa Orbit. InterGalactic Banking Clan shell freighters and Exchange raiders are running contraband along the trade lane. Intercept the convoy and neutralize their escorts!",
            "pr_spc_nar",
            S_SPC_GO_NAR,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Vector locked: Onderon High Orbit. Sith blockade cruisers and interceptor squadrons are tightening the noose above Iziz. Break the fighter screen and cripple their command ship!",
            "pr_spc_ond",
            S_SPC_GO_OND,
            vec![rlink(4)],
        ),
        voiced_entry(
            "Warning: deep-space coordinates confirmed beyond the Outer Rim. True Sith Empire picket ships detected ahead of the storm front. Hold fast, General--clear the Unknown Regions vanguard!",
            "pr_spc_unk",
            S_SPC_GO_UNK,
            vec![rlink(4)],
        ),
    ];

    let replies = vec![
        reply_node("[LAUNCH SORTIE 1] Peragus Debris Skirmish (8 Hostiles | 600 cr)", "", vec![rlink(1)]),
        reply_node("[LAUNCH SORTIE 2] Nar Shaddaa IGBC Convoy Raid (12 Hostiles | 1,250 cr)", "", vec![rlink(2)]),
        reply_node("[LAUNCH SORTIE 3] Onderon Orbital Blockade (14 Hostiles | 1,800 cr)", "", vec![rlink(3)]),
        reply_node("[LAUNCH SORTIE 4] Unknown Regions True Sith Vanguard (18 Hostiles | 3,000 cr)", "", vec![rlink(4)]),
        reply_node("[Stand down from Flight Deck]", "", vec![]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_dialogue::model::res_text;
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
        server.area = Some(area);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        Runner::new(server, Definitions::parse("").unwrap())
    }

    #[test]
    fn phase_d_dialogues_garage_upgrades_and_payouts() {
        for (name, dlg) in [
            ("pr_swp_garage", build_swoop_garage_dlg()),
            ("pr_flight_deck", build_flight_deck_dlg()),
        ] {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name}");
            for (i, e) in dlg.entries.iter().enumerate() {
                assert_eq!(e.no_vo, 0, "{name} E{i} voiced");
                let vo = res_text(&e.sound);
                assert!(!vo.is_empty() && vo.len() <= 16);
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} ASCII");
            }
        }

        let mut r = make_runner("301nar", 5000);
        ensure_globals(&mut r);
        let base_speed = current_swoop_build(&r).top_speed_kmh();
        let _ = run_custom_dialogue_script(&mut r, S_SWP_BUY_B1, 0);
        let _ = run_custom_dialogue_script(&mut r, S_SWP_UP_ENG, 0);
        let _ = run_custom_dialogue_script(&mut r, S_SWP_PNT_2, 0);
        let upgraded = current_swoop_build(&r);
        assert_eq!(upgraded.chassis, 1);
        assert_eq!(upgraded.engine, 1);
        assert_eq!(upgraded.paint, 2);
        assert!(upgraded.top_speed_kmh() > base_speed + 50.0);

        // Queue & consume race launch + record Grand Prix win
        let _ = run_custom_dialogue_script(&mut r, S_SWP_GO_NAR, 0);
        assert!(matches!(
            take_pending_arcade_launch(),
            Some(ArcadeLaunch::Swoop {
                track: SwoopTrack::NarShaddaaGrandPrix,
                ..
            })
        ));
        record_swoop_result(&mut r, SwoopTrack::NarShaddaaGrandPrix, 1, 24.5);
        assert_eq!(get_global(&r, GLOBAL_SWOOP_CUP), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SWP_CUP, 0), Some(Some(1)));

        // Starfighter sortie launch & payout
        let _ = run_custom_dialogue_script(&mut r, S_SPC_GO_UNK, 0);
        assert!(matches!(
            take_pending_arcade_launch(),
            Some(ArcadeLaunch::Starfighter {
                mission: StarfighterMission::UnknownRegionsVanguard
            })
        ));
        record_starfighter_result(&mut r, StarfighterMission::UnknownRegionsVanguard, true, 4800);
        assert_eq!(get_global(&r, GLOBAL_SPACE_RANK), 1);
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_SPC_ACE, 0), Some(Some(1)));
    }

    #[test]
    fn live_phase_d_entities_spawn_grounded_across_all_five_modules() {
        let game = std::path::PathBuf::from(
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        );
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        for module in ["003ebo", "202tel", "601dan", "502ond", "301nar"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            let spawned = ensure_module_spawns(&mut runner);
            assert!(spawned >= 1, "{module}: expected Phase D entities");
            let area = runner.server.area.as_ref().unwrap();
            let mut checked = 0usize;
            for &oid in &area.list {
                let (tag, pos) = match area.get(oid) {
                    Some(Thing::Placeable(p)) if p.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position())
                    }
                    Some(Thing::Creature(c)) if c.data.object.tag.starts_with(b"pr_") => {
                        assert_ne!(c.data.stats.head, 0, "{module}: Rixx missing head=1!");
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
}
