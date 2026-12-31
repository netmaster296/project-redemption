//! Project Redemption -- G0-T0 Shadow Network Command Console (`003ebo`, `pr_goto_net`)
//! and Force Sight "Resonance of Events" Active Cascade Engine (`tsl-sim`).
//!
//! Connects early Peragus/Telos choices to midgame planetary mutations and the Phase 6 Telos
//! Palindrome convergence without modifying any retail files or touching `echo_map.rs`:
//!
//! 1. **G0-T0 Shadow Network Command Console (`003ebo`, `pr_goto_net`):**
//!    - Strictly locked until G0-T0 is recruited (`faction_bridge::is_goto_unlocked`),
//!      preserving vanilla `003ebo` early-game parity and never spoiling G0-T0's identity.
//!    - Exposes **6 covert cross-planet Shadow Directives (`PR_G0T0_DIR_MASK`)** steering all
//!      11 other canonical factions + `FactionId::GotoShadowNetwork` + `PR_CIT_PROSP` +
//!      `PR_REP_STAB` + `phase_d` Galactic Economy indices:
//!      1) Hutt Fuel Redirect
//!      2) Serocco Citadel Levy
//!      3) Czerka Board Leverage
//!      4) Exchange-to-TSF Intel Laundering
//!      5) Onderon Covert Supply
//!      6) Orbital Trade Hub Surge
//! 2. **Force Sight "Resonance of Events" Active Cascade Engine (`PR_RES_EXEC_A/B`):**
//!    - Consumes Force Sight whether awakened early via the `INT >= 16` Awakened Tank Golem
//!      (`PR_TEL_GOLEM_FSIGHT`) OR learned via Visas Marr / Kreia (`PR_FORCE_SIGHT` /
//!      `SPELL_FORCE_SIGHT`).
//!    - Aligns 1:1 with the 12 canonical `ResonanceId` bits (`PR_RESONANCE_A` bits `0..=7`,
//!      `PR_RESONANCE_B` bits `8..=11`) across the **5 Causal Fault Lines**:
//!      - Syndicate Fault Line
//!      - Ecological Precedent
//!      - Machine Echo
//!      - Displaced Tide
//!      - Iziz Resonance
//!    - Idempotently persists active cascade executions into `PR_RES_EXEC_A/B`, applies
//!      midgame encounter mutations, and exports pure-Rust [`resonance_map_flashpoints`] for
//!      zero-conflict `echo_map.rs` visualization wiring.
//!
//! All `GLOBALVARS.res` identifiers are compile-time verified `<= 21` ASCII bytes, all custom
//! ResRefs/tags/scripts are compile-time verified `<= 16` lowercase ASCII bytes, and all prose
//! is strictly pure ASCII.

use std::f32::consts::FRAC_PI_2;

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::vm::Value;
use tsl_world::object::ObjectId;

use crate::area::Thing;
use crate::barks::Said;
use crate::citadel_orbital::{GLOBAL_CIT_PROSP, pc_credits, adjust_pc_credits};
use crate::disturbances::{
    EchoPolarity, GLOBAL_DISTURB_106PER, GLOBAL_FORCE_SIGHT, PLANET_CITADEL, PLANET_DANTOOINE,
    PLANET_DXUN, PLANET_MALACHOR_V, PLANET_NAR_SHADDAA, PLANET_ONDERON, PLANET_PERAGUS,
    PLANET_TELOS, STATE_COMBAT_DEFEATED, award_undivided_alignment, exile_pc, has_force_sight,
};
use crate::faction_bridge::{
    self, COURT_PENDING, FactionId, FactionStanding, GLOBAL_GOTO_UNLOCKED,
    GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, GLOBAL_TEL_COURT_RULING,
    GOTO_ASCENDANT_MIN, TIER_FAVORED_MIN, TIER_HOSTILE_MAX, TIER_TRUSTED_MIN,
    UNLOCK_TIER_FAVORED_CONTENT, UNLOCK_TIER_TRUSTED_CONTENT,
};
use crate::phase_a::active_module_lower;
use crate::phase_d::{
    GLOBAL_ECON_EXCHANGE, GLOBAL_ECON_HUTT, GLOBAL_ECON_MANDO, GLOBAL_ECON_REPUBLIC,
    GLOBAL_REP_STABILITY,
};
use crate::script::Runner;
use crate::torment_philosophy::{exile_effective_intelligence, exile_effective_wisdom};

// =================================================================================================
// Persistent Global Variable Keys (Strictly <= 21 ASCII Bytes for GLOBALVARS.res)
// =================================================================================================

pub const MAX_GLOBAL_KEY_BYTES: usize = 21;
pub const MAX_RESREF_BYTES: usize = 16;

/// Bitmask (`u8`, bits `0..=5`) of executed G0-T0 Shadow Network covert directives.
pub const GLOBAL_GOTO_DIR_MASK: &str = "PR_G0T0_DIR_MASK";
/// Bitmask (`u8`, bits `0..=7`) of executed Force Sight Resonance cascades (aligned 1:1 with `PR_RESONANCE_A`).
pub const GLOBAL_RES_EXEC_A: &str = "PR_RES_EXEC_A";
/// Bitmask (`u8`, bits `0..=3`) of executed Force Sight Resonance cascades (aligned 1:1 with `PR_RESONANCE_B`).
pub const GLOBAL_RES_EXEC_B: &str = "PR_RES_EXEC_B";
/// Early Force Sight grant from the Telos Military Base Awakened Tank Golem (`INT >= 16`).
pub const GLOBAL_TEL_GOLEM_FSIGHT: &str = "PR_TEL_GOLEM_FSIGHT";
/// Shared Cycles & Echoes bitmask A (`bits 0..=7`); bit 7 (`0x80`) = Macro-Echo Synthesis.
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
/// Shared Cycles & Echoes bitmask B (`bits 0..=5`); bit 5 (`0x20`) = Clangorous Rapture perceived.
pub const GLOBAL_CYCLE_MASK_B: &str = "PR_CYCLE_MASK_B";

/// `PR_CYCLE_MASK_A` bit 7 (`0x80`): Macro-Echo Synthesis at `pr_goto_net` (`WIS 16` or `INT 16` + Force Sight).
pub const CYCLE_A_MACRO_ECHO: u8 = 1 << 7;
/// `PR_CYCLE_MASK_B` bit 5 (`0x20`): Clangorous Rapture beyond the Rim (`WIS 16` + `INT 16` + Force Sight).
pub const CYCLE_B_CLANGOROUS_RAPTURE: u8 = 1 << 5;

pub const ALL_RESONANCE_GLOBAL_KEYS: [&str; 14] = [
    GLOBAL_GOTO_DIR_MASK,
    GLOBAL_RES_EXEC_A,
    GLOBAL_RES_EXEC_B,
    GLOBAL_TEL_GOLEM_FSIGHT,
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_CYCLE_MASK_B,
    GLOBAL_RESONANCE_A,
    GLOBAL_RESONANCE_B,
    GLOBAL_FORCE_SIGHT,
    GLOBAL_GOTO_UNLOCKED,
    GLOBAL_CIT_PROSP,
    GLOBAL_REP_STABILITY,
    GLOBAL_ECON_REPUBLIC,
    GLOBAL_ECON_EXCHANGE,
];

// =================================================================================================
// Custom ResRefs, Placeable Tags & Dialogue Scripts (Strictly <= 16 Lowercase ASCII Bytes)
// =================================================================================================

/// Placeable tag & dialogue ResRef for the G0-T0 Shadow Network Command Console on `003ebo`.
pub const TAG_GOTO_CONSOLE: &str = "pr_goto_net";
pub const DLG_GOTO_CONSOLE: &str = "pr_goto_net";
/// Placeable `OnUsed` object script opening the G0-T0 Shadow Network Command Console.
pub const S_OBJ_GOTO_NET: &str = "pr_g0n_use";

const S_DIR_AVAIL_0: &str = "pr_g0n_c0";
const S_DIR_AVAIL_1: &str = "pr_g0n_c1";
const S_DIR_AVAIL_2: &str = "pr_g0n_c2";
const S_DIR_AVAIL_3: &str = "pr_g0n_c3";
const S_DIR_AVAIL_4: &str = "pr_g0n_c4";
const S_DIR_AVAIL_5: &str = "pr_g0n_c5";

const S_DIR_EXEC_0: &str = "pr_g0n_d0";
const S_DIR_EXEC_1: &str = "pr_g0n_d1";
const S_DIR_EXEC_2: &str = "pr_g0n_d2";
const S_DIR_EXEC_3: &str = "pr_g0n_d3";
const S_DIR_EXEC_4: &str = "pr_g0n_d4";
const S_DIR_EXEC_5: &str = "pr_g0n_d5";

const S_CHK_FS_ON: &str = "pr_g0n_fs";
const S_CHK_FS_OFF: &str = "pr_g0n_nofs";
const S_CHK_ASCEND: &str = "pr_g0n_asc";
const S_ACT_SYNC_RES: &str = "pr_g0n_sync";
const S_CHK_MAC_WIS: &str = "pr_g0n_mw";
const S_CHK_MAC_INT: &str = "pr_g0n_mi";
const S_CHK_RAPTURE: &str = "pr_g0n_rap";
const S_ACT_MAC_WIS: &str = "pr_g0n_amw";
const S_ACT_MAC_INT: &str = "pr_g0n_ami";
const S_ACT_RAPTURE: &str = "pr_g0n_arap";

pub const ALL_RESONANCE_RESREFS: [&str; 25] = [
    TAG_GOTO_CONSOLE,
    DLG_GOTO_CONSOLE,
    S_OBJ_GOTO_NET,
    S_DIR_AVAIL_0,
    S_DIR_AVAIL_1,
    S_DIR_AVAIL_2,
    S_DIR_AVAIL_3,
    S_DIR_AVAIL_4,
    S_DIR_AVAIL_5,
    S_DIR_EXEC_0,
    S_DIR_EXEC_1,
    S_DIR_EXEC_2,
    S_DIR_EXEC_3,
    S_DIR_EXEC_4,
    S_DIR_EXEC_5,
    S_CHK_FS_ON,
    S_CHK_FS_OFF,
    S_CHK_ASCEND,
    S_ACT_SYNC_RES,
    S_CHK_MAC_WIS,
    S_CHK_MAC_INT,
    S_CHK_RAPTURE,
    S_ACT_MAC_WIS,
    S_ACT_MAC_INT,
    S_ACT_RAPTURE,
];

// Compile-time invariants: globals <= 21 ASCII bytes; ResRefs/tags/scripts <= 16 lowercase ASCII.
const _: () = {
    let mut i = 0;
    while i < ALL_RESONANCE_GLOBAL_KEYS.len() {
        let b = ALL_RESONANCE_GLOBAL_KEYS[i].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_GLOBAL_KEY_BYTES);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j] >= 0x20 && b[j] <= 0x7E);
            j += 1;
        }
        i += 1;
    }

    let mut r = 0;
    while r < ALL_RESONANCE_RESREFS.len() {
        let b = ALL_RESONANCE_RESREFS[r].as_bytes();
        assert!(!b.is_empty() && b.len() <= MAX_RESREF_BYTES);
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

/// Verified walkable position in the Ebon Hawk (`003ebo`) starboard alcove beside G0-T0's station
/// (`Z = 1.8000`, clear of main-hold corridors, workbench, cockpit, and companion spawn anchors).
pub const EBO_GOTO_CONSOLE_POS: [f32; 3] = [44.80, 46.20, 1.8000];
/// KOTOR II dark computer console placeable appearance (`PLC_CompPnl_b` = `347`).
const PLC_APP_COMP_DARK: u32 = 347;

// =================================================================================================
// 1. Force Sight Unified Perception (Early Tank Golem INT >= 16 OR Visas/Kreia)
// =================================================================================================

/// How the Exile acquired Force Sight perception.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceSightOrigin {
    None,
    /// Awakened early during the Telos Military Sublevel Awakened Tank Golem encounter (`INT >= 16`).
    EarlyTankGolem,
    /// Learned through Visas Marr or Kreia (`PR_FORCE_SIGHT` / `SPELL_FORCE_SIGHT = 176`).
    VisasOrKreia,
    /// Both early awakening and formal Force Sight mastery recorded.
    Both,
}

