//! Project Redemption -- Walk-Around 3D Interiors, Stitched Walkmeshes, Faction Contacts,
//! and Terminal Dialogues for the Four Off-Grid Citadel Orbital Modules (`099`, `118`, `132`, `063`).
//!
//! 100% clean-room original Rust implementation and pure 7-bit ASCII prose; zero retail
//! KOTOR II files modified. Synced 1:1 with `tools/assets/build_citadel_offgrid_modules.py`
//! and `tools/assets/citadel_offgrid_modules.toml`.
//!
//! ## Spatial Layout (Appended cleanly into `201tel` and `202tel` at `Z = 13.1400`)
//! Every custom room envelope sits `>= 95 m` clear of retail `201tel` (`[-190.5..127.5, -51.5..89.5]`),
//! retail `202tel` (`[-43.5..127.0, -71.0..38.5]`), `pr_tsf_wing` (`[-134..-106, 66..108]`),
//! `pr_cit_yard` (`[201.4..238.6, -154.6..-115.4]`), and `>= 100 m` clear of every other off-grid room:
//!
//! 1. **Module 099 (`pr_cit_mod099`)** -- Undercity Salvage & Exchange Black-Market Slip
//!    Anchor `[-240.0, -160.0, 13.1400]`, walkable `24 m x 22 m`.
//!    Contact: **Kess Vorn** (Exchange Salvage Fixer & Off-Ledger ECM/Manifold Tuner).
//! 2. **Module 118 (`pr_cit_mod118`)** -- Ithorian Atmospheric Relay Pod
//!    Anchor `[-240.0, +210.0, 13.1400]`, walkable `24 m x 24 m`.
//!    Contact: **Moomo Rel** (Ithorian Atmospheric Relay Steward).
//! 3. **Module 132 (`pr_cit_mod132`)** -- TSF Orbital Interdiction Checkpost
//!    Anchor `[+240.0, +210.0, 13.1400]`, 2-zone welded walkmesh (Command Deck + Patrol Gantry Bay).
//!    Contact: **Sergeant Corin Hald** (TSF Orbital Interdiction Watch Officer).
//! 4. **Module 063 (`pr_cit_mod063`)** -- Czerka Bonded Cargo Vault & Black-Budget Lab
//!    Anchor `[+360.0, -160.0, 13.1400]`, 2-zone welded walkmesh (Bonded Vault + Stasis Lab).
//!    Contact: **Auditor Veyra Sol** (Czerka Bonded Vault Comptroller).
//!
//! All `GLOBALVARS.res` keys are strictly `<= 21` ASCII bytes, all custom ResRefs, tags, and
//! script names are strictly `<= 16` lowercase ASCII bytes, and every placeable tag begins with
//! `pr_cit_` for seamless `.vis` exemption alongside `pr_cit_yard`.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::atomic::{AtomicU8, Ordering};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::citadel_hangar_shop::{PORT_201_RETURN, PORT_202_RETURN, next_upgrade_cost, teleport_party_to};
use crate::citadel_orbital::{
    self, CitadelMissionKind, CitadelModuleId, CitadelOrbitalState, PendingOrbitalLaunch,
    VehicleUpgradeSlot, adjust_pc_credits, pc_credits, queue_pending_orbital_launch,
    read_orbital_state, write_orbital_state,
};
use crate::disturbances::exile_pc;
use crate::faction_bridge::{self, FactionId};
use crate::phase_a::{PhaseALight, active_module_lower};
use crate::script::{Quiet, Runner};
use crate::server::Server;

// =================================================================================================
// Persistent Global Keys (<= 21 ASCII) & Custom ResRefs / Tags / Scripts (<= 16 lowercase ASCII)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Persistent bitmask tracking visits and one-shot quests across Modules 099, 118, 132, 063:
/// - `bit 0 (0x01)`: Visited Module 099 (Undercity Salvage & Exchange Slip)
/// - `bit 1 (0x02)`: Visited Module 118 (Ithorian Atmospheric Relay Pod)
/// - `bit 2 (0x04)`: Visited Module 132 (TSF Orbital Interdiction Checkpost)
/// - `bit 3 (0x08)`: Visited Module 063 (Czerka Bonded Cargo Vault & Lab)
/// - `bit 4 (0x10)`: Completed Module 099 baffled-shunt technical calibration with Kess Vorn
/// - `bit 5 (0x20)`: Completed Module 118 Restoration-Shield telemetry harmonization with Moomo Rel
/// - `bit 6 (0x40)`: Completed Module 132 transponder interdiction sweep with Sgt. Corin Hald
/// - `bit 7 (0x80)`: Resolved Module 063 black-budget manifest audit (brokered OR leaked to TSF)
pub const GLOBAL_CIT_OFF_F: &str = "PR_CIT_OFF_F";

pub const FLAG_VISITED_099: u8 = 1 << 0;
pub const FLAG_VISITED_118: u8 = 1 << 1;
pub const FLAG_VISITED_132: u8 = 1 << 2;
pub const FLAG_VISITED_063: u8 = 1 << 3;
pub const FLAG_M099_TUNE_DONE: u8 = 1 << 4;
pub const FLAG_M118_SYNC_DONE: u8 = 1 << 5;
pub const FLAG_M132_SWEEP_DONE: u8 = 1 << 6;
pub const FLAG_M063_AUDIT_DONE: u8 = 1 << 7;

// Walkmesh room & architectural GLB template names (synced 1:1 with citadel_offgrid_modules.toml)
pub const ROOM_MOD099: &str = "pr_cit_mod099";
pub const ROOM_MOD118: &str = "pr_cit_mod118";
pub const ROOM_MOD132: &str = "pr_cit_mod132";
pub const ROOM_MOD063: &str = "pr_cit_mod063";

/// Declarative `env_overhaul.rs` fragment filename emitted by `build_citadel_offgrid_modules.py`.
pub const ENV_OVERHAUL_FRAGMENT_FILE: &str = "citadel_offgrid_modules.toml";

/// Explicit `(template_key, pack_relative_glb)` auto-load table for `env_overhaul::load_citadel_expansion_models`.
pub const ENV_OVERHAUL_MODELS: [(&str, &str); 4] = [
    (ROOM_MOD099, "models/pr_cit_mod099.glb"),
    (ROOM_MOD118, "models/pr_cit_mod118.glb"),
    (ROOM_MOD132, "models/pr_cit_mod132.glb"),
    (ROOM_MOD063, "models/pr_cit_mod063.glb"),
];

/// Templates exempt from retail `.vis` room-visibility culling in `playsim.rs`.
pub const VIS_EXEMPT_TEMPLATES: [&str; 4] = [ROOM_MOD099, ROOM_MOD118, ROOM_MOD132, ROOM_MOD063];

/// Tag prefix shared by all placeables and NPCs in this module (already `.vis`-exempt in `playsim.rs`!).
pub const VIS_EXEMPT_TAG_PREFIX: &[u8] = b"pr_cit_";

// Placeable & NPC tags (all <= 16 lowercase ASCII, all prefixed `pr_cit_` for `.vis` exemption)
pub const TAG_099_SHELL: &[u8] = b"pr_cit_099_shl";
pub const TAG_099_EXIT: &[u8] = b"pr_cit_099_ext";
pub const TAG_099_TERM: &[u8] = b"pr_cit_099_trm";
pub const TAG_099_LAUNCH: &[u8] = b"pr_cit_099_lnc";
pub const TAG_099_NPC: &[u8] = b"pr_cit_099_npc";

pub const TAG_118_SHELL: &[u8] = b"pr_cit_118_shl";
pub const TAG_118_EXIT: &[u8] = b"pr_cit_118_ext";
pub const TAG_118_TERM: &[u8] = b"pr_cit_118_trm";
pub const TAG_118_LAUNCH: &[u8] = b"pr_cit_118_lnc";
pub const TAG_118_NPC: &[u8] = b"pr_cit_118_npc";

pub const TAG_132_SHELL: &[u8] = b"pr_cit_132_shl";
pub const TAG_132_EXIT: &[u8] = b"pr_cit_132_ext";
pub const TAG_132_TERM: &[u8] = b"pr_cit_132_trm";
pub const TAG_132_LAUNCH: &[u8] = b"pr_cit_132_lnc";
pub const TAG_132_NPC: &[u8] = b"pr_cit_132_npc";

pub const TAG_063_SHELL: &[u8] = b"pr_cit_063_shl";
pub const TAG_063_EXIT: &[u8] = b"pr_cit_063_ext";
pub const TAG_063_TERM: &[u8] = b"pr_cit_063_trm";
pub const TAG_063_LAUNCH: &[u8] = b"pr_cit_063_lnc";
pub const TAG_063_NPC: &[u8] = b"pr_cit_063_npc";

// Custom dialogue ResRefs (<= 16 lowercase ASCII)
pub const DLG_099_NPC: &str = "pr_c099_npc";
pub const DLG_099_TERM: &str = "pr_c099_trm";
pub const DLG_099_LAUNCH: &str = "pr_c099_lnc";

pub const DLG_118_NPC: &str = "pr_c118_npc";
pub const DLG_118_TERM: &str = "pr_c118_trm";
pub const DLG_118_LAUNCH: &str = "pr_c118_lnc";

pub const DLG_132_NPC: &str = "pr_c132_npc";
pub const DLG_132_TERM: &str = "pr_c132_trm";
pub const DLG_132_LAUNCH: &str = "pr_c132_lnc";

pub const DLG_063_NPC: &str = "pr_c063_npc";
pub const DLG_063_TERM: &str = "pr_c063_trm";
pub const DLG_063_LAUNCH: &str = "pr_c063_lnc";

// Custom object OnUsed / ScriptDialogue handlers (<= 16 lowercase ASCII)
const S_OBJ_099_EXIT: &str = "pr_o99_ext_u";
const S_OBJ_099_TERM: &str = "pr_o99_trm_u";
const S_OBJ_099_LNCH: &str = "pr_o99_lnc_u";
const S_OBJ_099_NPC: &str = "pr_o99_npc_t";

const S_OBJ_118_EXIT: &str = "pr_o18_ext_u";
const S_OBJ_118_TERM: &str = "pr_o18_trm_u";
const S_OBJ_118_LNCH: &str = "pr_o18_lnc_u";
const S_OBJ_118_NPC: &str = "pr_o18_npc_t";

const S_OBJ_132_EXIT: &str = "pr_o32_ext_u";
const S_OBJ_132_TERM: &str = "pr_o32_trm_u";
const S_OBJ_132_LNCH: &str = "pr_o32_lnc_u";
const S_OBJ_132_NPC: &str = "pr_o32_npc_t";

const S_OBJ_063_EXIT: &str = "pr_o63_ext_u";
const S_OBJ_063_TERM: &str = "pr_o63_trm_u";
const S_OBJ_063_LNCH: &str = "pr_o63_lnc_u";
const S_OBJ_063_NPC: &str = "pr_o63_npc_t";

// Dialogue conditionals (<= 16 lowercase ASCII)
const S_CHK_HAS_CRAFT: &str = "pr_og_c_hasc";
const S_CHK_NO_CRAFT: &str = "pr_og_c_noc";
const S_CHK_099_TUNE: &str = "pr_og_c_99tn";
const S_CHK_118_SYNC: &str = "pr_og_c_18sy";
const S_CHK_132_SWEEP: &str = "pr_og_c_32sw";
const S_CHK_063_AUDIT: &str = "pr_og_c_63au";
const S_CHK_UP_ECM: &str = "pr_og_cu_ecm";
const S_CHK_UP_SHD: &str = "pr_og_cu_shd";
const S_CHK_UP_WPN: &str = "pr_og_cu_wpn";
const S_CHK_UP_ENG: &str = "pr_og_cu_eng";

// Dialogue actions (<= 16 lowercase ASCII)
const S_ACT_099_TUNE: &str = "pr_og_a_99tn";
const S_ACT_099_RUN: &str = "pr_og_a_99rn";
const S_ACT_099_ROAM: &str = "pr_og_a_99rm";

const S_ACT_118_SYNC: &str = "pr_og_a_18sy";
const S_ACT_118_ESC: &str = "pr_og_a_18es";
const S_ACT_118_ROAM: &str = "pr_og_a_18rm";

const S_ACT_132_SWEEP: &str = "pr_og_a_32sw";
const S_ACT_132_PAT: &str = "pr_og_a_32pt";
const S_ACT_132_ROAM: &str = "pr_og_a_32rm";

const S_ACT_063_BRK: &str = "pr_og_a_63bk";
const S_ACT_063_LEAK: &str = "pr_og_a_63lk";
const S_ACT_063_ESC: &str = "pr_og_a_63es";
const S_ACT_063_ROAM: &str = "pr_og_a_63rm";

