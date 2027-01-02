//! Project Redemption -- Module 074 Outer Trade Concourse Vehicle Yard, Orbital Upgrade Mechanic,
//! and Citadel Rapid Transit Kiosk (`200_info_term.dlg`) Orbital Craft Launch Upgrade.
//!
//! 100% clean-room original Rust implementation & prose; zero retail KOTOR II files modified.
//!
//! ## Architecture & Integration
//! 1. **Walkable Module 074 Outer Trade Concourse & Vehicle Yard (`pr_cit_yard`):**
//!    - Appended cleanly at `YARD_CENTER = [220.0, -140.0, 13.1400]` (90+ m clear of every vanilla
//!      `201tel` & `202tel` room and `pr_tsf_wing` in `202tel`), reachable from verified `.wok`
//!      charter shuttle docks in Docking Module 126 (`201tel [66.45, -42.90, 13.1453]`) and
//!      Entertainment Module 081 (`202tel [-13.50, -63.39, 11.5123]`), plus directly from the
//!      upgraded Citadel Rapid Transit Kiosk (`200_info_term.dlg`).
//!    - Houses **Daro Talin** (Chief Orbital Mechanic & Yard Broker), the **Vehicle Sales &
//!      Upgrade Bay Terminal**, the **Orbital Launch Pad Control**, and 5 showcase pads mounting
//!      the clean-room 3951 BBY orbital vehicles (`pr_cit_ts40`, `pr_cit_cx9`, `pr_cit_aegis4`,
//!      `pr_cit_viperk`, `pr_cit_verdant7`).
//!    - Supports purchasing all 5 personal orbital craft, switching active craft, installing all
//!      4 upgrade tracks (`PR_CIT_V_ENG`, `PR_CIT_V_WPN`, `PR_CIT_V_SHD`, `PR_CIT_V_ECM` `0..=3`),
//!      investing in Citadel Trade Hub Prosperity (`PR_CIT_PROSP`), and applying faction standing
//!      unlocks & loyalty discounts cleanly via `crate::faction_bridge` signed-`i8` standing.
//! 2. **Clean Retail Rapid Transit Kiosk (`200_info_term.dlg`) In-Memory Patcher:**
//!    - Preserves 100% of vanilla `200_info_term.dlg` (`E0..E19`, `R0..R12`, and all `a_tel_move(1..4)`
//!      module transitions) strictly untouched while injecting `Launch Personal Orbital Craft`
//!      (when a personal craft is owned) and `Outer Trade Concourse -- Module 074 Vehicle Yard`
//!      into the four Rapid Transit destination pickers (`E12`, `E13`, `E14`, `E16`).
//!
//! All `GLOBALVARS.res` keys are strictly `<= 21` ASCII bytes, all custom ResRefs/tags/scripts
//! are strictly `<= 16` lowercase ASCII bytes, and all player-facing prose is pure ASCII.

use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::citadel_orbital::{
    self, CitadelModuleId, CitadelOrbitalState, CitadelPurchaseError, OrbitalVehicleId,
    TradeSponsor, VehicleUpgradeSlot, VehicleUpgrades, adjust_pc_credits, pc_credits,
    read_orbital_state, write_orbital_state,
};
use crate::disturbances::{
    NPC_BAODUR, SUMMARY_EVENT_INFLUENCE_GAINED, exile_pc,
};
use crate::faction_bridge::{self, FactionId};
use crate::party_world::NPC_KREIA;
use crate::phase_a::{PhaseALight, active_module_lower};
use crate::script::{Quiet, Runner};
use crate::server::Server;

// =================================================================================================
// Persistent Global Keys (<= 21 ASCII bytes) & Custom ResRefs / Scripts (<= 16 lowercase ASCII)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Persistent bitmask tracking Module 074 Vehicle Yard & Rapid Transit Kiosk milestones (`u8`):
/// - `bit 0 (0x01)`: Visited Module 074 Vehicle Yard
/// - `bit 1 (0x02)`: Spoke with Chief Orbital Mechanic Daro Talin
/// - `bit 2 (0x04)`: Passed Daro Talin's `[Intelligence 15]` / `[Repair 10]` manifold check (once!)
/// - `bit 3 (0x08)`: Launched personal orbital craft from upgraded `200_info_term` Rapid Transit Kiosk
/// - `bit 4 (0x10)`: Reviewed full Module 074 Vehicle Yard showroom catalog
/// - `bit 5 (0x20)`: Reviewed Citadel Trade Hub sponsorship ledger with Daro Talin
/// - `bit 6 (0x40)`: Passed Daro Talin's `[Wisdom 14]` Exile Cycles pilot-anxiety reflection (once!)
/// - `bit 7 (0x80)`: Passed Daro Talin's `[Intelligence 15]` Exile Cycles Rim boom-crash analysis (once!)
pub const GLOBAL_CIT_SHOP_F: &str = "PR_CIT_SHOP_F";

/// Persistent Persuade haggling tier with Daro Talin (`u8`, `0..=3`: `0% / 5% / 10% / 15%` real
/// yard discount across hulls and upgrades; `PR_*` -> `Image::extended`, `0` vanilla slots).
pub const GLOBAL_DARO_HAGGLE: &str = "PR_DARO_HAGGLE";

pub const FLAG_VISITED_YARD: u8 = 1 << 0;
pub const FLAG_MET_MECHANIC: u8 = 1 << 1;
pub const FLAG_TECH_BONUS: u8 = 1 << 2;
pub const FLAG_KIOSK_LAUNCHED: u8 = 1 << 3;
pub const FLAG_CATALOG_READ: u8 = 1 << 4;
pub const FLAG_SPONSOR_BRIEFED: u8 = 1 << 5;
pub const FLAG_DARO_WIS_CYCLE: u8 = 1 << 6;
pub const FLAG_DARO_INT_CYCLE: u8 = 1 << 7;

/// Walkmesh room name for Module 074 Outer Trade Concourse & Vehicle Yard.
pub const ROOM_CIT_YARD: &str = "pr_cit_yard";

/// Retail Rapid Transit Kiosk dialogue ResRef patched cleanly in memory.
pub const RETAIL_DLG_INFO_TERM: &str = "200_info_term";

// Display vehicle & architectural room GLB templates matching `tools/assets/build_citadel_{vehicles,yard}.py`
pub const TPL_YARD_SHELL: &str = "pr_cit_yard";
pub const TPL_VEH_TS40: &str = "pr_cit_ts40";
pub const TPL_VEH_CX9: &str = "pr_cit_cx9";
pub const TPL_VEH_AEGIS4: &str = "pr_cit_aegis4";
pub const TPL_VEH_VIPERK: &str = "pr_cit_viperk";
pub const TPL_VEH_VERDANT7: &str = "pr_cit_verdant7";

// Placeable & NPC tags (<= 16 lowercase ASCII bytes)
pub const TAG_YARD_SHELL: &[u8] = b"pr_m074_shell";
pub const TAG_YARD_PORT_201: &[u8] = b"pr_m074_port201";
pub const TAG_YARD_PORT_202: &[u8] = b"pr_m074_port202";
pub const TAG_YARD_EXIT: &[u8] = b"pr_m074_exit";
pub const TAG_YARD_MECHANIC: &[u8] = b"pr_m074_mech";
pub const TAG_YARD_TERM: &[u8] = b"pr_m074_term";
pub const TAG_YARD_LAUNCH: &[u8] = b"pr_m074_launch";
pub const TAG_DISP_TS40: &[u8] = b"pr_m074_ts40";
pub const TAG_DISP_CX9: &[u8] = b"pr_m074_cx9";
pub const TAG_DISP_AEGIS4: &[u8] = b"pr_m074_aegis4";
pub const TAG_DISP_VIPERK: &[u8] = b"pr_m074_viperk";
pub const TAG_DISP_VERDANT7: &[u8] = b"pr_m074_verd7";

// Custom dialogue ResRefs (<= 16 lowercase ASCII bytes)
pub const DLG_YARD_SHUTTLE: &str = "pr_m074_shuttle";
pub const DLG_YARD_MECHANIC: &str = "pr_m074_mech";
pub const DLG_YARD_TERMINAL: &str = "pr_m074_term";
pub const DLG_YARD_LAUNCH: &str = "pr_m074_launch";

// Object OnUsed / ScriptDialogue handlers (<= 16 lowercase ASCII bytes)
const S_OBJ_PORT_USE: &str = "pr_y_port_u";
const S_OBJ_EXIT_USE: &str = "pr_y_exit_u";
const S_OBJ_TERM_USE: &str = "pr_y_term_u";
const S_OBJ_LNCH_USE: &str = "pr_y_lnch_u";
const S_OBJ_MECH_TLK: &str = "pr_y_mech_t";

// Dialogue conditionals (<= 16 lowercase ASCII bytes)
const S_CHK_HAS_CRAFT: &str = "pr_y_c_hasc";
const S_CHK_NO_CRAFT: &str = "pr_y_c_noc";
const S_CHK_TECH_OK: &str = "pr_y_c_tech";
const S_CHK_BUY_TS40: &str = "pr_y_cb_ts40";
const S_CHK_OWN_TS40: &str = "pr_y_co_ts40";
const S_CHK_BUY_CX9: &str = "pr_y_cb_cx9";
const S_CHK_OWN_CX9: &str = "pr_y_co_cx9";
const S_CHK_BUY_AEG: &str = "pr_y_cb_aeg";
const S_CHK_OWN_AEG: &str = "pr_y_co_aeg";
const S_CHK_BUY_VIP: &str = "pr_y_cb_vip";
const S_CHK_OWN_VIP: &str = "pr_y_co_vip";
const S_CHK_BUY_VRD: &str = "pr_y_cb_vrd";
const S_CHK_OWN_VRD: &str = "pr_y_co_vrd";
const S_CHK_UP_ENG: &str = "pr_y_cu_eng";
const S_CHK_UP_WPN: &str = "pr_y_cu_wpn";
const S_CHK_UP_SHD: &str = "pr_y_cu_shd";
const S_CHK_UP_ECM: &str = "pr_y_cu_ecm";
const S_CHK_INV_REP: &str = "pr_y_ci_rep";
const S_CHK_INV_EXC: &str = "pr_y_ci_exc";
const S_CHK_IN_PORT_MOD: &str = "pr_y_c_pmod";
const S_CHK_YARD_OPEN: &str = "pr_y_c_open";
const S_CHK_BAODUR_IN: &str = "pr_y_c_bao";
const S_CHK_KREIA_IN: &str = "pr_y_c_kre";
const S_CHK_HAG_1: &str = "pr_y_c_hag1";
const S_CHK_HAG_2: &str = "pr_y_c_hag2";
const S_CHK_HAG_3: &str = "pr_y_c_hag3";
const S_CHK_DARO_WIS: &str = "pr_y_c_dwis";
const S_CHK_DARO_INT: &str = "pr_y_c_dint";

// Dialogue actions (<= 16 lowercase ASCII bytes)
const S_ACT_ENTER_YARD: &str = "pr_y_a_entr";
const S_ACT_EXIT_YARD: &str = "pr_y_a_exit";
const S_ACT_MECH_MET: &str = "pr_y_a_mmet";
const S_ACT_MECH_TECH: &str = "pr_y_a_tech";
const S_ACT_MECH_SPN: &str = "pr_y_a_spnb";
const S_ACT_CAT_READ: &str = "pr_y_a_cat";
const S_ACT_HAG_1: &str = "pr_y_a_hag1";
const S_ACT_HAG_2: &str = "pr_y_a_hag2";
const S_ACT_HAG_3: &str = "pr_y_a_hag3";
const S_ACT_BUY_TS40: &str = "pr_y_ab_ts40";
const S_ACT_SEL_TS40: &str = "pr_y_as_ts40";
const S_ACT_BUY_CX9: &str = "pr_y_ab_cx9";
const S_ACT_SEL_CX9: &str = "pr_y_as_cx9";
const S_ACT_BUY_AEG: &str = "pr_y_ab_aeg";
const S_ACT_SEL_AEG: &str = "pr_y_as_aeg";
const S_ACT_BUY_VIP: &str = "pr_y_ab_vip";
const S_ACT_SEL_VIP: &str = "pr_y_as_vip";
const S_ACT_BUY_VRD: &str = "pr_y_ab_vrd";
const S_ACT_SEL_VRD: &str = "pr_y_as_vrd";
const S_ACT_UP_ENG: &str = "pr_y_au_eng";
const S_ACT_UP_WPN: &str = "pr_y_au_wpn";
const S_ACT_UP_SHD: &str = "pr_y_au_shd";
const S_ACT_UP_ECM: &str = "pr_y_au_ecm";
const S_ACT_INV_REP: &str = "pr_y_ai_rep";
const S_ACT_INV_EXC: &str = "pr_y_ai_exc";
const S_ACT_KIOSK_LAUNCH: &str = "pr_y_ak_lnc";
const S_ACT_KIOSK_YARD: &str = "pr_y_ak_yrd";
const S_ACT_YARD_LAUNCH: &str = "pr_y_ay_lnc";
const S_ACT_YARD_TEST: &str = "pr_y_ay_tst";
const S_ACT_DARO_WIS: &str = "pr_y_a_dwis";
const S_ACT_DARO_INT: &str = "pr_y_a_dint";

const ALL_SHOP_RESREFS: [&str; 73] = [
    ROOM_CIT_YARD,
    RETAIL_DLG_INFO_TERM,
    TPL_VEH_TS40,
    TPL_VEH_CX9,
    TPL_VEH_AEGIS4,
    TPL_VEH_VIPERK,
    TPL_VEH_VERDANT7,
    DLG_YARD_SHUTTLE,
    DLG_YARD_MECHANIC,
    DLG_YARD_TERMINAL,
    DLG_YARD_LAUNCH,
    S_OBJ_PORT_USE,
    S_OBJ_EXIT_USE,
    S_OBJ_TERM_USE,
    S_OBJ_LNCH_USE,
    S_OBJ_MECH_TLK,
    S_CHK_HAS_CRAFT,
    S_CHK_NO_CRAFT,
    S_CHK_TECH_OK,
    S_CHK_BUY_TS40,
    S_CHK_OWN_TS40,
    S_CHK_BUY_CX9,
    S_CHK_OWN_CX9,
    S_CHK_BUY_AEG,
    S_CHK_OWN_AEG,
    S_CHK_BUY_VIP,
    S_CHK_OWN_VIP,
    S_CHK_BUY_VRD,
    S_CHK_OWN_VRD,
    S_CHK_UP_ENG,
    S_CHK_UP_WPN,
    S_CHK_UP_SHD,
    S_CHK_UP_ECM,
    S_CHK_INV_REP,
    S_CHK_INV_EXC,
    S_CHK_IN_PORT_MOD,
    S_CHK_YARD_OPEN,
    S_CHK_BAODUR_IN,
    S_CHK_KREIA_IN,
    S_CHK_HAG_1,
    S_CHK_HAG_2,
    S_CHK_HAG_3,
    S_CHK_DARO_WIS,
    S_CHK_DARO_INT,
    S_ACT_ENTER_YARD,
    S_ACT_EXIT_YARD,
    S_ACT_MECH_MET,
    S_ACT_MECH_TECH,
    S_ACT_MECH_SPN,
    S_ACT_CAT_READ,
    S_ACT_HAG_1,
    S_ACT_HAG_2,
    S_ACT_HAG_3,
    S_ACT_BUY_TS40,
    S_ACT_SEL_TS40,
    S_ACT_BUY_CX9,
    S_ACT_SEL_CX9,
    S_ACT_BUY_AEG,
    S_ACT_SEL_AEG,
    S_ACT_BUY_VIP,
    S_ACT_SEL_VIP,
    S_ACT_BUY_VRD,
    S_ACT_SEL_VRD,
    S_ACT_UP_ENG,
    S_ACT_UP_WPN,
    S_ACT_UP_SHD,
    S_ACT_UP_ECM,
    S_ACT_INV_REP,
    S_ACT_INV_EXC,
    S_ACT_KIOSK_LAUNCH,
    S_ACT_KIOSK_YARD,
    S_ACT_DARO_WIS,
    S_ACT_DARO_INT,
];

const ALL_SHOP_LAUNCH_SCRIPTS: [&str; 2] = [S_ACT_YARD_LAUNCH, S_ACT_YARD_TEST];

const _: () = {
    let globals_list = [GLOBAL_CIT_SHOP_F, GLOBAL_DARO_HAGGLE];
    let mut g_idx = 0;
    while g_idx < globals_list.len() {
        let g = globals_list[g_idx].as_bytes();
        assert!(g.len() > 0 && g.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut gi = 0;
        while gi < g.len() {
            assert!(g[gi] >= 0x20 && g[gi] <= 0x7E);
            gi += 1;
        }
        g_idx += 1;
    }

    let mut i = 0;
    while i < ALL_SHOP_RESREFS.len() {
        let b = ALL_SHOP_RESREFS[i].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < b.len() {
            let c = b[j];
            assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
            j += 1;
        }
        i += 1;
    }

    let mut k = 0;
    while k < ALL_SHOP_LAUNCH_SCRIPTS.len() {
        let b = ALL_SHOP_LAUNCH_SCRIPTS[k].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_RESREF_BYTES);
        k += 1;
    }
};

// =================================================================================================
// Verified Spatial Coordinates (Synced with Live Retail `201tel` / `202tel` `.wok`)
// =================================================================================================

/// Verified `201tel` Docking Module 126 charter shuttle kiosk (`201tel14` Metal, near `from_202TEL`,
/// 13.4 m clear of Magistrate Vaelen Rusk at `[70.00, -30.00, 13.1408]`).
pub const PORT_201_POS: [f32; 3] = [66.45, -42.90, 13.1453];
/// Safe return point on `201tel14` Metal concourse beside `PORT_201_POS`.
pub const PORT_201_RETURN: [f32; 3] = [66.45, -41.50, 13.1453];