/// Returns how the Exile awakened Force Sight.
pub fn force_sight_origin(runner: &Runner) -> ForceSightOrigin {
    let early = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_GOLEM_FSIGHT) != 0;
    let standard = has_force_sight(runner);
    match (early, standard) {
        (false, false) => ForceSightOrigin::None,
        (true, false) => ForceSightOrigin::EarlyTankGolem,
        (false, true) => ForceSightOrigin::VisasOrKreia,
        (true, true) => ForceSightOrigin::Both,
    }
}

/// Returns `true` whenever Force Sight is active -- works seamlessly whether awakened early
/// via the `INT >= 16` Tank Golem path (`PR_TEL_GOLEM_FSIGHT`) OR learned via Visas/Kreia!
pub fn has_active_force_sight(runner: &Runner) -> bool {
    force_sight_origin(runner) != ForceSightOrigin::None
}

// =================================================================================================
// 2. G0-T0 Shadow Network -- 6 Covert Cross-Planet Directives (`PR_G0T0_DIR_MASK`)
// =================================================================================================

/// Six covert cross-planetary operational directives executed from G0-T0's Shadow Network
/// Command Console (`pr_goto_net`) aboard the Ebon Hawk once G0-T0 joins the party.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ShadowDirective {
    /// Reroute Vogga's Nar Shaddaa fuel barges into Citadel Station reserve reactors.
    HuttFuelRedirect = 0,
    /// Covertly launder transit papers to deploy Refugees & Serocco veterans to Citadel Station.
    SeroccoCitadelLevy = 1,
    /// Apply falsified Core-World audit pressure to steer Czerka logistics toward Restoration.
    CzerkaBoardLeverage = 2,
    /// Launder selective Exchange shipping intelligence into TSF orbital dispatch channels.
    ExchangeTsfIntelLaundering = 3,
    /// Run unserialized ordnance and medical tenders through Dxun orbital blind spots into Onderon.
    OnderonCovertSupply = 4,
    /// Synchronize Republic customs, Hutt tankers, and Exchange escrow at Citadel Module 074.
    OrbitalTradeHubSurge = 5,
}

impl ShadowDirective {
    pub const ALL: [Self; 6] = [
        Self::HuttFuelRedirect,
        Self::SeroccoCitadelLevy,
        Self::CzerkaBoardLeverage,
        Self::ExchangeTsfIntelLaundering,
        Self::OnderonCovertSupply,
        Self::OrbitalTradeHubSurge,
    ];

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    pub const fn spec(self) -> &'static ShadowDirectiveSpec {
        &SHADOW_DIRECTIVES[self as usize]
    }
}

/// Static specification of a G0-T0 Shadow Network covert directive.
#[derive(Clone, Copy, Debug)]
pub struct ShadowDirectiveSpec {
    pub id: ShadowDirective,
    pub code: &'static str,
    pub title: &'static str,
    pub credit_cost: u32,
    pub prosperity_delta: u8,
    pub rep_stability_delta: u8,
    pub goto_rep_delta: i8,
    pub briefing: &'static str,
    pub execution_report: &'static str,
}

pub const SHADOW_DIRECTIVES: [ShadowDirectiveSpec; 6] = [
    ShadowDirectiveSpec {
        id: ShadowDirective::HuttFuelRedirect,
        code: "DIR-01",
        title: "Hutt Fuel Redirect",
        credit_cost: 400,
        prosperity_delta: 8,
        rep_stability_delta: 5,
        goto_rep_delta: 6,
        briefing: "Vogga's fuel tankers idle in Nar Shaddaa customs queues while Citadel Station's orbital reactors ration reserves. For a modest brokerage fee, my shell accounts will clear his shipping tariffs straight into Telos orbit.",
        execution_report: "Done. Three Hutt bulk tankers now carry forged Republic priority transponders bound for Citadel Station. The Hutts profit, TSF reserves stabilize, and the Exchange loses a tollbooth it did not deserve.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::SeroccoCitadelLevy,
        code: "DIR-02",
        title: "Serocco Citadel Levy",
        credit_cost: 450,
        prosperity_delta: 4,
        rep_stability_delta: 4,
        goto_rep_delta: 6,
        briefing: "Displaced refugees and unemployed Serocco veterans rot on Nar Shaddaa while Citadel Station remains chronically undermanned. Clean transit identities will move experienced fighters onto Telos without alerting the Exchange.",
        execution_report: "Manifests rewritten and cleared. Refugee families and veteran Serocco squads have been quietly reassigned to Citadel auxiliary defense charters. Idealism is inefficient; survival incentives are reliable.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::CzerkaBoardLeverage,
        code: "DIR-03",
        title: "Czerka Board Leverage",
        credit_cost: 500,
        prosperity_delta: 6,
        rep_stability_delta: 5,
        goto_rep_delta: 6,
        briefing: "Czerka's Telos executives fear Coruscant contract audits far more than blasters. A selective leak paired with a quiet Republic freight waiver will compel their bulk haulers to carry restoration machinery on schedule.",
        execution_report: "Audit pressure delivered to Czerka's regional factors. Corporate compliance jumped forty percent overnight, and Republic procurement accounts just recovered half a quarter's lost tonnage.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::ExchangeTsfIntelLaundering,
        code: "DIR-04",
        title: "Exchange-to-TSF Intel Laundering",
        credit_cost: 450,
        prosperity_delta: 6,
        rep_stability_delta: 4,
        goto_rep_delta: 7,
        briefing: "Unchecked violence between the Exchange and Telos Security wastes ships the Republic may soon need. By feeding sanitized smuggler schedules to TSF while steering obedient syndicates clear of patrols, both sides prosper under controlled equilibrium.",
        execution_report: "Both ledgers balanced. TSF intercepts look sharp for Citadel Council review, Exchange bosses preserve their profitable lanes, and orbital piracy along the Telos spine has dropped to acceptable margins.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::OnderonCovertSupply,
        code: "DIR-05",
        title: "Onderon Covert Supply",
        credit_cost: 550,
        prosperity_delta: 3,
        rep_stability_delta: 5,
        goto_rep_delta: 7,
        briefing: "Onderon's civil deadlock threatens Republic sector cohesion and leaves Clan Ordo scavenging on Dxun. Routing unflagged medical and ordnance tenders through Dxun's magnetic blind spots secures leverage over both Iziz and the clans.",
        execution_report: "Supply corridor active across the Japrael system. Clan Ordo received its cut of surplus munitions in exchange for escort cover, and Iziz fleet commanders now owe their readiness to my blind drops.",
    },
    ShadowDirectiveSpec {
        id: ShadowDirective::OrbitalTradeHubSurge,
        code: "DIR-06",
        title: "Orbital Trade Hub Surge",
        credit_cost: 650,
        prosperity_delta: 14,
        rep_stability_delta: 7,
        goto_rep_delta: 8,
        briefing: "Citadel Station's Outer Trade Concourse can anchor the entire Outer Rim hyperlane if Republic customs rebates, Hutt fuel escrows, and Exchange shipping underwriters clear through one ledger. Authorize the capital injection.",
        execution_report: "Clearinghouse live. Commercial freight volume around Citadel Station is surging past pre-war projections. If the Sith strike Telos, they will no longer find a starving outpost -- they will hit a fortified hub.",
    },
];

/// Error returned when a G0-T0 Shadow Directive cannot execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectiveError {
    /// G0-T0 has not been recruited yet (`is_goto_unlocked == false`).
    GotoLocked,
    /// Directive was already executed in this campaign (`PR_G0T0_DIR_MASK`).
    AlreadyExecuted,
    /// Party lacks the operational credit fee required to execute the directive.
    InsufficientCredits { required: u32, available: u32 },
}

/// Summary returned upon successfully executing a G0-T0 Shadow Network directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectiveOutcome {
    pub directive: ShadowDirective,
    pub credits_spent: u32,
    pub new_prosperity: u8,
    pub new_rep_stability: u8,
    pub new_goto_score: i8,
    pub newly_activated_resonances: Vec<ResonanceId>,
}

/// Returns `true` if `directive` has already been executed (`PR_G0T0_DIR_MASK`).
pub fn is_directive_executed(runner: &Runner, directive: ShadowDirective) -> bool {
    (faction_bridge::read_raw_u8(runner, GLOBAL_GOTO_DIR_MASK) & directive.bit()) != 0
}

/// Returns how many of the 6 G0-T0 Shadow Network directives have been executed (`0..=6`).
pub fn executed_directives_count(runner: &Runner) -> u32 {
    (faction_bridge::read_raw_u8(runner, GLOBAL_GOTO_DIR_MASK) & 0x3F).count_ones()
}

/// Returns the effective credit cost of `directive` (discounted to `0` for `HuttFuelRedirect`
/// once Hutt standing is already `>= 15` or Vogga's fuel contract `200TEL_Fuel >= 4` is secured).
pub fn directive_effective_cost(runner: &Runner, directive: ShadowDirective) -> u32 {
    let base = directive.spec().credit_cost;
    if directive == ShadowDirective::HuttFuelRedirect
        && (faction_bridge::get_rep(runner, FactionId::Hutts) >= 15
            || faction_bridge::read_global_any(runner, "200TEL_Fuel") >= 4)
    {
        return 0;
    }
    base
}