const S_ACT_UP_ECM: &str = "pr_og_au_ecm";
const S_ACT_UP_SHD: &str = "pr_og_au_shd";
const S_ACT_UP_WPN: &str = "pr_og_au_wpn";
const S_ACT_UP_ENG: &str = "pr_og_au_eng";

const ALL_OFFGRID_RESREFS: [&str; 59] = [
    ROOM_MOD099,
    ROOM_MOD118,
    ROOM_MOD132,
    ROOM_MOD063,
    DLG_099_NPC,
    DLG_099_TERM,
    DLG_099_LAUNCH,
    DLG_118_NPC,
    DLG_118_TERM,
    DLG_118_LAUNCH,
    DLG_132_NPC,
    DLG_132_TERM,
    DLG_132_LAUNCH,
    DLG_063_NPC,
    DLG_063_TERM,
    DLG_063_LAUNCH,
    S_OBJ_099_EXIT,
    S_OBJ_099_TERM,
    S_OBJ_099_LNCH,
    S_OBJ_099_NPC,
    S_OBJ_118_EXIT,
    S_OBJ_118_TERM,
    S_OBJ_118_LNCH,
    S_OBJ_118_NPC,
    S_OBJ_132_EXIT,
    S_OBJ_132_TERM,
    S_OBJ_132_LNCH,
    S_OBJ_132_NPC,
    S_OBJ_063_EXIT,
    S_OBJ_063_TERM,
    S_OBJ_063_LNCH,
    S_OBJ_063_NPC,
    S_CHK_HAS_CRAFT,
    S_CHK_NO_CRAFT,
    S_CHK_099_TUNE,
    S_CHK_118_SYNC,
    S_CHK_132_SWEEP,
    S_CHK_063_AUDIT,
    S_CHK_UP_ECM,
    S_CHK_UP_SHD,
    S_CHK_UP_WPN,
    S_CHK_UP_ENG,
    S_ACT_099_TUNE,
    S_ACT_099_RUN,
    S_ACT_099_ROAM,
    S_ACT_118_SYNC,
    S_ACT_118_ESC,
    S_ACT_118_ROAM,
    S_ACT_132_SWEEP,
    S_ACT_132_PAT,
    S_ACT_132_ROAM,
    S_ACT_063_BRK,
    S_ACT_063_LEAK,
    S_ACT_063_ESC,
    S_ACT_063_ROAM,
    S_ACT_UP_ECM,
    S_ACT_UP_SHD,
    S_ACT_UP_WPN,
    S_ACT_UP_ENG,
];

const ALL_OFFGRID_TAGS: [&[u8]; 20] = [
    TAG_099_SHELL,
    TAG_099_EXIT,
    TAG_099_TERM,
    TAG_099_LAUNCH,
    TAG_099_NPC,
    TAG_118_SHELL,
    TAG_118_EXIT,
    TAG_118_TERM,
    TAG_118_LAUNCH,
    TAG_118_NPC,
    TAG_132_SHELL,
    TAG_132_EXIT,
    TAG_132_TERM,
    TAG_132_LAUNCH,
    TAG_132_NPC,
    TAG_063_SHELL,
    TAG_063_EXIT,
    TAG_063_TERM,
    TAG_063_LAUNCH,
    TAG_063_NPC,
];

// Compile-time invariants: globals <= 21 ASCII, ResRefs/scripts/tags <= 16 lowercase ASCII.
const _: () = {
    let g = GLOBAL_CIT_OFF_F.as_bytes();
    assert!(g.len() > 0 && g.len() <= MAX_GLOBAL_KEY_BYTES);
    let mut gi = 0;
    while gi < g.len() {
        assert!(g[gi] >= 0x20 && g[gi] <= 0x7E);
        gi += 1;
    }

    let mut i = 0;
    while i < ALL_OFFGRID_RESREFS.len() {
        let b = ALL_OFFGRID_RESREFS[i].as_bytes();
        assert!(b.len() > 0 && b.len() <= MAX_RESREF_BYTES);
        let mut j = 0;
        while j < b.len() {
            let c = b[j];
            assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
            j += 1;
        }
        i += 1;
    }

    let mut t = 0;
    while t < ALL_OFFGRID_TAGS.len() {
        let b = ALL_OFFGRID_TAGS[t];
        assert!(b.len() > 0 && b.len() <= MAX_RESREF_BYTES);
        assert!(b.len() >= 7);
        assert!(
            b[0] == b'p'
                && b[1] == b'r'
                && b[2] == b'_'
                && b[3] == b'c'
                && b[4] == b'i'
                && b[5] == b't'
                && b[6] == b'_'
        );
        let mut j = 0;
        while j < b.len() {
            let c = b[j];
            assert!((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_');
            j += 1;
        }
        t += 1;
    }
};

// =================================================================================================
// Verified Non-Overlapping Coordinates (Synced 1:1 with tools/assets/build_citadel_offgrid_modules.py)
// =================================================================================================

pub const OFFGRID_Z: f32 = 13.1400;

// Module 099: Undercity Salvage & Exchange Black-Market Slip (24m x 22m)
pub const MOD099_ANCHOR: [f32; 3] = [-240.0, -160.0, OFFGRID_Z];
pub const MOD099_WALK_X: [f32; 2] = [-252.0, -228.0];
pub const MOD099_WALK_Y: [f32; 2] = [-170.0, -148.0];
pub const MOD099_ENTRY_POS: [f32; 3] = [-240.0, -167.8, OFFGRID_Z];
pub const MOD099_EXIT_POS: [f32; 3] = [-240.0, -169.4, OFFGRID_Z];
pub const MOD099_NPC_POS: [f32; 3] = [-244.8, -162.2, OFFGRID_Z];
pub const MOD099_TERM_POS: [f32; 3] = [-235.2, -162.2, OFFGRID_Z];
pub const MOD099_LAUNCH_POS: [f32; 3] = [-240.0, -158.2, OFFGRID_Z];

// Module 118: Ithorian Atmospheric Relay Pod (24m x 24m)
pub const MOD118_ANCHOR: [f32; 3] = [-240.0, 210.0, OFFGRID_Z];
pub const MOD118_WALK_X: [f32; 2] = [-252.0, -228.0];
pub const MOD118_WALK_Y: [f32; 2] = [198.0, 222.0];
pub const MOD118_ENTRY_POS: [f32; 3] = [-240.0, 200.8, OFFGRID_Z];
pub const MOD118_EXIT_POS: [f32; 3] = [-240.0, 198.8, OFFGRID_Z];
pub const MOD118_NPC_POS: [f32; 3] = [-243.8, 206.4, OFFGRID_Z];
pub const MOD118_TERM_POS: [f32; 3] = [-240.0, 208.4, OFFGRID_Z];
pub const MOD118_LAUNCH_POS: [f32; 3] = [-236.2, 206.4, OFFGRID_Z];

// Module 132: TSF Orbital Interdiction Checkpost (2-zone: Command Deck + Patrol Gantry Bay)
pub const MOD132_ANCHOR: [f32; 3] = [240.0, 210.0, OFFGRID_Z];
pub const MOD132_Z1_X: [f32; 2] = [229.0, 251.0];
pub const MOD132_Z1_Y: [f32; 2] = [198.0, 212.0];
pub const MOD132_Z2_X: [f32; 2] = [227.0, 253.0];
pub const MOD132_Z2_Y: [f32; 2] = [212.0, 224.0];
pub const MOD132_ENTRY_POS: [f32; 3] = [240.0, 200.6, OFFGRID_Z];
pub const MOD132_EXIT_POS: [f32; 3] = [240.0, 198.7, OFFGRID_Z];
pub const MOD132_NPC_POS: [f32; 3] = [235.6, 205.4, OFFGRID_Z];
pub const MOD132_TERM_POS: [f32; 3] = [244.4, 205.4, OFFGRID_Z];
pub const MOD132_LAUNCH_POS: [f32; 3] = [240.0, 214.4, OFFGRID_Z];

// Module 063: Czerka Bonded Cargo Vault & Black-Budget Lab (2-zone: Vault Hall + Stasis Lab)
pub const MOD063_ANCHOR: [f32; 3] = [360.0, -160.0, OFFGRID_Z];
pub const MOD063_Z1_X: [f32; 2] = [348.0, 372.0];
pub const MOD063_Z1_Y: [f32; 2] = [-172.0, -158.0];
pub const MOD063_Z2_X: [f32; 2] = [350.0, 370.0];
pub const MOD063_Z2_Y: [f32; 2] = [-158.0, -146.0];
pub const MOD063_ENTRY_POS: [f32; 3] = [360.0, -169.4, OFFGRID_Z];
pub const MOD063_EXIT_POS: [f32; 3] = [360.0, -171.3, OFFGRID_Z];
pub const MOD063_NPC_POS: [f32; 3] = [355.8, -163.2, OFFGRID_Z];
pub const MOD063_TERM_POS: [f32; 3] = [360.0, -150.8, OFFGRID_Z];
pub const MOD063_LAUNCH_POS: [f32; 3] = [364.2, -163.2, OFFGRID_Z];

/// Broad `.vis` custom-room visibility bounding boxes `(room_name, [x_min, x_max], [y_min, y_max])`
/// for `playsim.rs` party/NPC visibility (`in_custom_room`) checks.
pub const OFFGRID_ROOM_BOUNDS: [(&str, [f32; 2], [f32; 2]); 4] = [
    (ROOM_MOD099, [-256.0, -224.0], [-174.0, -144.0]),
    (ROOM_MOD118, [-256.0, -224.0], [194.0, 226.0]),
    (ROOM_MOD132, [223.0, 257.0], [194.0, 228.0]),
    (ROOM_MOD063, [344.0, 376.0], [-176.0, -142.0]),
];

// Verified retail `appearance.2da` / `placeables.2da` IDs (matching sibling sim modules)
const APP_EXCH_FIXER_KESS: u16 = 659; // Rugged syndicate male
const APP_ITHORIAN_MOOMO: u16 = 72; // Alien_Ithorian_01
const APP_TSF_SGT_HALD: u16 = 480; // TSF_Officer_Mal_02
const APP_CZERKA_AUDITOR_SOL: u16 = 483; // Uniformed corporate/security female
const PLC_APP_COMP_PANEL: u32 = 23; // PLC_CompPnl
const PLC_APP_COMP_DARK: u32 = 347; // PLC_CompPnl_b
const FACTION_STANDARD_NEUTRAL: u32 = 5;

/// `CreatureStats::abilities` GFF order: `[STR(0), DEX(1), INT(2), WIS(3), CON(4), CHA(5)]`.
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
/// `CreatureRules::ability_modifiers` NWScript order: `[STR(0), DEX(1), CON(2), INT(3), WIS(4), CHA(5)]`.
const NW_ABILITY_INT: usize = 3;
const NW_ABILITY_WIS: usize = 4;
/// Verified retail `skills.2da` row indices.
const SKILL_COMPUTER_USE: u8 = 0;
const SKILL_AWARENESS: u8 = 2;
const SKILL_PERSUADE: u8 = 3;
const SKILL_REPAIR: u8 = 5;

// =================================================================================================
// Off-Grid Module Enum & `.vis` / Spatial Classification Helpers
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OffgridModuleRoom {
    Mod099 = 1,
    Mod118 = 2,
    Mod132 = 3,
    Mod063 = 4,
}

impl OffgridModuleRoom {
    pub const ALL: [Self; 4] = [Self::Mod099, Self::Mod118, Self::Mod132, Self::Mod063];

    pub const fn from_citadel_module(m: CitadelModuleId) -> Option<Self> {
        match m {
            CitadelModuleId::UndercitySalvage099 => Some(Self::Mod099),
            CitadelModuleId::IthorianRelay118 => Some(Self::Mod118),
            CitadelModuleId::TsfCheckpost132 => Some(Self::Mod132),
            CitadelModuleId::CzerkaVault063 => Some(Self::Mod063),
            _ => None,
        }
    }

    pub const fn to_citadel_module(self) -> CitadelModuleId {
        match self {
            Self::Mod099 => CitadelModuleId::UndercitySalvage099,
            Self::Mod118 => CitadelModuleId::IthorianRelay118,
            Self::Mod132 => CitadelModuleId::TsfCheckpost132,
            Self::Mod063 => CitadelModuleId::CzerkaVault063,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Mod099),
            2 => Some(Self::Mod118),
            3 => Some(Self::Mod132),
            4 => Some(Self::Mod063),
            _ => None,
        }
    }

    pub const fn room_name(self) -> &'static str {
        match self {
            Self::Mod099 => ROOM_MOD099,
            Self::Mod118 => ROOM_MOD118,
            Self::Mod132 => ROOM_MOD132,
            Self::Mod063 => ROOM_MOD063,
        }
    }

    pub const fn anchor(self) -> [f32; 3] {
        match self {
            Self::Mod099 => MOD099_ANCHOR,
            Self::Mod118 => MOD118_ANCHOR,
            Self::Mod132 => MOD132_ANCHOR,
            Self::Mod063 => MOD063_ANCHOR,
        }
    }

    pub const fn entry_pos(self) -> [f32; 3] {
        match self {
            Self::Mod099 => MOD099_ENTRY_POS,
            Self::Mod118 => MOD118_ENTRY_POS,
            Self::Mod132 => MOD132_ENTRY_POS,
            Self::Mod063 => MOD063_ENTRY_POS,
        }
    }

    pub const fn visited_flag(self) -> u8 {
        match self {
            Self::Mod099 => FLAG_VISITED_099,
            Self::Mod118 => FLAG_VISITED_118,
            Self::Mod132 => FLAG_VISITED_132,
            Self::Mod063 => FLAG_VISITED_063,
        }
    }
}

