//! Project Redemption -- Citadel Station Local Orbital Grid, Personal Lore-Accurate
//! Old Republic (3951 BBY) Vehicles, and Orbital Mission/Economy Simulation (`tsl-sim`).
//!
//! Models the realistic local orbital ring around Telos IV as an interactive space-urban
//! grid ("GTA-in-Orbit") that starts with canon public rapid transit between the three
//! core modules and expands into personal 6-DoF free-flight across eight distinct orbital
//! modules once the Exile acquires a personal shuttle or runabout:
//!
//! - **Canon Core Spine (Public Rapid Transit):**
//!   - Residential Module 082 (`203tel` / `204tel` + sub-areas `208tel` Bumani Exchange
//!     and `209tel` Czerka Offices): elevator descends to shuttle pad; public rapid
//!     transit connects ONLY to Entertainment Module 081.
//!   - Entertainment Module 081 (`202tel` + sub-areas `207tel` Cantina / `211tel` Swoop):
//!     central bidirectional transfer hub (`082 <-> 081 <-> 126`) and **TSF HQ Shuttle
//!     Hangar** (unlocked via `PR_TSF_HAIL_DONE` / `PR_CIT_TSF_OPEN`).
//!   - Docking Module 126 (`201tel`): main starport docks, Bay 2 Ithorian and Bay 3
//!     Czerka surface-descent shuttle pads (`201shu.dlg`), and commercial freight slips.
//! - **Five Discoverable Outer Orbital Modules (Personal Vehicle Required):**
//!   1. Module 074 -- Outer Trade Concourse & Vehicle Yard (dealer, upgrade bay, trade hub)
//!   2. Module 099 -- Undercity Salvage & Black-Market Slip (Exchange drop-off / illicit tuner)
//!   3. Module 118 -- Ithorian Atmospheric Relay Pod (Restoration Zone telemetry & research)
//!   4. Module 132 -- TSF Orbital Interdiction Checkpost (traffic-control array & refuel dock)
//!   5. Module 063 -- Czerka Bonded Cargo Vault (corporate freight & mercenary logistics)
//!
//! All `GLOBALVARS.res` identifiers are strictly `<= 21` ASCII bytes, all custom ResRefs
//! and tags are `<= 16` lowercase ASCII bytes, and faction standing reads/writes conform
//! directly to the locked cross-swarm signed-`i8` `PR_REP_*` schema (`0 = Neutral`,
//! `-100..=+100`). Zero retail files on disk are modified.

use tsl_nwscript::commands::globals;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_REPUBLIC, GLOBAL_REP_STABILITY,
};
use crate::script::Runner;

// =================================================================================================
// Persistent Global Variable Keys (Strictly <= 21 ASCII bytes for GLOBALVARS.res)
// =================================================================================================

/// Maximum safe ASCII byte length for a `GLOBALVARS.res` identifier.
pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
/// Maximum safe lowercase ASCII byte length for KOTOR II ResRefs and tags.
pub const MAX_RESREF_BYTES: usize = 16;

/// `1` once baseline Citadel orbital grid globals have been initialized.
pub const GLOBAL_CIT_INIT: &str = "PR_CIT_INIT";
/// Bitmask (`u8`, bits `0..=7`) of discovered Citadel Station orbital modules.
/// Canon modules (`082`, `081`, `126`) occupy bits `0..=2` (`0x07`).
pub const GLOBAL_CIT_MODS: &str = "PR_CIT_MODS";
/// Active orbital vehicle ID (`0` = Public Rapid Transit, `1..=5` = owned personal craft).
pub const GLOBAL_CIT_VEH: &str = "PR_CIT_VEH";
/// Bitmask (`u8`, bits `0..=4`) of purchased personal orbital vehicles.
pub const GLOBAL_CIT_VEH_OWN: &str = "PR_CIT_VEH_OWN";
/// Vehicle Ion Engine & Manifold upgrade tier (`0..=3`).
pub const GLOBAL_CIT_V_ENG: &str = "PR_CIT_V_ENG";
/// Vehicle Weapon Capacitor & Cannon upgrade tier (`0..=3`).
pub const GLOBAL_CIT_V_WPN: &str = "PR_CIT_V_WPN";
/// Vehicle Deflector Shield & Hull Armor upgrade tier (`0..=3`).
pub const GLOBAL_CIT_V_SHD: &str = "PR_CIT_V_SHD";
/// Vehicle ECM Sensor Baffle & Docking Avionics upgrade tier (`0..=3`).
pub const GLOBAL_CIT_V_ECM: &str = "PR_CIT_V_ECM";
/// Citadel Station Trade Hub Prosperity Index (`0..=100`, drives traffic density & trade hub tier).
pub const GLOBAL_CIT_PROSP: &str = "PR_CIT_PROSP";
/// Republic Trade Concourse investment tier (`0..=3`).
pub const GLOBAL_CIT_INV_REP: &str = "PR_CIT_INV_REP";
/// Exchange Shadow Logistics investment tier (`0..=3`).
pub const GLOBAL_CIT_INV_EXC: &str = "PR_CIT_INV_EXC";
/// Completed TSF Orbital Interdiction Patrol count (`u8`).
pub const GLOBAL_CIT_TSF_OPS: &str = "PR_CIT_TSF_OPS";
/// Completed Exchange Contraband Run count (`u8`).
pub const GLOBAL_CIT_EXC_OPS: &str = "PR_CIT_EXC_OPS";
/// Completed Citadel Trade Hub Escort count (`u8`).
pub const GLOBAL_CIT_ESC_OPS: &str = "PR_CIT_ESC_OPS";

// Cross-module integration globals (read/synced cleanly; owned by sibling modules)
/// Set by `@tsf-dispatch` when the post-Polar Ebon Hawk TSF stolen-vessel hail finishes.
pub const GLOBAL_TSF_HAIL_DONE: &str = "PR_TSF_HAIL_DONE";
/// Set by `@tsf-dispatch` once the `202tel` TSF HQ Back Offices & Shuttle Hangar are open.
pub const GLOBAL_CIT_TSF_OPEN: &str = "PR_CIT_TSF_OPEN";

// Locked cross-swarm signed-i8 faction globals (`0 = Neutral`, `-100..=+100`, NEVER biased-100)
pub const GLOBAL_REP_TSF: &str = "PR_REP_TSF";
pub const GLOBAL_REP_EXCH: &str = "PR_REP_EXCH";
pub const GLOBAL_REP_ITHOR: &str = "PR_REP_ITHOR";
pub const GLOBAL_REP_CZERKA: &str = "PR_REP_CZERKA";
pub const GLOBAL_REP_REPUB: &str = "PR_REP_REPUB";
pub const GLOBAL_REP_HUTTS: &str = "PR_REP_HUTTS";

/// Minimum signed-`i8` faction standing (`Trusted`, matching cross-swarm schema) required
/// to requisition faction-specialized orbital craft.
pub const FACTION_VEHICLE_UNLOCK_REP: i8 = 25;
/// Reduced TSF standing threshold when TSF HQ Hangar is already unlocked via post-Polar hail.
pub const TSF_HANGAR_UNLOCK_REP: i8 = 15;

/// Baseline Citadel Trade Hub Prosperity at game start (post-Mandalorian Wars austerity).
pub const BASELINE_PROSPERITY: u8 = 24;
/// Maximum upgrade tier for each personal vehicle subsystem (`0..=3`).
pub const MAX_UPGRADE_TIER: u8 = 3;
/// Maximum investment tier per trade sponsor (`0..=3`).
pub const MAX_INVESTMENT_TIER: u8 = 3;

/// Every global key managed or referenced by `citadel_orbital`.
pub const ALL_CITADEL_GLOBAL_KEYS: [&str; 22] = [
    GLOBAL_CIT_INIT,
    GLOBAL_CIT_MODS,
    GLOBAL_CIT_VEH,
    GLOBAL_CIT_VEH_OWN,
    GLOBAL_CIT_V_ENG,
    GLOBAL_CIT_V_WPN,
    GLOBAL_CIT_V_SHD,
    GLOBAL_CIT_V_ECM,
    GLOBAL_CIT_PROSP,
    GLOBAL_CIT_INV_REP,
    GLOBAL_CIT_INV_EXC,
    GLOBAL_CIT_TSF_OPS,
    GLOBAL_CIT_EXC_OPS,
    GLOBAL_CIT_ESC_OPS,
    GLOBAL_TSF_HAIL_DONE,
    GLOBAL_CIT_TSF_OPEN,
    GLOBAL_REP_TSF,
    GLOBAL_REP_EXCH,
    GLOBAL_REP_ITHOR,
    GLOBAL_REP_CZERKA,
    GLOBAL_REP_REPUB,
    GLOBAL_REP_HUTTS,
];

// =================================================================================================
// Custom ResRefs & Tags (Strictly <= 16 lowercase ASCII bytes)
// =================================================================================================

pub const TAG_CIT_TRANSIT_TERM: &str = "pr_cit_transit";
pub const TAG_CIT_VEHICLE_YARD: &str = "pr_cit_vehyard";
pub const TAG_CIT_TSF_LAUNCH: &str = "pr_cit_tsf_pad";
pub const DLG_CIT_TRANSIT: &str = "pr_cit_transit";
pub const DLG_CIT_VEHICLE_YARD: &str = "pr_cit_yard";

pub const RESREF_VEH_PUBLIC: &str = "pr_orb_pubshut";
pub const RESREF_VEH_TS40: &str = "pr_orb_ts40";
pub const RESREF_VEH_CX9: &str = "pr_orb_cx9";
pub const RESREF_VEH_AEGIS4: &str = "pr_orb_aegis4";
pub const RESREF_VEH_VIPERK: &str = "pr_orb_viperk";
pub const RESREF_VEH_VERDANT7: &str = "pr_orb_verd7";

pub const ALL_CITADEL_RESREFS: [&str; 11] = [
    TAG_CIT_TRANSIT_TERM,
    TAG_CIT_VEHICLE_YARD,
    TAG_CIT_TSF_LAUNCH,
    DLG_CIT_TRANSIT,
    DLG_CIT_VEHICLE_YARD,
    RESREF_VEH_PUBLIC,
    RESREF_VEH_TS40,
    RESREF_VEH_CX9,
    RESREF_VEH_AEGIS4,
    RESREF_VEH_VIPERK,
    RESREF_VEH_VERDANT7,
];

// Compile-time enforcement of GLOBALVARS.res (<= 21 ASCII) and ResRef/tag (<= 16 lowercase ASCII).
const _: () = {
    let mut i = 0;
    while i < ALL_CITADEL_GLOBAL_KEYS.len() {
        let b = ALL_CITADEL_GLOBAL_KEYS[i].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        i += 1;
    }

    let mut r = 0;
    while r < ALL_CITADEL_RESREFS.len() {
        let b = ALL_CITADEL_RESREFS[r].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_RESREF_BYTES);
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
// 0. Entry #107 Engine-Portable Pure Core (Zero KOTOR II ResRefs or `Runner` Types)
// =================================================================================================

pub mod core {
    /// Target ambient NPC traffic craft count patrolling the orbital ring by prosperity score.
    pub const fn prosperity_traffic_count(prosperity: u8) -> usize {
        match prosperity {
            0..=29 => 10,
            30..=59 => 18,
            60..=84 => 28,
            _ => 38,
        }
    }

    /// Percentage yard discount (`0..=15`) granted by orbital trade volume (`0..=100`).
    pub const fn prosperity_discount_pct(prosperity: u8) -> u32 {
        match prosperity {
            0..=29 => 0,
            30..=59 => 5,
            60..=84 => 10,
            _ => 15,
        }
    }

    /// Applies an integer percentage discount (`0..=100`) to a base credit price cleanly.
    pub const fn effective_discounted_price(base_price: u32, discount_pct: u32) -> u32 {
        let clamped = if discount_pct > 100 { 100 } else { discount_pct };
        base_price - (base_price * clamped) / 100
    }
}

// =================================================================================================
// Minimal Pure-Rust 3D Vector Math Helpers (tsl-sim has no glam dependency)
// =================================================================================================

#[inline]
pub fn vec3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn vec3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn vec3_scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
pub fn vec3_len(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

#[inline]
pub fn vec3_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    vec3_len(vec3_sub(a, b))
}

#[inline]
pub fn vec3_normalize(v: [f32; 3]) -> [f32; 3] {
    let l = vec3_len(v);
    if l > 1e-6 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, -1.0]
    }
}

// =================================================================================================
// 1. Realistic Citadel Station Orbital Grid Topology
// =================================================================================================

/// All eight orbital modules forming the Telos IV Citadel Station Local Orbital Grid.
///
/// Bits `0..=2` are the three canonical KOTOR II Citadel modules connected by Public Rapid
/// Transit (`082 <-> 081 <-> 126`). Bits `3..=7` are five new discoverable outer orbital
/// modules reachable only once the Exile owns a personal orbital craft.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CitadelModuleId {
    /// Residential Module 082 (`203tel` / `204tel`, plus `208tel` Exchange & `209tel` Czerka):
    /// elevator descends to shuttle pad; public rapid transit connects ONLY to Entertainment 081.
    Residential082 = 0,
    /// Entertainment Module 081 (`202tel`, plus `207tel` Cantina & `211tel` Swoop): central
    /// bidirectional transit hub (`082 <-> 081 <-> 126`) + TSF HQ Shuttle Hangar.
    Entertainment081 = 1,
    /// Docking Module 126 (`201tel`): main starport docks, Ithorian/Czerka surface-descent
    /// shuttle pads (`201shu.dlg`), commercial freight slips.
    Docking126 = 2,
    /// Module 074 -- Outer Trade Concourse & Vehicle Yard (personal vehicle dealer,
    /// upgrade bay, Republic/Exchange trade prosperity hub).
    OuterTrade074 = 3,
    /// Module 099 -- Undercity Salvage & Black-Market Slip (Exchange contraband
    /// drop-off and illicit thruster tuner bay).
    UndercitySalvage099 = 4,
    /// Module 118 -- Ithorian Atmospheric Relay Pod (Restoration Zone telemetry
    /// and surface-descent research bay).
    IthorianRelay118 = 5,
    /// Module 132 -- TSF Orbital Interdiction Checkpost (heavy traffic-control
    /// sensor array and patrol refuel dock).
    TsfCheckpost132 = 6,
    /// Module 063 -- Czerka Bonded Cargo Vault (corporate freight and mercenary
    /// logistics ring).
    CzerkaVault063 = 7,
}

/// Bitmask covering the three canonical starting modules (`082`, `081`, `126`).
pub const CANON_MODULES_MASK: u8 = 0b0000_0111;
/// Bitmask covering all eight Citadel Station orbital modules.
pub const ALL_MODULES_MASK: u8 = 0b1111_1111;

impl CitadelModuleId {
    pub const ALL: [Self; 8] = [
        Self::Residential082,
        Self::Entertainment081,
        Self::Docking126,
        Self::OuterTrade074,
        Self::UndercitySalvage099,
        Self::IthorianRelay118,
        Self::TsfCheckpost132,
        Self::CzerkaVault063,
    ];

    pub const CANON: [Self; 3] = [
        Self::Residential082,
        Self::Entertainment081,
        Self::Docking126,
    ];

    pub const DISCOVERABLE_OUTER: [Self; 5] = [
        Self::OuterTrade074,
        Self::UndercitySalvage099,
        Self::IthorianRelay118,
        Self::TsfCheckpost132,
        Self::CzerkaVault063,
    ];

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Residential082),
            1 => Some(Self::Entertainment081),
            2 => Some(Self::Docking126),
            3 => Some(Self::OuterTrade074),
            4 => Some(Self::UndercitySalvage099),
            5 => Some(Self::IthorianRelay118),
            6 => Some(Self::TsfCheckpost132),
            7 => Some(Self::CzerkaVault063),
            _ => None,
        }
    }

    pub const fn is_canon_public_transit(self) -> bool {
        matches!(
            self,
            Self::Residential082 | Self::Entertainment081 | Self::Docking126
        )
    }

    /// True if reaching this module requires owning a personal orbital vehicle.
    pub const fn requires_personal_vehicle(self) -> bool {
        !self.is_canon_public_transit()
    }

    /// Returns the static topology, geometry, docking corridor, and lore metadata for this module.
    pub const fn spec(self) -> &'static CitadelModuleSpec {
        &CITADEL_MODULES[self as usize]
    }

    /// Maps a KOTOR II retail area ResRef (e.g., `"202tel"`, `"203tel"`, `"201tel"`) back to
    /// its parent Citadel orbital module.
    pub fn from_game_module(resref: &str) -> Option<Self> {
        match resref.trim().to_ascii_lowercase().as_str() {
            "203tel" | "204tel" | "208tel" | "209tel" => Some(Self::Residential082),
            "202tel" | "207tel" | "211tel" => Some(Self::Entertainment081),
            "201tel" => Some(Self::Docking126),
            _ => None,
        }
    }
}