/// Executes one of the 6 covert cross-planet G0-T0 Shadow Network directives idempotently.
/// Steers faction standings via `faction_bridge`, updates `PR_CIT_PROSP`, `PR_REP_STAB`,
/// and `phase_d` economy indices, and immediately re-evaluates Force Sight resonances!
pub fn execute_shadow_directive(
    runner: &mut Runner,
    directive: ShadowDirective,
) -> Result<DirectiveOutcome, DirectiveError> {
    ensure_globals(runner);
    if !faction_bridge::is_goto_unlocked(runner) {
        return Err(DirectiveError::GotoLocked);
    }
    if is_directive_executed(runner, directive) {
        return Err(DirectiveError::AlreadyExecuted);
    }
    let cost = directive_effective_cost(runner, directive);
    let gold = pc_credits(runner);
    if gold < cost {
        return Err(DirectiveError::InsufficientCredits {
            required: cost,
            available: gold,
        });
    }
    if cost > 0 {
        let _ = adjust_pc_credits(runner, -(cost as i32));
    }

    let mask = faction_bridge::read_raw_u8(runner, GLOBAL_GOTO_DIR_MASK) | directive.bit();
    faction_bridge::write_raw_u8(runner, GLOBAL_GOTO_DIR_MASK, mask);

    let spec = directive.spec();
    match directive {
        ShadowDirective::HuttFuelRedirect => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Hutts, 8, "G0-T0: Hutt Fuel Redirect");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Tsf, 6, "G0-T0: Citadel Fuel Reserves");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Ithorians, 5, "G0-T0: Shield Grid Power");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 5, "G0-T0: Telos Fuel Security");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, -4, "G0-T0: Bypassed Toll Syndicate");
            bump_u8_clamped(runner, GLOBAL_ECON_HUTT, 5, 100);
        }
        ShadowDirective::SeroccoCitadelLevy => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Serroco, 10, "G0-T0: Serocco Citadel Levy");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::NarShaddaaRefugees, 8, "G0-T0: Covert Refugee Transit");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Tsf, 5, "G0-T0: Auxiliary Militia Charter");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, -5, "G0-T0: Emptied Refugee Slums");
        }
        ShadowDirective::CzerkaBoardLeverage => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Czerka, 9, "G0-T0: Procurement Waiver");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Ithorians, 4, "G0-T0: Forced Restoration Freight");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 6, "G0-T0: Audit Compliance");
            bump_u8_clamped(runner, GLOBAL_ECON_REPUBLIC, 4, 100);
        }
        ShadowDirective::ExchangeTsfIntelLaundering => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Tsf, 9, "G0-T0: Laundered Patrol Intel");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, 7, "G0-T0: Protected Lane Routing");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 4, "G0-T0: Pacified Telos Spine");
            bump_u8_clamped(runner, GLOBAL_ECON_EXCHANGE, 4, 100);
        }
        ShadowDirective::OnderonCovertSupply => {
            let roy = faction_bridge::get_rep(runner, FactionId::OnderonRoyalists);
            let sep = faction_bridge::get_rep(runner, FactionId::OnderonSeparatists);
            if sep > roy + 8 {
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonSeparatists, 9, "G0-T0: Blind-Drop Munitions");
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, -4, "G0-T0: Bypassed Royalist Customs");
            } else {
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonRoyalists, 9, "G0-T0: Iziz Medical & Fleet Supply");
                let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::OnderonSeparatists, -4, "G0-T0: Starved Insurgent Lanes");
            }
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Mandalorians, 8, "G0-T0: Dxun Salvage Escort Pact");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 5, "G0-T0: Japrael Sector Cohesion");
            bump_u8_clamped(runner, GLOBAL_ECON_MANDO, 5, 100);
        }
        ShadowDirective::OrbitalTradeHubSurge => {
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Republic, 8, "G0-T0: Citadel Clearinghouse");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Hutts, 6, "G0-T0: Outer Rim Bulk Tariffs");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Exchange, 5, "G0-T0: Underwritten Escrow");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Czerka, 5, "G0-T0: Bonded Freight Boom");
            let _ = faction_bridge::adjust_rep_with_notice(runner, FactionId::Ithorians, 5, "G0-T0: Restoration Revenue Share");
            bump_u8_clamped(runner, GLOBAL_ECON_REPUBLIC, 6, 100);
        }
    }

    let goto_delta = faction_bridge::adjust_rep_with_notice(
        runner,
        FactionId::GotoShadowNetwork,
        spec.goto_rep_delta,
        spec.title,
    );
    let new_prosperity = bump_u8_clamped(runner, GLOBAL_CIT_PROSP, spec.prosperity_delta, 100);
    let new_rep_stability =
        bump_u8_clamped(runner, GLOBAL_REP_STABILITY, spec.rep_stability_delta, 100);

    runner.server.barks.said.push(Said::Log {
        line: format!(
            "G0-T0 Shadow Network: {} executed (Citadel Prosperity {}%, Republic Stability {}%).",
            spec.title, new_prosperity, new_rep_stability
        )
        .into_bytes(),
    });

    let newly_activated_resonances = evaluate_and_execute_cascades(runner);

    Ok(DirectiveOutcome {
        directive,
        credits_spent: cost,
        new_prosperity,
        new_rep_stability,
        new_goto_score: goto_delta.new_score,
        newly_activated_resonances,
    })
}

// =================================================================================================
// 3. Force Sight "Resonance of Events" Active Cascade Engine (1:1 with PR_RESONANCE_A/B!)
// =================================================================================================

/// The five causal fault lines along which early Peragus/Telos choices echo into midgame worlds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CausalFaultLine {
    /// Early Exchange favors vs blood feud echoing through Nar Shaddaa & Citadel smuggling lanes.
    SyndicateFaultLine,
    /// Telos Restoration vs Czerka strip-mining, Land Court verdict, and Hutt fuel sustainability.
    EcologicalPrecedent,
    /// Peragus droids, Telos Awakened Tank Golem, G0-T0's shadow grid, and Ravager sabotage.
    MachineEcho,
    /// War refugees, Serocco Mandalorian-War veterans, and Hutt blockade runners converging on Telos.
    DisplacedTide,
    /// Onderon Diplomatic Charter (`PR_OND_DIP_END`) and TSF arms-smuggling intercepts into Iziz.
    IzizResonance,
}

impl CausalFaultLine {
    pub const ALL: [Self; 5] = [
        Self::SyndicateFaultLine,
        Self::EcologicalPrecedent,
        Self::MachineEcho,
        Self::DisplacedTide,
        Self::IzizResonance,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SyndicateFaultLine => "Syndicate Fault Line",
            Self::EcologicalPrecedent => "Ecological Precedent",
            Self::MachineEcho => "Machine Echo",
            Self::DisplacedTide => "Displaced Tide",
            Self::IzizResonance => "Iziz Resonance",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::SyndicateFaultLine => "Criminal favors and blood feuds struck on Citadel Station travel faster than Republic couriers along the Hutt hyperlanes.",
            Self::EcologicalPrecedent => "Whether Telos heals or is stripped bare sets the template for every restoration fuel line and orbital defense grid in the Outer Rim.",
            Self::MachineEcho => "From Peragus mining droids to the Telos sublevel war-machine and G0-T0's covert relays, silent automata carry the war's sharpest echoes.",
            Self::DisplacedTide => "Survivors pushed out of the Mandalorian Wars gather in Nar Shaddaa's pits; given transit and purpose, they return as Citadel's bulwark.",
            Self::IzizResonance => "Customs charters and TSF smuggling logs signed over Telos determine which warships hold the line when Onderon burns.",
        }
    }
}

/// Exact 1:1 mirror of `7b4daae5`'s 12 `ResonanceId` nodes (`PR_RESONANCE_A` bits `0..=7`,
/// `PR_RESONANCE_B` bits `8..=11`) and `PR_RES_EXEC_A/B`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum ResonanceId {
    TelosExchangeConduit = 0,
    ExchangeBloodFeud = 1,
    TsfIntelCorridor = 2,
    LandCourtShockwave = 3,
    VoggaFuelLifeline = 4,
    RefugeeSerrocoAccord = 5,
    ShadowExchangeLeverage = 6,
    HuttCartelBlockadeBreakers = 7,
    OnderonFleetAlignment = 8,
    MandalorianVanguardPact = 9,
    RepublicKhoondaBastion = 10,
    ShadowHandOverTelos = 11,
}

impl ResonanceId {
    pub const ALL: [Self; 12] = [
        Self::TelosExchangeConduit,
        Self::ExchangeBloodFeud,
        Self::TsfIntelCorridor,
        Self::LandCourtShockwave,
        Self::VoggaFuelLifeline,
        Self::RefugeeSerrocoAccord,
        Self::ShadowExchangeLeverage,
        Self::HuttCartelBlockadeBreakers,
        Self::OnderonFleetAlignment,
        Self::MandalorianVanguardPact,
        Self::RepublicKhoondaBastion,
        Self::ShadowHandOverTelos,
    ];

    #[inline]
    pub const fn bit_index(self) -> u8 {
        self as u8
    }

    pub const fn def(self) -> &'static ResonanceCascadeDef {
        &RESONANCE_CASCADES[self as usize]
    }
}

/// Activation state of a Force Sight Resonance Cascade node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResonanceStatus {
    /// Early seed conditions are not yet met.
    Dormant,
    /// Seed met and Force Sight perceives the echo, but a gate (e.g. G0-T0 or cascade depth) remains pending.
    Sensed,
    /// Fully active: persisted in `PR_RESONANCE_A/B` and executed in `PR_RES_EXEC_A/B`.
    Active,
}

/// Static specification of one Force Sight Resonance Cascade node and its midgame encounter mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResonanceCascadeDef {
    pub id: ResonanceId,
    pub code: &'static str,
    pub title: &'static str,
    pub fault_line: CausalFaultLine,
    /// Galaxy Map origin planet (`tsl_sim::disturbances::PLANET_*`).
    pub origin_planet: i32,
    /// Galaxy Map target planet where the echo strikes (`tsl_sim::disturbances::PLANET_*`).
    pub target_planet: i32,
    /// Retail midgame module ResRef prefix mutated by this active cascade (e.g. `"301nar"`).
    pub target_module_hint: &'static str,
    pub requires_goto_network: bool,
    pub min_goto_score: i8,
    pub requires_court_ruling: bool,
    pub min_other_active: usize,
    pub polarity: EchoPolarity,
    /// Diegetic Force Sight perception text when sensed (before final gate unlocks).
    pub sense_vision: &'static str,
    /// Diegetic description of the unlocked midgame encounter mutation once active.
    pub mutation_effect: &'static str,
}

