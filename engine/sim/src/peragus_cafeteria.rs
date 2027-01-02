//! Project Redemption -- Entry #124 #2: `105per` Peragus Dormitories Cafeteria
//! Miner Last-Stand Forensic Cache & Hardened Mining Droids (`peragus_cafeteria.rs`).
//!
//! Structured cleanly per Entry #107 along two decoupled boundaries:
//! 1. [`core`] -- Generic, engine-portable hardened-droid encounter specification,
//!    Lane C barricade geometric clearance solver, hivemind identity contract,
//!    forensic check / salvage eligibility rules, and Hardened Rule 12 (Entry #138)
//!    prose lint with zero KOTOR II ResRefs or `tsl-sim` globals.
//! 2. Simulation Adapter -- Wires [`core`] into `tsl-sim` exclusively on `105per`:
//!    - Spawns 3 hardened / battle-scarred mining droids (`pr_105_hdroid1..3`) grounded
//!      on live `105per.wok` around the Cafeteria (`105PERo`) sunken pit and upper
//!      north concourse, clear of all 6 Lane C `pr_per105_cafe_barricade` colliders,
//!      doors, steam vents, and retail creatures, with `is_pc = 0`, `Race = 5`,
//!      `FactionID = 1`, Lv 2-5 Peragus combat stats (`HP 34..46`, `AC 3..4`,
//!      `CR 2.5..3.0`) awarding real combat XP via `kill_xp::award`, droppable
//!      authentic mining salvage, and display names that link automatically into
//!      Lane A's `MiningDroidHivemind` (`is_mining_droid_creature`).
//!    - Spawns an interactive **Miner Barricade Case** (`pr_105_caf_log`, native
//!      Peragus `PLC_MetalBox` appearance row `72`) behind the miners' upper south
//!      barricade hosting Foreman Renn's shift-three lockout log (`pr_105_caf_dlg`,
//!      `computer_type = 1`, `sound = [0; 16]`, Rule 10/12/13 compliant, Escape-safe,
//!      one-shot salvage, and Exile-only `[Intelligence 13 / Computer Use 5]`
//!      Maintenance Admin routing cross-check).
//!    - Persists encounter deployment, log inspection, one-shot salvage, and forensic
//!      cross-check in free bits `3..=6` of existing `Image::extended` global
//!      `PR_PERAGUS_EX` (`0` new global keys, `0` vanilla `GLOBALVARS.res` slots,
//!      and strictly `0` Peragus faction reputation changes).
//!
//! Zero retail files modified. Pure 7-bit ASCII strings throughout.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals::{self, KIND_NUMBER};
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::exile_pc;
use crate::early_wisint_checks::{
    GLOBAL_PERAGUS_EX, exile_effective_computer_use, exile_effective_intelligence,
    is_exile_controlled,
};
use crate::phase_a::active_module_lower;
use crate::script::Runner;

// =================================================================================================
// 1. Generic Engine-Portable Core (Entry #107 -- Zero KOTOR II ResRefs or Globals)
// =================================================================================================