/// True if `template` is one of the 4 off-grid room GLBs requiring `.vis` visibility exemption.
pub fn is_vis_exempt_template(template: &str) -> bool {
    VIS_EXEMPT_TEMPLATES
        .iter()
        .any(|t| template.eq_ignore_ascii_case(t))
}

/// Returns which off-grid room contains `pos`, if any (used by `playsim.rs` `in_custom_room`
/// and `phase_d.rs` docking return routing!).
pub fn offgrid_room_at_pos(pos: [f32; 3]) -> Option<OffgridModuleRoom> {
    for (idx, &(_, [x0, x1], [y0, y1])) in OFFGRID_ROOM_BOUNDS.iter().enumerate() {
        if pos[0] >= x0 && pos[0] <= x1 && pos[1] >= y0 && pos[1] <= y1 {
            return OffgridModuleRoom::ALL.get(idx).copied();
        }
    }
    None
}

/// True if `pos` lies inside any of the 4 off-grid Citadel orbital rooms (`099`, `118`, `132`, `063`).
pub fn is_pos_in_offgrid_room(pos: [f32; 3]) -> bool {
    offgrid_room_at_pos(pos).is_some()
}

// =================================================================================================
// Globals, Skill/Ability Checks & Pending Arrival Queue
// =================================================================================================

static PENDING_ARRIVE_OFFGRID_ON_LOAD: AtomicU8 = AtomicU8::new(0);

/// Queues arrival inside `room` immediately once `201tel` or `202tel` loads (mirrors
/// `citadel_hangar_shop::request_arrive_at_yard_on_load` for `phase_d.rs` docking transitions!).
pub fn request_arrive_at_offgrid_on_load(room: OffgridModuleRoom) {
    PENDING_ARRIVE_OFFGRID_ON_LOAD.store(room as u8, Ordering::SeqCst);
}

fn ensure_number_global_server(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    citadel_orbital::ensure_globals(runner);
    faction_bridge::ensure_globals(runner);
    ensure_number_global_server(&mut runner.server, GLOBAL_CIT_OFF_F);
}

pub fn get_offgrid_flags(runner: &Runner) -> u8 {
    globals::get_value_number(&runner.server.globals, GLOBAL_CIT_OFF_F.as_bytes()).1
}

fn set_offgrid_flag_once(runner: &mut Runner, bit: u8) -> bool {
    ensure_number_global_server(&mut runner.server, GLOBAL_CIT_OFF_F);
    let cur = get_offgrid_flags(runner);
    if (cur & bit) != 0 {
        return false;
    }
    globals::set_value_number(
        &mut runner.server.globals,
        GLOBAL_CIT_OFF_F.as_bytes(),
        cur | bit,
    );
    true
}

/// Teleports the Exile & party cleanly into `room`, marks its visited bit & orbital discovery bit.
pub fn teleport_party_to_offgrid_room(runner: &mut Runner, room: OffgridModuleRoom) {
    ensure_globals(runner);
    let _ = set_offgrid_flag_once(runner, room.visited_flag());
    let mut st = read_orbital_state(runner);
    st.discovered_mask |= room.to_citadel_module().bit();
    write_orbital_state(runner, &st);
    teleport_party_to(runner, room.entry_pos(), FRAC_PI_2);
}

/// Drop-in orbital docking handler for `phase_d.rs`: if `dest` is one of the 4 off-grid modules
/// (`099`, `118`, `132`, `063`), teleports the party immediately when on `201tel`/`202tel` OR
/// queues `request_arrive_at_offgrid_on_load` and returns `Some("201TEL")` for a seamless load.
pub fn dock_at_offgrid_module(
    runner: &mut Runner,
    dest: CitadelModuleId,
) -> Option<&'static str> {
    let room = OffgridModuleRoom::from_citadel_module(dest)?;
    let cur_mod = active_module_lower(runner);
    if matches!(cur_mod.as_str(), "201tel" | "202tel") {
        let _ = ensure_module_hooks(runner);
        teleport_party_to_offgrid_room(runner, room);
        None
    } else {
        request_arrive_at_offgrid_on_load(room);
        Some("201TEL")
    }
}

fn effective_ability(runner: &Runner, exile: u32, gff_idx: usize, nw_idx: usize) -> i32 {
    runner.creature_of(exile).map_or(10, |c| {
        let base = i32::from(c.data.stats.abilities[gff_idx]);
        let mod_val = i32::from(c.data.stats.rules.ability_modifiers[nw_idx]);
        if mod_val > (base - 10).div_euclid(2) {
            base + (mod_val - (base - 10).div_euclid(2)) * 2
        } else {
            base
        }
    })
}

fn effective_skill(runner: &mut Runner, exile: u32, skill_idx: u8) -> i32 {
    use tsl_world::rules::Rules as _;
    let has_skills = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(skill_idx) < t.skills.len());
    let rank = if has_skills {
        crate::bench::skill_rank(runner, exile, skill_idx)
    } else {
        crate::bench::rank(runner, exile, skill_idx)
    };
    i32::from(rank)
}

fn can_pass_099_tune_check(runner: &mut Runner) -> bool {
    if (get_offgrid_flags(runner) & FLAG_M099_TUNE_DONE) != 0 {
        return false;
    }
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    effective_ability(runner, exile, GFF_ABILITY_INT, NW_ABILITY_INT) >= 14
        || effective_skill(runner, exile, SKILL_REPAIR) >= 8
        || effective_skill(runner, exile, SKILL_COMPUTER_USE) >= 8
}

fn can_pass_118_sync_check(runner: &mut Runner) -> bool {
    if (get_offgrid_flags(runner) & FLAG_M118_SYNC_DONE) != 0 {
        return false;
    }
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    effective_ability(runner, exile, GFF_ABILITY_WIS, NW_ABILITY_WIS) >= 14
        || effective_skill(runner, exile, SKILL_AWARENESS) >= 8
        || effective_skill(runner, exile, SKILL_COMPUTER_USE) >= 8
}

fn can_pass_132_sweep_check(runner: &mut Runner) -> bool {
    if (get_offgrid_flags(runner) & FLAG_M132_SWEEP_DONE) != 0 {
        return false;
    }
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    effective_ability(runner, exile, GFF_ABILITY_INT, NW_ABILITY_INT) >= 14
        || effective_skill(runner, exile, SKILL_PERSUADE) >= 8
        || faction_bridge::get_rep(runner, FactionId::Tsf) >= 15
}

fn can_buy_upgrade_now(runner: &Runner, slot: VehicleUpgradeSlot) -> bool {
    let st = read_orbital_state(runner);
    if !st.owns_any_personal_vehicle() {
        return false;
    }
    let Some((_, cost)) = next_upgrade_cost(runner, slot) else {
        return false;
    };
    pc_credits(runner) >= cost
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
// Stitched Walkmesh Geometry Builder (All 4 Off-Grid Rooms)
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

fn pick_walkable_mat(walkmesh: &tsl_walkmesh::Area) -> u32 {
    let walkable_mask = walkmesh.materials.masks.walkable;
    if (walkable_mask & (1 << 10)) != 0 {
        10u32 // Metal decking
    } else if (walkable_mask & (1 << 4)) != 0 {
        4u32
    } else if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        4u32
    }
}

/// Collects all boundary half-edges (`adjs[fi][side] < 0`) and chains them head-to-tail into
/// cyclically ordered closed perimeter loops (`edge[i].v == edge[next].u`), recording each loop's
/// cumulative end index in `perimeters`.
///
/// `tsl_walkmesh::RoomMesh::perimeter_crossings` walks each perimeter loop by connecting
/// `edge_start(e) -> edge_start(next)`. Unchained edges create phantom diagonal chords across the
/// room interior that make `clip_segment` / `test_direct_line` return `Blocked` / `OffWalkmesh` on
/// valid walkable floors. Any pre-populated `transition` values in `edges` are preserved by edge
/// id; unmatched boundary edges default to `-1`.
pub fn chain_walkmesh_perimeter_edges(
    faces: &[[u32; 3]],
    adjs: &[[i32; 3]],
    edges: &mut Vec<tsl_formats::bwm::PerimeterEdge>,
    perimeters: &mut Vec<u32>,
) {
    let saved_transitions: Vec<(u32, i32)> = edges
        .iter()
        .filter(|e| e.transition >= 0)
        .map(|e| (e.edge, e.transition))
        .collect();
    edges.clear();
    perimeters.clear();

    let mut boundary: Vec<(u32, u32, u32, i32)> = Vec::new();
    let f_cnt = faces.len().min(adjs.len());
    for fi in 0..f_cnt {
        for side in 0..3 {
            if adjs[fi][side] < 0 {
                let u = faces[fi][side];
                let v = faces[fi][(side + 1) % 3];
                let edge_id = (fi * 3 + side) as u32;
                let transition = saved_transitions
                    .iter()
                    .find(|&&(id, _)| id == edge_id)
                    .map_or(-1, |&(_, t)| t);
                boundary.push((u, v, edge_id, transition));
            }
        }
    }

    let mut used = vec![false; boundary.len()];
    for start_idx in 0..boundary.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let (loop_start_u, mut cur_v, edge_id, transition) = boundary[start_idx];
        edges.push(tsl_formats::bwm::PerimeterEdge {
            edge: edge_id,
            transition,
        });
        while cur_v != loop_start_u {
            let next_idx = boundary
                .iter()
                .enumerate()
                .find(|&(j, &(u, _, _, _))| !used[j] && u == cur_v)
                .map(|(j, _)| j);
            let Some(j) = next_idx else {
                break;
            };
            used[j] = true;
            let (_, next_v, next_edge, next_tr) = boundary[j];
            edges.push(tsl_formats::bwm::PerimeterEdge {
                edge: next_edge,
                transition: next_tr,
            });
            cur_v = next_v;
        }
        perimeters.push(edges.len() as u32);
    }
}

fn finalize_room_walkmesh(
    room_name: &str,
    vertices: Vec<[f32; 3]>,
    faces: Vec<[u32; 3]>,
    mat: u32,
    z: f32,
) -> tsl_walkmesh::Room {
    let f_cnt = faces.len();
    let materials = vec![mat; f_cnt];
    let normals = vec![[0.0, 0.0, 1.0]; f_cnt];
    let distances = vec![-z; f_cnt];

    let mut adjacency = vec![[-1i32; 3]; f_cnt];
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
        }
    }
    let mut edges = Vec::new();
    let mut perimeters = Vec::new();
    chain_walkmesh_perimeter_edges(&faces, &adjacency, &mut edges, &mut perimeters);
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
    tsl_walkmesh::Room {
        model: tsl_formats::ResRef::new(room_name),
        position: [0.0; 3],
        walkmesh: Some(wm),
    }
}

fn build_rect_room(room_name: &str, x: [f32; 2], y: [f32; 2], z: f32, mat: u32) -> tsl_walkmesh::Room {
    let vertices = vec![
        [x[0], y[0], z],
        [x[1], y[0], z],
        [x[1], y[1], z],
        [x[0], y[1], z],
    ];
    let faces = vec![[0, 1, 2], [0, 2, 3]];
    finalize_room_walkmesh(room_name, vertices, faces, mat, z)
}