pub const RESONANCE_CASCADES: [ResonanceCascadeDef; 12] = [
    ResonanceCascadeDef {
        id: ResonanceId::TelosExchangeConduit,
        code: "RES_EXCH_CONDUIT",
        title: "Telos-Nar Shaddaa Exchange Conduit",
        fault_line: CausalFaultLine::SyndicateFaultLine,
        origin_planet: PLANET_CITADEL,
        target_planet: PLANET_NAR_SHADDAA,
        target_module_hint: "301nar",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "A pale amber thread hums from Citadel Station toward Nar Shaddaa's landing docks; someone in the syndicate remembers your signature.",
        mutation_effect: "Unlocks the Exchange Back-Channel Handler on Nar Shaddaa with early Visquis intelligence and yacht transponder telemetry.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::ExchangeBloodFeud,
        code: "RES_EXCH_FEUD",
        title: "Exchange Blood Feud Echo",
        fault_line: CausalFaultLine::SyndicateFaultLine,
        origin_planet: PLANET_CITADEL,
        target_planet: PLANET_NAR_SHADDAA,
        target_module_hint: "301nar",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::CorruptedDark,
        sense_vision: "A jagged crimson echo leaps ahead of your hull toward Hutt Space -- the Exchange is already buying killers at the docks.",
        mutation_effect: "Arms Exchange Retaliation Hunters on Nar Shaddaa while revealing counter-ambush vantage points to Force Sight.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::TsfIntelCorridor,
        code: "RES_TSF_INTEL",
        title: "Lieutenant Grenn's Fleet Ledger",
        fault_line: CausalFaultLine::IzizResonance,
        origin_planet: PLANET_CITADEL,
        target_planet: PLANET_ONDERON,
        target_module_hint: "502ond",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "TSF customs intercepts from Citadel Station align with encrypted cargo tags moving into Onderon's orbital blockade.",
        mutation_effect: "Unlocks Grenn's arms-smuggling dossier on Onderon tying Czerka/Vaklu shipments and upgrades Citadel orbital defense telemetry.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::LandCourtShockwave,
        code: "RES_COURT_WAVE",
        title: "Telos Land Court Shockwave",
        fault_line: CausalFaultLine::EcologicalPrecedent,
        origin_planet: PLANET_TELOS,
        target_planet: PLANET_CITADEL,
        target_module_hint: "201tel",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: true,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "The verdict handed down on Telos is already redrawing orbital power conduits across Citadel Station's outer ring.",
        mutation_effect: "Locks in Telos's planetary defense grid (Ithorian Shield Pylons, Czerka Turret Array, or Republic Dual Grid) and lifts orbital prosperity.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::VoggaFuelLifeline,
        code: "RES_FUEL_LINE",
        title: "Hutt-Citadel Fuel Lifeline",
        fault_line: CausalFaultLine::EcologicalPrecedent,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "303nar",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Steady emerald currents pulse between Vogga's fuel docks and Telos's orbital reactors -- survival purchased in tibanna and credits.",
        mutation_effect: "Stabilizes Citadel Station reserve reactors for sustained combat burn and opens preferred Hutt fuel brokerage on Nar Shaddaa.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::RefugeeSerrocoAccord,
        code: "RES_REF_LEVY",
        title: "Shadow Relocation & Veteran Levy",
        fault_line: CausalFaultLine::DisplacedTide,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "302nar",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "War survivors in Nar Shaddaa's refugee quad resonate with Citadel's empty barracks; G0-T0's covert manifests can move them unseen.",
        mutation_effect: "G0-T0 launders transit papers in the Refugee Sector, mustering hardened Serocco veterans and militia volunteers for Telos.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::ShadowExchangeLeverage,
        code: "RES_GOTO_EXCH",
        title: "Syndicate Shadow Requisition",
        fault_line: CausalFaultLine::SyndicateFaultLine,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "303nar",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Exchange ordnance caches sit idle across Hutt Space; once G0-T0 holds the leash, syndicate warheads can point toward Sith hulls.",
        mutation_effect: "Redirects Exchange proton mines and privateer interceptors to Citadel Station's outer perimeter lanes.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::HuttCartelBlockadeBreakers,
        code: "RES_HUTT_FLAK",
        title: "Cartel Blockade Breakers",
        fault_line: CausalFaultLine::DisplacedTide,
        origin_planet: PLANET_NAR_SHADDAA,
        target_planet: PLANET_CITADEL,
        target_module_hint: "303nar",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Heavy Hutt bulk freighters trace armed arcs along the Perlemian rim; G0-T0's brokerage can turn cartel greed into a flak screen.",
        mutation_effect: "Contracts armed Hutt cartel blockade runners to deliver emergency flak cover and reactor replenishment above Telos.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::OnderonFleetAlignment,
        code: "RES_OND_FLEET",
        title: "Iziz Sector Naval Echo",
        fault_line: CausalFaultLine::IzizResonance,
        origin_planet: PLANET_ONDERON,
        target_planet: PLANET_CITADEL,
        target_module_hint: "502ond",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Onderon's civil war reverberates across Admiral Onasi's jump charts; G0-T0's encrypted relays can pull Iziz cruisers into position.",
        mutation_effect: "Aligns Queen Talia's Royalist frigates -- or Vaklu privateers bent by G0-T0 leverage -- onto the Telos hyperspace approach.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::MandalorianVanguardPact,
        code: "RES_MAND_PACT",
        title: "Clan Ordo Vanguard Pact",
        fault_line: CausalFaultLine::MachineEcho,
        origin_planet: PLANET_DXUN,
        target_planet: PLANET_CITADEL,
        target_module_hint: "401dxn",
        requires_goto_network: false,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Iron war-oaths beneath Dxun's canopy vibrate against Malachor's shadow; Clan Ordo's drop-pods await one rallying signal.",
        mutation_effect: "Reinforces Mandalore's boarding wing on Dxun with veteran breacher teams and Basilisk war-droid fire support.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::RepublicKhoondaBastion,
        code: "RES_REP_BAST",
        title: "Outer Rim Defense Signal",
        fault_line: CausalFaultLine::MachineEcho,
        origin_planet: PLANET_DANTOOINE,
        target_planet: PLANET_CITADEL,
        target_module_hint: "601dan",
        requires_goto_network: true,
        min_goto_score: 0,
        requires_court_ruling: false,
        min_other_active: 0,
        polarity: EchoPolarity::HarmonizedLight,
        sense_vision: "Khoonda's survival sends a clean Republic beacon across the Rim; G0-T0's HoloNet relays can halve Admiral Onasi's response delay.",
        mutation_effect: "Synchronizes Khoonda militia relays with Republic Hammerhead squadrons, shortening fleet response time over Telos.",
    },
    ResonanceCascadeDef {
        id: ResonanceId::ShadowHandOverTelos,
        code: "RES_PALINDROME",
        title: "Shadow Hand Over Telos (The Palindrome)",
        fault_line: CausalFaultLine::MachineEcho,
        origin_planet: PLANET_PERAGUS,
        target_planet: PLANET_TELOS,
        target_module_hint: "851nih",
        requires_goto_network: true,
        min_goto_score: GOTO_ASCENDANT_MIN,
        requires_court_ruling: false,
        min_other_active: 3,
        polarity: EchoPolarity::UndividedAmethyst,
        sense_vision: "Every thread from Peragus, Telos, and the Outer Rim knots into a single cold geometry; reach Ascendant G0-T0 leverage (+35) with three active cascades to pull the master switch.",
        mutation_effect: "Primes G0-T0's hidden fuel-line transponders across the Ravager approach vector, sabotaging Nihilus's dorsal batteries before boarding.",
    },
];

/// Evaluated live status of one Force Sight Resonance Cascade node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CascadeEvaluation {
    pub def: &'static ResonanceCascadeDef,
    pub status: ResonanceStatus,
    pub seed_met: bool,
    pub blocked_by_force_sight: bool,
    pub blocked_by_goto: bool,
    pub executed_in_sim: bool,
}

/// Active midgame encounter mutation record queryable by planetary modules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncounterMutation {
    pub resonance: ResonanceId,
    pub fault_line: CausalFaultLine,
    pub module_hint: &'static str,
    pub title: &'static str,
    pub effect: &'static str,
}

/// Pure-Rust Galaxy Map flashpoint descriptor exported for zero-conflict `echo_map.rs` wiring.
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceMapFlashpoint {
    /// Target planet ID matching `tsl_sim::disturbances::PLANET_*`.
    pub planet: i32,
    /// Origin planet ID matching `tsl_sim::disturbances::PLANET_*`.
    pub origin_planet: i32,
    pub resonance: ResonanceId,
    pub fault_line: CausalFaultLine,
    pub status: ResonanceStatus,
    pub polarity: EchoPolarity,
    /// Visual pulse weight (`0.0..=1.0`) for `EchoMapOverlay` rendering.
    pub intensity: f32,
    pub requires_goto: bool,
    pub label: &'static str,
    pub detail: &'static str,
}

/// Ensures all Resonance Cascade and G0-T0 Directive globals exist in `GLOBALVARS.res`.
pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    crate::citadel_orbital::ensure_globals(runner);
    for key in ALL_RESONANCE_GLOBAL_KEYS {
        let cur = faction_bridge::read_raw_u8(runner, key);
        faction_bridge::write_raw_u8(runner, key, cur);
    }
}

fn read_resonance_bit(runner: &Runner, mask_a_key: &str, mask_b_key: &str, id: ResonanceId) -> bool {
    let bit = id.bit_index();
    if bit < 8 {
        (faction_bridge::read_raw_u8(runner, mask_a_key) & (1u8 << bit)) != 0
    } else {
        (faction_bridge::read_raw_u8(runner, mask_b_key) & (1u8 << (bit - 8))) != 0
    }
}

fn set_resonance_bit(runner: &mut Runner, mask_a_key: &str, mask_b_key: &str, id: ResonanceId) -> bool {
    let bit = id.bit_index();
    if bit < 8 {
        let flag = 1u8 << bit;
        let cur = faction_bridge::read_raw_u8(runner, mask_a_key);
        if (cur & flag) != 0 {
            return false;
        }
        faction_bridge::write_raw_u8(runner, mask_a_key, cur | flag);
        true
    } else {
        let flag = 1u8 << (bit - 8);
        let cur = faction_bridge::read_raw_u8(runner, mask_b_key);
        if (cur & flag) != 0 {
            return false;
        }
        faction_bridge::write_raw_u8(runner, mask_b_key, cur | flag);
        true
    }
}

/// Returns `true` if `id` is recorded in `PR_RESONANCE_A/B`.
pub fn is_resonance_recorded(runner: &Runner, id: ResonanceId) -> bool {
    read_resonance_bit(runner, GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, id)
}

/// Returns `true` if `id` has executed its sim-side midgame encounter cascade (`PR_RES_EXEC_A/B`).
pub fn is_cascade_executed(runner: &Runner, id: ResonanceId) -> bool {
    read_resonance_bit(runner, GLOBAL_RES_EXEC_A, GLOBAL_RES_EXEC_B, id)
}

fn seed_conditions_met(runner: &Runner, id: ResonanceId) -> bool {
    let rep = |f: FactionId| faction_bridge::get_rep(runner, f);
    let court_ruling = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING);
    let fuel_secured = faction_bridge::read_global_any(runner, "200TEL_Fuel") >= 4
        || is_directive_executed(runner, ShadowDirective::HuttFuelRedirect);

    match id {
        ResonanceId::TelosExchangeConduit => rep(FactionId::Exchange) >= UNLOCK_TIER_FAVORED_CONTENT,
        ResonanceId::ExchangeBloodFeud => rep(FactionId::Exchange) <= TIER_HOSTILE_MAX,
        ResonanceId::TsfIntelCorridor => rep(FactionId::Tsf) >= TIER_TRUSTED_MIN,
        ResonanceId::LandCourtShockwave => court_ruling != COURT_PENDING,
        ResonanceId::VoggaFuelLifeline => {
            fuel_secured
                || (rep(FactionId::Hutts) >= TIER_FAVORED_MIN && rep(FactionId::Tsf) >= TIER_FAVORED_MIN)
        }
        ResonanceId::RefugeeSerrocoAccord => {
            rep(FactionId::NarShaddaaRefugees) >= UNLOCK_TIER_FAVORED_CONTENT
                || rep(FactionId::Serroco) >= UNLOCK_TIER_FAVORED_CONTENT
        }
        ResonanceId::ShadowExchangeLeverage => rep(FactionId::Exchange) >= UNLOCK_TIER_TRUSTED_CONTENT,
        ResonanceId::HuttCartelBlockadeBreakers => rep(FactionId::Hutts) >= 20,
        ResonanceId::OnderonFleetAlignment => {
            rep(FactionId::OnderonRoyalists) >= TIER_TRUSTED_MIN
                || rep(FactionId::OnderonSeparatists) >= TIER_TRUSTED_MIN
        }
        ResonanceId::MandalorianVanguardPact => rep(FactionId::Mandalorians) >= 20,
        ResonanceId::RepublicKhoondaBastion => rep(FactionId::Republic) >= UNLOCK_TIER_TRUSTED_CONTENT,
        ResonanceId::ShadowHandOverTelos => true,
    }
}