pub mod core {
    /// Tactical role of a hardened mining droid holding the cafeteria breach.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CafeteriaDroidRole {
        /// Heavy weld-reinforced Mark II unit advancing down the sunken pit center.
        LeadTank,
        /// Battle-scarred Mark I unit holding the south pit crossfire lane.
        FlankSuppressor,
        /// Battle-scarred Mark II unit firing from the upper north concourse.
        BreachGrenadier,
    }

    /// Engine-portable specification for one cafeteria last-stand mining droid.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct HardenedDroidSpec {
        pub role: CafeteriaDroidRole,
        pub tag: &'static str,
        pub display_name: &'static str,
        pub anchor: [f32; 3],
        pub facing_rad: f32,
        pub base_hp: i16,
        pub natural_ac: u8,
        pub droid_level: u8,
        pub challenge_rating: f32,
        pub strength: u8,
        pub dexterity: u8,
        pub constitution: u8,
    }

    /// Minimum horizontal clearance (meters) from any Lane C barricade / bulkhead center.
    pub const MIN_BARRICADE_CLEARANCE_M: f32 = 1.80;

    /// Exile-only Intelligence threshold for the Maintenance Admin routing audit.
    pub const FORENSIC_INT_DC: i32 = 13;
    /// Exile-only Computer Use threshold for the Maintenance Admin routing audit.
    pub const FORENSIC_COMP_DC: i32 = 5;
    /// One-shot XP granted for recovering the miners' barricade supply case.
    pub const SALVAGE_CLEAR_XP: i32 = 125;
    /// One-shot bonus XP granted for auditing the manual damper override hash.
    pub const FORENSIC_BONUS_XP: i32 = 150;

    /// Exact Lane C `8c86cf0` `105per` cafeteria barricade & south blast-collapse centers
    /// (`6` `pr_per105_cafe_barricade` + `1` `pr_per105_blast_collapse`).
    pub const LANE_C_BARRICADE_CENTERS: [[f32; 3]; 7] = [
        [-5.00, -38.75, 8.60],   // sunken pit east wall
        [-6.00, -30.75, 8.60],   // sunken pit NE alcove
        [-6.00, -44.50, 8.60],   // sunken pit SE alcove
        [-25.75, -26.30, 10.00], // upper NW concourse wall
        [-10.50, -26.30, 10.00], // upper north concourse
        [-8.00, -49.10, 10.00],  // upper south concourse
        [-18.10, -55.25, 10.00], // south blast-collapsed tunnel bulkhead
    ];

    /// Three fair Lv 2-5 Peragus hardened / battle-scarred mining droids positioned cleanly
    /// across the sunken pit and upper north concourse of the Dormitories Cafeteria.
    pub const CAFETERIA_DROID_SPECS: [HardenedDroidSpec; 3] = [
        HardenedDroidSpec {
            role: CafeteriaDroidRole::LeadTank,
            tag: "pr_105_hdroid1",
            display_name: "Hardened Mining Droid",
            anchor: [-14.00, -32.00, 8.60],
            facing_rad: -2.45,
            base_hp: 46,
            natural_ac: 4,
            droid_level: 4,
            challenge_rating: 3.0,
            strength: 14,
            dexterity: 12,
            constitution: 14,
        },
        HardenedDroidSpec {
            role: CafeteriaDroidRole::FlankSuppressor,
            tag: "pr_105_hdroid2",
            display_name: "Battle-Scarred Mining Droid",
            anchor: [-14.00, -44.00, 8.60],
            facing_rad: 2.35,
            base_hp: 34,
            natural_ac: 3,
            droid_level: 3,
            challenge_rating: 2.5,
            strength: 12,
            dexterity: 14,
            constitution: 12,
        },
        HardenedDroidSpec {
            role: CafeteriaDroidRole::BreachGrenadier,
            tag: "pr_105_hdroid3",
            display_name: "Battle-Scarred Mining Droid",
            anchor: [-20.00, -28.00, 10.00],
            facing_rad: -1.45,
            base_hp: 38,
            natural_ac: 3,
            droid_level: 3,
            challenge_rating: 2.5,
            strength: 12,
            dexterity: 14,
            constitution: 13,
        },
    ];

    /// Grounded anchor for the miners' forensic barricade supply case on the upper south concourse.
    pub const BARRICADE_CASE_ANCHOR: [f32; 3] = [-12.00, -48.00, 10.00];
    pub const BARRICADE_CASE_BEARING_RAD: f32 = 0.25;

    /// Persistent cafeteria progress flags (stored in `PR_PERAGUS_EX` bits `3..=6`).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CafeteriaProgressFlags {
        pub encounter_spawned: bool,
        pub log_read: bool,
        pub salvage_claimed: bool,
        pub forensic_checked: bool,
    }

    pub const FLAG_ENCOUNTER_SPAWNED: u8 = 1 << 3;
    pub const FLAG_LOG_READ: u8 = 1 << 4;
    pub const FLAG_SALVAGE_CLAIMED: u8 = 1 << 5;
    pub const FLAG_FORENSIC_CHECKED: u8 = 1 << 6;
    pub const CAFETERIA_FLAG_MASK: u8 =
        FLAG_ENCOUNTER_SPAWNED | FLAG_LOG_READ | FLAG_SALVAGE_CLAIMED | FLAG_FORENSIC_CHECKED;

    impl CafeteriaProgressFlags {
        /// Unpacks cafeteria bits `3..=6` from a raw `u8` bitmask without reading bits `0..=2`.
        #[must_use]
        pub const fn from_raw_byte(raw: u8) -> Self {
            Self {
                encounter_spawned: raw & FLAG_ENCOUNTER_SPAWNED != 0,
                log_read: raw & FLAG_LOG_READ != 0,
                salvage_claimed: raw & FLAG_SALVAGE_CLAIMED != 0,
                forensic_checked: raw & FLAG_FORENSIC_CHECKED != 0,
            }
        }

        /// Merges cafeteria bits `3..=6` back into `existing_byte`, preserving all unrelated bits.
        #[must_use]
        pub const fn merge_into_byte(self, existing_byte: u8) -> u8 {
            let cleared = existing_byte & !CAFETERIA_FLAG_MASK;
            let mut bits = 0u8;
            if self.encounter_spawned {
                bits |= FLAG_ENCOUNTER_SPAWNED;
            }
            if self.log_read {
                bits |= FLAG_LOG_READ;
            }
            if self.salvage_claimed {
                bits |= FLAG_SALVAGE_CLAIMED;
            }
            if self.forensic_checked {
                bits |= FLAG_FORENSIC_CHECKED;
            }
            cleared | bits
        }
    }

    /// Pure decision outcome for the Exile-only Maintenance Admin routing audit.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ForensicCheckOutcome {
        AlreadyClaimed,
        Eligible,
        RequirementsNotMet,
    }

    /// Evaluates whether the player may perform the Exile-only forensic routing cross-check.
    #[must_use]
    pub const fn evaluate_forensic_check(
        flags: CafeteriaProgressFlags,
        exile_controlled: bool,
        exile_int: i32,
        exile_comp_use: i32,
    ) -> ForensicCheckOutcome {
        if flags.forensic_checked {
            return ForensicCheckOutcome::AlreadyClaimed;
        }
        if !exile_controlled {
            return ForensicCheckOutcome::RequirementsNotMet;
        }
        if exile_int >= FORENSIC_INT_DC || exile_comp_use >= FORENSIC_COMP_DC {
            ForensicCheckOutcome::Eligible
        } else {
            ForensicCheckOutcome::RequirementsNotMet
        }
    }

    /// Evaluates whether the one-shot barricade supply cache is still unclaimed.
    #[must_use]
    pub const fn can_claim_salvage(flags: CafeteriaProgressFlags) -> bool {
        !flags.salvage_claimed
    }

    /// Returns the shortest horizontal (XY) distance from `pos` to any Lane C barricade center.
    #[must_use]
    pub fn min_2d_distance_to_barricades(pos: [f32; 3]) -> f32 {
        let mut best = f32::INFINITY;
        for b in LANE_C_BARRICADE_CENTERS {
            let dx = pos[0] - b[0];
            let dy = pos[1] - b[1];
            let d = (dx * dx + dy * dy).sqrt();
            if d < best {
                best = d;
            }
        }
        best
    }

    /// Pure contract check mirroring `tsl_render::hivemind_ai::is_mining_droid_creature` so our
    /// cafeteria droids always link into Lane A's `MiningDroidHivemind` automatically.
    #[must_use]
    pub fn is_hivemind_compatible_identity(tag: &str, display_name: &str) -> bool {
        let tl = tag.trim().to_ascii_lowercase();
        let nl = display_name.trim().to_ascii_lowercase();
        let excluded = [tl.as_str(), nl.as_str()].into_iter().any(|s| {
            s.contains("pr_106_boss")
                || s.contains("prototype mining droid")
                || s.contains("hk47")
                || s.contains("hk50")
                || s.contains("turret")
                || s.contains("fire suppression")
                || s.contains("freeze ray")
                || s.contains("floating")
                || s.contains("telos")
                || s.contains("holo")
        });
        if excluded {
            return false;
        }
        nl.contains("mining droid")
            || nl.contains("excavator droid")
            || nl.contains("maintenance droid")
    }

    /// Entry #138 Hardened Rule 12 banned-slop and raw-module-code lint tokens.
    pub const BANNED_SLOP_TOKENS: [&str; 11] = [
        "echo",
        "wound",
        "fracture",
        "hollow pull",
        "unbroken chain",
        "palindrome",
        "symphony",
        "pendulum",
        "ghosts do not",
        "105per",
        "101per",
    ];

    /// Returns `true` if `text` contains any non-ASCII byte or Entry #138 banned slop token.
    #[must_use]
    pub fn violates_hardened_rule12(text: &str) -> bool {
        if !text.is_ascii() {
            return true;
        }
        let lower = text.to_ascii_lowercase();
        BANNED_SLOP_TOKENS.iter().any(|tok| lower.contains(tok))
    }
}

use core::{
    BARRICADE_CASE_ANCHOR, BARRICADE_CASE_BEARING_RAD, CAFETERIA_DROID_SPECS,
    CafeteriaDroidRole, CafeteriaProgressFlags, FORENSIC_BONUS_XP, ForensicCheckOutcome,
    HardenedDroidSpec, MIN_BARRICADE_CLEARANCE_M, SALVAGE_CLEAR_XP, can_claim_salvage,
    evaluate_forensic_check, min_2d_distance_to_barricades,
};

// =================================================================================================
// 2. Constants, Tags, Appearances & Script ResRefs (All <= 16 Lowercase ASCII Bytes)
// =================================================================================================

/// Target module for Entry #124 #2 (Peragus Dormitories).
pub const TARGET_MODULE: &str = "105per";

/// Tag & template ResRef for the miners' forensic barricade supply case (`<= 16` bytes).
pub const TAG_CAF_LOG: &[u8] = b"pr_105_caf_log";
pub const TPL_CAF_LOG: &str = "pr_105_caf_log";
pub const DLG_CAF_LOG: &str = "pr_105_caf_dlg";

/// Custom `OnUsed` object script for `pr_105_caf_log` (`<= 16` bytes).
pub const S_OBJ_CAF_LOG_USE: &str = "pr_105_caf_u";

// Custom dialogue conditional & action scripts (`<= 16` lowercase ASCII bytes).
pub const S_CHK_NEED_SALVAGE: &str = "pr_c5_nsalv";
pub const S_CHK_HAS_SALVAGE: &str = "pr_c5_ysalv";
pub const S_CHK_FORENSIC: &str = "pr_c5_fchk";
pub const S_CHK_FORENSIC_ROOT: &str = "pr_c5_froot";
pub const S_ACT_MARK_READ: &str = "pr_c5_read";
pub const S_ACT_CLAIM_SALVAGE: &str = "pr_c5_salv";
pub const S_ACT_COMMIT_FORENSIC: &str = "pr_c5_fok";

const _: () = {
    assert!(GLOBAL_PERAGUS_EX.len() <= 21);
    assert!(TAG_CAF_LOG.len() <= 16);
    assert!(TPL_CAF_LOG.len() <= 16);
    assert!(DLG_CAF_LOG.len() <= 16);
    assert!(S_OBJ_CAF_LOG_USE.len() <= 16);
    assert!(S_CHK_NEED_SALVAGE.len() <= 16);
    assert!(S_CHK_HAS_SALVAGE.len() <= 16);
    assert!(S_CHK_FORENSIC.len() <= 16);
    assert!(S_CHK_FORENSIC_ROOT.len() <= 16);
    assert!(S_ACT_MARK_READ.len() <= 16);
    assert!(S_ACT_CLAIM_SALVAGE.len() <= 16);
    assert!(S_ACT_COMMIT_FORENSIC.len() <= 16);
};