/// Builds a watertight 2-zone welded walkmesh where Zone 1 `[x1[0]..x1[1], y1[0]..y1[1]]`
/// seamlessly welds along `y = y1[1]` to Zone 2 `[x2[0]..x2[1], y1[1]..y2[1]]` (zero T-junctions!).
fn build_two_zone_welded_room(
    room_name: &str,
    x1: [f32; 2],
    y1: [f32; 2],
    x2: [f32; 2],
    y2: [f32; 2],
    z: f32,
    mat: u32,
) -> tsl_walkmesh::Room {
    // Zone 2 wider than Zone 1 (Mod 132) vs Zone 1 wider than Zone 2 (Mod 063)
    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(8);
    let mut push_quad = |a: u32, b: u32, c: u32, d: u32| {
        faces.push([a, b, c]);
        faces.push([a, c, d]);
    };
    let vertices = if x2[0] < x1[0] && x2[1] > x1[1] {
        // Mod 132: narrow South Zone 1 welded to wide North Zone 2 along shared seam (3..4)
        push_quad(0, 1, 4, 3);
        push_quad(2, 3, 7, 6);
        push_quad(3, 4, 8, 7);
        push_quad(4, 5, 9, 8);
        vec![
            [x1[0], y1[0], z], [x1[1], y1[0], z],
            [x2[0], y1[1], z], [x1[0], y1[1], z], [x1[1], y1[1], z], [x2[1], y1[1], z],
            [x2[0], y2[1], z], [x1[0], y2[1], z], [x1[1], y2[1], z], [x2[1], y2[1], z],
        ]
    } else {
        // Mod 063: wide South Zone 1 welded to narrower North Zone 2 along shared seam (5..6)
        push_quad(0, 1, 5, 4);
        push_quad(1, 2, 6, 5);
        push_quad(2, 3, 7, 6);
        push_quad(5, 6, 9, 8);
        vec![
            [x1[0], y1[0], z], [x2[0], y1[0], z], [x2[1], y1[0], z], [x1[1], y1[0], z],
            [x1[0], y1[1], z], [x2[0], y1[1], z], [x2[1], y1[1], z], [x1[1], y1[1], z],
            [x2[0], y2[1], z], [x2[1], y2[1], z],
        ]
    };
    finalize_room_walkmesh(room_name, vertices, faces, mat, z)
}

/// Appends the walkmesh for one specific off-grid Citadel orbital module room (idempotent).
pub fn append_offgrid_room_walkmesh(walkmesh: &mut tsl_walkmesh::Area, room: OffgridModuleRoom) {
    let name = room.room_name();
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case(name))
    {
        return;
    }
    let mat = pick_walkable_mat(walkmesh);
    let built = match room {
        OffgridModuleRoom::Mod099 => build_rect_room(name, MOD099_WALK_X, MOD099_WALK_Y, OFFGRID_Z, mat),
        OffgridModuleRoom::Mod118 => build_rect_room(name, MOD118_WALK_X, MOD118_WALK_Y, OFFGRID_Z, mat),
        OffgridModuleRoom::Mod132 => {
            build_two_zone_welded_room(name, MOD132_Z1_X, MOD132_Z1_Y, MOD132_Z2_X, MOD132_Z2_Y, OFFGRID_Z, mat)
        }
        OffgridModuleRoom::Mod063 => {
            build_two_zone_welded_room(name, MOD063_Z1_X, MOD063_Z1_Y, MOD063_Z2_X, MOD063_Z2_Y, OFFGRID_Z, mat)
        }
    };
    walkmesh.rooms.push(built);
}

/// Appends all four off-grid Citadel orbital room walkmeshes (`099`, `118`, `132`, `063`) cleanly
/// into `201tel` / `202tel`'s `tsl_walkmesh::Area` (strictly idempotent).
pub fn append_offgrid_rooms_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    for room in OffgridModuleRoom::ALL {
        append_offgrid_room_walkmesh(walkmesh, room);
    }
}

/// Atmospheric faction-tailored point lighting across all 4 off-grid Citadel modules (`201tel`/`202tel`).
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    if !matches!(module.to_ascii_lowercase().as_str(), "201tel" | "202tel") {
        return Vec::new();
    }
    vec![
        // Module 099: Gritty warm amber salvage lamps + crimson Exchange contraband glow
        PhaseALight {
            position: [MOD099_ANCHOR[0] - 4.0, MOD099_ANCHOR[1] - 2.0, OFFGRID_Z + 4.4],
            colour: [0.96, 0.56, 0.22],
            radius: 16.0,
        },
        PhaseALight {
            position: [MOD099_ANCHOR[0] + 6.0, MOD099_ANCHOR[1] + 5.0, OFFGRID_Z + 4.2],
            colour: [0.88, 0.26, 0.20],
            radius: 15.0,
        },
        // Module 118: Warm conservatory grow-light amber + emerald-cyan Telos globe radiance
        PhaseALight {
            position: [MOD118_ANCHOR[0], MOD118_ANCHOR[1] + 3.0, OFFGRID_Z + 4.6],
            colour: [0.34, 0.88, 0.72],
            radius: 18.0,
        },
        PhaseALight {
            position: [MOD118_ANCHOR[0], MOD118_ANCHOR[1] - 5.0, OFFGRID_Z + 4.8],
            colour: [0.96, 0.82, 0.52],
            radius: 16.0,
        },
        // Module 132: Crisp cyan TSF tactical sensor holotable + amber patrol gantry beacons
        PhaseALight {
            position: [MOD132_ANCHOR[0], MOD132_ANCHOR[1] - 4.4, OFFGRID_Z + 3.8],
            colour: [0.36, 0.76, 0.98],
            radius: 16.0,
        },
        PhaseALight {
            position: [MOD132_ANCHOR[0], MOD132_ANCHOR[1] + 8.5, OFFGRID_Z + 5.4],
            colour: [0.94, 0.62, 0.22],
            radius: 18.0,
        },
        // Module 063: Clinical corporate vault white-gold + cool stasis lab containment glow
        PhaseALight {
            position: [MOD063_ANCHOR[0], MOD063_ANCHOR[1] - 5.0, OFFGRID_Z + 4.6],
            colour: [0.92, 0.84, 0.68],
            radius: 17.0,
        },
        PhaseALight {
            position: [MOD063_ANCHOR[0], MOD063_ANCHOR[1] + 8.4, OFFGRID_Z + 4.8],
            colour: [0.54, 0.80, 0.88],
            radius: 16.0,
        },
    ]
}

// =================================================================================================
// Entity Spawners & Idempotent Module Lifecycle Hook (`201tel` & `202tel`)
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

#[allow(clippy::too_many_arguments)]
fn spawn_contact_npc(
    runner: &mut Runner,
    tag: &[u8],
    name: &str,
    appearance: u16,
    gender: u8,
    good_evil: u16,
    pos: [f32; 3],
    yaw: f32,
    dlg_resref: &str,
    on_talk_script: &str,
) -> (u32, bool) {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut cr = tsl_world::Creature::new(id);
    cr.object.tag = tag.to_vec();
    cr.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
        fetched: false,
    };
    cr.stats.is_pc = 0;
    cr.player_created = 0;
    cr.party_member = 0;
    cr.commandable = 1;
    cr.stats.interruptable = 1;
    cr.stats.appearance_type = appearance;
    cr.appearance.appearance_type = appearance;
    cr.stats.gender = gender;
    cr.stats.faction = FACTION_STANDARD_NEUTRAL;
    cr.stats.good_evil = good_evil;
    cr.stats.base_alignment = good_evil;
    cr.stats.race = 6;
    cr.stats.head = 1;
    cr.stats.duplicating_head = 0xff;
    cr.multiplier_set = 0;
    cr.stats.abilities = [12, 12, 15, 14, 12, 14];
    cr.stats.rules.ability_modifiers = [1, 1, 1, 2, 2, 2];
    cr.stats.rules.class_count = 1;
    cr.stats.rules.classes[0].class = 0;
    cr.stats.rules.classes[0].level = 8;
    cr.object.plot = 1;
    cr.object.max_hp = 160;
    cr.object.current_hp = 160;
    cr.current_hit_points_read = 160;
    cr.stats.conversation = resref16(dlg_resref);
    cr.object.set_position(pos.map(f32::to_bits), false);
    cr.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    for slot in &mut cr.scripts {
        slot.clear();
    }
    cr.scripts[7] = on_talk_script.as_bytes().to_vec();

    runner.server.register_creature(cr, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    (id.0, true)
}

