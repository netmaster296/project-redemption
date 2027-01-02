//! Project Redemption -- Midgame Planetary Faction Hubs, Reactivity & Tier Unlocks
//! (`midgame_factions.rs`).
//!
//! Delivers playable midgame faction contacts, Citadel-to-midgame political continuity, and
//! balanced `Trusted (+25/+30)` / `Revered (+50)` / `Hostile-Hated (<= -25)` content unlocks
//! across all six midgame planetary hubs using the locked signed-`i8` schema in
//! [`crate::faction_bridge`] (`PR_REP_*`, `0 = Neutral`, `-100..=+100`, NEVER biased-100):
//!
//! 1. **Nar Shaddaa Landing Pad & Promenade (`301nar`):**
//!    - *Trusted/Revered Exchange (`>= +25` / `>= +50`):* **Exchange Summit Handler Vossk Dal**
//!      (`pr_mf_exch_h`) opens the Nar Shaddaa Power-Vacuum Summit and Revered dock-asset compact.
//!    - *Hostile/Hated Exchange (`<= -25`):* **Citadel-Revenge Hit Squad Leader Krel Varro**
//!      (`pr_mf_exch_k`) + two enforcers ambush the Exile on the Landing Pad approach, explicitly
//!      calling out Citadel Station fallout (Samhan, Luxa, Loppak Slusk).
//! 2. **Nar Shaddaa Refugee Quad (`302nar`):**
//!    - **Refugees Underground Broker Sera-Lin** (`pr_mf_ref_b`): unlocks the Refugee intelligence
//!      network (`Trusted >= +25`) and Citadel evacuation corridors (`Revered >= +50` or
//!      `Trusted >= +30` + `302NAR_Refugee_Favor >= 2`).
//!    - **Serocco Veteran Quartermaster Brenn Tor** (`pr_mf_ser_q`): unlocks the Mandalorian-Wars
//!      veteran muster compact (`Trusted >= +25`) and surplus heavy-arms cache (`Revered >= +50`
//!      or `Trusted >= +30`).
//! 3. **Nar Shaddaa Docks (`303nar`):**
//!    - **Hutt Cartel Fuel & Smuggling Factor Grakk Voss** (`pr_mf_hutt_f`): reacts to Vogga's
//!      vault and fuel deals (`200TEL_Fuel`, `303NAR_Vogga_Asleep`), sealing the Vogga Fuel-Line
//!      & Blockade-Breaker Pact (`Trusted >= +25` or `200TEL_Fuel >= 4`).
//! 4. **Onderon Iziz Merchant Quarter (`502ond`):**
//!    - **Captain Taren Hal** (`pr_mf_ond_r`, Royalists) and **Major Korv Vex** (`pr_mf_ond_s`,
//!      Separatists): react dynamically to Telos's Iziz Ecological Charter (`PR_OND_DIP_END`) and
//!      the Onderon Civil War (`506OND_End`), unlocking Royalist cruiser/convoy support or
//!      Separatist blockade-runner salvage (`Trusted >= +25`).
//! 5. **Dxun Jungle (`401dxn`):**
//!    - **Muster-Marshal Keldar Ordo** (`pr_mf_mand_m`, Clan Ordo): unlocks the expanded *Ravager*
//!      vanguard boarding muster (`Trusted >= +25`) and Revered Honor-Guard armory cache (`>= +50`).
//! 6. **Dantooine Khoonda Plains (`601dan`):**
//!    - **Lt. Maris Tane** (`pr_mf_dan_r`, Galactic Republic): reacts to Khoonda readiness globals
//!      and unlocks Republic logistics (`Trusted >= +25`) and Admiral Onasi's Telos fleet dispatch
//!      cipher (`Revered >= +50`).
//!
//! Persistence uses ONLY `PR_MID_FAC_A` and `PR_MID_FAC_B` (`<= 21` ASCII bytes, zero overlap with
//! `PR_REP_APPLIED_A/B/C`). Pure ASCII prose; zero retail files modified.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::faction_bridge::{
    self, FactionId, TIER_HOSTILE_MAX, TIER_REVERED_MIN, TIER_TRUSTED_MIN,
    UNLOCK_TIER_TRUSTED_CONTENT, adjust_rep_with_notice, get_rep, read_global_any, read_raw_u8,
    write_raw_u8,
};
use crate::onderon_diplomat::{
    END_DARK as OND_END_DARK, END_LIGHT as OND_END_LIGHT, END_NEUTRAL as OND_END_NEUTRAL,
    GLOBAL_OND_DIP_END,
};
use crate::script::Runner;

// ====================================================================================================
// Persistent Globals (Strictly <= 21 ASCII Bytes) & Custom ResRefs (<= 16 Lowercase ASCII Bytes)
// ====================================================================================================

/// Idempotent Nar Shaddaa midgame faction unlock bitmask (`KIND_NUMBER`, `<= 21` bytes):
/// - `bit 0`: Exchange Power-Vacuum Summit resolved
/// - `bit 1`: Citadel-Revenge Exchange Hit Squad defeated / resolved
/// - `bit 2`: Exchange Revered Syndicate Dock-Asset pact sealed
/// - `bit 3`: Nar Shaddaa Refugees Underground Broker network unlocked
/// - `bit 4`: Nar Shaddaa Refugees Citadel evacuation corridor unlocked
/// - `bit 5`: Serocco Veteran Muster compact signed
/// - `bit 6`: Serocco Mandalorian-Wars surplus arms cache claimed
/// - `bit 7`: Hutt Cartel Vogga Fuel-Line & Blockade-Breaker pact sealed
pub const GLOBAL_MID_FAC_A: &str = "PR_MID_FAC_A";

/// Idempotent Onderon, Dxun & Dantooine midgame faction unlock bitmask (`KIND_NUMBER`, `<= 21` bytes):
/// - `bit 0`: Onderon Royalists cruiser/convoy pact sealed
/// - `bit 1`: Onderon Separatists blockade-runner compact sealed
/// - `bit 2`: Iziz Ecological Charter (`PR_OND_DIP_END`) continuity bonus claimed
/// - `bit 3`: Clan Ordo *Ravager* Vanguard Muster pledge signed
/// - `bit 4`: Clan Ordo Revered Honor-Guard armory cache claimed
/// - `bit 5`: Republic Khoonda Defense Logistics & Supply Relay signed
/// - `bit 6`: Republic Revered Admiral Onasi Telos fleet cipher issued
/// - `bit 7`: Citadel-Revenge Exchange Hit Squad confrontation triggered
pub const GLOBAL_MID_FAC_B: &str = "PR_MID_FAC_B";

/// Shared Cycles & Echoes bitmask A (`80bf724f` contract, `Image::extended`, 0 vanilla slots):
/// - `bit 3` (`0x08`): Nar Shaddaa -- Echo of Mass Suffering (`301nar..303nar`)
/// - `bit 4` (`0x10`): Onderon / Dxun -- Mandalorian War Cycle (`502ond`, `401dxn`)
/// - `bit 5` (`0x20`): Dantooine -- Republic Collapse Cadence (`601dan`)
pub const GLOBAL_CYCLE_MASK_A: &str = "PR_CYCLE_MASK_A";
pub const CYCLE_A_NAR_SUFFERING: u8 = 1 << 3;
pub const CYCLE_A_OND_WAR_CYCLE: u8 = 1 << 4;
pub const CYCLE_A_DAN_REP_CADENCE: u8 = 1 << 5;

/// Idempotent Wave 5 paired WIS/INT Socratic Cycle deduction guard (`Image::extended`, 0 vanilla slots):
/// - `bit 0` (`0x01`): `301nar` Exchange Handler Dal / Hitman Varro (Suffering-Echo)
/// - `bit 1` (`0x02`): `302nar` Refugee Broker Sera-Lin / Serocco Quartermaster Tor (Suffering-Echo)
/// - `bit 2` (`0x04`): `303nar` Hutt Cartel Factor Grakk Voss (Suffering-Echo)
/// - `bit 3` (`0x08`): `502ond` Royalist Hal / Separatist Vex (Mandalorian/Onderon War Cycle)
/// - `bit 4` (`0x10`): `401dxn` Clan Ordo Marshal Keldar Ordo (Mandalorian War Cycle)
/// - `bit 5` (`0x20`): `601dan` Republic Logistics Officer Lt. Maris Tane (Republic Collapse Cadence)
/// (Bits 6..=7 are owned by `telos_surface_politics.rs` -- zero overlap.)
pub const GLOBAL_W5_WISINT_M: &str = "PR_W5_WISINT_M";
pub const W5_BIT_NAR_EXCH: u8 = 1 << 0;
pub const W5_BIT_NAR_QUAD: u8 = 1 << 1;
pub const W5_BIT_NAR_HUTT: u8 = 1 << 2;
pub const W5_BIT_OND_WAR: u8 = 1 << 3;
pub const W5_BIT_DXN_WAR: u8 = 1 << 4;
pub const W5_BIT_DAN_REP: u8 = 1 << 5;

pub const MID_A_EXCH_SUMMIT_DONE: u8 = 1 << 0;
pub const MID_A_EXCH_REVENGE_BEAT: u8 = 1 << 1;
pub const MID_A_EXCH_CONTRACT_HI: u8 = 1 << 2;
pub const MID_A_REF_BROKER_DONE: u8 = 1 << 3;
pub const MID_A_REF_EVAC_CORRIDOR: u8 = 1 << 4;
pub const MID_A_SER_MUSTER_DONE: u8 = 1 << 5;
pub const MID_A_SER_SURPLUS_ARMS: u8 = 1 << 6;
pub const MID_A_HUTT_FUEL_PACT: u8 = 1 << 7;

pub const MID_B_OND_ROY_BACKED: u8 = 1 << 0;
pub const MID_B_OND_SEP_BACKED: u8 = 1 << 1;
pub const MID_B_OND_CHARTER_ACK: u8 = 1 << 2;
pub const MID_B_MANDO_MUSTER: u8 = 1 << 3;
pub const MID_B_MANDO_BESKAR: u8 = 1 << 4;
pub const MID_B_DAN_KHOONDA_LOG: u8 = 1 << 5;
pub const MID_B_DAN_REPUB_APEX: u8 = 1 << 6;
pub const MID_B_EXCH_HIT_ACTIVE: u8 = 1 << 7;

/// Custom Journal plot tags (`<= 16` lowercase ASCII bytes).
pub const JRL_MID_NAR: &str = "pr_mf_nar";
pub const JRL_MID_OND: &str = "pr_mf_ond";
pub const JRL_MID_DAN: &str = "pr_mf_dan";

/// `planetary.2da` row indices for Journal planet headers.
const PLANET_DANTOOINE: i32 = crate::disturbances::PLANET_DANTOOINE;
const PLANET_DXUN: i32 = crate::disturbances::PLANET_DXUN;
const PLANET_NAR_SHADDAA: i32 = crate::disturbances::PLANET_NAR_SHADDAA;
const PLANET_ONDERON: i32 = crate::disturbances::PLANET_ONDERON;

// --- Entity Tags & Dialogue ResRefs (All <= 16 Lowercase ASCII Bytes) -------------------------------

pub const TAG_EXCH_HANDLER: &[u8] = b"pr_mf_exch_h";
pub const TAG_EXCH_KILLER: &[u8] = b"pr_mf_exch_k";
pub const TAG_EXCH_ENF1: &[u8] = b"pr_mf_exch_e1";
pub const TAG_EXCH_ENF2: &[u8] = b"pr_mf_exch_e2";
pub const TAG_REF_BROKER: &[u8] = b"pr_mf_ref_b";
pub const TAG_SER_QUARTER: &[u8] = b"pr_mf_ser_q";
pub const TAG_HUTT_FACTOR: &[u8] = b"pr_mf_hutt_f";
pub const TAG_OND_ROYAL: &[u8] = b"pr_mf_ond_r";
pub const TAG_OND_SEPAR: &[u8] = b"pr_mf_ond_s";
pub const TAG_MANDO_MUSTER: &[u8] = b"pr_mf_mand_m";
pub const TAG_DAN_LOGISTICS: &[u8] = b"pr_mf_dan_r";

pub const DLG_EXCH_SUMMIT: &str = "pr_mf_exchs";
pub const DLG_EXCH_REVENGE: &str = "pr_mf_exchr";
pub const DLG_REF_BROKER: &str = "pr_mf_refbr";
pub const DLG_SER_MUSTER: &str = "pr_mf_serqm";
pub const DLG_HUTT_PACT: &str = "pr_mf_huttp";
pub const DLG_OND_ROYAL: &str = "pr_mf_ondry";
pub const DLG_OND_SEPAR: &str = "pr_mf_ondsp";
pub const DLG_MANDO_MUSTER: &str = "pr_mf_mndms";
pub const DLG_DAN_LOGISTICS: &str = "pr_mf_danlg";

// Object dialogue scripts (<= 16 lowercase ASCII bytes)
const S_OBJ_EXCH_H: &str = "pr_mf_o_exh";
const S_OBJ_EXCH_K: &str = "pr_mf_o_exk";
const S_OBJ_REF_B: &str = "pr_mf_o_ref";
const S_OBJ_SER_Q: &str = "pr_mf_o_ser";
const S_OBJ_HUTT_F: &str = "pr_mf_o_hut";
const S_OBJ_OND_R: &str = "pr_mf_o_ory";
const S_OBJ_OND_S: &str = "pr_mf_o_osp";
const S_OBJ_MANDO: &str = "pr_mf_o_mnd";
const S_OBJ_DAN_R: &str = "pr_mf_o_dan";

// Dialogue conditionals (<= 16 lowercase ASCII bytes)
const S_EX_TRUST: &str = "pr_mf_extr";
const S_EX_BURN: &str = "pr_mf_exbr";
const S_EX_SUM_OPEN: &str = "pr_mf_exso";
const S_EX_SUM_DONE: &str = "pr_mf_exsd";
const S_EX_HI_OPEN: &str = "pr_mf_exho";
const S_EX_H_PERS: &str = "pr_mf_exhp";
const S_EX_K_INT: &str = "pr_mf_exki";
const S_EX_K_PERS: &str = "pr_mf_exkp";
const S_EX_K_DONE: &str = "pr_mf_exkd";

const S_REF_HOST: &str = "pr_mf_rfhs";
const S_REF_TRUST: &str = "pr_mf_rftr";
const S_REF_EVAC_OK: &str = "pr_mf_rfev";
const S_REF_NET_OP: &str = "pr_mf_rfno";
const S_REF_DONE: &str = "pr_mf_rfdn";
const S_REF_AWR: &str = "pr_mf_rfaw";
const S_REF_CRED: &str = "pr_mf_rfcr";

const S_SER_HOST: &str = "pr_mf_srhs";
const S_SER_TRUST: &str = "pr_mf_srtr";
const S_SER_ARMS_OK: &str = "pr_mf_srar";
const S_SER_MST_OP: &str = "pr_mf_srmo";
const S_SER_DONE: &str = "pr_mf_srdn";
const S_SER_INT: &str = "pr_mf_srin";
const S_SER_CRED: &str = "pr_mf_srcr";

const S_HUT_HOST: &str = "pr_mf_hths";
const S_HUT_READY: &str = "pr_mf_htrd";
const S_HUT_DONE: &str = "pr_mf_htdn";
const S_HUT_PERS: &str = "pr_mf_htpr";
const S_HUT_CRED: &str = "pr_mf_htcr";

const S_ROY_HOST: &str = "pr_mf_ryhs";
const S_ROY_READY: &str = "pr_mf_ryrd";
const S_ROY_DONE: &str = "pr_mf_rydn";
const S_ROY_CHT_LS: &str = "pr_mf_rycl";
const S_ROY_CHT_DS: &str = "pr_mf_rycd";
const S_ROY_CRED: &str = "pr_mf_rycr";

const S_SEP_HOST: &str = "pr_mf_sphs";
const S_SEP_READY: &str = "pr_mf_sprd";
const S_SEP_DONE: &str = "pr_mf_spdn";
const S_SEP_CHT_DS: &str = "pr_mf_spcd";
const S_SEP_CHT_LS: &str = "pr_mf_spcl";
const S_SEP_CRED: &str = "pr_mf_spcr";

const S_MND_HOST: &str = "pr_mf_mnhs";
const S_MND_TRUST: &str = "pr_mf_mntr";
const S_MND_REV: &str = "pr_mf_mnrv";
const S_MND_MST_OP: &str = "pr_mf_mnmo";
const S_MND_DONE: &str = "pr_mf_mndn";
const S_MND_TAC: &str = "pr_mf_mntc";

const S_DAN_HOST: &str = "pr_mf_dnhs";
const S_DAN_TRUST: &str = "pr_mf_dntr";
const S_DAN_REV: &str = "pr_mf_dnrv";
const S_DAN_LOG_OP: &str = "pr_mf_dnlo2";
const S_DAN_DONE: &str = "pr_mf_dndn";
const S_DAN_AUDIT: &str = "pr_mf_dnau";
const S_DAN_CRED: &str = "pr_mf_dncr";

// Dialogue actions (<= 16 lowercase ASCII bytes)
const S_ACT_EX_FAV: &str = "pr_mf_a_exf";
const S_ACT_EX_DS: &str = "pr_mf_a_exd";
const S_ACT_EX_PR: &str = "pr_mf_a_exp";
const S_ACT_EX_LEAK: &str = "pr_mf_a_exl";
const S_ACT_EX_HI: &str = "pr_mf_a_exh";
const S_ACT_EXK_FGT: &str = "pr_mf_a_ekf";
const S_ACT_EXK_DS: &str = "pr_mf_a_ekd";
const S_ACT_EXK_PR: &str = "pr_mf_a_ekp";

const S_ACT_REF_AID: &str = "pr_mf_a_rfa";
const S_ACT_REF_SNT: &str = "pr_mf_a_rfs";
const S_ACT_REF_EXT: &str = "pr_mf_a_rfx";
const S_ACT_REF_NET: &str = "pr_mf_a_rfn";
const S_ACT_REF_EV: &str = "pr_mf_a_rfe";

const S_ACT_SER_TAC: &str = "pr_mf_a_srt";
const S_ACT_SER_PAY: &str = "pr_mf_a_srp";
const S_ACT_SER_LS: &str = "pr_mf_a_srl";
const S_ACT_SER_DS: &str = "pr_mf_a_srd";
const S_ACT_SER_PR: &str = "pr_mf_a_srx";
const S_ACT_SER_ARM: &str = "pr_mf_a_sra";

const S_ACT_HUT_PRS: &str = "pr_mf_a_htr";
const S_ACT_HUT_BND: &str = "pr_mf_a_htb";
const S_ACT_HUT_LS: &str = "pr_mf_a_htl";
const S_ACT_HUT_DS: &str = "pr_mf_a_htd";
const S_ACT_HUT_PR: &str = "pr_mf_a_htp";

const S_ACT_ROY_CHT: &str = "pr_mf_a_ryc";
const S_ACT_ROY_LS: &str = "pr_mf_a_ryl";
const S_ACT_ROY_PR: &str = "pr_mf_a_ryp";
const S_ACT_ROY_AID: &str = "pr_mf_a_rya";

const S_ACT_SEP_CHT: &str = "pr_mf_a_spc";
const S_ACT_SEP_DS: &str = "pr_mf_a_spd";
const S_ACT_SEP_PR: &str = "pr_mf_a_spp";
const S_ACT_SEP_AID: &str = "pr_mf_a_spa";

const S_ACT_MND_TAC: &str = "pr_mf_a_mnt";
const S_ACT_MND_LS: &str = "pr_mf_a_mnl";
const S_ACT_MND_DS: &str = "pr_mf_a_mnd";
const S_ACT_MND_PR: &str = "pr_mf_a_mnp";
const S_ACT_MND_BSK: &str = "pr_mf_a_mnb";

const S_ACT_DAN_AUD: &str = "pr_mf_a_dna";
const S_ACT_DAN_PAY: &str = "pr_mf_a_dnc";
const S_ACT_DAN_LS: &str = "pr_mf_a_dnl";
const S_ACT_DAN_DS: &str = "pr_mf_a_dnd";
const S_ACT_DAN_PR: &str = "pr_mf_a_dnp";
const S_ACT_DAN_APX: &str = "pr_mf_a_dnx";

// Wave 5 paired WIS/INT Socratic Cycle conditionals (<= 16 lowercase ASCII bytes)
const S_W5_EX_WIS: &str = "pr_mf_w5exw";
const S_W5_EX_INT: &str = "pr_mf_w5exi";
const S_W5_EXK_WIS: &str = "pr_mf_w5ekw";
const S_W5_RF_WIS: &str = "pr_mf_w5rfw";
const S_W5_RF_INT: &str = "pr_mf_w5rfi";
const S_W5_SR_WIS: &str = "pr_mf_w5srw";
const S_W5_SR_INT: &str = "pr_mf_w5sri";
const S_W5_HT_WIS: &str = "pr_mf_w5htw";
const S_W5_HT_INT: &str = "pr_mf_w5hti";
const S_W5_RY_WIS: &str = "pr_mf_w5ryw";
const S_W5_RY_INT: &str = "pr_mf_w5ryi";
const S_W5_SP_WIS: &str = "pr_mf_w5spw";
const S_W5_SP_INT: &str = "pr_mf_w5spi";
const S_W5_MN_WIS: &str = "pr_mf_w5mnw";
const S_W5_MN_INT: &str = "pr_mf_w5mni";
const S_W5_DN_WIS: &str = "pr_mf_w5dnw";
const S_W5_DN_INT: &str = "pr_mf_w5dni";

// Wave 5 Escape-safe WIS/INT Socratic Cycle commit actions (<= 16 lowercase ASCII bytes)
const S_A_W5_EXW: &str = "pr_mf_a_w5ew";
const S_A_W5_EXI: &str = "pr_mf_a_w5ei";
const S_A_W5_EKW: &str = "pr_mf_a_w5kw";
const S_A_W5_RFW: &str = "pr_mf_a_w5rw";
const S_A_W5_RFI: &str = "pr_mf_a_w5ri";
const S_A_W5_SRW: &str = "pr_mf_a_w5sw";
const S_A_W5_SRI: &str = "pr_mf_a_w5si";
const S_A_W5_HTW: &str = "pr_mf_a_w5hw";
const S_A_W5_HTI: &str = "pr_mf_a_w5hi";
const S_A_W5_RYW: &str = "pr_mf_a_w5yw";
const S_A_W5_RYI: &str = "pr_mf_a_w5yi";
const S_A_W5_SPW: &str = "pr_mf_a_w5pw";
const S_A_W5_SPI: &str = "pr_mf_a_w5pi";
const S_A_W5_MNW: &str = "pr_mf_a_w5mw";
const S_A_W5_MNI: &str = "pr_mf_a_w5mi";
const S_A_W5_DNW: &str = "pr_mf_a_w5dw";
const S_A_W5_DNI: &str = "pr_mf_a_w5di";

const ALL_MID_GLOBALS: [&str; 4] = [
    GLOBAL_MID_FAC_A,
    GLOBAL_MID_FAC_B,
    GLOBAL_CYCLE_MASK_A,
    GLOBAL_W5_WISINT_M,
];

