//! Project Redemption -- Expansion Phase B:
//! 1. **#2 & #7 Nar Shaddaa Shadowy Black Market & GenoHaradan (Batu Rem Clone Questline)** (`303nar`):
//!    Distinct shadowed Docks Black Market alcove (`room 303narb`, `Z = 8.6432`) featuring an
//!    armored crimson/violet contraband stall (`pr_bm_stall.glb`), Black Market Fence *Rennik*
//!    with live illicit store `pr_st_blackmkt`, twin bioluminescent emerald GenoHaradan Bio-Stasis
//!    Clone Pods (`pr_gh_clone_pod.glb`), masked *Overseer Rhan*, and the *Batu Rem Clone Prototype*
//!    tying directly into KOTOR II's canonical Telos impostor lore.
//!    3-way moral resolution (`PR_GH_STATE`): Light Side (fight Rhan / free clone), Dark Side
//!    (execute defective clone for the GenoHaradan), or Undivided (seize pod encryption core to
//!    force a bloodless Guild withdrawal, `+1 PR_UNDIVIDED_PTS`).
//! 2. **#3 Onderon Washed-Up Alien Musician** (`503ond` Iziz Cantina, `room 503onde`, `Z = 0.000`):
//!    Washed-up Bith musician *Nilo Fizz* performing on an illuminated mahogany/brass Holo-Synth
//!    Stage (`pr_ond_stage.glb`) littered with Juma juice bottles and spice vials while evading
//!    multi-planet child-support writs (Telos, Nar Shaddaa, Dantooine).
//!    3-way moral resolution (`PR_OND_MUS`): Light Side (Persuade him clean to support his kids),
//!    Dark Side (enable lethal spice & Juma overdose via `EffectDeath`), or Undivided (establish an
//!    automated 60% Cantina Royalty Garnishment Escrow, `+1 PR_UNDIVIDED_PTS`).
//! 3. **#4 Space Piracy -- InterGalactic Banking Clan & Exchange Shell Conspiracy** (`202tel`, `303nar`, `502ond`):
//!    Dual-entry investigation where NEITHER side initially knows the Banking Clan is behind the raids:
//!    - Light Side entry: *TSF Inspector Varek* (`202tel`, `room 202tel08`, `Z = 12.9411`)
//!    - Dark Side entry: *Exchange Freight Broker Zorla* (`303nar`, `room 303narb`, `Z = 8.6431`)
//!    - Shared twist (`502ond` Merchant Quarter, `room 502onda`, `Z = 10.0015`): *Raider Captain Drax*
//!      guarding an encrypted IGBC Piracy Strongbox & Relay (`pr_pir_beacon.glb`) whose decrypted
//!      Shell Account 47 ledger exposes the InterGalactic Banking Clan on Muunilinst hiring Exchange
//!      pirates to force Republic worlds into predatory loans.
//!    - 3-way resolution (`PR_PIR_STAGE`): Deliver to *Inspector Varek* (LS Senate indictment),
//!      deliver to *Broker Zorla* (DS Exchange blackmail), or anonymously leak via any Galactic
//!      HoloNet News Terminal (Undivided, `+1 PR_UNDIVIDED_PTS`).
//! 4. **Cross-Phase HoloNet Reactivity**: Unlocks 4 new voiced Breaking News broadcasts on `pr_holonet`
//!    (`pr_hn_gh_news`, `pr_hn_mus_new`, `pr_hn_pir_new`, `pr_hn_pir_ds`) as Phase B quests resolve.
//!
//! Zero retail game files on disk are modified. All dialogues live in `Dialogues::custom_dlgs`,
//! all custom scripts dispatch in-memory, and all persistent globals (`<= 21` ASCII bytes) save
//! and load natively through `GLOBALVARS.res`.

use std::f32::consts::{FRAC_PI_2, PI};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_a::{GLOBAL_UNDIVIDED_PTS, PhaseALight, active_module_lower};
use crate::script::Runner;

// --- Persistent campaign globals (<= 21 ASCII bytes for GLOBALVARS.res) -----------------------------

/// GenoHaradan Batu Rem Clone questline state (`u8`):
/// - `0`: untouched
/// - `1`: Light Side -- Overseer Rhan defeated, pods disabled, clone freed (`+10 LS`, `+750 XP`)
/// - `2`: Dark Side -- Defective Batu Rem clone executed for Guild (`+15 DS`, `+600 XP`, `+1000 cr`, belt)
/// - `3`: Undivided -- Pod encryption core seized, bloodless Guild withdrawal (`+1 Undivided`, `+750 XP`)
pub const GLOBAL_GH_STATE: &str = "PR_GH_STATE";

/// Onderon Iziz Cantina Washed-Up Bith Musician (*Nilo Fizz*) state (`u8`):
/// - `0`: untouched
/// - `1`: Light Side -- Persuaded clean to support his kids (`+10 LS`, `+450 XP`)
/// - `2`: Dark Side -- Enabled fatal laced spice & Juma overdose (`+15 DS`, `+350 XP`, `EffectDeath`)
/// - `3`: Undivided -- 60% Cantina Royalty Garnishment Escrow established (`+1 Undivided`, `+450 XP`)
pub const GLOBAL_OND_MUS: &str = "PR_OND_MUS";

/// Space Piracy entry affiliation (`0` = none, `1` = TSF Inspector Varek, `2` = Exchange Broker Zorla).
pub const GLOBAL_PIR_TRACK: &str = "PR_PIR_TRACK";

/// Space Piracy investigation stage (`u8`):
/// - `0`: untouched
/// - `1`: investigating Onderon Merchant Quarter relay
/// - `2`: IGBC Shell Account 47 Ledger decrypted
/// - `3`: Resolved Light Side (delivered to TSF Inspector Varek -> Senate exposure)
/// - `4`: Resolved Dark Side (delivered to Exchange Broker Zorla -> IGBC blackmail)
/// - `5`: Resolved Undivided (anonymously leaked across the Galactic HoloNet)
pub const GLOBAL_PIR_STAGE: &str = "PR_PIR_STAGE";

/// Whether Raider Captain *Drax* (`502ond`) has been defeated or talked down (`0` = guarding, `1` = cleared).
pub const GLOBAL_PIR_DRAX: &str = "PR_PIR_DRAX";

/// 4-bit mask tracking Dark Side point awards for each successive `203tel` Exchange door guard
/// (`203_thugd1`..`203_thugd4`, bits `0..=3`) so every kill awards DS points reliably once.
pub const GLOBAL_203_THUG_DS: &str = "PR_203_THGD_DS";

pub const GH_UNTOUCHED: u8 = 0;
pub const GH_LIGHT: u8 = 1;
pub const GH_DARK: u8 = 2;
pub const GH_UNDIVIDED: u8 = 3;

pub const MUS_UNTOUCHED: u8 = 0;
pub const MUS_LIGHT: u8 = 1;
pub const MUS_DARK: u8 = 2;
pub const MUS_UNDIVIDED: u8 = 3;

pub const PIR_TRACK_NONE: u8 = 0;
pub const PIR_TRACK_TSF: u8 = 1;
pub const PIR_TRACK_EXCHANGE: u8 = 2;

pub const PIR_UNTOUCHED: u8 = 0;
pub const PIR_ACTIVE: u8 = 1;
pub const PIR_LEDGER_FOUND: u8 = 2;
pub const PIR_DONE_LIGHT: u8 = 3;
pub const PIR_DONE_DARK: u8 = 4;
pub const PIR_DONE_UNDIVIDED: u8 = 5;

/// `skills.2da` indices: `0=ComputerUse`, `3=Awareness`, `4=Persuade`.
const SKILL_COMPUTER_USE: u8 = 0;
const SKILL_AWARENESS: u8 = 3;
const SKILL_PERSUADE: u8 = 4;

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

