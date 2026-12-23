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
/// Bitmask of planetary Chief Swoop Mechanics the player has already met (`bit0`=Telos, `bit1`=Nar Shaddaa, `bit2`=Onderon).
pub const GLOBAL_SWOOP_MET: &str = "PR_SWOOP_MET";
/// Highest pit-bay rival tier beaten on each walkable swoop circuit (`0`=none, `1`=beat #3, `2`=beat #2, `3`=beat #1 Champion).
pub const GLOBAL_SWOOP_TIER_TEL: &str = "PR_SWP_T_TEL";
pub const GLOBAL_SWOOP_TIER_NAR: &str = "PR_SWP_T_NAR";
pub const GLOBAL_SWOOP_TIER_OND: &str = "PR_SWP_T_OND";
pub const GLOBAL_SWOOP_TIER_DAN: &str = "PR_SWP_T_DAN";
/// Player's recorded personal-best lap time per planet (seconds + hundredths, `0` = no time yet).
pub const GLOBAL_SWOOP_BS_TEL: &str = "PR_SWP_BS_TEL";
pub const GLOBAL_SWOOP_BM_TEL: &str = "PR_SWP_BM_TEL";
pub const GLOBAL_SWOOP_BS_NAR: &str = "PR_SWP_BS_NAR";
pub const GLOBAL_SWOOP_BM_NAR: &str = "PR_SWP_BM_NAR";
pub const GLOBAL_SWOOP_BS_OND: &str = "PR_SWP_BS_OND";
pub const GLOBAL_SWOOP_BM_OND: &str = "PR_SWP_BM_OND";
pub const GLOBAL_SWOOP_BS_DAN: &str = "PR_SWP_BS_DAN";
pub const GLOBAL_SWOOP_BM_DAN: &str = "PR_SWP_BM_DAN";

/// Bitmask of cleared Jedi Starfighter space sorties (`bit0..=bit3`).
pub const GLOBAL_SPACE_MISSIONS: &str = "PR_SPACE_MISSIONS";
/// Ace Pilot Rank (`0..=4`, total distinct sorties cleared).
pub const GLOBAL_SPACE_RANK: &str = "PR_SPACE_RANK";

// --- Templates, Tags & Dialogues (<= 16 ASCII bytes) ------------------------------------------------

pub const TPL_SWOOP_KIOSK: &str = "pr_swoop_kiosk";
pub const TPL_SWOOP_RACER: &str = "pr_swoop_racer";
pub const TPL_SWOOP_PADDOCK: &str = "pr_swoop_paddock";
pub const TPL_FLIGHT_DECK: &str = "pr_flight_deck";

pub const TAG_SWOOP_KIOSK: &[u8] = b"pr_swoop_kiosk";
pub const TAG_SWOOP_RACER: &[u8] = b"pr_swoop_racer";
pub const TAG_SWOOP_PADDOCK: &[u8] = b"pr_swp_paddock";
pub const TAG_SWOOP_EXIT: &[u8] = b"pr_swp_exit";
pub const TAG_SWOOP_RIXX: &[u8] = b"pr_swp_rixx";
pub const TAG_SWOOP_MECH: &[u8] = b"pr_swp_mech";
pub const TAG_SWOOP_MERCH: &[u8] = b"pr_swp_merch";
pub const TAG_SWOOP_MARSHAL: &[u8] = b"pr_swp_marshal";
pub const TAG_SWOOP_STORE: &str = "pr_swp_store";
pub const TAG_FLIGHT_DECK: &[u8] = b"pr_flight_deck";

pub const DLG_SWOOP_GARAGE: &str = "pr_swp_garage";
pub const DLG_SWOOP_BIKE: &str = "pr_swp_bike";
pub const DLG_MECH_TEL: &str = "pr_mech_tel";
pub const DLG_MECH_NAR: &str = "pr_mech_nar";
pub const DLG_MECH_OND: &str = "pr_mech_ond";
pub const DLG_MERCH_TEL: &str = "pr_merch_tel";
pub const DLG_MERCH_NAR: &str = "pr_merch_nar";
pub const DLG_MERCH_OND: &str = "pr_merch_ond";
pub const DLG_MARS_TEL: &str = "pr_mars_tel";
pub const DLG_MARS_NAR: &str = "pr_mars_nar";
pub const DLG_MARS_OND: &str = "pr_mars_ond";
pub const DLG_SPEC_ACCEL: &str = "pr_spec_accel";
pub const DLG_SPEC_TURN: &str = "pr_spec_turn";
pub const DLG_SPEC_GEAR: &str = "pr_spec_gear";
pub const DLG_RCR_TEL_3: &str = "pr_rcr_tel3";
pub const DLG_RCR_TEL_2: &str = "pr_rcr_tel2";
pub const DLG_RCR_TEL_1: &str = "pr_rcr_tel1";
pub const DLG_RCR_NAR_3: &str = "pr_rcr_nar3";
pub const DLG_RCR_NAR_2: &str = "pr_rcr_nar2";
pub const DLG_RCR_NAR_1: &str = "pr_rcr_nar1";
pub const DLG_RCR_OND_3: &str = "pr_rcr_ond3";
pub const DLG_RCR_OND_2: &str = "pr_rcr_ond2";
pub const DLG_RCR_OND_1: &str = "pr_rcr_ond1";
pub const DLG_FLIGHT_DECK: &str = "pr_flight_deck";

// --- Custom Object & Dialogue Script Names (<= 16 ASCII bytes) --------------------------------------

const S_OBJ_SWOOP_USE: &str = "pr_swp_use";
const S_OBJ_BIKE_USE: &str = "pr_swp_bike_u";
const S_OBJ_EXIT_USE: &str = "pr_swp_exit_u";
const S_OBJ_FLIGHT_USE: &str = "pr_flt_use";
const S_SWP_OPEN_SHOP: &str = "pr_swp_shop";
const S_SWP_LEAVE_HUB: &str = "pr_swp_leave";
const S_SWP_GO_HERE: &str = "pr_swp_gohere";
const S_SWP_MET_TEL: &str = "pr_swp_mt0";
const S_SWP_MET_NAR: &str = "pr_swp_mt1";
const S_SWP_MET_OND: &str = "pr_swp_mt2";
const S_SWP_SET_TEL: &str = "pr_swp_sm0";
const S_SWP_SET_NAR: &str = "pr_swp_sm1";
const S_SWP_SET_OND: &str = "pr_swp_sm2";
const S_SWP_TEL_GE1: &str = "pr_swp_t1";
const S_SWP_TEL_GE2: &str = "pr_swp_t2";
const S_SWP_TEL_GE3: &str = "pr_swp_t3";
const S_SWP_TEL_CHMP_F: &str = "pr_swp_t3f";
const S_SWP_NAR_GE1: &str = "pr_swp_n1";
const S_SWP_NAR_GE2: &str = "pr_swp_n2";
const S_SWP_NAR_GE3: &str = "pr_swp_n3";
const S_SWP_OND_GE1: &str = "pr_swp_o1";
const S_SWP_OND_GE2: &str = "pr_swp_o2";
const S_SWP_OND_GE3: &str = "pr_swp_o3";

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
            "telos" | "202tel" | "211tel" | "orbital" => Some(Self::TelosOrbital),
            "dantooine" | "601dan" | "khoonda" => Some(Self::DantooineTriOval),
            "onderon" | "502ond" | "510ond" | "iziz" => Some(Self::OnderonColiseum),
            "narshaddaa" | "nar" | "301nar" | "371nar" | "grandprix" | "gp" => Some(Self::NarShaddaaGrandPrix),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::TelosOrbital => "TELOS CITADEL SKYWAY CIRCUIT",
            Self::DantooineTriOval => "DANTOOINE KHOONDA CANYON RUN",
            Self::OnderonColiseum => "ONDERON IZIZ SKYWAY CIRCUIT",
            Self::NarShaddaaGrandPrix => "NAR SHADDAA NEON GRAND PRIX",
        }
    }

    /// 1-lap timed drag-strip + banked Podracer-style sweeping turn circuit!
    pub fn laps(self) -> u32 {
        1
    }

    /// Target track record time (seconds) to beat for 1st-place payout & vanilla swoop victory.
    pub fn target_record_s(self) -> f32 {
        match self {
            Self::TelosOrbital => 38.0,
            Self::DantooineTriOval => 37.0,
            Self::OnderonColiseum => 35.5,
            Self::NarShaddaaGrandPrix => 34.0,
        }
    }

    /// Pit-bay competing racer ladder times `[#3 Bronze, #2 Silver Rival, #1 Track Champion]` (seconds).
    pub fn racer_times_s(self) -> [f32; 3] {
        let champ = self.target_record_s();
        [champ + 6.0, champ + 3.0, champ]
    }

    /// Pit-bay competing racer names `[#3 Bronze, #2 Silver Rival, #1 Track Champion]`.
    pub fn racer_names(self) -> [&'static str; 3] {
        match self {
            Self::TelosOrbital => ["Teev-On", "Krex-Dorr", "Syla'na"],
            Self::DantooineTriOval => ["Verr-K", "Doran", "Kess"],
            Self::OnderonColiseum => ["Lorm-Va", "Krassk", "Vora-Tal"],
            Self::NarShaddaaGrandPrix => ["Greez-Ka", "Dax-Vex", "Ryla'vi"],
        }
    }

    /// Formats a lap time in seconds as `M:SS.CC` (e.g. `0:36.42`).
    pub fn format_time(secs: f32) -> String {
        let clamped = secs.clamp(0.0, 599.99);
        let mins = (clamped / 60.0).floor() as u32;
        let rem = clamped - (mins as f32) * 60.0;
        format!("{mins}:{rem:05.2}")
    }

    /// Builds the live sorted planetary standings `Vec<(rank 1..=4, name, time_s, is_player)>`.
    /// When `player_best_s` beats the existing champion, the player is listed at `#1` with their
    /// exact recorded time and the former champion shifts down to `#2`!
    pub fn standings(self, player_best_s: Option<f32>, player_name: &str) -> Vec<(u8, String, f32, bool)> {
        let times = self.racer_times_s();
        let names = self.racer_names();
        let mut rows: Vec<(String, f32, bool)> = vec![
            (names[2].to_string(), times[2], false),
            (names[1].to_string(), times[1], false),
            (names[0].to_string(), times[0], false),
        ];
        if let Some(pt) = player_best_s.filter(|&t| t > 1.0 && t < 250.0) {
            rows.push((player_name.to_string(), pt, true));
        }
        rows.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.cmp(&a.2)) // Tie goes to player!
        });
        rows.into_iter()
            .enumerate()
            .map(|(idx, (n, t, is_p))| ((idx + 1) as u8, n, t, is_p))
            .collect()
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
        /// Player's previously saved personal-best lap time in centiseconds (`0` = none yet).
        best_cs: u32,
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
const PLC_APP_CRATE: u32 = 25;
// Real KOTOR II `placeables.2da` Swoop Bikes, Track Monitors & Star Wars Mechanic Bay Props!
const PLC_APP_FOOTLOCKER: u32 = 39;      // PLC_FootLker
const PLC_APP_SWOOP_BIKE_1: u32 = 110;   // PLC_SwpBike1 (iconic rust-red Ebon Hawk swoop bike!)
const PLC_APP_SWOOP_BIKE_2: u32 = 111;   // PLC_SwpBike2 (gunmetal-blue rival swoop bike!)
const PLC_APP_SWOOP_ENGINE: u32 = 112;   // PLC_SwpEngin (exposed spare swoop engine!)
const PLC_APP_REPAIR_TABLE: u32 = 168;   // PLC_RepTab1  (mechanic repair table!)
const PLC_APP_BARREL_1: u32 = 285;       // PLC_barrel1  (fuel drum)
const PLC_APP_BARREL_2: u32 = 286;       // PLC_barrel2  (fuel drum)
const PLC_APP_LONG_BENCH: u32 = 305;     // PLC_Lbench   (pit-crew bench)
const PLC_APP_LOCKER: u32 = 306;         // PLC_lockers  (parts locker)
const PLC_APP_POWER_GEN: u32 = 314;      // PLC_pgen     (industrial power generator)
const PLC_APP_TOOLS: u32 = 329;          // PLC_tools    (mechanic tool kit)
const PLC_APP_WORK_TABLE: u32 = 335;     // PLC_wrkTable (parts counter / workbench)
const PLC_APP_COMP_DARK: u32 = 347;      // PLC_CompPnl_b (dark-grey exit console)
const PLC_APP_INFO_DARK: u32 = 349;      // PLC_InfoTerm_b (dark-grey pit telemetry terminal)
const PLC_APP_SWOOP_MON_1: u32 = 351;    // PLC_SwpMon01 (swoop track timing monitor!)
const PLC_APP_SWOOP_MON_2: u32 = 352;    // PLC_SwpMon02 (swoop track status monitor!)
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const APP_RIXX_VORN: u16 = 48; // Twi'lek_Male_01_C (alien!)
// Verified KOTOR II Alien appearances (`appearance.2da`) — 100% ALL ALIENS at the swoop races!
const APP_QUARREN: u16 = 537;       // Alien_Quarren_01 (`N_Quarren`)
const APP_SULLUSTAN: u16 = 601;     // Alien_Sullustan (`N_Sullustan`)
const APP_ITHORIAN_1: u16 = 72;     // Alien_Ithorian_01 (`C_Ithorian`)
const APP_ITHORIAN_2: u16 = 243;    // Alien_Ithorian_02
const APP_TRANDOSHAN_1: u16 = 464;  // Alien_Trandoshan_01
const APP_TRANDOSHAN_2: u16 = 465;  // Alien_Trandoshan_02
const APP_DUROS_1: u16 = 24;        // Alien_Duros_01
const APP_DUROS_2: u16 = 373;       // Alien_Duros_02
const APP_DUROS_3: u16 = 374;       // Alien_Duros_03
const APP_RODIAN_2: u16 = 256;      // Alien_Rodian_02
const APP_RODIAN_3: u16 = 257;      // Alien_Rodian_03
const APP_RODIAN_4: u16 = 258;      // Alien_Rodian_04
const APP_GRAN: u16 = 565;          // Alien_Gran_01
const APP_BITH: u16 = 12;           // Alien_Bith_01
const APP_TWILEK_M2: u16 = 269;     // Twilek_Male_02_C (head=1)
const APP_TWILEK_CHAMP_TEL: u16 = 270; // Twilek_Female_02_B (golden-tan/yellow Twi'lek in dark teal-blue racing suit + blue-tipped lekku!)
const APP_TWILEK_CHAMP_NAR: u16 = 47;  // Twilek_Female_01_A (`N_TwilekF` / `N_TwilekFA` green Twi'lek racer champion!)

