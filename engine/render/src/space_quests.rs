//! Project Redemption -- Complete Discovery, Questgiver, Umbilical Mod, Custom 3D Debrief Areas
//! & Multi-Beat KOTOR II Post-Mission Conversation System for ALL 9 `StarfighterMission` Sorties
//! (`space_quests.rs`).
//!
//! 100% clean-room original 3951 BBY writing & RPG integration (`LEGAL.md` / `PR-SCL v1.0`).
//! Keeps all persistent state inside standard `GLOBALVARS.res` number globals (`<= 21` ASCII bytes)
//! without modifying `engine/sim/` or any retail KOTOR II game file on disk.

use std::collections::{HashMap, VecDeque};
use std::f32::consts::FRAC_PI_2;
use std::fs;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

use glam::{Mat4, Vec3};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_sim::area::Thing;
use tsl_sim::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_HUTT, GLOBAL_ECON_MANDO, GLOBAL_ECON_REPUBLIC,
    GLOBAL_REP_STABILITY, GLOBAL_SPACE_MISSIONS, GLOBAL_SPACE_MISSIONS_HI, GLOBAL_SPACE_RANK,
    GalacticEconomy, StarfighterMission, adjust_goto_influence, claim_goto_stabilization_dividend,
    discover_space_mission, ensure_globals as ensure_phase_d_globals, galactic_economy,
    get_global as get_sim_global, set_global as set_sim_global,
};
use tsl_sim::script::Runner;
use tsl_sim::telos_ambush::AmbushResolution;
use tsl_world::ObjectId;
use winit::keyboard::KeyCode;

use crate::gamepad::{PadFrame, button as pad_btn};
use crate::phase_d_arcade::{
    BakedTexturedModel, Hud2D, MatKey, MeshBuilder, RawTex, TexVert3D, Uniforms3D, Vert2D, Vert3D,
};
use crate::space_boarding::{
    BoardingOutcome, BoardingResult, CameraPreset, CharacterModelKey, CompanionId, JsonScan,
    JsonVal, SpaceCharacterLib, SpeciesKind, draw_kotor_box, draw_wrapped_text, emit_companion_figure,
    emit_humanoid, find_interior_file, load_glb_model_from_path, parse_cam,
};
use crate::space_combat::SortieOutcomeSummary;
use crate::space_voice::{Hk47Cue, play_hk47, stop_hk47};

// =================================================================================================
// 1. Persistent Globals (`<= 21` ASCII bytes) & Arcade <-> RPG Handoff Bridges
// =================================================================================================

/// Persistent `GLOBALVARS.res` number global (`0` = none, `1` = Flexible Boarding Umbilical installed).
pub const GLOBAL_SPC_UMBILICAL: &str = "PR_SPC_UMBILICAL";

/// Per-mission ending resolution globals (`PR_SPC_END_0` .. `PR_SPC_END_8`, all `<= 12` ASCII bytes).
pub const GLOBAL_SPC_END: [&str; 9] = [
    "PR_SPC_END_0",
    "PR_SPC_END_1",
    "PR_SPC_END_2",
    "PR_SPC_END_3",
    "PR_SPC_END_4",
    "PR_SPC_END_5",
    "PR_SPC_END_6",
    "PR_SPC_END_7",
    "PR_SPC_END_8",
];

/// Credit cost for Tienn Tubb (`301NAR`) to weld the alternate Flexible Boarding Umbilical.
pub const TIENN_UMBILICAL_COST: u32 = 750;

/// Live RPG context handed from `playsim` / `gui_galaxy` into `phase_d_arcade` before launching a sortie.
static ARCADE_CTX_UMBILICAL: AtomicBool = AtomicBool::new(true);
static ARCADE_CTX_FORCE_SIGHT: AtomicBool = AtomicBool::new(true);
static ARCADE_PRESELECTED_PARTY: Mutex<Option<[CompanionId; 2]>> = Mutex::new(None);

pub fn set_arcade_rpg_context(umbilical: bool, has_force_sight: bool) {
    ARCADE_CTX_UMBILICAL.store(umbilical, Ordering::SeqCst);
    ARCADE_CTX_FORCE_SIGHT.store(has_force_sight, Ordering::SeqCst);
}

pub fn arcade_rpg_context() -> (bool, bool) {
    (
        ARCADE_CTX_UMBILICAL.load(Ordering::SeqCst),
        ARCADE_CTX_FORCE_SIGHT.load(Ordering::SeqCst),
    )
}

/// Hands companions selected in vanilla KOTOR II's `gui_party::PartySelection` (`partyselect_p.gui`)
/// directly to `space_boarding::BoardingState` so RPG mode uses the native vanilla party picker!
pub fn set_arcade_preselected_party(party: Option<[CompanionId; 2]>) {
    if let Ok(mut g) = ARCADE_PRESELECTED_PARTY.lock() {
        *g = party;
    }
}

pub fn take_arcade_preselected_party() -> Option<[CompanionId; 2]> {
    ARCADE_PRESELECTED_PARTY.lock().ok().and_then(|mut g| g.take())
}