/// Verified `202tel` Entertainment Module 081 charter shuttle kiosk (`202tel02` Metal docking
/// transit vestibule, 2.2 m clear of all vanilla objects, 38 m clear of TSF portal `[-36.80, -33.20]`).
pub const PORT_202_POS: [f32; 3] = [-13.50, -63.39, 11.5123];
/// Safe return point on `202tel02` Metal vestibule facing North toward promenade.
pub const PORT_202_RETURN: [f32; 3] = [-13.50, -61.80, 11.5123];

/// Adjoining walkable **Module 074 Outer Trade Concourse & Vehicle Yard** anchor
/// (`>= 90 m` clear of all vanilla `201tel` `[-190..127, -51..89]`, `202tel` `[-43..127, -71..38]`,
/// and `pr_tsf_wing` `[-133..-107, 67..107]`).
pub const YARD_CENTER: [f32; 3] = [220.0, -140.0, 13.1400];
pub const YARD_Z: f32 = 13.1400;

// Zone 1: Trade Concourse & Mechanic Floor (28 m x 18 m)
pub const YARD_FLOOR_X: [f32; 2] = [206.0, 234.0];
pub const YARD_FLOOR_Y: [f32; 2] = [-154.0, -136.0];
// Zone 2: Orbital Apron & 5-Pad Vehicle Display Deck (36 m x 20 m)
pub const YARD_APRON_X: [f32; 2] = [202.0, 238.0];
pub const YARD_APRON_Y: [f32; 2] = [-136.0, -116.0];

pub const YARD_ENTRY_POS: [f32; 3] = [220.0, -150.20, YARD_Z];
pub const YARD_EXIT_POS: [f32; 3] = [220.0, -152.60, YARD_Z];
pub const YARD_MECHANIC_POS: [f32; 3] = [215.60, -143.20, YARD_Z];
pub const YARD_TERMINAL_POS: [f32; 3] = [220.00, -141.40, YARD_Z];
pub const YARD_LAUNCH_POS: [f32; 3] = [220.00, -136.80, YARD_Z];

/// Showcase pads across Zone 2 Apron (`Y = -124.5`, spaced 7.0 m apart; narrow hero CX-9 sits
/// centered on Pad 3 so all 5 real GLB wingspans clear every neighbor & wall with zero overlap).
pub const YARD_DISPLAY_PADS: [(OrbitalVehicleId, &[u8], &str, &str, [f32; 3]); 5] = [
    (
        OrbitalVehicleId::CzerkaTs40,
        TAG_DISP_TS40,
        TPL_VEH_TS40,
        "Czerka TS-40 Utility Shuttle [Display Pad 1]",
        [206.0, -124.5, YARD_Z],
    ),
    (
        OrbitalVehicleId::ExchangeViperK,
        TAG_DISP_VIPERK,
        TPL_VEH_VIPERK,
        "Exchange Viper-K Skiff [Display Pad 2]",
        [213.0, -124.5, YARD_Z],
    ),
    (
        OrbitalVehicleId::CorellianCx9,
        TAG_DISP_CX9,
        TPL_VEH_CX9,
        "Corellian CX-9 Interceptor [Display Pad 3]",
        [220.0, -124.5, YARD_Z],
    ),
    (
        OrbitalVehicleId::TsfAegisIv,
        TAG_DISP_AEGIS4,
        TPL_VEH_AEGIS4,
        "TSF Aegis-IV Patrol Cutter [Display Pad 4]",
        [227.0, -124.5, YARD_Z],
    ),
    (
        OrbitalVehicleId::IthorianVerdant7,
        TAG_DISP_VERDANT7,
        TPL_VEH_VERDANT7,
        "Ithorian Verdant-7 Cruiser [Display Pad 5]",
        [234.0, -124.5, YARD_Z],
    ),
];

// Retail KOTOR II `appearance.2da` / `placeables.2da` constants & exact ability/skill indices
const APP_MECHANIC_DARO: u16 = 472; // Commoner/mechanic human male
const PLC_APP_COMP_PANEL: u32 = 23; // PLC_CompPnl
const PLC_APP_COMP_DARK: u32 = 347; // PLC_CompPnl_b
const PLC_APP_SHUTTLE_PAD: u32 = 25; // Fallback carrier for custom GLB vehicle models
const FACTION_STANDARD_NEUTRAL: u32 = 5;

/// `CreatureRules::ability_modifiers` uses NWScript order: `[STR(0), DEX(1), CON(2), INT(3), WIS(4), CHA(5)]`.
const NW_ABILITY_INT: usize = 3;
const NW_ABILITY_WIS: usize = 4;
const NW_ABILITY_CHA: usize = 5;
/// `skills.2da` row `4` = `Persuade`, row `5` = `Repair`.
const SKILL_PERSUADE: u8 = 4;
const SKILL_REPAIR: u8 = 5;

// =================================================================================================
// Unified Orbital Launch Queue (Polled by `citadel_flight` / Integrator Runtime)
// =================================================================================================

/// Launch intent queued when the player boards their personal orbital craft from an upgraded
/// Citadel Rapid Transit Kiosk (`200_info_term.dlg`) or Module 074 Vehicle Yard launch deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ShopOrbitalLaunch {
    None = 0,
    /// Player launched their personal orbital craft directly from a Citadel Rapid Transit kiosk.
    FreeRoamFromKiosk = 1,
    /// Player launched from Module 074 Outer Trade Concourse Vehicle Yard into Free Roam.
    FreeRoamFromYard = 2,
    /// Player queued a local test-flight shakedown out of Module 074 Vehicle Yard.
    YardTestFlight = 3,
}

static PENDING_SHOP_LAUNCH: AtomicU8 = AtomicU8::new(0);

/// Consumes any one-shot orbital launch request queued by `citadel_hangar_shop` (polled cleanly
/// alongside `telos_tsf_dispatch::take_pending_tsf_patrol_launch`).
pub fn take_pending_shop_orbital_launch() -> Option<ShopOrbitalLaunch> {
    let raw = PENDING_SHOP_LAUNCH.swap(ShopOrbitalLaunch::None as u8, Ordering::AcqRel);
    match raw {
        1 => Some(ShopOrbitalLaunch::FreeRoamFromKiosk),
        2 => Some(ShopOrbitalLaunch::FreeRoamFromYard),
        3 => Some(ShopOrbitalLaunch::YardTestFlight),
        _ => None,
    }
}

pub fn peek_pending_shop_orbital_launch() -> ShopOrbitalLaunch {
    match PENDING_SHOP_LAUNCH.load(Ordering::Acquire) {
        1 => ShopOrbitalLaunch::FreeRoamFromKiosk,
        2 => ShopOrbitalLaunch::FreeRoamFromYard,
        3 => ShopOrbitalLaunch::YardTestFlight,
        _ => ShopOrbitalLaunch::None,
    }
}

// =================================================================================================
// Globals, Faction Loyalty Discounts & Purchase Engine
// =================================================================================================

fn ensure_number_global_server(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    citadel_orbital::ensure_globals(runner);
    faction_bridge::ensure_globals(runner);
    ensure_number_global_server(&mut runner.server, GLOBAL_CIT_SHOP_F);
    ensure_number_global_server(&mut runner.server, GLOBAL_DARO_HAGGLE);
}

/// Entry #88 #5: Module 074 (Citadel Vehicle Yard / Daro Talin) is strictly locked until AFTER
/// finishing the Telos Polar Region (`262TEL_Escape_Telos > 0`).
pub fn is_yard_unlocked(runner: &Runner) -> bool {
    faction_bridge::read_global_any(runner, "262TEL_Escape_Telos") > 0
}

pub fn get_daro_haggle_tier(runner: &Runner) -> u8 {
    globals::get_value_number(&runner.server.globals, GLOBAL_DARO_HAGGLE.as_bytes())
        .1
        .min(3)
}

fn set_daro_haggle_tier(runner: &mut Runner, tier: u8) -> bool {
    ensure_number_global_server(&mut runner.server, GLOBAL_DARO_HAGGLE);
    let cur = get_daro_haggle_tier(runner);
    let clamped = tier.min(3);
    if clamped <= cur {
        return false;
    }
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_DARO_HAGGLE.as_bytes(),
        clamped,
    );
    true
}

/// Additional credit discount (`0% / 5% / 10% / 15%`) won via Persuade haggling with Daro Talin.
pub fn daro_haggle_discount_pct(runner: &Runner) -> u32 {
    u32::from(get_daro_haggle_tier(runner)) * 5
}

pub fn get_shop_flags(runner: &Runner) -> u8 {
    globals::get_value_number(&runner.server.globals, GLOBAL_CIT_SHOP_F.as_bytes()).1
}

fn set_shop_flag_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_number_global_server(&mut runner.server, GLOBAL_CIT_SHOP_F);
    let cur = get_shop_flags(runner);
    if (cur & bit) != 0 {
        return false;
    }
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_CIT_SHOP_F.as_bytes(),
        cur | bit,
    );
    true
}

/// Maps each purchasable orbital craft to its affiliated sponsor faction(s) for Module 074
/// Vehicle Yard loyalty discounts (`Trusted >= +25`: 5% off; `Revered >= +50`: 10% off).
pub fn vehicle_affinity_factions(vehicle: OrbitalVehicleId) -> &'static [FactionId] {
    match vehicle {
        OrbitalVehicleId::PublicRapidTransit => &[],
        OrbitalVehicleId::CzerkaTs40 => &[FactionId::Czerka],
        OrbitalVehicleId::CorellianCx9 => &[FactionId::Republic],
        OrbitalVehicleId::TsfAegisIv => &[FactionId::Tsf],
        OrbitalVehicleId::ExchangeViperK => &[FactionId::Exchange, FactionId::Hutts],
        OrbitalVehicleId::IthorianVerdant7 => &[FactionId::Ithorians],
    }
}

/// Returns the loyalty discount percentage (`0`, `5`, or `10`) granted by `faction_bridge` standing
/// with the vehicle's sponsor faction (`Trusted >= +25` -> 5%, `Revered >= +50` -> 10%).
pub fn faction_loyalty_discount_pct(runner: &Runner, vehicle: OrbitalVehicleId) -> u32 {
    let best_rep = vehicle_affinity_factions(vehicle)
        .iter()
        .map(|&f| faction_bridge::get_rep(runner, f))
        .max()
        .unwrap_or(0);
    if best_rep >= 50 {
        10
    } else if best_rep >= 25 {
        5
    } else {
        0
    }
}

/// Computes the final Module 074 Vehicle Yard credit price for `vehicle`, stacking Citadel Trade
/// Hub prosperity discount (`citadel_orbital::CitadelOrbitalState::effective_vehicle_price`),
/// `faction_bridge` sponsor loyalty discount (`0%` / `5%` / `10%`), and Daro Talin's Persuade
/// haggle discount (`0%` / `5%` / `10%` / `15%`).
pub fn effective_shop_vehicle_price(runner: &Runner, vehicle: OrbitalVehicleId) -> u32 {
    let st = read_orbital_state(runner);
    let base_after_prosp = st.effective_vehicle_price(vehicle);
    let combined_pct = (faction_loyalty_discount_pct(runner, vehicle)
        + daro_haggle_discount_pct(runner))
    .min(30);
    base_after_prosp - (base_after_prosp * combined_pct) / 100
}