/// Ensures all 4 off-grid orbital room walkmeshes, 4 PBR room shells, 4 faction contact NPCs,
/// and 12 interactive consoles/airlocks are spawned cleanly on `201tel` and `202tel` (strictly
/// idempotent; consumes any pending orbital arrival request automatically).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    register_dialogues(runner);
    let module = active_module_lower(runner);
    if !matches!(module.as_str(), "201tel" | "202tel") {
        return 0;
    }

    if let Some(area) = runner.server.area.as_mut() {
        append_offgrid_rooms_walkmesh(&mut area.walkmesh);
    }

    let mut spawned = 0usize;

    // --- 1. Module 099: Undercity Salvage & Exchange Black-Market Slip ---
    if spawn_placeable(
        runner,
        TAG_099_SHELL,
        ROOM_MOD099,
        "Module 099 -- Undercity Salvage & Exchange Slip",
        PLC_APP_COMP_DARK,
        MOD099_ANCHOR,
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
    if spawn_placeable(
        runner,
        TAG_099_EXIT,
        "plc_comppnl",
        "Smuggler Slip Airlock Return Bulkhead",
        PLC_APP_COMP_PANEL,
        MOD099_EXIT_POS,
        FRAC_PI_2,
        true,
        S_OBJ_099_EXIT,
        "",
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_099_TERM,
        "plc_comppnl_b",
        "Exchange Shadow Ledger & Contraband Terminal",
        PLC_APP_COMP_DARK,
        MOD099_TERM_POS,
        PI,
        true,
        S_OBJ_099_TERM,
        DLG_099_TERM,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_099_LAUNCH,
        "plc_comppnl",
        "Module 099 Skiff Berth Launch Control",
        PLC_APP_COMP_PANEL,
        MOD099_LAUNCH_POS,
        -FRAC_PI_2,
        true,
        S_OBJ_099_LNCH,
        DLG_099_LAUNCH,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_contact_npc(
        runner,
        TAG_099_NPC,
        "Kess Vorn (Exchange Salvage Fixer)",
        APP_EXCH_FIXER_KESS,
        0,
        28,
        MOD099_NPC_POS,
        0.0,
        DLG_099_NPC,
        S_OBJ_099_NPC,
    )
    .1
    {
        spawned += 1;
    }

    // --- 2. Module 118: Ithorian Atmospheric Relay Pod ---
    if spawn_placeable(
        runner,
        TAG_118_SHELL,
        ROOM_MOD118,
        "Module 118 -- Ithorian Atmospheric Relay Pod",
        PLC_APP_COMP_DARK,
        MOD118_ANCHOR,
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
    if spawn_placeable(
        runner,
        TAG_118_EXIT,
        "plc_comppnl",
        "Ithorian Bio-Airlock Return Bulkhead",
        PLC_APP_COMP_PANEL,
        MOD118_EXIT_POS,
        FRAC_PI_2,
        true,
        S_OBJ_118_EXIT,
        "",
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_118_TERM,
        "plc_comppnl",
        "Restoration-Shield Telemetry Globe Console",
        PLC_APP_COMP_PANEL,
        MOD118_TERM_POS,
        -FRAC_PI_2,
        true,
        S_OBJ_118_TERM,
        DLG_118_TERM,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_118_LAUNCH,
        "plc_comppnl",
        "Module 118 Orbital Pod Launch Control",
        PLC_APP_COMP_PANEL,
        MOD118_LAUNCH_POS,
        PI,
        true,
        S_OBJ_118_LNCH,
        DLG_118_LAUNCH,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_contact_npc(
        runner,
        TAG_118_NPC,
        "Moomo Rel (Ithorian Relay Steward)",
        APP_ITHORIAN_MOOMO,
        0,
        82,
        MOD118_NPC_POS,
        0.0,
        DLG_118_NPC,
        S_OBJ_118_NPC,
    )
    .1
    {
        spawned += 1;
    }

    // --- 3. Module 132: TSF Orbital Interdiction Checkpost ---
    if spawn_placeable(
        runner,
        TAG_132_SHELL,
        ROOM_MOD132,
        "Module 132 -- TSF Orbital Interdiction Checkpost",
        PLC_APP_COMP_DARK,
        MOD132_ANCHOR,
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
    if spawn_placeable(
        runner,
        TAG_132_EXIT,
        "plc_comppnl",
        "Checkpost Airlock Return Bulkhead",
        PLC_APP_COMP_PANEL,
        MOD132_EXIT_POS,
        FRAC_PI_2,
        true,
        S_OBJ_132_EXIT,
        "",
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_132_TERM,
        "plc_comppnl_b",
        "360-Degree Orbital Sensor Holotable Console",
        PLC_APP_COMP_DARK,
        MOD132_TERM_POS,
        PI,
        true,
        S_OBJ_132_TERM,
        DLG_132_TERM,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_132_LAUNCH,
        "plc_comppnl",
        "Patrol Refuel Gantry Scramble Control",
        PLC_APP_COMP_PANEL,
        MOD132_LAUNCH_POS,
        -FRAC_PI_2,
        true,
        S_OBJ_132_LNCH,
        DLG_132_LAUNCH,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_contact_npc(
        runner,
        TAG_132_NPC,
        "Sgt. Corin Hald (TSF Interdiction Watch)",
        APP_TSF_SGT_HALD,
        0,
        66,
        MOD132_NPC_POS,
        0.0,
        DLG_132_NPC,
        S_OBJ_132_NPC,
    )
    .1
    {
        spawned += 1;
    }

    // --- 4. Module 063: Czerka Bonded Cargo Vault & Black-Budget Lab ---
    if spawn_placeable(
        runner,
        TAG_063_SHELL,
        ROOM_MOD063,
        "Module 063 -- Czerka Bonded Cargo Vault & Lab",
        PLC_APP_COMP_DARK,
        MOD063_ANCHOR,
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
    if spawn_placeable(
        runner,
        TAG_063_EXIT,
        "plc_comppnl",
        "Bonded Vault Airlock Return Bulkhead",
        PLC_APP_COMP_PANEL,
        MOD063_EXIT_POS,
        FRAC_PI_2,
        true,
        S_OBJ_063_EXIT,
        "",
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_063_TERM,
        "plc_comppnl_b",
        "Czerka Black-Budget Stasis Lab Mainframe",
        PLC_APP_COMP_DARK,
        MOD063_TERM_POS,
        -FRAC_PI_2,
        true,
        S_OBJ_063_TERM,
        DLG_063_TERM,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_placeable(
        runner,
        TAG_063_LAUNCH,
        "plc_comppnl",
        "Module 063 Bonded Freight Launch Control",
        PLC_APP_COMP_PANEL,
        MOD063_LAUNCH_POS,
        PI,
        true,
        S_OBJ_063_LNCH,
        DLG_063_LAUNCH,
        false,
    )
    .1
    {
        spawned += 1;
    }
    if spawn_contact_npc(
        runner,
        TAG_063_NPC,
        "Auditor Veyra Sol (Czerka Vault Comptroller)",
        APP_CZERKA_AUDITOR_SOL,
        1,
        36,
        MOD063_NPC_POS,
        0.0,
        DLG_063_NPC,
        S_OBJ_063_NPC,
    )
    .1
    {
        spawned += 1;
    }

    let pending_code = PENDING_ARRIVE_OFFGRID_ON_LOAD.swap(0, Ordering::SeqCst);
    if let Some(room) = OffgridModuleRoom::from_code(pending_code) {
        teleport_party_to_offgrid_room(runner, room);
    }

    spawned
}

// =================================================================================================
// Custom Object & Dialogue Script Dispatchers
// =================================================================================================

fn start_conversation_now(runner: &mut Runner, object: u32, dlg_resref: &str) {
    let Some(pc) = exile_pc(runner) else {
        return;
    };
    let mut quiet = Quiet;
    if crate::dialogue::begin(runner, &mut quiet, object, dlg_resref, pc) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, object, pc, dlg_resref, 0);
    }
}

fn return_to_core_concourse(runner: &mut Runner) {
    let ret = if active_module_lower(runner) == "202tel" {
        PORT_202_RETURN
    } else {
        PORT_201_RETURN
    };
    teleport_party_to(runner, ret, FRAC_PI_2);
}

pub fn run_custom_object_script(runner: &mut Runner, name: &str, object: u32) -> bool {
    match name {
        S_OBJ_099_EXIT | S_OBJ_118_EXIT | S_OBJ_132_EXIT | S_OBJ_063_EXIT => {
            return_to_core_concourse(runner);
            true
        }
        S_OBJ_099_TERM => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_099_TERM);
            true
        }
        S_OBJ_099_LNCH => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_099_LAUNCH);
            true
        }
        S_OBJ_099_NPC => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_099_NPC);
            true
        }
        S_OBJ_118_TERM => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_118_TERM);
            true
        }
        S_OBJ_118_LNCH => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_118_LAUNCH);
            true
        }
        S_OBJ_118_NPC => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_118_NPC);
            true
        }
        S_OBJ_132_TERM => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_132_TERM);
            true
        }
        S_OBJ_132_LNCH => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_132_LAUNCH);
            true
        }
        S_OBJ_132_NPC => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_132_NPC);
            true
        }
        S_OBJ_063_TERM => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_063_TERM);
            true
        }
        S_OBJ_063_LNCH => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_063_LAUNCH);
            true
        }
        S_OBJ_063_NPC => {
            register_dialogues(runner);
            start_conversation_now(runner, object, DLG_063_NPC);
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
        S_CHK_099_TUNE => Some(Some(i32::from(can_pass_099_tune_check(runner)))),
        S_CHK_118_SYNC => Some(Some(i32::from(can_pass_118_sync_check(runner)))),
        S_CHK_132_SWEEP => Some(Some(i32::from(can_pass_132_sweep_check(runner)))),
        S_CHK_063_AUDIT => Some(Some(i32::from(
            (get_offgrid_flags(runner) & FLAG_M063_AUDIT_DONE) == 0,
        ))),
        S_CHK_UP_ECM => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Ecm,
        )))),
        S_CHK_UP_SHD => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Shield,
        )))),
        S_CHK_UP_WPN => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Weapon,
        )))),
        S_CHK_UP_ENG => Some(Some(i32::from(can_buy_upgrade_now(
            runner,
            VehicleUpgradeSlot::Engine,
        )))),

        // --- Module 099 Actions ---
        S_ACT_099_TUNE => {
            if set_offgrid_flag_once(runner, FLAG_M099_TUNE_DONE) {
                award_xp(runner, object, 150);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Exchange, 4);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Hutts, 2);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_099_RUN => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::ExchangeContrabandRun,
                    origin: CitadelModuleId::UndercitySalvage099,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }
        S_ACT_099_ROAM => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::FreeRoamDiscovery,
                    origin: CitadelModuleId::UndercitySalvage099,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }

        // --- Module 118 Actions ---
        S_ACT_118_SYNC => {
            if set_offgrid_flag_once(runner, FLAG_M118_SYNC_DONE) {
                award_xp(runner, object, 175);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Ithorians, 5);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Republic, 3);
                let mut st = read_orbital_state(runner);
                st.prosperity = st.prosperity.saturating_add(4).min(100);
                write_orbital_state(runner, &st);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_118_ESC => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::TradeHubEscort,
                    origin: CitadelModuleId::IthorianRelay118,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }
        S_ACT_118_ROAM => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::FreeRoamDiscovery,
                    origin: CitadelModuleId::IthorianRelay118,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }

        // --- Module 132 Actions ---
        S_ACT_132_SWEEP => {
            if set_offgrid_flag_once(runner, FLAG_M132_SWEEP_DONE) {
                award_xp(runner, object, 175);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Tsf, 5);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Republic, 3);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_132_PAT => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::TsfInterdictionPatrol,
                    origin: CitadelModuleId::TsfCheckpost132,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }
        S_ACT_132_ROAM => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::FreeRoamDiscovery,
                    origin: CitadelModuleId::TsfCheckpost132,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }

        // --- Module 063 Actions ---
        S_ACT_063_BRK => {
            if set_offgrid_flag_once(runner, FLAG_M063_AUDIT_DONE) {
                award_xp(runner, object, 150);
                let _ = adjust_pc_credits(runner, 400);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Czerka, 6);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Ithorians, -3);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_063_LEAK => {
            if set_offgrid_flag_once(runner, FLAG_M063_AUDIT_DONE) {
                award_xp(runner, object, 175);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Tsf, 5);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Republic, 4);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Ithorians, 4);
                let _ = faction_bridge::adjust_rep(runner, FactionId::Czerka, -6);
            }
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_063_ESC => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::TradeHubEscort,
                    origin: CitadelModuleId::CzerkaVault063,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }
        S_ACT_063_ROAM => {
            if read_orbital_state(runner).owns_any_personal_vehicle() {
                queue_pending_orbital_launch(PendingOrbitalLaunch {
                    kind: CitadelMissionKind::FreeRoamDiscovery,
                    origin: CitadelModuleId::CzerkaVault063,
                    tsf_warrant: None,
                });
            }
            Some(None)
        }

        // --- Live Subsystem Upgrades Across Off-Grid Specialist Bays ---
        S_ACT_UP_ECM => {
            let _ = citadel_orbital::purchase_upgrade(runner, VehicleUpgradeSlot::Ecm);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_UP_SHD => {
            let _ = citadel_orbital::purchase_upgrade(runner, VehicleUpgradeSlot::Shield);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_UP_WPN => {
            let _ = citadel_orbital::purchase_upgrade(runner, VehicleUpgradeSlot::Weapon);
            register_dialogues(runner);
            Some(None)
        }
        S_ACT_UP_ENG => {
            let _ = citadel_orbital::purchase_upgrade(runner, VehicleUpgradeSlot::Engine);
            register_dialogues(runner);
            Some(None)
        }
        _ => None,
    }
}

// =================================================================================================
// Pure-ASCII Diegetic Dialogue Builders (All 4 Off-Grid Modules)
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

fn upgrade_label(runner: &Runner, slot: VehicleUpgradeSlot) -> String {
    match next_upgrade_cost(runner, slot) {
        Some((tier, cost)) => format!("[Install {} -> Tier {tier}] ({cost} cr)", slot.label()),
        None => format!("[{} -- MAX TIER]", slot.label()),
    }
}

/// Registers all 12 custom dialogues for Modules 099, 118, 132, and 063 dynamically.
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let st = read_orbital_state(runner);
    let gold = pc_credits(runner);

    let d099_npc = build_099_npc_dlg(runner, &st);
    let d099_trm = build_099_term_dlg(&st, gold);
    let d099_lnc = build_launch_dlg("MODULE 099 SKIFF SLIP", &st, S_ACT_099_ROAM, Some(("[Launch Exchange Contraband Run] Slip cargo past TSF sensors", S_ACT_099_RUN)));

    let d118_npc = build_118_npc_dlg(runner, &st);
    let d118_trm = build_118_term_dlg(&st);
    let d118_lnc = build_launch_dlg("MODULE 118 RELAY POD", &st, S_ACT_118_ROAM, Some(("[Escort Ithorian Supply Freighter] Defend orbital trade ring convoy", S_ACT_118_ESC)));

    let d132_npc = build_132_npc_dlg(runner, &st);
    let d132_trm = build_132_term_dlg(&st);
    let d132_lnc = build_launch_dlg("MODULE 132 TSF GANTRY", &st, S_ACT_132_ROAM, Some(("[Scramble TSF Interdiction Patrol] Intercept smugglers across the ring", S_ACT_132_PAT)));

    let d063_npc = build_063_npc_dlg(runner, &st);
    let d063_trm = build_063_term_dlg(&st);
    let d063_lnc = build_launch_dlg("MODULE 063 VAULT SLIP", &st, S_ACT_063_ROAM, Some(("[Escort Corporate Cargo Convoy] Guard freight along outer ring", S_ACT_063_ESC)));

    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_099_NPC, d099_npc);
    d.register_custom_dlg(DLG_099_TERM, d099_trm);
    d.register_custom_dlg(DLG_099_LAUNCH, d099_lnc);
    d.register_custom_dlg(DLG_118_NPC, d118_npc);
    d.register_custom_dlg(DLG_118_TERM, d118_trm);
    d.register_custom_dlg(DLG_118_LAUNCH, d118_lnc);
    d.register_custom_dlg(DLG_132_NPC, d132_npc);
    d.register_custom_dlg(DLG_132_TERM, d132_trm);
    d.register_custom_dlg(DLG_132_LAUNCH, d132_lnc);
    d.register_custom_dlg(DLG_063_NPC, d063_npc);
    d.register_custom_dlg(DLG_063_TERM, d063_trm);
    d.register_custom_dlg(DLG_063_LAUNCH, d063_lnc);
}