/// Maps vanilla KOTOR II `PARTYTABLE.res` NPC index (`0..=11`) to `space_boarding::CompanionId`.
pub fn companion_from_npc_id(npc_id: i32) -> Option<CompanionId> {
    match npc_id {
        0 => Some(CompanionId::Atton),
        1 => Some(CompanionId::BaoDur),
        2 => Some(CompanionId::Mandalore),
        3 => Some(CompanionId::G0T0),
        4 => Some(CompanionId::Handmaiden),
        5 => Some(CompanionId::Hk47),
        6 => Some(CompanionId::Kreia),
        7 => Some(CompanionId::Atton), // Mira -> scoundrel companion slot
        8 => Some(CompanionId::T3M4),
        9 => Some(CompanionId::Visas),
        10 => Some(CompanionId::Mandalore), // Hanharr -> heavy shock-trooper slot
        11 => Some(CompanionId::Disciple),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct PendingRpgResolution {
    mission: StarfighterMission,
    boarding: Option<BoardingResult>,
    ending: Option<EndingDialogueOutcome>,
}

static PENDING_RPG_RESOLUTIONS: Mutex<VecDeque<PendingRpgResolution>> = Mutex::new(VecDeque::new());

pub fn push_pending_rpg_resolution(
    mission: StarfighterMission,
    boarding: Option<BoardingResult>,
    ending: Option<EndingDialogueOutcome>,
) {
    if let Ok(mut q) = PENDING_RPG_RESOLUTIONS.lock() {
        q.push_back(PendingRpgResolution {
            mission,
            boarding,
            ending,
        });
    }
}

pub fn drain_pending_rpg_resolutions(runner: &mut Runner) -> usize {
    let mut items = Vec::new();
    if let Ok(mut q) = PENDING_RPG_RESOLUTIONS.lock() {
        while let Some(item) = q.pop_front() {
            items.push(item);
        }
    }
    let count = items.len();
    for item in items {
        if let Some(ref b) = item.boarding {
            apply_boarding_result(runner, b);
        }
        if let Some(ref e) = item.ending {
            apply_ending_outcome(runner, item.mission, e);
        }
    }
    count
}

// =================================================================================================
// 2. Custom 3D Questgiver Debrief Area Manifest & GLB Library (`assets/space_interiors/`)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DebriefAreaKey {
    CitadelTsf,
    EbonHawkHold,
    DxunCamp,
    NarShaddaaDock,
}

impl DebriefAreaKey {
    pub const ALL: [DebriefAreaKey; 4] = [
        Self::CitadelTsf,
        Self::EbonHawkHold,
        Self::DxunCamp,
        Self::NarShaddaaDock,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::CitadelTsf => "citadel_tsf",
            Self::EbonHawkHold => "ebon_hawk_hold",
            Self::DxunCamp => "dxun_camp",
            Self::NarShaddaaDock => "nar_shaddaa_dock",
        }
    }

    pub fn glb_filename(self) -> &'static str {
        match self {
            Self::CitadelTsf => "debrief_citadel_tsf.glb",
            Self::EbonHawkHold => "debrief_ebon_hawk_hold.glb",
            Self::DxunCamp => "debrief_dxun_camp.glb",
            Self::NarShaddaaDock => "debrief_nar_shaddaa_dock.glb",
        }
    }

    pub fn for_mission(mission: StarfighterMission, escaped_to_dxun: bool) -> Self {
        match mission {
            StarfighterMission::TelosExchangeAmbush
            | StarfighterMission::PeragusDebris
            | StarfighterMission::RepublicConvoyEscort => Self::CitadelTsf,
            StarfighterMission::OnderonBlockade => {
                if escaped_to_dxun {
                    Self::EbonHawkHold
                } else {
                    Self::CitadelTsf
                }
            }
            StarfighterMission::DxunMandalorianRaid => Self::DxunCamp,
            StarfighterMission::NarShaddaaConvoy | StarfighterMission::NalHuttaYachtHeist => {
                Self::NarShaddaaDock
            }
            StarfighterMission::ExchangeShadowFleet | StarfighterMission::UnknownRegionsVanguard => {
                Self::EbonHawkHold
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct DebriefAreaLayout {
    pub glb_file: String,
    pub questgiver_pos: [f32; 3],
    pub exile_pos: [f32; 3],
    pub companion_positions: [[f32; 3]; 2],
    pub cam_establishing: CameraPreset,
    pub cam_questgiver_closeup: CameraPreset,
    pub cam_exile_closeup: CameraPreset,
    pub cam_companion_closeup: CameraPreset,
    pub key_light_pos: [f32; 4],
    pub key_light_col: [f32; 3],
    pub accent_light_pos: [f32; 3],
    pub accent_light_col: [f32; 3],
}

impl Default for DebriefAreaLayout {
    fn default() -> Self {
        Self {
            glb_file: "debrief_citadel_tsf.glb".to_string(),
            questgiver_pos: [0.0, 0.0, 2.2],
            exile_pos: [0.0, 0.0, -2.2],
            companion_positions: [[-1.45, 0.0, -3.35], [1.45, 0.0, -3.35]],
            cam_establishing: CameraPreset {
                pos: [-3.95, 2.20, -4.25],
                target: [0.35, 1.40, 2.40],
                fov_deg: 56.0,
            },
            cam_questgiver_closeup: CameraPreset {
                pos: [1.12, 1.64, -0.45],
                target: [0.0, 1.48, 2.20],
                fov_deg: 40.0,
            },
            cam_exile_closeup: CameraPreset {
                pos: [-1.12, 1.64, 0.45],
                target: [0.0, 1.48, -2.20],
                fov_deg: 42.0,
            },
            cam_companion_closeup: CameraPreset {
                pos: [0.85, 1.58, -0.85],
                target: [-1.45, 1.45, -3.35],
                fov_deg: 42.0,
            },
            key_light_pos: [0.0, 4.25, 0.5, 14.0],
            key_light_col: [0.96, 0.90, 0.80],
            accent_light_pos: [0.0, 1.35, 0.0],
            accent_light_col: [0.22, 0.88, 1.00],
        }
    }
}

struct LoadedDebriefArea {
    layout: DebriefAreaLayout,
    model: Option<BakedTexturedModel>,
}

struct DebriefAreaLib {
    areas: HashMap<DebriefAreaKey, LoadedDebriefArea>,
    textures: HashMap<String, RawTex>,
}

fn parse_debrief_area_entry(v: &JsonVal, default_glb: &str) -> DebriefAreaLayout {
    let mut l = DebriefAreaLayout {
        glb_file: default_glb.to_string(),
        ..DebriefAreaLayout::default()
    };
    if let Some(s) = v.get("glb_file").or_else(|| v.get("file")).and_then(JsonVal::as_str) {
        l.glb_file = s.to_string();
    }
    if let Some(p) = v.get("questgiver_pos").and_then(JsonVal::as_vec3) {
        l.questgiver_pos = p;
    }
    if let Some(p) = v.get("exile_pos").and_then(JsonVal::as_vec3) {
        l.exile_pos = p;
    }
    if let Some(arr) = v.get("companion_positions").and_then(JsonVal::as_arr) {
        for (i, it) in arr.iter().take(2).enumerate() {
            if let Some(p) = it.as_vec3() {
                l.companion_positions[i] = p;
            }
        }
    }
    let cams = v.get("camera_presets").unwrap_or(v);
    if let Some(c) = parse_cam(cams.get("cam_establishing").or_else(|| cams.get("establishing"))) {
        l.cam_establishing = c;
    }
    if let Some(c) = parse_cam(cams.get("cam_questgiver_closeup").or_else(|| cams.get("questgiver_closeup"))) {
        l.cam_questgiver_closeup = c;
    }
    if let Some(c) = parse_cam(cams.get("cam_exile_closeup").or_else(|| cams.get("exile_closeup"))) {
        l.cam_exile_closeup = c;
    }
    if let Some(c) = parse_cam(cams.get("cam_companion_closeup").or_else(|| cams.get("companion_closeup"))) {
        l.cam_companion_closeup = c;
    }
    if let Some(lights) = v.get("lights").and_then(JsonVal::as_arr) {
        if let Some(k0) = lights.first() {
            if let Some(p) = k0.get("pos").and_then(JsonVal::as_vec3) {
                let rad = k0.get("radius").and_then(JsonVal::as_f32).unwrap_or(14.0);
                l.key_light_pos = [p[0], p[1], p[2], rad];
            }
            if let Some(c) = k0.get("color").and_then(JsonVal::as_vec3) {
                l.key_light_col = c;
            }
        }
        if let Some(k1) = lights.get(1) {
            if let Some(p) = k1.get("pos").and_then(JsonVal::as_vec3) {
                l.accent_light_pos = p;
            }
            if let Some(c) = k1.get("color").and_then(JsonVal::as_vec3) {
                l.accent_light_col = c;
            }
        }
    }
    l
}

impl DebriefAreaLib {
    fn global() -> &'static DebriefAreaLib {
        static CACHE: OnceLock<DebriefAreaLib> = OnceLock::new();
        CACHE.get_or_init(Self::load_from_disk)
    }

    fn load_from_disk() -> Self {
        let mut parsed_layouts: HashMap<DebriefAreaKey, DebriefAreaLayout> = HashMap::new();
        if let Some(path) = find_interior_file("debrief_areas_manifest.json")
            && let Ok(raw) = fs::read_to_string(&path)
            && let Some(root) = JsonScan::parse(&raw)
        {
            let container = root.get("areas").unwrap_or(&root);
            for &key in &DebriefAreaKey::ALL {
                let legacy_id = format!("debrief_{}", key.id());
                if let Some(entry) = container.get(key.id()).or_else(|| container.get(&legacy_id)) {
                    parsed_layouts.insert(key, parse_debrief_area_entry(entry, key.glb_filename()));
                }
            }
        }

        let mut areas = HashMap::new();
        let mut textures = HashMap::new();
        // Also merge sculpted 3D character PBR textures so `SpaceQuestEndingState::scene_textures()` has everything!
        let char_lib = SpaceCharacterLib::global();
        for (k, v) in &char_lib.textures {
            textures.insert(k.clone(), v.clone());
        }

        for &key in &DebriefAreaKey::ALL {
            let layout = parsed_layouts.remove(&key).unwrap_or_else(|| DebriefAreaLayout {
                glb_file: key.glb_filename().to_string(),
                ..DebriefAreaLayout::default()
            });
            let model = find_interior_file(&layout.glb_file)
                .and_then(|p| load_glb_model_from_path(&p, key.id()))
                .map(|(m, t)| {
                    textures.extend(t);
                    m
                });
            areas.insert(key, LoadedDebriefArea { layout, model });
        }
        Self { areas, textures }
    }
}

// =================================================================================================
// 3. Complete Registry of All 9 Space Mission Quests (`MissionQuestSpec`)
// =================================================================================================

#[derive(Clone, Debug)]
pub struct MissionQuestSpec {
    pub mission: StarfighterMission,
    pub index: usize,
    pub planet_name: &'static str,
    pub module_code: &'static str,
    pub location_detail: &'static str,
    pub questgiver_name: &'static str,
    pub questgiver_tag: &'static str,
    pub discovery_rule: &'static str,
    pub grants_umbilical: bool,
    pub supports_boarding: bool,
    pub unique_objective_title: &'static str,
    pub unique_objective_summary: &'static str,
    pub ending_scene_title: &'static str,
    pub econ_preview: &'static str,
}

impl MissionQuestSpec {
    pub fn galaxy_origin_line(&self) -> String {
        format!(
            "ORIGIN: {} ({}) - {}",
            self.planet_name.to_ascii_uppercase(),
            self.module_code,
            self.questgiver_name.to_ascii_uppercase()
        )
    }

    pub fn galaxy_objective_line(&self) -> String {
        format!("OBJECTIVE: {}", self.unique_objective_title)
    }

    pub fn full_galaxy_tooltip(&self, umbilical_installed: bool, econ: &GalacticEconomy) -> String {
        let umb_line = if self.supports_boarding {
            if umbilical_installed {
                "UMBILICAL: ARMED - COCKPIT BREACH READY"
            } else {
                "UMBILICAL: UNINSTALLED - SEE VAREK (202TEL) OR TIENN (301NAR)"
            }
        } else {
            "SORTIE MODE: DEEP-SPACE TACTICAL ENGAGEMENT"
        };
        format!(
            "{}\n{}\n{}\n{}\nECON FORECAST: {} | REP STABILITY {}% ({})",
            self.galaxy_origin_line(),
            self.galaxy_objective_line(),
            self.unique_objective_summary,
            umb_line,
            self.econ_preview,
            econ.republic_stability,
            econ.stability_label()
        )
    }
}

pub fn umbilical_badge(installed: bool) -> (&'static str, [f32; 3]) {
    if installed {
        ("UMBILICAL: ARMED - COCKPIT BREACH READY", [0.60, 0.42, 1.00])
    } else {
        ("UMBILICAL: UNINSTALLED - SEE VAREK 202TEL OR TIENN 301NAR", [0.96, 0.72, 0.25])
    }
}

pub fn mission_index(mission: StarfighterMission) -> usize {
    match mission {
        StarfighterMission::PeragusDebris => 0,
        StarfighterMission::TelosExchangeAmbush => 1,
        StarfighterMission::RepublicConvoyEscort => 2,
        StarfighterMission::OnderonBlockade => 3,
        StarfighterMission::DxunMandalorianRaid => 4,
        StarfighterMission::NarShaddaaConvoy => 5,
        StarfighterMission::NalHuttaYachtHeist => 6,
        StarfighterMission::ExchangeShadowFleet => 7,
        StarfighterMission::UnknownRegionsVanguard => 8,
    }
}

static MISSION_QUEST_SPECS: [MissionQuestSpec; 9] = [
    MissionQuestSpec {
        mission: StarfighterMission::PeragusDebris,
        index: 0,
        planet_name: "Telos Citadel",
        module_code: "201TEL",
        location_detail: "Dock Module 126 - Republic Fuel Authority Desk",
        questgiver_name: "Chief Fuel Engineer Daro Vekk",
        questgiver_tag: "pr_fuel_vekk",
        discovery_rule: "Visit Telos Citadel Docks (201TEL/202TEL) or Citadel HoloNet after Peragus.",
        grants_umbilical: false,
        supports_boarding: false,
        unique_objective_title: "CHAIN-BLAST FUEL POCKETS + SALVAGE BARGE COUPLING",
        unique_objective_summary: "Detonate 6 volatile Peragian fuel pockets to wipe scavenger wings without scorching 3 drifting Republic fuel barges, then lock jump beacons within 115m.",
        ending_scene_title: "Chief Engineer Daro Vekk & Jana Lorso Debrief (201TEL)",
        econ_preview: "REP +14, EXC -6, STAB +10..+12 (or Czerka hijack)",
    },
    MissionQuestSpec {
        mission: StarfighterMission::TelosExchangeAmbush,
        index: 1,
        planet_name: "Telos Citadel",
        module_code: "202TEL",
        location_detail: "Entertainment Module 081 - TSF Liaison Corridor",
        questgiver_name: "TSF Inspector Varek",
        questgiver_tag: "pr_pir_varek",
        discovery_rule: "Speak with TSF Inspector Varek in 202TEL (installs Flexible Boarding Umbilical free!).",
        grants_umbilical: true,
        supports_boarding: true,
        unique_objective_title: "DISARM SUPPLY FRIGATES + COCKPIT UMBILICAL BREACH",
        unique_objective_summary: "Strip turrets and launchers from Iron Ledger and Velvet Tariff, wipe Scuttle Wing, then clamp the Flexible Boarding Umbilical onto Iron Ledger's cockpit to judge Capt. Skarrk Vess under Force Sight!",
        ending_scene_title: "Pirate Freighter Boarding Interior -> TSF Inspector Varek Debrief (202TEL)",
        econ_preview: "REP +18..+20, EXC -18..-22, STAB +16..+20",
    },
    MissionQuestSpec {
        mission: StarfighterMission::RepublicConvoyEscort,
        index: 2,
        planet_name: "Telos Citadel",
        module_code: "201TEL",
        location_detail: "Dock Module 126 - Republic Navy Dispatch",
        questgiver_name: "Cmdr. Harlan Corvus",
        questgiver_tag: "pr_cmdr_corvus",
        discovery_rule: "Speak with Cmdr. Harlan Corvus in 201TEL (Admiral Onasi's Outer Rim liaison).",
        grants_umbilical: false,
        supports_boarding: false,
        unique_objective_title: "GRAVITY-WELL INTERDICTOR BREAKOUT + TORPEDO INTERCEPT",
        unique_objective_summary: "Shatter 3 Interdictor Gravity-Well Pylons so battleship RNS Resolute charges its hyperdrive to 100% while shooting down incoming heavy anti-capital torpedoes.",
        ending_scene_title: "Cmdr. Harlan Corvus & RNS Resolute Hololink Debrief (201TEL)",
        econ_preview: "REP +24, EXC -8, STAB +18..+20 (Major G0-T0 surge)",
    },
    MissionQuestSpec {
        mission: StarfighterMission::OnderonBlockade,
        index: 3,
        planet_name: "Onderon Iziz",
        module_code: "501OND",
        location_detail: "Iziz Spaceport Gate / Onderon-Dxun Orbit (421DXN / 505OND)",
        questgiver_name: "Capt. Riiken (Royalist Patrol)",
        questgiver_tag: "pr_capt_riiken",
        discovery_rule: "Story intercept on Onderon approach (421DXN / 505OND) or Capt. Riiken in 501OND.",
        grants_umbilical: false,
        supports_boarding: false,
        unique_objective_title: "ORBITAL CIVIL WAR CROSSFIRE + DXUN ESCAPE VECTOR",
        unique_objective_summary: "Endure Vaklu's IFF jamming crossfire and Ace Capt. Tarkan Vex; either sprint into the Dxun Atmospheric Escape Corridor or shatter the orbital blockade.",
        ending_scene_title: "Dxun Canopy Descent (Atton & Kreia) / Capt. Riiken Debrief (501OND)",
        econ_preview: "REP +16, MND +4..+12, STAB +14",
    },
    MissionQuestSpec {
        mission: StarfighterMission::DxunMandalorianRaid,
        index: 4,
        planet_name: "Dxun Camp",
        module_code: "403DXN",
        location_detail: "Mandalorian Camp - Command Circle",
        questgiver_name: "Mandalore & Kelborn",
        questgiver_tag: "mandalore",
        discovery_rule: "Speak with Mandalore (Canderous Ordo) or Kelborn at the Dxun Command Circle (403DXN).",
        grants_umbilical: false,
        supports_boarding: false,
        unique_objective_title: "BASILISK DROP-FLOOR HONOR + KANDOSII VENTRAL TRENCH RUN",
        unique_objective_summary: "Intercept diving Basilisk War Droids above Dxun's -260m drop floor for Honor points, then dive under the Kandosii dreadnought within 165m to tag 3 ventral heat vents.",
        ending_scene_title: "Mandalore & Kelborn Command Circle Debrief (403DXN)",
        econ_preview: "MND +24..+28, REP +10, STAB +12..+14",
    },
    MissionQuestSpec {
        mission: StarfighterMission::NarShaddaaConvoy,
        index: 5,
        planet_name: "Nar Shaddaa",
        module_code: "303NAR",
        location_detail: "Nar Shaddaa Docks - Pylon 3 (Alt Umbilical via Tienn Tubb in 301NAR)",
        questgiver_name: "Auditor Nerris Sol",
        questgiver_tag: "pr_aud_sol",
        discovery_rule: "Meet Auditor Nerris Sol at Docks Pylon 3 (303NAR); Tienn Tubb (301NAR) sells Umbilical for 750 CR.",
        grants_umbilical: false,
        supports_boarding: true,
        unique_objective_title: "STEALTH TRANSPONDER ID-SCAN + SHELL FREIGHTER INTERDICTION",
        unique_objective_summary: "Fly within 155m of yellow orbital traffic to scan and unmask 3 IGBC/Exchange Shell Runners without harming refugee haulers, then seize the IGBC Ledger or breach Ledger-1.",
        ending_scene_title: "Optional Ledger-1 Boarding -> Auditor Nerris Sol Debrief (303NAR)",
        econ_preview: "REP +16, EXC -16, STAB +14..+16",
    },
    MissionQuestSpec {
        mission: StarfighterMission::NalHuttaYachtHeist,
        index: 6,
        planet_name: "Nar Shaddaa",
        module_code: "303NAR",
        location_detail: "Nar Shaddaa Docks - Vogga's Warehouse",
        questgiver_name: "Vogga the Hutt (via Domo)",
        questgiver_tag: "vogga",
        discovery_rule: "Speak with Domo & Vogga the Hutt in 303NAR Warehouse regarding Telos fuel monopoly.",
        grants_umbilical: false,
        supports_boarding: true,
        unique_objective_title: "HUTT SENSOR BUOYS + YACHT VAULT CLAMPS + HOT EXTRACTION",
        unique_objective_summary: "Silence 4 sweeping Hutt sensor buoys, snipe 3 gold belly vault clamps off Sovereign's Greed to scoop Telos fuel bearer-bonds, then boost through the gold Extraction Ring or breach Gilded Tithe.",
        ending_scene_title: "Optional Gilded Tithe Boarding -> Vogga & Domo Debrief (303NAR)",
        econ_preview: "HUT -20, REP +12, EXC +10, STAB +12..+16",
    },
    MissionQuestSpec {
        mission: StarfighterMission::ExchangeShadowFleet,
        index: 7,
        planet_name: "Ebon Hawk",
        module_code: "003EBO",
        location_detail: "Ebon Hawk Main Hold (after 351NAR; fallback Bao-Dur 301NAR/306NAR)",
        questgiver_name: "G0-T0",
        questgiver_tag: "g0t0",
        discovery_rule: "Confer with G0-T0 aboard the Ebon Hawk (003EBO) after escaping G0-T0's Yacht (351NAR).",
        grants_umbilical: false,
        supports_boarding: false,
        unique_objective_title: "CLOAKING VISION HUNTER + EMP DE-CLOAK RELAYS + STASIS MINES",
        unique_objective_summary: "Blast 3 Cloak Relay Satellites to trigger 450m EMP bursts that rip the Stygium-cloaked Vision flagship into a 1.5x Exposed Core window while dodging emerald Stasis Web Mines.",
        ending_scene_title: "G0-T0 Strategic Economy & Stabilization Dividend Debrief (003EBO)",
        econ_preview: "REP +22, EXC -24, STAB +14..+16 (+G0-T0 Dividend)",
    },
    MissionQuestSpec {
        mission: StarfighterMission::UnknownRegionsVanguard,
        index: 8,
        planet_name: "Ebon Hawk",
        module_code: "003EBO",
        location_detail: "Navicomputer (unlocked via Dantooine 602DAN/605DAN or Korriban 701KOR)",
        questgiver_name: "T3-M4 & Kreia",
        questgiver_tag: "t3m4",
        discovery_rule: "Uncover Revan's Outer Rim astrogation fragment on Dantooine (602DAN/605DAN) or Korriban (701KOR).",
        grants_umbilical: false,
        supports_boarding: false,
        unique_objective_title: "4-PHASE CENTURION DREADNOUGHT SIEGE (OBELISKS -> BEAM -> DRONES -> CORE)",
        unique_objective_summary: "Shatter 3 Dark-Side Resonance Obelisks (P1), dodge crimson Axial Proton Beam sweeps (P2), purge Hull Repair Drones & Lord Malakor (P3), then crack the exposed ventral Hypermatter Core (P4).",
        ending_scene_title: "Ebon Hawk War-Council Scene (Kreia, T3-M4, Atton & G0-T0)",
        econ_preview: "REP +22, MND +12..+20, STAB +18..+22",
    },
];

pub fn mission_quest_spec(mission: StarfighterMission) -> &'static MissionQuestSpec {
    &MISSION_QUEST_SPECS[mission_index(mission)]
}

pub fn all_mission_quest_specs() -> &'static [MissionQuestSpec; 9] {
    &MISSION_QUEST_SPECS
}

// =================================================================================================
// 4. Umbilical Global, Discovery & Persistence Helpers (`tsl_sim::script::Runner`)
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_quest_globals(runner: &mut Runner) {
    ensure_phase_d_globals(runner);
    ensure_number_global(runner, GLOBAL_SPC_UMBILICAL);
    for g in GLOBAL_SPC_END {
        ensure_number_global(runner, g);
    }
    ensure_number_global(runner, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS);
}

pub fn has_umbilical_installed(runner: &Runner) -> bool {
    get_sim_global(runner, GLOBAL_SPC_UMBILICAL) != 0
}

pub fn install_umbilical(runner: &mut Runner) {
    ensure_quest_globals(runner);
    set_sim_global(runner, GLOBAL_SPC_UMBILICAL, 1);
}

pub fn purchase_umbilical_from_tienn(runner: &mut Runner) -> Result<(), &'static str> {
    ensure_quest_globals(runner);
    if has_umbilical_installed(runner) {
        return Ok(());
    }
    let Some(exile) = tsl_sim::disturbances::exile_pc(runner) else {
        return Err("No active Exile PC found");
    };
    let gold = match runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.objects.get(&ObjectId(exile)))
    {
        Some(Thing::Creature(c)) => c.data.gold,
        _ => 0,
    };
    if gold < TIENN_UMBILICAL_COST {
        return Err("Insufficient credits (requires 750 CR)");
    }
    adjust_pc_gold(runner, -(TIENN_UMBILICAL_COST as i32));
    install_umbilical(runner);
    Ok(())
}