const ALL_MID_RESREFS_1: [&str; 57] = [
    JRL_MID_NAR,
    JRL_MID_OND,
    JRL_MID_DAN,
    "pr_mf_exch_h",
    "pr_mf_exch_k",
    "pr_mf_exch_e1",
    "pr_mf_exch_e2",
    "pr_mf_ref_b",
    "pr_mf_ser_q",
    "pr_mf_hutt_f",
    "pr_mf_ond_r",
    "pr_mf_ond_s",
    "pr_mf_mand_m",
    "pr_mf_dan_r",
    DLG_EXCH_SUMMIT,
    DLG_EXCH_REVENGE,
    DLG_REF_BROKER,
    DLG_SER_MUSTER,
    DLG_HUTT_PACT,
    DLG_OND_ROYAL,
    DLG_OND_SEPAR,
    DLG_MANDO_MUSTER,
    DLG_DAN_LOGISTICS,
    S_OBJ_EXCH_H,
    S_OBJ_EXCH_K,
    S_OBJ_REF_B,
    S_OBJ_SER_Q,
    S_OBJ_HUTT_F,
    S_OBJ_OND_R,
    S_OBJ_OND_S,
    S_OBJ_MANDO,
    S_OBJ_DAN_R,
    S_EX_TRUST,
    S_EX_BURN,
    S_EX_SUM_OPEN,
    S_EX_SUM_DONE,
    S_EX_HI_OPEN,
    S_EX_H_PERS,
    S_EX_K_INT,
    S_EX_K_PERS,
    S_EX_K_DONE,
    S_REF_HOST,
    S_REF_TRUST,
    S_REF_EVAC_OK,
    S_REF_NET_OP,
    S_REF_DONE,
    S_REF_AWR,
    S_REF_CRED,
    S_SER_HOST,
    S_SER_TRUST,
    S_SER_ARMS_OK,
    S_SER_MST_OP,
    S_SER_DONE,
    S_SER_INT,
    S_SER_CRED,
    S_HUT_HOST,
    S_HUT_READY,
];

const ALL_MID_RESREFS_2: [&str; 60] = [
    S_HUT_DONE,
    S_HUT_PERS,
    S_HUT_CRED,
    S_ROY_HOST,
    S_ROY_READY,
    S_ROY_DONE,
    S_ROY_CHT_LS,
    S_ROY_CHT_DS,
    S_SEP_HOST,
    S_SEP_READY,
    S_SEP_DONE,
    S_SEP_CHT_DS,
    S_SEP_CHT_LS,
    S_MND_HOST,
    S_MND_TRUST,
    S_MND_REV,
    S_MND_MST_OP,
    S_MND_DONE,
    S_MND_TAC,
    S_DAN_HOST,
    S_DAN_TRUST,
    S_DAN_REV,
    S_DAN_LOG_OP,
    S_DAN_DONE,
    S_DAN_AUDIT,
    S_DAN_CRED,
    S_ACT_EX_FAV,
    S_ACT_EX_DS,
    S_ACT_EX_PR,
    S_ACT_EX_LEAK,
    S_ACT_EX_HI,
    S_ACT_EXK_FGT,
    S_ACT_EXK_DS,
    S_ACT_EXK_PR,
    S_ACT_REF_AID,
    S_ACT_REF_SNT,
    S_ACT_REF_EXT,
    S_ACT_REF_NET,
    S_ACT_REF_EV,
    S_ACT_SER_TAC,
    S_ACT_SER_PAY,
    S_ACT_SER_LS,
    S_ACT_SER_DS,
    S_ACT_SER_PR,
    S_ACT_SER_ARM,
    S_ACT_HUT_BND,
    S_ACT_HUT_LS,
    S_ACT_HUT_DS,
    S_ACT_HUT_PR,
    S_ACT_ROY_CHT,
    S_ACT_ROY_LS,
    S_ACT_ROY_PR,
    S_ACT_ROY_AID,
    S_ACT_SEP_CHT,
    S_ACT_SEP_DS,
    S_ACT_SEP_PR,
    S_ACT_SEP_AID,
    S_ACT_MND_TAC,
    S_ACT_MND_LS,
    S_ACT_MND_DS,
];

const ALL_MID_RESREFS_3: [&str; 45] = [
    S_ROY_CRED,
    S_SEP_CRED,
    S_ACT_HUT_PRS,
    S_ACT_MND_PR,
    S_ACT_MND_BSK,
    S_ACT_DAN_AUD,
    S_ACT_DAN_PAY,
    S_ACT_DAN_LS,
    S_ACT_DAN_DS,
    S_ACT_DAN_PR,
    S_ACT_DAN_APX,
    S_W5_EX_WIS,
    S_W5_EX_INT,
    S_W5_EXK_WIS,
    S_W5_RF_WIS,
    S_W5_RF_INT,
    S_W5_SR_WIS,
    S_W5_SR_INT,
    S_W5_HT_WIS,
    S_W5_HT_INT,
    S_W5_RY_WIS,
    S_W5_RY_INT,
    S_W5_SP_WIS,
    S_W5_SP_INT,
    S_W5_MN_WIS,
    S_W5_MN_INT,
    S_W5_DN_WIS,
    S_W5_DN_INT,
    S_A_W5_EXW,
    S_A_W5_EXI,
    S_A_W5_EKW,
    S_A_W5_RFW,
    S_A_W5_RFI,
    S_A_W5_SRW,
    S_A_W5_SRI,
    S_A_W5_HTW,
    S_A_W5_HTI,
    S_A_W5_RYW,
    S_A_W5_RYI,
    S_A_W5_SPW,
    S_A_W5_SPI,
    S_A_W5_MNW,
    S_A_W5_MNI,
    S_A_W5_DNW,
    S_A_W5_DNI,
];

// Compile-time invariants: every global <= 21 ASCII bytes; every ResRef/tag/script <= 16 lowercase ASCII bytes.
const _: () = {
    let mut i = 0;
    while i < ALL_MID_GLOBALS.len() {
        let b = ALL_MID_GLOBALS[i].as_bytes();
        assert!(b.len() <= 21);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            j += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < ALL_MID_RESREFS_1.len() {
        let b = ALL_MID_RESREFS_1[k].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        k += 1;
    }
    let mut m = 0;
    while m < ALL_MID_RESREFS_2.len() {
        let b = ALL_MID_RESREFS_2[m].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        m += 1;
    }
    let mut n = 0;
    while n < ALL_MID_RESREFS_3.len() {
        let b = ALL_MID_RESREFS_3[n].as_bytes();
        assert!(b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii() && !b[j].is_ascii_uppercase());
            j += 1;
        }
        n += 1;
    }
};

// ====================================================================================================
// Walkmesh-Verified Spawn Coordinates (Verified Clear of Retail .git AND Phase A/B/C/D Spawns!)
// ====================================================================================================

/// `301nar` Promenade (`301nard`, 6.1 m clear): Exchange Power-Vacuum Summit Handler Vossk Dal.
pub const POS_301_EXCH_HANDLER: [f32; 3] = [9.38, 19.42, 9.6657];
pub const YAW_301_EXCH_HANDLER: f32 = -2.20;

/// `301nar` Landing Pad approach (`301nara`, 16.1 m clear): Citadel-Revenge Exchange Hit Squad!
pub const POS_301_EXCH_KILLER: [f32; 3] = [-100.44, 26.36, 9.6654];
pub const YAW_301_EXCH_KILLER: f32 = 3.14;
pub const POS_301_EXCH_ENF1: [f32; 3] = [-102.44, 28.10, 9.6654];
pub const POS_301_EXCH_ENF2: [f32; 3] = [-102.44, 24.60, 9.6654];

/// `302nar` Refugee Quad (`room 18`, 5.88 m clear): Refugees Underground Broker Sera-Lin.
pub const POS_302_REF_BROKER: [f32; 3] = [-26.00, 118.00, 7.2000];
pub const YAW_302_REF_BROKER: f32 = -0.35;

/// `302nar` Serocco Sector (`room 17`, 7.77 m clear): Serocco Veteran Quartermaster Brenn Tor.
pub const POS_302_SER_QUARTER: [f32; 3] = [44.00, 91.00, 7.2000];
pub const YAW_302_SER_QUARTER: f32 = 2.60;

/// `303nar` Docks Vogga Corridor (`303narr`, 6.2 m clear): Hutt Cartel Factor Grakk Voss.
pub const POS_303_HUTT_FACTOR: [f32; 3] = [52.18, 1.09, 8.6428];
pub const YAW_303_HUTT_FACTOR: f32 = 1.57;

/// `502ond` Iziz North Palace Approach (`room 1`, 8.26 m clear): Royalist Captain Taren Hal.
pub const POS_502_OND_ROYAL: [f32; 3] = [-5.68, 15.26, 9.9962];
pub const YAW_502_OND_ROYAL: f32 = -0.80;

/// `502ond` Iziz East Merchant Quarter (`502ondb`, 10.4 m clear): Separatist Major Korv Vex.
pub const POS_502_OND_SEPAR: [f32; 3] = [39.10, -3.23, 9.9947];
pub const YAW_502_OND_SEPAR: f32 = 2.35;

/// `401dxn` Dxun Jungle Clearing (`401dxne`, 10.9 m clear): Clan Ordo Muster-Marshal Keldar Ordo.
pub const POS_401_MANDO_MUSTER: [f32; 3] = [22.22, -105.35, 64.2523];
pub const YAW_401_MANDO_MUSTER: f32 = -2.40;

/// `601dan` Khoonda Courtyard (`room 2`, 4.91 m clear): Republic Logistics Officer Lt. Maris Tane.
pub const POS_601_DAN_LOGISTICS: [f32; 3] = [322.00, 116.00, 6.7830];
pub const YAW_601_DAN_LOGISTICS: f32 = -1.57;

// Verified retail `appearance.2da` rows
const APP_EXCH_HANDLER: u16 = 659; // Rugged syndicate male
const APP_EXCH_KILLER: u16 = 464; // Trandoshan bounty assassin
const APP_EXCH_ENFORCER: u16 = 659; // Exchange heavy enforcer
const APP_REF_BROKER: u16 = 270; // Female Twi'lek broker
const APP_SER_QUARTER: u16 = 474; // Veteran human mercenary
const APP_HUTT_FACTOR: u16 = 537; // Quarren cartel factor
const APP_OND_ROYAL: u16 = 472; // Onderon officer
const APP_OND_SEPAR: u16 = 474; // Separatist officer
const APP_MANDO_MUSTER: u16 = 352; // Mandalorian Neo-Crusader
const APP_DAN_LOGISTICS: u16 = 480; // Republic officer

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

/// `skills.2da` indices: `0=ComputerUse`, `3=Awareness`, `4=Persuade`.
const SKILL_COMPUTER_USE: u8 = 0;
const SKILL_AWARENESS: u8 = 3;
const SKILL_PERSUADE: u8 = 4;

/// `tsl-world` `CreatureStats::abilities[]` indices (`[Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5]`).
const GFF_ABILITY_INT: usize = 2;
const GFF_ABILITY_WIS: usize = 3;
const ITEM_PROP_ABILITY_BONUS: u16 = 0;
const NW_ABILITY_INT_SUBTYPE: u16 = 3;
const NW_ABILITY_WIS_SUBTYPE: u16 = 4;

/// Verified retail reward item templates (with safe fallback tags if a template is absent in synthetic tests).
const ITEM_EXCH_REVERED: &str = "a_belt_15";
const ITEM_SEROCCO_ARMS: &str = "a_gloves_14";
const ITEM_MANDO_BESKAR: &str = "a_gloves_19";

// ====================================================================================================
// Cross-Module Midgame Faction Summary (Readable by Resonance & Telos Palindrome Modules)
// ====================================================================================================

/// Pure-Rust snapshot of all midgame planetary faction pacts & unlocks for downstream systems
/// (`resonance_cascades.rs` and `telos_palindrome.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidgameFactionSummary {
    pub exchange_summit_done: bool,
    pub exchange_revenge_resolved: bool,
    pub exchange_revered_assets: bool,
    pub refugees_network_unlocked: bool,
    pub refugees_evac_corridor: bool,
    pub serocco_muster_signed: bool,
    pub serocco_surplus_arms_claimed: bool,
    pub hutt_fuel_pact_sealed: bool,
    pub onderon_royalists_backed: bool,
    pub onderon_separatists_backed: bool,
    pub onderon_charter_acknowledged: bool,
    pub mandalorian_ravager_muster: bool,
    pub mandalorian_beskar_claimed: bool,
    pub republic_khoonda_logistics: bool,
    pub republic_onasi_cipher: bool,
}

impl MidgameFactionSummary {
    /// Total count of active late-game Palindrome assets secured across midgame hubs (`0..=9`).
    pub const fn palindrome_asset_count(self) -> u8 {
        (self.exchange_revered_assets as u8)
            + (self.refugees_evac_corridor as u8)
            + (self.serocco_muster_signed as u8)
            + (self.hutt_fuel_pact_sealed as u8)
            + (self.onderon_royalists_backed as u8)
            + (self.onderon_separatists_backed as u8)
            + (self.mandalorian_ravager_muster as u8)
            + (self.republic_khoonda_logistics as u8)
            + (self.republic_onasi_cipher as u8)
    }
}

/// Engine-portable pure-core decoder turning `(PR_MID_FAC_A, PR_MID_FAC_B)` bitmasks into a
/// [`MidgameFactionSummary`] snapshot with zero `Runner` coupling.
pub const fn summary_from_masks(a: u8, b: u8) -> MidgameFactionSummary {
    MidgameFactionSummary {
        exchange_summit_done: (a & MID_A_EXCH_SUMMIT_DONE) != 0,
        exchange_revenge_resolved: (a & MID_A_EXCH_REVENGE_BEAT) != 0,
        exchange_revered_assets: (a & MID_A_EXCH_CONTRACT_HI) != 0,
        refugees_network_unlocked: (a & MID_A_REF_BROKER_DONE) != 0,
        refugees_evac_corridor: (a & MID_A_REF_EVAC_CORRIDOR) != 0,
        serocco_muster_signed: (a & MID_A_SER_MUSTER_DONE) != 0,
        serocco_surplus_arms_claimed: (a & MID_A_SER_SURPLUS_ARMS) != 0,
        hutt_fuel_pact_sealed: (a & MID_A_HUTT_FUEL_PACT) != 0,
        onderon_royalists_backed: (b & MID_B_OND_ROY_BACKED) != 0,
        onderon_separatists_backed: (b & MID_B_OND_SEP_BACKED) != 0,
        onderon_charter_acknowledged: (b & MID_B_OND_CHARTER_ACK) != 0,
        mandalorian_ravager_muster: (b & MID_B_MANDO_MUSTER) != 0,
        mandalorian_beskar_claimed: (b & MID_B_MANDO_BESKAR) != 0,
        republic_khoonda_logistics: (b & MID_B_DAN_KHOONDA_LOG) != 0,
        republic_onasi_cipher: (b & MID_B_DAN_REPUB_APEX) != 0,
    }
}

/// Engine-portable pure-core eligibility predicate for unlocking Citadel refugee evacuation routes.
pub const fn refugee_evac_eligible(rep: i8, favor: i32) -> bool {
    rep >= TIER_REVERED_MIN || (rep >= UNLOCK_TIER_TRUSTED_CONTENT && favor >= 2)
}

pub fn midgame_faction_summary(runner: &Runner) -> MidgameFactionSummary {
    summary_from_masks(
        read_raw_u8(runner, GLOBAL_MID_FAC_A),
        read_raw_u8(runner, GLOBAL_MID_FAC_B),
    )
}

// ====================================================================================================
// State, Stats, Credits, Items & Journal Helpers
// ====================================================================================================

pub fn ensure_globals(runner: &mut Runner) {
    faction_bridge::ensure_globals(runner);
    for key in ALL_MID_GLOBALS {
        let bytes = key.as_bytes();
        if globals::find(&runner.server.globals, bytes).is_none() {
            let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
        }
    }
}

fn active_module_lower(runner: &Runner) -> String {
    let m = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
}

fn mask_a(runner: &Runner) -> u8 {
    read_raw_u8(runner, GLOBAL_MID_FAC_A)
}

fn mask_b(runner: &Runner) -> u8 {
    read_raw_u8(runner, GLOBAL_MID_FAC_B)
}

fn set_bit_a(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = mask_a(runner);
    if (cur & bit) != 0 {
        return false;
    }
    write_raw_u8(runner, GLOBAL_MID_FAC_A, cur | bit);
    true
}

fn set_bit_b(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = mask_b(runner);
    if (cur & bit) != 0 {
        return false;
    }
    write_raw_u8(runner, GLOBAL_MID_FAC_B, cur | bit);
    true
}

fn w5_mask(runner: &Runner) -> u8 {
    read_raw_u8(runner, GLOBAL_W5_WISINT_M)
}

fn set_w5_bit(runner: &mut Runner, bit: u8) -> bool {
    ensure_globals(runner);
    let cur = w5_mask(runner);
    if (cur & bit) != 0 {
        return false;
    }
    write_raw_u8(runner, GLOBAL_W5_WISINT_M, cur | bit);
    true
}

fn set_cycle_a_bit(runner: &mut Runner, bit: u8) {
    ensure_globals(runner);
    let cur = read_raw_u8(runner, GLOBAL_CYCLE_MASK_A);
    if (cur & bit) == 0 {
        write_raw_u8(runner, GLOBAL_CYCLE_MASK_A, cur | bit);
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_w5_cycle_deduction(
    runner: &mut Runner,
    owner: u32,
    w5_bit: u8,
    cycle_a_bit: u8,
    use_wis: bool,
    dc: i32,
    faction: FactionId,
    rep_delta: i8,
    notice: &str,
    xp: i32,
) {
    let score = if use_wis {
        speaker_effective_wis(runner)
    } else {
        speaker_effective_int(runner)
    };
    if score < dc {
        return;
    }
    if set_w5_bit(runner, w5_bit) {
        set_cycle_a_bit(runner, cycle_a_bit);
        adjust_rep_with_notice(runner, faction, rep_delta, notice);
        award_xp(runner, owner, xp);
    }
}

fn active_speaker(runner: &Runner) -> Option<u32> {
    let controlled = runner.server.party.controlled_creature();
    if runner.creature_of(controlled).is_some() {
        Some(controlled)
    } else {
        crate::disturbances::exile_pc(runner)
    }
}

fn speaker_effective_ability(runner: &Runner, gff_idx: usize, nw_subtype: u16) -> i32 {
    const EFFECT_ABILITY_INCREASE: u16 = 36;
    const EFFECT_ABILITY_DECREASE: u16 = 37;
    let Some(s) = active_speaker(runner) else {
        return 0;
    };
    let Some(c) = runner.creature_of(s) else {
        return 0;
    };
    let nw_ability = i32::from(nw_subtype);
    let mut effect_delta = 0i32;
    let mut has_effect_bonus = false;
    for ef in &c.data.effects {
        if ef.kind == EFFECT_ABILITY_INCREASE && ef.int(0) == nw_ability {
            effect_delta += ef.int(1);
            has_effect_bonus = true;
        } else if ef.kind == EFFECT_ABILITY_DECREASE && ef.int(0) == nw_ability {
            effect_delta -= ef.int(1);
        }
    }
    let mut unhydrated_item_delta = 0i32;
    if !has_effect_bonus {
        for (_, item) in &c.data.equipment {
            for prop in &item.properties[0] {
                if prop.kind == ITEM_PROP_ABILITY_BONUS && prop.subtype == nw_subtype {
                    unhydrated_item_delta += i32::from(prop.cost_value);
                }
            }
        }
    }
    let has_races = runner
        .server
        .rules
        .rule_tables
        .as_ref()
        .is_some_and(|t| !t.races.is_empty());
    if has_races
        && let Some(crate::script::Answer::Push(vals)) = crate::creature_stats::answer(
            runner,
            s,
            "GetAbilityScore",
            &[Value::Object(s), Value::Int(nw_ability), Value::Int(0)],
        )
        && let Some(Value::Int(score)) = vals.first()
    {
        return score + unhydrated_item_delta;
    }
    i32::from(c.data.stats.abilities[gff_idx]) + effect_delta + unhydrated_item_delta
}

pub fn speaker_effective_int(runner: &Runner) -> i32 {
    speaker_effective_ability(runner, GFF_ABILITY_INT, NW_ABILITY_INT_SUBTYPE)
}

pub fn speaker_effective_wis(runner: &Runner) -> i32 {
    speaker_effective_ability(runner, GFF_ABILITY_WIS, NW_ABILITY_WIS_SUBTYPE)
}

pub fn speaker_effective_skill(runner: &mut Runner, skill: u8) -> i32 {
    use tsl_world::rules::Rules as _;
    let Some(s) = active_speaker(runner) else {
        return 0;
    };
    let has_skills_2da = runner
        .server
        .rules
        .rule_tables()
        .is_some_and(|t| usize::from(skill) < t.skills.len());
    let rank = if has_skills_2da {
        crate::bench::skill_rank(runner, s, skill)
    } else {
        crate::bench::rank(runner, s, skill)
    };
    i32::from(rank)
}

fn pc_credits(runner: &Runner) -> u32 {
    if let Some(table) = runner.server.party.table.as_ref() {
        return table.credits.max(0) as u32;
    }
    crate::disturbances::exile_pc(runner)
        .and_then(|pc| runner.creature_of(pc))
        .map_or(0, |c| c.data.gold)
}

fn spend_credits(runner: &mut Runner, cost: u32) -> bool {
    if pc_credits(runner) < cost {
        return false;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        table.credits = table.credits.saturating_sub(i64::from(cost));
        return true;
    }
    if let Some(pc) = crate::disturbances::exile_pc(runner)
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
    {
        c.data.gold = c.data.gold.saturating_sub(cost);
        return true;
    }
    false
}

fn award_credits(runner: &mut Runner, owner: u32, credits: i32) {
    if credits <= 0 {
        return;
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        table.credits = table.credits.saturating_add(i64::from(credits));
        runner.server.summary_events.push((1, credits as u32));
        return;
    }
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "GiveGoldToCreature",
        &[Value::Object(pc), Value::Int(credits)],
        owner,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
    {
        c.data.gold = c.data.gold.saturating_add(credits as u32);
    }
}

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(pc), Value::Int(xp)], owner);
}