/// Purchases a personal orbital craft at Module 074 Vehicle Yard applying both prosperity and
/// `faction_bridge` loyalty discounts, deducting real Republic credits, checking standing gates,
/// marking the craft owned + active, and discovering Module 074 (`PR_CIT_MODS`).
pub fn purchase_vehicle_at_yard(
    runner: &mut Runner,
    vehicle: OrbitalVehicleId,
) -> Result<u32, CitadelPurchaseError> {
    let Some(bit) = vehicle.owned_bit() else {
        return Err(CitadelPurchaseError::NotPurchasable);
    };
    ensure_globals(runner);
    let mut st = read_orbital_state(runner);
    if (st.owned_vehicles_mask & bit) != 0 {
        return Err(CitadelPurchaseError::AlreadyOwned);
    }
    if !st.meets_vehicle_standing(vehicle) {
        return Err(CitadelPurchaseError::StandingRequired {
            gate: vehicle.spec().standing_gate,
        });
    }
    let cost = effective_shop_vehicle_price(runner, vehicle);
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    if !adjust_pc_credits(runner, -(cost as i32)) {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    st.owned_vehicles_mask |= bit;
    st.active_vehicle = vehicle;
    st.discovered_mask |= CitadelModuleId::OuterTrade074.bit();
    write_orbital_state(runner, &st);
    register_dialogues(runner);
    Ok(cost)
}

/// Computes the exact credit cost of the next upgrade tier for `slot` at off-grid Citadel
/// specialist bays (strictly prosperity-only, matching `citadel_orbital::purchase_upgrade` 1:1).
pub fn next_upgrade_cost(runner: &Runner, slot: VehicleUpgradeSlot) -> Option<(u8, u32)> {
    let st = read_orbital_state(runner);
    let cur = match slot {
        VehicleUpgradeSlot::Engine => st.upgrades.engine_tier,
        VehicleUpgradeSlot::Weapon => st.upgrades.weapon_tier,
        VehicleUpgradeSlot::Shield => st.upgrades.shield_tier,
        VehicleUpgradeSlot::Ecm => st.upgrades.ecm_tier,
    };
    let base = VehicleUpgrades::next_tier_cost(cur)?;
    let disc = st.prosperity_tier().yard_discount_pct();
    let cost = base - (base * disc) / 100;
    Some((cur + 1, cost))
}

/// Computes the exact credit cost of the next upgrade tier for `slot` at Module 074 Yard,
/// including Citadel Trade Hub prosperity discount AND Daro Talin Persuade haggle discount.
pub fn next_yard_upgrade_cost(runner: &Runner, slot: VehicleUpgradeSlot) -> Option<(u8, u32)> {
    let st = read_orbital_state(runner);
    let cur = match slot {
        VehicleUpgradeSlot::Engine => st.upgrades.engine_tier,
        VehicleUpgradeSlot::Weapon => st.upgrades.weapon_tier,
        VehicleUpgradeSlot::Shield => st.upgrades.shield_tier,
        VehicleUpgradeSlot::Ecm => st.upgrades.ecm_tier,
    };
    let base = VehicleUpgrades::next_tier_cost(cur)?;
    let disc = (st.prosperity_tier().yard_discount_pct() + daro_haggle_discount_pct(runner)).min(35);
    let cost = base - (base * disc) / 100;
    Some((cur + 1, cost))
}

/// Installs the next subsystem upgrade tier for `slot` at Module 074 Yard, applying BOTH
/// Citadel Trade Hub prosperity discount AND Daro Talin's Persuade haggle discount (`PR_DARO_HAGGLE`)
/// so displayed, checked, and charged costs match 1:1.
pub fn purchase_upgrade_at_yard(
    runner: &mut Runner,
    slot: VehicleUpgradeSlot,
) -> Result<(u8, u32), CitadelPurchaseError> {
    ensure_globals(runner);
    let mut st = read_orbital_state(runner);
    if !st.owns_any_personal_vehicle() {
        return Err(CitadelPurchaseError::NoPersonalVehicleOwned);
    }
    let Some((next_tier, cost)) = next_yard_upgrade_cost(runner, slot) else {
        return Err(CitadelPurchaseError::AlreadyMaxTier);
    };
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    if !adjust_pc_credits(runner, -(cost as i32)) {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    match slot {
        VehicleUpgradeSlot::Engine => st.upgrades.engine_tier = next_tier,
        VehicleUpgradeSlot::Weapon => st.upgrades.weapon_tier = next_tier,
        VehicleUpgradeSlot::Shield => st.upgrades.shield_tier = next_tier,
        VehicleUpgradeSlot::Ecm => st.upgrades.ecm_tier = next_tier,
    }
    write_orbital_state(runner, &st);
    register_dialogues(runner);
    Ok((next_tier, cost))
}

fn can_buy_vehicle_now(runner: &Runner, vehicle: OrbitalVehicleId) -> bool {
    let st = read_orbital_state(runner);
    if st.owns_vehicle(vehicle) || !st.meets_vehicle_standing(vehicle) {
        return false;
    }
    pc_credits(runner) >= effective_shop_vehicle_price(runner, vehicle)
}

fn can_buy_upgrade_now(runner: &Runner, slot: VehicleUpgradeSlot) -> bool {
    let st = read_orbital_state(runner);
    if !st.owns_any_personal_vehicle() {
        return false;
    }
    let Some((_, cost)) = next_yard_upgrade_cost(runner, slot) else {
        return false;
    };
    pc_credits(runner) >= cost
}

fn can_invest_now(runner: &Runner, sponsor: TradeSponsor) -> bool {
    let st = read_orbital_state(runner);
    let cur = match sponsor {
        TradeSponsor::Republic => st.republic_invest_tier,
        TradeSponsor::Exchange => st.exchange_invest_tier,
    };
    let Some(cost) = TradeSponsor::tier_cost(cur) else {
        return false;
    };
    pc_credits(runner) >= cost
}

fn speaker_int_score(runner: &Runner) -> i32 {
    let Some(exile) = exile_pc(runner) else {
        return 10;
    };
    let Some(c) = runner.creature_of(exile) else {
        return 10;
    };
    let effective = i32::from(crate::torment_philosophy::exile_effective_intelligence(runner));
    let bonus = i32::from(c.data.stats.rules.ability_modifiers[NW_ABILITY_INT]);
    effective.max(10 + bonus.saturating_mul(2))
}

fn speaker_wis_score(runner: &Runner) -> i32 {
    let Some(exile) = exile_pc(runner) else {
        return 10;
    };
    let Some(c) = runner.creature_of(exile) else {
        return 10;
    };
    let effective = i32::from(crate::torment_philosophy::exile_effective_wisdom(runner));
    let bonus = i32::from(c.data.stats.rules.ability_modifiers[NW_ABILITY_WIS]);
    effective.max(10 + bonus.saturating_mul(2))
}

fn speaker_persuade_rank(runner: &mut Runner) -> i32 {
    let Some(exile) = exile_pc(runner) else {
        return 0;
    };
    use tsl_world::rules::Rules as _;
    let has_skills = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(SKILL_PERSUADE) < t.skills.len());
    if has_skills {
        i32::from(crate::bench::skill_rank(runner, exile, SKILL_PERSUADE))
    } else {
        let base_rank = i32::from(crate::bench::rank(runner, exile, SKILL_PERSUADE));
        let cha_mod = runner
            .creature_of(exile)
            .map(|c| {
                let raw_cha = i32::from(c.data.stats.abilities[5]);
                let rules_mod = i32::from(c.data.stats.rules.ability_modifiers[NW_ABILITY_CHA]);
                rules_mod.max((raw_cha - 10).div_euclid(2))
            })
            .unwrap_or(0);
        base_rank + cha_mod
    }
}

fn find_active_party_npc(runner: &Runner, npc_slot: i32, tag: &[u8]) -> Option<u32> {
    if let Some(id) = runner.server.party.creature_of_npc(npc_slot)
        && runner
            .creature_of(id)
            .is_some_and(|c| c.data.object.current_hp > 0)
    {
        return Some(id);
    }
    let area = runner.server.area.as_ref()?;
    area.objects.iter().find_map(|(&oid, t)| match t {
        Thing::Creature(c)
            if c.data.party_member != 0
                && c.data.object.current_hp > 0
                && c.data.object.tag.eq_ignore_ascii_case(tag) =>
        {
            Some(oid.0)
        }
        _ => None,
    })
}

fn find_active_baodur(runner: &Runner) -> Option<u32> {
    find_active_party_npc(runner, NPC_BAODUR as i32, b"baodur")
}

fn find_active_kreia(runner: &Runner) -> Option<u32> {
    find_active_party_npc(runner, NPC_KREIA, b"kreia")
}

fn adjust_baodur_influence(runner: &mut Runner, delta: i32) {
    if delta == 0 || find_active_baodur(runner).is_none() {
        return;
    }
    let idx = NPC_BAODUR as usize;
    if let Some(table) = runner.server.party.table.as_mut() {
        if table.influence.len() <= idx {
            table.influence.resize(12.max(idx + 1), -1);
        }
        let prev = table.influence[idx];
        let cur = if prev < 0 { 50 } else { prev };
        table.influence[idx] = (cur + i64::from(delta)).clamp(0, 100);
        if delta > 0 {
            runner
                .server
                .summary_events
                .push((SUMMARY_EVENT_INFLUENCE_GAINED, NPC_BAODUR));
        }
    }
}

fn speaker_int_or_repair_ready(runner: &mut Runner) -> bool {
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    if speaker_int_score(runner) >= 15 {
        return true;
    }
    use tsl_world::rules::Rules as _;
    let has_skills = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(SKILL_REPAIR) < t.skills.len());
    let rep = if has_skills {
        crate::bench::skill_rank(runner, exile, SKILL_REPAIR)
    } else {
        crate::bench::rank(runner, exile, SKILL_REPAIR)
    };
    i32::from(rep) >= 10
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

// =================================================================================================
// Walkable Module 074 Outer Trade Concourse & Vehicle Yard Walkmesh + Lighting
// =================================================================================================

fn build_3d_aabb_tree(
    faces: &[[u32; 3]],
    verts: &[[f32; 3]],
    indices: &mut [usize],
    out: &mut Vec<tsl_formats::bwm::AabbNode>,
) -> i32 {
    let node_idx = out.len() as i32;
    if indices.is_empty() {
        return -1;
    }
    if indices.len() == 1 {
        let f_idx = indices[0];
        let tri = faces[f_idx];
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for &vi in &tri {
            let v = verts[vi as usize];
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
        min[2] -= 0.5;
        max[2] += 0.5;
        out.push(tsl_formats::bwm::AabbNode {
            min,
            max,
            face: f_idx as i32,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        });
        return node_idx;
    }
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for &f_idx in indices.iter() {
        for &vi in &faces[f_idx] {
            let v = verts[vi as usize];
            for k in 0..3 {
                bmin[k] = bmin[k].min(v[k]);
                bmax[k] = bmax[k].max(v[k]);
            }
        }
    }
    let ext = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
    let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0usize
    } else if ext[1] >= ext[2] {
        1usize
    } else {
        2usize
    };
    indices.sort_by(|&a, &b| {
        let ca = (verts[faces[a][0] as usize][axis]
            + verts[faces[a][1] as usize][axis]
            + verts[faces[a][2] as usize][axis])
            / 3.0;
        let cb = (verts[faces[b][0] as usize][axis]
            + verts[faces[b][1] as usize][axis]
            + verts[faces[b][2] as usize][axis])
            / 3.0;
        ca.total_cmp(&cb)
    });
    out.push(tsl_formats::bwm::AabbNode {
        min: [0.0; 3],
        max: [0.0; 3],
        face: -1,
        unknown: 4,
        split_axis: 0,
        children: [-1, -1],
    });
    let mid = indices.len() / 2;
    let (left_slice, right_slice) = indices.split_at_mut(mid);
    let left = build_3d_aabb_tree(faces, verts, left_slice, out);
    let right = build_3d_aabb_tree(faces, verts, right_slice, out);
    let lmin = out[left as usize].min;
    let lmax = out[left as usize].max;
    let rmin = out[right as usize].min;
    let rmax = out[right as usize].max;
    let min = [lmin[0].min(rmin[0]), lmin[1].min(rmin[1]), lmin[2].min(rmin[2])];
    let max = [lmax[0].max(rmax[0]), lmax[1].max(rmax[1]), lmax[2].max(rmax[2])];
    out[node_idx as usize] = tsl_formats::bwm::AabbNode {
        min,
        max,
        face: -1,
        unknown: 4,
        split_axis: (axis as u32) + 1,
        children: [left, right],
    };
    node_idx
}

/// Appends the contiguous 2-zone walkable **Module 074 Outer Trade Concourse & Vehicle Yard**
/// (`pr_cit_yard` at `YARD_CENTER = [220.0, -140.0, 13.1400]`) into `201tel` / `202tel`'s walkmesh.
pub fn append_vehicle_yard_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case(ROOM_CIT_YARD))
    {
        return;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    let mat = if (walkable_mask & (1 << 4)) != 0 {
        4u32
    } else if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        4u32
    };

    let z = YARD_Z;
    let [fx0, fx1] = YARD_FLOOR_X;
    let [fy0, fy1] = YARD_FLOOR_Y;
    let [ax0, ax1] = YARD_APRON_X;
    let [_ay0, ay1] = YARD_APRON_Y;

    // Weld the Apron (`ax0..ax1`) cleanly across the Concourse columns `[fx0, fx1]` at `y = fy1`!
    // Row 0 (y = fy0 = -154): v0(fx0), v1(fx1)
    // Row 1 (y = fy1 = -136): v2(ax0), v3(fx0), v4(fx1), v5(ax1)
    // Row 2 (y = ay1 = -116): v6(ax0), v7(fx0), v8(fx1), v9(ax1)
    let vertices: Vec<[f32; 3]> = vec![
        [fx0, fy0, z], [fx1, fy0, z],                                // 0..1
        [ax0, fy1, z], [fx0, fy1, z], [fx1, fy1, z], [ax1, fy1, z], // 2..5
        [ax0, ay1, z], [fx0, ay1, z], [fx1, ay1, z], [ax1, ay1, z], // 6..9
    ];

    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(8);
    let mut push_quad = |a: u32, b: u32, c: u32, d: u32| {
        faces.push([a, b, c]);
        faces.push([a, c, d]);
    };
    // Zone 1: Trade Concourse & Mechanic Bay
    push_quad(0, 1, 4, 3);
    // Zone 2: Orbital Apron & 5-Pad Showcase Deck (welded along edge 3..4!)
    push_quad(2, 3, 7, 6);
    push_quad(3, 4, 8, 7);
    push_quad(4, 5, 9, 8);

    let f_cnt = faces.len();
    let materials = vec![mat; f_cnt];
    let normals = vec![[0.0, 0.0, 1.0]; f_cnt];
    let distances = vec![-z; f_cnt];

    let mut adjacency = vec![[-1i32; 3]; f_cnt];
    let mut raw_edges: Vec<(u32, u32, tsl_formats::bwm::PerimeterEdge)> = Vec::new();
    for fi in 0..f_cnt {
        for side in 0..3 {
            let u = faces[fi][side];
            let v = faces[fi][(side + 1) % 3];
            let mut found = -1i32;
            'search: for fj in 0..f_cnt {
                if fj == fi {
                    continue;
                }
                for sj in 0..3 {
                    if faces[fj][sj] == v && faces[fj][(sj + 1) % 3] == u {
                        found = (fj * 3 + sj) as i32;
                        break 'search;
                    }
                }
            }
            adjacency[fi][side] = found;
            if found < 0 {
                raw_edges.push((
                    u,
                    v,
                    tsl_formats::bwm::PerimeterEdge {
                        edge: (fi * 3 + side) as u32,
                        transition: -1,
                    },
                ));
            }
        }
    }
    // Entry #112 fix: chain perimeter half-edges strictly head-to-tail (`v[i] == u[i+1]`) into
    // closed loops as required by `tsl_walkmesh::RoomMesh::perimeter_crossings`, preventing
    // invisible diagonal walls across Zone 1 & Zone 2!
    let mut edges: Vec<tsl_formats::bwm::PerimeterEdge> = Vec::with_capacity(raw_edges.len());
    let mut perimeters: Vec<u32> = Vec::new();
    let mut used = vec![false; raw_edges.len()];
    while let Some(start_idx) = used.iter().position(|&flag| !flag) {
        used[start_idx] = true;
        let (loop_start_u, mut cur_v, first_edge) = raw_edges[start_idx];
        edges.push(first_edge);
        while cur_v != loop_start_u {
            let Some(next_idx) = (0..raw_edges.len())
                .find(|&idx| !used[idx] && raw_edges[idx].0 == cur_v)
            else {
                break;
            };
            used[next_idx] = true;
            cur_v = raw_edges[next_idx].1;
            edges.push(raw_edges[next_idx].2);
        }
        perimeters.push(edges.len() as u32);
    }
    let mut all_indices: Vec<usize> = (0..f_cnt).collect();
    let mut aabbs = Vec::with_capacity(f_cnt * 2);
    let aabb_root = build_3d_aabb_tree(&faces, &vertices, &mut all_indices, &mut aabbs) as u32;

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
        aabb_root,
        adjacency,
        edges,
        perimeters,
    };
    walkmesh.rooms.push(tsl_walkmesh::Room {
        model: tsl_formats::ResRef::new(ROOM_CIT_YARD),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

/// Atmospheric workshop & apron lighting for Module 074 Vehicle Yard (`201tel` / `202tel`).
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    if !matches!(module.to_ascii_lowercase().as_str(), "201tel" | "202tel") {
        return Vec::new();
    }
    vec![
        // Warm overhead halogen workshop flood over Daro Talin's tuning bay
        PhaseALight {
            position: [YARD_MECHANIC_POS[0] + 1.5, YARD_MECHANIC_POS[1], YARD_Z + 4.2],
            colour: [1.00, 0.80, 0.54],
            radius: 15.0,
        },
        // Cool orbital apron flood lighting across the 5 showcase pads
        PhaseALight {
            position: [220.0, -124.5, YARD_Z + 6.5],
            colour: [0.46, 0.78, 0.96],
            radius: 22.0,
        },
        // Amber launch beacon flanking the north orbital slip
        PhaseALight {
            position: [220.0, -117.5, YARD_Z + 4.0],
            colour: [0.96, 0.64, 0.24],
            radius: 14.0,
        },
    ]
}

// =================================================================================================
// Entity Spawners & Module Lifecycle Hooks (`201tel`, `202tel`, `203tel`, `204tel`)
// =================================================================================================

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
    name: &str,
    appearance: u32,
    pos: [f32; 3],
    bearing: f32,
    usable: bool,
    on_used: &str,
    conversation: &str,
    strip_collision: bool,
) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, tag) {
        // Entry #112 fix: on save reload, re-strip any restored `.pwk` / `StaticBox` collision off
        // `pr_m074_shell` and the 5 showcase pads so the player never gets trapped after reload!
        if strip_collision && let Some(area) = runner.server.area.as_mut() {
            area.statics.retain(|s| s.id != existing);
            area.walkmeshes.remove(&ObjectId(existing));
        }
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = appearance;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object
        .set_orientation([-bearing.sin(), bearing.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing.to_bits();
    let angle =
        (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.object.plot = 1;
    p.useable = u32::from(usable);
    p.has_inventory = 0;
    p.is_static = u32::from(!usable);
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !on_used.is_empty() {
        p.scripts[12] = on_used.as_bytes().to_vec();
    }
    if !conversation.is_empty() {
        p.conversation = resref16(conversation);
    }

    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        if strip_collision {
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
            area.statics.retain(|s| s.id != id.0);
            area.walkmeshes.remove(&id);
        } else {
            let resman = &runner.server.resman;
            let read_file =
                |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
            area.place_placeable(p, &runner.server.rules, &read_file);
        }
    }
    (id.0, true)
}

fn spawn_mechanic_daro(runner: &mut Runner) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, TAG_YARD_MECHANIC) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut cr = tsl_world::Creature::new(id);
    cr.object.tag = TAG_YARD_MECHANIC.to_vec();
    cr.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Daro Talin (Chief Orbital Mechanic)".to_vec())],
        fetched: false,
    };
    cr.stats.is_pc = 0;
    cr.player_created = 0;
    cr.party_member = 0;
    cr.commandable = 1;
    cr.stats.interruptable = 1;
    cr.stats.appearance_type = APP_MECHANIC_DARO;
    cr.appearance.appearance_type = APP_MECHANIC_DARO;
    cr.stats.gender = 0;
    cr.stats.faction = FACTION_STANDARD_NEUTRAL;
    cr.stats.good_evil = 54;
    cr.stats.base_alignment = 54;
    cr.stats.race = 6;
    cr.stats.head = 1;
    cr.stats.duplicating_head = 0xff;
    cr.multiplier_set = 0;
    // GFF order: [STR, DEX, INT, WIS, CON, CHA]
    cr.stats.abilities = [13, 12, 16, 14, 12, 13];
    cr.stats.rules.ability_modifiers = [1, 1, 1, 3, 2, 1];
    cr.stats.rules.class_count = 1;
    cr.stats.rules.classes[0].class = 0;
    cr.stats.rules.classes[0].level = 8;
    cr.object.plot = 1;
    cr.object.max_hp = 160;
    cr.object.current_hp = 160;
    cr.current_hit_points_read = 160;
    cr.stats.conversation = resref16(DLG_YARD_MECHANIC);
    cr.object.set_position(YARD_MECHANIC_POS.map(f32::to_bits), false);
    let yaw: f32 = -0.78;
    cr.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    for slot in &mut cr.scripts {
        slot.clear();
    }
    cr.scripts[7] = S_OBJ_MECH_TLK.as_bytes().to_vec();

    runner.server.register_creature(cr, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

static PENDING_ARRIVE_YARD_ON_LOAD: AtomicBool = AtomicBool::new(false);

/// Marks that once `201tel` or `202tel` loads (e.g. after docking at Module 074 from `203tel`),
/// `ensure_module_hooks` should immediately place the party inside Module 074 Vehicle Yard.
pub(crate) fn request_arrive_at_yard_on_load() {
    PENDING_ARRIVE_YARD_ON_LOAD.store(true, Ordering::SeqCst);
}

pub(crate) fn teleport_party_to(runner: &mut Runner, pos: [f32; 3], facing_rad: f32) {
    let orient = [facing_rad.cos(), facing_rad.sin(), 0.0];
    let members: Vec<u32> = runner.server.party.creatures.clone();
    for (idx, cid) in members.into_iter().enumerate() {
        let offset = match idx {
            0 => [0.0, 0.0, 0.0],
            1 => [-1.10, -0.70, 0.0],
            _ => [1.10, -0.70, 0.0],
        };
        let p = [pos[0] + offset[0], pos[1] + offset[1], pos[2]];
        if let Some(area) = runner.server.area.as_mut() {
            area.set_position(ObjectId(cid), p.map(f32::to_bits), true);
            if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(cid)) {
                c.data.object.set_orientation(orient.map(f32::to_bits));
            }
        }
        runner.clear_all_actions(cid, false);
    }
}

/// Teleports the Exile & party directly into Module 074 Outer Trade Concourse & Vehicle Yard
/// (`YARD_ENTRY_POS`), marking `FLAG_VISITED_YARD` cleanly.
pub(crate) fn teleport_party_to_yard(runner: &mut Runner) {
    let _ = set_shop_flag_once(runner, FLAG_VISITED_YARD);
    teleport_party_to(runner, YARD_ENTRY_POS, FRAC_PI_2);
}

fn start_conversation_now(runner: &mut Runner, object: u32, dlg_resref: &str) {
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let mut quiet = Quiet;
    if crate::dialogue::begin(runner, &mut quiet, object, dlg_resref, pc) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, object, pc, dlg_resref, 0);
    }
}

/// Registers all Module 074 Vehicle Yard dialogues dynamically for the Exile's current credits,
/// owned craft, upgrade tiers, prosperity tier, and `faction_bridge` standings.
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let st = read_orbital_state(runner);
    let gold = pc_credits(runner);
    let d_shuttle = build_yard_shuttle_dlg(is_yard_unlocked(runner), &st);
    let d_mech = build_mechanic_dlg(runner, &st);
    let d_term = build_yard_terminal_dlg(runner, &st, gold);
    let d_launch = build_yard_launch_dlg(&st);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_YARD_SHUTTLE, d_shuttle);
    d.register_custom_dlg(DLG_YARD_MECHANIC, d_mech);
    d.register_custom_dlg(DLG_YARD_TERMINAL, d_term);
    d.register_custom_dlg(DLG_YARD_LAUNCH, d_launch);
}

