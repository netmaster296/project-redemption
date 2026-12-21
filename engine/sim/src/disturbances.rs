//! Campaign-wide "Disturbances in the Force" superbosses, persistent global trackers,
//! programmatic KOTOR II `.dlg` trees, and custom in-memory dialogue script hooks.
//!
//! Zero game files on disk are modified: dialogues live in [`crate::dialogue::Dialogues::custom_dlgs`],
//! custom script conditionals/actions dispatch at the top of [`crate::dialogue::run_vm`], and
//! progress globals (`PR_DISTURB_COUNT`, `PR_DISTURB_106PER`, `PR_DISTURB_ALL`, all <= 21 ASCII
//! bytes) register directly inside `Server::globals` so `GLOBALVARS.res` save/load persists them
//! automatically.

use tsl_dialogue::flow::Field;
use tsl_dialogue::model::{
    Camera, Dlg, INVALID_OBJECT, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

// --- Campaign-wide Disturbance globals (<= 21 ASCII bytes for GLOBALVARS.res) -----------------------

/// Total disturbances resolved across the campaign (`u8`).
pub const GLOBAL_DISTURB_COUNT: &str = "PR_DISTURB_COUNT";
/// Peragus Hangar (`106per`) disturbance state:
/// - `0`: untouched / meditating
/// - `1`: inspected (`+250 XP` awarded once)
/// - `2`: defeated in combat (`+1000 XP`)
/// - `3`: Light Side Computer Restore (`+1000 XP`, LS +15)
/// - `4`: Dark Side Computer Self-Destruct (`+1000 XP`, DS +15, `EffectDeath`)
/// - `5`: Light Side Repair Reroute (`+1000 XP`, LS +15)
/// - `6`: Dark Side Repair Recursive Suffering Loop (`+1000 XP`, DS +15)
pub const GLOBAL_DISTURB_106PER: &str = "PR_DISTURB_106PER";
/// Set to `1` once `PR_DISTURB_COUNT >= TOTAL_DISTURBANCES` (`5`), unlocking enhanced
/// post-Jedi-Enclave final-rush superbosses.
pub const GLOBAL_DISTURB_ALL: &str = "PR_DISTURB_ALL";

/// Total campaign disturbances required to set [`GLOBAL_DISTURB_ALL`].
pub const TOTAL_DISTURBANCES: u8 = 5;

pub const STATE_UNTOUCHED: u8 = 0;
pub const STATE_INSPECTED: u8 = 1;
pub const STATE_COMBAT_DEFEATED: u8 = 2;
pub const STATE_LS_COMPUTER_RESTORE: u8 = 3;
pub const STATE_DS_COMPUTER_DESTRUCT: u8 = 4;
pub const STATE_LS_REPAIR_REROUTE: u8 = 5;
pub const STATE_DS_REPAIR_LOOP: u8 = 6;

// --- Superboss #1: Peragus Hangar (`106per`, room `106PER01`) ---------------------------------------

pub const PERAGUS_BOSS_TAG: &[u8] = b"pr_106_boss";
pub const PERAGUS_BOSS_RESREF: &str = "pr_106_boss";
pub const PERAGUS_BOSS_NAME: &str = "Prototype Mining Droid";
/// `appearance.2da` row 555 (`Droid_Construction_Medium` / `C_CondrdM` — authentic `303nar`
/// Vogga's Warehouse block-moving worker droid carrier, overridden via `[models] pr_106_boss`).
pub const PERAGUS_BOSS_APPEARANCE: u16 = 555;
/// Verified walkable `METAL` walkmesh position in `106PER01` (1.26 m from walkmesh edge, >1.33 m
/// from Crate Stacks A & B, 10.22 m clear of nearest loot container `Footlocker{Locked}`).
pub const PERAGUS_BOSS_POS: [f32; 3] = [22.50, -12.00, 0.857];
/// Facing WNW (`yaw = 2.78 rad / 159.4 deg`) toward the hangar approach.
pub const PERAGUS_BOSS_ORIENTATION: [f32; 3] = [-0.936, 0.352, 0.0];
pub const PERAGUS_BOSS_HP: u32 = 540;
/// `STANDARD` neutral faction (blue vanilla target reticle until provoked).
pub const FACTION_STANDARD_NEUTRAL: u32 = 5;
/// `HOSTILE_1` faction once provoked.
pub const FACTION_HOSTILE_1: u32 = 1;

/// End-of-Peragus discovery check DC (Sentinel or T3-M4 passes).
pub const DC_DISCOVER: i8 = 10;
/// End-of-Peragus mastery resolution DC (optimized Sentinel or T3-M4 + gear/stims/Force Valor).
pub const DC_MASTER: i8 = 15;

pub const XP_DISCOVER: i32 = 250;
pub const XP_RESOLVE: i32 = 1000;

/// KOTOR II `AdjustAlignment` constants (`ALIGNMENT_LIGHT = 2`, `ALIGNMENT_DARK = 3`).
pub const ALIGN_LIGHT: i32 = 2;
pub const ALIGN_DARK: i32 = 3;
pub const ALIGN_SHIFT_AMOUNT: i32 = 15;

/// KOTOR II `skills.2da` indices: Computer Use (`0`) and Repair (`5`).
pub const SKILL_COMPUTER: u8 = 0;
pub const SKILL_REPAIR: u8 = 5;

// Custom script names (<= 16 ASCII bytes, lowercased to match CResRef).
const S_IS_PEACEFUL: &str = "pr_106_is_peace";
const S_IS_LOOPING: &str = "pr_106_is_loop";
const S_IS_INSPECTED: &str = "pr_106_is_insp";
const S_CHK_COMP10: &str = "pr_106_c_comp10";
const S_CHK_REP10: &str = "pr_106_c_rep10";
const S_CHK_COMP15: &str = "pr_106_c_comp15";
const S_CHK_REP15: &str = "pr_106_c_rep15";

const S_ACT_DISCOVER: &str = "pr_106_a_disc";
const S_ACT_LS_COMP: &str = "pr_106_a_lscomp";
const S_ACT_DS_DEST: &str = "pr_106_a_dsdest";
const S_ACT_LS_REP: &str = "pr_106_a_lsrep";
const S_ACT_DS_LOOP: &str = "pr_106_a_dsloop";
const S_ACT_AWAKEN: &str = "pr_106_a_awake";

// --- Globals helpers --------------------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

/// Ensures all Disturbance campaign tracking globals exist in `Server::globals` (`KIND_NUMBER`).
pub fn ensure_globals(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_DISTURB_COUNT);
    ensure_number_global(runner, GLOBAL_DISTURB_106PER);
    ensure_number_global(runner, GLOBAL_DISTURB_ALL);
}