fn shift_alignment(runner: &mut Runner, owner: u32, align: i32, amount: i32) {
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[Value::Object(pc), Value::Int(align), Value::Int(amount), Value::Int(0)],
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

fn set_journal_state(runner: &mut Runner, plot: &str, state: i32, done: bool) {
    let _ = runner.engine_call(
        "AddJournalQuestEntry",
        &[Value::String(plot.to_string()), Value::Int(state), Value::Int(1)],
        0,
    );
    let plot_exo = Some(plot.as_bytes().to_vec());
    if let Some(idx) = runner.server.party.journal.find(&plot_exo) {
        if runner.server.party.journal.entries[idx].state < state {
            runner.server.party.journal.entries[idx].state = state;
        }
        if done {
            runner.server.party.journal.entries[idx].flags |= tsl_journal::flag::END;
        }
    }
    if let Some(table) = runner.server.party.table.as_mut() {
        if let Some(entry) = table
            .journal
            .iter_mut()
            .find(|e| e.plot_id.eq_ignore_ascii_case(plot))
        {
            if entry.state < i64::from(state) {
                entry.state = i64::from(state);
            }
        } else {
            table.journal.push(tsl_formats::save::party::JournalEntry {
                plot_id: plot.to_string(),
                state: i64::from(state),
                date: 0,
                time: 0,
            });
        }
    }
}

/// Resolves custom Journal entries for midgame planetary faction hubs (pure ASCII, zero raw IDs).
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if plot_id.eq_ignore_ascii_case(JRL_MID_NAR) {
        let (body, done) = match state {
            10 => (
                "Word of your conduct on Citadel Station has reached the Smuggler's Moon. Exchange \
                 handlers on the Promenade, Refugee brokers and Serocco veterans in the Refugee \
                 Quad, and Hutt Cartel factors along the Docks are all weighing what your standing \
                 is worth.",
                false,
            ),
            20 => (
                "You survived or settled the Exchange retaliation contract sent from Telos over \
                 your actions on Citadel Station. The syndicate knows you are no longer an easy \
                 bounty.",
                false,
            ),
            30.. => (
                "You have leveraged your standing across Nar Shaddaa's underworld, refugee networks, \
                 and Hutt shipping corridors, turning fragmented alliances into real leverage over \
                 Telos's future.",
                true,
            ),
            _ => return None,
        };
        return Some(("Nar Shaddaa Faction Currents", body, done, PLANET_NAR_SHADDAA));
    }
    if plot_id.eq_ignore_ascii_case(JRL_MID_OND) {
        let (body, done) = match state {
            10 => (
                "Across Iziz's Merchant Quarter and the jungles of Dxun, Royalist officers, \
                 Separatist blockade coordinators, and Clan Ordo Mandalorians are watching how your \
                 standing and earlier Telos charter decisions align with the coming war.",
                false,
            ),
            30.. => (
                "Your compacts in the Onderon system and on Dxun have secured decisive military \
                 and orbital backing -- cruiser escorts, blockade runners, or Clan Ordo boarding \
                 wings ready when the crisis closes back on Telos.",
                true,
            ),
            _ => return None,
        };
        let planet = if state >= 25 { PLANET_DXUN } else { PLANET_ONDERON };
        return Some(("Onderon & Dxun Faction Compacts", body, done, planet));
    }
    if plot_id.eq_ignore_ascii_case(JRL_MID_DAN) {
        let (body, done) = match state {
            10 => (
                "Outside Khoonda on Dantooine, Republic logistics officers are struggling to hold \
                 the Outer Rim supply chain together against mercenaries and collapsing hyperlanes.",
                false,
            ),
            30.. => (
                "You secured Republic logistics and fleet dispatch coordination through Khoonda, \
                 strengthening Admiral Onasi's readiness and Citadel Station's orbital lifeline.",
                true,
            ),
            _ => return None,
        };
        return Some(("Khoonda Republic Logistics", body, done, PLANET_DANTOOINE));
    }
    None
}

// ====================================================================================================
// Dialogue Builder Helpers (Pure ASCII)
// ====================================================================================================

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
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

fn node(text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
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
        links,
        link_count,
        source: 0,
    }
}

/// Rule 10 bespoke Orpheus-3B voiced entry node (`no_vo: 0`, `sound_exists: 1`, `wait_flags: 2`).
fn entry_node_vo(text: &str, script: &str, vo: &str, links: Vec<Link>) -> Node {
    let mut n = node(text, script, links);
    n.wait_flags = 2;
    n.no_vo = 0;
    n.sound = res(vo);
    n.sound_exists = 1;
    n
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

// ====================================================================================================
// 1. Nar Shaddaa -- Exchange Power-Vacuum Summit & Citadel-Revenge Hit Squad (`301nar`)
// ====================================================================================================

pub fn build_exchange_summit_dlg() -> Dlg {
    let entries = vec![
        // E0: Summit settled on Exchange-friendly terms (also exposes Revered dock-asset upgrade)
        node(
            "The Nar Shaddaa books are settled under your seal. Privateer skiffs and dock mines \
             stand on cold alert whenever Citadel Station's orbital lanes heat up.",
            "",
            vec![
                link(3, S_EX_HI_OPEN),
                link(7, S_W5_EX_WIS),
                link(8, S_W5_EX_INT),
                rlink(6),
            ],
        ),
        // E1: Trusted (+25+) opening -- Summit available or Revered dock compact available
        node(
            "Vossk Dal, Exchange regional ledger-keeper. Your record on Citadel Station earned you \
             a seat before Visquis finishes pricing his bounties. Two Nar Shaddaa cells are losing \
             credits over the Telos shipping gap, and the Overseer wants one seal closing the books.",
            "",
            vec![
                link(0, S_EX_SUM_OPEN),
                link(1, S_EX_SUM_OPEN),
                link(2, S_EX_SUM_OPEN),
                link(3, S_EX_HI_OPEN),
                link(7, S_W5_EX_WIS),
                link(8, S_W5_EX_INT),
                rlink(6),
            ],
        ),
        // E2: Below Trusted (< +25) -- cold assessment, one earned audit favor
        node(
            "Vossk Dal. Until your syndicate standing reaches Trusted, the power-vacuum summit \
             stays sealed. Prove you know how these docks work first -- an outer-ring freighter \
             defaulted on port tariffs, and I need a sharp tongue to collect their bond.",
            "",
            vec![
                link(4, S_EX_H_PERS),
                link(7, S_W5_EX_WIS),
                link(8, S_W5_EX_INT),
                rlink(5),
                rlink(6),
            ],
        ),
        // E3: Resolution confirmation
        node(
            "Clean ink. The syndicate remembers hands that move credits without shaking the moon \
             down around our ears. When the Outer Rim starts burning again, Exchange freight lanes \
             will remember your name.",
            "",
            vec![link(3, S_EX_HI_OPEN), rlink(6)],
        ),
        // E4: Double-cross / leak to Refugees confirmation
        node(
            "Dal's datapad chimes with a broadcast breach across the Refugee Quad. 'You just \
             burned beskar-grade syndicate credit for starving squatters. Move fast, Exile -- the \
             Exchange does not misplace a debt twice.'",
            "",
            vec![rlink(6)],
        ),
        // E5: Revered (+50) Apex Syndicate Dock Assets confirmation
        node(
            "Revered standing buys more than discounts -- it buys silent fleets. Take this \
             syndicate reserve belt, and know that Exchange proton-mine skiffs along the Telos \
             corridor answer your transponder when the sky breaks.",
            "",
            vec![rlink(6)],
        ),
        // E6: Post-leak / burned bridge greeting
        node(
            "Vossk Dal does not even glance up from his encrypted ledger. 'You burned your credit \
             with the Nar Shaddaa Exchange when you leaked our debt writs. Keep moving before my \
             docks forget how to stay polite.'",
            "",
            vec![rlink(6)],
        ),
        // E7: Wave 5 WIS 14 Socratic concession (Suffering-Echo beneath syndicate ledgers)
        entry_node_vo(
            "Dal's stylus freezes above the glass slate. For one unguarded second, the polished \
             bookkeeper looks tired to the bone. 'You hear it too, then. Every freighter docking \
             from the Rim brings more terrified faces, and our Overseers double the squeeze because \
             they feel something cold closing in behind the refugees.'",
            "",
            "pr_w5_mid01",
            vec![rlink(9), rlink(6)],
        ),
        // E8: Wave 5 INT 15 Socratic concession (Economic despair feedback Cycle)
        entry_node_vo(
            "Dal lets out a low, mirthless breath. 'Every war fills this moon with desperate labor, \
             our tariffs strip them bare, and the collapse they leave behind buys us another war ten \
             years later. Keep an eye that sharp, Exile -- you just read the Exchange's real balance \
             sheet.'",
            "",
            "pr_w5_mid02",
            vec![rlink(9), rlink(6)],
        ),
    ];
    let replies = vec![
        node(
            "[Dark Side -- Consolidate Cells] Fold both warring cells under my cut. Anyone skimming Telos freight answers to me or disappears into the airlock.",
            S_ACT_EX_DS,
            vec![rlink(3)],
        ),
        node(
            "[Undivided Conviction -- Shadow Leverage] Bind the Nar Shaddaa freight lanes to Citadel Station's survival. Dead worlds pay no tariffs.",
            S_ACT_EX_PR,
            vec![rlink(3)],
        ),
        node(
            "[Light Side -- Burn the Ledger] Copy the Exchange extortion ledgers and leak their debt writs straight to the Refugee Quad.",
            S_ACT_EX_LEAK,
            vec![rlink(4)],
        ),
        node(
            "[Revered Standing] Call in the syndicate's deep reserve -- commit Exchange dock-defense skiffs and mine layers to the Telos corridor.",
            S_ACT_EX_HI,
            vec![rlink(5)],
        ),
        node(
            "[Persuade 10] Give me the defaulting freighter's bond codes. I will extract the tariff without leaving bodies on the promenade.",
            S_ACT_EX_FAV,
            vec![rlink(3)],
        ),
        node(
            "I am not your collection clerk, Dal.",
            "",
            Vec::new(),
        ),
        node("[End conversation]", "", Vec::new()),
        node(
            "[Wisdom 14] Watch your own Overseers, Dal. Refugee passenger manifests from the Outer Rim have tripled this quarter, and your bosses are hiking dock extortion rates out of panic -- because they know something worse is driving those ships inward.",
            S_A_W5_EXW,
            vec![rlink(7)],
        ),
        node(
            "[Intelligence 15] Check ten years of Exchange port manifests: every Rim war dumps cheap desperate labor onto Nar Shaddaa, your debt tariffs strip them dry, and the destitute worlds they leave behind become recruitment grounds for the next war.",
            S_A_W5_EXI,
            vec![rlink(8)],
        ),
        node(
            "Let us return to your ledgers.",
            "",
            vec![
                link(6, S_EX_BURN),
                link(0, S_EX_SUM_DONE),
                link(1, S_EX_TRUST),
                rlink(2),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(6, S_EX_BURN),
            link(0, S_EX_SUM_DONE),
            link(1, S_EX_TRUST),
            rlink(2),
        ],
        entries,
        replies,
    )
}

pub fn build_exchange_revenge_dlg() -> Dlg {
    let entries = vec![
        // E0: Already resolved peacefully / intimidated
        node(
            "Varro keeps his hand clear of his disruptor. 'The Citadel writ is closed. Move on \
             before the rest of the landing slips take an interest.'",
            "",
            vec![rlink(4)],
        ),
        // E1: Citadel-Revenge Ambush opening (`Exchange <= -25`)
        node(
            "Stop there, Exile. Krel Varro -- collecting on an open Citadel Station blood writ. \
             You broke Exchange operations above Telos and walked straight down the Ebon Hawk ramp \
             expecting short memories; the syndicate pays double for a Jedi.",
            "",
            vec![
                rlink(0),
                link(1, S_EX_K_PERS),
                link(2, S_EX_K_INT),
                link(5, S_W5_EXK_WIS),
                rlink(3),
            ],
        ),
        // E2: Intimidated / coerced DS outcome
        node(
            "Varro's reptilian throat clicks as he checks the bounty feed you just spliced back \
             into his wrist-comm. 'Fine. Take the handler's dock cipher and choke on it. Tell \
             whoever is watching over Telos that my contract is void -- I am not dying for dead men \
             on Citadel Station.'",
            "",
            vec![rlink(4)],
        ),
        // E3: Purple / Undivided High-INT outcome
        node(
            "Varro lowers his sights after checking the bounty readout a second time. 'Telos was \
             not luck, was it? Keep your guard up, Exile -- the next hunter they send will shoot \
             first.'",
            "",
            vec![rlink(4)],
        ),
        // E4: Wave 5 WIS 14 outcome (Perceiving the moon's bleeding echo of violence)
        entry_node_vo(
            "Varro's grip twitches on his carbine as the landing-pad wind dies around both of you. \
             'You talk like a ghost from Malachor,' he hisses softly, letting the barrel drop. \
             'Dead men pay no bounties, and this whole moon already smells like a grave. Walk past \
             me before I remember why I took the writ.'",
            "",
            "pr_w5_mid03",
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        node(
            "Citadel Station was a warning. Draw your weapon and I will send the rest of the message in pieces.",
            S_ACT_EXK_FGT,
            Vec::new(),
        ),
        node(
            "[Persuade 12 -- Dark Side] Your employer on Telos is already finished, Varro. Hand over the dock bounty cipher right now, or I mount your skull on the landing rail.",
            S_ACT_EXK_DS,
            vec![rlink(2)],
        ),
        node(
            "[Intelligence 14 -- Undivided] Check your handler's payout ledger. The Exchange burned three times your bounty replacing the Citadel station crew you lost, and dead enforcers collect zero tariffs. Take your advance and walk.",
            S_ACT_EXK_PR,
            vec![rlink(3)],
        ),
        node(
            "Let us finish what started on Citadel Station.",
            S_ACT_EXK_FGT,
            Vec::new(),
        ),
        node("[Leave him to his thoughts]", "", Vec::new()),
        node(
            "[Wisdom 14 -- Undivided] Look at your own trigger hand, Varro -- you do not even expect your Citadel employer to stay alive long enough to pay the second half of that writ. You are risking your life for a dead ledger on a moon that buries its own hunters.",
            S_A_W5_EKW,
            vec![rlink(4)],
        ),
    ];
    wrap_dlg(vec![link(0, S_EX_K_DONE), rlink(1)], entries, replies)
}

// ====================================================================================================
// 2. Nar Shaddaa Refugee Quad -- Refugees Broker & Serocco Quartermaster (`302nar`)
// ====================================================================================================

pub fn build_refugee_broker_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Keep your distance. Every door in this quad already knows what you did to people with \
             nowhere left to run. Sera-Lin has no rumors, no shelter, and no mercy for syndicate \
             butchers.",
            "",
            vec![link(5, S_REF_NET_OP), rlink(6)],
        ),
        // E1: Broker network active (also exposes Revered/Trusted+30 Evac Corridor follow-up)
        node(
            "The quiet routes are mapped and our couriers know the Citadel distress frequencies by \
             heart. If the Sith ever reach Telos again, half the families on that ring will have a \
             door out because of you.",
            "",
            vec![
                link(3, S_REF_EVAC_OK),
                link(7, S_W5_RF_WIS),
                link(8, S_W5_RF_INT),
                rlink(6),
            ],
        ),
        // E2: Trusted (`>= +25`) opening -- Underground Broker + Evac Corridor
        node(
            "Step inside the bulkhead, Exile -- I am Sera-Lin. Word reached the quad that you \
             actually fight for displaced families instead of billing them. My couriers have two \
             assets credits cannot buy: eyes inside every dock bay, and quiet evacuation routes \
             back toward Telos.",
            "",
            vec![
                link(2, S_REF_NET_OP),
                link(3, S_REF_EVAC_OK),
                link(7, S_W5_RF_WIS),
                link(8, S_W5_RF_INT),
                rlink(6),
            ],
        ),
        // E3: Below Trusted (`< +25`) -- earn trust via genuine credits or Awareness
        node(
            "Sera-Lin. Names keep people alive here, so I do not trade mine to strangers. Fund a \
             clean med-ration crate or pull the Exchange informant tap off our water pipes, and the \
             underground will open its channels.",
            "",
            vec![
                link(0, S_REF_CRED),
                link(1, S_REF_AWR),
                link(7, S_W5_RF_WIS),
                link(8, S_W5_RF_INT),
                rlink(6),
            ],
        ),
        // E4: Confirmation
        node(
            "Sera-Lin tucks the encoded datachip behind her collar. 'Every dock rumor reaches the \
             Refugee Quad before sunrise. When you need eyes on the Outer Rim -- or families pulled \
             out of burning bulkheads -- we will be listening.'",
            "",
            vec![link(3, S_REF_EVAC_OK), rlink(6)],
        ),
        // E5: Brutal DS extortion outcome on Hostile path
        node(
            "Sera-Lin slides a tin of forged transit chits across the grate. 'Take it. Every war \
             leaves scavengers under different banners -- at least you do not pretend to be a \
             savior.'",
            "",
            vec![rlink(6)],
        ),
        // E6: Wave 5 WIS 14 concession (Suffering-Echo radiating from the Refugee Quad)
        entry_node_vo(
            "Sera-Lin lowers her gaze toward the crowded grates. 'Sometimes at night the quad goes \
             dead quiet, and you can feel the weight of fifty dead worlds pressing against the \
             bulkheads. I thought it was only exhaustion. If someone out in the dark is listening \
             to that misery, we need a way out before it answers back.'",
            "",
            "pr_w5_mid04",
            vec![rlink(9), rlink(6)],
        ),
        // E7: Wave 5 INT 15 concession (40-year refugee manifest Cycle)
        entry_node_vo(
            "Sera-Lin taps her datapad slowly, her lekku twitching in grim recognition. 'My mother \
             kept transit tallies from Exar Kun's war, and the dock stamps match mine almost to the \
             month -- bombardment, flight, debt, collapse, repeat. We are not living through an \
             aftermath, Exile. We are standing inside the gears.'",
            "",
            "pr_w5_mid05",
            vec![rlink(9), rlink(6)],
        ),
    ];
    let replies = vec![
        node(
            "[300 Credits -- Light Side] Take these credits for clean med-rations and water filters. Keep the children off Saquesh's ledger.",
            S_ACT_REF_AID,
            vec![rlink(4)],
        ),
        node(
            "[Awareness 10] Your third junction pipe has an Exchange micro-beacon clipped beneath the rust. Pull it and feed them false dock schedules.",
            S_ACT_REF_SNT,
            vec![rlink(4)],
        ),
        node(
            "[Trusted Standing] Open the Underground Broker network -- share your Force-sensitive rumors and dock surveillance with me.",
            S_ACT_REF_NET,
            vec![rlink(4)],
        ),
        node(
            "[Trusted / Revered Standing] Pre-stage emergency evacuation corridors and volunteer guides for Telos Citadel Station in case the Sith strike.",
            S_ACT_REF_EV,
            vec![rlink(4)],
        ),
        node("[Leave]", "", Vec::new()),
        node(
            "[Dark Side] Empty your pockets, broker. Fear keeps people quiet better than hope ever did.",
            S_ACT_REF_EXT,
            vec![rlink(5)],
        ),
        node("[Step back into the quad]", "", Vec::new()),
        node(
            "[Wisdom 14] Walk these corridors after curfew, Sera-Lin -- fifty dead worlds packed into one unlit deck, every family waiting for the next raid. Despair this concentrated draws predators in the dark, and someone beyond the Rim is already tracking it.",
            S_A_W5_RFW,
            vec![rlink(6)],
        ),
        node(
            "[Intelligence 15] Compare forty years of Nar Shaddaa port-authority dock stamps from Exar Kun through the Mandalorian Wars: every orbital bombardment drives survivors into this exact sector, where debt contracts harvest them before the next conflict breaks out.",
            S_A_W5_RFI,
            vec![rlink(7)],
        ),
        node(
            "Let us turn back to the quad's needs.",
            "",
            vec![
                link(0, S_REF_HOST),
                link(1, S_REF_DONE),
                link(2, S_REF_TRUST),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_REF_HOST),
            link(1, S_REF_DONE),
            link(2, S_REF_TRUST),
            rlink(3),
        ],
        entries,
        replies,
    )
}