/// Architectural silhouette category used by `tsl-render::citadel_flight` to sculpt each module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleArchStyle {
    /// Layered residential ring habitat with lower shuttle-pad elevator shaft.
    ResidentialRing,
    /// Central domed promenade hub with side-mounted TSF HQ Shuttle Hangar bay.
    EntertainmentHub,
    /// Multi-arm starport docking finger with freight slips & surface shuttle wells.
    StarportDocking,
    /// Illuminated open-frame trade concourse, showroom gantries & repair cradles.
    TradeConcourseYard,
    /// Shadow-side underslung salvage slip with cranes and black-market mooring clamps.
    SalvageBlackMarket,
    /// Nadir-pointing Ithorian greenhouse bio-domes and atmospheric telemetry dish.
    IthorianBioPod,
    /// Armored vertical TSF traffic-control sensor spire and interceptor launch tubes.
    TsfInterdictionSpire,
    /// Reinforced hexagonal corporate bonded cargo vault and mercenary berth.
    CzerkaCargoVault,
}

/// Docking approach corridor definition guiding 6-DoF pilots cleanly into a module's pad.
#[derive(Clone, Copy, Debug)]
pub struct DockingCorridor {
    /// World-space center of the final landing/docking clamp point (meters).
    pub pad_pos: [f32; 3],
    /// Unit vector pointing OUTWARD from the docking bay toward the approach entry gate.
    pub approach_dir: [f32; 3],
    /// Length of the illuminated docking approach guide tunnel (meters).
    pub corridor_length_m: f32,
    /// Capture radius of the final docking ring (meters).
    pub dock_radius_m: f32,
    /// Safe hover-dock maximum speed (m/s) to engage magnetic landing clamps.
    pub max_dock_speed_mps: f32,
}

impl DockingCorridor {
    /// World-space position of the outer approach entry hoop.
    pub fn entry_gate_pos(&self) -> [f32; 3] {
        vec3_add(self.pad_pos, vec3_scale(self.approach_dir, self.corridor_length_m))
    }

    /// Evaluates a point along the docking approach (`t = 0.0` at pad, `t = 1.0` at entry gate).
    pub fn sample(&self, t: f32) -> [f32; 3] {
        let clamped = t.clamp(0.0, 1.0);
        vec3_add(
            self.pad_pos,
            vec3_scale(self.approach_dir, self.corridor_length_m * clamped),
        )
    }
}

/// Full lore, positional, docking, and gameplay specification of a Citadel orbital module.
#[derive(Clone, Copy, Debug)]
pub struct CitadelModuleSpec {
    pub id: CitadelModuleId,
    pub code: &'static str,
    pub name: &'static str,
    pub short_label: &'static str,
    pub primary_area_resref: &'static str,
    pub associated_areas: &'static [&'static str],
    /// 3D world position in Citadel Local Orbital Coordinates (meters; `081` is origin `[0, 0, 0]`,
    /// `+Y` is zenith away from Telos IV, `-Y` is nadir toward Telos IV's cloud deck).
    pub world_pos: [f32; 3],
    /// Structural collision/visual envelope radius (meters).
    pub hull_radius_m: f32,
    /// Sensor range at which a personal orbital craft automatically discovers this module (meters).
    pub discovery_radius_m: f32,
    /// True if pedestrians descend an elevator to reach the module's shuttle pad (Module 082).
    pub elevator_to_shuttle_pad: bool,
    /// True if this module hosts a secondary TSF HQ Shuttle Hangar (`Entertainment081`).
    pub has_tsf_hq_hangar: bool,
    /// Optional offset from `world_pos` to the TSF HQ Shuttle Hangar launch apron.
    pub tsf_hangar_offset: Option<[f32; 3]>,
    pub arch_style: ModuleArchStyle,
    /// Accent RGB tint used on the Tactical Orbital Map & docking beacons.
    pub accent_rgb: [f32; 3],
    pub docking: DockingCorridor,
    pub summary: &'static str,
}

impl CitadelModuleSpec {
    /// World-space coordinates of the TSF HQ Shuttle Hangar apron if hosted by this module.
    pub fn tsf_hangar_world_pos(&self) -> Option<[f32; 3]> {
        self.tsf_hangar_offset
            .map(|off| vec3_add(self.world_pos, off))
    }
}

/// Authoritative catalog of all eight Citadel Station orbital modules.
///
/// Module spacings span ~1,100 m to ~2,700 m across a ~3.2 km orbital ring so personal
/// craft cruising at 115-268 m/s (414-965 km/h) experience authentic local transit rhythm
/// rather than cramped skybox props or empty deep-space voids.
pub const CITADEL_MODULES: [CitadelModuleSpec; 8] = [
    CitadelModuleSpec {
        id: CitadelModuleId::Residential082,
        code: "MOD 082",
        name: "Residential Module 082",
        short_label: "RES 082",
        primary_area_resref: "203tel",
        associated_areas: &["203tel", "204tel", "208tel", "209tel"],
        world_pos: [-1180.0, 40.0, -320.0],
        hull_radius_m: 118.0,
        discovery_radius_m: 500.0,
        elevator_to_shuttle_pad: true,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::ResidentialRing,
        accent_rgb: [0.38, 0.80, 0.96],
        docking: DockingCorridor {
            pad_pos: [-1055.0, 8.0, -290.0],
            approach_dir: [0.958, -0.08, 0.275],
            corridor_length_m: 190.0,
            dock_radius_m: 52.0,
            max_dock_speed_mps: 55.0,
        },
        summary: "Habitation ring and Ithorian compound. Elevator descends to the lower shuttle pad; public rapid transit connects exclusively to Entertainment 081.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::Entertainment081,
        code: "MOD 081",
        name: "Entertainment Module 081",
        short_label: "ENT 081",
        primary_area_resref: "202tel",
        associated_areas: &["202tel", "207tel", "211tel"],
        world_pos: [0.0, 0.0, 0.0],
        hull_radius_m: 132.0,
        discovery_radius_m: 520.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: true,
        tsf_hangar_offset: Some([118.0, -26.0, -96.0]),
        arch_style: ModuleArchStyle::EntertainmentHub,
        accent_rgb: [0.24, 0.94, 0.86],
        docking: DockingCorridor {
            pad_pos: [0.0, -22.0, 145.0],
            approach_dir: [0.0, -0.08, 0.996],
            corridor_length_m: 210.0,
            dock_radius_m: 58.0,
            max_dock_speed_mps: 58.0,
        },
        summary: "Central bidirectional transit hub linking Residential 082 and Docking 126, cantina promenade, and TSF HQ with rapid-scramble shuttle hangar.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::Docking126,
        code: "MOD 126",
        name: "Docking Module 126",
        short_label: "DCK 126",
        primary_area_resref: "201tel",
        associated_areas: &["201tel"],
        world_pos: [1160.0, -25.0, -280.0],
        hull_radius_m: 142.0,
        discovery_radius_m: 540.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::StarportDocking,
        accent_rgb: [0.96, 0.78, 0.28],
        docking: DockingCorridor {
            pad_pos: [1012.0, -25.0, -230.0],
            approach_dir: [-0.948, 0.0, 0.316],
            corridor_length_m: 215.0,
            dock_radius_m: 62.0,
            max_dock_speed_mps: 60.0,
        },
        summary: "Main orbital starport docks, Ithorian and Czerka surface-descent shuttle pads, and commercial freight slips.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::OuterTrade074,
        code: "MOD 074",
        name: "Module 074 - Outer Trade Concourse & Vehicle Yard",
        short_label: "TRD 074",
        primary_area_resref: "cit_074",
        associated_areas: &["cit_074"],
        world_pos: [580.0, 125.0, 940.0],
        hull_radius_m: 126.0,
        discovery_radius_m: 440.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::TradeConcourseYard,
        accent_rgb: [0.98, 0.84, 0.32],
        docking: DockingCorridor {
            pad_pos: [510.0, 118.0, 815.0],
            approach_dir: [-0.486, -0.05, -0.872],
            corridor_length_m: 200.0,
            dock_radius_m: 56.0,
            max_dock_speed_mps: 58.0,
        },
        summary: "Outer commercial trade concourse, licensed personal orbital craft dealer, thruster upgrade bay, and Republic/Exchange investment exchange.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::UndercitySalvage099,
        code: "MOD 099",
        name: "Module 099 - Undercity Salvage & Black-Market Slip",
        short_label: "SLV 099",
        primary_area_resref: "cit_099",
        associated_areas: &["cit_099"],
        world_pos: [-980.0, -290.0, 860.0],
        hull_radius_m: 112.0,
        discovery_radius_m: 420.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::SalvageBlackMarket,
        accent_rgb: [0.94, 0.32, 0.28],
        docking: DockingCorridor {
            pad_pos: [-885.0, -275.0, 775.0],
            approach_dir: [0.74, 0.12, -0.66],
            corridor_length_m: 185.0,
            dock_radius_m: 52.0,
            max_dock_speed_mps: 56.0,
        },
        summary: "Underside salvage drydock outside public transit lanes. Exchange contraband drop-off and off-ledger ECM and manifold tuner bay.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::IthorianRelay118,
        code: "MOD 118",
        name: "Module 118 - Ithorian Atmospheric Relay Pod",
        short_label: "ITH 118",
        primary_area_resref: "cit_118",
        associated_areas: &["cit_118"],
        world_pos: [-1420.0, -210.0, -1180.0],
        hull_radius_m: 108.0,
        discovery_radius_m: 430.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::IthorianBioPod,
        accent_rgb: [0.34, 0.88, 0.56],
        docking: DockingCorridor {
            pad_pos: [-1325.0, -185.0, -1085.0],
            approach_dir: [0.695, 0.18, 0.695],
            corridor_length_m: 185.0,
            dock_radius_m: 54.0,
            max_dock_speed_mps: 55.0,
        },
        summary: "Nadir-facing Ithorian herd-science pod beaming shield-grid telemetry down to the Restoration Zone, with pressurized surface-descent bays.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::TsfCheckpost132,
        code: "MOD 132",
        name: "Module 132 - TSF Orbital Interdiction Checkpost",
        short_label: "TSF 132",
        primary_area_resref: "cit_132",
        associated_areas: &["cit_132"],
        world_pos: [120.0, 260.0, -1380.0],
        hull_radius_m: 116.0,
        discovery_radius_m: 460.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::TsfInterdictionSpire,
        accent_rgb: [0.34, 0.72, 1.00],
        docking: DockingCorridor {
            pad_pos: [110.0, 232.0, -1245.0],
            approach_dir: [-0.07, -0.18, 0.98],
            corridor_length_m: 205.0,
            dock_radius_m: 56.0,
            max_dock_speed_mps: 58.0,
        },
        summary: "Elevated Telos Security Force traffic-control array, transponder sweep spire, and patrol cutter refuel and rearm dock.",
    },
    CitadelModuleSpec {
        id: CitadelModuleId::CzerkaVault063,
        code: "MOD 063",
        name: "Module 063 - Czerka Bonded Cargo Vault",
        short_label: "CZK 063",
        primary_area_resref: "cit_063",
        associated_areas: &["cit_063"],
        world_pos: [1620.0, 165.0, 620.0],
        hull_radius_m: 124.0,
        discovery_radius_m: 440.0,
        elevator_to_shuttle_pad: false,
        has_tsf_hq_hangar: false,
        tsf_hangar_offset: None,
        arch_style: ModuleArchStyle::CzerkaCargoVault,
        accent_rgb: [0.88, 0.64, 0.24],
        docking: DockingCorridor {
            pad_pos: [1488.0, 145.0, 565.0],
            approach_dir: [-0.916, -0.14, -0.376],
            corridor_length_m: 195.0,
            dock_radius_m: 56.0,
            max_dock_speed_mps: 56.0,
        },
        summary: "Armored corporate freight ring housing Czerka bonded restoration hardware, bulk haulers, and contract mercenary logistics.",
    },
];

/// Retail KOTOR II rapid-transit terminal anchor (`info_term.utp` / `200_info_term.dlg`)
/// mapped onto its parent Citadel Station orbital module.
#[derive(Clone, Copy, Debug)]
pub struct RetailTransitTerminal {
    pub area_resref: &'static str,
    pub module: CitadelModuleId,
    pub terminal_pos: [f32; 3],
    pub arrival_wp: &'static str,
    pub visited_bool_global: &'static str,
}

/// Verified retail Citadel rapid-transit terminals across `201tel`, `202tel`, `203tel`, `204tel`.
pub const RETAIL_TRANSIT_TERMINALS: [RetailTransitTerminal; 4] = [
    RetailTransitTerminal {
        area_resref: "201tel",
        module: CitadelModuleId::Docking126,
        terminal_pos: [70.25, -23.54, 13.14],
        arrival_wp: "WP_from_term",
        visited_bool_global: "201TEL_INFO_TERM",
    },
    RetailTransitTerminal {
        area_resref: "202tel",
        module: CitadelModuleId::Entertainment081,
        terminal_pos: [8.54, -36.41, 10.20],
        arrival_wp: "WP_from_term",
        visited_bool_global: "202TEL_INFO_TERM",
    },
    RetailTransitTerminal {
        area_resref: "203tel",
        module: CitadelModuleId::Residential082,
        terminal_pos: [37.85, -10.44, 0.00],
        arrival_wp: "WP_from_term",
        visited_bool_global: "203TEL_INFO_TERM",
    },
    RetailTransitTerminal {
        area_resref: "204tel",
        module: CitadelModuleId::Residential082,
        terminal_pos: [-49.47, -10.63, 0.00],
        arrival_wp: "WP_from_term",
        visited_bool_global: "204TEL_INFO_TERM",
    },
];

/// Returns the Euclidean 3D distance in meters between two Citadel Station orbital modules.
pub fn module_distance_m(a: CitadelModuleId, b: CitadelModuleId) -> f32 {
    vec3_dist(a.spec().world_pos, b.spec().world_pos)
}

/// Direct public rapid-transit shuttle connections.
///
/// Canon Citadel Station topology:
/// - Residential 082 connects ONLY to Entertainment 081 (never directly to Docking 126).
/// - Entertainment 081 is the central bidirectional transfer hub (`082 <-> 081 <-> 126`).
/// - Docking 126 connects ONLY to Entertainment 081.
/// - Outer modules (`074`, `099`, `118`, `132`, `063`) have NO public rapid-transit service.
pub const fn public_transit_neighbors(module: CitadelModuleId) -> &'static [CitadelModuleId] {
    match module {
        CitadelModuleId::Residential082 => &[CitadelModuleId::Entertainment081],
        CitadelModuleId::Entertainment081 => &[
            CitadelModuleId::Residential082,
            CitadelModuleId::Docking126,
        ],
        CitadelModuleId::Docking126 => &[CitadelModuleId::Entertainment081],
        CitadelModuleId::OuterTrade074
        | CitadelModuleId::UndercitySalvage099
        | CitadelModuleId::IthorianRelay118
        | CitadelModuleId::TsfCheckpost132
        | CitadelModuleId::CzerkaVault063 => &[],
    }
}

/// Computes the canonical public rapid-transit route between two modules, if served by public rail.
/// Returns `None` if either endpoint is an outer module requiring a personal orbital vehicle.
pub fn public_transit_route(
    from: CitadelModuleId,
    to: CitadelModuleId,
) -> Option<Vec<CitadelModuleId>> {
    if !from.is_canon_public_transit() || !to.is_canon_public_transit() {
        return None;
    }
    if from == to {
        return Some(vec![from]);
    }
    if public_transit_neighbors(from).contains(&to) {
        return Some(vec![from, to]);
    }
    // Residential 082 <-> Docking 126 transfers through central Entertainment 081.
    Some(vec![from, CitadelModuleId::Entertainment081, to])
}

/// Structured 3D orbital skyway lane used by living NPC traffic and HUD corridor guides.
#[derive(Clone, Debug)]
pub struct OrbitalTrafficLane {
    pub id: u8,
    pub name: &'static str,
    pub is_closed_loop: bool,
    /// Waypoints in Citadel Local Orbital Coordinates (meters).
    pub waypoints: Vec<[f32; 3]>,
    /// Nominal lane cruising speed (m/s).
    pub speed_limit_mps: f32,
    /// Lateral corridor half-width (meters) rendered as glowing holographic lane rails.
    pub half_width_m: f32,
    /// Visual RGB color for the 3D lane markers and tactical map lines.
    pub color_rgb: [f32; 3],
}