/// Dialogue load hook matching `torment_philosophy::patch_dialogue_if_needed`: patches retail
/// `200_info_term.dlg` cleanly in memory when requested by `dialogue::load`.
pub fn patch_dialogue_if_needed(resref_lower: &str, dlg: &Dlg) -> Option<Dlg> {
    if resref_lower == RETAIL_DLG_INFO_TERM {
        Some(patch_info_term_dlg(dlg))
    } else {
        None
    }
}

/// Loads retail `200_info_term.dlg` from `resman`, applies [`patch_info_term_dlg`] in memory
/// (zero retail files modified), and registers it in `runner.server.dialogue.custom_dlgs`.
/// Idempotent across reloads.
pub fn install_patched_info_term(runner: &mut Runner) -> bool {
    let Some(orig) = crate::dialogue::load(runner, RETAIL_DLG_INFO_TERM) else {
        return false;
    };
    let patched = patch_info_term_dlg(&orig);
    runner
        .server
        .dialogue
        .register_custom_dlg(RETAIL_DLG_INFO_TERM, patched);
    true
}

/// Ensures Module 074 Vehicle Yard portals, walkmesh room, Daro Talin, terminals, and 5 showcase
/// vehicle pads are spawned cleanly on `201tel` / `202tel` (plus patched `200_info_term.dlg` &
/// globals on all four Citadel station modules `201tel`..`204tel`). Strictly idempotent.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    register_dialogues(runner);
    let module = active_module_lower(runner);
    if matches!(module.as_str(), "201tel" | "202tel" | "203tel" | "204tel") {
        let _ = install_patched_info_term(runner);
    }
    if !matches!(module.as_str(), "201tel" | "202tel") {
        return 0;
    }

    if let Some(area) = runner.server.area.as_mut() {
        append_vehicle_yard_walkmesh(&mut area.walkmesh);
    }

    let mut spawned = 0usize;
    // 1. Module-specific charter shuttle terminal in `201tel` or `202tel`
    let (port_tag, port_pos, port_bearing) = if module == "201tel" {
        (TAG_YARD_PORT_201, PORT_201_POS, FRAC_PI_2)
    } else {
        (TAG_YARD_PORT_202, PORT_202_POS, FRAC_PI_2)
    };
    if spawn_placeable(
        runner,
        port_tag,
        "plc_comppnl",
        "Module 074 Vehicle Yard Charter Terminal",
        PLC_APP_COMP_PANEL,
        port_pos,
        port_bearing,
        true,
        S_OBJ_PORT_USE,
        DLG_YARD_SHUTTLE,
        false,
    )
    .1
    {
        spawned += 1;
    }

    // 1b. Architectural PBR shell for Module 074 Outer Trade Concourse & Vehicle Yard (`pr_cit_yard.glb`)
    if spawn_placeable(
        runner,
        TAG_YARD_SHELL,
        TPL_YARD_SHELL,
        "Module 074 Outer Trade Concourse & Vehicle Yard",
        PLC_APP_COMP_DARK,
        YARD_CENTER,
        0.0,
        false,
        "",
        "",
        true,
    )
    .1
    {
        spawned += 1;
    }

    // 2. Exit shuttle bulkhead inside Module 074 Yard
    if spawn_placeable(
        runner,
        TAG_YARD_EXIT,
        "plc_comppnl",
        "Charter Shuttle Return Bulkhead",
        PLC_APP_COMP_PANEL,
        YARD_EXIT_POS,
        FRAC_PI_2,
        true,
        S_OBJ_EXIT_USE,
        "",
        false,
    )
    .1
    {
        spawned += 1;
    }

    // 3. Vehicle Sales & Upgrade Bay Console
    if spawn_placeable(
        runner,
        TAG_YARD_TERM,
        "plc_comppnl_b",
        "Module 074 Vehicle Sales & Upgrade Terminal",
        PLC_APP_COMP_DARK,
        YARD_TERMINAL_POS,
        -FRAC_PI_2,
        true,
        S_OBJ_TERM_USE,
        DLG_YARD_TERMINAL,
        false,
    )
    .1
    {
        spawned += 1;
    }

    // 4. Orbital Launch Pad Control
    if spawn_placeable(
        runner,
        TAG_YARD_LAUNCH,
        "plc_comppnl",
        "Module 074 Orbital Launch Pad Control",
        PLC_APP_COMP_PANEL,
        YARD_LAUNCH_POS,
        -FRAC_PI_2,
        true,
        S_OBJ_LNCH_USE,
        DLG_YARD_LAUNCH,
        false,
    )
    .1
    {
        spawned += 1;
    }

    // 5. Chief Orbital Mechanic Daro Talin
    if spawn_mechanic_daro(runner).1 {
        spawned += 1;
    }

    // 6. Five 3951 BBY Showcase Orbital Vehicle Pads across Zone 2 Apron (`bearing = 0.0` aligns
    //    lengthwise +Y noses straight toward the North Orbital Launch Bay with zero pad overlap!)
    for (_veh, tag, tpl, label, pos) in YARD_DISPLAY_PADS {
        if spawn_placeable(
            runner,
            tag,
            tpl,
            label,
            PLC_APP_SHUTTLE_PAD,
            pos,
            0.0,
            false,
            "",
            "",
            true,
        )
        .1
        {
            spawned += 1;
        }
    }

    if PENDING_ARRIVE_YARD_ON_LOAD.swap(false, Ordering::SeqCst) {
        teleport_party_to_yard(runner);
    }

    spawned
}

// =================================================================================================
// Custom Object & Dialogue Script Dispatchers
// =================================================================================================

pub fn run_custom_object_script(runner: &mut Runner, name: &str, object: u32) -> bool {
    match name {
        S_OBJ_PORT_USE => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_YARD_SHUTTLE);
            true
        }
        S_OBJ_EXIT_USE => {
            let ret = if active_module_lower(runner) == "202tel" {
                PORT_202_RETURN
            } else {
                PORT_201_RETURN
            };
            teleport_party_to(runner, ret, FRAC_PI_2);
            true
        }
        S_OBJ_TERM_USE => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_YARD_TERMINAL);
            true
        }
        S_OBJ_LNCH_USE => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_YARD_LAUNCH);
            true
        }
        S_OBJ_MECH_TLK => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_YARD_MECHANIC);
            true
        }
        _ => false,
    }
}

pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    object: u32,
) -> Option<Option<i32>> {
    match name {
        // --- Conditionals ---
        S_CHK_HAS_CRAFT => Some(Some(i32::from(
            read_orbital_state(runner).owns_any_personal_vehicle(),
        ))),
        S_CHK_NO_CRAFT => Some(Some(i32::from(
            !read_orbital_state(runner).owns_any_personal_vehicle(),
        ))),
        S_CHK_TECH_OK => Some(Some(i32::from(
            (get_shop_flags(runner) & FLAG_TECH_BONUS) == 0 && speaker_int_or_repair_ready(runner),
        ))),
        S_CHK_IN_PORT_MOD => Some(Some(i32::from(matches!(
            active_module_lower(runner).as_str(),
            "201tel" | "202tel"
        )))),
        S_CHK_YARD_OPEN => Some(Some(i32::from(is_yard_unlocked(runner)))),
        S_CHK_BAODUR_IN => Some(Some(i32::from(find_active_baodur(runner).is_some()))),
        S_CHK_KREIA_IN => Some(Some(i32::from(find_active_kreia(runner).is_some()))),
        S_CHK_HAG_1 => Some(Some(i32::from(
            get_daro_haggle_tier(runner) == 0 && speaker_persuade_rank(runner) >= 6,
        ))),
        S_CHK_HAG_2 => Some(Some(i32::from(
            get_daro_haggle_tier(runner) == 1 && speaker_persuade_rank(runner) >= 10,
        ))),
        S_CHK_HAG_3 => Some(Some(i32::from(
            get_daro_haggle_tier(runner) == 2 && speaker_persuade_rank(runner) >= 14,
        ))),
        S_CHK_BUY_TS40 => Some(Some(i32::from(can_buy_vehicle_now(
            runner,
            OrbitalVehicleId::CzerkaTs40,
        )))),
        S_CHK_OWN_TS40 => Some(Some(i32::from(
            read_orbital_state(runner).owns_vehicle(OrbitalVehicleId::CzerkaTs40),
        ))),
        S_CHK_BUY_CX9 => Some(Some(i32::from(can_buy_vehicle_now(
            runner,
            OrbitalVehicleId::CorellianCx9,
        )))),
        S_CHK_OWN_CX9 => Some(Some(i32::from(
            read_orbital_state(runner).owns_vehicle(OrbitalVehicleId::CorellianCx9),
        ))),
        S_CHK_BUY_AEG => Some(Some(i32::from(can_buy_vehicle_now(
            runner,
            OrbitalVehicleId::TsfAegisIv,
        )))),
        S_CHK_OWN_AEG => Some(Some(i32::from(
            read_orbital_state(runner).owns_vehicle(OrbitalVehicleId::TsfAegisIv),
        ))),
        S_CHK_BUY_VIP => Some(Some(i32::from(can_buy_vehicle_now(
            runner,
            OrbitalVehicleId::ExchangeViperK,
        )))),
        S_CHK_OWN_VIP => Some(Some(i32::from(
            read_orbital_state(runner).owns_vehicle(OrbitalVehicleId::ExchangeViperK),
        ))),
        S_CHK_BUY_VRD => Some(Some(i32::from(can_buy_vehicle_now(
            runner,
            OrbitalVehicleId::IthorianVerdant7,
        )))),
        S_CHK_OWN_VRD => Some(Some(i32::from(
            read_orbital_state(runner).owns_vehicle(OrbitalVehicleId::IthorianVerdant7),
        ))),
        S_CHK_UP_ENG => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Engine,
        )))),
        S_CHK_UP_WPN => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Weapon,
        )))),
        S_CHK_UP_SHD => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Shield,
        )))),
        S_CHK_UP_ECM => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Ecm,
        )))),
        S_CHK_INV_REP => Some(Some(i32::from(can_invest_now(
            runner,
            TradeSponsor::Republic,
        )))),
        S_CHK_INV_EXC => Some(Some(i32::from(can_invest_now(
            runner,
            TradeSponsor::Exchange,
        )))),
        S_CHK_DARO_WIS => Some(Some(i32::from(
            (get_shop_flags(runner) & FLAG_DARO_WIS_CYCLE) == 0 && speaker_wis_score(runner) >= 14,
        ))),
        S_CHK_DARO_INT => Some(Some(i32::from(
            (get_shop_flags(runner) & FLAG_DARO_INT_CYCLE) == 0 && speaker_int_score(runner) >= 15,
        ))),

        // --- Navigation & Launch Actions ---
        S_ACT_ENTER_YARD => {
            if !is_yard_unlocked(runner) {
                return Some(None);
            }
            ensure_module_hooks(runner);
            set_shop_flag_once(runner, FLAG_VISITED_YARD);
            let mut st = read_orbital_state(runner);
            st.discovered_mask |= CitadelModuleId::OuterTrade074.bit();
            write_orbital_state(runner, &st);
            teleport_party_to(runner, YARD_ENTRY_POS, FRAC_PI_2);
            Some(None)
        }
        S_ACT_EXIT_YARD => {
            let ret = if active_module_lower(runner) == "202tel" {
                PORT_202_RETURN
            } else {
                PORT_201_RETURN
            };
            teleport_party_to(runner, ret, FRAC_PI_2);
            Some(None)
        }
        S_ACT_KIOSK_LAUNCH => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                set_shop_flag_once(runner, FLAG_KIOSK_LAUNCHED);
                PENDING_SHOP_LAUNCH.store(
                    ShopOrbitalLaunch::FreeRoamFromKiosk as u8,
                    Ordering::Release,
                );
            }
            Some(None)
        }
        S_ACT_KIOSK_YARD => {
            if !is_yard_unlocked(runner) {
                return Some(None);
            }
            ensure_globals(runner);
            let mut st = read_orbital_state(runner);
            st.discovered_mask |= CitadelModuleId::OuterTrade074.bit();
            write_orbital_state(runner, &st);
            if matches!(active_module_lower(runner).as_str(), "201tel" | "202tel") {
                ensure_module_hooks(runner);
                set_shop_flag_once(runner, FLAG_VISITED_YARD);
                teleport_party_to(runner, YARD_ENTRY_POS, FRAC_PI_2);
            }
            Some(None)
        }
        S_ACT_YARD_LAUNCH => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                PENDING_SHOP_LAUNCH
                    .store(ShopOrbitalLaunch::FreeRoamFromYard as u8, Ordering::Release);
            }
            Some(None)
        }
        S_ACT_YARD_TEST => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                PENDING_SHOP_LAUNCH
                    .store(ShopOrbitalLaunch::YardTestFlight as u8, Ordering::Release);
            }
            Some(None)
        }

        // --- Mechanic, Persuade Haggling & Catalog Milestone Actions ---
        S_ACT_MECH_MET => {
            set_shop_flag_once(runner, FLAG_MET_MECHANIC);
            Some(None)
        }
        S_ACT_MECH_TECH => {
            if speaker_int_or_repair_ready(runner) && set_shop_flag_once(runner, FLAG_TECH_BONUS) {
                award_xp(runner, object, 150);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Republic, 3);
                adjust_baodur_influence(runner, 8);
            }
            Some(None)
        }
        S_ACT_HAG_1 => {
            if speaker_persuade_rank(runner) >= 6 && set_daro_haggle_tier(runner, 1) {
                award_xp(runner, object, 75);
                register_dialogues(runner);
            }
            Some(None)
        }
        S_ACT_HAG_2 => {
            if speaker_persuade_rank(runner) >= 10 && set_daro_haggle_tier(runner, 2) {
                award_xp(runner, object, 100);
                register_dialogues(runner);
            }
            Some(None)
        }
        S_ACT_HAG_3 => {
            if speaker_persuade_rank(runner) >= 14 && set_daro_haggle_tier(runner, 3) {
                award_xp(runner, object, 150);
                register_dialogues(runner);
            }
            Some(None)
        }
        S_ACT_DARO_WIS => {
            if speaker_wis_score(runner) >= 14 && set_shop_flag_once(runner, FLAG_DARO_WIS_CYCLE) {
                award_xp(runner, object, 150);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Republic, 2);
            }
            Some(None)
        }
        S_ACT_DARO_INT => {
            if speaker_int_score(runner) >= 15 && set_shop_flag_once(runner, FLAG_DARO_INT_CYCLE) {
                award_xp(runner, object, 175);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Republic, 2);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Tsf, 2);
                adjust_baodur_influence(runner, 4);
            }
            Some(None)
        }
        S_ACT_MECH_SPN => {
            set_shop_flag_once(runner, FLAG_SPONSOR_BRIEFED);
            Some(None)
        }
        S_ACT_CAT_READ => {
            set_shop_flag_once(runner, FLAG_CATALOG_READ);
            Some(None)
        }

        // --- Vehicle Purchase & Selection Actions (real credits + standing gates) ---
        S_ACT_BUY_TS40 => {
            let _ = purchase_vehicle_at_yard(runner, OrbitalVehicleId::CzerkaTs40);
            Some(None)
        }
        S_ACT_SEL_TS40 => {
            let _ = citadel_orbital::select_vehicle(runner, OrbitalVehicleId::CzerkaTs40);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_BUY_CX9 => {
            let _ = purchase_vehicle_at_yard(runner, OrbitalVehicleId::CorellianCx9);
            Some(None)
        }
        S_ACT_SEL_CX9 => {
            let _ = citadel_orbital::select_vehicle(runner, OrbitalVehicleId::CorellianCx9);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_BUY_AEG => {
            let _ = purchase_vehicle_at_yard(runner, OrbitalVehicleId::TsfAegisIv);
            Some(None)
        }
        S_ACT_SEL_AEG => {
            let _ = citadel_orbital::select_vehicle(runner, OrbitalVehicleId::TsfAegisIv);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_BUY_VIP => {
            let _ = purchase_vehicle_at_yard(runner, OrbitalVehicleId::ExchangeViperK);
            Some(None)
        }
        S_ACT_SEL_VIP => {
            let _ = citadel_orbital::select_vehicle(runner, OrbitalVehicleId::ExchangeViperK);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_BUY_VRD => {
            let _ = purchase_vehicle_at_yard(runner, OrbitalVehicleId::IthorianVerdant7);
            Some(None)
        }
        S_ACT_SEL_VRD => {
            let _ = citadel_orbital::select_vehicle(runner, OrbitalVehicleId::IthorianVerdant7);
            register_dialogues(runner);
            Some(None)
        }

        // --- Subsystem Upgrade Actions (apply BOTH prosperity & Daro Persuade haggle discounts!) ---
        S_ACT_UP_ENG => {
            let _ = purchase_upgrade_at_yard(runner, VehicleUpgradeSlot::Engine);
            Some(None)
        }
        S_ACT_UP_WPN => {
            let _ = purchase_upgrade_at_yard(runner, VehicleUpgradeSlot::Weapon);
            Some(None)
        }
        S_ACT_UP_SHD => {
            let _ = purchase_upgrade_at_yard(runner, VehicleUpgradeSlot::Shield);
            Some(None)
        }
        S_ACT_UP_ECM => {
            let _ = purchase_upgrade_at_yard(runner, VehicleUpgradeSlot::Ecm);
            Some(None)
        }

        // --- Citadel Trade Hub Investment Actions ---
        S_ACT_INV_REP => {
            let _ = citadel_orbital::invest_citadel_trade_hub(runner, TradeSponsor::Republic);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_INV_EXC => {
            let _ = citadel_orbital::invest_citadel_trade_hub(runner, TradeSponsor::Exchange);
            register_dialogues(runner);
            Some(None)
        }
        _ => None,
    }
}

// =================================================================================================
// Pure-ASCII Dialogue Builders & Retail `200_info_term.dlg` Patcher
// =================================================================================================

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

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

fn rlink(index: u32) -> Link {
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

fn clink(index: u32, active: &str) -> Link {
    Link {
        active: res(active),
        ..rlink(index)
    }
}

fn entry_node(text: &str, script: &str, replies: Vec<Link>) -> Node {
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

fn entry_node_speaker(speaker: &[u8], text: &str, script: &str, replies: Vec<Link>) -> Node {
    let mut n = entry_node(text, script, replies);
    n.speaker = speaker.to_vec();
    n
}

fn auto_reply(entries: Vec<Link>) -> Node {
    let mut n = reply_node("", "", entries);
    n.text = Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, Vec::new())],
    });
    n
}

// =================================================================================================
// Rule 10 Bespoke VO Acting Direction Notes (`DARO_VO_ACTING_NOTES`)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DaroVoNote {
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub acting_direction: &'static str,
}