pub fn build_serocco_muster_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Brenn Tor spits onto the deck plating and rests two scarred knuckles on his carbine. \
             'We survived Serocco orbital fire only to watch opportunists like you carve us up for \
             the Exchange. Keep walking before my veterans decide you owe us blood.'",
            "",
            vec![rlink(6)],
        ),
        // E1: Muster signed (also exposes Surplus Arms Cache once standing reaches +30)
        node(
            "Our packs are staged, our power cells are charged, and every veteran in this sector \
             knows the rally beacon. When Telos needs soldiers who have already stared down orbital \
             bombardment once, the Serocco will hold the corridor.",
            "",
            vec![
                link(5, S_SER_ARMS_OK),
                link(7, S_W5_SR_WIS),
                link(8, S_W5_SR_INT),
                rlink(6),
            ],
        ),
        // E2: Trusted (`>= +25`) opening -- Veteran Muster + Surplus Arms Cache
        node(
            "You walk like someone who has heard turbolasers crack a planetary crust before. Brenn \
             Tor, Serocco quartermaster. Most of my squad bled in the Mandalorian Wars and got \
             dumped on this moon to rot. You have earned our respect -- tell me what kind of war \
             you are recruiting us for.",
            "",
            vec![
                link(2, S_SER_MST_OP),
                link(3, S_SER_MST_OP),
                link(4, S_SER_MST_OP),
                link(5, S_SER_ARMS_OK),
                link(7, S_W5_SR_WIS),
                link(8, S_W5_SR_INT),
                rlink(6),
            ],
        ),
        // E3: Below Trusted (`< +25`) -- earn trust via war-veteran tactics or supply purchase
        node(
            "Hold your distance, outsider. Brenn Tor, Serocco quartermaster. We do not hand heavy \
             munitions or battle oaths to drifters who have never held a breach line. Show me you \
             actually understand squad logistics -- or put real credits toward replacement power \
             packs -- and maybe we talk business.",
            "",
            vec![
                link(0, S_SER_INT),
                link(1, S_SER_CRED),
                link(7, S_W5_SR_WIS),
                link(8, S_W5_SR_INT),
                rlink(6),
            ],
        ),
        // E4: Confirmation
        node(
            "Tor gives a single hard nod, soldier to soldier. 'The Serocco do not break once a \
             line is drawn. Signal the frequency when the Sith show their faces over Telos -- we \
             still owe the galaxy a clean fight.'",
            "",
            vec![link(5, S_SER_ARMS_OK), rlink(6)],
        ),
        // E5: Surplus Arms Cache confirmation
        node(
            "Tor unlatches a scarred Republic war-crate and tosses you a pair of Mandalorian-Wars \
             assault gauntlets. 'Kept them greased since the outer-rim retreats. Put them to better \
             use than rusting in a Nar Shaddaa stairwell.'",
            "",
            vec![rlink(6)],
        ),
        // E6: Wave 5 WIS 14 concession (Unclosed wound of Serocco repeating inside veterans)
        entry_node_vo(
            "Tor's hand tightens around his carbine stock before he forces his fingers open. 'Half \
             my squad still sleeps in boots waiting for the sky to light up. I knew you were a \
             veteran the moment you walked up -- only someone carrying Malachor could read that \
             echo off us so cleanly.'",
            "",
            "pr_w5_mid06",
            vec![rlink(9), rlink(6)],
        ),
        // E7: Wave 5 INT 15 concession (Wars manufacturing the garrison of the next Cycle)
        entry_node_vo(
            "Tor lets out a bitter grunt. 'Mandalorians glassed Serocco, the Senate forgot our \
             serial numbers, and Nar Shaddaa handed us blasters to guard a slum. Every war leaves \
             just enough broken soldiers behind to ignite the next one. At least someone still sees \
             the blueprint.'",
            "",
            "pr_w5_mid07",
            vec![rlink(9), rlink(6)],
        ),
    ];
    let replies = vec![
        node(
            "[Intelligence 14] Your crossfire lanes leave the south ramp blind to concussion grenades. Stagger your repeaters twenty degrees inward and seal the dead angle.",
            S_ACT_SER_TAC,
            vec![rlink(4)],
        ),
        node(
            "[350 Credits] Buy fresh power cells and field trauma kits for your veterans. Keep your carbines working.",
            S_ACT_SER_PAY,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Light Side] Stand with Citadel Station when the crisis comes. Defend civilians who have already survived one bombardment.",
            S_ACT_SER_LS,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Dark Side] Forget honor. Fight for me when I call the marker, and you take first salvage off every corpse left in the corridors.",
            S_ACT_SER_DS,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Undivided Conviction] We both know what war leaves behind. Better to die holding a wall of your own choosing than rot under Hutt tariffs.",
            S_ACT_SER_PR,
            vec![rlink(4)],
        ),
        node(
            "[Trusted / Revered Standing] Open the Mandalorian-Wars surplus arms cache.",
            S_ACT_SER_ARM,
            vec![rlink(5)],
        ),
        node("[Leave the quartermaster]", "", Vec::new()),
        node(
            "[Wisdom 14] Every time a heavy freighter throttles overhead, your perimeter sentries check the ceiling instead of the stairwell, Tor. Serocco burned years ago, yet your unit still drills for orbital bombardment every night in these corridors.",
            S_A_W5_SRW,
            vec![rlink(6)],
        ),
        node(
            "[Intelligence 15] Check Republic demobilization rolls: Mandalorians glassed Serocco, the Senate erased your serial numbers, and Nar Shaddaa syndicates armed your stranded squads. Every abandoned garrison sparks the next border war.",
            S_A_W5_SRI,
            vec![rlink(7)],
        ),
        node(
            "Let us return to the muster.",
            "",
            vec![
                link(0, S_SER_HOST),
                link(1, S_SER_DONE),
                link(2, S_SER_TRUST),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_SER_HOST),
            link(1, S_SER_DONE),
            link(2, S_SER_TRUST),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 3. Nar Shaddaa Docks -- Hutt Cartel Fuel-Line & Smuggling Pact (`303nar`)
// ====================================================================================================

pub fn build_hutt_factor_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Grakk Voss's tentacles curl tightly beneath his collar. 'Vogga's ledgers do not forget \
             a vault-breaker or a broken freight bond. Pay double at every cantina on this moon and \
             stay out of Cartel shipping lanes, Exile.'",
            "",
            vec![rlink(5)],
        ),
        // E1: Pact already sealed
        node(
            "The fuel haulers are cleared through Cartel transponders and armed against Exchange \
             interdiction. Telos Citadel's reserve reactors will stay hot as long as the credits \
             keep moving.",
            "",
            vec![link(6, S_W5_HT_WIS), link(7, S_W5_HT_INT), rlink(5)],
        ),
        // E2: Ready (`Hutts >= +25` OR `200TEL_Fuel >= 4`)
        node(
            "Ah -- the spacer who knows what Peragus fuel is actually worth. Grakk Voss, chief \
             shipping factor for Vogga's docks. The Exchange thinks they own every hyperspace lane \
             out of this moon, yet Cartel haulers still carry the heavy reserve fuel Citadel Station \
             needs to survive. Name the terms of our fuel-line pact.",
            "",
            vec![
                rlink(2),
                rlink(3),
                rlink(4),
                link(6, S_W5_HT_WIS),
                link(7, S_W5_HT_INT),
                rlink(5),
            ],
        ),
        // E3: Below Trusted & fuel not yet routed
        node(
            "Slow down, spacer. Grakk Voss, Hutt Cartel shipping factor. Everybody wants Vogga's \
             fuel freighters routed toward Telos, yet nobody brings standing or collateral to the \
             docks. Secure Vogga's fuel interest or post a real shipping bond before asking the \
             Cartel to run guns through Exchange space.",
            "",
            vec![
                link(0, S_HUT_PERS),
                link(1, S_HUT_CRED),
                link(6, S_W5_HT_WIS),
                link(7, S_W5_HT_INT),
                rlink(5),
            ],
        ),
        // E4: Confirmation
        node(
            "Voss stamps the Cartel transit seal into his datapad. 'Armed Hutt freighters will \
             screen the Telos fuel corridor and undercut Exchange tariffs at the same stroke. \
             Profit and survival rarely share the same berth, Exile.'",
            "",
            vec![rlink(5)],
        ),
        // E5: Wave 5 WIS 14 concession (Cold dread beneath Cartel swagger)
        entry_node_vo(
            "Voss's facial tendrils draw flat against his jaw. 'Keep your voice down near the \
             slips. Yes -- our scouts beyond the Rim have stopped reporting, and the old Hutt \
             houses feel a chill no pirate fleet ever caused. Vogga hoards fuel because he senses \
             a winter coming that credits alone will not buy off.'",
            "",
            "pr_w5_mid08",
            vec![rlink(8), rlink(5)],
        ),
        // E6: Wave 5 INT 15 concession (Scarcity-arbitrage Cycle hollowing out the Rim)
        entry_node_vo(
            "Voss blinks slowly, recalculating you on the spot. 'Peragus burns, Telos starves, \
             and the Cartel buys the shortage -- the exact spiral that gutted the Rim after Exar \
             Kun and the Mandalorian Wars. You are right about one thing, Exile: a cartel cannot \
             collect tariffs from dead trade lanes.'",
            "",
            "pr_w5_mid09",
            vec![rlink(8), rlink(5)],
        ),
    ];
    let replies = vec![
        node(
            "[Persuade 10] Every week Citadel Station starves for fuel, the Exchange pockets another tariff monopoly. Backing Telos hurts your rivals more than it costs Vogga.",
            S_ACT_HUT_PRS,
            vec![rlink(4)],
        ),
        node(
            "[400 Credits] Post a Cartel transit bond to open preliminary dock credit with Vogga's haulers.",
            S_ACT_HUT_BND,
            vec![rlink(4)],
        ),
        node(
            "[Light Side] Guarantee clean transit protection for Vogga's fuel tankers so Citadel Station's civilians do not freeze.",
            S_ACT_HUT_LS,
            vec![rlink(4)],
        ),
        node(
            "[Dark Side] Cut the Exchange out of the Telos fuel chain completely and split the wartime surcharge between the Cartel and my accounts.",
            S_ACT_HUT_DS,
            vec![rlink(4)],
        ),
        node(
            "[Undivided Conviction] Arm the fuel haulers and route them on staggered Republic transponders -- if Telos falls, the Hutts lose their richest frontier buyer.",
            S_ACT_HUT_PR,
            vec![rlink(4)],
        ),
        node("[Leave the docks factor]", "", Vec::new()),
        node(
            "[Wisdom 14] Vogga's factors talk profit, yet you have tripled armed escort rosters and stockpiled reserve fuel beyond seasonal demand. Your outer-rim scout ships have stopped checking in, and the Hutt houses know something colder than pirates is clearing those lanes.",
            S_A_W5_HTW,
            vec![rlink(5)],
        ),
        node(
            "[Intelligence 15] Compare your fuel futures against port ledgers after Exar Kun and the Mandalorian Wars: Peragus burns, Telos starves, and Vogga corners the shortage until the trade corridors collapse entirely. You are gouging your last solvent buyers before the lane dies.",
            S_A_W5_HTI,
            vec![rlink(6)],
        ),
        node(
            "Let us return to Vogga's shipping terms.",
            "",
            vec![
                link(0, S_HUT_HOST),
                link(1, S_HUT_DONE),
                link(2, S_HUT_READY),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_HUT_HOST),
            link(1, S_HUT_DONE),
            link(2, S_HUT_READY),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 4. Onderon Iziz Merchant Quarter -- Royalists vs. Separatists (`502ond`)
// ====================================================================================================

pub fn build_onderon_royalist_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Captain Taren Hal squares his shoulders, hand resting on his ceremonial vibroblade. \
             'Queen Talia's household knows whose ink poisoned our delegation on Citadel Station. \
             Do not expect Royalist escorts or Republic favors here.'",
            "",
            vec![rlink(5)],
        ),
        // E1: Pact sealed
        node(
            "Our cruiser wing and Telos relief manifests are logged under Queen Talia's seal. When \
             the orbital line above Citadel Station calls for aid, Onderon's loyalists will answer.",
            "",
            vec![link(6, S_W5_RY_WIS), link(7, S_W5_RY_INT), rlink(5)],
        ),
        // E2: Ready (`OnderonRoyalists >= +25` OR `506OND_End == 1`)
        node(
            "Well met in troubled streets. Captain Taren Hal, Royal Palace logistics. Word of your \
             standing with Queen Talia's house has spread faster than Vaklu's propaganda. With the \
             Republic stretched thin across the Outer Rim, the Crown is prepared to commit an escort \
             wing and ecological supply convoys to Citadel Station on your word.",
            "",
            vec![
                link(0, S_ROY_CHT_LS),
                link(1, S_ROY_CHT_DS),
                rlink(2),
                rlink(3),
                link(6, S_W5_RY_WIS),
                link(7, S_W5_RY_INT),
                rlink(5),
            ],
        ),
        // E3: Below Trusted (< +25)
        node(
            "Keep your voice low in the Merchant Quarter, traveler. Captain Taren Hal, Queen \
             Talia's guard. Vaklu's agitators watch every corner, so the Crown commits fleet assets \
             only to allies who have earned Trusted standing -- though Envoy Valis's dispatches from \
             Citadel Station still carry weight here.",
            "",
            vec![
                link(0, S_ROY_CHT_LS),
                link(1, S_ROY_CHT_DS),
                link(4, S_ROY_CRED),
                link(6, S_W5_RY_WIS),
                link(7, S_W5_RY_INT),
                rlink(5),
            ],
        ),
        // E4: Confirmation
        node(
            "Captain Hal salutes sharply. 'The dispatch goes to the palace astro-relay tonight. \
             Queen Talia remembers who stood for order when secession looked easier.'",
            "",
            vec![rlink(5)],
        ),
        // E5: Wave 5 WIS 15 concession (Old Beast War / Mandalorian trauma haunting Iziz)
        entry_node_vo(
            "Hal's rigid posture softens by a fraction. 'Every family inside these walls still \
             remembers Mandalorian drop-pods tearing through the sky, or dark lords whispering from \
             the palace crypts. You read the city better than our own intelligence officers -- fear \
             of being abandoned again is the sharpest blade Vaklu swings.'",
            "",
            "pr_w5_mid10",
            vec![rlink(8), rlink(5)],
        ),
        // E6: Wave 5 INT 15 concession (Onderon's century-long repeating border-fracture Cycle)
        entry_node_vo(
            "Hal stares past the market banners toward the palace spire. 'Freedon Nadd, Exar Kun, \
             the Neo-Crusaders, and now civil war -- each time the Republic weakens on the Rim, the \
             exact same fracture splits Iziz open. If an unseen shadow is leaning on that fault line \
             again, Queen Talia needs to hear it.'",
            "",
            "pr_w5_mid11",
            vec![rlink(8), rlink(5)],
        ),
    ];
    let replies = vec![
        node(
            "[Telos Charter Continuity] Envoy Valis sent word from Citadel Station -- I saved Queen Talia's authentic Ecological Charter from Vaklu's forged riders.",
            S_ACT_ROY_CHT,
            vec![rlink(4)],
        ),
        node(
            "[Telos Charter Continuity] I heard Envoy Valis lost control of the Ecological Charter on Citadel Station. Politics rarely waits for idealists.",
            S_ACT_ROY_CHT,
            vec![rlink(4)],
        ),
        node(
            "[Light Side] Commit Queen Talia's loyalist cruisers and bioshipments to fortify Telos and hold the Republic alliance together.",
            S_ACT_ROY_LS,
            vec![rlink(4)],
        ),
        node(
            "[Undivided Conviction] Dispatch the Royalist escorts strictly under joint orbital defense rules -- survival binds Onderon and Telos whether the Senate likes it or not.",
            S_ACT_ROY_PR,
            vec![rlink(4)],
        ),
        node(
            "[300 Credits] Fund loyalist communications relays across Iziz to keep Queen Talia's supply lines open.",
            S_ACT_ROY_AID,
            vec![rlink(4)],
        ),
        node("[Move on through the square]", "", Vec::new()),
        node(
            "[Wisdom 15] Watch your checkpoints, Captain -- citizens check the sky before answering a Royalist badge. Talia fears losing Republic aid while Vaklu exploits Mandalorian drop-pod dread, and neither camp sees who is arming the rioters.",
            S_A_W5_RYW,
            vec![rlink(5)],
        ),
        node(
            "[Intelligence 15] Check Iziz's defense archives from Freedon Nadd through Exar Kun and the Neo-Crusaders: every time Republic fleet patrols thin out on the Rim, an external adversary funds an internal coup inside these walls before invading openly.",
            S_A_W5_RYI,
            vec![rlink(6)],
        ),
        node(
            "Let us return to the palace dispatches.",
            "",
            vec![
                link(0, S_ROY_HOST),
                link(1, S_ROY_DONE),
                link(2, S_ROY_READY),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_ROY_HOST),
            link(1, S_ROY_DONE),
            link(2, S_ROY_READY),
            rlink(3),
        ],
        entries,
        replies,
    )
}

pub fn build_onderon_separatist_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Major Korv Vex eyes you with open disdain. 'Coruscant's loyal hound. You backed the \
             Republic's leash on Telos and you expect General Vaklu's officers to open our blockade \
             corridors for you? Keep walking.'",
            "",
            vec![rlink(5)],
        ),
        // E1: Pact sealed
        node(
            "Our irregular runners have their vector codes and heavy salvage skiffs fueled. Whether \
             Onderon breaks free or burns down the Senate's treaties, our ships will hit where you \
             pointed them.",
            "",
            vec![link(6, S_W5_SP_WIS), link(7, S_W5_SP_INT), rlink(5)],
        ),
        // E2: Ready (`OnderonSeparatists >= +25` OR `506OND_End == 2`)
        node(
            "Step clear of the Royalist patrols. Major Korv Vex, General Vaklu's blockade command. \
             You have proven you do not kneel every time the Republic Senate rattles a treaty. Our \
             independent raiders and heavy wartime salvage rigs can break open outer-rim supply \
             lanes -- if you are willing to sign a compact with Onderon's real future.",
            "",
            vec![
                link(0, S_SEP_CHT_DS),
                link(1, S_SEP_CHT_LS),
                rlink(2),
                rlink(3),
                link(6, S_W5_SP_WIS),
                link(7, S_W5_SP_INT),
                rlink(5),
            ],
        ),
        // E3: Below Trusted (< +25)
        node(
            "Major Korv Vex. If you are another Republic envoy whining about Telos ecological \
             quotas, save your breath. General Vaklu deals only with commanders who have earned \
             Trusted standing with our cause -- or who already broke the Crown's charter on Citadel \
             Station.",
            "",
            vec![
                link(0, S_SEP_CHT_DS),
                link(1, S_SEP_CHT_LS),
                link(4, S_SEP_CRED),
                link(6, S_W5_SP_WIS),
                link(7, S_W5_SP_INT),
                rlink(5),
            ],
        ),
        // E4: Confirmation
        node(
            "Vex nods grimly and encrypts the compact. 'Onderon bleeds for its own skies first -- \
             and for allies who understand that strength writes every border.'",
            "",
            vec![rlink(5)],
        ),
        // E5: Wave 5 WIS 15 concession (Cold borrowed Sith hunger steering Vaklu's grievance)
        entry_node_vo(
            "Vex's jaw tightens as he glances toward the darkened upper ramparts. 'Careful with \
             that tongue, Jedi. Even officers who bleed for Vaklu have noticed the masked advisors \
             who never give names and leave rooms colder than they found them. Pride opens the gate, \
             does it not?'",
            "",
            "pr_w5_mid12",
            vec![rlink(8), rlink(5)],
        ),
        // E6: Wave 5 INT 15 concession (Secession repeating Exar Kun / Mandalorian border Cycle)
        entry_node_vo(
            "Vex scowls, unable to brush away the history. 'Every time Onderon tore up its Core \
             treaties mid-crisis, a darker banner moved into the vacuum before our own ships could \
             refuel. If we break free this time, we had better keep our own guns pointed outward -- \
             not at each other.'",
            "",
            "pr_w5_mid13",
            vec![rlink(8), rlink(5)],
        ),
    ];
    let replies = vec![
        node(
            "[Telos Charter Continuity] I already brokered General Vaklu's tariff riders on Citadel Station and broke Queen Talia's ecological monopoly.",
            S_ACT_SEP_CHT,
            vec![rlink(4)],
        ),
        node(
            "[Telos Charter Continuity] I settled the Citadel Station charter against Vaklu's couriers -- that does not mean I am blind to how weak the Senate has grown.",
            S_ACT_SEP_CHT,
            vec![rlink(4)],
        ),
        node(
            "[Dark Side] Unleash Vaklu's blockade runners across the frontier, strip Republic freighters, and wire my salvage dividend.",
            S_ACT_SEP_DS,
            vec![rlink(4)],
        ),
        node(
            "[Undivided Conviction] Keep your irregular runners off civilian lanes and aim their guns at Sith raiders instead -- independence means nothing under a Sith fleet.",
            S_ACT_SEP_PR,
            vec![rlink(4)],
        ),
        node(
            "[300 Credits] Slip fuel chits to Vaklu's orbital scouts to open back-channel communications.",
            S_ACT_SEP_AID,
            vec![rlink(4)],
        ),
        node("[Leave the checkpoint]", "", Vec::new()),
        node(
            "[Wisdom 15] You preach Onderon sovereignty, Major, yet unbadged off-world advisors walk your command posts without clearance codes or family names. Someone outside Iziz is bankrolling Vaklu's coup to sever Republic orbital support before taking the planet themselves.",
            S_A_W5_SPW,
            vec![rlink(5)],
        ),
        node(
            "[Intelligence 15] Check Onderon's fleet logs from Exar Kun and the Mandalorian Wars: each time Iziz voids Republic defense treaties mid-crisis, hostile fleets seize the orbital gap before your drydocks refuel. You trade a Senate for an occupier.",
            S_A_W5_SPI,
            vec![rlink(6)],
        ),
        node(
            "Back to your blockade terms, Major.",
            "",
            vec![
                link(0, S_SEP_HOST),
                link(1, S_SEP_DONE),
                link(2, S_SEP_READY),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_SEP_HOST),
            link(1, S_SEP_DONE),
            link(2, S_SEP_READY),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 5. Dxun Jungle -- Clan Ordo Mandalorian Ravager Muster (`401dxn`)
// ====================================================================================================

pub fn build_mando_muster_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Keldar Ordo does not even turn his visor all the way toward you. 'Clan Ordo remembers \
             cowards and oath-breakers. Prove yourself in the circle before asking Mandalorians to \
             bleed beside you.'",
            "",
            vec![rlink(5)],
        ),
        // E1: Muster sworn (also exposes Revered Beskar Armory requisition once standing >= +50)
        node(
            "The basilisk rigs are oiled and the breacher squads are sworn. When Mandalore gives \
             the drop signal against the Sith flagship, Clan Ordo will tear straight through its \
             hull beside you.",
            "",
            vec![
                link(4, S_MND_REV),
                link(6, S_W5_MN_WIS),
                link(7, S_W5_MN_INT),
                rlink(5),
            ],
        ),
        // E2: Trusted (`>= +25`) opening -- Ravager Vanguard Muster + Revered Armory
        node(
            "You carry the silence of Dxun well, Jedi -- and the scars of the wars that broke our \
             clans. I am Muster-Marshal Keldar Ordo. Your standing with Clan Ordo has earned you a \
             voice at our war-table. Mandalore is gathering scattered veterans for a final boarding \
             strike; speak your oath and our shock-teams will lock onto your banner.",
            "",
            vec![
                link(1, S_MND_MST_OP),
                link(2, S_MND_MST_OP),
                link(3, S_MND_MST_OP),
                link(4, S_MND_REV),
                link(6, S_W5_MN_WIS),
                link(7, S_W5_MN_INT),
                rlink(5),
            ],
        ),
        // E3: Below Trusted (< +25) -- tactical proof
        node(
            "Hold your ground, outsider. Keldar Ordo, Clan Ordo muster-marshal. Mandalore does not \
             pledge boarding wings to Jedi who forgot how a real war is fought. Show me you still \
             read terrain and flanking arcs like a commander from the old campaigns.",
            "",
            vec![
                link(0, S_MND_TAC),
                link(6, S_W5_MN_WIS),
                link(7, S_W5_MN_INT),
                rlink(5),
            ],
        ),
        // E4: Confirmation
        node(
            "Keldar strikes his iron chestplate once -- a sharp clang through the jungle rain. \
             'The oath is logged. When the sky burns over Telos and the Sith flagship drops cloak, \
             Clan Ordo's boarding pods will be right on your wing.'",
            "",
            vec![link(4, S_MND_REV), rlink(5)],
        ),
        // E5: Revered (+50) Beskar Armory Cache confirmation
        node(
            "Few outsiders ever earn Revered standing among the clans. Take these reinforced \
             Mandalorian shock-gauntlets from Clan Ordo's vault -- wear them into whatever darkness \
             waits beyond Telos.",
            "",
            vec![rlink(5)],
        ),
        // E6: Wave 5 WIS 15 concession (Canderous's quiet dread of the colder war beyond the Rim)
        entry_node_vo(
            "Keldar's visor tilts slowly toward the rain-choked canopy. 'You heard what Mandalore \
             never says aloud around the campfires. Our crusade was not the storm -- it was only \
             the warning tremor. He rebuilds the clans because something far colder than the \
             Republic is waiting past the Outer Rim.'",
            "",
            "pr_w5_mid14",
            vec![rlink(8), rlink(5)],
        ),
        // E7: Wave 5 INT 15 concession (Mandalorian War Cycle harvested by an unseen third power)
        entry_node_vo(
            "Keldar slams an iron gauntlet against a crate lid, the sound cracking through the mist. \
             'Pointed at the Republic, shattered at Malachor, while the victors bled themselves dry \
             fighting us -- and neither banner won the war. Only an enemy standing outside the \
             board profits when both warriors break their blades on each other.'",
            "",
            "pr_w5_mid15",
            vec![rlink(8), rlink(5)],
        ),
    ];
    let replies = vec![
        node(
            "[Intelligence 14 / Awareness 10] Your perimeter pickets bunch beneath the ridge canopy. Split the heavy repeaters across the cross-slope so beasts and drop-pods cannot pin both squads.",
            S_ACT_MND_TAC,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Light Side] Stand with me to shield the worlds the Sith would devour -- let Clan Ordo rebuild its honor defending the living.",
            S_ACT_MND_LS,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Dark Side] Pledge your breachers to my war. The Sith think themselves apex predators -- let us remind them what Mandalorian steel tastes like.",
            S_ACT_MND_DS,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Undivided Conviction] Conflict forged both of us at Malachor and Dxun. When the Sith come to consume the galaxy, we meet them on their own deck plating.",
            S_ACT_MND_PR,
            vec![rlink(4)],
        ),
        node(
            "[Revered Standing] Claim Clan Ordo's Honor-Guard armory requisition.",
            S_ACT_MND_BSK,
            vec![rlink(5)],
        ),
        node("[Return to the jungle trail]", "", Vec::new()),
        node(
            "[Wisdom 15] Look at how Mandalore drills your scattered clans -- heavy boarding rigs, zero plunder runs, scouts rotated outward past the Rim. He is not refighting the old crusade; he expects a larger war coming inward from uncharted space.",
            S_A_W5_MNW,
            vec![rlink(6)],
        ),
        node(
            "[Intelligence 15] Trace your campaign dispatches to the first Rim raid: the clans were steered into attrition against the Republic and broken at Malachor while the Republic fleet bled dry. A third power beyond the Rim cleared both boards.",
            S_A_W5_MNI,
            vec![rlink(7)],
        ),
        node(
            "Let us return to the war-table.",
            "",
            vec![
                link(0, S_MND_HOST),
                link(1, S_MND_DONE),
                link(2, S_MND_TRUST),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_MND_HOST),
            link(1, S_MND_DONE),
            link(2, S_MND_TRUST),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// 6. Dantooine Khoonda Plains -- Republic Khoonda Defense Logistics (`601dan`)
// ====================================================================================================

pub fn build_dantooine_logistics_dlg() -> Dlg {
    let entries = vec![
        // E0: Hostile / Hated (`<= -25`)
        node(
            "Lt. Maris Tane steps squarely in front of the supply crates. 'Republic Fleet Intelligence \
             already flagged your file, Exile. Khoonda has enough mercenaries trying to tear this \
             world apart without handing military ciphers to someone working against the Republic.'",
            "",
            vec![rlink(6)],
        ),
        // E1: Logistics signed (also exposes Revered Onasi Fleet Cipher once standing >= +50)
        node(
            "Khoonda's reserve manifests are synced with Admiral Onasi's jump beacons. When Telos \
             Citadel signals distress, the Republic fleet will not arrive blind.",
            "",
            vec![
                link(5, S_DAN_REV),
                link(7, S_W5_DN_WIS),
                link(8, S_W5_DN_INT),
                rlink(6),
            ],
        ),
        // E2: Trusted (`>= +25`) opening -- Khoonda Logistics + Revered Onasi Fleet Cipher
        node(
            "At ease -- glad to see someone the Republic still trusts out on this frontier. Lt. \
             Maris Tane, Khoonda defense logistics. Between Azkul's raiders and collapsing Core \
             hyperlanes, our garrison is holding this sector together with wire and grit. Your \
             standing clears you to coordinate Khoonda's reserve relay with Citadel Station.",
            "",
            vec![
                link(2, S_DAN_LOG_OP),
                link(3, S_DAN_LOG_OP),
                link(4, S_DAN_LOG_OP),
                link(5, S_DAN_REV),
                link(7, S_W5_DN_WIS),
                link(8, S_W5_DN_INT),
                rlink(6),
            ],
        ),
        // E3: Below Trusted (< +25) -- earn Republic standing via audit or supply funding
        node(
            "Lt. Maris Tane, Republic militia logistics. We are running low on power cells, turret \
             relays, and reliable officers. Earn Trusted standing with the Republic -- help audit \
             our defense telemetry or fund a militia med-crate -- and I can clear you for fleet \
             coordination dispatches.",
            "",
            vec![
                link(0, S_DAN_AUDIT),
                link(1, S_DAN_CRED),
                link(7, S_W5_DN_WIS),
                link(8, S_W5_DN_INT),
                rlink(6),
            ],
        ),
        // E4: Confirmation
        node(
            "Lt. Tane locks the encrypted dispatch onto the Khoonda mast. 'That links Dantooine's \
             outer-rim beacons straight back to Citadel Station's defense net. Good hunting out \
             there, Exile.'",
            "",
            vec![link(5, S_DAN_REV), rlink(6)],
        ),
        // E5: Revered (+50) Admiral Onasi Fleet Cipher confirmation
        node(
            "Revered standing with the Republic earns command-grade clearance. Take Admiral Onasi's \
             encrypted jump-vector cipher -- when the dark fleet closes on Telos, the Republic Navy \
             will drop out of hyperspace straight onto their flank.",
            "",
            vec![rlink(6)],
        ),
        // E6: Wave 5 WIS 15 concession (Hollow frontier dread rolling inward from the Rim)
        entry_node_vo(
            "Lt. Tane lowers her datapad, the crisp officer's mask slipping into quiet candor. \
             'You felt it too. Half the colonists here talk like the Republic is already a ghost -- \
             as if the Jedi Enclave's ruin left a hollow echo across the plains that drains the \
             fight out of people before a shot is fired.'",
            "",
            "pr_w5_mid16",
            vec![rlink(9), rlink(6)],
        ),
        // E7: Wave 5 INT 16 concession (Shortening external-cadence Republic collapse Cycle)
        entry_node_vo(
            "Tane scrolls back through her sector supply charts, her eyes widening. 'Great \
             Hyperspace, Exar Kun, the Mandalorians, Malak's orbital strike, and now Khoonda -- the \
             gap between crises is shrinking on a clean curve. One of the Republic historians inside \
             the ruins hinted at the exact same cadence. Someone beyond known space is pushing the \
             pendulum.'",
            "",
            "pr_w5_mid17",
            vec![rlink(9), rlink(6)],
        ),
    ];
    let replies = vec![
        node(
            "[Computer Use 10 / Persuade 10] Let me re-index Khoonda's perimeter sensor grid and clear the turret capacitor bottlenecks for your militia.",
            S_ACT_DAN_AUD,
            vec![rlink(4)],
        ),
        node(
            "[300 Credits] Requisition emergency trauma packs and blaster power cells for the Khoonda garrison.",
            S_ACT_DAN_PAY,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Light Side] Link Khoonda's supply relays with Telos Citadel so both frontier worlds can hold together.",
            S_ACT_DAN_LS,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Dark Side] Impose strict martial-law requisition across the plains. The Republic survives by iron control, not polite town councils.",
            S_ACT_DAN_DS,
            vec![rlink(4)],
        ),
        node(
            "[Trusted -- Undivided Conviction] Fortify the relay and cut bureaucratic latency -- if the Republic falls on the Rim, the Core will not save itself.",
            S_ACT_DAN_PR,
            vec![rlink(4)],
        ),
        node(
            "[Revered Standing] Request Admiral Onasi's encrypted Telos fleet-jump coordination cipher.",
            S_ACT_DAN_APX,
            vec![rlink(5)],
        ),
        node("[Leave the logistics post]", "", Vec::new()),
        node(
            "[Wisdom 15] Look at your enlistment rosters, Lieutenant -- it is not Azkul's mercenaries breaking Khoonda's morale. Since Malak burned the Enclave, half the homesteaders treat the Republic as already finished and give up ground before a shot is fired.",
            S_A_W5_DNW,
            vec![rlink(6)],
        ),
        node(
            "[Intelligence 16] Plot Dantooine supply collapses against war archives -- Great Hyperspace, Exar Kun, Mandalorians, Malak's raid, and Khoonda. The recovery interval between major Rim wars shrinks every generation; an outside power is pacing them.",
            S_A_W5_DNI,
            vec![rlink(7)],
        ),
        node(
            "Let us return to Khoonda's logistics.",
            "",
            vec![
                link(0, S_DAN_HOST),
                link(1, S_DAN_DONE),
                link(2, S_DAN_TRUST),
                rlink(3),
            ],
        ),
    ];
    wrap_dlg(
        vec![
            link(0, S_DAN_HOST),
            link(1, S_DAN_DONE),
            link(2, S_DAN_TRUST),
            rlink(3),
        ],
        entries,
        replies,
    )
}