impl OrbitalTrafficLane {
    /// Computes total path length of this orbital lane in meters.
    pub fn total_length_m(&self) -> f32 {
        if self.waypoints.len() < 2 {
            return 0.0;
        }
        let mut sum = 0.0;
        for w in self.waypoints.windows(2) {
            sum += vec3_dist(w[0], w[1]);
        }
        if self.is_closed_loop {
            sum += vec3_dist(*self.waypoints.last().unwrap(), self.waypoints[0]);
        }
        sum
    }

    /// Evaluates `(world_pos, unit_tangent)` at normalized parameter `t` in `[0.0, 1.0)`.
    pub fn sample(&self, t_raw: f32) -> ([f32; 3], [f32; 3]) {
        let n = self.waypoints.len();
        if n == 0 {
            return ([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        }
        if n == 1 {
            return (self.waypoints[0], [0.0, 0.0, -1.0]);
        }
        let total = self.total_length_m().max(1.0);
        let t = if self.is_closed_loop {
            t_raw.rem_euclid(1.0)
        } else {
            t_raw.clamp(0.0, 1.0)
        };
        let mut target_d = t * total;
        let seg_count = if self.is_closed_loop { n } else { n - 1 };
        for i in 0..seg_count {
            let a = self.waypoints[i];
            let b = self.waypoints[(i + 1) % n];
            let d = vec3_dist(a, b);
            if target_d <= d || i + 1 == seg_count {
                let f = if d > 1e-4 { (target_d / d).clamp(0.0, 1.0) } else { 0.0 };
                let pos = [
                    a[0] + (b[0] - a[0]) * f,
                    a[1] + (b[1] - a[1]) * f,
                    a[2] + (b[2] - a[2]) * f,
                ];
                let dir = vec3_normalize(vec3_sub(b, a));
                return (pos, dir);
            }
            target_d -= d;
        }
        (self.waypoints[0], [0.0, 0.0, -1.0])
    }
}

/// Generates the gridded multi-altitude orbital highway network linking all Citadel modules.
pub fn orbital_traffic_lanes() -> Vec<OrbitalTrafficLane> {
    vec![
        // Lane 0: Core Public Rapid-Transit Spine (082 <-> 081 <-> 126, mid-altitude deck)
        OrbitalTrafficLane {
            id: 0,
            name: "CORE TRANSIT SPINE (082-081-126)",
            is_closed_loop: false,
            waypoints: vec![
                [-1055.0, 18.0, -290.0],
                [-560.0, 14.0, -110.0],
                [0.0, 10.0, 165.0],
                [560.0, 4.0, -85.0],
                [1012.0, -15.0, -230.0],
            ],
            speed_limit_mps: 95.0,
            half_width_m: 34.0,
            color_rgb: [0.24, 0.92, 0.96],
        },
        // Lane 1: Upper Clockwise Commercial Ring (elevated +135m orbital arterial)
        OrbitalTrafficLane {
            id: 1,
            name: "UPPER COMMERCIAL RING CW",
            is_closed_loop: true,
            waypoints: vec![
                [-1020.0, 135.0, -480.0],
                [-260.0, 185.0, -1080.0],
                [460.0, 175.0, -960.0],
                [1320.0, 130.0, -220.0],
                [1380.0, 145.0, 480.0],
                [540.0, 145.0, 740.0],
                [-420.0, 95.0, 660.0],
                [-980.0, 110.0, 180.0],
            ],
            speed_limit_mps: 112.0,
            half_width_m: 42.0,
            color_rgb: [0.96, 0.78, 0.28],
        },
        // Lane 2: Lower Counter-Clockwise Industrial & Freight Ring (-145m under-ring)
        OrbitalTrafficLane {
            id: 2,
            name: "LOWER FREIGHT RING CCW",
            is_closed_loop: true,
            waypoints: vec![
                [-820.0, -185.0, 620.0],
                [380.0, -135.0, 720.0],
                [1280.0, -120.0, 340.0],
                [1080.0, -110.0, -460.0],
                [140.0, -120.0, -960.0],
                [-1060.0, -165.0, -920.0],
                [-1280.0, -155.0, -200.0],
            ],
            speed_limit_mps: 82.0,
            half_width_m: 46.0,
            color_rgb: [0.88, 0.56, 0.24],
        },
        // Lane 3: TSF Orbital Patrol Loop (high zenith arc connecting 081 TSF Hangar & Checkpost 132)
        OrbitalTrafficLane {
            id: 3,
            name: "TSF INTERDICTION PATROL CORRIDOR",
            is_closed_loop: true,
            waypoints: vec![
                [130.0, 35.0, -180.0],
                [110.0, 225.0, -1160.0],
                [-720.0, 195.0, -920.0],
                [-680.0, 95.0, 280.0],
                [260.0, 105.0, 560.0],
                [840.0, 95.0, -160.0],
            ],
            speed_limit_mps: 138.0,
            half_width_m: 32.0,
            color_rgb: [0.34, 0.72, 1.00],
        },
    ]
}

/// 2D tactical orbital map node projected from 3D world space into normalized `[0.0..=1.0]` coords.
#[derive(Clone, Copy, Debug)]
pub struct OrbitalMapNode {
    pub id: CitadelModuleId,
    /// Normalized map X (`0.0` = west edge, `1.0` = east edge).
    pub map_x: f32,
    /// Normalized map Y (`0.0` = north / -Z edge, `1.0` = south / +Z edge).
    pub map_y: f32,
    /// Relative elevation in meters (`+` zenith, `-` nadir).
    pub elevation_m: f32,
    pub discovered: bool,
    pub reachable: bool,
    pub tsf_hangar_open: bool,
}

/// Spatial bounding box for projecting world `(x, z)` onto the 2D Citadel Orbital Tactical Map.
#[derive(Clone, Copy, Debug)]
pub struct OrbitalMapBounds {
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
}

impl OrbitalMapBounds {
    /// Fixed world bounds framing all eight modules with clean margin.
    pub const STANDARD: Self = Self {
        min_x: -1760.0,
        max_x: 1960.0,
        min_z: -1680.0,
        max_z: 1260.0,
    };

    /// Projects a 3D world coordinate into normalized `[0.0, 1.0]` 2D tactical map `(u, v)`.
    pub fn project_xz(&self, world_pos: [f32; 3]) -> (f32, f32) {
        let u = ((world_pos[0] - self.min_x) / (self.max_x - self.min_x)).clamp(0.0, 1.0);
        let v = ((world_pos[2] - self.min_z) / (self.max_z - self.min_z)).clamp(0.0, 1.0);
        (u, v)
    }
}

// =================================================================================================
// 2. Lore-Accurate 3951 BBY Old Republic Personal Orbital Vehicles & Upgrades
// =================================================================================================

/// Orbital craft selectable/ownable in the Citadel Station Local Orbital Grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OrbitalVehicleId {
    /// Municipal Citadel Rapid Transit pod (initial public rail commuter between 082, 081, 126).
    #[default]
    PublicRapidTransit = 0,
    /// Czerka TS-40 Utility Orbital Shuttle -- dependable starter workhorse commuter.
    CzerkaTs40 = 1,
    /// Corellian CX-9 Interceptor Runabout -- 3951 BBY Old Republic "orbital muscle car":
    /// exposed twin ion-manifold cowls, swept prow, aggressive low profile, blazing acceleration.
    CorellianCx9 = 2,
    /// TSF Aegis-IV Patrol Cutter -- armored law-enforcement interceptor with twin repeating
    /// blasters and ion disable cannons (unlocked via TSF standing).
    TsfAegisIv = 3,
    /// Exchange Viper-K Smuggler Skiff -- stealth-baffled high-thrust contraband runner with
    /// ECM sensor mask and disruptor cannons (unlocked via Exchange/Hutt standing).
    ExchangeViperK = 4,
    /// Ithorian Verdant-7 Atmospheric Cruiser -- heavy deflector shields and smooth
    /// orbital/surface repulsor handling (unlocked via Ithorian standing).
    IthorianVerdant7 = 5,
}

impl OrbitalVehicleId {
    pub const ALL: [Self; 6] = [
        Self::PublicRapidTransit,
        Self::CzerkaTs40,
        Self::CorellianCx9,
        Self::TsfAegisIv,
        Self::ExchangeViperK,
        Self::IthorianVerdant7,
    ];

    pub const PURCHASABLE: [Self; 5] = [
        Self::CzerkaTs40,
        Self::CorellianCx9,
        Self::TsfAegisIv,
        Self::ExchangeViperK,
        Self::IthorianVerdant7,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::CzerkaTs40,
            2 => Self::CorellianCx9,
            3 => Self::TsfAegisIv,
            4 => Self::ExchangeViperK,
            5 => Self::IthorianVerdant7,
            _ => Self::PublicRapidTransit,
        }
    }

    /// Returns the ownership bit inside `PR_CIT_VEH_OWN` (`None` for Public Rapid Transit).
    pub const fn owned_bit(self) -> Option<u8> {
        match self {
            Self::PublicRapidTransit => None,
            Self::CzerkaTs40 => Some(1 << 0),
            Self::CorellianCx9 => Some(1 << 1),
            Self::TsfAegisIv => Some(1 << 2),
            Self::ExchangeViperK => Some(1 << 3),
            Self::IthorianVerdant7 => Some(1 << 4),
        }
    }

    pub const fn is_personal_craft(self) -> bool {
        !matches!(self, Self::PublicRapidTransit)
    }

    pub const fn spec(self) -> &'static VehicleSpec {
        &VEHICLE_CATALOG[self as usize]
    }
}

/// Primary/secondary orbital weapon loadout class mounted on a personal vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleWeaponSuite {
    /// Public transit shuttle: civilian transponder only, no weapon hardpoints.
    Unarmed,
    /// Single light Czerka defensive blaster repeater.
    LightDefenseRepeater,
    /// Corellian twin high-cycle chin blasters + short-burst ion sparker.
    TwinHotrodBlasters,
    /// TSF law-enforcement twin repeating blasters + dedicated ion disable cannons.
    TsfBlasterAndIonDisable,
    /// Exchange high-velocity disruptor cannons + ECM sensor scrambler.
    ExchangeDisruptorAndEcm,
    /// Ithorian defensive stun-pulse emitters + reinforced shield capacitor.
    IthorianStunPulse,
}

/// Procedural/clean-room 3D hull silhouette family sculpted by `citadel_flight.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleBodyStyle {
    /// Boxy municipal transit shuttle bus with recessed passenger viewports.
    MunicipalShuttle,
    /// Pragmatic Czerka twin-boom utility shuttle with dorsal cargo rack.
    UtilityShuttle,
    /// Low-slung Corellian hot-rod runabout with twin exposed glowing ion-manifold cowls & swept prow.
    CorellianMuscleRunabout,
    /// Wedge-armored TSF law-enforcement patrol cutter with dorsal strobe bar & twin gun pods.
    TsfPatrolCutter,
    /// Razor-sharp swept-wing black-chrome Exchange smuggler skiff with baffled ventral intakes.
    ExchangeSmugglerSkiff,
    /// Organic curved Ithorian twin-hull atmospheric cruiser with glowing emerald shield ribs.
    IthorianCruiser,
}

/// Clean-room procedural mesh descriptor driving `tsl-render::citadel_flight` rendering.
#[derive(Clone, Copy, Debug)]
pub struct VehicleMeshDescriptor {
    pub resref: &'static str,
    pub style: VehicleBodyStyle,
    pub length_m: f32,
    pub wingspan_m: f32,
    pub height_m: f32,
    pub hull_rgb: [f32; 3],
    pub trim_rgb: [f32; 3],
    pub engine_glow_rgb: [f32; 3],
    pub cockpit_tint_rgb: [f32; 3],
    /// Local-space stern thruster nozzle positions (`-Z` forward, `+X` right, `+Y` up).
    pub engine_nozzles: &'static [[f32; 3]],
    /// Local-space weapon barrel muzzle offsets (`-Z` forward).
    pub weapon_hardpoints: &'static [[f32; 3]],
}

/// Standing unlock requirement for acquiring a specialized faction craft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleStandingGate {
    /// Available to any pilot with credits at Module 074 (or basic starter license).
    Open,
    /// Requires TSF standing (`PR_REP_TSF >= 25`, or `>= 15` once TSF Hangar is open).
    TsfStanding,
    /// Requires Exchange OR Hutt standing (`PR_REP_EXCH >= 25` or `PR_REP_HUTTS >= 25`).
    ExchangeOrHuttStanding,
    /// Requires Ithorian standing (`PR_REP_ITHOR >= 25`).
    IthorianStanding,
}

/// Static baseline performance, lore, pricing, and mesh specification for an orbital vehicle.
#[derive(Clone, Copy, Debug)]
pub struct VehicleSpec {
    pub id: OrbitalVehicleId,
    pub manufacturer: &'static str,
    pub name: &'static str,
    pub callsign_tag: &'static str,
    pub role: &'static str,
    pub price_credits: u32,
    pub standing_gate: VehicleStandingGate,
    /// Nominal orbital cruise speed in m/s (`km/h = m/s * 3.6`).
    pub base_cruise_mps: f32,
    /// Afterburner top boost speed in m/s (`km/h = m/s * 3.6`).
    pub base_boost_mps: f32,
    /// Forward acceleration in m/s^2.
    pub base_accel_mps2: f32,
    /// Pitch angular rate (rad/s).
    pub pitch_rate_rad: f32,
    /// Yaw angular rate (rad/s).
    pub yaw_rate_rad: f32,
    /// Roll angular rate (rad/s).
    pub roll_rate_rad: f32,
    pub base_hull: f32,
    pub base_shield: f32,
    pub base_shield_regen: f32,
    /// Base primary weapon damage per bolt.
    pub primary_damage: f32,
    /// Base secondary ion/disable potency per pulse (0 if unarmed).
    pub ion_disable_power: f32,
    /// Sensor visibility multiplier (`1.0` standard, `< 1.0` stealth-baffled).
    pub sensor_signature: f32,
    pub weapon_suite: VehicleWeaponSuite,
    pub mesh: VehicleMeshDescriptor,
    pub lore_blurb: &'static str,
}

impl VehicleSpec {
    #[inline]
    pub fn base_cruise_kmh(&self) -> f32 {
        self.base_cruise_mps * 3.6
    }

    #[inline]
    pub fn base_boost_kmh(&self) -> f32 {
        self.base_boost_mps * 3.6
    }
}