/// Evaluates all 12 Force Sight Resonance Cascades in two passes (foundational nodes first,
/// then master Palindrome cascade `ShadowHandOverTelos` using exact active count).
pub fn evaluate_cascades(runner: &Runner) -> Vec<CascadeEvaluation> {
    let fs_ok = has_active_force_sight(runner);
    let goto_open = faction_bridge::is_goto_unlocked(runner);
    let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);

    let mut out = Vec::with_capacity(RESONANCE_CASCADES.len());
    let mut foundational_active = 0usize;

    for def in &RESONANCE_CASCADES {
        if def.min_other_active > 0 {
            continue;
        }
        let eval = eval_one(runner, def, fs_ok, goto_open, goto_score, 0);
        if eval.status == ResonanceStatus::Active {
            foundational_active += 1;
        }
        out.push(eval);
    }

    for def in &RESONANCE_CASCADES {
        if def.min_other_active == 0 {
            continue;
        }
        out.push(eval_one(
            runner,
            def,
            fs_ok,
            goto_open,
            goto_score,
            foundational_active,
        ));
    }

    out.sort_by_key(|e| e.def.id);
    out
}

fn eval_one(
    runner: &Runner,
    def: &'static ResonanceCascadeDef,
    fs_ok: bool,
    goto_open: bool,
    goto_score: i8,
    other_active: usize,
) -> CascadeEvaluation {
    let base_seed = seed_conditions_met(runner, def.id);
    let seed_met = base_seed && (def.min_other_active == 0 || other_active >= 2);
    let cascade_ok = other_active >= def.min_other_active;
    let goto_ok = !def.requires_goto_network || (goto_open && goto_score >= def.min_goto_score);

    let active = base_seed && cascade_ok && fs_ok && goto_ok;
    let status = if active {
        ResonanceStatus::Active
    } else if seed_met && fs_ok {
        ResonanceStatus::Sensed
    } else {
        ResonanceStatus::Dormant
    };

    CascadeEvaluation {
        def,
        status,
        seed_met,
        blocked_by_force_sight: seed_met && !fs_ok,
        blocked_by_goto: seed_met && def.requires_goto_network && !goto_ok,
        executed_in_sim: is_cascade_executed(runner, def.id),
    }
}

/// Evaluates all 12 Force Sight Resonance Cascades, persists active bits into BOTH
/// `PR_RESONANCE_A/B` (1:1 cross-swarm parity) and `PR_RES_EXEC_A/B`, applies idempotent
/// cascade mutations/bonuses once per node, and returns the newly executed [`ResonanceId`]s.
pub fn evaluate_and_execute_cascades(runner: &mut Runner) -> Vec<ResonanceId> {
    ensure_globals(runner);
    let evals = evaluate_cascades(runner);
    let mut newly_executed = Vec::new();

    for ev in &evals {
        if ev.status != ResonanceStatus::Active {
            continue;
        }
        let id = ev.def.id;
        // Mirror active bit cleanly into `PR_RESONANCE_A/B` (shared with `faction_reputation.rs`).
        let _ = set_resonance_bit(runner, GLOBAL_RESONANCE_A, GLOBAL_RESONANCE_B, id);
        // Apply sim-side encounter cascade effects strictly once via `PR_RES_EXEC_A/B`.
        if set_resonance_bit(runner, GLOBAL_RES_EXEC_A, GLOBAL_RES_EXEC_B, id) {
            apply_cascade_mutation_bonus(runner, id);
            runner.server.barks.said.push(Said::Log {
                line: format!(
                    "Force Sight Resonance [{}]: {} -- {}",
                    ev.def.fault_line.label(),
                    ev.def.title,
                    ev.def.mutation_effect
                )
                .into_bytes(),
            });
            newly_executed.push(id);
        }
    }
    newly_executed
}

fn apply_cascade_mutation_bonus(runner: &mut Runner, id: ResonanceId) {
    match id {
        ResonanceId::LandCourtShockwave | ResonanceId::VoggaFuelLifeline => {
            let _ = bump_u8_clamped(runner, GLOBAL_CIT_PROSP, 6, 100);
        }
        ResonanceId::TsfIntelCorridor | ResonanceId::RepublicKhoondaBastion => {
            let _ = bump_u8_clamped(runner, GLOBAL_REP_STABILITY, 4, 100);
        }
        ResonanceId::ShadowHandOverTelos => {
            let _ = bump_u8_clamped(runner, GLOBAL_CIT_PROSP, 8, 100);
            let _ = bump_u8_clamped(runner, GLOBAL_REP_STABILITY, 6, 100);
        }
        _ => {}
    }
}

/// Returns all currently active midgame encounter mutations targeting a given module ResRef
/// (e.g. `"301nar"`, `"302nar"`, `"303nar"`, `"502ond"`, `"401dxn"`, `"601dan"`, `"201tel"`, `"851nih"`).
pub fn active_mutations_for_module(runner: &Runner, module_resref: &str) -> Vec<EncounterMutation> {
    let target = module_resref.trim().to_ascii_lowercase();
    evaluate_cascades(runner)
        .into_iter()
        .filter(|e| e.status == ResonanceStatus::Active && e.def.target_module_hint == target)
        .map(|e| EncounterMutation {
            resonance: e.def.id,
            fault_line: e.def.fault_line,
            module_hint: e.def.target_module_hint,
            title: e.def.title,
            effect: e.def.mutation_effect,
        })
        .collect()
}

/// Returns active or sensed Force Sight flashpoints across all tracked Galaxy Map planets
/// for zero-conflict `echo_map.rs` wiring.
///
/// Strictly returns an empty `Vec` until Force Sight is active (via Early Tank Golem `INT >= 16`
/// OR Visas/Kreia), and hides G0-T0-gated flavor details until G0-T0 is unlocked!
pub fn resonance_map_flashpoints(runner: &Runner) -> Vec<ResonanceMapFlashpoint> {
    if !has_active_force_sight(runner) {
        return Vec::new();
    }
    let goto_open = faction_bridge::is_goto_unlocked(runner);
    let early_bonus: f32 = if matches!(
        force_sight_origin(runner),
        ForceSightOrigin::EarlyTankGolem | ForceSightOrigin::Both
    ) {
        0.08
    } else {
        0.0
    };

    let mut out = Vec::new();
    for ev in evaluate_cascades(runner) {
        if ev.status == ResonanceStatus::Dormant {
            continue;
        }
        // Prevent spoiling G0-T0's identity before recruitment on sensed-only G0-T0 nodes
        if ev.def.requires_goto_network && !goto_open && ev.status == ResonanceStatus::Sensed {
            out.push(ResonanceMapFlashpoint {
                planet: ev.def.target_planet,
                origin_planet: ev.def.origin_planet,
                resonance: ev.def.id,
                fault_line: ev.def.fault_line,
                status: ResonanceStatus::Sensed,
                polarity: EchoPolarity::DissonantVoid,
                intensity: (0.42 + early_bonus).clamp(0.0, 1.0),
                requires_goto: true,
                label: ev.def.fault_line.label(),
                detail: "A covert logistical thread hums along this hyperlane, waiting for a shadow broker capable of moving assets unseen.",
            });
            continue;
        }

        let base_int = match ev.status {
            ResonanceStatus::Active => {
                if ev.def.id == ResonanceId::ShadowHandOverTelos {
                    1.0
                } else {
                    0.82
                }
            }
            ResonanceStatus::Sensed => 0.50,
            ResonanceStatus::Dormant => 0.0,
        };
        let detail = if ev.status == ResonanceStatus::Active {
            ev.def.mutation_effect
        } else {
            ev.def.sense_vision
        };
        out.push(ResonanceMapFlashpoint {
            planet: ev.def.target_planet,
            origin_planet: ev.def.origin_planet,
            resonance: ev.def.id,
            fault_line: ev.def.fault_line,
            status: ev.status,
            polarity: ev.def.polarity,
            intensity: (base_int + early_bonus).clamp(0.0, 1.0),
            requires_goto: ev.def.requires_goto_network,
            label: ev.def.title,
            detail,
        });
    }

    // Add a faint Peragus->Malachor historical anchor if Peragus disturbance resolved & no master yet
    if out.is_empty()
        && faction_bridge::read_raw_u8(runner, GLOBAL_DISTURB_106PER) >= STATE_COMBAT_DEFEATED
    {
        out.push(ResonanceMapFlashpoint {
            planet: PLANET_TELOS,
            origin_planet: PLANET_PERAGUS,
            resonance: ResonanceId::LandCourtShockwave,
            fault_line: CausalFaultLine::MachineEcho,
            status: ResonanceStatus::Sensed,
            polarity: EchoPolarity::DissonantVoid,
            intensity: 0.38,
            requires_goto: false,
            label: "Peragus-Telos Fracture",
            detail: "The mining facility's destruction still rings along Telos's fuel lines. Future choices here will carry across the Rim.",
        });
    }

    // Keep ordering deterministic: highest intensity first, then ResonanceId.
    out.sort_by(|a, b| {
        b.intensity
            .total_cmp(&a.intensity)
            .then_with(|| a.resonance.cmp(&b.resonance))
    });
    let _ = PLANET_MALACHOR_V;
    out
}

/// Formats a pure-ASCII summary of the 5 Causal Fault Lines, active cascades, and G0-T0 leverage.
pub fn format_resonance_ledger(runner: &Runner) -> String {
    let evals = evaluate_cascades(runner);
    let fs_origin = force_sight_origin(runner);
    let goto_open = faction_bridge::is_goto_unlocked(runner);
    let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);
    let goto_standing = FactionStanding::from_score(FactionId::GotoShadowNetwork, goto_score, goto_open);

    let fs_str = match fs_origin {
        ForceSightOrigin::None => "INACTIVE (Requires Force Sight)",
        ForceSightOrigin::EarlyTankGolem => "ACTIVE (Awakened Early on Telos Surface)",
        ForceSightOrigin::VisasOrKreia => "ACTIVE (Learned through Force Sight)",
        ForceSightOrigin::Both => "ACTIVE (Early Awakening + Mastered Sight)",
    };

    let mut s = format!(
        "FORCE SIGHT RESONANCE LEDGER\nPerception: {}\nShadow Network: {} ({:+}) | Directives Executed: {}/6\n",
        fs_str,
        goto_standing.label(),
        goto_score,
        executed_directives_count(runner),
    );

    for fl in CausalFaultLine::ALL {
        let mut active_n = 0usize;
        let mut sensed_n = 0usize;
        for e in &evals {
            if e.def.fault_line == fl {
                match e.status {
                    ResonanceStatus::Active => active_n += 1,
                    ResonanceStatus::Sensed => sensed_n += 1,
                    ResonanceStatus::Dormant => {}
                }
            }
        }
        s.push_str(&format!(
            "  - {}: {} active, {} sensed\n",
            fl.label(),
            active_n,
            sensed_n
        ));
    }
    if (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MACRO_ECHO) != 0 {
        s.push_str("Macro-Echo Vector: CONVERGING BEYOND THE OUTER RIM\n");
    }
    if (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_B) & CYCLE_B_CLANGOROUS_RAPTURE) != 0
    {
        s.push_str("Outer-Rim Echo Choir: CLANGOROUS RAPTURE PERCEIVED\n");
    }
    s
}

// =================================================================================================
// 4. Programmatic KOTOR II `.dlg` Tree & `003ebo` Console Hook (`pr_goto_net`)
// =================================================================================================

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

fn res(name: &str) -> Res {
    if name.is_empty() {
        [0; 16]
    } else {
        res_from_text(name.as_bytes())
    }
}