// ====================================================================================================
// Combat Defeat Hook (Citadel-Revenge Exchange Hit Squad) & Hostility Helper
// ====================================================================================================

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

/// Hooked into creature defeat (`phase_b::on_creature_defeated`): defeating Citadel-Revenge Hit
/// Squad leader Krel Varro (`pr_mf_exch_k`) marks `MID_A_EXCH_REVENGE_BEAT` idempotently.
pub fn on_creature_defeated(runner: &mut Runner, id: u32) {
    let Some(tag) = runner.creature_of(id).map(|c| c.data.object.tag.clone()) else {
        return;
    };
    if !tag.eq_ignore_ascii_case(TAG_EXCH_KILLER) {
        return;
    }
    if set_bit_a(runner, MID_A_EXCH_REVENGE_BEAT) {
        adjust_rep_with_notice(
            runner,
            FactionId::Tsf,
            4,
            "Neutralized Exchange Citadel-Revenge Hit Squad",
        );
        adjust_rep_with_notice(
            runner,
            FactionId::NarShaddaaRefugees,
            4,
            "Broke Exchange Bounty Ambush on Landing Pad",
        );
        adjust_rep_with_notice(
            runner,
            FactionId::Exchange,
            -8,
            "Killed Exchange Retaliation Leader Krel Varro",
        );
        award_xp(runner, id, 450);
        award_credits(runner, id, 500);
        set_journal_state(runner, JRL_MID_NAR, 20, false);
    }
}

// ====================================================================================================
// Custom Object & Dialogue Script Dispatchers
// ====================================================================================================

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_EXCH_SUMMIT, build_exchange_summit_dlg());
    d.register_custom_dlg(DLG_EXCH_REVENGE, build_exchange_revenge_dlg());
    d.register_custom_dlg(DLG_REF_BROKER, build_refugee_broker_dlg());
    d.register_custom_dlg(DLG_SER_MUSTER, build_serocco_muster_dlg());
    d.register_custom_dlg(DLG_HUTT_PACT, build_hutt_factor_dlg());
    d.register_custom_dlg(DLG_OND_ROYAL, build_onderon_royalist_dlg());
    d.register_custom_dlg(DLG_OND_SEPAR, build_onderon_separatist_dlg());
    d.register_custom_dlg(DLG_MANDO_MUSTER, build_mando_muster_dlg());
    d.register_custom_dlg(DLG_DAN_LOGISTICS, build_dantooine_logistics_dlg());
}

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    let dlg = match name {
        S_OBJ_EXCH_H => DLG_EXCH_SUMMIT,
        S_OBJ_EXCH_K => DLG_EXCH_REVENGE,
        S_OBJ_REF_B => DLG_REF_BROKER,
        S_OBJ_SER_Q => DLG_SER_MUSTER,
        S_OBJ_HUTT_F => DLG_HUTT_PACT,
        S_OBJ_OND_R => DLG_OND_ROYAL,
        S_OBJ_OND_S => DLG_OND_SEPAR,
        S_OBJ_MANDO => DLG_MANDO_MUSTER,
        S_OBJ_DAN_R => DLG_DAN_LOGISTICS,
        _ => return false,
    };
    register_dialogues(runner);
    let Some(speaker) = active_speaker(runner) else {
        return true;
    };
    let mut quiet = crate::script::Quiet;
    if crate::dialogue::begin(runner, &mut quiet, self_object, dlg, speaker) == 0 {
        let _ = crate::dialogue::start(runner, &mut quiet, self_object, speaker, dlg, 0);
    }
    true
}

// Concrete forensic Rule 9 reputation notices for Wave 5 WIS/INT deductions (Entry #138 clean).
const NOTICE_W5_EKW: &str = "Discredited Citadel Bounty Ledger to Varro";
const NOTICE_W5_EXW: &str = "Flagged Rim Refugee Spike in Exchange Ledgers";
const NOTICE_W5_EXI: &str = "Audited Exchange War-Labor Tariff Spiral";
const NOTICE_W5_RFW: &str = "Warned Refugee Quad of Outer Rim Predators";
const NOTICE_W5_RFI: &str = "Cross-Checked 40-Year Refugee Port Manifests";
const NOTICE_W5_SRW: &str = "Diagnosed Serocco Garrison Bombardment Stress";
const NOTICE_W5_SRI: &str = "Audited Abandoned Serocco Demobilization Rolls";
const NOTICE_W5_HTW: &str = "Flagged Missing Hutt Rim-Scout Telemetry";
const NOTICE_W5_HTI: &str = "Exposed Cartel Fuel-Shortage Insolvency Risk";
const NOTICE_W5_RYW: &str = "Flagged Unverified Riot Backers to Capt. Hal";
const NOTICE_W5_RYI: &str = "Cited Iziz External-Coup Defense Archives";
const NOTICE_W5_SPW: &str = "Flagged Unbadged Off-World Advisors to Vex";
const NOTICE_W5_SPI: &str = "Audited Onderon Treaty-Gap Fleet Risks";
const NOTICE_W5_MNW: &str = "Identified Clan Ordo Uncharted-Space Prep";
const NOTICE_W5_MNI: &str = "Mapped Third-Party Attrition Behind Malachor";
const NOTICE_W5_DNW: &str = "Diagnosed Post-Enclave Khoonda Morale Collapse";
const NOTICE_W5_DNI: &str = "Plotted Shortening Rim War Intervals at Khoonda";

pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // --- Exchange Conditionals ---
        S_EX_TRUST => Some(Some(i32::from(
            get_rep(runner, FactionId::Exchange) >= TIER_TRUSTED_MIN,
        ))),
        S_EX_BURN => Some(Some(i32::from(
            (mask_a(runner) & MID_A_EXCH_SUMMIT_DONE) != 0
                && get_rep(runner, FactionId::Exchange) < TIER_TRUSTED_MIN,
        ))),
        S_EX_SUM_OPEN => Some(Some(i32::from(
            (mask_a(runner) & MID_A_EXCH_SUMMIT_DONE) == 0,
        ))),
        S_EX_SUM_DONE => Some(Some(i32::from(
            (mask_a(runner) & MID_A_EXCH_SUMMIT_DONE) != 0
                && get_rep(runner, FactionId::Exchange) >= TIER_TRUSTED_MIN,
        ))),
        S_EX_HI_OPEN => Some(Some(i32::from(
            get_rep(runner, FactionId::Exchange) >= TIER_REVERED_MIN
                && (mask_a(runner) & MID_A_EXCH_CONTRACT_HI) == 0,
        ))),
        S_EX_H_PERS => {
            let rep = get_rep(runner, FactionId::Exchange);
            Some(Some(i32::from(
                (0..10).contains(&rep)
                    && speaker_effective_skill(runner, SKILL_PERSUADE) >= 10
                    && (mask_a(runner) & MID_A_EXCH_SUMMIT_DONE) == 0,
            )))
        }
        S_EX_K_INT => Some(Some(i32::from(speaker_effective_int(runner) >= 14))),
        S_EX_K_PERS => Some(Some(i32::from(
            speaker_effective_skill(runner, SKILL_PERSUADE) >= 12,
        ))),
        S_EX_K_DONE => Some(Some(i32::from(
            (mask_a(runner) & MID_A_EXCH_REVENGE_BEAT) != 0,
        ))),

        // --- Refugees Conditionals ---
        S_REF_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::NarShaddaaRefugees) <= TIER_HOSTILE_MAX,
        ))),
        S_REF_TRUST => Some(Some(i32::from(
            get_rep(runner, FactionId::NarShaddaaRefugees) >= TIER_TRUSTED_MIN,
        ))),
        S_REF_NET_OP => Some(Some(i32::from(
            (mask_a(runner) & MID_A_REF_BROKER_DONE) == 0,
        ))),
        S_REF_EVAC_OK => {
            let rep = get_rep(runner, FactionId::NarShaddaaRefugees);
            let favor = read_global_any(runner, "302NAR_Refugee_Favor");
            Some(Some(i32::from(
                refugee_evac_eligible(rep, favor)
                    && (mask_a(runner) & MID_A_REF_EVAC_CORRIDOR) == 0,
            )))
        }
        S_REF_DONE => Some(Some(i32::from(
            (mask_a(runner) & MID_A_REF_BROKER_DONE) != 0,
        ))),
        S_REF_AWR => {
            let rep = get_rep(runner, FactionId::NarShaddaaRefugees);
            Some(Some(i32::from(
                (0..10).contains(&rep) && speaker_effective_skill(runner, SKILL_AWARENESS) >= 10,
            )))
        }
        S_REF_CRED => Some(Some(i32::from(
            get_rep(runner, FactionId::NarShaddaaRefugees) < 10 && pc_credits(runner) >= 300,
        ))),

        // --- Serocco Conditionals ---
        S_SER_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::Serroco) <= TIER_HOSTILE_MAX
                || read_global_any(runner, "302NAR_Serroco") >= 3,
        ))),
        S_SER_TRUST => Some(Some(i32::from(
            get_rep(runner, FactionId::Serroco) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "302NAR_Serroco") == 2,
        ))),
        S_SER_MST_OP => Some(Some(i32::from(
            (mask_a(runner) & MID_A_SER_MUSTER_DONE) == 0,
        ))),
        S_SER_ARMS_OK => Some(Some(i32::from(
            (get_rep(runner, FactionId::Serroco) >= UNLOCK_TIER_TRUSTED_CONTENT
                || get_rep(runner, FactionId::Serroco) >= TIER_REVERED_MIN)
                && (mask_a(runner) & MID_A_SER_SURPLUS_ARMS) == 0,
        ))),
        S_SER_DONE => Some(Some(i32::from(
            (mask_a(runner) & MID_A_SER_MUSTER_DONE) != 0,
        ))),
        S_SER_INT => {
            let rep = get_rep(runner, FactionId::Serroco);
            Some(Some(i32::from(
                (0..10).contains(&rep) && speaker_effective_int(runner) >= 14,
            )))
        }
        S_SER_CRED => Some(Some(i32::from(
            get_rep(runner, FactionId::Serroco) < 10 && pc_credits(runner) >= 350,
        ))),

        // --- Hutt Cartel Conditionals ---
        S_HUT_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::Hutts) <= TIER_HOSTILE_MAX,
        ))),
        S_HUT_READY => Some(Some(i32::from(
            get_rep(runner, FactionId::Hutts) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "200TEL_Fuel") >= 4,
        ))),
        S_HUT_DONE => Some(Some(i32::from(
            (mask_a(runner) & MID_A_HUTT_FUEL_PACT) != 0,
        ))),
        S_HUT_PERS => {
            let rep = get_rep(runner, FactionId::Hutts);
            Some(Some(i32::from(
                (0..10).contains(&rep) && speaker_effective_skill(runner, SKILL_PERSUADE) >= 10,
            )))
        }
        S_HUT_CRED => Some(Some(i32::from(
            get_rep(runner, FactionId::Hutts) < 10 && pc_credits(runner) >= 400,
        ))),

        // --- Onderon Royalists Conditionals ---
        S_ROY_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::OnderonRoyalists) <= TIER_HOSTILE_MAX
                || read_global_any(runner, "506OND_End") == 2,
        ))),
        S_ROY_READY => Some(Some(i32::from(
            get_rep(runner, FactionId::OnderonRoyalists) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "506OND_End") == 1,
        ))),
        S_ROY_DONE => Some(Some(i32::from(
            (mask_b(runner) & MID_B_OND_ROY_BACKED) != 0,
        ))),
        S_ROY_CHT_LS => {
            let c = read_raw_u8(runner, GLOBAL_OND_DIP_END);
            Some(Some(i32::from(
                (c == OND_END_LIGHT || c == OND_END_NEUTRAL)
                    && (mask_b(runner) & MID_B_OND_CHARTER_ACK) == 0,
            )))
        }
        S_ROY_CHT_DS => Some(Some(i32::from(
            read_raw_u8(runner, GLOBAL_OND_DIP_END) == OND_END_DARK
                && (mask_b(runner) & MID_B_OND_CHARTER_ACK) == 0,
        ))),
        S_ROY_CRED => Some(Some(i32::from(
            get_rep(runner, FactionId::OnderonRoyalists) < 10 && pc_credits(runner) >= 300,
        ))),

        // --- Onderon Separatists Conditionals ---
        S_SEP_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::OnderonSeparatists) <= TIER_HOSTILE_MAX
                || read_global_any(runner, "506OND_End") == 1,
        ))),
        S_SEP_READY => Some(Some(i32::from(
            get_rep(runner, FactionId::OnderonSeparatists) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "506OND_End") == 2,
        ))),
        S_SEP_DONE => Some(Some(i32::from(
            (mask_b(runner) & MID_B_OND_SEP_BACKED) != 0,
        ))),
        S_SEP_CHT_DS => Some(Some(i32::from(
            read_raw_u8(runner, GLOBAL_OND_DIP_END) == OND_END_DARK
                && (mask_b(runner) & MID_B_OND_CHARTER_ACK) == 0,
        ))),
        S_SEP_CHT_LS => {
            let c = read_raw_u8(runner, GLOBAL_OND_DIP_END);
            Some(Some(i32::from(
                (c == OND_END_LIGHT || c == OND_END_NEUTRAL)
                    && (mask_b(runner) & MID_B_OND_CHARTER_ACK) == 0,
            )))
        }
        S_SEP_CRED => Some(Some(i32::from(
            get_rep(runner, FactionId::OnderonSeparatists) < 10 && pc_credits(runner) >= 300,
        ))),

        // --- Mandalorians Conditionals ---
        S_MND_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::Mandalorians) <= TIER_HOSTILE_MAX,
        ))),
        S_MND_TRUST => Some(Some(i32::from(
            get_rep(runner, FactionId::Mandalorians) >= TIER_TRUSTED_MIN
                || crate::phase_d::is_mandalore_in_party(runner),
        ))),
        S_MND_MST_OP => Some(Some(i32::from(
            (mask_b(runner) & MID_B_MANDO_MUSTER) == 0,
        ))),
        S_MND_REV => Some(Some(i32::from(
            get_rep(runner, FactionId::Mandalorians) >= TIER_REVERED_MIN
                && (mask_b(runner) & MID_B_MANDO_BESKAR) == 0,
        ))),
        S_MND_DONE => Some(Some(i32::from(
            (mask_b(runner) & MID_B_MANDO_MUSTER) != 0,
        ))),
        S_MND_TAC => {
            let rep = get_rep(runner, FactionId::Mandalorians);
            Some(Some(i32::from(
                (0..10).contains(&rep)
                    && (speaker_effective_int(runner) >= 14
                        || speaker_effective_skill(runner, SKILL_AWARENESS) >= 10),
            )))
        }

        // --- Dantooine Republic Conditionals ---
        S_DAN_HOST => Some(Some(i32::from(
            get_rep(runner, FactionId::Republic) <= TIER_HOSTILE_MAX,
        ))),
        S_DAN_TRUST => Some(Some(i32::from(
            get_rep(runner, FactionId::Republic) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "601DAN_Winners") == 1,
        ))),
        S_DAN_LOG_OP => Some(Some(i32::from(
            (mask_b(runner) & MID_B_DAN_KHOONDA_LOG) == 0,
        ))),
        S_DAN_REV => Some(Some(i32::from(
            get_rep(runner, FactionId::Republic) >= TIER_REVERED_MIN
                && (mask_b(runner) & MID_B_DAN_REPUB_APEX) == 0,
        ))),
        S_DAN_DONE => Some(Some(i32::from(
            (mask_b(runner) & MID_B_DAN_KHOONDA_LOG) != 0,
        ))),
        S_DAN_AUDIT => {
            let rep = get_rep(runner, FactionId::Republic);
            Some(Some(i32::from(
                (0..10).contains(&rep)
                    && (speaker_effective_skill(runner, SKILL_COMPUTER_USE) >= 10
                        || speaker_effective_skill(runner, SKILL_PERSUADE) >= 10),
            )))
        }
        S_DAN_CRED => Some(Some(i32::from(
            get_rep(runner, FactionId::Republic) < 10 && pc_credits(runner) >= 300,
        ))),

        // --- Exchange Actions ---
        S_ACT_EX_FAV => {
            let rep = get_rep(runner, FactionId::Exchange);
            if (0..10).contains(&rep)
                && speaker_effective_skill(runner, SKILL_PERSUADE) >= 10
                && (mask_a(runner) & MID_A_EXCH_SUMMIT_DONE) == 0
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    10,
                    "Settled Defaulting Nar Shaddaa Dock Tariff",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    -4,
                    "Brokered Unlicensed Syndicate Tariff Collection",
                );
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_EX_DS => {
            if get_rep(runner, FactionId::Exchange) >= TIER_TRUSTED_MIN
                && set_bit_a(runner, MID_A_EXCH_SUMMIT_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    10,
                    "Consolidated Nar Shaddaa Exchange Cells",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    -6,
                    "Tightened Syndicate Squeeze on Refugee Quad",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_credits(runner, owner, 600);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_EX_PR => {
            if get_rep(runner, FactionId::Exchange) >= TIER_TRUSTED_MIN
                && set_bit_a(runner, MID_A_EXCH_SUMMIT_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    8,
                    "Bound Nar Shaddaa Freight Lanes to Telos Survival",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Redirected Syndicate Summit Leverage",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_EX_LEAK => {
            if get_rep(runner, FactionId::Exchange) >= TIER_TRUSTED_MIN
                && set_bit_a(runner, MID_A_EXCH_SUMMIT_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -12,
                    "Leaked Nar Shaddaa Exchange Debt Ledgers",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    12,
                    "Delivered Syndicate Extortion Records to Refugees",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 5);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_EX_HI => {
            if get_rep(runner, FactionId::Exchange) >= TIER_REVERED_MIN
                && set_bit_a(runner, MID_A_EXCH_CONTRACT_HI)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Requisitioned Revered Exchange Dock-Defense Skiffs",
                );
                give_party_item(runner, ITEM_EXCH_REVERED);
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_EXK_FGT => {
            let _ = set_bit_b(runner, MID_B_EXCH_HIT_ACTIVE);
            for tag in [TAG_EXCH_KILLER, TAG_EXCH_ENF1, TAG_EXCH_ENF2] {
                if let Some(cid) = find_creature_by_tag(runner, tag) {
                    turn_creature_hostile(runner, cid);
                }
            }
            Some(None)
        }
        S_ACT_EXK_DS => {
            if set_bit_a(runner, MID_A_EXCH_REVENGE_BEAT) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    4,
                    "Seized Exchange Retaliation Handler Cipher",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_xp(runner, owner, 400);
                set_journal_state(runner, JRL_MID_NAR, 20, false);
            }
            Some(None)
        }
        S_ACT_EXK_PR => {
            if set_bit_a(runner, MID_A_EXCH_REVENGE_BEAT) {
                if speaker_effective_int(runner) >= 14 && set_w5_bit(runner, W5_BIT_NAR_EXCH) {
                    set_cycle_a_bit(runner, CYCLE_A_NAR_SUFFERING);
                }
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    6,
                    "Deterred Exchange Citadel Retaliation Squad",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 400);
                set_journal_state(runner, JRL_MID_NAR, 20, false);
            }
            Some(None)
        }
        S_A_W5_EKW => {
            if speaker_effective_wis(runner) >= 14 && set_bit_a(runner, MID_A_EXCH_REVENGE_BEAT) {
                if set_w5_bit(runner, W5_BIT_NAR_EXCH) {
                    set_cycle_a_bit(runner, CYCLE_A_NAR_SUFFERING);
                }
                adjust_rep_with_notice(runner, FactionId::Exchange, 6, NOTICE_W5_EKW);
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 400);
                set_journal_state(runner, JRL_MID_NAR, 20, false);
            }
            Some(None)
        }

        // --- Refugees Actions ---
        S_ACT_REF_AID => {
            let rep = get_rep(runner, FactionId::NarShaddaaRefugees);
            if rep < 10 && spend_credits(runner, 300) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    10,
                    "Funded Refugee Quad Medical Rations",
                );
                if rep >= 0 {
                    shift_alignment(runner, owner, ALIGN_LIGHT, 5);
                    award_xp(runner, owner, 250);
                }
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_REF_SNT => {
            let rep = get_rep(runner, FactionId::NarShaddaaRefugees);
            if (0..10).contains(&rep) && speaker_effective_skill(runner, SKILL_AWARENESS) >= 10 {
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    10,
                    "Uncovered Exchange Surveillance Tap in Refugee Quad",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -5,
                    "Spoiled Refugee Quad Informant Beacon",
                );
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_REF_EXT => {
            if get_rep(runner, FactionId::NarShaddaaRefugees) <= TIER_HOSTILE_MAX
                && set_bit_a(runner, MID_A_REF_BROKER_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    -8,
                    "Extorted Refugee Underground Transit Chits",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_credits(runner, owner, 250);
            }
            Some(None)
        }
        S_ACT_REF_NET => {
            if get_rep(runner, FactionId::NarShaddaaRefugees) >= TIER_TRUSTED_MIN
                && set_bit_a(runner, MID_A_REF_BROKER_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    6,
                    "Activated Refugee Underground Spy Network",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    4,
                    "Shared Outer Rim Refugee Intelligence",
                );
                award_xp(runner, owner, 400);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_REF_EV => {
            let rep = get_rep(runner, FactionId::NarShaddaaRefugees);
            let favor = read_global_any(runner, "302NAR_Refugee_Favor");
            if refugee_evac_eligible(rep, favor) && set_bit_a(runner, MID_A_REF_EVAC_CORRIDOR) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    6,
                    "Pre-Staged Citadel Refugee Evacuation Corridors",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Coordinated Frontier Civilian Relief Routes",
                );
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }

        // --- Serocco Actions ---
        S_ACT_SER_TAC => {
            let rep = get_rep(runner, FactionId::Serroco);
            if (0..10).contains(&rep) && speaker_effective_int(runner) >= 14 {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    10,
                    "Rebuilt Serocco Perimeter Fire-Lanes",
                );
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_SER_PAY => {
            let rep = get_rep(runner, FactionId::Serroco);
            if rep < 10 && spend_credits(runner, 350) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    10,
                    "Supplied Serocco Veterans With Fresh Power Cells",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -4,
                    "Armed Rival Serocco Veterans",
                );
                if rep >= 0 {
                    award_xp(runner, owner, 250);
                }
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_SER_LS => {
            if (get_rep(runner, FactionId::Serroco) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "302NAR_Serroco") == 2)
                && set_bit_a(runner, MID_A_SER_MUSTER_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    8,
                    "Swore Serocco Honor-Defense Muster for Telos",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    4,
                    "Recruited Veteran Militia for Citadel Defense",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 4);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_SER_DS => {
            if (get_rep(runner, FactionId::Serroco) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "302NAR_Serroco") == 2)
                && set_bit_a(runner, MID_A_SER_MUSTER_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    8,
                    "Signed Serocco Blood-Price Mercenary Contract",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::NarShaddaaRefugees,
                    -6,
                    "Unleashed Armed Serocco Salvagers",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_SER_PR => {
            if (get_rep(runner, FactionId::Serroco) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "302NAR_Serroco") == 2)
                && set_bit_a(runner, MID_A_SER_MUSTER_DONE)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Serroco,
                    8,
                    "Forged Mandalorian-Wars Veteran Muster Compact",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Linked Serocco Veterans to Shadow Transport Grid",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_SER_ARM => {
            if get_rep(runner, FactionId::Serroco) >= UNLOCK_TIER_TRUSTED_CONTENT
                && set_bit_a(runner, MID_A_SER_SURPLUS_ARMS)
            {
                give_party_item(runner, ITEM_SEROCCO_ARMS);
                award_xp(runner, owner, 400);
            }
            Some(None)
        }

        // --- Hutt Cartel Actions ---
        S_ACT_HUT_PRS => {
            let rep = get_rep(runner, FactionId::Hutts);
            if (0..10).contains(&rep) && speaker_effective_skill(runner, SKILL_PERSUADE) >= 10 {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Hutts,
                    10,
                    "Persuaded Vogga's Factor to Open Cartel Dock Credit",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -4,
                    "Undercut Exchange Dock Tariffs",
                );
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_HUT_BND => {
            let rep = get_rep(runner, FactionId::Hutts);
            if rep < 10 && spend_credits(runner, 400) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Hutts,
                    10,
                    "Posted Hutt Cartel Transit Bond With Vogga's Factor",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -4,
                    "Undercut Exchange Dock Tariffs",
                );
                if rep >= 0 {
                    award_xp(runner, owner, 250);
                }
                set_journal_state(runner, JRL_MID_NAR, 10, false);
            }
            Some(None)
        }
        S_ACT_HUT_LS => {
            if (get_rep(runner, FactionId::Hutts) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "200TEL_Fuel") >= 4)
                && set_bit_a(runner, MID_A_HUTT_FUEL_PACT)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Hutts,
                    10,
                    "Sealed Vogga Fuel-Line Transit Pact",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    8,
                    "Secured Orbital Fuel Lifeline for Citadel Station",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Stabilized Outer Rim Fuel Corridor",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 4);
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_HUT_DS => {
            if (get_rep(runner, FactionId::Hutts) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "200TEL_Fuel") >= 4)
                && set_bit_a(runner, MID_A_HUTT_FUEL_PACT)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Hutts,
                    10,
                    "Monopolized Wartime Telos Fuel Surcharge With Cartel",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Exchange,
                    -8,
                    "Cut Exchange Out of Nar Shaddaa Fuel Lanes",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Banked Cartel Smuggling Corridor Leverage",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_credits(runner, owner, 500);
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }
        S_ACT_HUT_PR => {
            if (get_rep(runner, FactionId::Hutts) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "200TEL_Fuel") >= 4)
                && set_bit_a(runner, MID_A_HUTT_FUEL_PACT)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Hutts,
                    10,
                    "Commissioned Armed Hutt Blockade-Breaker Freighters",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    6,
                    "Protected Telos Reserve Fuel Convoy Lanes",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Synchronized Cartel Freighters Under Shadow Transponders",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_MID_NAR, 30, true);
            }
            Some(None)
        }

        // --- Onderon Royalists Actions ---
        S_ACT_ROY_CHT => {
            if set_bit_b(runner, MID_B_OND_CHARTER_ACK) {
                let c = read_raw_u8(runner, GLOBAL_OND_DIP_END);
                if c == OND_END_LIGHT || c == OND_END_NEUTRAL {
                    adjust_rep_with_notice(
                        runner,
                        FactionId::OnderonRoyalists,
                        8,
                        "Honored Queen Talia's Citadel Ecological Charter in Iziz",
                    );
                    adjust_rep_with_notice(
                        runner,
                        FactionId::Republic,
                        4,
                        "Confirmed Telos-Onderon Diplomatic Continuity",
                    );
                } else if c == OND_END_DARK {
                    adjust_rep_with_notice(
                        runner,
                        FactionId::OnderonRoyalists,
                        -6,
                        "Acknowledged Sabotaged Citadel Ecological Charter",
                    );
                }
                award_xp(runner, owner, 300);
                set_journal_state(runner, JRL_MID_OND, 10, false);
            }
            Some(None)
        }
        S_ACT_ROY_AID => {
            let rep = get_rep(runner, FactionId::OnderonRoyalists);
            if rep < 10 && spend_credits(runner, 300) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    10,
                    "Funded Royalist Supply Relays in Iziz",
                );
                if rep >= 0 {
                    award_xp(runner, owner, 250);
                }
                set_journal_state(runner, JRL_MID_OND, 10, false);
            }
            Some(None)
        }
        S_ACT_ROY_LS => {
            if (get_rep(runner, FactionId::OnderonRoyalists) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "506OND_End") == 1)
                && set_bit_b(runner, MID_B_OND_ROY_BACKED)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    10,
                    "Secured Royalist Cruiser Wing & Relief Convoys",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    8,
                    "Strengthened Onderon-Republic Fleet Alliance",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    -8,
                    "Backed Queen Talia's Loyalists Against Vaklu",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 4);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }
        S_ACT_ROY_PR => {
            if (get_rep(runner, FactionId::OnderonRoyalists) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "506OND_End") == 1)
                && set_bit_b(runner, MID_B_OND_ROY_BACKED)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    10,
                    "Committed Royalist Escorts Under Joint Defense Protocol",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    6,
                    "Locked Onderon-Telos Orbital Defense Link",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    -8,
                    "Denied Separatist Control of Iziz Orbit",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }

        // --- Onderon Separatists Actions ---
        S_ACT_SEP_CHT => {
            if set_bit_b(runner, MID_B_OND_CHARTER_ACK) {
                let c = read_raw_u8(runner, GLOBAL_OND_DIP_END);
                if c == OND_END_DARK {
                    adjust_rep_with_notice(
                        runner,
                        FactionId::OnderonSeparatists,
                        8,
                        "Recognized Vaklu's Citadel Charter Victory in Iziz",
                    );
                } else {
                    adjust_rep_with_notice(
                        runner,
                        FactionId::OnderonSeparatists,
                        -4,
                        "Challenged Over Citadel Ecological Charter",
                    );
                }
                award_xp(runner, owner, 300);
                set_journal_state(runner, JRL_MID_OND, 10, false);
            }
            Some(None)
        }
        S_ACT_SEP_AID => {
            let rep = get_rep(runner, FactionId::OnderonSeparatists);
            if rep < 10 && spend_credits(runner, 300) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    10,
                    "Supplied Vaklu Orbital Scouts in Iziz",
                );
                if rep >= 0 {
                    award_xp(runner, owner, 250);
                }
                set_journal_state(runner, JRL_MID_OND, 10, false);
            }
            Some(None)
        }
        S_ACT_SEP_DS => {
            if (get_rep(runner, FactionId::OnderonSeparatists) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "506OND_End") == 2)
                && set_bit_b(runner, MID_B_OND_SEP_BACKED)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    10,
                    "Unleashed Separatist Blockade Runners Across Rim",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    -8,
                    "Undermined Queen Talia's Orbital Patrols",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_credits(runner, owner, 500);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }
        S_ACT_SEP_PR => {
            if (get_rep(runner, FactionId::OnderonSeparatists) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "506OND_End") == 2)
                && set_bit_b(runner, MID_B_OND_SEP_BACKED)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonSeparatists,
                    10,
                    "Redirected Separatist Raiders Against Sith Flanks",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Captured Separatist Privateer Transponder Codes",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::OnderonRoyalists,
                    -6,
                    "Negotiated Directly With Vaklu's Blockade Command",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }

        // --- Mandalorian Clan Ordo Actions ---
        S_ACT_MND_TAC => {
            let rep = get_rep(runner, FactionId::Mandalorians);
            if (0..10).contains(&rep)
                && (speaker_effective_int(runner) >= 14
                    || speaker_effective_skill(runner, SKILL_AWARENESS) >= 10)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Mandalorians,
                    10,
                    "Proven Mandalorian-Wars Tactical Doctrine on Dxun",
                );
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_MID_OND, 10, false);
            }
            Some(None)
        }
        S_ACT_MND_LS => {
            if (get_rep(runner, FactionId::Mandalorians) >= TIER_TRUSTED_MIN
                || crate::phase_d::is_mandalore_in_party(runner))
                && set_bit_b(runner, MID_B_MANDO_MUSTER)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Mandalorians,
                    10,
                    "Swore Clan Ordo Honor-Vanguard Muster for Ravager Strike",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 4);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }
        S_ACT_MND_DS => {
            if (get_rep(runner, FactionId::Mandalorians) >= TIER_TRUSTED_MIN
                || crate::phase_d::is_mandalore_in_party(runner))
                && set_bit_b(runner, MID_B_MANDO_MUSTER)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Mandalorians,
                    10,
                    "Swore Clan Ordo Blood-Oath for Ravager Boarding Assault",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }
        S_ACT_MND_PR => {
            if (get_rep(runner, FactionId::Mandalorians) >= TIER_TRUSTED_MIN
                || crate::phase_d::is_mandalore_in_party(runner))
                && set_bit_b(runner, MID_B_MANDO_MUSTER)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Mandalorians,
                    10,
                    "Forged Clan Ordo Ravager Vanguard Compact",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_OND, 30, true);
            }
            Some(None)
        }
        S_ACT_MND_BSK => {
            if get_rep(runner, FactionId::Mandalorians) >= TIER_REVERED_MIN
                && set_bit_b(runner, MID_B_MANDO_BESKAR)
            {
                give_party_item(runner, ITEM_MANDO_BESKAR);
                award_xp(runner, owner, 500);
            }
            Some(None)
        }

        // --- Dantooine Republic Actions ---
        S_ACT_DAN_AUD => {
            let rep = get_rep(runner, FactionId::Republic);
            if (0..10).contains(&rep)
                && (speaker_effective_skill(runner, SKILL_COMPUTER_USE) >= 10
                    || speaker_effective_skill(runner, SKILL_PERSUADE) >= 10)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Optimized Khoonda Perimeter Sensor & Turret Grid",
                );
                award_xp(runner, owner, 250);
                set_journal_state(runner, JRL_MID_DAN, 10, false);
            }
            Some(None)
        }
        S_ACT_DAN_PAY => {
            let rep = get_rep(runner, FactionId::Republic);
            if rep < 10 && spend_credits(runner, 300) {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Funded Emergency Khoonda Militia Supplies",
                );
                if rep >= 0 {
                    award_xp(runner, owner, 250);
                }
                set_journal_state(runner, JRL_MID_DAN, 10, false);
            }
            Some(None)
        }
        S_ACT_DAN_LS => {
            if (get_rep(runner, FactionId::Republic) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "601DAN_Winners") == 1)
                && set_bit_b(runner, MID_B_DAN_KHOONDA_LOG)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Linked Khoonda Supply Relays to Citadel Station",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    6,
                    "Reinforced Frontier Security Logistics",
                );
                shift_alignment(runner, owner, ALIGN_LIGHT, 4);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_DAN, 30, true);
            }
            Some(None)
        }
        S_ACT_DAN_DS => {
            if (get_rep(runner, FactionId::Republic) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "601DAN_Winners") == 1)
                && set_bit_b(runner, MID_B_DAN_KHOONDA_LOG)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Imposed Martial-Law Requisition Across Khoonda Plains",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    6,
                    "Centralized Frontier Garrison Logistics",
                );
                shift_alignment(runner, owner, ALIGN_DARK, 5);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_DAN, 30, true);
            }
            Some(None)
        }
        S_ACT_DAN_PR => {
            if (get_rep(runner, FactionId::Republic) >= TIER_TRUSTED_MIN
                || read_global_any(runner, "601DAN_Winners") == 1)
                && set_bit_b(runner, MID_B_DAN_KHOONDA_LOG)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    10,
                    "Streamlined Outer Rim Military Dispatch Network",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::Tsf,
                    6,
                    "Synchronized Khoonda & Telos Orbital Relays",
                );
                crate::disturbances::award_undivided_alignment(runner, 2);
                award_xp(runner, owner, 450);
                set_journal_state(runner, JRL_MID_DAN, 30, true);
            }
            Some(None)
        }
        S_ACT_DAN_APX => {
            if get_rep(runner, FactionId::Republic) >= TIER_REVERED_MIN
                && set_bit_b(runner, MID_B_DAN_REPUB_APEX)
            {
                adjust_rep_with_notice(
                    runner,
                    FactionId::Republic,
                    8,
                    "Issued Admiral Onasi's Encrypted Telos Fleet Cipher",
                );
                adjust_rep_with_notice(
                    runner,
                    FactionId::GotoShadowNetwork,
                    6,
                    "Synchronized Republic Jump Vectors Across Outer Rim",
                );
                award_xp(runner, owner, 500);
                set_journal_state(runner, JRL_MID_DAN, 30, true);
            }
            Some(None)
        }

        // --- Wave 5 Paired WIS/INT Socratic Cycle Conditionals ---
        S_W5_EX_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_EXCH) == 0 && speaker_effective_wis(runner) >= 14,
        ))),
        S_W5_EX_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_EXCH) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_EXK_WIS => Some(Some(i32::from(
            (mask_a(runner) & MID_A_EXCH_REVENGE_BEAT) == 0
                && speaker_effective_wis(runner) >= 14,
        ))),
        S_W5_RF_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_QUAD) == 0 && speaker_effective_wis(runner) >= 14,
        ))),
        S_W5_RF_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_QUAD) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_SR_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_QUAD) == 0 && speaker_effective_wis(runner) >= 14,
        ))),
        S_W5_SR_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_QUAD) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_HT_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_HUTT) == 0 && speaker_effective_wis(runner) >= 14,
        ))),
        S_W5_HT_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_NAR_HUTT) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_RY_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_OND_WAR) == 0 && speaker_effective_wis(runner) >= 15,
        ))),
        S_W5_RY_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_OND_WAR) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_SP_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_OND_WAR) == 0 && speaker_effective_wis(runner) >= 15,
        ))),
        S_W5_SP_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_OND_WAR) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_MN_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_DXN_WAR) == 0 && speaker_effective_wis(runner) >= 15,
        ))),
        S_W5_MN_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_DXN_WAR) == 0 && speaker_effective_int(runner) >= 15,
        ))),
        S_W5_DN_WIS => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_DAN_REP) == 0 && speaker_effective_wis(runner) >= 15,
        ))),
        S_W5_DN_INT => Some(Some(i32::from(
            (w5_mask(runner) & W5_BIT_DAN_REP) == 0 && speaker_effective_int(runner) >= 16,
        ))),

        // --- Wave 5 Escape-Safe WIS/INT Forensic Deduction Commit Actions ---
        S_A_W5_EXW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_EXCH,
                CYCLE_A_NAR_SUFFERING,
                true,
                14,
                FactionId::Exchange,
                4,
                NOTICE_W5_EXW,
                300,
            );
            Some(None)
        }
        S_A_W5_EXI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_EXCH,
                CYCLE_A_NAR_SUFFERING,
                false,
                15,
                FactionId::Exchange,
                4,
                NOTICE_W5_EXI,
                300,
            );
            Some(None)
        }
        S_A_W5_RFW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_QUAD,
                CYCLE_A_NAR_SUFFERING,
                true,
                14,
                FactionId::NarShaddaaRefugees,
                4,
                NOTICE_W5_RFW,
                300,
            );
            Some(None)
        }
        S_A_W5_RFI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_QUAD,
                CYCLE_A_NAR_SUFFERING,
                false,
                15,
                FactionId::NarShaddaaRefugees,
                4,
                NOTICE_W5_RFI,
                300,
            );
            Some(None)
        }
        S_A_W5_SRW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_QUAD,
                CYCLE_A_NAR_SUFFERING,
                true,
                14,
                FactionId::Serroco,
                4,
                NOTICE_W5_SRW,
                300,
            );
            Some(None)
        }
        S_A_W5_SRI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_QUAD,
                CYCLE_A_NAR_SUFFERING,
                false,
                15,
                FactionId::Serroco,
                4,
                NOTICE_W5_SRI,
                300,
            );
            Some(None)
        }
        S_A_W5_HTW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_HUTT,
                CYCLE_A_NAR_SUFFERING,
                true,
                14,
                FactionId::Hutts,
                4,
                NOTICE_W5_HTW,
                300,
            );
            Some(None)
        }
        S_A_W5_HTI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_NAR_HUTT,
                CYCLE_A_NAR_SUFFERING,
                false,
                15,
                FactionId::Hutts,
                4,
                NOTICE_W5_HTI,
                300,
            );
            Some(None)
        }
        S_A_W5_RYW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_OND_WAR,
                CYCLE_A_OND_WAR_CYCLE,
                true,
                15,
                FactionId::OnderonRoyalists,
                4,
                NOTICE_W5_RYW,
                350,
            );
            Some(None)
        }
        S_A_W5_RYI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_OND_WAR,
                CYCLE_A_OND_WAR_CYCLE,
                false,
                15,
                FactionId::OnderonRoyalists,
                4,
                NOTICE_W5_RYI,
                350,
            );
            Some(None)
        }
        S_A_W5_SPW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_OND_WAR,
                CYCLE_A_OND_WAR_CYCLE,
                true,
                15,
                FactionId::OnderonSeparatists,
                4,
                NOTICE_W5_SPW,
                350,
            );
            Some(None)
        }
        S_A_W5_SPI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_OND_WAR,
                CYCLE_A_OND_WAR_CYCLE,
                false,
                15,
                FactionId::OnderonSeparatists,
                4,
                NOTICE_W5_SPI,
                350,
            );
            Some(None)
        }
        S_A_W5_MNW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_DXN_WAR,
                CYCLE_A_OND_WAR_CYCLE,
                true,
                15,
                FactionId::Mandalorians,
                4,
                NOTICE_W5_MNW,
                350,
            );
            Some(None)
        }
        S_A_W5_MNI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_DXN_WAR,
                CYCLE_A_OND_WAR_CYCLE,
                false,
                15,
                FactionId::Mandalorians,
                4,
                NOTICE_W5_MNI,
                350,
            );
            Some(None)
        }
        S_A_W5_DNW => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_DAN_REP,
                CYCLE_A_DAN_REP_CADENCE,
                true,
                15,
                FactionId::Republic,
                4,
                NOTICE_W5_DNW,
                350,
            );
            Some(None)
        }
        S_A_W5_DNI => {
            commit_w5_cycle_deduction(
                runner,
                owner,
                W5_BIT_DAN_REP,
                CYCLE_A_DAN_REP_CADENCE,
                false,
                16,
                FactionId::Republic,
                4,
                NOTICE_W5_DNI,
                350,
            );
            Some(None)
        }
        _ => None,
    }
}