pub const VEHICLE_CATALOG: [VehicleSpec; 6] = [
    VehicleSpec {
        id: OrbitalVehicleId::PublicRapidTransit,
        manufacturer: "Citadel Transit Authority",
        name: "Public Rapid Transit Shuttle",
        callsign_tag: "CTA-TRANSIT",
        role: "Municipal Core-Spine Commuter",
        price_credits: 0,
        standing_gate: VehicleStandingGate::Open,
        base_cruise_mps: 88.0,
        base_boost_mps: 105.0,
        base_accel_mps2: 46.0,
        pitch_rate_rad: 0.72,
        yaw_rate_rad: 0.78,
        roll_rate_rad: 0.90,
        base_hull: 110.0,
        base_shield: 40.0,
        base_shield_regen: 3.0,
        primary_damage: 0.0,
        ion_disable_power: 0.0,
        sensor_signature: 1.20,
        weapon_suite: VehicleWeaponSuite::Unarmed,
        mesh: VehicleMeshDescriptor {
            resref: RESREF_VEH_PUBLIC,
            style: VehicleBodyStyle::MunicipalShuttle,
            length_m: 11.5,
            wingspan_m: 5.4,
            height_m: 3.6,
            hull_rgb: [0.68, 0.74, 0.80],
            trim_rgb: [0.22, 0.76, 0.92],
            engine_glow_rgb: [0.34, 0.84, 1.0],
            cockpit_tint_rgb: [0.16, 0.34, 0.46],
            engine_nozzles: &[[-1.4, -0.1, 5.6], [1.4, -0.1, 5.6]],
            weapon_hardpoints: &[],
        },
        lore_blurb: "Automated Citadel Station transit car running fixed hops between Residential 082, Entertainment 081, and Docking 126.",
    },
    VehicleSpec {
        id: OrbitalVehicleId::CzerkaTs40,
        manufacturer: "Czerka Corporation",
        name: "Czerka TS-40 Utility Orbital Shuttle",
        callsign_tag: "CZK-TS40",
        role: "Starter Workhorse Commuter",
        price_credits: 1200,
        standing_gate: VehicleStandingGate::Open,
        base_cruise_mps: 118.0,
        base_boost_mps: 178.0,
        base_accel_mps2: 72.0,
        pitch_rate_rad: 1.22,
        yaw_rate_rad: 1.18,
        roll_rate_rad: 1.68,
        base_hull: 145.0,
        base_shield: 75.0,
        base_shield_regen: 5.5,
        primary_damage: 14.0,
        ion_disable_power: 12.0,
        sensor_signature: 1.00,
        weapon_suite: VehicleWeaponSuite::LightDefenseRepeater,
        mesh: VehicleMeshDescriptor {
            resref: RESREF_VEH_TS40,
            style: VehicleBodyStyle::UtilityShuttle,
            length_m: 9.8,
            wingspan_m: 6.2,
            height_m: 3.1,
            hull_rgb: [0.62, 0.56, 0.46],
            trim_rgb: [0.88, 0.62, 0.22],
            engine_glow_rgb: [1.0, 0.64, 0.22],
            cockpit_tint_rgb: [0.18, 0.30, 0.38],
            engine_nozzles: &[[-1.65, 0.05, 4.7], [1.65, 0.05, 4.7]],
            weapon_hardpoints: &[[0.0, -0.58, -4.6]],
        },
        lore_blurb: "Mass-produced Telos construction tender. Ugly, bolted together from surplus durasteel, and reliable enough to get you off the public rail.",
    },
    VehicleSpec {
        id: OrbitalVehicleId::CorellianCx9,
        manufacturer: "Corellian Engineering Corp.",
        name: "Corellian CX-9 Interceptor Runabout",
        callsign_tag: "CEC-CX9",
        role: "High-Thrust Corellian Interceptor",
        price_credits: 3400,
        standing_gate: VehicleStandingGate::Open,
        base_cruise_mps: 168.0,
        base_boost_mps: 268.0,
        base_accel_mps2: 128.0,
        pitch_rate_rad: 1.78,
        yaw_rate_rad: 1.66,
        roll_rate_rad: 2.55,
        base_hull: 120.0,
        base_shield: 85.0,
        base_shield_regen: 6.2,
        primary_damage: 22.0,
        ion_disable_power: 16.0,
        sensor_signature: 1.05,
        weapon_suite: VehicleWeaponSuite::TwinHotrodBlasters,
        mesh: VehicleMeshDescriptor {
            resref: RESREF_VEH_CX9,
            style: VehicleBodyStyle::CorellianMuscleRunabout,
            length_m: 8.6,
            wingspan_m: 4.8,
            height_m: 2.0,
            hull_rgb: [0.76, 0.20, 0.16],
            trim_rgb: [0.94, 0.78, 0.34],
            engine_glow_rgb: [0.30, 0.94, 1.0],
            cockpit_tint_rgb: [0.12, 0.24, 0.36],
            engine_nozzles: &[[-1.25, 0.14, 4.15], [1.25, 0.14, 4.15]],
            weapon_hardpoints: &[[-0.78, -0.34, -4.1], [0.78, -0.34, -4.1]],
        },
        lore_blurb: "Corellian high-thrust runabout built for orbital lane running: exposed twin ion-manifold cowls, swept bronze-crimson prow, and hard sublight acceleration.",
    },
    VehicleSpec {
        id: OrbitalVehicleId::TsfAegisIv,
        manufacturer: "Rendili / TSF Ordnance",
        name: "TSF Aegis-IV Patrol Cutter",
        callsign_tag: "TSF-AEGIS4",
        role: "Armored Interdiction Interceptor",
        price_credits: 4200,
        standing_gate: VehicleStandingGate::TsfStanding,
        base_cruise_mps: 148.0,
        base_boost_mps: 238.0,
        base_accel_mps2: 104.0,
        pitch_rate_rad: 1.54,
        yaw_rate_rad: 1.46,
        roll_rate_rad: 2.18,
        base_hull: 185.0,
        base_shield: 120.0,
        base_shield_regen: 7.5,
        primary_damage: 24.0,
        ion_disable_power: 38.0,
        sensor_signature: 1.00,
        weapon_suite: VehicleWeaponSuite::TsfBlasterAndIonDisable,
        mesh: VehicleMeshDescriptor {
            resref: RESREF_VEH_AEGIS4,
            style: VehicleBodyStyle::TsfPatrolCutter,
            length_m: 9.4,
            wingspan_m: 5.9,
            height_m: 2.5,
            hull_rgb: [0.24, 0.34, 0.48],
            trim_rgb: [0.34, 0.82, 1.0],
            engine_glow_rgb: [0.28, 0.78, 1.0],
            cockpit_tint_rgb: [0.10, 0.24, 0.38],
            engine_nozzles: &[[-1.35, 0.0, 4.55], [0.0, 0.22, 4.65], [1.35, 0.0, 4.55]],
            weapon_hardpoints: &[[-1.85, -0.18, -3.4], [1.85, -0.18, -3.4]],
        },
        lore_blurb: "Telos Security Force orbital pursuit cutter armed with twin repeating blasters and high-discharge ion disable cannons for clean contraband arrests.",
    },
    VehicleSpec {
        id: OrbitalVehicleId::ExchangeViperK,
        manufacturer: "Nar Shaddaa Black-Market Yards",
        name: "Exchange Viper-K Smuggler Skiff",
        callsign_tag: "EXC-VIPERK",
        role: "Stealth-Baffled Contraband Runner",
        price_credits: 4500,
        standing_gate: VehicleStandingGate::ExchangeOrHuttStanding,
        base_cruise_mps: 162.0,
        base_boost_mps: 256.0,
        base_accel_mps2: 118.0,
        pitch_rate_rad: 1.72,
        yaw_rate_rad: 1.62,
        roll_rate_rad: 2.48,
        base_hull: 130.0,
        base_shield: 95.0,
        base_shield_regen: 6.8,
        primary_damage: 28.0,
        ion_disable_power: 18.0,
        sensor_signature: 0.55,
        weapon_suite: VehicleWeaponSuite::ExchangeDisruptorAndEcm,
        mesh: VehicleMeshDescriptor {
            resref: RESREF_VEH_VIPERK,
            style: VehicleBodyStyle::ExchangeSmugglerSkiff,
            length_m: 9.1,
            wingspan_m: 6.6,
            height_m: 2.1,
            hull_rgb: [0.16, 0.17, 0.21],
            trim_rgb: [0.92, 0.26, 0.24],
            engine_glow_rgb: [1.0, 0.34, 0.24],
            cockpit_tint_rgb: [0.36, 0.12, 0.14],
            engine_nozzles: &[[-1.55, -0.05, 4.35], [1.55, -0.05, 4.35]],
            weapon_hardpoints: &[[-2.10, -0.15, -3.1], [2.10, -0.15, -3.1]],
        },
        lore_blurb: "Baffled-exhaust syndicate skiff coated in sensor-absorbent carbon weave. Slips through TSF checkpoints cold and hits back with twin disruptors.",
    },
    VehicleSpec {
        id: OrbitalVehicleId::IthorianVerdant7,
        manufacturer: "Ithorian Herdship Guild",
        name: "Ithorian Verdant-7 Atmospheric Cruiser",
        callsign_tag: "ITH-VERD7",
        role: "Heavy-Shield Orbital/Surface Cruiser",
        price_credits: 4000,
        standing_gate: VehicleStandingGate::IthorianStanding,
        base_cruise_mps: 138.0,
        base_boost_mps: 212.0,
        base_accel_mps2: 92.0,
        pitch_rate_rad: 1.44,
        yaw_rate_rad: 1.40,
        roll_rate_rad: 1.92,
        base_hull: 165.0,
        base_shield: 175.0,
        base_shield_regen: 12.5,
        primary_damage: 18.0,
        ion_disable_power: 28.0,
        sensor_signature: 0.90,
        weapon_suite: VehicleWeaponSuite::IthorianStunPulse,
        mesh: VehicleMeshDescriptor {
            resref: RESREF_VEH_VERDANT7,
            style: VehicleBodyStyle::IthorianCruiser,
            length_m: 10.6,
            wingspan_m: 7.4,
            height_m: 2.9,
            hull_rgb: [0.76, 0.80, 0.74],
            trim_rgb: [0.28, 0.86, 0.54],
            engine_glow_rgb: [0.34, 0.96, 0.68],
            cockpit_tint_rgb: [0.16, 0.42, 0.34],
            engine_nozzles: &[[-2.20, 0.0, 4.9], [0.0, -0.20, 5.1], [2.20, 0.0, 4.9]],
            weapon_hardpoints: &[[-1.65, -0.25, -4.2], [1.65, -0.25, -4.2]],
        },
        lore_blurb: "Twin-hulled herdship tender built for Telos upper-atmosphere turbulence. Carries oversized deflector shields and stabilized repulsor trim.",
    },
];

/// Persistent upgrade tiers installed at Module 074 Vehicle Yard or Module 099 Tuner Slip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VehicleUpgrades {
    /// Engine & ion manifold tier (`0..=3`): boosts cruise/afterburner speed & accel.
    pub engine_tier: u8,
    /// Weapon capacitor tier (`0..=3`): boosts blaster damage, fire rate, and ion disable power.
    pub weapon_tier: u8,
    /// Deflector shield & hull plating tier (`0..=3`): boosts hull, shield pool, and regen.
    pub shield_tier: u8,
    /// ECM sensor baffle & docking avionics tier (`0..=3`): reduces signature & expands dock assist.
    pub ecm_tier: u8,
}

impl VehicleUpgrades {
    pub fn clamped(self) -> Self {
        Self {
            engine_tier: self.engine_tier.min(MAX_UPGRADE_TIER),
            weapon_tier: self.weapon_tier.min(MAX_UPGRADE_TIER),
            shield_tier: self.shield_tier.min(MAX_UPGRADE_TIER),
            ecm_tier: self.ecm_tier.min(MAX_UPGRADE_TIER),
        }
    }

    /// Credit cost to upgrade a slot from `current_tier` (`0..3`) to the next tier.
    pub const fn next_tier_cost(current_tier: u8) -> Option<u32> {
        match current_tier {
            0 => Some(550),
            1 => Some(1150),
            2 => Some(2100),
            _ => None,
        }
    }
}

/// Upgradeable subsystem slot on personal orbital vehicles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleUpgradeSlot {
    Engine,
    Weapon,
    Shield,
    Ecm,
}

impl VehicleUpgradeSlot {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Engine => "Ion Manifolds & Afterburner",
            Self::Weapon => "Blaster & Ion Capacitors",
            Self::Shield => "Deflector Shields & Plating",
            Self::Ecm => "ECM Sensor Baffles & Avionics",
        }
    }

    pub const fn global_key(self) -> &'static str {
        match self {
            Self::Engine => GLOBAL_CIT_V_ENG,
            Self::Weapon => GLOBAL_CIT_V_WPN,
            Self::Shield => GLOBAL_CIT_V_SHD,
            Self::Ecm => GLOBAL_CIT_V_ECM,
        }
    }
}

/// Computed runtime performance envelope combining a vehicle's base spec with installed upgrades.
#[derive(Clone, Copy, Debug)]
pub struct EffectiveVehicleStats {
    pub cruise_mps: f32,
    pub boost_mps: f32,
    pub accel_mps2: f32,
    pub pitch_rate_rad: f32,
    pub yaw_rate_rad: f32,
    pub roll_rate_rad: f32,
    pub max_hull: f32,
    pub max_shield: f32,
    pub shield_regen_per_s: f32,
    pub primary_damage: f32,
    pub ion_disable_power: f32,
    pub fire_interval_s: f32,
    pub sensor_signature: f32,
    pub ecm_duration_s: f32,
    pub ecm_cooldown_s: f32,
    pub boost_heat_per_s: f32,
    pub boost_cool_per_s: f32,
}

impl EffectiveVehicleStats {
    pub fn compute(vehicle: OrbitalVehicleId, upgrades: VehicleUpgrades) -> Self {
        let s = vehicle.spec();
        let u = upgrades.clamped();
        // Public rapid transit never gains personal-craft upgrades.
        let (eng, wpn, shd, ecm) = if vehicle.is_personal_craft() {
            (
                u.engine_tier as f32,
                u.weapon_tier as f32,
                u.shield_tier as f32,
                u.ecm_tier as f32,
            )
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };

        let cruise_mps = s.base_cruise_mps * (1.0 + 0.07 * eng);
        let boost_mps = s.base_boost_mps * (1.0 + 0.075 * eng);
        let accel_mps2 = s.base_accel_mps2 * (1.0 + 0.10 * eng);
        let agi = 1.0 + 0.05 * eng;

        let max_hull = s.base_hull * (1.0 + 0.14 * shd);
        let max_shield = s.base_shield * (1.0 + 0.18 * shd);
        let shield_regen_per_s = s.base_shield_regen * (1.0 + 0.16 * shd);

        let primary_damage = s.primary_damage * (1.0 + 0.18 * wpn);
        let ion_disable_power = s.ion_disable_power * (1.0 + 0.20 * wpn);
        let fire_interval_s = (0.21 - 0.025 * wpn).max(0.12);

        let sensor_signature = (s.sensor_signature * (1.0 - 0.11 * ecm)).clamp(0.28, 1.25);
        let ecm_duration_s = 5.0 + 1.5 * ecm + if vehicle == OrbitalVehicleId::ExchangeViperK { 2.5 } else { 0.0 };
        let ecm_cooldown_s = (15.0 - 2.0 * ecm).max(7.0);

        let boost_heat_per_s = (28.0 - 2.5 * eng).max(18.0);
        let boost_cool_per_s = 22.0 + 4.5 * eng;

        Self {
            cruise_mps,
            boost_mps,
            accel_mps2,
            pitch_rate_rad: s.pitch_rate_rad * agi,
            yaw_rate_rad: s.yaw_rate_rad * agi,
            roll_rate_rad: s.roll_rate_rad * agi,
            max_hull,
            max_shield,
            shield_regen_per_s,
            primary_damage,
            ion_disable_power,
            fire_interval_s,
            sensor_signature,
            ecm_duration_s,
            ecm_cooldown_s,
            boost_heat_per_s,
            boost_cool_per_s,
        }
    }

    #[inline]
    pub fn cruise_kmh(&self) -> f32 {
        self.cruise_mps * 3.6
    }

    #[inline]
    pub fn boost_kmh(&self) -> f32 {
        self.boost_mps * 3.6
    }
}

// =================================================================================================
// 3. Citadel Trade Hub Prosperity & Orbital Mission Contracts
// =================================================================================================

/// Macro economic stage of Citadel Station driven by `PR_CIT_PROSP` (`0..=100`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CitadelProsperityTier {
    /// `0..=29`: Rationed traffic, sparse shuttles, rebuilding ring.
    AusterityReconstruction,
    /// `30..=59`: Steady commercial ferries and regular TSF patrols.
    StabilizingPort,
    /// `60..=84`: Busy Outer Rim trade ring with heavy convoys.
    BoomingTradeRing,
    /// `85..=100`: Bustling galactic trade hub with peak orbital traffic & yard discounts.
    GalacticTradeHub,
}

impl CitadelProsperityTier {
    pub const fn from_score(prosperity: u8) -> Self {
        match prosperity {
            0..=29 => Self::AusterityReconstruction,
            30..=59 => Self::StabilizingPort,
            60..=84 => Self::BoomingTradeRing,
            _ => Self::GalacticTradeHub,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AusterityReconstruction => "RECONSTRUCTION AUSTERITY",
            Self::StabilizingPort => "STABILIZING REPUBLIC PORT",
            Self::BoomingTradeRing => "BOOMING TRADE RING",
            Self::GalacticTradeHub => "GALACTIC TRADE HUB",
        }
    }

    /// Target ambient NPC traffic craft count patrolling the gridded Citadel highways.
    pub const fn traffic_density_count(self) -> usize {
        match self {
            Self::AusterityReconstruction => core::prosperity_traffic_count(0),
            Self::StabilizingPort => core::prosperity_traffic_count(30),
            Self::BoomingTradeRing => core::prosperity_traffic_count(60),
            Self::GalacticTradeHub => core::prosperity_traffic_count(85),
        }
    }

    /// Discount percentage applied at Module 074 Vehicle Yard as trade volume booms.
    pub const fn yard_discount_pct(self) -> u32 {
        match self {
            Self::AusterityReconstruction => core::prosperity_discount_pct(0),
            Self::StabilizingPort => core::prosperity_discount_pct(30),
            Self::BoomingTradeRing => core::prosperity_discount_pct(60),
            Self::GalacticTradeHub => core::prosperity_discount_pct(85),
        }
    }
}