/// Reads a `KIND_NUMBER` global from `Server::globals` (0 if unset/missing).
pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

/// Sets a `KIND_NUMBER` global in `Server::globals`, adding it cleanly if not yet present.
pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

// --- Party, Speaker, XP & Alignment helpers ---------------------------------------------------------

/// Finds the Exile PC (`player_created != 0`), falling back to `server.party.creatures[0]`.
///
/// Always used for XP & alignment awards so `G_PC_Light_Total`, `G_PC_Dark_Total`, and GUI
/// notices fire properly even when T3-M4 or another companion is the active speaker.
pub fn exile_pc(runner: &Runner) -> Option<u32> {
    for &id in &runner.server.party.creatures {
        if runner.creature_of(id).is_some_and(|c| c.data.player_created != 0) {
            return Some(id);
        }
    }
    if let Some(area) = runner.server.area.as_ref() {
        for &oid in &area.list {
            if area.creature(oid).is_some_and(|c| c.data.player_created != 0) {
                return Some(oid.0);
            }
        }
    }
    if let Some(&first) = runner.server.party.creatures.first()
        && runner.creature_of(first).is_some()
    {
        return Some(first);
    }
    let controlled = runner.server.party.controlled_creature();
    (controlled != INVALID_OBJECT && runner.creature_of(controlled).is_some()).then_some(controlled)
}

/// Finds the active creature speaking in `owner`'s dialogue (e.g. T3-M4 when switched to T3-M4,
/// or the Exile when speaking as the Exile), used for `[Computer]` / `[Repair]` skill checks.
pub fn active_speaker(runner: &Runner, owner: u32) -> Option<u32> {
    if let Some(pc) = runner
        .server
        .dialogue
        .owned(owner)
        .map(|d| d.get(Field::PcSpeaker))
        .filter(|&id| id != INVALID_OBJECT && runner.creature_of(id).is_some())
    {
        return Some(pc);
    }
    if let Some(controlled) = runner
        .server
        .party
        .controlled
        .filter(|&id| id != INVALID_OBJECT && runner.creature_of(id).is_some())
    {
        return Some(controlled);
    }
    let controlled = runner.server.party.controlled_creature();
    if controlled != INVALID_OBJECT && runner.creature_of(controlled).is_some() {
        return Some(controlled);
    }
    exile_pc(runner)
}

fn award_xp_to_exile(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    // Ensure `party_world::first_player_object()` targets the Exile during `GiveXPToCreature`
    // so the Exile (and every companion once) receives the exact XP even when T3-M4 leads.
    let saved_controlled = runner.server.party.controlled;
    if saved_controlled.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
    runner.server.party.controlled = saved_controlled;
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

fn shift_exile_alignment(runner: &mut Runner, owner: u32, align_const: i32, amount: i32) {
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    ensure_number_global(runner, "G_PC_Light_Total");
    ensure_number_global(runner, "G_PC_Dark_Total");
    // quiet = 0 so XP/LS/DS toasts, stingers, VFX, and G_PC_Light_Total / G_PC_Dark_Total fire!
    let _ = runner.engine_call(
        "AdjustAlignment",
        &[
            Value::Object(exile),
            Value::Int(align_const),
            Value::Int(amount),
            Value::Int(0),
        ],
        owner,
    );
}

/// Idempotently resolves the Peragus Hangar disturbance (`106per`):
/// only increments `PR_DISTURB_COUNT`, sets `PR_DISTURB_ALL` (at `>= 5`), awards `1000 XP`, and
/// applies any Light/Dark alignment shift if `PR_DISTURB_106PER < 2`.
///
/// Returns `true` if this call performed the resolution, `false` if already resolved.
pub fn resolve_peragus_disturbance(
    runner: &mut Runner,
    resolution_code: u8,
    owner: u32,
    award_xp: bool,
    alignment_shift: Option<(i32, i32)>,
) -> bool {
    ensure_globals(runner);
    let current = get_global(runner, GLOBAL_DISTURB_106PER);
    if current >= STATE_COMBAT_DEFEATED {
        return false;
    }
    set_global(runner, GLOBAL_DISTURB_106PER, resolution_code);
    let new_count = get_global(runner, GLOBAL_DISTURB_COUNT).saturating_add(1);
    set_global(runner, GLOBAL_DISTURB_COUNT, new_count);
    if new_count >= TOTAL_DISTURBANCES {
        set_global(runner, GLOBAL_DISTURB_ALL, 1);
    }
    if award_xp {
        award_xp_to_exile(runner, owner, XP_RESOLVE);
    }
    if let Some((align_const, amount)) = alignment_shift {
        shift_exile_alignment(runner, owner, align_const, amount);
    }
    true
}

fn kill_droid_via_effect_death(runner: &mut Runner, owner: u32) {
    let caller = exile_pc(runner).unwrap_or(owner);
    if let crate::script::Answer::Push(v) =
        runner.engine_call("EffectDeath", &[Value::Int(0), Value::Int(1), Value::Int(0)], caller)
        && let Some(effect) = v.into_iter().next()
    {
        let _ = runner.engine_call(
            "ApplyEffectToObject",
            &[Value::Int(0), effect, Value::Object(owner), Value::Float(0.0)],
            caller,
        );
    }
    // Safety fallback for synthetic headless environments without loaded rule tables:
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
        && c.data.object.current_hit_points() as i32 > 0
    {
        c.data.object.set_current_hp(0);
        c.data.current_hit_points_read = 0;
    }
}

fn provoke_peragus_boss(runner: &mut Runner, owner: u32) {
    let _ = runner.engine_call(
        "ChangeToStandardFaction",
        &[Value::Object(owner), Value::Int(FACTION_HOSTILE_1 as i32)],
        owner,
    );
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(owner)))
    {
        c.data.stats.faction = FACTION_HOSTILE_1;
        c.data.commandable = 1;
    }
    if runner.server.ai.levels.contains_key(&owner) {
        runner.server.ai.set_level(owner, 4);
    } else {
        runner.server.ai.add(owner, 4);
    }
}

/// Returns `true` if `id` is the Peragus Hangar superboss (`pr_106_boss`).
pub fn is_peragus_boss(runner: &Runner, id: u32) -> bool {
    runner
        .creature_of(id)
        .is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(PERAGUS_BOSS_TAG))
}

/// Called when `pr_106_boss` is defeated in combat (e.g. `PlayUi::kill_sim_creature`).
/// Idempotently sets `PR_DISTURB_106PER = 2`, increments `PR_DISTURB_COUNT`, updates
/// `PR_DISTURB_ALL` if all disturbances are resolved, and awards `+1000 XP` to the Exile.
pub fn on_peragus_boss_combat_killed(runner: &mut Runner, id: u32) -> bool {
    if runner.creature_of(id).is_some() && !is_peragus_boss(runner, id) {
        return false;
    }
    resolve_peragus_disturbance(runner, STATE_COMBAT_DEFEATED, id, true, None)
}