// ====================================================================================================
// Entity Spawners & Idempotent Module Hook (`301nar`, `302nar`, `303nar`, `502ond`, `401dxn`, `601dan`)
// ====================================================================================================

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_hub_npc(
    runner: &mut Runner,
    tag: &[u8],
    name: &str,
    appearance: u16,
    pos: [f32; 3],
    yaw: f32,
    dlg: &str,
    talk_script: &str,
    combatant: bool,
) -> bool {
    if find_creature_by_tag(runner, tag).is_some() {
        return false;
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = tag.to_vec();
    c.object.set_position(pos.map(f32::to_bits), false);
    c.object
        .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
    c.object.plot = u32::from(!combatant);
    c.object.max_hp = if combatant { 150 } else { 200 };
    c.object.current_hp = c.object.max_hp;
    c.current_hit_points_read = c.object.max_hp as i16;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, name.as_bytes().to_vec())],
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
    c.stats.good_evil = if combatant { 25 } else { 50 };
    c.stats.base_alignment = c.stats.good_evil;
    c.appearance.appearance_type = appearance;
    c.stats.appearance_type = appearance;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.conversation = resref16(dlg);
    c.multiplier_set = 0;
    if combatant {
        c.stats.natural_ac = 4;
        c.stats.abilities = [14, 15, 12, 10, 14, 10];
        c.stats.rules.ability_modifiers = [2, 2, 2, 1, 0, 0];
        c.stats.rules.class_count = 1;
        c.stats.rules.classes[0].class = 5; // Soldier
        c.stats.rules.classes[0].level = 10;
        let wep_id = runner.server.ids.allocate(false);
        let mut wep = tsl_world::Item::new(wep_id);
        let wep_res = resref16("w_blaste_01");
        let (loaded, _) = tsl_world::git::load_item_template(
            &mut wep,
            &wep_res,
            &mut runner.server.ids,
            &runner.server.resman,
            &tsl_world::NoTalk,
            &runner.server.rules,
        );
        if loaded {
            wep.flags |= tsl_world::item::flags::IDENTIFIED;
            c.equipment.push((0x10, wep));
        }
    }
    for slot in &mut c.scripts {
        slot.clear();
    }
    if !talk_script.is_empty() {
        c.scripts[7] = talk_script.as_bytes().to_vec();
    }
    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    true
}

/// Ensures midgame planetary faction hubs & reactivity spawns are active across `301nar`, `302nar`,
/// `303nar`, `502ond`, `401dxn`, and `601dan`. 100% idempotent; returns count of newly spawned NPCs.
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    let _ = faction_bridge::poll_and_sync(runner);
    ensure_globals(runner);
    let module = active_module_lower(runner);
    if !matches!(
        module.as_str(),
        "301nar" | "302nar" | "303nar" | "502ond" | "401dxn" | "601dan"
    ) {
        return 0;
    }
    register_dialogues(runner);
    let mut added = 0usize;
    match module.as_str() {
        "301nar" => {
            let exch_standing = faction_bridge::get_standing(runner, FactionId::Exchange);
            let revenge_done = (mask_a(runner) & MID_A_EXCH_REVENGE_BEAT) != 0;
            if exch_standing.is_hostile_or_worse() && !revenge_done {
                if spawn_hub_npc(
                    runner,
                    TAG_EXCH_KILLER,
                    "Krel Varro (Exchange Hitman)",
                    APP_EXCH_KILLER,
                    POS_301_EXCH_KILLER,
                    YAW_301_EXCH_KILLER,
                    DLG_EXCH_REVENGE,
                    S_OBJ_EXCH_K,
                    true,
                ) {
                    added += 1;
                }
                if spawn_hub_npc(
                    runner,
                    TAG_EXCH_ENF1,
                    "Exchange Retaliation Enforcer",
                    APP_EXCH_ENFORCER,
                    POS_301_EXCH_ENF1,
                    YAW_301_EXCH_KILLER,
                    "",
                    "",
                    true,
                ) {
                    added += 1;
                }
                if spawn_hub_npc(
                    runner,
                    TAG_EXCH_ENF2,
                    "Exchange Retaliation Enforcer",
                    APP_EXCH_ENFORCER,
                    POS_301_EXCH_ENF2,
                    YAW_301_EXCH_KILLER,
                    "",
                    "",
                    true,
                ) {
                    added += 1;
                }
            } else if !exch_standing.is_hostile_or_worse() {
                if spawn_hub_npc(
                    runner,
                    TAG_EXCH_HANDLER,
                    "Vossk Dal (Exchange Handler)",
                    APP_EXCH_HANDLER,
                    POS_301_EXCH_HANDLER,
                    YAW_301_EXCH_HANDLER,
                    DLG_EXCH_SUMMIT,
                    S_OBJ_EXCH_H,
                    false,
                ) {
                    added += 1;
                }
            }
        }
        "302nar" => {
            if spawn_hub_npc(
                runner,
                TAG_REF_BROKER,
                "Sera-Lin (Refugee Broker)",
                APP_REF_BROKER,
                POS_302_REF_BROKER,
                YAW_302_REF_BROKER,
                DLG_REF_BROKER,
                S_OBJ_REF_B,
                false,
            ) {
                added += 1;
            }
            if spawn_hub_npc(
                runner,
                TAG_SER_QUARTER,
                "Brenn Tor (Serocco Quartermaster)",
                APP_SER_QUARTER,
                POS_302_SER_QUARTER,
                YAW_302_SER_QUARTER,
                DLG_SER_MUSTER,
                S_OBJ_SER_Q,
                false,
            ) {
                added += 1;
            }
        }
        "303nar" => {
            if spawn_hub_npc(
                runner,
                TAG_HUTT_FACTOR,
                "Grakk Voss (Hutt Cartel Factor)",
                APP_HUTT_FACTOR,
                POS_303_HUTT_FACTOR,
                YAW_303_HUTT_FACTOR,
                DLG_HUTT_PACT,
                S_OBJ_HUTT_F,
                false,
            ) {
                added += 1;
            }
        }
        "502ond" => {
            if spawn_hub_npc(
                runner,
                TAG_OND_ROYAL,
                "Captain Taren Hal (Royalist)",
                APP_OND_ROYAL,
                POS_502_OND_ROYAL,
                YAW_502_OND_ROYAL,
                DLG_OND_ROYAL,
                S_OBJ_OND_R,
                false,
            ) {
                added += 1;
            }
            if spawn_hub_npc(
                runner,
                TAG_OND_SEPAR,
                "Major Korv Vex (Separatist)",
                APP_OND_SEPAR,
                POS_502_OND_SEPAR,
                YAW_502_OND_SEPAR,
                DLG_OND_SEPAR,
                S_OBJ_OND_S,
                false,
            ) {
                added += 1;
            }
        }
        "401dxn" => {
            if spawn_hub_npc(
                runner,
                TAG_MANDO_MUSTER,
                "Keldar Ordo (Clan Ordo Marshal)",
                APP_MANDO_MUSTER,
                POS_401_MANDO_MUSTER,
                YAW_401_MANDO_MUSTER,
                DLG_MANDO_MUSTER,
                S_OBJ_MANDO,
                false,
            ) {
                added += 1;
            }
        }
        "601dan" => {
            if spawn_hub_npc(
                runner,
                TAG_DAN_LOGISTICS,
                "Lt. Maris Tane (Republic Logistics)",
                APP_DAN_LOGISTICS,
                POS_601_DAN_LOGISTICS,
                YAW_601_DAN_LOGISTICS,
                DLG_DAN_LOGISTICS,
                S_OBJ_DAN_R,
                false,
            ) {
                added += 1;
            }
        }
        _ => {}
    }
    added
}