pub fn mission_ending_code(runner: &Runner, mission: StarfighterMission) -> u8 {
    get_sim_global(runner, GLOBAL_SPC_END[mission_index(mission)])
}

pub fn discover_for_module_and_npc(
    runner: &mut Runner,
    module: &str,
    npc_tag: Option<&str>,
) -> Vec<StarfighterMission> {
    ensure_quest_globals(runner);
    let m = module.trim().to_ascii_lowercase();
    let tag = npc_tag.map(|t| t.trim().to_ascii_lowercase());

    let mut targets: Vec<StarfighterMission> = Vec::new();
    let mut varek_talk = false;
    match (m.as_str(), tag.as_deref()) {
        ("202tel", Some("pr_pir_varek" | "varek")) => {
            targets.push(StarfighterMission::TelosExchangeAmbush);
            varek_talk = true;
        }
        ("201tel", Some("pr_fuel_vekk" | "vekk")) => {
            targets.push(StarfighterMission::PeragusDebris);
        }
        ("201tel", Some("pr_cmdr_corvus" | "corvus")) => {
            targets.push(StarfighterMission::RepublicConvoyEscort);
        }
        ("201tel" | "202tel" | "203tel" | "207tel" | "211tel", None) => {
            targets.extend_from_slice(&[
                StarfighterMission::PeragusDebris,
                StarfighterMission::TelosExchangeAmbush,
                StarfighterMission::RepublicConvoyEscort,
            ]);
        }
        ("501ond" | "502ond", Some("pr_capt_riiken" | "riiken")) | ("421dxn" | "505ond", _) => {
            targets.push(StarfighterMission::OnderonBlockade);
        }
        ("501ond" | "502ond" | "503ond" | "510ond", None) => {
            targets.extend_from_slice(&[
                StarfighterMission::OnderonBlockade,
                StarfighterMission::DxunMandalorianRaid,
            ]);
        }
        ("401dxn" | "402dxn" | "403dxn", Some("mandalore" | "kelborn") | None) => {
            targets.push(StarfighterMission::DxunMandalorianRaid);
        }
        ("303nar", Some("pr_aud_sol" | "nerris_sol")) => {
            targets.push(StarfighterMission::NarShaddaaConvoy);
        }
        ("301nar", Some("tienn_tubb" | "tienn")) => {
            targets.push(StarfighterMission::NarShaddaaConvoy);
        }
        ("303nar", Some("vogga" | "domo")) => {
            targets.push(StarfighterMission::NalHuttaYachtHeist);
        }
        ("301nar" | "302nar" | "303nar" | "371nar", None) => {
            targets.extend_from_slice(&[
                StarfighterMission::NarShaddaaConvoy,
                StarfighterMission::NalHuttaYachtHeist,
                StarfighterMission::ExchangeShadowFleet,
            ]);
        }
        ("003ebo", Some("g0t0" | "goto")) | ("306nar", Some("baodur" | "bao_dur")) => {
            targets.push(StarfighterMission::ExchangeShadowFleet);
        }
        ("003ebo", Some("t3m4" | "t3_m4" | "kreia"))
        | ("601dan" | "602dan" | "605dan" | "701kor" | "702kor", _) => {
            targets.push(StarfighterMission::UnknownRegionsVanguard);
        }
        _ => {}
    }

    let mut newly = Vec::new();
    for mission in targets {
        if discover_space_mission(runner, mission) {
            newly.push(mission);
        }
    }
    if varek_talk && tsl_sim::phase_d::is_mission_discovered(runner, StarfighterMission::TelosExchangeAmbush) {
        install_umbilical(runner);
    }
    newly
}

fn clamp_econ(cur: u8, delta: i16) -> u8 {
    (cur as i16 + delta).clamp(0, 100) as u8
}

fn shift_economy(runner: &mut Runner, shift: (i16, i16, i16, i16, i16)) {
    ensure_quest_globals(runner);
    let e = galactic_economy(runner);
    set_sim_global(runner, GLOBAL_REP_STABILITY, clamp_econ(e.republic_stability, shift.0));
    set_sim_global(runner, GLOBAL_ECON_REPUBLIC, clamp_econ(e.republic, shift.1));
    set_sim_global(runner, GLOBAL_ECON_EXCHANGE, clamp_econ(e.exchange, shift.2));
    set_sim_global(runner, GLOBAL_ECON_HUTT, clamp_econ(e.hutt, shift.3));
    set_sim_global(runner, GLOBAL_ECON_MANDO, clamp_econ(e.mandalorian, shift.4));
    if shift.0 >= 10 {
        adjust_goto_influence(runner, 4);
    } else if shift.0 <= -6 {
        adjust_goto_influence(runner, -4);
    }
}

fn adjust_pc_gold(runner: &mut Runner, delta: i32) {
    let Some(exile) = tsl_sim::disturbances::exile_pc(runner) else {
        return;
    };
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

fn award_xp(runner: &mut Runner, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = tsl_sim::disturbances::exile_pc(runner) else {
        return;
    };
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        exile,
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

fn adjust_alignment(runner: &mut Runner, light: bool, pts: i32) {
    if pts <= 0 {
        return;
    }
    let Some(exile) = tsl_sim::disturbances::exile_pc(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    let align_const = if light { 2 } else { 3 };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(align_const),
            Value::Int(pts),
            Value::Int(0),
        ],
        exile,
    );
}

fn mark_mission_cleared(runner: &mut Runner, mission: StarfighterMission) {
    ensure_quest_globals(runner);
    let lo = get_sim_global(runner, GLOBAL_SPACE_MISSIONS) as u16;
    let hi = get_sim_global(runner, GLOBAL_SPACE_MISSIONS_HI) as u16;
    let mask = lo | (hi << 8) | mission.bit();
    set_sim_global(runner, GLOBAL_SPACE_MISSIONS, (mask & 0xff) as u8);
    set_sim_global(runner, GLOBAL_SPACE_MISSIONS_HI, (mask >> 8) as u8);
    set_sim_global(runner, GLOBAL_SPACE_RANK, (mask.count_ones() as u8).min(9));
}

pub fn apply_boarding_result(runner: &mut Runner, res: &BoardingResult) {
    ensure_quest_globals(runner);
    adjust_pc_gold(runner, res.credits_delta);
    award_xp(runner, res.xp_delta);
    adjust_alignment(runner, true, res.light_delta);
    adjust_alignment(runner, false, res.dark_delta);
    if res.undivided_points > 0 {
        let cur = get_sim_global(runner, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS);
        set_sim_global(
            runner,
            tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS,
            cur.saturating_add(res.undivided_points),
        );
    }
    shift_economy(runner, res.econ_shift);
    let code = match res.outcome {
        BoardingOutcome::ArrestedAllForTsf | BoardingOutcome::ForceSightMerciful => 1,
        BoardingOutcome::ForceSightLawgiver => 4,
        BoardingOutcome::KilledAllAndLooted | BoardingOutcome::ForceSightFlawed => 3,
    };
    set_sim_global(runner, GLOBAL_SPC_END[mission_index(res.mission)], code);
    mark_mission_cleared(runner, res.mission);
}

pub fn apply_ending_outcome(
    runner: &mut Runner,
    mission: StarfighterMission,
    outcome: &EndingDialogueOutcome,
) {
    ensure_quest_globals(runner);
    set_sim_global(
        runner,
        GLOBAL_SPC_END[mission_index(mission)],
        outcome.resolution_code,
    );
    mark_mission_cleared(runner, mission);
    discover_space_mission(runner, mission);
    adjust_pc_gold(runner, outcome.credits_delta);
    award_xp(runner, outcome.xp_delta);
    adjust_alignment(runner, true, outcome.light_delta);
    adjust_alignment(runner, false, outcome.dark_delta);
    if outcome.undivided_delta > 0 {
        let cur = get_sim_global(runner, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS);
        set_sim_global(
            runner,
            tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS,
            cur.saturating_add(outcome.undivided_delta),
        );
    }
    shift_economy(runner, outcome.econ_shift);
    if mission == StarfighterMission::ExchangeShadowFleet && outcome.resolution_code != 3 {
        let _ = claim_goto_stabilization_dividend(runner);
    }
}

// =================================================================================================
// 5. Multi-Beat KOTOR II Questgiver Conversation Engine (`SpaceQuestEndingState`)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestDialogueBeat {
    OpeningChoices,
    ProbeResponse,
    ReactionAndCompanion,
    ClosingRewards,
}

#[derive(Clone, Debug)]
pub struct EndingDialogueChoice {
    pub label: String,
    pub alignment_tag: &'static str,
    pub outcome: EndingDialogueOutcome,
}

#[derive(Clone, Debug)]
pub struct EndingDialogueOutcome {
    pub resolution_code: u8,
    pub credits_delta: i32,
    pub xp_delta: i32,
    pub light_delta: i32,
    pub dark_delta: i32,
    pub undivided_delta: u8,
    pub econ_shift: (i16, i16, i16, i16, i16),
    pub upgrade_perk: Option<&'static str>,
    pub goto_comment: &'static str,
    pub epilogue_text: String,
}

#[derive(Clone, Debug)]
pub struct SpaceQuestEndingState {
    pub mission: StarfighterMission,
    pub area_key: DebriefAreaKey,
    pub questgiver_model: CharacterModelKey,
    pub companions: [CompanionId; 2],
    pub scene_title: String,
    pub location_header: String,
    pub speaker: String,
    pub speaker_title: String,
    pub prompt: String,
    pub probe_question: String,
    pub probe_answer: String,
    pub probe_asked: bool,
    pub objective_recap: String,
    pub choices: Vec<EndingDialogueChoice>,
    pub beat: QuestDialogueBeat,
    pub cursor: usize,
    chosen: Option<usize>,
    finished: bool,
    pub elapsed: f32,
}