// Verified retail `105per` appearances & faction / race IDs.
const APP_MINING_DROID_MK1: u16 = 460;
const APP_MINING_DROID_MK2: u16 = 583;
const SOUNDSET_MINING_DROID: u16 = 23;
const RACE_DROID: u16 = 5;
/// `classes.2da` row `6`: `CombatDroid` (required so save-reload never rejects with `NO_CLASSES`).
const CLASS_COMBAT_DROID: u8 = 6;
const GENDER_NONE: u8 = 2;
const ALIGNMENT_NEUTRAL: u16 = 50;
const BODY_BAG_DROID_REMAINS: u8 = 4;
const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;
/// `placeables.2da` row `72` (`MetalBox_octagonal`, `PLC_MetalBox` -- native to `105per`).
const PLC_APP_METAL_BOX: u32 = 72;
/// `SLOT_RIGHTWEAPON` bitmask (`0x10`).
const SLOT_RIGHTWEAPON: u32 = 0x10;

/// Verified retail salvage items granted once from the Miner Barricade Case.
pub const BARRICADE_SALVAGE_ITEMS: [&str; 4] = [
    "g_i_medeqpmnt01", // Medpac
    "g_i_parts01",     // Parts
    "g_w_iongren01",   // Ion Grenade
    "u_r_powe_01",     // Blaster Power Cell upgrade
];

// =================================================================================================
// 3. Persistent Flag Helpers (`PR_PERAGUS_EX` bits `3..=6`, `0` Vanilla Slots)
// =================================================================================================

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, KIND_NUMBER);
    }
}

fn read_progress_flags(runner: &Runner) -> CafeteriaProgressFlags {
    let raw = if globals::find(&runner.server.globals, GLOBAL_PERAGUS_EX.as_bytes()).is_some() {
        globals::get_value_number(&runner.server.globals, GLOBAL_PERAGUS_EX.as_bytes()).1
    } else {
        0
    };
    CafeteriaProgressFlags::from_raw_byte(raw)
}

fn write_progress_flags(runner: &mut Runner, flags: CafeteriaProgressFlags) {
    ensure_number_global(runner, GLOBAL_PERAGUS_EX);
    let current =
        globals::get_value_number(&runner.server.globals, GLOBAL_PERAGUS_EX.as_bytes()).1;
    let next = flags.merge_into_byte(current);
    globals::set_value_number(&mut runner.server.globals, GLOBAL_PERAGUS_EX.as_bytes(), next);
}

fn res16(s: &str) -> Res {
    if s.is_empty() {
        [0; 16]
    } else {
        res_from_text(s.as_bytes())
    }
}

// =================================================================================================
// 4. Reward & Item Helpers (Strictly Zero Peragus Faction Reputation Impact!)
// =================================================================================================

fn award_exile_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let saved = runner.server.party.controlled;
    if saved.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        owner,
    );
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

fn build_item_from_template(runner: &mut Runner, template: &str, droppable: bool) -> tsl_world::Item {
    let id = runner.server.ids.allocate(false);
    let mut item = tsl_world::Item::new(id);
    let name = res16(template);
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
    if droppable {
        item.flags |= tsl_world::item::flags::DROPABLE;
    }
    item
}

fn give_party_item(runner: &mut Runner, template: &str) {
    let item = build_item_from_template(runner, template, false);
    runner.server.party.items.push(item);
}

