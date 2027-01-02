//! Project Redemption — Expansion Phase A:
//! 1. **#8 Galactic HoloNet News Network** (`207tel`, `301nar`, `601dan`, `502ond`):
//!    Interactive HoloNet News Terminals (`pr_holonet_kiosk.glb`) with campaign-reactive channels
//!    and voiced broadcasts (`pr_hn_*`).
//! 2. **#6 Nar Shaddaa Center Ring Bustling Bazaar + Child Pickpocket Encounter** (`301nar`):
//!    Meandering open-air night market along the North & West promenades (`Z = 9.6656`) with
//!    Cook-Torrance PBR canopy stalls, curved lantern truss archways, woven rug/cargo islands,
//!    warm atmospheric dynamic point lights, 3 voiced Bazaar Merchants (*Vexxa*, *Daro*, and
//!    actively patrolling wandering hawker *Korr*) backed by live KOTOR II `OpenStore` shops,
//!    plus the branching **Child Pickpocket (*Pikk*)** encounter (Light Side Persuade, Dark Side
//!    Force Choke, and Undivided Force Persuade).
//! 3. **#1 Galactic Unarmed Fighting Competition** (`202tel`, `601dan`, `502ond`, headline on `301nar`):
//!    Multi-planet bare-knuckle circuit with clean weapon-stow enforcement (preserving player gear
//!    in party inventory), non-lethal sporting knockout concessions (works identically in both
//!    Redeemed Action Combat and Classic Combat), Promoter *Braxo*, 4 blazing PBR Championship
//!    Pylons on the East Ring, and Undisputed Champion *Vorgath the Breaker*.
//!
//! Zero retail game files on disk are modified: all dialogues live in `Dialogues::custom_dlgs`,
//! all custom scripts dispatch in-memory, and all persistent globals (`<= 21` ASCII bytes) save
//! and load natively through `GLOBALVARS.res`.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, FRAC_PI_8, PI};

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

// --- Persistent campaign globals (<= 21 ASCII bytes for GLOBALVARS.res) -----------------------------

/// Set to `1` once the player accesses any Galactic HoloNet News Terminal.
pub const GLOBAL_HN_VISITED: &str = "PR_HN_VISITED";
/// Nar Shaddaa Bazaar Child Pickpocket (*Pikk*) state (`u8`):
/// - `0`: untouched
/// - `1`: Light Side — Persuaded off the streets (`+10 LS`, `+400 XP`)
/// - `2`: Dark Side — Force Choke / killed (`+15 DS`, `+300 XP`)
/// - `3`: Undivided — Reclaimed credits + Force Persuaded kids to turn themselves in (`+1 Undivided`, `+400 XP`)
pub const GLOBAL_NAR_PICKPOCK: &str = "PR_NAR_PICKPOCK";
/// Telos (`207tel` Cantina Dueling Ring) Qualifier cleared (`1` = Torv defeated, `4` = Telos Champion).
pub const GLOBAL_UFC_TEL: &str = "PR_UFC_TEL";
/// Telos Cantina Dueling Ring ladder rung cleared (`0..=4`: Torv -> Vexx -> Tala -> Korr).
pub const GLOBAL_UFC_TEL_TIER: &str = "PR_UFC_TEL_TIER";
/// Dantooine (`601dan`) Qualifier *Sera Vane* defeated (`0` = undefeated, `1` = defeated).
pub const GLOBAL_UFC_DAN: &str = "PR_UFC_DAN";
/// Onderon (`502ond`) Qualifier *Krag the Tusken-Breaker* defeated (`0` = undefeated, `1` = defeated).
pub const GLOBAL_UFC_OND: &str = "PR_UFC_OND";
/// Nar Shaddaa (`301nar`) Headline Championship state:
/// - `0`: untouched
/// - `1`: bout active
/// - `2`: Undisputed Galactic Champion (*Vorgath the Breaker* defeated)
pub const GLOBAL_UFC_NAR: &str = "PR_UFC_NAR";
/// Total Galactic Unarmed Circuit bouts won (`0..=4`).
pub const GLOBAL_UFC_RANK: &str = "PR_UFC_RANK";
/// Telos (`207tel`) Fight Dojo & Party Relay cage-match bitmask (`u8` in `Image::extended`, `0` vanilla slots):
/// - `bits 0..=2` (`0x07`): per-party-slot KO mask (`0`=Exile, `1`=Comp 1, `2`=Comp 2)
/// - `bits 3..=4` (`0x18`, `>> 3`): active relay fighter slot (`0..=2`)
/// - `bit 5` (`0x20`): secret bookcase door trigger revealed/toggled
/// - `bit 6` (`0x40`): live `207tel` Party Relay cage bout flag
/// - `bit 7` (`0x80`): one-shot `AnnouncerCue::MidBoutHype` (`pr_ufc_ann_10`) fired for current bout
pub const GLOBAL_UFC_RLY_MASK: &str = "PR_UFC_RLY_MASK";
/// Last emitted `207tel` off-duty Fight Dojo ambient banter cadence bucket (`u8` in `Image::extended`, `0` vanilla slots).
pub const GLOBAL_UFC_DOJO_IDX: &str = "PR_UFC_DOJO_IDX";
/// Shared Undivided Force points counter (`PR_UNDIVIDED_PTS`).
pub const GLOBAL_UNDIVIDED_PTS: &str = "PR_UNDIVIDED_PTS";

const RLY_KO_BITS: u8 = 0x07;
const RLY_SLOT_MASK: u8 = 0x18;
const RLY_SLOT_SHIFT: u8 = 3;
const RLY_BOOKCASE_OPEN: u8 = 1 << 5;
const RLY_BOUT_ACTIVE: u8 = 1 << 6;
const RLY_HYPE_FIRED: u8 = 1 << 7;

const _: () = {
    assert!(GLOBAL_UFC_RLY_MASK.len() <= 21);
    assert!(GLOBAL_UFC_DOJO_IDX.len() <= 21);
};

pub const PICKPOCK_UNTOUCHED: u8 = 0;
pub const PICKPOCK_LIGHT: u8 = 1;
pub const PICKPOCK_DARK: u8 = 2;
pub const PICKPOCK_UNDIVIDED: u8 = 3;

pub const UFC_NAR_UNTOUCHED: u8 = 0;
pub const UFC_NAR_ACTIVE: u8 = 1;
pub const UFC_NAR_CHAMPION: u8 = 2;

/// `skills.2da` row `4`: Persuade (`0=ComputerUse, 1=Demolitions, 2=Stealth, 3=Awareness, 4=Persuade`).
pub const SKILL_PERSUADE: u8 = 4;
pub const DC_PICKPOCK_PERSUADE: i8 = 8;

/// KOTOR II equipment slot bitmasks (`SLOT_RIGHTWEAPON = 0x10`, `SLOT_LEFTWEAPON = 0x20`).
const SLOT_RIGHTWEAPON: u32 = 0x10;
const SLOT_LEFTWEAPON: u32 = 0x20;

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
const ALIGN_LIGHT: i32 = 2;
const ALIGN_DARK: i32 = 3;

// --- Object tags, templates & dialogue ResRefs (all <= 16 ASCII bytes) ------------------------------

pub const DLG_HOLONET: &str = "pr_holonet";
pub const DLG_VEXXA: &str = "pr_bz_vexxa";
pub const DLG_DARO: &str = "pr_bz_daro";
pub const DLG_KORR: &str = "pr_bz_korr";
pub const DLG_PICKPOCK: &str = "pr_nar_urchin";
pub const DLG_TORV: &str = "pr_ufc_torv";
pub const DLG_TEL_ANN: &str = "pr_tel_ann";
pub const DLG_TEL_VEXX: &str = "pr_tel_vexx";
pub const DLG_TEL_TALA: &str = "pr_tel_tala";
pub const DLG_TEL_KORR: &str = "pr_tel_korr";
pub const DLG_ANN_INTRO1: &str = "pr_ann_in1";
pub const DLG_ANN_INTRO2: &str = "pr_ann_in2";
pub const DLG_ANN_INTRO3: &str = "pr_ann_in3";
pub const DLG_ANN_INTRO4: &str = "pr_ann_in4";
pub const DLG_SERA: &str = "pr_ufc_sera";
pub const DLG_KRAG: &str = "pr_ufc_krag";
pub const DLG_BRAXO: &str = "pr_ufc_braxo";
pub const DLG_VORGATH: &str = "pr_ufc_vorgath";

pub const TPL_HOLONET: &str = "pr_holonet_kiosk";
pub const TPL_STALL_SPICE: &str = "pr_nar_stall_sp";
pub const TPL_STALL_ARMS: &str = "pr_nar_stall_arm";
pub const TPL_ARCH: &str = "pr_nar_bz_arch";
pub const TPL_CRATES: &str = "pr_nar_bz_crates";
pub const TPL_PYLON: &str = "pr_pit_pylon";
pub const TPL_TEL_RING_ROOM: &str = "pr_tel_ring_room";
pub const TPL_RING_DOOR: &str = "pr_ring_door";
pub const TPL_RING_SCREEN: &str = "pr_ring_screen";
/// Template ResRef for the hidden 3951 BBY holo-archive bookcase trigger beside the `207tel` Dojo entrance
/// (uses vanilla `PLC_armoire` row 283 fallback until Lane C mounts `pr_tel_dojo_bookcase.glb`).
pub const TPL_DOJO_BOOKCASE: &str = "pr_dojo_bcase";

pub const STORE_VEXXA: &str = "pr_st_vexxa";
pub const STORE_DARO: &str = "pr_st_daro";
pub const STORE_KORR: &str = "pr_st_korr";

pub const TAG_HOLONET: &[u8] = b"pr_holonet_term";
pub const TAG_VEXXA: &[u8] = b"pr_bz_vexxa";
pub const TAG_DARO: &[u8] = b"pr_bz_daro";
pub const TAG_KORR: &[u8] = b"pr_bz_korr";
pub const TAG_PICKPOCK: &[u8] = b"pr_nar_urchin";
pub const TAG_TORV: &[u8] = b"pr_ufc_torv";
pub const TAG_TEL_ANN: &[u8] = b"pr_tel_ann";
pub const TAG_TEL_VEXX: &[u8] = b"pr_tel_vexx";
pub const TAG_TEL_TALA: &[u8] = b"pr_tel_tala";
pub const TAG_TEL_KORR: &[u8] = b"pr_tel_korr";
pub const TAG_TEL_RING_ENTRY: &[u8] = b"pr_tel_ring_en";
pub const TAG_TEL_RING_EXIT: &[u8] = b"pr_tel_ring_ex";
/// Canonical tag for the single flush, bidirectional Citadel Station blast door (`DOR_TEL14`)
/// connecting `207tel`'s Swoop Lounge north wall seamlessly into the Octagon Dueling Ring.
pub const TAG_TEL_RING_DOOR: &[u8] = b"pr_tel_ring_dr";
/// Tag for the concealed 3951 BBY archive bookcase trigger that slides open the `207tel` Fight Dojo entrance.
pub const TAG_DOJO_BOOKCASE: &[u8] = b"pr_dojo_bcase";
/// `genericdoors.2da` row `117` (`DOR_TEL14`, `soundapptype = 86`): symmetric 3.48 m wide x
/// 3.00 m tall Citadel Station vertical-split blast door with full `DOR_TEL140/141/142.dwk`.
pub const TEL_RING_DOOR_GENERIC_TYPE: u8 = 117;
pub const TAG_SERA: &[u8] = b"pr_ufc_sera";
pub const TAG_KRAG: &[u8] = b"pr_ufc_krag";
pub const TAG_BRAXO: &[u8] = b"pr_ufc_braxo";
pub const TAG_VORGATH: &[u8] = b"pr_ufc_vorgath";

// Custom object OnUsed script (<= 16 bytes)
const S_OBJ_HOLONET_USE: &str = "pr_hn_use";
const S_OBJ_RING_ENTRY: &str = "pr_tel_ring_go";
const S_OBJ_RING_EXIT: &str = "pr_tel_ring_ret";
/// `OnUsed` script for `pr_dojo_bcase`: toggles the concealed `207tel` Fight Dojo sliding entrance.
pub const S_OBJ_DOJO_BOOKCASE: &str = "pr_dojo_open";

// Custom dialogue scripts (all <= 16 ASCII bytes, lowercased)
const S_HN_IS_WIN: &str = "pr_hn_is_win";
const S_HN_MARK: &str = "pr_hn_mark";

const S_ST_OPEN_VEX: &str = "pr_st_open_vex";
const S_ST_OPEN_DAR: &str = "pr_st_open_dar";
const S_ST_OPEN_KOR: &str = "pr_st_open_kor";

const S_PK_IS_LS: &str = "pr_pk_is_ls";
const S_PK_IS_UND: &str = "pr_pk_is_und";
const S_PK_CHK_PER: &str = "pr_pk_chk_per";
const S_PK_ACT_LS: &str = "pr_pk_act_ls";
const S_PK_ACT_DS: &str = "pr_pk_act_ds";
const S_PK_ACT_UND: &str = "pr_pk_act_und";

const S_UFC_IS_TEL: &str = "pr_ufc_is_tel";
const S_UFC_IS_T2: &str = "pr_ufc_is_t2";
const S_UFC_IS_T3: &str = "pr_ufc_is_t3";
const S_UFC_IS_T4: &str = "pr_ufc_is_t4";
const S_UFC_CAN_T2: &str = "pr_ufc_can_t2";
const S_UFC_CAN_T3: &str = "pr_ufc_can_t3";
const S_UFC_CAN_T4: &str = "pr_ufc_can_t4";
const S_UFC_IS_DAN: &str = "pr_ufc_is_dan";
const S_UFC_IS_OND: &str = "pr_ufc_is_ond";
const S_UFC_IS_NAR: &str = "pr_ufc_is_nar";
const S_UFC_HAS_Q: &str = "pr_ufc_has_q";

const S_UFC_GO_TEL: &str = "pr_ufc_go_tel";
const S_UFC_GO_T2: &str = "pr_ufc_go_t2";
const S_UFC_GO_T3: &str = "pr_ufc_go_t3";
const S_UFC_GO_T4: &str = "pr_ufc_go_t4";
const S_UFC_STAGE1: &str = "pr_ufc_stg_1";
const S_UFC_STAGE2: &str = "pr_ufc_stg_2";
const S_UFC_STAGE3: &str = "pr_ufc_stg_3";
const S_UFC_STAGE4: &str = "pr_ufc_stg_4";
const S_UFC_FIGHT1: &str = "pr_ufc_fgt_1";
const S_UFC_FIGHT2: &str = "pr_ufc_fgt_2";
const S_UFC_FIGHT3: &str = "pr_ufc_fgt_3";
const S_UFC_FIGHT4: &str = "pr_ufc_fgt_4";
const S_UFC_ABORT: &str = "pr_ufc_abort";
const S_UFC_RING_RET: &str = "pr_tel_ring_ret";
const S_UFC_GO_DAN: &str = "pr_ufc_go_dan";
const S_UFC_GO_OND: &str = "pr_ufc_go_ond";
const S_UFC_GO_NAR: &str = "pr_ufc_go_nar";

/// Adjoining Telos Cantina (`207tel`) 2-Chamber Underground Fight Dojo situated directly north
/// of the `207tel` Swoop Lounge, physically connected via a flush wall cutout, real bidirectional
/// `DOR_TEL14` blast door + secret sliding archive bookcase (`[28.80, -19.30, 10.20]`), and
/// stitched cross-room walkmesh (`207tel_1` <-> `pr_tel_ring_room`):
/// - Chamber 1 (Lobby / Workout Gym): `X in [24.0..33.6], Y in [-18.8..-11.2], Z = 10.20`
/// - East Connecting Archway: `X = 33.6..34.55, Y in [-15.1..-11.9], Z = 10.20`
/// - Chamber 2 (`~10.0 m` UFC-Sized East Octagon): centered `[39.20, -13.50, 10.20]`
///   (`visual apothem = 5.00 m`, `walk apothem = 4.65 m` -> `X in [34.55..43.85], Y in [-18.15..-8.85]`).
/// Every square meter fits cleanly inside `lbl_map207tel` (`X < 48.35`, `Y <= -6.44`) per Entry #112!
pub const TEL_RING_Z: f32 = 10.20;
/// Visual steel cage fence apothem (`5.00 m`, `10.0 m` flat-to-flat -- UFC regulation cage scale).
pub const TEL_RING_VISUAL_APOTHEM: f32 = 5.00;
/// Full flat-to-flat UFC-regulation Octagon diameter (`10.0 m`, `9.30 m` walkable interior).
pub const TEL_RING_DIAMETER_M: f32 = TEL_RING_VISUAL_APOTHEM * 2.0;
/// Walkable inner octagon apothem (`4.65 m` inside the `5.00 m` steel cage fence, leaving a
/// clean `0.35 m` collision buffer around every cage wall).
pub const TEL_RING_WALK_APOTHEM: f32 = 4.65;
/// Half-width of the walkable vestibule corridor (`X in [27.45, 30.15]`, `2.70 m` clear opening).
pub const TEL_RING_CORRIDOR_HALF_W: f32 = 1.35;
/// Retail `207tel_1.wok` north Swoop Lounge walkable floor edge Y coordinate.
pub const TEL_RING_SEAM_Y: f32 = -20.258;
/// Locked zero-save-breakage placeable anchor for `pr_tel_ring_rm` / `pr_tel_ring_room.glb`
/// (Entry #112 contract: stays `[28.80, -12.40, 10.20]` so every existing `207tel` save aligns!).
pub const TEL_RING_CENTER: [f32; 3] = [28.80, -12.40, TEL_RING_Z];
/// Chamber 1 Separate Underground Lobby / Workout Gym bounds (Entry #112).
pub const TEL_DOJO_LOBBY_X_MIN: f32 = 24.00;
pub const TEL_DOJO_LOBBY_X_MAX: f32 = 33.60;
pub const TEL_DOJO_LOBBY_Y_MIN: f32 = -18.80;
pub const TEL_DOJO_LOBBY_Y_MAX: f32 = -11.20;
const TEL_DOJO_LOBBY_CENTER: [f32; 3] = [28.80, -15.00, TEL_RING_Z];
/// East Connecting Archway from Chamber 1 Lobby/Gym into Chamber 2 East Octagon (Entry #112).
pub const TEL_DOJO_ARCH_X: f32 = 33.60;
pub const TEL_DOJO_ARCH_Y_MIN: f32 = -15.10;
pub const TEL_DOJO_ARCH_Y_MAX: f32 = -11.90;
/// Chamber 2 `~10.0 m` UFC-Sized East Octagon center (Entry #112: `local [+10.40, -1.10, 0.0]`).
pub const TEL_OCTAGON_CENTER: [f32; 3] = [39.20, -13.50, TEL_RING_Z];
/// Fresh west corner starting mark inside Chamber 2 East Octagon (`[36.70, -13.50, 10.20]`).
pub const TEL_RING_PC: [f32; 3] = [36.70, -13.50, TEL_RING_Z];
/// Fresh east corner starting mark inside Chamber 2 East Octagon (`[41.70, -13.50, 10.20]`).
pub const TEL_RING_OPP: [f32; 3] = [41.70, -13.50, TEL_RING_Z];
/// Fresh west corner starting mark inside the `~9-10 m` UFC East Octagon for each relay challenger.
pub const TEL_RING_CORNER_CHALLENGER: [f32; 3] = TEL_RING_PC;
/// Fresh east corner starting mark inside the `~9-10 m` UFC East Octagon for the defending fighter.
pub const TEL_RING_CORNER_DEFENDER: [f32; 3] = TEL_RING_OPP;
/// Ring Announcer Jax Vorn inside Chamber 1 Lobby/Gym beside the East Archway (`X in [24.6..33.0], Y in [-18.2..-11.8]`).
pub const TEL_RING_ANN: [f32; 3] = [31.80, -12.30, TEL_RING_Z];
/// Single flush, bidirectional `DOR_TEL14` doorway recessed cleanly inside the north wall
/// (`piece124` wall plane `Y = -19.524`, `X = 28.80`, `0.30 m` clear of east wall corner `30.84`
/// and clear of all chairs; placed at `Y = -19.30` so the 0.35 m-thick door's front face sits
/// recessed 5 cm flush inside the wall frame, matching vanilla `DOR_TEL10` on the east wall,
/// and open leaves retract cleanly inside the armored vestibule pocket behind the sloped bulkhead).
pub const TEL_RING_DOOR_POS: [f32; 3] = [28.80, -19.30, TEL_RING_Z];
pub const TEL_RING_ENTRY_DOOR: [f32; 3] = TEL_RING_DOOR_POS;
pub const TEL_RING_ENTRY_LAND: [f32; 3] = [28.80, -15.80, TEL_RING_Z];
pub const TEL_RING_EXIT_DOOR: [f32; 3] = TEL_RING_DOOR_POS;
pub const TEL_CANTINA_RETURN: [f32; 3] = [28.80, -21.30, TEL_RING_Z];
/// Concealed sliding archive bookcase door (`pr_tel_dojo_bookcase.glb`) flush in `207tel_1`'s
/// north wall cutout (`local [0.0, -6.90, 0.0]` -> world `[28.80, -19.30, 10.20]`, Entry #112 1:1).
pub const TEL_DOJO_BOOKCASE_POS: [f32; 3] = [28.80, -19.30, TEL_RING_Z];
/// Slid-open retracted position for `pr_dojo_bcase` (`2.95 m` west along the north bulkhead wall
/// when `pr_tel_ring_dr` is open so the bookcase clears the `27.45..30.15` doorway cleanly!).
pub const TEL_DOJO_BOOKCASE_OPEN_POS: [f32; 3] = [25.85, -19.30, TEL_RING_Z];
/// Non-overlapping Chamber 1 Fight Dojo Lobby/Gym recovery spots (`X in [24.6..33.0], Y in [-18.2..-11.8]`,
/// `>= 1.4 m` apart and clear of all gym NPCs & retail Cantina obstacles) where all 3 party members
/// wake up together at `1 HP` after an all-party KO fade-to-black.
pub const TEL_DOJO_LOUNGE_RECOVERY_SPOTS: [[f32; 3]; 3] = [
    [28.80, -15.80, TEL_RING_Z],
    [27.50, -16.40, TEL_RING_Z],
    [30.10, -16.40, TEL_RING_Z],
];

// All 4 off-duty fighters lounge & train strictly inside Chamber 1 Lobby/Gym (`X in [24.6..33.0], Y in [-18.2..-11.8]`).
const TEL_RING_TORV_HOME: [f32; 3] = [25.60, -16.80, TEL_RING_Z];
const TEL_RING_VEXX_HOME: [f32; 3] = [31.80, -17.10, TEL_RING_Z];
// Tala shifted south of `[29.59, -12.20]` to clear Lane C's Chamber 1 Echani sparring dummy arm (Entry #158).
const TEL_RING_TALA_HOME: [f32; 3] = [29.60, -12.75, TEL_RING_Z];
const TEL_RING_KORR_HOME: [f32; 3] = [25.80, -12.40, TEL_RING_Z];

// Off-duty shadowboxing micro-shift offsets (`<= 0.43 m`, strictly inside Chamber 1 Lobby/Gym).
const TEL_RING_TORV_SHADOW: [f32; 3] = [25.95, -16.55, TEL_RING_Z];
const TEL_RING_VEXX_SHADOW: [f32; 3] = [31.45, -16.85, TEL_RING_Z];
const TEL_RING_TALA_SHADOW: [f32; 3] = [29.35, -12.60, TEL_RING_Z];
const TEL_RING_KORR_SHADOW: [f32; 3] = [26.15, -12.70, TEL_RING_Z];

// =================================================================================================
// Wave 6 Fight Dojo & Party Relay Generic Core + Rule 10/12/13 VO Staging Tables (Entries #70/#71)
// =================================================================================================

/// Generic roster entry for a party fighter inside a relay cage match (engine-agnostic core).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelaySlotStatus {
    pub slot: u8,
    pub creature_id: u32,
    pub conscious: bool,
    pub already_kod: bool,
}

/// Pure relay decision returned when the active cage fighter hits non-lethal KO (`1 HP`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayKoDecision {
    /// Another conscious party member steps into the Octagon against a 100%-HP opponent.
    NextContestant {
        next_slot: u8,
        next_creature_id: u32,
        updated_ko_mask: u8,
    },
    /// Every party member has been KO'd -> fade to black and recover together at 1 HP in the lounge.
    SquadEliminated { updated_ko_mask: u8 },
}

/// Pure, engine-independent Party Relay KO decision function (Entry #107 portability boundary).
pub fn decide_party_relay_on_ko(
    active_slot: u8,
    ko_mask: u8,
    roster: &[RelaySlotStatus],
) -> RelayKoDecision {
    let active_bit = if active_slot < 3 { 1u8 << active_slot } else { 0 };
    let updated_ko_mask = (ko_mask | active_bit) & RLY_KO_BITS;
    for member in roster {
        if member.slot >= 3 || member.slot == active_slot {
            continue;
        }
        let bit = 1u8 << member.slot;
        if !member.already_kod && (updated_ko_mask & bit) == 0 && member.conscious {
            return RelayKoDecision::NextContestant {
                next_slot: member.slot,
                next_creature_id: member.creature_id,
                updated_ko_mask,
            };
        }
    }
    RelayKoDecision::SquadEliminated { updated_ko_mask }
}

/// Campy Taris-dueling-ring-style announcer callout cue identifiers (`207tel` Fight Dojo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnouncerCue {
    LobbyWelcome,
    CrowdWarmup,
    BoutOpening,
    RelayTeaser,
    NextContestant,
    IntroTorv,
    IntroVexx,
    IntroTala,
    IntroKorr,
    MidBoutHype,
    ChallengerWins,
    ChampionCrown,
    SquadDown,
}

impl AnnouncerCue {
    /// Live bespoke Orpheus-3B + `LIP V1.0` ResRef in `pack/override/`, or `""` for still-staged
    /// Rule 10 lines (`SquadDown` -> `pr_w6_ufc_06`) awaiting synthesis.
    pub const fn live_vo_resref(self) -> &'static str {
        match self {
            Self::LobbyWelcome => "pr_ufc_ann_01",
            Self::CrowdWarmup => "pr_ufc_ann_02",
            Self::BoutOpening => "pr_ufc_ann_03",
            Self::RelayTeaser => "pr_ufc_ann_04",
            Self::NextContestant => "pr_ufc_ann_05",
            Self::IntroTorv => "pr_ufc_ann_06",
            Self::IntroVexx => "pr_ufc_ann_07",
            Self::IntroTala => "pr_ufc_ann_08",
            Self::IntroKorr => "pr_ufc_ann_09",
            Self::MidBoutHype => "pr_ufc_ann_10",
            Self::ChallengerWins => "pr_ufc_ann_11",
            Self::ChampionCrown => "pr_ufc_ann_12",
            Self::SquadDown => "",
        }
    }

    /// Canonical VO ResRef tracked across `wave7_ufc_dojo_vo_manifest.json` & `wave6_laneb_vo_manifest.json`.
    pub const fn proposed_resref(self) -> &'static str {
        match self {
            Self::SquadDown => "pr_w6_ufc_06",
            _ => self.live_vo_resref(),
        }
    }

    /// Exact verbatim subtitle matching `pack/override/pr_ufc_ann_01..12.{wav,lip}` (Rule 10c).
    pub const fn line(self) -> &'static str {
        match self {
            Self::LobbyWelcome => "Welcome to Citadel's best-kept secret, folks -- behind the shelves and beneath the law!",
            Self::CrowdWarmup => "Step up to the steel! Credits on the rail and blood on the canvas!",
            Self::BoutOpening => "Fighters to your corners! No blasters, no excuses -- give these spacers a show!",
            Self::RelayTeaser => "Think one brawler isn't enough? Sign the relay slate and bring your whole crew!",
            Self::NextContestant => "AND NOW -- THE NEXT CONTESTANT!!",
            Self::IntroTorv => "In the near corner -- heavy iron and bad intentions -- 'Iron-Jaw' Torv!",
            Self::IntroVexx => "Fast hands, faster footwork, straight off the docks -- 'Switchblade' Vexx!",
            Self::IntroTala => "Trained on Echani mats and spoiling for a brawl -- Tala the Viper!",
            Self::IntroKorr => "Undefeated under the lights, the Citadel Cage King -- 'Crusher' Korr!",
            Self::MidBoutHype => "OOOH! That rattled the deckplates! Let's see if they get back up!",
            Self::ChallengerWins => "UNBELIEVABLE! We have a brand-new sensation tearing up the underground!",
            Self::ChampionCrown => "Hands in the air! Bow to the new sovereign of the Citadel Octagon!",
            Self::SquadDown => "DOWN GOES THE ENTIRE SQUAD! CLEAR THE MAT, FOLKS -- THE HOUSE KEEPS THE PURSE TONIGHT!!",
        }
    }
}

/// Off-duty Fight Dojo gym banter & lobby PA hype cue (`Torv`, `Vexx`, `Tala`, `Korr`, `Jax Vorn`),
/// bound 1:1 to live Orpheus-3B `pack/override/pr_ufc_{ftr_01..08,ann_02..04}.{wav,lip}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DojoBanterLine {
    pub fighter_tag: &'static [u8],
    pub speaker_name: &'static str,
    pub proposed_vo_resref: &'static str,
    pub text: &'static str,
    pub shadow_pos: [f32; 3],
    pub home_pos: [f32; 3],
    pub min_telos_tier: u8,
}

pub const DOJO_FIGHTER_BANTER: &[DojoBanterLine] = &[
    DojoBanterLine {
        fighter_tag: TAG_TORV,
        speaker_name: "Iron-Jaw Torv",
        proposed_vo_resref: "pr_ufc_ftr_01",
        text: "Wrap your knuckles tight, rookie. Once that cage door locks, my left hook does all the talking.",
        shadow_pos: TEL_RING_TORV_SHADOW,
        home_pos: TEL_RING_TORV_HOME,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_VEXX,
        speaker_name: "Switchblade Vexx",
        proposed_vo_resref: "pr_ufc_ftr_03",
        text: "Don't blink when the bell rings, spacer. I've dropped bigger heavies than you before they cleared their guard.",
        shadow_pos: TEL_RING_VEXX_SHADOW,
        home_pos: TEL_RING_VEXX_HOME,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_TALA,
        speaker_name: "Tala the Viper",
        proposed_vo_resref: "pr_ufc_ftr_05",
        text: "Your stance is balanced, I'll give you that. Most cantina brawlers telegraph every swing from three paces out.",
        shadow_pos: TEL_RING_TALA_SHADOW,
        home_pos: TEL_RING_TALA_HOME,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_KORR,
        speaker_name: "Crusher Korr",
        proposed_vo_resref: "pr_ufc_ftr_07",
        text: "Everyone talks loud in the gym. Step inside the octagon and let's see if you still stand tall under the lights.",
        shadow_pos: TEL_RING_KORR_SHADOW,
        home_pos: TEL_RING_KORR_HOME,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_ANN,
        speaker_name: "Jax Vorn",
        proposed_vo_resref: "pr_ufc_ann_02",
        text: AnnouncerCue::CrowdWarmup.line(),
        shadow_pos: TEL_RING_ANN,
        home_pos: TEL_RING_ANN,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_TALA,
        speaker_name: "Tala the Viper",
        proposed_vo_resref: "pr_ufc_ftr_06",
        text: "Step onto the mat whenever you're ready. I want to see how your footwork holds up under real Echani pressure.",
        shadow_pos: TEL_RING_TALA_SHADOW,
        home_pos: TEL_RING_TALA_HOME,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_ANN,
        speaker_name: "Jax Vorn",
        proposed_vo_resref: "pr_ufc_ann_03",
        text: AnnouncerCue::BoutOpening.line(),
        shadow_pos: TEL_RING_ANN,
        home_pos: TEL_RING_ANN,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_ANN,
        speaker_name: "Jax Vorn",
        proposed_vo_resref: "pr_ufc_ann_04",
        text: AnnouncerCue::RelayTeaser.line(),
        shadow_pos: TEL_RING_ANN,
        home_pos: TEL_RING_ANN,
        min_telos_tier: 0,
    },
    DojoBanterLine {
        fighter_tag: TAG_TORV,
        speaker_name: "Iron-Jaw Torv",
        proposed_vo_resref: "pr_ufc_ftr_02",
        text: "Hah... alright, you hit harder than you look. Next round's on me at the cantina bar.",
        shadow_pos: TEL_RING_TORV_SHADOW,
        home_pos: TEL_RING_TORV_HOME,
        min_telos_tier: 1,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_VEXX,
        speaker_name: "Switchblade Vexx",
        proposed_vo_resref: "pr_ufc_ftr_04",
        text: "Okay, okay, you've got fast hands. Keep fighting like that and the bookies are gonna lose their shirts.",
        shadow_pos: TEL_RING_VEXX_SHADOW,
        home_pos: TEL_RING_VEXX_HOME,
        min_telos_tier: 2,
    },
    DojoBanterLine {
        fighter_tag: TAG_TEL_KORR,
        speaker_name: "Crusher Korr",
        proposed_vo_resref: "pr_ufc_ftr_08",
        text: "Clean fight, no cheap tricks. You earned that belt -- wear it like a champion.",
        shadow_pos: TEL_RING_KORR_SHADOW,
        home_pos: TEL_RING_KORR_HOME,
        min_telos_tier: 4,
    },
];

/// Entry #42 / Rule 10 bespoke VO acting direction metadata for `207tel` Fight Dojo:
/// 20 live Orpheus-3B + `LIP V1.0` clips (`pr_ufc_ann_01..12` & `pr_ufc_ftr_01..08`) plus
/// 2 staged clips (`pr_w6_ufc_06`, `pr_w6_ufc_09`, zero canonical voice cloning).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DojoVoActingNote {
    pub module: &'static str,
    pub dlg_resref: &'static str,
    pub node_id: &'static str,
    pub proposed_vo_resref: &'static str,
    pub speaker_name: &'static str,
    pub canonical_no_clone: bool,
    pub dramatic_stakes: &'static str,
    pub acting_direction: &'static str,
    pub line_text: &'static str,
}

const DOJO_RELAY_RULES_LINE: &str = "One fighter in the cage at a time, weapons stowed. Drop at one hit point and your next partner steps in against a fresh opponent -- all three go down, we drag you out to the lounge.";

pub const DOJO_VO_ACTING_NOTES: &[DojoVoActingNote] = &[
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E1",
        proposed_vo_resref: "pr_ufc_ann_01",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Campy, booming Taris-dueling-ring showman welcoming spacers behind the bookcase into the secret fight dojo -- theatrical grin in the voice, lively cantina PA punch.",
        line_text: AnnouncerCue::LobbyWelcome.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "BARK_ANN_02",
        proposed_vo_resref: "pr_ufc_ann_02",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Swaggering crowd warm-up bark over the cage PA -- crisp rhythmic hype building excitement for the next bout.",
        line_text: AnnouncerCue::CrowdWarmup.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "BARK_ANN_03",
        proposed_vo_resref: "pr_ufc_ann_03",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Commanding bout-opening call -- big Taris-style projection, playful swagger on 'give these spacers a show!'.",
        line_text: AnnouncerCue::BoutOpening.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E7",
        proposed_vo_resref: "pr_ufc_ann_04",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Winking showman pitch teasing the party relay slate -- sly, upbeat invitation addressing the whole room.",
        line_text: AnnouncerCue::RelayTeaser.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "BARK_ANN_05",
        proposed_vo_resref: "pr_ufc_ann_05",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Mandatory party relay cage-match signature call -- big, booming, theatrical Taris-announcer drumroll pause before belting out 'the next contestant!'.",
        line_text: AnnouncerCue::NextContestant.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E2",
        proposed_vo_resref: "pr_ufc_ann_06",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Prizefight ring introduction for heavy brawler Iron-Jaw Torv -- rolling showman build-up punching the fighter's nickname.",
        line_text: AnnouncerCue::IntroTorv.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E3",
        proposed_vo_resref: "pr_ufc_ann_07",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Snappy, fast-talking ring intro for quick brawler Switchblade Vexx -- agile tempo matching a street-smart striker.",
        line_text: AnnouncerCue::IntroVexx.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E4",
        proposed_vo_resref: "pr_ufc_ann_08",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Sharp, electric ring intro for Echani-trained Tala the Viper -- crisp reverence for her martial pedigree turning into cage-fight hype.",
        line_text: AnnouncerCue::IntroTala.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E5",
        proposed_vo_resref: "pr_ufc_ann_09",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Main-event champion introduction for Crusher Korr -- theatrical spotlight gravity exploding onto the title 'Crusher Korr!'.",
        line_text: AnnouncerCue::IntroKorr.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "BARK_ANN_10",
        proposed_vo_resref: "pr_ufc_ann_10",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Ringside color-commentary reaction to a heavy knockdown -- big wincing exclamation followed by breathless showman anticipation.",
        line_text: AnnouncerCue::MidBoutHype.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "BARK_ANN_11",
        proposed_vo_resref: "pr_ufc_ann_11",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Thrilled ringside upset call -- astonished jubilation selling a brand-new contender tearing through the underground circuit.",
        line_text: AnnouncerCue::ChallengerWins.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E0",
        proposed_vo_resref: "pr_ufc_ann_12",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "climactic",
        acting_direction: "Grand championship coronation over the cantina PA -- soaring triumph crowning the new sovereign of the Citadel Octagon.",
        line_text: AnnouncerCue::ChampionCrown.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "BARK_ANN_06",
        proposed_vo_resref: "pr_w6_ufc_06",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Gleeful, cheeky cantina announcer calling a total wipeout over PA speakers; theatrical pity flipping straight into a swaggering brag for the house.",
        line_text: AnnouncerCue::SquadDown.line(),
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_ANN,
        node_id: "E6",
        proposed_vo_resref: "pr_w6_ufc_09",
        speaker_name: "Jax Vorn (Citadel Ring Announcer)",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Brisk, matter-of-fact promoter rundown with a dry smirk; clipped ringside cadence explaining the Party Relay rules with zero wasted words or melodrama.",
        line_text: DOJO_RELAY_RULES_LINE,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TORV,
        node_id: "BARK_TORV_1",
        proposed_vo_resref: "pr_ufc_ftr_01",
        speaker_name: "Iron-Jaw Torv",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Gruff heavyweight brawler wrapping his hands in the gym -- low, gravel-steady confidence, plainspoken backroom grit.",
        line_text: DOJO_FIGHTER_BANTER[0].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TORV,
        node_id: "BARK_TORV_2",
        proposed_vo_resref: "pr_ufc_ftr_02",
        speaker_name: "Iron-Jaw Torv",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Bruised but grinning heavyweight offering honest post-bout respect -- short dry chuckle, relaxed cantina-brawler camaraderie.",
        line_text: DOJO_FIGHTER_BANTER[8].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_VEXX,
        node_id: "BARK_VEXX_1",
        proposed_vo_resref: "pr_ufc_ftr_03",
        speaker_name: "Switchblade Vexx",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Cocky dock-rat striker shadowboxing in the backroom -- quick, sharp street trash-talk with wiry energy.",
        line_text: DOJO_FIGHTER_BANTER[1].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_VEXX,
        node_id: "BARK_VEXX_2",
        proposed_vo_resref: "pr_ufc_ftr_04",
        speaker_name: "Switchblade Vexx",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Grudging post-bout respect from a cocky dock-rat -- shaking out his sore hand with a wry smirk about the bookies.",
        line_text: DOJO_FIGHTER_BANTER[9].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_TALA,
        node_id: "BARK_TALA_1",
        proposed_vo_resref: "pr_ufc_ftr_05",
        speaker_name: "Tala the Viper",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Sharp, disciplined Echani-trained martial artist sizing up a contender -- calm, analytical focus with zero wasted syllables.",
        line_text: DOJO_FIGHTER_BANTER[2].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_TALA,
        node_id: "BARK_TALA_2",
        proposed_vo_resref: "pr_ufc_ftr_06",
        speaker_name: "Tala the Viper",
        canonical_no_clone: false,
        dramatic_stakes: "tense",
        acting_direction: "Cool, razor-edged martial challenge -- steady pride in her Echani training, quiet confidence inviting a real sparring test.",
        line_text: DOJO_FIGHTER_BANTER[5].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_KORR,
        node_id: "BARK_KORR_1",
        proposed_vo_resref: "pr_ufc_ftr_07",
        speaker_name: "Crusher Korr",
        canonical_no_clone: false,
        dramatic_stakes: "high_stakes",
        acting_direction: "Veteran cage champion delivering calm, grounded intimidation -- zero bluster, unhurried certainty of a fighter who has defended the belt a hundred times.",
        line_text: DOJO_FIGHTER_BANTER[3].text,
    },
    DojoVoActingNote {
        module: "207tel",
        dlg_resref: DLG_TEL_KORR,
        node_id: "BARK_KORR_2",
        proposed_vo_resref: "pr_ufc_ftr_08",
        speaker_name: "Crusher Korr",
        canonical_no_clone: false,
        dramatic_stakes: "routine",
        acting_direction: "Veteran champion's clean post-bout salute -- dignified, grounded warrior respect handing over the belt without bitterness.",
        line_text: DOJO_FIGHTER_BANTER[10].text,
    },
];

const _: () = {
    let mut i = 0;
    while i < DOJO_VO_ACTING_NOTES.len() {
        let note = &DOJO_VO_ACTING_NOTES[i];
        assert!(!note.canonical_no_clone);
        let b = note.proposed_vo_resref.as_bytes();
        assert!(!b.is_empty() && b.len() <= 16);
        let mut j = 0;
        while j < b.len() {
            assert!(b[j].is_ascii());
            assert!(!b[j].is_ascii_uppercase());
            j += 1;
        }
        i += 1;
    }
};

/// Verified `placeables.2da` rows (`23 = PLC_CompPnl`, `25 = PLC_Crate`, `283 = PLC_armoire`).
/// Used as guaranteed valid vanilla fallbacks and seamlessly substituted 1:1 with
/// Cook-Torrance PBR `.glb` models when `--redeemed-pack` `[models]` is active.
const PLC_APP_COMP_PANEL: u32 = 23;
const PLC_APP_CRATE: u32 = 25;
const PLC_APP_BOOKCASE: u32 = 283;

/// Verified `appearance.2da` rows for original Phase A NPCs.
const APP_TWILEK_FEMALE_VEXXA: u16 = 270; // Twilek_Female_02_B
const APP_DUROS_DARO: u16 = 24;           // Alien_Duros_01
const APP_DEVARONIAN_KORR: u16 = 570;     // Alien_Devaronian_01
const APP_STREET_KID_PIKK: u16 = 391;     // Child_Male_Dirty
const APP_THUG_TORV: u16 = 659;           // Thug_01
const APP_SERA_VANE: u16 = 107;           // P_FEM_B_MED_01 (human female martial artist, overridden by custom PBR pr_sera_vane.glb; NEVER Handmaiden!)
const APP_TRANDOSHAN_KRAG: u16 = 464;     // Alien_Trandoshan_01

/// Verified walkable flat stone courtyard directly outside Khoonda's front entrance on `601dan`
/// (`room 601dana`, Material 4 Stone, clear of Militia guards & wide open for martial arts duels).
const DAN_SERA_POS: [f32; 3] = [316.0, 96.0, 6.783];
const DAN_SERA_FACING: f32 = 0.45;
const APP_RODIAN_BRAXO: u16 = 256;        // Alien_Rodian_02
const APP_CHAMPION_VORGATH: u16 = 351;    // Alien_Mandalorian_02

/// Verified `301nar` Center Ring floor height (`room 301nard`, walkable `Metal`).
const NAR_RING_Z: f32 = 9.6656;

/// Dynamic point light descriptor injected into `Scene::lights` for Phase A environments.
#[derive(Clone, Copy, Debug)]
pub struct PhaseALight {
    pub position: [f32; 3],
    pub colour: [f32; 3],
    pub radius: f32,
}

/// Returns atmospheric dynamic point lights for any Phase A module so Bazaar lanterns,
/// HoloNet kiosks, and the Nar Shaddaa Championship Pit Ring cast rich warm/cyan PBR light.
pub fn module_lights(module: &str) -> Vec<PhaseALight> {
    let m = module.to_ascii_lowercase();
    match m.as_str() {
        "003ebo" => Vec::new(),
        "201tel" => {
            let mut lights = crate::citadel_hangar_shop::module_lights(&m);
            lights.extend(crate::citadel_offgrid_rooms::module_lights(&m));
            lights
        }
        "202tel" => {
            let mut lights = crate::telos_tsf_dispatch::module_lights(&m);
            lights.extend(crate::citadel_hangar_shop::module_lights(&m));
            lights.extend(crate::citadel_offgrid_rooms::module_lights(&m));
            lights
        }
        "207tel" => vec![
            // Swoop Lounge North Wall Dueling Ring Entry Doorway & Viewscreens glow
            PhaseALight {
                position: [28.80, -20.6, TEL_RING_Z + 2.3],
                colour: [0.88, 0.64, 0.28],
                radius: 6.5,
            },
            PhaseALight {
                position: [23.0, -21.8, TEL_RING_Z + 2.3],
                colour: [0.22, 0.84, 1.0],
                radius: 7.5,
            },
            // Warm dim underground tunnel lamp inside the doorway vestibule (`Y = -18.4`)
            PhaseALight {
                position: [TEL_RING_CENTER[0], -18.40, TEL_RING_Z + 2.5],
                colour: [0.56, 0.38, 0.16],
                radius: 5.5,
            },
            // Chamber 1 Underground Lobby / Workout Gym (`X=[24.0..33.6], Y=[-18.8..-11.2]`)
            PhaseALight {
                position: [TEL_DOJO_LOBBY_CENTER[0], TEL_DOJO_LOBBY_CENTER[1], TEL_RING_Z + 3.6],
                colour: [0.56, 0.44, 0.24],
                radius: 9.5,
            },
            PhaseALight {
                position: [25.50, -14.80, TEL_RING_Z + 2.8],
                colour: [0.52, 0.34, 0.16],
                radius: 6.5,
            },
            // East Archway threshold lamp (`X = 33.6, Y = -13.5`) guiding sight into Chamber 2 Octagon
            PhaseALight {
                position: [TEL_DOJO_ARCH_X, TEL_OCTAGON_CENTER[1], TEL_RING_Z + 2.8],
                colour: [0.58, 0.40, 0.18],
                radius: 6.5,
            },
            // Chamber 2 `~10 m` East Octagon Cage-Match Pit (`[39.20, -13.50, 10.20]`):
            // focused pale-sodium overhead cage pool + 4 dim warm-amber corner work-lamps.
            PhaseALight {
                position: [TEL_OCTAGON_CENTER[0], TEL_OCTAGON_CENTER[1], TEL_RING_Z + 4.1],
                colour: [0.54, 0.56, 0.58],
                radius: 10.5,
            },
            PhaseALight {
                position: [TEL_OCTAGON_CENTER[0] - 3.5, TEL_OCTAGON_CENTER[1] - 3.5, TEL_RING_Z + 2.6],
                colour: [0.55, 0.34, 0.14],
                radius: 6.5,
            },
            PhaseALight {
                position: [TEL_OCTAGON_CENTER[0] + 3.5, TEL_OCTAGON_CENTER[1] - 3.5, TEL_RING_Z + 2.6],
                colour: [0.55, 0.34, 0.14],
                radius: 6.5,
            },
            PhaseALight {
                position: [TEL_OCTAGON_CENTER[0] - 3.5, TEL_OCTAGON_CENTER[1] + 3.5, TEL_RING_Z + 2.6],
                colour: [0.55, 0.34, 0.14],
                radius: 6.5,
            },
            PhaseALight {
                position: [TEL_OCTAGON_CENTER[0] + 3.5, TEL_OCTAGON_CENTER[1] + 3.5, TEL_RING_Z + 2.6],
                colour: [0.55, 0.34, 0.14],
                radius: 6.5,
            },
        ],
        "601dan" => vec![
            // Warm atmospheric spotlight on Sera Vane outside Khoonda's front entrance
            // (Dantooine Ebon Hawk Landing Pad kept 100% clean with zero holoterminal clutter!)
            PhaseALight {
                position: [DAN_SERA_POS[0], DAN_SERA_POS[1], DAN_SERA_POS[2] + 2.7],
                colour: [1.0, 0.72, 0.38],
                radius: 9.0,
            },
        ],
        "502ond" => vec![
            PhaseALight {
                position: [28.0, -38.0, 12.8],
                colour: [1.0, 0.58, 0.22],
                radius: 9.5,
            },
        ],
        "301nar" => vec![
            // North Bazaar warm amber lantern glow + teal/cyan counter fill
            PhaseALight { position: [4.5, 25.0, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            PhaseALight { position: [-1.5, 26.2, NAR_RING_Z + 2.7], colour: [1.0, 0.68, 0.26], radius: 11.0 },
            PhaseALight { position: [-11.0, 26.2, NAR_RING_Z + 2.7], colour: [0.35, 0.88, 0.98], radius: 11.0 },
            PhaseALight { position: [-16.5, 25.0, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            // West Bazaar bustling lantern promenade
            PhaseALight { position: [-25.0, 12.0, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            PhaseALight { position: [-26.2, 5.5, NAR_RING_Z + 2.7], colour: [1.0, 0.64, 0.26], radius: 11.0 },
            PhaseALight { position: [-26.2, -4.5, NAR_RING_Z + 2.7], colour: [0.35, 0.86, 0.98], radius: 11.0 },
            PhaseALight { position: [-25.0, -14.5, NAR_RING_Z + 3.4], colour: [1.0, 0.70, 0.28], radius: 12.0 },
            // East Ring Nar Shaddaa Championship Pit Arena floodlights!
            PhaseALight { position: [24.6, -12.5, NAR_RING_Z + 3.8], colour: [1.0, 0.58, 0.18], radius: 14.0 },
            PhaseALight { position: [24.6, -7.2, NAR_RING_Z + 3.0], colour: [1.0, 0.76, 0.36], radius: 10.0 },
        ],
        _ => Vec::new(),
    }
}

/// Active module name helper (handles both `module.name` and `entry_area`).
pub fn active_module_lower(runner: &Runner) -> String {
    let name = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    name.to_ascii_lowercase()
}

pub fn is_phase_a_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "003ebo" | "202tel" | "207tel" | "301nar" | "601dan" | "502ond"
    )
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
        GLOBAL_HN_VISITED,
        GLOBAL_NAR_PICKPOCK,
        GLOBAL_UFC_TEL,
        GLOBAL_UFC_TEL_TIER,
        GLOBAL_UFC_DAN,
        GLOBAL_UFC_OND,
        GLOBAL_UFC_NAR,
        GLOBAL_UFC_RANK,
        GLOBAL_UFC_RLY_MASK,
        GLOBAL_UFC_DOJO_IDX,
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

/// Returns the player's highest cleared Telos Cantina Dueling Ring tier (`0..=4`), seamlessly
/// honoring pre-existing saves where `PR_UFC_TEL >= 1` (Torv already beaten -> tier >= 1).
pub fn telos_ladder_tier(runner: &Runner) -> u8 {
    let explicit = get_global(runner, GLOBAL_UFC_TEL_TIER);
    let legacy = u8::from(get_global(runner, GLOBAL_UFC_TEL) > 0);
    explicit.max(legacy).min(4)
}

fn recompute_ufc_rank(runner: &mut Runner) -> u8 {
    let rank = u8::from(telos_ladder_tier(runner) >= 1)
        + u8::from(get_global(runner, GLOBAL_UFC_DAN) > 0)
        + u8::from(get_global(runner, GLOBAL_UFC_OND) > 0)
        + u8::from(get_global(runner, GLOBAL_UFC_NAR) >= UFC_NAR_CHAMPION);
    set_global(runner, GLOBAL_UFC_RANK, rank);
    rank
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
    if let Some(table) = runner.server.party.table.as_mut() {
        // Ensure synthetic headless tables also see the awarded credits if GiveGoldToCreature was a no-op.
        let _ = table;
    } else if let Some(Thing::Creature(c)) = runner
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

fn award_undivided_point(runner: &mut Runner) {
    crate::disturbances::award_undivided_alignment(runner, 1);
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

/// High private `Item::flags` marker bits (outside vanilla `flags::LOADED` bits `0..=8`)
/// attached to party weapons stowed into `server.party.items` during an Unarmed Circuit / Party
/// Relay bout so [`restore_all_stowed_party_weapons`] re-equips every party member's exact
/// original main-hand / off-hand weapons per-`Server` with zero static state or cross-session leakage.
/// - Slot 0 (Exile): bits `28` (Right) / `29` (Left) -- backwards-compatible with Wave 1-5 saves
/// - Slot 1 (Comp 1): bits `26` (Right) / `27` (Left)
/// - Slot 2 (Comp 2): bits `24` (Right) / `25` (Left)
const ITEM_FLAG_UFC_STOWED_RIGHT: u32 = 1 << 28;
const ITEM_FLAG_UFC_STOWED_LEFT: u32 = 1 << 29;
const ITEM_FLAG_UFC_SLOT1_RIGHT: u32 = 1 << 26;
const ITEM_FLAG_UFC_SLOT1_LEFT: u32 = 1 << 27;
const ITEM_FLAG_UFC_SLOT2_RIGHT: u32 = 1 << 24;
const ITEM_FLAG_UFC_SLOT2_LEFT: u32 = 1 << 25;
const ITEM_FLAG_UFC_ALL_STOWED: u32 = ITEM_FLAG_UFC_STOWED_RIGHT
    | ITEM_FLAG_UFC_STOWED_LEFT
    | ITEM_FLAG_UFC_SLOT1_RIGHT
    | ITEM_FLAG_UFC_SLOT1_LEFT
    | ITEM_FLAG_UFC_SLOT2_RIGHT
    | ITEM_FLAG_UFC_SLOT2_LEFT;

const fn stow_markers_for_slot(slot: u8) -> (u32, u32) {
    match slot {
        0 => (ITEM_FLAG_UFC_STOWED_RIGHT, ITEM_FLAG_UFC_STOWED_LEFT),
        1 => (ITEM_FLAG_UFC_SLOT1_RIGHT, ITEM_FLAG_UFC_SLOT1_LEFT),
        _ => (ITEM_FLAG_UFC_SLOT2_RIGHT, ITEM_FLAG_UFC_SLOT2_LEFT),
    }
}

/// Returns up to 3 party creature IDs in canonical relay order: slot 0 = Exile PC,
/// slots 1..=2 = remaining companions in `server.party.creatures` order.
fn ordered_party_relay_creatures(runner: &Runner) -> Vec<u32> {
    let mut out = Vec::with_capacity(3);
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        out.push(exile);
    }
    for &cid in &runner.server.party.creatures {
        if out.len() >= 3 {
            break;
        }
        if !out.contains(&cid) && runner.creature_of(cid).is_some() {
            out.push(cid);
        }
    }
    out
}

/// Safely stows equipped main-hand and off-hand weapons for party slot `slot` (`0..=2`) into
/// `server.party.items` with slot-tagged marker bits (zero lost gear across Party Relay rounds!).
pub fn stow_party_slot_weapons(runner: &mut Runner, slot: u8) -> usize {
    let roster = ordered_party_relay_creatures(runner);
    let Some(&cid) = roster.get(slot as usize) else {
        return 0;
    };
    let (m_right, m_left) = stow_markers_for_slot(slot);
    let mut stowed: Vec<(u32, tsl_world::Item)> = Vec::new();
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
    {
        let mut kept = Vec::with_capacity(c.data.equipment.len());
        for (eq_slot, item) in c.data.equipment.drain(..) {
            if eq_slot == SLOT_RIGHTWEAPON || eq_slot == SLOT_LEFTWEAPON {
                stowed.push((eq_slot, item));
            } else {
                kept.push((eq_slot, item));
            }
        }
        c.data.equipment = kept;
    }
    if stowed.is_empty() {
        return 0;
    }
    let count = stowed.len();
    for (eq_slot, mut item) in stowed {
        let marker = if eq_slot == SLOT_RIGHTWEAPON { m_right } else { m_left };
        for existing in &mut runner.server.party.items {
            existing.flags &= !marker;
        }
        item.flags = (item.flags & !ITEM_FLAG_UFC_ALL_STOWED) | marker;
        runner.server.party.items.push(item);
    }
    count
}

/// Safely stows the Exile's equipped main-hand and off-hand weapons into party inventory
/// so every Galactic Unarmed Circuit bout is fought strictly bare-handed (zero lost gear!).
pub fn stow_exile_weapons_for_unarmed_bout(runner: &mut Runner) -> usize {
    stow_party_slot_weapons(runner, 0)
}

/// Restores ALL stowed weapons for every party slot (`0..=2`: Exile + relay companions) back
/// into each owner's exact original main-hand / off-hand slots.
pub fn restore_all_stowed_party_weapons(runner: &mut Runner) -> usize {
    let roster = ordered_party_relay_creatures(runner);
    let mut restored = 0usize;
    for (slot_idx, &cid) in roster.iter().enumerate() {
        let (m_right, m_left) = stow_markers_for_slot(slot_idx as u8);
        for (eq_slot, marker) in [(SLOT_RIGHTWEAPON, m_right), (SLOT_LEFTWEAPON, m_left)] {
            let Some(pos) = runner
                .server
                .party
                .items
                .iter()
                .position(|it| (it.flags & marker) != 0)
            else {
                continue;
            };
            let already_filled = runner
                .creature_of(cid)
                .is_some_and(|c| c.data.equipment.iter().any(|(s, _)| *s == eq_slot));
            if already_filled {
                runner.server.party.items[pos].flags &= !ITEM_FLAG_UFC_ALL_STOWED;
                continue;
            }
            let mut item = runner.server.party.items.remove(pos);
            item.flags &= !ITEM_FLAG_UFC_ALL_STOWED;
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
            {
                c.data.equipment.push((eq_slot, item));
                restored += 1;
            } else {
                runner.server.party.items.push(item);
            }
        }
    }
    restored
}

/// Restores any weapons previously stowed by [`stow_exile_weapons_for_unarmed_bout`] or
/// [`stow_party_slot_weapons`] across all party members back into their original slots.
pub fn restore_exile_weapons_after_unarmed_bout(runner: &mut Runner) -> usize {
    restore_all_stowed_party_weapons(runner)
}

/// Switches active party control cleanly to `target_id` (Exile or a relay companion), clearing
/// stealth mode without granting any free heal above `1 HP`.
fn set_controlled_party_fighter(runner: &mut Runner, target_id: u32) -> Option<u32> {
    let exile = crate::disturbances::exile_pc(runner);
    let is_exile = exile == Some(target_id);
    // Resolve companion NPC index strictly via `Party::npc_of_creature` / `Party::npc_of`
    // (parallel to `party.creatures` + `party.npc_objects`, NEVER indexing `party.npcs` by
    // rotated `client_slots`!).
    let npc_idx: i32 = if is_exile {
        -1
    } else if let Some(npc) = runner.server.party.npc_of_creature(target_id) {
        npc
    } else if let Some(npc) = runner.server.party.npc_of(target_id) {
        npc
    } else {
        runner
            .server
            .party
            .creatures
            .iter()
            .position(|&c| c == target_id)
            .map_or(0, |p| p.saturating_sub(1) as i32)
    };
    let prev = runner.server.party.controlled_creature();
    let needs_switch = prev != target_id
        || runner
            .server
            .party
            .client_slots
            .first()
            .copied()
            .is_some_and(|c| c != target_id);
    let table_mismatch = runner
        .server
        .party
        .table
        .as_ref()
        .is_some_and(|t| t.controlled_npc != i64::from(npc_idx));
    if needs_switch {
        let switched = runner.set_party_leader(npc_idx).is_some()
            && runner.server.party.controlled_creature() == target_id;
        if !switched {
            if let Some(slot) = runner
                .server
                .party
                .client_slots
                .iter()
                .position(|&c| c == target_id)
            {
                let _ = runner.server.party.set_leader_slot(slot);
            }
            runner.server.party.set_leader_npc(npc_idx);
            runner.server.party.controlled = Some(target_id);
            if prev != tsl_nwscript::commands::INVALID && prev != target_id {
                runner.leader_perception(target_id, prev);
            }
        }
        if let Some(table) = runner.server.party.table.as_mut() {
            table.controlled_npc = i64::from(npc_idx);
        }
        if prev != tsl_nwscript::commands::INVALID && prev != target_id {
            crate::dialogue::rebind_player_creature(runner, prev, target_id);
        }
    } else if table_mismatch {
        runner.server.party.set_leader_npc(npc_idx);
        if let Some(table) = runner.server.party.table.as_mut() {
            table.controlled_npc = i64::from(npc_idx);
        }
    }
    runner.server.state_mut(target_id).perception.stealth_mode = 0;
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target_id)))
        && c.data.object.current_hp == 0
    {
        c.data.object.current_hp = 1;
        c.data.current_hit_points_read = 1;
    }
    Some(target_id)
}

/// Ensures the Exile is the active controlled party leader (even if the player spoke to Jax Vorn
/// or a ring challenger while controlling a companion like Atton/Kreia!), clears Exile stealth
/// mode so the challenger spots them on frame 0, and guarantees at least 1 HP.
fn ensure_exile_controls_party(runner: &mut Runner) -> Option<u32> {
    let exile = crate::disturbances::exile_pc(runner)?;
    set_controlled_party_fighter(runner, exile)
}

/// Returns the creature ID of the currently active fighter inside the `207tel` Party Relay
/// Octagon (`slot 0..=2` from `PR_UFC_RLY_MASK`), falling back to the Exile PC outside a relay.
pub fn active_telos_ring_fighter(runner: &Runner) -> Option<u32> {
    let mask = get_global(runner, GLOBAL_UFC_RLY_MASK);
    if active_module_lower(runner).eq_ignore_ascii_case("207tel") && (mask & RLY_BOUT_ACTIVE) != 0 {
        let slot = ((mask & RLY_SLOT_MASK) >> RLY_SLOT_SHIFT) as usize;
        let roster = ordered_party_relay_creatures(runner);
        if let Some(&cid) = roster.get(slot) {
            return Some(cid);
        }
    }
    crate::disturbances::exile_pc(runner)
}

fn clear_telos_relay_bout_flags(runner: &mut Runner) {
    let cur = get_global(runner, GLOBAL_UFC_RLY_MASK);
    set_global(runner, GLOBAL_UFC_RLY_MASK, cur & RLY_BOOKCASE_OPEN);
}

fn set_telos_relay_state(runner: &mut Runner, active_slot: u8, ko_mask: u8, active: bool) {
    let cur = get_global(runner, GLOBAL_UFC_RLY_MASK);
    let kept = cur & RLY_BOOKCASE_OPEN;
    let next = kept
        | (ko_mask & RLY_KO_BITS)
        | (((active_slot.min(2)) << RLY_SLOT_SHIFT) & RLY_SLOT_MASK)
        | if active { RLY_BOUT_ACTIVE } else { 0 };
    set_global(runner, GLOBAL_UFC_RLY_MASK, next);
}

/// Broadcasts a Fight Dojo PA announcer cue through `server.barks.said` (`OneLiner` + 2D PA
/// `Bubble` + `Log`) with its live Orpheus-3B `pack/override/pr_ufc_ann_01..12.{wav,lip}` ResRef
/// (`""` only for still-staged `AnnouncerCue::SquadDown`). Uses `Said::Bubble` so PA calls remain
/// audible across the full Chamber 2 East Octagon (`7.3 m` east of Jax Vorn's podium).
pub fn emit_ufc_announcer_cue(runner: &mut Runner, cue: AnnouncerCue) {
    let speaker = find_creature_by_tag(runner, TAG_TEL_ANN)
        .or_else(|| crate::disturbances::exile_pc(runner))
        .unwrap_or(0);
    let text = cue.line();
    let sound = cue.live_vo_resref().to_string();
    let bytes = text.as_bytes().to_vec();
    let log_line = format!("Jax Vorn: {text}").into_bytes();
    runner.server.barks.said.push(crate::barks::Said::OneLiner {
        speaker,
        text: bytes.clone(),
        sound: sound.clone(),
        target: 0,
        language: 0,
    });
    runner.server.barks.said.push(crate::barks::Said::Bubble {
        text: bytes,
        sound,
    });
    runner
        .server
        .barks
        .said
        .push(crate::barks::Said::Log { line: log_line });
}

fn emit_dojo_bark(runner: &mut Runner, over: u32, speaker_label: &str, text: &str, sound: &str) {
    let bytes = text.as_bytes().to_vec();
    let log_line = format!("{speaker_label}: {text}").into_bytes();
    runner.server.barks.said.push(crate::barks::Said::OneLiner {
        speaker: over,
        text: bytes.clone(),
        sound: sound.to_string(),
        target: 0,
        language: 0,
    });
    runner.server.barks.said.push(crate::barks::Said::Bark {
        over,
        text: bytes,
        sound: sound.to_string(),
    });
    runner
        .server
        .barks
        .said
        .push(crate::barks::Said::Log { line: log_line });
}

fn emit_dojo_system_bark(runner: &mut Runner, over: u32, speaker_label: &str, text: &str) {
    emit_dojo_bark(runner, over, speaker_label, text, "");
}

/// Triggers KOTOR II's native fade-to-black-and-fade-back-in recovery transition (`SetGlobalFadeIn`
/// snaps `alpha = 1.0` black immediately, holds `0.55 s`, then smoothly fades back in over `0.75 s`
/// with `script_fade_out = false` so the screen can never stay permanently black).
fn trigger_dojo_ko_fade_to_black(runner: &mut Runner, caller: u32) {
    let _ = runner.engine_call(
        "SetGlobalFadeIn",
        &[
            Value::Float(0.55),
            Value::Float(0.75),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(0.0),
        ],
        caller,
    );
}

/// Secret bookcase door trigger (`pr_dojo_bcase` / `S_OBJ_DOJO_BOOKCASE`): slides open or closes
/// the concealed `207tel` Fight Dojo bulkhead (`pr_tel_ring_dr`) while respecting active bouts.
pub fn toggle_telos_dojo_bookcase(runner: &mut Runner, self_object: u32) -> bool {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        return false;
    }
    ensure_globals(runner);
    if is_unarmed_ring_bout(runner) {
        emit_dojo_system_bark(
            runner,
            self_object,
            "Archive Bookcase",
            "The cage bulkhead is sealed until the bout ends.",
        );
        return false;
    }
    ensure_telos_ring_walkmesh(runner);
    let door_id = spawn_telos_ring_door(runner);
    let is_currently_open = runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.get(ObjectId(door_id)))
        .is_some_and(|t| matches!(t, Thing::Door(d) if d.open_state != crate::door::CLOSED));
    let cur = get_global(runner, GLOBAL_UFC_RLY_MASK);
    let first_reveal = (cur & RLY_BOOKCASE_OPEN) == 0;
    set_global(runner, GLOBAL_UFC_RLY_MASK, cur | RLY_BOOKCASE_OPEN);
    if is_currently_open {
        set_telos_ring_door_locked(runner, false, Some(false));
        emit_dojo_system_bark(
            runner,
            self_object,
            "Archive Bookcase",
            "The concealed latch clicks shut, sealing the Fight Dojo entrance.",
        );
    } else {
        set_telos_ring_door_locked(runner, false, Some(true));
        emit_dojo_system_bark(
            runner,
            self_object,
            "Archive Bookcase",
            "A concealed latch clicks behind the archive shelf -- the Fight Dojo bulkhead slides open.",
        );
        if first_reveal {
            emit_ufc_announcer_cue(runner, AnnouncerCue::LobbyWelcome);
        }
    }
    true
}

/// Advances off-duty Fight Dojo fighter lounging/shadowboxing and live-voiced gym banter / lobby
/// PA warm-up barks (`Torv`, `Vexx`, `Tala`, `Korr`, `Jax Vorn` via `pr_ufc_ftr_01..08` and
/// `pr_ufc_ann_02..04`) on a clean `12.0 s` cadence (deduplicated per-`Server` via
/// `PR_UFC_DOJO_IDX`, strictly gated on the player standing inside the 2-chamber Fight Dojo so
/// zero WAVs/bubbles/logs ever leak into the public Cantina, tier-gated so post-bout respect lines
/// unlock after defeating each fighter, and strictly silent during active bouts or conversations).
pub fn tick_telos_dojo_ambient(runner: &mut Runner, time_secs: f32) -> Option<&'static DojoBanterLine> {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel")
        || is_unarmed_ring_bout(runner)
        || time_secs < 4.0
    {
        return None;
    }
    let in_dialog = runner.server.dialogue.gui_state != 0 || !runner.server.dialogue.dialogs.is_empty();
    if in_dialog {
        return None;
    }
    // Strictly gate ALL Fight Dojo ambient barks & logs on the controlled leader (or Exile) being
    // inside the 2-chamber Fight Dojo (`is_inside_telos_ring_octagon`) so voices/logs never leak
    // across the solid Cantina bulkhead before or after discovering the secret bookcase!
    let listener_pos = runner
        .server
        .party
        .controlled
        .or_else(|| crate::disturbances::exile_pc(runner))
        .and_then(|id| runner.creature_of(id))
        .map(|c| c.data.object.position())?;
    if !is_inside_telos_ring_octagon(listener_pos) {
        return None;
    }
    let bucket_raw = ((time_secs / 12.0) as u32) + 1;
    let bucket_u8 = (((bucket_raw - 1) % 255) + 1) as u8;
    let last_bucket = get_global(runner, GLOBAL_UFC_DOJO_IDX);
    if last_bucket == bucket_u8 {
        return None;
    }
    set_global(runner, GLOBAL_UFC_DOJO_IDX, bucket_u8);

    let tier = telos_ladder_tier(runner);
    let eligible: Vec<&'static DojoBanterLine> = DOJO_FIGHTER_BANTER
        .iter()
        .filter(|b| b.min_telos_tier <= tier)
        .collect();
    if eligible.is_empty() {
        return None;
    }
    let line = eligible[((bucket_raw - 1) as usize) % eligible.len()];
    let speaker_id = find_creature_by_tag(runner, line.fighter_tag)?;
    let is_idle_neutral = runner.creature_of(speaker_id).is_some_and(|c| {
        c.data.stats.faction != FACTION_HOSTILE_1 && c.data.object.current_hp > 0
    });
    if !is_idle_neutral {
        return None;
    }
    if line.fighter_tag == TAG_TEL_ANN {
        let pa_cue = match line.proposed_vo_resref {
            "pr_ufc_ann_02" => Some(AnnouncerCue::CrowdWarmup),
            "pr_ufc_ann_03" => Some(AnnouncerCue::BoutOpening),
            "pr_ufc_ann_04" => Some(AnnouncerCue::RelayTeaser),
            _ => None,
        };
        if let Some(cue) = pa_cue {
            emit_ufc_announcer_cue(runner, cue);
        } else {
            emit_dojo_bark(runner, speaker_id, line.speaker_name, line.text, line.proposed_vo_resref);
        }
    } else {
        emit_dojo_bark(runner, speaker_id, line.speaker_name, line.text, line.proposed_vo_resref);
    }

    // Gentle shadowboxing step strictly inside Chamber 1 Lobby/Gym when idle (announcer holds podium)!
    let moves_in_gym = (line.shadow_pos[0] - line.home_pos[0]).hypot(line.shadow_pos[1] - line.home_pos[1]) > 0.05;
    if moves_in_gym && runner.queue_mut(speaker_id).nodes.is_empty() {
        let cur = runner
            .creature_of(speaker_id)
            .map(|c| c.data.object.position())
            .unwrap_or(line.home_pos);
        let d_home = (cur[0] - line.home_pos[0]).hypot(cur[1] - line.home_pos[1]);
        let dst = if d_home < 0.15 { line.shadow_pos } else { line.home_pos };
        if is_inside_telos_dojo_lobby(dst) {
            let yaw = (TEL_DOJO_LOBBY_CENTER[1] - dst[1]).atan2(TEL_DOJO_LOBBY_CENTER[0] - dst[0]);
            if let crate::script::Answer::Push(vals) = runner.engine_call(
                "Location",
                &[
                    Value::Float(dst[0]),
                    Value::Float(dst[1]),
                    Value::Float(dst[2]),
                    Value::Float(yaw.to_degrees()),
                ],
                speaker_id,
            ) && let Some(loc_val) = vals.into_iter().next()
            {
                let _ = runner.action_call(
                    speaker_id,
                    "ActionMoveToLocation",
                    &[loc_val, Value::Int(0)],
                    None,
                );
            }
        }
    }
    Some(line)
}

/// Clears queued actions on every non-active party member and (inside `207tel`) parks them
/// safely outside the locked Octagon fighting cage in the Fight Dojo lounge.
fn park_other_party_members_outside_telos_ring(runner: &mut Runner, active_id: u32) {
    let is_207tel = active_module_lower(runner).eq_ignore_ascii_case("207tel");
    let others: Vec<u32> = runner
        .server
        .party
        .creatures
        .iter()
        .copied()
        .filter(|&id| id != active_id)
        .collect();
    for (idx, cid) in others.into_iter().enumerate() {
        runner.clear_all_actions(cid, false);
        if is_207tel {
            let cur = runner
                .creature_of(cid)
                .map(|c| c.data.object.position())
                .unwrap_or(TEL_CANTINA_RETURN);
            if cur[1] > -20.2 {
                let dst = TEL_RING_COMPANION_CANTINA_SPOTS[idx % TEL_RING_COMPANION_CANTINA_SPOTS.len()];
                teleport_creature(runner, cid, dst, FRAC_PI_2);
            }
        }
    }
}

fn park_companions_outside_telos_ring(runner: &mut Runner, exile: u32) {
    park_other_party_members_outside_telos_ring(runner, exile);
}

/// Ensures standard KOTOR II combat AI scripts are attached to an Unarmed Circuit fighter
/// (matching `polar_vision.rs`) while keeping `scripts[7] = k_hen_dialogue01` intact so BOTH
/// Classic Combat and Redeemed Action Combat engage immediately without stalling.
fn attach_unarmed_combat_ai_scripts(c: &mut tsl_world::Creature) {
    if c.scripts[0].is_empty() {
        c.scripts[0] = b"k_def_heartbt01".to_vec();
    }
    if c.scripts[1].is_empty() {
        c.scripts[1] = b"k_def_percept01".to_vec();
    }
    if c.scripts[3].is_empty() {
        c.scripts[3] = b"k_def_attacked01".to_vec();
    }
    if c.scripts[4].is_empty() {
        c.scripts[4] = b"k_def_damage01".to_vec();
    }
    if c.scripts[6].is_empty() {
        c.scripts[6] = b"k_def_endround01".to_vec();
    }
    if c.scripts[7].is_empty() {
        c.scripts[7] = b"k_hen_dialogue01".to_vec();
    }
}

fn begin_unarmed_bout(runner: &mut Runner, opponent_tag: &[u8], fallback_owner: u32) -> Option<u32> {
    let exile_opt = ensure_exile_controls_party(runner);
    stow_exile_weapons_for_unarmed_bout(runner);
    if let Some(exile) = exile_opt {
        park_companions_outside_telos_ring(runner, exile);
    } else {
        let companions: Vec<u32> = runner.server.party.creatures.iter().skip(1).copied().collect();
        for cid in companions {
            runner.clear_all_actions(cid, false);
        }
    }
    let target = find_creature_by_tag(runner, opponent_tag).unwrap_or(fallback_owner);
    if runner.creature_of(target).is_none() {
        return None;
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
        // Strip any weapons from opponent too so it's a pure bare-knuckle fight.
        c.data
            .equipment
            .retain(|(slot, _)| *slot != SLOT_RIGHTWEAPON && *slot != SLOT_LEFTWEAPON);
        let full = c.data.object.max_hp.max(1);
        c.data.object.current_hp = full;
        c.data.current_hit_points_read = full.min(i16::MAX as u32) as i16;
        c.data.object.plot = 0;
        c.data.object.min_one_hp = 0;
        c.data.stats.faction = FACTION_HOSTILE_1;
        c.data.commandable = 1;
        attach_unarmed_combat_ai_scripts(&mut c.data);
    }
    {
        let st = runner.server.state_mut(target);
        st.spawned = true;
        st.commandable = true;
    }
    if runner.server.ai.levels.contains_key(&target) {
        runner.server.ai.set_level(target, 4);
    } else {
        runner.server.ai.add(target, 4);
    }
    runner.clear_all_actions(target, false);
    if let Some(exile) = exile_opt {
        let _ = runner.action_call(
            target,
            "ActionAttack",
            &[Value::Object(exile), Value::Int(0)],
            None,
        );
    }
    Some(target)
}

/// Identifies whether `id` is one of the Galactic Unarmed Fighting Circuit opponents
/// (Telos Cantina 4-fighter ladder + Dantooine + Onderon + Nar Shaddaa Champion).
pub fn is_unarmed_circuit_fighter(runner: &Runner, id: u32) -> bool {
    let Some(c) = runner.creature_of(id) else {
        return false;
    };
    let tag = &c.data.object.tag;
    tag.eq_ignore_ascii_case(TAG_TORV)
        || tag.eq_ignore_ascii_case(TAG_TEL_VEXX)
        || tag.eq_ignore_ascii_case(TAG_TEL_TALA)
        || tag.eq_ignore_ascii_case(TAG_TEL_KORR)
        || tag.eq_ignore_ascii_case(TAG_SERA)
        || tag.eq_ignore_ascii_case(TAG_KRAG)
        || tag.eq_ignore_ascii_case(TAG_VORGATH)
}

/// Returns `true` strictly while a live 1v1 Galactic Unarmed Fighting Circuit cage match
/// (`Torv`, `Vexx`, `Tala`, `Korr`, `Sera`, `Krag`, or `Vorgath`) is underway — **strictly
/// `false` during the Polar Plateau Force Vision** so Unarmed Cage-Match rules ban Force powers
/// without ever blocking the Exile's Force powers against the Shadowed Figure!
pub fn is_unarmed_ring_bout_in_server(server: &crate::server::Server) -> bool {
    let Some(area) = server.area.as_ref() else {
        return false;
    };
    area.objects.values().any(|thing| {
        if let Thing::Creature(c) = thing {
            let tag = &c.data.object.tag;
            let is_fighter = tag.eq_ignore_ascii_case(TAG_TORV)
                || tag.eq_ignore_ascii_case(TAG_TEL_VEXX)
                || tag.eq_ignore_ascii_case(TAG_TEL_TALA)
                || tag.eq_ignore_ascii_case(TAG_TEL_KORR)
                || tag.eq_ignore_ascii_case(TAG_SERA)
                || tag.eq_ignore_ascii_case(TAG_KRAG)
                || tag.eq_ignore_ascii_case(TAG_VORGATH);
            is_fighter && c.data.object.current_hp > 0 && c.data.stats.faction == FACTION_HOSTILE_1
        } else {
            false
        }
    })
}

/// Live `Runner` wrapper over [`is_unarmed_ring_bout_in_server`].
pub fn is_unarmed_ring_bout(runner: &Runner) -> bool {
    is_unarmed_ring_bout_in_server(&runner.server)
}

/// Non-lethal KO handler for any Galactic Unarmed Fighting Circuit cage match (`Torv`, `Vexx`,
/// `Tala`, `Korr`, `Sera`, `Krag`, `Vorgath`).
///
/// Inside `207tel` (Entry #71 **Party Relay Cage Matches**):
/// - If any remaining conscious party member (`Atton`, `Kreia`, etc.) has not yet been KO'd in
///   this bout: clamps the fallen fighter to `1 HP`, parks them in the Dojo lounge, resets the
///   opponent cleanly to **`100%` FULL HP**, teleports BOTH fighters to fresh corner starting
///   spots inside the `~9-10 m` UFC Octagon, stows the next fighter's weapons, shifts active
///   control cleanly to them, and broadcasts `"AND NOW -- THE NEXT CONTESTANT!!"` (`pr_ufc_ann_05`).
/// - If ALL party members are KO'd (1/1 solo, 2/2 duo, or 3/3 full party): triggers fade-to-black
///   recovery, restores ALL stowed weapons across the party, unlocks & opens `pr_tel_ring_dr`,
///   neutralizes the opponent, and spawns every party member back together in the Underground
///   Fight Dojo lounge **AT `1 HP`** (no free heal, zero softlock!).
pub fn abort_unarmed_ring_bout_on_ko(runner: &mut Runner) -> bool {
    let fighter_ids: Vec<u32> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .filter_map(|&oid| match area.get(oid) {
                    Some(Thing::Creature(c)) => {
                        let tag = &c.data.object.tag;
                        let is_fighter = tag.eq_ignore_ascii_case(TAG_TORV)
                            || tag.eq_ignore_ascii_case(TAG_TEL_VEXX)
                            || tag.eq_ignore_ascii_case(TAG_TEL_TALA)
                            || tag.eq_ignore_ascii_case(TAG_TEL_KORR)
                            || tag.eq_ignore_ascii_case(TAG_SERA)
                            || tag.eq_ignore_ascii_case(TAG_KRAG)
                            || tag.eq_ignore_ascii_case(TAG_VORGATH);
                        (is_fighter && c.data.stats.faction == FACTION_HOSTILE_1).then_some(oid.0)
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    if fighter_ids.is_empty() {
        return false;
    }

    let is_207tel = active_module_lower(runner).eq_ignore_ascii_case("207tel");
    if is_207tel {
        ensure_globals(runner);
        let roster_ids = ordered_party_relay_creatures(runner);
        let cur_mask = get_global(runner, GLOBAL_UFC_RLY_MASK);
        let ko_mask = if (cur_mask & RLY_BOUT_ACTIVE) != 0 {
            cur_mask & RLY_KO_BITS
        } else {
            0
        };
        let active_id = active_telos_ring_fighter(runner)
            .or_else(|| roster_ids.first().copied())
            .unwrap_or(0);
        let active_slot = roster_ids
            .iter()
            .position(|&cid| cid == active_id)
            .unwrap_or(0) as u8;

        // Clamp the fallen active fighter strictly to `1 HP` (real stakes, no free heal).
        if active_id != 0 {
            runner.clear_all_actions(active_id, false);
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(active_id)))
            {
                c.data.object.current_hp = 1;
                c.data.current_hit_points_read = 1;
            }
        }

        let roster_status: Vec<RelaySlotStatus> = roster_ids
            .iter()
            .enumerate()
            .map(|(idx, &cid)| {
                let slot = idx as u8;
                let hp = runner
                    .creature_of(cid)
                    .map_or(0, |c| c.data.object.current_hp);
                RelaySlotStatus {
                    slot,
                    creature_id: cid,
                    conscious: hp > 0,
                    already_kod: (ko_mask & (1u8 << slot)) != 0,
                }
            })
            .collect();

        match decide_party_relay_on_ko(active_slot, ko_mask, &roster_status) {
            RelayKoDecision::NextContestant {
                next_slot,
                next_creature_id,
                updated_ko_mask,
            } => {
                // 1. Persist updated relay slot + KO bitmask in Image::extended.
                set_telos_relay_state(runner, next_slot, updated_ko_mask, true);

                // 2. Reset hostile opponent(s) cleanly to 100% FULL HP & clear combat queue.
                let primary_opp = fighter_ids[0];
                for &fid in &fighter_ids {
                    runner.clear_all_actions(fid, false);
                    if let Some(Thing::Creature(c)) = runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(fid)))
                    {
                        let full_hp = c.data.object.max_hp.max(1);
                        c.data.object.current_hp = full_hp;
                        c.data.current_hit_points_read = full_hp.min(i16::MAX as u32) as i16;
                        c.data.stats.faction = FACTION_HOSTILE_1;
                        c.data.object.plot = 0;
                        c.data.object.min_one_hp = 0;
                    }
                }

                // 3. Stow next fighter's weapons cleanly, shift active control, park KO'd + waiting
                //    party members safely outside the Octagon cage!
                stow_party_slot_weapons(runner, next_slot);
                let _ = set_controlled_party_fighter(runner, next_creature_id);
                park_other_party_members_outside_telos_ring(runner, next_creature_id);

                // 4. Teleport BOTH fighters cleanly to fresh corner starting spots inside the Octagon.
                teleport_creature(runner, next_creature_id, TEL_RING_CORNER_CHALLENGER, 0.0);
                teleport_creature(runner, primary_opp, TEL_RING_CORNER_DEFENDER, PI);
                let _ = runner.action_call(
                    primary_opp,
                    "ActionAttack",
                    &[Value::Object(next_creature_id), Value::Int(0)],
                    None,
                );

                // 5. Campy Taris-style Announcer roars "AND NOW -- THE NEXT CONTESTANT!!" (Rule 10).
                emit_ufc_announcer_cue(runner, AnnouncerCue::NextContestant);
                return true;
            }
            RelayKoDecision::SquadEliminated { .. } => {
                clear_telos_relay_bout_flags(runner);

                // Stand down opponent(s) cleanly & return them to ringside corners at full HP.
                for &fid in &fighter_ids {
                    let _ = runner.engine_call(
                        "ChangeToStandardFaction",
                        &[Value::Object(fid), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
                        fid,
                    );
                    runner.clear_all_actions(fid, false);
                    if let Some(Thing::Creature(c)) = runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(fid)))
                    {
                        c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
                        let full_hp = c.data.object.max_hp.max(1);
                        c.data.object.current_hp = full_hp;
                        c.data.current_hit_points_read = full_hp.min(i16::MAX as u32) as i16;
                    }
                }
                for (tag, pos, yaw) in [
                    (TAG_TEL_ANN, TEL_RING_ANN, 0.65),
                    (TAG_TORV, TEL_RING_TORV_HOME, 0.40),
                    (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.45),
                    (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.40),
                    (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.74),
                ] {
                    if let Some(id) = find_creature_by_tag(runner, tag) {
                        teleport_creature(runner, id, pos, yaw);
                    }
                }

                // Trigger fade-to-black recovery, restore ALL stowed weapons across the squad,
                // unlock & open the cage door, and spawn ALL party members back together in the
                // Underground Fight Dojo lounge AT 1 HP (zero free full heal, zero softlock!).
                let fade_caller = roster_ids.first().copied().unwrap_or(0);
                trigger_dojo_ko_fade_to_black(runner, fade_caller);
                restore_all_stowed_party_weapons(runner);
                set_telos_ring_door_locked(runner, false, Some(true));

                for (idx, &cid) in roster_ids.iter().enumerate() {
                    runner.clear_all_actions(cid, false);
                    if let Some(Thing::Creature(c)) = runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
                    {
                        c.data.object.current_hp = 1;
                        c.data.current_hit_points_read = 1;
                    }
                    let dst = TEL_DOJO_LOUNGE_RECOVERY_SPOTS
                        [idx % TEL_DOJO_LOUNGE_RECOVERY_SPOTS.len()];
                    teleport_creature(runner, cid, dst, -FRAC_PI_2);
                }
                if let Some(exile) = crate::disturbances::exile_pc(runner) {
                    let _ = set_controlled_party_fighter(runner, exile);
                }
                emit_ufc_announcer_cue(runner, AnnouncerCue::SquadDown);
                return true;
            }
        }
    }

    // Off-world 1v1 bouts (Dantooine, Onderon, Nar Shaddaa): classic non-lethal KO abort.
    for fid in fighter_ids {
        let _ = runner.engine_call(
            "ChangeToStandardFaction",
            &[Value::Object(fid), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
            fid,
        );
        runner.clear_all_actions(fid, false);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(fid)))
        {
            c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
            let full_hp = c.data.object.max_hp.max(1);
            c.data.object.current_hp = full_hp;
            c.data.current_hit_points_read = full_hp.min(i16::MAX as u32) as i16;
        }
    }
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        runner.clear_all_actions(exile, false);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.object.current_hp = 1;
            c.data.current_hit_points_read = 1;
        }
    }
    restore_all_stowed_party_weapons(runner);
    true
}

/// Self-heals a `207tel` Cantina Dueling Ring that was left stuck locked (e.g. from an older
/// broken save or an aborted staging dialogue) with NO living hostile circuit opponent:
/// unlocks & opens `pr_tel_ring_dr`, neutralizes any 0-HP hostile ladder remnants, and restores
/// stowed weapons so the Exile is never permanently soft-locked inside the cage!
pub fn recover_stale_locked_telos_ring(runner: &mut Runner) -> bool {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel") || is_unarmed_ring_bout(runner) {
        return false;
    }
    let stale_fighters: Vec<u32> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .filter_map(|&oid| match area.get(oid) {
                    Some(Thing::Creature(c)) => {
                        let tag = &c.data.object.tag;
                        let is_tel = tag.eq_ignore_ascii_case(TAG_TORV)
                            || tag.eq_ignore_ascii_case(TAG_TEL_VEXX)
                            || tag.eq_ignore_ascii_case(TAG_TEL_TALA)
                            || tag.eq_ignore_ascii_case(TAG_TEL_KORR);
                        (is_tel && c.data.stats.faction == FACTION_HOSTILE_1).then_some(oid.0)
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let door_locked = find_door_by_tag(runner, TAG_TEL_RING_DOOR).is_some_and(|did| {
        runner
            .server
            .area
            .as_ref()
            .and_then(|a| a.get(ObjectId(did)))
            .is_some_and(|t| matches!(t, Thing::Door(d) if d.locked != 0))
    });
    if !door_locked && stale_fighters.is_empty() {
        return false;
    }
    for fid in stale_fighters {
        let _ = runner.engine_call(
            "ChangeToStandardFaction",
            &[Value::Object(fid), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
            fid,
        );
        runner.clear_all_actions(fid, false);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(fid)))
        {
            c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
            let full = c.data.object.max_hp.max(1);
            c.data.object.current_hp = full;
            c.data.current_hit_points_read = full.min(i16::MAX as u32) as i16;
        }
    }
    if door_locked {
        set_telos_ring_door_locked(runner, false, Some(true));
    }
    clear_telos_relay_bout_flags(runner);
    restore_all_stowed_party_weapons(runner);
    true
}

/// Returns `true` while a live solo encounter (either an Unarmed Fighting Circuit cage bout OR
/// the Telos Polar Plateau Vision) is underway so party companions do not interfere.
pub fn active_solo_ring_bout_in_server(server: &crate::server::Server) -> bool {
    crate::polar_vision::is_polar_vision_active_in_server(server)
        || is_unarmed_ring_bout_in_server(server)
}

/// Custom Project Redemption journal plot tag for the Galactic Unarmed Fighting Circuit.
pub const JRL_UFC_CIRCUIT: &str = "pr_ufc_circuit";

/// Resolves custom Project Redemption journal quests (name, description, completed, planet_id)
/// for `gui_journal.rs` and `play_ui.rs` journal popups when a quest tag is not in vanilla `global.jrl`.
pub fn custom_journal_entry(plot_id: &str, state: i64) -> Option<(&'static str, &'static str, bool, i32)> {
    if plot_id.eq_ignore_ascii_case(JRL_UFC_CIRCUIT) {
        let (text, done) = match state {
            5 => (
                "You defeated Iron-Jaw Torv inside the Citadel Station Cantina Dueling Ring on Telos!\n\n\
                 Next up on the Telos Cantina Dueling Ladder:\n\
                 - Bout 2: Switchblade Vexx (Rodian Docks Scrapper)\n\
                 - Bout 3: Tala the Viper (Echani-Trained Striker)\n\
                 - Bout 4: Crusher Korr (Telos Cantina Ring Champion)\n\n\
                 Speak with Ring Announcer Jax Vorn or the challengers by the Cantina viewscreens to step back into the ring.",
                false,
            ),
            6 => (
                "You dropped Switchblade Vexx in the Telos Cantina Dueling Ring! Two fighters remain before you hold the Telos Belt:\n\
                 - Bout 3: Tala the Viper (Echani-Trained Striker)\n\
                 - Bout 4: Crusher Korr (Telos Cantina Ring Champion)",
                false,
            ),
            7 => (
                "You outlasted Tala the Viper in the Telos Cantina Dueling Ring! \
                 Only reigning Telos Ring Champion Crusher Korr stands between you and the Citadel Belt.",
                false,
            ),
            10 => (
                "You claimed the Telos Citadel Station Cantina Dueling Championship! \
                 Now the Galactic Pro Unarmed Fighting Circuit has opened across the galaxy:\n\n\
                 - Dantooine (Khoonda Courtyard): Face Echani-trained duelist Sera Vane.\n\
                 - Onderon (Iziz Cantina): Challenge veteran brawler Krag the Tusken-Breaker.\n\
                 - Nar Shaddaa (Center Ring East Pit): Headline championship bout against Vorgath the Breaker.\n\n\
                 All circuit bouts are fought strictly bare-handed, one-on-one.",
                false,
            ),
            20 => (
                "You have claimed victories across the Galactic Unarmed Fighting Circuit. \
                 Seek out the remaining challengers on Dantooine (Khoonda), Onderon (Iziz Cantina), \
                 and the Nar Shaddaa Championship Arena to earn your shot at Vorgath the Breaker.",
                false,
            ),
            30 => (
                "You have cleared every planetary qualifier on the Galactic Unarmed Fighting Circuit \
                 (Telos, Dantooine, and Onderon). Travel to Nar Shaddaa's central fighting ring to face \
                 reigning champion Vorgath the Breaker for the Galactic Unarmed Championship!",
                false,
            ),
            40.. => (
                "You defeated Vorgath the Breaker in the Nar Shaddaa headline bout, winning the \
                 Galactic Unarmed Fighting Championship, the Championship Gauntlets, and the Undisputed Champion's Belt!",
                true,
            ),
            _ => (
                "An underground bare-knuckle dueling ring operates inside the Citadel Station Cantina on Telos. \
                 Speak with Iron-Jaw Torv or Ring Announcer Jax Vorn by the Cantina viewscreens to enter.",
                false,
            ),
        };
        return Some(("Galactic Unarmed Fighting Circuit", text, done, -1));
    }
    if let Some(entry) = crate::onderon_diplomat::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    if let Some(entry) = crate::telos_surface_politics::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    if let Some(entry) = crate::midgame_factions::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    if let Some(entry) = crate::cycles_echoes::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    if let Some(entry) = crate::korriban_echoes::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    if let Some(entry) = crate::onderon_politics::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    if let Some(entry) = crate::dantooine_politics::custom_journal_entry(plot_id, state) {
        return Some(entry);
    }
    None
}

/// Non-lethal sporting knockout handler hooked into BOTH Classic Combat (`combat::died`) and
/// Redeemed Action Combat (`PlayUi::kill_sim_creature`).
///
/// Returns `true` when `id` is an Unarmed Circuit opponent so the caller skips lethal
/// `EffectDeath`: the defeated fighter yields at 1 HP, returns to `STANDARD_NEUTRAL`, awards
/// their purse/XP/Championship gear, updates `PR_UFC_RANK`, and triggers their voiced concession
/// dialogue!
pub fn try_yield_unarmed_fighter(runner: &mut Runner, id: u32) -> bool {
    let is_party_fighter = crate::disturbances::exile_pc(runner) == Some(id)
        || runner.server.party.creatures.contains(&id);
    if is_party_fighter && is_unarmed_ring_bout(runner) {
        if active_module_lower(runner).eq_ignore_ascii_case("207tel") {
            if active_telos_ring_fighter(runner) != Some(id) {
                // Parked bystander outside the Octagon (e.g. poison/DoT): clamp safely at 1 HP
                // without falsely KO'ing the healthy active fighter inside the cage!
                if let Some(Thing::Creature(c)) = runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&ObjectId(id)))
                {
                    c.data.object.current_hp = 1;
                    c.data.current_hit_points_read = 1;
                }
                return true;
            }
        } else if crate::disturbances::exile_pc(runner) != Some(id) {
            return false;
        }
        return abort_unarmed_ring_bout_on_ko(runner);
    }
    let Some(tag) = runner.creature_of(id).map(|c| c.data.object.tag.clone()) else {
        return false;
    };
    let (global_key, win_val, xp, credits, is_champ, tel_tier_opt) = if tag.eq_ignore_ascii_case(TAG_TORV) {
        (GLOBAL_UFC_TEL, 1u8, 25, 500, false, Some(1u8))
    } else if tag.eq_ignore_ascii_case(TAG_TEL_VEXX) {
        (GLOBAL_UFC_TEL_TIER, 2u8, 50, 650, false, Some(2u8))
    } else if tag.eq_ignore_ascii_case(TAG_TEL_TALA) {
        (GLOBAL_UFC_TEL_TIER, 3u8, 75, 850, false, Some(3u8))
    } else if tag.eq_ignore_ascii_case(TAG_TEL_KORR) {
        (GLOBAL_UFC_TEL_TIER, 4u8, 100, 1500, false, Some(4u8))
    } else if tag.eq_ignore_ascii_case(TAG_SERA) {
        (GLOBAL_UFC_DAN, 1u8, 75, 750, false, None)
    } else if tag.eq_ignore_ascii_case(TAG_KRAG) {
        (GLOBAL_UFC_OND, 1u8, 100, 1200, false, None)
    } else if tag.eq_ignore_ascii_case(TAG_VORGATH) {
        (GLOBAL_UFC_NAR, UFC_NAR_CHAMPION, 100, 5000, true, None)
    } else {
        return false;
    };

    ensure_globals(runner);
    let already_won = if let Some(t) = tel_tier_opt {
        telos_ladder_tier(runner) >= t
    } else {
        get_global(runner, global_key) >= win_val
    };
    if let Some(t) = tel_tier_opt {
        let next_tier = telos_ladder_tier(runner).max(t);
        set_global(runner, GLOBAL_UFC_TEL_TIER, next_tier);
        set_global(runner, GLOBAL_UFC_TEL, get_global(runner, GLOBAL_UFC_TEL).max(1));
    } else {
        set_global(runner, global_key, win_val);
    }
    let rank = recompute_ufc_rank(runner);

    // Yield non-lethally back to neutral stance so they can speak their voiced concession!
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(id), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
        id,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    {
        c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
        let yield_hp = (c.data.object.max_hp / 5).max(1);
        c.data.object.current_hp = yield_hp;
        c.data.current_hit_points_read = yield_hp as i16;
    }
    runner.clear_all_actions(id, false);

    if !already_won {
        award_xp(runner, id, xp);
        award_gold(runner, id, credits);
        if is_champ {
            // Award Galactic Championship Gauntlets + Undisputed Champion's Belt!
            give_party_item(runner, "a_gloves_30");
            give_party_item(runner, "a_belt_24");
        } else if tel_tier_opt == Some(4) {
            // Telos Cantina Ring Champion belt reward!
            give_party_item(runner, "a_gloves_05");
        }
    }

    // Unconditionally restore any stowed weapons across ALL party members when a bout concludes,
    // clear active Party Relay bout state, unlock/open the Telos cage door, and celebrate!
    clear_telos_relay_bout_flags(runner);
    restore_all_stowed_party_weapons(runner);
    if let Some(tel_tier) = tel_tier_opt {
        set_telos_ring_door_locked(runner, false, Some(true));
        let win_cue = if tel_tier >= 4 {
            AnnouncerCue::ChampionCrown
        } else {
            AnnouncerCue::ChallengerWins
        };
        emit_ufc_announcer_cue(runner, win_cue);
        if let Some(exile) = crate::disturbances::exile_pc(runner) {
            let _ = set_controlled_party_fighter(runner, exile);
        }
    }

    // Advance the Galactic Unarmed Fighting Circuit journal quest so defeating Torv, Vexx, Tala,
    // Korr, and every off-world bout triggers a live Journal Entry Added popup!
    let jrl_state = if is_champ {
        40
    } else if let Some(t) = tel_tier_opt {
        match t {
            1 => 5,
            2 => 6,
            3 => 7,
            _ => 10,
        }
    } else {
        (i32::from(rank).clamp(1, 3)) * 10
    };
    let plot_exo = Some(JRL_UFC_CIRCUIT.as_bytes().to_vec());
    let _ = crate::journal::advance(&mut runner.server, &plot_exo, jrl_state, false);

    // Queue voiced sporting concession conversation from the yielded opponent!
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        runner.clear_all_actions(exile, false);
        let mut args = vec![
            Value::Object(exile),
            Value::String(String::new()),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
        ];
        args.extend((0..6).map(|_| Value::String(String::new())));
        args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
        let _ = runner.action_call(id, "ActionStartConversation", &args, None);
    }

    println!(
        "phase_a: unarmed fighter {} yielded non-lethally! rank={rank}/4 (first_win={})",
        String::from_utf8_lossy(&tag),
        !already_won
    );
    true
}

// --- Custom script dispatchers (`script::run_script` & `dialogue::run_vm`) --------------------------

/// Dispatches in-memory Phase A object scripts (HoloNet Terminal `OnUsed` + Telos Ring Entry/Exit).
/// Returns `true` if handled cleanly without needing an external `.ncs` file.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if crate::onderon_politics::run_custom_object_script(runner, name, self_object) {
        return true;
    }
    if name == S_OBJ_RING_ENTRY {
        walk_into_telos_dueling_ring(runner);
        return true;
    }
    if name == S_OBJ_RING_EXIT {
        return_from_telos_dueling_ring(runner);
        return true;
    }
    if name == S_OBJ_DOJO_BOOKCASE {
        let _ = toggle_telos_dojo_bookcase(runner, self_object);
        return true;
    }
    if name != S_OBJ_HOLONET_USE {
        return false;
    }
    register_dialogues(runner);
    let Some(pc) = crate::disturbances::exile_pc(runner) else {
        return true;
    };
    let mut args = vec![
        Value::Object(pc),
        Value::String(DLG_HOLONET.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(self_object, "ActionStartConversation", &args, None);
    true
}

/// Dispatches in-memory Phase A dialogue conditionals & actions before `Runner::scripts` lookup.
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        // HoloNet News Network
        S_HN_IS_WIN => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_NAR) >= UFC_NAR_CHAMPION))),
        S_HN_MARK => {
            set_global(runner, GLOBAL_HN_VISITED, 1);
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::PeragusDebris,
            );
            let _ = crate::phase_d::discover_space_mission(
                runner,
                crate::phase_d::StarfighterMission::UnknownRegionsVanguard,
            );
            Some(None)
        }

        // Nar Shaddaa Bazaar Shops (`OpenStore`)
        S_ST_OPEN_VEX => {
            open_phase_a_store(runner, STORE_VEXXA, owner);
            Some(None)
        }
        S_ST_OPEN_DAR => {
            open_phase_a_store(runner, STORE_DARO, owner);
            Some(None)
        }
        S_ST_OPEN_KOR => {
            open_phase_a_store(runner, STORE_KORR, owner);
            Some(None)
        }

        // Nar Shaddaa Bazaar Child Pickpocket (*Pikk*)
        S_PK_IS_LS => Some(Some(i32::from(get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_LIGHT))),
        S_PK_IS_UND => Some(Some(i32::from(get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNDIVIDED))),
        S_PK_CHK_PER => {
            let speaker = crate::disturbances::active_speaker(runner, owner);
            let passed = speaker.is_some_and(|s| {
                crate::bench::skill_rank(runner, s, SKILL_PERSUADE) >= DC_PICKPOCK_PERSUADE
            });
            Some(Some(i32::from(passed)))
        }
        S_PK_ACT_LS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNTOUCHED {
                set_global(runner, GLOBAL_NAR_PICKPOCK, PICKPOCK_LIGHT);
                shift_alignment(runner, owner, ALIGN_LIGHT, 10);
                award_xp(runner, owner, 400);
                award_gold(runner, owner, 50);
            }
            Some(None)
        }
        S_PK_ACT_DS => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNTOUCHED {
                set_global(runner, GLOBAL_NAR_PICKPOCK, PICKPOCK_DARK);
                shift_alignment(runner, owner, ALIGN_DARK, 15);
                award_xp(runner, owner, 300);
                award_gold(runner, owner, 50);
                kill_creature_effect_death(runner, owner);
            }
            Some(None)
        }
        S_PK_ACT_UND => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_NAR_PICKPOCK) == PICKPOCK_UNTOUCHED {
                set_global(runner, GLOBAL_NAR_PICKPOCK, PICKPOCK_UNDIVIDED);
                award_undivided_point(runner);
                award_xp(runner, owner, 400);
                award_gold(runner, owner, 50);
            }
            Some(None)
        }

        // Galactic Unarmed Fighting Competition (including 4-fighter Telos Cantina Dueling Ring)
        S_UFC_IS_TEL => Some(Some(i32::from(telos_ladder_tier(runner) >= 1))),
        S_UFC_IS_T2 => Some(Some(i32::from(telos_ladder_tier(runner) >= 2))),
        S_UFC_IS_T3 => Some(Some(i32::from(telos_ladder_tier(runner) >= 3))),
        S_UFC_IS_T4 => Some(Some(i32::from(telos_ladder_tier(runner) >= 4))),
        S_UFC_CAN_T2 => Some(Some(i32::from(telos_ladder_tier(runner) >= 1))),
        S_UFC_CAN_T3 => Some(Some(i32::from(telos_ladder_tier(runner) >= 2))),
        S_UFC_CAN_T4 => Some(Some(i32::from(telos_ladder_tier(runner) >= 3))),
        S_UFC_IS_DAN => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_DAN) > 0))),
        S_UFC_IS_OND => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_OND) > 0))),
        S_UFC_IS_NAR => Some(Some(i32::from(get_global(runner, GLOBAL_UFC_NAR) >= UFC_NAR_CHAMPION))),
        S_UFC_HAS_Q => {
            let q = u8::from(telos_ladder_tier(runner) >= 1)
                + u8::from(get_global(runner, GLOBAL_UFC_DAN) > 0)
                + u8::from(get_global(runner, GLOBAL_UFC_OND) > 0);
            Some(Some(i32::from(q > 0)))
        }
        S_UFC_STAGE1 => {
            stage_telos_dueling_ring_bout(runner, TAG_TORV, owner);
            Some(None)
        }
        S_UFC_STAGE2 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_VEXX, owner);
            Some(None)
        }
        S_UFC_STAGE3 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_TALA, owner);
            Some(None)
        }
        S_UFC_STAGE4 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_KORR, owner);
            Some(None)
        }
        // Jax Vorn (`pr_tel_ann` E2..E5) & `DLG_ANN_INTRO1..4` already spoke `pr_ufc_ann_06..09`,
        // so `[Raise Fists - FIGHT!]` (`S_UFC_FIGHT1..4`) fires `BoutOpening` (`pr_ufc_ann_03`)
        // instead of replaying the fighter intro back-to-back!
        S_UFC_FIGHT1 => {
            stage_telos_dueling_ring_bout(runner, TAG_TORV, owner);
            let _ = begin_unarmed_bout(runner, TAG_TORV, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::BoutOpening);
            Some(None)
        }
        S_UFC_FIGHT2 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_VEXX, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_VEXX, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::BoutOpening);
            Some(None)
        }
        S_UFC_FIGHT3 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_TALA, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_TALA, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::BoutOpening);
            Some(None)
        }
        S_UFC_FIGHT4 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_KORR, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_KORR, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::BoutOpening);
            Some(None)
        }
        // Direct fighter-NPC challenges (`Torv`, `Vexx`, `Tala`, `Korr`) skip Jax Vorn's E2..E5
        // dialogue, so `S_UFC_GO_TEL/T2..T4` fires Jax Vorn's `pr_ufc_ann_06..09` intro ONCE!
        S_UFC_GO_TEL => {
            stage_telos_dueling_ring_bout(runner, TAG_TORV, owner);
            let _ = begin_unarmed_bout(runner, TAG_TORV, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::IntroTorv);
            Some(None)
        }
        S_UFC_GO_T2 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_VEXX, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_VEXX, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::IntroVexx);
            Some(None)
        }
        S_UFC_GO_T3 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_TALA, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_TALA, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::IntroTala);
            Some(None)
        }
        S_UFC_GO_T4 => {
            stage_telos_dueling_ring_bout(runner, TAG_TEL_KORR, owner);
            let _ = begin_unarmed_bout(runner, TAG_TEL_KORR, owner);
            set_telos_relay_state(runner, 0, 0, true);
            emit_ufc_announcer_cue(runner, AnnouncerCue::IntroKorr);
            Some(None)
        }
        S_UFC_ABORT => {
            let _ = recover_stale_locked_telos_ring(runner);
            Some(None)
        }
        S_UFC_RING_RET => {
            return_from_telos_dueling_ring(runner);
            Some(None)
        }
        S_UFC_GO_DAN => {
            let _ = begin_unarmed_bout(runner, TAG_SERA, owner);
            Some(None)
        }
        S_UFC_GO_OND => {
            let _ = begin_unarmed_bout(runner, TAG_KRAG, owner);
            Some(None)
        }
        S_UFC_GO_NAR => {
            set_global(runner, GLOBAL_UFC_NAR, UFC_NAR_ACTIVE);
            let _ = begin_unarmed_bout(runner, TAG_VORGATH, owner);
            Some(None)
        }
        _ => None,
    }
}

fn open_phase_a_store(runner: &mut Runner, store_tag: &str, owner: u32) {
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

// --- Wandering Bazaar Hawker Patrol (`301nar`) ------------------------------------------------------

// Connected West Bazaar Promenade waypoints (100% unobstructed direct-line `301nard` Metal floor).
const KORR_PATROL: [[f32; 3]; 4] = [
    [-24.2, 10.0, NAR_RING_Z],
    [-24.2, 3.0, NAR_RING_Z],
    [-24.2, -4.5, NAR_RING_Z],
    [-24.2, -11.5, NAR_RING_Z],
];

/// Gently advances Wandering Bazaar Hawker *Korr*'s promenade patrol in `301nar` AND enforces
/// `207tel` Telos Cantina Dueling Ring runtime invariants (self-healing any stale locked ring door
/// when no dialogue or bout is active, keeping Exile in control during an active 1v1 bout, and
/// keeping Classic Combat ring challengers actively attacking).
pub fn tick_bazaar_patrol(runner: &mut Runner, time_secs: f32) {
    let module = active_module_lower(runner);
    let in_dialog = runner.server.dialogue.gui_state != 0 || !runner.server.dialogue.dialogs.is_empty();
    if !in_dialog && time_secs >= 2.5 && crate::planetary_whispers::poll_planetary_whispers(runner) {
        return;
    }
    if module.eq_ignore_ascii_case("207tel") {
        if !in_dialog {
            if is_unarmed_ring_bout(runner) {
                if let Some(active_fighter) = active_telos_ring_fighter(runner) {
                    let _ = set_controlled_party_fighter(runner, active_fighter);
                    park_other_party_members_outside_telos_ring(runner, active_fighter);
                    for tag in [TAG_TORV, TAG_TEL_VEXX, TAG_TEL_TALA, TAG_TEL_KORR] {
                        let Some(fid) = find_creature_by_tag(runner, tag) else { continue };
                        let (is_live_hostile, below_mid_hp) = runner.creature_of(fid).map_or((false, false), |c| {
                            let hp = c.data.object.current_hp;
                            let max_hp = c.data.object.max_hp.max(1);
                            let live = hp > 0 && c.data.stats.faction == FACTION_HOSTILE_1;
                            let low = live && hp.saturating_mul(100) < max_hp.saturating_mul(55);
                            (live, low)
                        });
                        if below_mid_hp {
                            let cur_mask = get_global(runner, GLOBAL_UFC_RLY_MASK);
                            if (cur_mask & RLY_HYPE_FIRED) == 0 {
                                set_global(runner, GLOBAL_UFC_RLY_MASK, cur_mask | RLY_HYPE_FIRED);
                                emit_ufc_announcer_cue(runner, AnnouncerCue::MidBoutHype);
                            }
                        }
                        if is_live_hostile && runner.queue_mut(fid).nodes.is_empty() {
                            let _ = runner.action_call(
                                fid,
                                "ActionAttack",
                                &[Value::Object(active_fighter), Value::Int(0)],
                                None,
                            );
                        }
                    }
                }
            } else {
                let _ = recover_stale_locked_telos_ring(runner);
                let _ = tick_telos_dojo_ambient(runner, time_secs);
            }
        }
        return;
    }
    if !module.eq_ignore_ascii_case("301nar") || in_dialog {
        return;
    }
    let Some(korr_id) = find_creature_by_tag(runner, TAG_KORR) else {
        return;
    };
    // Only queue a new gentle stroll when Korr's action queue is idle (~every 9s cycle).
    if !runner.queue_mut(korr_id).nodes.is_empty() {
        return;
    }
    let idx = ((time_secs / 9.0) as usize) % KORR_PATROL.len();
    let dst = KORR_PATROL[idx];
    let cur = runner
        .creature_of(korr_id)
        .map(|c| c.data.object.position())
        .unwrap_or(dst);
    let dx = dst[0] - cur[0];
    let dy = dst[1] - cur[1];
    if dx * dx + dy * dy < 1.2 {
        return;
    }
    let yaw_deg = dy.atan2(dx).to_degrees();
    if let crate::script::Answer::Push(vals) = runner.engine_call(
        "Location",
        &[
            Value::Float(dst[0]),
            Value::Float(dst[1]),
            Value::Float(dst[2]),
            Value::Float(yaw_deg),
        ],
        korr_id,
    ) && let Some(loc_val) = vals.into_iter().next()
    {
        let _ = runner.action_call(
            korr_id,
            "ActionMoveToLocation",
            &[loc_val, Value::Int(0)], // walk (stroll), never sprint!
            None,
        );
    }
}

// --- Spawning & registration across all 5 Phase A modules -------------------------------------------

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
    // KOTOR II placeable orientation vector is local +Y rotated by `bearing` = `(-sin b, cos b, 0)`.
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
        // Placeable script slot 12 = OnUsed (`tsl_world::placeable::SCRIPTS[12]`)
        p.scripts[12] = on_used_script.as_bytes().to_vec();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    let skip_collision = tag.eq_ignore_ascii_case("pr_tel_ring_rm")
        || tag.eq_ignore_ascii_case("pr_tel_ring_en")
        || tag.eq_ignore_ascii_case("pr_tel_ring_ex")
        || tag.eq_ignore_ascii_case("pr_dojo_bcase")
        || tag.starts_with("pr_bz_arch_");
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        if skip_collision {
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
        } else {
            let resman = &runner.server.resman;
            let read_file = |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
            area.place_placeable(p, &runner.server.rules, &read_file);
        }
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
    st.mark_up = 100;
    st.mark_down = 25;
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
            item.flags |= tsl_world::item::flags::IDENTIFIED | 0x4; // bit 2 = Infinite stock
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
    c.stats.race = 6; // Humanoid
    c.stats.gender = if matches!(appearance, APP_TWILEK_FEMALE_VEXXA | APP_SERA_VANE) { 1 } else { 0 };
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
    // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]; CON 10 keeps exact tuned max HP.
    c.stats.abilities = [strength, 14, 12, 12, 10, 12];
    let str_mod = (((strength as i16) - 10) / 2) as i8;
    c.stats.rules.ability_modifiers = [str_mod, 2, 0, 1, 1, 1];
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 0; // Soldier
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

/// Builds the canonical unlocked, bidirectional Citadel Station blast door (`DOR_TEL14`,
/// `genericdoors.2da` row `117`) embedded flush in `207tel`'s Swoop Lounge north wall at
/// `TEL_RING_DOOR_POS = [28.80, -19.50, 10.20]`.
pub fn make_telos_ring_door(id: ObjectId) -> tsl_world::Door {
    let mut d = tsl_world::Door::new(id);
    d.object.tag = TAG_TEL_RING_DOOR.to_vec();
    d.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Telos Dueling Ring".to_vec())],
        fetched: false,
    };
    d.appearance = 0;
    d.generic_type = TEL_RING_DOOR_GENERIC_TYPE;
    d.visible_model = 1;
    d.bearing = 0.0f32.to_bits();
    d.object.set_position(TEL_RING_DOOR_POS.map(f32::to_bits), false);
    d.set_orientation([1.0, 0.0, 0.0, 0.0]);
    d.faction = FACTION_STANDARD_NEUTRAL;
    d.object.plot = 1;
    d.object.max_hp = 500;
    d.object.current_hp = 500;
    d.locked = 0;
    d.lockable = 0;
    d.is_static = 0;
    d.open_state = 0;
    d.current_open_state = 0;
    for slot in &mut d.scripts {
        slot.clear();
    }
    d
}

/// Injects the flush bidirectional `DOR_TEL14` door into `207tel`'s parsed `.git` (before
/// `SimArea::place` & `Scene::build`) and strips any legacy static `pr_tel_ring_en` /
/// `pr_tel_ring_ex` teleport placeables loaded from pre-overhaul saves (`000020 - Game19`)
/// so both `Play::world` and `Scene` start with the real animated door and zero ghost placeables.
pub fn ensure_telos_ring_door_in_git(git: &mut tsl_world::git::Git, ids: &mut tsl_world::ObjectIds) {
    let mut removed = Vec::new();
    git.placeables.retain(|p| {
        let legacy = p.object.tag.eq_ignore_ascii_case(TAG_TEL_RING_ENTRY)
            || p.object.tag.eq_ignore_ascii_case(TAG_TEL_RING_EXIT);
        if legacy {
            removed.push(p.object.id);
        }
        !legacy
    });
    if !removed.is_empty() {
        git.constructed.retain(|c| !removed.contains(&c.id));
    }
    if !git
        .doors
        .iter()
        .any(|d| d.object.tag.eq_ignore_ascii_case(TAG_TEL_RING_DOOR))
    {
        let id = ids.allocate(false);
        git.doors.push(make_telos_ring_door(id));
        git.constructed.push(tsl_world::git::Constructed {
            id,
            kind: tsl_world::git::Kind::Door,
            kept: true,
        });
    }
}

fn find_door_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    for &oid in &area.list {
        if let Some(Thing::Door(d)) = area.get(oid)
            && d.object.tag.eq_ignore_ascii_case(tag)
        {
            return Some(oid.0);
        }
    }
    None
}

/// Normalizes `pr_tel_ring_dr`'s open-state `.dwk` walkmeshes (slots 1 & 2) in-memory:
/// retail `DOR_TEL141.dwk` / `DOR_TEL142.dwk` carry an export origin offset `(-1.74, 0, 1.42)`
/// which shifts `UseMesh::use_position` sideways into the west jamb wall and forces KOTOR II's
/// `door_use_point` fallback onto the Cantina-only side when closing from inside the Ring.
/// Baking `mesh.position` into its vertices and mirroring slot 0's symmetrical front/back use
/// positions (`(0, -1.04, 0)` & `(0, +1.038, 0)`) preserves exact collision while making open
/// AND close 100% symmetrical from BOTH sides of the doorway!
pub fn normalize_telos_ring_door_walkmeshes<W>(area: &mut crate::area::Area<W>) {
    let Some(oid) = area.list.iter().copied().find(|&id| {
        matches!(area.objects.get(&id), Some(Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(TAG_TEL_RING_DOOR))
    }) else {
        return;
    };
    let Some(crate::area::ObjectWalkmesh::Door(meshes)) = area.walkmeshes.get_mut(&oid) else {
        return;
    };
    let closed_uses = meshes[0]
        .as_ref()
        .map(|m| m.use_positions)
        .unwrap_or([[0.0, -1.04, 0.0], [0.0, 1.038, 0.0]]);
    for slot in [1usize, 2usize] {
        let Some(m) = meshes[slot].as_mut() else {
            continue;
        };
        let off = m.position;
        if off[0].abs() > 1e-4 || off[1].abs() > 1e-4 || off[2].abs() > 1e-4 {
            for v in &mut m.vertices {
                v[0] += off[0];
                v[1] += off[1];
                v[2] += off[2];
            }
            for (fi, tri) in m.faces.iter().enumerate() {
                if let (Some(&v0), Some(&n), Some(dist)) = (
                    m.vertices.get(tri[0] as usize),
                    m.normals.get(fi),
                    m.distances.get_mut(fi),
                ) {
                    *dist = -(n[0] * v0[0] + n[1] * v0[1] + n[2] * v0[2]);
                }
            }
            m.position = [0.0, 0.0, 0.0];
        }
        m.use_positions = closed_uses;
    }
}

fn spawn_telos_ring_door(runner: &mut Runner) -> u32 {
    if let Some(existing) = find_door_by_tag(runner, TAG_TEL_RING_DOOR) {
        if let Some(area) = runner.server.area.as_mut() {
            normalize_telos_ring_door_walkmeshes(area);
        }
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let door = make_telos_ring_door(id);
    runner.server.module.tags.add(&door.object.tag, id.0);
    runner.server.made.push((tsl_nwscript::commands::kind::DOOR, id.0));
    runner.server.ai.add(id.0, 0);
    if let Some(area) = runner.server.area.as_mut() {
        let mut mini = tsl_world::git::Git {
            doors: vec![door],
            ..Default::default()
        };
        let resman = &runner.server.resman;
        let read_file = |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        let _ = area.place(&mut mini, &runner.server.rules, &read_file);
        normalize_telos_ring_door_walkmeshes(area);
    }
    id.0
}

/// Synchronizes `pr_dojo_bcase` (`bearing = 0.0` flush along `Y = -19.30`, stripped of carrier
/// collision) to slide cleanly aside to [`TEL_DOJO_BOOKCASE_OPEN_POS`] when open or return flush
/// to [`TEL_DOJO_BOOKCASE_POS`] when closed.
fn sync_telos_dojo_bookcase_pose(runner: &mut Runner, open: bool) {
    let Some(bid) = find_placeable_by_tag(runner, TAG_DOJO_BOOKCASE) else {
        return;
    };
    let dst = if open {
        TEL_DOJO_BOOKCASE_OPEN_POS
    } else {
        TEL_DOJO_BOOKCASE_POS
    };
    if let Some(area) = runner.server.area.as_mut() {
        let mut needs_move = false;
        if let Some(Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(bid)) {
            p.object.set_orientation([0.0f32, 1.0, 0.0].map(f32::to_bits));
            p.bearing = 0.0f32.to_bits();
            p.set_orientation([1.0, 0.0, 0.0, 0.0]);
            let cur = p.object.position();
            needs_move = (cur[0] - dst[0]).hypot(cur[1] - dst[1]) > 0.01;
        }
        if needs_move {
            area.set_position(ObjectId(bid), dst.map(f32::to_bits), true);
        }
        area.remove_static_box(ObjectId(bid));
        area.walkmeshes.remove(&ObjectId(bid));
    }
}

fn set_telos_ring_door_locked(runner: &mut Runner, locked: bool, set_open: Option<bool>) {
    let Some(did) = find_door_by_tag(runner, TAG_TEL_RING_DOOR) else {
        return;
    };
    let oid = ObjectId(did);
    if let Some(area) = runner.server.area.as_mut() {
        if let Some(Thing::Door(d)) = area.objects.get_mut(&oid) {
            d.locked = u32::from(locked);
            d.is_static = 0;
        }
        match set_open {
            Some(true) => {
                let _ = area.open_door(oid, Some(TEL_CANTINA_RETURN));
                area.commit_door(oid);
            }
            Some(false) => {
                let _ = area.close_door(oid);
                area.commit_door(oid);
            }
            None => {}
        }
    }
    if let Some(open) = set_open {
        sync_telos_dojo_bookcase_pose(runner, open);
    }
}

/// Returns `true` when `pos` lies strictly inside Chamber 2's walkable `~10 m` UFC East Octagon
/// centered at `TEL_OCTAGON_CENTER` (`[39.20, -13.50, 10.20]`, `apothem = 4.65 m` -> `X in [34.55..43.85]`,
/// `Y in [-18.15..-8.85]`).
pub fn is_inside_telos_east_octagon(pos: [f32; 3]) -> bool {
    let dx = (pos[0] - TEL_OCTAGON_CENTER[0]).abs();
    let dy = (pos[1] - TEL_OCTAGON_CENTER[1]).abs();
    dx <= TEL_RING_WALK_APOTHEM
        && dy <= TEL_RING_WALK_APOTHEM
        && (dx + dy) * FRAC_1_SQRT_2 <= TEL_RING_WALK_APOTHEM
}

/// Returns `true` when `pos` lies strictly inside Chamber 1's Separate Underground Lobby / Workout
/// Gym (`X in [24.0..33.6], Y in [-18.8..-11.2]`, Entry #112).
pub fn is_inside_telos_dojo_lobby(pos: [f32; 3]) -> bool {
    pos[0] >= TEL_DOJO_LOBBY_X_MIN
        && pos[0] <= TEL_DOJO_LOBBY_X_MAX
        && pos[1] >= TEL_DOJO_LOBBY_Y_MIN
        && pos[1] <= TEL_DOJO_LOBBY_Y_MAX
}

/// Returns `true` when `pos` lies inside the connected `207tel` 2-Chamber Underground Fight Dojo:
/// - South vestibule doorway corridor (`X in [27.45..30.15], Y in [-20.26..-18.80]`)
/// - Chamber 1 Lobby / Workout Gym (`X in [24.0..33.6], Y in [-18.8..-11.2]`)
/// - East Connecting Archway (`X in [33.60..34.55], Y in [-15.10..-11.90]`)
/// - Chamber 2 `~10 m` East Octagon (`[39.20, -13.50]`, `apothem = 4.65 m`)
pub fn is_inside_telos_ring_octagon(pos: [f32; 3]) -> bool {
    if is_inside_telos_east_octagon(pos) || is_inside_telos_dojo_lobby(pos) {
        return true;
    }
    let in_south_corridor = (pos[0] - TEL_RING_CENTER[0]).abs() <= TEL_RING_CORRIDOR_HALF_W
        && pos[1] <= TEL_DOJO_LOBBY_Y_MIN
        && pos[1] >= TEL_RING_SEAM_Y - 0.02;
    let oct_west_x = TEL_OCTAGON_CENTER[0] - TEL_RING_WALK_APOTHEM;
    let in_east_archway = pos[0] >= TEL_DOJO_ARCH_X
        && pos[0] <= oct_west_x
        && pos[1] >= TEL_DOJO_ARCH_Y_MIN
        && pos[1] <= TEL_DOJO_ARCH_Y_MAX;
    in_south_corridor || in_east_archway
}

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
        min[2] -= 0.05;
        max[2] += 0.05;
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

fn clip_poly_x_halfspace(poly: &[[f32; 3]], plane_x: f32, keep_le: bool) -> Vec<[f32; 3]> {
    if poly.is_empty() {
        return Vec::new();
    }
    let inside = |p: [f32; 3]| if keep_le { p[0] <= plane_x + 1e-5 } else { p[0] >= plane_x - 1e-5 };
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let ia = inside(a);
        let ib = inside(b);
        if ia {
            out.push(a);
        }
        if ia != ib {
            let denom = b[0] - a[0];
            if denom.abs() > 1e-7 {
                let t = ((plane_x - a[0]) / denom).clamp(0.0, 1.0);
                out.push([
                    plane_x,
                    a[1] + t * (b[1] - a[1]),
                    a[2] + t * (b[2] - a[2]),
                ]);
            }
        }
    }
    out
}

/// Splits `207tel_1.wok`'s north Swoop Lounge perimeter edge along `X in [x_l, x_r]` to create
/// a genuine cross-room transition edge (`transition = ring_room_idx`) AND clips the blocking
/// `Nonwalk` north wall triangles cleanly around `[x_l, x_r]` so walking and LOS pass straight
/// through the open `DOR_TEL14` blast door. Returns the exact seam vertices `(p_l, p_r)`.
fn split_207tel_north_doorway(
    room0: &mut tsl_formats::bwm::Walkmesh,
    x_l: f32,
    x_r: f32,
    ring_room_idx: i32,
) -> Option<([f32; 3], [f32; 3])> {
    let e_idx = room0.edges.iter().position(|pe| {
        let fi = (pe.edge / 3) as usize;
        let side = (pe.edge % 3) as usize;
        let Some(&tri) = room0.faces.get(fi) else { return false };
        let va = room0.vertices[tri[side] as usize];
        let vb = room0.vertices[tri[(side + 1) % 3] as usize];
        va[1] >= -20.45
            && va[1] <= -20.10
            && vb[1] >= -20.45
            && vb[1] <= -20.10
            && va[0].min(vb[0]) < x_l - 0.10
            && va[0].max(vb[0]) > x_r + 0.10
    })?;

    let orig_edge = room0.edges[e_idx].edge;
    let face_idx = (orig_edge / 3) as usize;
    let side = (orig_edge % 3) as usize;
    let s_prev = (side + 2) % 3;
    let s_next = (side + 1) % 3;
    let tri = room0.faces[face_idx];
    let v_opp = tri[s_prev];
    let v_a = tri[side];
    let v_b = tri[s_next];
    let pa = room0.vertices[v_a as usize];
    let pb = room0.vertices[v_b as usize];

    let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        [
            a[0] + t * (b[0] - a[0]),
            a[1] + t * (b[1] - a[1]),
            a[2] + t * (b[2] - a[2]),
        ]
    };
    let (p_first, p_second, p_l, p_r) = if pa[0] > pb[0] {
        let t_r = (x_r - pa[0]) / (pb[0] - pa[0]);
        let t_l = (x_l - pa[0]) / (pb[0] - pa[0]);
        let pr = lerp3(pa, pb, t_r);
        let pl = lerp3(pa, pb, t_l);
        (pr, pl, pl, pr)
    } else {
        let t_l = (x_l - pa[0]) / (pb[0] - pa[0]);
        let t_r = (x_r - pa[0]) / (pb[0] - pa[0]);
        let pl = lerp3(pa, pb, t_l);
        let pr = lerp3(pa, pb, t_r);
        (pl, pr, pl, pr)
    };

    let idx_first = room0.vertices.len() as u32;
    room0.vertices.push(p_first);
    let idx_second = room0.vertices.len() as u32;
    room0.vertices.push(p_second);

    let old_walkable = room0.adjacency.len();
    let f_mid = old_walkable;
    let f_tail = old_walkable + 1;
    let old_adj = room0.adjacency[face_idx];
    let adj_prev = old_adj[s_prev];
    let adj_next = old_adj[s_next];
    let mat = room0.materials[face_idx];
    let nrm = room0.normals[face_idx];
    let dist = room0.distances[face_idx];

    // Replace `face_idx` with `[v_opp, v_a, idx_first]` and insert `f_mid` & `f_tail` right at
    // the end of the walkable face range (`old_walkable`), keeping all other walkable indices intact!
    room0.faces[face_idx] = [v_opp, v_a, idx_first];
    room0.faces.insert(f_mid, [v_opp, idx_first, idx_second]);
    room0.faces.insert(f_tail, [v_opp, idx_second, v_b]);
    room0.materials.insert(f_mid, mat);
    room0.materials.insert(f_tail, mat);
    room0.normals.insert(f_mid, nrm);
    room0.normals.insert(f_tail, nrm);
    room0.distances.insert(f_mid, dist);
    room0.distances.insert(f_tail, dist);

    room0.adjacency[face_idx] = [adj_prev, -1, (f_mid * 3) as i32];
    room0.adjacency.push([(face_idx * 3 + 2) as i32, -1, (f_tail * 3) as i32]);
    room0.adjacency.push([(f_mid * 3 + 2) as i32, -1, adj_next]);

    if adj_prev >= 0 {
        let nf = (adj_prev / 3) as usize;
        let ns = (adj_prev % 3) as usize;
        if let Some(row) = room0.adjacency.get_mut(nf) {
            row[ns] = (face_idx * 3) as i32;
        }
    }
    if adj_next >= 0 {
        let nf = (adj_next / 3) as usize;
        let ns = (adj_next % 3) as usize;
        if let Some(row) = room0.adjacency.get_mut(nf) {
            row[ns] = (f_tail * 3 + 2) as i32;
        }
    }
    // Remap any other perimeter edges referencing the non-split sides of `face_idx`.
    let old_prev_edge = (face_idx * 3 + s_prev) as u32;
    let old_next_edge = (face_idx * 3 + s_next) as u32;
    for (idx, pe) in room0.edges.iter_mut().enumerate() {
        if idx == e_idx {
            continue;
        }
        if pe.edge == old_prev_edge {
            pe.edge = (face_idx * 3) as u32;
        } else if pe.edge == old_next_edge {
            pe.edge = (f_tail * 3 + 2) as u32;
        }
    }
    // Splice the 3 new perimeter edges in place of `e_idx`, linking the center edge to `ring_room_idx`.
    room0.edges.splice(
        e_idx..=e_idx,
        [
            tsl_formats::bwm::PerimeterEdge {
                edge: (face_idx * 3 + 1) as u32,
                transition: -1,
            },
            tsl_formats::bwm::PerimeterEdge {
                edge: (f_mid * 3 + 1) as u32,
                transition: ring_room_idx,
            },
            tsl_formats::bwm::PerimeterEdge {
                edge: (f_tail * 3 + 1) as u32,
                transition: -1,
            },
        ],
    );
    for p in &mut room0.perimeters {
        if *p > e_idx as u32 {
            *p += 2;
        }
    }

    // Clip all non-walkable vertical north-wall faces spanning `[x_l, x_r]` along `Y ~ -20.255`
    // into left (`<= x_l`) and right (`>= x_r`) halves so the open doorway is 100% passable!
    let new_walkable = room0.adjacency.len();
    let mut kept_faces = room0.faces[..new_walkable].to_vec();
    let mut kept_mats = room0.materials[..new_walkable].to_vec();
    let mut kept_nrms = room0.normals[..new_walkable].to_vec();
    let mut kept_dists = room0.distances[..new_walkable].to_vec();
    for fi in new_walkable..room0.faces.len() {
        let f = room0.faces[fi];
        let pts = [
            room0.vertices[f[0] as usize],
            room0.vertices[f[1] as usize],
            room0.vertices[f[2] as usize],
        ];
        let on_north_wall = pts.iter().all(|p| p[1] >= -20.45 && p[1] <= -20.10)
            && pts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min) < x_r - 0.05
            && pts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max) > x_l + 0.05;
        if !on_north_wall {
            kept_faces.push(f);
            kept_mats.push(room0.materials[fi]);
            kept_nrms.push(room0.normals[fi]);
            kept_dists.push(room0.distances[fi]);
            continue;
        }
        for (plane_x, keep_le) in [(x_l, true), (x_r, false)] {
            let clipped = clip_poly_x_halfspace(&pts, plane_x, keep_le);
            if clipped.len() >= 3 {
                let base_v = room0.vertices.len() as u32;
                room0.vertices.extend_from_slice(&clipped);
                for k in 1..(clipped.len() - 1) {
                    kept_faces.push([base_v, base_v + k as u32, base_v + (k + 1) as u32]);
                    kept_mats.push(room0.materials[fi]);
                    kept_nrms.push(room0.normals[fi]);
                    kept_dists.push(room0.distances[fi]);
                }
            }
        }
    }
    room0.faces = kept_faces;
    room0.materials = kept_mats;
    room0.normals = kept_nrms;
    room0.distances = kept_dists;

    let mut all_indices: Vec<usize> = (0..room0.faces.len()).collect();
    let mut aabbs = Vec::with_capacity(room0.faces.len() * 2);
    room0.aabb_root = build_3d_aabb_tree(&room0.faces, &room0.vertices, &mut all_indices, &mut aabbs) as u32;
    room0.aabbs = aabbs;
    Some((p_l, p_r))
}

/// Appends the `207tel` 2-Chamber Underground Fight Dojo walkable floor room (`pr_tel_ring_room`,
/// Entry #112 / Entry #125 1:1 geometry):
/// - `2.70 m`-wide South vestibule corridor (`X in [27.45..30.15]`, stitched directly into
///   `207tel_1.wok` north Swoop Lounge edge via cross-room perimeter transitions `0 <-> ring_idx`)
/// - Chamber 1 Separate Underground Lobby / Workout Gym (`X in [24.0..33.6], Y in [-18.8..-11.2]`)
/// - East Connecting Archway (`X in [33.60..34.55], Y in [-15.10..-11.90]`)
/// - Chamber 2 `~10.0 m` UFC-Sized East Octagon centered at `[39.20, -13.50, 10.20]`
///   (`walk apothem = 4.65 m`, `X in [34.55..43.85], Y in [-18.15..-8.85]`)
///
/// All 22 walkable `Metal` triangles are strictly CCW with zero T-junctions, exact conforming
/// half-edge adjacency, a single head-to-tail chained 20-edge CCW perimeter loop (Entry #112
/// `perimeter_crossings` invariant), and inward-facing vertical `Nonwalk` walls on every solid edge.
pub fn append_telos_ring_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case("pr_tel_ring_room"))
    {
        return;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    // Prefer KOTOR II `surfacemat.2da` row 10 (`Metal`) for steel dojo/cage flooring.
    let walk_mat = if (walkable_mask & (1 << 10)) != 0 {
        10u32
    } else if (walkable_mask & (1 << 3)) != 0 {
        3u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        10u32
    };
    // Prefer KOTOR II `surfacemat.2da` row 7 (`Nonwalk`) for vertical walls & cage boundary.
    let nonwalk_mat = if (walkable_mask & (1 << 7)) == 0 {
        7u32
    } else {
        (!walkable_mask).trailing_zeros()
    };

    let z = TEL_RING_Z;
    let x_l = TEL_RING_CENTER[0] - TEL_RING_CORRIDOR_HALF_W;
    let x_r = TEL_RING_CENTER[0] + TEL_RING_CORRIDOR_HALF_W;
    let ring_idx = walkmesh.rooms.len() as i32;

    // Stitch directly into `207tel_1.wok` (room 0) whenever present!
    let (seam_l, seam_r, south_transition) = if let Some(room0) = walkmesh
        .rooms
        .first_mut()
        .and_then(|r| r.walkmesh.as_mut())
        && let Some((pl, pr)) = split_207tel_north_doorway(room0, x_l, x_r, ring_idx)
    {
        (pl, pr, 0i32)
    } else {
        ([x_l, TEL_RING_SEAM_Y, z], [x_r, TEL_RING_SEAM_Y, z], -1i32)
    };

    let [ox, oy, _] = TEL_OCTAGON_CENTER;
    let cos_half = FRAC_PI_8.cos();
    let r_in = TEL_RING_WALK_APOTHEM / cos_half;
    let oct_west_x = ox - TEL_RING_WALK_APOTHEM; // 34.55

    let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(64);
    let mut push_v = |p: [f32; 3]| -> u32 {
        let idx = vertices.len() as u32;
        vertices.push(p);
        idx
    };

    // Chamber 1 Lobby/Gym interior star center + 8 CCW perimeter vertices
    let v_lc = push_v(TEL_DOJO_LOBBY_CENTER);
    let v_sw = push_v([TEL_DOJO_LOBBY_X_MIN, TEL_DOJO_LOBBY_Y_MIN, z]);
    let v_al = push_v([x_l, TEL_DOJO_LOBBY_Y_MIN, z]);
    let v_ar = push_v([x_r, TEL_DOJO_LOBBY_Y_MIN, z]);
    let v_se = push_v([TEL_DOJO_LOBBY_X_MAX, TEL_DOJO_LOBBY_Y_MIN, z]);
    let v_eb = push_v([TEL_DOJO_ARCH_X, TEL_DOJO_ARCH_Y_MIN, z]);
    let v_et = push_v([TEL_DOJO_ARCH_X, TEL_DOJO_ARCH_Y_MAX, z]);
    let v_ne = push_v([TEL_DOJO_LOBBY_X_MAX, TEL_DOJO_LOBBY_Y_MAX, z]);
    let v_nw = push_v([TEL_DOJO_LOBBY_X_MIN, TEL_DOJO_LOBBY_Y_MAX, z]);

    // South vestibule corridor Cantina seam endpoints (shared exact edge with room 0 `207tel_1`!)
    let v_bl = push_v(seam_l);
    let v_br = push_v(seam_r);

    // Chamber 2 East Octagon center + 8 CCW vertices (`22.5 deg + k*45 deg`) + West archway splits
    let v_oc = push_v(TEL_OCTAGON_CENTER);
    let mut oct_v = [0u32; 8];
    for (k, slot) in oct_v.iter_mut().enumerate() {
        let theta = (k as f32 + 0.5) * FRAC_PI_4;
        *slot = push_v([ox + r_in * theta.cos(), oy + r_in * theta.sin(), z]);
    }
    let v_o_at = push_v([oct_west_x, TEL_DOJO_ARCH_Y_MAX, z]);
    let v_o_ab = push_v([oct_west_x, TEL_DOJO_ARCH_Y_MIN, z]);

    // 22 conforming walkable `Metal` triangles (zero T-junctions, strictly CCW from +Z):
    //   8 Chamber 1 Lobby/Gym + 2 South Vestibule + 2 East Archway + 10 Chamber 2 East Octagon
    let mut faces: Vec<[u32; 3]> = vec![
        // Chamber 1 Lobby/Gym fan around `v_lc`
        [v_lc, v_sw, v_al],
        [v_lc, v_al, v_ar],
        [v_lc, v_ar, v_se],
        [v_lc, v_se, v_eb],
        [v_lc, v_eb, v_et],
        [v_lc, v_et, v_ne],
        [v_lc, v_ne, v_nw],
        [v_lc, v_nw, v_sw],
        // South Vestibule Corridor (`v_bl -> v_br` transitions to room 0 `207tel_1`)
        [v_al, v_bl, v_br],
        [v_al, v_br, v_ar],
        // East Archway Bridge (`X: 33.60 -> 34.55`, `Y: -15.10 -> -11.90`)
        [v_eb, v_o_ab, v_o_at],
        [v_eb, v_o_at, v_et],
        // Chamber 2 East Octagon fan around `v_oc` (West flat edge `oct_v[3] -> oct_v[4]` split at `v_o_at`/`v_o_ab`)
        [v_oc, oct_v[0], oct_v[1]],
        [v_oc, oct_v[1], oct_v[2]],
        [v_oc, oct_v[2], oct_v[3]],
        [v_oc, oct_v[3], v_o_at],
        [v_oc, v_o_at, v_o_ab],
        [v_oc, v_o_ab, oct_v[4]],
        [v_oc, oct_v[4], oct_v[5]],
        [v_oc, oct_v[5], oct_v[6]],
        [v_oc, oct_v[6], oct_v[7]],
        [v_oc, oct_v[7], oct_v[0]],
    ];
    let walkable_count = faces.len();
    let mut materials = vec![walk_mat; walkable_count];
    let mut normals = vec![[0.0, 0.0, 1.0]; walkable_count];
    let mut distances = vec![-z; walkable_count];

    // Exact conforming half-edge adjacency + head-to-tail chained single CCW perimeter loop!
    let mut edge_map: std::collections::HashMap<(u32, u32), usize> =
        std::collections::HashMap::with_capacity(walkable_count * 3);
    for (fi, f) in faces.iter().enumerate() {
        for s in 0..3 {
            edge_map.insert((f[s], f[(s + 1) % 3]), fi * 3 + s);
        }
    }
    let mut adjacency = vec![[-1i32; 3]; walkable_count];
    let mut boundary_by_start: std::collections::HashMap<u32, (u32, u32)> =
        std::collections::HashMap::with_capacity(24);
    for (fi, f) in faces.iter().enumerate() {
        for s in 0..3 {
            let u = f[s];
            let v = f[(s + 1) % 3];
            if let Some(&opp) = edge_map.get(&(v, u)) {
                adjacency[fi][s] = opp as i32;
            } else {
                boundary_by_start.insert(u, ((fi * 3 + s) as u32, v));
            }
        }
    }
    let mut edges: Vec<tsl_formats::bwm::PerimeterEdge> =
        Vec::with_capacity(boundary_by_start.len());
    let mut cur_v = v_sw;
    while let Some(&(edge_id, next_v)) = boundary_by_start.get(&cur_v) {
        let transition = if cur_v == v_bl && next_v == v_br {
            south_transition
        } else {
            -1
        };
        edges.push(tsl_formats::bwm::PerimeterEdge {
            edge: edge_id,
            transition,
        });
        cur_v = next_v;
        if cur_v == v_sw || edges.len() >= boundary_by_start.len() {
            break;
        }
    }
    debug_assert_eq!(edges.len(), boundary_by_start.len());
    let perimeters = vec![edges.len() as u32];

    let push_nonwalk = |faces: &mut Vec<[u32; 3]>,
                        materials: &mut Vec<u32>,
                        normals: &mut Vec<[f32; 3]>,
                        distances: &mut Vec<f32>,
                        verts: &[[f32; 3]],
                        tri: [u32; 3]| {
        let a = verts[tri[0] as usize];
        let b = verts[tri[1] as usize];
        let c = verts[tri[2] as usize];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cr = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt().max(1e-6);
        let n = [cr[0] / len, cr[1] / len, cr[2] / len];
        let d = -(n[0] * a[0] + n[1] * a[1] + n[2] * a[2]);
        faces.push(tri);
        materials.push(nonwalk_mat);
        normals.push(n);
        distances.push(d);
    };

    // Extrude inward-facing vertical `Nonwalk` walls (`Z = z .. z + 3.60`) on EVERY solid boundary
    // edge of the 2-chamber perimeter (leaving ONLY the South Cantina doorway seam open!).
    let wall_top = z + 3.60;
    let base_vert_count = vertices.len();
    let mut top_of: Vec<Option<u32>> = vec![None; base_vert_count];
    for pe in &edges {
        if pe.transition >= 0 {
            continue;
        }
        let fi = (pe.edge / 3) as usize;
        let s = (pe.edge % 3) as usize;
        let u = faces[fi][s];
        let v = faces[fi][(s + 1) % 3];
        let u_top = *top_of[u as usize].get_or_insert_with(|| {
            let p = vertices[u as usize];
            let idx = vertices.len() as u32;
            vertices.push([p[0], p[1], wall_top]);
            idx
        });
        let v_top = *top_of[v as usize].get_or_insert_with(|| {
            let p = vertices[v as usize];
            let idx = vertices.len() as u32;
            vertices.push([p[0], p[1], wall_top]);
            idx
        });
        push_nonwalk(
            &mut faces,
            &mut materials,
            &mut normals,
            &mut distances,
            &vertices,
            [u, u_top, v_top],
        );
        push_nonwalk(
            &mut faces,
            &mut materials,
            &mut normals,
            &mut distances,
            &vertices,
            [u, v_top, v],
        );
    }

    let mut indices: Vec<usize> = (0..faces.len()).collect();
    let mut aabbs = Vec::with_capacity(faces.len() * 2);
    let aabb_root = build_3d_aabb_tree(&faces, &vertices, &mut indices, &mut aabbs) as u32;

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
        model: tsl_formats::ResRef::new("pr_tel_ring_room"),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

fn ensure_telos_ring_walkmesh(runner: &mut Runner) {
    if let Some(area) = runner.server.area.as_mut() {
        append_telos_ring_walkmesh(&mut area.walkmesh);
    }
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

const TEL_RING_COMPANION_CANTINA_SPOTS: [[f32; 3]; 3] = [
    [29.4, -22.3, TEL_RING_Z],
    [28.5, -23.2, TEL_RING_Z],
    [29.4, -23.5, TEL_RING_Z],
];

/// Steps the Exile through the North Swoop Lounge doorway into the adjoining Telos Dueling Ring
/// Hall (unlocking/opening the blast door and leaving companions safely in the Cantina Lounge).
pub fn walk_into_telos_dueling_ring(runner: &mut Runner) {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        return;
    }
    ensure_telos_ring_walkmesh(runner);
    set_telos_ring_door_locked(runner, false, Some(true));
    let companions: Vec<u32> = runner.server.party.creatures.iter().skip(1).copied().collect();
    for cid in companions {
        runner.clear_all_actions(cid, false);
    }
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        teleport_creature(runner, exile, TEL_RING_ENTRY_LAND, FRAC_PI_2);
    }
    if is_unarmed_ring_bout(runner) {
        emit_ufc_announcer_cue(runner, AnnouncerCue::BoutOpening);
    }
}

/// Stages ONLY the Exile + the active Telos challenger onto the central octagonal fighting marks
/// inside the adjoining North Dueling Ring Hall (stowing weapons, parking any companions outside
/// in the Swoop Lounge, and sealing the blast door for the 1v1 cage bout), while returning the
/// other 3 ladder fighters to their ringside corners.
fn stage_telos_dueling_ring_bout(runner: &mut Runner, fighter_tag: &[u8], fallback_owner: u32) {
    ensure_telos_ring_walkmesh(runner);
    let Some(exile) = ensure_exile_controls_party(runner) else {
        return;
    };
    set_telos_relay_state(runner, 0, 0, true);
    stow_exile_weapons_for_unarmed_bout(runner);
    park_companions_outside_telos_ring(runner, exile);
    let fighter = find_creature_by_tag(runner, fighter_tag).unwrap_or(fallback_owner);
    if active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        let _ = spawn_telos_ring_door(runner);
        // Seal the cage blast door during the 1v1 bout (unlocked & opened automatically on yield/KO/abort!).
        set_telos_ring_door_locked(runner, true, Some(false));
        // Park non-active challengers cleanly at their ringside corners & ensure only the active
        // challenger can be hostile during the 1v1 bout.
        for (tag, pos, yaw) in [
            (TAG_TORV, TEL_RING_TORV_HOME, 0.40),
            (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.45),
            (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.40),
            (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.74),
        ] {
            if !tag.eq_ignore_ascii_case(fighter_tag)
                && let Some(other_id) = find_creature_by_tag(runner, tag)
            {
                if runner
                    .creature_of(other_id)
                    .is_some_and(|c| c.data.stats.faction == FACTION_HOSTILE_1)
                {
                    let _ = runner.engine_call(
                        "ChangeToStandardFaction",
                        &[Value::Object(other_id), Value::Int(FACTION_STANDARD_NEUTRAL as i32)],
                        other_id,
                    );
                    if let Some(Thing::Creature(c)) = runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(other_id)))
                    {
                        c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
                    }
                }
                teleport_creature(runner, other_id, pos, yaw);
            }
        }
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(fighter)))
        {
            let full = c.data.object.max_hp.max(1);
            c.data.object.current_hp = full;
            c.data.current_hit_points_read = full.min(i16::MAX as u32) as i16;
            c.data.object.plot = 0;
            c.data.object.min_one_hp = 0;
            c.data.commandable = 1;
        }
        teleport_creature(runner, exile, TEL_RING_PC, 0.0);
        teleport_creature(runner, fighter, TEL_RING_OPP, PI);
        if let Some(ann) = find_creature_by_tag(runner, TAG_TEL_ANN) {
            teleport_creature(runner, ann, TEL_RING_ANN, 0.65);
        }
    }
}

/// Returns the Exile from the adjoining North Dueling Ring Hall cleanly back into the `207tel`
/// Swoop Lounge beside the North doorway and your party, unlocking/opening the blast door,
/// unconditionally restoring any stowed weapons, and resetting fighters to ringside corners.
pub fn return_from_telos_dueling_ring(runner: &mut Runner) {
    if !active_module_lower(runner).eq_ignore_ascii_case("207tel") {
        return;
    }
    clear_telos_relay_bout_flags(runner);
    restore_all_stowed_party_weapons(runner);
    set_telos_ring_door_locked(runner, false, Some(true));
    if let Some(exile) = crate::disturbances::exile_pc(runner) {
        teleport_creature(runner, exile, TEL_CANTINA_RETURN, -FRAC_PI_2);
    }
    let spots: [(&[u8], [f32; 3], f32); 5] = [
        (TAG_TEL_ANN, TEL_RING_ANN, 0.65),
        (TAG_TORV, TEL_RING_TORV_HOME, 0.40),
        (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.45),
        (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.40),
        (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.74),
    ];
    for (tag, pos, yaw) in spots {
        if let Some(id) = find_creature_by_tag(runner, tag) {
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(id)))
            {
                c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
                c.data.object.current_hp = c.data.object.max_hp.max(1);
            }
            teleport_creature(runner, id, pos, yaw);
        }
    }
}

/// Upgrades an already-saved idle (non-hostile) Unarmed Circuit fighter up to the escalated
/// `#409` prize-fighter toughness floor (`max_hp`, `current_hp`, `level`, `STR`, `natural_ac`)
/// without disturbing an active in-progress bout.
fn upgrade_idle_fighter_stats(
    runner: &mut Runner,
    tag: &[u8],
    min_hp: u32,
    min_level: u8,
    min_str: u8,
    min_ac: u8,
) {
    let Some(cid) = find_creature_by_tag(runner, tag) else {
        return;
    };
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
    {
        if c.data.stats.faction == FACTION_HOSTILE_1 {
            return;
        }
        let was_full = c.data.object.current_hp >= c.data.object.max_hp;
        if c.data.object.max_hp < min_hp {
            c.data.object.max_hp = min_hp;
            if was_full || c.data.object.current_hp > 0 {
                c.data.object.current_hp = min_hp;
                c.data.current_hit_points_read = min_hp as i16;
            }
        }
        if c.data.stats.natural_ac < min_ac {
            c.data.stats.natural_ac = min_ac;
        }
        if c.data.stats.rules.classes[0].level < min_level {
            c.data.stats.rules.classes[0].level = min_level;
        }
        if c.data.stats.abilities[0] < min_str {
            c.data.stats.abilities[0] = min_str;
            c.data.stats.rules.ability_modifiers[0] = (((min_str as i16) - 10) / 2) as i8;
        }
    }
}

/// Relocates any legacy `[62, -24]`, old `[28.5, -10.2]` square-ring, or `[28.5, -2.5]`
/// off-map Octagon Dueling Ring objects saved in older `207tel` saves cleanly into the connected
/// flush-doorway Octagon Cage (`TEL_RING_CENTER = [28.80, -12.40, 10.20]`), purges legacy
/// static teleport placeables (`pr_tel_ring_en` / `pr_tel_ring_ex`), ensures the single real
/// bidirectional `DOR_TEL14` blast door (`pr_tel_ring_dr`), and upgrades idle fighters to `#409`
/// toughness!
fn migrate_legacy_207tel_ring_objects(runner: &mut Runner) {
    // 1. Purge legacy static teleport placeables (`pr_tel_ring_en` & `pr_tel_ring_ex` / `pr_ring_door`)
    //    so zero protruding/ghost placeables ever linger in migrated saves (e.g. `000020 - Game19`).
    let had_legacy_door_plcs = find_placeable_by_tag(runner, TAG_TEL_RING_ENTRY).is_some()
        || find_placeable_by_tag(runner, TAG_TEL_RING_EXIT).is_some();
    purge_legacy_area_objects(
        runner,
        &[TAG_TEL_RING_ENTRY, TAG_TEL_RING_EXIT, TPL_RING_DOOR.as_bytes()],
    );

    // 2. Relocate `pr_tel_ring_rm` to the current connected `TEL_RING_CENTER` and strip any
    //    save-loaded carrier `StaticBox` / `.pwk` collision unconditionally.
    let mut old_ring_migrated = had_legacy_door_plcs;
    if let Some(pid) = find_placeable_by_tag(runner, b"pr_tel_ring_rm")
        && let Some(area) = runner.server.area.as_mut()
    {
        if let Some(Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(pid)) {
            let cur = p.object.position();
            let dist_sq = (cur[0] - TEL_RING_CENTER[0]).powi(2) + (cur[1] - TEL_RING_CENTER[1]).powi(2);
            // Always repair `template` to `pr_tel_ring_room` even when already positioned at
            // `TEL_RING_CENTER`, so saves with carrier `plc_crate` templates mount the ring GLB.
            p.template = resref16(TPL_TEL_RING_ROOM);
            if dist_sq > 0.25 {
                p.object.set_orientation([0.0f32, 1.0, 0.0].map(f32::to_bits));
                p.bearing = 0.0f32.to_bits();
                p.set_orientation([1.0, 0.0, 0.0, 0.0]);
                area.set_position(ObjectId(pid), TEL_RING_CENTER.map(f32::to_bits), true);
                old_ring_migrated = true;
            }
        }
        area.remove_static_box(ObjectId(pid));
        area.walkmeshes.remove(&ObjectId(pid));
    }

    // 3. Ensure the single real bidirectional `DOR_TEL14` door exists flush in the north wall and
    //    self-heal any stale-locked ring door (unlock + open + restore weapons) when no active
    //    1v1 cage bout is currently underway, then repair `pr_dojo_bcase` bearing (`0.0`) & slide
    //    position to match the door's open/closed state cleanly!
    let door_id = spawn_telos_ring_door(runner);
    if !is_unarmed_ring_bout(runner) {
        let _ = recover_stale_locked_telos_ring(runner);
        if let Some(area) = runner.server.area.as_mut()
            && let Some(Thing::Door(d)) = area.objects.get_mut(&ObjectId(door_id))
        {
            d.locked = 0;
            d.is_static = 0;
            d.generic_type = TEL_RING_DOOR_GENERIC_TYPE;
            d.visible_model = 1;
        }
    }
    let door_open = runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.get(ObjectId(door_id)))
        .is_some_and(|t| matches!(t, Thing::Door(d) if d.open_state != crate::door::CLOSED));
    sync_telos_dojo_bookcase_pose(runner, door_open);

    // 4. Relocate any legacy ring NPCs cleanly to their new Octagon Cage perimeter spots (while
    //    leaving any active hostile fighter already inside the new octagon undisturbed).
    for (tag, home, yaw) in [
        (TAG_TEL_ANN, TEL_RING_ANN, 0.65),
        (TAG_TORV, TEL_RING_TORV_HOME, 0.40),
        (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 2.45),
        (TAG_TEL_TALA, TEL_RING_TALA_HOME, -2.40),
        (TAG_TEL_KORR, TEL_RING_KORR_HOME, -0.74),
    ] {
        if let Some(cid) = find_creature_by_tag(runner, tag) {
            let (cur, is_hostile) = runner
                .creature_of(cid)
                .map(|c| (c.data.object.position(), c.data.stats.faction == FACTION_HOSTILE_1))
                .unwrap_or((home, false));
            let dist_sq = (cur[0] - home[0]).powi(2) + (cur[1] - home[1]).powi(2);
            if !is_inside_telos_ring_octagon(cur) || (!is_hostile && dist_sq > 0.36) {
                teleport_creature(runner, cid, home, yaw);
            }
        }
    }
    // Upgrade any already-saved idle Telos ladder fighters to the escalated `#409` toughness floor.
    upgrade_idle_fighter_stats(runner, TAG_TORV, 200, 7, 16, 5);
    upgrade_idle_fighter_stats(runner, TAG_TEL_VEXX, 260, 9, 17, 6);
    upgrade_idle_fighter_stats(runner, TAG_TEL_TALA, 320, 11, 18, 7);
    upgrade_idle_fighter_stats(runner, TAG_TEL_KORR, 400, 13, 20, 8);

    // 5. If a legacy save had the Exile inside any older ring layout (e.g. `[62, -24]`,
    //    `[28.5, -10.2]`, `[28.5, -2.5]`, or `000020 - Game19`'s `[27.468, -12.078]`), rescue them
    //    cleanly to `TEL_RING_ENTRY_LAND` while leaving an Exile already saved inside the new
    //    2-Chamber Fight Dojo (including East Octagon `X in [34.55..43.85]`) undisturbed!
    let exile_id = crate::disturbances::exile_pc(runner);
    if let Some(exile) = exile_id {
        let cur = runner
            .creature_of(exile)
            .map(|c| c.data.object.position())
            .unwrap_or(TEL_CANTINA_RETURN);
        let in_north_ring_zone = cur[0] >= 18.0 && cur[1] > -19.0;
        if cur[0] > 48.0
            || (in_north_ring_zone && (old_ring_migrated || !is_inside_telos_ring_octagon(cur)))
        {
            teleport_creature(runner, exile, TEL_RING_ENTRY_LAND, FRAC_PI_2);
        }
    }

    // 6. Relocate any non-Exile party companions trapped north of the Cantina wall inside a legacy
    //    solo ring save cleanly back to verified walkable Swoop Lounge spots without stacking.
    let companions: Vec<u32> = runner
        .server
        .party
        .creatures
        .iter()
        .copied()
        .filter(|&id| Some(id) != exile_id)
        .collect();
    for (idx, cid) in companions.into_iter().enumerate() {
        let cur = runner
            .creature_of(cid)
            .map(|c| c.data.object.position())
            .unwrap_or(TEL_CANTINA_RETURN);
        let trapped_north = cur[0] > 48.0
            || (cur[0] >= 18.0
                && cur[1] > -19.0
                && (old_ring_migrated || !is_inside_telos_ring_octagon(cur) || is_unarmed_ring_bout(runner)));
        if trapped_north {
            let dst = TEL_RING_COMPANION_CANTINA_SPOTS[idx % TEL_RING_COMPANION_CANTINA_SPOTS.len()];
            teleport_creature(runner, cid, dst, FRAC_PI_2);
        }
    }
}

/// Removes legacy clutter (`pr_ufc_torv`, `pr_holonet_term`, `pr_swoop_kiosk`, `pr_swoop_racer`,
/// `pr_swp_rixx`) from `202tel` Entertainment Promenade saves so Samhan Dobo's shop & the hallway
/// Removes any legacy saved clutter entities matching `tags` from the active area cleanly.
fn purge_legacy_area_objects(runner: &mut Runner, tags: &[&[u8]]) {
    let to_remove: Vec<(ObjectId, Vec<u8>)> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .filter_map(|&oid| match area.get(oid) {
                    Some(Thing::Creature(c))
                        if tags
                            .iter()
                            .any(|t| c.data.object.tag.eq_ignore_ascii_case(t)) =>
                    {
                        Some((oid, c.data.object.tag.clone()))
                    }
                    Some(Thing::Placeable(p))
                        if tags
                            .iter()
                            .any(|t| p.object.tag.eq_ignore_ascii_case(t))
                            || tags.iter().any(|t| {
                                p.template
                                    .split(|&b| b == 0)
                                    .next()
                                    .unwrap_or(&[])
                                    .eq_ignore_ascii_case(t)
                            }) =>
                    {
                        Some((oid, p.object.tag.clone()))
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for (oid, _tag) in to_remove {
        runner.server.module.tags.remove(oid.0);
        runner.server.ai.remove(oid.0);
        runner.server.states.remove(&oid.0);
        runner.server.dialogue.objects.remove(&oid.0);
        if let Some(area) = runner.server.area.as_mut() {
            area.remove_static_box(oid);
            area.walkmeshes.remove(&oid);
            area.objects.remove(&oid);
            area.list.retain(|&id| id != oid);
        }
    }
}

/// remain authentic vanilla Citadel Station while all terminals & ring fighters live in `207tel`.
fn purge_legacy_202tel_clutter(runner: &mut Runner) {
    const LEGACY_TAGS: [&[u8]; 5] = [
        TAG_TORV,
        TAG_HOLONET,
        b"pr_swoop_kiosk",
        b"pr_swoop_racer",
        b"pr_swp_rixx",
    ];
    purge_legacy_area_objects(runner, &LEGACY_TAGS);
}

/// Registers all Phase A in-memory voiced KOTOR II `.dlg` trees and ensures globals exist.
pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_HOLONET, build_holonet_dlg());
    d.register_custom_dlg(DLG_VEXXA, build_vexxa_dlg());
    d.register_custom_dlg(DLG_DARO, build_daro_dlg());
    d.register_custom_dlg(DLG_KORR, build_korr_dlg());
    d.register_custom_dlg(DLG_PICKPOCK, build_pickpocket_dlg());
    d.register_custom_dlg(DLG_TORV, build_torv_dlg());
    d.register_custom_dlg(DLG_TEL_ANN, build_telos_announcer_dlg());
    d.register_custom_dlg(DLG_TEL_VEXX, build_telos_vexx_dlg());
    d.register_custom_dlg(DLG_TEL_TALA, build_telos_tala_dlg());
    d.register_custom_dlg(DLG_TEL_KORR, build_telos_korr_dlg());
    d.register_custom_dlg(DLG_ANN_INTRO1, build_announcer_intro_dlg("pr_ufc_ann_06", "In the near corner -- heavy iron and bad intentions -- 'Iron-Jaw' Torv!", S_UFC_FIGHT1));
    d.register_custom_dlg(DLG_ANN_INTRO2, build_announcer_intro_dlg("pr_ufc_ann_07", "Fast hands, faster footwork, straight off the docks -- 'Switchblade' Vexx!", S_UFC_FIGHT2));
    d.register_custom_dlg(DLG_ANN_INTRO3, build_announcer_intro_dlg("pr_ufc_ann_08", "Trained on Echani mats and spoiling for a brawl -- Tala the Viper!", S_UFC_FIGHT3));
    d.register_custom_dlg(DLG_ANN_INTRO4, build_announcer_intro_dlg("pr_ufc_ann_09", "Undefeated under the lights, the Citadel Cage King -- 'Crusher' Korr!", S_UFC_FIGHT4));
    d.register_custom_dlg(DLG_SERA, build_sera_dlg());
    d.register_custom_dlg(DLG_KRAG, build_krag_dlg());
    d.register_custom_dlg(DLG_BRAXO, build_braxo_dlg());
    d.register_custom_dlg(DLG_VORGATH, build_vorgath_dlg());
}

/// Spawns all Phase A props, HoloNet terminals, Bazaar merchants & shops, Pickpocket encounter,
/// and Galactic Unarmed Fighting Circuit arenas/fighters for the currently loaded module.
///
/// 100% idempotent across module re-entry and save loads; returns the count of newly ensured entities.
pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    // Purge any legacy saved HoloNet News Terminals unconditionally across EVERY area load.
    purge_legacy_area_objects(runner, &[TAG_HOLONET, TPL_HOLONET.as_bytes()]);
    let ond_dip_added = crate::onderon_diplomat::ensure_module_hooks(runner);
    let ith_atk_added = crate::ithorian_attack::ensure_module_hooks(runner);
    let polar_added = crate::polar_vision::ensure_module_hooks(runner);
    let surf_pol_added = crate::telos_surface_politics::ensure_module_hooks(runner);
    let tsf_disp_added = crate::telos_tsf_dispatch::ensure_module_hooks(runner);
    let shop_added = crate::citadel_hangar_shop::ensure_module_hooks(runner);
    let offgrid_added = crate::citadel_offgrid_rooms::ensure_module_hooks(runner);
    let mid_fac_added = crate::midgame_factions::ensure_module_hooks(runner);
    let kor_echo_added = crate::korriban_echoes::ensure_module_hooks(runner);
    let ond_pol_added = crate::onderon_politics::ensure_module_hooks(runner);
    let dan_pol_added = crate::dantooine_politics::ensure_module_hooks(runner);
    let res_cas_added = crate::resonance_cascades::ensure_module_hooks(runner);
    let pal_added = crate::telos_palindrome::ensure_module_hooks(runner);
    let cyc_added = crate::cycles_echoes::ensure_module_hooks(runner);
    let dual_comp_added = crate::dual_companions::ensure_module_hooks(runner);
    let whisp_added = crate::planetary_whispers::ensure_module_hooks(runner);
    let per_caf_added = crate::peragus_cafeteria::ensure_module_spawns(runner);
    crate::citadel_orbital::ensure_globals(runner);
    crate::torment_philosophy::ensure_globals(runner);
    let ext_added = ond_dip_added
        + ith_atk_added
        + polar_added
        + surf_pol_added
        + tsf_disp_added
        + shop_added
        + offgrid_added
        + mid_fac_added
        + kor_echo_added
        + ond_pol_added
        + dan_pol_added
        + res_cas_added
        + pal_added
        + cyc_added
        + dual_comp_added
        + whisp_added
        + per_caf_added;
    let module = active_module_lower(runner);
    if !is_phase_a_module(&module) {
        return ext_added;
    }
    register_dialogues(runner);
    let mut spawned = ext_added;

    match module.as_str() {
        "003ebo" => {
            // Keep the Ebon Hawk interior strictly vanilla (legacy HoloNet terminal already purged above).
        }
        "202tel" => {
            // Purge any legacy hallway terminals, dead swoop NPC corpse, or old Torv in Samhan's shop!
            purge_legacy_202tel_clutter(runner);
        }
        "207tel" => {
            // 1. Stitch the adjoining North Octagon Dueling Ring walkmesh straight into 207tel_1!
            ensure_telos_ring_walkmesh(runner);
            migrate_legacy_207tel_ring_objects(runner);
            // 2. KOTOR I Taris-style Patron Holo-Viewscreens + single flush bidirectional DOR_TEL14!
            spawn_placeable(
                runner,
                "pr_ring_scr_1",
                TPL_RING_SCREEN,
                "Dueling Ring Viewscreen",
                PLC_APP_COMP_PANEL,
                [18.6, -20.85, TEL_RING_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            spawn_placeable(
                runner,
                "pr_ring_scr_2",
                TPL_RING_SCREEN,
                "Dueling Ring Viewscreen",
                PLC_APP_COMP_PANEL,
                [24.4, -20.85, TEL_RING_Z],
                FRAC_PI_2,
                false,
                "",
                "",
            );
            // Secret sliding 3951 BBY holo-archive bookcase latch flush along `Y = -19.30` (`bearing = 0.0`)!
            spawn_placeable(
                runner,
                "pr_dojo_bcase",
                TPL_DOJO_BOOKCASE,
                "Archive Bookcase",
                PLC_APP_BOOKCASE,
                TEL_DOJO_BOOKCASE_POS,
                0.0,
                true,
                S_OBJ_DOJO_BOOKCASE,
                "",
            );
            spawn_telos_ring_door(runner);
            // 3. Enclosed Adjoining North Citadel Octagon Cage Room + Vestibule Tunnel
            spawn_placeable(
                runner,
                "pr_tel_ring_rm",
                TPL_TEL_RING_ROOM,
                "Citadel Cantina Dueling Ring",
                PLC_APP_CRATE,
                TEL_RING_CENTER,
                0.0,
                false,
                "",
                "",
            );
            // 4. Duros Ring Announcer (Jax Vorn) + 4-Fighter Telos Ladder INSIDE the Octagon Ring!
            spawn_npc(
                runner,
                TAG_TEL_ANN,
                "Jax Vorn (Ring Announcer)",
                APP_DUROS_DARO,
                DLG_TEL_ANN,
                TEL_RING_ANN,
                0.65,
                140,
                6,
                12,
                2,
                250,
            );
            spawn_npc(
                runner,
                TAG_TORV,
                "Iron-Jaw Torv",
                APP_THUG_TORV,
                DLG_TORV,
                TEL_RING_TORV_HOME,
                0.40,
                200,
                7,
                16,
                5,
                150,
            );
            spawn_npc(
                runner,
                TAG_TEL_VEXX,
                "Switchblade Vexx",
                APP_RODIAN_BRAXO,
                DLG_TEL_VEXX,
                TEL_RING_VEXX_HOME,
                2.45,
                260,
                9,
                17,
                6,
                200,
            );
            spawn_npc(
                runner,
                TAG_TEL_TALA,
                "Tala the Viper",
                APP_TWILEK_FEMALE_VEXXA,
                DLG_TEL_TALA,
                TEL_RING_TALA_HOME,
                -2.40,
                320,
                11,
                18,
                7,
                260,
            );
            spawn_npc(
                runner,
                TAG_TEL_KORR,
                "Crusher Korr",
                APP_TRANDOSHAN_KRAG,
                DLG_TEL_KORR,
                TEL_RING_KORR_HOME,
                -0.74,
                400,
                13,
                20,
                8,
                400,
            );
            spawned += 10;
        }
        "601dan" => {
            // Keep the Dantooine Ebon Hawk Landing Pad 100% clean (no holoterminal / swoop clutter!).
            // Purge any legacy saved landing-pad terminals automatically on load.
            purge_legacy_area_objects(
                runner,
                &[
                    TAG_HOLONET,
                    b"pr_swoop_kiosk",
                    b"pr_swoop_racer",
                    b"pr_swp_rixx",
                ],
            );
            let sera_id = spawn_npc(
                runner,
                TAG_SERA,
                "Sera Vane",
                APP_SERA_VANE,
                DLG_SERA,
                DAN_SERA_POS,
                DAN_SERA_FACING,
                580,
                16,
                22,
                11,
                450,
            );
            // Make Sera Vane a genuinely tough high-skill martial arts opponent AND automatically
            // migrate any older saves where she used Handmaiden (454) or stood on the landing pad!
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(sera_id)))
            {
                let cur_pos = c.data.object.position();
                if cur_pos[1] > 140.0 {
                    c.data.object.set_position(DAN_SERA_POS.map(f32::to_bits), false);
                    c.data.object.set_orientation(
                        [DAN_SERA_FACING.cos(), DAN_SERA_FACING.sin(), 0.0].map(f32::to_bits),
                    );
                }
                if c.data.stats.appearance_type != APP_SERA_VANE {
                    c.data.stats.appearance_type = APP_SERA_VANE;
                    c.data.appearance.appearance_type = APP_SERA_VANE;
                    c.data.stats.gender = 1;
                    c.data.stats.head = 1;
                }
                if c.data.object.max_hp < 580 {
                    c.data.object.max_hp = 580;
                    c.data.object.current_hp = 580;
                    c.data.current_hit_points_read = 580;
                }
                c.data.stats.natural_ac = c.data.stats.natural_ac.max(11);
                c.data.stats.abilities = [22, 18, 14, 16, 14, 16];
                c.data.stats.rules.ability_modifiers = [6, 4, 2, 3, 2, 3];
                c.data.stats.rules.classes[0].level = c.data.stats.rules.classes[0].level.max(16);
                for feat in [0x54u16, 0x7b, 0x7c, 0xcf, 0xd0, 0xd1, 0xf9] {
                    if !c.data.stats.rules.feats.contains(&feat) {
                        c.data.stats.rules.feats.push(feat);
                    }
                }
            }
            spawned += 1;
        }
        "502ond" => {
            spawn_npc(
                runner,
                TAG_KRAG,
                "Krag the Tusken-Breaker",
                APP_TRANDOSHAN_KRAG,
                DLG_KRAG,
                [28.0, -38.0, 10.002],
                -FRAC_PI_2,
                550,
                16,
                24,
                10,
                300,
            );
            upgrade_idle_fighter_stats(runner, TAG_KRAG, 550, 16, 24, 10);
            spawned += 1;
        }
        "301nar" => {
            // --- 1. Nar Shaddaa Center Ring Bustling Bazaar (North & West Promenades) ---
            // Overhead curved lantern/neon arches forming meandering market entrances
            let arches: [(&str, [f32; 3], f32); 4] = [
                ("pr_bz_arch_ne", [4.5, 25.0, NAR_RING_Z], FRAC_PI_2),
                ("pr_bz_arch_nw", [-16.5, 25.0, NAR_RING_Z], FRAC_PI_2),
                ("pr_bz_arch_wn", [-25.0, 12.0, NAR_RING_Z], 0.0),
                ("pr_bz_arch_ws", [-25.0, -14.5, NAR_RING_Z], 0.0),
            ];
            for (tag, pos, yaw) in arches {
                spawn_placeable(runner, tag, TPL_ARCH, "Bazaar Archway", PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            // 4 Ultra-Quality Canopy Stalls (2 Spice & Relics Crimson, 2 Arms & Cybernetics Teal)
            let stalls: [(&str, &str, &str, [f32; 3], f32); 4] = [
                ("pr_bz_st_dar", TPL_STALL_SPICE, "Daro's Spice & Curios Stall", [-1.5, 27.6, NAR_RING_Z], PI),
                ("pr_bz_st_vex", TPL_STALL_ARMS, "Vexxa's Salvage & Wraps Stall", [-11.0, 27.6, NAR_RING_Z], PI),
                ("pr_bz_st_w1", TPL_STALL_SPICE, "Outer Rim Spice Stall", [-27.6, 5.5, NAR_RING_Z], -FRAC_PI_2),
                ("pr_bz_st_w2", TPL_STALL_ARMS, "Smuggler's Arms Stall", [-27.6, -4.5, NAR_RING_Z], -FRAC_PI_2),
            ];
            for (tag, tpl, name, pos, yaw) in stalls {
                spawn_placeable(runner, tag, tpl, name, PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            // 4 Woven Outer-Rim Rug & Cargo Islands (creating meandering bazaar lanes!)
            let clusters: [(&str, [f32; 3], f32); 4] = [
                ("pr_bz_rug_n", [-6.5, 22.8, NAR_RING_Z], 0.25),
                ("pr_bz_rug_w1", [-22.5, 0.5, NAR_RING_Z], 1.40),
                ("pr_bz_rug_w2", [-22.8, -10.0, NAR_RING_Z], -0.35),
                ("pr_bz_rug_ring", [24.6, -18.0, NAR_RING_Z], 0.12),
            ];
            for (tag, pos, yaw) in clusters {
                spawn_placeable(runner, tag, TPL_CRATES, "Bazaar Trade Wares", PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            // Live KOTOR II Stores for all 3 Bazaar Merchants
            spawn_store(
                runner,
                STORE_VEXXA,
                "Vexxa's Salvage & Combat Wraps",
                [-11.0, 26.5, NAR_RING_Z],
                &[
                    "a_gloves_05", "a_gloves_10", "a_gloves_15", "a_gloves_18", "a_gloves_22", "a_gloves_26",
                    "e_imp1_04", "e_imp2_04", "e_imp3_04", "u_m_cell_02", "u_m_cell_05", "u_m_cell_08",
                    "g_i_progspike01", "g_i_secspike01",
                ],
            );
            spawn_store(
                runner,
                STORE_DARO,
                "Daro's Outer Rim Stims & Curios",
                [-1.5, 26.5, NAR_RING_Z],
                &[
                    "g_i_adrnaline001", "g_i_adrnaline002", "g_i_adrnaline003", "g_i_adrnaline004",
                    "g_i_adrnaline005", "g_i_adrnaline006", "g_i_medeqpmnt01", "g_i_medeqpmnt02",
                    "g_i_medeqpmnt03", "g_i_medeqpmnt04", "u_l_crys_01", "u_l_crys_03", "a_belt_05", "a_belt_10",
                ],
            );
            spawn_store(
                runner,
                STORE_KORR,
                "Korr's Promenade Contraband",
                [-24.2, 4.0, NAR_RING_Z],
                &[
                    "a_gloves_12", "a_gloves_20", "a_belt_16", "e_imp2_07", "u_l_crys_05",
                    "g_i_adrnaline003", "g_i_medeqpmnt02", "g_i_secspike02",
                ],
            );
            spawned += 3;

            // 3 Voiced Bazaar Merchants (Daro, Vexxa, and wandering hawker Korr)
            spawn_npc(
                runner, TAG_DARO, "Daro (Spice & Curios)", APP_DUROS_DARO, DLG_DARO,
                [-1.5, 25.7, NAR_RING_Z], -FRAC_PI_2, 120, 6, 12, 2, 100,
            );
            spawn_npc(
                runner, TAG_VEXXA, "Vexxa (Tech & Wraps)", APP_TWILEK_FEMALE_VEXXA, DLG_VEXXA,
                [-11.0, 25.7, NAR_RING_Z], -FRAC_PI_2, 120, 6, 12, 2, 100,
            );
            spawn_npc(
                runner, TAG_KORR, "Korr (Bazaar Hawker)", APP_DEVARONIAN_KORR, DLG_KORR,
                [-24.2, 4.0, NAR_RING_Z], 0.0, 120, 6, 12, 2, 100,
            );
            spawned += 3;

            // Child Pickpocket *Pikk* (skips respawn if killed via Dark Side Force Choke)
            if get_global(runner, GLOBAL_NAR_PICKPOCK) != PICKPOCK_DARK {
                spawn_npc(
                    runner, TAG_PICKPOCK, "Pikk (Street Urchin)", APP_STREET_KID_PIKK, DLG_PICKPOCK,
                    [-7.2, 25.2, NAR_RING_Z], 0.0, 45, 2, 8, 0, 50,
                );
                spawned += 1;
            }

            // --- 2. East Ring Nar Shaddaa Galactic Unarmed Championship Pit Arena! ---
            // Local +Y floodlight beam rotated by bearing: aim all 4 corners strictly INWARD at `(24.6, -12.5)`.
            let pylons: [(&str, [f32; 3], f32); 4] = [
                ("pr_ufc_pyl_sw", [21.8, -16.0, NAR_RING_Z], -0.785),
                ("pr_ufc_pyl_se", [27.4, -16.0, NAR_RING_Z], 0.785),
                ("pr_ufc_pyl_nw", [21.8, -9.0, NAR_RING_Z], -2.356),
                ("pr_ufc_pyl_ne", [27.4, -9.0, NAR_RING_Z], 2.356),
            ];
            for (tag, pos, yaw) in pylons {
                spawn_placeable(runner, tag, TPL_PYLON, "Championship Arena Pylon", PLC_APP_CRATE, pos, yaw, false, "", "");
                spawned += 1;
            }

            spawn_npc(
                runner, TAG_BRAXO, "Braxo (Pit Promoter)", APP_RODIAN_BRAXO, DLG_BRAXO,
                [24.6, -6.5, NAR_RING_Z], FRAC_PI_2, 140, 8, 12, 2, 200,
            );
            spawn_npc(
                runner, TAG_VORGATH, "Vorgath the Breaker", APP_CHAMPION_VORGATH, DLG_VORGATH,
                [24.6, -12.5, NAR_RING_Z], FRAC_PI_2, 700, 19, 28, 12, 1000,
            );
            upgrade_idle_fighter_stats(runner, TAG_VORGATH, 700, 19, 28, 12);
            spawned += 2;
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

/// Builds a voiced NPC entry node (`no_vo = 0`, `sound = vo`, `sound_exists = 1`) so
/// `tsl-audio` plays `pack/override/<vo>.wav` with synchronized `<vo>.lip` facial animation!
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

/// 1. Galactic HoloNet News Network (`pr_holonet`) — dynamic Phase A + Phase B channels,
/// Breaking Sports/Intel/Finance Flashes, and Undivided IGBC Piracy Shell Ledger anonymous leak!
pub fn build_holonet_dlg() -> Dlg {
    let channel_replies = vec![
        link(12, crate::phase_c::S_HN_EMP_FIN),      // SPECIAL BULLETIN: Unknown Regions Anomaly Collapse!
        link(13, crate::phase_d::S_HN_SWP_CUP),      // BREAKING SPORTS FLASH: Galactic Swoop Grand Prix Cup!
        link(14, crate::phase_d::S_HN_SPC_ACE),      // DEFENSE WIRE: Lone Jedi Starfighter Orbital Victory!
        link(15, crate::phase_d::S_HN_SPC_ECON),     // GALACTIC ECONOMY WIRE: Trade Lane Superiority & Republic Stability!
        link(0, S_HN_IS_WIN),                        // Breaking Sports Flash (Vorgath defeated!)
        link(7, crate::phase_b::S_HN_PIR_LEAK),      // [Undivided] Anonymously leak IGBC Shell Ledger!
        link(8, crate::phase_b::S_HN_GH_RDY),        // Breaking Intelligence: GenoHaradan Cloning Cell
        link(9, crate::phase_b::S_HN_MUS_RDY),       // Outer Rim Culture: Iziz Musician Nilo Fizz
        link(10, crate::phase_b::S_HN_PIR_PUB),      // Galactic Finance Flash: IGBC Piracy Scandal
        link(11, crate::phase_b::S_HN_PIR_DS),       // Galactic Finance Wire: Banking Clan Transfers
        rlink(1),                                    // Republic Bulletins: Peragus & Telos
        rlink(2),                                    // Outer Rim Commerce: Nar Shaddaa Bazaar
        rlink(3),                                    // Galactic Unarmed Circuit Standings
        rlink(4),                                    // Deep Space Wire: Rumors & Syndicates
        rlink(5),                                    // Disconnect
    ];
    let back_replies = vec![rlink(6), rlink(5)];

    let entries = vec![
        // E0: Intro hub
        voiced_entry(
            "HoloNet Galactic Wire online. Select a channel for live Republic bulletins, Outer Rim commerce, or Underground Circuit standings.",
            "pr_hn_intro",
            S_HN_MARK,
            channel_replies,
        ),
        // E1: Breaking Sports Flash (dynamic post-Championship win!)
        voiced_entry(
            "Breaking Sports Flash: Vorgath the Breaker has fallen! An unknown challenger just claimed the Nar Shaddaa Unarmed Championship in front of a stunned ring crowd!",
            "pr_hn_ufc_win",
            "",
            back_replies.clone(),
        ),
        // E2: Republic Bulletins
        voiced_entry(
            "Galactic Dispatch: Following the catastrophic loss of the Peragus fuel facility, Telos Citadel Station faces acute energy rationing while Senate oversight committees demand answers.",
            "pr_hn_peragus",
            "",
            back_replies.clone(),
        ),
        // E3: Nar Shaddaa Bazaar
        voiced_entry(
            "Outer Rim Commerce: The Refugee Landing Ring on Nar Shaddaa has erupted into a sprawling open-air bazaar. Visitors are advised to watch their credit pouches near the upper market arches.",
            "pr_hn_bazaar",
            "",
            back_replies.clone(),
        ),
        // E4: Galactic Unarmed Circuit
        voiced_entry(
            "Galactic Unarmed Circuit: Qualifiers are open on Telos, Dantooine, and Onderon. Only hand-to-hand contenders may challenge reigning champion Vorgath the Breaker on Nar Shaddaa.",
            "pr_hn_ufc_open",
            "",
            back_replies.clone(),
        ),
        // E5: Deep Space Wire
        voiced_entry(
            "Deep Space Wire: Freighter crews report coordinated raids along Outer Rim hyperspace lanes, while whispered rumors speak of hidden guild agents operating beneath Nar Shaddaa's black market.",
            "pr_hn_rumors",
            "",
            back_replies.clone(),
        ),
        // E6: Phase B Breaking Intelligence — GenoHaradan Cloning Cell
        voiced_entry(
            "Breaking Intelligence Wire: Encrypted whispers from Nar Shaddaa's lower docks point to a covert GenoHaradan cloning cell tied to Telos officer impersonations, sparking emergency identity audits across Citadel Station.",
            "pr_hn_gh_news",
            "",
            back_replies.clone(),
        ),
        // E7: Phase B Outer Rim Culture — Nilo Fizz on Onderon
        voiced_entry(
            "Outer Rim Culture Desk: Iziz Cantina on Onderon is buzzing tonight after washed-up Bith holo-synth musician Nilo Fizz made headlines over long-overdue family support writs spanning three star systems.",
            "pr_hn_mus_new",
            "",
            back_replies.clone(),
        ),
        // E8: Phase B Galactic Finance Flash — Public IGBC Shell Scandal (LS or Undivided leak!)
        voiced_entry(
            "Galactic Finance Flash: Leaked piracy telemetry from Onderon has rocked the Senate after investigators traced Exchange raider funding through blind shells directly back to InterGalactic Banking Clan vaults on Muunilinst!",
            "pr_hn_pir_new",
            "",
            back_replies.clone(),
        ),
        // E9: Phase B Galactic Finance Wire — Shadowy Banking Clan Syndicate Transfers (DS blackmail!)
        voiced_entry(
            "Galactic Finance Wire: Republic auditors are baffled tonight after a sudden wave of InterGalactic Banking Clan wire transfers vanished into Nar Shaddaa syndicate accounts, coinciding with a quiet lull in Outer Rim raids.",
            "pr_hn_pir_ds",
            "",
            back_replies.clone(),
        ),
        // E10: Undivided Action — Anonymous HoloNet Leak fires PR_PIR_FIN_UND & immediately airs breaking flash!
        voiced_entry(
            "Galactic Finance Flash: Leaked piracy telemetry from Onderon has rocked the Senate after investigators traced Exchange raider funding through blind shells directly back to InterGalactic Banking Clan vaults on Muunilinst!",
            "pr_hn_pir_new",
            crate::phase_b::S_HN_PIR_ACT_LK,
            back_replies.clone(),
        ),
        // E11: Phase C Finale Special Bulletin — Malachor Anomaly & Unknown Regions Silence!
        voiced_entry(
            "HoloNet Special Bulletin! Republic astrogation arrays report a sudden gravitational collapse at the rim of the Unknown Regions, following the total disappearance of the Malachor anomaly. Deep-space scouts describe an eerie silence across the hyperlanes--as if an ancient storm beyond the frontier has finally been forced back into the dark.",
            "pr_hn_emp",
            "",
            back_replies.clone(),
        ),
        // E12: Phase D Swoop Grand Prix Cup Sports Flash!
        voiced_entry(
            "HoloNet Sports Flash! Records shattered on the banked ovals tonight as a mysterious custom-tuned swoop pilot tore through the Nar Shaddaa Super-Speedway to claim the Galactic Grand Prix Cup!",
            "pr_hn_swp",
            "",
            back_replies.clone(),
        ),
        // E13: Phase D Starfighter Orbital Defense Wire!
        voiced_entry(
            "HoloNet Defense Wire! Republic orbital scanners confirm a lone Jedi starfighter just shattered an entire hostile fighter wing in high orbit, forcing pirate and Sith raiders into full retreat!",
            "pr_hn_spc",
            "",
            back_replies.clone(),
        ),
        // E14: Phase D Galactic Economic Superiority & Republic Stability Wire!
        voiced_entry(
            "HoloNet Galactic Economy Desk! Heavy orbital engagements across Corellian and Outer Rim shipping corridors are reshaping trade supremacy -- Senate treasury analysts and Nar Shaddaa syndicates alike report dramatic shifts in Republic economic stability and dockyard pricing!",
            "pr_hn_spc",
            "",
            back_replies,
        ),
    ];

    let replies = vec![
        reply_node("[BREAKING SPORTS FLASH: Nar Shaddaa Unarmed Championship]", "", vec![rlink(1)]),
        reply_node("[Channel 1] Republic Bulletins: Peragus & Telos Rationing", "", vec![rlink(2)]),
        reply_node("[Channel 2] Outer Rim Commerce: Nar Shaddaa Ring Bazaar", "", vec![rlink(3)]),
        reply_node("[Channel 3] Galactic Unarmed Circuit Standings", "", vec![rlink(4)]),
        reply_node("[Channel 4] Deep Space Wire: Outer Rim Raids & Rumors", "", vec![rlink(5)]),
        reply_node("[Disconnect from HoloNet Terminal]", "", vec![]),
        reply_node("[Return to HoloNet Channel Directory]", "", vec![rlink(0)]),
        reply_node("[Undivided] Anonymously upload & leak the IGBC Piracy Shell Ledger across the HoloNet!", "", vec![rlink(10)]),
        reply_node("[BREAKING INTELLIGENCE: GenoHaradan Cloning Cell on Nar Shaddaa]", "", vec![rlink(6)]),
        reply_node("[OUTER RIM CULTURE: Iziz Cantina Musician Nilo Fizz Headlines]", "", vec![rlink(7)]),
        reply_node("[GALACTIC FINANCE FLASH: InterGalactic Banking Clan Piracy Scandal!]", "", vec![rlink(8)]),
        reply_node("[GALACTIC FINANCE WIRE: Mysterious Banking Clan Syndicate Transfers]", "", vec![rlink(9)]),
        reply_node("[SPECIAL BULLETIN: Unknown Regions Gravitational Collapse & Malachor Silence!]", "", vec![rlink(11)]),
        reply_node("[GRAND PRIX FLASH: Custom Pilot Claims Nar Shaddaa Swoop Super-Speedway Cup!]", "", vec![rlink(12)]),
        reply_node("[DEFENSE WIRE: Lone Jedi Starfighter Breaks Orbital Raider Squadron!]", "", vec![rlink(13)]),
        reply_node("[GALACTIC ECONOMY WIRE: Hyperlane Faction Superiority & Republic Stability!]", "", vec![rlink(14)]),
    ];

    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 2. Bazaar Merchant *Vexxa* (`pr_bz_vexxa`) — Tech, Implants & Unarmed Wraps (`OpenStore`).
pub fn build_vexxa_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Fresh off the landing pad? Step under the awning, spacer. Best salvage, combat implants, and upgraded wraps on the entire Smuggler's Moon.",
            "pr_bz_vex_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Half the ring turned into a bazaar overnight once the Exchange loosened docking tariffs. Just keep your hand on your belt--there's a fast-fingered kid working the north arch.",
            "pr_bz_vex_lore",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Show me what salvage and combat gear you have.", S_ST_OPEN_VEX, vec![]),
        reply_node("This whole ring looks busier than a Core World port. What happened?", "", vec![rlink(1)]),
        reply_node("Maybe later.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 3. Bazaar Merchant *Daro* (`pr_bz_daro`) — Stims, Curios & Black Market Rumors (`OpenStore`).
pub fn build_daro_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Stims, adrenal shots, rare parts--no Imperial customs, no Republic manifests. Name your price or keep walking.",
            "pr_bz_dar_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "You think this bazaar's wild? Wait till you find the real black market down below. Men wear borrowed faces down there--best not ask who's paying their contracts.",
            "pr_bz_dar_lore",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Let's see your stock.", S_ST_OPEN_DAR, vec![]),
        reply_node("What's the word around the Nar Shaddaa market?", "", vec![rlink(1)]),
        reply_node("I'll keep walking.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 4. Wandering Bazaar Hawker *Korr* (`pr_bz_korr`) — Patrols Ring + Shop + Pit & Pickpocket Tips!
pub fn build_korr_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Step right up! Finest Outer Rim wares on the promenade! And if you've got iron fists, Braxo's taking challengers over at the east ring!",
            "pr_bz_kor_hi",
            "",
            vec![rlink(0), rlink(1), rlink(2)],
        ),
        voiced_entry(
            "Watch your pockets near that arch, friend! Little Pikk lifted fifty credits off a Rodian merc five minutes ago and vanished into the crowd.",
            "pr_bz_kor_tip",
            "",
            vec![rlink(0), rlink(2)],
        ),
    ];
    let replies = vec![
        reply_node("Let me browse your wares.", S_ST_OPEN_KOR, vec![]),
        reply_node("Anything I should watch out for in this bazaar?", "", vec![rlink(1)]),
        reply_node("I'll see you around the promenade.", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// 5. Child Pickpocket *Pikk* (`pr_nar_urchin`) — Light Side Persuade, Dark Side Force Choke,
/// and Undivided Force Persuade!
pub fn build_pickpocket_dlg() -> Dlg {
    let entries = vec![
        // E0: Post-Light Side revisit
        voiced_entry(
            "Wait... you really mean it? Nobody on Nar Shaddaa ever gave me a straight shot before. I'll head to the Refugee Sector and leave the gang behind. Thank you.",
            "pr_pk_ls",
            "",
            vec![rlink(6)],
        ),
        // E1: Post-Undivided revisit
        voiced_entry(
            "Here are every last one of your credits. I'm done running in the dark... I'll gather the other kids and turn ourselves in to the port wardens.",
            "pr_pk_undiv",
            "",
            vec![rlink(6)],
        ),
        // E2: Caught red-handed!
        voiced_entry(
            "Hey--! Let go of my wrist! I didn't touch your credits, I swear--I tripped into you!",
            "pr_pk_caught",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E3: Desperate plea -> 3 moral resolutions!
        voiced_entry(
            "Alright, alright, here's your pouch! You don't understand--if I don't bring fifty credits back to the Exchange runners by nightfall, they break my ribs!",
            "pr_pk_plea",
            "",
            vec![
                link(2, S_PK_CHK_PER), // [Persuade] Light Side (skill check)
                rlink(3),              // Light Side fallback (compassionate persuasion)
                rlink(4),              // [Force Persuade] Undivided (reclaim credits + turn themselves in)
                rlink(5),              // [Dark Side: Force Choke] Kill the pickpocket
            ],
        ),
        // E4: Light Side outcome
        voiced_entry(
            "Wait... you really mean it? Nobody on Nar Shaddaa ever gave me a straight shot before. I'll head to the Refugee Sector and leave the gang behind. Thank you.",
            "pr_pk_ls",
            S_PK_ACT_LS,
            vec![rlink(6)],
        ),
        // E5: Undivided outcome
        voiced_entry(
            "Here are every last one of your credits. I'm done running in the dark... I'll gather the other kids and turn ourselves in to the port wardens.",
            "pr_pk_undiv",
            S_PK_ACT_UND,
            vec![rlink(6)],
        ),
        // E6: Dark Side Force Choke outcome
        voiced_entry(
            "Can't... breathe! Please... let go!",
            "pr_pk_ds",
            S_PK_ACT_DS,
            vec![rlink(6)],
        ),
    ];

    let replies = vec![
        reply_node("Empty your pockets, kid. You picked the wrong spacer.", "", vec![rlink(3)]),
        reply_node("I felt your fingers on my belt before you even turned the corner. Talk.", "", vec![rlink(3)]),
        reply_node("[Persuade] You don't belong to the Exchange. Give back the pouch, get off these streets, and start clean in the Refugee Sector.", "", vec![rlink(4)]),
        reply_node("Keep your head down and leave the Exchange runners behind. You deserve a real life off these streets.", "", vec![rlink(4)]),
        reply_node("[Force Persuade] Hand back every credit you took. Gather the other pickpockets and turn yourselves in to the port wardens.", "", vec![rlink(5)]),
        reply_node("[Force Choke] You stole from the wrong person. Make an example of him so the others learn fear.", "", vec![rlink(6)]),
        reply_node("[End conversation]", "", vec![]),
    ];

    wrap_dlg(
        vec![link(0, S_PK_IS_LS), link(1, S_PK_IS_UND), rlink(2)],
        entries,
        replies,
    )
}

/// 6. Qualifier #1 -- *Iron-Jaw Torv* (`pr_ufc_torv`, Telos Cantina `207tel`).
pub fn build_torv_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Hah... alright, you hit harder than you look. Next round's on me at the cantina bar.",
            "pr_ufc_ftr_02",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "Looking for the Galactic Unarmed Circuit? You're staring at the Telos Cantina Dueling Ring's gatekeeper. Drop the blades, wrap your knuckles, and step into the ring with me under the viewscreens.",
            "pr_ufc_tel_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E2: In-dialogue bout staging (stages fighters on central marks -> [Raise Fists — FIGHT!])
        voiced_entry(
            "Weapons stowed, crowd's watching the monitors. Square up on the mat, rookie!",
            "pr_ufc_tel_hi",
            S_UFC_STAGE1,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring - Bare-Handed] Let's step into the ring, Torv.", "", vec![rlink(2)]),
        reply_node("Not right now.", "", vec![]),
        reply_node("Good bout, Torv. Let's head back out to the cantina.", S_UFC_RING_RET, vec![]),
        reply_node("Good bout, Torv. I'm staying in the ring hall for the next challenger.", "", vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_GO_TEL, vec![]),
    ];
    let mut dlg = wrap_dlg(vec![link(0, S_UFC_IS_TEL), rlink(1)], entries, replies);
    dlg.end_conversation = res(S_UFC_ABORT);
    dlg.end_abort = res(S_UFC_ABORT);
    dlg
}

/// 6b. Telos Cantina Ring Announcer & Promoter -- *Jax Vorn* (`pr_tel_ann`, `207tel`).
/// Wired 1:1 to live Orpheus-3B + `LIP V1.0` clips (`pr_ufc_ann_01, 04, 06..09, 12`) with exact
/// verbatim subtitles (E6 Party Relay mechanical rules stays cleanly staged `sound = ""` for `pr_w6_ufc_09`).
pub fn build_telos_announcer_dlg() -> Dlg {
    let entries = vec![
        // E0: Reigning Telos Champion celebration (live Orpheus-3B pr_ufc_ann_12)
        voiced_entry(
            "Hands in the air! Bow to the new sovereign of the Citadel Octagon!",
            "pr_ufc_ann_12",
            "",
            vec![rlink(0), rlink(1), rlink(2), rlink(3), rlink(11), rlink(10), rlink(9), rlink(4)],
        ),
        // E1: Welcome & Live Telos Ladder Slate (live Orpheus-3B pr_ufc_ann_01)
        voiced_entry(
            "Welcome to Citadel's best-kept secret, folks -- behind the shelves and beneath the law!",
            "pr_ufc_ann_01",
            "",
            vec![
                rlink(0),
                link(1, S_UFC_CAN_T2),
                link(2, S_UFC_CAN_T3),
                link(3, S_UFC_CAN_T4),
                rlink(11),
                rlink(10),
                rlink(9),
                rlink(4),
            ],
        ),
        // E2: Bout 1 Callout -- Iron-Jaw Torv (live Orpheus-3B pr_ufc_ann_06)
        voiced_entry(
            "In the near corner -- heavy iron and bad intentions -- 'Iron-Jaw' Torv!",
            "pr_ufc_ann_06",
            S_UFC_STAGE1,
            vec![rlink(5)],
        ),
        // E3: Bout 2 Callout -- Switchblade Vexx (live Orpheus-3B pr_ufc_ann_07)
        voiced_entry(
            "Fast hands, faster footwork, straight off the docks -- 'Switchblade' Vexx!",
            "pr_ufc_ann_07",
            S_UFC_STAGE2,
            vec![rlink(6)],
        ),
        // E4: Bout 3 Callout -- Tala the Viper (live Orpheus-3B pr_ufc_ann_08)
        voiced_entry(
            "Trained on Echani mats and spoiling for a brawl -- Tala the Viper!",
            "pr_ufc_ann_08",
            S_UFC_STAGE3,
            vec![rlink(7)],
        ),
        // E5: Bout 4 Callout -- Crusher Korr (live Orpheus-3B pr_ufc_ann_09)
        voiced_entry(
            "Undefeated under the lights, the Citadel Cage King -- 'Crusher' Korr!",
            "pr_ufc_ann_09",
            S_UFC_STAGE4,
            vec![rlink(8)],
        ),
        // E6: Party Relay Cage-Match Rules (Rule 10 staged empty sound for pr_w6_ufc_09; Rule 12/13 concise 2 sentences)
        voiced_entry(
            DOJO_RELAY_RULES_LINE,
            "",
            "",
            vec![
                rlink(0),
                link(1, S_UFC_CAN_T2),
                link(2, S_UFC_CAN_T3),
                link(3, S_UFC_CAN_T4),
                rlink(9),
                rlink(4),
            ],
        ),
        // E7: Party Relay Slate Pitch (live Orpheus-3B pr_ufc_ann_04)
        voiced_entry(
            "Think one brawler isn't enough? Sign the relay slate and bring your whole crew!",
            "pr_ufc_ann_04",
            "",
            vec![
                rlink(10),
                rlink(0),
                link(1, S_UFC_CAN_T2),
                link(2, S_UFC_CAN_T3),
                link(3, S_UFC_CAN_T4),
                rlink(9),
                rlink(4),
            ],
        ),
    ];
    let replies = vec![
        reply_node("[Bout 1 - Bare-Handed] Sign me up against Iron-Jaw Torv!", "", vec![rlink(2)]),
        reply_node("[Bout 2 - Bare-Handed] Put me in the ring with Switchblade Vexx!", "", vec![rlink(3)]),
        reply_node("[Bout 3 - Bare-Handed] Call out Echani-trained Tala the Viper!", "", vec![rlink(4)]),
        reply_node("[Bout 4 - TELOS BELT] I'm challenging Crusher Korr for the Citadel Belt!", "", vec![rlink(5)]),
        reply_node("Just watching the viewscreens for now.", "", vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_FIGHT1, vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_FIGHT2, vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_FIGHT3, vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_FIGHT4, vec![]),
        reply_node("I'm stepping back out to the Cantina.", S_UFC_RING_RET, vec![]),
        reply_node("How do the Party Relay rules work?", "", vec![rlink(6)]),
        reply_node("What is the crew relay slate?", "", vec![rlink(7)]),
    ];
    let mut dlg = wrap_dlg(vec![link(0, S_UFC_IS_T4), rlink(1)], entries, replies);
    dlg.end_conversation = res(S_UFC_ABORT);
    dlg.end_abort = res(S_UFC_ABORT);
    dlg
}

/// 6c. Booming In-Ring Announcer Intro (`pr_ann_in1`..`pr_ann_in4`) -- live Orpheus-3B VO.
pub fn build_announcer_intro_dlg(vo: &str, callout: &str, start_fight_script: &str) -> Dlg {
    let entries = vec![voiced_entry(callout, vo, "", vec![rlink(0)])];
    let replies = vec![reply_node("[Raise Fists - FIGHT!]", start_fight_script, vec![])];
    let mut dlg = wrap_dlg(vec![rlink(0)], entries, replies);
    dlg.end_conversation = res(S_UFC_ABORT);
    dlg.end_abort = res(S_UFC_ABORT);
    dlg
}

/// 6d. Telos Ladder Bout 2 -- *Switchblade Vexx* (`pr_tel_vexx`, `207tel`).
pub fn build_telos_vexx_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Okay, okay, you've got fast hands. Keep fighting like that and the bookies are gonna lose their shirts.",
            "pr_ufc_ftr_04",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "So you dropped Torv, huh? Don't get cocky--Torv swings like a cargo loader. Let's see if you can catch me inside the ring.",
            "pr_tel_vex_hi",
            "",
            vec![link(0, S_UFC_CAN_T2), rlink(1)],
        ),
        voiced_entry(
            "No weapons, no excuses--step inside the circle and show me what you've got!",
            "pr_tel_vex_hi",
            S_UFC_STAGE2,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring - Bare-Handed] Step inside the circle, Vexx.", "", vec![rlink(2)]),
        reply_node("Maybe after I beat Torv first.", "", vec![]),
        reply_node("Good fight, Vexx. Back to the cantina.", S_UFC_RING_RET, vec![]),
        reply_node("Good fight, Vexx. I'm ready for Tala the Viper next.", "", vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_GO_T2, vec![]),
    ];
    let mut dlg = wrap_dlg(vec![link(0, S_UFC_IS_T2), rlink(1)], entries, replies);
    dlg.end_conversation = res(S_UFC_ABORT);
    dlg.end_abort = res(S_UFC_ABORT);
    dlg
}

/// 6e. Telos Ladder Bout 3 -- *Tala the Viper* (`pr_tel_tala`, `207tel`).
pub fn build_telos_tala_dlg() -> Dlg {
    let entries = vec![
        // Synced to live spoken moniker "Crusher Korr" (Entry #178 Major #1); kept empty-sound per
        // Rule 10 rather than referencing untracked legacy `pr_tel_tal_win` (spoke old moniker).
        voiced_entry(
            "Clean strike... you earned that decision. Only Crusher Korr stands between you and the Telos belt now. Don't let him corner you.",
            "",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "No blasters, no blades, no excuses. I fought four seasons in the Czerka security pits before coming here. Keep your guard high.",
            "pr_tel_tal_hi",
            "",
            vec![link(0, S_UFC_CAN_T3), rlink(1)],
        ),
        voiced_entry(
            "Hands up, chin tucked. Let's see if you survive three exchanges.",
            "pr_tel_tal_hi",
            S_UFC_STAGE3,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring - Bare-Handed] Let's test your Czerka boxing, Tala.", "", vec![rlink(2)]),
        reply_node("I'll climb the ladder first.", "", vec![]),
        reply_node("Respect, Tala. Let's return to the cantina.", S_UFC_RING_RET, vec![]),
        reply_node("Respect, Tala. Korr is next.", "", vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_GO_T3, vec![]),
    ];
    let mut dlg = wrap_dlg(vec![link(0, S_UFC_IS_T3), rlink(1)], entries, replies);
    dlg.end_conversation = res(S_UFC_ABORT);
    dlg.end_abort = res(S_UFC_ABORT);
    dlg
}

/// 6f. Telos Ladder Bout 4 (Telos Cantina Championship) -- *Crusher Korr* (`pr_tel_korr`, `207tel`).
pub fn build_telos_korr_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Hah! That's the best bout this cantina's seen since the war. The Telos belt is yours, champ--Dantooine, Onderon, and Nar Shaddaa are waiting for you.",
            "pr_tel_kor_win",
            "",
            vec![rlink(3), rlink(2), rlink(0)],
        ),
        voiced_entry(
            "Three straight wins in my house. Not bad for a drifter. Step into the circle--if you can break my guard, the Citadel belt is yours.",
            "pr_tel_kor_hi",
            "",
            vec![link(0, S_UFC_CAN_T4), rlink(1)],
        ),
        voiced_entry(
            "The Citadel Belt is on the line! Come take it if you can!",
            "pr_tel_kor_hi",
            S_UFC_STAGE4,
            vec![rlink(4)],
        ),
    ];
    let replies = vec![
        reply_node("[Enter Dueling Ring - TELOS BELT] Ring the bell, Korr!", "", vec![rlink(2)]),
        reply_node("I'll clear the other challengers first.", "", vec![]),
        reply_node("Honor fighting you, Korr. Back to the cantina!", S_UFC_RING_RET, vec![]),
        reply_node("Honor fighting you, Korr.", "", vec![]),
        reply_node("[Raise Fists - FIGHT!]", S_UFC_GO_T4, vec![]),
    ];
    let mut dlg = wrap_dlg(vec![link(0, S_UFC_IS_T4), rlink(1)], entries, replies);
    dlg.end_conversation = res(S_UFC_ABORT);
    dlg.end_abort = res(S_UFC_ABORT);
    dlg
}

/// 7. Qualifier #2 — *Sera Vane* (`pr_ufc_sera`, Dantooine `601dan`).
pub fn build_sera_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Clean footwork, relentless timing. You've earned the Dantooine Qualifier seal. Vorgath fights like a battering ram--use that speed against him on Nar Shaddaa.",
            "pr_ufc_dan_win",
            "",
            vec![rlink(2)],
        ),
        voiced_entry(
            "No blasters, no sabers, no excuses. Echani combat reads a warrior's true spirit through bare hands alone. Step into the circle when you're ready.",
            "pr_ufc_dan_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Stow Weapons & Fight] Show me Echani unarmed form, Sera.", S_UFC_GO_DAN, vec![]),
        reply_node("Another time.", "", vec![]),
        reply_node("Thank you for the bout, Sera.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_DAN), rlink(1)], entries, replies)
}

/// 8. Qualifier #3 — *Krag the Tusken-Breaker* (`pr_ufc_krag`, Onderon `502ond`).
pub fn build_krag_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Alright, alright--you hit like a speeder bike! Take the Onderon purse and the qualifier token. Go put Vorgath flat on the Nar Shaddaa deck for me!",
            "pr_ufc_ond_win",
            "",
            vec![rlink(2)],
        ),
        voiced_entry(
            "Hah! Another contender thinks they can survive Onderon's bare-knuckle qualifier? Put your weapons away--I broke three Mandalorian shockboxers before breakfast!",
            "pr_ufc_ond_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Stow Weapons & Fight] Step up, Krag. Bare fists only.", S_UFC_GO_OND, vec![]),
        reply_node("I'll pass for now.", "", vec![]),
        reply_node("Count on it, Krag.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_OND), rlink(1)], entries, replies)
}

/// 9. Nar Shaddaa Pit Promoter *Braxo* (`pr_ufc_braxo`, `301nar` East Ring).
pub fn build_braxo_dlg() -> Dlg {
    let entries = vec![
        // E0: Champion celebration!
        voiced_entry(
            "Unbelievable! Vorgath the Breaker is down! Raise your hands, champion--the Nar Shaddaa Championship Purse and the Undisputed Belt are yours!",
            "pr_ufc_brx_win",
            "",
            vec![rlink(3)],
        ),
        // E1: Promoter intro
        voiced_entry(
            "Welcome to the Nar Shaddaa Underground Ring--the headline stage of the Galactic Unarmed Circuit! No blades, no blasters, just bone and grit. Here to watch, or here to challenge Vorgath?",
            "pr_ufc_brx_hi",
            "",
            vec![
                link(0, S_UFC_HAS_Q), // Qualified contender entry
                rlink(1),             // Open wild-card challenge (lets bold players enter immediately too!)
                rlink(2),             // Walk away
            ],
        ),
        // E2: Announcer bell!
        voiced_entry(
            "Ladies, gentlemen, and smugglers of Nar Shaddaa--CLEAR THE DECK! Our headline championship bout starts NOW! Weapons stowed--FIGHT!",
            "pr_ufc_brx_go",
            S_UFC_GO_NAR,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Qualified Contender] I've earned my mark on the outer circuit. Ring the bell for Vorgath!", "", vec![rlink(2)]),
        reply_node("[Wild-Card Challenge] Skip the formalities, Braxo. Put me in the ring with Vorgath right now!", "", vec![rlink(2)]),
        reply_node("Just watching the crowd for now.", "", vec![]),
        reply_node("Good doing business, Braxo.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_NAR), rlink(1)], entries, replies)
}

/// 10. Undisputed Galactic Champion *Vorgath the Breaker* (`pr_ufc_vorgath`, `301nar` East Ring).
pub fn build_vorgath_dlg() -> Dlg {
    let entries = vec![
        voiced_entry(
            "Ha... a true warrior's strike. Take the belt and my championship gauntlets, exile. The Nar Shaddaa ring has a worthy champion.",
            "pr_ufc_vrg_win",
            "",
            vec![rlink(2)],
        ),
        voiced_entry(
            "So you fought your way across the galaxy to stand in my ring. Good. I was getting tired of breaking amateurs. Raise your fists.",
            "pr_ufc_vrg_hi",
            "",
            vec![rlink(0), rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Stow Weapons & Fight] Show me why they call you the Breaker, Vorgath.", S_UFC_GO_NAR, vec![]),
        reply_node("I'll return when I'm ready.", "", vec![]),
        reply_node("You fought with honor, Vorgath.", "", vec![]),
    ];
    wrap_dlg(vec![link(0, S_UFC_IS_NAR), rlink(1)], entries, replies)
}

// --- Offline Verification Tests ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Runner;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn minimal_runner(module_name: &str) -> Runner {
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
        pc.player_created = 1;
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.object.max_hp = 200;
        pc.object.current_hp = 200;
        pc.current_hit_points_read = 200;
        pc.object.area = area_id;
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

    fn assert_valid_dlg(name: &str, dlg: &Dlg) {
        assert!(dlg.ok, "{name}: dlg.ok must be true");
        assert!(!dlg.starting.is_empty(), "{name}: must have at least one start link");
        for s in &dlg.starting {
            assert!((s.index as usize) < dlg.entries.len(), "{name}: start index out of bounds");
            let active = String::from_utf8_lossy(&s.active);
            assert!(active.trim_end_matches('\0').len() <= 16, "{name}: start active >16 bytes");
        }
        for (ei, e) in dlg.entries.iter().enumerate() {
            let vo = String::from_utf8_lossy(&e.sound);
            let vo = vo.trim_end_matches('\0');
            assert!(vo.len() <= 16, "{name} E{ei}: VO resref >16 bytes: {vo}");
            // Rule 10 clean empty-sound staged entries: Jax Vorn E6 (Party Relay rules -> pr_w6_ufc_09)
            // and Tala E0 (synced to "Crusher Korr" per Entry #178 Major #1; no untracked legacy mismatch).
            if (name == DLG_TEL_ANN && ei == 6) || (name == DLG_TEL_TALA && ei == 0) {
                assert!(vo.is_empty(), "{name} E{ei}: Rule 10 staged entry must have empty sound");
                assert_eq!(e.no_vo, 1, "{name} E{ei}: Rule 10 staged entry must have no_vo == 1");
                assert_eq!(e.sound_exists, 0, "{name} E{ei}: Rule 10 staged entry must have sound_exists == 0");
            } else {
                assert!(!vo.is_empty(), "{name} E{ei}: every Phase A NPC entry must be voiced!");
                assert_eq!(e.no_vo, 0, "{name} E{ei}: voiced entry must have no_vo == 0");
                assert_eq!(e.sound_exists, 1, "{name} E{ei}: voiced entry must have sound_exists == 1");
            }
            for l in &e.links {
                assert!((l.index as usize) < dlg.replies.len(), "{name} E{ei}: reply link out of bounds");
            }
        }
        for (ri, r) in dlg.replies.iter().enumerate() {
            let sc = String::from_utf8_lossy(&r.script);
            assert!(sc.trim_end_matches('\0').len() <= 16, "{name} R{ri}: script >16 bytes");
            for l in &r.links {
                assert!((l.index as usize) < dlg.entries.len(), "{name} R{ri}: entry link out of bounds");
            }
        }
    }

    #[test]
    fn all_phase_a_dialogues_are_valid_and_fully_voiced() {
        let dlgs: [(&str, Dlg); 18] = [
            (DLG_HOLONET, build_holonet_dlg()),
            (DLG_VEXXA, build_vexxa_dlg()),
            (DLG_DARO, build_daro_dlg()),
            (DLG_KORR, build_korr_dlg()),
            (DLG_PICKPOCK, build_pickpocket_dlg()),
            (DLG_TORV, build_torv_dlg()),
            (DLG_TEL_ANN, build_telos_announcer_dlg()),
            (DLG_TEL_VEXX, build_telos_vexx_dlg()),
            (DLG_TEL_TALA, build_telos_tala_dlg()),
            (DLG_TEL_KORR, build_telos_korr_dlg()),
            (DLG_ANN_INTRO1, build_announcer_intro_dlg("pr_ufc_ann_06", AnnouncerCue::IntroTorv.line(), S_UFC_FIGHT1)),
            (DLG_ANN_INTRO2, build_announcer_intro_dlg("pr_ufc_ann_07", AnnouncerCue::IntroVexx.line(), S_UFC_FIGHT2)),
            (DLG_ANN_INTRO3, build_announcer_intro_dlg("pr_ufc_ann_08", AnnouncerCue::IntroTala.line(), S_UFC_FIGHT3)),
            (DLG_ANN_INTRO4, build_announcer_intro_dlg("pr_ufc_ann_09", AnnouncerCue::IntroKorr.line(), S_UFC_FIGHT4)),
            (DLG_SERA, build_sera_dlg()),
            (DLG_KRAG, build_krag_dlg()),
            (DLG_BRAXO, build_braxo_dlg()),
            (DLG_VORGATH, build_vorgath_dlg()),
        ];
        for (name, dlg) in &dlgs {
            assert_valid_dlg(name, dlg);
        }
        for tpl in [
            TPL_HOLONET, TPL_STALL_SPICE, TPL_STALL_ARMS, TPL_ARCH, TPL_CRATES, TPL_PYLON,
            TPL_TEL_RING_ROOM, TPL_RING_DOOR, TPL_RING_SCREEN, TPL_DOJO_BOOKCASE,
        ] {
            assert!(tpl.len() <= 16 && tpl.is_ascii(), "Template ResRef {tpl} exceeds 16-byte Odyssey CResRef limit");
        }
        for g in [
            GLOBAL_HN_VISITED, GLOBAL_NAR_PICKPOCK, GLOBAL_UFC_TEL, GLOBAL_UFC_TEL_TIER,
            GLOBAL_UFC_DAN, GLOBAL_UFC_OND, GLOBAL_UFC_NAR, GLOBAL_UFC_RANK,
            GLOBAL_UFC_RLY_MASK, GLOBAL_UFC_DOJO_IDX,
        ] {
            assert!(g.len() <= 21, "Global {g} exceeds 21-byte GLOBALVARS.res limit");
        }
        // Verify Jax Vorn E0..=E5 & E7 bind live Orpheus-3B `pr_ufc_ann_*` clips with exact
        // verbatim subtitles, while E6 (Party Relay rules) stays staged Rule 10 empty-sound!
        let ann_dlg = build_telos_announcer_dlg();
        let expected_ann: [(&str, &str); 8] = [
            ("pr_ufc_ann_12", AnnouncerCue::ChampionCrown.line()),
            ("pr_ufc_ann_01", AnnouncerCue::LobbyWelcome.line()),
            ("pr_ufc_ann_06", AnnouncerCue::IntroTorv.line()),
            ("pr_ufc_ann_07", AnnouncerCue::IntroVexx.line()),
            ("pr_ufc_ann_08", AnnouncerCue::IntroTala.line()),
            ("pr_ufc_ann_09", AnnouncerCue::IntroKorr.line()),
            ("", DOJO_RELAY_RULES_LINE),
            ("pr_ufc_ann_04", AnnouncerCue::RelayTeaser.line()),
        ];
        assert_eq!(ann_dlg.entries.len(), expected_ann.len());
        for (ei, (e, &(exp_vo, exp_text))) in ann_dlg.entries.iter().zip(expected_ann.iter()).enumerate() {
            let vo = String::from_utf8_lossy(&e.sound);
            let vo = vo.trim_end_matches('\0');
            assert_eq!(vo, exp_vo, "Jax Vorn E{ei} VO mismatch");
            let entry_txt = e
                .text
                .as_ref()
                .and_then(|lt| lt.strings.first())
                .map(|s| String::from_utf8_lossy(&s.1).into_owned())
                .unwrap_or_default();
            assert_eq!(entry_txt, exp_text, "Jax Vorn E{ei} verbatim subtitle mismatch");
        }
        // Verify direct fighter-NPC `[Raise Fists - FIGHT!]` replies invoke `S_UFC_GO_TEL/T2..T4`
        // (playing `pr_ufc_ann_06..09` once) while Jax Vorn R5..R8 invoke `S_UFC_FIGHT1..4`
        // (playing `pr_ufc_ann_03` BoutOpening with zero double-play after E2..E5)!
        let reply_script = |dlg: &Dlg, ri: usize| -> String {
            String::from_utf8_lossy(&dlg.replies[ri].script)
                .trim_end_matches('\0')
                .to_string()
        };
        assert_eq!(reply_script(&build_torv_dlg(), 4), S_UFC_GO_TEL);
        assert_eq!(reply_script(&build_telos_vexx_dlg(), 4), S_UFC_GO_T2);
        assert_eq!(reply_script(&build_telos_tala_dlg(), 4), S_UFC_GO_T3);
        assert_eq!(reply_script(&build_telos_korr_dlg(), 4), S_UFC_GO_T4);
        assert_eq!(reply_script(&ann_dlg, 5), S_UFC_FIGHT1);
        assert_eq!(reply_script(&ann_dlg, 6), S_UFC_FIGHT2);
        assert_eq!(reply_script(&ann_dlg, 7), S_UFC_FIGHT3);
        assert_eq!(reply_script(&ann_dlg, 8), S_UFC_FIGHT4);
    }

    #[test]
    fn telos_cantina_dueling_ring_full_4_fighter_ladder_and_return() {
        let mut r = minimal_runner("207tel");
        assert!(ensure_module_spawns(&mut r) >= 9);
        assert!(find_creature_by_tag(&r, TAG_TEL_ANN).is_some());
        assert!(find_creature_by_tag(&r, TAG_TORV).is_some());
        assert!(find_creature_by_tag(&r, TAG_TEL_VEXX).is_some());
        assert!(find_creature_by_tag(&r, TAG_TEL_TALA).is_some());
        assert!(find_creature_by_tag(&r, TAG_TEL_KORR).is_some());
        assert!(find_placeable_by_tag(&r, b"pr_tel_ring_rm").is_some());
        assert!(find_door_by_tag(&r, TAG_TEL_RING_DOOR).is_some());
        assert!(find_placeable_by_tag(&r, TAG_TEL_RING_ENTRY).is_none());
        assert!(find_placeable_by_tag(&r, TAG_TEL_RING_EXIT).is_none());
        assert!(find_placeable_by_tag(&r, b"pr_ring_scr_1").is_some());
        assert!(find_placeable_by_tag(&r, TAG_HOLONET).is_none());

        // Step through the North Swoop Lounge doorway into the adjoining Dueling Ring Hall!
        let exile = crate::disturbances::exile_pc(&r).unwrap();
        assert!(run_custom_object_script(&mut r, S_OBJ_RING_ENTRY, 0));
        let p_land = r.creature_of(exile).unwrap().data.object.position();
        assert!((p_land[0] - TEL_RING_ENTRY_LAND[0]).abs() < 0.05);

        // Stage & fight Bout 1 (Torv) -> Exile & Torv stand on central ring marks!
        let torv = find_creature_by_tag(&r, TAG_TORV).unwrap();
        run_custom_dialogue_script(&mut r, S_UFC_STAGE1, torv);
        let p_in_ring = r.creature_of(exile).unwrap().data.object.position();
        assert!((p_in_ring[0] - TEL_RING_PC[0]).abs() < 0.05);
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, torv);
        assert!(active_solo_ring_bout_in_server(&r.server));
        assert!(try_yield_unarmed_fighter(&mut r, torv));
        assert_eq!(telos_ladder_tier(&r), 1);

        // Bout 2 (Vexx) via Jax Vorn's in-dialogue E3 -> S_UFC_STAGE2 -> S_UFC_FIGHT2 turns Vexx hostile!
        let vexx = find_creature_by_tag(&r, TAG_TEL_VEXX).unwrap();
        run_custom_dialogue_script(&mut r, S_UFC_STAGE2, vexx);
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT2, vexx);
        assert_eq!(r.creature_of(vexx).unwrap().data.stats.faction, FACTION_HOSTILE_1);
        assert!(active_solo_ring_bout_in_server(&r.server));
        assert!(try_yield_unarmed_fighter(&mut r, vexx));
        assert_eq!(telos_ladder_tier(&r), 2);

        // Finish Bouts 3 & 4 (Tala -> Korr)
        for (tier, (stage_sc, fight_sc, tag)) in [
            (3u8, (S_UFC_STAGE3, S_UFC_FIGHT3, TAG_TEL_TALA)),
            (4u8, (S_UFC_STAGE4, S_UFC_FIGHT4, TAG_TEL_KORR)),
        ] {
            let fid = find_creature_by_tag(&r, tag).unwrap();
            run_custom_dialogue_script(&mut r, stage_sc, fid);
            run_custom_dialogue_script(&mut r, fight_sc, fid);
            assert!(try_yield_unarmed_fighter(&mut r, fid));
            assert_eq!(telos_ladder_tier(&r), tier);
        }
        assert!(!active_solo_ring_bout_in_server(&r.server));
        assert!(r.server.party.journal_toasts.iter().any(|(p, st)| p == JRL_UFC_CIRCUIT && *st == 10));
        // Return to Cantina Swoop Lounge
        return_from_telos_dueling_ring(&mut r);
        let p_back = r.creature_of(exile).unwrap().data.object.position();
        assert!((p_back[0] - TEL_CANTINA_RETURN[0]).abs() < 0.05);
    }

    #[test]
    fn nar_shaddaa_spawns_bazaar_pickpocket_shops_and_championship_ring_idempotently() {
        let mut runner = minimal_runner("301nar");
        let first = ensure_module_spawns(&mut runner);
        assert!(first >= 24, "Expected full 301nar Bazaar + Arena spawn count, got {first}");
        // Verify idempotency on second call (no duplicate entities created).
        let before_count = runner.server.area.as_ref().unwrap().list.len();
        let _ = ensure_module_spawns(&mut runner);
        let after_count = runner.server.area.as_ref().unwrap().list.len();
        assert_eq!(before_count, after_count, "ensure_module_spawns must be idempotent");
        assert!(find_placeable_by_tag(&runner, TAG_HOLONET).is_none());
        assert!(find_creature_by_tag(&runner, TAG_VEXXA).is_some());
        assert!(find_creature_by_tag(&runner, TAG_DARO).is_some());
        assert!(find_creature_by_tag(&runner, TAG_KORR).is_some());
        assert!(find_creature_by_tag(&runner, TAG_PICKPOCK).is_some());
        assert!(find_creature_by_tag(&runner, TAG_BRAXO).is_some());
        assert!(find_creature_by_tag(&runner, TAG_VORGATH).is_some());
        assert!(find_store_by_tag(&runner, STORE_VEXXA.as_bytes()).is_some());
        assert!(find_store_by_tag(&runner, STORE_DARO.as_bytes()).is_some());
        assert!(find_store_by_tag(&runner, STORE_KORR.as_bytes()).is_some());
        assert!(!module_lights("301nar").is_empty());
    }

    #[test]
    fn pickpocket_supports_light_dark_and_undivided_resolutions() {
        // Light Side
        {
            let mut r = minimal_runner("301nar");
            ensure_module_spawns(&mut r);
            let pikk = find_creature_by_tag(&r, TAG_PICKPOCK).unwrap();
            run_custom_dialogue_script(&mut r, S_PK_ACT_LS, pikk);
            assert_eq!(get_global(&r, GLOBAL_NAR_PICKPOCK), PICKPOCK_LIGHT);
            assert_eq!(run_custom_dialogue_script(&mut r, S_PK_IS_LS, pikk), Some(Some(1)));
        }
        // Dark Side (Force Choke -> EffectDeath)
        {
            let mut r = minimal_runner("301nar");
            ensure_module_spawns(&mut r);
            let pikk = find_creature_by_tag(&r, TAG_PICKPOCK).unwrap();
            run_custom_dialogue_script(&mut r, S_PK_ACT_DS, pikk);
            assert_eq!(get_global(&r, GLOBAL_NAR_PICKPOCK), PICKPOCK_DARK);
            assert_eq!(r.creature_of(pikk).unwrap().data.object.current_hit_points(), 0);
        }
        // Undivided (Force Persuade -> credits returned + Undivided point + center-pull toward 50)
        {
            let mut r = minimal_runner("301nar");
            ensure_module_spawns(&mut r);
            let exile = crate::disturbances::exile_pc(&r).unwrap();
            if let Some(Thing::Creature(c)) =
                r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile))
            {
                c.data.stats.good_evil = 80;
            }
            let pikk = find_creature_by_tag(&r, TAG_PICKPOCK).unwrap();
            run_custom_dialogue_script(&mut r, S_PK_ACT_UND, pikk);
            assert_eq!(get_global(&r, GLOBAL_NAR_PICKPOCK), PICKPOCK_UNDIVIDED);
            assert_eq!(get_global(&r, GLOBAL_UNDIVIDED_PTS), 1);
            assert_eq!(
                r.creature_of(exile).unwrap().data.stats.good_evil,
                76,
                "phase_a Undivided award must pull alignment toward center 50"
            );
            assert_eq!(run_custom_dialogue_script(&mut r, S_PK_IS_UND, pikk), Some(Some(1)));
        }
    }

    #[test]
    fn unarmed_circuit_stows_weapons_yields_non_lethally_and_unlocks_holonet_flash() {
        let mut r = minimal_runner("301nar");
        ensure_module_spawns(&mut r);
        let exile = crate::disturbances::exile_pc(&r).unwrap();
        // Equip a mock saber in main hand so we verify safe stowing without loss.
        let saber_id = r.server.ids.allocate(false);
        let mut saber = tsl_world::Item::new(saber_id);
        saber.object.tag = b"test_saber".to_vec();
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.equipment.push((SLOT_RIGHTWEAPON, saber));
        }

        let vorgath = find_creature_by_tag(&r, TAG_VORGATH).unwrap();
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_IS_WIN, vorgath), Some(Some(0)));

        // Start headline bout -> weapon stowed into party.items, Vorgath becomes HOSTILE_1!
        run_custom_dialogue_script(&mut r, S_UFC_GO_NAR, vorgath);
        assert!(r.server.party.items.iter().any(|it| it.object.tag == b"test_saber"));
        assert_eq!(r.creature_of(vorgath).unwrap().data.stats.faction, FACTION_HOSTILE_1);

        // Defeat Vorgath -> yields non-lethally, awards Championship Belt + Gauntlets, unlocks HoloNet Flash!
        let xp0 = r.creature_of(exile).unwrap().data.stats.experience;
        let gold0 = r.creature_of(exile).unwrap().data.gold;
        assert!(try_yield_unarmed_fighter(&mut r, vorgath));
        assert_eq!(r.creature_of(vorgath).unwrap().data.stats.faction, FACTION_STANDARD_NEUTRAL);
        assert!(r.creature_of(vorgath).unwrap().data.object.current_hit_points() > 0);
        assert_eq!(get_global(&r, GLOBAL_UFC_NAR), UFC_NAR_CHAMPION);
        assert_eq!(get_global(&r, GLOBAL_UFC_RANK), 1);
        assert_eq!(r.creature_of(exile).unwrap().data.stats.experience, xp0 + 100);
        assert_eq!(r.creature_of(exile).unwrap().data.gold, gold0 + 5000);
        assert_eq!(run_custom_dialogue_script(&mut r, S_HN_IS_WIN, vorgath), Some(Some(1)));
    }

    #[test]
    fn unarmed_dueling_ring_xp_tiers_match_swoop_racing_with_purses_untouched() {
        let cases: &[(&str, &[u8], u32, u32)] = &[
            ("207tel", TAG_TORV, 25, 500),
            ("207tel", TAG_TEL_VEXX, 50, 650),
            ("207tel", TAG_TEL_TALA, 75, 850),
            ("207tel", TAG_TEL_KORR, 100, 1500),
            ("601dan", TAG_SERA, 75, 750),
            ("502ond", TAG_KRAG, 100, 1200),
            ("301nar", TAG_VORGATH, 100, 5000),
        ];
        for &(module, tag, expected_xp, expected_gold) in cases {
            let mut r = minimal_runner(module);
            ensure_module_spawns(&mut r);
            let exile = crate::disturbances::exile_pc(&r).unwrap();
            let fighter = find_creature_by_tag(&r, tag)
                .unwrap_or_else(|| panic!("{module}: missing fighter {}", String::from_utf8_lossy(tag)));
            let xp0 = r.creature_of(exile).unwrap().data.stats.experience;
            let gold0 = r.creature_of(exile).unwrap().data.gold;

            assert!(try_yield_unarmed_fighter(&mut r, fighter));
            assert_eq!(
                r.creature_of(exile).unwrap().data.stats.experience - xp0,
                expected_xp,
                "{module}/{} must award exactly {expected_xp} XP",
                String::from_utf8_lossy(tag)
            );
            assert_eq!(
                r.creature_of(exile).unwrap().data.gold - gold0,
                expected_gold,
                "{module}/{} must keep exact {expected_gold} credit purse",
                String::from_utf8_lossy(tag)
            );

            // Rematch must not double-award XP or credits!
            assert!(try_yield_unarmed_fighter(&mut r, fighter));
            assert_eq!(r.creature_of(exile).unwrap().data.stats.experience - xp0, expected_xp);
            assert_eq!(r.creature_of(exile).unwrap().data.gold - gold0, expected_gold);
        }
    }

    #[test]
    fn dantooine_601dan_has_no_landing_pad_holoterminals_and_places_tough_non_handmaiden_sera_outside_khoonda() {
        let mut r = minimal_runner("601dan");
        let spawned = ensure_module_spawns(&mut r);
        assert_eq!(
            spawned, 4,
            "601dan must spawn only Sera Vane, Republic Logistics Lt. Maris Tane, and Khoonda political factors, zero landing-pad holoterminals"
        );
        assert!(
            find_placeable_by_tag(&r, TAG_HOLONET).is_none(),
            "601dan landing pad must NOT contain a HoloNet terminal"
        );
        let sera_id = find_creature_by_tag(&r, TAG_SERA).expect("Sera Vane spawned on 601dan");
        let sera = r.creature_of(sera_id).unwrap();
        assert_ne!(sera.data.stats.appearance_type, 454, "Sera Vane must NEVER use Handmaiden model 454");
        assert_eq!(sera.data.stats.appearance_type, APP_SERA_VANE);
        let pos = sera.data.object.position();
        assert!(
            (pos[0] - DAN_SERA_POS[0]).abs() < 0.05
                && (pos[1] - DAN_SERA_POS[1]).abs() < 0.05
                && (pos[2] - DAN_SERA_POS[2]).abs() < 0.05,
            "Sera Vane must stand outside Khoonda at {DAN_SERA_POS:?}, got {pos:?}"
        );
        assert!(sera.data.object.max_hp >= 580, "Sera Vane must be a tough martial arts opponent");
    }

    #[test]
    fn all_modules_omit_and_purge_legacy_holonet_terminals() {
        let has_holonet = |runner: &Runner| {
            runner.server.area.as_ref().unwrap().list.iter().any(|&oid| {
                matches!(
                    runner.server.area.as_ref().unwrap().get(oid),
                    Some(Thing::Placeable(p))
                        if p.object.tag.eq_ignore_ascii_case(TAG_HOLONET)
                            || p.template
                                .split(|&b| b == 0)
                                .next()
                                .unwrap_or(&[])
                                .eq_ignore_ascii_case(TPL_HOLONET.as_bytes())
                )
            })
        };
        assert!(module_lights("003ebo").is_empty());
        for module in ["003ebo", "201tel", "202tel", "207tel", "301nar", "502ond", "601dan"] {
            let mut r = minimal_runner(module);
            let _ = ensure_module_spawns(&mut r);
            assert!(
                !has_holonet(&r) && find_placeable_by_tag(&r, TAG_HOLONET).is_none(),
                "{module} must not spawn pr_holonet_term"
            );

            // Legacy save containing a baked HoloNet terminal is purged unconditionally on load.
            spawn_placeable(
                &mut r,
                "pr_holonet_term",
                TPL_HOLONET,
                "HoloNet News Terminal",
                PLC_APP_COMP_PANEL,
                [12.4, -22.2, 1.800],
                1.05,
                true,
                S_OBJ_HOLONET_USE,
                DLG_HOLONET,
            );
            assert!(has_holonet(&r), "{module}: seeded legacy terminal");
            let _ = ensure_module_spawns(&mut r);
            assert!(
                !has_holonet(&r) && find_placeable_by_tag(&r, TAG_HOLONET).is_none(),
                "legacy pr_holonet_term in {module} must be purged on area load"
            );
        }
    }

    #[test]
    fn telos_octagon_cage_walkmesh_legacy_migration_and_fighter_toughness() {
        // 1. Verify legacy save migration: purges old static `pr_tel_ring_en`/`pr_tel_ring_ex`
        //    placeables, ensures the single flush bidirectional `DOR_TEL14` door (`pr_tel_ring_dr`),
        //    relocates `pr_tel_ring_rm` + NPCs + Exile + trapped companions cleanly, and upgrades
        //    old lower-HP fighters to `#409` toughness!
        let mut r = minimal_runner("207tel");
        ensure_module_spawns(&mut r);
        let exile = crate::disturbances::exile_pc(&r).unwrap();

        // Seed legacy static `pr_tel_ring_en` & `pr_tel_ring_ex` placeables plus legacy coords
        // and save-loaded `StaticBox` + `.pwk` carrier collision like pre-overhaul saves (`Game19`)!
        let legacy_center = [28.5f32, -2.5, TEL_RING_Z];
        let legacy_torv = [24.2f32, -5.8, TEL_RING_Z];
        let rm_id = find_placeable_by_tag(&r, b"pr_tel_ring_rm").unwrap();
        let en_id = spawn_placeable(
            &mut r,
            "pr_tel_ring_en",
            TPL_RING_DOOR,
            "Enter Telos Dueling Ring",
            PLC_APP_COMP_PANEL,
            [28.75, -20.85, TEL_RING_Z],
            PI,
            true,
            S_OBJ_RING_ENTRY,
            "",
        );
        let ex_id = spawn_placeable(
            &mut r,
            "pr_tel_ring_ex",
            TPL_RING_DOOR,
            "Exit to Cantina Swoop Lounge",
            PLC_APP_COMP_PANEL,
            [28.5, -10.35, TEL_RING_Z],
            0.0,
            true,
            S_OBJ_RING_EXIT,
            "",
        );
        {
            let area = r.server.area.as_mut().unwrap();
            area.set_position(ObjectId(rm_id), legacy_center.map(f32::to_bits), false);
            for pid in [rm_id, ex_id, en_id] {
                area.statics.push(tsl_walkmesh::StaticBox {
                    id: pid,
                    min: [27.9, -10.8, TEL_RING_Z - 0.5],
                    max: [29.1, -9.65, TEL_RING_Z + 1.5],
                });
                area.walkmeshes.insert(ObjectId(pid), crate::area::ObjectWalkmesh::Placeable(None));
            }
        }
        for (tag, old_pos, old_hp, old_ac) in [
            (TAG_TORV, legacy_torv, 150u32, 3u8),
            (TAG_TEL_VEXX, [32.8, -5.8, TEL_RING_Z], 180, 4),
            (TAG_TEL_TALA, [32.8, 0.8, TEL_RING_Z], 210, 5),
            (TAG_TEL_KORR, [24.2, 0.8, TEL_RING_Z], 260, 6),
        ] {
            let cid = find_creature_by_tag(&r, tag).unwrap();
            teleport_creature(&mut r, cid, old_pos, 0.0);
            if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(cid)) {
                c.data.object.max_hp = old_hp;
                c.data.object.current_hp = old_hp;
                c.data.stats.natural_ac = old_ac;
                c.data.stats.rules.classes[0].level = 5;
            }
        }
        // Place Exile at legacy `[27.468, -12.078, 10.20]` (exact `Game19` saved position!)
        teleport_creature(&mut r, exile, [27.468, -12.078, TEL_RING_Z], 0.0);

        let mut add_party_npc = |tag: &[u8], pos: [f32; 3]| -> u32 {
            let cid = r.server.ids.allocate(false);
            let mut npc = tsl_world::Creature::new(cid);
            npc.object.tag = tag.to_vec();
            npc.object.set_position(pos.map(f32::to_bits), false);
            npc.party_member = 1;
            r.server.register_creature(npc, None);
            r.server.party.creatures.push(cid.0);
            cid.0
        };
        let kreia = add_party_npc(b"kreia", [27.5, -10.5, TEL_RING_Z]);
        let atton = add_party_npc(b"atton", [29.5, -11.0, TEL_RING_Z]);
        let t3_cantina_pos = [22.0f32, -25.0, TEL_RING_Z];
        let t3 = add_party_npc(b"t3m4", t3_cantina_pos);

        migrate_legacy_207tel_ring_objects(&mut r);

        // Legacy static teleport placeables MUST be completely purged; single real `DOR_TEL14` door
        // MUST exist flush at `TEL_RING_DOOR_POS`, unlocked and non-static!
        assert!(find_placeable_by_tag(&r, TAG_TEL_RING_ENTRY).is_none(), "legacy pr_tel_ring_en must be purged");
        assert!(find_placeable_by_tag(&r, TAG_TEL_RING_EXIT).is_none(), "legacy pr_tel_ring_ex must be purged");
        let door_id = find_door_by_tag(&r, TAG_TEL_RING_DOOR).expect("real DOR_TEL14 door pr_tel_ring_dr must exist");
        {
            let area = r.server.area.as_ref().unwrap();
            assert!(!area.statics.iter().any(|s| s.id == rm_id), "StaticBox must be stripped from pr_tel_ring_rm");
            assert!(!area.walkmeshes.contains_key(&ObjectId(rm_id)), "carrier walkmesh must be stripped from pr_tel_ring_rm");
            let Some(Thing::Door(d)) = area.get(ObjectId(door_id)) else { unreachable!() };
            assert_eq!(d.generic_type, TEL_RING_DOOR_GENERIC_TYPE);
            assert_eq!(d.locked, 0);
            assert_eq!(d.is_static, 0);
            let dp = d.object.position();
            assert!((dp[0] - TEL_RING_DOOR_POS[0]).abs() < 0.02 && (dp[1] - TEL_RING_DOOR_POS[1]).abs() < 0.02);
        }

        // Room & Exile migrated cleanly into the connected `[28.80, -12.40]` Octagon Cage!
        let rm_pos = match r.server.area.as_ref().unwrap().get(ObjectId(rm_id)) {
            Some(Thing::Placeable(p)) => p.object.position(),
            _ => unreachable!(),
        };
        assert!((rm_pos[0] - TEL_RING_CENTER[0]).abs() < 0.05 && (rm_pos[1] - TEL_RING_CENTER[1]).abs() < 0.05);
        let pc_pos = r.creature_of(exile).unwrap().data.object.position();
        assert!((pc_pos[0] - TEL_RING_ENTRY_LAND[0]).abs() < 0.05 && (pc_pos[1] - TEL_RING_ENTRY_LAND[1]).abs() < 0.05);

        // Trapped companions rescued cleanly to Swoop Lounge (`y < -20.0`, non-overlapping);
        // Cantina companion (`t3m4`) left untouched!
        let kp = r.creature_of(kreia).unwrap().data.object.position();
        let ap = r.creature_of(atton).unwrap().data.object.position();
        let tp = r.creature_of(t3).unwrap().data.object.position();
        assert!(kp[1] < -20.0 && ap[1] < -20.0, "trapped companions must return to Cantina: kreia={kp:?} atton={ap:?}");
        assert!(((kp[0] - ap[0]).powi(2) + (kp[1] - ap[1]).powi(2)).sqrt() > 0.5, "companions must not stack: kreia={kp:?} atton={ap:?}");
        assert!((tp[0] - t3_cantina_pos[0]).abs() < 0.02 && (tp[1] - t3_cantina_pos[1]).abs() < 0.02);

        // Exile saved ALREADY inside Chamber 1 Lobby (`[27.2, -12.4]`) OR East Octagon east side
        // (`[43.50, -13.50]`, `42.0..43.85`) MUST NOT be falsely ejected!
        for safe_spot in [[27.2f32, -12.4, TEL_RING_Z], [43.50f32, -13.50, TEL_RING_Z]] {
            teleport_creature(&mut r, exile, safe_spot, 0.0);
            if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(door_id)) {
                d.locked = 1;
                d.is_static = 1;
            }
            migrate_legacy_207tel_ring_objects(&mut r);
            let pc_after = r.creature_of(exile).unwrap().data.object.position();
            assert!(
                (pc_after[0] - safe_spot[0]).abs() < 0.02 && (pc_after[1] - safe_spot[1]).abs() < 0.02,
                "Exile saved at valid 2-chamber spot {safe_spot:?} must NOT be yanked back, got {pc_after:?}"
            );
        }
        // Legacy `[28.80, -9.90]` behind Chamber 1's north wall (`Y = -11.2`) IS rescued cleanly!
        teleport_creature(&mut r, exile, [28.80, -9.90, TEL_RING_Z], 0.0);
        migrate_legacy_207tel_ring_objects(&mut r);
        let rescued_behind = r.creature_of(exile).unwrap().data.object.position();
        assert!(
            (rescued_behind[0] - TEL_RING_ENTRY_LAND[0]).abs() < 0.05
                && (rescued_behind[1] - TEL_RING_ENTRY_LAND[1]).abs() < 0.05,
            "legacy save behind Chamber 1 north wall must rescue cleanly, got {rescued_behind:?}"
        );
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "idle cage door must be unlocked after migration");
            assert_eq!(d.is_static, 0, "idle cage door must be non-static after migration");
        }

        // Weapons stowed on bout staging MUST restore unconditionally on yield AND on Jax Vorn exit,
        // and staging must seal the cage door while yield unlocks & opens it!
        let mh_id = r.server.ids.allocate(false);
        let mut mh = tsl_world::Item::new(mh_id);
        mh.object.tag = b"exile_main_saber".to_vec();
        let oh_id = r.server.ids.allocate(false);
        let mut oh = tsl_world::Item::new(oh_id);
        oh.object.tag = b"exile_off_saber".to_vec();
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.equipment.push((SLOT_RIGHTWEAPON, mh));
            c.data.equipment.push((SLOT_LEFTWEAPON, oh));
        }
        let torv0 = find_creature_by_tag(&r, TAG_TORV).unwrap();
        run_custom_dialogue_script(&mut r, S_UFC_STAGE1, torv0);
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().all(|(s, _)| *s != SLOT_RIGHTWEAPON && *s != SLOT_LEFTWEAPON));
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 1, "active cage bout must lock cage door");
            assert_eq!(d.open_state, crate::door::CLOSED, "active cage bout must close cage door");
        }
        return_from_telos_dueling_ring(&mut r);
        let eq = &r.creature_of(exile).unwrap().data.equipment;
        assert!(eq.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id), "mainhand weapon must restore on exit");
        assert!(eq.iter().any(|(s, it)| *s == SLOT_LEFTWEAPON && it.object.id == oh_id), "offhand weapon must restore on exit");
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "exit must unlock cage door");
            assert_ne!(d.open_state, crate::door::CLOSED, "exit must open cage door");
        }

        // All 4 Telos fighters migrated into the Octagon AND upgraded to `#409` HP/level/STR/AC!
        for (tag, home, min_hp, min_lvl, min_str, min_ac) in [
            (TAG_TORV, TEL_RING_TORV_HOME, 200u32, 7u8, 16u8, 5u8),
            (TAG_TEL_VEXX, TEL_RING_VEXX_HOME, 260, 9, 17, 6),
            (TAG_TEL_TALA, TEL_RING_TALA_HOME, 320, 11, 18, 7),
            (TAG_TEL_KORR, TEL_RING_KORR_HOME, 400, 13, 20, 8),
        ] {
            let cid = find_creature_by_tag(&r, tag).unwrap();
            let c = &r.creature_of(cid).unwrap().data;
            let p = c.object.position();
            assert!((p[0] - home[0]).abs() < 0.05 && (p[1] - home[1]).abs() < 0.05);
            assert!(is_inside_telos_ring_octagon(p));
            assert_eq!(c.object.max_hp, min_hp);
            assert_eq!(c.object.current_hp, min_hp);
            assert!(c.stats.rules.classes[0].level >= min_lvl);
            assert!(c.stats.abilities[0] >= min_str);
            assert!(c.stats.natural_ac >= min_ac);
        }

        // 2. Live retail `207tel` stitched cross-room walkmesh (`207tel_1` <-> `pr_tel_ring_room`)
        //    + real bidirectional `DOR_TEL14` blocking/passability + `AIActionOpenDoor` / `CloseDoor`!
        let game = [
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
        .find(|p| p.join("chitin.key").is_file());
        if let Some(game) = game {
            let defs = crate::script::definitions(&game).expect("nwscript defs");
            let server = Server::load_module(&game, "207tel").expect("load 207tel");
            let mut lr = Runner::new(server, defs);
            ensure_module_spawns(&mut lr);
            let live_door_id = find_door_by_tag(&lr, TAG_TEL_RING_DOOR).expect("pr_tel_ring_dr exists in live 207tel");
            let cantina_pt = [28.80f32, -21.20, TEL_RING_Z];
            let ring_pt = [28.80f32, -15.80, TEL_RING_Z];
            {
                let area = lr.server.area.as_ref().unwrap();
                let wm = &area.walkmesh;
                // Verify `pr_tel_ring_room` perimeter edges are chained strictly head-to-tail (Entry #112)!
                let dojo_room = wm
                    .rooms
                    .iter()
                    .find(|rm| rm.model.as_str().eq_ignore_ascii_case("pr_tel_ring_room"))
                    .and_then(|rm| rm.walkmesh.as_ref())
                    .expect("pr_tel_ring_room walkmesh");
                assert_eq!(dojo_room.perimeters, vec![dojo_room.edges.len() as u32]);
                assert!(dojo_room.edges.len() >= 18);
                for idx in 0..dojo_room.edges.len() {
                    let e0 = dojo_room.edges[idx].edge as usize;
                    let e1 = dojo_room.edges[(idx + 1) % dojo_room.edges.len()].edge as usize;
                    let v_end = dojo_room.faces[e0 / 3][((e0 % 3) + 1) % 3];
                    let v_start = dojo_room.faces[e1 / 3][e1 % 3];
                    assert_eq!(v_end, v_start, "perimeter edge {idx} not chained head-to-tail!");
                }
                // Verify Chamber 2 East Octagon (`[39.20, -13.50]`, apothem 4.65 m) walkability & outer wall block!
                for k in 0..8 {
                    let ang = (k as f32) * FRAC_PI_4;
                    let inside = [
                        TEL_OCTAGON_CENTER[0] + 4.40 * ang.cos(),
                        TEL_OCTAGON_CENTER[1] + 4.40 * ang.sin(),
                        TEL_RING_Z + 0.3,
                    ];
                    assert!(
                        wm.position_walkable(inside).unwrap_or(false),
                        "East Octagon angle {} deg at r=4.40m must be walkable",
                        k * 45
                    );
                    if k != 4 {
                        // k=4 (180 deg) opens West into the East Archway! All other 7 sides block at r=5.10 m.
                        let outside = [
                            TEL_OCTAGON_CENTER[0] + 5.10 * ang.cos(),
                            TEL_OCTAGON_CENTER[1] + 5.10 * ang.sin(),
                            TEL_RING_Z + 0.3,
                        ];
                        assert!(
                            !wm.position_walkable(outside).unwrap_or(false),
                            "East Octagon angle {} deg at r=5.10m must be blocked by cage wall",
                            k * 45
                        );
                    }
                }
                // Entire connecting corridor from Cantina (`-21.2`) through doorway (`-19.3`) into Chamber 1 (`-15.8`) is walkable!
                for y in [-21.2f32, -20.4, -20.1, -19.5, -19.3, -18.5, -17.5, -16.5, -15.8] {
                    assert!(
                        wm.position_walkable([28.80, y, TEL_RING_Z + 0.3]).unwrap_or(false),
                        "corridor point [28.80, {y}] must be walkable"
                    );
                }
                // Flanking West/East of South vestibule & north of Chamber 1 (`Y = -10.5`) are blocked!
                for blocked_pt in [
                    [27.0, -19.5, TEL_RING_Z + 0.3],
                    [30.6, -19.5, TEL_RING_Z + 0.3],
                    [28.8, -10.5, TEL_RING_Z + 0.3],
                    [23.5, -15.0, TEL_RING_Z + 0.3],
                ] {
                    assert!(!wm.position_walkable(blocked_pt).unwrap_or(false), "exterior point {blocked_pt:?} must be blocked");
                }
                // Chamber 1 Lobby (`[28.80, -13.85]`) -> East Archway (`[33.60..34.55, -13.85]`) -> East Octagon (`[41.70, -13.85]`):
                // MUST be `DirectLine::Clear` in BOTH directions including continuous 2.8 cm micro-steps!
                let walker = tsl_walkmesh::Walker::new(0, 0.35, 0.5, 1.8);
                let mut hit_info = tsl_walkmesh::WalkHitInfo::new();
                let lobby_arch_start = [28.80f32, -13.85, TEL_RING_Z];
                let oct_arch_end = [41.70f32, -13.85, TEL_RING_Z];
                assert_eq!(
                    crate::direct_line::test_direct_line_hit(area, &walker, lobby_arch_start, oct_arch_end, 0.35, 1.8, &mut hit_info),
                    Ok(tsl_walkmesh::DirectLine::Clear),
                    "East Archway Lobby -> East Octagon must be DirectLine::Clear"
                );
                assert_eq!(
                    crate::direct_line::test_direct_line_hit(area, &walker, oct_arch_end, lobby_arch_start, 0.35, 1.8, &mut hit_info),
                    Ok(tsl_walkmesh::DirectLine::Clear),
                    "East Archway East Octagon -> Lobby must be DirectLine::Clear"
                );
                let mut x = 28.80f32;
                while x < 41.70 {
                    let nx = (x + 0.028).min(41.70);
                    let res = crate::direct_line::test_direct_line_hit(
                        area,
                        &walker,
                        [x, -13.85, TEL_RING_Z],
                        [nx, -13.85, TEL_RING_Z],
                        0.35,
                        1.8,
                        &mut hit_info,
                    );
                    assert_eq!(res, Ok(tsl_walkmesh::DirectLine::Clear), "archway micro-step {x:.3}->{nx:.3} blocked: {hit_info:?}");
                    x = nx;
                }
                // When door is CLOSED: `test_direct_line_hit` MUST be blocked in BOTH directions!
                let fwd_closed = crate::direct_line::test_direct_line_hit(area, &walker, cantina_pt, ring_pt, 0.35, 1.8, &mut hit_info);
                let rev_closed = crate::direct_line::test_direct_line_hit(area, &walker, ring_pt, cantina_pt, 0.35, 1.8, &mut hit_info);
                assert_eq!(fwd_closed, Ok(tsl_walkmesh::DirectLine::Object), "closed DOR_TEL14 must block Cantina -> Ring");
                assert_eq!(rev_closed, Ok(tsl_walkmesh::DirectLine::Object), "closed DOR_TEL14 must block Ring -> Cantina");
            }

            // Open door from CANTINA side (`OPEN_FRONT`) -> MUST be `DirectLine::Clear` BOTH ways,
            // including continuous 2.8 cm slow-walk micro-steps across the doorway width!
            {
                let area = lr.server.area.as_mut().unwrap();
                let state = area.open_door(ObjectId(live_door_id), Some(cantina_pt));
                assert!(matches!(state, Some(crate::door::OPEN_FRONT | crate::door::OPEN_BACK)));
                assert!(area.commit_door(ObjectId(live_door_id)));
                let walker = tsl_walkmesh::Walker::new(0, 0.35, 0.5, 1.8);
                let mut hit_info = tsl_walkmesh::WalkHitInfo::new();
                let fwd_open = crate::direct_line::test_direct_line_hit(area, &walker, cantina_pt, ring_pt, 0.35, 1.8, &mut hit_info);
                let rev_open = crate::direct_line::test_direct_line_hit(area, &walker, ring_pt, cantina_pt, 0.35, 1.8, &mut hit_info);
                assert_eq!(fwd_open, Ok(tsl_walkmesh::DirectLine::Clear), "open DOR_TEL14 must let player walk Cantina -> Ring");
                assert_eq!(rev_open, Ok(tsl_walkmesh::DirectLine::Clear), "open DOR_TEL14 must let player walk Ring -> Cantina");
                for x in [28.0f32, 28.4, 28.8, 29.2, 29.6] {
                    let mut y = -21.2f32;
                    while y < -16.0 {
                        let next_y = (y + 0.028).min(-16.0);
                        let from = [x, y, TEL_RING_Z];
                        let to = [x, next_y, TEL_RING_Z];
                        let res = crate::direct_line::test_direct_line_hit(area, &walker, from, to, 0.35, 1.8, &mut hit_info);
                        assert_eq!(
                            res,
                            Ok(tsl_walkmesh::DirectLine::Clear),
                            "slow-walk micro-step Cantina->Ring failed at x={x:.2}, y={y:.3}->{next_y:.3}: hit={hit_info:?}"
                        );
                        y = next_y;
                    }
                    let mut y = -16.0f32;
                    while y > -21.2 {
                        let next_y = (y - 0.028).max(-21.2);
                        let from = [x, y, TEL_RING_Z];
                        let to = [x, next_y, TEL_RING_Z];
                        let res = crate::direct_line::test_direct_line_hit(area, &walker, from, to, 0.35, 1.8, &mut hit_info);
                        assert_eq!(
                            res,
                            Ok(tsl_walkmesh::DirectLine::Clear),
                            "slow-walk micro-step Ring->Cantina failed at x={x:.2}, y={y:.3}->{next_y:.3}: hit={hit_info:?}"
                        );
                        y = next_y;
                    }
                }
            }

            // Close door, then open from RING side (`OPEN_BACK`) -> MUST ALSO be `DirectLine::Clear` BOTH ways!
            {
                let area = lr.server.area.as_mut().unwrap();
                assert_eq!(area.close_door(ObjectId(live_door_id)), Some(crate::door::CLOSED));
                assert!(area.commit_door(ObjectId(live_door_id)));
                let state = area.open_door(ObjectId(live_door_id), Some(ring_pt));
                assert!(matches!(state, Some(crate::door::OPEN_FRONT | crate::door::OPEN_BACK)));
                assert!(area.commit_door(ObjectId(live_door_id)));
                let walker = tsl_walkmesh::Walker::new(0, 0.35, 0.5, 1.8);
                let mut hit_info = tsl_walkmesh::WalkHitInfo::new();
                assert_eq!(
                    crate::direct_line::test_direct_line_hit(area, &walker, cantina_pt, ring_pt, 0.35, 1.8, &mut hit_info),
                    Ok(tsl_walkmesh::DirectLine::Clear),
                    "Ring-opened DOR_TEL14 must be passable Cantina -> Ring"
                );
                assert_eq!(
                    crate::direct_line::test_direct_line_hit(area, &walker, ring_pt, cantina_pt, 0.35, 1.8, &mut hit_info),
                    Ok(tsl_walkmesh::DirectLine::Clear),
                    "Ring-opened DOR_TEL14 must be passable Ring -> Cantina"
                );
            }

            // Test real `AIActionOpenDoor` & `AIActionCloseDoor` from BOTH Cantina and Ring sides!
            let pc_id = lr.server.ids.allocate(false);
            let mut pc = tsl_world::Creature::new(pc_id);
            pc.object.tag = b"exile_test_pc".to_vec();
            pc.object.max_hp = 140;
            pc.object.current_hp = 140;
            pc.current_hit_points_read = 140;
            pc.stats.is_pc = 1;
            pc.player_created = 1;
            pc.party_member = 1;
            pc.commandable = 1;
            pc.stats.movement_rate = 3;
            lr.server.register_creature(pc, None);
            lr.server.ai.set_level(pc_id.0, 4);
            lr.server.party.creatures.push(pc_id.0);
            lr.server.party.controlled = Some(pc_id.0);
            let st = lr.server.state_mut(pc_id.0);
            st.spawned = true;
            st.commandable = true;

            for (label, start_pos) in [("Cantina side", cantina_pt), ("Ring side", [28.80f32, -17.80, TEL_RING_Z])] {
                // Reset door closed
                let area = lr.server.area.as_mut().unwrap();
                let _ = area.close_door(ObjectId(live_door_id));
                area.commit_door(ObjectId(live_door_id));
                teleport_creature(&mut lr, pc_id.0, start_pos, if start_pos[1] < -19.5 { FRAC_PI_2 } else { -FRAC_PI_2 });
                let use_rng = lr.use_range(pc_id.0, live_door_id);
                let in_rng = lr.in_use_range(pc_id.0, live_door_id, 0.0);

                lr.queue_mut(pc_id.0).add(
                    tsl_nwscript::commands::actions::kind::OPEN_DOOR,
                    0x7201,
                    vec![crate::actions::Param::Object(live_door_id), crate::actions::Param::Int(0)],
                );
                let mut quiet = crate::script::Quiet;
                for _ in 0..40 {
                    lr.frame(100_000, &mut quiet);
                    if let Some(Thing::Door(d)) = lr.server.area.as_ref().unwrap().get(ObjectId(live_door_id))
                        && d.open_state != crate::door::CLOSED
                    {
                        break;
                    }
                }
                let Some(Thing::Door(d)) = lr.server.area.as_ref().unwrap().get(ObjectId(live_door_id)) else { unreachable!() };
                assert_ne!(
                    d.open_state,
                    crate::door::CLOSED,
                    "{label}: AIActionOpenDoor must open and commit pr_tel_ring_dr! cur_open={} anim={:#x} use_rng={use_rng:?} in_rng={in_rng} pc_pos={:?} q={:?}",
                    d.current_open_state,
                    d.object.animation,
                    lr.creature_of(pc_id.0).map(|c| c.data.object.position()),
                    lr.server.state(pc_id.0).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()),
                );

                // Close it right back from the SAME side via real `AIActionCloseDoor`!
                lr.queue_mut(pc_id.0).add(
                    tsl_nwscript::commands::actions::kind::CLOSE_DOOR,
                    0x7202,
                    vec![crate::actions::Param::Object(live_door_id), crate::actions::Param::Int(0)],
                );
                for _ in 0..40 {
                    lr.frame(100_000, &mut quiet);
                    if let Some(Thing::Door(d)) = lr.server.area.as_ref().unwrap().get(ObjectId(live_door_id))
                        && d.open_state == crate::door::CLOSED
                    {
                        break;
                    }
                }
                let Some(Thing::Door(d)) = lr.server.area.as_ref().unwrap().get(ObjectId(live_door_id)) else { unreachable!() };
                assert_eq!(
                    d.open_state,
                    crate::door::CLOSED,
                    "{label}: AIActionCloseDoor must close and commit pr_tel_ring_dr! cur_open={} anim={:#x}",
                    d.current_open_state,
                    d.object.animation,
                );
            }
        }

        // 3. Verify Jax Vorn ALWAYS offers Cantina exit on both E0 & E1, Force powers are blocked
        //    in Classic Combat during an active Unarmed Ring Bout, yielding unlocks/opens the door
        //    & restores stowed weapons, and ring chamber lights stay moody/low-luminance.
        let ann_dlg = build_telos_announcer_dlg();
        let exit_reply_idx = ann_dlg
            .replies
            .iter()
            .position(|rep| {
                let sc = String::from_utf8_lossy(&rep.script);
                sc.trim_end_matches('\0') == S_UFC_RING_RET
            })
            .expect("Jax Vorn must offer S_UFC_RING_RET exit reply") as u32;
        assert!(ann_dlg.entries[0].links.iter().any(|l| l.index == exit_reply_idx));
        assert!(ann_dlg.entries[1].links.iter().any(|l| l.index == exit_reply_idx));

        let torv = find_creature_by_tag(&r, TAG_TORV).unwrap();
        assert!(!is_unarmed_ring_bout(&r));
        run_custom_dialogue_script(&mut r, S_UFC_STAGE1, torv);
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, torv);
        assert!(is_unarmed_ring_bout(&r));
        assert_eq!(crate::cast::add_cast_spell_actions(&mut r, exile, &[0u32; 18]), 0);
        assert!(try_yield_unarmed_fighter(&mut r, torv));
        assert!(!is_unarmed_ring_bout(&r));
        // Yielding MUST immediately restore Exile's stowed weapons AND unlock/open the cage door!
        let eq_after_yield = &r.creature_of(exile).unwrap().data.equipment;
        assert!(eq_after_yield.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id));
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "yield must unlock cage door");
            assert_ne!(d.open_state, crate::door::CLOSED, "yield must open cage door");
        }

        // Losing an Unarmed Ring Bout (`abort_unarmed_ring_bout_on_ko`) relays through conscious
        // companions (Exile -> Kreia -> Atton) and on final squad KO clamps everyone to 1 HP,
        // stands down the hostile fighter cleanly, restores stowed weapons, and unlocks/opens `pr_tel_ring_dr`!
        run_custom_dialogue_script(&mut r, S_UFC_STAGE1, torv);
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, torv);
        assert!(is_unarmed_ring_bout(&r));
        let mut ko_rounds = 0u8;
        while is_unarmed_ring_bout(&r) && ko_rounds < 4 {
            assert!(abort_unarmed_ring_bout_on_ko(&mut r));
            ko_rounds += 1;
        }
        assert!(!is_unarmed_ring_bout(&r), "squad KO must conclude bout cleanly");
        assert!(ko_rounds >= 1 && ko_rounds <= 3, "relay must run 1..=3 rounds, ran {ko_rounds}");
        assert_eq!(r.creature_of(exile).unwrap().data.object.current_hp, 1, "KO abort must clamp Exile to 1 HP");
        assert_eq!(r.creature_of(torv).unwrap().data.stats.faction, FACTION_STANDARD_NEUTRAL, "KO abort must neutralize opponent");
        let eq_after_ko = &r.creature_of(exile).unwrap().data.equipment;
        assert!(eq_after_ko.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id), "KO abort must restore mainhand weapon");
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "KO abort must unlock cage door");
            assert_ne!(d.open_state, crate::door::CLOSED, "KO abort must open cage door");
        }

        // Pit lights inside the ring chamber (y > -19.0) stay moody/low-luminance (no bright cyan!).
        for l in module_lights("207tel").into_iter().filter(|l| l.position[1] > -19.0) {
            assert!(l.colour[0] <= 0.60 && l.colour[1] <= 0.60 && l.colour[2] <= 0.60, "ring light too bright: {l:?}");
        }
    }

    #[test]
    fn live_all_five_modules_spawn_grounded_on_real_walkmeshes() {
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
        for module in ["003ebo", "207tel", "301nar", "601dan", "502ond"] {
            let server = Server::load_module(&game, module).expect("load module");
            let mut runner = Runner::new(server, defs.clone());
            let spawned = ensure_module_spawns(&mut runner);
            if module == "003ebo" {
                assert_eq!(spawned, 0, "003ebo must not spawn custom Phase A terminals");
                assert!(module_lights("003ebo").is_empty());
                continue;
            }
            assert!(spawned >= 1, "{module}: must spawn Phase A entities");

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
            assert!(checked >= 1, "{module}: checked at least 1 Phase A entity");
        }
    }

    #[test]
    fn telos_arena_end_to_end_dialogue_companion_start_ko_victory_and_stale_recovery() {
        let mut r = minimal_runner("207tel");
        ensure_module_spawns(&mut r);
        let exile = crate::disturbances::exile_pc(&r).expect("exile");
        let ann_id = find_creature_by_tag(&r, TAG_TEL_ANN).expect("Jax Vorn");
        let door_id = find_door_by_tag(&r, TAG_TEL_RING_DOOR).expect("DOR_TEL14");

        // Equip main-hand and off-hand weapons on Exile to verify stow + restore across abort, KO, and victory.
        let mh_id = r.server.ids.allocate(false);
        let mut mh = tsl_world::Item::new(mh_id);
        mh.object.tag = b"arena_e2e_mh".to_vec();
        let oh_id = r.server.ids.allocate(false);
        let mut oh = tsl_world::Item::new(oh_id);
        oh.object.tag = b"arena_e2e_oh".to_vec();
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.equipment.push((SLOT_RIGHTWEAPON, mh));
            c.data.equipment.push((SLOT_LEFTWEAPON, oh));
        }

        // Add companion Atton standing inside the octagon AND make Atton the active controlled leader!
        let atton_id = r.server.ids.allocate(false);
        let mut atton = tsl_world::Creature::new(atton_id);
        atton.object.tag = b"atton".to_vec();
        atton.party_member = 1;
        atton.object.max_hp = 120;
        atton.object.current_hp = 120;
        atton.object.set_position([28.0, -14.0, TEL_RING_Z].map(f32::to_bits), false);
        r.server.register_creature(atton, None);
        r.server.party.creatures.push(atton_id.0);
        r.server.party.npcs = vec![-1, 0];
        r.server.party.client_slots = vec![atton_id.0, exile];
        r.server.party.controlled = Some(atton_id.0);
        r.server.state_mut(exile).perception.stealth_mode = 1;
        r.server.dialogue.client_known_below = u32::MAX;

        let mut quiet = crate::script::Quiet;

        // 1. Start REAL dialogue with Jax Vorn while controlling companion Atton + Exile stealthed!
        assert!(
            crate::dialogue::start(&mut r, &mut quiet, ann_id, atton_id.0, DLG_TEL_ANN, 0),
            "Jax Vorn dialogue must start cleanly"
        );
        crate::dialogue::skip(&mut r, ann_id);
        crate::dialogue::update(&mut r, &mut quiet);
        let e1 = r.server.dialogue.owned(ann_id).and_then(|d| d.shown.as_ref()).expect("E1 shown").entry;
        // Pick link 0 -> [Bout 1 - Bare-Handed] -> E2 runs S_UFC_STAGE1!
        assert_ne!(
            crate::dialogue::reply_dialog(&mut r, &mut quiet, ann_id, crate::dialogue::PLAYER, 0, 0, e1, 0),
            0
        );
        crate::dialogue::skip(&mut r, ann_id);
        crate::dialogue::update(&mut r, &mut quiet);

        // Staging MUST switch control back to Exile, clear stealth, park Atton outside, stow weapons, lock door!
        assert_eq!(r.server.party.controlled_creature(), exile, "staging must switch control to Exile");
        assert_eq!(r.server.party.client_slots.first().copied(), Some(exile), "Exile must be client_slots[0]");
        assert_eq!(r.server.state(exile).unwrap().perception.stealth_mode, 0, "staging must clear Exile stealth");
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().all(|(s, _)| *s != SLOT_RIGHTWEAPON && *s != SLOT_LEFTWEAPON));
        let atton_pos = r.creature_of(atton_id.0).unwrap().data.object.position();
        assert!(atton_pos[1] <= -20.2, "Atton must be parked outside ring in Cantina, got {atton_pos:?}");
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 1, "staged ring door must lock");
            assert_eq!(d.open_state, crate::door::CLOSED, "staged ring door must close");
        }

        // 2. Aborting after staging (`S_UFC_ABORT` via `end_abort`/`end_conversation`) must unlock door & restore weapons!
        assert_eq!(run_custom_dialogue_script(&mut r, S_UFC_ABORT, ann_id), Some(None));
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "abort must unlock ring door");
            assert_ne!(d.open_state, crate::door::CLOSED, "abort must open ring door");
        }
        assert!(
            r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id),
            "abort must restore mainhand weapon"
        );
        // Clean up open dialogue handle before starting full fight dialogue.
        crate::dialogue::destroy_object(&mut r, ann_id);
        let ann_id = find_creature_by_tag(&r, TAG_TEL_ANN).unwrap();

        // 3. Full real dialogue -> [Bout 1] -> [Raise Fists - FIGHT!] across ALL 4 ladder bouts!
        for (tier_idx, (reply_link, tag)) in [
            (1u8, (0i32, TAG_TORV)),
            (2u8, (1i32, TAG_TEL_VEXX)),
            (3u8, (2i32, TAG_TEL_TALA)),
            (4u8, (3i32, TAG_TEL_KORR)),
        ] {
            // Even if player swapped to companion before talking, starting a bout switches cleanly back to Exile.
            r.server.party.controlled = Some(atton_id.0);
            r.server.party.client_slots = vec![atton_id.0, exile];
            teleport_creature(&mut r, atton_id.0, [28.0, -14.0, TEL_RING_Z], 0.0);
            r.server.state_mut(exile).perception.stealth_mode = 1;

            assert!(
                crate::dialogue::start(&mut r, &mut quiet, ann_id, atton_id.0, DLG_TEL_ANN, 0),
                "Bout {tier_idx}: Jax Vorn dialogue must start"
            );
            crate::dialogue::skip(&mut r, ann_id);
            crate::dialogue::update(&mut r, &mut quiet);
            let entry_menu = r.server.dialogue.owned(ann_id).and_then(|d| d.shown.as_ref()).unwrap().entry;
            assert_ne!(
                crate::dialogue::reply_dialog(&mut r, &mut quiet, ann_id, crate::dialogue::PLAYER, reply_link, 0, entry_menu, 0),
                0,
                "Bout {tier_idx}: selecting bout link {reply_link} must advance to staging callout"
            );
            crate::dialogue::skip(&mut r, ann_id);
            crate::dialogue::update(&mut r, &mut quiet);
            let entry_stage = r.server.dialogue.owned(ann_id).and_then(|d| d.shown.as_ref()).unwrap().entry;
            // Pick [Raise Fists - FIGHT!] (reply link 0 on the staging entry)!
            assert_ne!(
                crate::dialogue::reply_dialog(&mut r, &mut quiet, ann_id, crate::dialogue::PLAYER, 0, 0, entry_stage, 0),
                0,
                "Bout {tier_idx}: [Raise Fists - FIGHT!] must execute S_UFC_FIGHT{tier_idx}"
            );
            crate::dialogue::update(&mut r, &mut quiet);
            assert_eq!(r.server.dialogue.gui_state, 0, "Bout {tier_idx}: conversation must close cleanly after FIGHT!");

            let fid = find_creature_by_tag(&r, tag).unwrap();
            assert!(is_unarmed_ring_bout(&r), "Bout {tier_idx}: unarmed ring bout must be active");
            assert!(active_solo_ring_bout_in_server(&r.server), "Bout {tier_idx}: solo ring bout must be active");
            assert_eq!(r.server.party.controlled_creature(), exile, "Bout {tier_idx}: Exile must control party");
            assert_eq!(r.server.state(exile).unwrap().perception.stealth_mode, 0, "Bout {tier_idx}: stealth cleared");
            assert!(
                r.creature_of(atton_id.0).unwrap().data.object.position()[1] <= -20.2,
                "Bout {tier_idx}: companion parked outside locked cage"
            );
            let exile_p = r.creature_of(exile).unwrap().data.object.position();
            let foe = &r.creature_of(fid).unwrap().data;
            let foe_p = foe.object.position();
            assert!((exile_p[0] - TEL_RING_PC[0]).abs() < 0.05 && (foe_p[0] - TEL_RING_OPP[0]).abs() < 0.05);
            assert_eq!(foe.stats.faction, FACTION_HOSTILE_1, "Bout {tier_idx}: foe must be HOSTILE_1");
            assert!(foe.object.current_hp > 0 && foe.object.min_one_hp == 0 && foe.object.plot == 0);
            assert_eq!(foe.scripts[0], b"k_def_heartbt01", "Bout {tier_idx}: combat AI heartbeat script attached");
            assert_eq!(foe.scripts[1], b"k_def_percept01", "Bout {tier_idx}: combat AI perception script attached");
            assert_eq!(foe.scripts[3], b"k_def_attacked01", "Bout {tier_idx}: combat AI attacked script attached");
            assert!(
                !r.queue_mut(fid).nodes.is_empty(),
                "Bout {tier_idx}: opponent must immediately have ActionAttack queued"
            );
            if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
                assert_eq!(d.locked, 1, "Bout {tier_idx}: ring door locked during active bout");
            }

            // On Bout 1, prove Entry #71 Party Relay KO: Exile KO clamps Exile to 1 HP & hands off
            // to conscious companion Atton against a 100%-HP Torv; Atton KO triggers full-squad KO
            // fade-to-black, stands down Torv, unlocks/opens door, and restores stowed weapons at 1 HP!
            if tier_idx == 1 {
                assert!(try_yield_unarmed_fighter(&mut r, exile), "Exile KO in active bout must be non-lethal");
                assert!(is_unarmed_ring_bout(&r), "Relay bout must stay active when Atton is conscious");
                assert_eq!(r.creature_of(exile).unwrap().data.object.current_hp, 1);
                assert_eq!(r.server.party.controlled_creature(), atton_id.0, "Relay must hand control to Atton");
                assert!(try_yield_unarmed_fighter(&mut r, atton_id.0), "Atton KO must finish 2-member relay non-lethally");
                assert!(!is_unarmed_ring_bout(&r));
                assert_eq!(r.creature_of(exile).unwrap().data.object.current_hp, 1);
                assert_eq!(r.creature_of(atton_id.0).unwrap().data.object.current_hp, 1);
                assert_eq!(r.creature_of(fid).unwrap().data.stats.faction, FACTION_STANDARD_NEUTRAL);
                if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
                    assert_eq!(d.locked, 0, "Full-squad KO must unlock ring door");
                    assert_ne!(d.open_state, crate::door::CLOSED, "Full-squad KO must open ring door");
                }
                assert!(
                    r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id),
                    "Full-squad KO must restore stowed weapons"
                );
                // Re-enter Bout 1 cleanly for Victory!
                run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, ann_id);
                assert!(is_unarmed_ring_bout(&r));
            }

            // Victory -> yields non-lethally, unlocks & opens door, restores weapons, advances ladder!
            assert!(try_yield_unarmed_fighter(&mut r, fid), "Bout {tier_idx}: foe yield must succeed");
            assert!(!is_unarmed_ring_bout(&r), "Bout {tier_idx}: bout ends on victory");
            assert_eq!(telos_ladder_tier(&r), tier_idx, "Bout {tier_idx}: ladder tier advances");
            if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
                assert_eq!(d.locked, 0, "Bout {tier_idx}: victory unlocks door");
                assert_ne!(d.open_state, crate::door::CLOSED, "Bout {tier_idx}: victory opens door");
            }
            let eq = &r.creature_of(exile).unwrap().data.equipment;
            assert!(eq.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id));
            assert!(eq.iter().any(|(s, it)| *s == SLOT_LEFTWEAPON && it.object.id == oh_id));
            // Clear queued concession dialogue action so next Jax Vorn dialogue starts cleanly.
            r.clear_all_actions(fid, false);
        }

        // 4. Stale-locked ring recovery (broken save with locked door + 0-HP hostile fighter remnant + stowed weapons):
        let torv = find_creature_by_tag(&r, TAG_TORV).unwrap();
        stow_exile_weapons_for_unarmed_bout(&mut r);
        set_telos_ring_door_locked(&mut r, true, Some(false));
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(torv)) {
            c.data.stats.faction = FACTION_HOSTILE_1;
            c.data.object.current_hp = 0;
        }
        assert!(!is_unarmed_ring_bout(&r), "0-HP fighter must not count as active bout");
        tick_bazaar_patrol(&mut r, 1.0);
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "stale-locked ring must auto-unlock on tick");
            assert_ne!(d.open_state, crate::door::CLOSED, "stale-locked ring must auto-open on tick");
        }
        assert_eq!(r.creature_of(torv).unwrap().data.stats.faction, FACTION_STANDARD_NEUTRAL);
        assert!(r.creature_of(torv).unwrap().data.object.current_hp > 0);
        assert!(
            r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == mh_id),
            "stale-locked recovery must restore stowed weapons"
        );

        // 5. Live retail `207tel` verification: reputation <= 10 AND walkmesh LOS clear between TEL_RING_PC & TEL_RING_OPP!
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
        if let Some(game) = game {
            let defs = crate::script::definitions(&game).expect("nwscript defs");
            let server = Server::load_module(&game, "207tel").expect("load 207tel");
            let mut lr = Runner::new(server, defs);
            ensure_module_spawns(&mut lr);
            let lpc = lr.server.ids.allocate(false);
            let mut pc = tsl_world::Creature::new(lpc);
            pc.object.tag = b"exile_live_arena".to_vec();
            pc.object.max_hp = 200;
            pc.object.current_hp = 200;
            pc.current_hit_points_read = 200;
            pc.stats.is_pc = 1;
            pc.player_created = 1;
            pc.party_member = 1;
            pc.stats.faction = 2; // PC faction
            lr.server.register_creature(pc, None);
            lr.server.party.creatures.push(lpc.0);
            lr.server.party.controlled = Some(lpc.0);

            let live_ann = find_creature_by_tag(&lr, TAG_TEL_ANN).unwrap();
            let live_torv = find_creature_by_tag(&lr, TAG_TORV).unwrap();
            run_custom_dialogue_script(&mut lr, S_UFC_FIGHT1, live_ann);
            assert!(is_unarmed_ring_bout(&lr));
            let rep = lr.reputation(live_torv, lpc.0).unwrap_or(50);
            assert!(rep <= 10, "live 207tel Torv reputation toward Exile must be hostile (<= 10), got {rep}");
            let area = lr.server.area.as_ref().unwrap();
            let pc_eye = [TEL_RING_PC[0], TEL_RING_PC[1], TEL_RING_PC[2] + 1.35];
            let opp_eye = [TEL_RING_OPP[0], TEL_RING_OPP[1], TEL_RING_OPP[2] + 1.35];
            let los = tsl_walkmesh::clear_line_of_sight_whole(
                &area.walkmesh,
                area,
                pc_eye,
                opp_eye,
                vec![lpc.0, live_torv],
                None,
                false,
            )
            .expect("walkmesh LOS check");
            assert!(los.clear, "live 207tel walkmesh LOS between TEL_RING_PC and TEL_RING_OPP must be clear!");
        }
    }

    #[test]
    fn migrate_207tel_ring_repairs_room_template_even_when_already_at_ring_center() {
        let mut r = minimal_runner("207tel");
        // Spawn `pr_tel_ring_rm` ALREADY positioned at `TEL_RING_CENTER` (`dist_sq == 0.0 <= 0.25`)
        // with a broken carrier template (`plc_crate`) and stale `StaticBox` + `.pwk` walkmesh!
        let rm_id = spawn_placeable(
            &mut r,
            "pr_tel_ring_rm",
            "plc_crate",
            "Octagon Cage",
            PLC_APP_CRATE,
            TEL_RING_CENTER,
            0.0,
            false,
            "",
            "",
        );
        {
            let area = r.server.area.as_mut().unwrap();
            area.statics.push(tsl_walkmesh::StaticBox {
                id: rm_id,
                min: [TEL_RING_CENTER[0] - 0.5, TEL_RING_CENTER[1] - 0.5, TEL_RING_CENTER[2]],
                max: [TEL_RING_CENTER[0] + 0.5, TEL_RING_CENTER[1] + 0.5, TEL_RING_CENTER[2] + 1.0],
            });
            area.walkmeshes
                .insert(ObjectId(rm_id), crate::area::ObjectWalkmesh::Placeable(None));
            if let Some(Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(rm_id)) {
                assert_eq!(p.template, resref16("plc_crate"));
            }
        }

        migrate_legacy_207tel_ring_objects(&mut r);

        let area = r.server.area.as_ref().unwrap();
        let Some(Thing::Placeable(p)) = area.get(ObjectId(rm_id)) else {
            panic!("pr_tel_ring_rm must still exist");
        };
        assert_eq!(
            p.template,
            resref16(TPL_TEL_RING_ROOM),
            "migrate_legacy_207tel_ring_objects must repair p.template even when dist_sq <= 0.25"
        );
        let pos = p.object.position();
        assert!(
            (pos[0] - TEL_RING_CENTER[0]).abs() < 1e-3 && (pos[1] - TEL_RING_CENTER[1]).abs() < 1e-3,
            "pr_tel_ring_rm must remain at TEL_RING_CENTER, got {pos:?}"
        );
        assert!(
            !area.statics.iter().any(|s| s.id == rm_id),
            "StaticBox must be stripped from pr_tel_ring_rm"
        );
        assert!(
            !area.walkmeshes.contains_key(&ObjectId(rm_id)),
            "carrier walkmesh must be stripped from pr_tel_ring_rm"
        );
    }

    #[test]
    fn party_relay_core_and_full_three_member_cage_relay_fade_and_weapon_restore() {
        // 1. Pure generic relay core (Entry #107 portability boundary).
        let roster3 = [
            RelaySlotStatus { slot: 0, creature_id: 100, conscious: true, already_kod: false },
            RelaySlotStatus { slot: 1, creature_id: 200, conscious: true, already_kod: false },
            RelaySlotStatus { slot: 2, creature_id: 300, conscious: true, already_kod: false },
        ];
        assert_eq!(
            decide_party_relay_on_ko(0, 0, &roster3),
            RelayKoDecision::NextContestant {
                next_slot: 1,
                next_creature_id: 200,
                updated_ko_mask: 0b001,
            }
        );
        assert_eq!(
            decide_party_relay_on_ko(1, 0b001, &roster3),
            RelayKoDecision::NextContestant {
                next_slot: 2,
                next_creature_id: 300,
                updated_ko_mask: 0b011,
            }
        );
        assert_eq!(
            decide_party_relay_on_ko(2, 0b011, &roster3),
            RelayKoDecision::SquadEliminated { updated_ko_mask: 0b111 }
        );

        // 2. Full 3-person Party Relay E2E in `207tel` (Exile -> Atton -> Kreia) with weapons on ALL 3!
        let mut r = minimal_runner("207tel");
        ensure_module_spawns(&mut r);
        let exile = crate::disturbances::exile_pc(&r).expect("exile");
        let torv = find_creature_by_tag(&r, TAG_TORV).expect("Torv");
        let door_id = find_door_by_tag(&r, TAG_TEL_RING_DOOR).expect("DOR_TEL14");

        let mut add_companion = |tag: &[u8], hp: u32| -> u32 {
            let cid = r.server.ids.allocate(false);
            let mut npc = tsl_world::Creature::new(cid);
            npc.object.tag = tag.to_vec();
            npc.party_member = 1;
            npc.object.max_hp = hp;
            npc.object.current_hp = hp;
            npc.current_hit_points_read = hp as i16;
            npc.object.set_position(TEL_CANTINA_RETURN.map(f32::to_bits), false);
            r.server.register_creature(npc, None);
            r.server.party.creatures.push(cid.0);
            cid.0
        };
        let atton = add_companion(b"atton", 140);
        let kreia = add_companion(b"kreia", 130);
        // Realistic KOTOR II layout: `npcs = [-1, 0, 6]` (Exile=-1, Atton=0, Kreia=6) parallel to
        // `creatures = [exile, atton, kreia]`, while `client_slots` starts members-first / reversed
        // (`[kreia, atton, exile]`) and `party.table` tracks live `PARTYTABLE.res` leader state!
        r.server.party.client_slots = vec![kreia, atton, exile];
        r.server.party.npcs = vec![-1, 0, 6];
        r.server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".to_string(),
            credits: 0,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: vec![
                tsl_formats::save::party::Member { npc: 0, is_leader: false },
                tsl_formats::save::party::Member { npc: 6, is_leader: false },
            ],
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: Vec::new(),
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

        let mut equip_weapon = |owner: u32, slot: u32, tag: &[u8]| -> ObjectId {
            let wid = r.server.ids.allocate(false);
            let mut item = tsl_world::Item::new(wid);
            item.object.tag = tag.to_vec();
            if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(owner)) {
                c.data.equipment.push((slot, item));
            }
            wid
        };
        let ex_mh = equip_weapon(exile, SLOT_RIGHTWEAPON, b"ex_saber_r");
        let ex_oh = equip_weapon(exile, SLOT_LEFTWEAPON, b"ex_saber_l");
        let at_mh = equip_weapon(atton, SLOT_RIGHTWEAPON, b"at_blast_r");
        let at_oh = equip_weapon(atton, SLOT_LEFTWEAPON, b"at_blast_l");
        let kr_mh = equip_weapon(kreia, SLOT_RIGHTWEAPON, b"kr_saber_r");

        // Start Bout 1 directly via Torv (`S_UFC_GO_TEL`) -> IntroTorv (`pr_ufc_ann_06`) plays ONCE & Exile leads!
        r.server.barks.said.clear();
        run_custom_dialogue_script(&mut r, S_UFC_GO_TEL, torv);
        assert!(is_unarmed_ring_bout(&r));
        assert_eq!(r.server.party.controlled_creature(), exile);
        assert_eq!(r.server.party.client_slots[0], exile);
        assert_eq!(r.server.party.leader_npc(), -1);
        assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, -1);
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, sound, .. }
                if String::from_utf8_lossy(text) == AnnouncerCue::IntroTorv.line() && sound == "pr_ufc_ann_06"
        )));
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == AnnouncerCue::IntroTorv.line() && sound == "pr_ufc_ann_06"
        )));

        // MidBoutHype MUST NOT fire while Torv is >= 55% HP.
        r.server.barks.said.clear();
        tick_bazaar_patrol(&mut r, 2.0);
        assert!(!r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, .. }
                if String::from_utf8_lossy(text) == AnnouncerCue::MidBoutHype.line()
        )));
        assert_eq!(get_global(&r, GLOBAL_UFC_RLY_MASK) & RLY_HYPE_FIRED, 0);

        // Chip Torv down to 35 HP (< 55% max HP) -> MidBoutHype (`pr_ufc_ann_10`) fires STRICTLY ONCE via bit 7 (0x80)!
        let torv_max = r.creature_of(torv).unwrap().data.object.max_hp;
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(torv)) {
            c.data.object.current_hp = 35;
            c.data.current_hit_points_read = 35;
        }
        teleport_creature(&mut r, torv, [29.0, -11.0, TEL_RING_Z], 0.0);
        r.server.barks.said.clear();
        tick_bazaar_patrol(&mut r, 3.0);
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, sound, .. }
                if String::from_utf8_lossy(text) == AnnouncerCue::MidBoutHype.line() && sound == "pr_ufc_ann_10"
        )));
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == AnnouncerCue::MidBoutHype.line() && sound == "pr_ufc_ann_10"
        )));
        assert_ne!(get_global(&r, GLOBAL_UFC_RLY_MASK) & RLY_HYPE_FIRED, 0);
        r.server.barks.said.clear();
        tick_bazaar_patrol(&mut r, 4.0);
        assert!(
            !r.server.barks.said.iter().any(|s| matches!(
                s,
                crate::barks::Said::OneLiner { text, .. }
                    if String::from_utf8_lossy(text) == AnnouncerCue::MidBoutHype.line()
            )),
            "MidBoutHype must fire strictly once per bout round"
        );

        // Parked bystander DoT guard: parked Atton hitting 0 HP outside the cage must clamp Atton
        // to 1 HP WITHOUT falsely KO'ing healthy active cage fighter Exile or healing Torv!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton)) {
            c.data.object.current_hp = 0;
            c.data.current_hit_points_read = 0;
        }
        r.server.barks.said.clear();
        assert!(try_yield_unarmed_fighter(&mut r, atton), "parked bystander 0-HP must stay non-lethal");
        assert_eq!(r.creature_of(atton).unwrap().data.object.current_hp, 1, "parked bystander clamped to 1 HP");
        assert_eq!(r.server.party.controlled_creature(), exile, "Exile must stay active cage fighter");
        assert_eq!(active_telos_ring_fighter(&r), Some(exile));
        assert_eq!(r.creature_of(torv).unwrap().data.object.current_hp, 35, "Torv must NOT prematurely reset");
        assert!(!r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, .. }
                if String::from_utf8_lossy(text) == AnnouncerCue::NextContestant.line()
        )));
        // Restore Atton to full HP before Round 1 -> Round 2 relay.
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton)) {
            c.data.object.current_hp = 140;
            c.data.current_hit_points_read = 140;
        }

        // --- ROUND 1 KO: Exile drops -> Atton (NPC 0) steps in! ---
        r.server.barks.said.clear();
        assert!(abort_unarmed_ring_bout_on_ko(&mut r));
        assert!(is_unarmed_ring_bout(&r), "Bout must continue with Atton stepping in");
        assert_eq!(r.creature_of(exile).unwrap().data.object.current_hp, 1, "Exile clamped at 1 HP");
        assert_eq!(r.creature_of(torv).unwrap().data.object.current_hp, torv_max, "Torv MUST reset to 100% FULL HP");
        assert_eq!(r.server.party.controlled_creature(), atton, "Active control must shift to Atton");
        assert_eq!(r.server.party.client_slots[0], atton, "set_party_leader(0) rotated Atton to slot 0");
        assert_eq!(r.server.party.leader_npc(), 0, "PARTYTABLE leader must be Atton (0)");
        assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, 0, "PARTYTABLE controlled_npc must be 0 (Atton)");
        assert_eq!(active_telos_ring_fighter(&r), Some(atton));
        assert_eq!(get_global(&r, GLOBAL_UFC_RLY_MASK) & RLY_HYPE_FIRED, 0, "fresh relay round clears MidBoutHype bit");
        assert!(r.creature_of(atton).unwrap().data.equipment.is_empty(), "Atton weapons must stow cleanly");
        let at_pos = r.creature_of(atton).unwrap().data.object.position();
        let tv_pos = r.creature_of(torv).unwrap().data.object.position();
        assert!((at_pos[0] - TEL_RING_CORNER_CHALLENGER[0]).abs() < 0.05, "Atton teleported to fresh challenger corner");
        assert!((tv_pos[0] - TEL_RING_CORNER_DEFENDER[0]).abs() < 0.05, "Torv teleported to fresh defender corner");
        assert!(r.creature_of(exile).unwrap().data.object.position()[1] <= -20.2, "KO'd Exile parked in Dojo lounge");
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, sound, .. }
                if String::from_utf8_lossy(text) == "AND NOW -- THE NEXT CONTESTANT!!" && sound == "pr_ufc_ann_05"
        )));
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == "AND NOW -- THE NEXT CONTESTANT!!" && sound == "pr_ufc_ann_05"
        )));

        // tick_bazaar_patrol MUST keep Atton in control (NEVER yank control back to 1-HP Exile)!
        tick_bazaar_patrol(&mut r, 5.0);
        assert_eq!(r.server.party.controlled_creature(), atton, "tick must keep active relay fighter Atton in control");
        assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, 0);

        // Parked KO'd Exile taking DoT while Atton fights must NOT disrupt Atton!
        assert!(try_yield_unarmed_fighter(&mut r, exile));
        assert_eq!(r.creature_of(exile).unwrap().data.object.current_hp, 1);
        assert_eq!(r.server.party.controlled_creature(), atton);

        // --- ROUND 2 KO: Atton drops -> Kreia (NPC 6!) steps in! ---
        // Even after client_slots rotated to `[atton, exile, kreia]`, `set_controlled_party_fighter`
        // MUST resolve Kreia's true NPC ID (`6`) via `party.npc_of` (NEVER mis-indexing `party.npcs[1]==0`)!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(torv)) {
            c.data.object.current_hp = 50;
            c.data.current_hit_points_read = 50;
        }
        r.server.barks.said.clear();
        assert!(try_yield_unarmed_fighter(&mut r, atton), "Classic Combat companion KO must trigger relay");
        assert!(is_unarmed_ring_bout(&r), "Bout must continue with Kreia stepping in");
        assert_eq!(r.creature_of(atton).unwrap().data.object.current_hp, 1, "Atton clamped at 1 HP");
        assert_eq!(r.creature_of(torv).unwrap().data.object.current_hp, torv_max, "Torv reset to 100% HP for Kreia");
        assert_eq!(r.server.party.controlled_creature(), kreia, "Active control must shift to Kreia");
        assert_eq!(r.server.party.client_slots[0], kreia, "set_party_leader(6) rotated Kreia to slot 0");
        assert_eq!(r.server.party.leader_npc(), 6, "PARTYTABLE leader must be Kreia (6)");
        assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, 6, "PARTYTABLE controlled_npc must be 6 (Kreia)");
        assert!(r.creature_of(kreia).unwrap().data.equipment.is_empty(), "Kreia weapon must stow cleanly");
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, sound, .. }
                if String::from_utf8_lossy(text) == "AND NOW -- THE NEXT CONTESTANT!!" && sound == "pr_ufc_ann_05"
        )));

        // --- ROUND 3 KO: ALL THREE KO'd -> Fade to black, restore ALL 5 weapons, unlock door, spawn ALL 3 in lounge AT 1 HP! ---
        r.server.cutscene.started.clear();
        r.server.barks.said.clear();
        assert!(abort_unarmed_ring_bout_on_ko(&mut r));
        assert!(!is_unarmed_ring_bout(&r), "All-3-KO must end bout cleanly");
        assert!(!r.server.cutscene.started.is_empty(), "All-3-KO must trigger fade-to-black recovery");
        assert!(!r.server.cutscene.script_fade_out, "Fade-in must never strand screen permanently black");
        assert_eq!(r.creature_of(torv).unwrap().data.stats.faction, FACTION_STANDARD_NEUTRAL);
        assert_eq!(r.server.party.controlled_creature(), exile, "Control returns to Exile after squad recovery");
        assert_eq!(r.server.party.client_slots[0], exile, "set_party_leader(-1) rotated Exile back to slot 0");
        assert_eq!(r.server.party.leader_npc(), -1, "PARTYTABLE leader returned to Exile (-1)");
        assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, -1, "PARTYTABLE controlled_npc returned to -1 (Exile)");
        assert_eq!(get_global(&r, GLOBAL_UFC_RLY_MASK) & RLY_HYPE_FIRED, 0, "Bout end clears MidBoutHype bit");
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 0, "All-3-KO must unlock cage door");
            assert_ne!(d.open_state, crate::door::CLOSED, "All-3-KO must open cage door");
        }
        // ALL 3 party members MUST wake up together in the Dojo lounge STRICTLY AT 1 HP (NO free heal!)
        for (idx, &cid) in [exile, atton, kreia].iter().enumerate() {
            let c = &r.creature_of(cid).unwrap().data;
            assert_eq!(c.object.current_hp, 1, "slot {idx} must recover strictly at 1 HP (zero free heal!)");
            let p = c.object.position();
            let dst = TEL_DOJO_LOUNGE_RECOVERY_SPOTS[idx];
            assert!((p[0] - dst[0]).abs() < 0.05 && (p[1] - dst[1]).abs() < 0.05, "slot {idx} spawned in Dojo lounge");
        }
        // ALL 5 stowed weapons MUST restore to their exact original owners & slots!
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == ex_mh));
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_LEFTWEAPON && it.object.id == ex_oh));
        assert!(r.creature_of(atton).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == at_mh));
        assert!(r.creature_of(atton).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_LEFTWEAPON && it.object.id == at_oh));
        assert!(r.creature_of(kreia).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == kr_mh));
        // SquadDown stays cleanly staged (`sound == ""`, queued as `pr_w6_ufc_06`).
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, sound, .. }
                if String::from_utf8_lossy(text) == AnnouncerCue::SquadDown.line() && sound.is_empty()
        )));

        // 3. Companion Victory Test: Atton wins Round 2 after Exile is KO'd -> awards tier, restores ALL weapons, keeps Exile at 1 HP!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton)) {
            c.data.object.current_hp = 140;
            c.data.current_hit_points_read = 140;
        }
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, torv);
        assert!(abort_unarmed_ring_bout_on_ko(&mut r)); // Exile KO -> Atton steps in!
        assert_eq!(r.server.party.controlled_creature(), atton);
        r.server.barks.said.clear();
        assert!(try_yield_unarmed_fighter(&mut r, torv), "Atton defeating Torv must win the bout");
        assert!(!is_unarmed_ring_bout(&r));
        assert_eq!(telos_ladder_tier(&r), 1);
        assert_eq!(r.creature_of(exile).unwrap().data.object.current_hp, 1, "Victory must not grant free heal to KO'd Exile");
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == ex_mh));
        assert!(r.creature_of(atton).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id == at_mh));
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::OneLiner { text, sound, .. }
                if String::from_utf8_lossy(text) == AnnouncerCue::ChallengerWins.line() && sound == "pr_ufc_ann_11"
        )));
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == AnnouncerCue::ChallengerWins.line() && sound == "pr_ufc_ann_11"
        )));

        // 4. Verify split between Jax Vorn `S_UFC_FIGHT1..4` (`pr_ufc_ann_03` BoutOpening, zero
        //    intro double-play) and direct fighter `S_UFC_GO_TEL/T2..T4` (`pr_ufc_ann_06..09`) +
        //    Tier 4 Championship Victory (Korr) live `pr_ufc_ann_12` ChampionCrown!
        let vexx = find_creature_by_tag(&r, TAG_TEL_VEXX).expect("Vexx");
        let tala = find_creature_by_tag(&r, TAG_TEL_TALA).expect("Tala");
        let korr = find_creature_by_tag(&r, TAG_TEL_KORR).expect("Korr");
        for (script, fid, exp_cue, exp_vo) in [
            (S_UFC_FIGHT1, torv, AnnouncerCue::BoutOpening, "pr_ufc_ann_03"),
            (S_UFC_FIGHT2, vexx, AnnouncerCue::BoutOpening, "pr_ufc_ann_03"),
            (S_UFC_FIGHT3, tala, AnnouncerCue::BoutOpening, "pr_ufc_ann_03"),
            (S_UFC_FIGHT4, korr, AnnouncerCue::BoutOpening, "pr_ufc_ann_03"),
            (S_UFC_GO_T2, vexx, AnnouncerCue::IntroVexx, "pr_ufc_ann_07"),
            (S_UFC_GO_T3, tala, AnnouncerCue::IntroTala, "pr_ufc_ann_08"),
            (S_UFC_GO_T4, korr, AnnouncerCue::IntroKorr, "pr_ufc_ann_09"),
        ] {
            r.server.barks.said.clear();
            run_custom_dialogue_script(&mut r, script, fid);
            assert!(
                r.server.barks.said.iter().any(|s| matches!(
                    s,
                    crate::barks::Said::Bubble { text, sound }
                        if String::from_utf8_lossy(text) == exp_cue.line() && sound == exp_vo
                )),
                "script {script} must emit {exp_vo}"
            );
            if script == S_UFC_FIGHT1 || script == S_UFC_FIGHT2 || script == S_UFC_FIGHT3 || script == S_UFC_FIGHT4 {
                assert!(
                    !r.server.barks.said.iter().any(|s| matches!(
                        s,
                        crate::barks::Said::Bubble { sound, .. }
                            if matches!(sound.as_str(), "pr_ufc_ann_06" | "pr_ufc_ann_07" | "pr_ufc_ann_08" | "pr_ufc_ann_09")
                    )),
                    "{script} must NEVER double-play fighter intro pr_ufc_ann_06..09"
                );
            }
            if script != S_UFC_GO_T4 {
                let _ = recover_stale_locked_telos_ring(&mut r);
                if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(fid)) {
                    c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
                }
            }
        }
        r.server.barks.said.clear();
        assert!(try_yield_unarmed_fighter(&mut r, korr), "Defeating Korr must award Telos Belt");
        assert_eq!(telos_ladder_tier(&r), 4);
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == AnnouncerCue::ChampionCrown.line() && sound == "pr_ufc_ann_12"
        )));
    }

    #[test]
    fn secret_bookcase_trigger_and_off_duty_fighter_banter_obey_rules_10_12_13() {
        let mut r = minimal_runner("207tel");
        ensure_module_spawns(&mut r);
        let bcase = find_placeable_by_tag(&r, TAG_DOJO_BOOKCASE).expect("pr_dojo_bcase spawned");
        let door_id = find_door_by_tag(&r, TAG_TEL_RING_DOOR).expect("pr_tel_ring_dr spawned");
        let torv = find_creature_by_tag(&r, TAG_TORV).expect("Torv");

        // 1. Bookcase spawns flush at `TEL_DOJO_BOOKCASE_POS` (`bearing == 0.0`); clicking opens
        //    closed door & slides `pr_dojo_bcase` aside to `TEL_DOJO_BOOKCASE_OPEN_POS`, and
        //    clicking again slides it back flush to `TEL_DOJO_BOOKCASE_POS`!
        let bcase_pose = |runner: &Runner| -> ([f32; 3], f32) {
            match runner.server.area.as_ref().unwrap().get(ObjectId(bcase)) {
                Some(Thing::Placeable(p)) => (p.object.position(), f32::from_bits(p.bearing)),
                _ => panic!("pr_dojo_bcase missing"),
            }
        };
        let (p0, b0) = bcase_pose(&r);
        assert!(b0.abs() < 1e-4, "bookcase must spawn flush at bearing 0.0, got {b0}");
        assert!((p0[0] - TEL_DOJO_BOOKCASE_POS[0]).abs() < 0.02 && (p0[1] - TEL_DOJO_BOOKCASE_POS[1]).abs() < 0.02);

        set_telos_ring_door_locked(&mut r, false, Some(false));
        r.server.barks.said.clear();
        assert!(run_custom_object_script(&mut r, S_OBJ_DOJO_BOOKCASE, bcase));
        assert_ne!(get_global(&r, GLOBAL_UFC_RLY_MASK) & RLY_BOOKCASE_OPEN, 0);
        // First bookcase reveal triggers live Orpheus-3B LobbyWelcome (`pr_ufc_ann_01`)!
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == AnnouncerCue::LobbyWelcome.line() && sound == "pr_ufc_ann_01"
        )));
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_ne!(d.open_state, crate::door::CLOSED, "bookcase trigger must open Fight Dojo door");
        }
        let (p_open, b_open) = bcase_pose(&r);
        assert!(b_open.abs() < 1e-4);
        assert!(
            (p_open[0] - TEL_DOJO_BOOKCASE_OPEN_POS[0]).abs() < 0.02
                && (p_open[1] - TEL_DOJO_BOOKCASE_OPEN_POS[1]).abs() < 0.02,
            "open bookcase must slide to TEL_DOJO_BOOKCASE_OPEN_POS, got {p_open:?}"
        );

        // Migration MUST repair a legacy corrupted `FRAC_PI_2` bearing back to `0.0` while keeping open slide synced!
        if let Some(Thing::Placeable(p)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(bcase)) {
            p.bearing = FRAC_PI_2.to_bits();
        }
        migrate_legacy_207tel_ring_objects(&mut r);
        let (p_mig, b_mig) = bcase_pose(&r);
        assert!(b_mig.abs() < 1e-4, "migration must repair corrupted bookcase bearing to 0.0, got {b_mig}");
        assert!((p_mig[0] - TEL_DOJO_BOOKCASE_OPEN_POS[0]).abs() < 0.02);

        assert!(run_custom_object_script(&mut r, S_OBJ_DOJO_BOOKCASE, bcase));
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.open_state, crate::door::CLOSED, "second bookcase toggle must close Fight Dojo door");
        }
        let (p_closed, b_closed) = bcase_pose(&r);
        assert!(b_closed.abs() < 1e-4);
        assert!(
            (p_closed[0] - TEL_DOJO_BOOKCASE_POS[0]).abs() < 0.02
                && (p_closed[1] - TEL_DOJO_BOOKCASE_POS[1]).abs() < 0.02,
            "closed bookcase must slide back to TEL_DOJO_BOOKCASE_POS, got {p_closed:?}"
        );

        // Verify Tala clears Lane C's Chamber 1 Echani sparring dummy strike arm at `[29.59, -12.20]`.
        assert!((TEL_RING_TALA_HOME[0] - 29.59).hypot(TEL_RING_TALA_HOME[1] - (-12.20)) >= 0.50);
        assert!((TEL_RING_TALA_SHADOW[0] - 29.59).hypot(TEL_RING_TALA_SHADOW[1] - (-12.20)) >= 0.45);

        // 2. Bookcase trigger refuses to unseal cage during an active bout!
        run_custom_dialogue_script(&mut r, S_UFC_FIGHT1, torv);
        assert!(!toggle_telos_dojo_bookcase(&mut r, bcase));
        if let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door_id)) {
            assert_eq!(d.locked, 1, "bookcase must NEVER unlock an active cage bout");
        }
        assert!(try_yield_unarmed_fighter(&mut r, torv));

        // 3. Off-duty fighter ambient lounging/banter stays silent during Torv's active concession
        //    conversation AND strictly silent when the player is outside in the public Cantina
        //    (`TEL_CANTINA_RETURN` `[28.80, -21.30]`), then fires once per 12s bucket with live
        //    `pr_ufc_ftr_*` / PA `pr_ufc_ann_*` WAVs once standing inside the Fight Dojo!
        assert!(
            tick_telos_dojo_ambient(&mut r, 12.0).is_none(),
            "ambient banter must stay silent while Torv's concession dialogue is active"
        );
        crate::dialogue::destroy_object(&mut r, torv);
        r.server.dialogue.gui_state = 0;
        r.server.dialogue.dialogs.clear();

        let exile = crate::disturbances::exile_pc(&r).expect("Exile");
        // Outside in public Cantina (`TEL_CANTINA_RETURN`): ZERO barks, ZERO logs, ZERO bucket burn!
        teleport_creature(&mut r, exile, TEL_CANTINA_RETURN, FRAC_PI_2);
        r.server.barks.said.clear();
        assert!(
            tick_telos_dojo_ambient(&mut r, 12.0).is_none(),
            "ambient Dojo banter MUST NOT leak out to TEL_CANTINA_RETURN"
        );
        assert!(r.server.barks.said.is_empty(), "public Cantina must receive 0 Dojo barks/logs");
        assert_eq!(get_global(&r, GLOBAL_UFC_DOJO_IDX), 0, "outside Cantina must not advance Dojo cadence");

        // Inside the Fight Dojo (`TEL_RING_ENTRY_LAND` `[28.80, -15.80]`): fires live voiced banter!
        teleport_creature(&mut r, exile, TEL_RING_ENTRY_LAND, FRAC_PI_2);
        r.server.barks.said.clear();
        let b1 = tick_telos_dojo_ambient(&mut r, 12.0).expect("first banter bucket fires inside Dojo");
        assert!(tick_telos_dojo_ambient(&mut r, 14.0).is_none(), "same 12s bucket must not spam");
        let b2 = tick_telos_dojo_ambient(&mut r, 24.5).expect("next 12s bucket fires inside Dojo");
        assert_ne!(b1.proposed_vo_resref, b2.proposed_vo_resref);
        assert!(b1.proposed_vo_resref.starts_with("pr_ufc_ftr_") || b1.proposed_vo_resref.starts_with("pr_ufc_ann_"));
        assert!(b2.proposed_vo_resref.starts_with("pr_ufc_ftr_") || b2.proposed_vo_resref.starts_with("pr_ufc_ann_"));
        assert!(r.server.barks.said.iter().all(|s| match s {
            crate::barks::Said::OneLiner { sound, text, .. }
            | crate::barks::Said::Bark { sound, text, .. }
            | crate::barks::Said::Bubble { sound, text } => {
                (sound.starts_with("pr_ufc_ftr_") || sound.starts_with("pr_ufc_ann_")) && text.is_ascii()
            }
            _ => true,
        }));
        // Standing in Chamber 2 East Octagon (`TEL_OCTAGON_CENTER`), Jax Vorn PA bucket (idx 4 -> 48.5 s)
        // broadcasts via `Said::Bubble` (`pr_ufc_ann_02`) so PA hype stays audible across the cage!
        teleport_creature(&mut r, exile, TEL_OCTAGON_CENTER, FRAC_PI_2);
        r.server.barks.said.clear();
        let b_pa = tick_telos_dojo_ambient(&mut r, 48.5).expect("PA bucket fires inside East Octagon");
        assert_eq!(b_pa.proposed_vo_resref, "pr_ufc_ann_02");
        assert!(r.server.barks.said.iter().any(|s| matches!(
            s,
            crate::barks::Said::Bubble { text, sound }
                if String::from_utf8_lossy(text) == AnnouncerCue::CrowdWarmup.line() && sound == "pr_ufc_ann_02"
        )));
        // Stepping into the ring hall via legacy `walk_into_telos_dueling_ring` when NO bout is
        // scheduled MUST skip `AnnouncerCue::BoutOpening` (Entry #178 Minor #2)!
        r.server.barks.said.clear();
        assert!(!is_unarmed_ring_bout(&r));
        walk_into_telos_dueling_ring(&mut r);
        assert!(
            r.server.barks.said.is_empty(),
            "walk_into_telos_dueling_ring must skip BoutOpening when no bout is scheduled"
        );

        // Verify all 4 Fight Dojo fighters & journal states match Jax Vorn's live VO monikers
        // while keeping creature tags (`pr_ufc_torv`/`pr_tel_vexx`/`pr_tel_tala`/`pr_tel_korr`) intact!
        for (tag, exp_name) in [
            (TAG_TORV, "Iron-Jaw Torv"),
            (TAG_TEL_VEXX, "Switchblade Vexx"),
            (TAG_TEL_TALA, "Tala the Viper"),
            (TAG_TEL_KORR, "Crusher Korr"),
        ] {
            let fid = find_creature_by_tag(&r, tag).expect("fighter spawned");
            let name = r
                .creature_of(fid)
                .unwrap()
                .data
                .stats
                .first_name
                .strings
                .first()
                .map(|s| String::from_utf8_lossy(&s.1).into_owned())
                .unwrap_or_default();
            assert_eq!(name, exp_name, "fighter {:?} display name mismatch", String::from_utf8_lossy(tag));
        }
        let (_, j5, _, _) = custom_journal_entry(JRL_UFC_CIRCUIT, 5).unwrap();
        assert!(j5.contains("Iron-Jaw Torv") && j5.contains("Switchblade Vexx") && j5.contains("Tala the Viper") && j5.contains("Crusher Korr"));
        let (_, j6, _, _) = custom_journal_entry(JRL_UFC_CIRCUIT, 6).unwrap();
        assert!(j6.contains("Switchblade Vexx") && j6.contains("Tala the Viper") && j6.contains("Crusher Korr"));
        let (_, j7, _, _) = custom_journal_entry(JRL_UFC_CIRCUIT, 7).unwrap();
        assert!(j7.contains("Tala the Viper") && j7.contains("Crusher Korr"));
        let (_, j0, _, _) = custom_journal_entry(JRL_UFC_CIRCUIT, 0).unwrap();
        assert!(j0.contains("Iron-Jaw Torv"));
    }

    #[test]
    fn dojo_extended_globals_and_vo_acting_notes_zero_vanilla_slots_and_zero_collisions() {
        // 1. PR_UFC_RLY_MASK & PR_UFC_DOJO_IDX consume ZERO vanilla slots at 1,000/1,000 full table!
        let mut server = Server::blank_for_test();
        for i in 0..1000u32 {
            let k = format!("VAN_SLOT_{i:04}");
            assert!(globals::add(&mut server.globals, k.as_bytes(), globals::KIND_NUMBER).is_some());
        }
        let mut r = Runner::new(server, Definitions::parse("").unwrap());
        ensure_globals(&mut r);
        assert_eq!(r.server.globals.counts(), [0, 1000, 0, 0]);
        set_global(&mut r, GLOBAL_UFC_RLY_MASK, RLY_BOOKCASE_OPEN | RLY_BOUT_ACTIVE | 0b010);
        set_global(&mut r, GLOBAL_UFC_DOJO_IDX, 7);
        let gff = tsl_world::save::globals::write_table(&r.server.globals);
        let mut reloaded = tsl_world::save::globals::new_table();
        for i in 0..1000u32 {
            let k = format!("VAN_SLOT_{i:04}");
            globals::add(&mut reloaded, k.as_bytes(), globals::KIND_NUMBER).unwrap();
        }
        tsl_world::save::globals::load(&mut reloaded, &gff).expect("reload GLOBALVARS.res");
        assert_eq!(reloaded.counts(), [0, 1000, 0, 0]);
        assert_eq!(
            globals::get_value_number(&reloaded, GLOBAL_UFC_RLY_MASK.as_bytes()).1,
            RLY_BOOKCASE_OPEN | RLY_BOUT_ACTIVE | 0b010
        );
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_UFC_DOJO_IDX.as_bytes()).1, 7);

        // 2. Validate all 22 DOJO_VO_ACTING_NOTES: 20 live Orpheus-3B clips (`pr_ufc_ann_01..12` +
        //    `pr_ufc_ftr_01..08`, verified on disk `.wav`+`.lip` + verbatim transcript match!) and
        //    2 cleanly staged clips (`pr_w6_ufc_06`, `pr_w6_ufc_09`, 0 pack/override collisions!).
        assert_eq!(DOJO_VO_ACTING_NOTES.len(), 22);
        let mut seen = std::collections::HashSet::new();
        let mut live_count = 0usize;
        let mut staged_count = 0usize;
        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("repo root");
        let ov_dir = repo_root.join("pack").join("override");
        let w7_manifest = std::fs::read_to_string(
            repo_root.join("tools").join("assets").join("wave7_ufc_dojo_vo_manifest.json"),
        )
        .expect("wave7_ufc_dojo_vo_manifest.json must exist on disk");
        for note in DOJO_VO_ACTING_NOTES {
            assert!(!note.canonical_no_clone);
            assert!(seen.insert(note.proposed_vo_resref), "duplicate {}", note.proposed_vo_resref);
            assert!(matches!(note.dramatic_stakes, "routine" | "tense" | "high_stakes" | "climactic"));
            assert!(note.acting_direction.is_ascii() && note.acting_direction.len() >= 40);
            assert!(note.line_text.is_ascii() && !note.line_text.trim().is_empty());
            assert!(!note.line_text.contains('*') && !note.line_text.contains('{'));
            if note.proposed_vo_resref.starts_with("pr_ufc_ann_")
                || note.proposed_vo_resref.starts_with("pr_ufc_ftr_")
            {
                live_count += 1;
                let wav = ov_dir.join(format!("{}.wav", note.proposed_vo_resref));
                let lip = ov_dir.join(format!("{}.lip", note.proposed_vo_resref));
                assert!(wav.is_file(), "missing live WAV: {}", wav.display());
                assert!(lip.is_file(), "missing live LIP: {}", lip.display());
                let expected_json_line = format!("\"text\": \"{}\"", note.line_text);
                assert!(
                    w7_manifest.contains(&expected_json_line),
                    "{} subtitle must match wave7_ufc_dojo_vo_manifest.json verbatim: {}",
                    note.proposed_vo_resref,
                    note.line_text
                );
            } else {
                staged_count += 1;
                assert!(matches!(note.proposed_vo_resref, "pr_w6_ufc_06" | "pr_w6_ufc_09"));
                let wav = ov_dir.join(format!("{}.wav", note.proposed_vo_resref));
                let lip = ov_dir.join(format!("{}.lip", note.proposed_vo_resref));
                assert!(!wav.is_file() && !lip.is_file(), "staged {} collides with override", note.proposed_vo_resref);
            }
        }
        assert_eq!(live_count, 20, "all 20 pr_ufc_ann_01..12 + pr_ufc_ftr_01..08 clips must be wired live");
        assert_eq!(staged_count, 2, "only pr_w6_ufc_06 & pr_w6_ufc_09 remain staged");
        // Verify UFC-sized Octagon diameter constant (`10.0 m`, walkable `9.30 m`).
        assert!((TEL_RING_DIAMETER_M - 10.0).abs() < 1e-4);
        assert!(TEL_RING_WALK_APOTHEM * 2.0 >= 9.0);
    }

    #[test]
    fn live_207tel_dojo_bookcase_lounge_recovery_and_shadow_spots_on_real_walkmesh() {
        let game = [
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
        .find(|p| p.join("chitin.key").is_file());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "207tel").expect("load 207tel");
        let mut lr = Runner::new(server, defs);
        // Snapshot all retail `207tel.git` placeables and doors BEFORE custom spawns.
        let retail_obstacles: Vec<(String, [f32; 3])> = lr
            .server
            .area
            .as_ref()
            .expect("area")
            .objects
            .values()
            .filter_map(|t| match t {
                Thing::Placeable(p) => Some((
                    String::from_utf8_lossy(&p.object.tag).into_owned(),
                    p.object.position(),
                )),
                Thing::Door(d) => Some((
                    String::from_utf8_lossy(&d.object.tag).into_owned(),
                    d.object.position(),
                )),
                _ => None,
            })
            .collect();
        ensure_module_spawns(&mut lr);

        let area = lr.server.area.as_ref().expect("area");
        // Verify bookcase trigger, all 3 Dojo lounge recovery spots, fresh relay corners, and all 4 shadow spots!
        let spots: &[(&str, [f32; 3])] = &[
            ("bookcase", TEL_DOJO_BOOKCASE_POS),
            ("lounge_0", TEL_DOJO_LOUNGE_RECOVERY_SPOTS[0]),
            ("lounge_1", TEL_DOJO_LOUNGE_RECOVERY_SPOTS[1]),
            ("lounge_2", TEL_DOJO_LOUNGE_RECOVERY_SPOTS[2]),
            ("corner_pc", TEL_RING_CORNER_CHALLENGER),
            ("corner_opp", TEL_RING_CORNER_DEFENDER),
            ("shadow_torv", TEL_RING_TORV_SHADOW),
            ("shadow_vexx", TEL_RING_VEXX_SHADOW),
            ("shadow_tala", TEL_RING_TALA_SHADOW),
            ("shadow_korr", TEL_RING_KORR_SHADOW),
        ];
        for &(label, pos) in spots {
            let pt = [pos[0], pos[1], pos[2] + 0.3];
            assert!(area.walkmesh.position_walkable(pt).unwrap_or(false), "{label} {pos:?} not walkable on live 207tel");
            let (wz, _) = area.walkmesh.compute_height(pt, true, None).expect("compute_height");
            assert!((pos[2] - wz).abs() < 0.06, "{label} z={} vs wok_z={wz}", pos[2]);
        }
        // All 3 Dojo lounge recovery spots must be >= 1.1 m apart (zero stacking!) AND >= 1.2 m
        // clear of every retail `207tel.git` placeable/chair and door (zero clipping!).
        for i in 0..3 {
            for j in (i + 1)..3 {
                let a = TEL_DOJO_LOUNGE_RECOVERY_SPOTS[i];
                let b = TEL_DOJO_LOUNGE_RECOVERY_SPOTS[j];
                let dist = (a[0] - b[0]).hypot(a[1] - b[1]);
                assert!(dist >= 1.1, "lounge recovery spots {i} & {j} too close ({dist:.2} m)");
            }
            let sp = TEL_DOJO_LOUNGE_RECOVERY_SPOTS[i];
            for (tag, opos) in &retail_obstacles {
                let d = (sp[0] - opos[0]).hypot(sp[1] - opos[1]);
                assert!(
                    d >= 1.2,
                    "lounge recovery spot {i} {sp:?} collides with retail 207tel obstacle `{tag}` at {opos:?} ({d:.2} m < 1.2 m)"
                );
            }
        }
        // Verify Chamber 1 Lobby/Gym containment (`X in [24.6..33.0], Y in [-18.2..-11.8]`) for
        // Announcer, all 4 fighters, all 4 shadowboxing targets, AND all 3 KO recovery spots!
        let in_gym_safe_box = |p: [f32; 3]| {
            p[0] >= 24.6 && p[0] <= 33.0 && p[1] >= -18.2 && p[1] <= -11.8
        };
        for (label, pos) in [
            ("announcer", TEL_RING_ANN),
            ("torv", TEL_RING_TORV_HOME),
            ("vexx", TEL_RING_VEXX_HOME),
            ("tala", TEL_RING_TALA_HOME),
            ("korr", TEL_RING_KORR_HOME),
            ("shadow_torv", TEL_RING_TORV_SHADOW),
            ("shadow_vexx", TEL_RING_VEXX_SHADOW),
            ("shadow_tala", TEL_RING_TALA_SHADOW),
            ("shadow_korr", TEL_RING_KORR_SHADOW),
            ("lounge_0", TEL_DOJO_LOUNGE_RECOVERY_SPOTS[0]),
            ("lounge_1", TEL_DOJO_LOUNGE_RECOVERY_SPOTS[1]),
            ("lounge_2", TEL_DOJO_LOUNGE_RECOVERY_SPOTS[2]),
        ] {
            assert!(
                in_gym_safe_box(pos) && is_inside_telos_dojo_lobby(pos),
                "{label} {pos:?} must sit inside Chamber 1 Lobby/Gym X=[24.6..33.0], Y=[-18.2..-11.8]"
            );
        }
        // Bout corners & East Octagon center sit strictly inside Chamber 2 East Octagon (`[39.20, -13.50]`)!
        assert!(is_inside_telos_east_octagon(TEL_OCTAGON_CENTER));
        assert!(is_inside_telos_east_octagon(TEL_RING_CORNER_CHALLENGER));
        assert!(is_inside_telos_east_octagon(TEL_RING_CORNER_DEFENDER));
        assert!(!is_inside_telos_east_octagon(TEL_RING_CENTER), "pr_tel_ring_rm anchor stays in Chamber 1");
        assert!(
            module_lights("207tel")
                .iter()
                .any(|l| (l.position[0] - TEL_OCTAGON_CENTER[0]).hypot(l.position[1] - TEL_OCTAGON_CENTER[1]) < 1.0),
            "module_lights(\"207tel\") must illuminate Chamber 2 East Octagon [39.20, -13.50]"
        );
    }
}