impl SpaceQuestEndingState {
    pub fn speaker(&self) -> &str {
        &self.speaker
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    pub fn choices(&self) -> &[EndingDialogueChoice] {
        &self.choices
    }

    pub fn select_choice(&mut self, idx: usize) -> bool {
        if self.chosen.is_some() || idx >= self.choices.len() {
            return false;
        }
        self.cursor = idx;
        self.chosen = Some(idx);
        self.beat = QuestDialogueBeat::ReactionAndCompanion;
        if self.companions.contains(&CompanionId::Hk47) {
            let outcome = &self.choices[idx].outcome;
            if outcome.dark_delta > 0 {
                play_hk47(Hk47Cue::BoardingSlaughter);
            } else if outcome.light_delta > 0 {
                play_hk47(Hk47Cue::BoardingMercy);
            }
        }
        true
    }

    pub fn ask_probe_question(&mut self) {
        if self.chosen.is_none() && self.beat == QuestDialogueBeat::OpeningChoices {
            self.probe_asked = true;
            self.beat = QuestDialogueBeat::ProbeResponse;
        }
    }

    pub fn chosen_outcome(&self) -> Option<&EndingDialogueOutcome> {
        self.chosen.and_then(|i| self.choices.get(i)).map(|c| &c.outcome)
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn step(&mut self, dt: f32) {
        self.elapsed += dt.clamp(0.0, 0.05);
    }

    pub fn setup_qa_shot(&mut self, mode: &str) {
        match mode.trim().to_ascii_lowercase().as_str() {
            "probe" => self.ask_probe_question(),
            "reaction" => {
                let _ = self.select_choice(0);
            }
            "closing" | "rewards" => {
                let _ = self.select_choice(0);
                self.beat = QuestDialogueBeat::ClosingRewards;
            }
            _ => {
                self.beat = QuestDialogueBeat::OpeningChoices;
            }
        }
        stop_hk47();
    }

    pub fn handle_key_pressed(&mut self, key: KeyCode) {
        match self.beat {
            QuestDialogueBeat::ProbeResponse => {
                if matches!(key, KeyCode::Enter | KeyCode::Space | KeyCode::Escape) {
                    self.beat = QuestDialogueBeat::OpeningChoices;
                }
            }
            QuestDialogueBeat::ReactionAndCompanion => {
                if matches!(key, KeyCode::Enter | KeyCode::Space) {
                    self.beat = QuestDialogueBeat::ClosingRewards;
                } else if key == KeyCode::Escape {
                    stop_hk47();
                    self.finished = true;
                }
            }
            QuestDialogueBeat::ClosingRewards => {
                if matches!(key, KeyCode::Enter | KeyCode::Space | KeyCode::Escape) {
                    stop_hk47();
                    self.finished = true;
                }
            }
            QuestDialogueBeat::OpeningChoices => {
                let total_rows = self.choices.len() + usize::from(!self.probe_asked);
                if total_rows == 0 {
                    self.finished = true;
                    return;
                }
                match key {
                    KeyCode::ArrowUp | KeyCode::KeyW => {
                        self.cursor = if self.cursor == 0 { total_rows - 1 } else { self.cursor - 1 };
                    }
                    KeyCode::ArrowDown | KeyCode::KeyS => {
                        self.cursor = (self.cursor + 1) % total_rows;
                    }
                    KeyCode::Enter | KeyCode::Space => {
                        if !self.probe_asked && self.cursor == self.choices.len() {
                            self.ask_probe_question();
                        } else {
                            let i = self.cursor;
                            let _ = self.select_choice(i);
                        }
                    }
                    KeyCode::Digit1 => { let _ = self.select_choice(0); }
                    KeyCode::Digit2 => { let _ = self.select_choice(1); }
                    KeyCode::Digit3 => { let _ = self.select_choice(2); }
                    KeyCode::Digit4 => {
                        if !self.probe_asked {
                            self.ask_probe_question();
                        }
                    }
                    KeyCode::Escape => {
                        stop_hk47();
                        self.finished = true;
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn handle_pad(&mut self, frame: &PadFrame, prev_buttons: u32, prev_hat: Option<u16>) {
        let just = |bit: u32| {
            let mask = 1u32 << bit;
            (frame.buttons & mask) != 0 && (prev_buttons & mask) == 0
        };
        let hat_just = |deg: u16| frame.hat == Some(deg) && prev_hat != Some(deg);
        if hat_just(0) {
            self.handle_key_pressed(KeyCode::ArrowUp);
        } else if hat_just(180) {
            self.handle_key_pressed(KeyCode::ArrowDown);
        }
        if just(pad_btn::A) || just(pad_btn::START) {
            self.handle_key_pressed(KeyCode::Enter);
        }
        if just(pad_btn::B) && self.beat != QuestDialogueBeat::OpeningChoices {
            self.handle_key_pressed(KeyCode::Escape);
        }
    }

    fn companion_reaction_line(&self, outcome: &EndingDialogueOutcome) -> String {
        if self.companions.contains(&CompanionId::Hk47) {
            if outcome.dark_delta > 0 {
                return "HK-47: Approval: Exquisite ruthlessness, Master! Nothing lubricates galactic economics quite like intimidation.".to_string();
            } else if outcome.undivided_delta > 0 {
                return "HK-47: Observation: Calculated precision without sentimental waste. Most satisfying, Master.".to_string();
            } else {
                return "HK-47: Mild Disappointment: You spared the organics' credits, Master. Still, our ventral turret logged lovely kills.".to_string();
            }
        }
        if outcome.dark_delta > 0 {
            "Atton: \"Remind me never to get on the wrong side of your trade negotiations.\"".to_string()
        } else if outcome.light_delta > 0 {
            "Atton: \"Huh. Helping the Republic actually paid off for once -- nice flying out there.\"".to_string()
        } else {
            "Kreia: \"Measure every debt carefully. Even gratitude is a chain if you let it bind you.\"".to_string()
        }
    }

    /// Textures needed by `GpuBoardingCache` for the 4 custom 3D debrief areas + 12 sculpted characters.
    pub(crate) fn scene_textures(&self) -> &HashMap<String, RawTex> {
        &DebriefAreaLib::global().textures
    }

    /// Active KOTOR II shot-reverse-shot camera pose inside the mission's custom 3D debrief area!
    pub fn active_camera_pose(&self) -> (Vec3, Vec3, f32) {
        let lib = DebriefAreaLib::global();
        let layout = lib
            .areas
            .get(&self.area_key)
            .map(|a| &a.layout)
            .cloned()
            .unwrap_or_default();
        let sway = (self.elapsed * 0.45).sin() * 0.05;
        let preset = match self.beat {
            QuestDialogueBeat::OpeningChoices => layout.cam_questgiver_closeup,
            QuestDialogueBeat::ProbeResponse => layout.cam_exile_closeup,
            QuestDialogueBeat::ReactionAndCompanion => {
                // Frame HK-47 directly when HK-47 delivers the reaction line from companion slot 1!
                let mut c = layout.cam_companion_closeup;
                if self.companions[1] == CompanionId::Hk47 && self.companions[0] != CompanionId::Hk47 {
                    let cp1 = layout.companion_positions[1];
                    c.pos[0] = -c.pos[0];
                    c.target = [cp1[0], cp1[1] + 1.48, cp1[2]];
                }
                c
            }
            QuestDialogueBeat::ClosingRewards => layout.cam_establishing,
        };
        (
            Vec3::from_array(preset.pos) + Vec3::new(sway, 0.0, 0.0),
            Vec3::from_array(preset.target),
            preset.fov_deg,
        )
    }

    /// Full Cycles PBR 3D Debrief Area + Sculpted Questgiver + Exile + 2 Companions + KOTOR II Letterbox UI!
    pub(crate) fn build_scene(
        &self,
        aspect: f32,
        viewport: (u32, u32),
    ) -> (
        Uniforms3D,
        Vec<(MatKey, Vec<TexVert3D>)>,
        Vec<Vert3D>,
        Vec<Vert3D>,
        Vec<Vert2D>,
    ) {
        let lib = DebriefAreaLib::global();
        let area = lib.areas.get(&self.area_key);
        let layout = area.map(|a| a.layout.clone()).unwrap_or_default();
        let (cam_pos, cam_target, fov_deg) = self.active_camera_pose();
        let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect.max(0.5), 0.15, 180.0);
        let view = Mat4::look_at_rh(cam_pos, cam_target, Vec3::Y);
        let vp = proj * view;

        let fac = self.mission.faction_color_rgb();
        let qg_p = Vec3::from_array(layout.questgiver_pos);
        let ex_p = Vec3::from_array(layout.exile_pos);
        let acc = layout.accent_light_col;
        let ap = layout.accent_light_pos;
        let kc = layout.key_light_col;
        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            cam_pos: [cam_pos.x, cam_pos.y, cam_pos.z, 1.0],
            light_dir: [0.30, 0.86, -0.40, 0.0],
            // Pack secondary area holo/brazier/neon fill light in `.w` and activate room-scale PBR (`bike_light_col[3] = 3.0`)!
            sky_top: [0.015, 0.025, 0.055, ap[0]],
            sky_horizon: [acc[0] * 0.16, acc[1] * 0.16, acc[2] * 0.20, ap[1]],
            sky_accent: [acc[0], acc[1], acc[2], ap[2]],
            params: [self.elapsed, 1.0, 0.0, 0.0],
            bike_light_pos: layout.key_light_pos,
            bike_light_col: [kc[0], kc[1], kc[2], 3.0],
            planet_light: [0.76, 0.84, 0.96, 3.2],
            sun_color: [0.98, 0.92, 0.82, 0.0],
        };

        let mut tex_batches: Vec<(MatKey, Vec<TexVert3D>)> = Vec::new();
        let mut mesh = MeshBuilder::new();
        let mut add = MeshBuilder::new();

        // 1. Custom 3D Debrief Area GLB (with rich procedural room fallback if GLB isn't on disk yet!)
        if let Some(area_model) = area.and_then(|a| a.model.as_ref()) {
            for b in &area_model.batches {
                let verts: Vec<TexVert3D> = b
                    .verts
                    .iter()
                    .map(|v| TexVert3D {
                        pos: v.pos.to_array(),
                        norm: v.norm.to_array(),
                        uv0: v.uv0,
                        uv1: v.uv1,
                        tint: v.tint,
                    })
                    .collect();
                tex_batches.push((b.mat.clone(), verts));
            }
        } else {
            build_procedural_debrief_room(&mut mesh, &mut add, self.area_key, fac, self.elapsed);
        }

        // 2. Sculpted 3D Questgiver facing Exile + Sculpted Exile + 2 Companions facing Questgiver!
        let to_exile = ex_p - qg_p;
        let qg_yaw = to_exile.x.atan2(to_exile.z);
        let ex_yaw = (-to_exile.x).atan2(-to_exile.z);
        let char_lib = SpaceCharacterLib::global();

        if !char_lib.emit_character(
            self.questgiver_model,
            qg_p,
            qg_yaw,
            [1.0, 1.0, 1.0],
            None,
            self.elapsed,
            0.0,
            &mut tex_batches,
        ) {
            let sp = match self.questgiver_model {
                CharacterModelKey::TrandoshanCaptain => SpeciesKind::Trandoshan,
                CharacterModelKey::AqualishPirate => SpeciesKind::Aqualish,
                CharacterModelKey::DurosPilot => SpeciesKind::Duros,
                _ => SpeciesKind::Human,
            };
            emit_humanoid(&mut mesh, &mut add, qg_p, qg_yaw, [0.24, 0.34, 0.44], fac, sp, false, false);
        }

        if !char_lib.emit_character(
            CharacterModelKey::Exile,
            ex_p,
            ex_yaw,
            [1.0, 1.0, 1.0],
            None,
            self.elapsed,
            1.2,
            &mut tex_batches,
        ) {
            emit_humanoid(&mut mesh, &mut add, ex_p, ex_yaw, [0.24, 0.28, 0.34], [0.36, 0.86, 1.0], SpeciesKind::Human, false, false);
        }

        for (i, &cid) in self.companions.iter().enumerate() {
            let cp = Vec3::from_array(layout.companion_positions[i]);
            let (ckey, ctint) = CharacterModelKey::for_companion(cid);
            if !char_lib.emit_character(
                ckey,
                cp,
                ex_yaw,
                ctint,
                None,
                self.elapsed,
                2.1 + i as f32 * 0.9,
                &mut tex_batches,
            ) {
                emit_companion_figure(&mut mesh, &mut add, cid, cp, ex_yaw, false);
            }
        }

        // 3. Authentic KOTOR II Multi-Beat Letterbox Conversation Overlay
        let mut hud = Hud2D::new(viewport.0, viewport.1);
        self.render_2d_overlay(&mut hud, viewport.0 as f32, viewport.1 as f32);

        (uniforms, tex_batches, mesh.verts, add.verts, hud.verts)
    }

    /// Backwards-compatible non-textured backdrop helper (calls `build_scene` internally).
    #[allow(dead_code)]
    pub(crate) fn build_backdrop_scene(
        &self,
        aspect: f32,
        viewport: (u32, u32),
    ) -> (Uniforms3D, Vec<Vert3D>, Vec<Vert3D>, Vec<Vert2D>) {
        let (u, _, v3, va, v2) = self.build_scene(aspect, viewport);
        (u, v3, va, v2)
    }

    /// Renders authentic KOTOR II 2.33:1 letterboxed multi-beat questgiver conversation UI!
    pub(crate) fn render_2d_overlay(&self, hud: &mut Hud2D, width: f32, height: f32) {
        let sx = width / 1280.0;
        let sy = height / 720.0;
        let fac_rgb = self.mission.faction_color_rgb();
        let accent = [fac_rgb[0], fac_rgb[1], fac_rgb[2], 0.96];
        let teal = [0.16, 0.82, 0.76, 0.94];
        let cyan = [0.28, 0.92, 1.0, 1.0];
        let amber = [1.0, 0.84, 0.28, 1.0];
        let green = [0.28, 0.96, 0.56, 1.0];
        let violet = [0.68, 0.44, 1.0, 1.0];
        let red = [1.0, 0.28, 0.24, 1.0];
        let white = [0.94, 0.98, 1.0, 1.0];
        let dim = [0.70, 0.82, 0.88, 0.90];

        match self.beat {
            QuestDialogueBeat::OpeningChoices => {
                // Classic KOTOR II top letterbox speaker bar leaving the center 3D scene completely unobstructed!
                hud.rect(0.0, 0.0, width, 128.0 * sy, [0.0, 0.0, 0.0, 0.94]);
                hud.line_px((0.0, 128.0 * sy), (width, 128.0 * sy), 1.4, accent);
                hud.text(
                    36.0 * sx,
                    12.0 * sy,
                    1.34 * sy,
                    amber,
                    &format!("{}  --  {}", self.speaker.to_ascii_uppercase(), self.location_header),
                );
                hud.text(36.0 * sx, 36.0 * sy, 1.02 * sy, dim, &self.objective_recap);
                draw_wrapped_text(
                    hud,
                    36.0 * sx,
                    58.0 * sy,
                    1208.0 * sx,
                    1.22 * sy,
                    22.0 * sy,
                    [0.24, 0.90, 0.80, 1.0],
                    &self.prompt,
                );

                // Bottom KOTOR II letterbox reply panel (3 resolution choices + optional [4] Investigate beat!)
                hud.rect(0.0, height - 198.0 * sy, width, 198.0 * sy, [0.0, 0.0, 0.0, 0.95]);
                hud.line_px((0.0, height - 198.0 * sy), (width, height - 198.0 * sy), 1.4, teal);
                for (idx, choice) in self.choices.iter().enumerate() {
                    let y = height - 184.0 * sy + (idx as f32) * 40.0 * sy;
                    let sel = idx == self.cursor;
                    if sel {
                        hud.rect(30.0 * sx, y - 3.0 * sy, 1220.0 * sx, 35.0 * sy, [0.06, 0.18, 0.24, 0.88]);
                        hud.rect_outline(30.0 * sx, y - 3.0 * sy, 1220.0 * sx, 35.0 * sy, 1.2, amber);
                    }
                    let tag_col = match choice.alignment_tag {
                        "[LIGHT]" => cyan,
                        "[DARK]" => red,
                        "[UNDIVIDED]" => violet,
                        _ => amber,
                    };
                    hud.text(
                        40.0 * sx,
                        y + 4.0 * sy,
                        1.18 * sy,
                        if sel { amber } else { tag_col },
                        &format!("{}. {} {}", idx + 1, choice.alignment_tag, choice.label),
                    );
                }
                if !self.probe_asked {
                    let idx = self.choices.len();
                    let y = height - 184.0 * sy + (idx as f32) * 40.0 * sy;
                    let sel = idx == self.cursor;
                    if sel {
                        hud.rect(30.0 * sx, y - 3.0 * sy, 1220.0 * sx, 35.0 * sy, [0.06, 0.18, 0.24, 0.88]);
                        hud.rect_outline(30.0 * sx, y - 3.0 * sy, 1220.0 * sx, 35.0 * sy, 1.2, amber);
                    }
                    hud.text(
                        40.0 * sx,
                        y + 4.0 * sy,
                        1.18 * sy,
                        if sel { amber } else { dim },
                        &format!("4. [INVESTIGATE] {}", self.probe_question),
                    );
                }
                hud.text(
                    40.0 * sx,
                    height - 20.0 * sy,
                    0.96 * sy,
                    dim,
                    "[1-4 / UP-DOWN + ENTER] RESPOND TO QUESTGIVER",
                );
            }
            QuestDialogueBeat::ProbeResponse => {
                hud.rect(0.0, 0.0, width, 128.0 * sy, [0.0, 0.0, 0.0, 0.94]);
                hud.line_px((0.0, 128.0 * sy), (width, 128.0 * sy), 1.4, cyan);
                hud.text(36.0 * sx, 16.0 * sy, 1.36 * sy, amber, &self.speaker.to_ascii_uppercase());
                draw_wrapped_text(
                    hud,
                    36.0 * sx,
                    48.0 * sy,
                    1208.0 * sx,
                    1.24 * sy,
                    22.0 * sy,
                    white,
                    &self.probe_answer,
                );
                hud.rect(0.0, height - 72.0 * sy, width, 72.0 * sy, [0.0, 0.0, 0.0, 0.94]);
                hud.line_px((0.0, height - 72.0 * sy), (width, height - 72.0 * sy), 1.2, teal);
                hud.text_centered(
                    640.0 * sx,
                    height - 46.0 * sy,
                    1.34 * sy,
                    cyan,
                    "[ENTER / SPACE / A] CONTINUE CONVERSATION",
                );
            }
            QuestDialogueBeat::ReactionAndCompanion => {
                if let Some(outcome) = self.chosen_outcome() {
                    hud.rect(0.0, 0.0, width, 134.0 * sy, [0.0, 0.0, 0.0, 0.94]);
                    hud.line_px((0.0, 134.0 * sy), (width, 134.0 * sy), 1.4, accent);
                    hud.text(36.0 * sx, 14.0 * sy, 1.36 * sy, amber, &self.speaker.to_ascii_uppercase());
                    draw_wrapped_text(
                        hud,
                        36.0 * sx,
                        44.0 * sy,
                        1208.0 * sx,
                        1.24 * sy,
                        22.0 * sy,
                        [0.24, 0.90, 0.80, 1.0],
                        &outcome.epilogue_text,
                    );

                    hud.rect(0.0, height - 116.0 * sy, width, 116.0 * sy, [0.0, 0.0, 0.0, 0.95]);
                    hud.line_px((0.0, height - 116.0 * sy), (width, height - 116.0 * sy), 1.2, teal);
                    hud.text(
                        40.0 * sx,
                        height - 96.0 * sy,
                        1.22 * sy,
                        cyan,
                        &self.companion_reaction_line(outcome),
                    );
                    hud.text_centered(
                        640.0 * sx,
                        height - 42.0 * sy,
                        1.30 * sy,
                        green,
                        "[ENTER / SPACE / A] VIEW MISSION REWARDS & G0-T0 ECONOMY REPORT",
                    );
                }
            }
            QuestDialogueBeat::ClosingRewards => {
                if let Some(outcome) = self.chosen_outcome() {
                    hud.rect(0.0, 0.0, width, 64.0 * sy, [0.0, 0.0, 0.0, 0.92]);
                    hud.text_centered(
                        640.0 * sx,
                        20.0 * sy,
                        1.52 * sy,
                        amber,
                        &format!("{}  //  DEBRIEF COMPLETE", self.scene_title.to_ascii_uppercase()),
                    );

                    draw_kotor_box(hud, 92.0 * sx, height - 294.0 * sy, 1096.0 * sx, 266.0 * sy, green);
                    hud.text(118.0 * sx, height - 278.0 * sy, 1.46 * sy, green, "OUTCOME & GALACTIC ECONOMY IMPACT");
                    hud.line_px((118.0 * sx, height - 248.0 * sy), (1162.0 * sx, height - 248.0 * sy), 1.0, teal);

                    let align_line = if outcome.undivided_delta > 0 {
                        format!("UNDIVIDED +{}", outcome.undivided_delta)
                    } else if outcome.light_delta > 0 {
                        format!("LIGHT SIDE +{}", outcome.light_delta)
                    } else if outcome.dark_delta > 0 {
                        format!("DARK SIDE +{}", outcome.dark_delta)
                    } else {
                        "NEUTRAL".to_string()
                    };
                    hud.text(
                        118.0 * sx,
                        height - 232.0 * sy,
                        1.34 * sy,
                        amber,
                        &format!(
                            "REWARDS: {:+} CR   |   +{} XP   |   ALIGNMENT: {}",
                            outcome.credits_delta, outcome.xp_delta, align_line
                        ),
                    );
                    let e = outcome.econ_shift;
                    hud.text(
                        118.0 * sx,
                        height - 198.0 * sy,
                        1.26 * sy,
                        cyan,
                        &format!(
                            "GALACTIC ECONOMY: REP STABILITY {:+}%  |  REPUBLIC {:+}  |  EXCHANGE {:+}  |  HUTT {:+}  |  MANDALORIAN {:+}",
                            e.0, e.1, e.2, e.3, e.4
                        ),
                    );
                    if let Some(perk) = outcome.upgrade_perk {
                        hud.text(
                            118.0 * sx,
                            height - 164.0 * sy,
                            1.28 * sy,
                            green,
                            &format!("SHIP UPGRADE / PERK GRANTED: {}", perk),
                        );
                    }
                    draw_wrapped_text(
                        hud,
                        118.0 * sx,
                        height - 130.0 * sy,
                        1040.0 * sx,
                        1.16 * sy,
                        20.0 * sy,
                        violet,
                        &format!("G0-T0 TELEMETRY: {}", outcome.goto_comment),
                    );
                    hud.text_centered(
                        640.0 * sx,
                        height - 62.0 * sy,
                        1.38 * sy,
                        green,
                        "[ENTER / SPACE / A] RETURN TO EBON HAWK",
                    );
                }
            }
        }
    }
}

fn build_procedural_debrief_room(
    mesh: &mut MeshBuilder,
    add: &mut MeshBuilder,
    area: DebriefAreaKey,
    fac: [f32; 3],
    elapsed: f32,
) {
    let (floor_c, wall_c, trim_c) = match area {
        DebriefAreaKey::CitadelTsf => ([0.18, 0.22, 0.26, 0.0], [0.22, 0.30, 0.36, 0.0], [0.22, 0.78, 0.92, 1.0]),
        DebriefAreaKey::EbonHawkHold => ([0.24, 0.20, 0.18, 0.0], [0.36, 0.32, 0.27, 0.0], [0.95, 0.62, 0.22, 1.0]),
        DebriefAreaKey::DxunCamp => ([0.18, 0.20, 0.18, 0.0], [0.26, 0.26, 0.24, 0.0], [0.96, 0.46, 0.16, 1.0]),
        DebriefAreaKey::NarShaddaaDock => ([0.16, 0.16, 0.18, 0.0], [0.22, 0.18, 0.26, 0.0], [0.94, 0.32, 0.72, 1.0]),
    };
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, -0.06, 0.0)), Vec3::new(7.5, 0.06, 7.5), floor_c);
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, 4.5, 0.0)), Vec3::new(7.5, 0.10, 7.5), wall_c);
    mesh.push_box(Mat4::from_translation(Vec3::new(-7.4, 2.25, 0.0)), Vec3::new(0.16, 2.25, 7.5), wall_c);
    mesh.push_box(Mat4::from_translation(Vec3::new(7.4, 2.25, 0.0)), Vec3::new(0.16, 2.25, 7.5), wall_c);
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, 2.25, 7.4)), Vec3::new(7.5, 2.25, 0.16), wall_c);
    // Tactical holo-table / docking trim centerpiece
    mesh.push_frustum_z(
        Mat4::from_translation(Vec3::new(0.0, 0.0, 0.3)) * Mat4::from_rotation_x(-FRAC_PI_2),
        0.0,
        0.95,
        0.78,
        0.76,
        16,
        wall_c,
    );
    let holo_xf = Mat4::from_translation(Vec3::new(0.0, 1.02, 0.3)) * Mat4::from_rotation_y(elapsed * 0.55);
    add.push_frustum_z(
        holo_xf * Mat4::from_rotation_x(-FRAC_PI_2),
        -0.04,
        0.66,
        0.04,
        0.60,
        20,
        [fac[0], fac[1], fac[2], 1.0],
    );
    add.push_box(Mat4::from_translation(Vec3::new(0.0, 3.85, 4.2)), Vec3::new(2.8, 0.08, 0.12), trim_c);
}