pub const DARO_VO_ACTING_NOTES: &[DaroVoNote] = &[
    DaroVoNote {
        node_id: "DARO_E0_GREET",
        proposed_vo_resref: "pr_m74_d01",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Slick, fast-talking used-ship lot hustler waving a buyer onto the apron; upbeat, slightly pushy sales grin.",
    },
    DaroVoNote {
        node_id: "DARO_E1_TS40",
        proposed_vo_resref: "pr_m74_d02",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Breezy, shameless spin brushing off plasma scorch marks as 'factory character'; quick slap-the-hull salesman cadence.",
    },
    DaroVoNote {
        node_id: "DARO_E2_CX9",
        proposed_vo_resref: "pr_m74_d03",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Conspiratorial wink pitching speed over comfort; dry chuckle on 'only ever flew it fast from customs'.",
    },
    DaroVoNote {
        node_id: "DARO_E3_AEGIS",
        proposed_vo_resref: "pr_m74_d04",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Smooth pivot into straight-laced respectability for TSF hardware, ending with a practical shrug about Lieutenant Grenn.",
    },
    DaroVoNote {
        node_id: "DARO_E4_VIPER",
        proposed_vo_resref: "pr_m74_d05",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Voice dropping half a notch with a sly sideways glance; hushed off-ledger pitch for Exchange and Hutt buyers.",
    },
    DaroVoNote {
        node_id: "DARO_E5_VERDANT",
        proposed_vo_resref: "pr_m74_d06",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Easy, proud closer gesturing toward the cruiser's shields; quick wink pointing back to the sales terminal.",
    },
    DaroVoNote {
        node_id: "DARO_E6_KREIA",
        proposed_vo_resref: "pr_m74_k01",
        speaker_name: "Kreia",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        acting_direction: "Bone-dry, unimpressed aside; faint sardonic pause before 'Let him talk', dissecting a loud salesman in two beats.",
    },
    DaroVoNote {
        node_id: "DARO_E7_KREIA_RETORT",
        proposed_vo_resref: "pr_m74_d07",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Indignant mock-offense defending his welds, snapping quickly into a cheeky jab at Kreia's age.",
    },
    DaroVoNote {
        node_id: "DARO_E8_TECH_CAUGHT",
        proposed_vo_resref: "pr_m74_d08",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Caught red-handed mid-pitch; quick sheepish hush admitting he pulled the CX-9 cowling for heat bleed.",
    },
    DaroVoNote {
        node_id: "DARO_E9_BAODUR",
        proposed_vo_resref: "pr_m74_b01",
        speaker_name: "Bao-Dur",
        canonical_no_clone: true,
        dramatic_stakes: "routine",
        acting_direction: "Soft, steady Zabrak engineer's candor; quiet approval for the General with a dry poke at Daro's missing armor pitch.",
    },
    DaroVoNote {
        node_id: "DARO_E10_TECH_END",
        proposed_vo_resref: "pr_m74_d09",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Good-natured surrender waving his wrench; crisp nod logging the Republic endorsement.",
    },
    DaroVoNote {
        node_id: "DARO_E19_HAG1",
        proposed_vo_resref: "pr_m74_d10",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Playful protest over his buffer-pad expenses crumbling quickly into a grudging five-percent concession.",
    },
    DaroVoNote {
        node_id: "DARO_E20_HAG2",
        proposed_vo_resref: "pr_m74_d11",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Exasperated dealer groan pretending his margins are bleeding; brisk hand-wave granting ten percent off.",
    },
    DaroVoNote {
        node_id: "DARO_E21_HAG3",
        proposed_vo_resref: "pr_m74_d12",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Short bark of genuine broker respect; firm, clipped line drawing a hard floor at fifteen percent off.",
    },
    DaroVoNote {
        node_id: "DARO_E15_WIS14",
        proposed_vo_resref: "pr_m74_d13",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Sales grin dropping for two honest seconds; low, candid admission that buyers are paying for an escape vector.",
    },
    DaroVoNote {
        node_id: "DARO_E16_INT15",
        proposed_vo_resref: "pr_m74_d14",
        speaker_name: "Daro Talin",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Low appreciative whistle tapping his datapad; pragmatic trader's realism sizing up a boom-and-bust market.",
    },
];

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

/// Patches retail `200_info_term.dlg` IN MEMORY (zero retail disk edits!) to append:
/// 1. `Launch Personal Orbital Craft (Citadel Orbital Grid)` (gated on `S_CHK_HAS_CRAFT`), and
/// 2. `Outer Trade Concourse -- Module 074 Vehicle Yard & Upgrade Bay`
/// into the four verified Rapid Transit destination picker entries (`E12`, `E13`, `E14`, `E16`),
/// inserted cleanly ahead of `R09` (Main Menu) and `R08` (Log out) while preserving 100% of
/// vanilla `R07`/`R10`/`R11`/`R12 -> E15`/`E17`/`E18`/`E19` (`a_tel_move(1..4)`) untouched!
///
/// Idempotent: calling `patch_info_term_dlg` twice produces an identical tree.
pub fn patch_info_term_dlg(orig: &Dlg) -> Dlg {
    let mut d = orig.clone();
    // Idempotency guard: if our kiosk launch script is already present, return unchanged.
    let marker = res(S_ACT_KIOSK_LAUNCH);
    if d.entries.iter().any(|e| e.script == marker) {
        return d;
    }

    let e_launch_idx = d.entries.len() as u32;
    d.entries.push(entry_node(
        "[CITADEL ORBITAL GRID -- PERSONAL CRAFT LAUNCH] Docking clamps released and orbital flight lane telemetry synchronized. Proceed to the rapid-egress pad -- your personal craft is cleared for immediate local orbital departure across the Citadel ring.",
        S_ACT_KIOSK_LAUNCH,
        vec![],
    ));

    let e_yard_direct_idx = d.entries.len() as u32;
    d.entries.push(entry_node(
        "[OUTER TRADE CONCOURSE -- MODULE 074 VEHICLE YARD] Charter pod cleared for immediate outer-ring transfer to Module 074 Vehicle Yard -- personal orbital craft showroom, Daro Talin's tuning bay, and Citadel trade sponsorship desk.",
        S_ACT_KIOSK_YARD,
        vec![],
    ));

    let e_yard_remote_idx = d.entries.len() as u32;
    d.entries.push(entry_node(
        "[OUTER TRADE CONCOURSE -- MODULE 074 VEHICLE YARD] Module 074 coordinates logged to your orbital nav. Direct yard charter pods depart from Entertainment Module 081 and Docking Module 126 -- take the Rapid Transit shuttle to either concourse to board immediately.",
        S_ACT_KIOSK_YARD,
        vec![],
    ));

    let r_launch_idx = d.replies.len() as u32;
    d.replies.push(reply_node(
        "Launch Personal Orbital Craft (Citadel Orbital Grid)",
        "",
        vec![rlink(e_launch_idx)],
    ));

    let r_yard_idx = d.replies.len() as u32;
    d.replies.push(reply_node(
        "Charter shuttle to Module 074 -- Outer Trade Concourse & Vehicle Yard.",
        "",
        vec![
            clink(e_yard_direct_idx, S_CHK_IN_PORT_MOD),
            rlink(e_yard_remote_idx),
        ],
    ));

    // Verified retail destination-picker entries in `200_info_term.dlg`:
    // E12 (082W), E13 (082E), E14 (081), E16 (126).
    for &picker_idx in &[12usize, 13, 14, 16] {
        if let Some(node) = d.entries.get_mut(picker_idx) {
            // Insert right before vanilla R09 (Main Menu) / R08 (Log out) at the tail so all
            // `a_tel_move(1..4)` module options keep their exact top ordering!
            let insert_pos = node
                .links
                .iter()
                .position(|l| l.index == 9 || l.index == 8)
                .unwrap_or(node.links.len());
            node.links
                .insert(insert_pos, clink(r_launch_idx, S_CHK_HAS_CRAFT));
            node.links
                .insert(insert_pos + 1, clink(r_yard_idx, S_CHK_YARD_OPEN));
            node.link_count = node.links.len() as u32;
        }
    }

    d.entry_count = d.entries.len() as u32;
    d.reply_count = d.replies.len() as u32;
    d
}