/// Orbital flight & faction operation modes supported by `tsl-render::citadel_flight`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CitadelMissionKind {
    /// Initial public rapid-transit shuttle hop along the canonical `082 <-> 081 <-> 126` spine.
    PublicTransitHop {
        from: CitadelModuleId,
        to: CitadelModuleId,
    },
    /// Open GTA-in-Orbit free-roam: fly module-to-module, discover outer modules, land anywhere.
    FreeRoamDiscovery,
    /// Scramble from TSF HQ Shuttle Hangar to chase & disable Exchange runners through traffic.
    TsfInterdictionPatrol,
    /// Weave illicit cargo from Module 099 through TSF sensor checkpoints to Docking 126 / 063.
    ExchangeContrabandRun,
    /// Escort a commercial/Republic freighter along the trade ring against raider skiffs.
    TradeHubEscort,
}

impl CitadelMissionKind {
    pub const fn title(self) -> &'static str {
        match self {
            Self::PublicTransitHop { .. } => "PUBLIC RAPID TRANSIT",
            Self::FreeRoamDiscovery => "CITADEL ORBITAL FREE-ROAM",
            Self::TsfInterdictionPatrol => "TSF INTERDICTION PATROL",
            Self::ExchangeContrabandRun => "EXCHANGE CONTRABAND RUN",
            Self::TradeHubEscort => "CITADEL TRADE HUB ESCORT",
        }
    }

    /// Default launch module for this orbital operation.
    pub const fn launch_module(self) -> CitadelModuleId {
        match self {
            Self::PublicTransitHop { from, .. } => from,
            Self::FreeRoamDiscovery => CitadelModuleId::Entertainment081,
            Self::TsfInterdictionPatrol => CitadelModuleId::Entertainment081,
            Self::ExchangeContrabandRun => CitadelModuleId::UndercitySalvage099,
            Self::TradeHubEscort => CitadelModuleId::Docking126,
        }
    }
}

/// Outcome returned by `citadel_flight` when an orbital flight session docks or concludes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CitadelMissionResult {
    pub kind: CitadelMissionKind,
    pub succeeded: bool,
    pub docked_module: Option<CitadelModuleId>,
    /// Newly discovered module bits accumulated during the flight.
    pub discovered_mask: u8,
    /// Number of Exchange runners cleanly ion-disabled (TSF bonus) vs destroyed.
    pub runners_disabled: u8,
    pub runners_destroyed: u8,
    /// Peak TSF sensor heat reached during contraband run (`0..=100`).
    pub peak_sensor_heat: u8,
    /// Escorted freighter surviving hull percentage (`0..=100`).
    pub convoy_hull_pct: u8,
}

/// Trade sponsor choice for Citadel Station Trade Hub investment at Module 074.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TradeSponsor {
    Republic,
    Exchange,
}

impl TradeSponsor {
    pub const fn tier_cost(current_tier: u8) -> Option<u32> {
        match current_tier {
            0 => Some(1000),
            1 => Some(2000),
            2 => Some(3500),
            _ => None,
        }
    }
}

// =================================================================================================
// 4. Snapshot State & Runner Persistence (`GLOBALVARS.res`)
// =================================================================================================

/// Complete read/write snapshot of the Exile's Citadel Station orbital grid progression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CitadelOrbitalState {
    pub discovered_mask: u8,
    pub active_vehicle: OrbitalVehicleId,
    pub owned_vehicles_mask: u8,
    pub upgrades: VehicleUpgrades,
    pub prosperity: u8,
    pub republic_invest_tier: u8,
    pub exchange_invest_tier: u8,
    pub tsf_ops_completed: u8,
    pub exchange_ops_completed: u8,
    pub escort_ops_completed: u8,
    pub tsf_hangar_unlocked: bool,
    // Locked signed-i8 faction standing snapshot (`0 = Neutral`, `-100..=+100`)
    pub rep_tsf: i8,
    pub rep_exchange: i8,
    pub rep_ithorians: i8,
    pub rep_czerka: i8,
    pub rep_republic: i8,
    pub rep_hutts: i8,
}

impl Default for CitadelOrbitalState {
    fn default() -> Self {
        Self {
            discovered_mask: CANON_MODULES_MASK,
            active_vehicle: OrbitalVehicleId::PublicRapidTransit,
            owned_vehicles_mask: 0,
            upgrades: VehicleUpgrades::default(),
            prosperity: BASELINE_PROSPERITY,
            republic_invest_tier: 0,
            exchange_invest_tier: 0,
            tsf_ops_completed: 0,
            exchange_ops_completed: 0,
            escort_ops_completed: 0,
            tsf_hangar_unlocked: false,
            rep_tsf: 0,
            rep_exchange: 0,
            rep_ithorians: 0,
            rep_czerka: 0,
            rep_republic: 0,
            rep_hutts: 0,
        }
    }
}

impl CitadelOrbitalState {
    /// True once the Exile owns at least one personal orbital craft.
    pub const fn owns_any_personal_vehicle(&self) -> bool {
        self.owned_vehicles_mask != 0
    }

    /// True if the Exile owns the specific vehicle `v` (Public Rapid Transit is always usable).
    pub const fn owns_vehicle(&self, v: OrbitalVehicleId) -> bool {
        match v.owned_bit() {
            None => true,
            Some(bit) => (self.owned_vehicles_mask & bit) != 0,
        }
    }

    /// True if the Exile currently flies a personal craft (not public transit).
    pub const fn has_active_personal_vehicle(&self) -> bool {
        self.active_vehicle.is_personal_craft() && self.owns_vehicle(self.active_vehicle)
    }

    /// True if `module` has been discovered on the Citadel Orbital Grid.
    pub const fn is_discovered(&self, module: CitadelModuleId) -> bool {
        (self.discovered_mask & module.bit()) != 0
    }

    /// Count of discovered modules (`3..=8`).
    pub const fn discovered_count(&self) -> u32 {
        self.discovered_mask.count_ones()
    }

    /// True if the Exile can fly/transit to `module`.
    /// Canon modules (`082`, `081`, `126`) are always reachable; the five outer modules
    /// require owning a personal orbital vehicle (or an active TSF Docking Embargo routing
    /// arrival into alternate Telos ports `063`, `118`, or `099`).
    pub const fn can_reach_module(&self, module: CitadelModuleId) -> bool {
        if module.is_canon_public_transit() {
            true
        } else {
            self.owns_any_personal_vehicle()
        }
    }

    /// Evaluates TSF Docking Embargo (`PR_REP_TSF <= -25`) and alternate Telos port clearances
    /// ("All Roads Lead to Telos", Entry #77).
    pub const fn embargo_routing(&self) -> crate::cut_the_threads::EmbargoRouting {
        crate::cut_the_threads::EmbargoRouting::evaluate(crate::cut_the_threads::EmbargoStandings {
            tsf: self.rep_tsf,
            czerka: self.rep_czerka,
            ithorians: self.rep_ithorians,
            exchange: self.rep_exchange,
        })
    }

    /// Returns `true` when TSF has sealed Docking Module 126 (`PR_REP_TSF <= -25`).
    pub const fn is_tsf_embargoed(&self) -> bool {
        self.embargo_routing().embargo_active
    }

    /// Returns `true` when `module` is permitted to receive a docking clamp under current
    /// TSF Embargo rules: Docking 126 is denied while embargoed, whereas eligible alternate
    /// ports (`063`, `118`, `099`) open cleanly even before buying a personal orbital craft.
    pub const fn can_dock_at_module(&self, module: CitadelModuleId) -> bool {
        let routing = self.embargo_routing();
        match module {
            CitadelModuleId::Docking126 => routing.docking_126_allowed,
            CitadelModuleId::CzerkaVault063 => {
                if routing.embargo_active {
                    routing.czerka_063_open
                } else {
                    self.can_reach_module(module)
                }
            }
            CitadelModuleId::IthorianRelay118 => {
                if routing.embargo_active {
                    routing.ithorian_118_open
                } else {
                    self.can_reach_module(module)
                }
            }
            CitadelModuleId::UndercitySalvage099 => {
                if routing.embargo_active {
                    routing.exchange_099_open || routing.emergency_fallback_only
                } else {
                    self.can_reach_module(module)
                }
            }
            _ => self.can_reach_module(module),
        }
    }

    /// Resolves the default legal Telos landing port (`0=126`, `1=063`, `2=118`, `3=099`).
    pub const fn resolved_telos_dock_port(&self) -> crate::cut_the_threads::TelosDockPort {
        let standings = crate::cut_the_threads::EmbargoStandings {
            tsf: self.rep_tsf,
            czerka: self.rep_czerka,
            ithorians: self.rep_ithorians,
            exchange: self.rep_exchange,
        };
        crate::cut_the_threads::EmbargoRouting::evaluate(standings).default_port(standings)
    }

    /// Current macro economic stage of Citadel Station.
    pub const fn prosperity_tier(&self) -> CitadelProsperityTier {
        CitadelProsperityTier::from_score(self.prosperity)
    }

    /// Computes active vehicle effective stats including installed upgrades.
    pub fn active_stats(&self) -> EffectiveVehicleStats {
        EffectiveVehicleStats::compute(self.active_vehicle, self.upgrades)
    }

    /// Checks whether the Exile meets the faction standing gate to purchase `vehicle`.
    pub const fn meets_vehicle_standing(&self, vehicle: OrbitalVehicleId) -> bool {
        match vehicle.spec().standing_gate {
            VehicleStandingGate::Open => true,
            VehicleStandingGate::TsfStanding => {
                self.rep_tsf >= FACTION_VEHICLE_UNLOCK_REP
                    || (self.tsf_hangar_unlocked && self.rep_tsf >= TSF_HANGAR_UNLOCK_REP)
            }
            VehicleStandingGate::ExchangeOrHuttStanding => {
                self.rep_exchange >= FACTION_VEHICLE_UNLOCK_REP
                    || self.rep_hutts >= FACTION_VEHICLE_UNLOCK_REP
            }
            VehicleStandingGate::IthorianStanding => self.rep_ithorians >= FACTION_VEHICLE_UNLOCK_REP,
        }
    }

    /// Computes the prosperity-discounted credit price of `vehicle` at Module 074 Vehicle Yard.
    pub const fn effective_vehicle_price(&self, vehicle: OrbitalVehicleId) -> u32 {
        core::effective_discounted_price(
            vehicle.spec().price_credits,
            self.prosperity_tier().yard_discount_pct(),
        )
    }

    /// Checks if `pos` is within sensor discovery range of any undiscovered outer module.
    /// Returns the newly discovered module if the Exile is flying a personal vehicle.
    pub fn check_discovery_at(&mut self, pos: [f32; 3]) -> Option<CitadelModuleId> {
        if !self.has_active_personal_vehicle() {
            return None;
        }
        for &m in &CitadelModuleId::DISCOVERABLE_OUTER {
            if self.is_discovered(m) {
                continue;
            }
            let spec = m.spec();
            if vec3_dist(pos, spec.world_pos) <= spec.discovery_radius_m {
                self.discovered_mask |= m.bit();
                return Some(m);
            }
        }
        None
    }

    /// Builds the 2D tactical map node list for HUD rendering and orbital terminal displays.
    pub fn build_tactical_map(&self, bounds: OrbitalMapBounds) -> [OrbitalMapNode; 8] {
        let mut out = [OrbitalMapNode {
            id: CitadelModuleId::Residential082,
            map_x: 0.0,
            map_y: 0.0,
            elevation_m: 0.0,
            discovered: false,
            reachable: false,
            tsf_hangar_open: false,
        }; 8];
        for (i, &id) in CitadelModuleId::ALL.iter().enumerate() {
            let spec = id.spec();
            let (map_x, map_y) = bounds.project_xz(spec.world_pos);
            out[i] = OrbitalMapNode {
                id,
                map_x,
                map_y,
                elevation_m: spec.world_pos[1],
                discovered: self.is_discovered(id),
                reachable: self.can_reach_module(id),
                tsf_hangar_open: spec.has_tsf_hq_hangar && self.tsf_hangar_unlocked,
            };
        }
        out
    }
}

// --- Runner Global Read/Write Helpers (Signed i8 Rep + Raw u8 Bitmasks/Counters) -----------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

/// Reads a raw unsigned `u8` global from `GLOBALVARS.res`.
pub fn get_u8_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

/// Writes a raw unsigned `u8` global to `GLOBALVARS.res`.
pub fn set_u8_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Reads a locked cross-swarm signed `i8` faction reputation global (`0 = Neutral`, `-100..=+100`).
pub fn get_rep_i8(runner: &Runner, key: &str) -> i8 {
    (get_u8_global(runner, key) as i8).clamp(-100, 100)
}

/// Applies a clamped delta to a locked cross-swarm signed `i8` faction reputation global,
/// routing through `faction_bridge::adjust_rep_with_notice` so the strict post-droid-rescue
/// activation gate and White/Black Flag HUD popups apply uniformly.
pub fn adjust_rep_i8(runner: &mut Runner, key: &str, delta: i8) -> i8 {
    if let Some(faction) = crate::faction_bridge::FactionId::from_global_key(key) {
        return crate::faction_bridge::adjust_rep_with_notice(runner, faction, delta, "").new_score;
    }
    let cur = get_rep_i8(runner, key);
    let next = (cur as i16 + delta as i16).clamp(-100, 100) as i8;
    set_u8_global(runner, key, next as u8);
    next
}

/// Ensures all Citadel Orbital Grid globals exist and initializes baseline starting values once.
pub fn ensure_globals(runner: &mut Runner) {
    for g in ALL_CITADEL_GLOBAL_KEYS {
        ensure_number_global(runner, g);
    }
    if get_u8_global(runner, GLOBAL_CIT_INIT) == 0 {
        set_u8_global(runner, GLOBAL_CIT_INIT, 1);
        let cur_mods = get_u8_global(runner, GLOBAL_CIT_MODS);
        set_u8_global(runner, GLOBAL_CIT_MODS, cur_mods | CANON_MODULES_MASK);
        if get_u8_global(runner, GLOBAL_CIT_PROSP) == 0 {
            set_u8_global(runner, GLOBAL_CIT_PROSP, BASELINE_PROSPERITY);
        }
    }
}

/// Reads the full [`CitadelOrbitalState`] snapshot directly from `Server`'s `GLOBALVARS.res`.
pub fn read_orbital_state_server(server: &crate::server::Server) -> CitadelOrbitalState {
    let get_u8 = |name: &str| globals::get_value_number(&server.globals, name.as_bytes()).1;
    let get_rep = |key: &str| (get_u8(key) as i8).clamp(-100, 100);
    let raw_mods = get_u8(GLOBAL_CIT_MODS);
    let discovered_mask = raw_mods | CANON_MODULES_MASK;
    let active_vehicle = OrbitalVehicleId::from_u8(get_u8(GLOBAL_CIT_VEH));
    let owned_vehicles_mask = get_u8(GLOBAL_CIT_VEH_OWN);
    let upgrades = VehicleUpgrades {
        engine_tier: get_u8(GLOBAL_CIT_V_ENG).min(MAX_UPGRADE_TIER),
        weapon_tier: get_u8(GLOBAL_CIT_V_WPN).min(MAX_UPGRADE_TIER),
        shield_tier: get_u8(GLOBAL_CIT_V_SHD).min(MAX_UPGRADE_TIER),
        ecm_tier: get_u8(GLOBAL_CIT_V_ECM).min(MAX_UPGRADE_TIER),
    };
    let raw_prosp = get_u8(GLOBAL_CIT_PROSP);
    let prosperity = if raw_prosp == 0 && get_u8(GLOBAL_CIT_INIT) == 0 {
        BASELINE_PROSPERITY
    } else {
        raw_prosp.min(100)
    };
    let tsf_hangar_unlocked =
        get_u8(GLOBAL_TSF_HAIL_DONE) > 0 || get_u8(GLOBAL_CIT_TSF_OPEN) > 0;

    CitadelOrbitalState {
        discovered_mask,
        active_vehicle,
        owned_vehicles_mask,
        upgrades,
        prosperity,
        republic_invest_tier: get_u8(GLOBAL_CIT_INV_REP).min(MAX_INVESTMENT_TIER),
        exchange_invest_tier: get_u8(GLOBAL_CIT_INV_EXC).min(MAX_INVESTMENT_TIER),
        tsf_ops_completed: get_u8(GLOBAL_CIT_TSF_OPS),
        exchange_ops_completed: get_u8(GLOBAL_CIT_EXC_OPS),
        escort_ops_completed: get_u8(GLOBAL_CIT_ESC_OPS),
        tsf_hangar_unlocked,
        rep_tsf: get_rep(GLOBAL_REP_TSF),
        rep_exchange: get_rep(GLOBAL_REP_EXCH),
        rep_ithorians: get_rep(GLOBAL_REP_ITHOR),
        rep_czerka: get_rep(GLOBAL_REP_CZERKA),
        rep_republic: get_rep(GLOBAL_REP_REPUB),
        rep_hutts: get_rep(GLOBAL_REP_HUTTS),
    }
}