// ====================================================================================================
// Unit Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faction_bridge::{
        GLOBAL_REP_APPLIED_A, GLOBAL_REP_APPLIED_B, GLOBAL_REP_APPLIED_C, set_rep,
    };
    use crate::server::{Server, SimArea};
    use tsl_dialogue::model::res_text;

    fn make_runner(module: &str, int_score: u8, comp: i8, awr: i8, pers: i8, credits: i64) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module.to_string();
        server.module.entry_area = module.to_string();
        let area_id = server.ids.allocate(false);
        server.area = Some(SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        ));
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        pc.stats.abilities = [12, 12, int_score, 12, 12, 12];
        pc.stats.rules.skill_ranks = vec![comp, 0, 0, awr, pers, 0, 0, 0];
        server.register_creature(pc, None);
        server.party.creatures = vec![pc_id.0];
        server.party.controlled = Some(pc_id.0);
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".into(),
            credits,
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
        Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap())
    }

    #[test]
    fn all_nine_dialogues_and_journals_are_pure_ascii_diegetic_link_valid_and_dispatched() {
        let dlgs = [
            (DLG_EXCH_SUMMIT, build_exchange_summit_dlg()),
            (DLG_EXCH_REVENGE, build_exchange_revenge_dlg()),
            (DLG_REF_BROKER, build_refugee_broker_dlg()),
            (DLG_SER_MUSTER, build_serocco_muster_dlg()),
            (DLG_HUTT_PACT, build_hutt_factor_dlg()),
            (DLG_OND_ROYAL, build_onderon_royalist_dlg()),
            (DLG_OND_SEPAR, build_onderon_separatist_dlg()),
            (DLG_MANDO_MUSTER, build_mando_muster_dlg()),
            (DLG_DAN_LOGISTICS, build_dantooine_logistics_dlg()),
        ];
        let raw_mod_ids = [
            "201tel", "202tel", "231tel", "232tel", "233tel", "301nar", "302nar", "303nar",
            "502ond", "401dxn", "601dan",
        ];
        for (name, dlg) in &dlgs {
            assert!(dlg.ok && dlg.stage == Stage::Done, "{name} invalid");
            let mut scripts = Vec::new();
            for s in &dlg.starting {
                assert!((s.index as usize) < dlg.entries.len(), "{name} starting OOB");
                let a = res_text(&s.active);
                if !a.is_empty() {
                    scripts.push(a);
                }
            }
            let override_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("pack")
                .join("override");
            for (i, e) in dlg.entries.iter().enumerate() {
                let expected_vo: Option<&str> = match (*name, i) {
                    ("pr_mf_exchs", 7) => Some("pr_w5_mid01"),
                    ("pr_mf_exchs", 8) => Some("pr_w5_mid02"),
                    ("pr_mf_exchr", 4) => Some("pr_w5_mid03"),
                    ("pr_mf_refbr", 6) => Some("pr_w5_mid04"),
                    ("pr_mf_refbr", 7) => Some("pr_w5_mid05"),
                    ("pr_mf_serqm", 6) => Some("pr_w5_mid06"),
                    ("pr_mf_serqm", 7) => Some("pr_w5_mid07"),
                    ("pr_mf_huttp", 5) => Some("pr_w5_mid08"),
                    ("pr_mf_huttp", 6) => Some("pr_w5_mid09"),
                    ("pr_mf_ondry", 5) => Some("pr_w5_mid10"),
                    ("pr_mf_ondry", 6) => Some("pr_w5_mid11"),
                    ("pr_mf_ondsp", 5) => Some("pr_w5_mid12"),
                    ("pr_mf_ondsp", 6) => Some("pr_w5_mid13"),
                    ("pr_mf_mndms", 6) => Some("pr_w5_mid14"),
                    ("pr_mf_mndms", 7) => Some("pr_w5_mid15"),
                    ("pr_mf_danlg", 6) => Some("pr_w5_mid16"),
                    ("pr_mf_danlg", 7) => Some("pr_w5_mid17"),
                    _ => None,
                };
                if let Some(vo) = expected_vo {
                    assert_eq!(res_text(&e.sound), vo, "{name} E{i} expected bespoke VO {vo}");
                    assert_eq!(e.no_vo, 0, "{name} E{i} no_vo must be 0");
                    assert_eq!(e.sound_exists, 1, "{name} E{i} sound_exists must be 1");
                    assert_eq!(e.wait_flags, 2, "{name} E{i} wait_flags must be 2");
                    let wav = std::fs::read(override_dir.join(format!("{vo}.wav")))
                        .unwrap_or_else(|err| panic!("{name} E{i}: missing {vo}.wav: {err}"));
                    assert!(wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE");
                    assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "{vo}: PCM");
                    assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "{vo}: mono");
                    assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 48_000, "{vo}: 48 kHz");
                    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "{vo}: 16-bit");
                    let lip_bytes = std::fs::read(override_dir.join(format!("{vo}.lip")))
                        .unwrap_or_else(|err| panic!("{name} E{i}: missing {vo}.lip: {err}"));
                    let lip = tsl_formats::lip::Lip::parse(&lip_bytes)
                        .unwrap_or_else(|err| panic!("{name} E{i}: bad {vo}.lip: {err}"));
                    assert!(lip.length > 0.5 && lip.keys.len() >= 4 && lip.curve(0.0).is_some());
                } else {
                    assert_eq!(e.sound, [0; 16], "{name} E{i} violates Rule 10 (non-empty sound)");
                    assert_eq!(e.sound_exists, 0, "{name} E{i} violates Rule 10 (sound_exists != 0)");
                }
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} non-ASCII");
                assert!(
                    !txt.contains('*') && !txt.contains('{') && !txt.contains('}'),
                    "{name} E{i} contains forbidden markdown/stage chars"
                );
                let low = txt.to_ascii_lowercase();
                for m in raw_mod_ids {
                    assert!(!low.contains(m), "{name} E{i} leaked raw module ID {m}");
                }
                let sc = res_text(&e.script);
                if !sc.is_empty() {
                    scripts.push(sc);
                }
                for l in &e.links {
                    assert!((l.index as usize) < dlg.replies.len(), "{name} E{i} link OOB");
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        scripts.push(a);
                    }
                }
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                assert_eq!(r.sound, [0; 16], "{name} R{i} violates Rule 10 (non-empty sound)");
                assert_eq!(r.sound_exists, 0, "{name} R{i} violates Rule 10 (sound_exists != 0)");
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{i} non-ASCII");
                assert!(
                    !txt.contains('*') && !txt.contains('{') && !txt.contains('}'),
                    "{name} R{i} contains forbidden markdown/stage chars"
                );
                let low = txt.to_ascii_lowercase();
                for m in raw_mod_ids {
                    assert!(!low.contains(m), "{name} R{i} leaked raw module ID {m}");
                }
                let sc = res_text(&r.script);
                if !sc.is_empty() {
                    scripts.push(sc);
                }
                for l in &r.links {
                    assert!((l.index as usize) < dlg.entries.len(), "{name} R{i} link OOB");
                    let a = res_text(&l.active);
                    if !a.is_empty() {
                        scripts.push(a);
                    }
                }
            }
            for sc in scripts {
                assert!(sc.len() <= 16, "{name} script {sc} > 16B");
                let mut probe = make_runner("301nar", 16, 12, 12, 14, 1000);
                assert!(
                    run_custom_dialogue_script(&mut probe, &sc, 0).is_some(),
                    "{name}: script '{sc}' NOT dispatched by run_custom_dialogue_script!"
                );
            }
        }
        for (plot, st) in [
            (JRL_MID_NAR, 10),
            (JRL_MID_NAR, 20),
            (JRL_MID_NAR, 30),
            (JRL_MID_OND, 10),
            (JRL_MID_OND, 30),
            (JRL_MID_DAN, 10),
            (JRL_MID_DAN, 30),
        ] {
            let (title, body, _, _) = custom_journal_entry(plot, st).expect("journal entry");
            assert!(title.is_ascii() && body.is_ascii());
            let low = body.to_ascii_lowercase();
            for m in raw_mod_ids {
                assert!(!low.contains(m), "journal {plot}/{st} leaked raw module ID {m}");
            }
        }
    }

    #[test]
    fn nar_shaddaa_exchange_summit_vs_citadel_revenge_hit_squad_and_idempotency() {
        // 1. Hostile Exchange (<= -25 from Citadel Station) spawns Citadel-Revenge Hit Squad (3 NPCs)!
        let mut r_bad = make_runner("301nar", 12, 4, 4, 4, 500);
        set_rep(&mut r_bad, FactionId::Exchange, -30);
        assert_eq!(ensure_module_hooks(&mut r_bad), 3);
        assert!(find_creature_by_tag(&r_bad, TAG_EXCH_KILLER).is_some());
        assert!(find_creature_by_tag(&r_bad, TAG_EXCH_HANDLER).is_none());

        // Trigger combat & defeat Varro -> idempotent payout, TSF/Refugee boost, Exchange drop!
        run_custom_dialogue_script(&mut r_bad, S_ACT_EXK_FGT, 0);
        let killer_id = find_creature_by_tag(&r_bad, TAG_EXCH_KILLER).unwrap();
        assert_eq!(r_bad.creature_of(killer_id).unwrap().data.stats.faction, FACTION_HOSTILE_1);
        on_creature_defeated(&mut r_bad, killer_id);
        assert!(midgame_faction_summary(&r_bad).exchange_revenge_resolved);
        assert_eq!(get_rep(&r_bad, FactionId::Tsf), 4);
        assert_eq!(get_rep(&r_bad, FactionId::NarShaddaaRefugees), 4);
        assert_eq!(get_rep(&r_bad, FactionId::Exchange), -38);
        // Repeated defeat call is 100% idempotent!
        on_creature_defeated(&mut r_bad, killer_id);
        assert_eq!(get_rep(&r_bad, FactionId::Exchange), -38);

        // 2. Trusted/Revered Exchange (+29 from Telos Samhan + Luxa/Slusk) spawns Handler Vossk Dal!
        let mut r_good = make_runner("301nar", 14, 6, 6, 12, 500);
        set_rep(&mut r_good, FactionId::Exchange, 29);
        assert_eq!(ensure_module_hooks(&mut r_good), 1);
        assert!(find_creature_by_tag(&r_good, TAG_EXCH_HANDLER).is_some());
        assert!(find_creature_by_tag(&r_good, TAG_EXCH_KILLER).is_none());
        assert_eq!(run_custom_dialogue_script(&mut r_good, S_EX_TRUST, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r_good, S_EX_HI_OPEN, 0), Some(Some(0)));

        // Resolve Power-Vacuum Summit (Purple Shadow Leverage -> +8 Exchange, +6 G0-T0, +2 Undivided).
        run_custom_dialogue_script(&mut r_good, S_ACT_EX_PR, 0);
        assert_eq!(get_rep(&r_good, FactionId::Exchange), 37);
        assert_eq!(get_rep(&r_good, FactionId::GotoShadowNetwork), 6);
        assert!(midgame_faction_summary(&r_good).exchange_summit_done);
        // Re-running summit action must NOT double-award!
        run_custom_dialogue_script(&mut r_good, S_ACT_EX_PR, 0);
        assert_eq!(get_rep(&r_good, FactionId::Exchange), 37);

        // Reach Revered (+50) -> unlocks Syndicate Dock-Asset pact + belt item!
        set_rep(&mut r_good, FactionId::Exchange, 50);
        assert_eq!(run_custom_dialogue_script(&mut r_good, S_EX_HI_OPEN, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_good, S_ACT_EX_HI, 0);
        assert!(midgame_faction_summary(&r_good).exchange_revered_assets);
        assert_eq!(get_rep(&r_good, FactionId::GotoShadowNetwork), 12);
        // Zero touch on 7b4daae5 ledgers PR_REP_APPLIED_A/B/C!
        assert_eq!(read_raw_u8(&r_good, GLOBAL_REP_APPLIED_A), 0);
        assert_eq!(read_raw_u8(&r_good, GLOBAL_REP_APPLIED_B), 0);
        assert_eq!(read_raw_u8(&r_good, GLOBAL_REP_APPLIED_C), 0);
    }

    #[test]
    fn refugees_serocco_and_hutts_unlock_tiers_and_respect_hostile_gating() {
        let mut r = make_runner("302nar", 14, 6, 10, 10, 1200);
        // Below Trusted: cannot trigger Trusted unlocks directly (zero free-reward exploit!).
        run_custom_dialogue_script(&mut r, S_ACT_REF_NET, 0);
        run_custom_dialogue_script(&mut r, S_ACT_SER_PR, 0);
        assert!(!midgame_faction_summary(&r).refugees_network_unlocked);
        assert!(!midgame_faction_summary(&r).serocco_muster_signed);

        // Refugees: Trusted (+25) + Revered (+50) unlocks both Broker Network & Evac Corridors!
        set_rep(&mut r, FactionId::NarShaddaaRefugees, 25);
        run_custom_dialogue_script(&mut r, S_ACT_REF_NET, 0);
        assert!(midgame_faction_summary(&r).refugees_network_unlocked);
        set_rep(&mut r, FactionId::NarShaddaaRefugees, 50);
        run_custom_dialogue_script(&mut r, S_ACT_REF_EV, 0);
        assert!(midgame_faction_summary(&r).refugees_evac_corridor);

        // Serocco: Trusted (+25) unlocks Muster, +30 unlocks Surplus Arms Cache!
        set_rep(&mut r, FactionId::Serroco, 26);
        run_custom_dialogue_script(&mut r, S_ACT_SER_PR, 0);
        assert!(midgame_faction_summary(&r).serocco_muster_signed);
        assert_eq!(get_rep(&r, FactionId::Serroco), 34); // crosses +30!
        run_custom_dialogue_script(&mut r, S_ACT_SER_ARM, 0);
        assert!(midgame_faction_summary(&r).serocco_surplus_arms_claimed);

        // Hutts: `200TEL_Fuel >= 4` OR Trusted (+25) unlocks Vogga Fuel-Line Pact!
        set_rep(&mut r, FactionId::Hutts, 25);
        run_custom_dialogue_script(&mut r, S_ACT_HUT_PR, 0);
        assert!(midgame_faction_summary(&r).hutt_fuel_pact_sealed);
        assert_eq!(get_rep(&r, FactionId::Hutts), 35);
        assert_eq!(get_rep(&r, FactionId::Tsf), 12); // +6 Ref evac +6 Hutt fuel!
    }

    #[test]
    fn onderon_charter_continuity_dxun_mando_muster_and_dantooine_republic_logistics() {
        let mut r = make_runner("502ond", 15, 10, 10, 10, 1000);
        // Citadel Station Iziz Charter (Light Side) triggers Royalist continuity in Iziz!
        write_raw_u8(&mut r, GLOBAL_OND_DIP_END, OND_END_LIGHT);
        assert_eq!(run_custom_dialogue_script(&mut r, S_ROY_CHT_LS, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_ACT_ROY_CHT, 0);
        assert!(midgame_faction_summary(&r).onderon_charter_acknowledged);
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 8);
        assert_eq!(run_custom_dialogue_script(&mut r, S_ROY_CHT_LS, 0), Some(Some(0)));

        // Trusted Royalists (+25) unlocks cruiser & relief convoy pact!
        set_rep(&mut r, FactionId::OnderonRoyalists, 25);
        run_custom_dialogue_script(&mut r, S_ACT_ROY_LS, 0);
        assert!(midgame_faction_summary(&r).onderon_royalists_backed);
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 35);
        assert_eq!(get_rep(&r, FactionId::OnderonSeparatists), -8);

        // Dxun Mandalorians: Trusted (+25) unlocks Ravager Vanguard Muster; Revered (+50) unlocks Beskar cache!
        set_rep(&mut r, FactionId::Mandalorians, 25);
        run_custom_dialogue_script(&mut r, S_ACT_MND_PR, 0);
        assert!(midgame_faction_summary(&r).mandalorian_ravager_muster);
        set_rep(&mut r, FactionId::Mandalorians, 50);
        run_custom_dialogue_script(&mut r, S_ACT_MND_BSK, 0);
        assert!(midgame_faction_summary(&r).mandalorian_beskar_claimed);

        // Dantooine Republic: Trusted (+25) unlocks Khoonda Logistics; Revered (+50) unlocks Onasi Cipher!
        set_rep(&mut r, FactionId::Republic, 25);
        run_custom_dialogue_script(&mut r, S_ACT_DAN_LS, 0);
        assert!(midgame_faction_summary(&r).republic_khoonda_logistics);
        set_rep(&mut r, FactionId::Republic, 50);
        run_custom_dialogue_script(&mut r, S_ACT_DAN_APX, 0);
        assert!(midgame_faction_summary(&r).republic_onasi_cipher);
        assert!(midgame_faction_summary(&r).palindrome_asset_count() >= 4);
    }

    #[test]
    fn creature_dialogue_starts_under_event_dialogue_and_credits_go_to_exile_pc() {
        let mut r = make_runner("302nar", 12, 4, 4, 4, 500);
        assert_eq!(ensure_module_hooks(&mut r), 2);
        let broker_id = find_creature_by_tag(&r, TAG_REF_BROKER).expect("Sera-Lin spawned");
        r.server.dialogue.gui_state = 1;
        r.server.dialogue.action_conversation = true;
        assert!(run_custom_object_script(&mut r, S_OBJ_REF_B, broker_id));
        assert!(
            crate::dialogue::running(&r).is_some(),
            "creature ScriptDialogue MUST start live conversation via dialogue::begin/start"
        );

        // Credit fallback when party.table is None MUST credit exile_pc, never NPC owner!
        r.server.party.table = None;
        let pc_id = crate::disturbances::exile_pc(&r).unwrap();
        let pc_before = r.creature_of(pc_id).unwrap().data.gold;
        let npc_before = r.creature_of(broker_id).unwrap().data.gold;
        award_credits(&mut r, broker_id, 350);
        assert_eq!(r.creature_of(pc_id).unwrap().data.gold, pc_before + 350);
        assert_eq!(r.creature_of(broker_id).unwrap().data.gold, npc_before);
    }

    #[test]
    fn intro_favors_cannot_be_farmed_and_post_leak_exchange_burns_bridge() {
        let mut r = make_runner("301nar", 16, 12, 12, 12, 100);
        // Credit gates stay closed with only 100 credits!
        assert_eq!(run_custom_dialogue_script(&mut r, S_ROY_CRED, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_SEP_CRED, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_HUT_CRED, 0), Some(Some(0)));

        // Every skill starter favor lifts 0 -> +10 EXACTLY ONCE and cannot be repeated to farm Trusted!
        for (cond, act, fac) in [
            (S_EX_H_PERS, S_ACT_EX_FAV, FactionId::Exchange),
            (S_REF_AWR, S_ACT_REF_SNT, FactionId::NarShaddaaRefugees),
            (S_SER_INT, S_ACT_SER_TAC, FactionId::Serroco),
            (S_HUT_PERS, S_ACT_HUT_PRS, FactionId::Hutts),
            (S_MND_TAC, S_ACT_MND_TAC, FactionId::Mandalorians),
            (S_DAN_AUDIT, S_ACT_DAN_AUD, FactionId::Republic),
        ] {
            set_rep(&mut r, fac, 0);
            assert_eq!(run_custom_dialogue_script(&mut r, cond, 0), Some(Some(1)), "{cond} open at 0");
            run_custom_dialogue_script(&mut r, act, 0);
            assert_eq!(get_rep(&r, fac), 10, "{act} grants +10 once");
            assert_eq!(run_custom_dialogue_script(&mut r, cond, 0), Some(Some(0)), "{cond} closed at +10");
            run_custom_dialogue_script(&mut r, act, 0);
            assert_eq!(get_rep(&r, fac), 10, "{act} second call MUST be no-op");
        }

        // Leaking Exchange ledgers from +25 drops Exchange to +13 and flips Dal to post-leak S_EX_BURN!
        set_rep(&mut r, FactionId::Exchange, 25);
        run_custom_dialogue_script(&mut r, S_ACT_EX_LEAK, 0);
        assert_eq!(get_rep(&r, FactionId::Exchange), 13);
        assert_eq!(run_custom_dialogue_script(&mut r, S_EX_BURN, 0), Some(Some(1)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_EX_SUM_DONE, 0), Some(Some(0)));

        // Neutral decline R5 ("I am not your collection clerk, Dal.") must exit cleanly, NEVER jump to burned-bridge E6!
        let ex_dlg = build_exchange_summit_dlg();
        assert!(
            ex_dlg.replies[5].links.is_empty(),
            "R5 neutral decline must exit cleanly (not link to burned-bridge E6)"
        );
    }

    #[test]
    fn wave5_paired_wis_int_cycles_are_escape_safe_idempotent_and_set_exact_cycle_a_bits() {
        // 1. Low WIS (13) & Low INT (14) MUST fail Nar Shaddaa / Onderon / Dxun / Dantooine checks,
        //    and direct invocation of commit scripts without meeting stats MUST be a strict no-op!
        let mut r_low = make_runner("301nar", 14, 4, 4, 4, 500);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r_low)
            && let Some(Thing::Creature(c)) = r_low
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 13;
        }
        assert_eq!(speaker_effective_wis(&r_low), 13);
        assert_eq!(speaker_effective_int(&r_low), 14);
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_EX_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_EX_INT, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r_low, S_W5_DN_INT, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r_low, S_A_W5_EXW, 0);
        run_custom_dialogue_script(&mut r_low, S_A_W5_EXI, 0);
        run_custom_dialogue_script(&mut r_low, S_A_W5_DNI, 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_W5_WISINT_M), 0);
        assert_eq!(read_raw_u8(&r_low, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(get_rep(&r_low, FactionId::Exchange), 0);

        // 2. Escape-safety: opening Dal's live dialogue and aborting without picking a commit reply
        //    MUST leave PR_CYCLE_MASK_A, PR_W5_WISINT_M, and Undivided strictly untouched!
        let mut r_esc = make_runner("301nar", 16, 4, 4, 4, 500);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r_esc)
            && let Some(Thing::Creature(c)) = r_esc
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 16;
        }
        assert_eq!(ensure_module_hooks(&mut r_esc), 1);
        let dal_id = find_creature_by_tag(&r_esc, TAG_EXCH_HANDLER).expect("Dal spawned");
        assert!(run_custom_object_script(&mut r_esc, S_OBJ_EXCH_H, dal_id));
        assert!(crate::dialogue::running(&r_esc).is_some());
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_W5_WISINT_M), 0);
        assert_eq!(read_raw_u8(&r_esc, GLOBAL_CYCLE_MASK_A), 0);
        assert_eq!(read_raw_u8(&r_esc, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 0);

        // 3. Equipped +2 WIS implant lifts WIS 12 -> 14 cleanly!
        let mut r_imp = make_runner("301nar", 12, 4, 4, 4, 500);
        let pc_id = crate::disturbances::exile_pc(&r_imp).unwrap();
        let mut wis_implant = tsl_world::Item::new(r_imp.server.ids.allocate(false));
        wis_implant.properties[0].push(tsl_world::properties::ItemProperty {
            kind: ITEM_PROP_ABILITY_BONUS,
            subtype: NW_ABILITY_WIS_SUBTYPE,
            cost_table: 1,
            cost_value: 2,
            param1: 0xff,
            param1_value: 0,
            chance: 100,
            uses_per_day: 0xff,
            useable: 1,
            upgrade_type: 0xff,
            prop_upgrade: 0xff,
        });
        if let Some(Thing::Creature(c)) = r_imp
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(pc_id))
        {
            c.data.equipment.push((0x200, wis_implant));
        }
        assert_eq!(speaker_effective_wis(&r_imp), 14);
        assert_eq!(run_custom_dialogue_script(&mut r_imp, S_W5_EX_WIS, 0), Some(Some(1)));

        // 4. Full planetary progression across Nar Shaddaa (bit 3), Onderon+Dxun (bit 4),
        //    and Dantooine (bit 5) with strict PR_W5_WISINT_M idempotency & zero vanilla slots!
        let mut r = make_runner("301nar", 16, 4, 4, 4, 500);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r)
            && let Some(Thing::Creature(c)) = r
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 15;
        }
        // Seed bits 6..7 (owned by telos_surface_politics) to prove zero cross-file bit clobber,
        // and verify ensure_globals consumes 0 vanilla KIND_NUMBER slots (Image::extended only)!
        let vanilla_nums_before = globals::count(&r.server.globals, globals::KIND_NUMBER);
        ensure_globals(&mut r);
        assert_eq!(
            globals::count(&r.server.globals, globals::KIND_NUMBER),
            vanilla_nums_before,
            "PR_* globals must consume 0 vanilla KIND_NUMBER slots"
        );
        write_raw_u8(&mut r, GLOBAL_W5_WISINT_M, 0xC0);

        // Nar Shaddaa 301nar (Dal WIS 14) -> bit 0 + CYCLE_A bit 3 (0x08).
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_EX_WIS, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_A_W5_EXW, 0);
        assert_eq!(read_raw_u8(&r, GLOBAL_CYCLE_MASK_A), CYCLE_A_NAR_SUFFERING);
        assert_eq!(read_raw_u8(&r, GLOBAL_W5_WISINT_M), 0xC0 | W5_BIT_NAR_EXCH);
        assert_eq!(get_rep(&r, FactionId::Exchange), 4);
        // Re-running WIS or paired INT on Dal MUST be strictly blocked (no double-award)!
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_EX_WIS, 0), Some(Some(0)));
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_EX_INT, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_A_W5_EXI, 0);
        assert_eq!(get_rep(&r, FactionId::Exchange), 4);

        // Nar Shaddaa 302nar (Sera-Lin INT 15) + 303nar (Voss WIS 14) -> bits 1 & 2.
        run_custom_dialogue_script(&mut r, S_A_W5_RFI, 0);
        run_custom_dialogue_script(&mut r, S_A_W5_HTW, 0);
        assert_eq!(get_rep(&r, FactionId::NarShaddaaRefugees), 4);
        assert_eq!(get_rep(&r, FactionId::Hutts), 4);
        // Serocco shares W5_BIT_NAR_QUAD (bit 1) with Sera-Lin -> already guarded!
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_SR_WIS, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_A_W5_SRW, 0);
        assert_eq!(get_rep(&r, FactionId::Serroco), 0);

        // Onderon 502ond (Hal INT 15) + Dxun 401dxn (Keldar WIS 15) -> bits 3 & 4 + CYCLE_A bit 4 (0x10).
        run_custom_dialogue_script(&mut r, S_A_W5_RYI, 0);
        assert_eq!(
            read_raw_u8(&r, GLOBAL_CYCLE_MASK_A),
            CYCLE_A_NAR_SUFFERING | CYCLE_A_OND_WAR_CYCLE
        );
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_SP_WIS, 0), Some(Some(0)));
        run_custom_dialogue_script(&mut r, S_A_W5_MNW, 0);
        assert_eq!(get_rep(&r, FactionId::OnderonRoyalists), 4);
        assert_eq!(get_rep(&r, FactionId::Mandalorians), 4);

        // Dantooine 601dan (Tane INT 16) -> bit 5 + CYCLE_A bit 5 (0x20).
        assert_eq!(run_custom_dialogue_script(&mut r, S_W5_DN_INT, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r, S_A_W5_DNI, 0);
        assert_eq!(
            read_raw_u8(&r, GLOBAL_CYCLE_MASK_A),
            CYCLE_A_NAR_SUFFERING | CYCLE_A_OND_WAR_CYCLE | CYCLE_A_DAN_REP_CADENCE
        );
        assert_eq!(read_raw_u8(&r, GLOBAL_W5_WISINT_M), 0xFF);
        assert_eq!(get_rep(&r, FactionId::Republic), 4);
        // Factual WIS/INT Cycles deductions stay alignment-neutral (0 Undivided center-pull on LS/DS builds!).
        assert_eq!(read_raw_u8(&r, crate::phase_a::GLOBAL_UNDIVIDED_PTS), 0);

        // 5. Hostile Exchange 301nar (Krel Varro) WIS 14 standoff also commits CYCLE_A bit 3!
        let mut r_hostile = make_runner("301nar", 12, 4, 4, 4, 500);
        if let Some(pc_id) = crate::disturbances::exile_pc(&r_hostile)
            && let Some(Thing::Creature(c)) = r_hostile
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(pc_id))
        {
            c.data.stats.abilities[GFF_ABILITY_WIS] = 14;
        }
        assert_eq!(run_custom_dialogue_script(&mut r_hostile, S_W5_EXK_WIS, 0), Some(Some(1)));
        run_custom_dialogue_script(&mut r_hostile, S_A_W5_EKW, 0);
        assert!(midgame_faction_summary(&r_hostile).exchange_revenge_resolved);
        assert_eq!(read_raw_u8(&r_hostile, GLOBAL_CYCLE_MASK_A), CYCLE_A_NAR_SUFFERING);
        assert_eq!(read_raw_u8(&r_hostile, GLOBAL_W5_WISINT_M), W5_BIT_NAR_EXCH);

        // 6. Both PR_CYCLE_MASK_A and PR_W5_WISINT_M MUST reside in Image::extended!
        assert!(
            globals::find(&r.server.globals, GLOBAL_CYCLE_MASK_A.as_bytes()).unwrap()
                >= globals::EXTENDED_SLOT_BASE
        );
        assert!(
            globals::find(&r.server.globals, GLOBAL_W5_WISINT_M.as_bytes()).unwrap()
                >= globals::EXTENDED_SLOT_BASE
        );
    }

    #[test]
    fn rule12_non_frozen_prose_pure_core_and_rule10_frozen_vo_parity() {
        // 1. Entry #107 pure-core helpers behave deterministically with zero Runner/KOTOR coupling.
        assert_eq!(summary_from_masks(0, 0).palindrome_asset_count(), 0);
        let full = summary_from_masks(
            MID_A_EXCH_CONTRACT_HI
                | MID_A_REF_EVAC_CORRIDOR
                | MID_A_SER_MUSTER_DONE
                | MID_A_HUTT_FUEL_PACT,
            MID_B_OND_ROY_BACKED
                | MID_B_OND_SEP_BACKED
                | MID_B_MANDO_MUSTER
                | MID_B_DAN_KHOONDA_LOG
                | MID_B_DAN_REPUB_APEX,
        );
        assert_eq!(full.palindrome_asset_count(), 9);
        assert!(!refugee_evac_eligible(UNLOCK_TIER_TRUSTED_CONTENT - 1, 2));
        assert!(!refugee_evac_eligible(UNLOCK_TIER_TRUSTED_CONTENT, 1));
        assert!(refugee_evac_eligible(UNLOCK_TIER_TRUSTED_CONTENT, 2));
        assert!(refugee_evac_eligible(TIER_REVERED_MIN, 0));

        // 2. Entry #138 Hardened Rule 12 banned-slop mechanical lint across ALL non-frozen entries,
        //    ALL player replies, ALL custom journal entries, and ALL Wave 5 Rule 9 notices.
        const BANNED_SUBSTRINGS: [&str; 26] = [
            "echo",
            "wound",
            "fractur",
            "hollow",
            "unbroken",
            "pendulum",
            "cadence",
            "haunt",
            "ghost",
            "repeating cycle",
            "cycle of",
            "scarcity cycle",
            "geopolitical cycle",
            "war cycle",
            "feedback cycle",
            "displacement cycle",
            "veteran cycle",
            "secession cycle",
            "liturgy",
            "crucible",
            "borrowed hunger",
            "jaw tight",
            "jaw lock",
            "eyes narrow",
            "oily satisfaction",
            "cold dread",
        ];
        let dlgs = [
            (DLG_EXCH_SUMMIT, build_exchange_summit_dlg()),
            (DLG_EXCH_REVENGE, build_exchange_revenge_dlg()),
            (DLG_REF_BROKER, build_refugee_broker_dlg()),
            (DLG_SER_MUSTER, build_serocco_muster_dlg()),
            (DLG_HUTT_PACT, build_hutt_factor_dlg()),
            (DLG_OND_ROYAL, build_onderon_royalist_dlg()),
            (DLG_OND_SEPAR, build_onderon_separatist_dlg()),
            (DLG_MANDO_MUSTER, build_mando_muster_dlg()),
            (DLG_DAN_LOGISTICS, build_dantooine_logistics_dlg()),
        ];

        // 3. Rule 10 frozen-VO byte-for-byte parity check against wave5_laneb_vo_manifest.json.
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tools")
            .join("assets")
            .join("wave5_laneb_vo_manifest.json");
        let manifest = std::fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest_path.display()));
        let mut frozen_checked = 0usize;

        for (name, dlg) in &dlgs {
            for (i, e) in dlg.entries.iter().enumerate() {
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                let vo = res_text(&e.sound);
                if !vo.is_empty() {
                    let needle = format!(
                        "\"text\": \"{}\"",
                        txt.replace('"', "\\\"").replace('\n', "\\n")
                    );
                    assert!(
                        manifest.contains(&format!("\"proposed_vo_resref\": \"{vo}\""))
                            && manifest.contains(&needle),
                        "Rule 10 violation: frozen VO {name} E{i} ({vo}) drifted from wave5_laneb_vo_manifest.json!"
                    );
                    frozen_checked += 1;
                    continue;
                }
                let low = txt.to_ascii_lowercase();
                for ban in BANNED_SUBSTRINGS {
                    assert!(
                        !low.contains(ban),
                        "Rule 12 violation in non-frozen {name} E{i}: banned '{ban}' in: {txt}"
                    );
                }
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                let low = txt.to_ascii_lowercase();
                for ban in BANNED_SUBSTRINGS {
                    assert!(
                        !low.contains(ban),
                        "Rule 12 violation in {name} R{i}: banned '{ban}' in: {txt}"
                    );
                }
            }
        }
        assert_eq!(frozen_checked, 17, "expected all 17 frozen pr_w5_mid01..17 lines verified");

        for notice in [
            NOTICE_W5_EKW,
            NOTICE_W5_EXW,
            NOTICE_W5_EXI,
            NOTICE_W5_RFW,
            NOTICE_W5_RFI,
            NOTICE_W5_SRW,
            NOTICE_W5_SRI,
            NOTICE_W5_HTW,
            NOTICE_W5_HTI,
            NOTICE_W5_RYW,
            NOTICE_W5_RYI,
            NOTICE_W5_SPW,
            NOTICE_W5_SPI,
            NOTICE_W5_MNW,
            NOTICE_W5_MNI,
            NOTICE_W5_DNW,
            NOTICE_W5_DNI,
        ] {
            assert!(notice.is_ascii(), "Rule 5 non-ASCII notice: {notice}");
            let low = notice.to_ascii_lowercase();
            for ban in BANNED_SUBSTRINGS {
                assert!(
                    !low.contains(ban),
                    "Rule 12 violation in Rule 9 notice '{notice}': banned '{ban}'"
                );
            }
        }
        for (plot, st) in [
            (JRL_MID_NAR, 10),
            (JRL_MID_NAR, 20),
            (JRL_MID_NAR, 30),
            (JRL_MID_OND, 10),
            (JRL_MID_OND, 30),
            (JRL_MID_DAN, 10),
            (JRL_MID_DAN, 30),
        ] {
            let (title, body, _, _) = custom_journal_entry(plot, st).unwrap();
            let low = format!("{title} {body}").to_ascii_lowercase();
            for ban in BANNED_SUBSTRINGS {
                assert!(
                    !low.contains(ban),
                    "Rule 12 violation in journal {plot}/{st}: banned '{ban}'"
                );
            }
        }
    }

    #[test]
    fn live_walkmesh_grounding_across_all_six_midgame_modules() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");

        // Test BOTH 301nar variants (Friendly/Neutral Handler AND Hostile Hit Squad) plus all 5 other hubs!
        let cases: &[(&str, i8, usize, &[&[u8]])] = &[
            ("301nar", 25, 1, &[TAG_EXCH_HANDLER]),
            ("301nar", -30, 3, &[TAG_EXCH_KILLER, TAG_EXCH_ENF1, TAG_EXCH_ENF2]),
            ("302nar", 0, 2, &[TAG_REF_BROKER, TAG_SER_QUARTER]),
            ("303nar", 0, 1, &[TAG_HUTT_FACTOR]),
            ("502ond", 0, 2, &[TAG_OND_ROYAL, TAG_OND_SEPAR]),
            ("401dxn", 0, 1, &[TAG_MANDO_MUSTER]),
            ("601dan", 0, 1, &[TAG_DAN_LOGISTICS]),
        ];

        for &(module, exch_rep, _expected_added, tags) in cases {
            let server = Server::load_module(&game, module).expect(module);
            let mut r = Runner::new(server, defs.clone());
            // Seed Exchange standing BEFORE module-init so live `phase_a::ensure_module_spawns`
            // spawns the exact Friendly vs Hostile 301nar branch automatically!
            set_rep(&mut r, FactionId::Exchange, exch_rep);
            // Ensure Phase A/B/C/D spawns (which now invoke `midgame_factions::ensure_module_hooks`)
            // load cleanly alongside ours!
            let _ = crate::phase_a::ensure_module_spawns(&mut r);
            let _ = crate::phase_b::ensure_module_spawns(&mut r);
            let _ = crate::phase_c::ensure_module_spawns(&mut r);
            let _ = crate::phase_d::ensure_module_spawns(&mut r);

            assert_eq!(ensure_module_hooks(&mut r), 0, "{module} ({exch_rep}) idempotent re-entry");

            let area = r.server.area.as_ref().expect("area");
            for &tag in tags {
                let cid = find_creature_by_tag(&r, tag).expect("spawned NPC");
                let pos = area.get(ObjectId(cid)).unwrap().object().position();
                let pt = [pos[0], pos[1], pos[2] + 0.35];
                assert!(
                    area.walkmesh.position_walkable(pt).unwrap_or(false),
                    "{module} {} at {pos:?} must be walkable",
                    String::from_utf8_lossy(tag)
                );
                let (wz, _) = area
                    .walkmesh
                    .compute_height(pt, true, None)
                    .expect("compute_height");
                assert!(
                    (pos[2] - wz).abs() < 0.06,
                    "{module} {} z={} vs wok_z={wz}",
                    String::from_utf8_lossy(tag),
                    pos[2]
                );
            }
        }
    }
}