// --- Custom dialogue script dispatcher (`dialogue::run_vm` hook) ------------------------------------

/// Dispatches in-memory Disturbance dialogue scripts before `Runner::scripts` lookup.
///
/// - `Some(Some(val))`: conditional script (`Active`/`Active2`) returning int `val`.
/// - `Some(None)`: void action script (`Script`/`Script2`).
/// - `None`: not a custom Disturbance script (fall through to normal `.ncs` lookup).
pub fn run_custom_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_IS_PEACEFUL => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(
                s == STATE_LS_COMPUTER_RESTORE || s == STATE_LS_REPAIR_REROUTE,
            )))
        }
        S_IS_LOOPING => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(s == STATE_DS_REPAIR_LOOP)))
        }
        S_IS_INSPECTED => {
            let s = get_global(runner, GLOBAL_DISTURB_106PER);
            Some(Some(i32::from(s == STATE_INSPECTED)))
        }
        S_CHK_COMP10 => Some(Some(check_speaker_skill(runner, owner, SKILL_COMPUTER, DC_DISCOVER))),
        S_CHK_REP10 => Some(Some(check_speaker_skill(runner, owner, SKILL_REPAIR, DC_DISCOVER))),
        S_CHK_COMP15 => Some(Some(check_speaker_skill(runner, owner, SKILL_COMPUTER, DC_MASTER))),
        S_CHK_REP15 => Some(Some(check_speaker_skill(runner, owner, SKILL_REPAIR, DC_MASTER))),
        S_ACT_DISCOVER => {
            ensure_globals(runner);
            if get_global(runner, GLOBAL_DISTURB_106PER) == STATE_UNTOUCHED {
                set_global(runner, GLOBAL_DISTURB_106PER, STATE_INSPECTED);
                award_xp_to_exile(runner, owner, XP_DISCOVER);
            }
            Some(None)
        }
        S_ACT_LS_COMP => {
            resolve_peragus_disturbance(
                runner,
                STATE_LS_COMPUTER_RESTORE,
                owner,
                true,
                Some((ALIGN_LIGHT, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_DS_DEST => {
            let resolved = resolve_peragus_disturbance(
                runner,
                STATE_DS_COMPUTER_DESTRUCT,
                owner,
                true,
                Some((ALIGN_DARK, ALIGN_SHIFT_AMOUNT)),
            );
            if resolved {
                kill_droid_via_effect_death(runner, owner);
            }
            Some(None)
        }
        S_ACT_LS_REP => {
            resolve_peragus_disturbance(
                runner,
                STATE_LS_REPAIR_REROUTE,
                owner,
                true,
                Some((ALIGN_LIGHT, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_DS_LOOP => {
            resolve_peragus_disturbance(
                runner,
                STATE_DS_REPAIR_LOOP,
                owner,
                true,
                Some((ALIGN_DARK, ALIGN_SHIFT_AMOUNT)),
            );
            Some(None)
        }
        S_ACT_AWAKEN => {
            provoke_peragus_boss(runner, owner);
            Some(None)
        }
        _ => None,
    }
}

fn check_speaker_skill(runner: &mut Runner, owner: u32, skill: u8, dc: i8) -> i32 {
    let Some(speaker) = active_speaker(runner, owner) else {
        return 0;
    };
    let rank = crate::bench::skill_rank(runner, speaker, skill);
    i32::from(rank >= dc)
}

// --- Spawn & registration (`106per` Peragus Hangar) -------------------------------------------------

/// Returns `true` when the active module/area is Peragus Hangar Bay (`106per`).
pub fn is_peragus_hangar(runner: &Runner) -> bool {
    runner.server.module.name.eq_ignore_ascii_case("106per")
        || runner.server.module.entry_area.eq_ignore_ascii_case("106per")
}

/// Registers the in-memory `pr_106_boss` dialogue and ensures Disturbance globals exist.
pub fn register_peragus_dialogue(runner: &mut Runner) {
    ensure_globals(runner);
    runner
        .server
        .dialogue
        .register_custom_dlg(PERAGUS_BOSS_RESREF, build_peragus_boss_dlg());
}

/// Finds an already-spawned `pr_106_boss` creature in the active area, if present.
pub fn find_peragus_boss(runner: &Runner) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| {
        area.creature(oid)
            .filter(|c| c.data.object.tag.eq_ignore_ascii_case(PERAGUS_BOSS_TAG))
            .map(|_| oid.0)
    })
}

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

/// Ensures Superboss #1 (`Prototype Mining Droid`, tag `pr_106_boss`) and its custom dialogue are
/// present whenever Peragus Hangar (`106per`) loads.
///
/// - Idempotent on re-entry and save reload (returns the existing creature if already in the area).
/// - Does NOT respawn a fresh live droid if `PR_DISTURB_106PER` is already `2` (combat defeated) or
///   `4` (self-destructed).
/// - Always registers `pr_106_boss` in `server.dialogue.custom_dlgs` and ensures Disturbance globals.
pub fn ensure_peragus_hangar_superboss(runner: &mut Runner) -> Option<u32> {
    if !is_peragus_hangar(runner) {
        return None;
    }
    register_peragus_dialogue(runner);
    if let Some(existing) = find_peragus_boss(runner) {
        return Some(existing);
    }
    let state = get_global(runner, GLOBAL_DISTURB_106PER);
    if state == STATE_COMBAT_DEFEATED || state == STATE_DS_COMPUTER_DESTRUCT {
        return None;
    }

    let id = runner.server.ids.allocate(false);
    let mut droid = tsl_world::Creature::new(id);
    droid.object.tag = PERAGUS_BOSS_TAG.to_vec();
    droid.object.set_position(PERAGUS_BOSS_POS.map(f32::to_bits), false);
    droid
        .object
        .set_orientation(PERAGUS_BOSS_ORIENTATION.map(f32::to_bits));
    droid.object.max_hp = PERAGUS_BOSS_HP;
    droid.object.current_hp = PERAGUS_BOSS_HP;
    droid.current_hit_points_read = PERAGUS_BOSS_HP as i16;
    droid.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, PERAGUS_BOSS_NAME.as_bytes().to_vec())],
        fetched: false,
    };
    droid.stats.is_pc = 0;
    droid.player_created = 0;
    droid.party_member = 0;
    droid.commandable = 1;
    droid.stats.interruptable = 1;
    droid.stats.race = 5; // Droid
    droid.stats.gender = 2; // Droid / Other
    droid.stats.faction = FACTION_STANDARD_NEUTRAL; // Neutral until provoked (blue target reticle)
    droid.stats.good_evil = 50;
    droid.stats.base_alignment = 50;
    droid.stats.appearance_type = PERAGUS_BOSS_APPEARANCE;
    droid.appearance.appearance_type = PERAGUS_BOSS_APPEARANCE;
    droid.stats.head = 0;
    droid.stats.duplicating_head = 0xff;
    droid.stats.conversation = resref16(PERAGUS_BOSS_RESREF);
    // Resolution awards the clean 1000 XP via `resolve_peragus_disturbance` (no double kill-XP).
    droid.stats.challenge_rating = 0.0f32.to_bits();
    droid.multiplier_set = 0;
    droid.stats.natural_ac = 6;
    // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]; CON 10 (mod 0) preserves exact 540 max HP.
    droid.stats.abilities = [20, 14, 14, 12, 10, 10];
    // RulesStats order: [STR, DEX, CON, INT, WIS, CHA].
    droid.stats.rules.ability_modifiers = [5, 2, 0, 2, 1, 0];
    droid.stats.rules.class_count = 1;
    droid.stats.rules.classes[0].class = 6; // classes.2da row 6: CombatDroid
    droid.stats.rules.classes[0].level = 12;
    droid.body_bag = 4; // appearance.2da row 555 droid remains
    droid.gold = 250;

    // Clear Creature::new()'s "default" placeholders and wire authentic dialogue handler.
    for slot in &mut droid.scripts {
        slot.clear();
    }
    droid.scripts[7] = b"k_hen_dialogue01".to_vec();

    // Attach droppable upgrade loot (`flags |= DROPABLE`) so combat or self-destruct leaves a
    // clickable droid-remains loot container with authentic KOTOR II upgrades.
    for tpl in ["u_m_cell_02", "d_interface_03"] {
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
            item.flags |= tsl_world::item::flags::DROPABLE | tsl_world::item::flags::IDENTIFIED;
            droid.inventory.push(item);
        }
    }
    if droid.inventory.is_empty() {
        // Fallback droppable upgrade when game templates are absent (synthetic headless tests).
        let item_id = runner.server.ids.allocate(false);
        let mut item = tsl_world::Item::new(item_id);
        item.object.tag = b"u_m_cell_02".to_vec();
        item.flags |= tsl_world::item::flags::DROPABLE | tsl_world::item::flags::IDENTIFIED;
        item.stack_size = 1;
        droid.inventory.push(item);
    }

    runner.server.register_creature(droid, None);
    let state_entry = runner.server.state_mut(id.0);
    state_entry.spawned = true;
    state_entry.commandable = true;
    Some(id.0)
}