/// Engine-portable Phase B quest-resolution & skill-gate core (Entry #107: zero KOTOR II
/// `Runner`, `Server`, or ResRef coupling so rules remain reusable across engine targets).
pub mod core {
    use super::{
        ALIGN_DARK, ALIGN_LIGHT, GH_DARK, GH_LIGHT, GH_UNDIVIDED, MUS_DARK, MUS_LIGHT,
        MUS_UNDIVIDED, PIR_DONE_DARK, PIR_DONE_LIGHT, PIR_DONE_UNDIVIDED, PIR_LEDGER_FOUND,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PhaseBMoralRoute {
        Light,
        Dark,
        Undivided,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct QuestOutcomeSpec {
        pub state_code: u8,
        pub xp: i32,
        pub credits: i32,
        pub align_const: Option<i32>,
        pub align_amount: i32,
        pub undivided_delta: u8,
        pub reward_item: Option<&'static str>,
    }

    pub const fn genoharadan_undivided_gate(
        awareness: i8,
        computer_use: i8,
        persuade: i8,
    ) -> bool {
        awareness >= 6 || computer_use >= 6 || persuade >= 8
    }

    pub const fn genoharadan_outcome(route: PhaseBMoralRoute) -> QuestOutcomeSpec {
        match route {
            PhaseBMoralRoute::Light => QuestOutcomeSpec {
                state_code: GH_LIGHT,
                xp: 750,
                credits: 500,
                align_const: Some(ALIGN_LIGHT),
                align_amount: 10,
                undivided_delta: 0,
                reward_item: Some("a_belt_20"),
            },
            PhaseBMoralRoute::Dark => QuestOutcomeSpec {
                state_code: GH_DARK,
                xp: 600,
                credits: 1000,
                align_const: Some(ALIGN_DARK),
                align_amount: 15,
                undivided_delta: 0,
                reward_item: Some("a_belt_24"),
            },
            PhaseBMoralRoute::Undivided => QuestOutcomeSpec {
                state_code: GH_UNDIVIDED,
                xp: 750,
                credits: 600,
                align_const: None,
                align_amount: 0,
                undivided_delta: 1,
                reward_item: Some("a_belt_20"),
            },
        }
    }

    pub const fn musician_persuade_gate(persuade: i8) -> bool {
        persuade >= 8
    }

    pub const fn musician_outcome(route: PhaseBMoralRoute) -> QuestOutcomeSpec {
        match route {
            PhaseBMoralRoute::Light => QuestOutcomeSpec {
                state_code: MUS_LIGHT,
                xp: 450,
                credits: 0,
                align_const: Some(ALIGN_LIGHT),
                align_amount: 10,
                undivided_delta: 0,
                reward_item: None,
            },
            PhaseBMoralRoute::Dark => QuestOutcomeSpec {
                state_code: MUS_DARK,
                xp: 350,
                credits: 250,
                align_const: Some(ALIGN_DARK),
                align_amount: 15,
                undivided_delta: 0,
                reward_item: None,
            },
            PhaseBMoralRoute::Undivided => QuestOutcomeSpec {
                state_code: MUS_UNDIVIDED,
                xp: 450,
                credits: 0,
                align_const: None,
                align_amount: 0,
                undivided_delta: 1,
                reward_item: None,
            },
        }
    }

    pub const fn drax_persuade_gate(persuade: i8) -> bool {
        persuade >= 8
    }

    pub const fn piracy_outcome(route: PhaseBMoralRoute) -> QuestOutcomeSpec {
        match route {
            PhaseBMoralRoute::Light => QuestOutcomeSpec {
                state_code: PIR_DONE_LIGHT,
                xp: 1000,
                credits: 1500,
                align_const: Some(ALIGN_LIGHT),
                align_amount: 15,
                undivided_delta: 0,
                reward_item: None,
            },
            PhaseBMoralRoute::Dark => QuestOutcomeSpec {
                state_code: PIR_DONE_DARK,
                xp: 1000,
                credits: 2500,
                align_const: Some(ALIGN_DARK),
                align_amount: 15,
                undivided_delta: 0,
                reward_item: None,
            },
            PhaseBMoralRoute::Undivided => QuestOutcomeSpec {
                state_code: PIR_DONE_UNDIVIDED,
                xp: 1000,
                credits: 1000,
                align_const: None,
                align_amount: 0,
                undivided_delta: 1,
                reward_item: None,
            },
        }
    }

    /// Returns `(public_scandal, dark_blackmail, leak_ready)` HoloNet piracy bulletin flags.
    pub const fn piracy_holonet_flags(stage: u8) -> (bool, bool, bool) {
        (
            stage == PIR_DONE_LIGHT || stage == PIR_DONE_UNDIVIDED,
            stage == PIR_DONE_DARK,
            stage == PIR_LEDGER_FOUND,
        )
    }

    /// Bitmask for the four successive Telos Citadel (`203tel`) Exchange door guards (`203_thugd1`..`4`).
    pub fn telos_exchange_door_guard_bit(tag: &[u8]) -> Option<u8> {
        if tag.eq_ignore_ascii_case(b"203_thugd1") {
            Some(1 << 0)
        } else if tag.eq_ignore_ascii_case(b"203_thugd2") {
            Some(1 << 1)
        } else if tag.eq_ignore_ascii_case(b"203_thugd3") {
            Some(1 << 2)
        } else if tag.eq_ignore_ascii_case(b"203_thugd4") {
            Some(1 << 3)
        } else {
            None
        }
    }
}

// --- Object tags, templates, stores & dialogue ResRefs (all <= 16 ASCII bytes) ----------------------

pub const DLG_RENNIK: &str = "pr_bm_rennik";
pub const DLG_RHAN: &str = "pr_gh_rhan";
pub const DLG_BATUREM: &str = "pr_gh_baturem";
pub const DLG_NILO: &str = "pr_ond_mus";
pub const DLG_VAREK: &str = "pr_pir_varek";
pub const DLG_ZORLA: &str = "pr_pir_zorla";
pub const DLG_DRAX: &str = "pr_pir_drax";
pub const DLG_BEACON: &str = "pr_pir_beacon";

pub const TPL_BM_STALL: &str = "pr_bm_stall";
pub const TPL_CLONE_POD: &str = "pr_gh_clone_pod";
pub const TPL_OND_STAGE: &str = "pr_ond_stage";
pub const TPL_PIR_BEACON: &str = "pr_pir_beacon";

pub const STORE_BLACKMKT: &str = "pr_st_blackmkt";

pub const TAG_RENNIK: &[u8] = b"pr_bm_rennik";
pub const TAG_RHAN: &[u8] = b"pr_gh_rhan";
pub const TAG_BATUREM: &[u8] = b"pr_gh_baturem";
pub const TAG_NILO: &[u8] = b"pr_ond_mus";
pub const TAG_VAREK: &[u8] = b"pr_pir_varek";
pub const TAG_ZORLA: &[u8] = b"pr_pir_zorla";
pub const TAG_DRAX: &[u8] = b"pr_pir_drax";
pub const TAG_BEACON: &[u8] = b"pr_pir_beacon";

// Custom object OnUsed script (<= 16 bytes)
const S_OBJ_BEACON_USE: &str = "pr_pir_use";

// Custom dialogue scripts (all <= 16 ASCII bytes, lowercase)
const S_ST_OPEN_BM: &str = "pr_st_open_bm";

const S_GH_IS_LS: &str = "pr_gh_is_ls";
const S_GH_IS_DS: &str = "pr_gh_is_ds";
const S_GH_IS_UND: &str = "pr_gh_is_und";
const S_GH_CHK_UND: &str = "pr_gh_chk_und";
const S_GH_ACT_FGT: &str = "pr_gh_act_fgt";
const S_GH_ACT_DS: &str = "pr_gh_act_ds";
const S_GH_ACT_UND: &str = "pr_gh_act_und";

const S_MUS_IS_LS: &str = "pr_mus_is_ls";
const S_MUS_IS_UND: &str = "pr_mus_is_und";
const S_MUS_CHK_PER: &str = "pr_mus_chk_per";
const S_MUS_ACT_LS: &str = "pr_mus_act_ls";
const S_MUS_ACT_DS: &str = "pr_mus_act_ds";
const S_MUS_ACT_UND: &str = "pr_mus_act_und";

const S_PIR_IS_ACT: &str = "pr_pir_is_act";
const S_PIR_HAS_LDG: &str = "pr_pir_has_ldg";
const S_PIR_IS_LS: &str = "pr_pir_is_ls";
const S_PIR_IS_DS: &str = "pr_pir_is_ds";
const S_PIR_IS_UND: &str = "pr_pir_is_und";
const S_PIR_START_TSF: &str = "pr_pir_go_tsf";
const S_PIR_START_EXC: &str = "pr_pir_go_exc";
const S_PIR_FIN_LS: &str = "pr_pir_fin_ls";
const S_PIR_FIN_DS: &str = "pr_pir_fin_ds";
const S_PIR_FIN_UND: &str = "pr_pir_fin_und";
const S_PIR_DRX_OK: &str = "pr_pir_drx_ok";
const S_PIR_DRX_FGT: &str = "pr_pir_drx_fgt";
const S_PIR_DRX_PER: &str = "pr_pir_drx_per";
const S_PIR_DRX_SUR: &str = "pr_pir_drx_sur";
const S_PIR_BCN_RD: &str = "pr_pir_bcn_rd";

// Cross-phase HoloNet scripts (referenced by `phase_a::build_holonet_dlg`)
pub const S_HN_GH_RDY: &str = "pr_hn_gh_rdy";
pub const S_HN_MUS_RDY: &str = "pr_hn_mus_rdy";
pub const S_HN_PIR_PUB: &str = "pr_hn_pir_pub";
pub const S_HN_PIR_DS: &str = "pr_hn_pir_ds";
pub const S_HN_PIR_LEAK: &str = "pr_hn_pir_lk";
pub const S_HN_PIR_ACT_LK: &str = S_PIR_FIN_UND;

/// Verified `placeables.2da` fallback rows (`23 = PLC_CompPnl`, `25 = PLC_Crate`).
const PLC_APP_COMP_PANEL: u32 = 23;
const PLC_APP_CRATE: u32 = 25;

/// Verified KOTOR II `appearance.2da` rows for original Phase B NPCs.
const APP_QUARREN_RENNIK: u16 = 537; // Alien_Quarren_01
const APP_TWILEK_RHAN: u16 = 48;     // Twilek_Male_01_C (male Twi'lek matching deep male VO!)
const APP_TSF_BATUREM: u16 = 482;    // TSF_Officer_Mal_04 (exact match for vanilla Batu Rem `n_202_rem.utc`!)
const APP_BITH_NILO: u16 = 12;       // Alien_Bith_01
const APP_TSF_VAREK: u16 = 480;      // TSF_Officer_Mal_02
const APP_TWILEK_ZORLA: u16 = 652;   // Twilek_Assasin_01 (female)
const APP_MANDO_DRAX: u16 = 352;     // Alien_Mandalorian_03

/// Verified module floor heights from KOTOR II `.wok` walkmeshes.
const NAR_DOCKS_Z: f32 = 8.6432;
const OND_CANTINA_Z: f32 = 0.0000;
const TEL_TSF_Z: f32 = 12.9411;
const OND_MERCHANT_Z: f32 = 10.0015;

pub fn is_phase_b_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "303nar" | "503ond" | "202tel" | "502ond"
    )
}

/// Atmospheric dynamic point lights for Phase B environments (shadowy crimson/violet Black Market,
/// bioluminescent emerald GenoHaradan Clone Pods, warm Iziz Cantina stage, and IGBC Piracy Relay).
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    let m = module.to_ascii_lowercase();
    match m.as_str() {
        "303nar" => vec![
            // Shadowy Crimson-Violet Black Market Stall counter glow (relocated clear of From_300NAR)
            PhaseALight {
                position: [-61.4, -10.5, NAR_DOCKS_Z + 2.3],
                colour: [0.96, 0.22, 0.56],
                radius: 10.5,
            },
            // Exchange Broker Zorla dark-alley violet accent
            PhaseALight {
                position: [-58.8, -21.5, NAR_DOCKS_Z + 2.1],
                colour: [0.70, 0.24, 0.96],
                radius: 8.5,
            },
            // Bioluminescent Emerald GenoHaradan Stasis Clone Pods!
            PhaseALight {
                position: [-58.4, 2.0, NAR_DOCKS_Z + 1.8],
                colour: [0.14, 0.96, 0.52],
                radius: 9.5,
            },
            PhaseALight {
                position: [-58.4, 6.2, NAR_DOCKS_Z + 1.8],
                colour: [0.14, 0.96, 0.52],
                radius: 9.5,
            },
        ],
        "503ond" => vec![
            // Warm Iziz Cantina theatrical amber stage spotlight (clear of cutscene waypoints!)
            PhaseALight {
                position: [109.0, 102.8, OND_CANTINA_Z + 2.8],
                colour: [1.0, 0.68, 0.24],
                radius: 10.5,
            },
            // Cyan Ommni-Box Holo-Synth emitter bounce
            PhaseALight {
                position: [108.0, 102.0, OND_CANTINA_Z + 1.7],
                colour: [0.22, 0.88, 1.0],
                radius: 6.5,
            },
        ],
        "202tel" => vec![
            // Cool TSF Enforcement hallway beacon near Inspector Varek
            PhaseALight {
                position: [-24.2, -15.0, TEL_TSF_Z + 2.3],
                colour: [0.40, 0.78, 1.0],
                radius: 8.5,
            },
        ],
        "502ond" => vec![
            // Gold-Crimson IGBC Encrypted Piracy Relay glow (clear of turret_iziz!)
            PhaseALight {
                position: [31.0, -45.0, OND_MERCHANT_Z + 2.0],
                colour: [1.0, 0.42, 0.18],
                radius: 9.0,
            },
        ],
        _ => Vec::new(),
    }
}

// --- Globals & reward helpers -----------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    for name in [
        GLOBAL_GH_STATE,
        GLOBAL_OND_MUS,
        GLOBAL_PIR_TRACK,
        GLOBAL_PIR_STAGE,
        GLOBAL_PIR_DRAX,
        GLOBAL_203_THUG_DS,
        GLOBAL_UNDIVIDED_PTS,
    ] {
        ensure_number_global(runner, name);
    }
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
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

fn award_gold(runner: &mut Runner, owner: u32, amount: i32) {
    if amount <= 0 {
        return;
    }
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveGoldToCreature", &[Value::Object(exile), Value::Int(amount)], owner);
    if runner.server.party.table.is_none()
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.gold = c.data.gold.saturating_add(amount as u32);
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
        &[Value::Object(exile), Value::Int(align_const), Value::Int(amount), Value::Int(0)],
        owner,
    );
}

fn give_party_item(runner: &mut Runner, template: &str) {
    let id = runner.server.ids.allocate(false);
    let mut item = tsl_world::Item::new(id);
    let name = resref16(template);
    let (loaded, _) = tsl_world::git::load_item_template(
        &mut item,
        &name,
        &mut runner.server.ids,
        &runner.server.resman,
        &tsl_world::NoTalk,
        &runner.server.rules,
    );
    if !loaded {
        item.object.tag = template.as_bytes().to_vec();
        item.stack_size = 1;
    }
    item.flags |= tsl_world::item::flags::IDENTIFIED;
    runner.server.party.items.push(item);
}

fn kill_creature_effect_death(runner: &mut Runner, target: u32) {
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

fn turn_creature_hostile(runner: &mut Runner, target: u32) {
    if runner.creature_of(target).is_none() {
        return;
    }
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(target), Value::Int(FACTION_HOSTILE_1 as i32)],
        target,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
    {
        c.data.stats.faction = FACTION_HOSTILE_1;
        c.data.commandable = 1;
    }
    if runner.server.ai.levels.contains_key(&target) {
        runner.server.ai.set_level(target, 4);
    } else {
        runner.server.ai.add(target, 4);
    }
}

// --- Combat defeat hook (Classic Combat `combat::died` & Redeemed Combat `kill_sim_creature`) -------