fn loc_ascii(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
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

fn entry_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_ascii(text),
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

fn reply_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    entry_node(text, script, links)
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
        computer_type: 1,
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

/// Builds the dynamic, pure-ASCII **G0-T0 Shadow Network Command Console** (`pr_goto_net`) dialogue.
/// Pure Avellone-grade G0-T0 voice: clinical, dry, ruthlessly utilitarian, zero cliches.
pub fn build_goto_console_dlg(runner: &Runner) -> Dlg {
    let dir_count = executed_directives_count(runner);
    let goto_score = faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork);
    let prosp = faction_bridge::read_raw_u8(runner, GLOBAL_CIT_PROSP);
    let stab = faction_bridge::read_raw_u8(runner, GLOBAL_REP_STABILITY);
    let ledger = format_resonance_ledger(runner);

    let root_text = format!(
        "G0-T0 SHADOW NETWORK TERMINAL -- ACCESS VERIFIED.\n\
         The Republic survives on supply lines, not speeches. Citadel Station Trade Prosperity stands at {}%, Republic Stability at {}%, and our covert leverage reads {:+}. Directives active: {}/6. Select a lever.",
        prosp, stab, goto_score, dir_count
    );

    let entries = vec![
        // E0: Main console root
        entry_node(
            &root_text,
            S_ACT_SYNC_RES,
            vec![
                rlink(0), // Directives menu
                link(1, S_CHK_FS_ON),  // Force Sight Resonance Ledger (when active)
                link(2, S_CHK_FS_OFF), // Resonance note when Force Sight not yet awakened
                link(3, S_CHK_ASCEND), // Ascendant Palindrome telemetry check
                rlink(4), // Exit
            ],
        ),
        // E1: Directives sub-menu
        entry_node(
            "Six cross-sector operations remain queued in my encrypted ledger. Each moves credits, shipping manifests, or silence where conventional diplomacy stalls. Choose your instrument.",
            "",
            vec![
                link(5, S_DIR_AVAIL_0),
                link(6, S_DIR_AVAIL_1),
                link(7, S_DIR_AVAIL_2),
                link(8, S_DIR_AVAIL_3),
                link(9, S_DIR_AVAIL_4),
                link(10, S_DIR_AVAIL_5),
                rlink(11), // Back
            ],
        ),
        // E2: Force Sight Resonance Ledger active readout
        entry_node(
            &ledger,
            S_ACT_SYNC_RES,
            vec![
                link(12, S_CHK_MAC_WIS),
                link(13, S_CHK_MAC_INT),
                link(14, S_CHK_RAPTURE),
                rlink(11),
                rlink(4),
            ],
        ),
        // E3: Force Sight inactive note
        entry_node(
            "My statistical models detect clustering anomalies across Telos, Nar Shaddaa, and Onderon, yet my optical sensors cannot read whatever tremor binds them. Should you ever learn to see through the Force as you claim Jedi can, return here.",
            "",
            vec![rlink(11), rlink(4)],
        ),
        // E4: Ascendant Palindrome briefing (`PR_REP_GOTO >= 35`)
        entry_node(
            "Our shadow leverage has crossed the Ascendant threshold. Should Darth Nihilus turn his hunger back toward Telos, my hidden transponders along the fuel corridors are primed to cripple his warship before your boarding craft even clears the hangar.",
            S_ACT_SYNC_RES,
            vec![rlink(11), rlink(4)],
        ),
        // E5..E10: Execution confirmation readouts for Directives 0..5
        entry_node(SHADOW_DIRECTIVES[0].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[1].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[2].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[3].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[4].execution_report, "", vec![rlink(11), rlink(4)]),
        entry_node(SHADOW_DIRECTIVES[5].execution_report, "", vec![rlink(11), rlink(4)]),
        // E11: Macro-Echo Synthesis (WIS 16 + Force Sight -> PR_CYCLE_MASK_A bit 7)
        entry_node(
            "Intriguing. You describe an outward resonance pull beyond the Outer Rim, and my long-range HoloNet relays do register an unexplained harmonic drift past Republic border buoys. Whatever your Force Sight hears, the shocks from Peragus and Telos are not fading -- they are traveling outward toward an unseen receiver.",
            "",
            vec![link(14, S_CHK_RAPTURE), rlink(11), rlink(4)],
        ),
        // E12: Macro-Echo Synthesis (INT 16 + Force Sight -> PR_CYCLE_MASK_A bit 7)
        entry_node(
            "Cross-correlating your vector projection against forty years of Republic trade collapses yields a troubling fit. The fault lines do not dissipate with distance; they converge on bearings beyond the Unknown Regions frontier. If an external actor is harvesting galactic instability, my stabilization projections will require revision.",
            "",
            vec![link(14, S_CHK_RAPTURE), rlink(11), rlink(4)],
        ),
        // E13: Clangorous Rapture Perception (WIS 16 + INT 16 + Force Sight -> PR_CYCLE_MASK_B bit 5)
        entry_node(
            "A focused choir of echoes, amplified across centuries of deliberate war... Even my processors recoil from the scale of that calculation. If an empire beyond the Rim has engineered repeating Cycles into a clangorous rapture of echoes, then saving Citadel Station is only the opening move of a far older campaign.",
            "",
            vec![rlink(11), rlink(4)],
        ),
    ];

    let cost_label = |d: ShadowDirective| -> String {
        let c = directive_effective_cost(runner, d);
        let hint = match d {
            ShadowDirective::HuttFuelRedirect => "Hutts/TSF/Ithorians/Republic + Fuel",
            ShadowDirective::SeroccoCitadelLevy => "Serocco/Refugees/TSF Militia",
            ShadowDirective::CzerkaBoardLeverage => "Czerka/Ithorians/Republic Audit",
            ShadowDirective::ExchangeTsfIntelLaundering => "TSF/Exchange/Republic Spine Truce",
            ShadowDirective::OnderonCovertSupply => "Onderon/Mandalorians/Republic Drop",
            ShadowDirective::OrbitalTradeHubSurge => "Citadel Trade Hub +14% Surge",
        };
        if c == 0 {
            format!("[{}] {} (0 cr - Waived) -- {}", d.spec().code, d.spec().title, hint)
        } else {
            format!("[{}] {} ({} cr) -- {}", d.spec().code, d.spec().title, c, hint)
        }
    };

    let replies = vec![
        reply_node("Open Covert Shadow Directives Ledger.", "", vec![rlink(1)]),
        reply_node("[Force Sight] Trace the Resonance of Events across the Outer Rim.", "", vec![rlink(2)]),
        reply_node("Query cross-planetary logistics anomalies.", "", vec![rlink(3)]),
        reply_node("[Ascendant Network] Review Telos contingency transponders.", "", vec![rlink(4)]),
        reply_node("Log out of the Shadow Network terminal.", "", vec![]),
        reply_node(&cost_label(ShadowDirective::HuttFuelRedirect), S_DIR_EXEC_0, vec![rlink(5)]),
        reply_node(&cost_label(ShadowDirective::SeroccoCitadelLevy), S_DIR_EXEC_1, vec![rlink(6)]),
        reply_node(&cost_label(ShadowDirective::CzerkaBoardLeverage), S_DIR_EXEC_2, vec![rlink(7)]),
        reply_node(&cost_label(ShadowDirective::ExchangeTsfIntelLaundering), S_DIR_EXEC_3, vec![rlink(8)]),
        reply_node(&cost_label(ShadowDirective::OnderonCovertSupply), S_DIR_EXEC_4, vec![rlink(9)]),
        reply_node(&cost_label(ShadowDirective::OrbitalTradeHubSurge), S_DIR_EXEC_5, vec![rlink(10)]),
        reply_node("Return to main terminal menu.", "", vec![rlink(0)]),
        reply_node(
            "[Wisdom 16 / Force Sight] Focus past the local nodes -- these echoes do not fade; they pull outward past the Rim.",
            S_ACT_MAC_WIS,
            vec![rlink(11)],
        ),
        reply_node(
            "[Intelligence 16 / Force Sight] Correlate the fault-line trajectories -- every crisis converges on one bearing beyond known space.",
            S_ACT_MAC_INT,
            vec![rlink(12)],
        ),
        reply_node(
            "[Wisdom 16 + Intelligence 16 / Force Sight] Listen to the convergence itself -- centuries of repeating Cycles form a clangorous rapture beyond the Rim.",
            S_ACT_RAPTURE,
            vec![rlink(13)],
        ),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Registers the dynamic G0-T0 Shadow Network Console dialogue (`pr_goto_net`).
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let dlg = build_goto_console_dlg(runner);
    runner.server.dialogue.register_custom_dlg(DLG_GOTO_CONSOLE, dlg);
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    for &oid in &area.list {
        if let Some(Thing::Placeable(p)) = area.get(oid)
            && p.object.tag.eq_ignore_ascii_case(tag)
        {
            return Some(oid.0);
        }
    }
    None
}

fn resref16(s: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

fn spawn_goto_console(runner: &mut Runner) -> (u32, bool) {
    if let Some(existing) = find_placeable_by_tag(runner, TAG_GOTO_CONSOLE.as_bytes()) {
        return (existing, false);
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_GOTO_CONSOLE.as_bytes().to_vec();
    p.template = resref16("plc_comppnl");
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"G0-T0 Shadow Network Console".to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_COMP_DARK;
    p.object.set_position(EBO_GOTO_CONSOLE_POS.map(f32::to_bits), false);
    let bearing = FRAC_PI_2;
    p.object
        .set_orientation([-bearing.sin(), bearing.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing.to_bits();
    let angle =
        (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = 5;
    p.useable = 1;
    p.object.plot = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    for slot in &mut p.scripts {
        slot.clear();
    }
    p.scripts[12] = S_OBJ_GOTO_NET.as_bytes().to_vec();
    p.conversation = resref16(DLG_GOTO_CONSOLE);

    runner.server.module.tags.add(&p.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file =
            |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    (id.0, true)
}

/// Ensures globals, Force Sight cascade sync, and the `003ebo` G0-T0 Shadow Network Console
/// (STRICTLY gated on `faction_bridge::is_goto_unlocked` so early `003ebo` stays 100% vanilla).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let _ = evaluate_and_execute_cascades(runner);
    let module = active_module_lower(runner);
    if module == "003ebo" && faction_bridge::is_goto_unlocked(runner) {
        register_dialogues(runner);
        let (_, spawned) = spawn_goto_console(runner);
        return usize::from(spawned);
    }
    0
}

/// Dispatches `pr_g0n_use` placeable `OnUsed` using `dialogue::begin` with `dialogue::start` fallback.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_GOTO_NET {
        return false;
    }
    if !faction_bridge::is_goto_unlocked(runner) {
        return true;
    }
    register_dialogues(runner);
    let Some(speaker) = runner
        .server
        .party
        .controlled
        .or_else(|| crate::disturbances::exile_pc(runner))
    else {
        return true;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, DLG_GOTO_CONSOLE, speaker) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, speaker, DLG_GOTO_CONSOLE, 0);
    }
    true
}

fn can_run_directive(runner: &Runner, d: ShadowDirective) -> bool {
    faction_bridge::is_goto_unlocked(runner)
        && !is_directive_executed(runner, d)
        && pc_credits(runner) >= directive_effective_cost(runner, d)
}

fn award_xp_to_exile(runner: &mut Runner, owner: u32, xp: i32) {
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

/// Returns `true` if `PR_CYCLE_MASK_A` bit 7 (`0x80`, Macro-Echo Synthesis) can be committed.
pub fn can_synthesize_macro_echo(runner: &Runner, use_int: bool) -> bool {
    if !has_active_force_sight(runner) {
        return false;
    }
    if (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MACRO_ECHO) != 0 {
        return false;
    }
    if use_int {
        exile_effective_intelligence(runner) >= 16
    } else {
        exile_effective_wisdom(runner) >= 16
    }
}

/// Returns `true` if `PR_CYCLE_MASK_B` bit 5 (`0x20`, Clangorous Rapture perception) can be committed.
pub fn can_perceive_clangorous_rapture(runner: &Runner) -> bool {
    has_active_force_sight(runner)
        && (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MACRO_ECHO) != 0
        && (faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_B) & CYCLE_B_CLANGOROUS_RAPTURE)
            == 0
        && exile_effective_wisdom(runner) >= 16
        && exile_effective_intelligence(runner) >= 16
}

fn commit_macro_echo_synthesis(runner: &mut Runner, owner: u32, use_int: bool) {
    ensure_globals(runner);
    if !can_synthesize_macro_echo(runner, use_int) {
        return;
    }
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    faction_bridge::write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cur | CYCLE_A_MACRO_ECHO);
    award_undivided_alignment(runner, 1);
    award_xp_to_exile(runner, owner, 400);
    if use_int && faction_bridge::is_goto_unlocked(runner) {
        let _ = faction_bridge::adjust_rep_with_notice(
            runner,
            FactionId::GotoShadowNetwork,
            4,
            "Macro-Echo Vector Analysis",
        );
    }
    runner.server.barks.said.push(Said::Log {
        line: b"Macro-Echo Synthesis: Galactic resonance vectors converge beyond the Outer Rim."
            .to_vec(),
    });
}

fn commit_clangorous_rapture_hint(runner: &mut Runner, owner: u32) {
    ensure_globals(runner);
    if !can_perceive_clangorous_rapture(runner) {
        return;
    }
    let cur = faction_bridge::read_raw_u8(runner, GLOBAL_CYCLE_MASK_B);
    faction_bridge::write_raw_u8(
        runner,
        GLOBAL_CYCLE_MASK_B,
        cur | CYCLE_B_CLANGOROUS_RAPTURE,
    );
    award_undivided_alignment(runner, 1);
    award_xp_to_exile(runner, owner, 500);
    runner.server.barks.said.push(Said::Log {
        line: b"Outer-Rim Echo Perceived: Centuries of repeating Cycles ring toward Unknown Space."
            .to_vec(),
    });
}

/// Dispatches G0-T0 Shadow Network Console conditionals and directive action scripts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_DIR_AVAIL_0 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::HuttFuelRedirect)))),
        S_DIR_AVAIL_1 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::SeroccoCitadelLevy)))),
        S_DIR_AVAIL_2 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::CzerkaBoardLeverage)))),
        S_DIR_AVAIL_3 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::ExchangeTsfIntelLaundering)))),
        S_DIR_AVAIL_4 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::OnderonCovertSupply)))),
        S_DIR_AVAIL_5 => Some(Some(i32::from(can_run_directive(runner, ShadowDirective::OrbitalTradeHubSurge)))),
        S_CHK_FS_ON => Some(Some(i32::from(has_active_force_sight(runner)))),
        S_CHK_FS_OFF => Some(Some(i32::from(!has_active_force_sight(runner)))),
        S_CHK_ASCEND => Some(Some(i32::from(
            faction_bridge::is_goto_unlocked(runner)
                && faction_bridge::get_rep(runner, FactionId::GotoShadowNetwork) >= GOTO_ASCENDANT_MIN,
        ))),
        S_CHK_MAC_WIS => Some(Some(i32::from(can_synthesize_macro_echo(runner, false)))),
        S_CHK_MAC_INT => Some(Some(i32::from(can_synthesize_macro_echo(runner, true)))),
        S_CHK_RAPTURE => Some(Some(i32::from(can_perceive_clangorous_rapture(runner)))),
        S_DIR_EXEC_0 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::HuttFuelRedirect);
            Some(None)
        }
        S_DIR_EXEC_1 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::SeroccoCitadelLevy);
            Some(None)
        }
        S_DIR_EXEC_2 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::CzerkaBoardLeverage);
            Some(None)
        }
        S_DIR_EXEC_3 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::ExchangeTsfIntelLaundering);
            Some(None)
        }
        S_DIR_EXEC_4 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::OnderonCovertSupply);
            Some(None)
        }
        S_DIR_EXEC_5 => {
            let _ = execute_shadow_directive(runner, ShadowDirective::OrbitalTradeHubSurge);
            Some(None)
        }
        S_ACT_SYNC_RES => {
            let _ = evaluate_and_execute_cascades(runner);
            Some(None)
        }
        S_ACT_MAC_WIS => {
            commit_macro_echo_synthesis(runner, owner, false);
            Some(None)
        }
        S_ACT_MAC_INT => {
            commit_macro_echo_synthesis(runner, owner, true);
            Some(None)
        }
        S_ACT_RAPTURE => {
            commit_clangorous_rapture_hint(runner, owner);
            Some(None)
        }
        _ => None,
    }
}