// =================================================================================================
// 5. Dialogue Builder (`pr_105_caf_dlg` -- Rule 10 Silent Computer Readout, Rule 12/13 Compliant)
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

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn link_to(index: u32, active: &str) -> Link {
    Link {
        active: res16(active),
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

fn dlg_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res16(script),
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

/// Builds the in-memory forensic barricade log & one-shot salvage dialogue (`pr_105_caf_dlg`).
///
/// Every entry node has `script == [0; 16]` (Escape-safe) and `sound == [0; 16]` (`computer_type = 1`,
/// Rule 10 clean). All prose is pure 7-bit ASCII concrete shift evidence (Entry #138 Rule 12)
/// capped at 1-2 short sentences per node (Rule 13).
pub fn build_barricade_case_dlg() -> Dlg {
    let entries = vec![
        // E0: Root when salvage has NOT been claimed yet.
        dlg_node(
            "A scorched metal supply case sits tucked behind the miners' welded cafeteria tables. Clipped to the latch is Foreman Renn's shift-three barricade datapad, still blinking on reserve power.",
            "",
            vec![
                link_to(0, ""),
                link_to(8, S_CHK_NEED_SALVAGE),
                link_to(9, S_CHK_FORENSIC_ROOT),
                link_to(10, ""),
            ],
        ),
        // E1: Root after salvage has been claimed.
        dlg_node(
            "The scorched barricade case stands open and picked clean. Foreman Renn's cracked shift-three datapad still holds the final cafeteria lockout transcript on its screen.",
            "",
            vec![
                link_to(0, ""),
                link_to(9, S_CHK_FORENSIC_ROOT),
                link_to(10, ""),
            ],
        ),
        // E2: Shift-3 Log 04:18.
        dlg_node(
            "SHIFT-3 LOG [04:18]: Six Mark I and II excavators cut straight through Dormitory Bulkhead C with mining lasers. Twelve miners dragged mess tables into a kill-box and welded the joints shut.",
            "",
            vec![link_to(1, ""), link_to(5, "")],
        ),
        // E3: Shift-3 Log 04:31.
        dlg_node(
            "SHIFT-3 LOG [04:31]: Three droids took heavy blaster hits and kept advancing with welded hull patches. Turbolift recall failed -- power shunted to the dormitory gas dampers under Maintenance Admin.",
            "",
            vec![link_to(2, ""), link_to(5, "")],
        ),
        // E4: Shift-3 Log 04:44.
        dlg_node(
            "SHIFT-3 LOG [04:44]: Vent seals locked from outside; gas pressure rising in the dorm wing. Leaving spare power cells and medpacs in the case behind the south line -- if rescue reaches us, aim for the joints.",
            "",
            vec![
                link_to(3, S_CHK_FORENSIC),
                link_to(4, S_CHK_NEED_SALVAGE),
                link_to(5, ""),
            ],
        ),
        // E5: Exile-only Maintenance Admin routing audit readout (Escape-safe preview).
        dlg_node(
            "ROUTING AUDIT: The damper override did not originate from the automated safety relay. A manual voice-authenticated command rerouted the dormitory gas vents while keeping the cafeteria laser-droids active.",
            "",
            vec![link_to(6, S_CHK_FORENSIC), link_to(7, "")],
        ),
        // E6: Salvage claimed confirmation.
        dlg_node(
            "Inside the scorched case you recover a field medpac, a satchel of droid repair parts, an ion grenade, and a tuned blaster power cell wrapped in insulation tape.",
            "",
            vec![link_to(0, ""), link_to(5, "")],
        ),
        // E7: Forensic commit confirmation.
        dlg_node(
            "You save the timestamp hash to your datapad. Every bulkhead seal and droid patrol in the dormitory wing followed a deliberate containment sequence.",
            "",
            vec![link_to(4, S_CHK_NEED_SALVAGE), link_to(5, "")],
        ),
    ];

    let replies = vec![
        // R0: Read Shift-3 Log -> E2 (sets log_read flag).
        dlg_node(
            "Read Foreman Renn's shift-three barricade log.",
            S_ACT_MARK_READ,
            vec![link_to(2, "")],
        ),
        // R1: Scroll -> E3.
        dlg_node("Scroll to the next timestamp.", "", vec![link_to(3, "")]),
        // R2: Scroll -> E4.
        dlg_node("Read the final entry.", "", vec![link_to(4, "")]),
        // R3: Exile-only forensic check from E4 -> E5.
        dlg_node(
            "[Intelligence 13 / Computer Use 5] Pull the Maintenance Admin routing hash that locked the turbolift and gas dampers.",
            "",
            vec![link_to(5, "")],
        ),
        // R4: Claim salvage from E4/E7 -> E6 (commits salvage + XP idempotently).
        dlg_node(
            "Open the supply case and salvage the miners' remaining gear.",
            S_ACT_CLAIM_SALVAGE,
            vec![link_to(6, "")],
        ),
        // R5: End cleanly.
        dlg_node("Set the datapad down.", "", Vec::new()),
        // R6: Confirm forensic audit from E5 -> E7 (commits bonus XP idempotently).
        dlg_node(
            "Log the manual override signature. Whoever sealed the miners in here wanted the survivors pinned in the crossfire.",
            S_ACT_COMMIT_FORENSIC,
            vec![link_to(7, "")],
        ),
        // R7: Back out of audit preview without committing.
        dlg_node("Close the diagnostic readout.", "", Vec::new()),
        // R8: Direct salvage from E0 -> E6.
        dlg_node(
            "Pop the latch and salvage the miners' barricade supplies.",
            S_ACT_CLAIM_SALVAGE,
            vec![link_to(6, "")],
        ),
        // R9: Direct forensic check from Root if log already read -> E5.
        dlg_node(
            "[Intelligence 13 / Computer Use 5] Inspect the Maintenance Admin override hash on Foreman Renn's datapad.",
            "",
            vec![link_to(5, "")],
        ),
        // R10: Leave from Root.
        dlg_node("Leave the barricade case alone.", "", Vec::new()),
    ];

    let cycle = angle_cycle(&[0; 16]);
    let starting = vec![
        link_to(0, S_CHK_NEED_SALVAGE),
        link_to(1, S_CHK_HAS_SALVAGE),
    ];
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

fn register_dialogues(runner: &mut Runner) {
    runner
        .server
        .dialogue
        .custom_dlgs
        .insert(DLG_CAF_LOG.to_string(), build_barricade_case_dlg());
}

// =================================================================================================
// 6. Custom Dialogue & Object Script Dispatch (Wired in `dialogue.rs` & `script.rs`)
// =================================================================================================

/// Handles `pr_105_caf_dlg` conditional and reply-action scripts.
pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    object: u32,
) -> Option<Option<i32>> {
    match name {
        S_CHK_NEED_SALVAGE => {
            let flags = read_progress_flags(runner);
            Some(Some(i32::from(can_claim_salvage(flags))))
        }
        S_CHK_HAS_SALVAGE => {
            let flags = read_progress_flags(runner);
            Some(Some(i32::from(!can_claim_salvage(flags))))
        }
        S_CHK_FORENSIC => {
            let flags = read_progress_flags(runner);
            let exile_ok = is_exile_controlled(runner);
            let intel = i32::from(exile_effective_intelligence(runner));
            let comp = exile_effective_computer_use(runner);
            let outcome = evaluate_forensic_check(flags, exile_ok, intel, comp);
            Some(Some(i32::from(outcome == ForensicCheckOutcome::Eligible)))
        }
        S_CHK_FORENSIC_ROOT => {
            let flags = read_progress_flags(runner);
            if !flags.log_read {
                return Some(Some(0));
            }
            let exile_ok = is_exile_controlled(runner);
            let intel = i32::from(exile_effective_intelligence(runner));
            let comp = exile_effective_computer_use(runner);
            let outcome = evaluate_forensic_check(flags, exile_ok, intel, comp);
            Some(Some(i32::from(outcome == ForensicCheckOutcome::Eligible)))
        }
        S_ACT_MARK_READ => {
            let mut flags = read_progress_flags(runner);
            if !flags.log_read {
                flags.log_read = true;
                write_progress_flags(runner, flags);
            }
            Some(None)
        }
        S_ACT_CLAIM_SALVAGE => {
            let mut flags = read_progress_flags(runner);
            if can_claim_salvage(flags) {
                flags.salvage_claimed = true;
                write_progress_flags(runner, flags);
                for uti in BARRICADE_SALVAGE_ITEMS {
                    give_party_item(runner, uti);
                }
                award_exile_xp(runner, object, SALVAGE_CLEAR_XP);
            }
            Some(None)
        }
        S_ACT_COMMIT_FORENSIC => {
            let mut flags = read_progress_flags(runner);
            let exile_ok = is_exile_controlled(runner);
            let intel = i32::from(exile_effective_intelligence(runner));
            let comp = exile_effective_computer_use(runner);
            let outcome = evaluate_forensic_check(flags, exile_ok, intel, comp);
            if outcome == ForensicCheckOutcome::Eligible {
                flags.log_read = true;
                flags.forensic_checked = true;
                write_progress_flags(runner, flags);
                award_exile_xp(runner, object, FORENSIC_BONUS_XP);
            }
            Some(None)
        }
        _ => None,
    }
}

/// Handles `OnUsed` for `pr_105_caf_log` (`pr_105_caf_u`), starting `pr_105_caf_dlg`.
pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_CAF_LOG_USE {
        return false;
    }
    register_dialogues(runner);
    let pc = runner
        .server
        .state(self_object)
        .map(|s| s.records.used_by)
        .filter(|&id| id != tsl_nwscript::commands::INVALID)
        .or_else(|| exile_pc(runner))
        .unwrap_or(tsl_nwscript::commands::INVALID);
    if pc == tsl_nwscript::commands::INVALID {
        return true;
    }
    let mut args = vec![
        Value::Object(pc),
        Value::String(DLG_CAF_LOG.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([
        Value::Int(0),
        Value::Int(-1),
        Value::Int(-1),
        Value::Int(0),
    ]);
    let _ = runner.action_call(self_object, "ActionStartConversation", &args, None);
    true
}

// =================================================================================================
// 7. `105per` Cafeteria Spawner (Walkmesh-Grounded, Idempotent, Zero `phase_a.rs` Edits Here)
// =================================================================================================

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

/// Snaps `anchor` vertically onto the live area walkmesh (`compute_height`), preserving XY.
fn snap_to_walkmesh(runner: &Runner, anchor: [f32; 3]) -> [f32; 3] {
    let Some(area) = runner.server.area.as_ref() else {
        return anchor;
    };
    if area.walkmesh.rooms.is_empty() {
        return anchor;
    }
    let probe = [anchor[0], anchor[1], anchor[2] + 0.50];
    if !area.walkmesh.position_walkable(probe).unwrap_or(false) {
        return anchor;
    }
    let z = area
        .walkmesh
        .compute_height(probe, true, None)
        .map(|(h, _)| h)
        .unwrap_or(anchor[2]);
    [anchor[0], anchor[1], z]
}

fn ability_mod(score: u8) -> i8 {
    ((i16::from(score) - 10).div_euclid(2)) as i8
}

fn spawn_hardened_droid(runner: &mut Runner, spec: &HardenedDroidSpec) -> bool {
    if find_creature_by_tag(runner, spec.tag.as_bytes()).is_some() {
        return false;
    }
    debug_assert!(
        min_2d_distance_to_barricades(spec.anchor) >= MIN_BARRICADE_CLEARANCE_M,
        "hardened droid {} violates Lane C barricade clearance",
        spec.tag
    );

    let pos = snap_to_walkmesh(runner, spec.anchor);
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = spec.tag.as_bytes().to_vec();
    // CRITICAL: `Creature::new` defaults `is_pc = 1`; clear all PC/party flags so `kill_xp::award`
    // computes real combat XP and combat targeting treats the droid as a normal hostile enemy.
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;

    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, spec.display_name.as_bytes().to_vec())],
        fetched: false,
    };
    let appearance = match spec.role {
        CafeteriaDroidRole::LeadTank | CafeteriaDroidRole::BreachGrenadier => APP_MINING_DROID_MK2,
        CafeteriaDroidRole::FlankSuppressor => APP_MINING_DROID_MK1,
    };
    c.stats.appearance_type = appearance;
    c.appearance.appearance_type = appearance;
    c.stats.race = RACE_DROID;
    c.stats.gender = GENDER_NONE;
    c.stats.good_evil = ALIGNMENT_NEUTRAL;
    c.stats.base_alignment = ALIGNMENT_NEUTRAL;
    c.stats.faction = FACTION_HOSTILE_1;
    c.sound_set = SOUNDSET_MINING_DROID;
    c.body_bag = BODY_BAG_DROID_REMAINS;

    c.object.max_hp = spec.base_hp as u32;
    c.object.current_hp = spec.base_hp as u32;
    c.current_hit_points_read = spec.base_hp;
    c.stats.natural_ac = spec.natural_ac;
    c.stats.challenge_rating = spec.challenge_rating.to_bits();
    // Populate `CombatDroid` class so saved creatures write a non-empty `ClassList` (never
    // rejected with `NO_CLASSES = 0x5f6` on reload) and compute real BAB / saving throws.
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = CLASS_COMBAT_DROID;
    c.stats.rules.classes[0].level = spec.droid_level;
    // GFF ability order (`tsl_world::creature::ABILITIES`): [Str, Dex, Int, Wis, Con, Cha].
    c.stats.abilities = [spec.strength, spec.dexterity, 10, 10, spec.constitution, 8];
    // RulesStats modifier order (`tsl_rules::Ability`): [Str, Dex, Con, Int, Wis, Cha].
    c.stats.rules.ability_modifiers = [
        ability_mod(spec.strength),
        ability_mod(spec.dexterity),
        ability_mod(spec.constitution),
        0,
        0,
        -1,
    ];

    // Match retail `105per` mining droid AI script slots (`tsl_world::creature::SCRIPTS`).
    for slot in &mut c.scripts {
        slot.clear();
    }
    c.scripts[0] = b"k_def_heartbt01".to_vec(); // ScriptHeartbeat
    c.scripts[1] = b"k_def_percept01".to_vec(); // ScriptOnNotice
    c.scripts[2] = b"k_def_spellat01".to_vec(); // ScriptSpellAt
    c.scripts[3] = b"k_def_attacked01".to_vec(); // ScriptAttacked
    c.scripts[4] = b"k_def_damage01".to_vec(); // ScriptDamaged
    c.scripts[6] = b"k_def_combend01".to_vec(); // ScriptEndRound
    c.scripts[8] = b"k_def_spawn01".to_vec(); // ScriptSpawn
    c.scripts[10] = b"k_def_death01".to_vec(); // ScriptDeath
    c.scripts[11] = b"k_def_userdef01".to_vec(); // ScriptUserDefine
    c.scripts[12] = b"k_def_blocked01".to_vec(); // ScriptOnBlocked

    c.object.set_position(pos.map(f32::to_bits), false);
    c.object.set_orientation(
        [spec.facing_rad.cos(), spec.facing_rad.sin(), 0.0].map(f32::to_bits),
    );

    // Equip verified retail Peragus mining laser & stock droppable salvage in inventory.
    let weapon_uti = match spec.role {
        CafeteriaDroidRole::LeadTank => "heavymininglaser",
        CafeteriaDroidRole::FlankSuppressor | CafeteriaDroidRole::BreachGrenadier => "mininglaser",
    };
    let weapon = build_item_from_template(runner, weapon_uti, false);
    c.equipment.push((SLOT_RIGHTWEAPON, weapon));

    let drops: &[&str] = match spec.role {
        CafeteriaDroidRole::LeadTank => &["g_i_parts01", "g_i_medeqpmnt01"],
        CafeteriaDroidRole::FlankSuppressor => &["g_i_parts01"],
        CafeteriaDroidRole::BreachGrenadier => &["g_w_iongren01", "g_w_sonicgren01"],
    };
    for &uti in drops {
        let drop_item = build_item_from_template(runner, uti, true);
        c.inventory.push(drop_item);
    }

    runner.server.register_creature(c, None);
    let st = runner.server.state_mut(id.0);
    st.spawned = true;
    st.commandable = true;
    true
}