/// Reads the full [`CitadelOrbitalState`] snapshot directly from `Runner`'s `GLOBALVARS.res`.
pub fn read_orbital_state(runner: &Runner) -> CitadelOrbitalState {
    read_orbital_state_server(&runner.server)
}

/// Writes the owned orbital fields of [`CitadelOrbitalState`] back to `Runner`'s `GLOBALVARS.res`.
pub fn write_orbital_state(runner: &mut Runner, state: &CitadelOrbitalState) {
    ensure_globals(runner);
    set_u8_global(
        runner,
        GLOBAL_CIT_MODS,
        state.discovered_mask | CANON_MODULES_MASK,
    );
    set_u8_global(runner, GLOBAL_CIT_VEH, state.active_vehicle as u8);
    set_u8_global(runner, GLOBAL_CIT_VEH_OWN, state.owned_vehicles_mask);
    let u = state.upgrades.clamped();
    set_u8_global(runner, GLOBAL_CIT_V_ENG, u.engine_tier);
    set_u8_global(runner, GLOBAL_CIT_V_WPN, u.weapon_tier);
    set_u8_global(runner, GLOBAL_CIT_V_SHD, u.shield_tier);
    set_u8_global(runner, GLOBAL_CIT_V_ECM, u.ecm_tier);
    set_u8_global(runner, GLOBAL_CIT_PROSP, state.prosperity.min(100));
    set_u8_global(
        runner,
        GLOBAL_CIT_INV_REP,
        state.republic_invest_tier.min(MAX_INVESTMENT_TIER),
    );
    set_u8_global(
        runner,
        GLOBAL_CIT_INV_EXC,
        state.exchange_invest_tier.min(MAX_INVESTMENT_TIER),
    );
    set_u8_global(runner, GLOBAL_CIT_TSF_OPS, state.tsf_ops_completed);
    set_u8_global(runner, GLOBAL_CIT_EXC_OPS, state.exchange_ops_completed);
    set_u8_global(runner, GLOBAL_CIT_ESC_OPS, state.escort_ops_completed);
}

/// Error returned when purchasing a personal orbital vehicle, upgrade, or trade investment fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CitadelPurchaseError {
    AlreadyOwned,
    NotPurchasable,
    InsufficientCredits { required: u32, available: u32 },
    StandingRequired { gate: VehicleStandingGate },
    NoPersonalVehicleOwned,
    AlreadyMaxTier,
}

/// Reads the Exile's current Republic credit balance (matching `phase_d.rs::pc_gold`).
pub fn pc_credits(runner: &Runner) -> u32 {
    if let Some(table) = runner.server.party.table.as_ref() {
        return table.credits.clamp(0, 999_999_999) as u32;
    }
    crate::disturbances::exile_pc(runner)
        .and_then(|id| runner.creature_of(id))
        .map_or(0, |c| c.data.gold)
}

/// Adjusts the Exile's Republic credit balance across both `PARTYTABLE.res` and the PC creature.
pub fn adjust_pc_credits(runner: &mut Runner, delta: i32) -> bool {
    if let Some(table) = runner.server.party.table.as_mut() {
        let cur = table.credits.clamp(0, 999_999_999);
        if delta < 0 {
            let cost = i64::from(-delta);
            if cur < cost {
                return false;
            }
            table.credits = cur - cost;
        } else {
            table.credits = cur.saturating_add(i64::from(delta)).min(999_999_999);
        }
        let synced = table.credits as u32;
        if let Some(exile) = crate::disturbances::exile_pc(runner)
            && let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.gold = synced;
        }
        return true;
    }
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
        c.data.gold = c.data.gold.saturating_add(delta as u32).min(999_999_999);
    }
    true
}

/// Purchases a personal orbital craft using Republic credits, marks it owned, and
/// sets it as the active vehicle (automatically discovering Module 074 if bought there).
pub fn purchase_vehicle(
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
    let cost = st.effective_vehicle_price(vehicle);
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    let _ = adjust_pc_credits(runner, -(cost as i32));
    st.owned_vehicles_mask |= bit;
    st.active_vehicle = vehicle;
    // Buying your first craft puts Outer Trade Concourse 074 on your nav-computer immediately.
    st.discovered_mask |= CitadelModuleId::OuterTrade074.bit();
    write_orbital_state(runner, &st);
    Ok(cost)
}

/// Switches the active orbital craft to any already-owned model (or back to Public Rapid Transit).
pub fn select_vehicle(runner: &mut Runner, vehicle: OrbitalVehicleId) -> bool {
    ensure_globals(runner);
    let mut st = read_orbital_state(runner);
    if !st.owns_vehicle(vehicle) {
        return false;
    }
    st.active_vehicle = vehicle;
    write_orbital_state(runner, &st);
    true
}

/// Purchases the next upgrade tier (`0 -> 1 -> 2 -> 3`) for a personal vehicle subsystem.
pub fn purchase_upgrade(
    runner: &mut Runner,
    slot: VehicleUpgradeSlot,
) -> Result<(u8, u32), CitadelPurchaseError> {
    ensure_globals(runner);
    let mut st = read_orbital_state(runner);
    if !st.owns_any_personal_vehicle() {
        return Err(CitadelPurchaseError::NoPersonalVehicleOwned);
    }
    let cur_tier = match slot {
        VehicleUpgradeSlot::Engine => st.upgrades.engine_tier,
        VehicleUpgradeSlot::Weapon => st.upgrades.weapon_tier,
        VehicleUpgradeSlot::Shield => st.upgrades.shield_tier,
        VehicleUpgradeSlot::Ecm => st.upgrades.ecm_tier,
    };
    let Some(base_cost) = VehicleUpgrades::next_tier_cost(cur_tier) else {
        return Err(CitadelPurchaseError::AlreadyMaxTier);
    };
    let disc = st.prosperity_tier().yard_discount_pct();
    let cost = base_cost - (base_cost * disc) / 100;
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    let _ = adjust_pc_credits(runner, -(cost as i32));
    let next_tier = cur_tier + 1;
    match slot {
        VehicleUpgradeSlot::Engine => st.upgrades.engine_tier = next_tier,
        VehicleUpgradeSlot::Weapon => st.upgrades.weapon_tier = next_tier,
        VehicleUpgradeSlot::Shield => st.upgrades.shield_tier = next_tier,
        VehicleUpgradeSlot::Ecm => st.upgrades.ecm_tier = next_tier,
    }
    write_orbital_state(runner, &st);
    Ok((next_tier, cost))
}

/// Invests credits into Citadel Station's commercial expansion via either the Republic or Exchange.
/// Boosts `PR_CIT_PROSP`, adjusts locked signed-`i8` faction rep, and nudges `phase_d` economy globals.
pub fn invest_citadel_trade_hub(
    runner: &mut Runner,
    sponsor: TradeSponsor,
) -> Result<(u8, u8), CitadelPurchaseError> {
    ensure_globals(runner);
    let mut st = read_orbital_state(runner);
    let cur_tier = match sponsor {
        TradeSponsor::Republic => st.republic_invest_tier,
        TradeSponsor::Exchange => st.exchange_invest_tier,
    };
    let Some(cost) = TradeSponsor::tier_cost(cur_tier) else {
        return Err(CitadelPurchaseError::AlreadyMaxTier);
    };
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(CitadelPurchaseError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    let _ = adjust_pc_credits(runner, -(cost as i32));
    let next_tier = cur_tier + 1;
    let prosp_gain: u8 = match sponsor {
        TradeSponsor::Republic => {
            st.republic_invest_tier = next_tier;
            let _ = adjust_rep_i8(runner, GLOBAL_REP_REPUB, 6);
            let _ = adjust_rep_i8(runner, GLOBAL_REP_TSF, 3);
            // Synergy with Phase D Republic Stability & Economy globals
            let stab = get_u8_global(runner, GLOBAL_REP_STABILITY);
            set_u8_global(runner, GLOBAL_REP_STABILITY, stab.saturating_add(4).min(100));
            let econ_r = get_u8_global(runner, GLOBAL_ECON_REPUBLIC);
            set_u8_global(runner, GLOBAL_ECON_REPUBLIC, econ_r.saturating_add(5).min(100));
            14
        }
        TradeSponsor::Exchange => {
            st.exchange_invest_tier = next_tier;
            let _ = adjust_rep_i8(runner, GLOBAL_REP_EXCH, 7);
            let _ = adjust_rep_i8(runner, GLOBAL_REP_TSF, -3);
            let econ_e = get_u8_global(runner, GLOBAL_ECON_EXCHANGE);
            set_u8_global(runner, GLOBAL_ECON_EXCHANGE, econ_e.saturating_add(6).min(100));
            16
        }
    };
    st.prosperity = st.prosperity.saturating_add(prosp_gain).min(100);
    write_orbital_state(runner, &st);
    Ok((next_tier, st.prosperity))
}

/// Applies the outcome of a completed Citadel orbital flight/mission back into `Runner`.
/// Returns the Republic credit payout awarded (`0` on failure or passive free-roam).
pub fn apply_mission_result(runner: &mut Runner, res: CitadelMissionResult) -> u32 {
    ensure_globals(runner);
    let mut st = read_orbital_state(runner);
    st.discovered_mask |= res.discovered_mask | CANON_MODULES_MASK;

    let mut credits_awarded: u32 = 0;

    if res.succeeded {
        match res.kind {
            CitadelMissionKind::PublicTransitHop { .. }
            | CitadelMissionKind::FreeRoamDiscovery => {
                // Discovering brand-new outer modules gives a modest survey/navigation stipend.
                let prev_count = get_u8_global(runner, GLOBAL_CIT_MODS).count_ones();
                let new_count = st.discovered_mask.count_ones();
                if new_count > prev_count {
                    credits_awarded = (new_count - prev_count) * 150;
                }
            }
            CitadelMissionKind::TsfInterdictionPatrol => {
                if res.runners_disabled.saturating_add(res.runners_destroyed) > 0 {
                    st.tsf_ops_completed = st.tsf_ops_completed.saturating_add(1);
                    let disable_bonus = (res.runners_disabled as u32) * 220;
                    let kill_payout = (res.runners_destroyed as u32) * 90;
                    credits_awarded = 350 + disable_bonus + kill_payout;
                    let tsf_rep: i8 = 6 + (res.runners_disabled as i8).min(4) * 2;
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_TSF, tsf_rep);
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_EXCH, -6);
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_REPUB, 3);
                    st.prosperity = st.prosperity.saturating_add(5).min(100);
                }
            }
            CitadelMissionKind::ExchangeContrabandRun => {
                if res.docked_module.is_some() {
                    st.exchange_ops_completed = st.exchange_ops_completed.saturating_add(1);
                    let stealth_bonus = if res.peak_sensor_heat < 45 { 300 } else { 0 };
                    credits_awarded = 650 + stealth_bonus;
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_EXCH, 8);
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_HUTTS, 3);
                    let tsf_penalty: i8 = if res.peak_sensor_heat >= 80 { -8 } else { -3 };
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_TSF, tsf_penalty);
                    st.prosperity = st.prosperity.saturating_add(4).min(100);
                }
            }
            CitadelMissionKind::TradeHubEscort => {
                if res.convoy_hull_pct > 0 {
                    st.escort_ops_completed = st.escort_ops_completed.saturating_add(1);
                    let hull_bonus = if res.convoy_hull_pct >= 80 { 300 } else { 100 };
                    credits_awarded = 500 + hull_bonus;
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_REPUB, 6);
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_TSF, 4);
                    let _ = adjust_rep_i8(runner, GLOBAL_REP_ITHOR, 3);
                    st.prosperity = st.prosperity.saturating_add(8).min(100);
                    let stab = get_u8_global(runner, GLOBAL_REP_STABILITY);
                    set_u8_global(runner, GLOBAL_REP_STABILITY, stab.saturating_add(2).min(100));
                }
            }
        }
    }

    if credits_awarded > 0 {
        let _ = adjust_pc_credits(runner, credits_awarded as i32);
    }
    write_orbital_state(runner, &st);
    credits_awarded
}

// =================================================================================================
// 5. Pure-ASCII Orbital Grid Dossier & Vehicle Yard Catalog Formatters
// =================================================================================================

/// Concise pure-ASCII Citadel Cycles assessment connecting centralized orbital traffic and
/// TSF patrol sweeps to pre-Mandalorian Republic supply-chokepoint vulnerability.
/// Consumed live by [`format_orbital_grid_report`] and `telos_tsf_dispatch` (Officer Mei-Lin Korr).
pub const fn orbital_cycle_chokepoint_brief(prosperity: u8, tsf_ops: u8) -> &'static str {
    if prosperity >= 60 && tsf_ops >= 2 {
        "High traffic and purged outer lanes turn Citadel into a thriving hub, yet concentrating every supply corridor on one ring repeats the pre-Mandalorian choke point that drew the last war."
    } else if prosperity >= 60 {
        "Commercial volume is surging across the outer ring, concentrating credits and shipping on one station before TSF patrol strength has closed the blind spots."
    } else if tsf_ops >= 1 {
        "Patrol sweeps have cleared the inner lanes, though rebuilding a single orbital bottleneck still hands the next Outer Rim fleet one clean target."
    } else {
        "Rationed traffic keeps Citadel quiet for now, yet the Republic is already funneling Telos's recovery through one exposed orbital spine just as it did before the Mandalorians struck."
    }
}

/// Concise pure-ASCII galactic economic-cycle assessment connecting Module 074 vehicle traffic
/// (`PR_CIT_PROSP`) and Republic vs Exchange sponsorship to recurring Rim boom-and-crash cycles.
/// Consumed live by [`format_vehicle_yard_catalog`] and `citadel_hangar_shop` (Daro Talin).
pub const fn trade_cycle_pressure_brief(prosperity: u8, rep_tier: u8, exch_tier: u8) -> &'static str {
    if exch_tier > rep_tier && prosperity >= 50 {
        "Syndicate capital has surged Module 074 ahead of schedule, repeating the Rim boom-and-crash cycle where black-market liquidity outruns the hulls and law meant to hold it."
    } else if rep_tier > exch_tier && prosperity >= 50 {
        "Republic charters have steadied Module 074's trade lanes, yet every postwar freight boom still prices out local yards the moment the next Core crisis recalls the fleet."
    } else if prosperity >= 60 {
        "Full docking boards mask the oldest Rim pattern: credits flood an orbital hub after a war, drive pilots to buy speed and armor, and vanish overnight when the next blockade hits."
    } else {
        "Thin postwar margins keep Module 074 scraping by, waiting for the same cycle of frontier boom, syndicate siphon, and sudden collapse that emptied these bays after Malachor."
    }
}

/// Formats a concise pure-ASCII orbital grid status report suitable for terminal UI or datapads.
pub fn format_orbital_grid_report(state: &CitadelOrbitalState) -> String {
    let tier = state.prosperity_tier();
    let stats = state.active_stats();
    let mut s = format!(
        "CITADEL STATION LOCAL ORBITAL GRID -- {} ({}%)\nActive Craft: {} (Cruise {:.0} km/h | Boost {:.0} km/h)\nDiscovered Modules: {}/8\n",
        tier.label(),
        state.prosperity,
        state.active_vehicle.spec().name,
        stats.cruise_kmh(),
        stats.boost_kmh(),
        state.discovered_count(),
    );
    let embargo = state.embargo_routing();
    if embargo.embargo_active {
        s.push_str(&format!(
            "TSF Docking Embargo: ACTIVE (Mod 126 DENIED -> Default Alt Port: {})\n",
            state.resolved_telos_dock_port().label(),
        ));
    }
    for &m in &CitadelModuleId::ALL {
        let spec = m.spec();
        let status = if embargo.embargo_active && m == CitadelModuleId::Docking126 {
            "TSF EMBARGO -- DENIED"
        } else if embargo.embargo_active
            && matches!(
                m,
                CitadelModuleId::CzerkaVault063
                    | CitadelModuleId::IthorianRelay118
                    | CitadelModuleId::UndercitySalvage099
            )
            && state.can_dock_at_module(m)
        {
            "EMBARGO ALT PORT OPEN"
        } else if state.is_discovered(m) {
            if spec.has_tsf_hq_hangar && state.tsf_hangar_unlocked {
                "OPEN [TSF HANGAR ONLINE]"
            } else {
                "CHARTED"
            }
        } else if state.can_reach_module(m) {
            "UNCHARTED (IN SENSOR RANGE)"
        } else {
            "LOCKED (PERSONAL CRAFT REQUIRED)"
        };
        let dist_hub = module_distance_m(CitadelModuleId::Entertainment081, m);
        s.push_str(&format!(
            "  - {} {} | {:.0} m from Hub 081 | {}\n",
            spec.code, spec.name, dist_hub, status
        ));
    }
    s.push_str(&format!(
        "Orbital Supply Assessment: {}\n",
        orbital_cycle_chokepoint_brief(state.prosperity, state.tsf_ops_completed)
    ));
    s
}