fn build_launch_dlg(
    bay_title: &str,
    st: &CitadelOrbitalState,
    roam_act: &str,
    mission_opt: Option<(&str, &str)>,
) -> Dlg {
    let e0 = format!(
        "[{bay_title} -- ORBITAL LAUNCH CONTROL] Active Craft: {}. Containment field holding steady. Outer-ring approach vectors clear for immediate undocking.",
        st.active_vehicle.spec().name
    );
    let e_no = format!(
        "[{bay_title} -- NO PERSONAL CRAFT REGISTERED] Acquire a personal orbital craft at Module 074 Vehicle Yard to undock under manual control."
    );
    let mut entries = vec![
        entry_node(
            &e0,
            "",
            if mission_opt.is_some() {
                vec![rlink(0), rlink(1), rlink(2)]
            } else {
                vec![rlink(0), rlink(2)]
            },
        ),
        entry_node(&e_no, "", vec![rlink(2)]),
        entry_node(
            "[UNDOCKING CLEARED] Magnetic moorings released. Entering Citadel Local Orbital Grid free-roam flight.",
            roam_act,
            vec![],
        ),
    ];
    let mut replies = vec![
        reply_node("[Launch Personal Craft] Enter Citadel Local Orbital Grid (Free Roam)", "", vec![rlink(2)]),
    ];
    if let Some((label, act)) = mission_opt {
        entries.push(entry_node(
            "[OPERATION LAUNCH QUEUED] Flight vectors locked. Clearing orbital gantry for immediate departure.",
            act,
            vec![],
        ));
        replies.push(reply_node(label, "", vec![rlink(3)]));
    } else {
        replies.push(reply_node("[Stand by]", "", vec![]));
    }
    replies.push(reply_node("[Step back from Launch Control]", "", vec![]));

    wrap_dlg(
        vec![clink(0, S_CHK_HAS_CRAFT), clink(1, S_CHK_NO_CRAFT)],
        entries,
        replies,
    )
}