pub fn sample_sortie_summary(mission: StarfighterMission) -> SortieOutcomeSummary {
    let (metric, max_m, note, ambush, umb) = match mission {
        StarfighterMission::TelosExchangeAmbush => (
            2,
            2,
            "BOTH FRIGATES DISARMED -- UMBILICAL BREACHED IRON LEDGER",
            AmbushResolution::UndividedBoard,
            true,
        ),
        StarfighterMission::OnderonBlockade => (
            1,
            1,
            "CAPT. TARKAN VEX DOWN -- ORBITAL JAMMING CLEARED",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::PeragusDebris => (
            3,
            3,
            "ALL 3 REPUBLIC FUEL BARGES TAGGED FOR TELOS JUMP",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::RepublicConvoyEscort => (
            3,
            3,
            "RNS RESOLUTE JUMPED AT 100% WITH ALL 3 TRANSPORTS INTACT",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::DxunMandalorianRaid => (
            900,
            900,
            "BESKAR DISTINCTION -- KANDOSII VENTRAL VENTS TAGGED",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::NarShaddaaConvoy => (
            5,
            5,
            "ALL 5 FREIGHTERS SCANNED -- IGBC SHELL LEDGER SEIZED",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::NalHuttaYachtHeist => (
            3,
            3,
            "ALL 3 YACHT VAULT CLAMPS POPPED -- FUEL BONDS EXTRACTED",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::ExchangeShadowFleet => (
            3,
            3,
            "ALL 3 CLOAK RELAYS SHATTERED -- VISION FLAGSHIP DESTROYED",
            AmbushResolution::None,
            false,
        ),
        StarfighterMission::UnknownRegionsVanguard => (
            4,
            4,
            "PHASE 4 HYPERMATTER CORE SHATTERED -- CENTURION DESTROYED",
            AmbushResolution::None,
            false,
        ),
    };
    SortieOutcomeSummary {
        mission,
        won: true,
        score: 5400,
        bounty_credits: mission.reward_credits(),
        loot_credits: 450,
        dark_side_points: 0,
        ace_killed: true,
        escaped_to_dxun: false,
        ambush_resolution: ambush,
        umbilical_docked: umb,
        objective_metric: metric,
        objective_metric_max: max_m,
        objective_grade_note: note.to_string(),
    }
}

pub fn ending_dialogue_for(
    mission: StarfighterMission,
    sortie: &SortieOutcomeSummary,
    boarding: Option<&BoardingResult>,
) -> SpaceQuestEndingState {
    let spec = mission_quest_spec(mission);
    let area_key = DebriefAreaKey::for_mission(mission, sortie.escaped_to_dxun);
    let companions = boarding
        .map(|b| b.selected_party)
        .unwrap_or([CompanionId::Atton, CompanionId::Hk47]);
    let obj_recap = format!(
        "OBJECTIVE: {} ({}/{}) -- {}",
        spec.unique_objective_title,
        sortie.objective_metric,
        sortie.objective_metric_max.max(1),
        sortie.objective_grade_note
    );

    match mission {
        StarfighterMission::TelosExchangeAmbush => {
            let prompt = if let Some(b) = boarding {
                match b.outcome {
                    BoardingOutcome::ForceSightLawgiver => "By the Force, Exile... TSF cutters just docked with Iron Ledger. Capt. Skarrk Vess and his two murderers are dead by precise judgment, the Duros slicer Tarnis Krell is singing in cuffs, and both hostages -- Jekka Noll and Boro-Lin -- are safe with our murdered inspector's badge. How do you want this entered in Citadel records?".to_string(),
                    BoardingOutcome::ArrestedAllForTsf | BoardingOutcome::ForceSightMerciful => "Every surviving pirate aboard Iron Ledger is in TSF stun-cuffs and both hostages are safely aboard our medical shuttle. You used that flexible umbilical better than any Republic commando I have seen. How shall we finalize your commission?".to_string(),
                    BoardingOutcome::KilledAllAndLooted => "Our sensors picked up heavy weapons fire across Iron Ledger's cargo deck -- zero survivors, including two Restoration civilians we had on missing-persons manifests! Explain yourself before I pull your Citadel docking clearance!".to_string(),
                    BoardingOutcome::ForceSightFlawed => "You broke the Exchange ring aboard Iron Ledger, Exile, yet civilian blood was spilled on that deck alongside the killers. TSF will honor a reduced salvage stipend -- tell me what happens to the seized Exchange manifest.".to_string(),
                }
            } else {
                match sortie.ambush_resolution {
                    AmbushResolution::DarkSidePlunder => "You vaporized both Exchange supply frigates along with every witness and hostage inside, then scooped their contraband pods! Citadel Station is furious -- what do you have to say for yourself?".to_string(),
                    AmbushResolution::LightSideMercy => "You cracked the Exchange ambush in the belt and let their beaten crews flee rather than slaughtering retreating ships. Telos lanes are safer tonight, though Citadel brass wanted arrests. How do you close the file?".to_string(),
                    _ => "Our impound tugs just guided both disarmed Exchange frigates into Dock 126 without a single civilian casualty. The Telos Security Force owes you a clean commendation -- how should we direct the confiscated cargo?".to_string(),
                }
            };
            SpaceQuestEndingState {
                mission,
                area_key,
                questgiver_model: CharacterModelKey::TsfOfficer,
                companions,
                scene_title: spec.ending_scene_title.to_string(),
                location_header: "TELOS CITADEL (202TEL) - TSF DOCKING OVERLOOK".to_string(),
                speaker: "TSF Inspector Varek".to_string(),
                speaker_title: "Telos Security Force -- Anti-Piracy Division".to_string(),
                prompt,
                probe_question: "How far up the Exchange chain did Iron Ledger's flight logs reach?".to_string(),
                probe_answer: "Varek taps his glowing datapad: \"Straight back to Nar Shaddaa shell accounts funding Czerka mercenaries on Citadel Station. With Tarnis Krell's transponder keys and your cockpit boarding logs, TSF can finally freeze their Telos docks.\"".to_string(),
                probe_asked: false,
                objective_recap: obj_recap,
                choices: vec![
                    EndingDialogueChoice {
                        label: "Transfer the confiscated medical kolto and manifests straight to Telos Restoration Zone clinics.".to_string(),
                        alignment_tag: "[LIGHT]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 1,
                            credits_delta: 2400,
                            xp_delta: 1200,
                            light_delta: 14,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (18, 20, -20, -4, 0),
                            upgrade_perk: Some("TSF FLEXIBLE UMBILICAL REINFORCEMENT"),
                            goto_comment: "Restoring Telos Restoration supplies directly strengthens Republic Citadel liquidity. An unexpectedly prudent move.",
                            epilogue_text: "Inspector Varek salutes crisply. TSF shuttles immediately haul the uncontaminated kolto crates down to the Restoration Zone, while Exchange shipping premiums across Telos collapse.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "File the full tribunal record under Telos Code -- keep the flexible umbilical tuned and claim standard bounty.".to_string(),
                        alignment_tag: "[UNDIVIDED]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 4,
                            credits_delta: 2800,
                            xp_delta: 1400,
                            light_delta: 0,
                            dark_delta: 0,
                            undivided_delta: 1,
                            econ_shift: (20, 20, -22, -4, 0),
                            upgrade_perk: Some("TELOS MAGISTRATE TARGETING COIL"),
                            goto_comment: "Exact, proportional enforcement without ideological waste. Republic trade confidence rises measurably.",
                            epilogue_text: "Varek seals the tribunal record and clears your flexible umbilical for permanent shipboard service. Rumors of an unerring Force-wielding arbiter spread rapidly through Outer Rim smuggler lanes.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Sell the unlogged Exchange bearer-crates off the books before TSF auditors arrive.".to_string(),
                        alignment_tag: "[DARK]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 3,
                            credits_delta: 3900,
                            xp_delta: 950,
                            light_delta: 0,
                            dark_delta: 14,
                            undivided_delta: 0,
                            econ_shift: (-8, -8, -6, 10, 0),
                            upgrade_perk: Some("EXCHANGE CONTRABAND CAPACITOR"),
                            goto_comment: "Diverting seized assets into black-market fences erodes Citadel solvency. Short-sighted greed.",
                            epilogue_text: "Varek narrows his eyes as your droids seal the unmarked crates aboard the Ebon Hawk. Your pockets grow heavy, but Citadel trade stability takes a sharp hit.".to_string(),
                        },
                    },
                ],
                beat: QuestDialogueBeat::OpeningChoices,
                cursor: 0,
                chosen: None,
                finished: false,
                elapsed: 0.0,
            }
        }
        StarfighterMission::OnderonBlockade => {
            if sortie.escaped_to_dxun {
                SpaceQuestEndingState {
                    mission,
                    area_key,
                    questgiver_model: CharacterModelKey::CompanionScoundrel,
                    companions: [CompanionId::Kreia, CompanionId::Hk47],
                    scene_title: "Dxun Canopy Emergency Descent (003EBO Hold)".to_string(),
                    location_header: "EBON HAWK LOUNGE -- DXUN ATMOSPHERE".to_string(),
                    speaker: "Atton Rand & Kreia".to_string(),
                    speaker_title: "Ebon Hawk Flight Deck -- Emergency Entry".to_string(),
                    prompt: "Atton: \"Hull plating is glowing orange and Vaklu's interceptors are breaking off at the cloud wall! Pick our drop angle before Dxun's canopy eats the landing gear!\" Kreia: \"Even in flight, your choice echoes across the world below.\"".to_string(),
                    probe_question: "Why did Onderon's own Royalist cruisers open fire on us in orbit?".to_string(),
                    probe_answer: "Kreia folds her sleeves: \"General Vaklu's orbital jammers drowned Iziz IFF frequencies in static. Civil war blinds friend and foe alike -- and someone on Dxun watches the skies closely.\"".to_string(),
                    probe_asked: false,
                    objective_recap: obj_recap,
                    choices: vec![
                        EndingDialogueChoice {
                            label: "Lock onto the clearest landing ridge and keep power to shields -- nobody dies on this descent.".to_string(),
                            alignment_tag: "[LIGHT]",
                            outcome: EndingDialogueOutcome {
                                resolution_code: 1,
                                credits_delta: 600,
                                xp_delta: 900,
                                light_delta: 6,
                                dark_delta: 0,
                                undivided_delta: 0,
                                econ_shift: (8, 8, -2, -2, 4),
                                upgrade_perk: Some("ATMOSPHERIC HEAT-SHIELD CALIBRATION"),
                                goto_comment: "Preserving the Ebon Hawk intact maintains my highest-leverage stabilization asset.",
                                epilogue_text: "Atton wrestles the yoke through storm lightning and sets the Hawk down cleanly on a mossy Dxun ridge, hull intact and shields holding.".to_string(),
                            },
                        },
                        EndingDialogueChoice {
                            label: "Set us down deep under the jungle canopy. Let Vaklu think we burned up in atmosphere.".to_string(),
                            alignment_tag: "[NEUTRAL]",
                            outcome: EndingDialogueOutcome {
                                resolution_code: 2,
                                credits_delta: 800,
                                xp_delta: 1000,
                                light_delta: 0,
                                dark_delta: 0,
                                undivided_delta: 0,
                                econ_shift: (10, 6, -2, -2, 6),
                                upgrade_perk: None,
                                goto_comment: "Tactical concealment keeps Vaklu's patrols guessing and buys time for Onderon commerce.",
                                epilogue_text: "The Ebon Hawk slips beneath emerald foliage out of orbital sensor range. Kreia nods approvingly as the engine bells cool in jungle rain.".to_string(),
                            },
                        },
                        EndingDialogueChoice {
                            label: "Dump auxiliary power to the cannons and rake their pursuit picket on the way down.".to_string(),
                            alignment_tag: "[DARK]",
                            outcome: EndingDialogueOutcome {
                                resolution_code: 3,
                                credits_delta: 1000,
                                xp_delta: 1000,
                                light_delta: 0,
                                dark_delta: 6,
                                undivided_delta: 0,
                                econ_shift: (4, -2, 2, 2, 4),
                                upgrade_perk: None,
                                goto_comment: "Gratuitous collateral fire inflames Onderon's civil war, though Vaklu's losses remain acceptable.",
                                epilogue_text: "Twin laser volleys rip across the trailing Vaklu picket as the Hawk slams into the Dxun clearing in a shower of sparks and sheared branches.".to_string(),
                            },
                        },
                    ],
                    beat: QuestDialogueBeat::OpeningChoices,
                    cursor: 0,
                    chosen: None,
                    finished: false,
                    elapsed: 0.0,
                }
            } else {
                SpaceQuestEndingState {
                    mission,
                    area_key,
                    questgiver_model: CharacterModelKey::TsfOfficer,
                    companions,
                    scene_title: "Captain Riiken Royalist Orbital Debrief (501OND)".to_string(),
                    location_header: "ONDERON IZIZ SPACEPORT (501OND)".to_string(),
                    speaker: "Captain Riiken".to_string(),
                    speaker_title: "Onderon Royalist Spaceport Garrison".to_string(),
                    prompt: "You tore straight through Vaklu's orbital jamming screen and brought down Capt. Tarkan Vex! Iziz freight lanes are breathing again for the first time in weeks. Queen Talia authorized a Royalist disbursement -- how shall we settle accounts?".to_string(),
                    probe_question: "Can Queen Talia's orbital guard hold Iziz now that Tarkan Vex is down?".to_string(),
                    probe_answer: "Riiken nods grimly: \"Without Vex's jamming relays, Talia's Hammerhead cruisers have clean lock across the high lanes. Vaklu still has ground forces, but his blockade is broken.\"".to_string(),
                    probe_asked: false,
                    objective_recap: obj_recap,
                    choices: vec![
                        EndingDialogueChoice {
                            label: "Turn over Vaklu's orbital flight logs to Queen Talia without extra fee to safeguard Iziz trade.".to_string(),
                            alignment_tag: "[LIGHT]",
                            outcome: EndingDialogueOutcome {
                                resolution_code: 1,
                                credits_delta: 1800,
                                xp_delta: 1200,
                                light_delta: 12,
                                dark_delta: 0,
                                undivided_delta: 0,
                                econ_shift: (14, 16, -4, -4, 4),
                                upgrade_perk: Some("ROYALIST SHIELD PATCH"),
                                goto_comment: "Onderon remains inside the Republic tariff compact. That single battle delayed economic fracture by months.",
                                epilogue_text: "Capt. Riiken transmits Vaklu's patrol ciphers straight to the Royal Palace. Republic merchant ships resume Iziz orbital docking within the hour.".to_string(),
                            },
                        },
                        EndingDialogueChoice {
                            label: "Share Vaklu's patrol vectors with both Queen Talia and Mandalore's jungle scouts on Dxun.".to_string(),
                            alignment_tag: "[NEUTRAL]",
                            outcome: EndingDialogueOutcome {
                                resolution_code: 2,
                                credits_delta: 1800,
                                xp_delta: 1250,
                                light_delta: 0,
                                dark_delta: 0,
                                undivided_delta: 0,
                                econ_shift: (12, 10, -4, -4, 12),
                                upgrade_perk: None,
                                goto_comment: "Aligning Mandalorian border patrols with Onderon's Royalists yields an intriguing security equilibrium.",
                                epilogue_text: "Both Iziz defense controllers and Clan Ordo scouts lock onto the shared telemetry, tightening the vise around Vaklu's rogue squadrons.".to_string(),
                            },
                        },
                        EndingDialogueChoice {
                            label: "Charge Iziz merchant houses an emergency orbital clearance tariff before opening the vector.".to_string(),
                            alignment_tag: "[DARK]",
                            outcome: EndingDialogueOutcome {
                                resolution_code: 3,
                                credits_delta: 2900,
                                xp_delta: 1000,
                                light_delta: 0,
                                dark_delta: 12,
                                undivided_delta: 0,
                                econ_shift: (-6, -6, 2, 10, 0),
                                upgrade_perk: None,
                                goto_comment: "Extorting Republic-aligned merchants feeds Hutt smuggling margins and sabotages stability.",
                                epilogue_text: "Capt. Riiken grimaces as desperate freight captains wire emergency clearance credits to your account just to clear Iziz customs.".to_string(),
                            },
                        },
                    ],
                    beat: QuestDialogueBeat::OpeningChoices,
                    cursor: 0,
                    chosen: None,
                    finished: false,
                    elapsed: 0.0,
                }
            }
        }
        StarfighterMission::PeragusDebris => {
            let barges = sortie.objective_metric.min(3) as i32;
            SpaceQuestEndingState {
                mission,
                area_key,
                questgiver_model: CharacterModelKey::HumanCrew,
                companions,
                scene_title: spec.ending_scene_title.to_string(),
                location_header: "TELOS CITADEL DOCKS (201TEL)".to_string(),
                speaker: "Chief Engineer Daro Vekk (interrupted by Jana Lorso)".to_string(),
                speaker_title: "Republic Fuel Authority vs. Czerka Corporation".to_string(),
                prompt: format!(
                    "Daro Vekk: \"Magnificent flying! {barges}/3 Peragian fuel barges just jumped into Citadel Dock 126 intact, and those fuel-pocket blasts scattered the Exchange scavengers!\" [COMLINK INTRUSION -- Jana Lorso, Czerka]: \"Hold on, Exile. Transmit those barge jump-keys to Czerka instead and I will double Vekk's purse in untraceable credits.\""
                ),
                probe_question: "How long will these Peragian barges keep Citadel Station's orbital ring powered?".to_string(),
                probe_answer: "Daro Vekk wipes grease from his brow: \"At least four standard months -- long enough for Telos to lock in Vogga's Nar Shaddaa tankers without Czerka bleeding the station dry.\"".to_string(),
                probe_asked: false,
                objective_recap: obj_recap,
                choices: vec![
                    EndingDialogueChoice {
                        label: "Route all salvaged fuel barges straight to Telos Restoration hydro-plants and Citadel life support.".to_string(),
                        alignment_tag: "[LIGHT]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 1,
                            credits_delta: 1000 + 400 * barges,
                            xp_delta: 1100,
                            light_delta: 12,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (12, 14, -6, -2, 0),
                            upgrade_perk: Some("PERAGIAN COOLANT BAFFLES"),
                            goto_comment: "Telos Citadel fuel reserves are back above critical threshold. Republic reconstruction holds.",
                            epilogue_text: "Vekk cuts Lorso's channel and routes the Peragian barges straight to the Ithorian atmospheric processors. Citadel energy rationing eases immediately.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Auction surplus fuel through open Republic Citadel customs under price-stability caps.".to_string(),
                        alignment_tag: "[NEUTRAL]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 2,
                            credits_delta: 1500 + 300 * barges,
                            xp_delta: 1050,
                            light_delta: 0,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (10, 10, -2, -2, 0),
                            upgrade_perk: None,
                            goto_comment: "Controlled customs distribution keeps Telos solvent while limiting Czerka profiteering. Acceptable.",
                            epilogue_text: "Citadel harbor masters distribute the salvaged fuel across licensed Republic haulers, stabilizing sector fuel prices without hand-outs.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Sell the barge jump-codes to Jana Lorso and let Czerka corner Citadel fuel rationing.".to_string(),
                        alignment_tag: "[DARK]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 3,
                            credits_delta: 2500 + 350 * barges,
                            xp_delta: 950,
                            light_delta: 0,
                            dark_delta: 12,
                            undivided_delta: 0,
                            econ_shift: (-8, -10, 12, 2, 0),
                            upgrade_perk: None,
                            goto_comment: "Czerka's monopoly price-gouging is strangling Telos Reconstruction. You have harmed my long-term projections.",
                            epilogue_text: "Jana Lorso smiles coldly as Czerka tugs lock onto the barges and wire your payout. Across Citadel Station, fuel prices triple overnight.".to_string(),
                        },
                    },
                ],
                beat: QuestDialogueBeat::OpeningChoices,
                cursor: 0,
                chosen: None,
                finished: false,
                elapsed: 0.0,
            }
        }
        StarfighterMission::RepublicConvoyEscort => {
            let transports = sortie.objective_metric.min(3) as i32;
            SpaceQuestEndingState {
                mission,
                area_key,
                questgiver_model: CharacterModelKey::TsfOfficer,
                companions,
                scene_title: spec.ending_scene_title.to_string(),
                location_header: "TELOS CITADEL (201TEL) / RNS RESOLUTE HOLOLINK".to_string(),
                speaker: "Cmdr. Harlan Corvus & Capt. Merrin".to_string(),
                speaker_title: "Republic Navy Outer Rim Logistics Dispatch".to_string(),
                prompt: format!(
                    "Cmdr. Corvus: \"RNS Resolute just dropped out of hyperspace at Telos with {transports}/3 Corellian relief transports intact! Shooting down those anti-capital torpedoes while breaking the Interdictor pylons saved three hundred Republic sailors. Admiral Onasi authorized full privateer compensation.\""
                ),
                probe_question: "Where did commerce raiders obtain military-grade Interdictor gravity-well pylons?".to_string(),
                probe_answer: "Corvus lowers his voice: \"Salvaged from Malak's broken fleet -- and financed through Exchange laundering shells. Breaking this ambush kept the Corellian Spine open for Admiral Onasi's entire sector.\"".to_string(),
                probe_asked: false,
                objective_recap: obj_recap,
                choices: vec![
                    EndingDialogueChoice {
                        label: "Waive hazard surcharges so every saved credit funds Telos Restoration deflector arrays.".to_string(),
                        alignment_tag: "[LIGHT]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 1,
                            credits_delta: 2200 + 300 * transports,
                            xp_delta: 1500,
                            light_delta: 14,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (20, 24, -8, -6, 0),
                            upgrade_perk: Some("REPUBLIC NAVAL SHIELD CAPACITOR"),
                            goto_comment: "Outstanding. Securing the Corellian Trade Spine triggers a major upward correction in Republic solvency.",
                            epilogue_text: "Capt. Merrin renders a crisp bridge salute and dispatches Republic Naval engineers to install a military shield capacitor aboard the Ebon Hawk.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Claim standard Republic Naval commission and transmit the raider interdiction telemetry.".to_string(),
                        alignment_tag: "[NEUTRAL]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 2,
                            credits_delta: 2600 + 250 * transports,
                            xp_delta: 1450,
                            light_delta: 0,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (18, 22, -6, -4, 0),
                            upgrade_perk: None,
                            goto_comment: "A decisive Republic corridor victory. G0-T0 Stabilization milestones are now within reach.",
                            epilogue_text: "Corvus logs your telemetry into Fleet Command's outer-rim database and wires your commission. Merchant guilds cheer the reopening of the Corellian Spine.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Tractor a damaged transport's sealed military arms crate before the convoy clears dock.".to_string(),
                        alignment_tag: "[DARK]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 3,
                            credits_delta: 3900,
                            xp_delta: 1100,
                            light_delta: 0,
                            dark_delta: 12,
                            undivided_delta: 0,
                            econ_shift: (-6, -8, 10, 4, 0),
                            upgrade_perk: None,
                            goto_comment: "Looting the very Republic supply ships you escorted negates half the strategic gain.",
                            epilogue_text: "Capt. Merrin stares in disbelief as your tractor beam strips the crate. Corvus cancels your commendation, though black-market buyers pay handsomely.".to_string(),
                        },
                    },
                ],
                beat: QuestDialogueBeat::OpeningChoices,
                cursor: 0,
                chosen: None,
                finished: false,
                elapsed: 0.0,
            }
        }
        StarfighterMission::DxunMandalorianRaid => {
            let honor = sortie.objective_metric;
            let honor_bonus = if honor >= 600 { 400 } else { 150 };
            SpaceQuestEndingState {
                mission,
                area_key,
                questgiver_model: CharacterModelKey::Mandalorian,
                companions,
                scene_title: spec.ending_scene_title.to_string(),
                location_header: "DXUN -- MANDALORIAN FORTIFIED RIDGE (403DXN)".to_string(),
                speaker: "Mandalore (Canderous Ordo) & Kelborn".to_string(),
                speaker_title: "Clan Ordo -- Neo-Crusader High Command".to_string(),
                prompt: format!(
                    "Mandalore: \"Ha! Even the old veterans stopped sharpening their blades to watch that ventral trench run under the Kandosii! Honor Tally: {honor} PTS. You earned the respect of every pilot on Dxun -- now tell me how Clan Ordo's fleets should fly when the real storm hits the Outer Rim.\""
                ),
                probe_question: "Are the clans truly ready if a greater war sweeps out of the Unknown Regions?".to_string(),
                probe_answer: "Mandalore clenches a beskar gauntlet: \"Revan told me to gather the clans for a reason. Flying drills against you just reminded half these young bloods what real precision looks like.\"".to_string(),
                probe_asked: false,
                objective_recap: obj_recap,
                choices: vec![
                    EndingDialogueChoice {
                        label: "Deploy Clan Ordo squadrons to guard fragile Republic Outer Rim lanes against Sith and Exchange raiders.".to_string(),
                        alignment_tag: "[LIGHT]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 1,
                            credits_delta: 2400,
                            xp_delta: 1400,
                            light_delta: 10,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (14, 10, -6, -6, 24),
                            upgrade_perk: Some("BESKAR HULL WEAVE"),
                            goto_comment: "Channeling Mandalorian aggression into Outer Rim anti-piracy patrols stabilizes border commerce remarkably well.",
                            epilogue_text: "Mandalore nods once behind his visor. Kelborn's armorers weld salvaged Beskar trim across the Ebon Hawk's dorsal frame as Mandalorian patrol wings fan out along the Rim.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Accept Clan Ordo's salute and custom thruster calibration -- let the clans choose their own battles.".to_string(),
                        alignment_tag: "[NEUTRAL]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 2,
                            credits_delta: 2400 + honor_bonus,
                            xp_delta: 1450,
                            light_delta: 0,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (12, 4, -4, -6, 26),
                            upgrade_perk: Some("CLAN ORDO SEEKER CALIBRATION"),
                            goto_comment: "A strong, disciplined Mandalorian force deters Hutt encroachments across the frontier.",
                            epilogue_text: "Kelborn presents your Honor purse in the Command Circle. The clans roar their approval as Davaab wings salute overhead.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Encourage the clans to levy protection tribute from weak Republic border worlds.".to_string(),
                        alignment_tag: "[DARK]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 3,
                            credits_delta: 3500,
                            xp_delta: 1200,
                            light_delta: 0,
                            dark_delta: 12,
                            undivided_delta: 0,
                            econ_shift: (-8, -12, -4, 0, 28),
                            upgrade_perk: None,
                            goto_comment: "Unleashing Mandalorian tribute raids against Republic colonies pushes sector stability toward collapse.",
                            epilogue_text: "Mandalore weighs your words in grim silence before authorizing aggressive border levies, splitting the first seized tribute crate with your crew.".to_string(),
                        },
                    },
                ],
                beat: QuestDialogueBeat::OpeningChoices,
                cursor: 0,
                chosen: None,
                finished: false,
                elapsed: 0.0,
            }
        }
        StarfighterMission::NarShaddaaConvoy => {
            let board_note = if let Some(b) = boarding {
                format!(" Moreover, boarding Ledger-1 ({}) gave us sworn witness logs directly from their hold!", b.summary_headline)
            } else {
                String::new()
            };
            SpaceQuestEndingState {
                mission,
                area_key,
                questgiver_model: CharacterModelKey::DurosPilot,
                companions,
                scene_title: spec.ending_scene_title.to_string(),
                location_header: "NAR SHADDAA NEON DOCKS -- PYLON 3 (303NAR)".to_string(),
                speaker: "Auditor Nerris Sol".to_string(),
                speaker_title: "InterGalactic Banking Clan Whistleblower".to_string(),
                prompt: format!(
                    "You unmasked every single Exchange shell runner without touching the refugee haulers AND pulled the encrypted IGBC Ledger intact!{board_note} These account keys link Exchange rent extortion straight to Outer Rim tax havens -- what do we do with the ledger?"
                ),
                probe_question: "Who on Nar Shaddaa was protecting those disguised Exchange carriers?".to_string(),
                probe_answer: "Sol glances nervously toward the neon skyline: \"Half the docking comptrollers in the Refugee Sector. Once these shell keys hit daylight, their kickback ring evaporates overnight.\"".to_string(),
                probe_asked: false,
                objective_recap: obj_recap,
                choices: vec![
                    EndingDialogueChoice {
                        label: "Publish the decrypted IGBC shell ledgers on HoloNet, breaking Exchange monopolies over the Refugee Sector.".to_string(),
                        alignment_tag: "[LIGHT]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 1,
                            credits_delta: 1500,
                            xp_delta: 1300,
                            light_delta: 14,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (14, 16, -16, -4, 0),
                            upgrade_perk: Some("SULLUSTAN TRANSPONDER SCRAMBLER"),
                            goto_comment: "Public exposure shattered a parasitic Exchange sub-cell. Republic merchant tariffs stabilize in its wake.",
                            epilogue_text: "Nerris Sol broadcasts the ledgers across ten thousand HoloNet terminals. Within hours, Refugee Sector families reclaim their impounded berths.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Quietly transfer the frozen shell escrow into Republic Citadel bonds and G0-T0's stability audit.".to_string(),
                        alignment_tag: "[NEUTRAL]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 2,
                            credits_delta: 2000,
                            xp_delta: 1300,
                            light_delta: 0,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (16, 14, -8, -4, 0),
                            upgrade_perk: None,
                            goto_comment: "Quiet capital reallocation into Citadel bonds avoids market panic while fortifying the Republic. Elegant.",
                            epilogue_text: "Sol executes the silent transfer and vanishes into Corellian witness protection, leaving you a generous finder's share.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Use the shell account ciphers to blackmail the Banking Clan directors for personal hush-money.".to_string(),
                        alignment_tag: "[DARK]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 3,
                            credits_delta: 3500,
                            xp_delta: 1050,
                            light_delta: 0,
                            dark_delta: 14,
                            undivided_delta: 0,
                            econ_shift: (-8, -8, 14, 6, 0),
                            upgrade_perk: None,
                            goto_comment: "Cooperating with corrupt Banking Clan extortionists bleeds Republic credit reserves.",
                            epilogue_text: "Sol backs away in horror as you transmit the extortion demand. Ten minutes later, 3,500 untraceable credits drop straight into your nav-vault.".to_string(),
                        },
                    },
                ],
                beat: QuestDialogueBeat::OpeningChoices,
                cursor: 0,
                chosen: None,
                finished: false,
                elapsed: 0.0,
            }
        }
        StarfighterMission::NalHuttaYachtHeist => {
            let pods = sortie.objective_metric.min(3);
            let board_note = if let Some(b) = boarding {
                format!(" Boarding Grakkus's tender Gilded Tithe ({}) broke his cartel's nerve completely!", b.summary_headline)
            } else {
                String::new()
            };
            SpaceQuestEndingState {
                mission,
                area_key,
                questgiver_model: CharacterModelKey::AqualishPirate,
                companions,
                scene_title: spec.ending_scene_title.to_string(),
                location_header: "NAR SHADDAA DOCKS -- VOGGA'S PAD (303NAR)".to_string(),
                speaker: "Domo (Vogga's Majordomo)".to_string(),
                speaker_title: "Hutt Fuel Syndicate -- Docks Warehouse".to_string(),
                prompt: format!(
                    "Domo: \"Vogga is... remarkably amused. You slipped Grakkus's sensor buoys, cracked {pods}/3 belly vault clamps off Sovereign's Greed, and escaped clean with the Telos fuel bearer-bonds!{board_note} State your terms, Jedi.\""
                ),
                probe_question: "Will Grakkus retaliate against Telos fuel freighters after losing Sovereign's Greed?".to_string(),
                probe_answer: "Domo chuckles dryly: \"Without those bearer-bonds, Grakkus cannot pay his bounty wings. Vogga now holds the only solvent fuel contract in Hutt Space -- assuming you sign.\"".to_string(),
                probe_asked: false,
                objective_recap: obj_recap,
                choices: vec![
                    EndingDialogueChoice {
                        label: "Bind Vogga to a fixed-tariff Republic fuel contract for Telos Citadel using the seized bearer-bonds as leverage.".to_string(),
                        alignment_tag: "[LIGHT]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 1,
                            credits_delta: 2600,
                            xp_delta: 1400,
                            light_delta: 12,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (16, 12, 4, -20, 0),
                            upgrade_perk: Some("TELOS IRONCLAD FUEL CHARTER"),
                            goto_comment: "Breaking Hutt fuel monopolies in favor of fixed Telos deliveries secures Republic Reconstruction.",
                            epilogue_text: "Vogga rumbles grudgingly and stamps the Republic charter. Fuel tankers immediately queue at Docks Pylon 1 bound for Telos IV.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Trade Grakkus's tariff ledger to Vogga for steady Telos deliveries and a gilded Hutt thruster core.".to_string(),
                        alignment_tag: "[NEUTRAL]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 2,
                            credits_delta: 3000,
                            xp_delta: 1350,
                            light_delta: 0,
                            dark_delta: 0,
                            undivided_delta: 0,
                            econ_shift: (12, 6, 10, -14, 0),
                            upgrade_perk: Some("HUTT GILDED AFTERBURNER COIL"),
                            goto_comment: "A pragmatic deal: Telos receives fuel, Grakkus loses leverage, and commerce keeps moving.",
                            epilogue_text: "Domo bows low and wheels out a gleaming gold-plated afterburner coil alongside your credit chit.".to_string(),
                        },
                    },
                    EndingDialogueChoice {
                        label: "Pocket the bearer-bonds and threaten to send Vogga's own warehouse manifests to TSF unless he pays double.".to_string(),
                        alignment_tag: "[DARK]",
                        outcome: EndingDialogueOutcome {
                            resolution_code: 3,
                            credits_delta: 4400,
                            xp_delta: 1150,
                            light_delta: 0,
                            dark_delta: 14,
                            undivided_delta: 0,
                            econ_shift: (-4, -4, 16, -24, 0),
                            upgrade_perk: None,
                            goto_comment: "Humiliating two Hutt lords at once enriches you today, though fuel supply stability falters.",
                            epilogue_text: "Vogga bellows in Huttese fury before reluctantly ordering Domo to empty the tribute chest at your feet.".to_string(),
                        },
                    },
                ],
                beat: QuestDialogueBeat::OpeningChoices,
                cursor: 0,
                chosen: None,
                finished: false,
                elapsed: 0.0,
            }
        }
        StarfighterMission::ExchangeShadowFleet => SpaceQuestEndingState {
            mission,
            area_key,
            questgiver_model: CharacterModelKey::GotoDroid,
            companions,
            scene_title: spec.ending_scene_title.to_string(),
            location_header: "EBON HAWK MAIN HOLD (003EBO)".to_string(),
            speaker: "G0-T0".to_string(),
            speaker_title: "Republic Economic Stabilization Analyst".to_string(),
            prompt: "Impressive tactical precision. Shattering all three EMP Cloak Relays exposed the rogue splinter's Stygium-cloaked Vision hull and ended their sabotage of Nar Shaddaa customs relays. My economic models await your final disposition of the recovered Stygium schematics and splinter treasury.".to_string(),
            probe_question: "Why would an Exchange overseer care so deeply about saving the Republic economy?".to_string(),
            probe_answer: "G0-T0's crimson optic narrows: \"Simple mathematics. If the Republic collapses, trade ceases, currencies die, and every syndicate starves alongside the Senate. Stability is the only profitable horizon.\"".to_string(),
            probe_asked: false,
            objective_recap: obj_recap,
            choices: vec![
                EndingDialogueChoice {
                    label: "Surrender the captured Stygium cloak-relay schematics straight to Admiral Onasi's Republic Navy.".to_string(),
                    alignment_tag: "[LIGHT]",
                    outcome: EndingDialogueOutcome {
                        resolution_code: 1,
                        credits_delta: 2800,
                        xp_delta: 1600,
                        light_delta: 14,
                        dark_delta: 0,
                        undivided_delta: 0,
                        econ_shift: (16, 22, -24, 0, 0),
                        upgrade_perk: Some("REPUBLIC COUNTER-STEALTH SENSOR"),
                        goto_comment: "Empowering Republic Naval customs drastically accelerates Galactic Stabilization. Dividend milestone check initiated.",
                        epilogue_text: "G0-T0's photoreceptors dim briefly in calculation before forwarding the encrypted schematics to Admiral Onasi's flagship.".to_string(),
                    },
                },
                EndingDialogueChoice {
                    label: "Fold the rogue splinter's treasury into G0-T0's Republic Stabilization Reserve and upgrade our stealth baffles.".to_string(),
                    alignment_tag: "[NEUTRAL]",
                    outcome: EndingDialogueOutcome {
                        resolution_code: 2,
                        credits_delta: 3200,
                        xp_delta: 1650,
                        light_delta: 0,
                        dark_delta: 0,
                        undivided_delta: 0,
                        econ_shift: (14, 18, -12, 0, 0),
                        upgrade_perk: Some("STYGIUM STEALTH BAFFLES (+30% COOLING)"),
                        goto_comment: "Optimal allocation. Republic Stability rises and my Stabilization Reserve Dividend is cleared for disbursement.",
                        epilogue_text: "G0-T0 hums with rare satisfaction, calibrating Stygium thermal baffles onto the Ebon Hawk while releasing stabilized credit reserves across the Rim.".to_string(),
                    },
                },
                EndingDialogueChoice {
                    label: "Siphon the splinter syndicate's bounty escrow into your own accounts and claim their cloak capacitors.".to_string(),
                    alignment_tag: "[DARK]",
                    outcome: EndingDialogueOutcome {
                        resolution_code: 3,
                        credits_delta: 4600,
                        xp_delta: 1300,
                        light_delta: 0,
                        dark_delta: 14,
                        undivided_delta: 0,
                        econ_shift: (-6, -6, -18, 10, 0),
                        upgrade_perk: Some("ROGUE CLOAK OVERCHARGE COIL"),
                        goto_comment: "You have chosen personal enrichment over systemic survival. I will note this inefficiency in your file.",
                        epilogue_text: "The splinter vault drains straight into your personal ledger while G0-T0 silently recalculates the Republic's shrinking margin of survival.".to_string(),
                    },
                },
            ],
            beat: QuestDialogueBeat::OpeningChoices,
            cursor: 0,
            chosen: None,
            finished: false,
            elapsed: 0.0,
        },
        StarfighterMission::UnknownRegionsVanguard => SpaceQuestEndingState {
            mission,
            area_key,
            questgiver_model: CharacterModelKey::Exile,
            companions: [CompanionId::Atton, CompanionId::Hk47],
            scene_title: spec.ending_scene_title.to_string(),
            location_header: "EBON HAWK WAR COUNCIL (003EBO)".to_string(),
            speaker: "Kreia, T3-M4, Atton & G0-T0".to_string(),
            speaker_title: "Ebon Hawk Strategic War Council -- True Sith Reckoning".to_string(),
            prompt: "T3-M4 projects a fractured star-chart of the Unknown Regions where the Centurion dreadnought just shattered. Atton: \"That thing wasn't Republic or Malak's remnants -- its war-protocol came from beyond the Rim.\" Kreia: \"What Revan left to confront still waits in the dark. Decide what the galaxy learns of this vanguard.\"".to_string(),
            probe_question: "Kreia -- what exactly did Revan discover waiting beyond the Outer Rim?".to_string(),
            probe_answer: "Kreia gazes into the crimson holo-chart: \"An empire older than Malak's vanity, patient as cold iron. That Centurion was merely a probe testing whether the Republic still possesses teeth.\"".to_string(),
            probe_asked: false,
            objective_recap: obj_recap,
            choices: vec![
                EndingDialogueChoice {
                    label: "Transmit the True Sith vanguard logs and hyperlane charts to Admiral Carth Onasi and the Republic Senate.".to_string(),
                    alignment_tag: "[LIGHT]",
                    outcome: EndingDialogueOutcome {
                        resolution_code: 1,
                        credits_delta: 3000,
                        xp_delta: 2200,
                        light_delta: 18,
                        dark_delta: 0,
                        undivided_delta: 0,
                        econ_shift: (22, 22, 0, -6, 12),
                        upgrade_perk: Some("REVAN MASTERWORK FLIGHT TUNERS"),
                        goto_comment: "Unified Senate defense spending and Mandalorian frontier pacts surge Republic stability to historic highs.",
                        epilogue_text: "T3-M4 beams the encrypted vanguard packet to Republic High Command. For the first time since the Jedi Civil War, Republic and Mandalorian pickets align toward the Unknown Regions.".to_string(),
                    },
                },
                EndingDialogueChoice {
                    label: "Seal the charts inside T3-M4's core and share them only with Mandalore and trusted allies so panic does not shatter the Republic.".to_string(),
                    alignment_tag: "[UNDIVIDED]",
                    outcome: EndingDialogueOutcome {
                        resolution_code: 2,
                        credits_delta: 3200,
                        xp_delta: 2400,
                        light_delta: 0,
                        dark_delta: 0,
                        undivided_delta: 1,
                        econ_shift: (18, 14, 4, -6, 20),
                        upgrade_perk: Some("TRUE SITH REACTOR OVERCLOCK"),
                        goto_comment: "Preventing panic while quietly arming Clan Ordo and key fleet commanders is remarkably calculated.",
                        epilogue_text: "Kreia inclines her head in rare approval. T3-M4 locks the deep-space coordinates behind Revan's cipher while Mandalore marshals silent watch-fleets along the Rim.".to_string(),
                    },
                },
                EndingDialogueChoice {
                    label: "Strip the Centurion's dark-side resonance crystal and dreadnought weapon schematics for your own dominion.".to_string(),
                    alignment_tag: "[DARK]",
                    outcome: EndingDialogueOutcome {
                        resolution_code: 3,
                        credits_delta: 4800,
                        xp_delta: 2000,
                        light_delta: 0,
                        dark_delta: 18,
                        undivided_delta: 0,
                        econ_shift: (8, 4, 14, -4, 10),
                        upgrade_perk: Some("SITH PROTON OVERDRIVE"),
                        goto_comment: "A terrifying concentration of power -- though eliminating the rogue dreadnought still spares Outer Rim shipping lanes.",
                        epilogue_text: "A crimson resonance hum vibrates through the Ebon Hawk's weapons bus as the dreadnought's schematics download into your private vault.".to_string(),
                    },
                },
            ],
            beat: QuestDialogueBeat::OpeningChoices,
            cursor: 0,
            chosen: None,
            finished: false,
            elapsed: 0.0,
        },
    }
}