/// Formats the Module 074 Vehicle Yard catalog in pure ASCII with standing gates and pricing.
pub fn format_vehicle_yard_catalog(state: &CitadelOrbitalState) -> String {
    let mut s = String::from("MODULE 074 -- OUTER TRADE CONCOURSE VEHICLE YARD\n");
    for &v in &OrbitalVehicleId::PURCHASABLE {
        let spec = v.spec();
        let price = state.effective_vehicle_price(v);
        let tag = if state.owns_vehicle(v) {
            if state.active_vehicle == v {
                "ACTIVE"
            } else {
                "OWNED"
            }
        } else if state.meets_vehicle_standing(v) {
            "AVAILABLE"
        } else {
            "STANDING LOCKED"
        };
        s.push_str(&format!(
            "  [{}] {} ({}) -- {} cr | Cruise {:.0} km/h | Boost {:.0} km/h\n",
            tag,
            spec.name,
            spec.role,
            price,
            spec.base_cruise_kmh(),
            spec.base_boost_kmh(),
        ));
    }
    s.push_str(&format!(
        "Yard Supply Note: {}\n",
        trade_cycle_pressure_brief(
            state.prosperity,
            state.republic_invest_tier,
            state.exchange_invest_tier,
        )
    ));
    s
}

// =================================================================================================
// 6. Unified Orbital Launch Queue Contract (`window.rs` / `playsim.rs` Integration Bridge)
// =================================================================================================

/// Unified one-shot Citadel Local Orbital Flight launch request aggregated across `202tel` TSF
/// Shuttle Hangar (`telos_tsf_dispatch`), Module 074 Vehicle Yard / Rapid Transit Kiosk
/// (`citadel_hangar_shop`), and direct orbital mission dispatchers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingOrbitalLaunch {
    pub kind: CitadelMissionKind,
    pub origin: CitadelModuleId,
    /// When launched for a TSF Anti-Smuggling Patrol Warrant (`1` or `2`), records which warrant
    /// triggered the sortie so post-flight debrief/payout telemetry stays cleanly linked.
    pub tsf_warrant: Option<u8>,
}

static PENDING_ORBITAL_LAUNCH: std::sync::Mutex<Option<PendingOrbitalLaunch>> =
    std::sync::Mutex::new(None);

/// Enqueues a one-shot Citadel Local Orbital Flight launch request for the runtime overlay loop.
pub fn queue_pending_orbital_launch(req: PendingOrbitalLaunch) {
    if let Ok(mut slot) = PENDING_ORBITAL_LAUNCH.lock() {
        *slot = Some(req);
    }
}

fn map_shop_launch(req: crate::citadel_hangar_shop::ShopOrbitalLaunch) -> Option<PendingOrbitalLaunch> {
    use crate::citadel_hangar_shop::ShopOrbitalLaunch;
    match req {
        ShopOrbitalLaunch::None => None,
        ShopOrbitalLaunch::FreeRoamFromKiosk => Some(PendingOrbitalLaunch {
            kind: CitadelMissionKind::FreeRoamDiscovery,
            origin: CitadelModuleId::Entertainment081,
            tsf_warrant: None,
        }),
        ShopOrbitalLaunch::FreeRoamFromYard | ShopOrbitalLaunch::YardTestFlight => {
            Some(PendingOrbitalLaunch {
                kind: CitadelMissionKind::FreeRoamDiscovery,
                origin: CitadelModuleId::OuterTrade074,
                tsf_warrant: None,
            })
        }
    }
}

/// Peeks the next pending orbital launch without consuming any queue (for diagnostics/tests).
pub fn peek_any_pending_orbital_launch() -> Option<PendingOrbitalLaunch> {
    if let Ok(slot) = PENDING_ORBITAL_LAUNCH.lock()
        && let Some(req) = *slot
    {
        return Some(req);
    }
    if let Some(req) = map_tsf_launch_code(crate::telos_tsf_dispatch::peek_pending_tsf_patrol_launch()) {
        return Some(req);
    }
    map_shop_launch(crate::citadel_hangar_shop::peek_pending_shop_orbital_launch())
}

fn map_tsf_launch_code(code: u8) -> Option<PendingOrbitalLaunch> {
    match code {
        crate::telos_tsf_dispatch::LAUNCH_HANGAR_FREE_ROAM => Some(PendingOrbitalLaunch {
            kind: CitadelMissionKind::FreeRoamDiscovery,
            origin: CitadelModuleId::Entertainment081,
            tsf_warrant: None,
        }),
        crate::telos_tsf_dispatch::LAUNCH_PATROL_WARRANT_1 => Some(PendingOrbitalLaunch {
            kind: CitadelMissionKind::TsfInterdictionPatrol,
            origin: CitadelModuleId::Entertainment081,
            tsf_warrant: Some(1),
        }),
        crate::telos_tsf_dispatch::LAUNCH_PATROL_WARRANT_2 => Some(PendingOrbitalLaunch {
            kind: CitadelMissionKind::TsfInterdictionPatrol,
            origin: CitadelModuleId::Entertainment081,
            tsf_warrant: Some(2),
        }),
        _ => None,
    }
}

/// Consumes any pending Citadel Local Orbital Flight launch queued from `citadel_orbital`,
/// `202tel` TSF Shuttle Hangar (`telos_tsf_dispatch::take_pending_tsf_patrol_launch`), or
/// Module 074 Vehicle Yard / `200_info_term` Rapid Transit kiosk
/// (`citadel_hangar_shop::take_pending_shop_orbital_launch`).
pub fn take_any_pending_orbital_launch() -> Option<PendingOrbitalLaunch> {
    if let Ok(mut slot) = PENDING_ORBITAL_LAUNCH.lock()
        && let Some(req) = slot.take()
    {
        return Some(req);
    }
    if let Some(code) = crate::telos_tsf_dispatch::take_pending_tsf_patrol_launch()
        && let Some(req) = map_tsf_launch_code(code)
    {
        return Some(req);
    }
    let shop = crate::citadel_hangar_shop::take_pending_shop_orbital_launch()?;
    map_shop_launch(shop)
}