pub fn build_099_npc_dlg(runner: &Runner, st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "Keep your transponder cold when you step onto Module 099's grating. Kess Vorn -- I keep the shadow-side salvage cranes running and the Exchange's baffled skiffs quiet. Completed contraband runs logged here: {}. Looking for off-ledger ECM tuning, or ready to run hot cargo past Checkpost 132?",
        st.exchange_ops_completed
    );
    let entries = vec![
        entry_node(
            &e0,
            "",
            vec![
                rlink(0),
                clink(1, S_CHK_099_TUNE),
                clink(2, S_CHK_UP_ECM),
                clink(3, S_CHK_HAS_CRAFT),
                rlink(4),
            ],
        ),
        entry_node(
            "Public rapid transit won't touch this underside slip -- too much slag, too many scrubbed hull numbers. Every crate behind that cage came off a freighter TSF swore was empty. If you fly with cold baffles, the Exchange pays well and asks zero questions.",
            "",
            vec![clink(2, S_CHK_UP_ECM), clink(3, S_CHK_HAS_CRAFT), rlink(4)],
        ),
        entry_node(
            "[Kess leans over the welding bench with a sharp grin] Not bad -- staggering the exhaust louver phase really does drop thermal bloom against TSF's Checkpost 132 sweep. I'll pass word down the Exchange channels that you know your way around silent hardware.",
            S_ACT_099_TUNE,
            vec![clink(2, S_CHK_UP_ECM), rlink(4)],
        ),
        entry_node(
            "[OFF-LEDGER ECM INSTALLED] Carbon baffle plates welded and avionics scrubbed. Checkpost 132 sweeps will have a much harder time locking your hull.",
            S_ACT_UP_ECM,
            vec![rlink(4)],
        ),
        entry_node(
            "[CONTRABAND RUN DISPATCHED] Sealed cargo pods clamped to your ventral rack. Keep your sensor heat low past TSF buoys and drop at Docking 126 or Vault 063.",
            S_ACT_099_RUN,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("What exactly passes through this salvage slip?", "", vec![rlink(1)]),
        reply_node(
            "[Intelligence 14 / Repair 8 / Computer Use 8] Your baffled skiff manifolds are bleeding heat on the dorsal seam -- stagger the louver phase to hide from Checkpost 132.",
            "",
            vec![rlink(2)],
        ),
        reply_node(&upgrade_label(runner, VehicleUpgradeSlot::Ecm), "", vec![rlink(3)]),
        reply_node("[Accept Exchange Contraband Run] Launch immediately from Module 099 slip", "", vec![rlink(4)]),
        reply_node("I'll keep moving.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_099_term_dlg(st: &CitadelOrbitalState, gold: u32) -> Dlg {
    let e0 = format!(
        "[MODULE 099 SHADOW LEDGER -- UNLICENSED SALVAGE TERMINAL] Credits: {gold} cr | Active Craft: {} | ECM Baffle Tier: {}/3 | Exchange Runs Logged: {}. Warning: TSF Checkpost 132 transponder sweeps active along zenith arc.",
        st.active_vehicle.spec().name,
        st.upgrades.ecm_tier,
        st.exchange_ops_completed,
    );
    let entries = vec![
        entry_node(&e0, "", vec![clink(0, S_CHK_HAS_CRAFT), rlink(1)]),
        entry_node(
            "[CONTRABAND FLIGHT PLAN UPLOADED] Ventral cargo lock engaged. Clearing Module 099 shadow slip.",
            S_ACT_099_RUN,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Upload Contraband Vector] Launch Exchange Contraband Run from Module 099", "", vec![rlink(1)]),
        reply_node("[Log out of Shadow Ledger]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_118_npc_dlg(runner: &Runner, st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "Peace to your spirit, traveler. I am Moomo Rel, steward of Atmospheric Relay Pod 118. Beneath this deck our hydroponic saplings and orbital shield relays hold the Restoration Zone's fragile sky together. Citadel trade prosperity stands at {}%. How may this conservatory serve you?",
        st.prosperity
    );
    let entries = vec![
        entry_node(
            &e0,
            "",
            vec![
                rlink(0),
                clink(1, S_CHK_118_SYNC),
                clink(2, S_CHK_UP_SHD),
                clink(3, S_CHK_HAS_CRAFT),
                rlink(4),
            ],
        ),
        entry_node(
            "Every green valley below Telos depends on steady energy beamed from these twin nadir emitters. When Czerka hoards parts in Bonded Vault 063 or raiders harass supply convoys, the shields waver. Here we mend what war shattered, leaf by leaf.",
            "",
            vec![clink(2, S_CHK_UP_SHD), clink(3, S_CHK_HAS_CRAFT), rlink(4)],
        ),
        entry_node(
            "[Moomo Rel bows deeply as the holographic globe steadies to a calm emerald hum] Your insight harmonized the northern coastal relay band! Atmospheric efficiency is rising across the Restoration Zone -- the herd remembers those who heal Telos.",
            S_ACT_118_SYNC,
            vec![clink(2, S_CHK_UP_SHD), rlink(4)],
        ),
        entry_node(
            "[ITHORIAN DEFLECTOR HARMONICS INSTALLED] Shield capacitor matrices reinforced using herdship atmospheric field coils.",
            S_ACT_UP_SHD,
            vec![rlink(4)],
        ),
        entry_node(
            "[CONVOY ESCORT VECTOR LOCKED] An Ithorian botanical freighter is crossing the commercial ring. Keep raiders off her hull.",
            S_ACT_118_ESC,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("Tell me about the telemetry globe and hydroponic pods here.", "", vec![rlink(1)]),
        reply_node(
            "[Wisdom 14 / Awareness 8 / Computer Use 8] The northern shield relay arc is oscillating against Telos's coastal updrafts -- shift the phase harmonic by three degrees.",
            "",
            vec![rlink(2)],
        ),
        reply_node(&upgrade_label(runner, VehicleUpgradeSlot::Shield), "", vec![rlink(3)]),
        reply_node("[Escort Ithorian Supply Convoy] Launch from Pod 118 to guard trade ring freighters", "", vec![rlink(4)]),
        reply_node("May the restoration endure. Farewell.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_118_term_dlg(st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "[MODULE 118 RESTORATION-SHIELD TELEMETRY CONSOLE] Nadir Relay Status: NOMINAL | Active Craft: {} | Shield Upgrade Tier: {}/3 | Orbital Escorts Logged: {} | Discovered Modules: {}/8.",
        st.active_vehicle.spec().name,
        st.upgrades.shield_tier,
        st.escort_ops_completed,
        st.discovered_count(),
    );
    let entries = vec![
        entry_node(&e0, "", vec![clink(0, S_CHK_HAS_CRAFT), rlink(1)]),
        entry_node(
            "[RELAY POD UNDOCKING] Atmospheric containment balanced. Returning to orbital flight.",
            S_ACT_118_ROAM,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Undock Personal Craft] Enter Citadel Local Orbital Grid", "", vec![rlink(1)]),
        reply_node("[Close Telemetry Console]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_132_npc_dlg(runner: &Runner, st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "Hold steady, pilot -- you're on TSF Orbital Interdiction Checkpost 132. Sergeant Corin Hald, watch officer. From up here our 360-degree array tracks every freighter and Exchange skiff hugging the station ring. TSF patrols logged: {}. Ready to fly interdiction or tune your ordnance?",
        st.tsf_ops_completed
    );
    let entries = vec![
        entry_node(
            &e0,
            "",
            vec![
                rlink(0),
                clink(1, S_CHK_132_SWEEP),
                clink(2, S_CHK_UP_WPN),
                clink(3, S_CHK_HAS_CRAFT),
                rlink(4),
            ],
        ),
        entry_node(
            "Checkpost 132 sits high on the zenith arc so smugglers darting out of Undercity Slip 099 can't hide behind the residential ring. Ion-disable their engines when you intercept them -- Lieutenant Grenn wants arrests and manifests, not orbital debris.",
            "",
            vec![clink(2, S_CHK_UP_WPN), clink(3, S_CHK_HAS_CRAFT), rlink(4)],
        ),
        entry_node(
            "[Sergeant Hald logs the vector overlay onto the central holotable] Sharp eyes -- cross-indexing Slip 099's shadow corridor against the freight ring cuts our blind sector in half. I'm filing a commendation with TSF HQ on Entertainment 081.",
            S_ACT_132_SWEEP,
            vec![clink(2, S_CHK_UP_WPN), rlink(4)],
        ),
        entry_node(
            "[TSF ORDNANCE CAPACITORS INSTALLED] Blaster cycle rate and ion disable discharge tuned to TSF interdiction spec.",
            S_ACT_UP_WPN,
            vec![rlink(4)],
        ),
        entry_node(
            "[INTERDICTION SCRAMBLE AUTHORIZED] Patrol gantry clamps releasing. Intercept flagged runners and ion-disable their drives.",
            S_ACT_132_PAT,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("Brief me on Checkpost 132's orbital patrol grid.", "", vec![rlink(1)]),
        reply_node(
            "[Intelligence 14 / Persuade 8 / TSF Standing] Cross-index the lower freight ring shadow with Slip 099's departure arc -- that's where Exchange runners are slipping through.",
            "",
            vec![rlink(2)],
        ),
        reply_node(&upgrade_label(runner, VehicleUpgradeSlot::Weapon), "", vec![rlink(3)]),
        reply_node("[Scramble TSF Interdiction Patrol] Launch from Checkpost 132 gantry now", "", vec![rlink(4)]),
        reply_node("Carry on, Sergeant.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_132_term_dlg(st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "[MODULE 132 -- 360-DEGREE ORBITAL SENSOR ARRAY] Active Craft: {} | Weapon Tier: {}/3 | TSF Patrols Completed: {} | Station Prosperity: {}% ({}). All patrol gantry beacons green.",
        st.active_vehicle.spec().name,
        st.upgrades.weapon_tier,
        st.tsf_ops_completed,
        st.prosperity,
        st.prosperity_tier().label(),
    );
    let entries = vec![
        entry_node(&e0, "", vec![clink(0, S_CHK_HAS_CRAFT), rlink(1)]),
        entry_node(
            "[PATROL SCRAMBLE LAUNCH] Transponder set to TSF Interdiction priority. Clearing gantry.",
            S_ACT_132_PAT,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Launch TSF Interdiction Patrol] Scramble from Checkpost 132", "", vec![rlink(1)]),
        reply_node("[Disconnect from Sensor Holotable]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_063_npc_dlg(runner: &Runner, st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "State your clearance code, pilot. Auditor Veyra Sol, Czerka Bonded Cargo Vault 063. Everything behind those magnetic racks and stasis cylinders is corporate-bonded restoration hardware -- strictly private ledger. Active craft on your transponder: {}. What brings you into Czerka's vault?",
        st.active_vehicle.spec().name
    );
    let entries = vec![
        entry_node(
            &e0,
            "",
            vec![
                rlink(0),
                clink(1, S_CHK_063_AUDIT),
                clink(2, S_CHK_063_AUDIT),
                clink(3, S_CHK_UP_ENG),
                rlink(4),
            ],
        ),
        entry_node(
            "Republic bureaucracy moves at a glacier's pace while Telos's restoration burns credits by the hour. Vault 063 consolidates bonded heavy freight, mercenary supply crates, and black-budget containment prototypes under one roof. Efficiency requires discretion.",
            "",
            vec![clink(1, S_CHK_063_AUDIT), clink(2, S_CHK_063_AUDIT), rlink(4)],
        ),
        entry_node(
            "[Auditor Sol transfers a crisp 400-credit retainer onto your credstick] Practical thinking -- rare on Citadel Station. Czerka appreciates partners who keep bonded manifests off TSF desks. Your corporate standing has been noted.",
            S_ACT_063_BRK,
            vec![clink(3, S_CHK_UP_ENG), rlink(4)],
        ),
        entry_node(
            "[You discreetly bounce the vault's encrypted stasis manifests straight to TSF Checkpost 132 and the Ithorian Relay Pod] What -- you just transmitted bonded corporate telemetry to TSF oversight?! Security will hear about this!",
            S_ACT_063_LEAK,
            vec![rlink(4)],
        ),
        entry_node(
            "[CZERKA INDUSTRIAL MANIFOLD UPGRADE INSTALLED] High-output ion injectors fitted to your propulsion bus.",
            S_ACT_UP_ENG,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("What is Czerka keeping in those stasis cylinders beyond the cargo hall?", "", vec![rlink(1)]),
        reply_node(
            "[Broker Corporate Discretion -- 400 cr] I saw nothing out of order on your black-budget stasis ledger.",
            "",
            vec![rlink(2)],
        ),
        reply_node(
            "[Leak Black-Budget Manifests to TSF & Ithorians] Your off-book hardware diversion ends here.",
            "",
            vec![rlink(3)],
        ),
        reply_node(&upgrade_label(runner, VehicleUpgradeSlot::Engine), "", vec![rlink(4)]),
        reply_node("I'm finished inspecting Vault 063.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn build_063_term_dlg(st: &CitadelOrbitalState) -> Dlg {
    let e0 = format!(
        "[MODULE 063 -- CZERKA BONDED VAULT & BLACK-BUDGET STASIS MAINFRAME] Stasis Pods 01-04: SEALED | Active Craft: {} | Engine Tier: {}/3 | Trade Hub Prosperity: {}%. Unauthorized manifest copying prohibited under Czerka Charter.",
        st.active_vehicle.spec().name,
        st.upgrades.engine_tier,
        st.prosperity,
    );
    let entries = vec![
        entry_node(
            &e0,
            "",
            vec![clink(0, S_CHK_063_AUDIT), clink(1, S_CHK_HAS_CRAFT), rlink(2)],
        ),
        entry_node(
            "[DATA SIPHON COMPLETE] Encrypted Czerka black-budget stasis logs transmitted directly to TSF Checkpost 132 and Ithorian Relay Pod 118.",
            S_ACT_063_LEAK,
            vec![rlink(2)],
        ),
        entry_node(
            "[VAULT SLIP UNDOCKING] Bonded airlock cycled. Entering Citadel Local Orbital Grid.",
            S_ACT_063_ROAM,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Slice & Transmit Black-Budget Logs] Forward Czerka stasis manifests to TSF & Ithorians", "", vec![rlink(1)]),
        reply_node("[Undock Personal Craft] Launch from Module 063 Bonded Slip", "", vec![rlink(2)]),
        reply_node("[Log out of Stasis Mainframe]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

// =================================================================================================
// Comprehensive Unit Tests (Spatial Bounds, Pure-ASCII Scan, Live Retail 201tel/202tel .wok!)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module_name: &str, gold: u32, int_score: u8, wis_score: u8) -> Runner {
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
        pc.stats.abilities = [12, 12, int_score, wis_score, 12, 12];
        pc.stats.rules.skill_ranks = vec![10, 0, 10, 10, 0, 10, 0, 0];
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
        let mut r = Runner::new(server, Definitions::parse("").unwrap());
        // Orbital craft & off-grid Citadel docking happen after the Citadel droid rescue gate.
        let _ = globals::add(&mut r.server.globals, b"203TEL_DroidInt_1", globals::KIND_NUMBER);
        let _ = globals::set_value_number(&mut r.server.globals, b"203TEL_DroidInt_1", 4);
        r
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

    fn envelope_gap(a: ([f32; 2], [f32; 2]), b: ([f32; 2], [f32; 2])) -> f32 {
        let dx = (b.0[0] - a.0[1]).max(a.0[0] - b.0[1]).max(0.0);
        let dy = (b.1[0] - a.1[1]).max(a.1[0] - b.1[1]).max(0.0);
        dx.hypot(dy)
    }

    fn assert_dlg_pure_ascii_and_valid(name: &str, dlg: &Dlg) {
        assert!(name.len() <= 16 && name.is_ascii() && name == name.to_ascii_lowercase());
        assert!(dlg.ok && dlg.stage == Stage::Done);
        assert!(!dlg.starting.is_empty(), "{name}: missing starting links");
        for l in &dlg.starting {
            assert!((l.index as usize) < dlg.entries.len(), "{name}: broken start link");
        }
        for (i, e) in dlg.entries.iter().enumerate() {
            if let Some(loc) = &e.text {
                for (_, bytes) in &loc.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{name} E{i} non-ASCII: {s}");
                    for leak in ["201tel", "202tel", "203tel", "PR_CIT_", "PR_REP_"] {
                        assert!(!s.contains(leak), "{name} E{i} leaked dev ID {leak}: {s}");
                    }
                }
            }
            for l in &e.links {
                assert!((l.index as usize) < dlg.replies.len(), "{name} E{i} broken reply link");
            }
        }
        for (i, r) in dlg.replies.iter().enumerate() {
            if let Some(loc) = &r.text {
                for (_, bytes) in &loc.strings {
                    let s = std::str::from_utf8(bytes).expect("utf8");
                    assert!(s.is_ascii(), "{name} R{i} non-ASCII: {s}");
                    for leak in ["201tel", "202tel", "203tel", "PR_CIT_", "PR_REP_"] {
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
    fn source_file_is_strictly_pure_ascii_and_all_rooms_have_zero_spatial_overlap() {
        let src = include_str!("citadel_offgrid_rooms.rs");
        assert!(
            src.bytes().all(|b| b < 0x80),
            "citadel_offgrid_rooms.rs must contain strictly 0 non-ASCII bytes"
        );

        let forbidden = [
            ("vanilla_201tel", ([-190.5_f32, 127.5], [-51.5_f32, 89.5])),
            ("vanilla_202tel", ([-43.5, 127.0], [-71.0, 38.5])),
            ("pr_tsf_wing", ([-134.0, -106.0], [66.0, 108.0])),
            ("pr_cit_yard", ([201.4, 238.6], [-154.6, -115.4])),
        ];
        for (name, bx, by) in OFFGRID_ROOM_BOUNDS {
            for (fname, fbox) in forbidden {
                let gap = envelope_gap((bx, by), fbox);
                assert!(
                    gap >= 90.0,
                    "{name} too close to {fname}: gap={gap:.2}m < 90.0m"
                );
            }
        }
        for i in 0..OFFGRID_ROOM_BOUNDS.len() {
            for j in (i + 1)..OFFGRID_ROOM_BOUNDS.len() {
                let (na, xa, ya) = OFFGRID_ROOM_BOUNDS[i];
                let (nb, xb, yb) = OFFGRID_ROOM_BOUNDS[j];
                let gap = envelope_gap((xa, ya), (xb, yb));
                assert!(
                    gap >= 100.0,
                    "{na} too close to {nb}: gap={gap:.2}m < 100.0m"
                );
            }
        }

        // Verify .vis exemption predicates & room containment detection
        for tpl in VIS_EXEMPT_TEMPLATES {
            assert!(is_vis_exempt_template(tpl));
        }
        assert!(!is_vis_exempt_template("plc_comppnl"));
        for room in OffgridModuleRoom::ALL {
            assert_eq!(offgrid_room_at_pos(room.entry_pos()), Some(room));
            assert!(is_pos_in_offgrid_room(room.anchor()));
        }
        assert!(!is_pos_in_offgrid_room([0.0, 0.0, OFFGRID_Z]));
        assert!(!is_pos_in_offgrid_room(crate::citadel_hangar_shop::YARD_CENTER));
    }

    #[test]
    fn all_dialogues_factions_upgrades_docking_and_mission_launches_work_end_to_end() {
        let mut r = make_runner("201tel", 15_000, 16, 16);
        let spawned = ensure_module_hooks(&mut r);
        assert_eq!(spawned, 20, "4 rooms x (shell + exit + term + launch + npc) = 20");
        assert_eq!(ensure_module_hooks(&mut r), 0, "second ensure_module_hooks idempotent");

        let st = read_orbital_state(&r);
        for (name, dlg) in [
            (DLG_099_NPC, build_099_npc_dlg(&r, &st)),
            (DLG_099_TERM, build_099_term_dlg(&st, 15_000)),
            (DLG_118_NPC, build_118_npc_dlg(&r, &st)),
            (DLG_118_TERM, build_118_term_dlg(&st)),
            (DLG_132_NPC, build_132_npc_dlg(&r, &st)),
            (DLG_132_TERM, build_132_term_dlg(&st)),
            (DLG_063_NPC, build_063_npc_dlg(&r, &st)),
            (DLG_063_TERM, build_063_term_dlg(&st)),
        ] {
            assert_dlg_pure_ascii_and_valid(name, &dlg);
        }
        assert_eq!(module_lights("201tel").len(), 8);
        assert_eq!(module_lights("202tel").len(), 8);
        assert!(module_lights("003ebo").is_empty());

        // Docking on 201tel immediately teleports party into each off-grid room and marks visited + discovered!
        for room in OffgridModuleRoom::ALL {
            assert_eq!(dock_at_offgrid_module(&mut r, room.to_citadel_module()), None);
            let pc = exile_pc(&r).unwrap();
            let pos = r.creature_of(pc).unwrap().data.object.position();
            assert_eq!(offgrid_room_at_pos(pos), Some(room));
            assert_ne!(get_offgrid_flags(&r) & room.visited_flag(), 0);
            assert!(read_orbital_state(&r).is_discovered(room.to_citadel_module()));
        }

        // Docking from remote 203tel queues arrival on load and requests 201TEL!
        r.server.module.name = "203tel".to_string();
        assert_eq!(
            dock_at_offgrid_module(&mut r, CitadelModuleId::IthorianRelay118),
            Some("201TEL")
        );
        r.server.module.name = "201tel".to_string();
        let _ = ensure_module_hooks(&mut r);
        let pc_pos = r.creature_of(exile_pc(&r).unwrap()).unwrap().data.object.position();
        assert_eq!(offgrid_room_at_pos(pc_pos), Some(OffgridModuleRoom::Mod118));

        // Buy starter craft so orbital mission launches & specialist upgrades unlock!
        assert!(citadel_orbital::purchase_vehicle(&mut r, crate::citadel_orbital::OrbitalVehicleId::CzerkaTs40).is_ok());

        // One-shot quests across all 4 modules execute idempotently!
        run_custom_dialogue_script(&mut r, S_ACT_099_TUNE, 0);
        run_custom_dialogue_script(&mut r, S_ACT_099_TUNE, 0);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Exchange), 4);

        let prosp0 = read_orbital_state(&r).prosperity;
        run_custom_dialogue_script(&mut r, S_ACT_118_SYNC, 0);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Ithorians), 5);
        assert_eq!(read_orbital_state(&r).prosperity, prosp0 + 4);

        run_custom_dialogue_script(&mut r, S_ACT_132_SWEEP, 0);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Tsf), 5);

        let gold0 = pc_credits(&r);
        run_custom_dialogue_script(&mut r, S_ACT_063_BRK, 0);
        run_custom_dialogue_script(&mut r, S_ACT_063_LEAK, 0); // Already resolved -> idempotent no-op!
        assert_eq!(pc_credits(&r), gold0 + 400);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::Czerka), 6);

        // Live upgrades across all 4 off-grid specialist bays
        for scr in [S_ACT_UP_ECM, S_ACT_UP_SHD, S_ACT_UP_WPN, S_ACT_UP_ENG] {
            run_custom_dialogue_script(&mut r, scr, 0);
        }
        let st_u = read_orbital_state(&r);
        assert_eq!(st_u.upgrades.ecm_tier, 1);
        assert_eq!(st_u.upgrades.shield_tier, 1);
        assert_eq!(st_u.upgrades.weapon_tier, 1);
        assert_eq!(st_u.upgrades.engine_tier, 1);

        // Live orbital mission launch queue roundtrip from Module 099 & Module 132
        let _ = citadel_orbital::take_any_pending_orbital_launch();
        run_custom_dialogue_script(&mut r, S_ACT_099_RUN, 0);
        let q1 = citadel_orbital::take_any_pending_orbital_launch().expect("099 run queued");
        assert_eq!(q1.kind, CitadelMissionKind::ExchangeContrabandRun);
        assert_eq!(q1.origin, CitadelModuleId::UndercitySalvage099);

        run_custom_dialogue_script(&mut r, S_ACT_132_PAT, 0);
        let q2 = citadel_orbital::take_any_pending_orbital_launch().expect("132 patrol queued");
        assert_eq!(q2.kind, CitadelMissionKind::TsfInterdictionPatrol);
        assert_eq!(q2.origin, CitadelModuleId::TsfCheckpost132);
    }

    #[test]
    fn live_retail_201tel_and_202tel_walkmesh_verifies_all_four_offgrid_rooms() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");

        for mod_name in ["201tel", "202tel"] {
            let server = Server::load_module(&game, mod_name).expect("load module");
            let mut r = Runner::new(server, defs.clone());
            assert_eq!(ensure_module_hooks(&mut r), 20);
            assert_eq!(ensure_module_hooks(&mut r), 0);

            let area = r.server.area.as_ref().unwrap();
            let probes: [(&str, [f32; 3]); 24] = [
                ("099_entry", MOD099_ENTRY_POS),
                ("099_exit", MOD099_EXIT_POS),
                ("099_npc", MOD099_NPC_POS),
                ("099_term", MOD099_TERM_POS),
                ("099_launch", MOD099_LAUNCH_POS),
                ("099_flank_w", [-247.2, -154.0, OFFGRID_Z]),
                ("118_entry", MOD118_ENTRY_POS),
                ("118_exit", MOD118_EXIT_POS),
                ("118_npc", MOD118_NPC_POS),
                ("118_term", MOD118_TERM_POS),
                ("118_launch", MOD118_LAUNCH_POS),
                ("118_nadir", [-240.0, 218.4, OFFGRID_Z]),
                ("132_entry", MOD132_ENTRY_POS),
                ("132_exit", MOD132_EXIT_POS),
                ("132_npc", MOD132_NPC_POS),
                ("132_term", MOD132_TERM_POS),
                ("132_seam", [240.0, 212.0, OFFGRID_Z]),
                ("132_launch", MOD132_LAUNCH_POS),
                ("063_entry", MOD063_ENTRY_POS),
                ("063_exit", MOD063_EXIT_POS),
                ("063_npc", MOD063_NPC_POS),
                ("063_seam", [360.0, -158.0, OFFGRID_Z]),
                ("063_term", MOD063_TERM_POS),
                ("063_launch", MOD063_LAUNCH_POS),
            ];
            for (lbl, pt) in probes {
                let probe = [pt[0], pt[1], pt[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(probe).unwrap_or(false),
                    "{mod_name} {lbl} {pt:?} must be walkable on stitched off-grid .wok"
                );
                let (wz, _) = area.walkmesh.compute_height(probe, true, None).unwrap();
                assert!(
                    (wz - OFFGRID_Z).abs() < 0.02,
                    "{mod_name} {lbl} Z mismatch: expected {OFFGRID_Z}, got {wz}"
                );
            }

            // Verify all 4 NPCs are registered & commandable and all 4 room shells mounted at exact anchors
            for (tag, anchor) in [
                (TAG_099_SHELL, MOD099_ANCHOR),
                (TAG_118_SHELL, MOD118_ANCHOR),
                (TAG_132_SHELL, MOD132_ANCHOR),
                (TAG_063_SHELL, MOD063_ANCHOR),
            ] {
                let id = find_placeable_by_tag(&r, tag).expect("room shell spawned");
                match area.get(ObjectId(id)) {
                    Some(Thing::Placeable(p)) => {
                        let pos = p.object.position();
                        assert!((pos[0] - anchor[0]).abs() < 0.01);
                        assert!((pos[1] - anchor[1]).abs() < 0.01);
                        assert!((pos[2] - anchor[2]).abs() < 0.01);
                    }
                    _ => panic!("expected Placeable room shell"),
                }
            }
            for npc_tag in [TAG_099_NPC, TAG_118_NPC, TAG_132_NPC, TAG_063_NPC] {
                let cid = find_creature_by_tag(&r, npc_tag).expect("faction contact spawned");
                let c = &r.creature_of(cid).unwrap().data;
                assert_eq!(c.object.area, area.header.id);
                assert_eq!(c.commandable, 1);
                assert!(r.server.states.get(&cid).is_some_and(|s| s.spawned && s.commandable));
            }
        }
    }

    fn assert_walkmesh_perimeter_cycles_closed(room_name: &str, wm: &tsl_formats::bwm::Walkmesh) {
        assert!(!wm.edges.is_empty(), "{room_name}: missing perimeter edges");
        assert!(!wm.perimeters.is_empty(), "{room_name}: missing perimeter loop ends");
        assert_eq!(
            *wm.perimeters.last().unwrap() as usize,
            wm.edges.len(),
            "{room_name}: final perimeter end must match total edge count"
        );
        let mut loop_start = 0usize;
        for &end in &wm.perimeters {
            let loop_end = end as usize;
            assert!(loop_end > loop_start + 2, "{room_name}: degenerate loop {loop_start}..{loop_end}");
            for idx in loop_start..loop_end {
                let next = if idx + 1 == loop_end { loop_start } else { idx + 1 };
                let e_cur = wm.edges[idx].edge as usize;
                let e_nxt = wm.edges[next].edge as usize;
                let v_cur = wm.faces[e_cur / 3][(e_cur % 3 + 1) % 3];
                let u_nxt = wm.faces[e_nxt / 3][e_nxt % 3];
                assert_eq!(
                    v_cur, u_nxt,
                    "{room_name}: broken perimeter chain at edge {idx}->{next} (v={v_cur} != u={u_nxt})"
                );
                assert!(
                    wm.adjacency[e_cur / 3][e_cur % 3] < 0,
                    "{room_name}: interior edge {e_cur} placed on perimeter"
                );
            }
            loop_start = loop_end;
        }
    }

    #[test]
    fn offgrid_walkmesh_perimeters_chain_cyclically_and_allow_unobstructed_direct_line() {
        let mut wm_area = tsl_walkmesh::test_mesh::two_rooms();
        append_offgrid_rooms_walkmesh(&mut wm_area);

        // 1. Verify exact cyclic head-to-tail perimeter chaining across ALL 4 off-grid rooms
        //    (single-zone Mod 099/118 AND 2-zone welded Mod 132/063 with zero diagonal chords!).
        for (room, expected_edges, pts) in [
            (
                OffgridModuleRoom::Mod099,
                4usize,
                [MOD099_ENTRY_POS, MOD099_ANCHOR, MOD099_NPC_POS, MOD099_TERM_POS, MOD099_LAUNCH_POS],
            ),
            (
                OffgridModuleRoom::Mod118,
                4usize,
                [MOD118_ENTRY_POS, MOD118_ANCHOR, MOD118_NPC_POS, MOD118_TERM_POS, MOD118_LAUNCH_POS],
            ),
            (
                OffgridModuleRoom::Mod132,
                10usize,
                [MOD132_ENTRY_POS, MOD132_ANCHOR, MOD132_NPC_POS, MOD132_TERM_POS, MOD132_LAUNCH_POS],
            ),
            (
                OffgridModuleRoom::Mod063,
                10usize,
                [MOD063_ENTRY_POS, MOD063_ANCHOR, MOD063_NPC_POS, MOD063_TERM_POS, MOD063_LAUNCH_POS],
            ),
        ] {
            let name = room.room_name();
            let room_idx = wm_area
                .rooms
                .iter()
                .position(|r| r.model.as_str().eq_ignore_ascii_case(name))
                .expect("offgrid room appended");
            let wm = wm_area.rooms[room_idx].walkmesh.as_ref().expect("room walkmesh");
            assert_eq!(wm.edges.len(), expected_edges, "{name} expected {expected_edges} boundary edges");
            assert_eq!(wm.perimeters, vec![expected_edges as u32], "{name} expected single closed loop");
            assert_walkmesh_perimeter_cycles_closed(name, wm);

            // Verify RoomMesh::clip_segment reports `inside == true` at the room's entry, anchor,
            // NPC, terminal, and launch deck coordinates!
            let rmesh = wm_area.room_mesh(room_idx).expect("RoomMesh");
            for pt in pts {
                let clipped = rmesh.clip_segment(pt, pt).expect("point clip");
                assert!(
                    clipped.inside,
                    "{name}: RoomMesh::clip_segment({pt:?}) returned outside (broken perimeter!)"
                );
            }
        }

        // 2. Verify full unobstructed `tsl_walkmesh::Area::test_direct_line` traversal across
        //    every interior pair & cross-zone seam in Mod 099, 118, 132, and 063!
        let walks: [(&str, [f32; 3], [f32; 3]); 14] = [
            // Mod 099
            ("099 entry->npc", MOD099_ENTRY_POS, MOD099_NPC_POS),
            ("099 entry->term", MOD099_ENTRY_POS, MOD099_TERM_POS),
            ("099 entry->launch", MOD099_ENTRY_POS, MOD099_LAUNCH_POS),
            ("099 sw->ne diag", [-249.0, -168.0, OFFGRID_Z], [-231.0, -150.0, OFFGRID_Z]),
            // Mod 118
            ("118 entry->npc", MOD118_ENTRY_POS, MOD118_NPC_POS),
            ("118 entry->launch", MOD118_ENTRY_POS, MOD118_LAUNCH_POS),
            ("118 nw->se diag", [-249.0, 219.0, OFFGRID_Z], [-231.0, 201.0, OFFGRID_Z]),
            // Mod 132 (2-zone welded: South Command Deck -> North Patrol Gantry Bay)
            ("132 entry->npc", MOD132_ENTRY_POS, MOD132_NPC_POS),
            ("132 entry->term", MOD132_ENTRY_POS, MOD132_TERM_POS),
            ("132 cross-zone entry->launch", MOD132_ENTRY_POS, MOD132_LAUNCH_POS),
            ("132 z2 west->east apron", [228.0, 218.0, OFFGRID_Z], [252.0, 218.0, OFFGRID_Z]),
            // Mod 063 (2-zone welded: Wide South Bonded Vault -> Narrow North Stasis Lab)
            ("063 entry->npc", MOD063_ENTRY_POS, MOD063_NPC_POS),
            ("063 z1 west->east vault", [348.0, -164.0, OFFGRID_Z], [372.0, -164.0, OFFGRID_Z]),
            ("063 cross-zone entry->launch", MOD063_ENTRY_POS, MOD063_LAUNCH_POS),
        ];
        for (lbl, start, end) in walks {
            let verdict = wm_area
                .test_direct_line(start, end, 0.4, 1.8)
                .expect("test_direct_line");
            assert_eq!(
                verdict,
                tsl_walkmesh::DirectLine::Clear,
                "{lbl}: expected DirectLine::Clear from {start:?} to {end:?}, got {verdict:?}"
            );
        }

        // 3. Verify `chain_walkmesh_perimeter_edges` handles multi-loop meshes (outer loop +
        //    inner hole) AND preserves explicit transition ids!
        let donut_faces: Vec<[u32; 3]> = vec![
            // Bottom ring strip (outer 0-1, inner 4-5)
            [0, 1, 5], [0, 5, 4],
            // Right ring strip (outer 1-2, inner 5-6)
            [1, 2, 6], [1, 6, 5],
            // Top ring strip (outer 2-3, inner 6-7)
            [2, 3, 7], [2, 7, 6],
            // Left ring strip (outer 3-0, inner 7-4)
            [3, 0, 4], [3, 4, 7],
        ];
        let f_cnt = donut_faces.len();
        let mut donut_adj = vec![[-1i32; 3]; f_cnt];
        for fi in 0..f_cnt {
            for side in 0..3 {
                let u = donut_faces[fi][side];
                let v = donut_faces[fi][(side + 1) % 3];
                'find_adj: for fj in 0..f_cnt {
                    if fj == fi {
                        continue;
                    }
                    for sj in 0..3 {
                        if donut_faces[fj][sj] == v && donut_faces[fj][(sj + 1) % 3] == u {
                            donut_adj[fi][side] = (fj * 3 + sj) as i32;
                            break 'find_adj;
                        }
                    }
                }
            }
        }
        let mut d_edges = vec![tsl_formats::bwm::PerimeterEdge {
            edge: 0, // outer bottom edge 0->1
            transition: 7,
        }];
        let mut d_perims = Vec::new();
        chain_walkmesh_perimeter_edges(&donut_faces, &donut_adj, &mut d_edges, &mut d_perims);
        assert_eq!(d_perims, vec![4, 8], "donut mesh must produce 2 closed 4-edge loops");
        assert_eq!(
            d_edges.iter().find(|e| e.edge == 0).map(|e| e.transition),
            Some(7),
            "existing edge transition must be preserved across chaining"
        );
    }
}