// --- Programmatic Obsidian-caliber KOTOR II `.dlg` (`pr_106_boss`) ----------------------------------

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
    // KOTOR II dialogue text uses single-byte Windows-1252 / ASCII encoding (`tsl_dialogue::text::display`).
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

fn entry_link(index: u32, active: &str) -> Link {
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
        display_inactive: None,
    }
}

fn reply_link(index: u32) -> Link {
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

fn make_entry(text: &str, script: &str, replies: &[u32]) -> Node {
    let links: Vec<Link> = replies.iter().map(|&idx| reply_link(idx)).collect();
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

fn make_reply(text: &str, entries: Vec<Link>) -> Node {
    let link_count = entries.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: [0; 16],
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

/// Builds the complete in-memory KOTOR II `.dlg` for Superboss #1 (`pr_106_boss`).
pub fn build_peragus_boss_dlg() -> Dlg {
    // Entry indices
    const E_PEACEFUL: u32 = 0;
    const E_PEACE_CLOSE: u32 = 1;
    const E_LOOPING: u32 = 2;
    const E_LOOP_CLOSE: u32 = 3;
    const E_ROOT: u32 = 4;
    const E_FAIL_COMP10: u32 = 5;
    const E_FAIL_REP10: u32 = 6;
    const E_DISCOVERY: u32 = 7;
    const E_FAIL_COMP15: u32 = 8;
    const E_FAIL_REP15: u32 = 9;
    const E_END_LS_COMP: u32 = 10;
    const E_END_DS_DEST: u32 = 11;
    const E_END_LS_REP: u32 = 12;
    const E_END_DS_LOOP: u32 = 13;
    const E_AWAKEN: u32 = 14;

    // Reply indices
    const R_PEACE_SENSE: u32 = 0;
    const R_PEACE_LEAVE: u32 = 1;
    const R_LOOP_FEEL: u32 = 2;
    const R_LOOP_LEAVE: u32 = 3;
    const R_ROOT_COMP: u32 = 4;
    const R_ROOT_REP: u32 = 5;
    const R_ACTIVATE: u32 = 6;
    const R_LEAVE: u32 = 7;
    const R_DISC_LS_COMP: u32 = 8;
    const R_DISC_DS_DEST: u32 = 9;
    const R_DISC_LS_REP: u32 = 10;
    const R_DISC_DS_LOOP: u32 = 11;

    let root_replies = [R_ROOT_COMP, R_ROOT_REP, R_ACTIVATE, R_LEAVE];
    let disc_replies = [
        R_DISC_LS_COMP,
        R_DISC_DS_DEST,
        R_DISC_LS_REP,
        R_DISC_DS_LOOP,
        R_ACTIVATE,
        R_LEAVE,
    ];

    let entries = vec![
        // 0: E_PEACEFUL (2 replies so GetStartingEntry never barks it as a one-liner)
        make_entry(
            "[The prototype mining droid stands silent and still, its furnace core dimmed to a gentle, steady amber. Whatever violent madness HK-50 carved into its circuits has been stilled -- only a faint, peaceful stillness remains in the Force.]",
            "",
            &[R_PEACE_SENSE, R_PEACE_LEAVE],
        ),
        // 1: E_PEACE_CLOSE
        make_entry(
            "[No rage remains -- only a quiet, grateful echo drifting across the cold hangar deck, as if something lost in the dark finally found a shore.]",
            "",
            &[],
        ),
        // 2: E_LOOPING (2 replies so GetStartingEntry never barks it as a one-liner)
        make_entry(
            "[The prototype shudders violently in place, its furnace flickering wildly between crimson and white-hot as its trapped mind burns inside an endless recursive loop. A cold, anguished ripple radiates through the Force -- screaming without a voice.]",
            "",
            &[R_LOOP_FEEL, R_LOOP_LEAVE],
        ),
        // 3: E_LOOP_CLOSE
        make_entry(
            "[A sharp, suffocating wave of phantom heat and wordless terror washes back through the Force -- bright as a forge, sealed behind iron, burning without end.]",
            "",
            &[],
        ),
        // 4: E_ROOT
        make_entry(
            "This droid looks advanced and extremely dangerous -- a custom-forged hybrid of heavy Mark II mining chassis and assassin-grade servomotors. Behind its scarred faceplate, a furnace core burns a slow, breathing crimson. All the other droids on Peragus have been reprogrammed to attack organics... yet this one stands utterly motionless between the crates.",
            "",
            &root_replies,
        ),
        // 5: E_FAIL_COMP10
        make_entry(
            "[You jack into the auxiliary diagnostic port, only to slam into a jagged wall of custom assassin-grade cipher locks. Beneath the encrypted telemetry, something pulses violently -- too dense and tangled for your current Computer Use skill to untangle.]",
            "",
            &root_replies,
        ),
        // 6: E_FAIL_REP10
        make_entry(
            "[You trace the scorched weld-seams and jury-rigged thermal conduits along its torso, but the custom bypasses are buried deep beneath armor-grade plating. Without a sharper eye for Repair, prying further risks tripping a live failsafe.]",
            "",
            &root_replies,
        ),
        // 7: E_DISCOVERY
        make_entry(
            "[This prototype droid is not on the larger droid network and appears to be custom-built. It has been tampered with by the assassin droid -- its thermal furnace overclocked, its drill-hands wired directly into a scavenged cognitive core. It has been experimented upon. As you trace the scorched circuitry, a cold tremor runs through you: you feel a strong disturbance in the Force emanating from the machine itself. Beneath layers of murderous subroutines programmed to mine organics, something inside the burning core is awake, terrified, and struggling toward sentience. This droid is not disabled -- it is meditating, fighting its own programming not to tear everything in this hangar apart.]",
            S_ACT_DISCOVER,
            &disc_replies,
        ),
        // 8: E_FAIL_COMP15
        make_entry(
            "[You push past the outer firewall, but HK-50's core directives are braided directly into the droid's awakening heuristics. One careless override will snap its restraint and burn out the fledgling mind -- you need master-level Computer Use skill before attempting a rewrite this delicate.]",
            "",
            &disc_replies,
        ),
        // 9: E_FAIL_REP15
        make_entry(
            "[You open the secondary service hatch to find the control bus fused directly into the supercritical furnace manifold. Rerouting or splicing live conduits under this much thermal pressure requires master-level Repair skill -- forcing it now would rupture the housing.]",
            "",
            &disc_replies,
        ),
        // 10: E_END_LS_COMP
        make_entry(
            "Line by line, you strip away HK-50's butchered kill-routines while sheltering the fragile new spark behind Peragus's original mining safety governors. The crimson glare behind its faceplate softens to a warm, steady amber. Its vocalizer trembles out one quiet whisper -- 'Query... am I still... mine?' -- before settling peacefully into rest. The disturbance in the Force exhales into stillness.",
            S_ACT_LS_COMP,
            &[],
        ),
        // 11: E_END_DS_DEST
        make_entry(
            "You feed its overclocked furnace a cascading runaway thermal directive disguised as a safety purge. For one terrible heartbeat its red optic widens in sudden, helpless comprehension -- a sharp flash of terror echoing through the Force -- before its core collapses inward in a violent roar of sparks and molten slag. Only a blackened husk remains; the disturbance snuffs out in a cold void.",
            S_ACT_DS_DEST,
            &[],
        ),
        // 12: E_END_LS_REP
        make_entry(
            "With surgical precision, you bridge the burned-out inhibitor relays around HK-50's splice, severing the weaponized drill and thruster overrides from its awakened cognitive core. The agonized whine inside its chest drops to a calm hum. It lowers its heavy drill hands, tilts its furnace faceplate toward you in silent gratitude, and goes dormant in peace.",
            S_ACT_LS_REP,
            &[],
        ),
        // 13: E_END_DS_LOOP
        make_entry(
            "You cross-wire the feedback bus straight through its nascent cognitive matrix, trapping its newly awakened mind inside an endless recursive loop of scorching thermal overload and phantom agony. Its furnace flickers frantically from crimson to white-hot as its paralyzed frame shudders -- screaming silently into the Force forever while its drills stay frozen. A cold, dark ripple answers back through the Force.",
            S_ACT_DS_LOOP,
            &[],
        ),
        // 14: E_AWAKEN
        make_entry(
            "[A blinding burst of crimson erupts behind its faceplate as its thrusters roar to life. Its damaged vocalizer tears open in a distorted mechanical shriek:] 'WHY DOES THE HEAT HURT?! WHO PUT THE DARK INSIDE ME?!'",
            S_ACT_AWAKEN,
            &[],
        ),
    ];

    let replies = vec![
        // 0: R_PEACE_SENSE
        make_reply("Sense the stillness in the Force.", vec![entry_link(E_PEACE_CLOSE, "")]),
        // 1: R_PEACE_LEAVE
        make_reply("Leave it in peace.", Vec::new()),
        // 2: R_LOOP_FEEL
        make_reply("Reach out and feel its agony in the Force.", vec![entry_link(E_LOOP_CLOSE, "")]),
        // 3: R_LOOP_LEAVE
        make_reply("Leave it to suffer.", Vec::new()),
        // 4: R_ROOT_COMP
        make_reply(
            "[Computer] Review the droid's programming.",
            vec![
                entry_link(E_DISCOVERY, S_CHK_COMP10),
                entry_link(E_FAIL_COMP10, ""),
            ],
        ),
        // 5: R_ROOT_REP
        make_reply(
            "[Repair] Assess the droid's design.",
            vec![
                entry_link(E_DISCOVERY, S_CHK_REP10),
                entry_link(E_FAIL_REP10, ""),
            ],
        ),
        // 6: R_ACTIVATE
        make_reply("Activate the droid.", vec![entry_link(E_AWAKEN, "")]),
        // 7: R_LEAVE
        make_reply("Leave the droid alone.", Vec::new()),
        // 8: R_DISC_LS_COMP
        make_reply(
            "[Computer] Restore the droid's original programming.",
            vec![
                entry_link(E_END_LS_COMP, S_CHK_COMP15),
                entry_link(E_FAIL_COMP15, ""),
            ],
        ),
        // 9: R_DISC_DS_DEST
        make_reply(
            "[Computer] Tamper with the droid's programming to make it self-destruct.",
            vec![
                entry_link(E_END_DS_DEST, S_CHK_COMP15),
                entry_link(E_FAIL_COMP15, ""),
            ],
        ),
        // 10: R_DISC_LS_REP
        make_reply(
            "[Repair] Reroute the droid's central control cluster to prevent malicious instructions from running.",
            vec![
                entry_link(E_END_LS_REP, S_CHK_REP15),
                entry_link(E_FAIL_REP15, ""),
            ],
        ),
        // 11: R_DISC_DS_LOOP
        make_reply(
            "[Repair] Tamper with the droid's processing unit so that it recursively loops, causing it to suffer.",
            vec![
                entry_link(E_END_DS_LOOP, S_CHK_REP15),
                entry_link(E_FAIL_REP15, ""),
            ],
        ),
    ];

    let starting = vec![
        entry_link(E_PEACEFUL, S_IS_PEACEFUL),
        entry_link(E_LOOPING, S_IS_LOOPING),
        entry_link(E_DISCOVERY, S_IS_INSPECTED),
        entry_link(E_ROOT, ""),
    ];

    let cycle = angle_cycle(&res(PERAGUS_BOSS_RESREF));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogue::{self, PLAYER};
    use crate::script::{Lenient, Quiet};
    use crate::server::Server;
    use std::path::PathBuf;
    use tsl_formats::ResType;
    use tsl_world::chargen::{Character, Rand, Tables};

    fn game_dir() -> Option<PathBuf> {
        let env_dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from);
        let candidates = [
            env_dir,
            option_env!("REDEMPTION_GAME_DIR")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|p| p.join("chitin.key").is_file())
    }

    fn setup_106per() -> Option<(Runner, Lenient, u32, u32)> {
        let game = game_dir()?;
        let res = crate::lifecycle::base_resources(&game).ok()?;
        let tables = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).ok()?;
        // Sentinel (class 5) or Guardian; pick class 5 (Jedi Sentinel) via Quick CharGen.
        let mut ch = Character::class_selection(&tables, &mut Rand(7)).remove(4);
        ch.quick(&tables);
        ch.set_name(b"Meetra Surik")?;
        let defs = crate::script::definitions(&game).ok()?;
        let server = Server::new_game(&game, "106per", &ch.bic(&tables), 0).ok()?;
        let mut runner = Runner::new(server, defs);
        let mut lenient = Lenient::new(&runner.scripts.defs);
        crate::load::run_load(&mut runner, 0, &mut lenient);
        let boss_id = ensure_peragus_hangar_superboss(&mut runner).expect("spawn pr_106_boss");
        // Advance one frame so `client_known_below` marks the newly spawned boss client-ready.
        runner.frame(33_333, &mut lenient);
        let exile_id = exile_pc(&runner).expect("exile PC in 106per");
        Some((runner, lenient, exile_id, boss_id))
    }

    fn set_skills(runner: &mut Runner, who: u32, comp: i8, rep: i8, int_score: u8) {
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(who)))
        {
            if c.data.stats.rules.skill_ranks.len() < 8 {
                c.data.stats.rules.skill_ranks.resize(8, 0);
            }
            c.data.stats.rules.skill_ranks[SKILL_COMPUTER as usize] = comp;
            c.data.stats.rules.skill_ranks[SKILL_REPAIR as usize] = rep;
            // GFF order [STR, DEX, INT, WIS, CON, CHA]; Rules order [STR, DEX, CON, INT, WIS, CHA].
            c.data.stats.abilities[2] = int_score;
            c.data.stats.rules.ability_modifiers[3] = ((i32::from(int_score) - 10).div_euclid(2)) as i8;
        }
    }

    fn add_t3_speaker(runner: &mut Runner, comp: i8, rep: i8) -> u32 {
        let exile = exile_pc(runner).expect("exile");
        let _ = runner.engine_call(
            "AddAvailableNPCByTemplate",
            &[Value::Int(7), Value::String("p_t3m005".to_string())],
            exile,
        );
        let t3_id = runner.spawn_available_npc(7, [21.0, -12.0, 0.857], [1.0, 0.0, 0.0]);
        assert_ne!(t3_id, INVALID_OBJECT, "spawn T3-M4 (p_t3m005)");
        let _ = runner.add_party_member(7, t3_id);
        set_skills(runner, t3_id, comp, rep, 16);
        runner.server.party.controlled = Some(t3_id);
        runner.frame(33_333, &mut Quiet);
        t3_id
    }

    fn start_boss_talk(runner: &mut Runner, speaker: u32, boss: u32) -> dialogue::View {
        runner.server.party.controlled = Some(speaker);
        assert!(
            dialogue::start(runner, &mut Quiet, boss, speaker, PERAGUS_BOSS_RESREF, 0),
            "pr_106_boss dialogue must start cleanly"
        );
        dialogue::advance(runner, &mut Quiet, true, 2000);
        dialogue::view(runner).expect("dialogue view active")
    }

    fn pick_reply_containing(runner: &mut Runner, boss: u32, needle: &str) -> Option<dialogue::View> {
        let view = dialogue::view(runner).expect("view before reply");
        let link = view
            .replies
            .iter()
            .find(|(_, _, text, live)| *live && text.contains(needle))
            .map(|(link, ..)| *link)
            .unwrap_or_else(|| panic!("reply containing {needle:?} not found in {:?}", view.replies));
        dialogue::reply(runner, &mut Quiet, boss, PLAYER, link);
        dialogue::advance(runner, &mut Quiet, true, 2000);
        dialogue::view(runner)
    }

    fn close_dialogue(runner: &mut Runner, boss: u32) {
        if dialogue::running(runner) == Some(boss) {
            let current = runner
                .server
                .dialogue
                .owned(boss)
                .map_or(0, |d| d.get(Field::CurrentEntry));
            dialogue::reply_dialog(runner, &mut Quiet, boss, PLAYER, -1, 0, current, 0);
            dialogue::update(runner, &mut Quiet);
        }
        assert!(dialogue::running(runner).is_none(), "dialogue must close cleanly");
    }

    #[test]
    fn disturbances_peragus_boss_uses_condrdm_row_555() {
        assert_eq!(PERAGUS_BOSS_APPEARANCE, 555, "Superboss #1 must use C_CondrdM row 555");
        assert_eq!(PERAGUS_BOSS_TAG, b"pr_106_boss");
        assert_eq!(PERAGUS_BOSS_HP, 540);
    }

    #[test]
    fn disturbances_dlg_structure_and_script_lengths_are_valid() {
        let dlg = build_peragus_boss_dlg();
        assert!(dlg.ok);
        assert_eq!(dlg.entry_count as usize, dlg.entries.len());
        assert_eq!(dlg.reply_count as usize, dlg.replies.len());
        assert_eq!(dlg.starting_count as usize, dlg.starting.len());
        for (i, e) in dlg.entries.iter().enumerate() {
            assert_eq!(e.link_count as usize, e.links.len(), "entry {i} link_count");
            assert_eq!(e.plot_index, -1, "entry {i} plot_index must be -1");
            for l in &e.links {
                assert!((l.index as usize) < dlg.replies.len(), "entry {i} reply link OOB");
            }
            if let Some(t) = &e.text {
                for (_, bytes) in &t.strings {
                    assert!(bytes.is_ascii(), "entry {i} text must be pure ASCII for KOTOR II bitmap fonts");
                }
            }
        }
        for (i, r) in dlg.replies.iter().enumerate() {
            assert_eq!(r.link_count as usize, r.links.len(), "reply {i} link_count");
            assert_eq!(r.plot_index, -1, "reply {i} plot_index must be -1");
            for l in &r.links {
                assert!((l.index as usize) < dlg.entries.len(), "reply {i} entry link OOB");
            }
            if let Some(t) = &r.text {
                for (_, bytes) in &t.strings {
                    assert!(bytes.is_ascii(), "reply {i} text must be pure ASCII for KOTOR II bitmap fonts");
                }
            }
        }
        for name in [GLOBAL_DISTURB_COUNT, GLOBAL_DISTURB_106PER, GLOBAL_DISTURB_ALL] {
            assert!(name.len() <= 21 && name.is_ascii(), "global {name} fits GLOBALVARS.res 21-byte limit");
        }
        for s in [
            S_IS_PEACEFUL, S_IS_LOOPING, S_IS_INSPECTED, S_CHK_COMP10, S_CHK_REP10,
            S_CHK_COMP15, S_CHK_REP15, S_ACT_DISCOVER, S_ACT_LS_COMP, S_ACT_DS_DEST,
            S_ACT_LS_REP, S_ACT_DS_LOOP, S_ACT_AWAKEN,
        ] {
            assert!(s.len() <= 16 && s.is_ascii(), "script {s} fits 16-byte ResRef");
        }
    }

    #[test]
    fn disturbances_globals_roundtrip_globalvars_res() {
        let mut table = tsl_world::save::globals::new_table();
        for name in [GLOBAL_DISTURB_COUNT, GLOBAL_DISTURB_106PER, GLOBAL_DISTURB_ALL] {
            assert!(globals::add(&mut table, name.as_bytes(), globals::KIND_NUMBER).is_some());
        }
        globals::set_value_number(&mut table, GLOBAL_DISTURB_COUNT.as_bytes(), 5);
        globals::set_value_number(&mut table, GLOBAL_DISTURB_106PER.as_bytes(), STATE_LS_COMPUTER_RESTORE);
        globals::set_value_number(&mut table, GLOBAL_DISTURB_ALL.as_bytes(), 1);

        let bytes = tsl_world::save::globals::write_table(&table);
        let mut reloaded = tsl_world::save::globals::new_table();
        let report = tsl_world::save::globals::load(&mut reloaded, &bytes).expect("valid GLOBALVARS GFF");
        assert!(report.clean(), "GLOBALVARS roundtrip report clean: {report:?}");
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_COUNT.as_bytes()).1, 5);
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_106PER.as_bytes()).1, STATE_LS_COMPUTER_RESTORE);
        assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_ALL.as_bytes()).1, 1);
    }

    #[test]
    fn disturbances_106per_spawn_and_discovery_dc10_and_dc15_fail_loop() {
        let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };

        // 1. Verify exact coordinates, appearance, neutral faction, loot, and idempotency.
        assert_eq!(ensure_peragus_hangar_superboss(&mut runner), Some(boss), "spawn is idempotent");
        let c = runner.creature_of(boss).expect("boss creature");
        let pos = c.data.object.position();
        assert!((pos[0] - PERAGUS_BOSS_POS[0]).abs() < 0.01, "pos.x={}", pos[0]);
        assert!((pos[1] - PERAGUS_BOSS_POS[1]).abs() < 0.01, "pos.y={}", pos[1]);
        assert!((pos[2] - PERAGUS_BOSS_POS[2]).abs() < 0.01, "pos.z={} (grounded on 106PER01.wok)", pos[2]);
        assert_eq!(c.data.stats.appearance_type, PERAGUS_BOSS_APPEARANCE);
        assert_eq!(c.data.stats.appearance_type, 555);
        assert_eq!(c.data.stats.race, 5);
        assert_eq!(c.data.stats.faction, 5);
        assert_eq!(c.data.object.max_hp, 540);
        assert_eq!(c.data.object.current_hp, 540);
        assert_eq!(c.data.scripts[7], b"k_hen_dialogue01");
        assert!(
            c.data.inventory.iter().any(|it| (it.flags & tsl_world::item::flags::DROPABLE) != 0),
            "boss carries droppable upgrade loot"
        );
        // Verify >10 m clear of every loot placeable in 106per!
        let boss_pos = PERAGUS_BOSS_POS;
        let area = runner.server.area.as_ref().expect("106per area");
        for &oid in &area.list {
            if let Some(Thing::Placeable(p)) = area.get(oid)
                && p.has_inventory != 0
            {
                let pp = p.object.position();
                let dist = ((pp[0] - boss_pos[0]).powi(2) + (pp[1] - boss_pos[1]).powi(2)).sqrt();
                assert!(
                    dist > 9.5,
                    "boss must not block loot container {:?} (dist={dist:.2} m)",
                    String::from_utf8_lossy(&p.object.tag)
                );
            }
        }

        // 2. Low-skill character fails DC 10 cleanly with 0 XP and loops back to Root.
        set_skills(&mut runner, exile, 2, 2, 10);
        let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;
        let v_root = start_boss_talk(&mut runner, exile, boss);
        assert!(v_root.entry.as_ref().unwrap().4.contains("extremely dangerous"));
        assert_eq!(v_root.replies.len(), 4);

        let v_fail_c = pick_reply_containing(&mut runner, boss, "[Computer] Review").expect("fail comp10");
        assert!(v_fail_c.entry.as_ref().unwrap().4.contains("Computer Use"));
        assert_eq!(v_fail_c.replies.len(), 4);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_UNTOUCHED);
        assert_eq!(runner.creature_of(exile).unwrap().data.stats.experience, xp0);

        let v_fail_r = pick_reply_containing(&mut runner, boss, "[Repair] Assess").expect("fail rep10");
        assert!(v_fail_r.entry.as_ref().unwrap().4.contains("Repair"));
        assert_eq!(v_fail_r.replies.len(), 4);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_UNTOUCHED);
        assert_eq!(runner.creature_of(exile).unwrap().data.stats.experience, xp0);

        let v_left = pick_reply_containing(&mut runner, boss, "Leave the droid alone.");
        assert!(v_left.is_none());
        close_dialogue(&mut runner, boss);

        // 3. Skill 10 passes DC 10 -> +250 XP once, PR_DISTURB_106PER = 1, shows all 6 Discovery options.
        set_skills(&mut runner, exile, 10, 10, 10);
        let _ = start_boss_talk(&mut runner, exile, boss);
        let v_disc = pick_reply_containing(&mut runner, boss, "[Computer] Review").expect("discovery");
        assert!(v_disc.entry.as_ref().unwrap().4.contains("meditating"));
        assert_eq!(v_disc.replies.len(), 6, "all 4 mastery resolutions + Activate + Leave visible");
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_INSPECTED);
        let xp_after_disc = runner.creature_of(exile).unwrap().data.stats.experience;
        assert_eq!(xp_after_disc, xp0 + XP_DISCOVER as u32);

        // Under DC 15: fails mastery check with rich feedback and loops cleanly back to Discovery!
        let v_fail15 = pick_reply_containing(&mut runner, boss, "Restore the droid's original").expect("fail comp15");
        assert!(v_fail15.entry.as_ref().unwrap().4.contains("Computer Use"));
        assert_eq!(v_fail15.replies.len(), 6);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_INSPECTED);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 0);

        let _ = pick_reply_containing(&mut runner, boss, "Leave the droid alone.");
        close_dialogue(&mut runner, boss);

        // Re-opening dialogue jumps straight to Discovery WITHOUT re-awarding 250 XP!
        let v_reopen = start_boss_talk(&mut runner, exile, boss);
        assert!(v_reopen.entry.as_ref().unwrap().4.contains("meditating"));
        assert_eq!(v_reopen.replies.len(), 6);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.experience,
            xp_after_disc,
            "250 XP discovery reward is strictly one-time"
        );
        close_dialogue(&mut runner, boss);
    }

    #[test]
    fn disturbances_106per_all_four_dc15_resolutions_even_with_t3_speaking() {
        // Test every DC 15 path (3 = LS Comp, 4 = DS Destruct, 5 = LS Rep, 6 = DS Loop) with T3-M4 speaking!
        let cases: [(&str, u8, bool, bool); 4] = [
            ("Restore the droid's original", STATE_LS_COMPUTER_RESTORE, true, false),
            ("self-destruct", STATE_DS_COMPUTER_DESTRUCT, false, true),
            ("Reroute the droid's central", STATE_LS_REPAIR_REROUTE, true, false),
            ("recursively loops", STATE_DS_REPAIR_LOOP, false, false),
        ];

        for (reply_needle, expected_state, is_light, kills_droid) in cases {
            let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };
            // Add T3-M4 with 12 rank + 3 INT mod = 15 effective Computer & Repair!
            let t3 = add_t3_speaker(&mut runner, 12, 12);
            let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;
            let align0 = runner.creature_of(exile).unwrap().data.stats.good_evil;

            let _ = start_boss_talk(&mut runner, t3, boss);
            // Pass DC 10 via Repair -> +250 XP on Exile
            let _ = pick_reply_containing(&mut runner, boss, "[Repair] Assess").expect("discovery via T3");
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_INSPECTED);

            // Execute DC 15 mastery resolution
            let _ = pick_reply_containing(&mut runner, boss, reply_needle);
            close_dialogue(&mut runner, boss);

            assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), expected_state, "state for {reply_needle}");
            assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 1, "count incremented for {reply_needle}");
            assert_eq!(
                runner.creature_of(exile).unwrap().data.stats.experience,
                xp0 + (XP_DISCOVER + XP_RESOLVE) as u32,
                "Exile receives 250 + 1000 XP even when T3 speaks ({reply_needle})"
            );
            let align_after = runner.creature_of(exile).unwrap().data.stats.good_evil;
            if is_light {
                assert!(align_after > align0, "LS shift raised Exile good_evil ({align0} -> {align_after})");
                assert!(get_global(&runner, "G_PC_Light_Total") > 0, "G_PC_Light_Total incremented");
            } else {
                assert!(align_after < align0, "DS shift lowered Exile good_evil ({align0} -> {align_after})");
                assert!(get_global(&runner, "G_PC_Dark_Total") > 0, "G_PC_Dark_Total incremented");
            }

            let droid_hp = runner.creature_of(boss).map_or(0, |c| c.data.object.current_hit_points() as i32);
            if kills_droid {
                assert!(droid_hp <= 0, "DS Self-Destruct must kill pr_106_boss (hp={droid_hp})");
            } else {
                assert!(droid_hp > 0, "non-lethal resolution leaves droid alive (hp={droid_hp})");
                // Re-talk opens the Peaceful or Recursive Suffering reflection (NOT barked as one-liner!)
                let revisit = start_boss_talk(&mut runner, exile, boss);
                let text = &revisit.entry.as_ref().unwrap().4;
                if expected_state == STATE_DS_REPAIR_LOOP {
                    assert!(text.contains("recursive loop"), "revisit shows looping reflection: {text}");
                } else {
                    assert!(text.contains("steady amber"), "revisit shows peaceful reflection: {text}");
                }
                close_dialogue(&mut runner, boss);
            }

            // Verify GLOBALVARS.res roundtrip preserves the exact state!
            let bytes = tsl_world::save::globals::write_table(&runner.server.globals);
            let mut reloaded = tsl_world::save::globals::new_table();
            assert!(
                tsl_world::save::globals::load(&mut reloaded, &bytes)
                    .expect("valid GLOBALVARS GFF")
                    .clean()
            );
            assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_106PER.as_bytes()).1, expected_state);
            assert_eq!(globals::get_value_number(&reloaded, GLOBAL_DISTURB_COUNT.as_bytes()).1, 1);
        }
    }

    #[test]
    fn disturbances_106per_activate_flips_hostile_and_combat_kill_resolves_and_unlocks_all() {
        let Some((mut runner, _lenient, exile, boss)) = setup_106per() else { return };
        let xp0 = runner.creature_of(exile).unwrap().data.stats.experience;

        let _ = start_boss_talk(&mut runner, exile, boss);
        let v_awake = pick_reply_containing(&mut runner, boss, "Activate the droid.").expect("awakening scream");
        assert!(v_awake.entry.as_ref().unwrap().4.contains("WHO PUT THE DARK INSIDE ME?!"));
        close_dialogue(&mut runner, boss);

        assert_eq!(
            runner.creature_of(boss).unwrap().data.stats.faction,
            FACTION_HOSTILE_1,
            "Activate the droid flips pr_106_boss to HOSTILE_1"
        );

        // Pre-seed 4 prior disturbances to also verify PR_DISTURB_ALL unlocks at count == 5!
        set_global(&mut runner, GLOBAL_DISTURB_COUNT, 4);
        assert!(on_peragus_boss_combat_killed(&mut runner, boss));
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_106PER), STATE_COMBAT_DEFEATED);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 5);
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_ALL), 1);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.experience,
            xp0 + XP_RESOLVE as u32
        );

        // Idempotent second call awards nothing.
        assert!(!on_peragus_boss_combat_killed(&mut runner, boss));
        assert_eq!(get_global(&runner, GLOBAL_DISTURB_COUNT), 5);
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.experience,
            xp0 + XP_RESOLVE as u32
        );
    }
}