// =================================================================================================
// Unit Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_test_runner(gold: u32) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = "202tel".to_string();
        server.module.entry_area = "202tel".to_string();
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
    fn all_global_keys_are_within_21_ascii_bytes_and_resrefs_within_16_lowercase() {
        for key in ALL_CITADEL_GLOBAL_KEYS {
            assert!(
                !key.is_empty() && key.len() <= 21,
                "global key `{key}` exceeds 21 bytes ({})",
                key.len()
            );
            assert!(key.is_ascii(), "global key `{key}` must be pure ASCII");
        }
        for resref in ALL_CITADEL_RESREFS {
            assert!(
                !resref.is_empty() && resref.len() <= 16,
                "resref `{resref}` exceeds 16 bytes ({})",
                resref.len()
            );
            assert!(
                resref
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "resref `{resref}` must be lowercase ASCII/digits/underscore"
            );
        }
    }

    #[test]
    fn all_prose_and_labels_are_strictly_pure_ascii() {
        for spec in &CITADEL_MODULES {
            assert!(spec.code.is_ascii());
            assert!(spec.name.is_ascii());
            assert!(spec.short_label.is_ascii());
            assert!(spec.summary.is_ascii());
        }
        for v in &VEHICLE_CATALOG {
            assert!(v.manufacturer.is_ascii());
            assert!(v.name.is_ascii());
            assert!(v.callsign_tag.is_ascii());
            assert!(v.role.is_ascii());
            assert!(v.lore_blurb.is_ascii());
        }
        for lane in orbital_traffic_lanes() {
            assert!(lane.name.is_ascii());
        }
        let st = CitadelOrbitalState::default();
        assert!(format_orbital_grid_report(&st).is_ascii());
        assert!(format_vehicle_yard_catalog(&st).is_ascii());
    }

    #[test]
    fn canon_rapid_transit_topology_matches_entertainment_081_central_hub() {
        // Residential 082 connects ONLY to Entertainment 081 and has elevator to shuttle pad!
        assert!(CitadelModuleId::Residential082.spec().elevator_to_shuttle_pad);
        assert_eq!(
            public_transit_neighbors(CitadelModuleId::Residential082),
            &[CitadelModuleId::Entertainment081]
        );
        // Entertainment 081 connects bidirectionally to BOTH Residential 082 and Docking 126 + hosts TSF HQ Hangar!
        assert!(CitadelModuleId::Entertainment081.spec().has_tsf_hq_hangar);
        assert!(CitadelModuleId::Entertainment081.spec().tsf_hangar_world_pos().is_some());
        assert_eq!(
            public_transit_neighbors(CitadelModuleId::Entertainment081),
            &[CitadelModuleId::Residential082, CitadelModuleId::Docking126]
        );
        // Docking 126 connects ONLY to Entertainment 081.
        assert_eq!(
            public_transit_neighbors(CitadelModuleId::Docking126),
            &[CitadelModuleId::Entertainment081]
        );
        // Traveling Residential 082 -> Docking 126 via public transit MUST transfer at Entertainment 081!
        assert_eq!(
            public_transit_route(CitadelModuleId::Residential082, CitadelModuleId::Docking126),
            Some(vec![
                CitadelModuleId::Residential082,
                CitadelModuleId::Entertainment081,
                CitadelModuleId::Docking126,
            ])
        );
        // None of the 5 outer modules are reachable via public rapid transit.
        for outer in CitadelModuleId::DISCOVERABLE_OUTER {
            assert!(public_transit_neighbors(outer).is_empty());
            assert_eq!(public_transit_route(CitadelModuleId::Entertainment081, outer), None);
        }
        // Canon sub-area mapping: 208tel (Bumani Exchange) and 209tel (Czerka Offices) branch off
        // 203tel Residential 082 East, while 201tel is Docking Module 126.
        assert_eq!(
            CitadelModuleId::from_game_module("208tel"),
            Some(CitadelModuleId::Residential082)
        );
        assert_eq!(
            CitadelModuleId::from_game_module("209tel"),
            Some(CitadelModuleId::Residential082)
        );
        assert_eq!(
            CitadelModuleId::from_game_module("201tel"),
            Some(CitadelModuleId::Docking126)
        );
        assert!(
            CitadelModuleId::Residential082
                .spec()
                .associated_areas
                .contains(&"208tel")
        );
        assert!(
            CitadelModuleId::Residential082
                .spec()
                .associated_areas
                .contains(&"209tel")
        );
        assert_eq!(CitadelModuleId::Docking126.spec().associated_areas, &["201tel"]);
    }

    #[test]
    fn modules_have_realistic_orbital_separations_and_valid_map_projections() {
        // Every distinct module pair must be separated by at least 900 m (realistic orbital scale,
        // never overlapping props!) and fit cleanly within the local orbital grid (< 4.5 km).
        for i in 0..CitadelModuleId::ALL.len() {
            for j in (i + 1)..CitadelModuleId::ALL.len() {
                let a = CitadelModuleId::ALL[i];
                let b = CitadelModuleId::ALL[j];
                let d = module_distance_m(a, b);
                assert!(
                    (900.0..=4500.0).contains(&d),
                    "unrealistic separation between {:?} and {:?}: {d:.1} m",
                    a,
                    b
                );
            }
        }
        // Tactical map nodes must all fall cleanly inside (0.0..1.0) without clipping edges.
        let st = CitadelOrbitalState::default();
        let nodes = st.build_tactical_map(OrbitalMapBounds::STANDARD);
        for node in nodes {
            assert!(
                node.map_x > 0.02 && node.map_x < 0.98 && node.map_y > 0.02 && node.map_y < 0.98,
                "module {:?} map coords clipped: ({}, {})",
                node.id,
                node.map_x,
                node.map_y
            );
        }
    }

    #[test]
    fn outer_modules_locked_until_personal_vehicle_owned_then_discoverable() {
        let mut r = make_test_runner(5000);
        ensure_globals(&mut r);
        let st0 = read_orbital_state(&r);
        assert_eq!(st0.active_vehicle, OrbitalVehicleId::PublicRapidTransit);
        assert!(!st0.owns_any_personal_vehicle());
        assert_eq!(st0.discovered_count(), 3);
        assert!(st0.can_reach_module(CitadelModuleId::Residential082));
        assert!(st0.can_reach_module(CitadelModuleId::Entertainment081));
        assert!(st0.can_reach_module(CitadelModuleId::Docking126));
        assert!(!st0.can_reach_module(CitadelModuleId::UndercitySalvage099));

        // Buy the Corellian CX-9 Orbital Muscle Car!
        let spent = purchase_vehicle(&mut r, OrbitalVehicleId::CorellianCx9)
            .expect("CX-9 should be purchasable with 5000 cr");
        assert_eq!(spent, 3400);
        assert_eq!(pc_credits(&r), 1600);

        let mut st1 = read_orbital_state(&r);
        assert_eq!(st1.active_vehicle, OrbitalVehicleId::CorellianCx9);
        assert!(st1.has_active_personal_vehicle());
        assert!(st1.is_discovered(CitadelModuleId::OuterTrade074));
        assert!(st1.can_reach_module(CitadelModuleId::UndercitySalvage099));

        // Flying near Module 099 discovers it cleanly.
        let near_099 = vec3_add(
            CitadelModuleId::UndercitySalvage099.spec().world_pos,
            [120.0, 0.0, -80.0],
        );
        assert_eq!(
            st1.check_discovery_at(near_099),
            Some(CitadelModuleId::UndercitySalvage099)
        );
        assert!(st1.is_discovered(CitadelModuleId::UndercitySalvage099));
        // Second check at same spot returns None (idempotent).
        assert_eq!(st1.check_discovery_at(near_099), None);
    }

    #[test]
    fn faction_standing_gates_tsf_exchange_and_ithorian_vehicles_using_signed_i8_schema() {
        let mut r = make_test_runner(20_000);
        ensure_globals(&mut r);
        set_u8_global(&mut r, crate::faction_bridge::GLOBAL_REP_UNLOCKED, 1);

        // At Neutral (0), faction vehicles are locked.
        assert_eq!(
            purchase_vehicle(&mut r, OrbitalVehicleId::TsfAegisIv),
            Err(CitadelPurchaseError::StandingRequired {
                gate: VehicleStandingGate::TsfStanding
            })
        );
        assert_eq!(
            purchase_vehicle(&mut r, OrbitalVehicleId::ExchangeViperK),
            Err(CitadelPurchaseError::StandingRequired {
                gate: VehicleStandingGate::ExchangeOrHuttStanding
            })
        );
        assert_eq!(
            purchase_vehicle(&mut r, OrbitalVehicleId::IthorianVerdant7),
            Err(CitadelPurchaseError::StandingRequired {
                gate: VehicleStandingGate::IthorianStanding
            })
        );

        // Negative signed i8 standing (-30) must stay locked (never misread as unsigned 226!).
        assert_eq!(adjust_rep_i8(&mut r, GLOBAL_REP_TSF, -30), -30);
        assert_eq!(
            purchase_vehicle(&mut r, OrbitalVehicleId::TsfAegisIv),
            Err(CitadelPurchaseError::StandingRequired {
                gate: VehicleStandingGate::TsfStanding
            })
        );

        // Unlock TSF Hangar + bring TSF standing to +15 -> unlocks TSF Aegis-IV!
        set_u8_global(&mut r, GLOBAL_TSF_HAIL_DONE, 1);
        assert_eq!(adjust_rep_i8(&mut r, GLOBAL_REP_TSF, 45), 15);
        assert!(purchase_vehicle(&mut r, OrbitalVehicleId::TsfAegisIv).is_ok());

        // Bring Hutt standing to +25 -> unlocks Exchange Viper-K!
        assert_eq!(adjust_rep_i8(&mut r, GLOBAL_REP_HUTTS, 25), 25);
        assert!(purchase_vehicle(&mut r, OrbitalVehicleId::ExchangeViperK).is_ok());

        // Bring Ithorian standing to +25 -> unlocks Ithorian Verdant-7!
        assert_eq!(adjust_rep_i8(&mut r, GLOBAL_REP_ITHOR, 25), 25);
        assert!(purchase_vehicle(&mut r, OrbitalVehicleId::IthorianVerdant7).is_ok());

        // Switching between owned craft works cleanly.
        assert!(select_vehicle(&mut r, OrbitalVehicleId::TsfAegisIv));
        assert_eq!(read_orbital_state(&r).active_vehicle, OrbitalVehicleId::TsfAegisIv);
    }

    #[test]
    fn vehicle_stats_distinct_and_upgrades_scale_speed_weapons_shields_and_ecm() {
        let base_u = VehicleUpgrades::default();
        let max_u = VehicleUpgrades {
            engine_tier: 3,
            weapon_tier: 3,
            shield_tier: 3,
            ecm_tier: 3,
        };

        let ts40 = EffectiveVehicleStats::compute(OrbitalVehicleId::CzerkaTs40, base_u);
        let cx9 = EffectiveVehicleStats::compute(OrbitalVehicleId::CorellianCx9, base_u);
        let aegis = EffectiveVehicleStats::compute(OrbitalVehicleId::TsfAegisIv, base_u);
        let viper = EffectiveVehicleStats::compute(OrbitalVehicleId::ExchangeViperK, base_u);
        let verd = EffectiveVehicleStats::compute(OrbitalVehicleId::IthorianVerdant7, base_u);

        // Corellian CX-9 is the fastest & most agile orbital muscle car!
        assert!(cx9.boost_kmh() > 950.0);
        assert!(cx9.boost_mps > ts40.boost_mps && cx9.boost_mps > aegis.boost_mps);
        assert!(cx9.accel_mps2 > viper.accel_mps2);
        // TSF Aegis-IV leads in hull + ion disable potency.
        assert!(aegis.max_hull > cx9.max_hull && aegis.ion_disable_power > viper.ion_disable_power);
        // Exchange Viper-K has the lowest stealth sensor signature.
        assert!(viper.sensor_signature < ts40.sensor_signature && viper.sensor_signature < aegis.sensor_signature);
        // Ithorian Verdant-7 leads in deflector shield pool & regeneration.
        assert!(verd.max_shield > aegis.max_shield && verd.shield_regen_per_s > cx9.shield_regen_per_s);

        // Upgrading CX-9 to Tier 3 across all slots measurably elevates every stat.
        let cx9_max = EffectiveVehicleStats::compute(OrbitalVehicleId::CorellianCx9, max_u);
        assert!(cx9_max.boost_kmh() > 1100.0);
        assert!(cx9_max.primary_damage > cx9.primary_damage * 1.45);
        assert!(cx9_max.max_shield > cx9.max_shield * 1.50);
        assert!(cx9_max.sensor_signature < cx9.sensor_signature);
        assert!(cx9_max.ecm_duration_s > cx9.ecm_duration_s);

        // Persistence round-trip via Runner upgrade purchase.
        let mut r = make_test_runner(10_000);
        purchase_vehicle(&mut r, OrbitalVehicleId::CzerkaTs40).unwrap();
        let (t1, cost1) = purchase_upgrade(&mut r, VehicleUpgradeSlot::Engine).unwrap();
        assert_eq!(t1, 1);
        assert_eq!(cost1, 550);
        assert_eq!(read_orbital_state(&r).upgrades.engine_tier, 1);
    }

    #[test]
    fn trade_hub_investments_and_missions_drive_prosperity_and_traffic_density() {
        let mut r = make_test_runner(15_000);
        ensure_globals(&mut r);
        set_u8_global(&mut r, crate::faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        assert_eq!(
            read_orbital_state(&r).prosperity_tier(),
            CitadelProsperityTier::AusterityReconstruction
        );
        assert_eq!(
            read_orbital_state(&r).prosperity_tier().traffic_density_count(),
            10
        );

        // Republic + Exchange investments escalate Citadel Station toward Galactic Trade Hub.
        let (_, p1) = invest_citadel_trade_hub(&mut r, TradeSponsor::Republic).unwrap();
        assert!(p1 >= 38);
        assert_eq!(get_rep_i8(&r, GLOBAL_REP_REPUB), 6);
        let (_, p2) = invest_citadel_trade_hub(&mut r, TradeSponsor::Exchange).unwrap();
        assert!(p2 >= 54);
        assert_eq!(get_rep_i8(&r, GLOBAL_REP_EXCH), 7);
        let (_, p3) = invest_citadel_trade_hub(&mut r, TradeSponsor::Republic).unwrap();
        let (_, p4) = invest_citadel_trade_hub(&mut r, TradeSponsor::Exchange).unwrap();
        assert!(p3 < p4 && p4 >= 84);

        // Completing a Trade Hub Escort pushes into GalacticTradeHub (38 traffic ships, 15% yard discount!).
        let payout = apply_mission_result(
            &mut r,
            CitadelMissionResult {
                kind: CitadelMissionKind::TradeHubEscort,
                succeeded: true,
                docked_module: Some(CitadelModuleId::OuterTrade074),
                discovered_mask: CitadelModuleId::OuterTrade074.bit(),
                runners_disabled: 0,
                runners_destroyed: 3,
                peak_sensor_heat: 0,
                convoy_hull_pct: 92,
            },
        );
        assert_eq!(payout, 800);
        let st = read_orbital_state(&r);
        assert_eq!(st.prosperity_tier(), CitadelProsperityTier::GalacticTradeHub);
        assert_eq!(st.prosperity_tier().traffic_density_count(), 38);
        assert_eq!(st.prosperity_tier().yard_discount_pct(), 15);
        assert_eq!(st.escort_ops_completed, 1);

        // TSF Interdiction Patrol with clean ion disables awards higher payout & TSF rep.
        let tsf_pay = apply_mission_result(
            &mut r,
            CitadelMissionResult {
                kind: CitadelMissionKind::TsfInterdictionPatrol,
                succeeded: true,
                docked_module: Some(CitadelModuleId::Entertainment081),
                discovered_mask: CitadelModuleId::TsfCheckpost132.bit(),
                runners_disabled: 3,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        );
        assert_eq!(tsf_pay, 350 + 660);
        assert!(get_rep_i8(&r, GLOBAL_REP_TSF) > 10);
    }

    #[test]
    fn orbital_traffic_lanes_sample_smoothly_and_have_positive_lengths() {
        let lanes = orbital_traffic_lanes();
        assert_eq!(lanes.len(), 4);
        for lane in &lanes {
            assert!(lane.total_length_m() > 1800.0);
            let (p0, d0) = lane.sample(0.0);
            let (p5, d5) = lane.sample(0.5);
            assert!(vec3_len(d0) > 0.99 && vec3_len(d5) > 0.99);
            assert!(vec3_dist(p0, p5) > 200.0);
        }
    }

    #[test]
    fn unified_orbital_launch_queue_aggregates_direct_and_tsf_hangar_requests() {
        // Clear any stray queue state first.
        let _ = take_any_pending_orbital_launch();
        let _ = crate::telos_tsf_dispatch::take_pending_tsf_patrol_launch();

        // 1. Direct orbital request (e.g. from Wave 2 Module 074 Yard / Rapid Transit kiosk).
        let hop = PendingOrbitalLaunch {
            kind: CitadelMissionKind::PublicTransitHop {
                from: CitadelModuleId::Residential082,
                to: CitadelModuleId::Docking126,
            },
            origin: CitadelModuleId::Residential082,
            tsf_warrant: None,
        };
        queue_pending_orbital_launch(hop);
        assert_eq!(peek_any_pending_orbital_launch(), Some(hop));
        assert_eq!(take_any_pending_orbital_launch(), Some(hop));
        assert_eq!(take_any_pending_orbital_launch(), None);

        // 2. `202tel` TSF Shuttle Hangar patrol scramble drains cleanly through the same entry point!
        let mut r = make_test_runner(500);
        crate::telos_tsf_dispatch::mark_hail_cleared(&mut r);
        assert!(crate::telos_tsf_dispatch::run_custom_dialogue_script(&mut r, "pr_td_a_ln1", 0).is_some());
        let expected = PendingOrbitalLaunch {
            kind: CitadelMissionKind::TsfInterdictionPatrol,
            origin: CitadelModuleId::Entertainment081,
            tsf_warrant: Some(1),
        };
        assert_eq!(peek_any_pending_orbital_launch(), Some(expected));
        assert_eq!(take_any_pending_orbital_launch(), Some(expected));
        assert_eq!(take_any_pending_orbital_launch(), None);
    }

    #[test]
    fn apply_mission_result_rejects_zero_gameplay_patrol_escort_and_contraband_payouts() {
        let mut r = make_test_runner(500);
        ensure_globals(&mut r);
        let rep_tsf_before = get_rep_i8(&r, GLOBAL_REP_TSF);
        let rep_exch_before = get_rep_i8(&r, GLOBAL_REP_EXCH);
        let prosp_before = read_orbital_state(&r).prosperity;

        // Zero neutralized runners on TSF Interdiction Patrol must award 0 cr and 0 ops!
        let zero_patrol = apply_mission_result(
            &mut r,
            CitadelMissionResult {
                kind: CitadelMissionKind::TsfInterdictionPatrol,
                succeeded: true,
                docked_module: Some(CitadelModuleId::Entertainment081),
                discovered_mask: 0,
                runners_disabled: 0,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        );
        assert_eq!(zero_patrol, 0);
        assert_eq!(pc_credits(&r), 500);
        assert_eq!(read_orbital_state(&r).tsf_ops_completed, 0);
        assert_eq!(get_rep_i8(&r, GLOBAL_REP_TSF), rep_tsf_before);
        assert_eq!(read_orbital_state(&r).prosperity, prosp_before);

        // Destroyed convoy (0% hull) on Trade Hub Escort must award 0 cr and 0 escort ops!
        let dead_escort = apply_mission_result(
            &mut r,
            CitadelMissionResult {
                kind: CitadelMissionKind::TradeHubEscort,
                succeeded: true,
                docked_module: Some(CitadelModuleId::OuterTrade074),
                discovered_mask: 0,
                runners_disabled: 0,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 0,
            },
        );
        assert_eq!(dead_escort, 0);
        assert_eq!(read_orbital_state(&r).escort_ops_completed, 0);

        // Contraband run without reaching a docking slip must award 0 cr and 0 exchange ops!
        let undocked_smuggle = apply_mission_result(
            &mut r,
            CitadelMissionResult {
                kind: CitadelMissionKind::ExchangeContrabandRun,
                succeeded: true,
                docked_module: None,
                discovered_mask: 0,
                runners_disabled: 0,
                runners_destroyed: 0,
                peak_sensor_heat: 0,
                convoy_hull_pct: 100,
            },
        );
        assert_eq!(undocked_smuggle, 0);
        assert_eq!(read_orbital_state(&r).exchange_ops_completed, 0);
        assert_eq!(get_rep_i8(&r, GLOBAL_REP_EXCH), rep_exch_before);
    }

    #[test]
    fn orbital_and_trade_cycle_briefs_cover_all_tiers_with_crisp_ascii() {
        let orb_tiers = [
            orbital_cycle_chokepoint_brief(24, 0),
            orbital_cycle_chokepoint_brief(24, 1),
            orbital_cycle_chokepoint_brief(72, 0),
            orbital_cycle_chokepoint_brief(72, 2),
        ];
        for (i, b) in orb_tiers.iter().enumerate() {
            assert!(b.is_ascii() && !b.is_empty() && b.len() <= 220, "brief {i} invalid: {b}");
            for (j, other) in orb_tiers.iter().enumerate() {
                if i != j {
                    assert_ne!(b, other, "distinct orbital tiers {i} and {j} must diverge");
                }
            }
        }

        let trade_tiers = [
            trade_cycle_pressure_brief(24, 0, 0),
            trade_cycle_pressure_brief(68, 0, 0),
            trade_cycle_pressure_brief(68, 2, 0),
            trade_cycle_pressure_brief(68, 0, 2),
        ];
        for (i, b) in trade_tiers.iter().enumerate() {
            assert!(b.is_ascii() && !b.is_empty() && b.len() <= 220, "trade brief {i} invalid: {b}");
            for (j, other) in trade_tiers.iter().enumerate() {
                if i != j {
                    assert_ne!(b, other, "distinct trade tiers {i} and {j} must diverge");
                }
            }
        }

        let mut st = CitadelOrbitalState::default();
        st.prosperity = 75;
        st.tsf_ops_completed = 2;
        st.republic_invest_tier = 2;
        let report = format_orbital_grid_report(&st);
        let catalog = format_vehicle_yard_catalog(&st);
        assert!(report.is_ascii() && report.contains(orbital_cycle_chokepoint_brief(75, 2)));
        assert!(catalog.is_ascii() && catalog.contains(trade_cycle_pressure_brief(75, 2, 0)));
    }

    #[test]
    fn entry138_rule12_wave5_freeze_and_entry107_core_invariants() {
        // 1. Entry #107 pure core pricing/traffic math.
        assert_eq!(core::prosperity_traffic_count(24), 10);
        assert_eq!(core::prosperity_traffic_count(90), 38);
        assert_eq!(core::prosperity_discount_pct(65), 10);
        assert_eq!(core::effective_discounted_price(4000, 15), 3400);

        // 2. Wave 5 VO manifest frozen return arms (8/8 exact verbatim parity per #423).
        assert_eq!(
            orbital_cycle_chokepoint_brief(72, 2),
            "High traffic and purged outer lanes turn Citadel into a thriving hub, yet concentrating every supply corridor on one ring repeats the pre-Mandalorian choke point that drew the last war."
        );
        assert_eq!(
            orbital_cycle_chokepoint_brief(72, 0),
            "Commercial volume is surging across the outer ring, concentrating credits and shipping on one station before TSF patrol strength has closed the blind spots."
        );
        assert_eq!(
            orbital_cycle_chokepoint_brief(24, 1),
            "Patrol sweeps have cleared the inner lanes, though rebuilding a single orbital bottleneck still hands the next Outer Rim fleet one clean target."
        );
        assert_eq!(
            orbital_cycle_chokepoint_brief(24, 0),
            "Rationed traffic keeps Citadel quiet for now, yet the Republic is already funneling Telos's recovery through one exposed orbital spine just as it did before the Mandalorians struck."
        );
        assert_eq!(
            trade_cycle_pressure_brief(60, 0, 2),
            "Syndicate capital has surged Module 074 ahead of schedule, repeating the Rim boom-and-crash cycle where black-market liquidity outruns the hulls and law meant to hold it."
        );
        assert_eq!(
            trade_cycle_pressure_brief(60, 2, 0),
            "Republic charters have steadied Module 074's trade lanes, yet every postwar freight boom still prices out local yards the moment the next Core crisis recalls the fleet."
        );
        assert_eq!(
            trade_cycle_pressure_brief(70, 0, 0),
            "Full docking boards mask the oldest Rim pattern: credits flood an orbital hub after a war, drive pilots to buy speed and armor, and vanish overnight when the next blockade hits."
        );
        assert_eq!(
            trade_cycle_pressure_brief(24, 0, 0),
            "Thin postwar margins keep Module 074 scraping by, waiting for the same cycle of frontier boom, syndicate siphon, and sudden collapse that emptied these bays after Malachor."
        );

        // 3. Entry #138 Hardened Rule 12 banned-slop lint across all module & vehicle specs.
        let banned = [
            "echo",
            "wound",
            "cold fracture",
            "cold shear",
            "hollow pull",
            "unbroken chain",
            "shadow-side",
            "shadow yards",
            "neck-snapping",
            "silk-smooth",
            "3951 bby",
        ];
        for m in CitadelModuleId::ALL {
            let sp = m.spec();
            let low = format!("{} {}", sp.name, sp.summary).to_ascii_lowercase();
            for b in banned {
                assert!(!low.contains(b), "module `{}` contains Entry #138 banned phrase `{b}`", sp.code);
            }
        }
        for v in OrbitalVehicleId::PURCHASABLE {
            let sp = v.spec();
            let low = format!("{} {} {} {}", sp.manufacturer, sp.name, sp.role, sp.lore_blurb)
                .to_ascii_lowercase();
            for b in banned {
                assert!(!low.contains(b), "vehicle `{}` contains Entry #138 banned phrase `{b}`", sp.name);
            }
        }
    }
}