const EBO_DECK_Z: f32 = 1.8000;
const DAN_KIOSK_Z: f32 = 8.0904;
const DAN_BIKE_Z: f32 = 7.9646;
const DAN_RIXX_Z: f32 = 8.0781;
const OND_PIT_Z: f32 = 10.0015;
const NAR_PIT_Z: f32 = 9.6655;

/// Returns `true` for the three vanilla KOTOR II swoop track modules that now open as
/// walkable on-foot Alien Swoop Paddock hubs (`211tel`, `371nar`, `510ond`).
pub fn is_swoop_track_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "211tel" | "371nar" | "510ond"
    )
}

/// World-space center `[cx, cy, z]` of the walkable Alien Swoop Paddock deck in `211tel`,
/// `371nar`, or `510ond` (aligned to each module's real launch tunnel deck elevation).
pub fn swoop_paddock_center(module: &str) -> Option<[f32; 3]> {
    match module.to_ascii_lowercase().as_str() {
        "211tel" => Some([0.0, 12.0, 41.20]),
        "371nar" => Some([0.0, 14.0, 17.55]),
        "510ond" => Some([0.0, 16.0, 109.00]),
        _ => None,
    }
}

/// Player entry spot `(pos, dir_xy)` on the open launch-lane apron facing into both the
/// covered modular left-side Pit-Stop Bay and the open track tunnel straight ahead.
pub fn swoop_paddock_entry(module: &str) -> Option<([f32; 3], [f32; 2])> {
    let [cx, cy, z] = swoop_paddock_center(module)?;
    Some(([cx + 2.4, cy - 8.2, z], [-0.22, 0.975]))
}

/// Appends the `18 m x 26 m` walkable Swoop Pit Paddock floor room (`pr_swoop_paddock`) into
/// `walkmesh` for `211tel`, `371nar`, or `510ond` (shared by both server `tsl-sim` and client
/// `tsl-render` walkmeshes so the party can walk freely around the pit & talk to alien NPCs).
pub fn append_swoop_paddock_walkmesh(module: &str, walkmesh: &mut tsl_walkmesh::Area) {
    let Some([cx, cy, z]) = swoop_paddock_center(module) else {
        return;
    };
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case("pr_swoop_paddock"))
    {
        return;
    }
    // Strip the vanilla minigame track rooms' walkmeshes (preserving room indices for `.vis` and
    // lighting!) so walkmesh raycasts / `room_index` / `Play::new` never snap the party 5-35 m
    // down onto the non-walkable swoop tunnel floor underneath our launch paddock deck.
    for room in &mut walkmesh.rooms {
        room.walkmesh = None;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    let mat = if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        3u32
    };
    let half_x = 8.4f32;
    let half_y = 12.4f32;
    let x0 = cx - half_x;
    let x1 = cx + half_x;
    let y0 = cy - half_y;
    let y1 = cy + half_y;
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
        model: tsl_formats::ResRef::new("pr_swoop_paddock"),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

pub fn is_phase_d_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "003ebo" | "202tel" | "601dan" | "502ond" | "301nar" | "211tel" | "371nar" | "510ond"
    )
}

pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    let m = module.to_ascii_lowercase();
    if let Some([cx, cy, z]) = swoop_paddock_center(&m) {
        return vec![
            // Warm industrial overhead hangar lamps inside the Covered Left-Side Pit-Stop Bay
            PhaseALight {
                position: [cx - 4.8, cy + 3.2, z + 3.6],
                colour: [1.0, 0.90, 0.72],
                radius: 13.0,
            },
            PhaseALight {
                position: [cx - 4.8, cy - 4.2, z + 3.6],
                colour: [0.98, 0.86, 0.68],
                radius: 13.0,
            },
            // Clean architectural fill over the open launch lane & starting signal truss
            PhaseALight {
                position: [cx + 3.2, cy + 5.5, z + 4.4],
                colour: [0.92, 0.94, 1.0],
                radius: 16.0,
            },
            PhaseALight {
                position: [cx + 2.5, cy - 6.5, z + 3.4],
                colour: [0.88, 0.90, 0.96],
                radius: 13.0,
            },
        ];
    }
    match m.as_str() {
        "003ebo" => vec![PhaseALight {
            position: [45.0, 46.6, EBO_DECK_Z + 1.9],
            colour: [0.20, 0.84, 1.0],
            radius: 6.5,
        }],
        "202tel" => Vec::new(),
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
        GLOBAL_SWOOP_MET,
        GLOBAL_SWOOP_TIER_TEL,
        GLOBAL_SWOOP_TIER_NAR,
        GLOBAL_SWOOP_TIER_OND,
        GLOBAL_SWOOP_TIER_DAN,
        GLOBAL_SWOOP_BS_TEL,
        GLOBAL_SWOOP_BM_TEL,
        GLOBAL_SWOOP_BS_NAR,
        GLOBAL_SWOOP_BM_NAR,
        GLOBAL_SWOOP_BS_OND,
        GLOBAL_SWOOP_BM_OND,
        GLOBAL_SWOOP_BS_DAN,
        GLOBAL_SWOOP_BM_DAN,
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

fn set_bool_global(runner: &mut Runner, name: &str, value: bool) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_BOOLEAN);
    }
    globals::set_value_boolean(&mut runner.server.globals, bytes, i32::from(value));
}

fn best_time_globals(track: SwoopTrack) -> (&'static str, &'static str) {
    match track {
        SwoopTrack::TelosOrbital => (GLOBAL_SWOOP_BS_TEL, GLOBAL_SWOOP_BM_TEL),
        SwoopTrack::NarShaddaaGrandPrix => (GLOBAL_SWOOP_BS_NAR, GLOBAL_SWOOP_BM_NAR),
        SwoopTrack::OnderonColiseum => (GLOBAL_SWOOP_BS_OND, GLOBAL_SWOOP_BM_OND),
        SwoopTrack::DantooineTriOval => (GLOBAL_SWOOP_BS_DAN, GLOBAL_SWOOP_BM_DAN),
    }
}

/// Returns the player's best saved lap time (seconds) on `track`, if any valid run was completed.
pub fn player_best_time_s(runner: &Runner, track: SwoopTrack) -> Option<f32> {
    let (g_sec, g_ms) = best_time_globals(track);
    let sec = get_global(runner, g_sec);
    let ms = get_global(runner, g_ms);
    if sec == 0 && ms == 0 {
        None
    } else {
        Some(sec as f32 + (ms as f32) / 100.0)
    }
}

/// Returns the Exile's display name for planetary swoop leaderboards (defaults to `"The Exile"`).
pub fn exile_racer_name(runner: &Runner) -> String {
    if let Some(pc) = crate::disturbances::exile_pc(runner)
        && let Some(c) = runner.creature_of(pc)
        && let Some((_, raw)) = c.data.stats.first_name.strings.first()
    {
        let s = String::from_utf8_lossy(raw).trim().to_string();
        if !s.is_empty() {
            return format!("YOU ({s})");
        }
    }
    "YOU (The Exile)".to_string()
}