fn spawn_barricade_case(runner: &mut Runner) -> bool {
    if find_placeable_by_tag(runner, TAG_CAF_LOG).is_some() {
        return false;
    }
    debug_assert!(
        min_2d_distance_to_barricades(BARRICADE_CASE_ANCHOR) >= MIN_BARRICADE_CLEARANCE_M,
        "barricade case violates Lane C barricade clearance"
    );

    let pos = snap_to_walkmesh(runner, BARRICADE_CASE_ANCHOR);
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = TAG_CAF_LOG.to_vec();
    p.template = res16(TPL_CAF_LOG);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Miner Barricade Case".to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_METAL_BOX;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object.set_orientation(
        [
            -BARRICADE_CASE_BEARING_RAD.sin(),
            BARRICADE_CASE_BEARING_RAD.cos(),
            0.0,
        ]
        .map(f32::to_bits),
    );
    p.bearing = BARRICADE_CASE_BEARING_RAD.to_bits();
    let angle =
        (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = 1;
    p.has_inventory = 0;
    p.is_static = 0;
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    p.conversation = res16(DLG_CAF_LOG);
    for slot in &mut p.scripts {
        slot.clear();
    }
    // Placeable script slot 12 = OnUsed (`tsl_world::placeable::SCRIPTS[12]`).
    p.scripts[12] = S_OBJ_CAF_LOG_USE.as_bytes().to_vec();

    runner.server.module.tags.add(&p.object.tag, id.0);
    if let Some(area) = runner.server.area.as_mut() {
        p.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file =
            |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        area.place_placeable(p, &runner.server.rules, &read_file);
    }
    true
}

/// Module-entry / save-load hook for `105per` (Peragus Dormitories Cafeteria Last-Stand).
///
/// Exposed directly for `@integrator` to wire a single line inside `phase_a::ensure_module_spawns`
/// without touching `phase_a.rs` during parallel Wave 8 authoring.
///
/// 100% idempotent:
/// - No-op on every module other than `105per`.
/// - Always refreshes `pr_105_caf_dlg` and ensures `pr_105_caf_log` exists.
/// - Deploys the 3 hardened mining droids (`pr_105_hdroid1..3`) exactly once per campaign via
///   `PR_PERAGUS_EX` bit `3` so slain droids never respawn across save reloads or module re-entry.
/// - Performs strictly ZERO Peragus faction reputation changes and consumes ZERO vanilla global slots.
pub fn ensure_module_spawns(runner: &mut Runner) -> usize {
    if active_module_lower(runner) != TARGET_MODULE {
        return 0;
    }
    register_dialogues(runner);
    let mut spawned = 0usize;

    let mut flags = read_progress_flags(runner);
    if !flags.encounter_spawned {
        for spec in &CAFETERIA_DROID_SPECS {
            if spawn_hardened_droid(runner, spec) {
                spawned += 1;
            }
        }
        flags.encounter_spawned = true;
        write_progress_flags(runner, flags);
    }

    if spawn_barricade_case(runner) {
        spawned += 1;
    }

    spawned
}