fn apply_quest_outcome(
    runner: &mut Runner,
    owner: u32,
    global_name: &str,
    spec: core::QuestOutcomeSpec,
) {
    set_global(runner, global_name, spec.state_code);
    if let Some(align_const) = spec.align_const {
        shift_alignment(runner, owner, align_const, spec.align_amount);
    }
    if spec.undivided_delta > 0 {
        crate::disturbances::award_undivided_alignment(runner, spec.undivided_delta);
    }
    award_xp(runner, owner, spec.xp);
    award_gold(runner, owner, spec.credits);
    if let Some(item) = spec.reward_item {
        give_party_item(runner, item);
    }
}

/// Called whenever a creature is defeated in Classic OR Redeemed combat so Phase B boss/target
/// defeats cleanly advance quest globals and awards without relying on external `.ncs` OnDeath scripts.
pub fn on_creature_defeated(runner: &mut Runner, id: u32) {
    crate::onderon_diplomat::on_creature_defeated(runner, id);
    crate::polar_vision::on_creature_defeated(runner, id);
    crate::midgame_factions::on_creature_defeated(runner, id);
    let Some(tag) = runner.creature_of(id).map(|c| c.data.object.tag.clone()) else {
        return;
    };
    if tag.eq_ignore_ascii_case(TAG_RHAN) {
        ensure_globals(runner);
        if get_global(runner, GLOBAL_GH_STATE) == GH_UNTOUCHED {
            apply_quest_outcome(
                runner,
                id,
                GLOBAL_GH_STATE,
                core::genoharadan_outcome(core::PhaseBMoralRoute::Light),
            );
            println!("phase_b: Overseer Rhan defeated -> PR_GH_STATE = Light Side (1)");
        }
    } else if tag.eq_ignore_ascii_case(TAG_BATUREM) {
        ensure_globals(runner);
        if get_global(runner, GLOBAL_GH_STATE) == GH_UNTOUCHED {
            apply_quest_outcome(
                runner,
                id,
                GLOBAL_GH_STATE,
                core::genoharadan_outcome(core::PhaseBMoralRoute::Dark),
            );
            println!("phase_b: Batu Rem Clone executed -> PR_GH_STATE = Dark Side (2)");
        }
    } else if tag.eq_ignore_ascii_case(TAG_DRAX) {
        ensure_globals(runner);
        if get_global(runner, GLOBAL_PIR_DRAX) == 0 {
            set_global(runner, GLOBAL_PIR_DRAX, 1);
            if get_global(runner, GLOBAL_PIR_STAGE) < PIR_ACTIVE {
                set_global(runner, GLOBAL_PIR_STAGE, PIR_ACTIVE);
            }
            award_xp(runner, id, 500);
            println!("phase_b: Raider Captain Drax defeated -> IGBC Piracy Relay unlocked!");
        }
    } else if let Some(bit) = core::telos_exchange_door_guard_bit(&tag) {
        ensure_number_global(runner, GLOBAL_203_THUG_DS);
        let mask = get_global(runner, GLOBAL_203_THUG_DS);
        if (mask & bit) == 0 {
            set_global(runner, GLOBAL_203_THUG_DS, mask | bit);
            shift_alignment(runner, id, ALIGN_DARK, 8);
            println!(
                "phase_b: 203tel Exchange door guard {} killed -> Dark Side points gained!",
                String::from_utf8_lossy(&tag)
            );
        }
    }
}

// --- Custom script dispatchers (`script::run_script` & `dialogue::run_vm`) --------------------------

/// Dispatches in-memory Phase B object scripts (e.g. IGBC Telemetry Relay `OnUsed` -> `pr_pir_use`).
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_BEACON_USE {
        return false;
    }
    register_dialogues(runner);
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return true;
    };
    // If Captain Drax is still guarding the crate alive, have Drax intercept the player first!
    let (speaker, dlg) = if get_global(runner, GLOBAL_PIR_DRAX) == 0
        && let Some(drax_id) = find_creature_by_tag(runner, TAG_DRAX)
        && runner
            .creature_of(drax_id)
            .is_some_and(|c| c.data.object.current_hit_points() as i32 > 0)
    {
        (drax_id, DLG_DRAX)
    } else {
        (self_object, DLG_BEACON)
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(speaker, "ActionStartConversation", &args, None);
    true
}

/// Dispatches in-memory Phase B dialogue conditionals & actions before `Runner::scripts` lookup.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // Black Market Store (`303nar`)
        S_ST_OPEN_BM => {
            open_phase_b_store(runner, STORE_BLACKMKT, owner);
            Some(None)
        }

        // GenoHaradan Batu Rem Clone Questline (`303nar`)
        S_GH_IS_LS => Some(Some(i32::from(get_global(runner, GLOBAL_GH_STATE) == GH_LIGHT))),
        S_GH_IS_DS => Some(Some(i32::from(get_global(runner, GLOBAL_GH_STATE) == GH_DARK))),
        S_GH_IS_UND => Some(Some(i32::from(get_global(runner, GLOBAL_GH_STATE) == GH_UNDIVIDED))),
        S_GH_CHK_UND => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let passed = speaker.is_some_and(|s| {
                core::genoharadan_undivided_gate(
                    crate::bench::skill_rank(runner, s, SKILL_AWARENESS),
                    crate::bench::skill_rank(runner, s, SKILL_COMPUTER_USE),
                    crate::bench::skill_rank(runner, s, SKILL_PERSUADE),
                )
            });
            Some(Some(i32::from(passed)))
        }
        S_GH_ACT_FGT => {
            ensure_globals(runner);
            let target = find_creature_by_tag(runner, TAG_RHAN).unwrap_or(owner);
            turn_creature_hostile(runner, target);
            Some(None)
        }
        S_GH_ACT_DS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_GH_STATE) == GH_UNTOUCHED {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_GH_STATE,
                    core::genoharadan_outcome(core::PhaseBMoralRoute::Dark),
                );
                if let Some(clone_id) = find_creature_by_tag(runner, TAG_BATUREM) {
                    kill_creature_effect_death(runner, clone_id);
                }
            }
            Some(None)
        }
        S_GH_ACT_UND => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_GH_STATE) == GH_UNTOUCHED {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_GH_STATE,
                    core::genoharadan_outcome(core::PhaseBMoralRoute::Undivided),
                );
            }
            Some(None)
        }

        // Onderon Washed-Up Bith Musician *Nilo Fizz* (`503ond`)
        S_MUS_IS_LS => Some(Some(i32::from(get_global(runner, GLOBAL_OND_MUS) == MUS_LIGHT))),
        S_MUS_IS_UND => Some(Some(i32::from(get_global(runner, GLOBAL_OND_MUS) == MUS_UNDIVIDED))),
        S_MUS_CHK_PER => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let passed = speaker.is_some_and(|s| {
                core::musician_persuade_gate(crate::bench::skill_rank(runner, s, SKILL_PERSUADE))
            });
            Some(Some(i32::from(passed)))
        }
        S_MUS_ACT_LS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_MUS) == MUS_UNTOUCHED {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_OND_MUS,
                    core::musician_outcome(core::PhaseBMoralRoute::Light),
                );
            }
            Some(None)
        }
        S_MUS_ACT_DS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_MUS) == MUS_UNTOUCHED {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_OND_MUS,
                    core::musician_outcome(core::PhaseBMoralRoute::Dark),
                );
                let target = find_creature_by_tag(runner, TAG_NILO).unwrap_or(owner);
                kill_creature_effect_death(runner, target);
            }
            Some(None)
        }
        S_MUS_ACT_UND => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_OND_MUS) == MUS_UNTOUCHED {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_OND_MUS,
                    core::musician_outcome(core::PhaseBMoralRoute::Undivided),
                );
            }
            Some(None)
        }

        // Space Piracy -- Banking Clan & Exchange Shell Conspiracy (`202tel`, `303nar`, `502ond`)
        S_PIR_IS_ACT => Some(Some(i32::from(get_global(runner, GLOBAL_PIR_STAGE) == PIR_ACTIVE))),
        S_PIR_HAS_LDG => Some(Some(i32::from(get_global(runner, GLOBAL_PIR_STAGE) == PIR_LEDGER_FOUND))),
        S_PIR_IS_LS => Some(Some(i32::from(get_global(runner, GLOBAL_PIR_STAGE) == PIR_DONE_LIGHT))),
        S_PIR_IS_DS => Some(Some(i32::from(get_global(runner, GLOBAL_PIR_STAGE) == PIR_DONE_DARK))),
        S_PIR_IS_UND => Some(Some(i32::from(get_global(runner, GLOBAL_PIR_STAGE) == PIR_DONE_UNDIVIDED))),
        S_PIR_START_TSF => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_TRACK) == PIR_TRACK_NONE {
                set_global(runner, GLOBAL_PIR_TRACK, PIR_TRACK_TSF);
            }
            if get_global(runner, GLOBAL_PIR_STAGE) == PIR_UNTOUCHED {
                set_global(runner, GLOBAL_PIR_STAGE, PIR_ACTIVE);
            }
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::RepublicConvoyEscort,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::TelosExchangeAmbush,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::PeragusDebris,
            );
            Some(None)
        }
        S_PIR_START_EXC => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_TRACK) == PIR_TRACK_NONE {
                set_global(runner, GLOBAL_PIR_TRACK, PIR_TRACK_EXCHANGE);
            }
            if get_global(runner, GLOBAL_PIR_STAGE) == PIR_UNTOUCHED {
                set_global(runner, GLOBAL_PIR_STAGE, PIR_ACTIVE);
            }
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::NarShaddaaConvoy,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::NalHuttaYachtHeist,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::ExchangeShadowFleet,
            );
            Some(None)
        }
        S_PIR_FIN_LS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_STAGE) == PIR_LEDGER_FOUND {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_PIR_STAGE,
                    core::piracy_outcome(core::PhaseBMoralRoute::Light),
                );
            }
            Some(None)
        }
        S_PIR_FIN_DS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_STAGE) == PIR_LEDGER_FOUND {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_PIR_STAGE,
                    core::piracy_outcome(core::PhaseBMoralRoute::Dark),
                );
            }
            Some(None)
        }
        S_PIR_FIN_UND => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_STAGE) == PIR_LEDGER_FOUND {
                apply_quest_outcome(
                    runner,
                    owner,
                    GLOBAL_PIR_STAGE,
                    core::piracy_outcome(core::PhaseBMoralRoute::Undivided),
                );
            }
            Some(None)
        }
        S_PIR_DRX_OK => Some(Some(i32::from(get_global(runner, GLOBAL_PIR_DRAX) > 0))),
        S_PIR_DRX_FGT => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_STAGE) == PIR_UNTOUCHED {
                set_global(runner, GLOBAL_PIR_STAGE, PIR_ACTIVE);
            }
            let target = find_creature_by_tag(runner, TAG_DRAX).unwrap_or(owner);
            turn_creature_hostile(runner, target);
            Some(None)
        }
        S_PIR_DRX_PER => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let passed = speaker.is_some_and(|s| {
                core::drax_persuade_gate(crate::bench::skill_rank(runner, s, SKILL_PERSUADE))
            });
            Some(Some(i32::from(passed)))
        }
        S_PIR_DRX_SUR => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_DRAX) == 0 {
                set_global(runner, GLOBAL_PIR_DRAX, 1);
                if get_global(runner, GLOBAL_PIR_STAGE) < PIR_ACTIVE {
                    set_global(runner, GLOBAL_PIR_STAGE, PIR_ACTIVE);
                }
                award_xp(runner, owner, 500);
            }
            Some(None)
        }
        S_PIR_BCN_RD => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_PIR_STAGE) < PIR_LEDGER_FOUND {
                set_global(runner, GLOBAL_PIR_STAGE, PIR_LEDGER_FOUND);
                award_xp(runner, owner, 400);
            }
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::OnderonBlockade,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::DxunMandalorianRaid,
            );
            Some(None)
        }

        // Cross-phase HoloNet News Network Breaking Bulletins
        S_HN_GH_RDY => Some(Some(i32::from(get_global(runner, GLOBAL_GH_STATE) > GH_UNTOUCHED))),
        S_HN_MUS_RDY => Some(Some(i32::from(get_global(runner, GLOBAL_OND_MUS) > MUS_UNTOUCHED))),
        S_HN_PIR_PUB => {
            let (pub_ok, _, _) = core::piracy_holonet_flags(get_global(runner, GLOBAL_PIR_STAGE));
            Some(Some(i32::from(pub_ok)))
        }
        S_HN_PIR_DS => {
            let (_, ds_ok, _) = core::piracy_holonet_flags(get_global(runner, GLOBAL_PIR_STAGE));
            Some(Some(i32::from(ds_ok)))
        }
        S_HN_PIR_LEAK => {
            let (_, _, leak_ok) = core::piracy_holonet_flags(get_global(runner, GLOBAL_PIR_STAGE));
            Some(Some(i32::from(leak_ok)))
        }

        _ => None,
    }
}