/// Formats a compact one-line planetary leaderboard summary for Track Marshal / Terminal dialogues.
pub fn format_board_line(runner: &Runner, track: SwoopTrack) -> String {
    let player_best = player_best_time_s(runner, track);
    let player_name = exile_racer_name(runner);
    let rows = track.standings(player_best, &player_name);
    rows.into_iter()
        .map(|(rank, name, t, _)| format!("#{rank} {name} ({})", SwoopTrack::format_time(t)))
        .collect::<Vec<_>>()
        .join(", ")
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

fn swoop_tier_credits(track: SwoopTrack, tier: u8) -> u32 {
    match tier {
        3 => track.prize_credits(),
        2 => track.prize_credits() / 2,
        1 => track.prize_credits() / 4,
        _ => 0,
    }
}

fn swoop_tier_xp(tier: u8) -> i32 {
    match tier {
        3 => 750,
        2 => 400,
        1 => 200,
        _ => 0,
    }
}

/// Persists a completed 1-Lap Timed Swoop Race result back into `GLOBALVARS.res` (both Phase D
/// custom globals AND vanilla KOTOR II swoop timing globals so planetary Swoop Coordinators
/// recognize your run and record!). Tier credits and XP are strictly one-time per track tier so
/// repeating a track after already beating the record updates your personal best without farming
/// duplicate XP or credits; early forfeits award nothing.
pub fn record_swoop_result(runner: &mut Runner, track: SwoopTrack, _place: u8, best_lap_s: f32) {
    ensure_globals(runner);
    let valid_lap = best_lap_s > 1.0 && best_lap_s < 250.0;
    let [t3, t2, t1] = track.racer_times_s();
    let beat_tier: u8 = if !valid_lap {
        0
    } else if best_lap_s <= t1 {
        3
    } else if best_lap_s <= t2 {
        2
    } else if best_lap_s <= t3 {
        1
    } else {
        0
    };
    let tier_global = match track {
        SwoopTrack::TelosOrbital => GLOBAL_SWOOP_TIER_TEL,
        SwoopTrack::NarShaddaaGrandPrix => GLOBAL_SWOOP_TIER_NAR,
        SwoopTrack::OnderonColiseum => GLOBAL_SWOOP_TIER_OND,
        SwoopTrack::DantooineTriOval => GLOBAL_SWOOP_TIER_DAN,
    };
    let prev_tier = {
        let saved = get_global(runner, tier_global).min(3);
        if (get_global(runner, GLOBAL_SWOOP_WINS) & track.bit()) != 0 {
            saved.max(3)
        } else {
            saved
        }
    };
    let (payout, xp) = if beat_tier > prev_tier {
        set_global(runner, tier_global, beat_tier);
        let cr = swoop_tier_credits(track, beat_tier)
            .saturating_sub(swoop_tier_credits(track, prev_tier));
        let earned_xp = (swoop_tier_xp(beat_tier) - swoop_tier_xp(prev_tier)).max(0);
        (cr, earned_xp)
    } else {
        (0, 0)
    };
    let beat_record = beat_tier >= 3;
    if payout > 0 && adjust_pc_gold(runner, payout as i32) {
        runner.server.summary_events.push((1, payout));
    }
    if xp > 0 {
        award_xp(runner, 0, xp);
    }
    // Persist player's personal-best lap time per planet (ignoring early forfeits >= 250 s).
    if valid_lap {
        let (g_sec, g_ms) = best_time_globals(track);
        let prev_best = player_best_time_s(runner, track);
        if prev_best.is_none_or(|p| best_lap_s < p) {
            let clamped_best = best_lap_s.clamp(1.0, 250.0);
            let total_sec = clamped_best.floor() as u8;
            let hundredths_best = ((clamped_best.fract() * 100.0).round() as u8).min(99);
            set_global(runner, g_sec, total_sec);
            set_global(runner, g_ms, hundredths_best);
        }
    }
    // Sync vanilla KOTOR II swoop timing globals (`MIN_TIME_*`, `211TEL_SWOOP_*`, `211TEL_Swoop_Run`).
    let clamped = best_lap_s.clamp(1.0, 250.0);
    let mins = (clamped / 60.0).floor() as u8;
    let secs = (clamped % 60.0).floor() as u8;
    let hundredths = ((clamped.fract() * 100.0).round() as u8).min(99);
    if valid_lap {
        set_global(runner, "MIN_TIME_MIN", mins);
        set_global(runner, "MIN_TIME_SEC", secs);
        set_global(runner, "MIN_TIME_MIL", hundredths);
        if track == SwoopTrack::TelosOrbital {
            set_global(runner, "211TEL_SWOOP_MIN", mins);
            set_global(runner, "211TEL_SWOOP_SEC", secs);
            set_global(runner, "211TEL_SWOOP_MSEC", hundredths);
            set_bool_global(runner, "211TEL_Swoop_Run", true);
            if beat_record {
                set_global(runner, "Tar_SwoopStatus", 2);
            }
        }
    }
    if beat_record {
        let mask = get_global(runner, GLOBAL_SWOOP_WINS) | track.bit();
        set_global(runner, GLOBAL_SWOOP_WINS, mask);
        if track == SwoopTrack::NarShaddaaGrandPrix {
            set_global(runner, GLOBAL_SWOOP_CUP, 1);
        }
    }
    // Refresh live Track Marshal leaderboard dialogues & pit-bay rival rank labels immediately!
    register_dialogues(runner);
    refresh_paddock_racer_titles(runner);
    println!(
        "phase_d: Swoop Race finished ({}, time {mins}:{secs:02}.{hundredths:02}, record={}s, tier {prev_tier}->{beat_tier}) -> +{payout} cr, +{xp} XP",
        track.display_name(),
        track.target_record_s()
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
    if name == S_OBJ_EXIT_USE {
        return_from_swoop_paddock(runner, self_object);
        return true;
    }
    let dlg = match name {
        S_OBJ_SWOOP_USE => DLG_SWOOP_GARAGE,
        S_OBJ_BIKE_USE => DLG_SWOOP_BIKE,
        S_OBJ_FLIGHT_USE => DLG_FLIGHT_DECK,
        _ => return false,
    };
    register_dialogues(runner);
    start_conversation(runner, self_object, dlg);
    true
}

fn return_from_swoop_paddock(runner: &mut Runner, caller: u32) {
    let m = active_module_lower(runner);
    let (dest, wp) = match m.as_str() {
        "211tel" => ("207tel", "211TEL_Swoop_Return"),
        "371nar" => ("302nar", ""),
        "510ond" => ("503ond", "From_510OND"),
        _ => ("207tel", ""),
    };
    let _ = runner.engine_call(
        "StartNewModule",
        &[
            Value::String(dest.to_string()),
            Value::String(wp.to_string()),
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

fn open_paddock_store(runner: &mut Runner, owner: u32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let Some(store_id) = find_store_by_tag(runner, TAG_SWOOP_STORE.as_bytes()) else {
        return;
    };
    let _ = runner.engine_call(
        "OpenStore",
        &[Value::Object(store_id), Value::Object(pc), Value::Int(0), Value::Int(0)],
        owner,
    );
}

fn current_module_track(runner: &Runner) -> SwoopTrack {
    SwoopTrack::from_name(&active_module_lower(runner)).unwrap_or(SwoopTrack::TelosOrbital)
}

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_SWP_OPEN_SHOP => {
            open_paddock_store(runner, owner);
            Some(None)
        }
        S_SWP_LEAVE_HUB => {
            return_from_swoop_paddock(runner, owner);
            Some(None)
        }
        S_SWP_GO_HERE => {
            let track = current_module_track(runner);
            let best_cs = player_best_time_s(runner, track)
                .map_or(0, |t| (t * 100.0).round() as u32);
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track,
                build: current_swoop_build(runner),
                best_cs,
            });
            Some(None)
        }
        S_SWP_MET_TEL => Some(Some(i32::from((get_global(runner, GLOBAL_SWOOP_MET) & 1) != 0))),
        S_SWP_MET_NAR => Some(Some(i32::from((get_global(runner, GLOBAL_SWOOP_MET) & 2) != 0))),
        S_SWP_MET_OND => Some(Some(i32::from((get_global(runner, GLOBAL_SWOOP_MET) & 4) != 0))),
        S_SWP_SET_TEL => {
            let m = get_global(runner, GLOBAL_SWOOP_MET) | 1;
            set_global(runner, GLOBAL_SWOOP_MET, m);
            Some(None)
        }
        S_SWP_SET_NAR => {
            let m = get_global(runner, GLOBAL_SWOOP_MET) | 2;
            set_global(runner, GLOBAL_SWOOP_MET, m);
            Some(None)
        }
        S_SWP_SET_OND => {
            let m = get_global(runner, GLOBAL_SWOOP_MET) | 4;
            set_global(runner, GLOBAL_SWOOP_MET, m);
            Some(None)
        }
        S_SWP_TEL_GE1 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 1))),
        S_SWP_TEL_GE2 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 2))),
        S_SWP_TEL_GE3 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 3))),
        S_SWP_TEL_CHMP_F => {
            let beat_champ = get_global(runner, GLOBAL_SWOOP_TIER_TEL) >= 3;
            let pc_female = crate::disturbances::exile_pc(runner)
                .and_then(|id| runner.creature_of(id))
                .is_some_and(|c| c.data.stats.gender == 1);
            Some(Some(i32::from(beat_champ && pc_female)))
        }
        S_SWP_NAR_GE1 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_NAR) >= 1))),
        S_SWP_NAR_GE2 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_NAR) >= 2))),
        S_SWP_NAR_GE3 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_NAR) >= 3))),
        S_SWP_OND_GE1 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_OND) >= 1))),
        S_SWP_OND_GE2 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_OND) >= 2))),
        S_SWP_OND_GE3 => Some(Some(i32::from(get_global(runner, GLOBAL_SWOOP_TIER_OND) >= 3))),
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
            let best_cs = player_best_time_s(runner, SwoopTrack::TelosOrbital)
                .map_or(0, |t| (t * 100.0).round() as u32);
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::TelosOrbital,
                build: current_swoop_build(runner),
                best_cs,
            });
            Some(None)
        }
        S_SWP_GO_DAN => {
            let best_cs = player_best_time_s(runner, SwoopTrack::DantooineTriOval)
                .map_or(0, |t| (t * 100.0).round() as u32);
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::DantooineTriOval,
                build: current_swoop_build(runner),
                best_cs,
            });
            Some(None)
        }
        S_SWP_GO_OND => {
            let best_cs = player_best_time_s(runner, SwoopTrack::OnderonColiseum)
                .map_or(0, |t| (t * 100.0).round() as u32);
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::OnderonColiseum,
                build: current_swoop_build(runner),
                best_cs,
            });
            Some(None)
        }
        S_SWP_GO_NAR => {
            let best_cs = player_best_time_s(runner, SwoopTrack::NarShaddaaGrandPrix)
                .map_or(0, |t| (t * 100.0).round() as u32);
            queue_arcade_launch(ArcadeLaunch::Swoop {
                track: SwoopTrack::NarShaddaaGrandPrix,
                build: current_swoop_build(runner),
                best_cs,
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

fn find_store_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Store(s)) if s.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn spawn_paddock_store(runner: &mut Runner, display_name: &str, pos: [f32; 3], items: &[&str]) -> u32 {
    if let Some(existing) = find_store_by_tag(runner, TAG_SWOOP_STORE.as_bytes()) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut st = tsl_world::Store::new(id);
    st.object.tag = TAG_SWOOP_STORE.as_bytes().to_vec();
    st.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    st.object.set_position(pos.map(f32::to_bits), false);
    st.mark_up = 100;
    st.mark_down = 25;
    st.buy_sell_flag = 3;
    for tpl in items {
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
            item.flags |= tsl_world::item::flags::IDENTIFIED | 0x4;
            item.stack_size = item.stack_size.max(1);
            st.inventory.push(item);
        } else {
            item.object.tag = tpl.as_bytes().to_vec();
            item.flags |= tsl_world::item::flags::IDENTIFIED | 0x4;
            item.stack_size = 1;
            st.inventory.push(item);
        }
    }
    runner.server.module.tags.add(&st.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        st.object.area = area.header.id;
        area.objects.insert(id, Thing::Store(Box::new(st)));
        area.add_to_list(id);
    }
    id.0
}

#[allow(clippy::too_many_arguments)]
fn spawn_paddock_deck(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    pos: [f32; 3],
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
    p.appearance = PLC_APP_CRATE;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object.set_orientation([0.0f32.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits()]);
    p.bearing = 0.0f32.to_bits();
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 0;
    p.has_inventory = 0;
    p.is_static = 1;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    for slot in &mut p.scripts {
        slot.clear();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        area.objects.insert(id, Thing::Placeable(Box::new(p)));
        area.add_to_list(id);
    }
    (id.0, true)
}

#[allow(clippy::too_many_arguments)]
fn spawn_alien_npc(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    appearance: u16,
    dlg: &str,
    pos: [f32; 3],
    yaw: f32,
) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object.set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = 160;
    c.object.current_hp = 160;
    c.current_hit_points_read = 160;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6;
    c.stats.gender = if matches!(appearance, APP_TWILEK_CHAMP_TEL | APP_TWILEK_CHAMP_NAR) {
        1
    } else {
        0
    };
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.object.plot = 1;
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    c.stats.head = 1; // Safe for modeltype=B aliens (e.g. Twi'lek) and ignored by full-body aliens.
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg);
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