fn bump_u8_clamped(runner: &mut Runner, key: &str, delta: u8, cap: u8) -> u8 {
    let cur = faction_bridge::read_raw_u8(runner, key);
    let next = cur.saturating_add(delta).min(cap);
    faction_bridge::write_raw_u8(runner, key, next);
    next
}

// =================================================================================================
// Unit Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faction_bridge::COURT_RULING_ITHORIANS;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_runner(module: &str, gold: u32) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module.to_string();
        server.module.entry_area = module.to_string();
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

    fn unlock_goto(r: &mut Runner) {
        faction_bridge::write_raw_u8(r, GLOBAL_GOTO_UNLOCKED, 1);
    }

    #[test]
    fn globals_resrefs_and_all_prose_strictly_obey_ascii_and_length_invariants() {
        for key in ALL_RESONANCE_GLOBAL_KEYS {
            assert!(!key.is_empty() && key.len() <= 21, "global `{key}` > 21B");
            assert!(key.is_ascii());
        }
        for res in ALL_RESONANCE_RESREFS {
            assert!(!res.is_empty() && res.len() <= 16, "resref `{res}` > 16B");
            assert!(
                res.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            );
        }
        for d in &SHADOW_DIRECTIVES {
            assert!(d.title.is_ascii() && d.briefing.is_ascii() && d.execution_report.is_ascii());
            assert!(!d.briefing.contains("003ebo") && !d.briefing.contains("202tel"));
            assert!(!d.execution_report.contains("PR_"));
        }
        for c in &RESONANCE_CASCADES {
            assert!(c.title.is_ascii() && c.sense_vision.is_ascii() && c.mutation_effect.is_ascii());
            assert!(!c.sense_vision.contains("301nar") && !c.mutation_effect.contains("851nih"));
        }
        for fl in CausalFaultLine::ALL {
            assert!(fl.label().is_ascii() && fl.summary().is_ascii());
        }

        let mut r = make_runner("003ebo", 5000);
        unlock_goto(&mut r);
        let dlg = build_goto_console_dlg(&r);
        assert!(dlg.ok && dlg.stage == Stage::Done);
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.sound, [0; 16], "E{i} must obey Rule 10 empty sound");
            assert_eq!(e.sound_exists, 0);
            let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
            assert!(txt.is_ascii(), "E{i} must be pure ASCII");
            assert!(!txt.contains("003ebo") && !txt.contains("PR_"), "E{i} leaked dev ID");
        }
        for (i, rep) in dlg.replies.iter().enumerate() {
            assert_eq!(rep.sound, [0; 16], "R{i} must obey Rule 10 empty sound");
            let txt = String::from_utf8_lossy(&rep.text.as_ref().unwrap().strings[0].1);
            assert!(txt.is_ascii(), "R{i} must be pure ASCII");
        }
    }

    #[test]
    fn macro_echo_synthesis_and_clangorous_rapture_enforce_force_sight_wis_int_and_escape_safety() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);
        unlock_goto(&mut r);

        // 1. Default INT 10 / WIS 10 + NO Force Sight -> both gates locked and raw actions no-op!
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_RAPTURE, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_MAC_INT, 0), Some(None));
        assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_RAPTURE, 0), Some(None));
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_B), 0);

        // 2. Grant Force Sight + INT 16 (WIS still 12) -> INT Macro-Echo unlocks, Clangorous Rapture stays locked!
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        let pc_id = exile_pc(&r).unwrap();
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            // GFF order: [STR, DEX, INT, WIS, CON, CHA]
            c.data.stats.abilities = [10, 10, 16, 12, 10, 10];
        }
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_INT, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_RAPTURE, 0), Some(Some(0)));

        // Commit Macro-Echo Synthesis via INT 16 reply -> sets PR_CYCLE_MASK_A bit 7 (0x80) idempotently!
        assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_MAC_INT, 0), Some(None));
        assert_ne!(
            faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_A) & CYCLE_A_MACRO_ECHO,
            0
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_MAC_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_RAPTURE, 0), Some(Some(0)));

        // 3. Raise WIS to 16 alongside INT 16 -> Clangorous Rapture unlocks and sets PR_CYCLE_MASK_B bit 5 (0x20)!
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities = [10, 10, 16, 16, 10, 10];
        }
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_RAPTURE, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_ACT_RAPTURE, 0), Some(None));
        assert_ne!(
            faction_bridge::read_raw_u8(&r, GLOBAL_CYCLE_MASK_B) & CYCLE_B_CLANGOROUS_RAPTURE,
            0
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_RAPTURE, 0), Some(Some(0)));
        let ledger = format_resonance_ledger(&r);
        assert!(ledger.contains("CONVERGING BEYOND THE OUTER RIM"));
        assert!(ledger.contains("CLANGOROUS RAPTURE PERCEIVED"));
        assert!(ledger.is_ascii());
    }

    #[test]
    fn goto_console_strictly_locked_pre_recruitment_and_spawns_once_unlocked() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);

        // Before G0-T0 joins: console must NOT spawn and directives MUST fail with GotoLocked!
        assert!(!faction_bridge::is_goto_unlocked(&r));
        assert_eq!(ensure_module_hooks(&mut r), 0);
        assert!(find_placeable_by_tag(&r, TAG_GOTO_CONSOLE.as_bytes()).is_none());
        assert_eq!(
            execute_shadow_directive(&mut r, ShadowDirective::HuttFuelRedirect),
            Err(DirectiveError::GotoLocked)
        );

        // Once G0-T0 joins: console spawns cleanly and idempotently on 003ebo!
        unlock_goto(&mut r);
        assert_eq!(ensure_module_hooks(&mut r), 1);
        assert_eq!(ensure_module_hooks(&mut r), 0, "second spawn pass must be idempotent");
        let cid = find_placeable_by_tag(&r, TAG_GOTO_CONSOLE.as_bytes()).expect("pr_goto_net spawned");
        assert!(run_custom_object_script(&mut r, S_OBJ_GOTO_NET, cid));
    }

    #[test]
    fn all_six_directives_steer_all_eleven_other_factions_prosperity_and_stability_idempotently() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);
        unlock_goto(&mut r);

        let before_prosp = faction_bridge::read_raw_u8(&r, GLOBAL_CIT_PROSP);
        let before_stab = faction_bridge::read_raw_u8(&r, GLOBAL_REP_STABILITY);

        for d in ShadowDirective::ALL {
            let out = execute_shadow_directive(&mut r, d)
                .unwrap_or_else(|e| panic!("directive {d:?} failed: {e:?}"));
            assert!(is_directive_executed(&r, d));
            assert!(out.new_goto_score > 0);
            // Re-executing must fail idempotently!
            assert_eq!(
                execute_shadow_directive(&mut r, d),
                Err(DirectiveError::AlreadyExecuted)
            );
        }

        assert_eq!(executed_directives_count(&r), 6);
        assert!(faction_bridge::read_raw_u8(&r, GLOBAL_CIT_PROSP) > before_prosp + 30);
        assert!(faction_bridge::read_raw_u8(&r, GLOBAL_REP_STABILITY) > before_stab + 20);

        // Verify ALL 12 factions (G0-T0 + all 11 other factions!) were directly steered!
        for f in FactionId::ALL {
            let score = faction_bridge::get_rep(&r, f);
            assert_ne!(score, 0, "faction {f:?} must be steered by the 6 Shadow Directives");
        }
        // G0-T0 reaches Ascendant (+35) across all 6 directives (6+6+6+7+7+8 = +40)!
        assert!(faction_bridge::get_rep(&r, FactionId::GotoShadowNetwork) >= GOTO_ASCENDANT_MIN);
    }

    #[test]
    fn early_tank_golem_force_sight_and_visas_both_activate_resonances_and_map_flashpoints() {
        let mut r = make_runner("301nar", 2000);
        ensure_globals(&mut r);

        // Set early Telos Exchange favor (+20) and Land Court ruling, WITHOUT Force Sight yet.
        let _ = faction_bridge::set_rep(&mut r, FactionId::Exchange, 20);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_COURT_RULING, COURT_RULING_ITHORIANS);

        assert!(!has_active_force_sight(&r));
        assert!(resonance_map_flashpoints(&r).is_empty(), "Map flashpoints must stay hidden without Force Sight");
        assert!(evaluate_and_execute_cascades(&mut r).is_empty());

        // Awaken Early Force Sight via Telos Tank Golem (`PR_TEL_GOLEM_FSIGHT = 1`, without Visas!).
        faction_bridge::write_raw_u8(&mut r, GLOBAL_TEL_GOLEM_FSIGHT, 1);
        assert_eq!(force_sight_origin(&r), ForceSightOrigin::EarlyTankGolem);
        assert!(has_active_force_sight(&r));

        let fired = evaluate_and_execute_cascades(&mut r);
        assert!(fired.contains(&ResonanceId::TelosExchangeConduit));
        assert!(fired.contains(&ResonanceId::LandCourtShockwave));
        assert!(is_resonance_recorded(&r, ResonanceId::TelosExchangeConduit));
        assert!(is_cascade_executed(&r, ResonanceId::TelosExchangeConduit));

        // Second execution pass is strictly idempotent (zero re-fires!).
        assert!(evaluate_and_execute_cascades(&mut r).is_empty());

        // Midgame Nar Shaddaa module query surfaces active Exchange Conduit mutation!
        let nar_muts = active_mutations_for_module(&r, "301nar");
        assert!(nar_muts.iter().any(|m| m.resonance == ResonanceId::TelosExchangeConduit));

        // Pure-Rust Galaxy Map flashpoints report active Telos/Nar Shaddaa resonances cleanly!
        let fps = resonance_map_flashpoints(&r);
        assert!(fps.iter().any(|fp| fp.resonance == ResonanceId::TelosExchangeConduit && fp.planet == PLANET_NAR_SHADDAA && fp.status == ResonanceStatus::Active));
        assert!(fps.iter().any(|fp| fp.resonance == ResonanceId::LandCourtShockwave && fp.planet == PLANET_CITADEL && fp.status == ResonanceStatus::Active));
    }

    #[test]
    fn master_palindrome_cascade_requires_force_sight_ascendant_goto_and_three_active_resonances() {
        let mut r = make_runner("003ebo", 8000);
        ensure_globals(&mut r);
        faction_bridge::write_raw_u8(&mut r, GLOBAL_FORCE_SIGHT, 1);
        unlock_goto(&mut r);

        // Seed 3 foundational resonances + push G0-T0 to Ascendant (+35) via directives!
        let _ = faction_bridge::set_rep(&mut r, FactionId::Tsf, 30);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Hutts, 25);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Mandalorians, 25);
        let _ = faction_bridge::set_rep(&mut r, FactionId::GotoShadowNetwork, 20);

        // Not Ascendant yet (+20 < +35) -> ShadowHandOverTelos is Sensed, NOT Active!
        let pre = evaluate_cascades(&r);
        let pal_pre = pre.iter().find(|e| e.def.id == ResonanceId::ShadowHandOverTelos).unwrap();
        assert_eq!(pal_pre.status, ResonanceStatus::Sensed);

        // Bring G0-T0 to Ascendant (+35) -> ShadowHandOverTelos ignites and writes PR_RESONANCE_B / PR_RES_EXEC_B bit 3!
        let _ = faction_bridge::set_rep(&mut r, FactionId::GotoShadowNetwork, 38);
        let fired = evaluate_and_execute_cascades(&mut r);
        assert!(fired.contains(&ResonanceId::ShadowHandOverTelos));
        assert!(is_resonance_recorded(&r, ResonanceId::ShadowHandOverTelos));
        assert!(is_cascade_executed(&r, ResonanceId::ShadowHandOverTelos));
        assert_ne!(faction_bridge::read_raw_u8(&r, GLOBAL_RESONANCE_B) & (1 << 3), 0);
        assert_ne!(faction_bridge::read_raw_u8(&r, GLOBAL_RES_EXEC_B) & (1 << 3), 0);

        let rav_muts = active_mutations_for_module(&r, "851nih");
        assert_eq!(rav_muts.len(), 1);
        assert_eq!(rav_muts[0].resonance, ResonanceId::ShadowHandOverTelos);
    }

    #[test]
    fn dialogue_links_scripts_waivers_onderon_reactivity_and_spoiler_guard_work() {
        let mut r = make_runner("003ebo", 5000);
        ensure_globals(&mut r);

        // Pre-G0-T0 spoiler check: RefugeeSerrocoAccord seed met (+20 Serocco) + Force Sight ON,
        // G0-T0 NOT recruited -> flashpoint is Sensed, and MUST NOT leak "G0-T0" by name!
        faction_bridge::write_raw_u8(&mut r, GLOBAL_FORCE_SIGHT, 1);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Serroco, 20);
        let fps = resonance_map_flashpoints(&r);
        let ref_fp = fps
            .iter()
            .find(|fp| fp.resonance == ResonanceId::RefugeeSerrocoAccord)
            .expect("RefugeeSerrocoAccord should be sensed with Force Sight");
        assert_eq!(ref_fp.status, ResonanceStatus::Sensed);
        assert!(
            !ref_fp.detail.contains("G0-T0") && !ref_fp.label.contains("G0-T0"),
            "Pre-recruitment flashpoint must never spoil G0-T0"
        );

        // Unlock G0-T0 and validate full dialogue graph bounds & script execution!
        unlock_goto(&mut r);
        let _ = faction_bridge::set_rep(&mut r, FactionId::Hutts, 20);
        assert_eq!(
            directive_effective_cost(&r, ShadowDirective::HuttFuelRedirect),
            0,
            "Hutt standing >= 15 must waive HuttFuelRedirect brokerage fee"
        );
        let dlg = build_goto_console_dlg(&r);
        for st in &dlg.starting {
            assert!((st.index as usize) < dlg.entries.len());
        }
        for e in &dlg.entries {
            for lk in &e.links {
                assert!((lk.index as usize) < dlg.replies.len(), "entry link out of range");
            }
        }
        for rep in &dlg.replies {
            for lk in &rep.links {
                assert!((lk.index as usize) < dlg.entries.len(), "reply link out of range");
            }
        }

        // Script conditionals & execution via run_custom_dialogue_script
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_FS_ON, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_CHK_FS_OFF, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_DIR_AVAIL_0, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_DIR_EXEC_0, 0), Some(None));
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_DIR_AVAIL_0, 0),
            Some(Some(0)),
            "Executed directive must immediately lock out of dialogue menu"
        );
        assert_eq!(pc_credits(&r), 5000, "Waived HuttFuelRedirect must spend 0 cr");

        // OnderonCovertSupply reacts to pro-Separatist alignment!
        let _ = faction_bridge::set_rep(&mut r, FactionId::OnderonSeparatists, 20);
        let _ = faction_bridge::set_rep(&mut r, FactionId::OnderonRoyalists, 0);
        let _ = execute_shadow_directive(&mut r, ShadowDirective::OnderonCovertSupply).unwrap();
        assert_eq!(faction_bridge::get_rep(&r, FactionId::OnderonSeparatists), 29);
        assert_eq!(faction_bridge::get_rep(&r, FactionId::OnderonRoyalists), -4);
    }

    #[test]
    fn live_003ebo_goto_console_spawns_grounded_on_real_walkmesh() {
        let game = std::path::PathBuf::from(
            r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
        );
        if !game.join("chitin.key").is_file() {
            return;
        }
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "003ebo").expect("load 003ebo");
        let mut r = Runner::new(server, defs);
        // Locked pre-G0-T0: spawns 0
        assert_eq!(ensure_module_hooks(&mut r), 0);
        // Unlocked once G0-T0 joins: spawns grounded on real 003ebo walkmesh & clear of doors!
        unlock_goto(&mut r);
        assert_eq!(ensure_module_hooks(&mut r), 1);
        let area = r.server.area.as_ref().unwrap();
        let pt = [
            EBO_GOTO_CONSOLE_POS[0],
            EBO_GOTO_CONSOLE_POS[1],
            EBO_GOTO_CONSOLE_POS[2] + 0.3,
        ];
        assert!(
            area.walkmesh.position_walkable(pt).unwrap_or(false),
            "pr_goto_net at {EBO_GOTO_CONSOLE_POS:?} is NOT walkable in 003ebo!"
        );
        let (wz, _) = area.walkmesh.compute_height(pt, true, None).unwrap();
        assert!(
            (EBO_GOTO_CONSOLE_POS[2] - wz).abs() < 0.06,
            "pr_goto_net z={} vs 003ebo wok z={wz}",
            EBO_GOTO_CONSOLE_POS[2]
        );
        // Verify clear of all existing vanilla 003ebo doors/placeables/creatures (avoid overlap)
        for &oid in &area.list {
            let other_pos = match area.get(oid) {
                Some(Thing::Placeable(p)) if !p.object.tag.eq_ignore_ascii_case(TAG_GOTO_CONSOLE.as_bytes()) => {
                    Some((String::from_utf8_lossy(&p.object.tag).into_owned(), p.object.position()))
                }
                Some(Thing::Door(d)) => {
                    Some((String::from_utf8_lossy(&d.object.tag).into_owned(), d.object.position()))
                }
                Some(Thing::Creature(c)) => {
                    Some((String::from_utf8_lossy(&c.data.object.tag).into_owned(), c.data.object.position()))
                }
                _ => None,
            };
            if let Some((tag, op)) = other_pos {
                let dxy = ((op[0] - EBO_GOTO_CONSOLE_POS[0]).powi(2)
                    + (op[1] - EBO_GOTO_CONSOLE_POS[1]).powi(2))
                .sqrt();
                assert!(
                    dxy >= 1.2,
                    "pr_goto_net too close ({dxy:.2} m) to vanilla 003ebo object `{tag}` at {op:?}"
                );
            }
        }
    }
}