fn open_phase_b_store(runner: &mut Runner, store_tag: &str, owner: u32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let Some(store_id) = find_store_by_tag(runner, store_tag.as_bytes()) else {
        return;
    };
    let _ = runner.engine_call(
        "OpenStore",
        &[Value::Object(store_id), Value::Object(pc), Value::Int(0), Value::Int(0)],
        owner,
    );
}

// --- Spawning & registration across all 4 Phase B modules -------------------------------------------

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| {
        area.creature(oid)
            .filter(|c| c.data.object.tag.eq_ignore_ascii_case(tag))
            .map(|_| oid.0)
    })
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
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

#[allow(clippy::too_many_arguments)]
fn spawn_placeable(
    runner: &mut Runner,
    tag: &str,
    template: &str,
    display_name: &str,
    appearance: u32,
    pos: [f32; 3],
    bearing_rad: f32,
    useable: bool,
    on_used_script: &str,
    conversation: &str,
) -> u32 {
    if let Some(existing) = find_placeable_by_tag(runner, tag.as_bytes()) {
        if !template.is_empty()
            && let Some(Thing::Placeable(p)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(existing)))
            && p.template[0] == 0
        {
            p.template = resref16(template);
        }
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.as_bytes().to_vec();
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
    p.useable = u32::from(useable);
    p.has_inventory = 0;
    p.is_static = u32::from(!useable);
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    if !conversation.is_empty() {
        p.conversation = resref16(conversation);
    }
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !on_used_script.is_empty() {
        p.scripts[12] = on_used_script.as_bytes().to_vec();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    let s = &mut runner.server;
    if let Some(area) = s.area.as_mut() {
        let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
        area.place_placeable(p, &s.rules, &files);
    }
    id.0
}

fn spawn_store(runner: &mut Runner, tag: &str, display_name: &str, pos: [f32; 3], item_templates: &[&str]) -> u32 {
    if let Some(existing) = find_store_by_tag(runner, tag.as_bytes()) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut st = tsl_world::Store::new(id);
    st.object.tag = tag.as_bytes().to_vec();
    st.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    st.object.set_position(pos.map(f32::to_bits), false);
    st.mark_up = 110;
    st.mark_down = 30;
    st.buy_sell_flag = 3;
    for tpl in item_templates {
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
fn spawn_npc(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    appearance: u16,
    dlg_resref: &str,
    pos: [f32; 3],
    facing_rad: f32,
    hp: u32,
    level: u8,
    strength: u8,
    natural_ac: u8,
    gold: u32,
) -> u32 {
    if let Some(existing) = find_creature_by_tag(runner, tag) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([facing_rad.cos(), facing_rad.sin(), 0.0].map(f32::to_bits));
    c.object.max_hp = hp;
    c.object.current_hp = hp;
    c.current_hit_points_read = hp as i16;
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
    c.stats.gender = if appearance == APP_TWILEK_ZORLA { 1 } else { 0 };
    c.stats.faction = FACTION_STANDARD_NEUTRAL;
    c.stats.good_evil = 50;
    c.stats.base_alignment = 50;
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg_resref);
    c.stats.challenge_rating = 0.0f32.to_bits();
    c.multiplier_set = 0;
    c.stats.natural_ac = natural_ac;
    c.stats.abilities = [strength, 14, 12, 12, 10, 12];
    let str_mod = (((strength as i16) - 10) / 2) as i8;
    c.stats.rules.ability_modifiers = [str_mod, 2, 0, 1, 1, 1];
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0;
    c.stats.rules.classes[0].level = level;
    c.gold = gold;

    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[7] = b"k_hen_dialogue01".to_vec();

    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    id.0
}

/// Equips a real KOTOR II weapon `.uti` directly into right-hand equipment slot `0x10` so combat
/// bosses visually wield and attack with their signature weapon instead of fighting bare-handed.
fn equip_right_hand_weapon(runner: &mut Runner, creature_id: u32, uti_resref: &str) {
    // Skip re-creating/equipping on save reload if right-hand weapon slot (0x10) is already filled.
    if runner
        .creature_of(creature_id)
        .is_some_and(|c| c.data.equipment.iter().any(|(slot, _)| *slot == 0x10))
    {
        return;
    }
    let _ = runner.engine_call(
        "CreateItemOnObject",
        &[
            Value::String(uti_resref.to_string()),
            Value::Object(creature_id),
            Value::Int(1),
            Value::Int(0),
        ],
        creature_id,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(creature_id)))
        && let Some(item) = c.data.inventory.pop()
    {
        c.data.equipment.retain(|(slot, _)| *slot != 0x10);
        c.data.equipment.push((0x10, item));
    }
}

/// Registers all 8 Phase B in-memory voiced KOTOR II `.dlg` trees and ensures globals exist.
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_RENNIK, build_rennik_dlg());
    d.register_custom_dlg(DLG_RHAN, build_rhan_dlg());
    d.register_custom_dlg(DLG_BATUREM, build_baturem_dlg());
    d.register_custom_dlg(DLG_NILO, build_nilo_dlg());
    d.register_custom_dlg(DLG_VAREK, build_varek_dlg());
    d.register_custom_dlg(DLG_ZORLA, build_zorla_dlg());
    d.register_custom_dlg(DLG_DRAX, build_drax_dlg());
    d.register_custom_dlg(DLG_BEACON, build_beacon_dlg());
}