fn snap_party_to_paddock(runner: &mut Runner, center: [f32; 3]) {
    let [cx, cy, z] = center;
    let party: Vec<u32> = runner.server.party.creatures.clone();
    let offsets: [[f32; 2]; 3] = [[2.4, -8.2], [0.8, -9.8], [4.0, -9.6]];
    for (idx, cid) in party.into_iter().enumerate() {
        let needs_snap = runner
            .creature_of(cid)
            .is_some_and(|c| (c.data.object.position()[2] - z).abs() > 1.2);
        if needs_snap {
            let [ox, oy] = offsets[idx.min(2)];
            let dst = [cx + ox, cy + oy, z];
            if let Some(area) = runner.server.area.as_mut() {
                area.set_position(ObjectId(cid), dst.map(f32::to_bits), true);
                if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(cid)) {
                    c.data
                        .object
                        .set_orientation([(-0.22f32).to_bits(), 0.975f32.to_bits(), 0.0f32.to_bits()]);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_placeable_app(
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
    // Overhead ceiling monitors (`pr_swp_mn1/mn2`) hang 3.25 m above the floor and must not block walking!
    let skip_pwk = tag.starts_with(b"pr_swp_mn");
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        if !skip_pwk {
            let s = &mut runner.server;
            if let Some(area) = s.area.as_mut() {
                let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
                area.ensure_placeable_collision(ObjectId(existing), &s.rules, &files);
            }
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
    let s = &mut runner.server;
    if let Some(area) = s.area.as_mut() {
        if skip_pwk {
            p.object.area = area.header.id;
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
        } else {
            let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
            area.place_placeable(p, &s.rules, &files);
        }
    }
    (id.0, true)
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
    // Always use authentic KOTOR II `placeables.2da` Swoop Bike (`PLC_SwpBike1`) & Dark Terminal
    // (`PLC_InfoTerm_b`) instead of procedural placeholder geometry!
    let (resolved_tpl, appearance) = if tag.eq_ignore_ascii_case(TAG_SWOOP_RACER) {
        ("", PLC_APP_SWOOP_BIKE_1)
    } else if tag.eq_ignore_ascii_case(TAG_SWOOP_KIOSK) {
        ("", PLC_APP_INFO_DARK)
    } else {
        (template, PLC_APP_COMP_PANEL)
    };
    spawn_placeable_app(
        runner,
        tag,
        resolved_tpl,
        display_name,
        appearance,
        dlg,
        use_script,
        pos,
        bearing_rad,
        0,
    )
}

fn spawn_rixx(runner: &mut Runner, pos: [f32; 3], yaw: f32) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, TAG_SWOOP_RIXX) {
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && c.data.object.current_hp <= 0
        {
            c.data.object.max_hp = 180;
            c.data.object.current_hp = 180;
            c.data.current_hit_points_read = 180;
        }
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
    d.register_custom_dlg(DLG_SWOOP_BIKE, build_swoop_bike_dlg());
    d.register_custom_dlg(DLG_MECH_TEL, build_mechanic_dlg(
        S_SWP_MET_TEL, S_SWP_SET_TEL,
        // Authentic KOTOR II Quarren alienese VO (`StreamVoice/avo/_Quar*`)!
        ("avo_quarangs1", "avo_quarcmntm1", "avo_quarcmntl1"),
        "avo_quarquess1", "avo_quarcmnts1", "avo_quarcmntm2", "avo_quarcmnts2",
        (
            "Hold everything, spacer -- pop that side cowling back up!",
            "Look at that intake manifold. That's a custom prototype accelerator -- never seen anything quite like it.",
            "Very unusual custom work. Top of the line eight years ago, though there are newer, faster aftermarket parts on the market now. Want me to tune her up?",
        ),
        "What else do you need?",
        "Pull her onto the Telos lift. Pick what you want bolted on -- modern coils, ion thrusters, drift gyros, or repulsor vanes.",
        "Bolts torqued and plasma lines bled. Keep her pinned in Gear 5 through the banked turn!",
    ));
    d.register_custom_dlg(DLG_MECH_NAR, build_mechanic_dlg(
        S_SWP_MET_NAR, S_SWP_SET_NAR,
        // Authentic KOTOR II Trandoshan alienese VO (`StreamVoice/avo/_Trod*`)!
        ("avo_trodgrets1", "avo_trodcmntm1", "avo_trodcmntl1"),
        "avo_trodcmnts1", "avo_trodcmnts2", "avo_trodcmntm2", "avo_trodcmnts3",
        (
            "Hsssk... step back from the cowling, outsider.",
            "Where did you get this custom prototype accelerator? No Hutt-sector tuner built a manifold this clean.",
            "Top of the line eight years ago -- rare custom work. Still hums sharp, though newer black-market coils and thrusters will push her much harder. Want upgrades?",
        ),
        "What else do you need?",
        "Hsssk -- show me what you want swapped on the Ebon Hawk's swoop: coils, illegal afterburners, drift gyros, or fresh paint.",
        "Done. Drift hard into the sweeping turn, hold high gear, and watch the odds boards melt!",
    ));
    d.register_custom_dlg(DLG_MECH_OND, build_mechanic_dlg(
        S_SWP_MET_OND, S_SWP_SET_OND,
        // Authentic KOTOR II Ithorian alienese VO (`StreamVoice/avo/_Itho*`)!
        ("avo_ithogrets1", "avo_ithocmntm1", "avo_ithocmntl1"),
        "avo_ithoquess1", "avo_ithocmnts1", "avo_ithocmntm2", "avo_ithocmnts2",
        (
            "Wait a moment, traveler... may I inspect your swoop bike's core?",
            "Remarkable. The harmonic hum inside comes from an unusual custom prototype accelerator -- a true artisan build.",
            "It would have been top of the line eight years ago. Newer aftermarket coils and skyway gyros have since surpassed it, however. Shall I fit modern components?",
        ),
        "What else do you need?",
        "Your swoop rests safely in the pit cradle. Choose which modern parts to pair with your custom frame.",
        "Balanced to the millimeter. Hold fifth gear out of the banked skyway turn and let her fly.",
    ));
    d.register_custom_dlg(DLG_MERCH_TEL, build_merchant_dlg(
        "avo_sullgrets1", "avo_sullhapym1",
        "Heh-heh! Nice swoop bike you rolled into the pit bay -- that's a really nice accelerator under the hood! Must be custom. I'm Nien-Ra, Telos pit-bay parts dealer. Need stims, pilot gear, or repair kits?",
        "Smart racer always packs spare repair kits and adrenaline stims. Have a look at my bench!",
    ));
    d.register_custom_dlg(DLG_MERCH_NAR, build_merchant_dlg(
        "avo_durogrets1", "avo_durocmntm1",
        "Whoa -- easy on the throttle, friend! That's a seriously nice custom accelerator on your Ebon Hawk bike. Name's Kaelo-Vin. Want to browse pilot gear, shields, and pit-bay supplies?",
        "Step right up -- finest pilot gear and salvage parts in the Nar Shaddaa pit bay!",
    ));
    d.register_custom_dlg(DLG_MERCH_OND, build_merchant_dlg(
        "avo_sullgrets2", "avo_sullcmntm1",
        "Greetings, pilot! Everyone in the pit bay is staring at your Ebon Hawk swoop -- what a remarkably custom accelerator! I am Teeb-Lo, pit quartermaster. Care to inspect pilot gear and field supplies?",
        "Right this way -- stocked fresh for the Onderon skyway racers.",
    ));
    let tel_board = format_board_line(runner, SwoopTrack::TelosOrbital);
    let tel_hi = if player_best_time_s(runner, SwoopTrack::TelosOrbital)
        .is_some_and(|t| t <= SwoopTrack::TelosOrbital.target_record_s())
    {
        format!("Telos Citadel Skyway Track -- Reevo on the flags! Make way for the NEW #1 TELOS CHAMPION! Live pit board: {tel_board}!")
    } else {
        format!("Telos Citadel Skyway Track -- Reevo on the flags! Heard you brought a custom-accelerator swoop into the pit bay. 1 LAP, TIMED: drag strip into the sweeping banked turn! Live pit board: {tel_board}!")
    };
    let nar_board = format_board_line(runner, SwoopTrack::NarShaddaaGrandPrix);
    let nar_hi = if player_best_time_s(runner, SwoopTrack::NarShaddaaGrandPrix)
        .is_some_and(|t| t <= SwoopTrack::NarShaddaaGrandPrix.target_record_s())
    {
        format!("Nar Shaddaa Neon Swoop Circuit -- Borr-K calling the start! Step aside for our NEW #1 GRAND PRIX CHAMPION! Live pit board: {nar_board}!")
    } else {
        format!("Nar Shaddaa Neon Swoop Circuit -- Borr-K calling the start! Nice custom accelerator on that Ebon Hawk rig! 1 LAP, TIMED! Live pit board: {nar_board}!")
    };
    let ond_board = format_board_line(runner, SwoopTrack::OnderonColiseum);
    let ond_hi = if player_best_time_s(runner, SwoopTrack::OnderonColiseum)
        .is_some_and(|t| t <= SwoopTrack::OnderonColiseum.target_record_s())
    {
        format!("Onderon Iziz Skyway Track -- Marshal Dax-Lo! All hail the NEW #1 IZIZ SKYWAY CHAMPION! Live pit board: {ond_board}!")
    } else {
        format!("Onderon Iziz Skyway Track -- Marshal Dax-Lo! Word traveled fast about your Ebon Hawk swoop's custom accelerator! 1 LAP, TIMED! Live pit board: {ond_board}!")
    };
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_MARS_TEL, build_marshal_dlg(
        "avo_rodimgrets1", "avo_rodimcmntm1", "avo_rodimhapys1",
        &tel_hi,
        "Listen sharp: W/RT accelerates, E/RB/LMB shifts UP through Gears 1 to 5 in the green RPM sweet-spot -- MAINTAIN HIGH GEAR! Hold Shift/LT while steering to DRIFT the banked turn for an exit boost, Space/A to JUMP mines & ramps, and F/X/RMB for manual plasma BOOST!",
        "Grid is hot, lights are armed! Roll onto the checkered line -- GO!",
    ));
    d.register_custom_dlg(DLG_MARS_NAR, build_marshal_dlg(
        "avo_grancmnts1", "avo_grancmntm1", "avo_granquess1",
        &nar_hi,
        "Controls: Shift UP (E / RB / LMB) in the green RPM band to stay pinned in Gear 5! Hold Shift / LT + Steer to DRIFT the banked turn, Space / A to JUMP mines and kickers, and F / X / RMB for plasma BOOST without cooking the core!",
        "Engines screaming -- clear the launch truss! Hit the Nar Shaddaa strip!",
    ));
    d.register_custom_dlg(DLG_MARS_OND, build_marshal_dlg(
        "avo_durogrets2", "avo_durocmntm2", "avo_durocmnts1",
        &ond_hi,
        "Keep her in Gear 5 (shift with E / RB / LMB in the green RPM bar), DRIFT (Shift / LT + Steer) through the wide banked curve for an exit surge, JUMP (Space / A) cleanly over hazard barriers, and fire BOOST (F / X / RMB) down the straights!",
        "Iziz wind shear is clear! Mount up and burn sky!",
    ));
    d.register_custom_dlg(DLG_SPEC_ACCEL, build_spectator_dlg(
        "avo_bithcmntm1",
        "Did you see the intake manifold on the Ebon Hawk's swoop bike? Oh, that has a really nice accelerator -- this must be custom! Nobody builds repulsor cores that clean anymore.",
    ));
    d.register_custom_dlg(DLG_SPEC_TURN, build_spectator_dlg(
        "avo_rodimcmntm2",
        "Watch out once you clear the drag strip! They added a huge banked swoop turn past the half-way arches -- kick the bike sideways into a drift and hold 5th gear out of the apex or you'll lose two seconds easy!",
    ));
    d.register_custom_dlg(DLG_SPEC_GEAR, build_spectator_dlg(
        "avo_grancmntm1",
        "You can jump right over the low plasma mines with your repulsors, and hitting a boost pad in Gear 5 launches you like a podracer! Talk to the chief mechanic inside the pit bay if you want newer coils bolted on.",
    ));
    // Competing Pit-Bay Swoop Racers (all 3 planets, with Telos hot #1/#2 rivalry + sultry female Twi'lek Champion!)
    d.register_custom_dlg(DLG_RCR_TEL_3, build_racer3_dlg(
        S_SWP_TEL_GE3, S_SWP_TEL_GE1,
        ("avo_bithcmntl1", "avo_bithcmntm2", "avo_bithgrets1"),
        "Unbelievable!! You blew past all three of us and took Syla'na's 0:38.00 crown! Every bettor on Citadel Station is scrambling to rewrite the odds board -- best racing I've seen in years!",
        "Whoa -- you smoked my 0:44.00 run! Finally, a hotshot new racer on the Telos circuit! Wait till you see Krex-Dorr's face if you knock him out of second place -- he's already losing his mind trying to catch Syla'na!",
        "Another pilot rolling into the Telos pit bay? Good luck cracking the board! My record sits at 0:44.00 -- beat that first before you even look at Krex-Dorr and Syla'na. Those two have been trading #1 back and forth all month!",
    ));
    d.register_custom_dlg(DLG_RCR_TEL_2, build_telos_rival2_dlg());
    d.register_custom_dlg(DLG_RCR_TEL_1, build_telos_champ_dlg());
    d.register_custom_dlg(DLG_RCR_NAR_3, build_racer3_dlg(
        S_SWP_NAR_GE3, S_SWP_NAR_GE1,
        ("avo_rodimhapyl1", "avo_rodimhapym1", "avo_rodimgrets2"),
        "Hutt's beard -- you actually took Ryla'vi's 0:34.00 Grand Prix record?! The whole Refugee Sector is buzzing about the new swoop ace!",
        "Ha! You beat my 0:40.00 time clean! Awesome to see fresh blood shaking up the Nar Shaddaa pit bay -- go rattle Dax-Vex in second place next!",
        "Nice custom accelerator on that bike, spacer. My time on the neon circuit is 0:40.00 -- beat that and the pit regulars will really start cheering!",
    ));
    d.register_custom_dlg(DLG_RCR_NAR_2, build_rival2_dlg(
        S_SWP_NAR_GE3, S_SWP_NAR_GE2,
        ("avo_twilmcmntm1", "avo_twilmangm1", "avo_twilmmockm1"),
        "Alright, alright... you beat my 0:37.00 AND Ryla'vi's 0:34.00. Fine! Take the glory -- I'm stripping my coils tonight and coming back faster.",
        "Hold on -- YOU knocked me out of second place?! Beat my 0:37.00 with some freighter swoop?! That's an insult! See how cocky you feel when you try catching Ryla'vi's 0:34.00!",
        "Stay out of my lane, rookie. I'm holding second place at 0:37.00 and Ryla'vi's been gloating from #1 all week. Beat 0:37.00 if you think you belong in this pit!",
    ));
    d.register_custom_dlg(DLG_RCR_NAR_1, build_racer1_dlg(
        S_SWP_NAR_GE3, S_SWP_NAR_GE2,
        ("avo_twilfhapym1", "avo_twilflaffm1", "avo_twilfgretm1"),
        "Incredible run, champion! Nobody has touched my 0:34.00 on Nar Shaddaa in two seasons -- you earned every credit of that Grand Prix crown!",
        "Ooh, you knocked Dax-Vex down to third? He's been fuming ever since! Step up and see if that custom manifold can beat my 0:34.00 Grand Prix record.",
        "Welcome to the Nar Shaddaa Grand Prix pit bay, newcomer. I'm Ryla'vi -- reigning champion at 0:34.00. Beat that and the entire moon will know your name.",
    ));
    d.register_custom_dlg(DLG_RCR_OND_3, build_racer3_dlg(
        S_SWP_OND_GE3, S_SWP_OND_GE1,
        ("avo_ithocmntl1", "avo_ithocmntm2", "avo_ithogrets2"),
        "Magnificent flying! You shattered Vora-Tal's 0:35.50 skyway record -- Iziz has a new champion to celebrate!",
        "Splendid! You surpassed my 0:41.50 time! How exciting to see a brilliant new racer shaking up the Iziz circuit -- Krassk is already growling in second place!",
        "Greetings, fellow pilot! My best lap over Iziz is 0:41.50. Beat my mark and you'll catch the attention of Krassk and Champion Vora-Tal!",
    ));
    d.register_custom_dlg(DLG_RCR_OND_2, build_rival2_dlg(
        S_SWP_OND_GE3, S_SWP_OND_GE2,
        ("avo_trodcmntm2", "avo_trodangm1", "avo_trodgrets2"),
        "Hsssk... you took my spot AND beat Vora-Tal's 0:35.50. I hate losing to an outsider, but you earned the skyway.",
        "Hsssk!! You knocked ME out of second place?! Beat my 0:38.50 on your first day?! Unacceptable! Go try beating Vora-Tal's 0:35.50 before you brag!",
        "Move aside, offworlder. My time is 0:38.50 -- second fastest in Iziz, and I'm about to rip #1 off Vora-Tal's board. Stay clear unless you can beat 0:38.50.",
    ));
    d.register_custom_dlg(DLG_RCR_OND_1, build_racer1_dlg(
        S_SWP_OND_GE3, S_SWP_OND_GE2,
        ("avo_rodimhapym1", "avo_rodimcmntm2", "avo_rodimgrets2"),
        "By the skies of Iziz -- you beat my 0:35.50! Cleanest banked drift I've ever seen on Onderon. The crown is yours!",
        "Hah! Heard you bumped Krassk out of second -- he's spitting sparks! Think your custom rig can beat my 0:35.50 skyway record?",
        "Vora-Tal, reigning Iziz Skyway Champion. My board time stands at 0:35.50 -- hold fifth gear through the wind shear if you want a shot at #1.",
    ));
    d.register_custom_dlg(DLG_FLIGHT_DECK, build_flight_deck_dlg());
}

/// Removes legacy custom props/NPCs from areas where they have been relocated into cantinas
/// (so pre-existing saves immediately lose stale hallway terminals or corpses on load).
fn purge_legacy_hallway_objects(runner: &mut Runner, tags: &[&[u8]]) {
    let ids: Vec<ObjectId> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .copied()
                .filter(|&oid| {
                    let obj_tag = match area.get(oid) {
                        Some(Thing::Placeable(p)) => Some(p.object.tag.as_slice()),
                        Some(Thing::Creature(c)) => Some(c.data.object.tag.as_slice()),
                        _ => None,
                    };
                    obj_tag.is_some_and(|t| tags.iter().any(|want| t.eq_ignore_ascii_case(want)))
                })
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return;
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
        runner.server.ai.remove(oid.0);
    }
}

/// Updates the 3 competing pit-bay racers' live overhead names whenever the player climbs the
/// planetary leaderboard (e.g. once you beat Syla'na's `0:38.00`, she shifts to `#2 Former Champion`!).
fn refresh_paddock_racer_titles(runner: &mut Runner) {
    let module = active_module_lower(runner);
    let track = match module.as_str() {
        "211tel" => SwoopTrack::TelosOrbital,
        "371nar" => SwoopTrack::NarShaddaaGrandPrix,
        "510ond" => SwoopTrack::OnderonColiseum,
        _ => return,
    };
    let best = player_best_time_s(runner, track);
    let [t3, t2, t1] = track.racer_times_s();
    let names = track.racer_names();
    let planet_lbl = match track {
        SwoopTrack::TelosOrbital => "Telos",
        SwoopTrack::NarShaddaaGrandPrix => "Nar Shaddaa",
        SwoopTrack::OnderonColiseum => "Onderon",
        SwoopTrack::DantooineTriOval => "Dantooine",
    };
    let beat_t1 = best.is_some_and(|t| t <= t1);
    let beat_t2 = best.is_some_and(|t| t <= t2);
    let beat_t3 = best.is_some_and(|t| t <= t3);
    let updated: [(&[u8], String); 3] = [
        (
            b"pr_swp_sp0",
            format!(
                "{} (#{} {planet_lbl} Racer - {})",
                names[0],
                if beat_t3 { 4 } else { 3 },
                SwoopTrack::format_time(t3)
            ),
        ),
        (
            b"pr_swp_sp1",
            format!(
                "{} (#{} {planet_lbl} Rival - {})",
                names[1],
                if beat_t2 { 3 } else { 2 },
                SwoopTrack::format_time(t2)
            ),
        ),
        (
            b"pr_swp_sp2",
            if beat_t1 {
                format!(
                    "{} (#2 Former {planet_lbl} Champion - {})",
                    names[2],
                    SwoopTrack::format_time(t1)
                )
            } else {
                format!(
                    "{} ({planet_lbl} Swoop Champion - {})",
                    names[2],
                    SwoopTrack::format_time(t1)
                )
            },
        ),
    ];
    for (tag, label) in updated {
        if let Some(cid) = find_creature_by_tag(runner, tag)
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
        {
            c.data.stats.first_name = tsl_world::loc::Loc {
                strref: u32::MAX,
                strings: vec![(0, label.into_bytes())],
                fetched: false,
            };
        }
    }
}

pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    if !is_phase_d_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0;
    if let Some(center) = swoop_paddock_center(&module) {
        if let Some(area) = runner.server.area.as_mut() {
            append_swoop_paddock_walkmesh(&module, &mut area.walkmesh);
        }
        snap_party_to_paddock(runner, center);
        let [cx, cy, z] = center;

        // 1. Walkable Telos-Style Modular Covered Side Pit-Stop Bay (LEFT) + Open Launch Lane (RIGHT)
        added += usize::from(
            spawn_paddock_deck(
                runner,
                TAG_SWOOP_PADDOCK,
                TPL_SWOOP_PADDOCK,
                "Swoop Pit-Stop Bay & Launch Deck",
                [cx, cy, z],
            )
            .1,
        );
        // 2. The Exile's REAL KOTOR II Swoop Bike (`PLC_SwpBike1`, row 110) parked nose-out
        //    under the Covered Side Pit-Stop Bay roof, angled toward the open launch runway!
        added += usize::from(
            spawn_placeable_app(
                runner,
                TAG_SWOOP_RACER,
                "",
                "Ebon Hawk Swoop Bike (Custom Accelerator)",
                PLC_APP_SWOOP_BIKE_1,
                DLG_SWOOP_BIKE,
                S_OBJ_BIKE_USE,
                [cx - 5.0, cy + 1.6, z],
                1.85,
                0,
            )
            .1,
        );
        // 3. Real KOTOR II Pit-Bay Tuning & Telemetry Terminal (`PLC_InfoTerm_b`, row 349)
        added += usize::from(
            spawn_placeable_app(
                runner,
                TAG_SWOOP_KIOSK,
                "",
                "Swoop Pit Tuning & Telemetry Terminal",
                PLC_APP_INFO_DARK,
                DLG_SWOOP_GARAGE,
                S_OBJ_SWOOP_USE,
                [cx - 7.6, cy + 5.8, z],
                -FRAC_PI_2,
                0,
            )
            .1,
        );
        // 4. Exit Return Console (`PLC_CompPnl_b`, row 347) recessed cleanly at the rear of the pit bay
        let exit_label = match module.as_str() {
            "211tel" => "Exit Track - Return to Telos Cantina",
            "371nar" => "Exit Track - Return to Nar Shaddaa Hub",
            _ => "Exit Track - Return to Iziz Merchant Quarter",
        };
        added += usize::from(
            spawn_placeable_app(
                runner,
                TAG_SWOOP_EXIT,
                "",
                exit_label,
                PLC_APP_COMP_DARK,
                "",
                S_OBJ_EXIT_USE,
                [cx - 7.6, cy - 8.8, z],
                -FRAC_PI_2,
                0,
            )
            .1,
        );
        // 5. Authentic 2004 KOTOR II Star Wars Pit-Stop Bay Set Dressing (zero blocky placeholders!):
        //    Second rival swoop bike, exposed spare engine, repair bench, mechanic tools, power generator,
        //    fuel barrels, parts lockers, pit bench, upright marshal check-in console, and overhead
        //    ceiling-mounted swoop timing monitors!
        for (ptag, pname, papp, [ox, oy, oz], bearing) in [
            (b"pr_swp_bk2" as &[u8], "Rival Swoop Bike", PLC_APP_SWOOP_BIKE_2, [-4.1, -6.0, 0.0], 1.95),
            (b"pr_swp_eng", "Spare Swoop Engine", PLC_APP_SWOOP_ENGINE, [-7.4, 2.8, 0.0], -FRAC_PI_2),
            (b"pr_swp_rep", "Mechanic Repair Bench", PLC_APP_REPAIR_TABLE, [-7.5, 4.0, 0.0], -FRAC_PI_2),
            (b"pr_swp_tls", "Swoop Pit Tools", PLC_APP_TOOLS, [-6.0, 4.8, 0.0], 0.4),
            (b"pr_swp_wrk", "Parts Merchant Counter", PLC_APP_WORK_TABLE, [-7.2, -1.2, 0.0], -FRAC_PI_2),
            (b"pr_swp_gen", "Pit Power Generator", PLC_APP_POWER_GEN, [-7.5, 8.8, 0.0], -FRAC_PI_2),
            (b"pr_swp_br1", "Repulsor Fuel Drum", PLC_APP_BARREL_1, [-7.6, -7.4, 0.0], 0.0),
            (b"pr_swp_br2", "Coolant Drum", PLC_APP_BARREL_2, [-7.5, 7.4, 0.0], 0.8),
            (b"pr_swp_lck", "Pit Crew Lockers", PLC_APP_LOCKER, [-7.8, -3.4, 0.0], -FRAC_PI_2),
            (b"pr_swp_flk", "Tool Footlocker", PLC_APP_FOOTLOCKER, [-6.8, -9.4, 0.0], 0.0),
            (b"pr_swp_bnc", "Racer Pit Bench", PLC_APP_LONG_BENCH, [-5.0, -8.8, 0.0], 0.0),
            (b"pr_swp_mcn", "Marshal Launch Console", PLC_APP_COMP_DARK, [6.6, 5.2, 0.0], 2.55),
            // Ceiling-mounted overhead swoop track timing monitors hung neatly beneath the canopy fascia!
            (b"pr_swp_mn1", "Overhead Track Monitor", PLC_APP_SWOOP_MON_1, [-1.6, 0.0, 3.25], -FRAC_PI_2),
            (b"pr_swp_mn2", "Overhead Pit Telemetry", PLC_APP_SWOOP_MON_2, [-1.6, 6.8, 3.25], -FRAC_PI_2),
        ] {
            added += usize::from(
                spawn_placeable_app(
                    runner,
                    ptag,
                    "",
                    pname,
                    papp,
                    "",
                    "",
                    [cx + ox, cy + oy, z + oz],
                    bearing,
                    1,
                )
                .1,
            );
        }

        // 6. Real Alien Swoop Parts & Pilot Gear Store + All-Alien Covered Pit-Stop Crew!
        let paddock_items = [
            "g_i_medeqpmnt02",
            "g_i_adrnaline001",
            "g_i_adrnaline002",
            "g_i_parts01",
            "g_i_progspike01",
            "g_i_secspike01",
            "a_gloves_03",
            "a_helmet_02",
            "a_shield_02",
            "a_belt_03",
        ];
        let (mech_name, mech_app, mech_dlg, merch_name, merch_app, merch_dlg, mars_name, mars_app, mars_dlg, specs) =
            match module.as_str() {
                "211tel" => (
                    "Vekk-To (Telos Swoop Mechanic)",
                    APP_QUARREN,
                    DLG_MECH_TEL,
                    "Nien-Ra (Swoop Parts Merchant)",
                    APP_SULLUSTAN,
                    DLG_MERCH_TEL,
                    "Reevo (Track Marshal)",
                    APP_RODIAN_4,
                    DLG_MARS_TEL,
                    [
                        ("Teev-On (#3 Telos Racer - 0:44.00)", APP_BITH, DLG_RCR_TEL_3, [-2.8, -7.8], 0.65),
                        ("Krex-Dorr (#2 Telos Rival - 0:41.00)", APP_DUROS_1, DLG_RCR_TEL_2, [-2.2, -2.0], 0.55),
                        ("Syla'na (Telos Swoop Champion - 0:38.00)", APP_TWILEK_CHAMP_TEL, DLG_RCR_TEL_1, [-2.2, 0.2], -0.45),
                        ("Gran Pit Bettor", APP_GRAN, DLG_SPEC_GEAR, [-4.6, 7.6], -0.85),
                    ],
                ),
                "371nar" => (
                    "Sskarn (Nar Shaddaa Swoop Mechanic)",
                    APP_TRANDOSHAN_1,
                    DLG_MECH_NAR,
                    "Kaelo-Vin (Black-Market Parts Dealer)",
                    APP_DUROS_2,
                    DLG_MERCH_NAR,
                    "Borr-K (Circuit Marshal)",
                    APP_GRAN,
                    DLG_MARS_NAR,
                    [
                        ("Greez-Ka (#3 Nar Shaddaa Racer - 0:40.00)", APP_RODIAN_2, DLG_RCR_NAR_3, [-2.8, -7.8], 0.65),
                        ("Dax-Vex (#2 Nar Shaddaa Rival - 0:37.00)", APP_TWILEK_M2, DLG_RCR_NAR_2, [-2.2, -2.0], 0.55),
                        ("Ryla'vi (Nar Shaddaa Champion - 0:34.00)", APP_TWILEK_CHAMP_NAR, DLG_RCR_NAR_1, [-2.2, 0.2], -0.45),
                        ("Quarren Track Scout", APP_QUARREN, DLG_SPEC_ACCEL, [-4.6, 7.6], -0.85),
                    ],
                ),
                _ => (
                    "Chodo-Vel (Iziz Swoop Engineer)",
                    APP_ITHORIAN_1,
                    DLG_MECH_OND,
                    "Teeb-Lo (Royal Pit Quartermaster)",
                    APP_SULLUSTAN,
                    DLG_MERCH_OND,
                    "Dax-Lo (Skyway Marshal)",
                    APP_DUROS_3,
                    DLG_MARS_OND,
                    [
                        ("Lorm-Va (#3 Iziz Racer - 0:41.50)", APP_ITHORIAN_2, DLG_RCR_OND_3, [-2.8, -7.8], 0.65),
                        ("Krassk (#2 Iziz Rival - 0:38.50)", APP_TRANDOSHAN_2, DLG_RCR_OND_2, [-2.2, -2.0], 0.55),
                        ("Vora-Tal (Onderon Champion - 0:35.50)", APP_RODIAN_3, DLG_RCR_OND_1, [-2.2, 0.2], -0.45),
                        ("Bith Telemetry Fan", APP_BITH, DLG_SPEC_ACCEL, [-4.6, 7.6], -0.85),
                    ],
                ),
            };
        let _ = spawn_paddock_store(runner, merch_name, [cx - 5.6, cy - 0.8, z], &paddock_items);
        // Mechanic stands right beside the open engine cowling of your Ebon Hawk swoop bike inside the covered pit bay!
        added += usize::from(
            spawn_alien_npc(runner, TAG_SWOOP_MECH, mech_name, mech_app, mech_dlg, [cx - 5.6, cy + 3.4, z], -0.20).1,
        );
        // Parts merchant stands behind the pit parts counter inside the covered bay!
        added += usize::from(
            spawn_alien_npc(runner, TAG_SWOOP_MERCH, merch_name, merch_app, merch_dlg, [cx - 5.6, cy - 0.6, z], 0.05).1,
        );
        // Track Marshal stands right at the trackside launch monitor beside the open starting line!
        added += usize::from(
            spawn_alien_npc(runner, TAG_SWOOP_MARSHAL, mars_name, mars_app, mars_dlg, [cx + 5.2, cy + 4.4, z], -2.35).1,
        );
        for (i, (sname, sapp, sdlg, [ox, oy], yaw)) in specs.into_iter().enumerate() {
            let tag = format!("pr_swp_sp{i}");
            let (cid, was_new) = spawn_alien_npc(runner, tag.as_bytes(), sname, sapp, sdlg, [cx + ox, cy + oy, z], yaw);
            // Upgrade any previously saved 211tel Syla'na off the old Twin Suns appearance (653)
            // straight onto her unique golden-tan/yellow + blue-tipped-lekku look (270) in place!
            if !was_new
                && module == "211tel"
                && i == 2
                && let Some(Thing::Creature(c)) = runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
                && c.data.stats.appearance_type != sapp
            {
                c.data.stats.appearance_type = sapp;
                c.data.appearance.appearance_type = sapp;
                c.data.stats.gender = 1;
                c.data.stats.head = 1;
            }
            added += usize::from(was_new);
        }
        refresh_paddock_racer_titles(runner);
        return added;
    }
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
            // Keep the Entertainment Promenade hallway 100% clean (Telos swoop racing & pit bay
            // live inside the Cantina `207tel` -> `211tel`, not in the promenade hallway!).
            // Purge any legacy saved terminals/corpse from older builds automatically on load.
            purge_legacy_hallway_objects(runner, &[
                TAG_SWOOP_KIOSK,
                TAG_SWOOP_RACER,
                TAG_SWOOP_RIXX,
                b"pr_holonet_term",
                b"pr_ufc_torv",
            ]);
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
        reply_node("[RACE] Telos Citadel Skyway Circuit (1 Lap Timed | Beat 0:38.00 | 750 cr)", S_SWP_GO_TEL, vec![]),
        reply_node("[RACE] Dantooine Khoonda Canyon Run (1 Lap Timed | Beat 0:37.00 | 1,100 cr)", S_SWP_GO_DAN, vec![]),
        reply_node("[RACE] Onderon Iziz Skyway Circuit (1 Lap Timed | Beat 0:35.50 | 1,600 cr)", S_SWP_GO_OND, vec![]),
        reply_node("[GRAND PRIX] Nar Shaddaa Neon GP (1 Lap Timed | Beat 0:34.00 | 3,500 cr + Cup!)", S_SWP_GO_NAR, vec![]),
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

/// Parked Ebon Hawk Swoop Bike (`pr_swp_bike`) — inspect the custom prototype accelerator or race!
pub fn build_swoop_bike_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Your default swoop bike from the Ebon Hawk's cargo bay hums quietly under the pit canopy. Beneath the side cowling sits an unusual custom prototype accelerator -- unmarked, finely milled, and still pulsing with crisp repulsor resonance.",
            "",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Whoever built this manifold spared no expense, though its origin stamps have long been weathered away. Speak with this planet's Chief Swoop Mechanic beside the repair bench to pair newer aftermarket coils, thrusters, gyros, or repulsor vanes with the frame.",
            "",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("[Mount Swoop Bike] Roll Out for 1-Lap Timed Swoop Race!", S_SWP_GO_HERE, vec![]),
        reply_node("[Inspect the custom prototype accelerator under the cowling]", "", vec![rlink(1)]),
        reply_node("[Step back into the Pit Bay]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Unique Alien Planetary Chief Swoop Mechanic dialogue (`pr_mech_tel` / `pr_mech_nar` / `pr_mech_ond`).
///
/// - **First meeting** (`met_cond` == 0): 3 short, natural KOTOR II-paced intro beats with player
///   responses (zero mention of Taris!) that set `met_action` on beat 3.
/// - **Returning visits** (`met_cond` != 0): crisp short `"What else do you need?"` straight to
///   upgrades, paint shop, or racing.
#[allow(clippy::too_many_arguments)]
pub fn build_mechanic_dlg(
    met_cond: &str,
    met_action: &str,
    vo_intro: (&str, &str, &str),
    vo_return: &str,
    vo_gar: &str,
    vo_buy: &str,
    vo_pnt: &str,
    intro_beats: (&str, &str, &str),
    return_line: &str,
    garage_line: &str,
    done_line: &str,
) -> Dlg {
    let entries = vec![
        // E0: Returning greeting (active when `met_cond` == 1)
        voiced_entry(return_line, vo_return, "", vec![rlink(0), rlink(1), rlink(2), rlink(13)]),
        // E1: First-meeting Beat 1
        voiced_entry(intro_beats.0, vo_intro.0, "", vec![rlink(15), rlink(16)]),
        // E2: First-meeting Beat 2
        voiced_entry(intro_beats.1, vo_intro.1, "", vec![rlink(17), rlink(18)]),
        // E3: First-meeting Beat 3 (sets `PR_SWOOP_MET` bit so intro plays once!)
        voiced_entry(intro_beats.2, vo_intro.2, met_action, vec![rlink(0), rlink(1), rlink(2), rlink(13)]),
        // E4: Upgrade Bench
        voiced_entry(
            garage_line,
            vo_gar,
            "",
            vec![
                link(3, S_SWP_CAN_B1),
                link(4, S_SWP_CAN_B2),
                rlink(5),
                rlink(6),
                rlink(7),
                rlink(8),
                rlink(12),
            ],
        ),
        // E5: Paint Shop
        voiced_entry(
            "Pick a fresh racing coat for the Ebon Hawk's swoop cowling -- on the house.",
            vo_pnt,
            "",
            vec![rlink(9), rlink(10), rlink(11), rlink(14), rlink(12)],
        ),
        // E6: Upgrade / Paint Confirmation
        voiced_entry(done_line, vo_buy, "", vec![rlink(0), rlink(2), rlink(13)]),
    ];
    let replies = vec![
        reply_node("[Upgrade Swoop Bike] Swap Coils / Thrusters / Gyros / Repulsor Vanes / Chassis", "", vec![rlink(4)]),
        reply_node("[Paint Shop] Select 3D Swoop Livery (Free)", "", vec![rlink(5)]),
        reply_node("[Hit the Track] Launch 1-Lap Timed Race Right Now!", S_SWP_GO_HERE, vec![]),
        reply_node("[Buy Chassis - 1,200 cr] Aratech 74-Z Interceptor (+38 km/h & sharper drift)", S_SWP_BUY_B1, vec![rlink(6)]),
        reply_node("[Buy Chassis - 3,000 cr] Corellian Zephyr-G GP (+76 km/h & elite boost)", S_SWP_BUY_B2, vec![rlink(6)]),
        reply_node("[Upgrade Accelerator Coils / Engine] Next Tier (+26 km/h top speed | 450-1,350 cr)", S_SWP_UP_ENG, vec![rlink(6)]),
        reply_node("[Upgrade Ion Thrusters] Next Tier (+22 km/h boost & cooler core | 400-1,200 cr)", S_SWP_UP_THR, vec![rlink(6)]),
        reply_node("[Upgrade Gyro Stabilizers] Next Tier (+14% banked turn & drift grip | 350-1,050 cr)", S_SWP_UP_GYR, vec![rlink(6)]),
        reply_node("[Upgrade Repulsor Vanes] Next Tier (+jump lift & drift exit surge | 350-1,050 cr)", S_SWP_UP_VAN, vec![rlink(6)]),
        reply_node("[Livery] Crimson Grand Prix Red", S_SWP_PNT_0, vec![rlink(6)]),
        reply_node("[Livery] Republic Cyan & Gold", S_SWP_PNT_1, vec![rlink(6)]),
        reply_node("[Livery] Obsidian Sith Violet", S_SWP_PNT_2, vec![rlink(6)]),
        reply_node("[Back]", "", vec![rlink(0)]),
        reply_node("[Nothing right now.]", "", vec![]),
        reply_node("[Livery] Corellian Emerald & Chrome", S_SWP_PNT_3, vec![rlink(6)]),
        // R15..R18: First-meeting split dialogue player responses
        reply_node("Something wrong with my swoop bike?", "", vec![rlink(2)]),
        reply_node("Easy -- hands off the bike.", "", vec![rlink(2)]),
        reply_node("It came with the Ebon Hawk. Is it rare?", "", vec![rlink(3)]),
        reply_node("Can you work on it?", "", vec![rlink(3)]),
    ];
    wrap_dlg(vec![link(0, met_cond), rlink(1)], entries, replies)
}

/// Alien Swoop Parts Merchant dialogue (`pr_merch_tel` / `pr_merch_nar` / `pr_merch_ond`).
pub fn build_merchant_dlg(vo_hi: &str, vo_shop: &str, hi: &str, shop: &str) -> Dlg {
    let entries = vec![
        voiced_entry(hi, vo_hi, "", vec![rlink(0), rlink(1)]),
        voiced_entry(shop, vo_shop, S_SWP_OPEN_SHOP, vec![rlink(1)]),
    ];
    let replies = vec![
        reply_node("[Browse Swoop Parts & Pilot Gear]", "", vec![rlink(1)]),
        reply_node("[Step away]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Alien Track Marshal / Starter dialogue (`pr_mars_tel` / `pr_mars_nar` / `pr_mars_ond`).
pub fn build_marshal_dlg(
    vo_hi: &str,
    vo_rules: &str,
    vo_go: &str,
    hi: &str,
    rules: &str,
    go: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(hi, vo_hi, "", vec![rlink(0), rlink(1), rlink(2), rlink(3)]),
        voiced_entry(rules, vo_rules, "", vec![rlink(0), rlink(2), rlink(3)]),
        voiced_entry(go, vo_go, S_SWP_GO_HERE, vec![rlink(3)]),
    ];
    let replies = vec![
        reply_node("[START RACE] Roll Onto the Drag Strip (1 Lap, Timed!)", "", vec![rlink(2)]),
        reply_node("[Track & Controls Briefing] Drag Strip, Banked Turn, Jump, Drift & High Gear", "", vec![rlink(1)]),
        reply_node("[Leave Swoop Track] Return to the Planetary Hub", S_SWP_LEAVE_HUB, vec![]),
        reply_node("[Keep exploring the Swoop Paddock]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Alien Pit Spectator dialogue (`pr_spec_accel` / `pr_spec_turn` / `pr_spec_gear`).
pub fn build_spectator_dlg(vo: &str, line: &str) -> Dlg {
    let entries = vec![voiced_entry(line, vo, "", vec![rlink(0)])];
    let replies = vec![reply_node("[Nod and head back to the paddock]", "", vec![])];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// #3 Pit-Bay Challenger Racer dialogue (gets super excited when you beat their time & join the board!).
pub fn build_racer3_dlg(
    cond_beat_champ: &str,
    cond_beat_self: &str,
    vo: (&str, &str, &str),
    line_champ: &str,
    line_beaten: &str,
    line_before: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(line_champ, vo.0, "", vec![rlink(0)]),
        voiced_entry(line_beaten, vo.1, "", vec![rlink(0)]),
        voiced_entry(line_before, vo.2, "", vec![rlink(0)]),
    ];
    let replies = vec![reply_node("See you on the track.", "", vec![])];
    wrap_dlg(
        vec![link(0, cond_beat_champ), link(1, cond_beat_self), rlink(2)],
        entries,
        replies,
    )
}

/// Generic #2 Pit-Bay Rival Racer dialogue (gets visibly salty/offended when knocked out of 2nd place!).
pub fn build_rival2_dlg(
    cond_beat_champ: &str,
    cond_beat_self: &str,
    vo: (&str, &str, &str),
    line_champ: &str,
    line_offended: &str,
    line_before: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(line_champ, vo.0, "", vec![rlink(0)]),
        voiced_entry(line_offended, vo.1, "", vec![rlink(1), rlink(0)]),
        voiced_entry(line_before, vo.2, "", vec![rlink(0)]),
    ];
    let replies = vec![
        reply_node("Try keeping up next run.", "", vec![]),
        reply_node("The timing board doesn't lie.", "", vec![]),
    ];
    wrap_dlg(
        vec![link(0, cond_beat_champ), link(1, cond_beat_self), rlink(2)],
        entries,
        replies,
    )
}

/// Generic #1 Pit-Bay Champion Racer dialogue (Nar Shaddaa / Onderon).
pub fn build_racer1_dlg(
    cond_beat_champ: &str,
    cond_beat_rival2: &str,
    vo: (&str, &str, &str),
    line_defeated: &str,
    line_after_rival2: &str,
    line_before: &str,
) -> Dlg {
    let entries = vec![
        voiced_entry(line_defeated, vo.0, "", vec![rlink(0)]),
        voiced_entry(line_after_rival2, vo.1, "", vec![rlink(0)]),
        voiced_entry(line_before, vo.2, "", vec![rlink(0)]),
    ];
    let replies = vec![reply_node("We'll see whose name stays on top.", "", vec![])];
    wrap_dlg(
        vec![link(0, cond_beat_champ), link(1, cond_beat_rival2), rlink(2)],
        entries,
        replies,
    )
}

/// Telos #2 Hot-Headed Rival (`Krex-Dorr`, Duros) — intense back-and-forth rivalry with Champion Syla'na;
/// gets genuinely offended when you bump him out of 2nd place!
pub fn build_telos_rival2_dlg() -> Dlg {
    let entries = vec![
        // E0: You beat BOTH him and Syla'na!
        voiced_entry(
            "I... I don't believe it. First you bump me off second place, and now you actually took Syla'na's 0:38.00 record too?! ...Fine. I'm still ticked off, but at least she's not rubbing #1 in my face anymore. Next heat, I'm coming for BOTH of you.",
            "avo_durocmntl1",
            "",
            vec![rlink(4)],
        ),
        // E1: You just beat HIM (currently 2nd place -> offended!)
        voiced_entry(
            "Wait a second -- YOU beat my 0:41.00?! With some dusty custom relic dragged off a freighter?! That's ridiculous! The crosswind must've shifted, or the beacons glitched -- there is NO WAY a newcomer just knocked me down to third while I'm chasing Syla'na!",
            "avo_durocmntm2",
            "",
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        // E2: Before you beat 0:41.00 — heated rivalry banter
        voiced_entry(
            "Don't get in my way, rookie. I clocked 0:41.00 on this skyway, and I'm about to knock Syla'na right off her throne. She thinks a slick drift line and a wink buys her this track -- wait till next heat, I'm taking #1 back!",
            "avo_durogrets1",
            "",
            vec![rlink(0), rlink(4)],
        ),
        // E3: Elaborates on the heated back-and-forth rivalry with Syla'na
        voiced_entry(
            "Rivalry? She stole my record by half a second last cycle, I shaved two seconds off hers the very next night, and then she pulled a 0:38.00 out of thin air! Beat 0:41.00 if you think you belong in this pit bay -- otherwise stay out of my slipstream.",
            "avo_durocmntm1",
            "",
            vec![rlink(4)],
        ),
        // E4: Salty comeback after you rub it in
        voiced_entry(
            "Hmph! Don't get smug yet! Syla'na's still sitting up at 0:38.00 laughing at both of us. Go try taking HER crown if you think you're so hot!",
            "avo_durocmnts1",
            "",
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("Sounds like you and Syla'na have quite a rivalry.", "", vec![rlink(3)]),
        reply_node("Just checking the board.", "", vec![]),
        reply_node("The timing board doesn't lie, Krex-Dorr.", "", vec![rlink(4)]),
        reply_node("Maybe tune your coils instead of making excuses.", "", vec![rlink(4)]),
        reply_node("I'll see you on the track.", "", vec![]),
    ];
    wrap_dlg(
        vec![link(0, S_SWP_TEL_GE3), link(1, S_SWP_TEL_GE2), rlink(2)],
        entries,
        replies,
    )
}

/// Telos #1 Swoop Champion (`Syla'na`, sleek black-leather Twi'lek `Twilek_Assasin_02`) —
/// hot rivalry with #2 Krex-Dorr; when you beat her `0:38.00` record, she turns sultry and flirty
/// (for BOTH male AND female Exile!) using authentic retail `AVO_TwilFSedu*` seductive Twi'lek VO,
/// and our Exile's ONLY reply is deadpan `"I have to go."` (leads strictly nowhere!).
pub fn build_telos_champ_dlg() -> Dlg {
    let entries = vec![
        // E0: Defeated by FEMALE Exile — still gets sultry & flirty!
        voiced_entry(
            "Nice racing, gorgeous -- don't hold back on my account, maybe you can take me out for a ride next?",
            "avo_twilfsedul1",
            "",
            vec![rlink(0)],
        ),
        // E1: Defeated by MALE Exile — exact sultry flirty line!
        voiced_entry(
            "Nice racing, handsome, maybe you can take me out for a ride next?",
            "avo_twilfsedum1",
            "",
            vec![rlink(0)],
        ),
        // E2: You already beat #2 Krex-Dorr and bruised his ego, now challenging her 0:38.00!
        voiced_entry(
            "Well, well... look who just bruised poor Krex-Dorr's ego. He's been glaring across the pit bay ever since you stole his second-place time. Think you've got enough fire in that custom manifold to beat my 0:38.00, hotshot?",
            "avo_twilflaffm1",
            "",
            vec![rlink(1), rlink(2)],
        ),
        // E3: Default confident Champion greeting before you beat her
        voiced_entry(
            "New face in my pit bay? Careful, darling -- Krex-Dorr over there has been burning out repulsor coils all month trying to touch my 0:38.00 track record, and he still eats my exhaust on the banked turn. Put a real time on the board and maybe I'll remember your name.",
            "avo_twilfgretm1",
            "",
            vec![rlink(1), rlink(2)],
        ),
        // E4: Banter about her hot back-and-forth rivalry with Krex-Dorr
        voiced_entry(
            "Every week. He steals the crown by a blink, struts around like a Hutt, and then I take it right back in one clean lap. Keeps the credits flowing -- and the view from #1 is much better.",
            "avo_twilfmockm1",
            "",
            vec![rlink(2)],
        ),
    ];
    let replies = vec![
        // R0: The ONLY reply after defeating her — deadpan, leads nowhere!
        reply_node("I have to go.", "", vec![]),
        reply_node("You and Krex-Dorr trade first place back and forth a lot?", "", vec![rlink(4)]),
        reply_node("Watch the timing board -- I'm coming for 0:38.00.", "", vec![]),
    ];
    wrap_dlg(
        vec![
            link(0, S_SWP_TEL_CHMP_F),
            link(1, S_SWP_TEL_GE3),
            link(2, S_SWP_TEL_GE2),
            rlink(3),
        ],
        entries,
        replies,
    )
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
    fn swoop_record_rewards_are_one_time_and_forfeits_give_nothing() {
        let mut r = make_runner("211tel", 1000);
        ensure_globals(&mut r);
        let pc_xp = |r: &Runner| {
            crate::disturbances::exile_pc(r)
                .and_then(|id| r.creature_of(id))
                .map_or(0, |c| c.data.stats.experience)
        };

        // 1. Early forfeit (Esc -> 999s) gives ZERO credits and ZERO XP.
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 4, 999.0);
        assert_eq!(pc_gold(&r), 1000);
        assert_eq!(pc_xp(&r), 0);

        // 2. First time beating #3 (42.5s <= 44.0s) gives Bronze tier (187 cr, 200 XP).
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 3, 42.5);
        assert_eq!(pc_gold(&r), 1000 + 750 / 4);
        assert_eq!(pc_xp(&r), 200);

        // 3. Repeating Bronze (42.0s) gives ZERO extra credits/XP, but updates personal best!
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 3, 42.0);
        assert_eq!(pc_gold(&r), 1000 + 750 / 4);
        assert_eq!(pc_xp(&r), 200);
        assert!((player_best_time_s(&r, SwoopTrack::TelosOrbital).unwrap() - 42.0).abs() < 0.02);

        // 4. First time breaking the #1 Track Record (36.8s <= 38.0s) grants ONLY the remaining tier delta
        //    so total earned across the track equals exactly 750 cr + 750 XP!
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, 36.8);
        assert_eq!(pc_gold(&r), 1750);
        assert_eq!(pc_xp(&r), 750);

        // 5. Beating the #1 Track Record AGAIN (35.1s) must grant ZERO extra credits & ZERO extra XP,
        //    while still saving the faster #1 personal best!
        record_swoop_result(&mut r, SwoopTrack::TelosOrbital, 1, 35.1);
        assert_eq!(pc_gold(&r), 1750, "repeat track record must not farm credits");
        assert_eq!(pc_xp(&r), 750, "repeat track record must not farm XP");
        assert!((player_best_time_s(&r, SwoopTrack::TelosOrbital).unwrap() - 35.1).abs() < 0.02);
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
        for module in ["003ebo", "211tel", "601dan", "502ond", "301nar"] {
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
                if tag.starts_with("pr_swp_mn") {
                    // Overhead canopy ceiling monitors hang ~3.25 m above the walkable floor.
                    assert!(
                        (pos[2] - wz) >= 2.0 && (pos[2] - wz) <= 4.5,
                        "{module}/{tag}: ceiling monitor height {} above wok={wz}",
                        pos[2] - wz
                    );
                } else {
                    assert!(
                        (pos[2] - wz).abs() < 0.06,
                        "{module}/{tag}: z={} vs wok={wz}",
                        pos[2]
                    );
                }
                checked += 1;
            }
            assert!(checked >= 1, "{module}: no pr_* entities checked");
        }
    }
}