// =================================================================================================
// 8. Exhaustive Unit & Live Retail `105per` Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::early_wisint_checks::{
        BIT_PER_HK50_PAYOFF, BIT_PER_VP_ATTON_SPLICE, BIT_PER_VP_PC_SPLICE,
    };
    use crate::faction_bridge::{FactionId, get_rep};
    use crate::kill_xp;
    use crate::script::{Quiet, Runner};
    use crate::server::Server;
    use std::path::PathBuf;
    use tsl_nwscript::nss::Definitions;

    fn retail_game_dir() -> Option<PathBuf> {
        let p = PathBuf::from(
            r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
        );
        p.join("chitin.key").is_file().then_some(p)
    }

    fn node_english_text(node: &Node) -> String {
        node.text
            .as_ref()
            .and_then(|lt| lt.strings.first())
            .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default()
    }

    fn synthetic_runner_for(module_name: &str) -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = module_name.to_string();
        server.module.entry_area = module_name.to_string();
        let area_id = server.ids.allocate(false);
        let mut area = crate::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        area.header.tag = module_name.as_bytes().to_vec();
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.experience = 1000;
        pc.object.set_position([1.0f32, 1.0, 0.0].map(f32::to_bits), false);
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
    fn core_droid_specs_clear_lane_c_barricades_and_match_hivemind() {
        assert_eq!(CAFETERIA_DROID_SPECS.len(), 3);
        for spec in &CAFETERIA_DROID_SPECS {
            assert!(spec.tag.len() <= 16 && spec.tag.is_ascii());
            assert!(spec.base_hp >= 30 && spec.base_hp <= 55);
            assert!(spec.natural_ac >= 3 && spec.natural_ac <= 5);
            assert!(spec.challenge_rating >= 2.0 && spec.challenge_rating <= 3.5);
            let d = min_2d_distance_to_barricades(spec.anchor);
            assert!(
                d >= MIN_BARRICADE_CLEARANCE_M,
                "droid {} too close to Lane C barricade ({d:.2} m)",
                spec.tag
            );
            assert!(
                core::is_hivemind_compatible_identity(spec.tag, spec.display_name),
                "droid {} / '{}' must match MiningDroidHivemind classifier",
                spec.tag,
                spec.display_name
            );
        }
        let case_d = min_2d_distance_to_barricades(BARRICADE_CASE_ANCHOR);
        assert!(
            case_d >= MIN_BARRICADE_CLEARANCE_M,
            "barricade case too close to Lane C barricade ({case_d:.2} m)"
        );
        // Verify reasonable crossfire spread between all 3 droids (>= 6.0 m apart).
        for i in 0..CAFETERIA_DROID_SPECS.len() {
            for j in (i + 1)..CAFETERIA_DROID_SPECS.len() {
                let a = CAFETERIA_DROID_SPECS[i].anchor;
                let b = CAFETERIA_DROID_SPECS[j].anchor;
                let sep = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
                assert!(sep >= 6.0, "droids {i} and {j} stacked ({sep:.2} m)");
            }
        }
    }

    #[test]
    fn core_flags_preserve_early_wisint_bits_zero_through_two() {
        let existing = BIT_PER_HK50_PAYOFF | BIT_PER_VP_PC_SPLICE | BIT_PER_VP_ATTON_SPLICE;
        let flags = CafeteriaProgressFlags {
            encounter_spawned: true,
            log_read: true,
            salvage_claimed: true,
            forensic_checked: true,
        };
        let merged = flags.merge_into_byte(existing);
        assert_eq!(merged & 0x07, existing, "must NEVER clobber early_wisint bits 0..=2");
        assert_eq!(CafeteriaProgressFlags::from_raw_byte(merged), flags);

        // Clearing cafeteria flags still leaves bits 0..=2 intact.
        let cleared = CafeteriaProgressFlags::default().merge_into_byte(merged);
        assert_eq!(cleared, existing);
    }

    #[test]
    fn core_forensic_check_enforces_exile_only_and_one_shot() {
        let fresh = CafeteriaProgressFlags::default();
        assert_eq!(
            evaluate_forensic_check(fresh, false, 18, 12),
            ForensicCheckOutcome::RequirementsNotMet,
            "companion leader must NOT pass Exile-only forensic audit"
        );
        assert_eq!(
            evaluate_forensic_check(fresh, true, 12, 4),
            ForensicCheckOutcome::RequirementsNotMet
        );
        assert_eq!(
            evaluate_forensic_check(fresh, true, 13, 0),
            ForensicCheckOutcome::Eligible
        );
        assert_eq!(
            evaluate_forensic_check(fresh, true, 10, 5),
            ForensicCheckOutcome::Eligible
        );
        let claimed = CafeteriaProgressFlags {
            forensic_checked: true,
            ..fresh
        };
        assert_eq!(
            evaluate_forensic_check(claimed, true, 18, 12),
            ForensicCheckOutcome::AlreadyClaimed
        );
    }

    #[test]
    fn dialogue_passes_rule5_rule9_rule10_hardened_rule12_and_rule13() {
        let dlg = build_barricade_case_dlg();
        assert_eq!(dlg.computer_type, 1);
        assert_eq!(dlg.starting.len(), 2);
        for (idx, e) in dlg.entries.iter().enumerate() {
            let txt = node_english_text(e);
            assert!(!txt.is_empty(), "E{idx} must carry non-empty English text");
            assert!(e.speaker.is_empty(), "E{idx} must be a silent readout with no dead speaker");
            assert_eq!(e.sound, [0; 16], "E{idx} must keep sound == [0; 16] (Rule 10)");
            assert_eq!(e.no_vo, 1);
            assert_eq!(e.sound_exists, 0);
            assert_eq!(
                e.script, [0; 16],
                "E{idx} must have empty script so Escape never commits rewards"
            );
            assert!(
                txt.len() <= 230,
                "E{idx} exceeds Rule 13 concise limit ({} chars)",
                txt.len()
            );
            assert!(
                !core::violates_hardened_rule12(&txt),
                "E{idx} failed Hardened Rule 12 / ASCII lint: {txt}"
            );
            assert!(
                !txt.contains("BRIEFING"),
                "E{idx} must not use a Rule 9 system briefing header"
            );
        }
        for (idx, r) in dlg.replies.iter().enumerate() {
            let txt = node_english_text(r);
            assert!(!txt.is_empty(), "R{idx} must carry non-empty English text");
            assert_eq!(r.sound, [0; 16]);
            assert!(
                !core::violates_hardened_rule12(&txt),
                "R{idx} failed Hardened Rule 12 / ASCII lint: {txt}"
            );
        }
    }

    #[test]
    fn ensure_module_spawns_is_105per_only_idempotent_and_anti_respawn() {
        let mut non_peragus = synthetic_runner_for("202tel");
        assert_eq!(ensure_module_spawns(&mut non_peragus), 0);

        let mut r = synthetic_runner_for("105per");
        assert_eq!(ensure_module_spawns(&mut r), 4);
        assert_eq!(ensure_module_spawns(&mut r), 0, "second call must be a 100% no-op");

        // Verify zero vanilla GLOBALVARS.res slots consumed.
        assert_eq!(
            r.server.globals.counts(),
            [0, 0, 0, 0],
            "PR_PERAGUS_EX must consume 0 vanilla GLOBALVARS.res slots"
        );
        assert!(
            r.server
                .globals
                .extended
                .iter()
                .any(|e| e.kind == KIND_NUMBER && e.name == GLOBAL_PERAGUS_EX.as_bytes()),
            "PR_PERAGUS_EX must reside in Image::extended"
        );

        // Simulate droids being killed and cleaned up from area; re-entry must NOT respawn them!
        let droid_ids: Vec<u32> = CAFETERIA_DROID_SPECS
            .iter()
            .filter_map(|s| find_creature_by_tag(&r, s.tag.as_bytes()))
            .collect();
        assert_eq!(droid_ids.len(), 3);
        if let Some(area) = r.server.area.as_mut() {
            for id in droid_ids {
                area.objects.remove(&ObjectId(id));
                area.list.retain(|oid| oid.0 != id);
            }
        }
        assert_eq!(
            ensure_module_spawns(&mut r),
            0,
            "slain cafeteria droids must stay dead across reload/re-entry"
        );
    }

    #[test]
    fn hardened_droids_survive_save_reload_gff_roundtrip_without_no_classes() {
        let mut r = synthetic_runner_for("105per");
        assert_eq!(ensure_module_spawns(&mut r), 4);

        let pos_fn = |_: ObjectId| None;
        let ctx = tsl_world::save::objects::Ctx {
            rules: &r.server.rules,
            carried: None,
            whole: true,
            inventory: true,
            position_of: &pos_fn,
            level_records: Some(false),
        };
        for spec in &CAFETERIA_DROID_SPECS {
            let cid = find_creature_by_tag(&r, spec.tag.as_bytes()).expect("droid spawned");
            let c = r.creature_of(cid).expect("droid creature");
            // Verify exact GFF [Str, Dex, Int, Wis, Con, Cha] vs Rules [Str, Dex, Con, Int, Wis, Cha] layout.
            assert_eq!(c.data.stats.abilities[0], spec.strength);
            assert_eq!(c.data.stats.abilities[1], spec.dexterity);
            assert_eq!(c.data.stats.abilities[2], 10, "{} Int must be 10 (not Con)", spec.tag);
            assert_eq!(c.data.stats.abilities[4], spec.constitution, "{} Con must be in slot 4", spec.tag);
            assert_eq!(
                c.data.stats.rules.ability_modifiers[2],
                ability_mod(spec.constitution)
            );
            assert_eq!(c.data.stats.rules.class_count, 1);
            assert_eq!(c.data.stats.rules.classes[0].class, CLASS_COMBAT_DROID);
            assert_eq!(c.data.stats.rules.classes[0].level, spec.droid_level);
            assert_eq!(c.data.stats.gender, GENDER_NONE);
            assert_eq!(c.data.stats.good_evil, ALIGNMENT_NEUTRAL);
            assert_eq!(c.data.stats.base_alignment, ALIGNMENT_NEUTRAL);

            // Real GFF save -> reload roundtrip proving `read_stats` returns `0` (`!= NO_CLASSES 0x5f6`).
            // (`Server::blank_for_test` has empty synthetic 2DAs; live retail `classes.2da` is verified
            // in `live_105per_walkmesh_grounding_clearance_and_real_kill_xp`.)
            let mut out = tsl_world::save::gff::Out::new(0);
            c.data.save_stats(&mut out, &ctx);
            let bytes = tsl_world::save::gff::write_gff(b"UTC ", &out);
            let gff = tsl_world::gff::File::new(&bytes).expect("valid saved UTC GFF");
            let mut reloaded = tsl_world::Creature::new(ObjectId(0x9000));
            let err = reloaded.read_stats(&gff, 0, &tsl_world::NoTalk, &tsl_world::NoRules);
            assert_eq!(
                err, 0,
                "saved {} must reload with err == 0 (never NO_CLASSES 0x5f6), got {err:#x}",
                spec.tag
            );
            assert_eq!(reloaded.stats.rules.class_count, 1);
            assert_eq!(reloaded.stats.rules.classes[0].class, CLASS_COMBAT_DROID);
            assert_eq!(reloaded.stats.rules.classes[0].level, spec.droid_level);
            assert_eq!(reloaded.stats.abilities[2], 10);
            assert_eq!(reloaded.stats.abilities[4], spec.constitution);
            assert_eq!(reloaded.stats.gender, GENDER_NONE);
            assert_eq!(reloaded.stats.good_evil, ALIGNMENT_NEUTRAL);
            assert_eq!(reloaded.object.max_hp, spec.base_hp as u32);
        }
    }

    #[test]
    fn salvage_and_forensic_scripts_are_idempotent_exile_only_and_zero_rep() {
        let mut r = synthetic_runner_for("105per");
        assert_eq!(ensure_module_spawns(&mut r), 4);
        let case_id = find_placeable_by_tag(&r, TAG_CAF_LOG).expect("barricade case spawned");
        let exile = exile_pc(&r).expect("synthetic exile");

        // Snapshot core faction reputations before scripts run.
        let rep_before = [
            get_rep(&r, FactionId::Tsf),
            get_rep(&r, FactionId::Exchange),
            get_rep(&r, FactionId::Republic),
            get_rep(&r, FactionId::Czerka),
            get_rep(&r, FactionId::Ithorians),
        ];

        // Salvage unclaimed -> claim once -> second claim is strict no-op.
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_NEED_SALVAGE, case_id),
            Some(Some(1))
        );
        let items_before = r.server.party.items.len();
        let xp_before = r.creature_of(exile).unwrap().data.stats.experience;
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_ACT_CLAIM_SALVAGE, case_id),
            Some(None)
        );
        assert_eq!(
            r.server.party.items.len(),
            items_before + BARRICADE_SALVAGE_ITEMS.len()
        );
        assert_eq!(
            r.creature_of(exile).unwrap().data.stats.experience,
            xp_before + SALVAGE_CLEAR_XP as u32
        );
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_NEED_SALVAGE, case_id),
            Some(Some(0))
        );
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_HAS_SALVAGE, case_id),
            Some(Some(1))
        );
        // Repeat salvage call must grant zero extra items and zero extra XP.
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_ACT_CLAIM_SALVAGE, case_id),
            Some(None)
        );
        assert_eq!(
            r.server.party.items.len(),
            items_before + BARRICADE_SALVAGE_ITEMS.len()
        );
        assert_eq!(
            r.creature_of(exile).unwrap().data.stats.experience,
            xp_before + SALVAGE_CLEAR_XP as u32
        );

        // Raise Exile INT to 14; companion-controlled leader must still be blocked!
        if let Some(Thing::Creature(c)) = r
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.stats.abilities[2] = 14; // GFF index 2 = Intelligence
        }
        r.server.party.controlled = Some(0x9999);
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_FORENSIC, case_id),
            Some(Some(0)),
            "companion leader must not unlock Exile-only forensic check"
        );
        r.server.party.controlled = Some(exile);
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_FORENSIC, case_id),
            Some(Some(1))
        );
        let xp_pre_forensic = r.creature_of(exile).unwrap().data.stats.experience;
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_ACT_COMMIT_FORENSIC, case_id),
            Some(None)
        );
        assert_eq!(
            r.creature_of(exile).unwrap().data.stats.experience,
            xp_pre_forensic + FORENSIC_BONUS_XP as u32
        );
        // Second forensic commit is strict no-op.
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_CHK_FORENSIC, case_id),
            Some(Some(0))
        );
        assert_eq!(
            run_custom_dialogue_script(&mut r, S_ACT_COMMIT_FORENSIC, case_id),
            Some(None)
        );
        assert_eq!(
            r.creature_of(exile).unwrap().data.stats.experience,
            xp_pre_forensic + FORENSIC_BONUS_XP as u32
        );

        // Strictly zero Peragus faction reputation changes!
        let rep_after = [
            get_rep(&r, FactionId::Tsf),
            get_rep(&r, FactionId::Exchange),
            get_rep(&r, FactionId::Republic),
            get_rep(&r, FactionId::Czerka),
            get_rep(&r, FactionId::Ithorians),
        ];
        assert_eq!(rep_before, rep_after, "Peragus cafeteria MUST NOT touch faction rep");
    }

    #[test]
    fn live_105per_walkmesh_grounding_clearance_and_real_kill_xp() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript.nss");
        let server = Server::load_module(&game, "105per").expect("load retail 105per");
        let mut r = Runner::new(server, defs);
        let mut quiet = Quiet;

        // Place a live Exile inside the Cafeteria pit so `kill_xp::award` runs live 2DAs.
        let pc_id = r.server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_test_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.faction = 0; // PC faction
        pc.object.set_position([-17.5f32, -38.0, 8.6].map(f32::to_bits), false);
        r.server.register_creature(pc, None);
        r.server.party.creatures.push(pc_id.0);
        r.server.party.controlled = Some(pc_id.0);

        assert_eq!(ensure_module_spawns(&mut r), 4);
        assert_eq!(ensure_module_spawns(&mut r), 0);

        // Verify all 3 droids + barricade case are walkable on live 105per.wok, snapped flush,
        // and clear of every Lane C barricade and retail cafeteria door/creature.
        let area = r.server.area.as_ref().expect("105per area");
        assert!(!area.walkmesh.rooms.is_empty(), "105per.wok must be loaded");

        let mut droid_ids = Vec::new();
        for spec in &CAFETERIA_DROID_SPECS {
            let cid = find_creature_by_tag(&r, spec.tag.as_bytes()).expect("droid spawned");
            droid_ids.push(cid);
            let c = r.creature_of(cid).expect("droid creature");
            assert_eq!(c.data.stats.is_pc, 0, "{} must have is_pc == 0", spec.tag);
            assert_eq!(c.data.stats.race, RACE_DROID);
            assert_eq!(c.data.stats.faction, FACTION_HOSTILE_1);
            assert_eq!(c.data.stats.rules.class_count, 1);
            assert_eq!(c.data.stats.rules.classes[0].class, CLASS_COMBAT_DROID);
            assert_eq!(c.data.stats.rules.classes[0].level, spec.droid_level);
            assert_eq!(c.data.stats.abilities[2], 10);
            assert_eq!(c.data.stats.abilities[4], spec.constitution);
            // Also verify GFF save/reload against LIVE retail 2DA rules (`classes.2da` row 6)!
            let pos_fn = |_: ObjectId| None;
            let ctx = tsl_world::save::objects::Ctx {
                rules: &r.server.rules,
                carried: None,
                whole: true,
                inventory: true,
                position_of: &pos_fn,
                level_records: Some(false),
            };
            let mut out = tsl_world::save::gff::Out::new(0);
            c.data.save_stats(&mut out, &ctx);
            let bytes = tsl_world::save::gff::write_gff(b"UTC ", &out);
            let gff = tsl_world::gff::File::new(&bytes).expect("valid live UTC GFF");
            let mut reloaded = tsl_world::Creature::new(ObjectId(0x9100));
            let err = reloaded.read_stats(&gff, 0, &tsl_world::NoTalk, &r.server.rules);
            assert_eq!(
                err, 0,
                "live saved {} must reload cleanly against retail classes.2da (got {err:#x})",
                spec.tag
            );
            assert_eq!(reloaded.stats.rules.class_count, 1);
            assert_eq!(reloaded.stats.rules.classes[0].class, CLASS_COMBAT_DROID);
            assert_eq!(reloaded.stats.rules.classes[0].level, spec.droid_level);
            assert!(!c.data.equipment.is_empty(), "{} must have an equipped weapon", spec.tag);
            assert!(!c.data.inventory.is_empty(), "{} must carry droppable salvage", spec.tag);
            let pos = c.data.object.position();
            let probe = [pos[0], pos[1], pos[2] + 0.50];
            assert!(
                area.walkmesh.position_walkable(probe).unwrap_or(false),
                "{} at {pos:?} must stand on walkable 105per.wok",
                spec.tag
            );
            let (wok_z, _) = area
                .walkmesh
                .compute_height(probe, true, None)
                .expect("compute_height on live 105per.wok");
            assert!(
                (pos[2] - wok_z).abs() <= 0.02,
                "{} Z={} not snapped to 105per.wok Z={wok_z}",
                spec.tag,
                pos[2]
            );
            assert!(min_2d_distance_to_barricades(pos) >= MIN_BARRICADE_CLEARANCE_M);
        }

        let case_id = find_placeable_by_tag(&r, TAG_CAF_LOG).expect("barricade case spawned");
        let case_pos = match area.get(ObjectId(case_id)) {
            Some(Thing::Placeable(p)) => p.object.position(),
            _ => panic!("expected placeable for pr_105_caf_log"),
        };
        let case_probe = [case_pos[0], case_pos[1], case_pos[2] + 0.50];
        assert!(
            area.walkmesh.position_walkable(case_probe).unwrap_or(false),
            "pr_105_caf_log at {case_pos:?} must sit on walkable 105per.wok"
        );
        let (case_wok_z, _) = area
            .walkmesh
            .compute_height(case_probe, true, None)
            .expect("compute_height for case");
        assert!(
            (case_pos[2] - case_wok_z).abs() <= 0.02,
            "pr_105_caf_log Z={} not snapped to 105per.wok Z={case_wok_z}",
            case_pos[2]
        );

        // Verify all 4 spawned entities clear every retail door, creature, and placeable (>= 2.0 m).
        let custom_tags: [&[u8]; 4] = [
            b"pr_105_hdroid1",
            b"pr_105_hdroid2",
            b"pr_105_hdroid3",
            TAG_CAF_LOG,
        ];
        let custom_positions: Vec<(&str, [f32; 3])> = [
            (CAFETERIA_DROID_SPECS[0].tag, r.creature_of(droid_ids[0]).unwrap().data.object.position()),
            (CAFETERIA_DROID_SPECS[1].tag, r.creature_of(droid_ids[1]).unwrap().data.object.position()),
            (CAFETERIA_DROID_SPECS[2].tag, r.creature_of(droid_ids[2]).unwrap().data.object.position()),
            ("pr_105_caf_log", case_pos),
        ]
        .into_iter()
        .collect();
        for &oid in &area.list {
            if oid == pc_id {
                continue;
            }
            let (other_tag, other_pos) = match area.get(oid) {
                Some(Thing::Creature(c)) => (c.data.object.tag.as_slice(), c.data.object.position()),
                Some(Thing::Placeable(p)) => (p.object.tag.as_slice(), p.object.position()),
                Some(Thing::Door(d)) => (d.object.tag.as_slice(), d.object.position()),
                _ => continue,
            };
            if custom_tags.iter().any(|t| other_tag.eq_ignore_ascii_case(t)) {
                continue;
            }
            for &(cname, cpos) in &custom_positions {
                let d = ((cpos[0] - other_pos[0]).powi(2) + (cpos[1] - other_pos[1]).powi(2)).sqrt();
                assert!(
                    d >= 2.0,
                    "{cname} at {cpos:?} too close ({d:.2} m) to retail object {:?} at {other_pos:?}",
                    String::from_utf8_lossy(other_tag)
                );
            }
        }

        // Verify live `kill_xp::award` on the Lead Hardened Mining Droid grants REAL positive XP
        // and strictly zero Peragus faction reputation changes!
        let lead_id = droid_ids[0];
        let xp_before = r.creature_of(pc_id.0).unwrap().data.stats.experience;
        let tsf_before = get_rep(&r, FactionId::Tsf);
        kill_xp::award(&mut r, lead_id, FACTION_HOSTILE_1, pc_id.0);
        let xp_after = r.creature_of(pc_id.0).unwrap().data.stats.experience;
        assert!(
            xp_after > xp_before,
            "killing Hardened Mining Droid MUST award real positive combat XP (before={xp_before}, after={xp_after})"
        );
        assert_eq!(get_rep(&r, FactionId::Tsf), tsf_before);

        // Verify live `OnUsed` object script dispatches through `Runner::run_script`!
        let ran = r.run_script(S_OBJ_CAF_LOG_USE.as_bytes(), case_id, &mut quiet);
        assert!(ran.is_some(), "pr_105_caf_u must dispatch via Runner::run_script");
    }
}