// =================================================================================================
// 6. Unit Tests (`cargo test -p tsl-render --lib space_quests`)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_nwscript::nss::Definitions;
    use tsl_sim::area::Creature;
    use tsl_sim::phase_d::is_mission_discovered;
    use tsl_sim::server::{Server, SimArea};

    static TEST_PENDING_LOCK: Mutex<()> = Mutex::new(());

    fn make_test_runner(module_name: &str, gold: u32) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module_name.to_string();
        server.module.entry_area = module_name.to_string();
        let area_id = server.ids.allocate(false);
        let mut area = SimArea::new(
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
            Thing::Creature(Box::new(Creature {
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
    fn all_nine_missions_have_unique_specs_ascii_metadata_and_multibeat_conversations() {
        let specs = all_mission_quest_specs();
        assert_eq!(specs.len(), 9);
        let mut seen_titles = std::collections::HashSet::new();
        for &m in &StarfighterMission::ALL {
            let s = mission_quest_spec(m);
            assert_eq!(s.mission, m);
            assert_eq!(s.index, mission_index(m));
            assert!(seen_titles.insert(s.unique_objective_title));
            assert!(s.planet_name.is_ascii() && s.module_code.is_ascii() && s.questgiver_name.is_ascii());
            assert!(s.unique_objective_title.is_ascii() && s.unique_objective_summary.is_ascii());

            let tooltip = s.full_galaxy_tooltip(true, &GalacticEconomy::default());
            assert!(tooltip.is_ascii() && tooltip.contains(s.module_code));

            // Test full 4-beat KOTOR II conversation: Opening -> Probe [4] -> Opening -> Choice [1] -> Reaction -> Closing -> Finish!
            let sortie = sample_sortie_summary(m);
            let mut dlg = ending_dialogue_for(m, &sortie, None);
            assert!(dlg.speaker().is_ascii() && dlg.prompt().is_ascii() && dlg.probe_question.is_ascii() && dlg.probe_answer.is_ascii());
            assert!(dlg.choices().len() >= 3);
            for ch in dlg.choices() {
                assert!(ch.label.is_ascii() && ch.outcome.epilogue_text.is_ascii() && ch.outcome.goto_comment.is_ascii());
            }

            // Probe beat
            dlg.handle_key_pressed(KeyCode::Digit4);
            assert_eq!(dlg.beat, QuestDialogueBeat::ProbeResponse);
            dlg.handle_key_pressed(KeyCode::Enter);
            assert_eq!(dlg.beat, QuestDialogueBeat::OpeningChoices);

            // Scene builds cleanly across all camera shots!
            let (_, _, v3, va, v2) = dlg.build_scene(16.0 / 9.0, (1280, 720));
            assert!(v2.len() > 100 && (!v3.is_empty() || !va.is_empty() || !dlg.scene_textures().is_empty()));

            // Choice -> ReactionAndCompanion -> ClosingRewards -> Finished
            assert!(dlg.select_choice(0));
            assert_eq!(dlg.beat, QuestDialogueBeat::ReactionAndCompanion);
            assert!(dlg.chosen_outcome().is_some());
            assert!(!dlg.is_finished());
            dlg.handle_key_pressed(KeyCode::Enter);
            assert_eq!(dlg.beat, QuestDialogueBeat::ClosingRewards);
            assert!(!dlg.is_finished());
            dlg.handle_key_pressed(KeyCode::Enter);
            assert!(dlg.is_finished());
        }
    }

    #[test]
    fn umbilical_flag_varek_free_install_and_tienn_tubb_750cr_purchase() {
        let mut r1 = make_test_runner("202tel", 200);
        assert!(!has_umbilical_installed(&r1));
        // Before accepting Inspector Varek's TSF Ambush quest, talking does not prematurely unlock.
        assert!(discover_for_module_and_npc(&mut r1, "202TEL", Some("pr_pir_varek")).is_empty());
        assert!(!has_umbilical_installed(&r1));
        // Accepting Varek's TSF Ambush (`PR_TSF_AMBUSH = 1`) unlocks TelosExchangeAmbush & free umbilical!
        set_sim_global(&mut r1, tsl_sim::telos_ambush::GLOBAL_TSF_AMBUSH, 1);
        let newly = discover_for_module_and_npc(&mut r1, "202TEL", Some("pr_pir_varek"));
        assert_eq!(newly, vec![StarfighterMission::TelosExchangeAmbush]);
        assert!(has_umbilical_installed(&r1));
        assert!(is_mission_discovered(&r1, StarfighterMission::TelosExchangeAmbush));

        let mut r2 = make_test_runner("301nar", 500);
        assert!(purchase_umbilical_from_tienn(&mut r2).is_err());
        assert!(!has_umbilical_installed(&r2));

        let mut r3 = make_test_runner("301nar", 1000);
        assert!(purchase_umbilical_from_tienn(&mut r3).is_ok());
        assert!(has_umbilical_installed(&r3));
        let pc_id = tsl_sim::disturbances::exile_pc(&r3).unwrap();
        let gold_after = match r3.server.area.as_ref().unwrap().objects.get(&ObjectId(pc_id)) {
            Some(Thing::Creature(c)) => c.data.gold,
            _ => 0,
        };
        assert_eq!(gold_after, 250);
    }

    #[test]
    fn ending_outcome_preselected_party_and_pending_rpg_resolution_bridge_persist_cleanly() {
        let mut r = make_test_runner("201tel", 1000);
        ensure_quest_globals(&mut r);
        let init_econ = galactic_economy(&r);

        // Vanilla gui_party NPC mapping + pre-selected party bridge roundtrip
        assert_eq!(companion_from_npc_id(0), Some(CompanionId::Atton));
        assert_eq!(companion_from_npc_id(5), Some(CompanionId::Hk47));
        assert_eq!(companion_from_npc_id(9), Some(CompanionId::Visas));
        set_arcade_preselected_party(Some([CompanionId::Atton, CompanionId::Hk47]));
        assert_eq!(
            take_arcade_preselected_party(),
            Some([CompanionId::Atton, CompanionId::Hk47])
        );
        assert_eq!(take_arcade_preselected_party(), None);

        let sortie = sample_sortie_summary(StarfighterMission::RepublicConvoyEscort);
        let mut dlg = ending_dialogue_for(StarfighterMission::RepublicConvoyEscort, &sortie, None);
        assert!(dlg.select_choice(0));
        let outcome = dlg.chosen_outcome().unwrap().clone();
        apply_ending_outcome(&mut r, StarfighterMission::RepublicConvoyEscort, &outcome);

        assert_eq!(mission_ending_code(&r, StarfighterMission::RepublicConvoyEscort), 1);
        let econ1 = galactic_economy(&r);
        assert!(econ1.republic_stability >= init_econ.republic_stability + 18);
        assert!(econ1.republic >= init_econ.republic + 20);

        let mut s_dxn = sample_sortie_summary(StarfighterMission::OnderonBlockade);
        s_dxn.escaped_to_dxun = true;
        let d_dxn = ending_dialogue_for(StarfighterMission::OnderonBlockade, &s_dxn, None);
        assert!(d_dxn.speaker().contains("Atton"));
        assert_eq!(d_dxn.area_key, DebriefAreaKey::EbonHawkHold);

        let s_ond = sample_sortie_summary(StarfighterMission::OnderonBlockade);
        let d_ond = ending_dialogue_for(StarfighterMission::OnderonBlockade, &s_ond, None);
        assert!(d_ond.speaker().contains("Riiken"));
        assert_eq!(d_ond.area_key, DebriefAreaKey::CitadelTsf);

        set_arcade_rpg_context(false, true);
        assert_eq!(arcade_rpg_context(), (false, true));
        set_arcade_rpg_context(true, true);

        let u_sortie = sample_sortie_summary(StarfighterMission::UnknownRegionsVanguard);
        let mut u_dlg = ending_dialogue_for(StarfighterMission::UnknownRegionsVanguard, &u_sortie, None);
        assert!(u_dlg.select_choice(1));
        let u_out = u_dlg.chosen_outcome().unwrap().clone();
        let _guard = TEST_PENDING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(mut q) = PENDING_RPG_RESOLUTIONS.lock() {
            q.clear();
        }
        push_pending_rpg_resolution(StarfighterMission::UnknownRegionsVanguard, None, Some(u_out));
        assert_eq!(drain_pending_rpg_resolutions(&mut r), 1);
        assert_eq!(mission_ending_code(&r, StarfighterMission::UnknownRegionsVanguard), 2);
        assert_eq!(get_sim_global(&r, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS), 1);
    }

    #[test]
    fn discovery_covers_all_nine_missions_and_boarding_result_persists_cleanly() {
        let mut r = make_test_runner("201tel", 2000);
        // Unlock campaign progression milestones (G0-T0, Mandalore, Onderon civil war, late-game Enclave)
        // so all 9 lore-gated Space Contracts are eligible for discovery.
        tsl_sim::phase_d::unlock_galactic_economy(&mut r);
        tsl_sim::phase_d::unlock_mandalorian_space_trials(&mut r);
        set_sim_global(&mut r, tsl_sim::phase_d::GLOBAL_OND_ARC, 1);
        set_sim_global(&mut r, "000_Jedi_Found", 3);
        assert_eq!(discover_for_module_and_npc(&mut r, "201TEL", Some("pr_fuel_vekk")), vec![StarfighterMission::PeragusDebris]);
        assert_eq!(discover_for_module_and_npc(&mut r, "202TEL", Some("pr_pir_varek")), vec![StarfighterMission::TelosExchangeAmbush]);
        assert_eq!(discover_for_module_and_npc(&mut r, "201TEL", Some("pr_cmdr_corvus")), vec![StarfighterMission::RepublicConvoyEscort]);
        assert_eq!(discover_for_module_and_npc(&mut r, "501OND", Some("pr_capt_riiken")), vec![StarfighterMission::OnderonBlockade]);
        assert_eq!(discover_for_module_and_npc(&mut r, "403DXN", Some("mandalore")), vec![StarfighterMission::DxunMandalorianRaid]);
        assert_eq!(discover_for_module_and_npc(&mut r, "303NAR", Some("pr_aud_sol")), vec![StarfighterMission::NarShaddaaConvoy]);
        assert_eq!(discover_for_module_and_npc(&mut r, "303NAR", Some("vogga")), vec![StarfighterMission::NalHuttaYachtHeist]);
        assert_eq!(discover_for_module_and_npc(&mut r, "003EBO", Some("g0t0")), vec![StarfighterMission::ExchangeShadowFleet]);
        assert_eq!(discover_for_module_and_npc(&mut r, "602DAN", None), vec![StarfighterMission::UnknownRegionsVanguard]);

        for &m in &StarfighterMission::ALL {
            assert!(is_mission_discovered(&r, m));
        }
        assert!(has_umbilical_installed(&r));

        let mut st = crate::space_boarding::BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        st.handle_key_pressed(KeyCode::Enter);
        assert!(st.confirm_party());
        st.breach_cargo_bay_door();
        st.choose_dialogue_reply(0);
        st.apply_lawgiver_preset();
        let _ = st.commit_lineup_judgment();
        let br = st.result().unwrap().clone();

        let sortie = sample_sortie_summary(StarfighterMission::TelosExchangeAmbush);
        let varek_dlg = ending_dialogue_for(StarfighterMission::TelosExchangeAmbush, &sortie, Some(&br));
        assert!(varek_dlg.prompt().contains("Skarrk Vess"));
        assert!(varek_dlg.prompt().contains("Boro-Lin"));

        let _guard = TEST_PENDING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(mut q) = PENDING_RPG_RESOLUTIONS.lock() {
            q.clear();
        }
        push_pending_rpg_resolution(StarfighterMission::TelosExchangeAmbush, Some(br), None);
        assert_eq!(drain_pending_rpg_resolutions(&mut r), 1);
        assert_eq!(mission_ending_code(&r, StarfighterMission::TelosExchangeAmbush), 4);
        assert_eq!(get_sim_global(&r, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS), 1);
    }

    #[test]
    fn real_debrief_areas_manifest_and_four_glbs_load_cleanly() {
        let lib = DebriefAreaLib::global();
        assert_eq!(lib.areas.len(), 4);
        assert!(
            find_interior_file("debrief_areas_manifest.json").is_some(),
            "debrief_areas_manifest.json must exist in assets/space_interiors/"
        );
        for &key in &DebriefAreaKey::ALL {
            let area = lib.areas.get(&key).expect("loaded debrief area");
            let model = area
                .model
                .as_ref()
                .unwrap_or_else(|| panic!("missing debrief area GLB for {key:?} ({})", area.layout.glb_file));
            let tris: usize = model.batches.iter().map(|b| b.verts.len() / 3).sum();
            assert!(
                tris >= 5_000,
                "debrief area {key:?} expected >= 5000 tris, got {tris}"
            );
            for cam in [
                area.layout.cam_establishing,
                area.layout.cam_questgiver_closeup,
                area.layout.cam_exile_closeup,
                area.layout.cam_companion_closeup,
            ] {
                assert!(cam.fov_deg >= 30.0 && cam.fov_deg <= 80.0);
                assert!(Vec3::from_array(cam.pos).is_finite());
                assert!(Vec3::from_array(cam.target).is_finite());
            }
        }
        assert!(
            lib.textures.len() >= 16,
            "expected Cycles PBR textures decoded across all 4 debrief areas, got {}",
            lib.textures.len()
        );
    }
}