/// Charter shuttle boarding terminal (`pr_m074_shuttle`) in Docking 126 & Entertainment 081.
/// Locked strictly until AFTER finishing the Telos Polar Region (`262TEL_Escape_Telos > 0`).
pub fn build_yard_shuttle_dlg(unlocked: bool, st: &CitadelOrbitalState) -> Dlg {
    if !unlocked {
        let e0 = "[MODULE 074 CHARTER TERMINAL -- QUARANTINE LOCK] Outer Trade Concourse shuttles are suspended until Telos surface airspace clears. Check back after the Polar situation is settled.";
        let entries = vec![entry_node(e0, "", vec![rlink(0)])];
        let replies = vec![reply_node("[Step away from Charter Terminal]", "", vec![])];
        return wrap_dlg(vec![rlink(0)], entries, replies);
    }
    let active_label = st.active_vehicle.spec().name;
    let e0 = format!(
        "[MODULE 074 CHARTER TERMINAL -- OUTER TRADE CONCOURSE] Shuttle pod standing by. Active craft: {active_label} | Trade Prosperity: {}% ({}).",
        st.prosperity,
        st.prosperity_tier().label(),
    );
    let entries = vec![entry_node(&e0, "", vec![rlink(0), rlink(1)])];
    let replies = vec![
        reply_node(
            "[Board Charter Shuttle] Transfer to Module 074 Vehicle Yard & Upgrade Bay",
            S_ACT_ENTER_YARD,
            vec![],
        ),
        reply_node("[Step away from Charter Terminal]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Chief Orbital Mechanic & Used-Ship Dealer **Daro Talin** (`pr_m074_mech`) inside Module 074.
/// Rule 12 + Rule 13 compliant: slick used-car-salesman voice, 1 dedicated chunk per vehicle,
/// Bao-Dur Influence + banter on Repair/INT checks, 3 tiered Persuade haggle checks, and grounded
/// Kreia commentary when Kreia is in the active party.
pub fn build_mechanic_dlg(runner: &Runner, st: &CitadelOrbitalState) -> Dlg {
    let prosp_pitch = match st.prosperity {
        0..=39 => "Bays are half-empty, which means I'm practically giving hulls away today.",
        40..=69 => "Freight traffic's finally moving again, so fresh Corellian parts are hitting my racks every week.",
        _ => "Docking boards are packed solid and parts are flying off my floor -- grab a ship before the prices climb.",
    };
    let e0 = format!(
        "Hold up -- don't walk past the apron without looking! Daro Talin, Module 074 Vehicle Yard. {prosp_pitch}"
    );

    let rep_cost = TradeSponsor::tier_cost(st.republic_invest_tier);
    let exc_cost = TradeSponsor::tier_cost(st.exchange_invest_tier);
    let market_brief = citadel_orbital::trade_cycle_pressure_brief(
        st.prosperity,
        st.republic_invest_tier,
        st.exchange_invest_tier,
    );
    let e11_rep_brief = format!(
        "Two ways to put credits behind Module 074. Back Republic Trade Concourse charters for honest freight lanes and TSF fuel -- slow returns, clean books (tier {}/3{}).",
        st.republic_invest_tier,
        rep_cost.map_or(" -- MAX".to_string(), |c| format!(", next {c} cr")),
    );
    let e12_exc_brief = format!(
        "Or wire Exchange Shadow Logistics off the public ledger. Parts flood my slips overnight and yard discounts jump fast, though Grenn won't like it (tier {}/3{}).",
        st.exchange_invest_tier,
        exc_cost.map_or(" -- MAX".to_string(), |c| format!(", next {c} cr")),
    );
    let e16_int_brief = format!(
        "Heh -- alright, you've watched a frontier boom go bust before. {market_brief}"
    );

    let main_links = vec![
        rlink(0),
        clink(1, S_CHK_TECH_OK),
        clink(12, S_CHK_HAG_1),
        clink(13, S_CHK_HAG_2),
        clink(14, S_CHK_HAG_3),
        rlink(2),
        clink(6, S_CHK_DARO_WIS),
        clink(7, S_CHK_DARO_INT),
        rlink(3),
    ];
    let post_pitch_links = vec![
        clink(12, S_CHK_HAG_1),
        clink(13, S_CHK_HAG_2),
        clink(14, S_CHK_HAG_3),
        clink(1, S_CHK_TECH_OK),
        rlink(2),
        clink(6, S_CHK_DARO_WIS),
        clink(7, S_CHK_DARO_INT),
        rlink(3),
    ];

    let entries = vec![
        // E0: Slick used-ship salesman greeting
        entry_node(&e0, S_ACT_MECH_MET, main_links.clone()),
        // E1..E5: Rule 13 -- ONE dedicated 1-2 sentence chunk per vehicle on the apron!
        entry_node(
            "First up, Pad 1: Czerka TS-40 utility shuttle. Don't mind the plasma scorch on the port wing -- that's factory character, and it's the cheapest ride into orbit.",
            S_ACT_CAT_READ,
            vec![rlink(8), rlink(15)],
        ),
        entry_node(
            "Next over, Pad 3: Corellian CX-9 interceptor. Exposed ion manifolds, zero comfort, pure speed -- one careful owner, only ever flew it fast from customs.",
            "",
            vec![rlink(9), rlink(15)],
        ),
        entry_node(
            "Pad 4 is the TSF Aegis-IV patrol cutter. Heavy plating and clean transponder codes, though Grenn's desk won't sign the release unless TSF trusts you.",
            "",
            vec![rlink(10), rlink(15)],
        ),
        entry_node(
            "Keep your voice down by Pad 2 -- Exchange Viper-K skiff. Baffled engines, off-ledger title, strictly for buyers with Exchange or Hutt pull.",
            "",
            vec![rlink(11), rlink(15)],
        ),
        entry_node(
            "Last one on Pad 5: Ithorian Verdant-7 cruiser. Shields thick enough to nap through a firefight, if the Ithorians like you enough to clear the voucher.",
            "",
            vec![rlink(16)],
        ),
        // E6: Grounded Kreia commentary (speaker="kreia", gated via R16 -> S_CHK_KREIA_IN)
        entry_node_speaker(
            b"kreia",
            "He paints over rust and calls it history. Let him talk -- men who love their own bargain always miss what they give away.",
            "",
            vec![rlink(17)],
        ),
        // E7: Daro snapping back at Kreia
        entry_node(
            "Hey, lady, my welds hold vacuum! Don't listen to your friend -- she clearly hasn't flown anything built in this century.",
            "",
            post_pitch_links.clone(),
        ),
        // E8: Repair / INT 15 check -- Daro caught red-handed (commit lives on R1!)
        entry_node(
            "Whoa, keep your voice down! Yeah, I pulled the CX-9's cowling off to bleed waste heat into vacuum -- not for 'Corellian racing aero.'",
            "",
            vec![rlink(18)],
        ),
        // E9: Bao-Dur interjection (speaker="baodur", gated via R18 -> S_CHK_BAODUR_IN)
        entry_node_speaker(
            b"baodur",
            "Good eye, General. Running those titanium shunts bare keeps the bulkhead from cooking, even if he tried selling missing armor as an upgrade.",
            "",
            vec![rlink(19)],
        ),
        // E10: Daro logging Republic engineering endorsement
        entry_node(
            "Tough crowd. Fine -- I'll log a clean Republic engineering endorsement on your yard docket so nobody tries padding your repair bill.",
            "",
            main_links.clone(),
        ),
        // E11 & E12: Trade Hub sponsorship split into 2 clean chunks
        entry_node(&e11_rep_brief, "", vec![rlink(20)]),
        entry_node(
            &e12_exc_brief,
            S_ACT_MECH_SPN,
            vec![
                clink(4, S_CHK_INV_REP),
                clink(5, S_CHK_INV_EXC),
                clink(6, S_CHK_DARO_WIS),
                clink(7, S_CHK_DARO_INT),
                rlink(3),
            ],
        ),
        // E13: Republic investment confirmed
        entry_node(
            "Republic Trade Concourse charter signed and routed to Dock 126. More honest freighters, steady stability, and better yard discounts.",
            S_ACT_INV_REP,
            vec![clink(6, S_CHK_DARO_WIS), clink(7, S_CHK_DARO_INT), rlink(3)],
        ),
        // E14: Exchange investment confirmed
        entry_node(
            "Exchange shadow brokerage wired cleanly -- no names on the public ledger. Parts volume through Module 074 just spiked.",
            S_ACT_INV_EXC,
            vec![clink(6, S_CHK_DARO_WIS), clink(7, S_CHK_DARO_INT), rlink(3)],
        ),
        // E15: [Wisdom 14] grounded response (commit on R6!)
        entry_node(
            "Alright, you read a lot better than customs does. Nine out of ten buyers scrape together four thousand credits asking for top boost speed, not cargo room -- nobody here trusts Citadel's walls to hold.",
            "",
            vec![clink(7, S_CHK_DARO_INT), rlink(2), rlink(3)],
        ),
        // E16: [Intelligence 15] beat 1 (contains live `market_brief` telemetry; commit on R7!)
        entry_node(&e16_int_brief, "", vec![rlink(21)]),
        // E17: Daro non-Kreia pitch wrap
        entry_node(
            "Sales terminal's right behind me when you're ready to sign -- or try talking me down if you think you've got the nerve.",
            "",
            post_pitch_links.clone(),
        ),
        // E18: [Intelligence 15] beat 2
        entry_node(
            "That's why I hold spare ion seals in hard credits instead of Republic bonds. Fleets come and go; a solid drive is what gets you out alive.",
            "",
            vec![clink(6, S_CHK_DARO_WIS), rlink(2), rlink(3)],
        ),
        // E19: [Persuade 6] Haggle Tier 1 -> 5% off (commit on R12!)
        entry_node(
            "Hey, I paid good credits for a buffer pad! Alright, alright -- five percent off the whole lot, just don't tell the dockmaster.",
            "",
            post_pitch_links.clone(),
        ),
        // E20: [Persuade 10] Haggle Tier 2 -> 10% off (commit on R13!)
        entry_node(
            "You're killing my margins here, pal. Ten percent off hulls and bay upgrades -- and I'm throwing in a fresh sealant wipe for free.",
            "",
            post_pitch_links.clone(),
        ),
        // E21: [Persuade 14] Haggle Tier 3 -> 15% off (commit on R14!)
        entry_node(
            "Heh... you've got nerve. Fifteen percent off across the board, rock bottom -- squeeze another credit and I'm bolting the clamps back shut.",
            "",
            post_pitch_links,
        ),
    ];

    let _ = runner;
    let rep_reply = match rep_cost {
        Some(c) => format!(
            "[Invest {c} cr -- Republic Trade Concourse] Fund legitimate freight & orbital stability"
        ),
        None => "[Republic Trade Concourse -- Max Tier]".to_string(),
    };
    let exc_reply = match exc_cost {
        Some(c) => format!(
            "[Invest {c} cr -- Exchange Shadow Logistics] Fund black-market orbital trade surge"
        ),
        None => "[Exchange Shadow Logistics -- Max Tier]".to_string(),
    };

    let replies = vec![
        // R0..R7: Preserved core reply indices for clean test & dialogue parity
        reply_node("Walk me through the five orbital craft parked on your apron.", "", vec![rlink(1)]),
        reply_node(
            "[Intelligence 15 / Repair 10] You left the CX-9's twin ion manifolds bare to dump heat to vacuum -- stop selling missing cowling as racing trim.",
            S_ACT_MECH_TECH,
            vec![rlink(8)],
        ),
        reply_node("Tell me about investing in Citadel Station's trade hub.", "", vec![rlink(11)]),
        reply_node("I'll check the apron and the Sales Terminal.", "", vec![]),
        reply_node(&rep_reply, "", vec![rlink(13)]),
        reply_node(&exc_reply, "", vec![rlink(14)]),
        reply_node(
            "[Wisdom 14] Your buyers aren't shopping for cargo space. They're buying thruster burn and ECM because they expect Citadel to get hit again.",
            S_ACT_DARO_WIS,
            vec![rlink(15)],
        ),
        reply_node(
            "[Intelligence 15] Postwar stations always boom on subsidies or syndicate credit, then crash the second the next war pulls funding back to the Core.",
            S_ACT_DARO_INT,
            vec![rlink(16)],
        ),
        // R8..R11: Step-by-step ship tour replies (1 ship per chunk!)
        reply_node("What's next on the apron?", "", vec![rlink(2)]),
        reply_node("Keep going -- what about the patrol cutter?", "", vec![rlink(3)]),
        reply_node("And the matte-black skiff?", "", vec![rlink(4)]),
        reply_node("What's the last hull on Pad 5?", "", vec![rlink(5)]),
        // R12..R14: Tiered Persuade haggle checks (5% / 10% / 15% real credit discount!)
        reply_node(
            "[Persuade 6] Those 'character marks' on the TS-40 are plasma burns from a bad dock clamp. Knock five percent off your sticker price.",
            S_ACT_HAG_1,
            vec![rlink(19)],
        ),
        reply_node(
            "[Persuade 10] Half your pads have dust on the skids, Daro. You need credits moving more than I need a shuttle -- make it ten percent.",
            S_ACT_HAG_2,
            vec![rlink(20)],
        ),
        reply_node(
            "[Persuade 14] Cut me a fifteen percent broker's rate and I'll make sure half the freight crews on Dock 126 hear whose drives actually pass inspection.",
            S_ACT_HAG_3,
            vec![rlink(21)],
        ),
        // R15: Skip remaining ship tour
        reply_node("I get the idea. Let's talk business.", "", vec![rlink(17)]),
        // R16..R21: Auto-continue connectors for Kreia, Bao-Dur, and chunked beats
        auto_reply(vec![clink(6, S_CHK_KREIA_IN), rlink(17)]),
        auto_reply(vec![rlink(7)]),
        auto_reply(vec![clink(9, S_CHK_BAODUR_IN), rlink(10)]),
        auto_reply(vec![rlink(10)]),
        auto_reply(vec![rlink(12)]),
        auto_reply(vec![rlink(18)]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Interactive Module 074 Vehicle Yard Sales & Upgrade Terminal (`pr_m074_term`).
pub fn build_yard_terminal_dlg(runner: &Runner, st: &CitadelOrbitalState, gold: u32) -> Dlg {
    let prosp_disc = st.prosperity_tier().yard_discount_pct();
    let haggle_disc = daro_haggle_discount_pct(runner);
    let e0 = format!(
        "[MODULE 074 VEHICLE SALES & UPGRADE TERMINAL] Credits: {gold} cr | Active Craft: {} | Prosperity: {}% ({}, {prosp_disc}% off) | Haggle Discount: {haggle_disc}%. Upgrades: ENG {}/3 | WPN {}/3 | SHD {}/3 | ECM {}/3.",
        st.active_vehicle.spec().name,
        st.prosperity,
        st.prosperity_tier().label(),
        st.upgrades.engine_tier,
        st.upgrades.weapon_tier,
        st.upgrades.shield_tier,
        st.upgrades.ecm_tier,
    );

    let price_line = |v: OrbitalVehicleId| -> String {
        let price = effective_shop_vehicle_price(runner, v);
        let loy = faction_loyalty_discount_pct(runner, v);
        if loy > 0 {
            format!("{price} cr (incl. {loy}% faction loyalty)")
        } else {
            format!("{price} cr")
        }
    };

    let catalog_summary = format!(
        "[SHOWROOM CATALOG] 1) Czerka TS-40: {} | 2) Corellian CX-9: {} | 3) TSF Aegis-IV (TSF standing): {} | 4) Exchange Viper-K (Exchange/Hutt standing): {} | 5) Ithorian Verdant-7 (Ithorian standing): {}. Faction-specialized hulls unlock at Trusted standing (or Favored for TSF once the Entertainment 081 TSF Hangar is open).",
        price_line(OrbitalVehicleId::CzerkaTs40),
        price_line(OrbitalVehicleId::CorellianCx9),
        price_line(OrbitalVehicleId::TsfAegisIv),
        price_line(OrbitalVehicleId::ExchangeViperK),
        price_line(OrbitalVehicleId::IthorianVerdant7),
    );

    let entries = vec![
        // E0: Main terminal menu
        entry_node(
            &e0,
            "",
            vec![
                rlink(0), // Inspect full catalog & standing requirements
                rlink(1), // Buy or Switch Personal Orbital Craft
                clink(2, S_CHK_HAS_CRAFT), // Install Subsystem Upgrades
                rlink(3), // Log out
            ],
        ),
        // E1: Full catalog & faction standing readout
        entry_node(&catalog_summary, S_ACT_CAT_READ, vec![rlink(1), rlink(3)]),
        // E2: Vehicle Purchase & Active Craft Selection Menu
        entry_node(
            "[PERSONAL ORBITAL CRAFT REQUISITION] Select an unlocked craft to purchase, or switch your active orbital hull among craft you already own:",
            "",
            vec![
                clink(4, S_CHK_BUY_TS40),
                clink(5, S_CHK_OWN_TS40),
                clink(6, S_CHK_BUY_CX9),
                clink(7, S_CHK_OWN_CX9),
                clink(8, S_CHK_BUY_AEG),
                clink(9, S_CHK_OWN_AEG),
                clink(10, S_CHK_BUY_VIP),
                clink(11, S_CHK_OWN_VIP),
                clink(12, S_CHK_BUY_VRD),
                clink(13, S_CHK_OWN_VRD),
                rlink(3),
            ],
        ),
        // E3: Subsystem Upgrade Bay Menu
        entry_node(
            "[ORBITAL SUBSYSTEM UPGRADE BAY] Installed tiers carry across all personal orbital hulls docked in your Module 074 bay:",
            "",
            vec![
                clink(14, S_CHK_UP_ENG),
                clink(15, S_CHK_UP_WPN),
                clink(16, S_CHK_UP_SHD),
                clink(17, S_CHK_UP_ECM),
                rlink(3),
            ],
        ),
        // E4..E13: Purchase & Select confirmations
        entry_node("[PURCHASE COMPLETE] Czerka TS-40 Utility Orbital Shuttle registered to your transponder and set as active craft. Orbital launch unlocked at all Citadel Rapid Transit kiosks.", S_ACT_BUY_TS40, vec![rlink(3)]),
        entry_node("[HULL SELECTED] Czerka TS-40 Utility Orbital Shuttle staged on the launch apron.", S_ACT_SEL_TS40, vec![rlink(3)]),
        entry_node("[PURCHASE COMPLETE] Corellian CX-9 High-Thrust Interceptor registered to your transponder and set as active craft. Exposed twin ion manifolds primed for orbital burn.", S_ACT_BUY_CX9, vec![rlink(3)]),
        entry_node("[HULL SELECTED] Corellian CX-9 High-Thrust Interceptor staged on the launch apron.", S_ACT_SEL_CX9, vec![rlink(3)]),
        entry_node("[PURCHASE COMPLETE] TSF Aegis-IV Patrol Cutter requisitioned under your TSF credentials and set as active craft.", S_ACT_BUY_AEG, vec![rlink(3)]),
        entry_node("[HULL SELECTED] TSF Aegis-IV Patrol Cutter staged on the launch apron.", S_ACT_SEL_AEG, vec![rlink(3)]),
        entry_node("[PURCHASE COMPLETE] Exchange Viper-K Smuggler Skiff transferred off-ledger and set as active craft. Stealth exhaust baffles calibrated.", S_ACT_BUY_VIP, vec![rlink(3)]),
        entry_node("[HULL SELECTED] Exchange Viper-K Smuggler Skiff staged on the launch apron.", S_ACT_SEL_VIP, vec![rlink(3)]),
        entry_node("[PURCHASE COMPLETE] Ithorian Verdant-7 Atmospheric Cruiser commissioned to your flight ID and set as active craft.", S_ACT_BUY_VRD, vec![rlink(3)]),
        entry_node("[HULL SELECTED] Ithorian Verdant-7 Atmospheric Cruiser staged on the launch apron.", S_ACT_SEL_VRD, vec![rlink(3)]),
        // E14..E17: Upgrade confirmations
        entry_node("[UPGRADE INSTALLED] Ion Manifolds & Afterburner upgraded. Sublight cruise, boost velocity, and turn authority increased.", S_ACT_UP_ENG, vec![rlink(3)]),
        entry_node("[UPGRADE INSTALLED] Blaster & Ion Capacitors upgraded. Primary cannon output and ion disable potency increased.", S_ACT_UP_WPN, vec![rlink(3)]),
        entry_node("[UPGRADE INSTALLED] Deflector Shields & Hull Plating upgraded. Hull integrity and shield regeneration increased.", S_ACT_UP_SHD, vec![rlink(3)]),
        entry_node("[UPGRADE INSTALLED] ECM Sensor Baffles & Docking Avionics upgraded. Sensor signature reduced and docking clamp lock widened.", S_ACT_UP_ECM, vec![rlink(3)]),
    ];

    let up_label = |slot: VehicleUpgradeSlot| -> String {
        match next_yard_upgrade_cost(runner, slot) {
            Some((tier, cost)) => format!("[Upgrade {} -> Tier {tier}] ({cost} cr)", slot.label()),
            None => format!("[{} -- MAX TIER]", slot.label()),
        }
    };

    let replies = vec![
        reply_node("[Inspect Showroom Catalog & Faction Requirements]", "", vec![rlink(1)]),
        reply_node("[Buy or Switch Personal Orbital Craft]", "", vec![rlink(2)]),
        reply_node("[Upgrade Vehicle Subsystems (ENG / WPN / SHD / ECM)]", "", vec![rlink(3)]),
        reply_node("[Log out of Vehicle Yard Terminal]", "", vec![]),
        reply_node(&format!("[Buy Czerka TS-40 Utility Shuttle] ({})", price_line(OrbitalVehicleId::CzerkaTs40)), "", vec![rlink(4)]),
        reply_node("[Set Active Craft: Czerka TS-40 Utility Shuttle]", "", vec![rlink(5)]),
        reply_node(&format!("[Buy Corellian CX-9 Interceptor] ({})", price_line(OrbitalVehicleId::CorellianCx9)), "", vec![rlink(6)]),
        reply_node("[Set Active Craft: Corellian CX-9 Interceptor]", "", vec![rlink(7)]),
        reply_node(&format!("[Buy TSF Aegis-IV Patrol Cutter] ({})", price_line(OrbitalVehicleId::TsfAegisIv)), "", vec![rlink(8)]),
        reply_node("[Set Active Craft: TSF Aegis-IV Patrol Cutter]", "", vec![rlink(9)]),
        reply_node(&format!("[Buy Exchange Viper-K Smuggler Skiff] ({})", price_line(OrbitalVehicleId::ExchangeViperK)), "", vec![rlink(10)]),
        reply_node("[Set Active Craft: Exchange Viper-K Smuggler Skiff]", "", vec![rlink(11)]),
        reply_node(&format!("[Buy Ithorian Verdant-7 Atmospheric Cruiser] ({})", price_line(OrbitalVehicleId::IthorianVerdant7)), "", vec![rlink(12)]),
        reply_node("[Set Active Craft: Ithorian Verdant-7 Atmospheric Cruiser]", "", vec![rlink(13)]),
        reply_node(&up_label(VehicleUpgradeSlot::Engine), "", vec![rlink(14)]),
        reply_node(&up_label(VehicleUpgradeSlot::Weapon), "", vec![rlink(15)]),
        reply_node(&up_label(VehicleUpgradeSlot::Shield), "", vec![rlink(16)]),
        reply_node(&up_label(VehicleUpgradeSlot::Ecm), "", vec![rlink(17)]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Module 074 Orbital Launch Pad Control (`pr_m074_launch`).
pub fn build_yard_launch_dlg(st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "[MODULE 074 ORBITAL LAUNCH PAD] Active Craft: {}. Apron containment shield nominal. Orbital corridors to Docking 126, Entertainment 081, Residential 082, and the outer Citadel modules are clear.",
        st.active_vehicle.spec().name
    );
    let e_no_craft = "[MODULE 074 ORBITAL LAUNCH PAD -- NO PERSONAL CRAFT REGISTERED] Purchase a personal orbital craft at the Sales Terminal behind you to unlock free-flight launch out of Module 074.";
    let entries = vec![
        entry_node(&e0, "", vec![rlink(0), rlink(1), rlink(2)]),
        entry_node(e_no_craft, "", vec![rlink(2)]),
        entry_node(
            "[LAUNCH QUEUED -- CITADEL ORBITAL GRID] Outer Trade Concourse launch clamps released. Entering free-roam orbital flight.",
            S_ACT_YARD_LAUNCH,
            vec![],
        ),
        entry_node(
            "[TEST FLIGHT QUEUED] Shakedown flight corridor reserved around Module 074. Cleared for thrust calibration.",
            S_ACT_YARD_TEST,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Launch Personal Craft] Enter Citadel Local Orbital Grid (Free Roam)", "", vec![rlink(2)]),
        reply_node("[Launch Shakedown Test Flight] Calibrate maneuvering thrusters outside Module 074", "", vec![rlink(3)]),
        reply_node("[Step back from Launch Control]", "", vec![]),
    ];
    wrap_dlg(
        vec![clink(0, S_CHK_HAS_CRAFT), clink(1, S_CHK_NO_CRAFT)],
        entries,
        replies,
    )
}

// =================================================================================================
// Unit Tests (Incl. Live Retail `200_info_term.dlg` Patching & Live `201tel`/`202tel` `.wok`!)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, gold: u32, int_score: u8, repair_rank: u8) -> Runner {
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
        pc.stats.good_evil = 50;
        // GFF ability order: [STR(0), DEX(1), INT(2), WIS(3), CON(4), CHA(5)]
        pc.stats.abilities = [12, 12, int_score, 12, 12, 12];
        pc.stats.rules.skill_ranks = vec![0, 0, 0, 0, 0, repair_rank as i8, 0, 0];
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

    fn retail_game_dir() -> Option<PathBuf> {
        let env_dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from);
        [
            env_dir,
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists())
    }

    fn assert_dlg_pure_ascii_and_diegetic(name: &str, dlg: &Dlg) {
        assert!(name.len() <= 16 && name.is_ascii() && name == name.to_ascii_lowercase());
        assert!(dlg.ok && dlg.stage == Stage::Done);
        assert!(!dlg.starting.is_empty(), "{name}: missing starting links");
        for l in &dlg.starting {
            assert!((l.index as usize) < dlg.entries.len(), "{name}: broken start link");
        }
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.sound, [0; 16], "Rule 10 violation: {name} E{i} has non-empty sound");
            assert_eq!(e.no_vo, 1, "Rule 10 violation: {name} E{i} must set no_vo=1");
            assert_eq!(e.sound_exists, 0);
            if let Some(loc) = &e.text {
                for (_, bytes) in &loc.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{name} E{i} non-ASCII: {s}");
                    for leak in ["201tel", "202tel", "203tel", "204tel", "PR_CIT_", "PR_REP_"] {
                        assert!(!s.contains(leak), "{name} E{i} leaked dev ID {leak}: {s}");
                    }
                }
            }
            for l in &e.links {
                assert!((l.index as usize) < dlg.replies.len(), "{name} E{i} broken reply link");
            }
        }
        for (i, r) in dlg.replies.iter().enumerate() {
            assert_eq!(r.sound, [0; 16], "Rule 10 violation: {name} R{i} has non-empty sound");
            assert_eq!(r.no_vo, 1);
            assert_eq!(r.sound_exists, 0);
            if let Some(loc) = &r.text {
                for (_, bytes) in &loc.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{name} R{i} non-ASCII: {s}");
                    for leak in ["201tel", "202tel", "203tel", "204tel", "PR_CIT_", "PR_REP_"] {
                        assert!(!s.contains(leak), "{name} R{i} leaked dev ID {leak}: {s}");
                    }
                }
            }
            for l in &r.links {
                assert!((l.index as usize) < dlg.entries.len(), "{name} R{i} broken entry link");
            }
        }
    }

    #[test]
    fn globals_resrefs_dialogues_and_lights_meet_all_invariants() {
        let mut r = make_runner("201tel", 20_000, 16, 12);
        ensure_module_hooks(&mut r);
        let st = read_orbital_state(&r);
        assert_dlg_pure_ascii_and_diegetic(DLG_YARD_SHUTTLE, &build_yard_shuttle_dlg(false, &st));
        assert_dlg_pure_ascii_and_diegetic(DLG_YARD_SHUTTLE, &build_yard_shuttle_dlg(true, &st));
        assert_dlg_pure_ascii_and_diegetic(DLG_YARD_MECHANIC, &build_mechanic_dlg(&r, &st));
        assert_dlg_pure_ascii_and_diegetic(DLG_YARD_TERMINAL, &build_yard_terminal_dlg(&r, &st, 20_000));
        assert_dlg_pure_ascii_and_diegetic(DLG_YARD_LAUNCH, &build_yard_launch_dlg(&st));
        // Rule 10 VO acting notes hygiene for Daro (non-canonical), Bao-Dur & Kreia (no-clone).
        assert_eq!(DARO_VO_ACTING_NOTES.len(), 16);
        let mut seen_vo = std::collections::HashSet::new();
        for note in DARO_VO_ACTING_NOTES {
            assert!(seen_vo.insert(note.proposed_vo_resref));
            assert!(note.proposed_vo_resref.len() <= 16 && note.proposed_vo_resref.is_ascii());
            assert!(note.acting_direction.len() >= 40 && note.acting_direction.is_ascii());
            if matches!(note.speaker_name, "Kreia" | "Bao-Dur") {
                assert!(note.canonical_no_clone);
            } else {
                assert!(!note.canonical_no_clone);
            }
        }
        assert!(!module_lights("201tel").is_empty());
        assert!(!module_lights("202tel").is_empty());
        assert!(module_lights("003ebo").is_empty());

        for tag in [
            TAG_YARD_SHELL,
            TAG_YARD_PORT_201,
            TAG_YARD_PORT_202,
            TAG_YARD_EXIT,
            TAG_YARD_MECHANIC,
            TAG_YARD_TERM,
            TAG_YARD_LAUNCH,
            TAG_DISP_TS40,
            TAG_DISP_CX9,
            TAG_DISP_AEGIS4,
            TAG_DISP_VIPERK,
            TAG_DISP_VERDANT7,
        ] {
            let s = std::str::from_utf8(tag).unwrap();
            assert!(s.len() <= 16 && s.is_ascii() && s == s.to_ascii_lowercase());
        }
    }

    #[test]
    fn all_five_vehicles_faction_discounts_gates_upgrades_and_investments_work_cleanly() {
        let mut r = make_runner("201tel", 30_000, 12, 4);
        ensure_globals(&mut r);

        // 1. Specialized faction hulls MUST reject purchase before meeting standing gate!
        assert!(matches!(
            purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::TsfAegisIv),
            Err(CitadelPurchaseError::StandingRequired { .. })
        ));
        assert!(matches!(
            purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::ExchangeViperK),
            Err(CitadelPurchaseError::StandingRequired { .. })
        ));
        assert!(matches!(
            purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::IthorianVerdant7),
            Err(CitadelPurchaseError::StandingRequired { .. })
        ));
        // Upgrades MUST reject before owning any personal craft!
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_HAS_CRAFT, 0),
            Some(Some(0))
        );
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_UP_ENG, 0),
            Some(Some(0))
        );

        // 2. Buy starter TS-40 & Corellian CX-9 with real credit deduction + Republic Revered 10% loyalty!
        let _ = faction_bridge::set_rep(&mut r, FactionId::Republic, 55); // Revered -> 10% loyalty on CX-9!
        assert_eq!(faction_loyalty_discount_pct(&r, OrbitalVehicleId::CorellianCx9), 10);
        let gold0 = pc_credits(&r);
        let expected_ts40 = effective_shop_vehicle_price(&r, OrbitalVehicleId::CzerkaTs40);
        assert_eq!(
            purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::CzerkaTs40),
            Ok(expected_ts40)
        );
        assert_eq!(pc_credits(&r), gold0 - expected_ts40);
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_HAS_CRAFT, 0),
            Some(Some(1))
        );
        // Double purchase prevented!
        assert_eq!(
            purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::CzerkaTs40),
            Err(CitadelPurchaseError::AlreadyOwned)
        );

        let cx9_discounted = effective_shop_vehicle_price(&r, OrbitalVehicleId::CorellianCx9);
        assert!(cx9_discounted < OrbitalVehicleId::CorellianCx9.spec().price_credits);
        assert_eq!(
            purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::CorellianCx9),
            Ok(cx9_discounted)
        );
        assert_eq!(read_orbital_state(&r).active_vehicle, OrbitalVehicleId::CorellianCx9);

        // 3. Raise faction standings via `faction_bridge` signed-i8 API -> unlock Aegis-IV, Viper-K, Verdant-7!
        let _ = faction_bridge::set_rep(&mut r, FactionId::Tsf, 30);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Exchange, 30);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Ithorians, 30);
        assert!(purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::TsfAegisIv).is_ok());
        assert!(purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::ExchangeViperK).is_ok());
        assert!(purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::IthorianVerdant7).is_ok());

        // Switch active craft back to Corellian CX-9 via dialogue script
        run_custom_dialogue_script(&mut r, S_ACT_SEL_CX9, 0);
        assert_eq!(read_orbital_state(&r).active_vehicle, OrbitalVehicleId::CorellianCx9);

        // 4. Upgrade all 4 tracks (PR_CIT_V_ENG / WPN / SHD / ECM) & verify real credit spend!
        let gold_before_up = pc_credits(&r);
        for scr in [S_ACT_UP_ENG, S_ACT_UP_WPN, S_ACT_UP_SHD, S_ACT_UP_ECM] {
            run_custom_dialogue_script(&mut r, scr, 0);
        }
        assert!(pc_credits(&r) < gold_before_up);
        let st_up = read_orbital_state(&r);
        assert_eq!(st_up.upgrades.engine_tier, 1);
        assert_eq!(st_up.upgrades.weapon_tier, 1);
        assert_eq!(st_up.upgrades.shield_tier, 1);
        assert_eq!(st_up.upgrades.ecm_tier, 1);

        // 5. Invest in Republic Trade Concourse -> prosperity grows & yard discount rises!
        let prosp0 = st_up.prosperity;
        run_custom_dialogue_script(&mut r, S_ACT_INV_REP, 0);
        assert!(read_orbital_state(&r).prosperity > prosp0);
    }

    #[test]
    fn mechanic_tech_check_respects_gff_int_vs_wis_and_launch_queue_roundtrips() {
        // High WIS (20 at GFF index 3) + low INT (10 at GFF index 2) + low Repair MUST FAIL!
        let mut r_wis = make_runner("201tel", 5000, 10, 4);
        let pc_w = exile_pc(&r_wis).unwrap();
        if let Some(Thing::Creature(c)) = r_wis.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_w)) {
            c.data.stats.abilities = [12, 12, 10, 20, 12, 12];
            c.data.stats.rules.ability_modifiers = [1, 1, 1, 0, 5, 1];
        }
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_CHK_TECH_OK, 0), Some(Some(0)));

        // High INT (15 at GFF index 2) PASSES once and awards +150 XP & +3 Republic rep idempotently!
        let mut r_int = make_runner("201tel", 5000, 15, 2);
        faction_bridge::write_raw_u8(&mut r_int, faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_TECH_OK, 0), Some(Some(1)));
        let xp0 = r_int.creature_of(exile_pc(&r_int).unwrap()).unwrap().data.stats.experience;
        run_custom_dialogue_script(&mut r_int, S_ACT_MECH_TECH, 0);
        run_custom_dialogue_script(&mut r_int, S_ACT_MECH_TECH, 0);
        let xp1 = r_int.creature_of(exile_pc(&r_int).unwrap()).unwrap().data.stats.experience;
        assert_eq!(xp1, xp0 + 150);
        assert_eq!(faction_bridge::get_rep(&r_int, FactionId::Republic), 3);
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_TECH_OK, 0), Some(Some(0)));

        // Kiosk launch requires personal craft; once bought, queues FreeRoamFromKiosk cleanly!
        assert!(take_pending_shop_orbital_launch().is_none());
        run_custom_dialogue_script(&mut r_int, S_ACT_KIOSK_LAUNCH, 0);
        assert!(take_pending_shop_orbital_launch().is_none());
        assert!(purchase_vehicle_at_yard(&mut r_int, OrbitalVehicleId::CzerkaTs40).is_ok());
        run_custom_dialogue_script(&mut r_int, S_ACT_KIOSK_LAUNCH, 0);
        assert_eq!(
            take_pending_shop_orbital_launch(),
            Some(ShopOrbitalLaunch::FreeRoamFromKiosk)
        );
        assert_eq!(get_shop_flags(&r_int) & FLAG_KIOSK_LAUNCHED, FLAG_KIOSK_LAUNCHED);
        assert!(take_pending_shop_orbital_launch().is_none());
    }

    #[test]
    fn live_retail_200_info_term_patch_preserves_vanilla_a_tel_move_and_injects_orbital_launch() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "201tel").expect("load 201tel");
        let mut runner = Runner::new(server, defs);
        // Read raw unpatched retail `200_info_term.dlg` from `resman` to verify zero disk edits.
        let raw_bytes = runner
            .server
            .resman
            .read(RETAIL_DLG_INFO_TERM, crate::dialogue::DLG)
            .expect("read retail 200_info_term.dlg")
            .expect("200_info_term.dlg present in retail 201tel");
        let gff = tsl_world::gff::File::new(&raw_bytes).expect("gff");
        let mut no_voice = tsl_dialogue::NoAlienVoice;
        let orig = Dlg::load(&gff, &res(RETAIL_DLG_INFO_TERM), true, &mut no_voice);
        assert!(orig.ok && orig.entries.len() == 20 && orig.replies.len() == 13);

        // Live `dialogue::load` already auto-patches `200_info_term` in memory!
        let auto_loaded = crate::dialogue::load(&runner, RETAIL_DLG_INFO_TERM)
            .expect("dialogue::load auto-patches 200_info_term");
        assert_eq!(auto_loaded.entries.len(), orig.entries.len() + 3);
        assert_eq!(auto_loaded.replies.len(), orig.replies.len() + 2);

        let patched = patch_dialogue_if_needed(RETAIL_DLG_INFO_TERM, &orig)
            .expect("patch_dialogue_if_needed handles 200_info_term");
        assert!(patch_dialogue_if_needed("some_other_dlg", &orig).is_none());
        assert_eq!(patched.entries.len(), orig.entries.len() + 3);
        assert_eq!(patched.replies.len(), orig.replies.len() + 2);

        // Idempotent re-patch produces exact same entry/reply counts!
        let patched2 = patch_info_term_dlg(&patched);
        assert_eq!(patched2.entries.len(), patched.entries.len());
        assert_eq!(patched2.replies.len(), patched.replies.len());

        // Installing into live runner makes `dialogue::load("200_info_term")` return the patched tree!
        assert!(install_patched_info_term(&mut runner));
        let loaded = crate::dialogue::load(&runner, RETAIL_DLG_INFO_TERM).expect("patched load");
        assert_eq!(loaded.entries.len(), patched.entries.len());
        assert_eq!(loaded.replies.len(), patched.replies.len());

        // Verify ALL 4 vanilla `a_tel_move` entries (E15, E17, E18, E19) are 100% preserved!
        for idx in [15usize, 17, 18, 19] {
            assert_eq!(patched.entries[idx].script, orig.entries[idx].script);
            assert_eq!(patched.entries[idx].params, orig.entries[idx].params);
        }

        // Verify all 4 destination pickers (E12, E13, E14, E16) contain BOTH new links + all original links,
        // and Module 074 yard shuttle is gated on post-Polar S_CHK_YARD_OPEN!
        let r_launch = orig.replies.len() as u32;
        let r_yard = orig.replies.len() as u32 + 1;
        for idx in [12usize, 13, 14, 16] {
            let lks = &patched.entries[idx].links;
            assert!(lks.iter().any(|l| l.index == r_launch && l.active == res(S_CHK_HAS_CRAFT)));
            assert!(lks.iter().any(|l| l.index == r_yard && l.active == res(S_CHK_YARD_OPEN)));
            for orig_l in &orig.entries[idx].links {
                assert!(lks.iter().any(|l| l.index == orig_l.index));
            }
        }
        // Verify r_yard routes via S_CHK_IN_PORT_MOD (direct transfer on 201tel/202tel, nav note on 203tel/204tel)
        let yard_links = &patched.replies[r_yard as usize].links;
        assert_eq!(yard_links.len(), 2);
        assert_eq!(yard_links[0].active, res(S_CHK_IN_PORT_MOD));
        assert_eq!(yard_links[1].active, [0; 16]);

        // Verify new injected nodes are strictly pure ASCII, diegetic, and Rule 10 VO-free!
        for e in &patched.entries[orig.entries.len()..] {
            assert_eq!(e.sound, [0; 16], "Rule 10 violation: injected 200_info_term entry has VO");
            assert_eq!(e.no_vo, 1);
            let s = std::str::from_utf8(&e.text.as_ref().unwrap().strings[0].1).unwrap();
            assert!(s.is_ascii());
            assert!(!s.contains("201tel") && !s.contains("202tel") && !s.contains("PR_CIT_"));
        }
        for rp in &patched.replies[orig.replies.len()..] {
            assert_eq!(rp.sound, [0; 16], "Rule 10 violation: injected 200_info_term reply has VO");
            assert_eq!(rp.no_vo, 1);
            let s = std::str::from_utf8(&rp.text.as_ref().unwrap().strings[0].1).unwrap();
            assert!(s.is_ascii());
        }
    }

    #[test]
    fn daro_paired_wis_int_cycles_are_escape_safe_idempotent_and_non_crossover() {
        // 1. GFF INT[2] vs WIS[3] non-crossover:
        //    High INT (16) + Low WIS (10) passes INT 15 ONLY, fails WIS 14.
        let mut r_int = make_runner("201tel", 5000, 16, 4);
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_DARO_INT, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_int, S_CHK_DARO_WIS, 0), Some(Some(0)));

        //    High WIS (14) + Low INT (10) passes WIS 14 ONLY, fails INT 15.
        let mut r_wis = make_runner("201tel", 5000, 10, 4);
        let wis_pc = exile_pc(&r_wis).unwrap();
        if let Some(Thing::Creature(c)) = r_wis
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(wis_pc))
        {
            c.data.stats.abilities = [12, 12, 10, 14, 12, 12]; // INT=10, WIS=14
            c.data.stats.rules.ability_modifiers = [1, 1, 1, 0, 2, 1];
        }
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_CHK_DARO_WIS, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_wis, S_CHK_DARO_INT, 0), Some(Some(0)));

        // 2. Live Escape-safety + one-shot idempotent commit through `tsl-sim::dialogue` VM!
        let mut r = make_runner("201tel", 10_000, 16, 4);
        faction_bridge::write_raw_u8(&mut r, faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        citadel_orbital::set_u8_global(&mut r, citadel_orbital::GLOBAL_CIT_PROSP, 68);
        citadel_orbital::set_u8_global(&mut r, citadel_orbital::GLOBAL_CIT_INV_EXC, 2);
        ensure_module_hooks(&mut r);
        let pc = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc))
        {
            c.data.stats.abilities = [12, 12, 16, 15, 12, 12]; // INT=16, WIS=15
            c.data.stats.rules.ability_modifiers = [1, 1, 1, 3, 2, 1];
        }
        let daro = find_creature_by_tag(&r, TAG_YARD_MECHANIC).expect("Daro spawned");
        let xp0 = r.creature_of(pc).unwrap().data.stats.experience;
        let ge0 = r.creature_of(pc).unwrap().data.stats.good_evil;
        let rep0 = faction_bridge::get_rep(&r, FactionId::Republic);
        let tsf0 = faction_bridge::get_rep(&r, FactionId::Tsf);

        // Open Daro's dialogue and Escape immediately (reply = -1, end = 0): MUST close & grant 0 XP/rep/cycle bits!
        let mut quiet = Quiet;
        assert!(crate::dialogue::start(&mut r, &mut quiet, daro, pc, DLG_YARD_MECHANIC, 0));
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        crate::dialogue::reply_dialog(&mut r, &mut quiet, daro, crate::dialogue::PLAYER, -1, 0, 0, 0);
        crate::dialogue::update(&mut r, &mut quiet);
        assert_eq!(crate::dialogue::running(&r), None, "Escape must close Daro dialogue cleanly");
        assert_eq!(
            get_shop_flags(&r) & (FLAG_DARO_WIS_CYCLE | FLAG_DARO_INT_CYCLE),
            0,
            "Escape must not commit Daro WIS/INT Cycles bits"
        );
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0, "Escape must award 0 XP");
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Republic), rep0);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Tsf), tsf0);

        // Verify live economic-cycle telemetry is woven into Daro's E16 prose!
        let mech_dlg = r
            .server
            .dialogue
            .custom_dlgs
            .get(DLG_YARD_MECHANIC)
            .expect("Daro DLG")
            .clone();
        let e16 = std::str::from_utf8(&mech_dlg.entries[16].text.as_ref().unwrap().strings[0].1).unwrap();
        assert!(e16.contains(citadel_orbital::trade_cycle_pressure_brief(68, 0, 2)));

        // Re-open Daro's dialogue and pick R6 ([Wisdom 14]), then pick R7 ([Intelligence 15]) from E15!
        assert!(crate::dialogue::start(&mut r, &mut quiet, daro, pc, DLG_YARD_MECHANIC, 0));
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let view0 = crate::dialogue::view(&mut r).expect("Daro E0 view");
        let r6_link = view0
            .replies
            .iter()
            .find(|&&(_, reply_idx, _, live)| reply_idx == 6 && live)
            .expect("R6 [Wisdom 14] must be offered live in Daro E0")
            .0;
        crate::dialogue::reply(&mut r, &mut quiet, daro, crate::dialogue::PLAYER, r6_link);
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        assert_eq!(get_shop_flags(&r) & FLAG_DARO_WIS_CYCLE, FLAG_DARO_WIS_CYCLE);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0 + 150);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Republic), rep0 + 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.good_evil, ge0, "Daro WIS check is alignment-neutral");

        // Now pick R7 ([Intelligence 15]) offered live on Daro E15!
        let view15 = crate::dialogue::view(&mut r).expect("Daro E15 view");
        assert_eq!(view15.entry.as_ref().map(|e| e.0), Some(15));
        let r7_link = view15
            .replies
            .iter()
            .find(|&&(_, reply_idx, _, live)| reply_idx == 7 && live)
            .expect("R7 [Intelligence 15] must be offered live on Daro E15")
            .0;
        crate::dialogue::reply(&mut r, &mut quiet, daro, crate::dialogue::PLAYER, r7_link);
        crate::dialogue::advance(&mut r, &mut quiet, true, 60_000);
        let view16 = crate::dialogue::view(&mut r).expect("Daro E16 view");
        assert_eq!(view16.entry.as_ref().map(|e| e.0), Some(16));
        assert_eq!(
            get_shop_flags(&r) & (FLAG_DARO_WIS_CYCLE | FLAG_DARO_INT_CYCLE),
            FLAG_DARO_WIS_CYCLE | FLAG_DARO_INT_CYCLE
        );
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0 + 150 + 175);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Republic), rep0 + 4);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Tsf), tsf0 + 2);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.good_evil, ge0, "Daro INT check is alignment-neutral");

        // Conditionals hide once spent and action scripts stay strictly idempotent!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_DARO_WIS, daro), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_DARO_INT, daro), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_ACT_DARO_WIS, daro);
        run_custom_dialogue_script(&mut r, S_ACT_DARO_INT, daro);
        assert_eq!(r.creature_of(pc).unwrap().data.stats.experience, xp0 + 325);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Republic), rep0 + 4);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Tsf), tsf0 + 2);
    }

    #[test]
    fn post_polar_gate_baodur_influence_persuade_haggling_and_5_chunk_ship_pitch() {
        let mut r = make_runner("201tel", 20_000, 16, 10);
        // Set Persuade (skills.2da row 4) = 14 for full 3-tier haggling!
        let pc = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
            c.data.stats.rules.skill_ranks[usize::from(SKILL_PERSUADE)] = 14;
        }
        // Attach Bao-Dur and Kreia to active party + PartyTable!
        let bd_id = r.server.ids.allocate(false);
        let mut bd = tsl_world::Creature::new(bd_id);
        bd.object.tag = b"baodur".to_vec();
        bd.party_member = 1;
        bd.object.max_hp = 100;
        bd.object.current_hp = 100;
        r.server.register_creature(bd, None);
        r.server.party.creatures.push(bd_id.0);

        let kr_id = r.server.ids.allocate(false);
        let mut kr = tsl_world::Creature::new(kr_id);
        kr.object.tag = b"kreia".to_vec();
        kr.party_member = 1;
        kr.object.max_hp = 100;
        kr.object.current_hp = 100;
        r.server.register_creature(kr, None);
        r.server.party.creatures.push(kr_id.0);

        r.server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".into(),
            credits: 20_000,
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

        // 1. Entry #88 #5: Strictly locked BEFORE finishing Telos Polar Region (`262TEL_Escape_Telos == 0`)!
        assert!(!is_yard_unlocked(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_YARD_OPEN, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_ACT_ENTER_YARD, 0);
        assert_eq!(get_shop_flags(&r) & FLAG_VISITED_YARD, 0, "pre-Polar enter must refuse");
        let locked_shuttle = build_yard_shuttle_dlg(false, &read_orbital_state(&r));
        assert_eq!(locked_shuttle.replies.len(), 1, "locked shuttle only offers step-away");

        // Unlock strictly post-Polar (`262TEL_Escape_Telos = 1`)!
        faction_bridge::write_raw_u8(&mut r, "262TEL_Escape_Telos", 1);
        assert!(is_yard_unlocked(&r));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_YARD_OPEN, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_ENTER_YARD, 0);
        assert_eq!(get_shop_flags(&r) & FLAG_VISITED_YARD, FLAG_VISITED_YARD);

        // 2. Bao-Dur Influence Gain on Repair/INT check (+8) & INT 15 check (+4)!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_BAODUR_IN, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_KREIA_IN, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_MECH_TECH, 0);
        assert_eq!(
            r.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize],
            58,
            "Bao-Dur must gain +8 Influence when Exile passes Daro Repair/INT check"
        );
        run_custom_dialogue_script(&mut r, S_ACT_DARO_INT, 0);
        assert_eq!(
            r.server.party.table.as_ref().unwrap().influence[NPC_BAODUR as usize],
            62,
            "Bao-Dur must gain +4 Influence when Exile passes Daro INT 15 hardware/economy check"
        );

        // 3. 3-Tier Persuade Haggling lowers real vehicle & upgrade prices (5% -> 10% -> 15%)!
        let p0 = effective_shop_vehicle_price(&r, OrbitalVehicleId::CorellianCx9);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_HAG_1, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_HAG_2, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_ACT_HAG_1, 0);
        let p1 = effective_shop_vehicle_price(&r, OrbitalVehicleId::CorellianCx9);
        assert!(p1 < p0 && daro_haggle_discount_pct(&r) == 5);

        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_HAG_2, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_HAG_2, 0);
        let p2 = effective_shop_vehicle_price(&r, OrbitalVehicleId::CorellianCx9);
        assert!(p2 < p1 && daro_haggle_discount_pct(&r) == 10);

        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_HAG_3, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_HAG_3, 0);
        let p3 = effective_shop_vehicle_price(&r, OrbitalVehicleId::CorellianCx9);
        assert!(p3 < p2 && daro_haggle_discount_pct(&r) == 15);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_HAG_3, 0), Some(Some(0)));

        // 3b. Verify BOTH upgrade price paths stay 1:1 honest at `PR_DARO_HAGGLE == 3`:
        //     (i) Shared `next_upgrade_cost` stays strictly prosperity-only (matching
        //         `citadel_orbital::purchase_upgrade` used by all 4 off-grid bays 099/118/132/063!).
        //     (ii) Module 074 Yard `next_yard_upgrade_cost` applies the 15% haggle discount and
        //          matches terminal display == `S_CHK_UP_*` == `purchase_upgrade_at_yard` 1:1!
        assert!(purchase_vehicle_at_yard(&mut r, OrbitalVehicleId::CzerkaTs40).is_ok());
        let unhaggled_eng = VehicleUpgrades::next_tier_cost(0).unwrap();
        let prosp_disc = read_orbital_state(&r).prosperity_tier().yard_discount_pct();
        let expected_offgrid = unhaggled_eng - (unhaggled_eng * prosp_disc) / 100;
        assert_eq!(
            next_upgrade_cost(&r, VehicleUpgradeSlot::Engine),
            Some((1, expected_offgrid)),
            "shared next_upgrade_cost MUST remain strictly prosperity-only for off-grid bays"
        );
        let (next_t, haggled_eng) = next_yard_upgrade_cost(&r, VehicleUpgradeSlot::Engine).unwrap();
        assert_eq!(next_t, 1);
        assert!(
            haggled_eng < expected_offgrid,
            "15% haggle must discount Module 074 Engine tier 1 ({haggled_eng} < {expected_offgrid})"
        );
        let term = build_yard_terminal_dlg(&r, &read_orbital_state(&r), haggled_eng);
        assert!(
            term.replies.iter().any(|rep| {
                rep.text.as_ref().is_some_and(|lt| {
                    String::from_utf8_lossy(&lt.strings[0].1)
                        .contains(&format!("({haggled_eng} cr)"))
                })
            }),
            "Module 074 terminal label must advertise exact haggled cost ({haggled_eng} cr)"
        );

        // Set exact credit balance equal to haggled_eng (< expected_offgrid)!
        let cur_gold = pc_credits(&r);
        let _ = adjust_pc_credits(&mut r, (haggled_eng as i32) - (cur_gold as i32));
        assert_eq!(pc_credits(&r), haggled_eng);
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_UP_ENG, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_UP_ENG, 0);
        assert_eq!(
            read_orbital_state(&r).upgrades.engine_tier,
            1,
            "S_ACT_UP_ENG must install upgrade when pc_credits == haggled_eng < expected_offgrid"
        );
        assert_eq!(
            pc_credits(&r),
            0,
            "S_ACT_UP_ENG must charge exact haggled_eng (zero overcharge)"
        );

        // Verify off-grid `citadel_orbital::purchase_upgrade` still matches `next_upgrade_cost` 1:1
        // at `PR_DARO_HAGGLE == 3`!
        let (wpn_t, offgrid_wpn_cost) = next_upgrade_cost(&r, VehicleUpgradeSlot::Weapon).unwrap();
        assert_eq!(wpn_t, 1);
        let _ = adjust_pc_credits(&mut r, offgrid_wpn_cost as i32);
        let paid = citadel_orbital::purchase_upgrade(&mut r, VehicleUpgradeSlot::Weapon)
            .expect("off-grid bay purchase_upgrade must succeed at exact next_upgrade_cost");
        assert_eq!(paid, (1, offgrid_wpn_cost));
        assert_eq!(pc_credits(&r), 0);

        // 4. Rule 13: Verify 5 separate vehicle chunks (E1..E5) + Kreia commentary (E6) + Bao-Dur (E9)!
        let mech = build_mechanic_dlg(&r, &read_orbital_state(&r));
        for (idx, ship) in [
            (1usize, "TS-40"),
            (2, "CX-9"),
            (3, "Aegis-IV"),
            (4, "Viper-K"),
            (5, "Verdant-7"),
        ] {
            let txt = std::str::from_utf8(&mech.entries[idx].text.as_ref().unwrap().strings[0].1).unwrap();
            assert!(txt.contains(ship), "E{idx} must be dedicated chunk for {ship}");
            assert!(txt.len() <= 210, "Rule 13 chunk cap exceeded on E{idx}: {txt}");
        }
        assert_eq!(mech.entries[6].speaker, b"kreia");
        assert_eq!(mech.entries[9].speaker, b"baodur");
    }

    #[test]
    fn module_074_perimeter_edges_chained_and_unobstructed_clear_line_of_sight() {
        let mut r = make_runner("201tel", 5_000, 12, 4);
        ensure_module_hooks(&mut r);

        // 1. Verify every perimeter edge in `pr_cit_yard` chains head-to-tail (`v[i] == u[i+1]`).
        let area = r.server.area.as_ref().unwrap();
        let yard_room = area
            .walkmesh
            .rooms
            .iter()
            .find(|rm| rm.model.as_str().eq_ignore_ascii_case(ROOM_CIT_YARD))
            .expect("pr_cit_yard room present");
        let wm = yard_room.walkmesh.as_ref().expect("pr_cit_yard walkmesh");
        assert_eq!(wm.perimeters.len(), 1, "single closed perimeter loop");
        let loop_len = wm.perimeters[0] as usize;
        assert_eq!(loop_len, wm.edges.len());
        assert_eq!(loop_len, 10, "exact 10-edge perimeter around welded Zone 1 + Zone 2");
        for i in 0..loop_len {
            let e_cur = wm.edges[i].edge as usize;
            let e_nxt = wm.edges[(i + 1) % loop_len].edge as usize;
            let f_cur = wm.faces[e_cur / 3];
            let f_nxt = wm.faces[e_nxt / 3];
            let v_cur = f_cur[((e_cur % 3) + 1) % 3];
            let u_nxt = f_nxt[e_nxt % 3];
            assert_eq!(
                v_cur, u_nxt,
                "perimeter edge {i} tail {v_cur} must chain directly to next head {u_nxt}"
            );
        }

        // 2. Verify unobstructed `clear_line_of_sight` from YARD_ENTRY_POS across Zone 1 & Zone 2!
        for target in [
            YARD_MECHANIC_POS,
            YARD_TERMINAL_POS,
            YARD_LAUNCH_POS,
            [220.0, -145.0, YARD_Z],
            [220.0, -135.0, YARD_Z],
            [206.0, -128.0, YARD_Z],
            [220.0, -128.0, YARD_Z],
            [234.0, -128.0, YARD_Z],
        ] {
            let res_los = area
                .walkmesh
                .clear_line_of_sight(YARD_ENTRY_POS, target)
                .expect("walkmesh LOS check");
            assert!(
                res_los.is_ok(),
                "Entry #112 regression: Module 074 blocked between {YARD_ENTRY_POS:?} and {target:?}: {res_los:?}"
            );
        }

        // 3. Verify save-reload re-strips stale `.pwk` / `StaticBox` off `pr_m074_shell` & showcase pads!
        let shell_id = find_placeable_by_tag(&r, TAG_YARD_SHELL).expect("shell spawned");
        r.server.area.as_mut().unwrap().statics.push(tsl_walkmesh::StaticBox {
            id: shell_id,
            min: [219.0, -141.0, YARD_Z],
            max: [221.0, -139.0, YARD_Z + 2.0],
        });
        assert!(r.server.area.as_ref().unwrap().statics.iter().any(|s| s.id == shell_id));
        ensure_module_hooks(&mut r);
        assert!(
            !r.server.area.as_ref().unwrap().statics.iter().any(|s| s.id == shell_id),
            "reload ensure_module_hooks must re-strip stale StaticBox collision off pr_m074_shell"
        );
    }

    #[test]
    fn live_201tel_and_202tel_walkmesh_verifies_portals_and_module_074_yard_zero_collision() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");

        for (mod_name, port_pos, ret_pos) in [
            ("201tel", PORT_201_POS, PORT_201_RETURN),
            ("202tel", PORT_202_POS, PORT_202_RETURN),
        ] {
            let server = Server::load_module(&game, mod_name).expect("load module");
            let mut r = Runner::new(server, defs.clone());
            let spawned = ensure_module_hooks(&mut r);
            assert_eq!(spawned, 11, "{mod_name}: expected port, yard shell, exit, 2 terms, Daro, 5 showcase pads");
            assert_eq!(ensure_module_hooks(&mut r), 0, "{mod_name}: second ensure idempotent");

            let shell_id = find_placeable_by_tag(&r, TAG_YARD_SHELL).expect("pr_cit_yard room shell spawned");
            let area = r.server.area.as_ref().unwrap();
            match area.get(ObjectId(shell_id)) {
                Some(Thing::Placeable(p)) => {
                    assert_eq!(p.template, resref16(TPL_YARD_SHELL));
                    let pos = p.object.position();
                    assert!((pos[0] - YARD_CENTER[0]).abs() < 0.01);
                    assert!((pos[1] - YARD_CENTER[1]).abs() < 0.01);
                    assert!((pos[2] - YARD_CENTER[2]).abs() < 0.01);
                }
                _ => panic!("{mod_name}: TAG_YARD_SHELL must be a Placeable"),
            }
            // 1. Live retail portal & return coords walkable & flush on retail `.wok`!
            for (lbl, pt) in [("portal", port_pos), ("return", ret_pos)] {
                let probe = [pt[0], pt[1], pt[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(probe).unwrap_or(false),
                    "{mod_name} {lbl} {pt:?} must be walkable"
                );
                let (wz, _) = area.walkmesh.compute_height(probe, true, None).unwrap();
                assert!((pt[2] - wz).abs() < 0.06, "{mod_name} {lbl} Z mismatch: {pt:?} vs {wz}");
            }

            // 2. Verify Daro Talin & interactive consoles have full runtime registration!
            let mech_id = find_creature_by_tag(&r, TAG_YARD_MECHANIC).expect("Daro spawned");
            let mech = &r.creature_of(mech_id).unwrap().data;
            assert_eq!(mech.object.area, area.header.id);
            assert_eq!(mech.commandable, 1);
            assert_eq!(mech.stats.interruptable, 1);
            assert!(r.server.states.get(&mech_id).is_some_and(|s| s.spawned && s.commandable));

            // 3. Verify all Zone 1 Concourse + Zone 2 Apron points walkable inside `pr_cit_yard`!
            for pt in [
                YARD_ENTRY_POS,
                YARD_EXIT_POS,
                YARD_MECHANIC_POS,
                YARD_TERMINAL_POS,
                YARD_LAUNCH_POS,
                [220.0, -135.5, YARD_Z], // Seam crossing into Apron
                [206.0, -128.0, YARD_Z], // Viewing Pad 1
                [220.0, -128.0, YARD_Z], // Viewing Pad 3
                [234.0, -128.0, YARD_Z], // Viewing Pad 5
            ] {
                let probe = [pt[0], pt[1], pt[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(probe).unwrap_or(false),
                    "{mod_name} pr_cit_yard point {pt:?} must be walkable"
                );
                let (wz, _) = area.walkmesh.compute_height(probe, true, None).unwrap();
                assert!((wz - YARD_Z).abs() < 0.02);
            }
        }
    }
}