/// Spawns all Phase B props, stores, and voiced NPCs for the currently loaded module.
/// 100% idempotent across module re-entry and save loads; returns the count of ensured entities.
pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    let module = active_module_lower(runner);
    if !is_phase_b_module(&module) {
        return 0;
    }
    register_dialogues(runner);
    let mut spawned = 0usize;

    match module.as_str() {
        "303nar" => {
            // --- 1. Nar Shaddaa Shadowy Docks Black Market (`room 303narb`, clear of `From_300NAR`) ---
            spawn_placeable(
                runner,
                "pr_bm_stall_01",
                TPL_BM_STALL,
                "Black Market Contraband Stall",
                PLC_APP_CRATE,
                [-61.0, -10.5, NAR_DOCKS_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            spawn_store(
                runner,
                STORE_BLACKMKT,
                "Rennik's Shadow Black Market",
                [-62.8, -10.5, NAR_DOCKS_Z],
                &[
                    "w_brifle_14", "w_brifle_19", "w_melee_12", "a_belt_08", "a_belt_19", "a_belt_24",
                    "g_i_adrnaline005", "g_i_adrnaline006", "g_i_secspike02", "g_i_progspike01",
                    "u_r_firi_05", "u_m_edge_05", "e_imp3_06",
                ],
            );
            spawn_npc(
                runner,
                TAG_RENNIK,
                "Rennik (Black Market Fence)",
                APP_QUARREN_RENNIK,
                DLG_RENNIK,
                [-62.8, -10.5, NAR_DOCKS_Z],
                PI,
                140,
                8,
                12,
                3,
                300,
            );
            // Exchange Freight Broker Zorla (Space Piracy Dark Side contact)
            spawn_npc(
                runner,
                TAG_ZORLA,
                "Broker Zorla (Exchange)",
                APP_TWILEK_ZORLA,
                DLG_ZORLA,
                [-59.0, -21.5, NAR_DOCKS_Z],
                PI,
                180,
                10,
                14,
                4,
                450,
            );
            spawned += 4;

            // --- 2. GenoHaradan Shadow Cell & Batu Rem Bio-Stasis Clone Pods ---
            spawn_placeable(
                runner,
                "pr_gh_pod_1",
                TPL_CLONE_POD,
                "GenoHaradan Bio-Stasis Pod",
                PLC_APP_COMP_PANEL,
                [-57.6, 2.0, NAR_DOCKS_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            spawn_placeable(
                runner,
                "pr_gh_pod_2",
                TPL_CLONE_POD,
                "GenoHaradan Bio-Stasis Pod",
                PLC_APP_COMP_PANEL,
                [-57.6, 6.2, NAR_DOCKS_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            spawned += 2;

            let gh_state = get_global(runner, GLOBAL_GH_STATE);
            if gh_state != GH_LIGHT && gh_state != GH_UNDIVIDED {
                let rhan_id = spawn_npc(
                    runner,
                    TAG_RHAN,
                    "Overseer Rhan (GenoHaradan)",
                    APP_TWILEK_RHAN,
                    DLG_RHAN,
                    [-60.2, 4.0, NAR_DOCKS_Z],
                    PI,
                    360,
                    14,
                    18,
                    7,
                    600,
                );
                equip_right_hand_weapon(runner, rhan_id, "w_melee_10");
                spawned += 1;
            }
            if gh_state != GH_DARK {
                spawn_npc(
                    runner,
                    TAG_BATUREM,
                    "Batu Rem (Clone Prototype)",
                    APP_TSF_BATUREM,
                    DLG_BATUREM,
                    [-60.5, 0.2, NAR_DOCKS_Z],
                    PI,
                    160,
                    8,
                    14,
                    3,
                    50,
                );
                spawned += 1;
            }
        }
        "503ond" => {
            // --- 3. Onderon Iziz Cantina Washed-Up Bith Musician (walkmesh-clear of walls & cutscenes!) ---
            spawn_placeable(
                runner,
                "pr_ond_stage_01",
                TPL_OND_STAGE,
                "Iziz Cantina Holo-Synth Stage",
                PLC_APP_CRATE,
                [108.0, 102.0, OND_CANTINA_Z],
                -0.78,
                false,
                "",
                "",
            );
            spawned += 1;

            if get_global(runner, GLOBAL_OND_MUS) != MUS_DARK {
                // Stand cleanly 2.56 m in front of the 1.98 m stage riser so boots stay planted on the floor!
                spawn_npc(
                    runner,
                    TAG_NILO,
                    "Nilo Fizz (Bith Musician)",
                    APP_BITH_NILO,
                    DLG_NILO,
                    [110.0, 103.6, OND_CANTINA_Z],
                    0.65,
                    90,
                    5,
                    10,
                    1,
                    85,
                );
                spawned += 1;
            }
        }
        "202tel" => {
            // --- 4a. Telos Citadel TSF Enforcement Contact (`room 202tel08`) ---
            spawn_npc(
                runner,
                TAG_VAREK,
                "Inspector Varek (TSF)",
                APP_TSF_VAREK,
                DLG_VAREK,
                [-24.0, -15.0, TEL_TSF_Z],
                PI,
                220,
                10,
                16,
                5,
                200,
            );
            spawned += 1;
        }
        "502ond" => {
            // --- 4b. Onderon Merchant Quarter IGBC Piracy Strongbox & Raider Captain Drax (clear of turret_iziz!) ---
            spawn_placeable(
                runner,
                "pr_pir_beacon",
                TPL_PIR_BEACON,
                "IGBC Encrypted Telemetry Relay",
                PLC_APP_COMP_PANEL,
                [31.0, -45.0, OND_MERCHANT_Z],
                0.0,
                true,
                S_OBJ_BEACON_USE,
                DLG_BEACON,
            );
            spawned += 1;

            if get_global(runner, GLOBAL_PIR_DRAX) == 0 {
                let drax_id = spawn_npc(
                    runner,
                    TAG_DRAX,
                    "Raider Captain Drax",
                    APP_MANDO_DRAX,
                    DLG_DRAX,
                    [29.5, -46.5, OND_MERCHANT_Z],
                    FRAC_PI_2,
                    390,
                    14,
                    20,
                    8,
                    550,
                );
                equip_right_hand_weapon(runner, drax_id, "w_brifle_15");
                spawned += 1;
            }
        }
        _ => {}
    }

    spawned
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

/// 1. Black Market Fence *Rennik* (`pr_bm_rennik`, `303nar`) -- Illicit store + GenoHaradan & Piracy leads!
pub fn build_rennik_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Keep your voice low, spacer. You're past the Bazaar now--this is the Docks Black Market. Disruptors, stealth rigs, bio-toxins... if the Republic outlawed it, I stock it.",
            "pr_bm_ren_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Word of advice? Don't stare too long at those emerald stasis pods down the bulkhead. GenoHaradan handlers rent that bay--and the Exchange broker down the hall has even uglier work.",
            "pr_bm_ren_lore",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Show me your black market inventory.", S_ST_OPEN_BM, vec![]),
        reply_node("What are those glowing pods further down the dock?", "", vec![rlink(1)]),
        reply_node("I'm just passing through.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 2. GenoHaradan Overseer *Rhan* (`pr_gh_rhan`, `303nar`) -- LS fight / DS clone hit / Undivided cipher leverage!
pub fn build_rhan_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-Dark Side revisit
        voiced_entry(
            "Clean work. A flawed mask breaks the entire masquerade. Take the GenoHaradan stipend and our prototype stealth belt--the Guild remembers quiet hands.",
            "pr_gh_rhan_ds",
            "",
            vec![rlink(4)],
        ),
        // E1: Post-Undivided revisit
        voiced_entry(
            "Wait... you already copied the pod encryption core? If that cipher leaks, half our Core-world identities burn overnight. Fine. Take the clone and walk--we are gone before dawn.",
            "pr_gh_rhan_und",
            "",
            vec![rlink(4)],
        ),
        // E2: Initial confrontation
        voiced_entry(
            "You just crossed a threshold few walk back from, exile. That clone beside the pods is a defective Batu Rem template. Silence him for the GenoHaradan, take our Shadow Cache, and forget this alcove exists.",
            "pr_gh_rhan_hi",
            "",
            vec![
                rlink(0),               // [Light Side] Expose cell & fight Rhan
                rlink(1),               // [Dark Side] Execute rogue Batu Rem clone for the Guild
                link(2, S_GH_CHK_UND),  // [Awareness/Computer/Persuade] Undivided cipher leverage
                rlink(3),               // [Undivided] Force-read the pod encryption core & compel withdrawal
                rlink(4),               // Step back
            ],
        ),
        // E3: Light Side combat declaration
        voiced_entry(
            "A hero of the Republic, wandering into a GenoHaradan black-site? How convenient. Then you can die in the dark beside the prototype.",
            "pr_gh_rhan_fgt",
            S_GH_ACT_FGT,
            vec![rlink(4)],
        ),
        // E4: Dark Side execution payout
        voiced_entry(
            "Clean work. A flawed mask breaks the entire masquerade. Take the GenoHaradan stipend and our prototype stealth belt--the Guild remembers quiet hands.",
            "pr_gh_rhan_ds",
            S_GH_ACT_DS,
            vec![rlink(4)],
        ),
        // E5: Undivided bloodless Guild withdrawal
        voiced_entry(
            "Wait... you already copied the pod encryption core? If that cipher leaks, half our Core-world identities burn overnight. Fine. Take the clone and walk--we are gone before dawn.",
            "pr_gh_rhan_und",
            S_GH_ACT_UND,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Light Side] The GenoHaradan cloning cell ends tonight. Draw your weapon.", "", vec![rlink(3)]),
        reply_node("[Dark Side] Consider the defective Batu Rem clone silenced. Hand over the Shadow Cache.", "", vec![rlink(4)]),
        reply_node("[Awareness/Computer] I already sliced your pod encryption core. Stand down and leave the clone.", "", vec![rlink(5)]),
        reply_node("[Undivided] I hold your Core-world identity cipher. Withdraw peacefully and spare the clone.", "", vec![rlink(5)]),
        reply_node("[End conversation]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_GH_IS_DS), link(1, S_GH_IS_UND), rlink(2)], entries, replies)
}

/// 3. Batu Rem Clone Prototype (`pr_gh_baturem`, `303nar`) -- Links to Telos Batu Rem impostor lore!
pub fn build_baturem_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-Light Side liberation
        voiced_entry(
            "Rhan's down... and the stasis pods are powering off. I owe you my life. I'll send a warning straight to Telos Security Force about the impersonators--then find a name that's actually mine.",
            "pr_gh_bat_ls",
            "",
            vec![rlink(3)],
        ),
        // E1: Post-Undivided bloodless freedom
        voiced_entry(
            "You actually made a GenoHaradan overseer back down without spilling a drop of blood. I won't be their assassin--and I won't sit in a Republic cage either. Thank you for giving me a choice.",
            "pr_gh_bat_und",
            "",
            vec![rlink(3)],
        ),
        // E2: Initial panicked encounter
        voiced_entry(
            "Stay back--no, wait! You're not one of the handlers. My head's full of Telos Citadel patrol logs, but I've never even seen the sky! They grew me to wear a dead officer's face!",
            "pr_gh_bat_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        // E3: Dark Side execution plea
        voiced_entry(
            "No... please! I didn't ask to be grown in a tank! Don't do their dirty work!",
            "pr_gh_bat_ds",
            S_GH_ACT_DS,
            vec![rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("Hold tight. I'll deal with Overseer Rhan and shut these pods down.", "", vec![]),
        reply_node("[Dark Side] Overseer Rhan offered a Shadow Cache to erase you. Time to die.", "", vec![rlink(3)]),
        reply_node("Wait here while I assess the situation.", "", vec![]),
        reply_node("[End conversation]", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_GH_IS_LS), link(1, S_GH_IS_UND), rlink(2)], entries, replies)
}

/// 4. Washed-Up Bith Musician *Nilo Fizz* (`pr_ond_mus`, `503ond` Iziz Cantina) -- LS / DS Overdose / Undivided Royalty Escrow!
pub fn build_nilo_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-Light Side revisit
        voiced_entry(
            "You're right... running across three sectors hasn't quieted a single regret. Pour out the Juma. I'm getting clean, signing an honest Iziz residency, and sending every spare credit home to my kids.",
            "pr_mus_ls",
            "",
            vec![rlink(5)],
        ),
        // E1: Post-Undivided revisit
        voiced_entry(
            "An automated Cantina Royalty Escrow? Sixty percent of every set wired straight to Telos, Nar Shaddaa, and Dantooine before I can spend it on spice? Brutal... and honestly, fair. Hand me the datapad.",
            "pr_mus_und",
            "",
            vec![rlink(5)],
        ),
        // E2: Initial cantina greeting
        voiced_entry(
            "Hey, keep the credits clinking in the jar, friend... I'm Nilo Fizz. Used to headline Corellia before the spice and Juma juice caught up--now I play Iziz nights just to stay ahead of the support bailiffs.",
            "pr_mus_hi",
            "",
            vec![rlink(0), rlink(5)],
        ),
        // E3: Confession of multi-planet kids & addiction -> 3 moral routes!
        voiced_entry(
            "Alright, don't look at me like a Jedi auditor! Yeah, I've got kids on Telos, Nar Shaddaa, and Dantooine... five different cantina romances, five court writs. What's a washed-up synth player supposed to do?",
            "pr_mus_plea",
            "",
            vec![
                link(1, S_MUS_CHK_PER), // [Persuade] Light Side rehabilitation
                rlink(2),               // [Light Side] Convince him to get clean for his kids
                rlink(3),               // [Undivided] Lock 60% into Cantina Royalty Garnishment Escrow
                rlink(4),               // [Dark Side] Enable his addiction with lethal laced spice & Juma
                rlink(5),               // Leave
            ],
        ),
        // E4: Light Side redemption
        voiced_entry(
            "You're right... running across three sectors hasn't quieted a single regret. Pour out the Juma. I'm getting clean, signing an honest Iziz residency, and sending every spare credit home to my kids.",
            "pr_mus_ls",
            S_MUS_ACT_LS,
            vec![rlink(5)],
        ),
        // E5: Undivided 60% Cantina Royalty Garnishment Escrow
        voiced_entry(
            "An automated Cantina Royalty Escrow? Sixty percent of every set wired straight to Telos, Nar Shaddaa, and Dantooine before I can spend it on spice? Brutal... and honestly, fair. Hand me the datapad.",
            "pr_mus_und",
            S_MUS_ACT_UND,
            vec![rlink(5)],
        ),
        // E6: Dark Side fatal spice + Juma overdose (`EffectDeath`)
        voiced_entry(
            "Pure glittering spice and double Juma? Now that's a real fan--wait... my chest! The room's spinning... I can't feel my hands!",
            "pr_mus_ds",
            S_MUS_ACT_DS,
            vec![rlink(5)],
        ),
    ];
    let replies = vec![
        reply_node("Support bailiffs? How many kids are you running from, Nilo?", "", vec![rlink(3)]),
        reply_node("[Persuade / Light Side] Drop the spice and Juma. Your children need a father, not excuses.", "", vec![rlink(4)]),
        reply_node("[Light Side] You still have talent. Get clean, play honest sets, and take care of your kids.", "", vec![rlink(4)]),
        reply_node("[Undivided] Sign a 60% Cantina Royalty Garnishment Escrow wired straight to your kids' accounts.", "", vec![rlink(5)]),
        reply_node("[Dark Side] Forget the bailiffs--here's pure uncut spice and double Juma on the house.", "", vec![rlink(6)]),
        reply_node("I'll leave you to your set.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_MUS_IS_LS), link(1, S_MUS_IS_UND), rlink(2)], entries, replies)
}

/// 5. TSF Inspector *Varek* (`pr_pir_varek`, `202tel` Citadel) -- Space Piracy Light Side Law Enforcement track
///    + Telos Asteroid Belt TSF Exchange Ambush contract briefing & post-mission reactions!
pub fn build_varek_dlg() -> Dlg {
    use crate::telos_ambush::{
        S_TA_IS_BOARDING, S_TA_IS_DARK, S_TA_IS_ESCORT, S_TA_IS_LIGHT, S_TA_IS_UND_DONE,
        S_TA_LAUNCH_AMBUSH, S_TA_RESUME_BOARD,
    };
    let entries = vec![
        // E0: Post-Light Side resolution (Space Piracy ledger)
        voiced_entry(
            "By the Force... Muunilinst routing signatures! The InterGalactic Banking Clan used shell companies to hire Exchange pirates--starving worlds so they'd beg for predatory loans! Take your Republic bounty--the Senate is going to burn over this.",
            "pr_pir_var_ls",
            "",
            vec![rlink(4), link(5, S_TA_IS_BOARDING), link(6, S_TA_IS_ESCORT), link(7, S_TA_IS_DARK), link(8, S_TA_IS_LIGHT), link(9, S_TA_IS_UND_DONE), rlink(3)],
        ),
        // E1: Has IGBC Shell Ledger ready to deliver!
        voiced_entry(
            "Any sign of that pirate telemetry crate in Onderon's Merchant Quarter? Without the encrypted shipping ledger, our prosecutors can't touch whoever is bankrolling the raids.",
            "pr_pir_var_wt",
            "",
            vec![rlink(2), rlink(4), link(5, S_TA_IS_BOARDING), rlink(3)],
        ),
        // E2: Active investigation reminder
        voiced_entry(
            "Any sign of that pirate telemetry crate in Onderon's Merchant Quarter? Without the encrypted shipping ledger, our prosecutors can't touch whoever is bankrolling the raids.",
            "pr_pir_var_wt",
            "",
            vec![rlink(4), link(5, S_TA_IS_BOARDING), link(6, S_TA_IS_ESCORT), link(7, S_TA_IS_DARK), link(8, S_TA_IS_LIGHT), link(9, S_TA_IS_UND_DONE), rlink(3)],
        ),
        // E3: Initial law-enforcement briefing
        voiced_entry(
            "Citizen--Inspector Varek, Telos Security Force. Organized pirates have been gutting Republic supply freighters with surgical precision. Our trace points to an Exchange relay crate in Onderon's Merchant Quarter. Seize its ledger and I'll pay a Republic bounty.",
            "pr_pir_var_hi",
            "",
            vec![rlink(0), rlink(4), link(5, S_TA_IS_BOARDING), link(6, S_TA_IS_ESCORT), link(7, S_TA_IS_DARK), link(8, S_TA_IS_LIGHT), link(9, S_TA_IS_UND_DONE), rlink(1)],
        ),
        // E4: Delivering the IGBC Shell Ledger (LS resolution!)
        voiced_entry(
            "By the Force... Muunilinst routing signatures! The InterGalactic Banking Clan used shell companies to hire Exchange pirates--starving worlds so they'd beg for predatory loans! Take your Republic bounty--the Senate is going to burn over this.",
            "pr_pir_var_ls",
            S_PIR_FIN_LS,
            vec![rlink(3)],
        ),
        // E5: Telos Asteroid Belt TSF Exchange Ambush Briefing!
        voiced_entry(
            "We just tracked two Exchange supply frigates running illegal spice and stolen Restoration kolto through the asteroid belt outside Telos. They're bristling with missile launchers, defense turrets, and fighter escorts. Strip their weapons without blowing the hulls, clear the fighters, and escort the disarmed frigates back to Citadel Station for TSF arrest -- ready to scramble the Ebon Hawk?",
            "pr_pb_vo_var05",
            "",
            vec![rlink(10), rlink(3)],
        ),
        // E6: Standard TSF Escort Debrief Reaction
        voiced_entry(
            "Textbook orbital interdiction! Both disarmed Exchange frigates docked cleanly in TSF detention bays with every crate of evidence intact. Lieutenant Grenn is already drafting the warrants -- Citadel Station owes you one.",
            "pr_pb_vo_var06",
            "",
            vec![rlink(3)],
        ),
        // E7: Dark Side Contraband Plunder Reaction
        voiced_entry(
            "Our orbital scopes saw what you did out in that asteroid belt. You didn't disarm those frigates -- you vaporized the crews and scooped the illegal Exchange cargo straight into your own hold! TSF can't prove it in court, but don't expect a medal on Citadel Station.",
            "pr_pb_vo_var07",
            "",
            vec![rlink(3)],
        ),
        // E8: Light Side Mercy Reaction
        voiced_entry(
            "You let the Exchange crews flee the belt instead of gunning them down. Half my squad wanted collars, yet we still recovered their jettisoned contraband buoys without a bloodbath. I suppose mercy still counts for something out here.",
            "pr_pb_vo_var08",
            "",
            vec![rlink(3)],
        ),
        // E9: Undivided Force-Sight Tribunal Reaction
        voiced_entry(
            "By the Force... our boarding cutters just retrieved the Iron Ledger after your distress beacon. Every captive rescued, the forged-transponder navigator bound with his own ledger, and the Exchange killers answered under Citadel Code 904 right on deck. Whatever Force sight you used out there, TSF magistrates are calling it the cleanest field tribunal in Telos history.",
            "pr_pb_vo_var09",
            "",
            vec![rlink(3)],
        ),
        // E10: Post-Undivided / Cross-Faction resolution acknowledgement (prevents quest loop!)
        voiced_entry(
            "Word already reached Citadel Station about the Muunilinst routing ledger. The IGBC piracy trail is blown wide open -- TSF has the shipping lanes on high alert now.",
            "pr_pb_vo_var10",
            "",
            vec![rlink(4), link(5, S_TA_IS_BOARDING), link(6, S_TA_IS_ESCORT), link(7, S_TA_IS_DARK), link(8, S_TA_IS_LIGHT), link(9, S_TA_IS_UND_DONE), rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("I'll track down that pirate relay in Onderon's Merchant Quarter for TSF.", S_PIR_START_TSF, vec![]),
        reply_node("I have other matters on Citadel Station right now.", "", vec![]),
        reply_node("[Light Side] Here is the decrypted ledger. Muunilinst wire signatures tie Shell Firm 47 to the IGBC.", "", vec![rlink(4)]),
        reply_node("Keep pressure on the shipping lanes, Inspector.", "", vec![]),
        reply_node("[TSF Space Ambush] Tell me about the Exchange supply frigates in the Telos asteroid belt.", "", vec![rlink(5)]),
        reply_node("[Undivided Tribunal] Return aboard the docked Exchange frigate 'Iron Ledger' to finish judging the crew.", S_TA_RESUME_BOARD, vec![]),
        reply_node("[TSF Report] Both disarmed Exchange frigates have been escorted in for TSF arrest.", "", vec![rlink(6)]),
        reply_node("[TSF Report] Those Exchange smugglers won't be troubling Telos again -- the convoy is gone.", "", vec![rlink(7)]),
        reply_node("[TSF Report] I broke the Exchange ambush in the belt and let the surviving crews flee.", "", vec![rlink(8)]),
        reply_node("[TSF Report] I boarded the disarmed frigate and administered Telos Law to every member of the crew.", "", vec![rlink(9)]),
        reply_node("[LAUNCH AMBUSH] Scramble the Ebon Hawk into the Telos Asteroid Belt!", S_TA_LAUNCH_AMBUSH, vec![]),
    ];
    wrap_dlg(
        vec![
            link(0, S_PIR_IS_LS),
            link(10, S_PIR_IS_UND),
            link(10, S_PIR_IS_DS),
            link(1, S_PIR_HAS_LDG),
            link(2, S_PIR_IS_ACT),
            rlink(3),
        ],
        entries,
        replies,
    )
}

/// 6. Exchange Freight Broker *Zorla* (`pr_pir_zorla`, `303nar` Black Market) -- Space Piracy Dark Side Syndicate track!
pub fn build_zorla_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-Dark Side resolution
        voiced_entry(
            "Well, well... the InterGalactic Banking Clan themselves! Contracting Exchange pirates through Muunilinst shell firms to rig planetary debt! Oh, we're doubling our price tonight. Here's your cut, partner.",
            "pr_pir_zor_ds",
            "",
            vec![rlink(3)],
        ),
        // E1: Has IGBC Shell Ledger ready to deliver!
        voiced_entry(
            "Don't waste my time empty-handed. Track down Captain Drax's encrypted telemetry crate in Onderon's Merchant Quarter before Republic customs cracks the client's name.",
            "pr_pir_zor_wt",
            "",
            vec![rlink(2), rlink(3)],
        ),
        // E2: Active syndicate reminder
        voiced_entry(
            "Don't waste my time empty-handed. Track down Captain Drax's encrypted telemetry crate in Onderon's Merchant Quarter before Republic customs cracks the client's name.",
            "pr_pir_zor_wt",
            "",
            vec![rlink(3)],
        ),
        // E3: Initial syndicate pitch
        voiced_entry(
            "Looking for serious credits, spacer? Some deep-pocketed off-world client has been funding our convoy raids through blind shells--and Raider Captain Drax just went dark in Onderon's Merchant Quarter with the cipher crate. Bring me that ledger.",
            "pr_pir_zor_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E4: Delivering the IGBC Shell Ledger (DS blackmail payout!)
        voiced_entry(
            "Well, well... the InterGalactic Banking Clan themselves! Contracting Exchange pirates through Muunilinst shell firms to rig planetary debt! Oh, we're doubling our price tonight. Here's your cut, partner.",
            "pr_pir_zor_ds",
            S_PIR_FIN_DS,
            vec![rlink(3)],
        ),
        // E5: Post-Undivided / Light-Side resolution acknowledgement (prevents quest loop!)
        voiced_entry(
            "You blew the lid off the Muunilinst shell accounts before we could cash in. Smart play or reckless one -- either way, that ledger's burned and our contract is closed.",
            "pr_pb_vo_zor05",
            "",
            vec![rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("Count me in. I'll pull Captain Drax's cipher ledger on Onderon for the Exchange.", S_PIR_START_EXC, vec![]),
        reply_node("Find another errand runner.", "", vec![]),
        reply_node("[Dark Side] Here's the decrypted ledger. Muunilinst routing traces Shell Firm 47 to the IGBC.", "", vec![rlink(4)]),
        reply_node("Stay out of sight, Zorla.", "", vec![]),
    ];
    wrap_dlg(
        vec![
            link(0, S_PIR_IS_DS),
            link(5, S_PIR_IS_UND),
            link(5, S_PIR_IS_LS),
            link(1, S_PIR_HAS_LDG),
            link(2, S_PIR_IS_ACT),
            rlink(3),
        ],
        entries,
        replies,
    )
}

/// 7. Raider Captain *Drax* (`pr_pir_drax`, `502ond` Merchant Quarter) -- Guarding the IGBC Telemetry Relay!
pub fn build_drax_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-surrender revisit
        voiced_entry(
            "Alright, alright--the crate's yours! I never even saw the client's face, just took convoy routes off Shell Account Forty-Seven! Crack the beacon yourself!",
            "pr_pir_drx_sr",
            "",
            vec![rlink(3)],
        ),
        // E1: Initial aggressive challenge
        voiced_entry(
            "Hands off the transponder crate, spacer! Nobody touches this relay until the client's wire clears--whether you're wearing a TSF badge or an Exchange collar!",
            "pr_pir_drx_hi",
            "",
            vec![
                link(0, S_PIR_DRX_PER), // [Persuade] Talk Drax down
                rlink(1),               // Attack Drax
                rlink(2),               // Step back
            ],
        ),
        // E2: Persuaded surrender
        voiced_entry(
            "Alright, alright--the crate's yours! I never even saw the client's face, just took convoy routes off Shell Account Forty-Seven! Crack the beacon yourself!",
            "pr_pir_drx_sr",
            S_PIR_DRX_SUR,
            vec![rlink(3)],
        ),
    ];
    let replies = vec![
        reply_node("[Persuade] Blind shells mean you take the fall while the wire owner walks. Step aside.", "", vec![rlink(2)]),
        reply_node("Then I'll take the encryption ledger off your corpse.", S_PIR_DRX_FGT, vec![]),
        reply_node("Easy, Captain. I'm stepping back.", "", vec![]),
        reply_node("Smart move. Now let's see who really owns Shell Account Forty-Seven.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_PIR_DRX_OK), rlink(1)], entries, replies)
}

/// 8. IGBC Encrypted Piracy Telemetry Relay (`pr_pir_beacon`, `502ond`) -- Reveals the Banking Clan Shell Conspiracy!
pub fn build_beacon_dlg() -> Dlg {
    let entries = vec![
        // E0: Decrypted ledger readout -> download for Varek/Zorla OR broadcast anonymously directly from this relay!
        voiced_entry(
            "Cipher decrypted. Routing verified: InterGalactic Banking Clan Vault Muunilinst, via Shell Firm Forty-Seven, to Exchange Raider Cells. Objective: disrupt Republic shipping lanes and force emergency reconstruction loans.",
            "pr_pir_bcn_lg",
            S_PIR_BCN_RD,
            vec![rlink(0), link(1, S_PIR_HAS_LDG)],
        ),
        // E1: Direct [Undivided] anonymous hyperwave broadcast from the relay itself
        voiced_entry(
            "Anonymous hyperwave broadcast transmitted across Republic and Outer Rim channels. InterGalactic Banking Clan Shell Firm Forty-Seven is permanently exposed without handing leverage to either faction.",
            "pr_pb_vo_bcn01",
            S_PIR_FIN_UND,
            vec![rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("[Download IGBC Shell Ledger] Take the Shell Firm 47 ledger to Inspector Varek on Telos or Broker Zorla on Nar Shaddaa.", "", vec![]),
        reply_node("[Undivided] Broadcast the Shell Firm 47 routing logs across Republic and Rim channels from this relay.", "", vec![rlink(1)]),
        reply_node("[Disconnect from the telemetry relay]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

// --- Comprehensive Offline + Live Real-Walkmesh Tests -----------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase_a::{build_holonet_dlg, get_global as get_pa_global};
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_dialogue::model::res_text;
    use tsl_nwscript::nss::Definitions;

    fn make_test_runner(module_name: &str) -> Runner {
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
        pc.object.max_hp = 200;
        pc.object.current_hp = 200;
        pc.current_hit_points_read = 200;
        pc.object.area = area_id;
        pc.stats.abilities = [14, 14, 14, 14, 14, 14];
        pc.stats.rules.skill_ranks = vec![10, 10, 10, 10, 12, 10, 10, 10];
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
        let defs = Definitions::parse("").expect("empty nwscript defs");
        Runner::new(server, defs)
    }

    #[test]
    fn all_eight_phase_b_dialogues_are_valid_ascii_and_fully_voiced() {
        let dlgs: [(&str, Dlg); 9] = [
            (DLG_RENNIK, build_rennik_dlg()),
            (DLG_RHAN, build_rhan_dlg()),
            (DLG_BATUREM, build_baturem_dlg()),
            (DLG_NILO, build_nilo_dlg()),
            (DLG_VAREK, build_varek_dlg()),
            (DLG_ZORLA, build_zorla_dlg()),
            (DLG_DRAX, build_drax_dlg()),
            (DLG_BEACON, build_beacon_dlg()),
            ("pr_holonet", build_holonet_dlg()),
        ];

        for (name, dlg) in dlgs {
            assert!(name.len() <= 16, "dialogue resref > 16 bytes: {name}");
            assert!(dlg.ok && dlg.stage == Stage::Done);
            assert!(!dlg.starting.is_empty(), "{name}: empty starting list");
            for s in &dlg.starting {
                assert!((s.index as usize) < dlg.entries.len(), "{name}: bad starting idx");
                let act = res_text(&s.active);
                assert!(act.len() <= 16, "{name}: active script > 16 bytes: {act}");
            }
            for (ei, e) in dlg.entries.iter().enumerate() {
                assert_eq!(e.no_vo, 0, "{name} E{ei}: must be voiced");
                assert_eq!(e.sound_exists, 1, "{name} E{ei}: sound_exists must be 1");
                assert_eq!(e.wait_flags, 2, "{name} E{ei}: wait_flags must be 2");
                let vo = res_text(&e.sound);
                assert!(!vo.is_empty() && vo.len() <= 16, "{name} E{ei}: bad vo {vo}");
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{ei}: non-ASCII dialogue text: {txt}");
                for l in &e.links {
                    assert!((l.index as usize) < dlg.replies.len(), "{name} E{ei}: bad reply link");
                }
            }
            for (ri, r) in dlg.replies.iter().enumerate() {
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{ri}: non-ASCII reply text: {txt}");
                for l in &r.links {
                    assert!((l.index as usize) < dlg.entries.len(), "{name} R{ri}: bad entry link");
                }
            }
        }

        for tpl in [TPL_BM_STALL, TPL_CLONE_POD, TPL_OND_STAGE, TPL_PIR_BEACON] {
            assert!(tpl.len() <= 16, "template > 16 bytes: {tpl}");
        }
        for g in [
            GLOBAL_GH_STATE,
            GLOBAL_OND_MUS,
            GLOBAL_PIR_TRACK,
            GLOBAL_PIR_STAGE,
            GLOBAL_PIR_DRAX,
            GLOBAL_203_THUG_DS,
        ] {
            assert!(g.len() <= 21, "global > 21 bytes: {g}");
        }
    }

    #[test]
    fn genoharadan_all_three_moral_routes_work() {
        // Light Side: defeating Overseer Rhan advances PR_GH_STATE = 1
        let mut r_ls = make_test_runner("303nar");
        assert!(ensure_module_spawns(&mut r_ls) >= 8);
        let rhan = find_creature_by_tag(&r_ls, TAG_RHAN).expect("Rhan spawned");
        assert_ne!(r_ls.creature_of(rhan).unwrap().data.stats.head, 0, "modeltype=B NPC must have head enabled");
        let _ = run_custom_dialogue_script(&mut r_ls, S_GH_ACT_FGT, rhan);
        assert_eq!(r_ls.creature_of(rhan).unwrap().data.stats.faction, FACTION_HOSTILE_1);
        on_creature_defeated(&mut r_ls, rhan);
        assert_eq!(get_global(&r_ls, GLOBAL_GH_STATE), GH_LIGHT);
        assert_eq!(run_custom_dialogue_script(&mut r_ls, S_HN_GH_RDY, rhan), Some(Some(1)));

        // Dark Side: executing Batu Rem clone kills clone and sets PR_GH_STATE = 2
        let mut r_ds = make_test_runner("303nar");
        ensure_module_spawns(&mut r_ds);
        let clone = find_creature_by_tag(&r_ds, TAG_BATUREM).expect("Batu Rem clone spawned");
        let _ = run_custom_dialogue_script(&mut r_ds, S_GH_ACT_DS, clone);
        assert_eq!(get_global(&r_ds, GLOBAL_GH_STATE), GH_DARK);
        assert_eq!(r_ds.creature_of(clone).unwrap().data.object.current_hit_points(), 0);

        // Undivided: seizing pod encryption core grants +1 PR_UNDIVIDED_PTS without killing clone
        let mut r_un = make_test_runner("303nar");
        ensure_module_spawns(&mut r_un);
        let rhan_u = find_creature_by_tag(&r_un, TAG_RHAN).expect("Rhan spawned");
        let _ = run_custom_dialogue_script(&mut r_un, S_GH_ACT_UND, rhan_u);
        assert_eq!(get_global(&r_un, GLOBAL_GH_STATE), GH_UNDIVIDED);
        assert_eq!(get_pa_global(&r_un, GLOBAL_UNDIVIDED_PTS), 1);
    }

    #[test]
    fn onderon_musician_all_three_moral_routes_work() {
        // Light Side
        let mut r_ls = make_test_runner("503ond");
        assert_eq!(ensure_module_spawns(&mut r_ls), 2);
        let nilo = find_creature_by_tag(&r_ls, TAG_NILO).expect("Nilo spawned");
        let _ = run_custom_dialogue_script(&mut r_ls, S_MUS_ACT_LS, nilo);
        assert_eq!(get_global(&r_ls, GLOBAL_OND_MUS), MUS_LIGHT);
        assert_eq!(run_custom_dialogue_script(&mut r_ls, S_HN_MUS_RDY, nilo), Some(Some(1)));

        // Dark Side Overdose
        let mut r_ds = make_test_runner("503ond");
        ensure_module_spawns(&mut r_ds);
        let nilo_d = find_creature_by_tag(&r_ds, TAG_NILO).expect("Nilo spawned");
        let _ = run_custom_dialogue_script(&mut r_ds, S_MUS_ACT_DS, nilo_d);
        assert_eq!(get_global(&r_ds, GLOBAL_OND_MUS), MUS_DARK);
        assert_eq!(r_ds.creature_of(nilo_d).unwrap().data.object.current_hit_points(), 0);

        // Undivided 60% Cantina Royalty Garnishment Escrow
        let mut r_un = make_test_runner("503ond");
        ensure_module_spawns(&mut r_un);
        let nilo_u = find_creature_by_tag(&r_un, TAG_NILO).expect("Nilo spawned");
        let _ = run_custom_dialogue_script(&mut r_un, S_MUS_ACT_UND, nilo_u);
        assert_eq!(get_global(&r_un, GLOBAL_OND_MUS), MUS_UNDIVIDED);
        assert_eq!(get_pa_global(&r_un, GLOBAL_UNDIVIDED_PTS), 1);
    }

    #[test]
    fn space_piracy_dual_entry_igbc_twist_and_holonet_leak_work() {
        // LS path: TSF -> Onderon Drax & Beacon -> Varek -> public HoloNet scandal
        let mut r_ls = make_test_runner("502ond");
        assert_eq!(ensure_module_spawns(&mut r_ls), 2);
        let drax = find_creature_by_tag(&r_ls, TAG_DRAX).expect("Drax spawned");
        let _ = run_custom_dialogue_script(&mut r_ls, S_PIR_START_TSF, drax);
        assert_eq!(get_global(&r_ls, GLOBAL_PIR_TRACK), PIR_TRACK_TSF);
        on_creature_defeated(&mut r_ls, drax);
        assert_eq!(get_global(&r_ls, GLOBAL_PIR_DRAX), 1);
        let _ = run_custom_dialogue_script(&mut r_ls, S_PIR_BCN_RD, drax);
        assert_eq!(get_global(&r_ls, GLOBAL_PIR_STAGE), PIR_LEDGER_FOUND);
        assert_eq!(run_custom_dialogue_script(&mut r_ls, S_HN_PIR_LEAK, drax), Some(Some(1)));
        let _ = run_custom_dialogue_script(&mut r_ls, S_PIR_FIN_LS, drax);
        assert_eq!(get_global(&r_ls, GLOBAL_PIR_STAGE), PIR_DONE_LIGHT);
        assert_eq!(run_custom_dialogue_script(&mut r_ls, S_HN_PIR_PUB, drax), Some(Some(1)));

        // DS path: Exchange -> Beacon -> Zorla -> suspicious Banking Clan wire bulletin
        let mut r_ds = make_test_runner("303nar");
        ensure_module_spawns(&mut r_ds);
        let zorla = find_creature_by_tag(&r_ds, TAG_ZORLA).expect("Zorla spawned");
        let _ = run_custom_dialogue_script(&mut r_ds, S_PIR_START_EXC, zorla);
        let _ = run_custom_dialogue_script(&mut r_ds, S_PIR_BCN_RD, zorla);
        let _ = run_custom_dialogue_script(&mut r_ds, S_PIR_FIN_DS, zorla);
        assert_eq!(get_global(&r_ds, GLOBAL_PIR_STAGE), PIR_DONE_DARK);
        assert_eq!(run_custom_dialogue_script(&mut r_ds, S_HN_PIR_DS, zorla), Some(Some(1)));

        // Undivided path: Anonymous HoloNet leak directly from terminal
        let mut r_un = make_test_runner("502ond");
        ensure_module_spawns(&mut r_un);
        let drax_u = find_creature_by_tag(&r_un, TAG_DRAX).expect("Drax spawned");
        let _ = run_custom_dialogue_script(&mut r_un, S_PIR_DRX_SUR, drax_u);
        let _ = run_custom_dialogue_script(&mut r_un, S_PIR_BCN_RD, drax_u);
        let _ = run_custom_dialogue_script(&mut r_un, S_PIR_FIN_UND, drax_u);
        assert_eq!(get_global(&r_un, GLOBAL_PIR_STAGE), PIR_DONE_UNDIVIDED);
        assert_eq!(get_pa_global(&r_un, GLOBAL_UNDIVIDED_PTS), 1);
        assert_eq!(run_custom_dialogue_script(&mut r_un, S_HN_PIR_PUB, drax_u), Some(Some(1)));
    }

    #[test]
    fn live_phase_b_modules_spawn_grounded_on_real_walkmeshes() {
        let game = [
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").is_file());
        let Some(game) = game else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        for module in ["303nar", "503ond", "202tel", "502ond"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            let spawned = ensure_module_spawns(&mut runner);
            assert!(spawned >= 1, "{module}: must spawn Phase B entities");

            let area = runner.server.area.as_ref().expect("area loaded");
            let mut checked = 0usize;
            for &oid in &area.list {
                let (tag, pos) = match area.get(oid) {
                    Some(Thing::Creature(c)) if c.data.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position())
                    }
                    Some(Thing::Placeable(p)) if p.object.tag.starts_with(b"pr_") => {
                        (String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position())
                    }
                    _ => continue,
                };
                let pt = [pos[0], pos[1], pos[2] + 0.3];
                let walkable = area.walkmesh.position_walkable(pt).unwrap_or(false);
                assert!(
                    walkable,
                    "{module}: {tag} at {:?} is NOT on a walkable walkmesh face!",
                    pos
                );
                let (wok_z, _) = area.walkmesh.compute_height(pt, true, None).expect("compute_height");
                assert!(
                    (pos[2] - wok_z).abs() < 0.06,
                    "{module}: {tag} z={} differs from walkmesh z={wok_z} by more than 6cm!",
                    pos[2]
                );
                checked += 1;
            }
            assert!(checked >= 1, "{module}: checked at least 1 Phase B entity");
        }
    }

    #[test]
    fn telos_exchange_door_guards_award_dark_side_every_kill() {
        let mut r = make_test_runner("203tel");
        let exile = crate::disturbances::exile_pc(&r).expect("exile pc");
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.player_created = 1;
            c.data.stats.good_evil = 60;
            c.data.stats.base_alignment = 60;
        }
        let mut prev_ge = r.creature_of(exile).unwrap().data.stats.good_evil;

        for (idx, tag) in [b"203_thugd1", b"203_thugd2", b"203_thugd3", b"203_thugd4"]
            .into_iter()
            .enumerate()
        {
            let gid = r.server.ids.allocate(false);
            let mut guard = tsl_world::Creature::new(gid);
            guard.object.tag = tag.to_vec();
            r.server.register_creature(guard, None);

            r.server.summary_events.clear();
            on_creature_defeated(&mut r, gid.0);

            let after_ge = r.creature_of(exile).unwrap().data.stats.good_evil;
            assert!(
                after_ge < prev_ge,
                "guard {} kill must lower PC good_evil ({prev_ge} -> {after_ge})",
                String::from_utf8_lossy(tag)
            );
            assert!(
                !r.server.summary_events.is_empty(),
                "guard {} kill must emit Dark Side GUI notice",
                String::from_utf8_lossy(tag)
            );
            assert_eq!(
                get_global(&r, GLOBAL_203_THUG_DS) & (1 << idx),
                1 << idx,
                "guard {} bit must be recorded",
                String::from_utf8_lossy(tag)
            );

            // Re-invoking on the same already-slain guard must NEVER double-award DS points.
            r.server.summary_events.clear();
            on_creature_defeated(&mut r, gid.0);
            assert_eq!(
                r.creature_of(exile).unwrap().data.stats.good_evil,
                after_ge,
                "same guard must not double-award Dark Side points"
            );
            assert!(r.server.summary_events.is_empty());

            prev_ge = after_ge;
        }
        assert_eq!(get_global(&r, GLOBAL_203_THUG_DS), 0b1111);
    }

    #[test]
    fn varek_and_zorla_quest_acceptance_never_shifts_alignment_only_turn_in_does() {
        let reply_text = |dlg: &Dlg, idx: usize| -> String {
            String::from_utf8_lossy(&dlg.replies[idx].text.as_ref().unwrap().strings[0].1).into_owned()
        };
        let varek_dlg = build_varek_dlg();
        assert!(
            !reply_text(&varek_dlg, 0).contains("[Light Side]"),
            "Varek quest-accept reply must not claim [Light Side]"
        );
        assert!(
            reply_text(&varek_dlg, 2).contains("[Light Side]"),
            "Varek ledger turn-in reply must carry [Light Side]"
        );
        let zorla_dlg = build_zorla_dlg();
        assert!(
            !reply_text(&zorla_dlg, 0).contains("[Dark Side]"),
            "Zorla quest-accept reply must not claim [Dark Side]"
        );
        assert!(
            reply_text(&zorla_dlg, 2).contains("[Dark Side]"),
            "Zorla ledger turn-in reply must carry [Dark Side]"
        );
        let beacon_dlg = build_beacon_dlg();
        assert!(
            !reply_text(&beacon_dlg, 0).contains("HoloNet Terminal"),
            "Onderon beacon must not direct players to removed HoloNet Terminals"
        );
        assert!(
            reply_text(&beacon_dlg, 1).contains("[Undivided]"),
            "Onderon beacon must offer direct [Undivided] anonymous broadcast"
        );

        // Light Side track: accepting Varek's quest keeps good_evil unchanged; turning in ledger shifts LS!
        let mut r_ls = make_test_runner("202tel");
        let exile_ls = crate::disturbances::exile_pc(&r_ls).unwrap();
        if let Some(Thing::Creature(c)) = r_ls.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(exile_ls))) {
            c.data.stats.good_evil = 50;
            c.data.stats.base_alignment = 50;
        }
        r_ls.server.summary_events.clear();
        let _ = run_custom_dialogue_script(&mut r_ls, S_PIR_START_TSF, exile_ls);
        assert_eq!(r_ls.creature_of(exile_ls).unwrap().data.stats.good_evil, 50, "accepting Varek's quest must not shift alignment");
        assert!(r_ls.server.summary_events.is_empty(), "accepting Varek's quest must not emit alignment notices");
        let _ = run_custom_dialogue_script(&mut r_ls, S_PIR_BCN_RD, exile_ls);
        let _ = run_custom_dialogue_script(&mut r_ls, S_PIR_FIN_LS, exile_ls);
        assert!(
            r_ls.creature_of(exile_ls).unwrap().data.stats.good_evil > 50,
            "turning in ledger to Varek on LS path must grant Light Side points"
        );

        // Dark Side track: accepting Zorla's quest keeps good_evil unchanged; turning in ledger shifts DS!
        let mut r_ds = make_test_runner("303nar");
        let exile_ds = crate::disturbances::exile_pc(&r_ds).unwrap();
        if let Some(Thing::Creature(c)) = r_ds.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(exile_ds))) {
            c.data.stats.good_evil = 50;
            c.data.stats.base_alignment = 50;
        }
        r_ds.server.summary_events.clear();
        let _ = run_custom_dialogue_script(&mut r_ds, S_PIR_START_EXC, exile_ds);
        assert_eq!(r_ds.creature_of(exile_ds).unwrap().data.stats.good_evil, 50, "accepting Zorla's quest must not shift alignment");
        assert!(r_ds.server.summary_events.is_empty(), "accepting Zorla's quest must not emit alignment notices");
        let _ = run_custom_dialogue_script(&mut r_ds, S_PIR_BCN_RD, exile_ds);
        let _ = run_custom_dialogue_script(&mut r_ds, S_PIR_FIN_DS, exile_ds);
        assert!(
            r_ds.creature_of(exile_ds).unwrap().data.stats.good_evil < 50,
            "turning in ledger to Zorla on DS path must grant Dark Side points"
        );
    }

    #[test]
    fn phase_b_rule10_bespoke_vo_assets_and_mappings_are_valid() {
        let varek = build_varek_dlg();
        let zorla = build_zorla_dlg();
        let beacon = build_beacon_dlg();

        let expected: [(&str, &Node, &str); 8] = [
            ("pr_pir_varek::E5", &varek.entries[5], "pr_pb_vo_var05"),
            ("pr_pir_varek::E6", &varek.entries[6], "pr_pb_vo_var06"),
            ("pr_pir_varek::E7", &varek.entries[7], "pr_pb_vo_var07"),
            ("pr_pir_varek::E8", &varek.entries[8], "pr_pb_vo_var08"),
            ("pr_pir_varek::E9", &varek.entries[9], "pr_pb_vo_var09"),
            ("pr_pir_varek::E10", &varek.entries[10], "pr_pb_vo_var10"),
            ("pr_pir_zorla::E5", &zorla.entries[5], "pr_pb_vo_zor05"),
            ("pr_pir_beacon::E1", &beacon.entries[1], "pr_pb_vo_bcn01"),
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
    fn phase_b_core_and_entry138_rule13_lints_pass_with_frozen_vo_intact() {
        // 1. Entry #107 pure-core unit verification (zero Runner/Server dependency)
        assert!(core::genoharadan_undivided_gate(6, 0, 0));
        assert!(core::genoharadan_undivided_gate(0, 6, 0));
        assert!(core::genoharadan_undivided_gate(0, 0, 8));
        assert!(!core::genoharadan_undivided_gate(5, 5, 7));
        assert_eq!(core::genoharadan_outcome(core::PhaseBMoralRoute::Light).state_code, GH_LIGHT);
        assert_eq!(core::genoharadan_outcome(core::PhaseBMoralRoute::Dark).credits, 1000);
        assert_eq!(core::genoharadan_outcome(core::PhaseBMoralRoute::Undivided).undivided_delta, 1);

        assert!(core::musician_persuade_gate(8));
        assert!(!core::musician_persuade_gate(7));
        assert_eq!(core::musician_outcome(core::PhaseBMoralRoute::Dark).credits, 250);
        assert_eq!(core::musician_outcome(core::PhaseBMoralRoute::Undivided).undivided_delta, 1);

        assert!(core::drax_persuade_gate(8));
        assert!(!core::drax_persuade_gate(7));
        assert_eq!(core::piracy_outcome(core::PhaseBMoralRoute::Light).credits, 1500);
        assert_eq!(core::piracy_outcome(core::PhaseBMoralRoute::Dark).credits, 2500);
        assert_eq!(core::piracy_outcome(core::PhaseBMoralRoute::Undivided).undivided_delta, 1);
        assert_eq!(core::piracy_holonet_flags(PIR_LEDGER_FOUND), (false, false, true));
        assert_eq!(core::piracy_holonet_flags(PIR_DONE_LIGHT), (true, false, false));
        assert_eq!(core::piracy_holonet_flags(PIR_DONE_DARK), (false, true, false));
        assert_eq!(core::piracy_holonet_flags(PIR_DONE_UNDIVIDED), (true, false, false));
        assert_eq!(core::telos_exchange_door_guard_bit(b"203_THUGD4"), Some(1 << 3));
        assert_eq!(core::telos_exchange_door_guard_bit(b"other"), None);

        // 2. Entry #138 Hardened Rule 12 + Rule 13 lints on ALL 40 non-frozen replies + frozen WAV parity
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
            "asks permission",
            "ghosts do not",
        ];
        let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("override");
        let dlgs = [
            (DLG_RENNIK, build_rennik_dlg()),
            (DLG_RHAN, build_rhan_dlg()),
            (DLG_BATUREM, build_baturem_dlg()),
            (DLG_NILO, build_nilo_dlg()),
            (DLG_VAREK, build_varek_dlg()),
            (DLG_ZORLA, build_zorla_dlg()),
            (DLG_DRAX, build_drax_dlg()),
            (DLG_BEACON, build_beacon_dlg()),
        ];
        let mut total_voiced_entries = 0usize;
        let mut tracked_bespoke_vo = 0usize;
        let mut total_replies = 0usize;
        for (name, dlg) in dlgs {
            for (ei, e) in dlg.entries.iter().enumerate() {
                total_voiced_entries += 1;
                let vo = res_text(&e.sound);
                assert!(
                    !vo.is_empty()
                        && vo.len() <= 16
                        && vo.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                    "{name} E{ei}: invalid frozen VO resref `{vo}`"
                );
                assert_eq!(e.no_vo, 0, "{name} E{ei}: frozen voiced entry must have no_vo=0");
                assert_eq!(e.sound_exists, 1, "{name} E{ei}: frozen voiced entry must have sound_exists=1");
                assert_eq!(e.wait_flags, 2, "{name} E{ei}: frozen voiced entry must have wait_flags=2");
                if vo.starts_with("pr_pb_vo_") {
                    tracked_bespoke_vo += 1;
                    assert!(
                        override_dir.join(format!("{vo}.wav")).is_file()
                            && override_dir.join(format!("{vo}.lip")).is_file(),
                        "{name} E{ei}: tracked bespoke VO missing in pack/override: {vo}"
                    );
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
        assert_eq!(total_voiced_entries, 41);
        assert_eq!(tracked_bespoke_vo, 8);
        assert_eq!(total_replies, 40);
    }
}
